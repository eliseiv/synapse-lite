//! Laptop tabs ПРОИЗВОДИТЕЛЬНОСТЬ, ЭКРАН, АККУМУЛЯТОР, and the Synapse-look
//! controls all laptop tabs share. Sizes and colours were measured on the
//! reference screens (1600 px ≈ 1.033 × the window).
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Layout, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};
use synapse_lite::config::on_mains;
use synapse_lite::devices::{BLADE_FAN_DEFAULT, BLADE_FAN_MAX, BLADE_FAN_MIN, PowerMode};

use super::super::{App, blade, done};
use crate::widgets::{BG, CARD, GREEN, head};

// ------------------------------------------------------------ look

pub const TXT: Color32 = Color32::from_gray(0xE6);
pub const SUB: Color32 = Color32::from_gray(0xB4);
pub const EDGE: Color32 = Color32::from_gray(0x4A);
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x9A, 0x11);
/// Synapse's 14 px body text (egui sizes are ~1.17 × CSS px for Roboto).
pub const BODY: f32 = 16.4;
/// 16 px text: tile names, caps sub-headings.
pub const BIG: f32 = 17.4;
/// 13 px text.
pub const SMALL: f32 = 14.4;
pub const TITLE: f32 = 18.5;
/// Gap between cards and between the two columns.
pub const GAP: f32 = 25.0;
/// Width of the single centred card (ПРОИЗВОДИТЕЛЬНОСТЬ, АККУМУЛЯТОР).
pub const NARROW: f32 = 712.0;

pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn gap(ui: &mut Ui, h: f32) {
    ui.add_space(h);
}

/// Wrapped text in one colour.
pub fn text(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    ui.add(egui::Label::new(RichText::new(s).font(font(size)).color(color)).wrap())
}

/// Underlined link; true on click.
pub fn slink(ui: &mut Ui, s: &str, size: f32) -> bool {
    let r = ui.add(egui::Label::new(RichText::new(s).font(font(size)).color(TXT).underline()).sense(Sense::click()));
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Disabled controls fade like Synapse's (to about a third).
pub fn synapse_fade(ui: &mut Ui) {
    ui.visuals_mut().disabled_alpha = 0.32;
}

/// Card: dark panel, Synapse padding, optional «?» tip in the corner.
pub fn scard<R>(ui: &mut Ui, help: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let r = egui::Frame::new()
        .fill(CARD)
        .corner_radius(2)
        .inner_margin(egui::Margin { left: 48, right: 48, top: 38, bottom: 36 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
            synapse_fade(ui);
            add(ui)
        });
    if !help.is_empty() {
        help_icon(ui, r.response.rect.right_top() + vec2(-20.0, 19.5), help);
    }
    r.inner
}

/// Grey «?» circle with a tooltip.
pub fn help_icon(ui: &mut Ui, c: Pos2, tip: &str) {
    let rect = Rect::from_center_size(c, Vec2::splat(18.0));
    let id = ui.scope_id().with(("help", (c.x * 10.0) as i32, (c.y * 10.0) as i32));
    let resp = ui.interact(rect, id, Sense::hover());
    let p = ui.painter();
    p.circle_filled(c, 9.0, Color32::from_gray(if resp.hovered() { 0x66 } else { 0x4A }));
    p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, "?", FontId::proportional(13.5), Color32::WHITE);
    resp.on_hover_text(tip);
}

/// Green card heading.
pub fn stitle(ui: &mut Ui, s: &str) -> Response {
    ui.label(RichText::new(s).font(head(TITLE)).color(GREEN))
}

/// Card title row: green heading, optional switch after it and a «FN + key»
/// badge on the right. True when the switch was flipped.
pub fn title_row(ui: &mut Ui, s: &str, toggle: Option<&mut bool>, badge_key: Option<&str>) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let g = ui.painter().layout_no_wrap(s.to_string(), head(TITLE), GREEN);
    let w = g.size().x;
    ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, GREEN);
    let mut changed = false;
    if let Some(on) = toggle {
        let r = Rect::from_min_size(pos2(rect.left() + w + 12.5, rect.center().y - 10.0), vec2(38.0, 20.0));
        changed = toggle_at(ui, r, on, ui.make_persistent_id(("toggle", s)));
    }
    if let Some(k) = badge_key {
        badge_at(ui, pos2(rect.right() - 12.0, rect.center().y), k);
    }
    changed
}

/// Synapse switch: grey track with a dark knob on the left when off, green
/// track with the knob on the right when on.
pub fn toggle_at(ui: &mut Ui, rect: Rect, on: &mut bool, id: egui::Id) -> bool {
    let resp = ui.interact(rect, id, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let p = ui.painter();
    let r = rect.height() / 2.0;
    let track = lerp_color(Color32::from_gray(0x70), GREEN, t);
    p.rect_filled(rect, r, track);
    let x = egui::lerp(rect.left() + r..=rect.right() - r, t);
    let c = pos2(x, rect.center().y);
    p.circle_filled(c, egui::lerp(r - 0.5..=r - 3.0, t), CARD);
    if t < 1.0 {
        p.circle_stroke(c, r - 0.8, Stroke::new(1.3 * (1.0 - t), Color32::from_gray(0x78)));
    }
    resp.clicked()
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| egui::lerp(x as f32..=y as f32, t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// «FN + key» badge; `right_mid` is the right end of the key box.
pub fn badge_at(ui: &mut Ui, right_mid: Pos2, key: &str) {
    let p = ui.painter();
    let size = vec2(55.0, 32.0);
    let key_box = Rect::from_min_size(pos2(right_mid.x - size.x, right_mid.y - size.y / 2.0), size);
    let fn_box = key_box.translate(vec2(-size.x - 34.0, 0.0));
    for (b, s) in [(fn_box, "FN"), (key_box, key)] {
        p.rect(b, 2, Color32::from_gray(0x29), Stroke::new(1.0, Color32::from_gray(0x49)), StrokeKind::Inside);
        p.text(b.center(), Align2::CENTER_CENTER, s, font(BODY), Color32::from_gray(0xCD));
    }
    p.text(pos2(key_box.left() - 17.0, right_mid.y), Align2::CENTER_CENTER, "+", font(BODY), Color32::from_gray(0xCD));
}

/// Badge laid out in the flow, left-aligned with an indent.
pub fn badge_row(ui: &mut Ui, indent: f32, key: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    badge_at(ui, pos2(rect.left() + indent + 55.0 * 2.0 + 34.0, rect.center().y), key);
}

/// Checkbox with Synapse's 23 px box; the label wraps under itself.
pub fn scheck(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let w = ui.available_width();
    let g = ui.painter().layout(label.to_string(), font(BODY), TXT, w - 37.0);
    let h = g.size().y.max(24.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let first = g.rows.first().map_or(h / 2.0, |r| r.rect().center().y);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    let b = Rect::from_center_size(pos2(rect.left() + 11.5, rect.top() + first.max(12.0)), Vec2::splat(23.0));
    if *on {
        p.rect_filled(b, 2, GREEN);
        check_mark(p, b, Color32::from_gray(0x11));
    } else {
        p.rect_stroke(b, 2, Stroke::new(1.4, Color32::from_gray(0x67)), StrokeKind::Inside);
    }
    let ty = if h > g.size().y { (h - g.size().y) / 2.0 } else { 0.0 };
    p.galley(pos2(rect.left() + 37.0, rect.top() + ty), g, TXT);
    resp.clicked()
}

/// An always-on item (no box, only the green tick), as «Выключить клавишу Windows».
pub fn scheck_fixed(ui: &mut Ui, label: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter();
    let b = Rect::from_center_size(pos2(rect.left() + 11.5, rect.center().y), Vec2::splat(23.0));
    check_mark(p, b, GREEN);
    p.text(pos2(rect.left() + 37.0, rect.center().y), Align2::LEFT_CENTER, label, font(BODY), TXT);
}

fn check_mark(p: &egui::Painter, b: Rect, c: Color32) {
    let a = b.min;
    p.line(vec![a + vec2(4.5, 12.0), a + vec2(9.5, 17.0), a + vec2(19.0, 6.0)], Stroke::new(2.6, c));
}

/// Radio button: grey ring, green dot when chosen; optional second line.
pub fn sradio(ui: &mut Ui, on: bool, label: &str, sub: &str) -> bool {
    let h = if sub.is_empty() { 24.0 } else { 46.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let c = pos2(rect.left() + 12.0, rect.top() + 12.0);
    p.circle_stroke(c, 11.0, Stroke::new(1.5, Color32::from_gray(if resp.hovered() { 0x90 } else { 0x67 })));
    if on {
        p.circle_filled(c, 7.0, GREEN);
    }
    p.text(pos2(rect.left() + 37.0, c.y), Align2::LEFT_CENTER, label, font(BODY), TXT);
    if !sub.is_empty() {
        p.text(pos2(rect.left() + 37.0, c.y + 22.0), Align2::LEFT_CENTER, sub, font(BODY), SUB);
    }
    resp.clicked()
}

/// The four-pane Windows logo.
pub fn win_logo(p: &egui::Painter, r: Rect) {
    let h = (r.width() - 3.0) / 2.0;
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let q = Rect::from_min_size(r.min + vec2(dx * (h + 3.0), dy * (h + 3.0)), Vec2::splat(h));
        p.rect_filled(q, 0, Color32::from_gray(0xE6));
    }
}

/// «Open externally» arrow-in-a-box icon.
pub fn ext_icon(p: &egui::Painter, r: Rect, c: Color32) {
    let s = Stroke::new(2.0, c);
    let (l, t, rr, b) = (r.left(), r.top(), r.right(), r.bottom());
    p.line(vec![pos2(l + r.width() * 0.45, t), pos2(l, t), pos2(l, b), pos2(rr, b), pos2(rr, t + r.height() * 0.55)], s);
    p.line_segment([pos2(l + r.width() * 0.4, b - r.height() * 0.4), pos2(rr, t)], s);
    p.add(Shape::convex_polygon(
        vec![pos2(rr + 1.0, t - 1.0), pos2(rr - 7.0, t - 1.0), pos2(rr + 1.0, t + 7.0)],
        c,
        Stroke::NONE,
    ));
}

/// Synapse's pill switch. `cell` fixes every cell's width; true on change.
pub fn pill<T: PartialEq + Copy>(
    ui: &mut Ui, cur: &mut T, items: &[(T, &str)], height: f32, size: f32, cell: Option<f32>,
) -> bool {
    let galleys: Vec<_> = items
        .iter()
        .map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), font(size), Color32::PLACEHOLDER))
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| cell.unwrap_or(g.size().x + 30.0)).collect();
    let inset = 5.0;
    let width = widths.iter().sum::<f32>() + 2.0 * inset;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, height / 2.0, CARD, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    let mut x = rect.left() + inset;
    let mut changed = false;
    for (i, (((v, _), g), w)) in items.iter().zip(galleys).zip(widths).enumerate() {
        let c = Rect::from_min_size(pos2(x, rect.top() + inset), vec2(w, height - 2.0 * inset));
        x += w;
        let r = ui.interact(c, resp.id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if r.clicked() && *cur != *v {
            *cur = *v;
            changed = true;
        }
        let on = *cur == *v;
        if on {
            p.rect_filled(c, c.height() / 2.0, GREEN);
        }
        let col = if on { Color32::from_gray(0x11) } else if r.hovered() { Color32::WHITE } else { TXT };
        p.galley(c.center() - g.size() / 2.0, g, col);
    }
    changed
}

/// Lay out `add` centred in a row `w` wide and `h` tall.
pub fn centered<R>(ui: &mut Ui, w: f32, h: f32, salt: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let r = Rect::from_center_size(row.center(), vec2(w.min(row.width()), h));
    let mut child = ui.new_child(
        UiBuilder::new().id_salt(salt).max_rect(r).layout(Layout::left_to_right(Align::Center)),
    );
    add(&mut child)
}

/// One column of width `w` centred on the page.
pub fn narrow<R>(ui: &mut Ui, w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let full = ui.available_width();
    let w = w.min(full);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(((full - w) / 2.0).max(0.0));
        ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = vec2(10.0, GAP);
            add(ui)
        })
        .inner
    })
    .inner
}

/// Two columns 25 px apart (one under the other when the window is narrow).
pub fn columns<S>(ui: &mut Ui, s: &mut S, left: impl FnOnce(&mut S, &mut Ui), right: impl FnOnce(&mut S, &mut Ui)) {
    let w = ui.available_width();
    ui.spacing_mut().item_spacing.y = GAP;
    if w < 820.0 {
        left(s, ui);
        right(s, ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let size = vec2((w - GAP) / 2.0, 0.0);
        let col = |ui: &mut Ui| {
            ui.set_width(size.x);
            ui.spacing_mut().item_spacing = vec2(10.0, GAP);
        };
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            col(ui);
            left(s, ui)
        });
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            col(ui);
            right(s, ui)
        });
    });
}

/// How a value slider is drawn.
pub struct SliderLook<'a> {
    /// Track colour beyond the value.
    pub rest: Color32,
    /// Value the green fill starts from (Synapse's battery slider starts at 50).
    pub fill_from: u16,
    /// Axis ends (wider than the allowed range on the battery slider).
    pub axis: (u16, u16),
    pub bubble: bool,
    /// Labels under the track: value and text.
    pub marks: &'a [(u16, &'a str)],
}

/// Synapse slider (7 px track, 21 px knob, value bubble above); true once let go.
pub fn sslider(ui: &mut Ui, v: &mut u16, min: u16, max: u16, step: u16, look: &SliderLook) -> bool {
    let w = ui.available_width();
    let top = if look.bubble { 30.0 } else { 0.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(w, top + 12.0 + 25.0 + 10.0), Sense::click_and_drag());
    let r = r.on_hover_cursor(CursorIcon::PointingHand);
    let cy = rect.top() + top + 10.5;
    let (a0, a1) = (look.axis.0 as f32, look.axis.1 as f32);
    let inset = if look.bubble { 10.0 } else { 0.0 };
    let track = Rect::from_min_max(pos2(rect.left() + inset, cy - 3.5), pos2(rect.right() - inset, cy + 3.5));
    let x_of = |val: f32| track.left() + (val - a0) / (a1 - a0) * track.width();
    if let Some(pp) = r.interact_pointer_pos() {
        let raw = a0 + ((pp.x - track.left()) / track.width()).clamp(0.0, 1.0) * (a1 - a0);
        *v = (((raw / step as f32).round() * step as f32) as u16).clamp(min, max);
    }
    let p = ui.painter();
    let x = x_of(*v as f32);
    p.rect_filled(track, 3.5, look.rest);
    let from = x_of(look.fill_from as f32);
    p.rect_filled(Rect::from_min_max(pos2(from.min(x), track.top()), pos2(x, track.bottom())), 3.5, GREEN);
    p.circle_filled(pos2(x, cy), 10.5, GREEN);
    if look.bubble {
        bubble(p, pos2(x, cy - 30.0), &v.to_string(), rect);
    }
    for (val, s) in look.marks {
        let mx = x_of(*val as f32);
        let align = if mx <= track.left() + 1.0 {
            Align2::LEFT_CENTER
        } else if mx >= track.right() - 1.0 {
            Align2::RIGHT_CENTER
        } else {
            Align2::CENTER_CENTER
        };
        let at = match align {
            Align2::LEFT_CENTER => rect.left(),
            Align2::RIGHT_CENTER => rect.right(),
            _ => mx,
        };
        p.text(pos2(at, cy + 26.0), align, *s, font(BODY), TXT);
    }
    r.drag_stopped() || r.clicked()
}

/// Green value box above a slider knob, kept inside `bounds`.
fn bubble(p: &egui::Painter, c: Pos2, s: &str, bounds: Rect) {
    let g = p.layout_no_wrap(s.to_string(), font(14.5), Color32::from_gray(0x11));
    let w = g.size().x + 15.0;
    let x = c.x.clamp(bounds.left() + w / 2.0, bounds.right() + 6.0 - w / 2.0);
    let b = Rect::from_center_size(pos2(x, c.y), vec2(w, 25.0));
    p.rect_filled(b, 2, GREEN);
    p.galley(b.center() - g.size() / 2.0, g, Color32::from_gray(0x11));
}

/// Two-line framed tile (native display mode).
fn line_tile(ui: &mut Ui, s: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(156.0, 54.0), Sense::hover());
    let p = ui.painter();
    p.rect_stroke(rect, 2, Stroke::new(1.0, if on { GREEN } else { Color32::from_gray(0x55) }), StrokeKind::Inside);
    let g = p.layout(s.to_string(), font(BODY), TXT, rect.width());
    let g = {
        let mut job = (*g.job).clone();
        job.halign = Align::Center;
        p.layout_job(job)
    };
    p.galley(pos2(rect.center().x, rect.center().y - g.size().y / 2.0), g, TXT);
    r
}

// ------------------------------------------------------------ mode tiles

/// Mode tile: framed box, round icon, name.
fn mode_tile(ui: &mut Ui, size: Vec2, m: PowerMode, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let r = r.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    let edge = if on { GREEN } else if r.hovered() { Color32::from_gray(0x80) } else { Color32::from_gray(0x47) };
    p.rect(rect, 2, if on { BG } else { CARD }, Stroke::new(1.0, edge), StrokeKind::Inside);
    let c = pos2(rect.center().x, rect.top() + 37.0);
    let col = if on { GREEN } else { TXT };
    mode_icon(p, c, m, col);
    p.text(pos2(rect.center().x, rect.top() + 83.0), Align2::CENTER_CENTER, m.label(), font(18.7), TXT);
    r
}

fn mode_icon(p: &egui::Painter, c: Pos2, m: PowerMode, col: Color32) {
    let s = Stroke::new(2.2, col);
    p.circle_stroke(c, 23.0, s);
    let at = |a: f32, d: f32| c + d * vec2(a.sin(), -a.cos());
    match m {
        PowerMode::Balanced => {
            for i in 0..7 {
                let a = -1.9 + i as f32 * (3.8 / 6.0);
                p.line_segment([at(a, 14.0), at(a, 17.5)], Stroke::new(1.8, col));
            }
            p.add(Shape::convex_polygon(vec![c + vec2(-2.4, 3.0), c + vec2(0.0, -12.0), c + vec2(2.4, 3.0)], col, Stroke::NONE));
            p.circle_filled(c + vec2(0.0, 3.0), 2.6, col);
        }
        PowerMode::Silent => {
            p.circle_stroke(c, 3.2, Stroke::new(1.8, col));
            for i in 0..7 {
                let a = i as f32 * std::f32::consts::TAU / 7.0;
                let pts: Vec<Pos2> = (0..6).map(|k| {
                    let t = k as f32 / 5.0;
                    at(a + t * 0.9, 5.0 + t * 10.0)
                }).collect();
                p.line(pts, Stroke::new(2.6, col));
            }
        }
        PowerMode::Turbo => {
            let pts: Vec<Pos2> = (0..=30).map(|k| at(2.4 - k as f32 * (4.6 / 30.0) + std::f32::consts::PI, 14.5)).collect();
            p.line(pts, Stroke::new(3.0, col));
            p.line_segment([c, at(2.3, 12.0)], Stroke::new(3.0, col));
        }
        PowerMode::Custom => {
            p.circle_stroke(c, 5.0, Stroke::new(1.8, col));
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                p.line_segment([at(a, 9.0), at(a, 13.0)], Stroke::new(4.0, col));
            }
            p.circle_stroke(c, 10.0, Stroke::new(1.8, col));
        }
    }
}

/// Small fan glyph for the fan-speed slider ends.
fn fan_glyph(p: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    let at = |a: f32, d: f32| c + d * vec2(a.sin(), -a.cos());
    p.circle_stroke(c, r, Stroke::new(1.6, col));
    p.circle_filled(c, r * 0.22, col);
    for i in 0..6 {
        let a = i as f32 * std::f32::consts::TAU / 6.0;
        let pts: Vec<Pos2> = (0..5).map(|k| at(a + k as f32 * 0.18, r * (0.35 + k as f32 * 0.13))).collect();
        p.line(pts, Stroke::new(2.4, col));
    }
}

/// Box tabs «От Сети / От Батареи» over a full-width rule.
fn box_tabs(ui: &mut Ui, cur: &mut bool, items: &[(bool, &str)]) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 37.0), Sense::hover());
    let p = ui.painter().clone();
    let line = Color32::from_gray(0x53);
    let mut x = rect.left();
    let mut changed = false;
    for (i, (v, s)) in items.iter().enumerate() {
        let g = p.layout_no_wrap(s.to_string(), font(BODY), Color32::PLACEHOLDER);
        let tab = Rect::from_min_size(pos2(x, rect.top()), vec2(g.size().x + 36.0, rect.height()));
        x = tab.right();
        let r = ui.interact(tab, resp.id.with(i), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if r.clicked() && *cur != *v {
            *cur = *v;
            changed = true;
        }
        let on = *cur == *v;
        p.rect_filled(tab, 0, if on { CARD } else { BG });
        p.rect_stroke(tab, 0, Stroke::new(1.0, line), StrokeKind::Inside);
        if on {
            p.line_segment([tab.left_bottom() + vec2(1.0, -0.5), tab.right_bottom() + vec2(-1.0, -0.5)], Stroke::new(1.0, CARD));
        }
        let c = if on { GREEN } else if r.hovered() { Color32::WHITE } else { TXT };
        p.galley(tab.center() - g.size() / 2.0, g, c);
    }
    p.line_segment([pos2(x, rect.bottom() - 0.5), pos2(rect.right(), rect.bottom() - 0.5)], Stroke::new(1.0, line));
    changed
}

/// Value box with a ▾ opening a list (battery limit).
fn dropdown(ui: &mut Ui, id: &str, cur: &mut u16, values: &[u16]) -> bool {
    let pid = ui.make_persistent_id(("dropdown", id));
    let mut open = ui.data(|d| d.get_temp::<bool>(pid).unwrap_or(false));
    let (rect, resp) = ui.allocate_exact_size(vec2(74.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_stroke(rect, 1, Stroke::new(1.0, if resp.hovered() { GREEN } else { Color32::from_gray(0x49) }), StrokeKind::Inside);
    p.text(pos2(rect.left() + 8.0, rect.center().y), Align2::LEFT_CENTER, cur.to_string(), font(BODY), TXT);
    let a = pos2(rect.right() - 24.0, rect.center().y - 3.0);
    p.add(Shape::convex_polygon(vec![a, a + vec2(11.0, 0.0), a + vec2(5.5, 6.0)], TXT, Stroke::NONE));
    if resp.clicked() {
        open = !open;
    }
    let mut changed = false;
    if open {
        let area = egui::Area::new(pid.with("list"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, Color32::from_gray(0x49))).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for &v in values {
                        let (r, s) = ui.allocate_exact_size(vec2(rect.width(), 30.0), Sense::click());
                        if s.hovered() || v == *cur {
                            ui.painter().rect_filled(r, 0, Color32::from_gray(if s.hovered() { 0x3A } else { 0x2C }));
                        }
                        let c = if v == *cur { GREEN } else { TXT };
                        ui.painter().text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, v.to_string(), font(BODY), c);
                        if s.clicked() {
                            changed = *cur != v;
                            *cur = v;
                            open = false;
                        }
                    }
                });
            });
        let pressed_elsewhere = ui.input(|i| i.pointer.any_pressed())
            && !resp.contains_pointer()
            && !area.response.contains_pointer();
        if pressed_elsewhere || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            open = false;
        }
    }
    ui.data_mut(|d| d.insert_temp(pid, open));
    changed
}

// ------------------------------------------------------------ pages

const PERF_TIP: &str = "Различные режимы позволяют изменять производительность системы, скорость вращения вентиляторов и энергопотребление для более эффективного выполнения различных задач.\n\nСбалансированный — система автоматически изменяет уровни питания в соответствии с нагрузкой.\nБесшумный - Система автоматически подстраивает параметры для снижения уровня шума.\nТурбо - Рекомендуется для приложений, использующих видеокарту Nvidia.\nПользовательский — система будет использовать предпочитаемые вами уровни питания ЦП и ГП.";

impl App {
    /// Save one power source's settings; send them if that source is in use.
    fn send_perf(&mut self, battery: bool) {
        let p = if battery { self.perf[1].for_battery() } else { self.perf[0] };
        let active = battery != on_mains();
        if active {
            self.mode = p.mode;
            self.run(
                move |d| done(blade(d)?.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan), format!("Режим: {}", p.mode.label())),
                move |c| *if battery { &mut c.blade.battery } else { &mut c.blade.ac } = Some(p),
            );
        } else {
            self.save(|c| *if battery { &mut c.blade.battery } else { &mut c.blade.ac } = Some(p));
            let when = if battery { "при работе от батареи" } else { "при подключении к сети" };
            self.note(Ok(format!("Сохранено, будет применено {when}")));
        }
    }

    pub(in super::super) fn blade_performance(&mut self, ui: &mut Ui) {
        gap(ui, 17.0);
        narrow(ui, NARROW, |ui| scard(ui, PERF_TIP, |ui| self.perf_card(ui)));
    }

    fn perf_card(&mut self, ui: &mut Ui) {
        title_row(ui, "РЕЖИМЫ ПРОИЗВОДИТЕЛЬНОСТИ", None, Some("P"));
        gap(ui, 26.0);
        box_tabs(ui, &mut self.perf_battery, &[(false, "От Сети"), (true, "От Батареи")]);
        let bat = self.perf_battery;
        if bat == on_mains() {
            gap(ui, 12.0);
            text(ui, if bat {
                "Внесенные изменения будут применены после отключения от сети."
            } else {
                "Внесенные изменения будут применены после подключения"
            }, BODY, ORANGE);
        }
        gap(ui, 29.0);
        // On battery Synapse offers only the balanced mode.
        let modes: &[PowerMode] = if bat {
            &[PowerMode::Balanced]
        } else {
            &[PowerMode::Balanced, PowerMode::Silent, PowerMode::Turbo, PowerMode::Custom]
        };
        let p = &mut self.perf[bat as usize];
        let mut send = false;
        let tile = vec2((ui.available_width() - 24.0) / 2.0, 106.0);
        for pair in modes.chunks(2) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                for &m in pair {
                    if mode_tile(ui, tile, m, p.mode == m).clicked() && p.mode != m {
                        p.mode = m;
                        send = true;
                    }
                }
            });
            gap(ui, 24.0);
        }
        if p.mode == PowerMode::Custom {
            gap(ui, 4.0);
            let row = |ui: &mut Ui, name: &str, add: &mut dyn FnMut(&mut Ui) -> bool| -> bool {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, font(BODY), TXT);
                    add(ui)
                })
                .inner
            };
            send |= row(ui, "CPU", &mut |ui| {
                pill(ui, &mut p.cpu, &[(0, "Низкая"), (1, "Средняя"), (2, "Высокая"), (3, "Усиление")], 40.0, BODY, None)
            });
            gap(ui, 14.0);
            send |= row(ui, "GPU", &mut |ui| pill(ui, &mut p.gpu, &[(0, "Низкая"), (1, "Средняя"), (2, "Высокая")], 40.0, BODY, None));
            gap(ui, 18.0);
            let allowed = p.cpu >= 3 && p.gpu >= 2;
            ui.add_enabled_ui(allowed, |ui| {
                let mut on = p.max_fan && allowed;
                if scheck(ui, &mut on, "Режим максимальной скорости вращения вентиляторов") {
                    p.max_fan = on;
                    send = true;
                }
            });
            gap(ui, 6.0);
            ui.horizontal(|ui| {
                ui.add_space(37.0);
                text(ui, if allowed {
                    "Установка постоянной максимальной скорости вращения вентиляторов (об/мин) для лучшей производительности"
                } else {
                    "Параметр доступен, только когда для ЦП установлен режим «Ускорение», а для ГП — режим «Высокая»."
                }, BODY, SUB);
            });
            gap(ui, 24.0);
        }
        // Fan speed: balanced and turbo, on mains only (as in Synapse).
        if !bat && p.mode.has_fan_control() {
            gap(ui, 1.0);
            text(ui, "Скорость вращения вентиляторов", BODY, TXT);
            gap(ui, 13.0);
            let f = if p.mode == PowerMode::Turbo { &mut p.turbo } else { &mut p.balanced };
            if sradio(ui, !f.manual, "Автоматически (по умолчанию)", "Система автоматически регулирует скорость вращения вентилятора.") && f.manual {
                f.manual = false;
                send = true;
            }
            gap(ui, 11.0);
            if sradio(ui, f.manual, "Вручную", "Установка точного значения скорости вращения вентилятора.") && !f.manual {
                f.manual = true;
                send = true;
            }
            gap(ui, 4.0);
            let manual = f.manual;
            ui.add_enabled_ui(manual, |ui| send |= fan_slider(ui, &mut f.rpm));
        }
        if send {
            self.send_perf(bat);
        }
    }

    pub(in super::super) fn blade_battery(&mut self, ui: &mut Ui) {
        gap(ui, 17.0);
        let tip = "Продлите срок службы батареи, ограничив максимальный уровень заряда до 80% или ниже.\n\nБолее низкое значение максимального заряда обеспечит больший срок службы, однако заряжать батарею придется чаще.";
        narrow(ui, NARROW, |ui| scard(ui, tip, |ui| self.battery_card(ui)));
    }

    fn battery_card(&mut self, ui: &mut Ui) {
        if title_row(ui, "ОПТИМИЗАТОР СОСТОЯНИЯ БАТАРЕИ", Some(&mut self.charge_on), None) {
            self.full_charge_once &= self.charge_on;
            self.send_charge();
        }
        gap(ui, 27.0);
        let on = self.charge_on;
        let mut send = false;
        ui.add_enabled_ui(on, |ui| {
            text(ui, "Батарея прекратит заряжаться, когда заряд достигнет предельного значения (%).", BODY, TXT);
            gap(ui, 24.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let values: Vec<u16> = (50..=100).step_by(5).collect();
                send |= dropdown(ui, "charge", &mut self.charge, &values);
                ui.label(RichText::new("%").font(font(BODY)).color(TXT));
            });
            gap(ui, 16.0);
            let look = SliderLook {
                rest: Color32::from_gray(0x21),
                fill_from: 50,
                axis: (0, 100),
                bubble: false,
                marks: &[(0, "0"), (50, "50"), (100, "100")],
            };
            send |= sslider(ui, &mut self.charge, 50, 100, 5, &look);
            gap(ui, 4.0);
            let mut once = self.full_charge_once;
            if scheck(ui, &mut once, "Разрешить системе полностью зарядиться один раз.") {
                self.full_charge_once = once;
                send = true;
            }
        });
        gap(ui, 15.0);
        badge_row(ui, 12.0, "B");
        gap(ui, 2.0);
        ui.add_enabled_ui(on, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(37.0);
                text(ui, "Оптимизатор состояния батареи повторно включается после полной зарядки батареи", BODY, SUB);
            });
        });
        gap(ui, 10.0);
        if send {
            self.send_charge();
        }
    }

    /// Charge limit; «one full charge» turns the limit off until the tray sees 100 %.
    fn send_charge(&mut self) {
        let (on, t, once) = (self.charge_on, self.charge as u8, self.full_charge_once);
        let limit = on && !once;
        let text = match (on, once) {
            (false, _) => "Оптимизатор состояния батареи выключен".to_string(),
            (true, true) => "Батарея зарядится до 100%, затем ограничение включится снова".to_string(),
            (true, false) => format!("Предел заряда: {t}%"),
        };
        self.run(
            move |d| done(blade(d)?.set_charge_limit(limit, t), text),
            move |c| {
                c.blade.charge_limit = Some(t);
                c.blade.charge_limit_enabled = Some(on);
                c.blade.full_charge_once = once;
            },
        );
    }

    pub(in super::super) fn blade_screen(&mut self, ui: &mut Ui) {
        gap(ui, 17.0);
        let Some(p) = self.panel.clone() else {
            scard(ui, "", |ui| text(ui, "Не удалось прочитать параметры дисплея ноутбука.", BODY, TXT));
            return;
        };
        let hdr = hdr_enabled();
        columns(ui, self, |s, ui| {
            scard(ui, "", |ui| s.display_card(ui, &p));
            scard(ui, "", |ui| native_mode_card(ui, &p));
            let tip = if p.discrete_only() {
                "Режим «Выделенный графический процессор» выключает встроенный графический процессор, и обработка всей графики выполняется через дискретный графический процессор."
            } else {
                "Незаметное переключение между встроенным и дискретным графическим процессором в зависимости от сценария использования системы."
            };
            scard(ui, tip, |ui| gpu_card(ui, &p));
            scard(ui, "", external_card);
        }, |_, ui| {
            scard(ui, "", calibration_card);
            let tip = "Выберите цветовой профиль из списка доступных для вашего монитора. Откройте окно «Управление цветом» в Windows, чтобы добавить или удалить цветовые профили и изменить дополнительные параметры.";
            scard(ui, tip, |ui| color_card(ui, hdr));
        });
    }

    fn display_card(&mut self, ui: &mut Ui, p: &synapse_lite::display::Panel) {
        title_row(ui, "ДИСПЛЕЙ НОУТБУКА", None, Some("R"));
        gap(ui, 24.0);
        text(ui, "ТЕКУЩЕЕ РАЗРЕШЕНИЕ", BIG, TXT);
        gap(ui, 36.0);
        text(ui, &format!("{} x {}", p.width, p.height), BODY, SUB);
        gap(ui, 23.0);
        text(ui, "ТЕКУЩАЯ ЧАСТОТА ОБНОВЛЕНИЯ", BIG, TXT);
        gap(ui, 46.0);
        // Synapse lists the lowest and the highest rate (plus the current one).
        let lo = p.rates.first().copied().unwrap_or(p.hz);
        let hi = p.rates.last().copied().unwrap_or(p.hz);
        let mut shown: Vec<u32> = vec![lo, p.hz, hi];
        shown.sort_unstable();
        shown.dedup();
        let names: Vec<String> = shown.iter().map(|r| format!("{r} Hz")).collect();
        let items: Vec<(u32, &str)> = shown.iter().zip(&names).map(|(r, n)| (*r, n.as_str())).collect();
        let mut hz = p.hz;
        if pill(ui, &mut hz, &items, 43.0, BODY, Some(91.0)) {
            let panel = p.clone();
            self.busy += 1;
            let _ = self.jobs.send(Box::new(move |_| panel.set_hz(hz).map(|_| format!("Частота обновления: {hz} Гц"))));
            if let Some(x) = &mut self.panel {
                x.hz = hz;
            }
        }
        gap(ui, 25.0);
        text(ui, "Во время игры будет автоматически выбрана более высокая частота обновления.", BODY, SUB);
        gap(ui, 12.0);
        text(ui, "ЧАСТОТА ОБНОВЛЕНИЯ ПРИ РАБОТЕ ОТ БАТАРЕИ", BIG, TXT);
        gap(ui, 10.0);
        let mut b60 = self.cfg.blade.battery_60hz;
        if scheck(ui, &mut b60, "Переключать частоту обновления экрана ноутбука на 60 Гц при работе от батареи.") {
            self.save(|c| c.blade.battery_60hz = b60);
        }
        gap(ui, 8.0);
        text(ui, "ЛОКАЛЬНОЕ ЗАТЕМНЕНИЕ", BIG, TXT);
        gap(ui, 10.0);
        // The laptop command is not known yet: shown, not changeable.
        ui.add_enabled_ui(false, |ui| {
            let mut dimming = false;
            scheck(ui, &mut dimming, "Максимизация контрастности путем увеличения интенсивности ярких и темных участков экрана. Для поддерживаемого содержимого включается HDR.");
        })
        .response
        .on_disabled_hover_text(NOT_YET);
        gap(ui, 10.0);
    }
}

const NOT_YET: &str = "Команду этой настройки ещё нужно получить из Synapse, поэтому переключение пока недоступно.";

fn native_mode_card(ui: &mut Ui, p: &synapse_lite::display::Panel) {
    title_row(ui, "РЕЖИМ ИСХОДНОГО ДИСПЛЕЯ", None, None);
    gap(ui, 24.0);
    text(ui, "Выбор максимальной частоты обновления для дисплея вашего ноутбука. Доступное разрешение будет зависеть от выбранной частоты обновления. Чтобы эти изменения вступили в силу, необходимо перезагрузить компьютер.", BODY, TXT);
    gap(ui, 30.0);
    // The Blade 16's dual-mode panel: UHD+ 120 Hz or FHD+ 240 Hz.
    let hi = p.rates.last().copied().unwrap_or(p.hz);
    let modes = [(3840u32, 2400u32, 120u32), (1920, 1200, 240)];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 13.5;
        ui.add_space(6.0);
        for (w, h, hz) in modes {
            let on = p.width == w || (p.width != 3840 && p.width != 1920 && hz == hi);
            line_tile(ui, &format!("{w} X {h}\n{hz} HZ"), on).on_hover_text(NOT_YET);
        }
    });
    gap(ui, 8.0);
}

fn gpu_card(ui: &mut Ui, p: &synapse_lite::display::Panel) {
    title_row(ui, "РЕЖИМ РАБОТЫ ГП", None, None);
    gap(ui, 23.0);
    let (name, desc) = if p.discrete_only() {
        ("ВЫДЕЛЕННЫЙ ГРАФИЧЕСКИЙ ПРОЦЕССОР", "Обработка графики напрямую через выделенный графический процессор для снижения задержки и достижения максимальной производительности..")
    } else {
        ("NVIDIA® ADVANCED OPTIMUS™", "Незаметное переключение между встроенным и дискретным графическим процессором в зависимости от сценария использования системы.")
    };
    text(ui, name, BIG, TXT);
    gap(ui, 5.0);
    text(ui, desc, SMALL, SUB);
    gap(ui, 24.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(76.0, 70.0), Sense::hover());
        nvidia_logo(ui.painter(), pos2(r.left() + 25.0, r.top() + 30.0));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            text(ui, "Чтобы изменить режим работы графического процессора своей видеокарты, воспользуйтесь", BODY, SUB);
            if slink(ui, "отображения ноутбука NVIDIA.", BODY) {
                crate::sensor_setup::open_nvidia_panel();
            }
        });
    });
    gap(ui, 8.0);
}

/// NVIDIA eye mark and name, centred on `c`.
fn nvidia_logo(p: &egui::Painter, c: Pos2) {
    let g = Color32::from_rgb(0x76, 0xB9, 0x00);
    let eye: Vec<Pos2> = (0..=24)
        .map(|k| {
            let a = k as f32 / 24.0 * std::f32::consts::TAU;
            c + vec2(-2.0, -6.0) + vec2(a.cos() * 13.0, a.sin() * 7.5)
        })
        .collect();
    p.add(Shape::convex_polygon(eye, g, Stroke::NONE));
    p.circle_filled(c + vec2(-1.0, -6.0), 4.8, CARD);
    p.circle_filled(c + vec2(-1.0, -6.0), 2.4, g);
    p.rect_filled(Rect::from_min_max(c + vec2(-17.0, -15.0), c + vec2(-11.0, 3.0)), 0, g);
    p.text(c + vec2(0.0, 13.0), Align2::CENTER_CENTER, "NVIDIA", FontId::new(11.5, egui::FontFamily::Name("head".into())), Color32::WHITE);
}

fn external_card(ui: &mut Ui) {
    title_row(ui, "ВНЕШНИЙ МОНИТОР", None, None);
    gap(ui, 26.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(78.0, 52.0), Sense::hover());
        win_logo(ui.painter(), Rect::from_min_size(r.min, vec2(52.0, 52.0)));
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            text(ui, "Для изменения частоты обновления экрана при подключении к порту HDMI, второго монитора используйте", BODY, TXT);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if slink(ui, "Параметр «Дисплей»", BODY) {
                    crate::sensor_setup::shell_open("ms-settings:display");
                }
                ui.label(RichText::new("в панели управления.").font(font(BODY)).color(TXT));
            });
        });
    });
    gap(ui, 10.0);
}

fn calibration_card(ui: &mut Ui) {
    title_row(ui, "КАЛИБРОВКА ДИСПЛЕЯ НОУТБУКА", None, None);
    gap(ui, 26.0);
    text(ui, "Ваша система прошла заводскую калибровку для отображения наиболее оптимального диапазона цветов.", BODY, TXT);
    gap(ui, 14.0);
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    let p = ui.painter();
    // No calibration report on this laptop: the button stays inactive, as in Synapse.
    let b = Rect::from_min_size(pos2(row.left(), row.top() + 4.0), vec2(248.0, 35.0));
    p.rect_stroke(b, 2, Stroke::new(1.0, Color32::from_gray(0x3C)), StrokeKind::Inside);
    let dim = Color32::from_gray(0x55);
    p.text(b.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, "ПРОСМОТРЕТЬ ОТЧЕТ О", font(14.0), dim);
    p.text(b.center() + vec2(0.0, 8.5), Align2::CENTER_CENTER, "КАЛИБРОВКЕ", font(14.0), dim);
    calman_logo(p, pos2(row.right() - 128.0, row.center().y));
    gap(ui, 20.0);
}

/// Dimmed «calman VERIFIED» mark, left edge at `l`.
fn calman_logo(p: &egui::Painter, l: Pos2) {
    let d = 9.0;
    let a = 0.45;
    let fade = |c: Color32| Color32::from_rgb(
        (17.0 + (c.r() as f32 - 17.0) * a) as u8, (17.0 + (c.g() as f32 - 17.0) * a) as u8, (17.0 + (c.b() as f32 - 17.0) * a) as u8);
    let c = l + vec2(20.0, 0.0);
    for (off, col) in [
        (vec2(0.0, -d), Color32::from_rgb(0xE0, 0xB0, 0x30)),
        (vec2(d, 0.0), Color32::from_rgb(0x50, 0xC0, 0x40)),
        (vec2(0.0, d), Color32::from_rgb(0xD0, 0x30, 0x60)),
        (vec2(-d, 0.0), Color32::from_rgb(0x40, 0x90, 0xD0)),
    ] {
        let m = c + off;
        let s = d * 0.92;
        p.add(Shape::convex_polygon(
            vec![m + vec2(0.0, -s), m + vec2(s, 0.0), m + vec2(0.0, s), m + vec2(-s, 0.0)],
            fade(col),
            Stroke::NONE,
        ));
    }
    let g = Color32::from_gray(0x6A);
    p.text(l + vec2(46.0, -9.0), Align2::LEFT_CENTER, "calman", font(23.0), g);
    p.text(l + vec2(46.0, 11.0), Align2::LEFT_CENTER, "VERIFIED", font(20.0), g);
}

fn color_card(ui: &mut Ui, hdr: bool) {
    title_row(ui, "ЦВЕТОВОЙ ПРОФИЛЬ НОУТБУКА", None, None);
    gap(ui, 25.0);
    if hdr {
        text(ui, "Цветовой профиль недоступен, пока включен режим HDR.", BODY, ORANGE);
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for name in ["Native", "DCI-P3", "Стандартный RGB", "Rec. 709", "Adobe RGB", "Пользовательский"] {
                let g = ui.painter().layout_no_wrap(name.to_string(), font(BODY), TXT);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 30.0, 36.0), Sense::hover());
                ui.painter().rect_stroke(r, 2, Stroke::new(1.0, Color32::from_gray(0x55)), StrokeKind::Inside);
                ui.painter().galley(r.center() - g.size() / 2.0, g, TXT);
                resp.on_hover_text(NOT_YET);
            }
        });
    }
    gap(ui, 28.0);
    if slink(ui, "Открыть «Управление Цветом» В Windows", BODY) {
        crate::sensor_setup::shell_open("colorcpl.exe");
    }
    gap(ui, 8.0);
}

/// Fan-speed slider: orange fan, orange-to-blue track, blue fan; green mark
/// under the recommended value (click it to return there).
fn fan_slider(ui: &mut Ui, rpm: &mut u16) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::click_and_drag());
    let l = rect.left() + 36.0;
    let cy = rect.top() + 56.0;
    let track = Rect::from_min_max(pos2(l + 36.0, cy - 3.5), pos2(rect.right() - 65.0, cy + 3.5));
    let (lo, hi) = (BLADE_FAN_MIN as f32, BLADE_FAN_MAX as f32);
    let x_of = |v: f32| track.left() + (v - lo) / (hi - lo) * track.width();
    let mark = pos2(x_of(BLADE_FAN_DEFAULT as f32), cy + 24.0);
    let mut send = false;
    let on_mark = r.interact_pointer_pos().is_some_and(|p| p.distance(mark) < 10.0);
    if r.clicked() && on_mark {
        *rpm = BLADE_FAN_DEFAULT;
        send = true;
    } else if let Some(pp) = r.interact_pointer_pos().filter(|_| !on_mark) {
        let raw = lo + ((pp.x - track.left()) / track.width()).clamp(0.0, 1.0) * (hi - lo);
        *rpm = (((raw / 100.0).round() * 100.0) as u16).clamp(BLADE_FAN_MIN, BLADE_FAN_MAX);
        send = r.drag_stopped() || r.clicked();
    }
    let r = r.on_hover_cursor(CursorIcon::PointingHand);
    if r.hover_pos().is_some_and(|p| p.distance(mark) < 10.0) {
        r.show_tooltip_text(format!("Рекомендуемое значение: {BLADE_FAN_DEFAULT} об/мин"));
    }
    let p = ui.painter();
    let (orange, blue) = (Color32::from_rgb(0xF2, 0x5C, 0x14), Color32::from_rgb(0x42, 0x7A, 0xE3));
    let mut mesh = egui::Mesh::default();
    let n = 24;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let x = egui::lerp(track.left()..=track.right(), t);
        let c = lerp_color(orange, blue, t);
        mesh.colored_vertex(pos2(x, track.top()), c);
        mesh.colored_vertex(pos2(x, track.bottom()), c);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    p.add(Shape::mesh(mesh));
    p.circle_filled(pos2(track.left(), cy), 3.5, orange);
    p.circle_filled(pos2(track.right(), cy), 3.5, blue);
    let x = x_of(*rpm as f32);
    p.circle_filled(pos2(x, cy), 10.5, GREEN);
    bubble(p, pos2(x, cy - 30.0), &rpm.to_string(), rect);
    fan_glyph(p, pos2(l + 12.0, cy), 11.0, orange);
    fan_glyph(p, pos2(rect.right() - 40.0, cy), 11.0, blue);
    for k in 0..3 {
        let y = cy - 6.0 + k as f32 * 6.0;
        let pts: Vec<Pos2> = (0..=8).map(|j| pos2(rect.right() - 25.0 + j as f32 * 2.6, y + (j as f32 * 0.8).sin() * 2.0)).collect();
        p.line(pts, Stroke::new(2.0, blue));
    }
    p.add(Shape::convex_polygon(vec![mark + vec2(-5.0, 4.0), mark + vec2(0.0, -4.0), mark + vec2(5.0, 4.0)], GREEN, Stroke::NONE));
    p.text(pos2(l, cy + 28.0), Align2::LEFT_CENTER, "НИЗКАЯ", font(BODY), TXT);
    p.text(pos2(rect.right(), cy + 28.0), Align2::RIGHT_CENTER, "ВЫСОКАЯ", font(BODY), TXT);
    send
}

/// True when Windows HDR is on for the laptop's own panel.
fn hdr_enabled() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDisplayConfigBufferSizes(flags: u32, paths: *mut u32, modes: *mut u32) -> i32;
        fn QueryDisplayConfig(flags: u32, np: *mut u32, paths: *mut u8, nm: *mut u32, modes: *mut u8, topo: *mut u32) -> i32;
        fn DisplayConfigGetDeviceInfo(packet: *mut u8) -> i32;
    }
    const QDC_ONLY_ACTIVE_PATHS: u32 = 2;
    const PATH: usize = 72;
    const MODE: usize = 64;
    let (mut np, mut nm) = (0u32, 0u32);
    unsafe {
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != 0 {
            return false;
        }
        let mut paths = vec![0u8; np as usize * PATH];
        let mut modes = vec![0u8; nm as usize * MODE];
        let r = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), std::ptr::null_mut());
        if r != 0 {
            return false;
        }
        let u32_at = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let mut any = false;
        for i in 0..np as usize {
            let path = &paths[i * PATH..(i + 1) * PATH];
            // targetInfo: adapterId at 20, id at 28, outputTechnology at 36.
            let tech = u32_at(path, 36);
            let internal = tech == 0x8000_0000 || tech == 11 || tech == 13;
            let mut pkt = [0u8; 32];
            pkt[0..4].copy_from_slice(&9u32.to_le_bytes()); // GET_ADVANCED_COLOR_INFO
            pkt[4..8].copy_from_slice(&32u32.to_le_bytes());
            pkt[8..20].copy_from_slice(&path[20..32]);
            if DisplayConfigGetDeviceInfo(pkt.as_mut_ptr()) == 0 {
                let on = u32_at(&pkt, 20) & 2 != 0;
                if internal {
                    return on;
                }
                any |= on;
            }
        }
        any
    }
}
