//! Basilisk V3 Pro pages (НАСТРОЙКА, ПРОИЗВОДИТЕЛЬНОСТЬ, ПИТАНИЕ, КАЛИБРОВКА)
//! and the Mouse Dock Pro НАСТРОЙКА page with its pairing utility, laid out as
//! in Synapse (positions measured on reference screenshots).
use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Rect, Sense, Stroke, TextFormat, Ui, pos2, vec2};
use synapse_lite::config::{DpiStage, default_stages};
use synapse_lite::devices::{POLL_RATES, mouse_name};
use synapse_lite::keys::{Layer, MouseButton};

use super::setup::{KeyEdit, action_editor, capture_into};
use super::{App, Page, dock, done};
use crate::widgets::GREEN;

#[path = "ui_mouse_kit.rs"]
mod kit;
use kit::*;

/// State of the dock's pairing utility («СРЕДСТВО СОПРЯЖЕНИЯ»).
#[derive(Default, Clone, PartialEq)]
pub enum Pairing {
    #[default]
    Closed,
    Loaded,
    Scanning,
    Found(Vec<u16>),
    NotFound,
    Pairing,
    Done(String),
}

/// Colour dots of the five sensitivity stages.
const STAGE_COLORS: [Color32; 5] = [
    Color32::from_rgb(0xFF, 0x1A, 0x1A),
    Color32::from_rgb(0x24, 0xFF, 0x00),
    Color32::from_rgb(0x00, 0x6F, 0xFF),
    Color32::from_rgb(0x00, 0xFF, 0xFF),
    Color32::from_rgb(0xFF, 0xFF, 0x00),
];

/// Where each callout line ends, in reference pixels from the middle of the
/// mouse picture (m1.png), in `MouseButton::ALL` order; false = no end dot.
const ENDS: [(f32, f32, bool); 13] = [
    (-26.9, -132.5, false), // left button
    (14.3, -78.0, true),    // wheel click
    (-4.4, -77.5, true),    // tilt left
    (-65.7, -53.2, true),   // button 4
    (-68.2, -21.2, true),   // button 5
    (-63.2, 25.0, true),    // sensitivity clutch
    (-33.2, 142.5, false),  // profile button (underneath)
    (55.6, -130.7, true),   // right button
    (15.6, -97.5, true),    // wheel up
    (34.8, -77.5, true),    // tilt right
    (15.1, -48.2, true),    // wheel down
    (15.1, -30.7, true),    // scroll mode button
    (15.1, -6.7, true),     // DPI button
];

/// Picture block of the НАСТРОЙКА tab, down to the «Стандартные | Hypershift» row.
const PIC_H: f32 = 466.0;

/// Height of the taller ПИТАНИЕ card (the two are drawn equal, as in Synapse).
fn power_h_id() -> egui::Id {
    egui::Id::unique("mouse_power_h")
}

fn side_id() -> egui::Id {
    egui::Id::unique("mouse_side_panel")
}

impl App {
    // ------------------------------------------------------------ setup

    pub(super) fn mouse_setup(&mut self, ui: &mut Ui) {
        capture_into(ui, &mut self.mouse_edit);
        ui.spacing_mut().item_spacing.y = 0.0;
        self.mouse_picture(ui);
        self.mouse_layer_row(ui);
        ui.add_space(k(25.0));
        let side = ui.data(|d| d.get_temp::<bool>(side_id())).unwrap_or(false);
        if side || self.mouse_edit.button.is_some() {
            panel(ui, "", |ui, top| self.button_card(ui, top));
            ui.add_space(k(25.0));
        }
        cols(ui, self, |s, ui| s.wheel_card(ui), |s, ui| {
            panel(ui, "Сопряжение мыши с Razer Mouse Dock Pro открывает частоту опроса до 8000 Гц.", |ui, top| {
                heading(ui, top, "СОПРЯЖЕНИЕ НЕСКОЛЬКИХ УСТРОЙСТВ HYPERSPEED");
                goto(ui, top, k(88.0));
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), k(52.0)), Sense::hover());
                paint_hyperspeed(ui.painter(), pos2(row.left() + k(25.0), row.center().y), k(50.0), Color32::from_gray(0xCC));
                let link = "Открыть Средство Сопряжения";
                let g = galley(ui, link, BODY, TXT, f32::INFINITY, true);
                let at = Rect::from_min_size(pos2(row.left() + k(78.0), row.center().y - g.size().y / 2.0), g.size());
                let r = ui.interact(at, ui.scope_id().with("pair_link"), Sense::click());
                let c = if r.hovered() { Color32::WHITE } else { TXT };
                ui.painter().galley_with_override_text_color(at.min, g, c);
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    s.open(Page::Dock, 0);
                    s.pairing = Pairing::Loaded;
                }
                goto(ui, top, k(178.0));
            });
        });
    }

    fn mouse_picture(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, k(PIC_H)), Sense::hover());
        let (cx, top) = (area.center().x, area.top());
        // Middle of the picture: a little left of the page middle (the glow is lopsided).
        let pc = pos2(cx - k(14.3), top + k(223.0));
        dot_grid(ui, area, pos2(cx, pc.y + k(8.0)));
        let t = self.img.mouse.clone();
        let img = Rect::from_center_size(pc, t.resolution_vec2() * (k(392.4) / t.resolution_vec2().y));
        ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);

        let layer = self.mouse_edit.layer;
        let (mut li, mut ri) = (0, 0);
        for (n, (b, def, left, assignable)) in MouseButton::ALL.into_iter().enumerate() {
            let row = if left { li } else { ri };
            if left { li += 1 } else { ri += 1 }
            let side = if left { -1.0 } else { 1.0 };
            let y = top + k(44.0 + 61.33 * row as f32);
            let start = pos2(cx + side * k(186.5), y);
            let knee = pos2(cx + side * k(121.5), y);
            let (ex, ey, end_dot) = ENDS[n];
            let end = pc + vec2(k(ex), k(ey));
            // Synapse keeps the left click on the left button.
            let locked = b == MouseButton::Left && layer == Layer::Standard;
            let mapped = self.cfg.mouse.remap.iter().find(|m| m.layer == layer && m.button == b).map(|m| m.action.describe());
            let text = mapped.clone().unwrap_or_else(|| def.into());

            let anchor = pos2(cx + side * k(227.0), y - 1.5);
            let g = galley_cut(ui, &text, BODY, TXT, k(243.0));
            let align = if left { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER };
            let label = align.anchor_size(anchor, g.size());
            let hot = label.union(Rect::from_center_size(start, vec2(k(14.0), k(14.0)))).expand(3.0);
            let sense = if locked { Sense::hover() } else { Sense::click() };
            let r = ui.interact(hot, ui.scope_id().with(("mb", n)), sense);
            let hover = r.hovered() && !locked;

            let line = if locked { Color32::from_gray(0x31) } else if hover { Color32::from_gray(0x9A) } else { Color32::from_gray(0x5A) };
            let p = ui.painter();
            p.line_segment([start, knee], Stroke::new(1.0, line));
            p.line_segment([knee, end], Stroke::new(1.0, line));
            p.circle_filled(start, k(2.6), if locked { Color32::from_gray(0x31) } else { line.gamma_multiply(1.05) });
            if end_dot && !locked {
                p.circle_filled(end, k(2.8), if hover { Color32::from_gray(0xAA) } else { Color32::from_gray(0x6E) });
            }
            let c = if locked {
                Color32::from_gray(0x35)
            } else if hover {
                Color32::WHITE
            } else if mapped.is_some() {
                GREEN
            } else {
                TXT
            };
            p.galley_with_override_text_color(label.min, g, c);

            if locked {
                r.on_hover_text("Щелчок левой кнопкой нельзя переназначить в стандартном режиме.");
                continue;
            }
            let r = r.on_hover_cursor(CursorIcon::PointingHand);
            let r = if assignable { r } else { r.on_hover_text("Эта кнопка работает внутри мыши, её пока нельзя переназначить") };
            if r.clicked() && assignable {
                let cur = self.cfg.mouse.remap.iter().find(|m| m.layer == layer && m.button == b).map(|m| m.action.clone());
                self.mouse_edit.load(layer, 0, cur.as_ref());
                self.mouse_edit.button = Some(b);
                ui.data_mut(|d| d.insert_temp(side_id(), true));
            }
        }
    }

    /// Side-panel button, «Стандартные | Hypershift» and «?» under the picture.
    fn mouse_layer_row(&mut self, ui: &mut Ui) {
        let items = [(Layer::Standard, "Стандартные"), (Layer::Hypershift, "Hypershift")];
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), k(44.0)), Sense::hover());
        let (bw, sw) = (k(45.0), pills_width(ui, &items));
        let total = bw + k(14.0) + sw + k(13.0) + k(17.0);
        let x = row.center().x - total / 2.0;
        let btn = Rect::from_min_size(pos2(x, row.center().y - k(20.0)), vec2(bw, k(40.0)));
        let side = ui.data(|d| d.get_temp::<bool>(side_id())).unwrap_or(false);
        let r = icon_button(ui, btn, "side_btn", |p, r, c| {
            let b = Rect::from_center_size(r.center(), vec2(k(17.0), k(14.0)));
            p.rect_stroke(b, 0, Stroke::new(k(2.4), c), egui::StrokeKind::Inside);
            p.rect_filled(b.with_max_x(b.left() + k(6.0)), 0, c);
        });
        if r.on_hover_text("Панель назначения кнопок").clicked() {
            let open = !(side || self.mouse_edit.button.is_some());
            if !open {
                self.mouse_edit = KeyEdit { layer: self.mouse_edit.layer, ..KeyEdit::default() };
            }
            ui.data_mut(|d| d.insert_temp(side_id(), open));
        }
        let seg = Rect::from_min_size(pos2(btn.right() + k(14.0), row.top()), vec2(sw, k(44.0)));
        let mut l = self.mouse_edit.layer;
        if pills_at(ui, seg, &mut l, &items) {
            self.mouse_edit = KeyEdit { layer: l, ..KeyEdit::default() };
        }
        help_icon(
            ui,
            pos2(seg.right() + k(13.0) + k(8.5), row.center().y),
            "Hypershift — второй набор назначений: работает, пока удерживается кнопка, назначенная на Razer Hypershift.",
        );
    }

    fn button_card(&mut self, ui: &mut Ui, top: f32) {
        let layer = self.mouse_edit.layer;
        let Some(b) = self.mouse_edit.button else {
            heading(ui, top, "НАЗНАЧЕНИЕ КНОПКИ");
            ui.add_space(k(20.0));
            txt(ui, "Выберите кнопку на изображении мыши.", BODY, DESC);
            ui.add_space(k(40.0));
            return;
        };
        let prefix = if layer == Layer::Hypershift { "HYPERSHIFT + " } else { "" };
        heading(ui, top, &format!("НАЗНАЧЕНИЕ КНОПКИ: {prefix}{}", b.label().to_uppercase()));
        let close = Rect::from_min_size(pos2(ui.max_rect().right() - k(100.0), top + k(38.0)), vec2(k(70.0), k(24.0)));
        let r = ui.interact(close, ui.scope_id().with("close_btn"), Sense::click());
        ui.painter().text(close.right_center(), Align2::RIGHT_CENTER, "Закрыть", FontId::proportional(BODY), if r.hovered() { Color32::WHITE } else { DESC });
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.mouse_edit = KeyEdit { layer, ..KeyEdit::default() };
            ui.data_mut(|d| d.insert_temp(side_id(), false));
            return;
        }
        ui.add_space(k(20.0));
        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
        action_editor(ui, &mut self.mouse_edit, b.label(), true);
        let (bt, _) = ui.allocate_exact_size(vec2(k(160.0), k(33.0)), Sense::hover());
        if outline_button(ui, bt, "СОХРАНИТЬ").clicked() {
            match self.mouse_edit.action() {
                Ok(a) => {
                    let text = a.as_ref().map_or("Восстановлена функция по умолчанию".into(), |a| format!("{}: {}", b.label(), a.describe()));
                    self.save(|c| {
                        c.mouse.remap.retain(|m| !(m.layer == layer && m.button == b));
                        if let Some(action) = a {
                            c.mouse.remap.push(synapse_lite::keys::MouseMap { layer, button: b, action });
                        }
                    });
                    self.note(Ok(text));
                }
                Err(e) => self.note(Err(e.into())),
            }
        }
        ui.add_space(k(36.0));
    }

    fn wheel_card(&mut self, ui: &mut Ui) {
        panel(ui, "Настройки колеса прокрутки сохраняются в мыши.", |ui, top| {
            heading(ui, top, "КОЛЕСО ПРОКРУТКИ");
            let Some(m) = &mut self.mouse else { return };
            goto(ui, top, k(99.5 - 10.5));
            let accel = switch_row(ui, "УСКОРЕНИЕ ПРОКРУТКИ", &mut m.scroll_accel).then_some(m.scroll_accel);
            after(ui, top, k(116.5), k(6.0));
            txt(ui, "Чем быстрее вы вращаете колесо прокрутки, тем быстрее происходит прокрутка.", BODY, DESC);
            after(ui, top, k(192.0) - 10.0, k(30.0));
            txt(ui, "РЕЖИМ ПРОКРУТКИ", BODY, TXT);
            after(ui, top, k(209.5), k(6.0));
            txt(ui, "Режим тактильной прокрутки повышает точность прокрутки, а режим свободного вращения — ее скорость.", BODY, DESC);
            after(ui, top, k(263.0), k(14.0));
            let spin = pills(ui, &mut m.free_spin, &[(false, "Тактильная"), (true, "Свободное Вращение")]).then_some(m.free_spin);
            // Smart reel switches between the two, so it needs tactile mode.
            let free = m.free_spin;
            let mut smart_on = m.smart_reel;
            let mut smart = None;
            after(ui, top, k(342.0 - 10.5), k(26.0));
            ui.add_enabled_ui(!free, |ui| {
                if switch_row(ui, "ИНТЕЛЛЕКТУАЛЬНАЯ ПРОКРУТКА", &mut smart_on) {
                    smart = Some(smart_on);
                }
            });
            m.smart_reel = smart_on;
            after(ui, top, k(358.5), k(6.0));
            txt(ui, "Резкая смена положения колеса прокрутки автоматически включит режим свободного вращения, а при отсутствии движения колеса прокрутки оно вернется в режим тактильной прокрутки.", BODY, DESC);
            after(ui, top, k(457.0), k(40.0));
            if let Some(on) = accel {
                self.run(move |d| done(dock(d)?.set_scroll_accel(on), "Ускорение прокрутки изменено"), move |c| c.mouse.scroll_accel = Some(on));
            }
            if let Some(on) = spin {
                self.run(move |d| done(dock(d)?.set_free_spin(on), "Режим прокрутки изменён"), move |c| c.mouse.free_spin = Some(on));
            }
            if let Some(on) = smart {
                self.run(move |d| done(dock(d)?.set_smart_reel(on), "Интеллектуальная прокрутка изменена"), move |c| c.mouse.smart_reel = Some(on));
            }
        });
    }

    // ------------------------------------------------------ performance

    pub(super) fn mouse_performance(&mut self, ui: &mut Ui) {
        ui.add_space(k(25.0) - ui.spacing().item_spacing.y);
        cols(ui, self, |s, ui| s.dpi_card(ui), |s, ui| {
            s.poll_card(ui);
            ui.add_space(k(25.0));
            panel(ui, "Открывает окно «Свойства: Мышь» Windows (скорость указателя, двойной щелчок и т. д.).", |ui, top| {
                heading(ui, top, "СВОЙСТВА МЫШИ");
                goto(ui, top, k(88.0));
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), k(53.0)), Sense::hover());
                paint_windows(ui.painter(), row.min, Color32::from_gray(0xCC));
                let g = galley(ui, "Открыть Свойства Мыши В Windows", BODY, TXT, f32::INFINITY, true);
                let at = Rect::from_min_size(pos2(row.left() + k(78.0), row.center().y - g.size().y / 2.0), g.size());
                let r = ui.interact(at, ui.scope_id().with("win_link"), Sense::click());
                ui.painter().galley_with_override_text_color(at.min, g, if r.hovered() { Color32::WHITE } else { TXT });
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    crate::sensor_setup::shell_open("main.cpl");
                }
                goto(ui, top, k(178.0));
            });
        });
    }

    fn dpi_card(&mut self, ui: &mut Ui) {
        let mut stages = self.cfg.mouse.stages.clone().unwrap_or_else(|| self.stages_from_mouse());
        stages.resize(5, DpiStage { on: false, ..DpiStage::default() });
        let mut on = self.cfg.mouse.stages_on.unwrap_or(true);
        let mut active = self.cfg.mouse.active.unwrap_or(self.active as usize).min(4);
        let mut send = false;
        panel(ui, "Чувствительность сенсора по уровням. Щелчок по номеру делает уровень активным или включает его; правый щелчок выключает.", |ui, top| {
            heading(ui, top, "ЧУВСТВИТЕЛЬНОСТЬ");
            line_at(ui, top, 97.0, BODY);
            txt(ui, "Количество точек на дюйм (DPI) перемещения мыши.", BODY, TXT);
            goto(ui, top, k(149.0 - 10.5));
            send |= switch_row(ui, "Уровни чувствительности", &mut on);
            let left = ui.max_rect().left() - 47.0;
            let x = |px: f32| left + k(px - 52.0);
            let f = FontId::proportional(BODY);
            let hy = top + k(185.0);
            let p = ui.painter();
            p.text(pos2(x(162.0), hy), Align2::LEFT_CENTER, "DPI", f.clone(), TXT);
            p.text(pos2(x(236.0), hy), Align2::LEFT_CENTER, "100", f.clone(), TXT);
            p.text(pos2(x(608.0), hy), Align2::RIGHT_CENTER, "30000", f.clone(), TXT);
            let enabled = stages.iter().filter(|s| s.on).count();
            let shown: Vec<usize> = if on { (0..5).collect() } else { vec![active] };
            let mut last = 0.0;
            for (row, &i) in shown.iter().enumerate() {
                let cy = top + k(413.0 - 182.0 + 88.3 * row as f32);
                last = cy - top;
                let st = &mut stages[i];
                let live = st.on || !on;
                // Numbered circle: click to make the stage active (or switch it on).
                let cc = pos2(x(143.0), cy + k(7.0));
                let r = ui.interact(Rect::from_center_size(cc, egui::Vec2::splat(k(36.0))), ui.scope_id().with(("stage", i)), Sense::click());
                let p = ui.painter();
                if !live {
                    p.circle_filled(cc, k(17.5), Color32::from_gray(if r.hovered() { 0x26 } else { 0x16 }));
                } else {
                    let fill = if i == active { GREEN } else { Color32::from_gray(if r.hovered() { 0x30 } else { 0x22 }) };
                    p.circle_filled(cc, k(17.5), fill);
                    p.circle_filled(cc - vec2(0.0, k(12.0)), k(3.5), STAGE_COLORS[i]);
                    let nc = if i == active { Color32::from_gray(0x11) } else { TXT };
                    p.text(cc + vec2(0.0, k(4.0)), Align2::CENTER_CENTER, format!("{}", i + 1), f.clone(), nc);
                }
                let tip = if !live { "Включить уровень" } else if i == active { "Активный уровень" } else { "Сделать активным (правый щелчок — выключить)" };
                let r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
                if r.clicked() {
                    if !st.on {
                        st.on = true;
                        send = true;
                    } else if i != active {
                        active = i;
                        send = true;
                    }
                } else if r.secondary_clicked() && on && st.on && i != active && enabled > 2 {
                    st.on = false;
                    send = true;
                }
                // Value: type a number, or drag the slider.
                let vc = if live { TXT } else { Color32::from_gray(0x53) };
                let vr = Rect::from_min_size(pos2(x(182.0), cy - k(12.0)), vec2(k(70.0), k(24.0)));
                if num_edit(ui, vr, ui.scope_id().with(("dpi", i)), &mut st.x, vc, live) {
                    (st.y, st.xy) = (st.x, false);
                    send = true;
                }
                let track = Rect::from_min_max(pos2(x(262.0), cy - k(2.5)), pos2(x(569.0), cy + k(2.5)));
                let (s, _) = track_slider(ui, ui.scope_id().with(("dpis", i)), track, k(10.5), &mut st.x, 100, 30000, 50, live);
                if s {
                    (st.y, st.xy) = (st.x, false);
                    send = true;
                }
            }
            goto(ui, top, last + k(85.0));
        });
        if send {
            self.cfg.mouse.stages = Some(stages.clone());
            self.save(|c| (c.mouse.stages, c.mouse.stages_on, c.mouse.active) = (Some(stages), Some(on), Some(active)));
            if let Some((st, a)) = self.cfg.mouse.dpi_for_device() {
                let text = format!("DPI: {}", st[a as usize - 1].0);
                self.run(move |d| done(dock(d)?.set_dpi_stages(&st, a), text), |_| {});
            }
        }
    }

    /// Stages read from the mouse when nothing is saved yet.
    fn stages_from_mouse(&self) -> Vec<DpiStage> {
        let mut st = default_stages();
        if let Some(m) = &self.mouse {
            for (i, &(x, y)) in m.stages.iter().enumerate().take(5) {
                st[i] = DpiStage { x, y, xy: x != y, on: true };
            }
            for s in st.iter_mut().skip(m.stages.len()) {
                s.on = false;
            }
        }
        st
    }

    fn poll_card(&mut self, ui: &mut Ui) {
        panel(ui, "Частота, с которой мышь сообщает компьютеру о своём положении.", |ui, top| {
            heading(ui, top, "ЧАСТОТА ОПРОСА");
            line_at(ui, top, 97.0, BODY);
            txt(ui, "Частота (Гц) обновления данных в секунду.", BODY, TXT);
            let Some(m) = &mut self.mouse else { return };
            // Through the dock: HyperPolling rates (2000 Hz and up need firmware 2.0.2.0).
            let rates: Vec<u16> = POLL_RATES.iter().map(|r| r.0).filter(|r| *r != 250).collect();
            goto(ui, top, k(120.0));
            let w = ui.available_width();
            let (row, _) = ui.allocate_exact_size(vec2(w, k(33.0)), Sense::hover());
            let gap = k(13.0);
            let bw = k(88.0).min((w - gap * 5.0) / 6.0);
            let mut picked = None;
            for (i, &hz) in rates.iter().enumerate() {
                let r = Rect::from_min_size(pos2(row.left() + i as f32 * (bw + gap), row.top()), vec2(bw, k(33.0)));
                if box_button(ui, r, &hz.to_string(), m.poll_hz == hz).clicked() && m.poll_hz != hz {
                    m.poll_hz = hz;
                    picked = Some(hz);
                }
            }
            if m.poll_hz > 1000 {
                goto(ui, top, k(164.5));
                let (clicked, end) = text_with_link(
                    ui,
                    "Более высокая частота опроса приведет к сокращению времени работы от аккумулятора и увеличению нагрузки на процессор, что может повлиять на частоту кадров. ",
                    "Подробнее",
                    Color32::from_gray(0xB0),
                );
                paint_external(ui.painter(), Rect::from_min_size(end + vec2(k(9.0), -k(7.0)), vec2(k(14.0), k(14.0))), Color32::from_gray(0xB0));
                if clicked {
                    crate::sensor_setup::shell_open("https://www.razer.com/technology/razer-hyperpolling");
                }
                goto(ui, top, k(264.0));
            } else {
                goto(ui, top, k(199.0));
            }
            if let Some(hz) = picked {
                self.run(move |d| done(dock(d)?.set_poll_rate(hz), format!("Частота опроса: {hz} Гц")), move |c| c.mouse.poll_hz = Some(hz));
            }
        });
    }

    // ------------------------------------------------------------ power

    pub(super) fn mouse_power(&mut self, ui: &mut Ui) {
        ui.add_space(k(25.0) - ui.spacing().item_spacing.y);
        cols(ui, self, |s, ui| {
            panel(ui, "Через сколько минут бездействия мышь засыпает.", |ui, top| {
                heading(ui, top, "БЕСПРОВОДНОЙ РЕЖИМ ЭНЕРГОСБЕРЕЖЕНИЯ");
                goto(ui, top, k(86.5));
                txt(ui, "Перейти в спящий режим после (минут) бездействия", BODY, TXT);
                if let Some(m) = &mut s.mouse {
                    goto(ui, top, k(120.5));
                    let mut min = (m.idle_s / 60).clamp(1, 15);
                    let send = bubble_slider(ui, &mut min, 1, 15, 1, ("1", "15"), "", true);
                    m.idle_s = min * 60;
                    if send {
                        s.run(move |d| done(dock(d)?.set_idle(min * 60), format!("Сон через {min} мин")), move |c| c.mouse.idle_s = Some(min * 60));
                    }
                }
                let h = ui.data(|d| d.get_temp::<f32>(power_h_id())).unwrap_or(0.0);
                goto(ui, top, k(315.0).max(h));
            });
        }, |s, ui| {
            panel(ui, "Экономия заряда, когда батарея почти разряжена.", |ui, top| {
                heading(ui, top, "РЕЖИМ ПОНИЖЕННОГО ЭНЕРГОПОТРЕБЛЕНИЯ");
                goto(ui, top, k(86.5));
                txt(ui, "Перейти в режим пониженного энергопотребления, если уровень заряда батареи ниже (%), когда устройство работает в беспроводном режиме.", BODY, TXT);
                if let Some(m) = &mut s.mouse {
                    ui.add_space(k(13.0));
                    let fast = m.poll_hz > 1000;
                    let mut pct = ((m.low_battery_pct as u16 + 2) / 5 * 5).clamp(5, 100);
                    let send = bubble_slider(ui, &mut pct, 5, 100, 5, ("5%", "100%"), "", !fast);
                    m.low_battery_pct = pct as u8;
                    if fast {
                        ui.add_space(k(16.5));
                        txt(ui, "Режим пониженного энергопотребления не поддерживается для частот опроса 2000 Гц и выше.", BODY, TXT);
                    }
                    if send {
                        let v = pct as u8;
                        s.run(move |d| done(dock(d)?.set_low_battery(v), format!("Порог: {v}%")), move |c| c.mouse.low_battery_pct = Some(v));
                    }
                }
                let used = ui.cursor().top() - top + k(46.0);
                let old = ui.data(|d| d.get_temp::<f32>(power_h_id())).unwrap_or(0.0);
                ui.data_mut(|d| d.insert_temp(power_h_id(), used));
                if (old - used).abs() > 0.5 {
                    ui.ctx().request_repaint();
                }
                goto(ui, top, k(315.0).max(used));
            });
        });
    }

    // ------------------------------------------------------ calibration

    pub(super) fn mouse_calibration(&mut self, ui: &mut Ui) {
        ui.add_space(k(25.0) - ui.spacing().item_spacing.y);
        centre_col(ui, |ui| {
            panel(ui, "", |ui, top| {
                heading(ui, top, "ИНТЕЛЛЕКТУАЛЬНОЕ ОТСЛЕЖИВАНИЕ");
                goto(ui, top, k(86.5));
                txt(ui, "Установка единой точки прекращения отслеживания на предпочитаемой высоте, независимо от того, на какой поверхности находится мышь.", BODY, TXT);
                let mut c = self.cfg.mouse.calibration;
                after(ui, top, k(153.0), k(24.5));
                let (mut ch, end) = tick(ui, &mut c.asymmetric, "Включить асимметричную настройку прекращения отслеживания");
                let y = ui.cursor().top() - k(12.0);
                help_icon(ui, pos2(end + k(15.0), y), "Отдельно задаёт высоту, на которой мышь перестаёт отслеживать движение при подъёме, и высоту, на которой начинает снова при опускании.");
                ui.add_space(k(40.5));
                if !c.asymmetric {
                    txt(ui, "РАССТОЯНИЕ ОТСЛЕЖИВАНИЯ", BODY, TXT);
                    ui.add_space(k(10.5));
                    let mut v = c.distance as u16;
                    ch |= step_slider(ui, &mut v, 1, 3, &["НИЗКАЯ", "СРЕДНЯЯ", "ВЫСОКАЯ"]);
                    c.distance = v as u8;
                    ui.add_space(k(21.5));
                } else {
                    txt(ui, "РАССТОЯНИЕ ОТРЫВА", BODY, TXT);
                    ui.add_space(k(8.0));
                    let mut lift = c.lift_off as u16;
                    ch |= bubble_slider(ui, &mut lift, 2, 26, 1, ("2", "26"), "", true);
                    ui.add_space(k(18.0));
                    txt(ui, "РАССТОЯНИЕ ПРИЗЕМЛЕНИЯ", BODY, TXT);
                    ui.add_space(k(8.0));
                    let mut land = (c.landing as u16).min(lift - 1);
                    ch |= bubble_slider(ui, &mut land, 1, 25, 1, ("1", "25"), "", true);
                    (c.lift_off, c.landing) = (lift as u8, land.min(lift - 1) as u8);
                    ui.add_space(k(14.0));
                    txt(ui, "Установка слишком малого расстояния приземления может привести к проблемам несовместимости с поверхностью.", BODY, DESC);
                    ui.add_space(k(22.0));
                }
                txt(ui, "СБРОС", BODY, TXT);
                ui.add_space(k(12.0));
                txt(ui, "Чтобы сбросить настройки мыши вручную, удерживайте левую и правую кнопки и колесо прокрутки мыши в течение 7 секунд.", BODY, TXT);
                ui.add_space(k(48.0));
                if ch {
                    self.cfg.mouse.calibration = c;
                    self.run(
                        move |d| done(dock(d)?.set_calibration(c.asymmetric, c.distance, c.lift_off, c.landing), "Калибровка применена"),
                        move |cfg| (cfg.mouse.calibration, cfg.mouse.calibration_set) = (c, true),
                    );
                }
            });
        });
    }

    // ------------------------------------------------------------- dock

    pub(super) fn dock_setup(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), k(356.0)), Sense::hover());
        let cx = area.center().x;
        dot_grid(ui, area, pos2(cx, area.top() + k(176.0)));
        let t = self.img.dock.clone();
        let size = t.resolution_vec2() * (k(271.0) / t.resolution_vec2().y);
        let img = Rect::from_min_size(pos2(cx + k(5.0) - size.x / 2.0, area.top() + k(43.0)), size);
        ui.painter().image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        centre_col(ui, |ui| {
            panel(ui, "Сопряжение мыши с Mouse Dock Pro открывает частоту опроса до 8000 Гц (HyperPolling).", |ui, top| {
                heading(ui, top, "HYPERPOLLING WIRELESS");
                let left = ui.max_rect().left() - 47.0;
                let x = |px: f32| left + k(px - 432.0);
                match self.paired {
                    Some(pid) => {
                        goto(ui, top, k(86.5));
                        let y0 = ui.cursor().top();
                        let right = ui.max_rect().right();
                        paint_hyperpolling(ui.painter(), pos2(x(508.0), top + k(627.0 - 513.0)), k(50.0), Color32::from_gray(0xCC));
                        // Button against the right edge, text between it and the icon.
                        let b = Rect::from_min_max(pos2(right - k(223.0), top + k(611.0 - 513.0)), pos2(right, top + k(644.0 - 513.0)));
                        let name = format!("{} White Edition", mouse_name(pid));
                        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
                            pos2(x(559.0), y0),
                            pos2(b.left() - k(15.0), y0 + 1000.0),
                        )));
                        let (clicked, _) = text_with_link(&mut child, "Выполнено сопряжение с ", &name, TXT);
                        if clicked {
                            self.open(Page::Mouse, 0);
                        }
                        let g = galley(ui, "Настройте частоту опроса до 8000 Гц.", SMALL, Color32::from_gray(0xAC), f32::INFINITY, false);
                        let gy = (top + k(663.0 - 513.0) - g.size().y / 2.0).max(child.min_rect().bottom() + k(10.0));
                        let at = Rect::from_min_size(pos2(x(559.0), gy), g.size());
                        let r = ui.interact(at, ui.scope_id().with("poll_hint"), Sense::click());
                        ui.painter().galley(at.min, g, TXT);
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() && self.mouse.is_some() {
                            self.open(Page::Mouse, 1);
                        }
                        let bottom = (top + k(220.0)).max(at.bottom() + k(52.0));
                        ui.allocate_exact_size(vec2(ui.available_width(), bottom - y0), Sense::hover());
                        if outline_button(ui, b, "ОТМЕНИТЬ СОПРЯЖЕНИЕ").clicked() {
                            self.confirm_unpair = true;
                        }
                    }
                    None => {
                        goto(ui, top, k(100.0));
                        if txt_link(ui, "Открыть Средство Сопряжения", BODY) {
                            self.pairing = Pairing::Loaded;
                        }
                        goto(ui, top, k(170.0));
                    }
                }
            });
            if self.confirm_unpair {
                ui.add_space(k(25.0));
                panel(ui, "", |ui, top| {
                    heading(ui, top, "ОТМЕНИТЬ СОПРЯЖЕНИЕ");
                    ui.add_space(k(20.0));
                    txt(ui, "Вы собираетесь отменить сопряжение своего устройства Razer с Razer Mouse Dock Pro. Действительно продолжить?", BODY, TXT);
                    ui.add_space(k(20.0));
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), k(33.0)), Sense::hover());
                    let r1 = Rect::from_min_size(row.min, vec2(k(140.0), k(33.0)));
                    let r2 = Rect::from_min_size(pos2(r1.right() + k(13.0), row.top()), vec2(k(160.0), k(33.0)));
                    if outline_button(ui, r1, "ОТМЕНА").clicked() {
                        self.confirm_unpair = false;
                    }
                    if box_button(ui, r2, "ПОДТВЕРДИТЬ", true).clicked() {
                        self.confirm_unpair = false;
                        if let Some(pid) = self.paired.take() {
                            self.run(move |d| done(dock(d)?.unpair(pid), "Сопряжение устройства отменено."), |_| {});
                        }
                    }
                    ui.add_space(k(40.0));
                });
            }
            if self.pairing != Pairing::Closed {
                ui.add_space(k(25.0));
                panel(ui, "", |ui, top| self.pairing_card(ui, top));
            }
        });
    }

    fn pairing_card(&mut self, ui: &mut Ui, top: f32) {
        heading(ui, top, "СРЕДСТВО СОПРЯЖЕНИЯ");
        let close = Rect::from_min_size(pos2(ui.max_rect().right() - k(100.0), top + k(38.0)), vec2(k(70.0), k(24.0)));
        let r = ui.interact(close, ui.scope_id().with("pair_close"), Sense::click());
        ui.painter().text(close.right_center(), Align2::RIGHT_CENTER, "Закрыть", FontId::proportional(BODY), if r.hovered() { Color32::WHITE } else { DESC });
        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.pairing = Pairing::Closed;
            return;
        }
        ui.add_space(k(20.0));
        txt(ui, "Сопряжение с совместимой мышью Razer позволяет разблокировать частоту опроса до 8000 Гц благодаря технологии HyperSpeed Wireless, обеспечивающей непревзойденную точность.", BODY, TXT);
        ui.add_space(k(14.0));
        txt(ui, "Держите устройство вблизи Razer Mouse Dock Pro", BODY, DESC);
        ui.add_space(k(8.0));
        for t in [
            "Убедитесь, что устройство находится в режиме HyperSpeed (2,4 ГГц)",
            "Убедитесь, что устройство не подключено через USB-порт.",
            "Извлеките донгл устройства, если он подключен к системе.",
            "Чтобы устройство можно было обнаружить, нажмите и удерживайте на нем любую клавишу.",
        ] {
            txt(ui, &format!("•  {t}"), BODY, TXT);
            ui.add_space(k(4.0));
        }
        ui.add_space(k(16.0));
        ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
        let state = self.pairing.clone();
        match state {
            Pairing::Loaded | Pairing::NotFound => {
                if state == Pairing::NotFound {
                    txt(ui, "Устройство не найдено", BODY, Color32::LIGHT_RED);
                }
                let label = if state == Pairing::NotFound { "СКАНИРОВАТЬ ПОВТОРНО" } else { "ДОБАВИТЬ" };
                let (b, _) = ui.allocate_exact_size(vec2(k(223.0), k(33.0)), Sense::hover());
                if outline_button(ui, b, label).clicked() {
                    self.pairing = Pairing::Scanning;
                    let tx = self.pair_tx.clone();
                    self.run(
                        move |d| {
                            dock(d)?.start_scan().map_err(|e| e.to_string())?;
                            let found = hidapi::HidApi::new().map(|api| synapse_lite::devices::scan_results(&api, 10)).unwrap_or_default();
                            let _ = tx.send(found);
                            Ok("Сканирование завершено".into())
                        },
                        |_| {},
                    );
                }
            }
            Pairing::Scanning => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    txt(ui, "Сканирование...", BODY, TXT);
                });
            }
            Pairing::Found(list) => {
                txt(ui, "Устройство Найдено", BODY, TXT);
                txt(ui, "Выберите устройство для сопряжения.", BODY, DESC);
                for pid in list {
                    ui.horizontal(|ui| {
                        txt(ui, &format!("МЫШЬ · {}", mouse_name(pid)), BODY, TXT);
                        let (b, _) = ui.allocate_exact_size(vec2(k(240.0), k(33.0)), Sense::hover());
                        if outline_button(ui, b, "ВЫПОЛНИТЬ СОПРЯЖЕНИЕ").clicked() {
                            self.pairing = Pairing::Pairing;
                            self.run(move |d| done(dock(d)?.pair(pid), "Сопряжение завершено."), |_| {});
                        }
                    });
                }
            }
            Pairing::Pairing => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    txt(ui, "Сопряжение...", BODY, TXT);
                });
            }
            Pairing::Done(t) => {
                txt(ui, &t, BODY, TXT);
            }
            Pairing::Closed => {}
        }
        ui.add_space(k(40.0));
    }
}

/// Wrapped text ending in an underlined link; returns (link clicked, end of the text).
fn text_with_link(ui: &mut Ui, plain: &str, link: &str, color: Color32) -> (bool, egui::Pos2) {
    let f = FontId::proportional(BODY);
    let mut job = LayoutJob::default();
    let lh = Some((BODY * 1.27).round());
    job.append(plain, 0.0, TextFormat { font_id: f.clone(), color, line_height: lh, ..Default::default() });
    let lc = TXT;
    job.append(link, 0.0, TextFormat { font_id: f, color: lc, line_height: lh, underline: Stroke::new(1.0, lc), ..Default::default() });
    job.wrap.max_width = ui.available_width();
    let g = ui.painter().layout_job(job);
    let (rect, r) = ui.allocate_exact_size(g.size(), Sense::click());
    let at_link = r.hover_pos().is_some_and(|p| g.cursor_from_pos(p - rect.min).index.0 >= plain.chars().count());
    if at_link {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let end = g.rows.last().map_or(rect.min, |row| rect.min + vec2(row.rect().right(), row.rect().center().y));
    ui.painter().galley(rect.min, g, color);
    (r.clicked() && at_link, end)
}

/// Borderless number field (DPI values); true when a new value was typed.
fn num_edit(ui: &mut Ui, rect: Rect, id: egui::Id, v: &mut u16, color: Color32, enabled: bool) -> bool {
    let mut s = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| v.to_string());
    let edit = egui::TextEdit::singleline(&mut s)
        .id(id)
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .font(FontId::proportional(BODY))
        .text_color(color)
        .desired_width(rect.width())
        .interactive(enabled);
    let r = ui.put(rect, edit);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, s.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    if r.lost_focus() {
        if let Ok(n) = s.trim().parse::<u32>() {
            let n = (n.clamp(100, 30000) / 50 * 50) as u16;
            if n != *v {
                *v = n;
                return true;
            }
        }
    }
    false
}
