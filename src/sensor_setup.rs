//! Lets the settings window install the CPU temperature service (with UAC).
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn shell(verb: &str, target: &str, args: &str, show: i32) -> bool {
    let (v, t, a) = (wide(verb), wide(target), wide(args));
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), t.as_ptr(), a.as_ptr(), std::ptr::null(), show)
    };
    r as isize > 32
}

pub fn shell_open(uri: &str) {
    shell("open", uri, "", SW_SHOWNORMAL);
}

pub fn driver_installed() -> bool {
    std::path::Path::new(r"C:\Program Files\PawnIO\PawnIOLib.dll").exists()
}

pub fn install_service() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("synapse-sensor.exe");
    if !exe.exists() {
        return Err("рядом с программой нет synapse-sensor.exe".into());
    }
    if shell("runas", &exe.to_string_lossy(), "install", SW_HIDE) {
        Ok("Устанавливаю датчик CPU, температура появится через несколько секунд".into())
    } else {
        Err("установка датчика отменена".into())
    }
}

/// NVIDIA Control Panel (a Store app on current drivers, nvcplui.exe on old ones).
pub fn open_nvidia_panel() {
    let old = r"C:\Program Files\NVIDIA Corporation\Control Panel Client\nvcplui.exe";
    if std::path::Path::new(old).exists() {
        shell("open", old, "", SW_SHOWNORMAL);
    } else {
        shell("open", "shell:AppsFolder\\NVIDIACorp.NVIDIAControlPanel_56jybvy8sckqj!NVIDIACorp.NVIDIAControlPanel", "", SW_SHOWNORMAL);
    }
}

/// Windows' touchpad on/off shortcut (Ctrl + Win + F24), the same FN + T sends.
pub fn toggle_touchpad() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    };
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    };
    let v = [key(0x11, false), key(0x5B, false), key(0x87, false), key(0x87, true), key(0x5B, true), key(0x11, true)];
    unsafe { SendInput(v.len() as u32, v.as_ptr(), size_of::<INPUT>() as i32) };
}
