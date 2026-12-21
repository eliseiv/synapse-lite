//! Synapse-sized controls for the mouse and dock pages. Every size here was
//! measured on the reference shots (1600 px wide =
//! 1.033 px per point) and is written in those pixels, converted with `k`.
use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Galley, Margin, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextFormat, Ui, pos2, vec2,
};

use crate::widgets::{CARD, GREEN, head};

/// Reference pixels → points.
pub fn k(px: f32) -> f32 {
    px / 1.033
}

pub const TXT: Color32 = Color32::from_gray(0xE6);
pub const DESC: Color32 = Color32::from_gray(0xB2);
pub const OFF: Color32 = Color32::from_gray(0x52);
pub const EDGE: Color32 = Color32::from_gray(0x4A);
const INK: Color32 = Color32::from_gray(0x11);
const TRACK: Color32 = Color32::from_rgb(33, 77, 25);
const OFF_FILL: Color32 = Color32::from_rgb(32, 77, 25);
const OFF_TRACK: Color32 = Color32::from_rgb(21, 35, 19);
pub const BODY: f32 = 16.0;
pub const SMALL: f32 = 14.0;

fn line_h(size: f32) -> f32 {
    (size * 1.27).round()
}

pub fn galley(ui: &Ui, s: &str, size: f32, color: Color32, wrap: f32, underline: bool) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    let underline = if underline { Stroke::new(1.0, color) } else { Stroke::NONE };
    let format = TextFormat { font_id: FontId::proportional(size), color, line_height: Some(line_h(size)), underline, ..Default::default() };
    job.append(s, 0.0, format);
    job.wrap.max_width = wrap;
    ui.painter().layout_job(job)
}

/// One line cut with «…» when longer than `max`.
pub fn galley_cut(ui: &Ui, s: &str, size: f32, color: Color32, max: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat::simple(FontId::proportional(size), color));
    job.wrap.max_width = max;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.painter().layout_job(job)
}

/// Wrapped text.
pub fn txt(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    let g = galley(ui, s, size, color, ui.available_width(), false);
    let (r, resp) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(r.min, g, color);
    resp
}

/// Underlined link; true when clicked.
pub fn txt_link(ui: &mut Ui, s: &str, size: f32) -> bool {
    let g = galley(ui, s, size, TXT, ui.available_width(), true);
    let (r, resp) = ui.allocate_exact_size(g.size(), Sense::click());
    let c = if resp.hovered() { Color32::WHITE } else { TXT };
    ui.painter().galley_with_override_text_color(r.min, g, c);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Moves the cursor down to `y` points below `top`.
pub fn goto(ui: &mut Ui, top: f32, y: f32) {
    let d = top + y - ui.cursor().top();
    if d > 0.0 {
        ui.add_space(d);
    }
}

/// Like `goto`, but leaves at least `gap` after what came before (for text
/// that wraps onto more lines than in Synapse's wider window).
pub fn after(ui: &mut Ui, top: f32, y: f32, gap: f32) {
    let d = (top + y - ui.cursor().top()).max(gap);
    ui.add_space(d);
}

/// Moves the cursor so a text line of `size` gets its middle at `c` reference px below `top`.
pub fn line_at(ui: &mut Ui, top: f32, c: f32, size: f32) {
    goto(ui, top, k(c) - line_h(size) / 2.0);
}

/// Card as in Synapse: #111, 47 pt sides, «?» in the corner. `add` gets the
/// card's top edge, so contents can be placed at measured offsets.
pub fn panel<R>(ui: &mut Ui, help: &str, add: impl FnOnce(&mut Ui, f32) -> R) -> R {
    let r = egui::Frame::new()
        .fill(CARD)
        .corner_radius(4)
        .inner_margin(Margin { left: 47, right: 47, top: 0, bottom: 0 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let top = ui.cursor().top();
            add(ui, top)
        });
    if !help.is_empty() {
        let rect = r.response.rect;
        help_icon(ui, pos2(rect.right() - k(20.0), rect.top() + k(20.0)), help);
    }
    r.inner
}

/// Green card heading, its capitals centred 50 px under the card top.
pub fn heading(ui: &mut Ui, top: f32, s: &str) {
    goto(ui, top, k(50.0) - 11.0);
    let g = ui.painter().layout(s.to_string(), head(18.0), GREEN, ui.available_width());
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x, 22.0), Sense::hover());
    ui.painter().galley(r.min, g, GREEN);
}

/// Grey «?» circle with a tooltip.
pub fn help_icon(ui: &mut Ui, c: Pos2, tip: &str) {
    let rect = Rect::from_center_size(c, egui::Vec2::splat(k(17.0)));
    let r = ui.interact(rect, ui.scope_id().with(("help", tip)), Sense::hover());
    let p = ui.painter();
    p.circle_filled(c, k(8.5), if r.hovered() { Color32::from_gray(0x77) } else { Color32::from_gray(0x55) });
    p.text(c + vec2(0.0, 0.5), Align2::CENTER_CENTER, "?", FontId::proportional(11.5), Color32::WHITE);
    r.on_hover_text(tip);
}

/// Synapse on/off switch (37×20).
pub fn switch(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(k(38.0), k(21.0)), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool(r.id, *on);
    let p = ui.painter();
    let enabled = ui.is_enabled();
    let track = if !enabled { EDGE } else if *on { GREEN } else { Color32::from_gray(0x70) };
    let rad = rect.height() / 2.0;
    p.rect_filled(rect, rad, track);
    let x = egui::lerp(rect.left() + rad..=rect.right() - rad, t);
    p.circle_filled(pos2(x, rect.center().y), rad - k(2.5), INK);
    r.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Text centred vertically on `y`, then a switch; true when toggled.
pub fn switch_row(ui: &mut Ui, s: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = k(9.0);
        let g = ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(BODY), TXT);
        let h = k(21.0);
        let (r, _) = ui.allocate_exact_size(vec2(g.size().x, h), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, TXT);
        switch(ui, on)
    })
    .inner
}

/// Pill segmented control, 44 px high; true when the choice changed.
pub fn pills<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)]) -> bool {
    let w = pills_width(ui, items);
    let (rect, _) = ui.allocate_exact_size(vec2(w, k(44.0)), Sense::hover());
    pills_at(ui, rect, cur, items)
}

pub fn pills_width<T>(ui: &Ui, items: &[(T, &str)]) -> f32 {
    let f = FontId::proportional(BODY);
    let text: f32 = items.iter().map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), f.clone(), TXT).size().x).sum();
    text + items.len() as f32 * k(25.0) + 2.0 * k(7.0)
}

pub fn pills_at<T: PartialEq + Copy>(ui: &mut Ui, rect: Rect, cur: &mut T, items: &[(T, &str)]) -> bool {
    let enabled = ui.is_enabled();
    let p = ui.painter().clone();
    let id = ui.scope_id().with(("pills", rect.min.x as i32, rect.min.y as i32));
    p.rect(rect, rect.height() / 2.0, INK, Stroke::new(1.5, EDGE), StrokeKind::Inside);
    let (mut x, mut changed) = (rect.left() + k(7.0), false);
    let inner_h = rect.height() - 2.0 * k(7.0);
    for (i, (v, s)) in items.iter().enumerate() {
        let g = p.layout_no_wrap(s.to_string(), FontId::proportional(BODY), TXT);
        let cell = Rect::from_min_size(pos2(x, rect.top() + k(7.0)), vec2(g.size().x + k(25.0), inner_h));
        x = cell.right();
        let r = ui.interact(cell, id.with(i), Sense::click());
        if r.clicked() && *cur != *v {
            *cur = *v;
            changed = true;
        }
        let on = *cur == *v;
        if on {
            p.rect_filled(cell, inner_h / 2.0, if enabled { GREEN } else { EDGE });
        }
        let c = if on { INK } else if !enabled { OFF } else if r.hovered() { Color32::WHITE } else { TXT };
        p.galley_with_override_text_color(cell.center() - g.size() / 2.0, g, c);
    }
    changed
}

/// Pill button with a picture painted by `icon` (in its rect).
pub fn icon_button(ui: &mut Ui, rect: Rect, id: &str, icon: impl FnOnce(&egui::Painter, Rect, Color32)) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let p = ui.painter();
    let edge = if r.hovered() { GREEN } else { EDGE };
    p.rect(rect, rect.height() / 2.0, INK, Stroke::new(1.5, edge), StrokeKind::Inside);
    icon(p, rect, if r.hovered() { Color32::WHITE } else { Color32::from_gray(0xDD) });
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Square check box (24 px) with its text; returns (clicked, right end of the text).
pub fn tick(ui: &mut Ui, on: &mut bool, s: &str) -> (bool, f32) {
    let size = k(24.0);
    let g = ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(BODY), TXT);
    let (rect, r) = ui.allocate_exact_size(vec2(k(37.0) + g.size().x, size), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    let b = Rect::from_min_size(rect.min, egui::Vec2::splat(size));
    if *on {
        p.rect_filled(b, 2, GREEN);
        let a = b.min;
        let s = size / 18.0;
        p.line(vec![a + vec2(4.0, 9.5) * s, a + vec2(7.5, 13.0) * s, a + vec2(14.0, 5.0) * s], Stroke::new(2.2, INK));
    } else {
        let edge = if r.hovered() { GREEN } else { Color32::from_gray(0x6A) };
        p.rect_stroke(b, 2, Stroke::new(1.3, edge), StrokeKind::Inside);
    }
    p.galley(pos2(rect.left() + k(37.0), rect.center().y - g.size().y / 2.0), g, TXT);
    (r.on_hover_cursor(CursorIcon::PointingHand).clicked(), rect.right())
}

/// Bare green slider on `track` (5 px line, knob kept inside the ends).
/// Returns (let go / clicked, knob x).
#[allow(clippy::too_many_arguments)]
pub fn track_slider(
    ui: &mut Ui, id: egui::Id, track: Rect, knob: f32, v: &mut u16, min: u16, max: u16, step: u16, enabled: bool,
) -> (bool, f32) {
    let hit = track.expand2(vec2(knob, knob + 4.0));
    let sense = if enabled { Sense::click_and_drag() } else { Sense::hover() };
    let r = ui.interact(hit, id, sense);
    let (x0, x1) = (track.left() + knob, track.right() - knob);
    if enabled {
        if let Some(p) = r.interact_pointer_pos() {
            let t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let raw = min as f32 + t * (max - min) as f32;
            *v = (((raw / step as f32).round() * step as f32) as u16).clamp(min, max);
        }
    }
    let t = (v.saturating_sub(min)) as f32 / (max - min).max(1) as f32;
    let x = egui::lerp(x0..=x1, t.clamp(0.0, 1.0));
    let (fill, rest) = if enabled { (GREEN, TRACK) } else { (OFF_FILL, OFF_TRACK) };
    let p = ui.painter();
    p.rect_filled(track, track.height() / 2.0, rest);
    p.rect_filled(track.with_max_x(x), track.height() / 2.0, fill);
    p.circle_filled(pos2(x, track.center().y), knob, fill);
    if enabled {
        r.clone().on_hover_cursor(CursorIcon::PointingHand);
    }
    (enabled && (r.drag_stopped() || r.clicked()), x)
}

/// Full-width slider with the value in a green box above the knob and the
/// range under the ends (ПИТАНИЕ page).
pub fn bubble_slider(ui: &mut Ui, v: &mut u16, min: u16, max: u16, step: u16, ends: (&str, &str), unit: &str, enabled: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, k(79.5)), Sense::hover());
    let y = rect.top() + k(43.5);
    let track = Rect::from_min_max(pos2(rect.left(), y - k(2.5)), pos2(rect.right(), y + k(2.5)));
    let (send, x) = track_slider(ui, resp.id.with("s"), track, k(9.5), v, min, max, step, enabled);
    let p = ui.painter();
    let g = p.layout_no_wrap(format!("{v}{unit}"), FontId::proportional(SMALL), if enabled { INK } else { OFF });
    let bw = (g.size().x + k(12.0)).max(k(27.0));
    let bubble = Rect::from_center_size(pos2(x, y - k(31.0)), vec2(bw, k(25.0)));
    p.rect_filled(bubble, 2, if enabled { GREEN } else { OFF_FILL });
    p.galley(bubble.center() - g.size() / 2.0, g, INK);
    let f = FontId::proportional(BODY);
    let c = if enabled { TXT } else { OFF };
    p.text(pos2(rect.left(), y + k(26.0)), Align2::LEFT_CENTER, ends.0, f.clone(), c);
    p.text(pos2(rect.right(), y + k(26.0)), Align2::RIGHT_CENTER, ends.1, f, c);
    send
}

/// Slider over named steps with the names under it (КАЛИБРОВКА).
pub fn step_slider(ui: &mut Ui, v: &mut u16, min: u16, max: u16, labels: &[&str]) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, k(48.0)), Sense::hover());
    let y = rect.top() + k(10.0);
    let track = Rect::from_min_max(pos2(rect.left(), y - k(2.5)), pos2(rect.right(), y + k(2.5)));
    let (send, _) = track_slider(ui, resp.id.with("s"), track, k(9.5), v, min, max, 1, true);
    let p = ui.painter();
    let n = labels.len().max(2) - 1;
    for (i, l) in labels.iter().enumerate() {
        let lx = egui::lerp(rect.left()..=rect.right(), i as f32 / n as f32);
        let a = if i == 0 { Align2::LEFT_CENTER } else if i == n { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
        p.text(pos2(lx, y + k(27.0)), a, l, FontId::proportional(BODY), TXT);
    }
    send
}

/// Square button with a 1.5 px border; green when chosen (ЧАСТОТА ОПРОСА).
pub fn box_button(ui: &mut Ui, rect: Rect, s: &str, on: bool) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("box", s)), Sense::click());
    let p = ui.painter();
    let edge = if on || r.hovered() { GREEN } else { EDGE };
    p.rect(rect, 2, Color32::from_gray(0x22), Stroke::new(1.5, edge), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, s, FontId::proportional(BODY), TXT);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Outlined text button (ОТМЕНИТЬ СОПРЯЖЕНИЕ).
pub fn outline_button(ui: &mut Ui, rect: Rect, s: &str) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(("outline", s)), Sense::click());
    let p = ui.painter();
    let (edge, c) = if r.hovered() { (GREEN, Color32::WHITE) } else { (Color32::from_gray(0x44), Color32::from_gray(0xC0)) };
    p.rect_stroke(rect, 2, Stroke::new(1.5, edge), StrokeKind::Inside);
    p.text(rect.center(), Align2::CENTER_CENTER, s, FontId::proportional(SMALL), c);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// The faint dot grid behind device pictures: 27 px apart, brightest around
/// `c` and fading out sideways and up/down.
pub fn dot_grid(ui: &Ui, area: Rect, c: Pos2) {
    let p = ui.painter();
    let clip = ui.clip_rect();
    let step = k(27.0);
    let (x0, x1) = (clip.left(), clip.right());
    let (y0, y1) = (area.top().max(c.y - k(215.0)), area.bottom().min(c.y + k(215.0)));
    let mut x = c.x - ((c.x - x0) / step).floor() * step;
    while x <= x1 {
        let mut y = c.y - ((c.y - y0) / step).floor() * step;
        while y <= y1 {
            let fx = (1.0 - (x - c.x).abs() / k(1130.0)).max(0.0);
            let fy = (-((y - c.y) / k(195.0)).powi(2)).exp();
            let add = 64.0 * fx * fy;
            if add > 2.0 {
                p.circle_filled(pos2(x, y), k(1.5), Color32::from_gray((0x22 as f32 + add) as u8));
            }
            y += step;
        }
        x += step;
    }
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n).map(|i| {
        let a = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
        c + r * vec2(a.cos(), a.sin())
    }).collect()
}

/// HyperSpeed pairing sign: rings around a lightning bolt.
pub fn paint_hyperspeed(p: &egui::Painter, c: Pos2, d: f32, col: Color32) {
    let s = d / 50.0;
    let st = Stroke::new(2.6 * s, col);
    p.add(Shape::line(arc(c, 23.0 * s, 0.0, 360.0), st));
    p.add(Shape::line(arc(c, 16.5 * s, 110.0, 330.0), st));
    p.add(Shape::line(arc(c, 10.0 * s, 120.0, 320.0), st));
    let bolt = |x: f32, y: f32| c + vec2(x, y) * s;
    p.add(Shape::convex_polygon(vec![bolt(15.0, -21.0), bolt(-3.0, 3.0), bolt(4.0, 3.0)], col, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![bolt(-15.0, 21.0), bolt(3.0, -3.0), bolt(-4.0, -3.0)], col, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![bolt(-3.0, 3.0), bolt(-4.0, -3.0), bolt(3.0, -3.0), bolt(4.0, 3.0)], col, Stroke::NONE));
}

/// HyperPolling sign of the dock card: a dial in a broken ring.
pub fn paint_hyperpolling(p: &egui::Painter, c: Pos2, d: f32, col: Color32) {
    let s = d / 50.0;
    let st = Stroke::new(2.0 * s, col);
    p.add(Shape::line(arc(c, 23.0 * s, 200.0, 340.0), st));
    p.add(Shape::line(arc(c, 23.0 * s, 20.0, 160.0), st));
    p.add(Shape::line(arc(c, 13.0 * s, 190.0, 350.0), st));
    for a in [200.0f32, 235.0, 270.0, 305.0, 340.0] {
        let v = vec2(a.to_radians().cos(), a.to_radians().sin());
        p.line_segment([c + v * 8.0 * s, c + v * 10.5 * s], Stroke::new(1.5 * s, col));
    }
    p.line_segment([c + vec2(-6.0, -6.0) * s, c + vec2(5.0, 5.0) * s], Stroke::new(2.4 * s, col));
    p.circle_filled(c, 2.2 * s, col);
}

/// Four squares of the Windows logo.
pub fn paint_windows(p: &egui::Painter, min: Pos2, col: Color32) {
    let (sq, gap) = (k(25.0), k(3.0));
    for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        p.rect_filled(Rect::from_min_size(min + vec2(i, j) * (sq + gap), egui::Vec2::splat(sq)), 0, col);
    }
}

/// Box-with-arrow sign after external links.
pub fn paint_external(p: &egui::Painter, r: Rect, col: Color32) {
    let st = Stroke::new(1.3, col);
    let (a, b) = (r.min, r.max);
    p.line(vec![pos2(a.x + r.width() * 0.45, a.y), a, pos2(a.x, b.y), b, pos2(b.x, a.y + r.height() * 0.55)], st);
    p.line_segment([pos2(a.x + r.width() * 0.4, b.y - r.height() * 0.4), pos2(b.x, a.y)], st);
    p.line(vec![pos2(b.x - r.width() * 0.4, a.y), pos2(b.x, a.y), pos2(b.x, a.y + r.height() * 0.4)], st);
}

/// Two cards side by side 25 px apart (or stacked when narrow).
pub fn cols<S>(ui: &mut Ui, s: &mut S, left: impl FnOnce(&mut S, &mut Ui), right: impl FnOnce(&mut S, &mut Ui)) {
    let gap = k(25.0);
    let w = ui.available_width();
    if w < 820.0 {
        left(s, ui);
        ui.add_space(gap);
        right(s, ui);
        return;
    }
    let cw = (w - gap) / 2.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, 0.0);
        let col = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(vec2(cw, 0.0), col, |ui| {
            ui.set_width(cw);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            left(s, ui)
        });
        ui.allocate_ui_with_layout(vec2(cw, 0.0), col, |ui| {
            ui.set_width(cw);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            right(s, ui)
        });
    });
}

/// One card-wide column in the middle (КАЛИБРОВКА, dock).
pub fn centre_col<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width();
    // Synapse's card is 735 px wide; narrower windows get a column's width at least.
    let cw = if w < 820.0 { w } else { k(735.0).min(w).max((w - k(25.0)) / 2.0) };
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space((w - cw) / 2.0);
        ui.allocate_ui_with_layout(vec2(cw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(cw);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            add(ui)
        })
        .inner
    })
    .inner
}
