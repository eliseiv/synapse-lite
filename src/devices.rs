//! Typed commands for each supported device (see docs/protocol.md).
use std::thread::sleep;
use std::time::Duration;

use crate::lighting::{Effect, extended, keyboard};
use crate::razer::{self, Device, Report, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// Effect setting as written by earlier versions; converted on load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lighting {
    Off,
    Static(Rgb),
    Spectrum,
    Breathing(Rgb),
    Wave,
}

impl Lighting {
    pub fn to_effect(self) -> Option<Effect> {
        Some(match self {
            Lighting::Off => return None,
            Lighting::Static(c) => Effect::Static(c),
            Lighting::Spectrum => Effect::Spectrum,
            Lighting::Breathing(c) => Effect::Breathing { c1: c, c2: None, random: false },
            Lighting::Wave => Effect::Wave { forward: true },
        })
    }
}

/// Effect from a 0F/82 reply: `[store, led, effect, a, b, colours, R, G, B, R2, G2, B2]`.
/// `None` for "off", custom frames and effects this program does not offer.
fn parse_effect(a: &[u8]) -> Option<Effect> {
    let c1 = Rgb(a[6], a[7], a[8]);
    let c2 = (a[5] == 2).then_some(Rgb(a[9], a[10], a[11]));
    Some(match a[2] {
        1 => Effect::Static(c1),
        2 => Effect::Breathing { c1, c2, random: a[5] == 0 },
        3 => Effect::Spectrum,
        4 => Effect::Wave { forward: a[3] == 1 },
        5 => Effect::Reactive { color: c1, duration: a[4].clamp(1, 3) },
        7 => Effect::Starlight { c1, c2, random: a[5] == 0, duration: a[4].clamp(1, 3) },
        _ => return None,
    })
}

/// One-row custom frame (0F/03) for strips: `[00, 00, row, first, last, RGB...]`.
fn frame_args(colors: &[Rgb]) -> (u8, Vec<u8>) {
    let mut a = vec![0, 0, 0, 0, colors.len().saturating_sub(1) as u8];
    for c in colors {
        a.extend([c.0, c.1, c.2]);
    }
    (a.len() as u8, a)
}

/// Switches a device to showing custom frames.
const CUSTOM_MODE: [u8; 3] = [0, 0, 8];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::{Target, extended};

    #[test]
    fn effects_survive_a_round_trip() {
        for k in Target::Mouse.kinds() {
            let e = k.default_effect();
            let Some((_, mut reply)) = extended(LED_BACKLIGHT, &e) else { continue };
            reply.resize(80, 0);
            assert_eq!(parse_effect(&reply), Some(e), "{k:?}");
        }
    }

    #[test]
    fn frames_match_synapse() {
        // Captured from Synapse: dock frame ds=29, 8 LEDs, last index 7.
        let (ds, a) = frame_args(&[Rgb(0, 255, 0); 8]);
        assert_eq!((ds, &a[..8]), (29, &[0, 0, 0, 0, 7, 0, 255, 0][..]));
    }
}

// ---------------------------------------------------------------- Blade 16

const LED_BACKLIGHT: u8 = 5;

pub const BLADE_WAIT: Duration = Duration::from_millis(2);
const BLADE_TID: u8 = 0x1F;
/// Fan range of the Balanced and Turbo modes in Synapse (rpm).
pub const BLADE_FAN_MIN: u16 = 3300;
pub const BLADE_FAN_MAX: u16 = 5400;
/// «Рекомендуемое значение».
pub const BLADE_FAN_DEFAULT: u16 = 4300;

/// Values as Synapse sends them (seen in its logs): 0, 1, 4, 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PowerMode {
    #[default]
    #[serde(alias = "Creator")]
    Balanced = 0,
    #[serde(alias = "Gaming")]
    Turbo = 1,
    Custom = 4,
    Silent = 5,
}

impl PowerMode {
    /// Display order of Synapse.
    pub const ALL: [PowerMode; 4] = [PowerMode::Balanced, PowerMode::Silent, PowerMode::Turbo, PowerMode::Custom];
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => PowerMode::Turbo,
            4 => PowerMode::Custom,
            5 => PowerMode::Silent,
            _ => PowerMode::Balanced,
        }
    }
    /// Name in commands and logs.
    pub fn name(self) -> &'static str {
        match self {
            PowerMode::Balanced => "balanced",
            PowerMode::Silent => "silent",
            PowerMode::Turbo => "turbo",
            PowerMode::Custom => "custom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PowerMode::Balanced => "Сбалансированный",
            PowerMode::Silent => "Бесшумный",
            PowerMode::Turbo => "Турбо",
            PowerMode::Custom => "Пользовательский",
        }
    }
    /// Only Balanced and Turbo let the user pick a fan speed.
    pub fn has_fan_control(self) -> bool {
        matches!(self, PowerMode::Balanced | PowerMode::Turbo)
    }
}

#[derive(Debug, Clone, Default)]
pub struct BladeState {
    pub mode: u8,
    pub manual_fan: bool,
    pub fan_rpm: u16,
    pub cpu_boost: u8,
    pub gpu_boost: u8,
    pub bho_enabled: bool,
    pub bho_threshold: u8,
    pub kbd_brightness: u8,
}

pub struct Blade {
    dev: Device,
    /// HID LampArray (usage page 0x59), the interface of Windows Dynamic Lighting.
    lamps: Option<hidapi::HidDevice>,
}

const LAMP_REPORT_LEN: usize = 51;
const LAMP_CONTROL: u8 = 6;
/// Key matrix of the legacy frame command 03/0B (column 0 has no keys).
pub const KBD_ROWS: usize = 6;
pub const KBD_COLS: usize = 16;
pub const KBD_CELLS: usize = KBD_ROWS * KBD_COLS;

impl Blade {
    pub fn open(api: &hidapi::HidApi) -> Option<Self> {
        let dev = Device::open(api, razer::PID_BLADE16_2024)?;
        let lamps = api
            .device_list()
            .find(|d| {
                d.vendor_id() == razer::VID_RAZER
                    && d.product_id() == razer::PID_BLADE16_2024
                    && d.usage_page() == 0x59
            })
            .and_then(|d| api.open_path(d.path()).ok());
        Some(Blade { dev, lamps })
    }

    fn tx(&self, class: u8, id: u8, ds: u8, args: &[u8]) -> Result<Report> {
        self.tx_tid(BLADE_TID, class, id, ds, args)
    }

    fn tx_tid(&self, tid: u8, class: u8, id: u8, ds: u8, args: &[u8]) -> Result<Report> {
        let r = self.dev.transact(&Report::new(tid, class, id, ds, args), BLADE_WAIT);
        sleep(Duration::from_millis(2)); // EC drops packets sent too fast
        r
    }

    /// Performance mode the laptop is in right now.
    pub fn mode(&self) -> Result<PowerMode> {
        Ok(PowerMode::from_u8(self.tx(0x0D, 0x82, 4, &[0, 1, 0, 0])?.args()[2]))
    }

    pub fn state(&self) -> Result<BladeState> {
        let p = self.tx(0x0D, 0x82, 4, &[0, 1, 0, 0])?;
        let f = self.tx(0x0D, 0x81, 3, &[0, 1, 0])?;
        let c = self.tx(0x0D, 0x87, 3, &[0, 1, 0])?;
        let g = self.tx(0x0D, 0x87, 3, &[0, 2, 0])?;
        let b = self.tx(0x07, 0x92, 1, &[0])?;
        let k = self.tx(0x03, 0x83, 3, &[1, 5, 0])?;
        Ok(BladeState {
            mode: p.args()[2],
            manual_fan: p.args()[3] != 0,
            fan_rpm: f.args()[2] as u16 * 100,
            cpu_boost: c.args()[2],
            gpu_boost: g.args()[2],
            bho_enabled: b.args()[0] & 0x80 != 0,
            bho_threshold: b.args()[0] & 0x7F,
            kbd_brightness: k.args()[2],
        })
    }

    // First argument byte 01, as Synapse sends it (00 is accepted too).
    fn set_power(&self, zone: u8, mode: u8, manual: bool) -> Result<()> {
        self.tx(0x0D, 0x02, 4, &[1, zone, mode, manual as u8]).map(drop)
    }

    /// «Режим максимальной скорости вращения вентиляторов» (Custom mode):
    /// bit 0x02 of the 07/8F flags; Synapse read-modify-writes them.
    pub fn set_max_fan(&self, on: bool) -> Result<()> {
        let flags = self.tx(0x07, 0x8F, 1, &[0])?.args()[0];
        let flags = if on { flags | 0x02 } else { flags & !0x02 };
        self.tx(0x07, 0x0F, 1, &[flags]).map(drop)
    }


    /// Performance mode with its fan setting, the way Synapse sends it:
    /// both fan zones, and for Custom the CPU (0-3) and GPU (0-2) levels.
    /// `fan`: `None` = automatic, `Some(rpm)` = fixed (Balanced and Turbo only).
    /// `max_fan` applies to Custom only (Synapse allows it at CPU Усиление + GPU Высокая).
    pub fn set_profile(&self, mode: PowerMode, cpu: u8, gpu: u8, fan: Option<u16>, max_fan: bool) -> Result<()> {
        let m = mode as u8;
        if mode == PowerMode::Custom {
            self.set_power(1, m, false)?;
            self.tx(0x0D, 0x07, 3, &[1, 1, cpu.min(3)])?;
            self.tx(0x0D, 0x07, 3, &[1, 2, gpu.min(2)])?;
            self.set_power(2, m, false)?;
            return self.set_max_fan(max_fan && cpu >= 3 && gpu >= 2);
        }
        let fan = fan.filter(|_| mode.has_fan_control());
        for zone in [1u8, 2] {
            self.set_power(zone, m, fan.is_some())?;
            if let Some(r) = fan {
                self.tx(0x0D, 0x01, 3, &[0, zone, (r.clamp(BLADE_FAN_MIN, BLADE_FAN_MAX) / 100) as u8])?;
            }
        }
        Ok(())
    }

    /// Battery Health Optimizer: charge limit 50..=80 % in steps of 5.
    pub fn set_charge_limit(&self, enabled: bool, threshold: u8) -> Result<()> {
        // Synapse offers 50-100 %; the laptop accepts and reports up to 100.
        let t = (threshold.clamp(50, 100) / 5) * 5;
        self.tx(0x07, 0x12, 1, &[((enabled as u8) << 7) | t]).map(drop)
    }

    /// Fan speed of a zone (1 CPU side, 2 GPU side) in rpm, as the laptop reports it.
    /// Measured speed (0D/88). 0D/81 only returns the last speed that was set.
    pub fn fan_rpm(&self, zone: u8) -> Result<u16> {
        Ok(self.tx(0x0D, 0x88, 3, &[0, zone, 0])?.args()[2] as u16 * 100)
    }

    pub fn kbd_brightness(&self) -> Result<u8> {
        Ok(self.tx(0x03, 0x83, 3, &[1, 5, 0])?.args()[2])
    }

    /// Without regular traffic from a host program the keyboard backlight
    /// goes out after 5-10 s; any query keeps it on (Synapse polls all the time).
    pub fn keep_alive(&self) -> Result<()> {
        self.kbd_brightness().map(drop)
    }

    /// Device mode 00 (normal): the firmware carries out the Fn keys itself.
    /// Mode 03 (driver, set by Synapse) only reports them to the host.
    pub fn set_normal_mode(&self) -> Result<()> {
        self.tx(0x00, 0x04, 2, &[0, 0]).map(drop)
    }

    pub fn set_kbd_brightness(&self, v: u8) -> Result<()> {
        self.tx(0x03, 0x03, 3, &[1, 5, v]).map(drop)
    }

    /// Keyboard effect, as Synapse sets it (USB capture, 2026-12-17): a static
    /// colour is the legacy custom mode (03/0A [05 00]) with one 03/0B frame
    /// per key row; Synapse repeats the frame every 5 s (`hold_effect`). The
    /// LampArray interface is only given back to the firmware: while it is in
    /// host control the keyboard ignores every colour command and stays white.
    /// Host-drawn effects are streamed as frames by the tray.
    pub fn set_kbd_effect(&self, e: &Effect) -> Result<()> {
        self.release_lamps();
        if let Effect::Static(c) = *e {
            self.kbd_frame(&[c; KBD_CELLS])?;
            self.tx(0x03, 0x0A, 2, &[5, 0])?; // custom mode
            return self.kbd_frame(&[c; KBD_CELLS]);
        }
        if e.is_host() {
            return self.tx(0x03, 0x0A, 2, &[5, 0]).map(drop);
        }
        let (ds, args) = keyboard(e).unwrap_or((1, vec![0]));
        self.tx(0x03, 0x0A, ds, &args).map(drop)
    }

    /// Lighting back to the firmware on the Windows LampArray interface.
    fn release_lamps(&self) {
        if let Some(l) = &self.lamps {
            let mut buf = [0u8; LAMP_REPORT_LEN];
            buf[..2].copy_from_slice(&[LAMP_CONTROL, 1]);
            let _ = l.send_feature_report(&buf);
        }
    }

    /// One colour per matrix cell, row by row (KBD_ROWS x KBD_COLS); cells
    /// without a key are ignored by the keyboard.
    pub fn kbd_frame(&self, cells: &[Rgb]) -> Result<()> {
        for (row, chunk) in cells.chunks(KBD_COLS).take(KBD_ROWS).enumerate() {
            let mut args = vec![0xFF, row as u8, 0, (KBD_COLS - 1) as u8];
            for c in chunk {
                args.extend([c.0, c.1, c.2]);
            }
            args.resize(4 + 3 * KBD_COLS, 0);
            self.dev.send(&Report::new(BLADE_TID, 0x03, 0x0B, args.len() as u8, &args))?;
        }
        Ok(())
    }

    /// Repeated every few seconds. Not the colours alone: sleep or another
    /// program may take the keyboard out of custom mode or put the LampArray
    /// under host control, and then frames are ignored and the keys stay white.
    pub fn hold_effect(&self, e: &Effect) -> Result<()> {
        if matches!(e, Effect::Static(_)) || e.is_host() {
            return self.set_kbd_effect(e);
        }
        self.release_lamps();
        Ok(())
    }

    /// Lights off (custom mode, black frame).
    pub fn kbd_dark(&self) -> Result<()> {
        self.release_lamps();
        self.tx(0x03, 0x0A, 2, &[5, 0])?;
        self.kbd_frame(&[Rgb(0, 0, 0); KBD_CELLS])
    }

    pub fn kbd_effect(&self) -> Result<Option<Effect>> {
        Ok(parse_effect(self.tx(0x0F, 0x82, 9, &[1, LED_BACKLIGHT])?.args()))
    }
}

// ---------------------------------------------------- Mouse Dock Pro + mouse

pub const RELAY_WAIT: Duration = Duration::from_millis(35);
pub const DOCK_WAIT: Duration = Duration::from_millis(2);
const TID_RELAY: u8 = 0x1F;
const TID_DOCK: u8 = 0xFF;
const TID_DOCK_SYS: u8 = 0x3F;
/// The dock's LED strip. It accepts writes to LED 0 too, but always reports
/// brightness 0 for it.
const LED_DOCK: u8 = 0x0F;
/// Mouse writes go to LED 0 (all zones); brightness can only be read per zone.
const LED_LOGO: u8 = 0x04;

/// HyperPolling codes (via dock).
pub const POLL_RATES: [(u16, u8); 7] =
    [(125, 0x40), (250, 0x20), (500, 0x10), (1000, 0x08), (2000, 0x04), (4000, 0x02), (8000, 0x01)];

#[derive(Debug, Clone, Default)]
pub struct MouseState {
    pub battery_pct: u8,
    pub charging: bool,
    pub dpi: (u16, u16),
    /// Enabled DPI stages, (X, Y).
    pub stages: Vec<(u16, u16)>,
    pub active_stage: u8,
    pub poll_hz: u16,
    pub idle_s: u16,
    pub low_battery_pct: u8,
    pub free_spin: bool,
    pub scroll_accel: bool,
    pub smart_reel: bool,
    /// (asymmetric, distance 1-3).
    pub calibration: Option<(bool, u8)>,
}

pub struct Dock(pub Device);

impl Dock {
    pub fn open(api: &hidapi::HidApi) -> Option<Self> {
        Device::open(api, razer::PID_MOUSE_DOCK_PRO).map(Dock)
    }

    fn relay(&self, class: u8, id: u8, ds: u8, args: &[u8]) -> Result<Report> {
        self.0.transact(&Report::new(TID_RELAY, class, id, ds, args), RELAY_WAIT)
    }

    fn dock(&self, tid: u8, class: u8, id: u8, ds: u8, args: &[u8]) -> Result<Report> {
        self.0.transact(&Report::new(tid, class, id, ds, args), DOCK_WAIT)
    }

    /// PID of the mouse paired with the dock, linked or not.
    pub fn paired_mouse(&self) -> Result<Option<u16>> {
        let a = self.dock(TID_DOCK_SYS, 0x00, 0xBF, 0x1F, &[])?.args().to_vec();
        let pid = u16::from_be_bytes([a[2], a[3]]);
        Ok((a[0] >= 1 && pid != 0xFFFF && pid != 0).then_some(pid))
    }

    /// PID of the mouse in slot 1 if it is currently linked (awake).
    pub fn linked_mouse(&self) -> Result<Option<u16>> {
        let r = self.dock(TID_DOCK_SYS, 0x00, 0xBF, 0x1F, &[])?;
        let a = r.args();
        let pid = u16::from_be_bytes([a[2], a[3]]);
        Ok((a[0] >= 1 && a[1] == 1 && pid != 0xFFFF).then_some(pid))
    }

    pub fn mouse_battery(&self) -> Result<(u8, bool)> {
        let b = self.relay(0x07, 0x80, 2, &[])?.args()[1];
        let c = self.relay(0x07, 0x84, 2, &[])?.args()[1];
        Ok(((b as u32 * 100 / 255) as u8, c != 0))
    }

    pub fn mouse_state(&self) -> Result<MouseState> {
        let (battery_pct, charging) = self.mouse_battery()?;
        let d = self.relay(0x04, 0x85, 7, &[1])?;
        let a = d.args();
        let dpi = (u16::from_be_bytes([a[1], a[2]]), u16::from_be_bytes([a[3], a[4]]));
        let s = self.relay(0x04, 0x86, 0x26, &[1])?;
        let a = s.args();
        let active_stage = a[1];
        let count = (a[2] as usize).min(5);
        let stages = (0..count)
            .map(|i| {
                let rec = &a[3 + i * 7..10 + i * 7];
                (u16::from_be_bytes([rec[1], rec[2]]), u16::from_be_bytes([rec[3], rec[4]]))
            })
            .collect();
        let code = self.relay(0x00, 0xC0, 2, &[1])?.args()[1];
        let poll_hz = POLL_RATES.iter().find(|p| p.1 == code).map_or(0, |p| p.0);
        let i = self.relay(0x07, 0x83, 2, &[])?;
        let idle_s = u16::from_be_bytes([i.args()[0], i.args()[1]]);
        let low = self.relay(0x07, 0x81, 1, &[])?;
        let low_battery_pct = (low.args()[0] as f32 * 100.0 / 255.0).round() as u8;
        let wheel = |id| Ok(self.relay(0x02, id, 2, &[1, 0])?.args()[1] != 0);
        Ok(MouseState {
            battery_pct, charging, dpi, stages, active_stage, poll_hz, idle_s, low_battery_pct,
            free_spin: wheel(0x94)?,
            scroll_accel: wheel(0x96)?,
            smart_reel: wheel(0x97)?,
            calibration: self.calibration().ok(),
        })
    }

    /// DPI stages (1..=5 values, 100..=30000) and the active one (1-based).
    /// DPI stages (1..=5 of (X, Y), 100..=30000) and the active one (1-based).
    pub fn set_dpi_stages(&self, stages: &[(u16, u16)], active: u8) -> Result<()> {
        let n = stages.len().clamp(1, 5);
        let active = active.clamp(1, n as u8);
        let mut args = vec![1, active, n as u8];
        for (i, &(x, y)) in stages[..n].iter().enumerate() {
            let (x, y) = (x.clamp(100, 30000).to_be_bytes(), y.clamp(100, 30000).to_be_bytes());
            args.extend([i as u8 + 1, x[0], x[1], y[0], y[1], 0, 0]);
        }
        self.relay(0x04, 0x06, 0x26, &args)?;
        // Also set the current DPI so the change is immediate.
        let (x, y) = stages[active as usize - 1];
        let (x, y) = (x.clamp(100, 30000).to_be_bytes(), y.clamp(100, 30000).to_be_bytes());
        self.relay(0x04, 0x05, 7, &[1, x[0], x[1], y[0], y[1], 0, 0]).map(drop)
    }

    pub fn set_poll_rate(&self, hz: u16) -> Result<()> {
        let code = POLL_RATES.iter().find(|p| p.0 == hz).map_or(0x08, |p| p.1);
        self.relay(0x00, 0x40, 2, &[1, code]).map(drop)
    }

    pub fn set_idle(&self, seconds: u16) -> Result<()> {
        let s = seconds.clamp(60, 900).to_be_bytes();
        self.relay(0x07, 0x03, 2, &s).map(drop)
    }

    /// Percentage at which the mouse reports a low battery.
    pub fn set_low_battery(&self, pct: u8) -> Result<()> {
        // As Synapse sends it: over the relay, 5-100 % rounded (50 % = 0x80).
        let raw = ((pct.clamp(5, 100) as f32 * 2.55).round() as u32).min(255) as u8;
        self.relay(0x07, 0x01, 1, &[raw]).map(drop)
    }

    pub fn set_free_spin(&self, on: bool) -> Result<()> {
        self.relay(0x02, 0x14, 2, &[1, on as u8]).map(drop)
    }

    pub fn set_scroll_accel(&self, on: bool) -> Result<()> {
        self.relay(0x02, 0x16, 2, &[1, on as u8]).map(drop)
    }

    pub fn set_smart_reel(&self, on: bool) -> Result<()> {
        self.relay(0x02, 0x17, 2, &[1, on as u8]).map(drop)
    }

    /// «ОТМЕНИТЬ СОПРЯЖЕНИЕ» (00/42, PR #2807).
    pub fn unpair(&self, pid: u16) -> Result<()> {
        let [h, l] = pid.to_be_bytes();
        self.dock(TID_DOCK_SYS, 0x00, 0x42, 2, &[h, l]).map(drop)
    }

    /// Start a ~10 s scan for nearby mice, as Synapse does (over the relay);
    /// results arrive as input reports (see `scan_results`). The paired mouse
    /// drops off meanwhile and reconnects by itself afterwards.
    pub fn start_scan(&self) -> Result<()> {
        self.relay(0x00, 0x46, 1, &[1]).map(drop)
    }

    /// Pair with a mouse found by the scan (sequence from OpenRazer PR #2807).
    pub fn pair(&self, pid: u16) -> Result<()> {
        let [h, l] = pid.to_be_bytes();
        let send = |tid: u8, id: u8, ds: u8, args: &[u8]| {
            self.0.transact(&Report::new(tid, 0x00, id, ds, args), DOCK_WAIT).map(drop)
        };
        let _ = send(TID_RELAY, 0x46, 1, &[1]);
        let _ = send(TID_RELAY, 0x46, 1, &[1]);
        let _ = send(TID_RELAY, 0x41, 3, &[1, h, l]);
        // Keep the dock in pairing mode until it reports success.
        for _ in 0..33 {
            sleep(Duration::from_millis(30));
            if self.dock(TID_DOCK, 0x00, 0x86, 3, &[0, 0, 0]).is_ok() {
                break;
            }
        }
        send(TID_RELAY, 0xB9, 1, &[0])
    }

    /// «Интеллектуальное отслеживание» (class 0B, from a USB capture of Synapse).
    /// `distance` 1-3; asymmetric lift-off 2-26 and landing 1-25 (sent minus one).
    pub fn set_calibration(&self, asymmetric: bool, distance: u8, lift_off: u8, landing: u8) -> Result<()> {
        self.relay(0x0B, 0x03, 3, &[0, 4, 1])?;
        if asymmetric {
            self.relay(0x0B, 0x0B, 4, &[0, 4, 4, 0])?;
            let (lift, land) = (lift_off.clamp(2, 26), landing.clamp(1, 25));
            let land = land.min(lift - 1);
            self.relay(0x0B, 0x05, 10, &[0, 4, lift - 1, land - 1]).map(drop)
        } else {
            self.relay(0x0B, 0x0B, 4, &[0, 4, 1, distance.clamp(1, 3) - 1]).map(drop)
        }
    }

    /// (asymmetric, distance 1-3) as stored in the mouse. Lift-off and landing
    /// cannot be read back (0B/85 always answers the same), so they come from
    /// the saved settings.
    pub fn calibration(&self) -> Result<(bool, u8)> {
        let m = self.relay(0x0B, 0x8B, 4, &[0, 4])?.args().to_vec();
        Ok((m[2] == 4, m[3].min(2) + 1))
    }

    pub fn mouse_effect(&self) -> Result<Option<Effect>> {
        Ok(parse_effect(self.relay(0x0F, 0x82, 9, &[1, LED_LOGO])?.args()))
    }

    pub fn dock_effect(&self) -> Result<Option<Effect>> {
        Ok(parse_effect(self.dock(TID_DOCK, 0x0F, 0x82, 9, &[1, LED_DOCK])?.args()))
    }

    /// Current DPI (X).
    pub fn mouse_dpi(&self) -> Result<u16> {
        let r = self.relay(0x04, 0x85, 7, &[0])?;
        Ok(u16::from_be_bytes([r.args()[1], r.args()[2]]))
    }

    pub fn mouse_brightness(&self) -> Result<u8> {
        Ok(self.relay(0x0F, 0x84, 3, &[1, LED_LOGO, 0])?.args()[2])
    }

    /// After brightness 0 the mouse stays dark until its effect is sent
    /// again, so a non-zero brightness re-sends the current firmware effect.
    pub fn set_mouse_brightness(&self, v: u8) -> Result<()> {
        self.relay(0x0F, 0x04, 3, &[1, 0, v])?;
        if v > 0 {
            if self.relay(0x0F, 0x82, 9, &[0, LED_LOGO])?.args()[2] == CUSTOM_MODE[2] {
                return self.relay(0x0F, 0x02, 6, &CUSTOM_MODE).map(drop);
            }
            if let Ok(Some(e)) = self.mouse_effect() {
                if let Some((ds, args)) = extended(0, &e) {
                    self.relay(0x0F, 0x02, ds, &args)?;
                }
            }
        }
        Ok(())
    }

    pub fn dock_brightness(&self) -> Result<u8> {
        Ok(self.dock(TID_DOCK, 0x0F, 0x84, 3, &[1, LED_DOCK, 0])?.args()[2])
    }

    pub fn set_dock_brightness(&self, v: u8) -> Result<()> {
        self.dock(TID_DOCK, 0x0F, 0x04, 3, &[1, LED_DOCK, v]).map(drop)
    }

    /// Firmware effect, or custom-frame mode for a host-drawn one.
    pub fn set_mouse_effect(&self, e: &Effect, brightness: u8) -> Result<()> {
        self.relay(0x0F, 0x04, 3, &[1, 0, brightness])?;
        match extended(0, e) {
            Some((ds, args)) => self.relay(0x0F, 0x02, ds, &args).map(drop),
            None => self.relay(0x0F, 0x02, 6, &CUSTOM_MODE).map(drop),
        }
    }

    /// Hand the lighting of mouse and dock to the host while the mouse
    /// charges, as Synapse does: driver mode keeps the mouse's own fast
    /// blinking away. Sends only what is not set yet.
    pub fn host_lighting(&self) -> Result<()> {
        if self.relay(0x00, 0x84, 2, &[])?.args()[0] != 3 {
            self.relay(0x00, 0x04, 2, &[3, 0])?;
        }
        if self.relay(0x0F, 0x82, 9, &[0, LED_LOGO])?.args()[2] != CUSTOM_MODE[2] {
            self.relay(0x0F, 0x02, 6, &CUSTOM_MODE)?;
        }
        if self.dock(TID_DOCK, 0x0F, 0x82, 9, &[0, LED_DOCK])?.args()[2] != CUSTOM_MODE[2] {
            self.dock(TID_DOCK, 0x0F, 0x02, 6, &CUSTOM_MODE)?;
        }
        Ok(())
    }

    /// Device mode 00: the mouse works on its own.
    pub fn mouse_normal_mode(&self) -> Result<()> {
        self.relay(0x00, 0x04, 2, &[0, 0]).map(drop)
    }

    pub fn mouse_frame(&self, colors: &[Rgb]) -> Result<()> {
        let (ds, args) = frame_args(colors);
        self.relay(0x0F, 0x03, ds, &args).map(drop)
    }

    pub fn set_dock_effect(&self, e: &Effect, brightness: u8) -> Result<()> {
        self.dock(TID_DOCK, 0x00, 0x04, 2, &[0, 0])?; // device mode: normal
        self.set_dock_brightness(brightness)?;
        // The dock runs its wave the other way round.
        let e = match *e {
            Effect::Wave { forward } => Effect::Wave { forward: !forward },
            e => e,
        };
        let Some((ds, args)) = extended(LED_DOCK, &e) else {
            return self.dock(TID_DOCK, 0x0F, 0x02, 6, &CUSTOM_MODE).map(drop);
        };
        self.dock(TID_DOCK, 0x0F, 0x02, ds, &args)?;
        if let Effect::Static(_) = e {
            // Dock quirk: a single static command may leave the previous colour.
            self.dock(TID_DOCK, 0x0F, 0x02, ds, &args)?;
        }
        Ok(())
    }

    pub fn dock_frame(&self, colors: &[Rgb]) -> Result<()> {
        let (ds, args) = frame_args(colors);
        self.dock(TID_DOCK, 0x0F, 0x03, ds, &args).map(drop)
    }
}

// ---------------------------------------------------------------- Cooling pad

pub const PAD_WAIT: Duration = Duration::from_millis(5);
pub const PAD_FAN_MIN: u16 = 500;
pub const PAD_FAN_MAX: u16 = 3200;

pub struct CoolingPad(pub Device);

impl CoolingPad {
    pub fn open(api: &hidapi::HidApi) -> Option<Self> {
        Device::open(api, razer::PID_COOLING_PAD).map(CoolingPad)
    }

    fn tx(&self, tid: u8, class: u8, id: u8, ds: u8, args: &[u8]) -> Result<Report> {
        let r = self.0.transact(&Report::new(tid, class, id, ds, args), PAD_WAIT);
        sleep(Duration::from_millis(20));
        r
    }

    /// Current fan speed. A pad that is switched off stays on USB, accepts
    /// every command and answers 0 here, whatever speed it was given.
    pub fn fan_speed(&self) -> Result<u16> {
        Ok(self.tx(0x02, 0x0D, 0x81, 3, &[1, 5, 0])?.args()[2] as u16 * 50)
    }

    /// `None` / 0 = fan off, otherwise 500..=3200 rpm in 50 rpm steps.
    pub fn set_fan(&self, rpm: Option<u16>) -> Result<()> {
        match rpm {
            Some(r) if r > 0 => {
                let r = r.clamp(PAD_FAN_MIN, PAD_FAN_MAX);
                self.tx(0x02, 0x0D, 0x01, 3, &[1, 5, (r / 50) as u8, 0]).map(drop)
            }
            _ => self.tx(0x02, 0x0D, 0x10, 3, &[0, 6, 0, 0]).map(drop),
        }
    }

    pub fn effect(&self) -> Result<Option<Effect>> {
        Ok(parse_effect(self.tx(0x1F, 0x0F, 0x82, 9, &[1, 0])?.args()))
    }

    pub fn brightness(&self) -> Result<u8> {
        Ok(self.tx(0x1F, 0x0F, 0x84, 3, &[1, 0, 0])?.args()[2])
    }

    pub fn set_brightness(&self, v: u8) -> Result<()> {
        self.tx(0x1F, 0x0F, 0x04, 3, &[1, 0, v]).map(drop)
    }

    pub fn set_effect(&self, e: &Effect, brightness: u8) -> Result<()> {
        self.set_brightness(brightness)?;
        match extended(0, e) {
            Some((ds, args)) => self.tx(0x1F, 0x0F, 0x02, ds, &args).map(drop),
            None => self.tx(0x1F, 0x0F, 0x02, 6, &CUSTOM_MODE).map(drop),
        }
    }

    /// Frames are streamed, so no pause after them (unlike settings).
    pub fn frame(&self, colors: &[Rgb]) -> Result<()> {
        let (ds, args) = frame_args(colors);
        self.0.transact(&Report::new(0x1F, 0x0F, 0x03, ds, &args), PAD_WAIT).map(drop)
    }
}

/// Mice found by `Dock::start_scan`: the dock reports them on its second
/// interface as `05 37 flags count pidH pidL ...`. Reads for `secs` seconds.
pub fn scan_results(api: &hidapi::HidApi, secs: u64) -> Vec<u16> {
    let devs: Vec<hidapi::HidDevice> = api
        .device_list()
        .filter(|d| d.vendor_id() == razer::VID_RAZER && d.product_id() == razer::PID_MOUSE_DOCK_PRO && d.interface_number() == 1)
        .filter_map(|d| d.open_device(api).ok())
        .collect();
    let mut found = Vec::new();
    let end = std::time::Instant::now() + Duration::from_secs(secs);
    let mut buf = [0u8; 64];
    while std::time::Instant::now() < end {
        for d in &devs {
            if let Ok(n) = d.read_timeout(&mut buf, 50) {
                // 05 37 status(1 start, 2 end) count, then pidH pidL edH edL per mouse.
                if n >= 4 && buf[0] == 0x05 && buf[1] == 0x37 {
                    let count = buf[3] as usize;
                    for i in 0..count {
                        let at = 4 + i * 4;
                        if at + 1 >= n {
                            break;
                        }
                        let pid = u16::from_be_bytes([buf[at], buf[at + 1]]);
                        if pid != 0 && pid != 0xFFFF && !found.contains(&pid) {
                            found.push(pid);
                        }
                    }
                    if buf[2] == 2 {
                        return found;
                    }
                }
            }
        }
    }
    found
}

/// Product names for the pairing list.
pub fn mouse_name(pid: u16) -> String {
    match pid {
        0x00AA | 0x00AB | 0x00AC => "Razer Basilisk V3 Pro".into(),
        0x00CC | 0x00CD => "Razer Basilisk V3 Pro 35K".into(),
        _ => format!("Мышь Razer ({pid:04X})"),
    }
}
