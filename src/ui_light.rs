//! ПОДСВЕТКА tab of every device: brightness, «ВЫКЛЮЧЕНИЕ ПОДСВЕТКИ» and
//! «ЭФФЕКТЫ» with Synapse's effect list and parameters per device.
use eframe::egui::{self, RichText, Ui, vec2};
use synapse_lite::config::{Config, LightsOff};
use synapse_lite::devices::Rgb;
use synapse_lite::lighting::{Area, Effect, Target};

use super::{App, Page, blade, dock, done, pad};
use crate::widgets::*;

/// Current effect (if known) and brightness 0-255, as read from a device.
pub type Light = (Option<Effect>, u8);

pub struct LightEdit {
    pub effect: Option<Effect>,
    pub on: bool,
    pub pct: u16,
    /// Laptop on battery (when not linked to the mains setting).
    pub on_battery: bool,
    pub pct_battery: u16,
    /// A colour was edited; sent when the pointer is released.
    pub dirty: bool,
}

fn to_pct(b: u8) -> u16 {
    ((b as f32 / 2.55).round() as u16).max(1)
}

fn to_level(on: bool, pct: u16) -> u8 {
    if on { (pct as f32 * 2.55).round() as u8 } else { 0 }
}

impl LightEdit {
    pub fn new(effect: Option<Effect>) -> Self {
        LightEdit { effect, on: true, pct: 100, on_battery: true, pct_battery: 50, dirty: false }
    }
    /// Show what the device reports.
    pub fn set(&mut self, (e, level): Light) {
        if e.is_some() {
            self.effect = e;
        }
        self.set_level(level);
    }
    pub fn set_level(&mut self, b: u8) {
        self.on = b > 0;
        if b > 0 {
            self.pct = to_pct(b);
        }
    }
    /// The laptop's saved brightness for mains and battery.
    pub fn set_saved(&mut self, mains: Option<u8>, battery: Option<u8>) {
        if let Some(b) = mains.filter(|b| *b != self.level()) {
            self.set_level(b);
        }
        if let Some(b) = battery.or(mains) {
            self.on_battery = b > 0;
            if b > 0 {
                self.pct_battery = to_pct(b);
            }
        }
    }
    pub fn level(&self) -> u8 {
        to_level(self.on, self.pct)
    }
}

fn rgb(c: [u8; 3]) -> Rgb {
    Rgb(c[0], c[1], c[2])
}

fn arr(c: Rgb) -> [u8; 3] {
    [c.0, c.1, c.2]
}

pub fn lights_off(c: &mut Config, p: Page, battery: bool) -> &mut LightsOff {
    match p {
        Page::Blade | Page::Home if battery && !c.blade.light_linked => &mut c.blade.off_battery,
        Page::Blade | Page::Home => &mut c.blade.off,
        Page::Mouse => &mut c.mouse.off,
        Page::Dock => &mut c.dock.off,
        Page::Pad => &mut c.pad.off,
    }
}

pub fn target(p: Page) -> Target {
    match p {
        Page::Blade | Page::Home => Target::Keyboard,
        Page::Mouse => Target::Mouse,
        Page::Dock => Target::Dock,
        Page::Pad => Target::Pad,
    }
}

impl App {
    pub(super) fn light(&mut self, p: Page) -> &mut LightEdit {
        match p {
            Page::Blade | Page::Home => &mut self.light_blade,
            Page::Mouse => &mut self.light_mouse,
            Page::Dock => &mut self.light_dock,
            Page::Pad => &mut self.light_pad,
        }
    }

    /// `battery`: the laptop's «От батареи» brightness (saved, applied by the tray).
    fn send_brightness(&mut self, p: Page, battery: bool) {
        let e = self.light(p);
        let v = if battery { to_level(e.on_battery, e.pct_battery) } else { e.level() };
        if battery && synapse_lite::config::on_mains() {
            self.save(|c| c.blade.kbd_brightness_battery = Some(v));
            self.note(Ok("Сохранено, будет применено при работе от батареи".into()));
            return;
        }
        self.run(
            move |d| {
                let r = match p {
                    Page::Blade | Page::Home => blade(d)?.set_kbd_brightness(v),
                    Page::Mouse => dock(d)?.set_mouse_brightness(v),
                    Page::Dock => dock(d)?.set_dock_brightness(v),
                    Page::Pad => pad(d)?.set_brightness(v),
                };
                done(r, "Яркость изменена")
            },
            move |c| {
                let slot = match p {
                    Page::Blade | Page::Home if battery => &mut c.blade.kbd_brightness_battery,
                    Page::Blade | Page::Home => &mut c.blade.kbd_brightness,
                    Page::Mouse => &mut c.mouse.brightness,
                    Page::Dock => &mut c.dock.brightness,
                    Page::Pad => &mut c.pad.brightness,
                };
                *slot = Some(v);
            },
        );
    }

    pub(super) fn send_effect(&mut self, p: Page) {
        let e = self.light(p);
        e.dirty = false;
        let Some(fx) = e.effect else { return };
        // Choosing an effect for a dark device means "light it up".
        if !e.on {
            e.on = true;
            if p == Page::Blade {
                self.send_brightness(p, false); // not part of the keyboard effect command
            }
        }
        let v = self.light(p).level();
        self.run(
            move |d| {
                let r = match p {
                    Page::Blade | Page::Home => blade(d)?.set_kbd_effect(&fx),
                    Page::Mouse => dock(d)?.set_mouse_effect(&fx, v),
                    Page::Dock => dock(d)?.set_dock_effect(&fx, v),
                    Page::Pad => pad(d)?.set_effect(&fx, v),
                };
                done(r, format!("Эффект: {}", fx.kind().label()))
            },
            move |c| match p {
                // The tray draws host effects; it watches these settings.
                Page::Blade | Page::Home => c.blade.kbd_effect = Some(fx),
                Page::Mouse => (c.mouse.effect, c.mouse.brightness) = (Some(fx), Some(v)),
                Page::Dock => (c.dock.effect, c.dock.brightness) = (Some(fx), Some(v)),
                Page::Pad => (c.pad.effect, c.pad.brightness) = (Some(fx), Some(v)),
            },
        );
    }

    pub(super) fn brightness_cards(&mut self, ui: &mut Ui) {
        let p = self.page;
        let laptop = p == Page::Blade;
        card(ui, |ui| {
            let mut battery = false;
            if laptop {
                title(ui, "ПОДСВЕТКА СИСТЕМЫ");
                ui.add_space(2.0);
                battery = self.source_switch(ui);
                ui.add_space(8.0);
            }
            let e = self.light(p);
            let (on, pct) = if battery { (&mut e.on_battery, &mut e.pct_battery) } else { (&mut e.on, &mut e.pct) };
            let mut send = title_toggle(ui, "ЯРКОСТЬ", on);
            ui.add_space(if laptop { 2.0 } else { 0.0 });
            let enabled = *on;
            let ends = laptop.then_some(("ВЫКЛ.", "МАКС. ЯРКОСТЬ"));
            ui.add_enabled_ui(enabled, |ui| send |= slider_ex(ui, pct, 0, 100, 1, "", ends));
            if *pct == 0 && *on {
                *on = false;
            }
            if laptop && battery && *pct >= 80 && enabled {
                dim(ui, "*Этот параметр может сократить время работы от батареи");
            }
            if send {
                self.send_brightness(p, battery);
            }
        });
        card(ui, |ui| self.lights_off_card(ui, p));
    }

    /// «От Сети / От Батареи» tabs with the link button; true = battery shown.
    fn source_switch(&mut self, ui: &mut Ui) -> bool {
        let mut linked = self.cfg.blade.light_linked;
        let mut battery = self.light_battery_tab && !linked;
        let (row, x) = source_tabs(ui, &mut battery, linked);
        let icon = egui::Rect::from_center_size(egui::pos2(x + 22.0, row.center().y), vec2(30.0, 30.0));
        let r = ui.interact(icon, ui.scope_id().with(("link", row.top() as i32)), egui::Sense::click());
        link_icon(ui, icon, linked, r.hovered());
        let tip = if linked { "Разъединить: свои настройки для сети и батареи" } else { "Связать: одинаково от сети и от батареи" };
        if r.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            linked = !linked;
            self.save(|c| c.blade.light_linked = linked);
        }
        self.light_battery_tab = battery;
        battery && !linked
    }

    fn lights_off_card(&mut self, ui: &mut Ui, p: Page) {
        let laptop = p == Page::Blade;
        title(ui, "ВЫКЛЮЧЕНИЕ ПОДСВЕТКИ");
        let battery = if laptop {
            ui.add_space(2.0);
            self.source_switch(ui)
        } else {
            false
        };
        ui.add_space(4.0);
        let mut o = *lights_off(&mut self.cfg, p, battery);
        // The laptop counts up to an hour (30 min by default), the rest up to 15.
        let max = if laptop { 60 } else { 15 };
        if laptop && !o.idle && o.idle_min == synapse_lite::config::LightsOff::default().idle_min {
            o.idle_min = 30;
        }
        o.idle_min = o.idle_min.clamp(1, max);
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut ch = check(ui, &mut o.display, "При отключенном дисплее");
        ch |= check(ui, &mut o.idle, "При бездействии в течение (минут)");
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(31.0);
            ui.vertical(|ui| ui.add_enabled_ui(o.idle, |ui| ch |= slider(ui, &mut o.idle_min, 1, max, 1, "")));
        });
        if ch {
            // Done by the tray process, which watches the settings file.
            self.save(|c| *lights_off(c, p, battery) = o);
        }
        // Laptop: low battery, on the battery tab or when both are linked.
        if laptop && (battery || self.cfg.blade.light_linked) {
            let mut low = self.cfg.blade.low_battery;
            let mut pct = self.cfg.blade.low_battery_pct.unwrap_or(20) as u16;
            let label = if self.cfg.blade.light_linked {
                "Когда уровень заряда батареи падает ниже (%) — только при работе от батареи:"
            } else {
                "Когда уровень заряда батареи падает ниже (%):"
            };
            let mut ch = check(ui, &mut low, label);
            ui.horizontal(|ui| {
                ui.add_space(31.0);
                ui.vertical(|ui| ui.add_enabled_ui(low, |ui| ch |= slider(ui, &mut pct, 10, 50, 1, " %")));
            });
            if ch {
                self.save(|c| (c.blade.low_battery, c.blade.low_battery_pct) = (low, Some(pct as u8)));
            }
        }
    }

    pub(super) fn effects_card(&mut self, ui: &mut Ui) {
        let p = self.page;
        let t = target(p);
        title(ui, "ЭФФЕКТЫ");
        ui.add_space(4.0);
        ui.label("Готовые эффекты — это предустановки, которые можно сохранить в профиле устройства и синхронизировать с другими совместимыми устройствами с поддержкой Razer Chroma.");
        let battery = self.mouse.as_ref().map(|m| m.battery_pct);
        let e = self.light(p);
        let before = e.effect;
        let name = e.effect.map_or("Выберите эффект", |x| x.kind().label());
        let mut apply = false;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            effect_combo(ui, name, |ui| {
                for &k in t.kinds() {
                    let on = e.effect.map(|x| x.kind()) == Some(k);
                    if ui.selectable_label(on, k.label()).clicked() && !on {
                        e.effect = Some(k.default_effect());
                    }
                }
            });
            if e.effect.is_some() {
                apply = link(ui, "Применить к другим устройствам");
            }
        });
        let mut send = e.effect != before;
        let mut colors_moved = false;
        if let Some(fx) = &mut e.effect {
            ui.add_space(2.0);
            let (changed, moved) = effect_params(ui, fx, t, battery);
            send |= changed;
            colors_moved = moved;
        }
        if colors_moved {
            e.dirty = true;
        }
        // Colours are sent once the pointer is released, not while dragging.
        send |= e.dirty && !ui.input(|i| i.pointer.any_down());
        let fx = e.effect;
        if send {
            self.send_effect(p);
        }
        if let (true, Some(fx)) = (apply, fx) {
            self.apply_to_others(p, fx);
        }
    }

    /// Same effect on the other connected devices that offer it.
    fn apply_to_others(&mut self, from: Page, fx: Effect) {
        let mut done_any = false;
        for (q, ok) in [
            (Page::Blade, self.has_blade),
            (Page::Mouse, self.mouse.is_some()),
            (Page::Dock, self.has_dock),
            (Page::Pad, self.has_pad),
        ] {
            if ok && q != from && target(q).kinds().contains(&fx.kind()) {
                self.light(q).effect = Some(fx);
                self.send_effect(q);
                done_any = true;
            }
        }
        if !done_any {
            self.note(Err("Не применимо к другим вашим устройствам".into()));
        }
    }
}

/// Parameter panel of an effect. Returns (changed now, colour being dragged).
fn effect_params(ui: &mut Ui, fx: &mut Effect, t: Target, battery: Option<u8>) -> (bool, bool) {
    let mut ch = false;
    let mut moved = false;
    // Changes are sent once the pointer is released (see `dirty`).
    let mut color = |ui: &mut Ui, label: &str, c: &mut Rgb, enabled: bool| {
        ui.add_space(4.0);
        ui.label(label);
        ui.add_space(-8.0);
        ui.add_enabled_ui(enabled, |ui| {
            let mut v = Some(arr(*c));
            if color_choice(ui, label, &mut v, false) {
                *c = rgb(v.unwrap_or(arr(*c)));
                moved = true;
            }
        });
    };
    // Цвет 2 can be «нет цвета» (last choice of the palette).
    let second = |ui: &mut Ui, c2: &mut Option<Rgb>, enabled: bool, ch: &mut bool, _: &mut dyn FnMut(&mut Ui, &str, &mut Rgb, bool)| {
        ui.add_space(4.0);
        ui.label("Цвет 2");
        ui.add_space(-8.0);
        ui.add_enabled_ui(enabled, |ui| {
            let mut v = c2.map(arr);
            if color_choice(ui, "Цвет 2", &mut v, true) {
                *c2 = v.map(rgb);
                *ch = true;
            }
        });
    };
    let duration = |ui: &mut Ui, d: &mut u8| -> bool {
        ui.label("Продолжительность");
        let mut v = *d as u16;
        let r = slider_labeled(ui, &mut v, 1, 3, &["Короткая", "Средне", "Длительная"]);
        *d = v as u8;
        r
    };
    match fx {
        Effect::Static(c) => color(ui, "Цвет", c, true),
        Effect::Breathing { c1, c2, random } => {
            color(ui, "Цвет 1", c1, !*random);
            second(ui, c2, !*random, &mut ch, &mut color);
            ch |= check(ui, random, "Случайный цвет");
        }
        Effect::Reactive { color: c, duration: d } => {
            color(ui, "Цвет", c, true);
            ch |= duration(ui, d);
        }
        Effect::Ripple { color: c } => color(ui, "Цвет", c, true),
        Effect::Starlight { c1, c2, random, duration: d } => {
            color(ui, "Цвет 1", c1, !*random);
            second(ui, c2, !*random, &mut ch, &mut color);
            ch |= check(ui, random, "Случайный цвет");
            ch |= duration(ui, d);
        }
        Effect::Tidal { c1, c2, random, outward } => {
            color(ui, "Цвет 1", c1, !*random);
            second(ui, c2, !*random, &mut ch, &mut color);
            ch |= check(ui, random, "Случайный цвет");
            ui.label("Направление");
            ch |= segmented(ui, outward, &[(true, "Наружу"), (false, "Внутрь")]);
        }
        Effect::Wave { forward } => {
            ui.label("Направление");
            let items = if t.circular() {
                [(true, "По часовой"), (false, "Против часовой")]
            } else {
                [(true, "Влево"), (false, "Вправо")]
            };
            ch |= segmented(ui, forward, &items);
        }
        Effect::Wheel { clockwise } => {
            ui.label("Направление");
            ch |= segmented(ui, clockwise, &[(true, "По часовой"), (false, "Против часовой")]);
        }
        Effect::AudioMeter { boost } => {
            ui.label("Усиление цветов");
            let r = ui.add(egui::DragValue::new(boost).range(0.25..=4.0).speed(0.05).fixed_decimals(2));
            if r.changed() {
                *boost = (*boost * 4.0).round() / 4.0;
            }
            ch |= r.drag_stopped() || (r.changed() && !r.dragged());
        }
        Effect::Ambient { area } => {
            ui.label("Область экрана");
            ch |= segmented(ui, area, &[
                (Area::Full, "Весь экран"),
                (Area::Left, "Слева"),
                (Area::Top, "Сверху"),
                (Area::Right, "Справа"),
                (Area::Bottom, "Снизу"),
            ]);
        }
        Effect::BatteryLevel => {
            ui.label(RichText::new("Уровень заряда батареи").strong());
            ui.label(battery.map_or("Мышь не на связи".into(), |b| format!("{b} %")));
        }
        Effect::Spectrum | Effect::Fire => {}
    }
    if fx.is_host() {
        dim(ui, "Этот эффект рисует компьютер: он работает, пока запущена программа в трее.");
    }
    (ch, moved)
}

/// Synapse's effect list button: square box, text and a small arrow.
fn effect_combo(ui: &mut Ui, name: &str, list: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        let v = ui.visuals_mut();
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = egui::CornerRadius::ZERO;
            w.bg_fill = egui::Color32::from_gray(0x0B);
            w.weak_bg_fill = egui::Color32::from_gray(0x0B);
            w.expansion = 0.0;
            w.fg_stroke.color = TEXT;
        }
        v.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, egui::Color32::from_gray(0x4A));
        v.widgets.open.bg_stroke = egui::Stroke::new(1.0, GREEN);
        ui.spacing_mut().button_padding = vec2(7.0, 5.0);
        egui::ComboBox::from_id_salt("effect")
            .width(150.0)
            .selected_text(name)
            .icon(|ui, rect, visuals, open| {
                let c = rect.center();
                let pts = if open {
                    vec![c + vec2(-5.0, 2.5), c + vec2(5.0, 2.5), c + vec2(0.0, -3.0)]
                } else {
                    vec![c + vec2(-5.0, -2.5), c + vec2(5.0, -2.5), c + vec2(0.0, 3.0)]
                };
                ui.painter().add(egui::Shape::convex_polygon(pts, visuals.fg_stroke.color, egui::Stroke::NONE));
            })
            .show_ui(ui, list);
    });
}

/// Chain-link icon: joined when linked, broken (with a slash) when not.
fn link_icon(ui: &Ui, rect: egui::Rect, linked: bool, hover: bool) {
    let p = ui.painter();
    let c = if hover { egui::Color32::WHITE } else { TEXT };
    let st = egui::Stroke::new(2.0, c);
    let m = rect.center();
    // Two links along the diagonal (bottom-left to top-right).
    let dir = vec2(1.0, -1.0).normalized();
    let side = vec2(1.0, 1.0).normalized();
    let gap = if linked { 3.5 } else { 7.5 };
    for s in [-1.0f32, 1.0] {
        let centre = m + dir * s * gap;
        let arc = |end: egui::Pos2, from: f32| {
            (0..=12).map(move |i| {
                let a = from + std::f32::consts::PI * i as f32 / 12.0;
                end + (dir * a.cos() + side * a.sin()) * 2.8
            })
        };
        let half = std::f32::consts::FRAC_PI_2;
        let mut pts: Vec<egui::Pos2> = arc(centre + dir * 3.0, -half).chain(arc(centre - dir * 3.0, half)).collect();
        pts.push(pts[0]);
        p.add(egui::Shape::line(pts, st));
    }
    if !linked {
        // Little break marks across the gap.
        for s in [-1.0f32, 1.0] {
            let a = m + side * s * 5.5 + dir * s * -1.0;
            p.line_segment([a, a + side * s * 3.0], egui::Stroke::new(1.6, c));
        }
    }
}
