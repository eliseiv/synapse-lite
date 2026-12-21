//! Diagnostic: does the running tray turn mouse button 5 into its assignment?
//! Sends a synthetic X2 click and watches the keyboard for 1 s.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static SEEN: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn kb(code: i32, w: usize, l: isize) -> isize {
    if code >= 0 {
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        if w as u32 == WM_KEYDOWN {
            SEEN.store(k.vkCode, Relaxed);
            println!("key down vk={:#04X} extra={:#X}", k.vkCode, k.dwExtraInfo);
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
}

fn main() {
    unsafe {
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb), std::ptr::null_mut(), 0);
        let m = |f: u32| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 2, dwFlags: f, time: 0, dwExtraInfo: 0 } } };
        let v = [m(MOUSEEVENTF_XDOWN), m(MOUSEEVENTF_XUP)];
        SendInput(2, v.as_ptr(), size_of::<INPUT>() as i32);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
        let mut msg: MSG = std::mem::zeroed();
        while std::time::Instant::now() < end {
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {}
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        UnhookWindowsHookEx(h);
        println!("result: {}", match SEEN.load(Relaxed) { 0 => "no key".into(), v => format!("vk {v:#04X}") });
    }
}
