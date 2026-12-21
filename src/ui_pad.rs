//! Cooling pad ПРОИЗВОДИТЕЛЬНОСТЬ tab, as in Synapse: small CPU/GPU tables
//! next to the pad's picture with its buttons, the system mode, and fan
//! control (fixed presets or the smart curve).
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use synapse_lite::devices::{PAD_FAN_MAX, PAD_FAN_MIN};
use synapse_lite::fan::{Curve, FanMode, FixedPreset, Preset, TempSource};
use synapse_lite::sensors::Reading;

use super::{App, Page, done, mode_level, pad};
use crate::widgets::*;

/// The tray's fan loop smooths readings with this weight per reading...
const SMOOTHING: f32 = 0.25;
/// ...except from here up, where it follows at once...
const HOT_C: f32 = 80.0;
/// ...and slows down only after the temperature fell this far.
const HYSTERESIS_C: f32 = 3.0;

/// Temperature the tray's fan loop works from, rebuilt from the readings.
#[derive(Clone, Copy, Default)]
struct Follow {
    raw: Option<f32>,
    avg: Option<f32>,
    held: Option<f32>,
}

impl Follow {
    fn feed(&mut self, t: f32) -> f32 {
        if self.raw != Some(t) {
            self.raw = Some(t);
            let avg = match self.avg {
                Some(a) if t < HOT_C => a + SMOOTHING * (t - a),
                _ => t,
            };
            self.avg = Some(avg);
            self.held = Some(match self.held {
                Some(h) if avg < h && avg > h - HYSTERESIS_C => h,
                _ => avg,
            });
        }
        self.held.unwrap_or(t)
    }
}

/// Curve speed at a temperature, not rounded to the 50 rpm steps sent to the pad.
fn curve_rpm(curve: &[(f32, u16)], t: f32) -> f32 {
    let (Some(&(t0, r0)), Some(&(_, rl))) = (curve.first(), curve.last()) else { return PAD_FAN_MAX as f32 };
    if t <= t0 {
        return r0 as f32;
    }
    for w in curve.windows(2) {
        let ((ta, ra), (tb, rb)) = (w[0], w[1]);
        if t <= tb {
            let k = if tb > ta { (t - ta) / (tb - ta) } else { 1.0 };
            return ra as f32 + k * (rb as f32 - ra as f32);
        }
    }
    rl as f32
}

impl App {
    pub(super) fn pad_page(&mut self, ui: &mut Ui) {
        let rpm = self.pad_rpm(ui);
        self.pad_top(ui, rpm);
        if self.has_blade {
            let w = 600.0_f32.min(ui.available_width());
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - w) / 2.0);
                ui.vertical(|ui| {
                    ui.set_width(w);
                    card(ui, |ui| self.modes_card(ui));
                });
            });
        }
        card(ui, |ui| self.fan_card(ui));
    }

    /// Speed the tray gives the pad right now: the fixed preset, or the smart
    /// curve at the (smoothed) temperature, with the same GPU fallback.
    fn pad_rpm(&self, ui: &Ui) -> Option<f32> {
        let c = &self.cfg.pad;
        match c.mode()? {
            FanMode::Off => None,
            FanMode::Fixed => Some(c.fixed_rpm(c.fixed) as f32),
            FanMode::Smart => {
                let (src, t) = match (c.source, self.cpu.temp) {
                    (TempSource::Cpu, Some(t)) => (TempSource::Cpu, t),
                    _ => (TempSource::Gpu, self.gpu.temp?),
                };
                let id = ui.make_persistent_id(("pad follow", src as u8));
                let t = ui.data_mut(|d| d.get_temp_mut_or_default::<Follow>(id).feed(t));
                let edited = self.pad_curve.clone().filter(|_| src == c.source);
                let curve = edited.unwrap_or_else(|| c.curve(c.preset, src));
                Some(curve_rpm(&curve, t))
            }
        }
    }

    /// CPU and GPU tables, then the pad with its three buttons, on a dotted ground.
    fn pad_top(&self, ui: &mut Ui, rpm: Option<f32>) {
        let w = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(w, 341.0), Sense::hover());
        let p = ui.painter().clone();
        let clip = ui.clip_rect();
        let dot = Color32::from_gray(0x3A);
        let mut y = area.top() + 6.0;
        while y < area.bottom() {
            let mut x = clip.left() + 10.0;
            while x < clip.right() {
                p.circle_filled(pos2(x, y), 0.9, dot);
                x += 22.0;
            }
            y += 22.0;
        }
        let top = area.top() + 68.0;
        let size = vec2(280.0, 213.0);
        // Synapse starts this row near the window edge, not in the centred column.
        let left = area.left().min(clip.left() + 48.0);
        let cpu = Rect::from_min_size(pos2(left, top), size);
        let gpu = cpu.translate(vec2(size.x + 11.0, 0.0));
        self.chip_card(&p, cpu, "CPU", &self.cpu, &self.cpu_max, rpm);
        self.chip_card(&p, gpu, "GPU", &self.gpu, &self.gpu_max, rpm);
        ui.interact(cpu, ui.scope_id().with("cpu name"), Sense::hover()).on_hover_text(&self.names.0);
        ui.interact(gpu, ui.scope_id().with("gpu name"), Sense::hover()).on_hover_text(&self.names.1);
        if gpu.right() + 500.0 <= clip.right() {
            self.pad_picture(&p, pos2(gpu.right() + 20.0, top));
        }
    }

    /// One of the small CPU / GPU tables. The fan row is the pad's own speed.
    fn chip_card(&self, p: &egui::Painter, r: Rect, name: &str, now: &Reading, max: &Reading, rpm: Option<f32>) {
        p.rect_filled(r, 6, CARD);
        let icon = pos2(r.left() + 26.0, r.top() + 25.0);
        if name == "CPU" {
            paint_cpu(p, icon);
        } else {
            paint_gpu(p, icon);
        }
        let x0 = if name == "CPU" { r.left() + 43.0 } else { r.left() + 57.0 };
        p.text(pos2(x0, icon.y), Align2::LEFT_CENTER, name, FontId::proportional(15.0), TEXT);
        let f = FontId::proportional(12.5);
        let (cur_x, max_x, left) = (r.right() - 80.0, r.right() - 16.0, r.left() + 16.0);
        let row = |y: f32, a: &str, b: &str, c: &str| {
            p.text(pos2(left, y), Align2::LEFT_CENTER, a, f.clone(), TEXT);
            p.text(pos2(cur_x, y), Align2::RIGHT_CENTER, b, f.clone(), TEXT);
            p.text(pos2(max_x, y), Align2::RIGHT_CENTER, c, f.clone(), TEXT);
        };
        let v = |x: Option<f32>, u: &str, d: usize| x.map_or("—".into(), |x| format!("{x:.d$} {u}"));
        row(r.top() + 58.0, "", "Текущее", "Макс.");
        // Synapse: CPU temperatures from 90 °C on are red (#FF0000); GPU never.
        let hot = |t: Option<f32>| if name == "CPU" && t.is_some_and(|t| t >= 90.0) { Color32::from_rgb(255, 0, 0) } else { TEXT };
        let y = r.top() + 79.0;
        p.text(pos2(left, y), Align2::LEFT_CENTER, "Температура", f.clone(), TEXT);
        p.text(pos2(cur_x, y), Align2::RIGHT_CENTER, self.temp(now.temp), f.clone(), hot(now.temp));
        p.text(pos2(max_x, y), Align2::RIGHT_CENTER, self.temp(max.temp), f.clone(), hot(max.temp));
        row(r.top() + 100.0, "Загрузка", &v(now.load, "%", 1), &v(max.load, "%", 1));
        row(r.top() + 121.0, "Частота", &v(now.mhz, "MHz", 0), &v(max.mhz, "MHz", 0));
        row(r.top() + 142.0, "Энергопотребление", &v(now.watts, "W", 1), &v(max.watts, "W", 1));
        for (i, l) in ["Скорость", "вращения", "вентилятора"].iter().enumerate() {
            p.text(pos2(left, r.top() + 163.0 + i as f32 * 14.5), Align2::LEFT_CENTER, *l, f.clone(), TEXT);
        }
        let speed = rpm.map_or("—".into(), |s| format!("{s:.0} RPM"));
        p.text(pos2(cur_x, r.top() + 177.5), Align2::RIGHT_CENTER, speed, f, TEXT);
    }

    /// The pad and its three buttons, labelled like in Synapse (`at`: top
    /// left, level with the tables).
    fn pad_picture(&self, p: &egui::Painter, at: Pos2) {
        let t = &self.img.pad;
        let s = t.resolution_vec2();
        let img = Rect::from_min_size(at + vec2(0.0, 6.0), s * (192.0 / s.y));
        p.image(t.id(), img, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        // (text, where the line leaves the pad, label height) from the top.
        let labels = [
            ("Прокрутка подсветки Chroma", 138.0, 135.0, TEXT),
            ("Переключение режима скорости вращения вентиляторов", 150.0, 185.0, TEXT),
            ("Включение/Выключение Питания", 169.0, 234.0, Color32::from_gray(0x4A)),
        ];
        let st = Stroke::new(1.0, Color32::from_gray(0x60));
        let edge = img.right() - 8.0;
        for (text, from_y, y, color) in labels {
            let (from, y) = (pos2(edge, at.y + from_y), at.y + y);
            let dot = pos2(edge + 57.0, y);
            p.line(vec![from, pos2(edge + 30.0, y), dot], st);
            p.circle_filled(dot, 2.5, Color32::from_gray(0x80));
            let mut job = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(14.0), color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(200.0);
            let g = p.layout_job(job);
            p.galley(dot + vec2(19.0, -g.size().y / 2.0), g, color);
        }
    }

    /// «РЕЖИМЫ ПРОИЗВОДИТЕЛЬНОСТИ СИСТЕМЫ»: the laptop's mode, shown here.
    fn modes_card(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            title(ui, "РЕЖИМЫ ПРОИЗВОДИТЕЛЬНОСТИ СИСТЕМЫ");
            ui.add_space(52.0);
            shortcut_ltr(ui, "P");
        });
        ui.add_space(2.0);
        let (r, resp) = ui.allocate_exact_size(vec2(200.0, 87.0), Sense::click());
        let p = ui.painter();
        p.rect(r, 0, Color32::from_gray(0x29), Stroke::new(1.0, GREEN), StrokeKind::Inside);
        paint_gauge(p, pos2(r.center().x, r.top() + 30.0), mode_level(self.mode));
        p.text(pos2(r.center().x, r.top() + 63.0), Align2::CENTER_CENTER, self.mode.label(), FontId::proportional(14.0), TEXT);
        let go = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
        ui.add_space(4.0);
        if link(ui, "Перейти к режимам производительности системы") || go {
            self.open(Page::Blade, 1);
        }
    }

    fn fan_card(&mut self, ui: &mut Ui) {
        let mut c = self.cfg.pad.clone();
        let mut on = c.fan_mode.is_some_and(|m| m != FanMode::Off);
        let mut mode = match c.fan_mode {
            Some(FanMode::Fixed) => FanMode::Fixed,
            _ => FanMode::Smart,
        };
        let mut changed = false;
        ui.horizontal(|ui| {
            changed |= title_toggle(ui, "УПРАВЛЕНИЕ ВЕНТИЛЯТОРАМИ", &mut on);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                segmented(ui, &mut self.fahrenheit, &[(false, "°C"), (true, "°F")]);
            });
        });
        if on {
            ui.add_space(3.0);
            changed |= segmented_dark(ui, &mut mode, &[(FanMode::Fixed, "ФИКС. СКОРОСТЬ"), (FanMode::Smart, "Умная Кривая Вентилятора")]);
        }
        let new_mode = if on { mode } else { FanMode::Off };
        if changed {
            c.fan_mode = Some(new_mode);
            self.save(|cfg| cfg.pad.fan_mode = Some(new_mode));
            match new_mode {
                FanMode::Off => self.note(Ok("Скоростью вентилятора управляет подставка".into())),
                FanMode::Smart => self.note(Ok("Умная кривая вентилятора включена".into())),
                FanMode::Fixed => self.send_fixed(&c),
            }
        }
        if !on {
            dim(ui, "Подставка работает на скорости, выбранной её кнопкой.");
            return;
        }
        ui.add_space(6.0);
        if mode == FanMode::Fixed {
            self.fixed_view(ui);
        } else {
            self.smart_view(ui);
        }
    }

    fn send_fixed(&mut self, c: &synapse_lite::config::PadCfg) {
        let rpm = c.fixed_rpm(c.fixed);
        self.run(move |d| done(pad(d)?.set_fan(Some(rpm)), format!("Подставка: {rpm} об/мин")), |_| {});
    }

    fn fixed_view(&mut self, ui: &mut Ui) {
        let mut c = self.cfg.pad.clone();
        ui.label("ПРЕДУСТАНОВКА");
        ui.add_space(-4.0);
        let mut send = false;
        ui.horizontal(|ui| {
            send |= segmented(ui, &mut c.fixed, &FixedPreset::ALL);
            ui.add_space(4.0);
            if reset_button(ui, "Сбросить скорость предустановки") {
                c.set_fixed_rpm(c.fixed, None);
                send = true;
            }
            ui.add_space(16.0);
            shortcut_ltr(ui, "F");
        });
        ui.add_space(12.0);
        let (lo, hi, _) = c.fixed.band();
        let mut rpm = c.fixed_rpm(c.fixed);
        let top = ui.cursor().top();
        if slider_ex(ui, &mut rpm, PAD_FAN_MIN, PAD_FAN_MAX, 50, " RPM", Some(("НИЗКАЯ", "ВЫСОКАЯ"))) {
            c.set_fixed_rpm(c.fixed, Some(rpm.clamp(lo, hi)));
            send = true;
        } else if rpm != c.fixed_rpm(c.fixed) {
            // Dragging: stay inside the preset's band.
            c.set_fixed_rpm(c.fixed, Some(rpm.clamp(lo, hi)));
        }
        let mid = pos2(ui.min_rect().center().x, top + 64.0);
        ui.painter().text(mid, Align2::CENTER_BOTTOM, "Средняя", FontId::proportional(14.0), TEXT);
        dim(ui, &format!("Диапазон предустановки: {lo}–{hi} об/мин"));
        let fixed = (c.fixed, c.fixed_low, c.fixed_medium, c.fixed_high);
        self.cfg.pad.fixed = fixed.0;
        (self.cfg.pad.fixed_low, self.cfg.pad.fixed_medium, self.cfg.pad.fixed_high) = (fixed.1, fixed.2, fixed.3);
        if send {
            self.save(|cfg| {
                cfg.pad.fixed = fixed.0;
                (cfg.pad.fixed_low, cfg.pad.fixed_medium, cfg.pad.fixed_high) = (fixed.1, fixed.2, fixed.3);
            });
            self.send_fixed(&c);
        }
    }

    fn smart_view(&mut self, ui: &mut Ui) {
        ui.label("РЕЖИМ");
        ui.add_space(-4.0);
        let mut preset = self.cfg.pad.preset;
        let mut src = self.cfg.pad.source;
        ui.horizontal(|ui| {
            if segmented(ui, &mut preset, &Preset::ALL) {
                self.save(|c| c.pad.preset = preset);
                self.pad_curve = None;
            }
            ui.add_space(4.0);
            if reset_button(ui, "Вернуть кривую по умолчанию") {
                self.save(|c| c.pad.set_curve(preset, src, None));
                self.pad_curve = None;
            }
            ui.add_space(16.0);
            shortcut_ltr(ui, "F");
        });
        ui.add_space(28.0);
        let mut curve: Curve = self.pad_curve.clone().unwrap_or_else(|| self.cfg.pad.curve(preset, src));
        // Same fallback as the tray's fan loop.
        let no_cpu = src == TempSource::Cpu && self.cpu.temp.is_none();
        let now = if src == TempSource::Gpu { self.gpu.temp } else { self.cpu.temp };
        if fan_chart(ui, &mut curve, src.range(), now, &mut self.percent, self.fahrenheit) {
            let saved = curve.clone();
            self.save(|cfg| cfg.pad.set_curve(preset, src, Some(saved)));
            self.note(Ok("Кривая сохранена".into()));
        }
        self.pad_curve = Some(curve);
        // «Температура [CPU | GPU]», centred under the chart.
        let width = |s: &str, size: f32| ui.painter().layout_no_wrap(s.into(), FontId::proportional(size), TEXT).size().x;
        let total = width("Температура", 13.0) + 10.0 + width("CPU", 14.0) + width("GPU", 14.0) + 52.0;
        let row = vec2(ui.available_width(), 36.0);
        ui.allocate_ui_with_layout(row, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.add_space(((ui.available_width() - total) / 2.0 + 30.0).max(0.0));
            ui.label(egui::RichText::new("Температура").size(13.0));
            if segmented(ui, &mut src, &[(TempSource::Cpu, "CPU"), (TempSource::Gpu, "GPU")]) {
                self.save(|c| c.pad.source = src);
                self.pad_curve = None;
            }
        });
        if no_cpu {
            let warn = "Датчик температуры CPU не подключён. Пока его нет, кривая работает по температуре GPU.";
            ui.label(egui::RichText::new(warn).color(Color32::from_rgb(0xFF, 0xB0, 0x40)));
            if crate::sensor_setup::driver_installed() {
                if ui.button("Подключить датчик CPU").clicked() {
                    self.note(crate::sensor_setup::install_service());
                }
            } else {
                dim(ui, "Нужен драйвер PawnIO. Команда для установки: winget install namazso.PawnIO");
            }
        }
    }
}

/// Synapse's gauge: dial with ticks and a needle (`level` 0..1).
fn paint_gauge(p: &egui::Painter, c: Pos2, level: f32) {
    let w = Color32::WHITE;
    p.circle_stroke(c, 19.0, Stroke::new(1.8, w));
    let at = |a: f32, d: f32| c + d * vec2(a.sin(), -a.cos());
    for i in 0..9 {
        let a = -2.2 + i as f32 * 0.55;
        p.line_segment([at(a, 12.5), at(a, 15.5)], Stroke::new(1.4, w));
    }
    let a = -2.2 + level * 4.4;
    p.line_segment([at(a, 11.0), c], Stroke::new(2.4, w));
    p.circle_filled(c, 2.0, w);
}

/// Chip with pins.
fn paint_cpu(p: &egui::Painter, m: Pos2) {
    let st = Stroke::new(1.4, TEXT);
    p.rect_stroke(Rect::from_center_size(m, vec2(13.0, 13.0)), 1, st, StrokeKind::Middle);
    p.rect_stroke(Rect::from_center_size(m, vec2(5.5, 5.5)), 0, st, StrokeKind::Middle);
    for k in [-3.5, 0.0, 3.5] {
        for (a, b) in [
            (vec2(k, -6.5), vec2(k, -9.5)),
            (vec2(k, 6.5), vec2(k, 9.5)),
            (vec2(-6.5, k), vec2(-9.5, k)),
            (vec2(6.5, k), vec2(9.5, k)),
        ] {
            p.line_segment([m + a, m + b], st);
        }
    }
}

/// Graphics card with two fans.
fn paint_gpu(p: &egui::Painter, m: Pos2) {
    let st = Stroke::new(1.3, TEXT);
    let body = Rect::from_center_size(m + vec2(7.0, 0.0), vec2(28.0, 14.0));
    p.rect_stroke(body, 2, st, StrokeKind::Middle);
    p.line(vec![body.left_top() + vec2(-6.0, -2.0), body.left_top(), body.left_bottom() + vec2(0.0, 3.0)], st);
    for dx in [-6.5, 6.5] {
        let c = body.center() + vec2(dx, 0.0);
        p.circle_stroke(c, 4.8, st);
        for k in 0..4 {
            let a = k as f32 * std::f32::consts::FRAC_PI_2 + 0.4;
            p.line_segment([c, c + 3.6 * vec2(a.cos(), a.sin())], Stroke::new(1.0, TEXT));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_speed_is_not_rounded() {
        let c = vec![(40.0, 1000), (90.0, 2200)];
        assert_eq!(curve_rpm(&c, 30.0), 1000.0);
        assert!((curve_rpm(&c, 41.0) - 1024.0).abs() < 0.01);
        assert_eq!(curve_rpm(&c, 95.0), 2200.0);
    }

    #[test]
    fn follows_like_the_tray() {
        let mut f = Follow::default();
        assert_eq!(f.feed(60.0), 60.0);
        assert_eq!(f.feed(68.0), 62.0); // averaged
        assert_eq!(f.feed(90.0), 90.0); // hot: at once
        assert_eq!(f.feed(89.0), 90.0); // held until 3 °C lower
    }
}
