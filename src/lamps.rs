//! Blade keyboard as a HID LampArray (usage page 0x59, interface MI_03): lamp
//! geometry for per-key effects and frame upload. Field layout follows the HID
//! Usage Tables "Lighting And Illumination" page; on this keyboard every report
//! is a 51-byte feature report (verified with src/bin/lamp.rs).
use crate::devices::Rgb;
use crate::razer;

const REPORT_LEN: usize = 51;
const ATTRIBUTES: u8 = 1;
const LAMP_REQUEST: u8 = 2;
const LAMP_RESPONSE: u8 = 3;
const MULTI_UPDATE: u8 = 4;
const RANGE_UPDATE: u8 = 5;
const CONTROL: u8 = 6;
/// LampUpdateFlags bit 0: apply everything sent so far.
const UPDATE_COMPLETE: u8 = 1;
/// Lamps per LampMultiUpdate report.
const MULTI_MAX: usize = 8;

/// A lamp, with its position normalised to 0..1 across the keyboard
/// (x left to right, y top to bottom).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lamp {
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// LampArrayAttributesReport (report 1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ArrayAttributes {
    pub lamp_count: u16,
    /// Bounding box in micrometres.
    pub width_um: u32,
    pub height_um: u32,
    pub depth_um: u32,
    /// 1 = keyboard.
    pub kind: u32,
    pub min_update_interval_us: u32,
}

/// LampAttributesResponseReport (report 3).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LampAttributes {
    pub id: u16,
    /// Position in micrometres from the bounding box's top-left-front corner.
    pub x_um: u32,
    pub y_um: u32,
    pub z_um: u32,
    pub latency_us: u32,
    /// Bit flags: 1 control, 2 accent, 4 branding, 8 status, 16 illumination, 32 presentation.
    pub purposes: u32,
    /// Red, green, blue, intensity level counts.
    pub levels: [u8; 4],
    pub programmable: bool,
    /// HID keyboard usage of the key under the lamp (0 = none).
    pub input_binding: u8,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Decodes report 1; `b[0]` is the report id.
pub fn parse_array_attributes(b: &[u8]) -> ArrayAttributes {
    ArrayAttributes {
        lamp_count: u16_at(b, 1),
        width_um: u32_at(b, 3),
        height_um: u32_at(b, 7),
        depth_um: u32_at(b, 11),
        kind: u32_at(b, 15),
        min_update_interval_us: u32_at(b, 19),
    }
}

/// Decodes report 3; `b[0]` is the report id.
pub fn parse_lamp_attributes(b: &[u8]) -> LampAttributes {
    LampAttributes {
        id: u16_at(b, 1),
        x_um: u32_at(b, 3),
        y_um: u32_at(b, 7),
        z_um: u32_at(b, 11),
        latency_us: u32_at(b, 15),
        purposes: u32_at(b, 19),
        levels: [b[23], b[24], b[25], b[26]],
        programmable: b[27] != 0,
        input_binding: b[28],
    }
}

/// Scales positions to 0..1 by the actual lamp extent (the bounding box
/// includes margins, so stretching to the lamps uses the whole effect range).
pub fn normalise(attrs: &[LampAttributes]) -> Vec<Lamp> {
    let span = |f: fn(&LampAttributes) -> u32| {
        let lo = attrs.iter().map(f).min().unwrap_or(0) as f32;
        let hi = attrs.iter().map(f).max().unwrap_or(0) as f32;
        (lo, (hi - lo).max(1.0))
    };
    let (x0, w) = span(|a| a.x_um);
    let (y0, h) = span(|a| a.y_um);
    attrs
        .iter()
        .map(|a| Lamp { id: a.id, x: (a.x_um as f32 - x0) / w, y: (a.y_um as f32 - y0) / h })
        .collect()
}

/// LampMultiUpdate reports for a whole frame: 8 lamps each, the last one
/// flagged update-complete so the keyboard shows the frame at once.
pub fn multi_reports(ids: &[u16], colors: &[Rgb]) -> Vec<[u8; REPORT_LEN]> {
    let n = ids.len().min(colors.len());
    let chunks = n.div_ceil(MULTI_MAX);
    (0..chunks)
        .map(|c| {
            let range = c * MULTI_MAX..((c + 1) * MULTI_MAX).min(n);
            let mut r = [0u8; REPORT_LEN];
            r[0] = MULTI_UPDATE;
            r[1] = range.len() as u8;
            r[2] = if c + 1 == chunks { UPDATE_COMPLETE } else { 0 };
            for (k, i) in range.enumerate() {
                r[3 + 2 * k..5 + 2 * k].copy_from_slice(&ids[i].to_le_bytes());
                let Rgb(red, g, b) = colors[i];
                r[19 + 4 * k..23 + 4 * k].copy_from_slice(&[red, g, b, 255]);
            }
            r
        })
        .collect()
}

/// LampRangeUpdate: one colour on lamps `first..=last`.
pub fn range_report(first: u16, last: u16, Rgb(r, g, b): Rgb) -> [u8; REPORT_LEN] {
    let mut buf = [0u8; REPORT_LEN];
    let [f0, f1] = first.to_le_bytes();
    let [l0, l1] = last.to_le_bytes();
    buf[..10].copy_from_slice(&[RANGE_UPDATE, UPDATE_COMPLETE, f0, f1, l0, l1, r, g, b, 255]);
    buf
}

pub struct LampArray {
    dev: hidapi::HidDevice,
    attributes: ArrayAttributes,
    raw: Vec<LampAttributes>,
    lamps: Vec<Lamp>,
}

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "LampArray: {}", self.0)
    }
}

impl std::error::Error for Error {}

fn err(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}

impl LampArray {
    /// Opens the Blade's LampArray and reads every lamp's attributes (~80
    /// feature transfers, a few tens of ms).
    pub fn open(api: &hidapi::HidApi) -> Result<Self, Error> {
        let info = api
            .device_list()
            .find(|d| {
                d.vendor_id() == razer::VID_RAZER
                    && d.product_id() == razer::PID_BLADE16_2024
                    && d.usage_page() == 0x59
            })
            .ok_or_else(|| err("not found"))?;
        let dev = api.open_path(info.path()).map_err(err)?;
        let attributes = parse_array_attributes(&get(&dev, ATTRIBUTES)?);
        let mut raw = Vec::with_capacity(attributes.lamp_count as usize);
        for id in 0..attributes.lamp_count {
            let mut req = [0u8; REPORT_LEN];
            req[0] = LAMP_REQUEST;
            req[1..3].copy_from_slice(&id.to_le_bytes());
            dev.send_feature_report(&req).map_err(err)?;
            raw.push(parse_lamp_attributes(&get(&dev, LAMP_RESPONSE)?));
        }
        let lamps = normalise(&raw);
        Ok(LampArray { dev, attributes, raw, lamps })
    }

    pub fn lamps(&self) -> &[Lamp] {
        &self.lamps
    }

    pub fn attributes(&self) -> &ArrayAttributes {
        &self.attributes
    }

    pub fn lamp_attributes(&self) -> &[LampAttributes] {
        &self.raw
    }

    /// `true`: the host drives the lamps (autonomous mode off).
    /// `false`: lighting goes back to the firmware's own effects.
    pub fn set_host_control(&self, on: bool) -> Result<(), Error> {
        self.send(&[CONTROL, !on as u8])
    }

    /// Shows one frame; `colors[i]` belongs to `lamps()[i]`. A single range
    /// update when every colour is the same, else LampMultiUpdate reports.
    pub fn send_frame(&self, colors: &[Rgb]) -> Result<(), Error> {
        let n = colors.len().min(self.lamps.len());
        if n == 0 {
            return Ok(());
        }
        let ids: Vec<u16> = self.lamps[..n].iter().map(|l| l.id).collect();
        let contiguous = ids.iter().enumerate().all(|(i, &id)| id == ids[0] + i as u16);
        if contiguous && colors[..n].iter().all(|&c| c == colors[0]) {
            return self.send(&range_report(ids[0], ids[n - 1], colors[0]));
        }
        multi_reports(&ids, &colors[..n]).iter().try_for_each(|r| self.send(r))
    }

    fn send(&self, data: &[u8]) -> Result<(), Error> {
        let mut buf = [0u8; REPORT_LEN];
        buf[..data.len()].copy_from_slice(data);
        self.dev.send_feature_report(&buf).map_err(err)
    }
}

fn get(dev: &hidapi::HidDevice, id: u8) -> Result<[u8; REPORT_LEN], Error> {
    let mut buf = [0u8; REPORT_LEN];
    buf[0] = id;
    dev.get_feature_report(&mut buf).map_err(err)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_reports_split_by_eight_and_flag_last() {
        let ids: Vec<u16> = (0..20).collect();
        let colors = vec![Rgb(1, 2, 3); 20];
        let r = multi_reports(&ids, &colors);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0][1], r[0][2]), (8, 0));
        assert_eq!((r[2][1], r[2][2]), (4, UPDATE_COMPLETE));
        assert_eq!(&r[2][3..5], &16u16.to_le_bytes());
        assert_eq!(&r[2][19..23], &[1, 2, 3, 255]);
    }

    #[test]
    fn range_report_layout() {
        let r = range_report(0, 78, Rgb(9, 8, 7));
        assert_eq!(&r[..10], &[5, 1, 0, 0, 78, 0, 9, 8, 7, 255]);
    }

    #[test]
    fn lamp_attributes_decode() {
        let mut b = [0u8; REPORT_LEN];
        b[0] = 3;
        b[1] = 5;
        b[3..7].copy_from_slice(&1000u32.to_le_bytes());
        b[7..11].copy_from_slice(&2000u32.to_le_bytes());
        b[15..19].copy_from_slice(&4000u32.to_le_bytes());
        b[23..29].copy_from_slice(&[255, 255, 255, 1, 1, 0x04]);
        let a = parse_lamp_attributes(&b);
        assert_eq!((a.id, a.x_um, a.y_um, a.latency_us), (5, 1000, 2000, 4000));
        assert!(a.programmable);
        assert_eq!(a.input_binding, 4);
    }
}
