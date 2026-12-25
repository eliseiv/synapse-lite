//! Host-drawn lighting effects (Пламя, Рябь, Прилив, Вращение, Индикация
//! уровня громкости, Окружающая обстановка, Уровень заряда батареи, and
//! Отклик on strips): one thread that streams frames to the devices. It
//! sleeps until some device has such an effect.
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use synapse_lite::ambient::Sampler;
use synapse_lite::audio::PeakMeter;
use synapse_lite::config::Config;
use synapse_lite::devices::{Blade, CoolingPad, Dock, Rgb, KBD_CELLS, KBD_COLS, KBD_ROWS};
use synapse_lite::effects::{charging, AmbientArea, HostEffect, Inputs, KeyPress, Renderer};
use synapse_lite::keys::layout;
use synapse_lite::lighting::{Area, Effect, Target};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

const FRAME: Duration = Duration::from_millis(33);
/// The mouse is reached over the dock's radio, ~35 ms per packet.
const MOUSE_EVERY: u32 = 3;
const PRESS_LIFE: Duration = Duration::from_secs(3);

/// Set by the tray worker while it keeps a device dark (lights-off rules).
#[derive(Default)]
pub struct Dark {
    pub keyboard: AtomicBool,
    pub mouse: AtomicBool,
    pub dock: AtomicBool,
    pub pad: AtomicBool,
    /// Mouse on the dock: battery level + 1; 0 = not charging. Mouse and dock
    /// then show the charging effect instead of their own.
    pub charging: AtomicU8,
}

pub fn host(e: &Effect) -> Option<HostEffect> {
    Some(match *e {
        Effect::Fire => HostEffect::Fire,
        Effect::Ripple { color } => HostEffect::Ripple { color },
        Effect::Tidal { c1, c2, random, outward } => HostEffect::Tidal { c1, c2, random, outward },
        Effect::Wheel { clockwise } => HostEffect::Wheel { clockwise },
        Effect::AudioMeter { boost } => HostEffect::AudioMeter { boost },
        Effect::Ambient { area } => HostEffect::Ambient {
            area: match area {
                Area::Full => AmbientArea::Full,
                Area::Left => AmbientArea::Left,
                Area::Top => AmbientArea::Top,
                Area::Right => AmbientArea::Right,
                Area::Bottom => AmbientArea::Bottom,
            },
        },
        Effect::BatteryLevel => HostEffect::BatteryLevel,
        _ => return None,
    })
}

/// One device being animated.
struct Slot {
    effect: HostEffect,
    renderer: Renderer,
    leds: Vec<(f32, f32)>,
    buf: Vec<Rgb>,
}

impl Slot {
    fn new(effect: HostEffect, leds: Vec<(f32, f32)>) -> Self {
        let n = leds.len();
        Slot { effect, renderer: Renderer::new(effect, Instant::now()), leds, buf: vec![Rgb(0, 0, 0); n] }
    }
}

/// Cells of the keyboard's frame matrix (row by row), as 0..1 positions.
fn matrix() -> Vec<(f32, f32)> {
    (0..KBD_CELLS)
        .map(|i| (((i % KBD_COLS) as f32 - 0.5) / (KBD_COLS - 1) as f32, ((i / KBD_COLS) as f32 + 0.5) / KBD_ROWS as f32))
        .collect()
}

fn strip(n: usize) -> Vec<(f32, f32)> {
    (0..n).map(|i| (i as f32 / (n.max(2) - 1) as f32, 0.5)).collect()
}

/// Keep `slot` in step with the configured effect.
fn sync(slot: &mut Option<Slot>, effect: Option<HostEffect>, leds: impl FnOnce() -> Vec<(f32, f32)>) {
    match effect {
        None => *slot = None,
        Some(h) if slot.as_ref().is_some_and(|s| s.effect == h) => {}
        Some(h) => *slot = Some(Slot::new(h, leds())),
    }
}

/// Key positions (0..1) of the keys pressed since the last call.
struct Keys {
    prev: [bool; 256],
    pos: Vec<(u16, f32, f32)>,
}

impl Keys {
    fn new() -> Self {
        let pos = layout()
            .into_iter()
            .filter(|k| k.vk != 0)
            .map(|k| (k.vk, (k.x + k.w / 2.0) / 15.0, (k.row as f32 + 0.5) / 6.0))
            .collect();
        Keys { prev: [false; 256], pos }
    }
    fn poll(&mut self, now: Instant, out: &mut Vec<KeyPress>) {
        for &(vk, x, y) in &self.pos {
            let down = unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
            if down && !self.prev[vk as usize] {
                out.push(KeyPress { x, y, at: now });
            }
            self.prev[vk as usize] = down;
        }
    }
}

pub fn run(rx: Receiver<Config>, dark: Arc<Dark>) {
    let mut cfg = Config::default();
    let mut api: Option<hidapi::HidApi> = None;
    let mut lamps: Option<Blade> = None;
    let mut dock: Option<Dock> = None;
    let mut pad: Option<CoolingPad> = None;
    let (mut kb, mut ms, mut dk, mut pd) = (None, None, None, None);
    let mut keys = Keys::new();
    let mut inputs = Inputs { battery_pct: 100, ..Inputs::default() };
    let mut meter: Option<PeakMeter> = None;
    let mut sampler: Option<Sampler> = None;
    let mut last_battery = Instant::now() - Duration::from_secs(60);
    let mut last_open = Instant::now() - Duration::from_secs(60);
    let mut frame_no = 0u32;

    loop {
        let any = [&kb, &ms, &dk, &pd].iter().any(|s| s.is_some());
        // Idle: wait for a settings change; busy: one frame period.
        // A steady colour only needs a refresh now and then.
        let steady = [&kb, &ms, &dk, &pd].iter().all(|s| s.as_ref().is_none_or(|s: &Slot| matches!(s.effect, HostEffect::Solid { .. })));
        let wait = if !any { Duration::from_secs(3600) } else if steady { Duration::from_secs(2) } else { FRAME };
        let started = Instant::now();
        match rx.recv_timeout(wait) {
            Ok(c) => cfg = c,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        while let Ok(c) = rx.try_recv() {
            cfg = c;
        }
        let own = |e: &Option<Effect>| e.as_ref().and_then(host);
        let charging = dark.charging.load(Relaxed).checked_sub(1).map(charging);
        sync(&mut kb, own(&cfg.blade.kbd_effect), matrix);
        sync(&mut ms, charging.or(own(&cfg.mouse.effect)), || strip(Target::Mouse.leds()));
        sync(&mut dk, charging.or(own(&cfg.dock.effect)), || strip(Target::Dock.leds()));
        sync(&mut pd, own(&cfg.pad.effect), || strip(Target::Pad.leds()));
        if ![&kb, &ms, &dk, &pd].iter().any(|s| s.is_some()) {
            meter = None;
            sampler = None;
            continue;
        }

        // Devices, reopened when missing.
        if last_open.elapsed() > Duration::from_secs(5)
            && ((kb.is_some() && lamps.is_none()) || ((ms.is_some() || dk.is_some()) && dock.is_none()) || (pd.is_some() && pad.is_none()))
        {
            last_open = Instant::now();
            if api.is_none() {
                api = hidapi::HidApi::new().ok();
            }
            if let Some(a) = api.as_mut() {
                let _ = a.refresh_devices();
                if kb.is_some() && lamps.is_none() {
                    lamps = Blade::open(a);
                }
                if (ms.is_some() || dk.is_some()) && dock.is_none() {
                    dock = Dock::open(a);
                }
                if pd.is_some() && pad.is_none() {
                    pad = CoolingPad::open(a);
                }
            }
        }

        // Inputs the chosen effects need.
        let now = Instant::now();
        let needs = |f: fn(&HostEffect) -> bool| [&kb, &ms, &dk, &pd].iter().any(|s| s.as_ref().is_some_and(|s| f(&s.effect)));
        inputs.presses.retain(|p| now - p.at < PRESS_LIFE);
        if needs(|e| matches!(e, HostEffect::Ripple { .. } | HostEffect::Reactive { .. })) {
            keys.poll(now, &mut inputs.presses);
        }
        if needs(|e| matches!(e, HostEffect::AudioMeter { .. })) {
            if meter.is_none() {
                meter = PeakMeter::new();
            }
            inputs.audio_peak = meter.as_ref().map_or(0.0, |m| m.peak());
        } else {
            meter = None;
        }
        if needs(|e| matches!(e, HostEffect::Ambient { .. })) {
            if sampler.is_none() {
                sampler = Sampler::new(16, 9);
            }
            if frame_no % 2 == 0 {
                if let Some(g) = sampler.as_mut().and_then(|s| s.grab()) {
                    inputs.ambient = Some(g);
                }
            }
        } else {
            sampler = None;
        }
        if needs(|e| matches!(e, HostEffect::BatteryLevel)) && last_battery.elapsed() > Duration::from_secs(30) {
            last_battery = now;
            if let Some(b) = dock.as_ref().and_then(|d| d.mouse_battery().ok()) {
                inputs.battery_pct = b.0;
            }
        }

        // Frames.
        if let (Some(s), Some(l)) = (&mut kb, &lamps) {
            if !dark.keyboard.load(Relaxed) && !s.leds.is_empty() {
                s.renderer.frame(now, &s.leds, &inputs, &mut s.buf);
                // Frames follow the keyboard brightness command.
                if l.kbd_frame(&s.buf).is_err() {
                    lamps = None;
                }
            }
        }
        if let (Some(s), Some(d)) = (&mut dk, &dock) {
            if !dark.dock.load(Relaxed) {
                s.renderer.frame(now, &s.leds, &inputs, &mut s.buf);
                if d.dock_frame(&s.buf).is_err() {
                    dock = None;
                }
            }
        }
        if let (Some(s), Some(d)) = (&mut ms, &dock) {
            if !dark.mouse.load(Relaxed) && (charging.is_some() || frame_no % MOUSE_EVERY == 0) {
                s.renderer.frame(now, &s.leds, &inputs, &mut s.buf);
                let _ = d.mouse_frame(&s.buf); // fails while the mouse sleeps
            }
        }
        if let (Some(s), Some(p)) = (&mut pd, &pad) {
            if !dark.pad.load(Relaxed) {
                s.renderer.frame(now, &s.leds, &inputs, &mut s.buf);
                if p.frame(&s.buf).is_err() {
                    pad = None;
                }
            }
        }
        if frame_no % 150 == 0 && std::env::var_os("SYNAPSE_LITE_LOG").is_some() {
            eprintln!(
                "render: frame {frame_no} keyboard={} dock={} mouse={} pad={} lamps_open={} pad_open={}",
                kb.is_some(), dk.is_some(), ms.is_some(), pd.is_some(), lamps.is_some(), pad.is_some()
            );
        }
        frame_no = frame_no.wrapping_add(1);
        if let Some(rest) = FRAME.checked_sub(started.elapsed()) {
            std::thread::sleep(rest);
        }
    }
}

