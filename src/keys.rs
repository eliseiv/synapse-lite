//! Blade 16 keyboard: layout of the keys on the picture, key assignments
//! (НАСТРОЙКА tab) and Snap Tap. Everything here is done in Windows by the tray's
//! keyboard hook; the laptop itself is never told about it (as with Synapse).
use serde::{Deserialize, Serialize};

/// What a key does instead of its own function.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Action {
    /// Another key, optionally with Ctrl / Shift / Alt / Win held.
    Key { vk: u16, ctrl: bool, shift: bool, alt: bool, win: bool },
    Mouse(MouseAction),
    Media(MediaAction),
    /// Run a program or open a file / web page.
    Launch(String),
    /// Type this text.
    Text(String),
    Disabled,
    /// Mouse button: while held, the other mouse buttons use the Hypershift layer.
    Hypershift,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseAction {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    WheelUp,
    WheelDown,
}

impl MouseAction {
    pub const ALL: [(MouseAction, &'static str); 7] = [
        (MouseAction::Left, "Щелчок левой кнопкой"),
        (MouseAction::Right, "Щелчок правой кнопкой"),
        (MouseAction::Middle, "Щелчок колесом прокрутки"),
        (MouseAction::Back, "Кнопка мыши 4"),
        (MouseAction::Forward, "Кнопка мыши 5"),
        (MouseAction::WheelUp, "Прокрутка вверх"),
        (MouseAction::WheelDown, "Прокрутка вниз"),
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaAction {
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    Stop,
    Next,
    Previous,
}

impl MediaAction {
    pub const ALL: [(MediaAction, &'static str); 7] = [
        (MediaAction::VolumeUp, "Увеличить громкость"),
        (MediaAction::VolumeDown, "Уменьшить громкость"),
        (MediaAction::Mute, "Выключить звук"),
        (MediaAction::PlayPause, "Воспроизведение / Пауза"),
        (MediaAction::Stop, "Остановить"),
        (MediaAction::Next, "Следующая дорожка"),
        (MediaAction::Previous, "Предыдущая дорожка"),
    ];
    pub fn vk(self) -> u16 {
        match self {
            MediaAction::VolumeUp => 0xAF,
            MediaAction::VolumeDown => 0xAE,
            MediaAction::Mute => 0xAD,
            MediaAction::PlayPause => 0xB3,
            MediaAction::Stop => 0xB2,
            MediaAction::Next => 0xB0,
            MediaAction::Previous => 0xB1,
        }
    }
}

/// Windows shortcuts offered in the «Ярлыки Windows» group.
pub const WINDOWS_SHORTCUTS: [(&str, u16, bool, bool, bool, bool); 8] = [
    // name, vk, ctrl, shift, alt, win
    ("Показать рабочий стол", 0x44, false, false, false, true),
    ("Проводник", 0x45, false, false, false, true),
    ("Заблокировать компьютер", 0x4C, false, false, false, true),
    ("Диспетчер задач", 0x1B, true, true, false, false),
    ("Снимок экрана (Win + Shift + S)", 0x53, false, true, false, true),
    ("Представление задач", 0x09, false, false, false, true),
    ("Параметры проецирования", 0x50, false, false, false, true),
    ("Параметры Windows", 0x49, false, false, false, true),
];

impl Action {
    pub fn key(vk: u16) -> Action {
        Action::Key { vk, ctrl: false, shift: false, alt: false, win: false }
    }

    /// Short text for the key tile and the side panel.
    pub fn describe(&self) -> String {
        match self {
            Action::Key { vk, ctrl, shift, alt, win } => {
                if let Some(s) = WINDOWS_SHORTCUTS
                    .iter()
                    .find(|s| (s.1, s.2, s.3, s.4, s.5) == (*vk, *ctrl, *shift, *alt, *win))
                {
                    return s.0.to_string();
                }
                let mut t = String::new();
                for (on, n) in [(*ctrl, "Ctrl + "), (*shift, "Shift + "), (*alt, "Alt + "), (*win, "Win + ")] {
                    if on {
                        t.push_str(n);
                    }
                }
                t + &vk_name(*vk)
            }
            Action::Mouse(m) => MouseAction::ALL.iter().find(|x| x.0 == *m).map_or("", |x| x.1).into(),
            Action::Media(m) => MediaAction::ALL.iter().find(|x| x.0 == *m).map_or("", |x| x.1).into(),
            Action::Launch(p) => format!("Запуск: {}", short_path(p)),
            Action::Text(t) => format!("Текст: {t}"),
            Action::Disabled => "Отключить".into(),
            Action::Hypershift => "Razer Hypershift".into(),
        }
    }
}

fn short_path(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Layer {
    #[default]
    Standard,
    /// Keys pressed together with Fn («Hypershift» in Synapse).
    Hypershift,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeyMap {
    pub layer: Layer,
    /// Virtual-key code of the physical key.
    pub vk: u16,
    pub action: Action,
}

/// Basilisk V3 Pro buttons, labelled as in Synapse. Only those Windows sees can be
/// reassigned on the PC; the others are handled inside the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    WheelUp,
    WheelDown,
    TiltLeft,
    TiltRight,
    Back,
    Forward,
    Sniper,
    Profile,
    ScrollMode,
    DpiCycle,
}

impl MouseButton {
    /// Callouts: (button, default label, left side?, assignable on the PC).
    pub const ALL: [(MouseButton, &'static str, bool, bool); 13] = [
        (MouseButton::Left, "Щелчок левой кнопкой", true, true),
        (MouseButton::Middle, "Щелчок колесом прокрутки", true, true),
        (MouseButton::TiltLeft, "Повторить прокрутку влево", true, true),
        (MouseButton::Back, "Кнопка мыши 4", true, true),
        (MouseButton::Forward, "Кнопка мыши 5", true, true),
        (MouseButton::Sniper, "Переключение чувствительности", true, false),
        (MouseButton::Profile, "Прокрутить профили вверх", true, false),
        (MouseButton::Right, "Щелчок правой кнопкой", false, true),
        (MouseButton::WheelUp, "Прокрутка вверх", false, true),
        (MouseButton::TiltRight, "Повторить прокрутку вправо", false, true),
        (MouseButton::WheelDown, "Прокрутка вниз", false, true),
        (MouseButton::ScrollMode, "Переключение режима прокрутки", false, false),
        (MouseButton::DpiCycle, "Увеличение уровней чувствительности", false, false),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL.iter().find(|b| b.0 == self).map_or("", |b| b.1)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MouseMap {
    pub layer: Layer,
    pub button: MouseButton,
    pub action: Action,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapTap {
    pub enabled: bool,
    pub pairs: Vec<(u16, u16)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeysCfg {
    /// «Мультимедийные клавиши»: F1-F12 do their Fn action without Fn.
    pub media_primary: bool,
    pub remap: Vec<KeyMap>,
    pub snap_tap: SnapTap,
}

impl KeysCfg {
    pub fn get(&self, layer: Layer, vk: u16) -> Option<&Action> {
        self.remap.iter().find(|m| m.layer == layer && m.vk == vk).map(|m| &m.action)
    }
    /// `None` restores the key's own function.
    pub fn set(&mut self, layer: Layer, vk: u16, action: Option<Action>) {
        self.remap.retain(|m| !(m.layer == layer && m.vk == vk));
        if let Some(action) = action {
            self.remap.push(KeyMap { layer, vk, action });
        }
    }
}

// ------------------------------------------------------------------ layout

/// One key on the keyboard picture.
pub struct KeyCap {
    pub label: &'static str,
    pub vk: u16,
    /// Row 0..6 and horizontal position / width in key units (15 per row).
    pub row: u8,
    pub x: f32,
    pub w: f32,
    /// Half-height keys (the stacked up/down arrows): 0 full, 1 top, 2 bottom.
    pub half: u8,
}

/// Fn + key: what the laptop sends (the Hypershift layer), with the Synapse label.
/// Keys the laptop handles itself (brightness, backlight) send nothing to Windows
/// and cannot be reassigned.
pub const HYPERSHIFT: [(u16, u16, &str); 12] = [
    // physical key, code the laptop sends with Fn, default action
    (0x70, 0xAD, "Выключить звук"),
    (0x71, 0xAE, "Уменьшить громкость"),
    (0x72, 0xAF, "Увеличить громкость"),
    (0x74, 0xB1, "Предыдущая дорожка"),
    (0x75, 0xB3, "Воспроизведение / Пауза"),
    (0x76, 0xB0, "Следующая дорожка"),
    (0x7B, 0x2C, "Print Screen"),
    (0x26, 0x21, "Page Up"),
    (0x25, 0x24, "Home"),
    (0x28, 0x22, "Page Down"),
    (0x27, 0x23, "End"),
    (0x2E, 0x2D, "Insert"),
];

/// Fn + key actions done by the laptop itself (not reassignable).
pub const HYPERSHIFT_FIXED: [(u16, &str); 5] = [
    (0x73, "Параметры проецирования"),
    (0x77, "Уменьшить яркость экрана"),
    (0x78, "Увеличить яркость экрана"),
    (0x79, "Уменьшить подсветку клавиатуры"),
    (0x7A, "Увеличить подсветку клавиатуры"),
];

/// The keys that turn into media keys in «Мультимедийные клавиши» mode, and back.
pub fn media_pair(vk: u16) -> Option<u16> {
    HYPERSHIFT.iter().take(7).find_map(|h| (h.0 == vk).then_some(h.1))
}

pub fn hypershift_source(sent: u16) -> Option<u16> {
    HYPERSHIFT.iter().find_map(|h| (h.1 == sent).then_some(h.0))
}

macro_rules! row {
    ($r:expr; $($label:expr, $vk:expr, $w:expr);* $(;)?) => {{
        let mut x = 0.0f32;
        let mut v = Vec::new();
        $( v.push(KeyCap { label: $label, vk: $vk, row: $r, x, w: $w, half: 0 }); x += $w; )*
        let _ = x;
        v
    }};
}

/// Blade 16 (2024) US layout as on the Synapse picture.
pub fn layout() -> Vec<KeyCap> {
    let mut k = Vec::new();
    k.extend(row![0;
        "esc", 0x1B, 1.0; "F1", 0x70, 1.0; "F2", 0x71, 1.0; "F3", 0x72, 1.0; "F4", 0x73, 1.0;
        "F5", 0x74, 1.0; "F6", 0x75, 1.0; "F7", 0x76, 1.0; "F8", 0x77, 1.0; "F9", 0x78, 1.0;
        "F10", 0x79, 1.0; "F11", 0x7A, 1.0; "F12", 0x7B, 1.0; "del", 0x2E, 1.0; "⏻", 0, 1.0]);
    k.extend(row![1;
        "`", 0xC0, 1.0; "1", 0x31, 1.0; "2", 0x32, 1.0; "3", 0x33, 1.0; "4", 0x34, 1.0; "5", 0x35, 1.0;
        "6", 0x36, 1.0; "7", 0x37, 1.0; "8", 0x38, 1.0; "9", 0x39, 1.0; "0", 0x30, 1.0; "-", 0xBD, 1.0;
        "=", 0xBB, 1.0; "←", 0x08, 2.0]);
    k.extend(row![2;
        "tab", 0x09, 1.5; "Q", 0x51, 1.0; "W", 0x57, 1.0; "E", 0x45, 1.0; "R", 0x52, 1.0; "T", 0x54, 1.0;
        "Y", 0x59, 1.0; "U", 0x55, 1.0; "I", 0x49, 1.0; "O", 0x4F, 1.0; "P", 0x50, 1.0; "[", 0xDB, 1.0;
        "]", 0xDD, 1.0; "\\", 0xDC, 1.5]);
    k.extend(row![3;
        "caps", 0x14, 1.65; "A", 0x41, 1.0; "S", 0x53, 1.0; "D", 0x44, 1.0; "F", 0x46, 1.0; "G", 0x47, 1.0;
        "H", 0x48, 1.0; "J", 0x4A, 1.0; "K", 0x4B, 1.0; "L", 0x4C, 1.0; ";", 0xBA, 1.0; "'", 0xDE, 1.0;
        "enter", 0x0D, 2.35]);
    k.extend(row![4;
        "shift", 0xA0, 2.0; "Z", 0x5A, 1.0; "X", 0x58, 1.0; "C", 0x43, 1.0; "V", 0x56, 1.0; "B", 0x42, 1.0;
        "N", 0x4E, 1.0; "M", 0x4D, 1.0; ",", 0xBC, 1.0; ".", 0xBE, 1.0; "/", 0xBF, 1.0; "shift", 0xA1, 3.0]);
    k.extend(row![5;
        "ctrl", 0xA2, 1.0; "fn", 0, 1.0; "win", 0x5B, 1.0; "alt", 0xA4, 1.0; "", 0x20, 5.0;
        "alt", 0xA5, 1.0; "fn", 0, 1.0; "ctrl", 0xA3, 1.0; "<", 0x25, 1.0]);
    k.push(KeyCap { label: "^", vk: 0x26, row: 5, x: 13.0, w: 1.0, half: 1 });
    k.push(KeyCap { label: "v", vk: 0x28, row: 5, x: 13.0, w: 1.0, half: 2 });
    k.push(KeyCap { label: ">", vk: 0x27, row: 5, x: 14.0, w: 1.0, half: 0 });
    k
}

/// Picture-relative geometry of the key grid (fractions of assets/blade_top.png).
pub const GRID_LEFT: f32 = 0.1115;
pub const GRID_RIGHT: f32 = 0.8895;
pub const ROW_TOP: [f32; 6] = [0.2240, 0.3209, 0.4142, 0.5075, 0.6007, 0.6940];
pub const ROW_H: f32 = 0.0820;

pub fn vk_name(vk: u16) -> String {
    let named = match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x14 => "Caps Lock",
        0x1B => "Esc",
        0x20 => "Пробел",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Стрелка влево",
        0x26 => "Стрелка вверх",
        0x27 => "Стрелка вправо",
        0x28 => "Стрелка вниз",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B | 0x5C => "Win",
        0x5D => "Меню",
        0xA0 => "Левый Shift",
        0xA1 => "Правый Shift",
        0xA2 => "Левый Ctrl",
        0xA3 => "Правый Ctrl",
        0xA4 => "Левый Alt",
        0xA5 => "Правый Alt",
        0xAD => "Выключить звук",
        0xAE => "Уменьшить громкость",
        0xAF => "Увеличить громкость",
        0xB0 => "Следующая дорожка",
        0xB1 => "Предыдущая дорожка",
        0xB3 => "Воспроизведение / Пауза",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => "",
    };
    if !named.is_empty() {
        return named.into();
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        _ => format!("Клавиша {vk:#04X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fill_fifteen_units() {
        let keys = layout();
        for r in 0..6u8 {
            let end = keys.iter().filter(|k| k.row == r && k.half != 2).map(|k| k.x + k.w).fold(0.0, f32::max);
            assert!((end - 15.0).abs() < 0.01, "row {r} ends at {end}");
        }
    }

    #[test]
    fn hypershift_codes_round_trip() {
        for (key, sent, _) in HYPERSHIFT {
            assert_eq!(hypershift_source(sent), Some(key));
        }
        assert_eq!(media_pair(0x70), Some(0xAD));
        assert_eq!(media_pair(0x26), None); // arrows are not part of the F-key swap
    }
}
