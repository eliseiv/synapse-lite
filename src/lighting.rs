//! Synapse «Готовые эффекты»: the effect model shared by all devices, which
//! effects each device offers, and how the firmware ones are encoded.
//! Effects the firmware cannot do (Fire, Ripple, Tidal, Wheel, audio meter,
//! ambient, battery level) are drawn by the tray frame by frame.
use serde::{Deserialize, Serialize};

use crate::devices::Rgb;

pub const GREEN: Rgb = Rgb(0, 255, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Area {
    Full,
    Left,
    Top,
    Right,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Effect {
    Static(Rgb),
    /// `c2: None` = single colour («нет цвета» as Цвет 2).
    Breathing { c1: Rgb, c2: Option<Rgb>, random: bool },
    Spectrum,
    /// `forward`: left->right, or clockwise on CW/CCW devices.
    Wave { forward: bool },
    /// Продолжительность 1 Короткая, 2 Средне, 3 Длительная.
    Reactive { color: Rgb, duration: u8 },
    Starlight { c1: Rgb, c2: Option<Rgb>, random: bool, duration: u8 },
    Fire,
    Ripple { color: Rgb },
    Tidal { c1: Rgb, c2: Option<Rgb>, random: bool, outward: bool },
    Wheel { clockwise: bool },
    AudioMeter { boost: f32 },
    Ambient { area: Area },
    BatteryLevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ambient,
    AudioMeter,
    BatteryLevel,
    Breathing,
    Fire,
    Reactive,
    Ripple,
    Spectrum,
    Starlight,
    Static,
    Tidal,
    Wave,
    Wheel,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Ambient => "Окружающая обстановка",
            Kind::AudioMeter => "Индикация уровня громкости",
            Kind::BatteryLevel => "Уровень заряда батареи",
            Kind::Breathing => "Дыхание",
            Kind::Fire => "Пламя",
            Kind::Reactive => "Отклик",
            Kind::Ripple => "Рябь",
            Kind::Spectrum => "Циклическая смена цветов",
            Kind::Starlight => "Свет звезд",
            Kind::Static => "Статическая",
            Kind::Tidal => "Прилив",
            Kind::Wave => "Волна",
            Kind::Wheel => "Вращение",
        }
    }

    /// The effect with Synapse's default parameters.
    pub fn default_effect(self) -> Effect {
        match self {
            Kind::Ambient => Effect::Ambient { area: Area::Full },
            Kind::AudioMeter => Effect::AudioMeter { boost: 1.0 },
            Kind::BatteryLevel => Effect::BatteryLevel,
            Kind::Breathing => Effect::Breathing { c1: GREEN, c2: None, random: false },
            Kind::Fire => Effect::Fire,
            Kind::Reactive => Effect::Reactive { color: GREEN, duration: 2 },
            Kind::Ripple => Effect::Ripple { color: GREEN },
            Kind::Spectrum => Effect::Spectrum,
            Kind::Starlight => Effect::Starlight { c1: GREEN, c2: None, random: false, duration: 2 },
            Kind::Static => Effect::Static(GREEN),
            Kind::Tidal => Effect::Tidal { c1: GREEN, c2: Some(Rgb(0, 0, 255)), random: false, outward: true },
            Kind::Wave => Effect::Wave { forward: false },
            Kind::Wheel => Effect::Wheel { clockwise: true },
        }
    }
}

impl Effect {
    pub fn kind(&self) -> Kind {
        match self {
            Effect::Static(_) => Kind::Static,
            Effect::Breathing { .. } => Kind::Breathing,
            Effect::Spectrum => Kind::Spectrum,
            Effect::Wave { .. } => Kind::Wave,
            Effect::Reactive { .. } => Kind::Reactive,
            Effect::Starlight { .. } => Kind::Starlight,
            Effect::Fire => Kind::Fire,
            Effect::Ripple { .. } => Kind::Ripple,
            Effect::Tidal { .. } => Kind::Tidal,
            Effect::Wheel { .. } => Kind::Wheel,
            Effect::AudioMeter { .. } => Kind::AudioMeter,
            Effect::Ambient { .. } => Kind::Ambient,
            Effect::BatteryLevel => Kind::BatteryLevel,
        }
    }

    /// Drawn by the PC rather than the device firmware.
    pub fn is_host(&self) -> bool {
        matches!(
            self,
            Effect::Fire
                | Effect::Ripple { .. }
                | Effect::Tidal { .. }
                | Effect::Wheel { .. }
                | Effect::AudioMeter { .. }
                | Effect::Ambient { .. }
                | Effect::BatteryLevel
        )
    }

    /// Main colour, for «Применить к другим устройствам».
    pub fn color(&self) -> Option<Rgb> {
        match *self {
            Effect::Static(c) | Effect::Reactive { color: c, .. } | Effect::Ripple { color: c } => Some(c),
            Effect::Breathing { c1, .. } | Effect::Starlight { c1, .. } | Effect::Tidal { c1, .. } => Some(c1),
            _ => None,
        }
    }
}

/// Which «Готовые эффекты» a device offers, in Synapse's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Keyboard,
    Mouse,
    Dock,
    Pad,
}

impl Target {
    pub fn kinds(self) -> &'static [Kind] {
        use Kind::*;
        match self {
            Target::Keyboard => &[Ambient, AudioMeter, Breathing, Fire, Reactive, Ripple, Spectrum, Starlight, Static, Tidal, Wave, Wheel],
            Target::Mouse => &[AudioMeter, Breathing, Fire, Reactive, Spectrum, Starlight, Static, Tidal, Wave],
            Target::Dock => &[AudioMeter, BatteryLevel, Breathing, Reactive, Spectrum, Starlight, Static, Tidal, Wave],
            Target::Pad => &[Ambient, AudioMeter, Breathing, Fire, Spectrum, Starlight, Static, Tidal, Wave, Wheel],
        }
    }
    /// Wave direction labels: mouse and dock turn around (CW/CCW).
    pub fn circular(self) -> bool {
        matches!(self, Target::Mouse | Target::Dock)
    }
    /// Number of LEDs in a custom frame (one row).
    pub fn leds(self) -> usize {
        match self {
            Target::Keyboard => 0, // LampArray, see the tray
            Target::Mouse => 13,
            Target::Dock => 8,
            Target::Pad => 18,
        }
    }
}

/// Duration 1..=3 -> firmware speed byte (1 fastest).
fn speed(duration: u8) -> u8 {
    duration.clamp(1, 3)
}

/// Extended-matrix (class 0F) effect for mouse, dock and pad:
/// `(data size, args)`; `None` for host-drawn effects.
pub fn extended(led: u8, e: &Effect) -> Option<(u8, Vec<u8>)> {
    let vs = 1; // VARSTORE: keep it in the device
    Some(match *e {
        Effect::Static(Rgb(r, g, b)) => (9, vec![vs, led, 1, 0, 0, 1, r, g, b]),
        Effect::Breathing { random: true, .. } => (6, vec![vs, led, 2]),
        Effect::Breathing { c1: Rgb(r, g, b), c2: None, .. } => (9, vec![vs, led, 2, 1, 0, 1, r, g, b]),
        Effect::Breathing { c1: Rgb(r, g, b), c2: Some(Rgb(r2, g2, b2)), .. } => {
            (0x0C, vec![vs, led, 2, 2, 0, 2, r, g, b, r2, g2, b2])
        }
        Effect::Spectrum => (6, vec![vs, led, 3]),
        Effect::Wave { forward } => (6, vec![vs, led, 4, if forward { 1 } else { 2 }, 0x28]),
        Effect::Reactive { color: Rgb(r, g, b), duration } => (9, vec![vs, led, 5, 0, speed(duration), 1, r, g, b]),
        Effect::Starlight { random: true, duration, .. } => (6, vec![vs, led, 7, 0, speed(duration)]),
        Effect::Starlight { c1: Rgb(r, g, b), c2: None, duration, .. } => (9, vec![vs, led, 7, 0, speed(duration), 1, r, g, b]),
        Effect::Starlight { c1: Rgb(r, g, b), c2: Some(Rgb(r2, g2, b2)), duration, .. } => {
            (0x0C, vec![vs, led, 7, 0, speed(duration), 2, r, g, b, r2, g2, b2])
        }
        _ => return None,
    })
}

/// Blade keyboard firmware effect (class 03, command 0A): `(data size, args)`.
/// Static is painted through the LampArray instead (the firmware one is green-only).
pub fn keyboard(e: &Effect) -> Option<(u8, Vec<u8>)> {
    Some(match *e {
        Effect::Wave { forward } => (2, vec![1, if forward { 1 } else { 2 }]),
        Effect::Reactive { color: Rgb(r, g, b), duration } => (5, vec![2, speed(duration), r, g, b]),
        Effect::Breathing { random: true, .. } => (8, vec![3, 3, 0, 0, 0, 0, 0, 0]),
        Effect::Breathing { c1: Rgb(r, g, b), c2: None, .. } => (8, vec![3, 1, r, g, b, 0, 0, 0]),
        Effect::Breathing { c1: Rgb(r, g, b), c2: Some(Rgb(r2, g2, b2)), .. } => (8, vec![3, 2, r, g, b, r2, g2, b2]),
        Effect::Spectrum => (1, vec![4]),
        // Data size 1 as in OpenRazer (the firmware reads the rest anyway).
        Effect::Starlight { random: true, duration, .. } => (1, vec![0x19, 3, speed(duration)]),
        Effect::Starlight { c1: Rgb(r, g, b), c2: None, duration, .. } => (1, vec![0x19, 1, speed(duration), r, g, b]),
        Effect::Starlight { c1: Rgb(r, g, b), c2: Some(Rgb(r2, g2, b2)), duration, .. } => {
            (1, vec![0x19, 2, speed(duration), r, g, b, r2, g2, b2])
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_effect_has_a_way_to_run() {
        for t in [Target::Keyboard, Target::Mouse, Target::Dock, Target::Pad] {
            for k in t.kinds() {
                let e = k.default_effect();
                let fw = if t == Target::Keyboard {
                    keyboard(&e).is_some() || k == &Kind::Static
                } else {
                    extended(0, &e).is_some()
                };
                assert!(fw || e.is_host(), "{t:?} {k:?}");
            }
        }
    }

    #[test]
    fn effect_round_trips_through_toml() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct W {
            e: Effect,
        }
        for k in Target::Keyboard.kinds() {
            let w = W { e: k.default_effect() };
            let s = toml::to_string(&w).unwrap();
            assert_eq!(toml::from_str::<W>(&s).unwrap(), w, "{s}");
        }
    }
}
