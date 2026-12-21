//! Laptop НАСТРОЙКА tab: keyboard picture with key assignment, game mode,
//! function keys, trackpad, Snap Tap. Applied by the tray's keyboard hook.
use eframe::egui::{self, Align, Align2, Color32, Key, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use synapse_lite::keys::{
    Action, HYPERSHIFT, HYPERSHIFT_FIXED, KeysCfg, Layer, MediaAction, MouseAction, ROW_H, ROW_TOP, GRID_LEFT,
    GRID_RIGHT, WINDOWS_SHORTCUTS, layout, vk_name,
};

use super::App;
use crate::widgets::*;

/// Laptop tabs and the Synapse-look controls they share.
#[path = "ui_blade.rs"]
pub mod blade;
use blade::{
    BODY, EDGE, GAP, SUB, TXT, centered, columns, font, gap, help_icon, pill, scard, scheck, scheck_fixed, slink, sradio,
    stitle, text, title_row, win_logo,
};

/// What the next pressed key is captured for.
#[derive(Clone, Copy, PartialEq)]
pub enum Capture {
    Assign,
    Snap(usize, usize),
}

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Group {
    #[default]
    Default,
    Keyboard,
    Mouse,
    Media,
    Windows,
    Launch,
    Text,
    Disabled,
    Hypershift,
}

const GROUPS: [(Group, &str); 8] = [
    (Group::Default, "По умолчанию"),
    (Group::Keyboard, "Клавиатура"),
    (Group::Mouse, "Функция мыши"),
    (Group::Media, "Мультимедиа"),
    (Group::Windows, "Ярлыки Windows"),
    (Group::Launch, "Запуск программы"),
    (Group::Text, "Ввод текста"),
    (Group::Disabled, "Отключить"),
];

/// Mouse buttons can also be the Hypershift key.
const MOUSE_GROUPS: [(Group, &str); 9] = [
    (Group::Default, "По умолчанию"),
    (Group::Keyboard, "Клавиатура"),
    (Group::Mouse, "Функция мыши"),
    (Group::Media, "Мультимедиа"),
    (Group::Windows, "Ярлыки Windows"),
    (Group::Launch, "Запуск программы"),
    (Group::Text, "Ввод текста"),
    (Group::Hypershift, "Razer Hypershift"),
    (Group::Disabled, "Отключить"),
];

/// The key being edited in the side card.
#[derive(Default)]
pub struct KeyEdit {
    pub layer: Layer,
    pub key: Option<u16>,
    /// Editing a mouse button instead of a key.
    pub button: Option<synapse_lite::keys::MouseButton>,
    pub group: Group,
    pub vk: u16,
    pub mods: [bool; 4],
    pub mouse: usize,
    pub media: usize,
    pub shortcut: usize,
    pub text: String,
    pub capture: Option<Capture>,
    /// The assignment panel is open (НАСТРОЙКА's drawer button).
    pub drawer: bool,
}

impl KeyEdit {
    pub fn load(&mut self, layer: Layer, key: u16, current: Option<&Action>) {
        *self = KeyEdit { layer, key: Some(key), ..KeyEdit::default() };
        let Some(a) = current else { return };
        match a {
            Action::Key { vk, ctrl, shift, alt, win } => {
                let sc = WINDOWS_SHORTCUTS.iter().position(|s| (s.1, s.2, s.3, s.4, s.5) == (*vk, *ctrl, *shift, *alt, *win));
                match sc {
                    Some(i) => (self.group, self.shortcut) = (Group::Windows, i),
                    None => (self.group, self.vk, self.mods) = (Group::Keyboard, *vk, [*ctrl, *shift, *alt, *win]),
                }
            }
            Action::Mouse(m) => (self.group, self.mouse) = (Group::Mouse, MouseAction::ALL.iter().position(|x| x.0 == *m).unwrap_or(0)),
            Action::Media(m) => (self.group, self.media) = (Group::Media, MediaAction::ALL.iter().position(|x| x.0 == *m).unwrap_or(0)),
            Action::Launch(p) => (self.group, self.text) = (Group::Launch, p.clone()),
            Action::Text(t) => (self.group, self.text) = (Group::Text, t.clone()),
            Action::Disabled => self.group = Group::Disabled,
            Action::Hypershift => self.group = Group::Hypershift,
        }
    }

    /// `Ok(None)` = back to the key's own function.
    pub fn action(&self) -> Result<Option<Action>, &'static str> {
        Ok(Some(match self.group {
            Group::Default => return Ok(None),
            Group::Keyboard if self.vk == 0 => return Err("Нажмите клавишу, которую нужно назначить"),
            Group::Keyboard => {
                let [ctrl, shift, alt, win] = self.mods;
                Action::Key { vk: self.vk, ctrl, shift, alt, win }
            }
            Group::Mouse => Action::Mouse(MouseAction::ALL[self.mouse].0),
            Group::Media => Action::Media(MediaAction::ALL[self.media].0),
            Group::Windows => {
                let s = WINDOWS_SHORTCUTS[self.shortcut];
                Action::Key { vk: s.1, ctrl: s.2, shift: s.3, alt: s.4, win: s.5 }
            }
            Group::Launch if self.text.trim().is_empty() => return Err("Укажите программу, файл или адрес сайта"),
            Group::Launch => Action::Launch(self.text.trim().into()),
            Group::Text if self.text.is_empty() => return Err("Введите текст"),
            Group::Text => Action::Text(self.text.clone()),
            Group::Disabled => Action::Disabled,
            Group::Hypershift => Action::Hypershift,
        }))
    }
}

/// egui key -> Windows virtual-key code (keys a laptop keyboard has).
fn vk_of(k: Key) -> Option<u16> {
    use Key::*;
    let letters = [A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z];
    if let Some(i) = letters.iter().position(|&x| x == k) {
        return Some(0x41 + i as u16);
    }
    let digits = [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9];
    if let Some(i) = digits.iter().position(|&x| x == k) {
        return Some(0x30 + i as u16);
    }
    let f = [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12];
    if let Some(i) = f.iter().position(|&x| x == k) {
        return Some(0x70 + i as u16);
    }
    Some(match k {
        Escape => 0x1B,
        Tab => 0x09,
        Backspace => 0x08,
        Enter => 0x0D,
        Space => 0x20,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Minus => 0xBD,
        Equals => 0xBB,
        OpenBracket => 0xDB,
        CloseBracket => 0xDD,
        Backslash => 0xDC,
        Semicolon => 0xBA,
        Quote => 0xDE,
        Comma => 0xBC,
        Period => 0xBE,
        Slash => 0xBF,
        Backtick => 0xC0,
        _ => return None,
    })
}

impl App {
    fn keys(&self) -> &KeysCfg {
        &self.cfg.blade.keys
    }

    fn save_keys(&mut self, f: impl FnOnce(&mut KeysCfg)) {
        self.save(|c| f(&mut c.blade.keys));
    }

    /// First key pressed while capturing.
    fn captured_key(&mut self, ui: &Ui) -> Option<u16> {
        self.key_edit.capture?;
        let k = ui.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Key { key, pressed: true, .. } => vk_of(*key),
                _ => None,
            })
        })?;
        Some(k)
    }

    pub(super) fn blade_setup(&mut self, ui: &mut Ui) {
        if let Some(vk) = self.captured_key(ui) {
            match self.key_edit.capture.take() {
                Some(Capture::Assign) => self.key_edit.vk = vk,
                Some(Capture::Snap(i, slot)) => {
                    let mut st = self.keys().snap_tap.clone();
                    if st.pairs.is_empty() {
                        st.pairs.push((0x41, 0x44));
                    }
                    if let Some(p) = st.pairs.get_mut(i) {
                        if slot == 0 { p.0 = vk } else { p.1 = vk }
                    }
                    self.save_keys(|k| k.snap_tap = st);
                }
                None => {}
            }
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        self.keyboard_card(ui);
        gap(ui, 48.0);
        self.layer_row(ui);
        gap(ui, 27.0);
        ui.spacing_mut().item_spacing.y = GAP;
        if self.key_edit.drawer {
            scard(ui, "", |ui| self.assign_card(ui));
        }
        let game_tip = "Игровой режим отключает клавишу Windows и/или другие распространенные быстрые клавиши во избежание случайного их использования. Его можно оставить включенным всегда или использовать только во время игры.";
        let snap_tip = "Выберите две клавиши для назначения Snap Tap.\n\nПриоритет отдается последнему вводу от любой из клавиш, что предотвращает одновременную регистрацию обеих клавиш.\n\nНазначение следующих клавиш невозможно: Windows, fn, Copilot.";
        columns(
            ui,
            self,
            |s, ui| {
                scard(ui, game_tip, |ui| s.game_card(ui));
                scard(ui, snap_tip, |ui| s.snap_card(ui));
            },
            |s, ui| {
                scard(ui, "Настройки функциональных клавиш для вашего устройства.", |ui| s.fn_key_card(ui));
                scard(ui, "Свойства трекпада для вашего устройства.", |ui| s.trackpad_card(ui));
            },
        );
    }

    /// Drawer button, «Стандартные | Hypershift», «?».
    fn layer_row(&mut self, ui: &mut Ui) {
        let items = [(Layer::Standard, "Стандартные"), (Layer::Hypershift, "Hypershift")];
        let pill_w: f32 = items
            .iter()
            .map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), font(BODY), TXT).size().x + 30.0)
            .sum::<f32>()
            + 10.0;
        let w = 44.0 + 14.0 + pill_w + 13.0 + 18.0;
        centered(ui, w, 40.0, "layer_row", |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, resp) = ui.allocate_exact_size(vec2(44.0, 36.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Назначение клавиш");
            let p = ui.painter();
            let open = self.key_edit.drawer;
            let edge = if resp.hovered() || open { GREEN } else { EDGE };
            p.rect(r, 18.0, CARD, Stroke::new(1.0, edge), StrokeKind::Inside);
            let icon = Rect::from_center_size(r.center(), vec2(19.0, 15.0));
            p.rect_stroke(icon, 1, Stroke::new(2.0, TXT), StrokeKind::Inside);
            p.rect_filled(Rect::from_min_size(icon.min, vec2(6.5, icon.height())), 1, TXT);
            if resp.clicked() {
                let layer = self.key_edit.layer;
                self.key_edit = KeyEdit { layer, drawer: !open, ..KeyEdit::default() };
            }
            ui.add_space(14.0);
            let mut l = self.key_edit.layer;
            if pill(ui, &mut l, &items, 40.0, BODY, None) {
                let drawer = self.key_edit.drawer;
                self.key_edit = KeyEdit { layer: l, drawer, ..KeyEdit::default() };
            }
            ui.add_space(13.0);
            let (h, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            help_icon(ui, h.center(), "Настроить быстрые клавиши Razer Hypershift. Наслаждайтесь дополнительным набором кнопок, вызываемых клавишей Razer Hypershift.");
        });
    }

    fn keyboard_card(&mut self, ui: &mut Ui) {
        let t = self.img.blade_top.clone();
        let w = ui.available_width();
        // Synapse shows the picture 808 px wide, 23 px below the tab bar.
        let s = t.resolution_vec2();
        let img_w = 808.0f32.min(w - 20.0);
        let size = vec2(img_w, img_w * s.y / s.x);
        let (area, _) = ui.allocate_exact_size(vec2(w, 23.0 + size.y), Sense::hover());
        let img = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, area.top() + 23.0), size);
        dot_field(ui.painter(), Rect::from_min_max(pos2(area.left(), img.top() - 2.0), pos2(area.right(), img.bottom() + 16.0)));
        ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

        let layer = self.key_edit.layer;
        let unit = (GRID_RIGHT - GRID_LEFT) * img.width() / 15.0;
        let hover_tip = |code: u16| -> Option<String> {
            if layer == Layer::Hypershift {
                if let Some(h) = HYPERSHIFT.iter().find(|h| h.0 == code) {
                    return Some(h.2.to_string());
                }
                if let Some(f) = HYPERSHIFT_FIXED.iter().find(|f| f.0 == code) {
                    return Some(format!("{} — эту клавишу невозможно переназначить", f.1));
                }
                return Some("Эту клавишу невозможно переназначить".into());
            }
            None
        };
        for cap in layout() {
            let y0 = img.top() + ROW_TOP[cap.row as usize] * img.height();
            let mut h = ROW_H * img.height();
            let mut y = y0;
            if cap.half != 0 {
                h /= 2.0;
                if cap.half == 2 {
                    y += h;
                }
            }
            let r = Rect::from_min_size(pos2(img.left() + GRID_LEFT * img.width() + cap.x * unit, y), vec2(cap.w * unit, h)).shrink(1.5);
            let assignable = cap.vk != 0
                && (layer == Layer::Standard || HYPERSHIFT.iter().any(|h| h.0 == cap.vk));
            let id = ui.scope_id().with(("key", cap.row, (cap.x * 100.0) as i32, cap.half));
            let resp = ui.interact(r, id, if assignable { Sense::click() } else { Sense::hover() });
            let mapped = cap.vk != 0 && self.keys().get(layer, cap.vk).is_some();
            let selected = self.key_edit.key == Some(cap.vk) && cap.vk != 0;
            let p = ui.painter();
            if layer == Layer::Hypershift && !assignable {
                p.rect_filled(r, 3, Color32::from_black_alpha(140));
            }
            if mapped {
                p.rect_filled(r, 3, Color32::from_rgba_unmultiplied(0x44, 0xD6, 0x2C, 70));
            }
            if std::env::var_os("SYNAPSE_LITE_KEYGRID").is_some() {
                p.rect_stroke(r, 3, Stroke::new(1.0, Color32::RED), StrokeKind::Inside);
            }
            if selected || (resp.hovered() && assignable) {
                p.rect_stroke(r, 3, Stroke::new(2.0, GREEN), StrokeKind::Inside);
            }
            let tip = if mapped {
                self.keys().get(layer, cap.vk).map(|a| a.describe())
            } else if cap.vk == 0 && layer == Layer::Standard {
                Some("Эту клавишу невозможно переназначить".into())
            } else {
                hover_tip(cap.vk)
            };
            let resp = match tip {
                Some(t) => resp.on_hover_text(t),
                None => resp,
            };
            if resp.clicked() && assignable {
                let current = self.keys().get(layer, cap.vk).cloned();
                self.key_edit.load(layer, cap.vk, current.as_ref());
                self.key_edit.drawer = true;
            }
        }
    }

    fn assign_card(&mut self, ui: &mut Ui) {
        let layer = self.key_edit.layer;
        let close = |s: &mut Self| s.key_edit = KeyEdit { layer, ..KeyEdit::default() };
        let Some(key) = self.key_edit.key else {
            ui.horizontal(|ui| {
                stitle(ui, "НАЗНАЧЕНИЕ КЛАВИШ");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if slink(ui, "Закрыть", BODY) {
                        close(self);
                    }
                });
            });
            gap(ui, 18.0);
            text(ui, "Выберите клавишу на изображении клавиатуры, чтобы назначить ей другую функцию.", BODY, TXT);
            return;
        };
        let mut name = vk_name(key);
        if layer == Layer::Hypershift {
            name = format!("FN + {name}");
        }
        ui.horizontal(|ui| {
            stitle(ui, &format!("НАЗНАЧЕНИЕ КЛАВИШИ: {}", name.to_uppercase()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if slink(ui, "Закрыть", BODY) {
                    close(self);
                }
            });
        });
        if self.key_edit.key.is_none() {
            return;
        }
        gap(ui, 18.0);
        ui.spacing_mut().item_spacing.y = 10.0;
        let own = if layer == Layer::Hypershift {
            HYPERSHIFT.iter().find(|h| h.0 == key).map_or(String::new(), |h| h.2.to_string())
        } else {
            vk_name(key)
        };
        action_editor(ui, &mut self.key_edit, &own, false);
        if ui.button("СОХРАНИТЬ").clicked() {
            match self.key_edit.action() {
                Ok(a) => {
                    let text = a.as_ref().map_or("Восстановлена функция по умолчанию".into(), |a| format!("{name}: {}", a.describe()));
                    self.save_keys(|k| k.set(layer, key, a));
                    self.note(Ok(text));
                }
                Err(e) => self.note(Err(e.into())),
            }
        }
    }

    fn game_card(&mut self, ui: &mut Ui) {
        let mut g = self.cfg.game;
        let mut ch = title_row(ui, "ИГРОВОЙ РЕЖИМ", Some(&mut g.enabled), None);
        gap(ui, 28.0);
        ui.add_enabled_ui(g.enabled, |ui| {
            ch |= scheck(ui, &mut g.in_game_only, "Применять только в игре");
            gap(ui, 28.0);
            text(ui, "Когда включен игровой режим:", BODY, TXT);
            gap(ui, 13.0);
            // In Synapse the Windows key is always part of game mode.
            scheck_fixed(ui, "Выключить клавишу Windows");
            gap(ui, 11.0);
            ch |= scheck(ui, &mut g.block_alt_tab, "Выключить Alt+Tab");
            gap(ui, 11.0);
            ch |= scheck(ui, &mut g.block_alt_f4, "Выключить Alt+F4");
        });
        gap(ui, 9.0);
        g.block_win = true;
        if ch {
            self.save(|c| c.game = g);
            let t = if g.enabled { "Игровой режим включён" } else { "Игровой режим выключен" };
            self.note(Ok(t.into()));
        }
    }

    fn snap_card(&mut self, ui: &mut Ui) {
        let mut st = self.keys().snap_tap.clone();
        // Synapse starts with the A + D set.
        if st.pairs.is_empty() {
            st.pairs.push((0x41, 0x44));
        }
        let mut ch = title_row(ui, "SNAP TAP", Some(&mut st.enabled), None);
        gap(ui, 26.0);
        text(ui, "Эта функция предотвращает одновременную регистрацию выбранных клавиш, заменяя первую удерживаемую клавишу второй.", BODY, TXT);
        gap(ui, 24.0);
        let mut remove = None;
        let mut add = false;
        let capture = self.key_edit.capture;
        let n = st.pairs.len();
        let key_col = if st.enabled { TXT } else { Color32::from_gray(0x5D) };
        for (i, pair) in st.pairs.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 51.0), Sense::hover());
            for slot in 0..2 {
                let vk = if slot == 0 { pair.0 } else { pair.1 };
                let r = Rect::from_min_size(row.min + vec2(slot as f32 * 88.0, 0.0), vec2(76.0, 51.0));
                let active = capture == Some(Capture::Snap(i, slot));
                let resp = ui.interact(r, ui.scope_id().with(("snap", i, slot)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let edge = if active || resp.hovered() { GREEN } else { Color32::from_gray(0x4C) };
                ui.painter().rect_stroke(r, 2, Stroke::new(1.6, edge), StrokeKind::Inside);
                let s = if active { "…".to_string() } else if vk == 0 { String::new() } else { vk_name(vk) };
                ui.painter().text(r.center(), Align2::CENTER_CENTER, s, font(14.0), key_col);
                if resp.clicked() {
                    self.key_edit.capture = Some(Capture::Snap(i, slot));
                }
            }
            if n > 1 {
                let r = Rect::from_center_size(row.min + vec2(2.0 * 88.0 + 6.0, 25.5), vec2(22.0, 22.0));
                let resp = ui.interact(r, ui.scope_id().with(("snap_del", i)), Sense::click()).on_hover_text("Удалить набор");
                let c = if resp.hovered() { Color32::WHITE } else { SUB };
                ui.painter().line_segment([r.min + vec2(6.0, 6.0), r.max - vec2(6.0, 6.0)], Stroke::new(1.8, c));
                ui.painter().line_segment([r.left_bottom() + vec2(6.0, -6.0), r.right_top() + vec2(-6.0, 6.0)], Stroke::new(1.8, c));
                remove = resp.clicked().then_some(i).or(remove);
            }
            if i + 1 == n {
                let r = Rect::from_min_size(pos2(row.right() - 76.0, row.top()), vec2(76.0, 51.0));
                let resp = ui.interact(r, ui.scope_id().with("snap_add"), Sense::click()).on_hover_text("Добавить новый набор");
                let edge = if resp.hovered() { GREEN } else { Color32::from_gray(0x4C) };
                ui.painter().rect_stroke(r, 2, Stroke::new(1.6, edge), StrokeKind::Inside);
                ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", font(22.0), Color32::from_gray(0x55));
                add = resp.clicked();
            } else {
                gap(ui, 12.0);
            }
        }
        if let Some(i) = remove {
            st.pairs.remove(i);
            ch = true;
        }
        if add {
            st.pairs.push((0, 0));
            ch = true;
        }
        gap(ui, 24.0);
        if st.pairs.iter().any(|p| p.0 == p.1 && p.0 != 0) {
            text(ui, "В наборе выбраны одинаковые клавиши.", BODY, Color32::LIGHT_RED);
            gap(ui, 6.0);
        }
        let hint = if self.key_edit.capture.is_some() { SUB } else { Color32::from_gray(0x44) };
        text(ui, "Выберите поле ввода выше, чтобы назначить или отредактировать клавиши Snap Tap.", BODY, hint);
        if ch {
            self.save_keys(|k| k.snap_tap = st);
        }
    }

    fn fn_key_card(&mut self, ui: &mut Ui) {
        title_row(ui, "ОСНОВНАЯ ФУНКЦИОНАЛЬНАЯ КЛАВИША", None, None);
        gap(ui, 25.0);
        let media = self.keys().media_primary;
        let mut pick = None;
        if sradio(ui, !media, "Функциональные клавиши", "") {
            pick = Some(false);
        }
        gap(ui, 12.0);
        if sradio(ui, media, "Мультимедийные клавиши", "") {
            pick = Some(true);
        }
        if let Some(m) = pick.filter(|m| *m != media) {
            self.save_keys(|k| k.media_primary = m);
        }
        gap(ui, 11.0);
    }

    fn trackpad_card(&mut self, ui: &mut Ui) {
        let mut on = trackpad_enabled();
        if title_row(ui, "ТРЕКПАД", Some(&mut on), Some("T")) {
            // Windows' own touchpad toggle shortcut; FN + T sends the same.
            crate::sensor_setup::toggle_touchpad();
            self.note(Ok(if on { "Трекпад включён" } else { "Трекпад выключен" }.into()));
        }
        gap(ui, 31.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, _) = ui.allocate_exact_size(vec2(77.0, 53.0), Sense::hover());
            win_logo(ui.painter(), Rect::from_min_size(r.min, vec2(53.0, 53.0)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                gap(ui, 0.5);
                if slink(ui, "Открыть Параметры Высокоточной Сенсорной Панели В Windows", BODY) {
                    crate::sensor_setup::shell_open("ms-settings:devices-touchpad");
                }
                if slink(ui, "Открыть Параметры Устройства", BODY) {
                    crate::sensor_setup::shell_open("ms-settings:mousetouchpad");
                }
            });
        });
        gap(ui, 4.0);
    }
}

/// Synapse's dotted backdrop behind the keyboard picture: a 26 px grid,
/// brightest in the middle and fading to the top and bottom.
fn dot_field(p: &egui::Painter, area: Rect) {
    let step = 26.1;
    let cy = area.center().y;
    let half = area.height() / 2.0;
    let cols = ((area.width() - 8.0) / step).floor() as i32;
    let x0 = area.center().x - cols as f32 * step / 2.0;
    let mut y = area.top() + 2.0;
    while y < area.bottom() {
        let k = (1.0 - ((y - cy).abs() / half).min(1.0)).powf(0.8);
        let c = Color32::from_gray((0x24 as f32 + 0x13 as f32 * k) as u8);
        for i in 0..=cols {
            p.circle_filled(pos2(x0 + i as f32 * step, y), 1.3, c);
        }
        y += step;
    }
}

/// The groups and their fields; `own` describes the default function.
pub fn action_editor(ui: &mut Ui, e: &mut KeyEdit, own: &str, mouse: bool) {
    segmented(ui, &mut e.group, if mouse { &MOUSE_GROUPS[..] } else { &GROUPS[..] });
    match e.group {
        Group::Default => dim(ui, &format!("Выполняется обычная функция: {own}.")),
        Group::Keyboard => {
            ui.horizontal(|ui| {
                let capturing = e.capture == Some(Capture::Assign);
                let text = if capturing { "Нажмите клавишу…".to_string() } else if e.vk == 0 { "Выберите клавишу".into() } else { vk_name(e.vk) };
                if ui.add(egui::Button::new(text).min_size(vec2(180.0, 30.0)).selected(capturing)).clicked() {
                    e.capture = Some(Capture::Assign);
                }
                for (i, m) in ["Ctrl", "Shift", "Alt", "Win"].iter().enumerate() {
                    check(ui, &mut e.mods[i], m);
                }
            });
        }
        Group::Mouse => list(ui, &mut e.mouse, &MouseAction::ALL.map(|x| x.1)),
        Group::Media => list(ui, &mut e.media, &MediaAction::ALL.map(|x| x.1)),
        Group::Windows => list(ui, &mut e.shortcut, &WINDOWS_SHORTCUTS.map(|x| x.0)),
        Group::Launch => {
            ui.label("Программа, файл или адрес сайта");
            ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(480.0).hint_text(r"C:\Program Files\...\app.exe"));
        }
        Group::Text => {
            ui.label("Текст, который будет напечатан при нажатии");
            ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(480.0));
        }
        Group::Hypershift => dim(ui, "Пока кнопка зажата, остальные кнопки мыши работают по раскладке Hypershift."),
        Group::Disabled => dim(ui, "Кнопка не будет ничего делать."),
    }
}

/// Key capture for the editor (also used by the mouse page).
pub fn capture_into(ui: &Ui, e: &mut KeyEdit) {
    if e.capture == Some(Capture::Assign) {
        let k = ui.input(|i| i.events.iter().find_map(|ev| match ev {
            egui::Event::Key { key, pressed: true, .. } => vk_of(*key),
            _ => None,
        }));
        if let Some(vk) = k {
            e.vk = vk;
            e.capture = None;
        }
    }
}

fn list(ui: &mut Ui, cur: &mut usize, items: &[&str]) {
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
        for (i, name) in items.iter().enumerate() {
            if radio_row(ui, *cur == i, name, "") {
                *cur = i;
            }
            if i % 2 == 1 {
                ui.end_row();
            }
        }
    });
}

fn trackpad_enabled() -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let k: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\PrecisionTouchPad\\Status\0".encode_utf16().collect();
    let n: Vec<u16> = "Enabled\0".encode_utf16().collect();
    let (mut v, mut size) = (1u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut v as *mut u32).cast(), &mut size);
    }
    v != 0
}

