//! Laptop panel through the Windows display API: resolution, refresh rates,
//! and which graphics adapter drives it.
use windows_sys::Win32::Graphics::Gdi::{
    CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
    DISPLAY_DEVICE_ATTACHED_TO_DESKTOP, DISPLAY_DEVICE_PRIMARY_DEVICE, DISPLAY_DEVICEW,
    DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW,
    EnumDisplaySettingsW,
};

/// Monitor id of the Blade 16 (2024) panel, from Synapse's device module.
const PANEL_ID: &str = "AUO31EB";

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    /// GDI device name, e.g. `\\.\DISPLAY1`.
    device: Vec<u16>,
    /// Adapter name, e.g. "NVIDIA GeForce RTX 4080 Laptop GPU".
    pub adapter: String,
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// Refresh rates offered at the current resolution, ascending.
    pub rates: Vec<u32>,
}

fn text(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

fn devmode() -> DEVMODEW {
    let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
    m.dmSize = size_of::<DEVMODEW>() as u16;
    m
}

/// The laptop's own screen; falls back to the primary display.
pub fn panel() -> Option<Panel> {
    let mut found: Option<(DISPLAY_DEVICEW, bool)> = None;
    for i in 0.. {
        let mut a: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        a.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut a, 0) } == 0 {
            break;
        }
        if a.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
            continue;
        }
        let mut mon: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        mon.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        let internal = unsafe { EnumDisplayDevicesW(a.DeviceName.as_ptr(), 0, &mut mon, 0) } != 0
            && text(&mon.DeviceID).contains(PANEL_ID);
        let primary = a.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0;
        if internal || (primary && found.is_none()) {
            found = Some((a, internal));
            if internal {
                break;
            }
        }
    }
    let (a, _) = found?;
    let device = a.DeviceName.to_vec();
    let mut cur = devmode();
    if unsafe { EnumDisplaySettingsW(device.as_ptr(), ENUM_CURRENT_SETTINGS, &mut cur) } == 0 {
        return None;
    }
    let mut rates = Vec::new();
    for i in 0.. {
        let mut m = devmode();
        if unsafe { EnumDisplaySettingsW(device.as_ptr(), i, &mut m) } == 0 {
            break;
        }
        let same = m.dmPelsWidth == cur.dmPelsWidth && m.dmPelsHeight == cur.dmPelsHeight;
        if same && m.dmDisplayFrequency > 1 && !rates.contains(&m.dmDisplayFrequency) {
            rates.push(m.dmDisplayFrequency);
        }
    }
    rates.sort_unstable();
    Some(Panel {
        device,
        adapter: text(&a.DeviceString),
        width: cur.dmPelsWidth,
        height: cur.dmPelsHeight,
        hz: cur.dmDisplayFrequency,
        rates,
    })
}

impl Panel {
    pub fn set_hz(&self, hz: u32) -> Result<(), String> {
        let mut m = devmode();
        m.dmPelsWidth = self.width;
        m.dmPelsHeight = self.height;
        m.dmDisplayFrequency = hz;
        m.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
        let r = unsafe {
            ChangeDisplaySettingsExW(self.device.as_ptr(), &m, std::ptr::null_mut(), CDS_UPDATEREGISTRY, std::ptr::null())
        };
        if r == DISP_CHANGE_SUCCESSFUL { Ok(()) } else { Err(format!("Windows отказал ({r})")) }
    }

    /// The rate used on battery: 60 Hz, or the closest one offered.
    pub fn battery_hz(&self) -> Option<u32> {
        self.rates.iter().copied().min_by_key(|r| r.abs_diff(60))
    }

    /// True when the discrete GPU drives the panel ("Только выделенный ГП").
    pub fn discrete_only(&self) -> bool {
        self.adapter.to_uppercase().contains("NVIDIA")
    }
}

/// Battery charge in percent (255 when unknown).
pub fn battery_percent() -> u8 {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 { 255 } else { s.BatteryLifePercent }
}
