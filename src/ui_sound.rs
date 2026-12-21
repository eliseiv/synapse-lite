//! Laptop ЗВУК tab (without «ПРОФИЛИ ИГР»). Volume is the Windows endpoint
//! volume. The THX settings belong to the THX service (VSSrv); while Windows
//! has it disabled they can only be shown, as in Synapse they silently fail.
use eframe::egui::{Align2, Color32, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use synapse_lite::audio::{self, OutputKind, ServiceState, ThxState};

use super::App;
use super::setup::blade::{
    BODY, GAP, ORANGE, SliderLook, TXT, centered, columns, ext_icon, font, gap, pill, scard, slink, sslider, text,
    title_row, win_logo,
};
use crate::widgets::{CARD, GREEN};

/// Sound state read when the tab opens (all quick Windows calls).
#[derive(Clone)]
pub struct Sound {
    pub output: OutputKind,
    pub volume: u16,
    pub muted: bool,
    pub thx_default: bool,
    pub service: ServiceState,
    pub thx: Option<ThxState>,
    pub eq: Option<Eq>,
}

/// The THX equaliser as the THX service last saved it.
#[derive(Clone)]
pub struct Eq {
    /// 0 ИГРА, 1 КИНО, 2 МУЗЫКА, 3 ГОЛОС, 4 ПОЛЬЗОВАТЕЛЬСКИЙ.
    pub preset: Option<usize>,
    /// dB at 250 Hz, 500 Hz, 1, 2, 4, 8, 16 kHz.
    pub bands: [f32; 7],
}

impl Sound {
    pub fn read() -> Sound {
        Sound {
            output: audio::output_kind(),
            volume: audio::volume().unwrap_or(50) as u16,
            muted: audio::muted().unwrap_or(false),
            thx_default: audio::thx_enabled(),
            service: audio::thx_service(),
            thx: audio::thx_state(),
            eq: read_eq(),
        }
    }
}

const PRESETS: [(&str, &str); 5] = [
    ("Game", "ИГРА"),
    ("Movie", "КИНО"),
    ("Music", "МУЗЫКА"),
    ("Voice", "ГОЛОС"),
    ("Custom", "ПОЛЬЗОВАТЕЛЬСКИЙ"),
];

/// HKCU\SOFTWARE\THX\SpatialAudio\UserState: «CurrentPreset--VSOut» names the
/// value whose JSON holds the 31-band (1/3 octave) curve; Synapse shows the
/// bands from 250 Hz up, every third one.
fn read_eq() -> Option<Eq> {
    let key = r"SOFTWARE\THX\SpatialAudio\UserState";
    let current = reg_string(key, "CurrentPreset--VSOut")?;
    let json = reg_string(key, &current).or_else(|| reg_string(key, "EndpointScope--VSOut"))?;
    let at = json.find("\"eq_curve\"")?;
    let rest = &json[at..];
    let list = &rest[rest.find('[')? + 1..rest.find(']')?];
    let v: Vec<f32> = list.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() < 31 {
        return None;
    }
    let mut bands = [0.0; 7];
    for (i, b) in bands.iter_mut().enumerate() {
        *b = v[10 + i * 3];
    }
    let preset = PRESETS.iter().position(|(n, _)| current.starts_with(n));
    Some(Eq { preset, bands })
}

fn reg_string(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let k: Vec<u16> = key.encode_utf16().chain(Some(0)).collect();
    let n: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let mut size = 0u32;
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) != 0 {
            return None;
        }
        let mut buf = vec![0u16; size as usize / 2 + 1];
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
        buf.truncate(buf.iter().position(|&c| c == 0).unwrap_or(buf.len()));
        Some(String::from_utf16_lossy(&buf))
    }
}

const THX_TIP: &str = "Чтобы включить эффекты для своего устройства вывода, THX Spatial Audio необходимо выбрать в качестве устройства воспроизведения по умолчанию в настройках системы.";

impl App {
    pub(super) fn blade_sound(&mut self, ui: &mut Ui) {
        let s = self.sound.get_or_insert_with(Sound::read).clone();
        let thx_on = s.service == ServiceState::Running;
        ui.spacing_mut().item_spacing.y = 0.0;
        gap(ui, 29.0);
        // Output icon and the THX switch.
        let headphones = s.output == OutputKind::Headphones;
        let stereo = if headphones { "СТЕРЕО" } else { "THX СТЕРЕО" };
        centered(ui, 44.0 + 410.0, 40.0, "thx_row", |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, _) = ui.allocate_exact_size(vec2(44.0, 40.0), Sense::hover());
            output_icon(ui.painter(), pos2(r.left() + 12.0, r.center().y), headphones);
            let mut spatial = s.thx.as_ref().is_some_and(|t| t.spatial);
            ui.add_enabled_ui(thx_on, |ui| {
                super::setup::blade::synapse_fade(ui);
                pill(ui, &mut spatial, &[(false, stereo), (true, "THX SPATIAL AUDIO")], 40.0, BODY, Some(200.0));
            });
        });
        if !s.thx_default || !thx_on {
            gap(ui, 14.0);
            let note = if !thx_on { thx_note(s.service) } else { THX_TIP.into() };
            text(ui, &note, BODY, ORANGE);
            if !s.thx_default {
                if let Some(id) = audio::thx_device() {
                    gap(ui, 6.0);
                    if slink(ui, "Сделать устройством по умолчанию", BODY) {
                        let r = if audio::set_default_playback(&id) { Ok("Устройство по умолчанию изменено".into()) } else { Err("Windows не переключил устройство".into()) };
                        self.note(r);
                        self.sound = None;
                    }
                }
            }
        }
        gap(ui, 25.0);
        ui.spacing_mut().item_spacing.y = GAP;
        let eq_tip = "Выберите предустановку эквалайзера или настройте собственную.";
        // Shown, never edited here: the curve is the THX service's.
        scard(ui, eq_tip, |ui| eq_card(ui, s.eq.as_ref()));
        columns(ui, self, |_, ui| {
            scard(ui, "Открыть окно свойств звука в Windows.", |ui| {
                title_row(ui, "СВОЙСТВА ЗВУКА", None, None);
                gap(ui, 26.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let (r, _) = ui.allocate_exact_size(vec2(77.0, 52.0), Sense::hover());
                    win_logo(ui.painter(), Rect::from_min_size(r.min, vec2(52.0, 52.0)));
                    if slink(ui, "Открыть свойства звука в windows", BODY) {
                        crate::sensor_setup::shell_open(audio::SOUND_PROPERTIES_CPL);
                    }
                });
                gap(ui, 0.0);
            });
        }, |a, ui| {
            let tip = "Регулировка выходной громкости устройства. С помощью микшера громкости можно настраивать громкость каждого приложения индивидуально.";
            scard(ui, tip, |ui| a.volume_card(ui, &s));
            let tip = "За счет однополосного компрессора динамического диапазона с компенсирующим усилением нормализация звука увеличивает громкость тихих звуков, а громкие остаются неизменными.";
            scard(ui, tip, |ui| thx_card(ui, "НОРМАЛИЗАЦИЯ ЗВУКА",
                "Усиливает тихие звуки, например шаги или приглушенную беседу.",
                s.thx.as_ref().map(|t| (t.normalization, t.normalization_level)), thx_on));
            scard(ui, "Улучшает поступающие диалоги из приложений связи.", |ui| thx_card(ui, "ЧЕТКАЯ ПЕРЕДАЧА ГОЛОСА",
                "Улучшает качество звука, обеспечивая четкую и понятную речь.\nПримечание. Уровень низких частот будет снижен.",
                s.thx.as_ref().map(|t| (t.voice_clarity, t.voice_clarity_level)), thx_on));
        });
    }

    fn volume_card(&mut self, ui: &mut Ui, s: &Sound) {
        let mut on = !s.muted;
        let mut v = s.volume;
        let mut ch = false;
        if title_row(ui, "ГРОМКОСТЬ", Some(&mut on), None) {
            audio::set_muted(!on);
            ch = true;
        }
        gap(ui, 23.0);
        let look = SliderLook { rest: Color32::from_rgb(0x21, 0x4D, 0x19), fill_from: 0, axis: (0, 100), bubble: true, marks: &[(0, "0"), (100, "100")] };
        if sslider(ui, &mut v, 0, 100, 1, &look) || v != s.volume {
            audio::set_volume(v as u8);
            ch = true;
        }
        gap(ui, 2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let clicked = slink(ui, "Микшер Громкости", BODY);
            let (r, _) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::hover());
            ext_icon(ui.painter(), Rect::from_center_size(r.center() + vec2(0.0, 1.0), vec2(18.0, 18.0)), TXT);
            if clicked {
                crate::sensor_setup::shell_open(audio::VOLUME_MIXER_URI);
            }
        });
        gap(ui, 4.0);
        if ch {
            if let Some(x) = &mut self.sound {
                (x.volume, x.muted) = (v, !on);
            }
        }
    }
}

fn thx_card(ui: &mut Ui, name: &str, desc: &str, state: Option<(bool, f32)>, enabled: bool) {
    let (mut on, level) = state.unwrap_or((false, 55.0));
    let mut v = level.clamp(0.0, 100.0) as u16;
    ui.add_enabled_ui(enabled, |ui| {
        title_row(ui, name, Some(&mut on), None);
        gap(ui, 26.0);
        text(ui, desc, BODY, TXT);
        gap(ui, 10.0);
        let look = SliderLook { rest: Color32::from_rgb(0x21, 0x4D, 0x19), fill_from: 0, axis: (0, 100), bubble: true, marks: &[(0, "НИЗКАЯ"), (100, "ВЫСОКАЯ")] };
        sslider(ui, &mut v, 0, 100, 1, &look);
    });
}

fn thx_note(s: ServiceState) -> String {
    let why = match s {
        ServiceState::Disabled => "служба THX (VSSrv) отключена в Windows",
        ServiceState::Stopped => "служба THX (VSSrv) остановлена",
        ServiceState::Missing => "служба THX (VSSrv) не установлена",
        ServiceState::Running => return String::new(),
    };
    format!("Настройки THX сейчас нельзя изменить: {why}. Показаны последние сохранённые значения.")
}

/// Laptop (speakers) or headphones outline.
fn output_icon(p: &eframe::egui::Painter, c: eframe::egui::Pos2, headphones: bool) {
    let s = Stroke::new(1.6, TXT);
    if headphones {
        let pts: Vec<_> = (0..=16).map(|k| {
            let a = std::f32::consts::PI * (1.0 + k as f32 / 16.0);
            c + vec2(a.cos() * 10.0, a.sin() * 10.0 + 3.0)
        }).collect();
        p.line(pts, s);
        p.rect_filled(Rect::from_min_size(c + vec2(-12.0, 2.0), vec2(5.0, 9.0)), 1, TXT);
        p.rect_filled(Rect::from_min_size(c + vec2(7.0, 2.0), vec2(5.0, 9.0)), 1, TXT);
    } else {
        p.rect_stroke(Rect::from_center_size(c + vec2(0.0, -2.0), vec2(18.0, 12.0)), 1, s, StrokeKind::Middle);
        p.line_segment([c + vec2(-12.0, 6.0), c + vec2(12.0, 6.0)], s);
    }
}

/// АУДИОЭКВАЛАЙЗЕР: presets, the seven-band curve, band names.
fn eq_card(ui: &mut Ui, eq: Option<&Eq>) {
    title_row(ui, "АУДИОЭКВАЛАЙЗЕР", None, None);
    gap(ui, 34.0);
    let preset = eq.and_then(|e| e.preset);
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, 43.0), Sense::hover());
    let bw = ((w - 115.0 - 4.0 * 12.5) / 5.0).max(80.0);
    let p = ui.painter().clone();
    for (i, (_, name)) in PRESETS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(row.left() + i as f32 * (bw + 12.5), row.top()), vec2(bw, 43.0));
        let on = preset == Some(i);
        p.rect(r, 1, CARD, Stroke::new(1.0, if on { GREEN } else { Color32::from_gray(0x55) }), StrokeKind::Inside);
        let g = p.layout_no_wrap(name.to_string(), font(BODY), TXT);
        let total = 26.0 + 12.0 + g.size().x;
        let x0 = r.center().x - total / 2.0;
        preset_icon(&p, pos2(x0 + 13.0, r.center().y), i);
        p.galley(pos2(x0 + 38.0, r.center().y - g.size().y / 2.0), g, TXT);
    }
    // «СБРОС» (dim: nothing to reset while the curve is a preset).
    let rx = row.left() + 5.0 * bw + 4.0 * 12.5 + 34.0;
    let dim = Color32::from_gray(0x66);
    let c = pos2(rx + 8.0, row.center().y);
    let arc: Vec<_> = (0..=20).map(|k| {
        let a = -0.6 + k as f32 / 20.0 * 5.0;
        c + vec2(a.cos() * 7.0, a.sin() * 7.0)
    }).collect();
    p.line(arc, Stroke::new(1.5, dim));
    let t = p.text(pos2(rx + 22.0, c.y), Align2::LEFT_CENTER, "СБРОС", font(BODY), dim);
    p.line_segment([t.left_bottom() + vec2(0.0, -1.0), t.right_bottom() + vec2(0.0, -1.0)], Stroke::new(1.0, dim));

    gap(ui, 22.0);
    let (area, _) = ui.allocate_exact_size(vec2(w, 405.0), Sense::hover());
    let x0 = area.left() + 58.0;
    let step = (w - 58.0 - 128.0) / 6.0;
    let x_of = |u: f32| x0 + u * step;
    let (top, bottom) = (area.top() + 7.0, area.top() + 325.0);
    let y_of = |db: f32| egui::lerp(top..=bottom, (12.0 - db.clamp(-12.0, 12.0)) / 24.0);
    let grid = Color32::from_gray(0x2C);
    for i in 0..7 {
        let x = x_of(i as f32);
        p.line_segment([pos2(x, area.top()), pos2(x, bottom + 2.0)], Stroke::new(2.0, grid));
        p.circle_filled(pos2(x, y_of(0.0)), 3.0, Color32::from_rgb(0x1E, 0x55, 0x16));
    }
    for (db, s) in [(12.0, "+12dB"), (6.0, "+6dB"), (0.0, "0dB"), (-6.0, "-6dB"), (-12.0, "-12dB")] {
        p.text(pos2(area.right() - 60.0, y_of(db)), Align2::LEFT_CENTER, s, font(15.0), TXT);
    }
    let m = pos2(area.right() - 7.0, y_of(0.0));
    p.circle_filled(m, 11.5, Color32::from_gray(0x5A));
    p.add(Shape::convex_polygon(vec![m + vec2(-4.5, 0.0), m + vec2(3.0, -5.0), m + vec2(3.0, 5.0)], CARD, Stroke::NONE));
    let bands = eq.map_or([0.0; 7], |e| e.bands);
    let pts: Vec<_> = bands.iter().enumerate().map(|(i, db)| pos2(x_of(i as f32), y_of(*db))).collect();
    p.line(pts.clone(), Stroke::new(2.0, GREEN));
    for q in pts {
        p.circle_filled(q, 9.0, GREEN);
    }
    for (i, f) in ["250Hz", "500Hz", "1kHz", "2kHz", "4kHz", "8kHz", "16kHz"].iter().enumerate() {
        p.text(pos2(x_of(i as f32), area.top() + 350.0), Align2::CENTER_CENTER, *f, font(15.0), TXT);
    }
    let edges = [-0.24, 0.5, 1.91, 2.91, 4.26, 5.17, 6.35];
    let names = ["СУББАС", "БАС", "СРЕДНЕНИЗКИЕ", "СРЕДНИЕ", "СРЕДНЕВЫСОКИЕ", "ВЫСОКИЕ"];
    for (i, n) in names.iter().enumerate() {
        let r = Rect::from_min_max(pos2(x_of(edges[i]) + 1.0, area.top() + 375.0), pos2(x_of(edges[i + 1]) - 1.0, area.top() + 404.0));
        p.rect_filled(r, 0, Color32::from_gray(0x2A));
        p.text(r.center(), Align2::CENTER_CENTER, *n, font(15.0), TXT);
    }
    gap(ui, 34.0);
}

/// Small preset glyphs: gamepad, film, note, people, sliders.
fn preset_icon(p: &eframe::egui::Painter, c: eframe::egui::Pos2, i: usize) {
    let s = Stroke::new(1.8, TXT);
    match i {
        0 => {
            p.rect_filled(Rect::from_center_size(c, vec2(24.0, 14.0)), 6, TXT);
            p.line_segment([c + vec2(-8.0, 0.0), c + vec2(-3.0, 0.0)], Stroke::new(1.6, CARD));
            p.line_segment([c + vec2(-5.5, -2.5), c + vec2(-5.5, 2.5)], Stroke::new(1.6, CARD));
            p.circle_filled(c + vec2(5.0, -1.5), 1.6, CARD);
            p.circle_filled(c + vec2(8.0, 1.5), 1.6, CARD);
        }
        1 => {
            let r = Rect::from_center_size(c, vec2(20.0, 24.0));
            p.rect_stroke(r, 1, s, StrokeKind::Middle);
            p.line_segment([pos2(r.left() + 5.0, r.top()), pos2(r.left() + 5.0, r.bottom())], s);
            p.line_segment([pos2(r.right() - 5.0, r.top()), pos2(r.right() - 5.0, r.bottom())], s);
            for k in 0..4 {
                let y = r.top() + 4.0 + k as f32 * 5.3;
                p.line_segment([pos2(r.left(), y), pos2(r.left() + 5.0, y)], s);
                p.line_segment([pos2(r.right() - 5.0, y), pos2(r.right(), y)], s);
            }
        }
        2 => {
            p.circle_filled(c + vec2(-6.0, 7.0), 4.0, TXT);
            p.circle_filled(c + vec2(7.0, 5.0), 4.0, TXT);
            p.line_segment([c + vec2(-2.5, 7.0), c + vec2(-2.5, -11.0)], s);
            p.line_segment([c + vec2(10.5, 5.0), c + vec2(10.5, -13.0)], s);
            p.line_segment([c + vec2(-2.5, -11.0), c + vec2(10.5, -13.0)], Stroke::new(3.0, TXT));
        }
        3 => {
            p.circle_filled(c + vec2(-4.0, -5.0), 4.5, TXT);
            p.circle_filled(c + vec2(7.0, -4.0), 3.5, TXT);
            p.rect_filled(Rect::from_min_max(c + vec2(-12.0, 2.0), c + vec2(4.0, 10.0)), 4, TXT);
            p.rect_filled(Rect::from_min_max(c + vec2(5.0, 2.0), c + vec2(13.0, 9.0)), 3, TXT);
        }
        _ => {
            for (k, h) in [-6.0f32, 4.0, -2.0].iter().enumerate() {
                let x = c.x - 8.0 + k as f32 * 8.0;
                p.line_segment([pos2(x, c.y - 12.0), pos2(x, c.y + 12.0)], s);
                p.rect_filled(Rect::from_center_size(pos2(x, c.y + h), vec2(6.0, 4.0)), 1, TXT);
            }
        }
    }
}

use eframe::egui;
