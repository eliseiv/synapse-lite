//! Dark/green controls used by the settings window, drawn after Synapse.
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Mesh, Pos2, Rect,
    RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use synapse_lite::devices::{PAD_FAN_MAX, PAD_FAN_MIN};
use synapse_lite::fan::{Curve, add_point, remove_point, round_rpm, speed_at};

pub const BG: Color32 = Color32::from_rgb(0x22, 0x22, 0x22);
pub const CARD: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const GREEN: Color32 = Color32::from_rgb(0x44, 0xD6, 0x2C);
pub const TEXT: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xCC);
pub const DIM: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
pub const LINE: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
/// Unfilled part of a slider, and a disabled one.
const TRACK: Color32 = Color32::from_rgb(0x21, 0x4D, 0x19);
const TRACK_OFF: Color32 = Color32::from_rgb(0x1E, 0x39, 0x18);
/// Key badges («FN», «P»).
const KEY_FILL: Color32 = Color32::from_rgb(0x29, 0x29, 0x29);
const KEY_EDGE: Color32 = Color32::from_rgb(0x48, 0x48, 0x48);

/// Heading font. Synapse writes headings in the same Roboto as the text.
pub fn head(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("head".into()))
}
fn body() -> FontId {
    FontId::proportional(14.0)
}

pub fn setup(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let mut chain = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut load = |name: &str, files: &[&str]| {
        let data = files.iter().find_map(|p| std::fs::read(format!(r"C:\Windows\Fonts\{p}")).ok())?;
        f.font_data.insert(name.into(), std::sync::Arc::new(egui::FontData::from_owned(data)));
        Some(name.to_string())
    };
    let text = load("text", &["Roboto-Regular.ttf", "segoeui.ttf"]);
    chain.splice(0..0, text);
    f.families.insert(FontFamily::Proportional, chain.clone());
    f.families.insert(FontFamily::Name("head".into()), chain);
    ctx.set_fonts(f);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(0x2A, 0x80, 0x1C);
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, GREEN);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Body, body());
        s.text_styles.insert(egui::TextStyle::Button, body());
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(10.0, 6.0);
    });
}

/// Synapse's card: black-ish box, 40 px side margins.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(40, 32))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(head(15.0)).color(GREEN));
}

/// Title with an on/off switch; true when toggled.
pub fn title_toggle(ui: &mut Ui, s: &str, on: &mut bool) -> bool {
    ui.horizontal(|ui| {
        title(ui, s);
        toggle(ui, on)
    })
    .inner
}

pub fn dim(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).color(DIM));
}

pub fn link(ui: &mut Ui, s: &str) -> bool {
    let r = ui.add(egui::Label::new(RichText::new(s).underline()).sense(Sense::click()));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn toggle(ui: &mut Ui, on: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(32.0, 18.0), Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    let k = ui.ctx().animate_bool(r.id, *on);
    let track = if *on { GREEN } else { Color32::from_gray(0x66) };
    ui.painter().rect_filled(rect, 9, track);
    let x = egui::lerp(rect.left() + 9.0..=rect.right() - 9.0, k);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0, CARD);
    r.clicked()
}

/// Pill-shaped choice; true when the selection changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)]) -> bool {
    segmented_style(ui, cur, items, false)
}

/// Same, with the subdued look Synapse gives «ФИКС. СКОРОСТЬ / Умная Кривая».
pub fn segmented_dark<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)]) -> bool {
    segmented_style(ui, cur, items, true)
}

fn segmented_style<T: PartialEq + Copy>(ui: &mut Ui, cur: &mut T, items: &[(T, &str)], dark: bool) -> bool {
    let enabled = ui.is_enabled();
    let galleys: Vec<_> = items
        .iter()
        .map(|(_, s)| ui.painter().layout_no_wrap(s.to_string(), body(), Color32::PLACEHOLDER))
        .collect();
    let width: f32 = galleys.iter().map(|g| g.size().x + 22.0).sum::<f32>() + 8.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 35.0), Sense::hover());
    let p = ui.painter().clone();
    let edge = if dark { Color32::from_gray(0x33) } else { LINE };
    p.rect(rect, 17, CARD, Stroke::new(1.0, edge), StrokeKind::Inside);
    let (mut x, mut changed) = (rect.left() + 4.0, false);
    for (i, ((v, _), g)) in items.iter().zip(galleys).enumerate() {
        let w = g.size().x + 22.0;
        let cell = Rect::from_min_size(pos2(x, rect.top() + 4.5), vec2(w, 26.0));
        x += w;
        let r = ui.interact(cell, resp.id.with(i), Sense::click());
        if r.clicked() && *cur != *v {
            *cur = *v;
            changed = true;
        }
        let on = *cur == *v;
        if on {
            let fill = if !enabled { LINE } else if dark { Color32::from_rgb(0x1B, 0x39, 0x16) } else { GREEN };
            p.rect_filled(cell, 13, fill);
        }
        let c = match (on, dark) {
            (true, false) => Color32::BLACK,
            (true, true) => Color32::from_rgb(0x6E, 0x8F, 0x66),
            _ if r.hovered() => Color32::WHITE,
            (false, true) => Color32::from_gray(0x92),
            (false, false) => TEXT,
        };
        p.galley(cell.center() - g.size() / 2.0, g, c);
    }
    changed
}

/// Device page tabs under the title (НАСТРОЙКА, ПОДСВЕТКА…).
pub const TAB_GAP: f32 = 20.0;
pub fn tab_font() -> FontId {
    FontId::proportional(12.0)
}
pub fn tabs(ui: &mut Ui, cur: &mut usize, items: &[&str]) {
    ui.spacing_mut().item_spacing.x = TAB_GAP;
    for (i, s) in items.iter().enumerate() {
        let on = *cur == i;
        let g = ui.painter().layout_no_wrap(s.to_string(), tab_font(), Color32::PLACEHOLDER);
        let (rect, r) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 28.0), Sense::click());
        if on {
            ui.painter().rect_filled(rect, CornerRadius::same(14), GREEN);
        }
        let c = if on { Color32::BLACK } else if r.hovered() { Color32::WHITE } else { TEXT };
        ui.painter().galley(rect.center() - g.size() / 2.0, g, c);
        if r.clicked() {
            *cur = i;
        }
    }
}

/// Synapse's «От Сети | От Батареи» tabs over a line across the card.
/// `battery_off` greys the battery tab out. Returns the row and where the
/// tabs end (Synapse puts a link button there).
pub fn source_tabs(ui: &mut Ui, battery: &mut bool, battery_off: bool) -> (Rect, f32) {
    // Ids from this row: a page has the tabs in two cards, and with a shared id
    // only the lower ones got the click.
    let (row, own) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let font = FontId::proportional(14.5);
    let edge = Stroke::new(1.0, Color32::from_gray(0x4A));
    let pt = ui.painter().clone();
    let mut x = row.left();
    for (i, (is_bat, s)) in [(false, "От Сети"), (true, "От Батареи")].into_iter().enumerate() {
        let g = pt.layout_no_wrap(s.into(), font.clone(), Color32::PLACEHOLDER);
        let r = Rect::from_min_size(pos2(x, row.top()), vec2(g.size().x + 38.0, row.height()));
        x = r.right();
        let off = battery_off && is_bat;
        let resp = ui.interact(r, own.id.with(("src", i)), if off { Sense::hover() } else { Sense::click() });
        let on = *battery == is_bat;
        if on {
            pt.line(vec![r.left_bottom(), r.left_top(), r.right_top(), r.right_bottom()], edge);
        } else {
            pt.rect(r, 0, Color32::from_gray(0x26), edge, StrokeKind::Inside);
        }
        let c = if off { LINE } else if on { GREEN } else if resp.hovered() { Color32::WHITE } else { TEXT };
        pt.galley(r.center() - g.size() / 2.0, g, c);
        if resp.clicked() {
            *battery = is_bat;
        }
    }
    pt.line_segment([pos2(x, row.bottom() - 0.5), pos2(row.right(), row.bottom() - 0.5)], edge);
    (row, x)
}

/// Green slider with a value bubble; true once the user lets go.
pub fn slider(ui: &mut Ui, v: &mut u16, min: u16, max: u16, step: u16, unit: &str) -> bool {
    slider_ex(ui, v, min, max, step, unit, None)
}

/// Slider across the whole card, as Synapse draws them. `ends` replaces the
/// min/max numbers under the track (e.g. «ВЫКЛ.» / «МАКС. ЯРКОСТЬ»).
pub fn slider_ex(
    ui: &mut Ui, v: &mut u16, min: u16, max: u16, step: u16, unit: &str, ends: Option<(&str, &str)>,
) -> bool {
    let w = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click_and_drag());
    // The track spans the card; the knob stops 8 px short of its ends.
    let track = Rect::from_min_max(pos2(rect.left(), rect.top() + 34.0), pos2(rect.right(), rect.top() + 39.0));
    let (left, span) = (track.left() + 8.0, track.width() - 16.0);
    if let Some(p) = r.interact_pointer_pos() {
        let k = ((p.x - left) / span).clamp(0.0, 1.0);
        let raw = min as f32 + k * (max - min) as f32;
        *v = (((raw / step as f32).round() * step as f32) as u16).clamp(min, max);
    }
    let k = (v.saturating_sub(min)) as f32 / (max - min).max(1) as f32;
    let on = ui.is_enabled();
    let (fill, rest) = if on { (GREEN, TRACK) } else { (TRACK_OFF, TRACK_OFF) };
    let p = ui.painter();
    let x = left + k.min(1.0) * span;
    p.rect_filled(track, 2.5, rest);
    p.rect_filled(track.with_max_x(x), 2.5, fill);
    p.circle_filled(pos2(x, track.center().y), 8.5, fill);
    let g = p.layout_no_wrap(format!("{v}{unit}"), FontId::proportional(13.0), Color32::PLACEHOLDER);
    let bw = (g.size().x + 14.0).max(28.0);
    let bx = x.clamp(rect.left() + bw / 2.0, rect.right() - bw / 2.0);
    let bubble = Rect::from_center_size(pos2(bx, rect.top() + 11.0), vec2(bw, 21.0));
    p.rect_filled(bubble, 2, fill);
    p.galley(bubble.center() - g.size() / 2.0, g, if on { Color32::BLACK } else { Color32::from_gray(0x55) });
    let y = rect.bottom();
    let f = FontId::proportional(14.0);
    let lc = if on { TEXT } else { Color32::from_gray(0x55) };
    let (a, b) = match ends {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (format!("{min}"), format!("{max}")),
    };
    p.text(pos2(track.left(), y), Align2::LEFT_BOTTOM, a, f.clone(), lc);
    p.text(pos2(rect.right(), y), Align2::RIGHT_BOTTOM, b, f, lc);
    r.drag_stopped() || r.clicked()
}

pub fn check(ui: &mut Ui, on: &mut bool, s: &str) -> bool {
    let r = ui
        .horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(21.0), Sense::hover());
            let p = ui.painter();
            if *on {
                p.rect_filled(rect, 2, if ui.is_enabled() { GREEN } else { LINE });
                let a = rect.min;
                p.line(
                    vec![a + vec2(4.5, 10.5), a + vec2(8.5, 14.5), a + vec2(16.0, 6.0)],
                    Stroke::new(2.6, Color32::BLACK),
                );
            } else {
                p.rect_stroke(rect, 2, Stroke::new(1.5, Color32::from_gray(0x77)), StrokeKind::Inside);
            }
            ui.label(s);
        })
        .response
        .interact(Sense::click());
    if r.clicked() {
        *on = !*on;
    }
    r.clicked()
}

/// One key of a shortcut badge: grey box with the key name.
fn key_box(ui: &mut Ui, s: &str) {
    let g = ui.painter().layout_no_wrap(s.to_string(), body(), TEXT);
    let (rect, _) = ui.allocate_exact_size(vec2((g.size().x + 20.0).max(46.0), 27.0), Sense::hover());
    ui.painter().rect(rect, 2, KEY_FILL, Stroke::new(1.0, KEY_EDGE), StrokeKind::Inside);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, TEXT);
}

/// «FN + X» shortcut badge, in a left-to-right row.
pub fn shortcut_ltr(ui: &mut Ui, key: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        key_box(ui, "FN");
        ui.label("+");
        key_box(ui, key);
    });
}

/// Round «reset» arrow, without a frame (as next to Synapse's mode pills).
pub fn reset_button(ui: &mut Ui, tip: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let c = if r.hovered() { TEXT } else { Color32::from_gray(0x5C) };
    let (m, rad) = (rect.center(), 7.5);
    let at = |a: f32| m + rad * vec2(a.cos(), a.sin());
    // Arc from the top-left round to the left, arrow head at the start.
    let start = -2.4_f32;
    let pts: Vec<Pos2> = (0..=28).map(|i| at(start + i as f32 / 28.0 * 5.2)).collect();
    ui.painter().add(Shape::line(pts, Stroke::new(1.8, c)));
    let tip_pt = at(start);
    ui.painter().add(Shape::convex_polygon(
        vec![tip_pt + vec2(-4.5, -3.5), tip_pt + vec2(3.5, -4.0), tip_pt + vec2(0.0, 3.5)],
        c,
        Stroke::NONE,
    ));
    r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Round radio button with a bold title and a dim line under it; true on click.
pub fn radio_row(ui: &mut Ui, on: bool, title: &str, sub: &str) -> bool {
    let r = ui
        .horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            let c = rect.center();
            ui.painter().circle_stroke(c, 8.5, Stroke::new(1.5, if on { GREEN } else { LINE }));
            if on {
                ui.painter().circle_filled(c, 4.5, GREEN);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(title).color(Color32::WHITE));
                if !sub.is_empty() {
                    ui.label(RichText::new(sub).color(DIM).size(12.5));
                }
            });
        })
        .response
        .interact(Sense::click());
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub fn paint_battery(p: &egui::Painter, rect: Rect, pct: u8, charging: bool) {
    let shell = rect.with_min_y(rect.top() + 2.0);
    p.rect_filled(Rect::from_center_size(pos2(rect.center().x, rect.top() + 1.0), vec2(5.0, 2.0)), 0, LINE);
    p.rect_filled(shell, 1, LINE);
    let fill = shell.with_min_y(shell.bottom() - shell.height() * pct.min(100) as f32 / 100.0);
    let c = if charging { GREEN } else if pct <= 15 { Color32::LIGHT_RED } else { TEXT };
    p.rect_filled(fill, 1, c);
    if charging {
        // Lightning bolt, as Synapse shows while the mouse charges.
        let (m, w, h) = (shell.center(), shell.width(), shell.height());
        let pts = vec![
            m + vec2(0.15 * w, -0.42 * h),
            m + vec2(-0.32 * w, 0.06 * h),
            m + vec2(0.0, 0.06 * h),
            m + vec2(-0.15 * w, 0.42 * h),
            m + vec2(0.32 * w, -0.06 * h),
            m + vec2(0.0, -0.06 * h),
        ];
        p.add(egui::Shape::convex_polygon(pts[..3].to_vec(), Color32::BLACK, Stroke::NONE));
        p.add(egui::Shape::convex_polygon(pts[3..].to_vec(), Color32::BLACK, Stroke::NONE));
        p.add(egui::Shape::convex_polygon(vec![pts[1], pts[2], pts[4], pts[5]], Color32::BLACK, Stroke::NONE));
    }
}

/// Text turned a quarter left (reads bottom to top), centred on `c`.
pub fn text_up(p: &egui::Painter, c: Pos2, s: &str, font: FontId, color: Color32) -> Vec2 {
    let g = p.layout_no_wrap(s.to_string(), font, color);
    let size = g.size();
    let pos = c + vec2(-size.y / 2.0, size.x / 2.0);
    p.add(egui::epaint::TextShape::new(pos, g, color).with_angle(-std::f32::consts::FRAC_PI_2));
    vec2(size.y, size.x)
}

// ---------------------------------------------------------------- colours

/// Synapse's 40 preset colours (8 per row).
pub const PALETTE: [u32; 40] = [
    0xffffff, 0xffc0c0, 0xffe0c0, 0xffffc0, 0xc0ffc0, 0xc0ffff, 0xc0c0ff, 0xffc0ff,
    0xe0e0e0, 0xff8080, 0xffc182, 0xffff80, 0x80ff80, 0x80ffff, 0x8080ff, 0xff80ff,
    0xc0c0c0, 0xff0000, 0xff8000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff,
    0x808080, 0xc00000, 0xc06000, 0xc0c000, 0x00c000, 0x00c0c0, 0x0000c0, 0xc000c0,
    0x404040, 0x800000, 0x804000, 0x808000, 0x008000, 0x008080, 0x000080, 0x800080,
];
/// «Цвет» slots for the user's own colours.
pub const CUSTOM_SLOTS: usize = 16;

fn rgb_of(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Hue 0..1, saturation, value -> RGB.
fn from_hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [r, g, b].map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|x| x as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if max == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// Open palette and, when «+» was pressed, the custom colour editor.
#[derive(Clone, Default)]
struct Picker {
    open: bool,
    custom: Vec<[u8; 3]>,
    edit: Option<Edit>,
}

#[derive(Clone)]
struct Edit {
    h: f32,
    s: f32,
    v: f32,
    hex: String,
    rgb: [String; 3],
}

impl Edit {
    fn new(c: [u8; 3]) -> Self {
        let (h, s, v) = to_hsv(c);
        let mut e = Edit { h, s, v, hex: String::new(), rgb: Default::default() };
        e.sync_text();
        e
    }
    fn color(&self) -> [u8; 3] {
        from_hsv(self.h, self.s, self.v)
    }
    fn sync_text(&mut self) {
        let c = self.color();
        self.hex = format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
        self.rgb = c.map(|x| x.to_string());
    }
    /// Take a colour typed in; keeps the hue of greys.
    fn set(&mut self, c: [u8; 3]) {
        let (h, s, v) = to_hsv(c);
        if s > 0.0 {
            self.h = h;
        }
        (self.s, self.v) = (s, v);
    }
}

/// Synapse's colour button: swatch + arrow; opens the 40 preset colours and
/// 16 slots for the user's own («+» opens the editor). `allow_none` adds «Нет
/// цвета» (`None`). True when the colour changed.
pub fn color_choice(ui: &mut Ui, id: &str, value: &mut Option<[u8; 3]>, allow_none: bool) -> bool {
    let pid = ui.make_persistent_id(("color", id));
    let mut st: Picker = ui.data(|d| d.get_temp(pid)).unwrap_or_default();
    let (rect, resp) = ui.allocate_exact_size(vec2(52.0, 26.0), Sense::click());
    let p = ui.painter();
    p.rect_stroke(rect, 0, Stroke::new(1.0, if st.open { GREEN } else { LINE }), StrokeKind::Inside);
    let sw = Rect::from_min_size(rect.min + vec2(4.5, 4.5), vec2(17.0, 17.0));
    match value {
        Some(c) => {
            p.rect_filled(sw, 1, c32(*c));
        }
        None => {
            p.rect_stroke(sw, 1, Stroke::new(1.0, LINE), StrokeKind::Inside);
            p.line_segment([sw.left_bottom(), sw.right_top()], Stroke::new(1.5, Color32::LIGHT_RED));
        }
    }
    let a = pos2(rect.right() - 14.0, rect.center().y);
    let tri = if st.open {
        vec![a + vec2(-5.0, 3.0), a + vec2(5.0, 3.0), a + vec2(0.0, -3.0)]
    } else {
        vec![a + vec2(-5.0, -3.0), a + vec2(5.0, -3.0), a + vec2(0.0, 3.0)]
    };
    p.add(Shape::convex_polygon(tri, if ui.is_enabled() { TEXT } else { LINE }, Stroke::NONE));
    if resp.clicked() {
        st.open = !st.open;
        st.edit = None;
        st.custom = synapse_lite::config::Config::load().custom_colors;
    }
    let mut changed = false;
    if st.open {
        let area = egui::Area::new(pid.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + vec2(0.0, 2.0))
            .show(ui.ctx(), |ui| {
                if st.edit.is_some() {
                    editor(ui, &mut st, value, &mut changed);
                } else {
                    palette(ui, &mut st, value, allow_none, &mut changed);
                }
            });
        // A click on the page itself (not on this popup, which floats above it) closes it.
        let on_page = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten())
            .and_then(|pos| ui.ctx().layer_id_at(pos))
            .is_some_and(|l| l.order == egui::Order::Background);
        if (on_page && !resp.contains_pointer() && !area.response.contains_pointer())
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            st.open = false;
        }
    }
    if !st.open {
        st.edit = None;
    }
    ui.data_mut(|d| d.insert_temp(pid, st));
    changed
}

/// Ring and dot on the chosen swatch.
fn mark_chosen(p: &egui::Painter, r: Rect) {
    p.rect_stroke(r.expand(2.0), 4, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
    p.circle_stroke(r.center(), 5.0, Stroke::new(4.0, Color32::BLACK));
    p.circle_stroke(r.center(), 5.0, Stroke::new(2.0, Color32::WHITE));
}

fn palette(ui: &mut Ui, st: &mut Picker, value: &mut Option<[u8; 3]>, allow_none: bool, changed: &mut bool) {
    let (pad, sw, pitch) = (11.0, 21.0, 32.0);
    let w = pad * 2.0 + pitch * 7.0 + sw + 1.0;
    let h = 270.0 + if allow_none { 34.0 } else { 0.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, 0, CARD, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let cell = |row: usize, col: usize, top: f32| {
        Rect::from_min_size(rect.min + vec2(pad + col as f32 * pitch, top + row as f32 * pitch), vec2(sw, sw))
    };
    let mut chosen: Option<Option<[u8; 3]>> = None;
    for (i, &v) in PALETTE.iter().enumerate() {
        let r = cell(i / 8, i % 8, pad);
        let c = rgb_of(v);
        let s = ui.interact(r, ui.scope_id().with(("sw", i)), Sense::click());
        p.rect(r, 3, c32(c), Stroke::new(1.0, Color32::from_black_alpha(60)), StrokeKind::Inside);
        if *value == Some(c) {
            mark_chosen(&p, r);
        } else if s.hovered() {
            p.rect_stroke(r.expand(2.0), 4, Stroke::new(1.0, TEXT), StrokeKind::Outside);
        }
        if s.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            chosen = Some(Some(c));
        }
    }
    p.text(rect.min + vec2(pad + 2.0, 188.0), Align2::LEFT_CENTER, "Цвет", FontId::proportional(14.0), TEXT);
    for i in 0..CUSTOM_SLOTS {
        let r = cell(i / 8, i % 8, 204.0);
        let s = ui.interact(r, ui.scope_id().with(("slot", i)), Sense::click());
        let s = s.on_hover_cursor(egui::CursorIcon::PointingHand);
        match st.custom.get(i).copied() {
            Some(c) => {
                p.rect_filled(r, 3, c32(c));
                if *value == Some(c) {
                    mark_chosen(&p, r);
                } else if s.hovered() {
                    p.rect_stroke(r.expand(2.0), 4, Stroke::new(1.0, TEXT), StrokeKind::Outside);
                }
                if s.clicked() {
                    chosen = Some(Some(c));
                }
            }
            None => {
                let edge = if s.hovered() { TEXT } else { LINE };
                p.rect_stroke(r, 3, Stroke::new(1.0, edge), StrokeKind::Inside);
                let (m, d) = (r.center(), 5.0);
                let plus = Stroke::new(2.0, Color32::from_gray(0x77));
                p.line_segment([m - vec2(d, 0.0), m + vec2(d, 0.0)], plus);
                p.line_segment([m - vec2(0.0, d), m + vec2(0.0, d)], plus);
                if s.clicked() {
                    st.edit = Some(Edit::new(value.unwrap_or([0x44, 0xD6, 0x2C])));
                }
            }
        }
    }
    if allow_none {
        let r = Rect::from_min_size(rect.min + vec2(pad, 270.0), vec2(w - 2.0 * pad, 24.0));
        let s = ui.interact(r, ui.scope_id().with("none"), Sense::click());
        let c = if s.hovered() { Color32::WHITE } else { TEXT };
        let sw = Rect::from_min_size(r.min + vec2(0.0, 1.5), vec2(sw, sw));
        p.rect_stroke(sw, 3, Stroke::new(1.0, LINE), StrokeKind::Inside);
        p.line_segment([sw.left_bottom(), sw.right_top()], Stroke::new(1.5, Color32::LIGHT_RED));
        if value.is_none() {
            mark_chosen(&p, sw);
        }
        p.text(pos2(sw.right() + 10.0, sw.center().y), Align2::LEFT_CENTER, "Нет цвета", FontId::proportional(14.0), c);
        if s.clicked() {
            chosen = Some(None);
        }
    }
    if let Some(c) = chosen {
        *value = c;
        *changed = true;
        st.open = false;
    }
}

/// Custom colour editor: hue/saturation square, brightness, HEX and R/G/B.
fn editor(ui: &mut Ui, st: &mut Picker, value: &mut Option<[u8; 3]>, changed: &mut bool) {
    let Some(mut e) = st.edit.clone() else { return };
    let (rect, _) = ui.allocate_exact_size(vec2(236.0, 288.0), Sense::hover());
    let p = ui.painter().clone();
    p.rect(rect, 0, CARD, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));

    // Hue across, saturation down (full brightness), as in Synapse.
    let sq = at(10.0, 10.0, 215.0, 128.0);
    // A fine grid, so the colours blend evenly (triangles mix linearly).
    let (cols, rows) = (36u32, 8u32);
    let mut mesh = Mesh::default();
    for i in 0..=cols {
        let k = i as f32 / cols as f32;
        let x = egui::lerp(sq.left()..=sq.right(), k);
        for j in 0..=rows {
            let s = 1.0 - j as f32 / rows as f32;
            mesh.colored_vertex(pos2(x, egui::lerp(sq.top()..=sq.bottom(), 1.0 - s)), c32(from_hsv(k.min(0.9999), s, 1.0)));
        }
    }
    let at_v = |i: u32, j: u32| i * (rows + 1) + j;
    for i in 0..cols {
        for j in 0..rows {
            mesh.add_triangle(at_v(i, j), at_v(i, j + 1), at_v(i + 1, j));
            mesh.add_triangle(at_v(i, j + 1), at_v(i + 1, j), at_v(i + 1, j + 1));
        }
    }
    p.add(Shape::mesh(mesh));
    p.rect_stroke(sq, 0, Stroke::new(1.0, LINE), StrokeKind::Outside);
    let r = ui.interact(sq, ui.scope_id().with("sq"), Sense::click_and_drag());
    let mut moved = false;
    if let Some(m) = r.interact_pointer_pos() {
        e.h = ((m.x - sq.left()) / sq.width()).clamp(0.0, 0.9999);
        e.s = 1.0 - ((m.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
        moved = true;
    }
    let mark = pos2(sq.left() + e.h * sq.width(), sq.top() + (1.0 - e.s) * sq.height());
    p.circle_stroke(mark, 7.0, Stroke::new(2.0, Color32::WHITE));

    // Brightness: swatch, then black -> colour.
    let sw = at(10.0, 150.0, 26.0, 26.0);
    p.rect_filled(sw, 0, c32(e.color()));
    let bar = at(47.0, 155.0, 139.0, 15.0);
    let full = c32(from_hsv(e.h, e.s, 1.0));
    let mut mesh = Mesh::default();
    for (pt, c) in [(bar.left_top(), Color32::BLACK), (bar.left_bottom(), Color32::BLACK), (bar.right_top(), full), (bar.right_bottom(), full)] {
        mesh.colored_vertex(pt, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(Shape::mesh(mesh));
    let r = ui.interact(bar.expand2(vec2(4.0, 6.0)), ui.scope_id().with("v"), Sense::click_and_drag());
    if let Some(m) = r.interact_pointer_pos() {
        e.v = ((m.x - bar.left()) / bar.width()).clamp(0.0, 1.0);
        moved = true;
    }
    let hx = bar.left() + e.v * bar.width();
    let handle = Rect::from_center_size(pos2(hx, bar.center().y), vec2(8.0, 19.0));
    p.rect(handle, 1, Color32::from_black_alpha(40), Stroke::new(1.5, Color32::WHITE), StrokeKind::Middle);
    let t = handle.top() - 2.0;
    p.add(Shape::convex_polygon(vec![pos2(hx - 4.0, t - 4.0), pos2(hx + 4.0, t - 4.0), pos2(hx, t)], Color32::WHITE, Stroke::NONE));
    if moved {
        e.sync_text();
    }

    // HEX and R, G, B fields with their names under them.
    let font = FontId::proportional(14.0);
    let field = |ui: &mut Ui, r: Rect, s: &mut String, key: &str, max: usize| -> bool {
        let out = ui.put(
            r,
            egui::TextEdit::singleline(s)
                .id(ui.scope_id().with(key))
                .font(font.clone())
                .char_limit(max)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::symmetric(4, 5))
                .align(Align2::CENTER_CENTER)
                .text_color(TEXT),
        );
        let edge = if out.has_focus() { GREEN } else { LINE };
        ui.painter().rect_stroke(r, 0, Stroke::new(1.0, edge), StrokeKind::Inside);
        out.changed()
    };
    let hex_r = at(10.0, 186.0, 70.0, 27.0);
    if field(ui, hex_r, &mut e.hex, "hex", 6) {
        let h = e.hex.trim().trim_start_matches('#');
        if let (6, Ok(v)) = (h.len(), u32::from_str_radix(h, 16)) {
            e.set(rgb_of(v));
            e.rgb = rgb_of(v).map(|x| x.to_string());
        }
    }
    p.text(pos2(hex_r.center().x, rect.top() + 227.0), Align2::CENTER_CENTER, "HEX", font.clone(), TEXT);
    for (i, (x, name)) in [(86.0, "R"), (134.0, "G"), (182.0, "B")].into_iter().enumerate() {
        let r = at(x, 186.0, 43.0, 27.0);
        let mut s = e.rgb[i].clone();
        if field(ui, r, &mut s, name, 3) {
            s.retain(|c| c.is_ascii_digit());
            e.rgb[i] = s.clone();
            if let Ok(v) = s.parse::<u16>() {
                let mut c = e.color();
                c[i] = v.min(255) as u8;
                e.set(c);
                e.hex = format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]);
            }
        }
        p.text(pos2(r.center().x, rect.top() + 227.0), Align2::CENTER_CENTER, name, font.clone(), TEXT);
    }

    // ОТМЕНА / СОХРАНИТЬ.
    let button = |ui: &mut Ui, r: Rect, s: &str, fill: Color32, fg: Color32| {
        let resp = ui.interact(r, ui.scope_id().with(s), Sense::click());
        let fill = if resp.hovered() { fill.gamma_multiply(1.15) } else { fill };
        ui.painter().rect_filled(r, 2, fill);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, s, FontId::proportional(13.5), fg);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    };
    let cancel = button(ui, at(16.0, 249.0, 96.0, 28.0), "ОТМЕНА", Color32::from_gray(0x6B), Color32::WHITE);
    let save = button(ui, at(124.0, 249.0, 96.0, 28.0), "СОХРАНИТЬ", GREEN, Color32::BLACK);
    st.edit = Some(e.clone());
    if cancel {
        st.edit = None;
    }
    if save {
        let c = e.color();
        let mut cfg = synapse_lite::config::Config::load();
        let list = &mut cfg.custom_colors;
        if !list.contains(&c) {
            if list.len() >= CUSTOM_SLOTS {
                list.truncate(CUSTOM_SLOTS - 1);
            }
            list.push(c);
            let _ = cfg.save();
        }
        st.custom = cfg.custom_colors;
        *value = Some(c);
        *changed = true;
        st.edit = None;
        st.open = false;
    }
}

// ---------------------------------------------------------------- tables

/// Editable fan curve, as in Synapse: drag points up and down, click the
/// chart to add one, double-click a point to remove it (2-20 points). On the
/// left: the RPM / % switch and the axis name. True when the curve should be saved.
pub fn fan_chart(
    ui: &mut Ui, curve: &mut Curve, range: (f32, f32), now: Option<f32>, percent: &mut bool, fahrenheit: bool,
) -> bool {
    let (all, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 432.0), Sense::click());
    let plot = Rect::from_min_max(all.min + vec2(94.0, 16.0), all.max - vec2(28.0, 36.0));
    let p = ui.painter().clone();
    let (lo, hi) = (PAD_FAN_MIN as f32, PAD_FAN_MAX as f32);
    let (t0, t1) = range;
    let x_of = |t: f32| egui::remap_clamp(t, t0..=t1, plot.left()..=plot.right());
    let y_of = |r: f32| egui::remap_clamp(r, lo..=hi, plot.bottom()..=plot.top());
    let t_of = |x: f32| egui::remap_clamp(x, plot.left()..=plot.right(), t0..=t1);
    let r_of = |y: f32| egui::remap_clamp(y, plot.top()..=plot.bottom(), hi..=lo);
    let small = FontId::proportional(12.0);
    let grid = Stroke::new(1.0, Color32::from_gray(0x4A));
    p.rect_filled(plot, 0, Color32::BLACK);
    let steps = ((t1 - t0) / 5.0).round() as i32;
    for i in 0..=steps {
        let t = t0 + i as f32 * 5.0;
        p.line_segment([pos2(x_of(t), plot.top()), pos2(x_of(t), plot.bottom())], grid);
        let s = if fahrenheit { format!("{:.0}°F", t * 1.8 + 32.0) } else { format!("{t:.0}°C") };
        p.text(pos2(x_of(t), plot.bottom() + 25.0), Align2::CENTER_CENTER, s, small.clone(), TEXT);
    }
    // Values sit above their grid lines.
    for i in 0..=4 {
        let r = lo + (hi - lo) * i as f32 / 4.0;
        p.line_segment([pos2(plot.left(), y_of(r)), pos2(plot.right(), y_of(r))], grid);
        let s = if *percent { format!("{:.0}%", r / hi * 100.0) } else { format!("{r:.0}") };
        p.text(pos2(plot.left() - 18.0, y_of(r) - 15.0), Align2::RIGHT_CENTER, s, small.clone(), TEXT);
    }

    // RPM / % switch: an upright pill, the chosen half filled green.
    let sw = Rect::from_min_size(pos2(plot.left() - 73.0, plot.top() + 43.0), vec2(33.0, 97.0));
    p.rect_stroke(sw, 16, Stroke::new(1.0, LINE), StrokeKind::Inside);
    for (half, label, is_pct) in [(0, "RPM", false), (1, "%", true)] {
        let cell = Rect::from_min_size(sw.min + vec2(3.0, 3.0 + half as f32 * 45.5), vec2(27.0, 45.5));
        let r = ui.interact(cell, resp.id.with(("unit", half)), Sense::click());
        let on = *percent == is_pct;
        if on {
            p.rect_filled(cell.shrink2(vec2(0.0, 3.0)), 13, GREEN);
        }
        let c = if on { Color32::BLACK } else if r.hovered() { Color32::WHITE } else { TEXT };
        text_up(&p, cell.center(), label, FontId::proportional(13.0), c);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *percent = is_pct;
        }
    }
    let name = "Скорость вращения вентилятора";
    let g = p.layout_no_wrap(name.into(), small.clone(), TEXT);
    text_up(&p, pos2(sw.center().x, sw.bottom() + 6.0 + g.size().x / 2.0), name, small.clone(), TEXT);

    let mut save = false;
    let mut tip: Option<(Pos2, f32, u16)> = None;
    let mut remove = None;
    let mut on_point = false;
    for i in 0..curve.len() {
        let (t, rpm) = curve[i];
        let c = pos2(x_of(t), y_of(rpm as f32));
        let r = ui.interact(Rect::from_center_size(c, Vec2::splat(24.0)), resp.id.with(i), Sense::click_and_drag());
        if let (true, Some(m)) = (r.dragged(), r.interact_pointer_pos()) {
            curve[i].1 = round_rpm(r_of(m.y));
        }
        save |= r.drag_stopped();
        if r.double_clicked() {
            remove = Some(i);
        }
        if r.hovered() || r.dragged() {
            on_point = true;
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            tip = Some((pos2(c.x, y_of(curve[i].1 as f32)), t, curve[i].1));
        }
    }
    if let Some(i) = remove {
        save |= remove_point(curve, i);
    }
    if resp.clicked() && !on_point {
        if let Some(m) = resp.interact_pointer_pos().filter(|m| plot.contains(*m)) {
            save |= add_point(curve, t_of(m.x), round_rpm(r_of(m.y)));
        }
    }
    // The first and last values reach the axis ends.
    let mut pts: Vec<Pos2> = curve.iter().map(|&(t, r)| pos2(x_of(t), y_of(r as f32))).collect();
    if let (Some(&f), Some(&l)) = (pts.first(), pts.last()) {
        pts.insert(0, pos2(plot.left(), f.y));
        pts.push(pos2(plot.right(), l.y));
    }
    p.line(pts, Stroke::new(2.0, GREEN));
    if let Some(t) = now.filter(|t| (t0..=t1).contains(t)) {
        let (x, y) = (x_of(t), y_of(speed_at(curve, t) as f32));
        let st = Stroke::new(2.0, Color32::from_gray(0xAA));
        for (a, b) in [(pos2(plot.left(), y), pos2(x, y)), (pos2(x, y), pos2(x, plot.bottom()))] {
            p.extend(Shape::dashed_line(&[a, b], st, 5.0, 3.0));
        }
        for c in [pos2(plot.left(), y), pos2(x, plot.bottom())] {
            let d = 5.0;
            p.add(Shape::convex_polygon(
                vec![c - vec2(0.0, d), c + vec2(d, 0.0), c + vec2(0.0, d), c - vec2(d, 0.0)],
                Color32::from_gray(0xAA), Stroke::NONE));
        }
    }
    for &(t, r) in curve.iter() {
        p.circle_filled(pos2(x_of(t), y_of(r as f32)), 6.5, GREEN);
    }
    if let Some((c, t, rpm)) = tip {
        let temp = if fahrenheit { format!("{:.0}°F", t * 1.8 + 32.0) } else { format!("{t:.0}°C") };
        let speed = if *percent { format!("{:.0}%", rpm as f32 / hi * 100.0) } else { format!("{rpm} RPM") };
        let g = p.layout_no_wrap(format!("{temp} · {speed}"), small, Color32::BLACK);
        let dy = if c.y - plot.top() < 34.0 { 22.0 } else { -22.0 };
        let half = g.size().x / 2.0 + 8.0;
        let x = c.x.clamp(plot.left() + half, plot.right() - half);
        let b = Rect::from_center_size(pos2(x, c.y + dy), g.size() + vec2(16.0, 6.0));
        p.rect_filled(b, 2, GREEN);
        p.galley(b.center() - g.size() / 2.0, g, Color32::BLACK);
    }
    save
}

/// Two equal columns, or one under the other when the window is narrow.
pub fn two_columns<S>(
    ui: &mut Ui, s: &mut S, left: impl FnOnce(&mut S, &mut Ui), right: impl FnOnce(&mut S, &mut Ui),
) {
    let gap = 20.0;
    let w = ui.available_width();
    if w < 820.0 {
        left(s, ui);
        right(s, ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let size = vec2((w - gap) / 2.0, 0.0);
        let col = Layout::top_down(Align::Min);
        ui.allocate_ui_with_layout(size, col, |ui| { ui.set_width(size.x); ui.spacing_mut().item_spacing = vec2(10.0, 20.0); left(s, ui) });
        ui.allocate_ui_with_layout(size, col, |ui| { ui.set_width(size.x); ui.spacing_mut().item_spacing = vec2(10.0, 20.0); right(s, ui) });
    });
}

/// Slider over a few named steps (e.g. Короткая / Средне / Длительная).
pub fn slider_labeled(ui: &mut Ui, v: &mut u16, min: u16, max: u16, labels: &[&str]) -> bool {
    let w = ui.available_width().min(420.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, 46.0), Sense::click_and_drag());
    let track = Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 12.0), pos2(rect.right() - 8.0, rect.top() + 17.0));
    if let Some(p) = r.interact_pointer_pos() {
        let k = ((p.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *v = (min as f32 + k * (max - min) as f32).round() as u16;
    }
    let p = ui.painter();
    let x_of = |i: u16| track.left() + (i - min) as f32 / (max - min).max(1) as f32 * track.width();
    let x = x_of((*v).clamp(min, max));
    p.rect_filled(track, 2, TRACK);
    p.rect_filled(track.with_max_x(x), 2, GREEN);
    p.circle_filled(pos2(x, track.center().y), 8.0, GREEN);
    for (i, l) in labels.iter().enumerate() {
        let lx = x_of(min + i as u16);
        let align = if i == 0 { Align2::LEFT_TOP } else if i + 1 == labels.len() { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
        p.text(pos2(lx, rect.top() + 28.0), align, l, FontId::proportional(12.5), TEXT);
    }
    r.drag_stopped() || r.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lighting page has the «От Сети / От Батареи» tabs in two cards:
    /// a click must reach the upper ones as well as the lower ones.
    #[test]
    fn source_tabs_in_two_cards_both_take_clicks() {
        for lower in [false, true] {
            let ctx = egui::Context::default();
            let (mut battery, mut rows) = (false, [Rect::ZERO; 2]);
            let mut frame = |events: Vec<egui::Event>, battery: &mut bool| {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    for r in &mut rows {
                        card(ui, |ui| *r = source_tabs(ui, battery, false).0);
                    }
                });
                out.textures_delta.clear();
                rows
            };
            let rows = frame(vec![], &mut battery);
            // «От Батареи» is the second tab; its left edge is about 105 px in.
            let pos = rows[lower as usize].left_center() + vec2(150.0, 0.0);
            let button = |pressed| egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(pos)], &mut battery);
            frame(vec![button(true)], &mut battery);
            frame(vec![button(false)], &mut battery);
            frame(vec![], &mut battery);
            assert!(battery, "click on the {} tabs lost", if lower { "lower" } else { "upper" });
        }
    }

    #[test]
    fn hsv_round_trip() {
        for c in [[0x44, 0xD6, 0x2C], [255, 0, 0], [0, 0, 0], [255, 255, 255], [0x80, 0x40, 0x00]] {
            let (h, s, v) = to_hsv(c);
            assert_eq!(from_hsv(h, s, v), c);
        }
    }
}
