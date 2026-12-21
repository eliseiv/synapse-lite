#![windows_subsystem = "windows"]
//! Synapse Lite: `synapse-lite.exe` runs the tray; `--ui` opens the settings
//! window as a short-lived separate process (freed completely when closed).
mod autostart;
mod hook;
mod ipc;
mod osd;
mod render;
mod sensor_setup;
mod system;
mod tray;
mod ui;
mod widgets;

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Returns false if another process already holds the named mutex.
fn single_instance(name: &str) -> bool {
    let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, n.as_ptr());
        // Handle intentionally leaked: held for the process lifetime.
        !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// True if some process holds the named mutex (without taking it).
pub fn single_instance_taken(name: &str) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    let n: Vec<u16> = name.encode_utf16().chain([0]).collect();
    unsafe {
        let h = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, n.as_ptr());
        if h.is_null() {
            return false;
        }
        CloseHandle(h);
        true
    }
}

/// Background features (fan curve, game mode) live in the tray process, so the
/// settings window makes sure it is running.
pub fn ensure_tray() {
    // Screenshot runs of the window alone (SYNAPSE_LITE_NO_TRAY) leave the devices alone.
    if std::env::var_os("SYNAPSE_LITE_NO_TRAY").is_some() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--tray").spawn();
    }
}

/// The program icon at `size` pixels, as RGBA.
pub fn icon_rgba(size: u32) -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png")).expect("icon");
    let img = img.resize_exact(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
    (img.into_raw(), size, size)
}

pub fn open_settings() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--ui").spawn();
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--cmd") {
        std::process::exit(ipc::client());
    }
    if std::env::args().nth(1).as_deref() == Some("--osd") {
        if single_instance("Local\\SynapseLite.OSD") {
            osd::run();
        }
        return;
    }
    if std::env::args().any(|a| a == "--ui") {
        // SYNAPSE_LITE_INSTANCE: a separate window for test runs beside the real one.
        let tag = std::env::var("SYNAPSE_LITE_INSTANCE").unwrap_or_default();
        if single_instance(&format!("Local\\SynapseLite.UI{tag}")) {
            ui::run();
        }
    } else if single_instance("Local\\SynapseLite.Tray") {
        tray::run();
    } else if !std::env::args().any(|a| a == "--tray") {
        // Already running in the tray: launching the exe again opens settings.
        open_settings();
    }
}
