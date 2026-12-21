//! Windows notifications used by the tray: display on/off, power source,
//! sleep and shutdown, user idle time.
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING, PowerRegisterSuspendResumeNotification,
    PowerSettingRegisterNotification,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DEVICE_NOTIFY_CALLBACK, DefWindowProcW, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, RegisterClassW, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
};

/// Milliseconds since the last keyboard or mouse input in this session.
pub fn idle_ms() -> u32 {
    let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut li) } == 0 {
        return 0;
    }
    unsafe { GetTickCount() }.wrapping_sub(li.dwTime)
}

/// Sleep and display events with a time stamp, in `power.log` beside the
/// settings: nothing can be watched live while the laptop goes to sleep.
pub fn power_log(text: &str) {
    use std::io::Write;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let path = synapse_lite::config::dir().join("power.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("old.log"));
    }
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(
            f,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {text}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        );
    }
}

pub enum PowerEvent {
    Display(bool),
    /// Mains (true) or battery.
    Source(bool),
    /// Sleep or shutdown is about to happen; the handler may block briefly.
    Down,
    Resume,
}

type PowerFn = Box<dyn Fn(PowerEvent) + Send + Sync>;
static ON_POWER: OnceLock<PowerFn> = OnceLock::new();

fn emit(e: PowerEvent) {
    if let Some(f) = ON_POWER.get() {
        f(e);
    }
}

unsafe extern "system" fn power(_: *const core::ffi::c_void, kind: u32, data: *const core::ffi::c_void) -> u32 {
    match kind {
        PBT_POWERSETTINGCHANGE if !data.is_null() => {
            let s = unsafe { &*(data as *const POWERBROADCAST_SETTING) };
            if s.PowerSetting.data1 == GUID_ACDC_POWER_SOURCE.data1 {
                emit(PowerEvent::Source(s.Data[0] == 0)); // 0 mains, 1 battery, 2 UPS
            } else {
                emit(PowerEvent::Display(s.Data[0] != 0)); // 0 off, 1 on, 2 dimmed
            }
        }
        PBT_APMSUSPEND => emit(PowerEvent::Down),
        PBT_APMRESUMEAUTOMATIC => emit(PowerEvent::Resume),
        _ => {}
    }
    0
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if w != 0 {
                emit(PowerEvent::Down); // the session really ends
            }
            0
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

/// Report display on/off, sleep, resume and shutdown. Call once, on the thread
/// that pumps messages (shutdown arrives as a window message).
pub fn watch_power(f: impl Fn(PowerEvent) + Send + Sync + 'static) {
    if ON_POWER.set(Box::new(f)).is_err() {
        return;
    }
    // Both registrations live as long as the process, so the parameters must too.
    let p: &'static DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(power),
        Context: std::ptr::null_mut(),
    }));
    let mut handle = std::ptr::null_mut();
    unsafe {
        PowerSettingRegisterNotification(
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_CALLBACK,
            p as *const _ as _,
            &mut handle,
        );
        PowerSettingRegisterNotification(
            &GUID_ACDC_POWER_SOURCE,
            DEVICE_NOTIFY_CALLBACK,
            p as *const _ as _,
            &mut handle,
        );
        PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK, p as *const _ as _, &mut handle);

        // WM_ENDSESSION only reaches top-level windows (not message-only ones).
        let class: Vec<u16> = "SynapseLite.Session\0".encode_utf16().collect();
        let inst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0,
            std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null(),
        );
    }
}
