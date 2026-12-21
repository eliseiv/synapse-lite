//! One low-level keyboard hook for everything the НАСТРОЙКА tab does:
//! game mode, key assignments (standard and Fn layer), multimedia F-keys and
//! Snap Tap. It exists only while one of them is on. Lives on the tray's
//! message-pumping thread.
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use synapse_lite::config::GameCfg;
use synapse_lite::keys::{Action, KeysCfg, Layer, MouseAction, MouseButton, MouseMap, hypershift_source, media_pair};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT,
    SendInput, VK_F4, VK_LWIN, VK_RWIN, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetForegroundWindow, GetWindowRect, HHOOK, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN,
    MSLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

/// Marks input we inject ourselves, so the hook lets it through.
const TAG: usize = 0x5359_4E4C; // "SYNL"

#[derive(Default)]
struct State {
    game: GameCfg,
    keys: KeysCfg,
    /// Keys whose press was replaced: what to finish on release.
    held: HashMap<u16, Action>,
    /// Physically pressed keys (for Snap Tap).
    down: HashSet<u16>,
    /// Snap Tap keys we released on the user's behalf while still held.
    suppressed: HashSet<u16>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

#[derive(Default)]
struct MouseState {
    remap: Vec<MouseMap>,
    /// A button assigned «Razer Hypershift» is held.
    hyper: bool,
    /// Buttons whose press was replaced: what to finish on release.
    held: HashMap<u8, Action>,
}

static MOUSE: Mutex<Option<MouseState>> = Mutex::new(None);

#[derive(Default)]
pub struct Hook(Option<HHOOK>, Option<HHOOK>);

impl Hook {
    pub fn set(&mut self, game: GameCfg, keys: KeysCfg, mouse: Vec<MouseMap>) {
        let want_mouse = !mouse.is_empty();
        if let Ok(mut m) = MOUSE.lock() {
            m.get_or_insert_with(MouseState::default).remap = mouse;
        }
        if !want_mouse {
            if let Some(h) = self.1.take() {
                unsafe { UnhookWindowsHookEx(h) };
            }
        } else if self.1.is_none() {
            let h = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), std::ptr::null_mut(), 0) };
            self.1 = (!h.is_null()).then_some(h);
        }
        let needed = game.enabled
            || keys.media_primary
            || !keys.remap.is_empty()
            || (keys.snap_tap.enabled && !keys.snap_tap.pairs.is_empty());
        if let Ok(mut s) = STATE.lock() {
            let st = s.get_or_insert_with(State::default);
            st.game = game;
            st.keys = keys;
        }
        if !needed {
            if let Some(h) = self.0.take() {
                unsafe { UnhookWindowsHookEx(h) };
            }
        } else if self.0.is_none() {
            let h = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc_), std::ptr::null_mut(), 0) };
            self.0 = (!h.is_null()).then_some(h);
        }
    }
}

unsafe extern "system" fn proc_(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != TAG {
            let down = w as u32 == WM_KEYDOWN || w as u32 == WM_SYSKEYDOWN;
            let alt = k.flags & LLKHF_ALTDOWN != 0;
            // try_lock: never block the system's input queue.
            if let Ok(mut s) = STATE.try_lock() {
                if let Some(st) = s.as_mut() {
                    if st.handle(k.vkCode as u16, down, alt) {
                        return 1;
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
}

unsafe extern "system" fn mouse_proc(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        if m.dwExtraInfo != TAG {
            let hi = (m.mouseData >> 16) as u16;
            let wheel = hi as i16;
            // (button, pressed); wheel notches are a press and a release at once.
            let ev = match w as u32 {
                0x201 => Some((MouseButton::Left, Some(true))),
                0x202 => Some((MouseButton::Left, Some(false))),
                0x204 => Some((MouseButton::Right, Some(true))),
                0x205 => Some((MouseButton::Right, Some(false))),
                0x207 => Some((MouseButton::Middle, Some(true))),
                0x208 => Some((MouseButton::Middle, Some(false))),
                0x20B | 0x20C => {
                    let b = if hi == 1 { MouseButton::Back } else { MouseButton::Forward };
                    Some((b, Some(w as u32 == 0x20B)))
                }
                0x20A => Some((if wheel > 0 { MouseButton::WheelUp } else { MouseButton::WheelDown }, None)),
                0x20E => Some((if wheel > 0 { MouseButton::TiltRight } else { MouseButton::TiltLeft }, None)),
                _ => None,
            };
            if let (Some((b, down)), Ok(mut st)) = (ev, MOUSE.try_lock()) {
                if let Some(st) = st.as_mut() {
                    if st.handle(b, down) {
                        return 1;
                    }
                }
            }
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, w, l) }
}

impl MouseState {
    /// `down: None` = wheel notch. True when the original event is swallowed.
    fn handle(&mut self, b: MouseButton, down: Option<bool>) -> bool {
        let id = b as u8;
        if down == Some(false) {
            return match self.held.remove(&id) {
                Some(Action::Hypershift) => {
                    self.hyper = false;
                    true
                }
                Some(a) => {
                    run(&a, false);
                    true
                }
                None => false,
            };
        }
        let layer = if self.hyper { Layer::Hypershift } else { Layer::Standard };
        let Some(a) = self.remap.iter().find(|m| m.layer == layer && m.button == b).map(|m| m.action.clone()) else {
            return false;
        };
        match (down, &a) {
            (Some(true), Action::Hypershift) => self.hyper = true,
            (Some(true), _) => run(&a, true),
            (None, _) => {
                run(&a, true);
                run(&a, false);
                return true;
            }
            _ => {}
        }
        self.held.insert(id, a);
        true
    }
}

impl State {
    /// True when the original key event must be swallowed.
    fn handle(&mut self, vk: u16, down: bool, alt: bool) -> bool {
        if down {
            self.down.insert(vk);
        } else {
            self.down.remove(&vk);
        }

        // Game mode.
        let g = self.game;
        if g.enabled && (!g.in_game_only || game_in_front()) {
            let blocked = ((vk == VK_LWIN || vk == VK_RWIN) && g.block_win)
                || (alt && vk == VK_TAB && g.block_alt_tab)
                || (alt && vk == VK_F4 && g.block_alt_f4);
            if blocked {
                return true;
            }
        }

        // A replaced key: repeat / finish what its press started.
        if let Some(a) = self.held.get(&vk).cloned() {
            if down {
                if let Action::Key { .. } = a {
                    run(&a, true); // auto-repeat
                }
            } else {
                self.held.remove(&vk);
                run(&a, false);
            }
            return true;
        }

        if down {
            if let Some(a) = self.action_for(vk) {
                run(&a, true);
                self.held.insert(vk, a);
                return true;
            }
        }

        self.snap_tap(vk, down)
    }

    fn action_for(&self, vk: u16) -> Option<Action> {
        let (layer, key) = match hypershift_source(vk) {
            Some(src) => (Layer::Hypershift, src),
            None => (Layer::Standard, vk),
        };
        if let Some(a) = self.keys.get(layer, key) {
            return Some(a.clone());
        }
        if !self.keys.media_primary {
            return None;
        }
        // «Мультимедийные клавиши»: F1-F12 and their Fn functions swap places.
        match layer {
            Layer::Standard => media_pair(key).map(Action::key),
            Layer::Hypershift => media_pair(key).map(|_| Action::key(key)),
        }
    }

    /// Last pressed key of a pair wins; the other is released, and pressed
    /// again if it is still held when the winner is let go.
    fn snap_tap(&mut self, vk: u16, down: bool) -> bool {
        let st = &self.keys.snap_tap;
        if !st.enabled {
            return false;
        }
        let Some(other) = st.pairs.iter().find_map(|&(a, b)| {
            if a == vk { Some(b) } else if b == vk { Some(a) } else { None }
        }) else {
            return false;
        };
        if self.suppressed.contains(&vk) {
            // Already released for the user; keep it quiet until it really goes up.
            if !down {
                self.suppressed.remove(&vk);
            }
            return true;
        }
        if down && self.down.contains(&other) && !self.suppressed.contains(&other) {
            send_key(other, false);
            self.suppressed.insert(other);
        } else if !down && self.down.contains(&other) && self.suppressed.remove(&other) {
            send_key(other, true);
        }
        false
    }
}

/// A full-screen window that is not the desktop: "only in game".
fn game_in_front() -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return false;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, class.as_mut_ptr(), class.len() as i32) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

// ----------------------------------------------------------------- output

fn key_input(vk: u16, down: bool, unicode: Option<u16>) -> INPUT {
    let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
    if matches!(vk, 0x21..=0x2E | 0x5B | 0x5C | 0xA3 | 0xA5 | 0xAD..=0xB3) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let (vk, scan) = match unicode {
        Some(c) => {
            flags = KEYEVENTF_UNICODE | if down { 0 } else { KEYEVENTF_KEYUP };
            (0, c)
        }
        None => (vk, 0),
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: TAG } },
    }
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

fn send_key(vk: u16, down: bool) {
    send(&[key_input(vk, down, None)]);
}

fn mouse(flags: u32, data: i32) {
    send(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: TAG },
        },
    }]);
}

fn run(a: &Action, down: bool) {
    match a {
        Action::Key { vk, ctrl, shift, alt, win } => {
            let mods: Vec<u16> = [(*ctrl, 0xA2), (*shift, 0xA0), (*alt, 0xA4), (*win, 0x5B)]
                .iter()
                .filter_map(|&(on, m)| on.then_some(m))
                .collect();
            let mut v = Vec::new();
            if down {
                v.extend(mods.iter().map(|&m| key_input(m, true, None)));
                v.push(key_input(*vk, true, None));
            } else {
                v.push(key_input(*vk, false, None));
                v.extend(mods.iter().rev().map(|&m| key_input(m, false, None)));
            }
            send(&v);
        }
        Action::Media(m) => send_key(m.vk(), down),
        Action::Mouse(m) => match (m, down) {
            (MouseAction::Left, true) => mouse(MOUSEEVENTF_LEFTDOWN, 0),
            (MouseAction::Left, false) => mouse(MOUSEEVENTF_LEFTUP, 0),
            (MouseAction::Right, true) => mouse(MOUSEEVENTF_RIGHTDOWN, 0),
            (MouseAction::Right, false) => mouse(MOUSEEVENTF_RIGHTUP, 0),
            (MouseAction::Middle, true) => mouse(MOUSEEVENTF_MIDDLEDOWN, 0),
            (MouseAction::Middle, false) => mouse(MOUSEEVENTF_MIDDLEUP, 0),
            (MouseAction::Back, d) => mouse(if d { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP }, 1),
            (MouseAction::Forward, d) => mouse(if d { MOUSEEVENTF_XDOWN } else { MOUSEEVENTF_XUP }, 2),
            (MouseAction::WheelUp, true) => mouse(MOUSEEVENTF_WHEEL, 120),
            (MouseAction::WheelDown, true) => mouse(MOUSEEVENTF_WHEEL, -120),
            _ => {}
        },
        Action::Text(t) if down => {
            let v: Vec<INPUT> = t
                .encode_utf16()
                .flat_map(|c| [key_input(0, true, Some(c)), key_input(0, false, Some(c))])
                .collect();
            send(&v);
        }
        Action::Launch(path) if down => {
            let path = path.clone();
            // Never start programs on the input thread.
            std::thread::spawn(move || crate::sensor_setup::shell_open(&path));
        }
        _ => {}
    }
}
