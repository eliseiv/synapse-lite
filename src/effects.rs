//! Lighting effects the PC computes frame by frame (the devices have no
//! firmware version of them). Renderers are pure functions of time, LED
//! positions and inputs, so they work for the keyboard (2-D lamp positions)
//! and for strips (x = index/(n-1), y = 0.5) alike.
use std::time::{Duration, Instant};

use crate::devices::Rgb;
use serde::{Deserialize, Serialize};

/// Screen area sampled by the Ambient effect («Область экрана»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AmbientArea {
    #[default]
    Full,
    Left,
    Top,
    Right,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum HostEffect {
    /// «Пламя»: flickering warm palette rising from the bottom.
    Fire,
    /// «Рябь»: a ring expanding from each key press.
    Ripple { color: Rgb },
    /// «Отклик»: the pressed key lights up and fades; duration 1..=3 =
    /// short / medium / long.
    Reactive { color: Rgb, duration: u8 },
    /// «Прилив»: waves moving outward (or inward) from the centre.
    /// `c2: None` = «нет цвета» (dark between waves); `random` gives every
    /// wave its own colour.
    Tidal { c1: Rgb, c2: Option<Rgb>, random: bool, outward: bool },
    /// «Вращение»: a colour wheel turning around the centre.
    Wheel { clockwise: bool },
    /// «Индикация уровня громкости»; boost 0.25..=4 («Усиление цветов»).
    AudioMeter { boost: f32 },
    /// «Окружающая обстановка».
    Ambient { area: AmbientArea },
    /// Battery charge as a bar, red to green.
    BatteryLevel,
    /// Synapse's one-colour breathing, 7 s per breath.
    Breathing { color: Rgb },
    /// One steady colour.
    Solid { color: Rgb },
}

/// Mouse on the dock: what Synapse shows on both for the battery level
/// (chargingEffect in its DeviceManifest_164_0.json).
pub fn charging(pct: u8) -> HostEffect {
    match pct {
        0..=24 => HostEffect::Breathing { color: Rgb(255, 0, 0) },
        25..=49 => HostEffect::Breathing { color: Rgb(255, 0x45, 0) },
        50..=74 => HostEffect::Breathing { color: Rgb(255, 255, 0) },
        75..=99 => HostEffect::Breathing { color: Rgb(0, 255, 0) },
        _ => HostEffect::Solid { color: Rgb(0, 255, 0) },
    }
}

const BREATH_S: f32 = 7.0;

/// Synapse's colour stops: dark to 25 %, up to 50 %, full to 75 %, down to 100 %.
fn breath(t: f32) -> f32 {
    let p = (t / BREATH_S).fract();
    match p {
        p if p < 0.25 => 0.0,
        p if p < 0.5 => (p - 0.25) * 4.0,
        p if p < 0.75 => 1.0,
        p => (1.0 - p) * 4.0,
    }
}

/// A key press, at the key's position in the same 0..1 space as the LEDs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyPress {
    pub x: f32,
    pub y: f32,
    pub at: Instant,
}

/// Small picture of the screen, row-major, top row first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgb>,
}

/// What the effects react to. Keep only recent presses (a few seconds).
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub presses: Vec<KeyPress>,
    /// Audio peak 0..1.
    pub audio_peak: f32,
    pub battery_pct: u8,
    pub ambient: Option<Grid>,
}

/// Physical width/height ratio of the Blade keyboard's lamp area, so that
/// rings and the wheel are round, not stretched: lamp centres span
/// 266 x 93 mm (LampAttributes, 2026-12-17).
pub const KEYBOARD_ASPECT: f32 = 2.86;

pub struct Renderer {
    pub effect: HostEffect,
    /// Width/height of the LED layout; distances along y are divided by it.
    pub aspect: f32,
    start: Instant,
    /// Smoothed audio level and smoothed ambient colour, with their last update.
    level: f32,
    ambient: [f32; 3],
    last: Option<Instant>,
}

impl Renderer {
    pub fn new(effect: HostEffect, start: Instant) -> Self {
        Renderer { effect, aspect: KEYBOARD_ASPECT, start, level: 0.0, ambient: [0.0; 3], last: None }
    }

    /// Fills `out[i]` for `leds[i]` (x, y in 0..1, y down).
    pub fn frame(&mut self, now: Instant, leds: &[(f32, f32)], input: &Inputs, out: &mut [Rgb]) {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let dt = self.last.map_or(0.0, |l| now.saturating_duration_since(l).as_secs_f32());
        self.last = Some(now);
        let n = leds.len().min(out.len());
        let (leds, out) = (&leds[..n], &mut out[..n]);
        match self.effect {
            HostEffect::Fire => fire(t, leds, out),
            HostEffect::Ripple { color } => ripple(now, color, self.aspect, leds, &input.presses, out),
            HostEffect::Reactive { color, duration } => {
                reactive(now, color, duration, self.aspect, leds, &input.presses, out)
            }
            HostEffect::Tidal { c1, c2, random, outward } => {
                tidal(t, c1, c2, random, outward, self.aspect, leds, out)
            }
            HostEffect::Wheel { clockwise } => wheel(t, clockwise, self.aspect, leds, out),
            HostEffect::AudioMeter { boost } => {
                self.level = meter_level(self.level, input.audio_peak * boost, dt);
                audio_meter(self.level, leds, out)
            }
            HostEffect::Ambient { area } => {
                if let Some(g) = &input.ambient {
                    self.ambient = smooth(self.ambient, area_average(g, area), dt);
                }
                out.fill(boost_saturation(self.ambient));
            }
            HostEffect::BatteryLevel => battery_level(input.battery_pct, leds, out),
            HostEffect::Breathing { color: Rgb(r, g, b) } => {
                let k = breath(t);
                let c = |v: u8| (v as f32 * k).round() as u8;
                out.fill(Rgb(c(r), c(g), c(b)));
            }
            HostEffect::Solid { color } => out.fill(color),
        }
    }
}

// ------------------------------------------------------------------ helpers

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgbf(c: Rgb) -> [f32; 3] {
    [c.0 as f32 / 255.0, c.1 as f32 / 255.0, c.2 as f32 / 255.0]
}

fn from_f(c: [f32; 3]) -> Rgb {
    Rgb(to_u8(c[0]), to_u8(c[1]), to_u8(c[2]))
}

fn scale(c: Rgb, k: f32) -> Rgb {
    let [r, g, b] = rgbf(c);
    from_f([r * k, g * k, b * k])
}

fn mix(a: Rgb, b: Rgb, k: f32) -> Rgb {
    let (a, b) = (rgbf(a), rgbf(b));
    from_f([lerp(a[0], b[0], k), lerp(a[1], b[1], k), lerp(a[2], b[2], k)])
}

/// Fully saturated colour for hue 0..1 (wraps).
pub fn hue(h: f32) -> Rgb {
    let h = h.rem_euclid(1.0) * 6.0;
    let x = 1.0 - (h % 2.0 - 1.0).abs();
    let c = match h as u32 {
        0 => [1.0, x, 0.0],
        1 => [x, 1.0, 0.0],
        2 => [0.0, 1.0, x],
        3 => [0.0, x, 1.0],
        4 => [x, 0.0, 1.0],
        _ => [1.0, 0.0, x],
    };
    from_f(c)
}

/// Integer hash to 0..1, for repeatable noise without a random generator.
fn hash(n: i32) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA77);
    x ^= x >> 13;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Smooth 2-D value noise, 0..1.
fn noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let v = |i: i32, j: i32| hash(i.wrapping_mul(7919).wrapping_add(j.wrapping_mul(104_729)));
    let top = lerp(v(xi, yi), v(xi + 1, yi), sx);
    let bottom = lerp(v(xi, yi + 1), v(xi + 1, yi + 1), sx);
    lerp(top, bottom, sy)
}

/// Distance in layout units, with y stretched back to physical proportions.
fn dist(aspect: f32, (x, y): (f32, f32), (px, py): (f32, f32)) -> f32 {
    let dy = (y - py) / aspect;
    ((x - px).powi(2) + dy * dy).sqrt()
}

fn age(now: Instant, p: &KeyPress) -> f32 {
    now.saturating_duration_since(p.at).as_secs_f32()
}

// ------------------------------------------------------------------ effects

/// Black → red → orange → yellow.
fn fire_palette(heat: f32) -> Rgb {
    let h = heat.clamp(0.0, 1.0);
    from_f([(h * 2.2).min(1.0), ((h - 0.35) * 1.6).clamp(0.0, 0.85), ((h - 0.85) * 2.0).clamp(0.0, 0.3)])
}

/// Hot at the bottom (y = 1), flames drifting upward over time.
fn fire(t: f32, leds: &[(f32, f32)], out: &mut [Rgb]) {
    for (o, &(x, y)) in out.iter_mut().zip(leds) {
        let flame = noise(x * 7.0, y * 3.0 + t * 2.5) * 0.7 + noise(x * 17.0, t * 9.0) * 0.3;
        let base = 0.35 + 0.65 * y;
        *o = fire_palette(base * (0.45 + 0.75 * flame));
    }
}

/// Ring speed (layout widths per second), width and lifetime.
const RIPPLE_SPEED: f32 = 1.1;
const RIPPLE_WIDTH: f32 = 0.07;
const RIPPLE_LIFE: f32 = 1.2;

fn ripple(now: Instant, color: Rgb, aspect: f32, leds: &[(f32, f32)], presses: &[KeyPress], out: &mut [Rgb]) {
    for (o, &led) in out.iter_mut().zip(leds) {
        let k = presses
            .iter()
            .filter(|p| age(now, p) < RIPPLE_LIFE)
            .map(|p| {
                let a = age(now, p);
                let ring = 1.0 - (dist(aspect, led, (p.x, p.y)) - a * RIPPLE_SPEED).abs() / RIPPLE_WIDTH;
                ring.max(0.0) * (1.0 - a / RIPPLE_LIFE)
            })
            .fold(0.0, f32::max);
        *o = scale(color, k);
    }
}

/// Fade time for «Продолжительность» 1..=3.
pub fn reactive_duration(d: u8) -> Duration {
    Duration::from_millis([500, 1500, 3000][d.clamp(1, 3) as usize - 1])
}

/// Radius of one key in layout widths (the Blade keyboard is ~15 keys wide).
const KEY_RADIUS: f32 = 0.035;

fn reactive(
    now: Instant,
    color: Rgb,
    duration: u8,
    aspect: f32,
    leds: &[(f32, f32)],
    presses: &[KeyPress],
    out: &mut [Rgb],
) {
    let life = reactive_duration(duration).as_secs_f32();
    let mut level = vec![0.0f32; leds.len()];
    for p in presses.iter().filter(|p| age(now, p) < life) {
        let k = 1.0 - age(now, p) / life;
        let d: Vec<f32> = leds.iter().map(|&l| dist(aspect, l, (p.x, p.y))).collect();
        // The nearest LED always reacts, so strips light up too.
        let reach = d.iter().cloned().fold(f32::INFINITY, f32::min).max(KEY_RADIUS);
        for (l, &di) in level.iter_mut().zip(&d) {
            if di <= reach {
                *l = l.max(k);
            }
        }
    }
    for (o, &k) in out.iter_mut().zip(&level) {
        *o = scale(color, k);
    }
}

/// Waves per layout width and waves per second.
const TIDAL_DENSITY: f32 = 2.5;
const TIDAL_RATE: f32 = 0.6;

#[allow(clippy::too_many_arguments)]
fn tidal(
    t: f32,
    c1: Rgb,
    c2: Option<Rgb>,
    random: bool,
    outward: bool,
    aspect: f32,
    leds: &[(f32, f32)],
    out: &mut [Rgb],
) {
    let dir = if outward { 1.0 } else { -1.0 };
    for (o, &led) in out.iter_mut().zip(leds) {
        // Phase grows with distance; subtracting time moves crests outward.
        let phase = dist(aspect, led, (0.5, 0.5)) * TIDAL_DENSITY - dir * t * TIDAL_RATE;
        let crest = 0.5 + 0.5 * (phase * std::f32::consts::TAU).cos();
        let wave_color = if random { hue(hash(phase.round() as i32)) } else { c1 };
        *o = mix(c2.unwrap_or(Rgb(0, 0, 0)), wave_color, crest);
    }
}

/// Wheel turns per second.
const WHEEL_RATE: f32 = 0.5;

fn wheel(t: f32, clockwise: bool, aspect: f32, leds: &[(f32, f32)], out: &mut [Rgb]) {
    let dir = if clockwise { 1.0 } else { -1.0 };
    let strip = is_strip(leds);
    for (o, &(x, y)) in out.iter_mut().zip(leds) {
        // On a strip there is no centre to turn around: the wheel runs along it.
        let angle = if strip {
            x
        } else {
            ((y - 0.5) / aspect).atan2(x - 0.5) / std::f32::consts::TAU
        };
        // With y pointing down, angle grows clockwise; subtracting time
        // carries the colours towards larger angles.
        *o = hue(angle - dir * t * WHEEL_RATE);
    }
}

fn is_strip(leds: &[(f32, f32)]) -> bool {
    let (lo, hi) = leds.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &(_, y)| (lo.min(y), hi.max(y)));
    hi - lo < 0.01
}

/// Peak follower: instant rise, fall of 1.5 levels per second, like a VU bar.
fn meter_level(prev: f32, peak: f32, dt: f32) -> f32 {
    peak.clamp(0.0, 1.0).max(prev - 1.5 * dt)
}

/// Green → yellow → red along x.
fn meter_color(x: f32) -> Rgb {
    if x < 0.5 { mix(Rgb(0, 255, 0), Rgb(255, 255, 0), x * 2.0) } else { mix(Rgb(255, 255, 0), Rgb(255, 0, 0), x * 2.0 - 1.0) }
}

fn audio_meter(level: f32, leds: &[(f32, f32)], out: &mut [Rgb]) {
    for (o, &(x, _)) in out.iter_mut().zip(leds) {
        *o = if level > 0.0 && x <= level { meter_color(x) } else { Rgb(0, 0, 0) };
    }
}

/// Lights round(pct% of the LEDs), left to right; red at 0 %, green at 100 %.
fn battery_level(pct: u8, leds: &[(f32, f32)], out: &mut [Rgb]) {
    let pct = pct.min(100) as f32 / 100.0;
    let lit = (pct * leds.len() as f32).round() as usize;
    let mut order: Vec<usize> = (0..leds.len()).collect();
    order.sort_by(|&a, &b| leds[a].0.total_cmp(&leds[b].0).then(leds[a].1.total_cmp(&leds[b].1)));
    let color = hue(pct / 3.0);
    out.fill(Rgb(0, 0, 0));
    for &i in &order[..lit] {
        out[i] = color;
    }
}

/// Mean colour of the chosen part of the screen (a side = its outer third).
pub fn area_average(g: &Grid, area: AmbientArea) -> [f32; 3] {
    let (w, h) = (g.width, g.height);
    let (x0, x1, y0, y1) = match area {
        AmbientArea::Full => (0, w, 0, h),
        AmbientArea::Left => (0, w.div_ceil(3), 0, h),
        AmbientArea::Right => (w - w.div_ceil(3), w, 0, h),
        AmbientArea::Top => (0, w, 0, h.div_ceil(3)),
        AmbientArea::Bottom => (0, w, h - h.div_ceil(3), h),
    };
    let mut sum = [0.0f32; 3];
    let mut n = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let Some(&p) = g.pixels.get(y * w + x) else { continue };
            let c = rgbf(p);
            (0..3).for_each(|i| sum[i] += c[i]);
            n += 1.0;
        }
    }
    if n == 0.0 { sum } else { sum.map(|s| s / n) }
}

/// Eases towards the target (time constant 0.15 s) so scene cuts don't flash;
/// the first frame jumps straight there.
fn smooth(prev: [f32; 3], target: [f32; 3], dt: f32) -> [f32; 3] {
    let k = if dt == 0.0 { 1.0 } else { 1.0 - (-dt / 0.15).exp() };
    [lerp(prev[0], target[0], k), lerp(prev[1], target[1], k), lerp(prev[2], target[2], k)]
}

/// Screen averages come out greyish; push them away from grey a little.
fn boost_saturation(c: [f32; 3]) -> Rgb {
    let grey = (c[0] + c[1] + c[2]) / 3.0;
    from_f(c.map(|v| grey + (v - grey) * 1.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip(n: usize) -> Vec<(f32, f32)> {
        (0..n).map(|i| (i as f32 / (n - 1) as f32, 0.5)).collect()
    }

    fn grid(n: usize) -> Vec<(f32, f32)> {
        (0..n * n).map(|i| ((i % n) as f32 / (n - 1) as f32, (i / n) as f32 / (n - 1) as f32)).collect()
    }

    fn lum(c: Rgb) -> u32 {
        c.0 as u32 + c.1 as u32 + c.2 as u32
    }

    fn render(effect: HostEffect, leds: &[(f32, f32)], input: &Inputs, after: f32) -> Vec<Rgb> {
        let t0 = Instant::now();
        let mut r = Renderer::new(effect, t0);
        let mut out = vec![Rgb(0, 0, 0); leds.len()];
        r.frame(t0 + Duration::from_secs_f32(after), leds, input, &mut out);
        out
    }

    #[test]
    fn battery_lights_the_right_count() {
        let leds = strip(10);
        let input = Inputs { battery_pct: 50, ..Default::default() };
        let out = render(HostEffect::BatteryLevel, &leds, &input, 0.0);
        assert_eq!(out.iter().filter(|&&c| lum(c) > 0).count(), 5);
        assert!(lum(out[0]) > 0 && lum(out[9]) == 0, "fills from the left");
        let full = render(HostEffect::BatteryLevel, &leds, &Inputs { battery_pct: 100, ..Default::default() }, 0.0);
        assert!(full.iter().all(|&c| c == Rgb(0, 255, 0)));
        let low = render(HostEffect::BatteryLevel, &leds, &Inputs { battery_pct: 10, ..Default::default() }, 0.0);
        assert_eq!(low[0], Rgb(255, 51, 0));
    }

    #[test]
    fn charging_breathes_slowly_in_the_colour_of_the_level() {
        let leds = strip(3);
        let at = |pct, s| render(charging(pct), &leds, &Inputs::default(), s)[0];
        assert_eq!([at(10, 1.0), at(10, 4.5)], [Rgb(0, 0, 0), Rgb(255, 0, 0)]);
        assert_eq!([at(40, 4.5), at(60, 4.5), at(80, 4.5)], [Rgb(255, 69, 0), Rgb(255, 255, 0), Rgb(0, 255, 0)]);
        assert_eq!([at(100, 0.0), at(100, 3.0)], [Rgb(0, 255, 0); 2]); // full: steady
        // Smooth: no jump between frames 66 ms apart, over a whole breath.
        let k: Vec<f32> = (0..=106).map(|i| breath(i as f32 * 0.066)).collect();
        assert!(k.windows(2).all(|w| (w[1] - w[0]).abs() < 0.05));
    }

    #[test]
    fn ripple_centre_lights_first() {
        let leds = strip(21);
        let t0 = Instant::now();
        let input = Inputs { presses: vec![KeyPress { x: 0.5, y: 0.5, at: t0 }], ..Default::default() };
        let mut r = Renderer::new(HostEffect::Ripple { color: Rgb(0, 0, 255) }, t0);
        let mut out = vec![Rgb(0, 0, 0); 21];
        r.frame(t0, &leds, &input, &mut out);
        assert!(lum(out[10]) > 200 && lum(out[0]) == 0);
        r.frame(t0 + Duration::from_millis(400), &leds, &input, &mut out);
        assert!(lum(out[10]) == 0, "the centre is dark once the ring has passed");
        let lit: Vec<usize> = (0..21).filter(|&i| lum(out[i]) > 0).collect();
        assert!(lit.iter().all(|&i| (i as i32 - 10).abs() >= 7), "ring is near 0.44 from the centre: {lit:?}");
        r.frame(t0 + Duration::from_secs(2), &leds, &input, &mut out);
        assert!(out.iter().all(|&c| lum(c) == 0));
    }

    #[test]
    fn reactive_lights_the_key_and_fades() {
        let leds = strip(15);
        let t0 = Instant::now();
        let input = Inputs { presses: vec![KeyPress { x: 0.0, y: 0.5, at: t0 }], ..Default::default() };
        let effect = HostEffect::Reactive { color: Rgb(255, 0, 0), duration: 1 };
        let at = |s: f32| render_at(effect, &leds, &input, t0, s);
        let now = at(0.0);
        assert_eq!(now[0], Rgb(255, 0, 0));
        assert_eq!(now.iter().filter(|&&c| lum(c) > 0).count(), 1);
        assert!(lum(at(0.25)[0]) < 255 && lum(at(0.25)[0]) > 0);
        assert_eq!(lum(at(0.6)[0]), 0, "short = 0.5 s");
        let long = HostEffect::Reactive { color: Rgb(255, 0, 0), duration: 3 };
        assert!(lum(render_at(long, &leds, &input, t0, 2.0)[0]) > 0);
    }

    fn render_at(effect: HostEffect, leds: &[(f32, f32)], input: &Inputs, t0: Instant, s: f32) -> Vec<Rgb> {
        let mut r = Renderer::new(effect, t0);
        let mut out = vec![Rgb(0, 0, 0); leds.len()];
        r.frame(t0 + Duration::from_secs_f32(s), leds, input, &mut out);
        out
    }

    /// Distance from the centre of the first c1 crest found walking outward.
    fn crest_position(out: &[Rgb], from: usize) -> usize {
        let mut best = from;
        for i in from..out.len() {
            if out[i].1 > out[best].1 {
                best = i;
            }
            if out[i].1 < out[best].1 && out[best].1 > 200 {
                break;
            }
        }
        best
    }

    #[test]
    fn tidal_direction() {
        let leds = strip(201);
        let check = |outward: bool| {
            let effect = HostEffect::Tidal { c1: Rgb(0, 255, 0), c2: Some(Rgb(0, 0, 255)), random: false, outward };
            let a = crest_position(&render(effect, &leds, &Inputs::default(), 1.0), 100);
            let b = crest_position(&render(effect, &leds, &Inputs::default(), 1.1), 100);
            (a, b)
        };
        let (a, b) = check(true);
        assert!(b > a, "outward: crest moves away from the centre ({a} -> {b})");
        let (a, b) = check(false);
        assert!(b < a, "inward: crest moves towards the centre ({a} -> {b})");
    }

    #[test]
    fn tidal_without_second_colour_is_dark_between_waves() {
        let leds = strip(201);
        let effect = HostEffect::Tidal { c1: Rgb(255, 0, 0), c2: None, random: false, outward: true };
        let out = render(effect, &leds, &Inputs::default(), 0.3);
        assert!(out.iter().any(|&c| lum(c) < 10) && out.iter().any(|&c| c.0 > 245));
    }

    #[test]
    fn wheel_turns_in_its_direction() {
        // Four LEDs around the centre: right, bottom, left, top (clockwise, y down).
        let leds = [(1.0, 0.5), (0.5, 1.0), (0.0, 0.5), (0.5, 0.0)];
        let mut r = Renderer::new(HostEffect::Wheel { clockwise: true }, Instant::now());
        r.aspect = 1.0;
        let t0 = Instant::now();
        let mut a = [Rgb(0, 0, 0); 4];
        let mut b = [Rgb(0, 0, 0); 4];
        r.start = t0;
        r.frame(t0, &leds, &Inputs::default(), &mut a);
        // A quarter turn later the colour that was on the right is at the bottom.
        r.frame(t0 + Duration::from_secs_f32(0.25 / WHEEL_RATE), &leds, &Inputs::default(), &mut b);
        assert_eq!(b[1], a[0]);
        r.effect = HostEffect::Wheel { clockwise: false };
        r.frame(t0 + Duration::from_secs_f32(0.25 / WHEEL_RATE), &leds, &Inputs::default(), &mut b);
        assert_eq!(b[3], a[0]);
    }

    #[test]
    fn audio_meter_grows_left_to_right_and_decays() {
        let leds = strip(11);
        let t0 = Instant::now();
        let mut r = Renderer::new(HostEffect::AudioMeter { boost: 2.0 }, t0);
        let mut out = vec![Rgb(0, 0, 0); 11];
        let loud = Inputs { audio_peak: 0.25, ..Default::default() };
        r.frame(t0, &leds, &loud, &mut out);
        assert_eq!(out.iter().filter(|&&c| lum(c) > 0).count(), 6, "0.25 x boost 2 = half");
        assert_eq!(out[0], Rgb(0, 255, 0));
        assert_eq!(out[5], Rgb(255, 255, 0));
        r.frame(t0 + Duration::from_millis(250), &leds, &Inputs::default(), &mut out);
        assert_eq!(out.iter().filter(|&&c| lum(c) > 0).count(), 2, "falls to 0.125 in 0.25 s");
        r.frame(t0 + Duration::from_secs(2), &leds, &Inputs::default(), &mut out);
        assert!(out.iter().all(|&c| lum(c) == 0));
    }

    #[test]
    fn ambient_area_average() {
        // 3x3 grid: left column red, the rest blue.
        let px = |x: usize| if x == 0 { Rgb(255, 0, 0) } else { Rgb(0, 0, 255) };
        let g = Grid { width: 3, height: 3, pixels: (0..9).map(|i| px(i % 3)).collect() };
        assert_eq!(area_average(&g, AmbientArea::Left), [1.0, 0.0, 0.0]);
        assert_eq!(area_average(&g, AmbientArea::Right), [0.0, 0.0, 1.0]);
        let input = Inputs { ambient: Some(g), ..Default::default() };
        let out = render(HostEffect::Ambient { area: AmbientArea::Left }, &strip(5), &input, 0.0);
        assert!(out.iter().all(|&c| c == Rgb(255, 0, 0)));
    }

    #[test]
    fn fire_is_warm_and_hotter_at_the_bottom() {
        let leds = grid(12);
        let mut top = 0;
        let mut bottom = 0;
        for k in 0..20 {
            let out = render(HostEffect::Fire, &leds, &Inputs::default(), k as f32 * 0.37);
            assert!(out.iter().all(|c| c.2 <= c.1 && c.1 <= c.0), "warm palette");
            top += out[..12].iter().map(|&c| lum(c)).sum::<u32>();
            bottom += out[132..].iter().map(|&c| lum(c)).sum::<u32>();
        }
        assert!(bottom > top * 2, "bottom {bottom} top {top}");
    }

    #[test]
    fn hue_primaries() {
        assert_eq!(hue(0.0), Rgb(255, 0, 0));
        assert_eq!(hue(1.0 / 3.0), Rgb(0, 255, 0));
        assert_eq!(hue(2.0 / 3.0), Rgb(0, 0, 255));
    }
}
