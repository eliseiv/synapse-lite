//! Cooling pad fan, as in Synapse: fixed presets with speed bands, and the
//! «Умная кривая вентилятора» (temperature -> rpm, 2-20 points per mode and
//! temperature source).
use serde::{Deserialize, Serialize};

use crate::devices::{PAD_FAN_MAX, PAD_FAN_MIN};

/// Points of a curve: (temperature °C, rpm), sorted by temperature.
pub type Curve = Vec<(f32, u16)>;

pub const MIN_POINTS: usize = 2;
pub const MAX_POINTS: usize = 20;
/// The fan slows down only after the temperature fell this far, so it does not hunt.
const HYSTERESIS_C: f32 = 3.0;
/// Temperature assumed when no sensor answers: loud but safe.
const FAILSAFE_C: f32 = 80.0;
/// Short sensor dropouts are ignored for this many readings.
const MAX_MISSES: u8 = 3;
/// CPUs spike by 10 C for a second at idle. Readings are averaged with this
/// weight (about 8 s at the tray's 2 s step)...
const SMOOTHING: f32 = 0.25;
/// ...except from here up, where the fan must react at once.
const HOT_C: f32 = 80.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FanMode {
    /// Header switch off: the pad runs on its own (button-selected) speed.
    Off,
    Fixed,
    Smart,
}

/// «ПРЕДУСТАНОВКА» of the fixed mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FixedPreset {
    Low,
    #[default]
    Medium,
    High,
}

impl FixedPreset {
    pub const ALL: [(FixedPreset, &'static str); 3] =
        [(FixedPreset::Low, "Низкая"), (FixedPreset::Medium, "Средняя"), (FixedPreset::High, "Высокая")];
    /// Allowed speed band and default speed (rpm), from Synapse.
    pub fn band(self) -> (u16, u16, u16) {
        match self {
            FixedPreset::Low => (500, 2000, 1600),
            FixedPreset::Medium => (1500, 2500, 2200),
            FixedPreset::High => (1900, 3200, 2700),
        }
    }
}

/// «РЕЖИМ» of the smart curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Preset {
    Quiet,
    #[default]
    Balanced,
    Performance,
}

impl Preset {
    pub const ALL: [(Preset, &'static str); 3] = [
        (Preset::Quiet, "Тихий"),
        (Preset::Balanced, "Сбалансированный"),
        (Preset::Performance, "Производительность"),
    ];
}

/// Which chip the curve follows. CPU needs the sensor service; without it the
/// fan loop falls back to the GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TempSource {
    #[default]
    Cpu,
    Gpu,
}

impl TempSource {
    /// Temperature axis of the chart (°C).
    pub fn range(self) -> (f32, f32) {
        match self {
            TempSource::Cpu => (40.0, 100.0),
            TempSource::Gpu => (30.0, 90.0),
        }
    }
}

/// Synapse's default curves.
pub fn default_curve(p: Preset, src: TempSource) -> Curve {
    let pts: &[(f32, u16)] = match (p, src) {
        (Preset::Quiet, TempSource::Cpu) => &[(40.0, 500), (50.0, 500), (85.0, 1000), (90.0, 1600), (100.0, 1600)],
        (Preset::Quiet, TempSource::Gpu) => &[(30.0, 500), (40.0, 500), (75.0, 1000), (80.0, 1600), (90.0, 1600)],
        (Preset::Balanced, TempSource::Cpu) => &[(40.0, 1000), (90.0, 2200), (100.0, 2200)],
        (Preset::Balanced, TempSource::Gpu) => &[(30.0, 1000), (80.0, 2200), (90.0, 2200)],
        (Preset::Performance, TempSource::Cpu) => &[(40.0, 1000), (55.0, 2000), (80.0, 2700), (100.0, 2700)],
        (Preset::Performance, TempSource::Gpu) => &[(30.0, 1000), (45.0, 2000), (70.0, 2700), (90.0, 2700)],
    };
    pts.to_vec()
}

pub fn round_rpm(rpm: f32) -> u16 {
    ((rpm / 50.0).round() as u16 * 50).clamp(PAD_FAN_MIN, PAD_FAN_MAX)
}

/// Linear interpolation between points, flat beyond the ends.
pub fn speed_at(curve: &[(f32, u16)], temp: f32) -> u16 {
    let Some(&(t0, r0)) = curve.first() else { return PAD_FAN_MAX };
    if temp <= t0 {
        return round_rpm(r0 as f32);
    }
    for w in curve.windows(2) {
        let ((ta, ra), (tb, rb)) = (w[0], w[1]);
        if temp <= tb {
            let k = if tb > ta { (temp - ta) / (tb - ta) } else { 1.0 };
            return round_rpm(ra as f32 + k * (rb as f32 - ra as f32));
        }
    }
    round_rpm(curve.last().unwrap().1 as f32)
}

/// Add a point (whole degrees) if there is room and none at that temperature.
pub fn add_point(curve: &mut Curve, temp: f32, rpm: u16) -> bool {
    let t = temp.round();
    if curve.len() >= MAX_POINTS || curve.iter().any(|p| (p.0 - t).abs() < 1.0) {
        return false;
    }
    curve.push((t, round_rpm(rpm as f32)));
    curve.sort_by(|a, b| a.0.total_cmp(&b.0));
    true
}

pub fn remove_point(curve: &mut Curve, i: usize) -> bool {
    if curve.len() <= MIN_POINTS || i >= curve.len() {
        return false;
    }
    curve.remove(i);
    true
}

#[derive(Default)]
pub struct Controller {
    avg: Option<f32>,
    /// Temperature the current speed is based on.
    held: Option<f32>,
    misses: u8,
    sent: Option<u16>,
}

impl Controller {
    /// Feed one reading; returns a speed only when it has to be sent.
    pub fn update(&mut self, curve: &[(f32, u16)], temp: Option<f32>) -> Option<u16> {
        let temp = match temp {
            Some(t) => {
                self.misses = 0;
                let avg = match self.avg {
                    Some(a) if t < HOT_C => a + SMOOTHING * (t - a),
                    _ => t,
                };
                self.avg = Some(avg);
                avg
            }
            None => {
                self.misses = self.misses.saturating_add(1);
                if self.misses < MAX_MISSES {
                    return None;
                }
                FAILSAFE_C
            }
        };
        let held = match self.held {
            Some(h) if temp < h && temp > h - HYSTERESIS_C => h,
            _ => temp,
        };
        self.held = Some(held);
        let rpm = speed_at(curve, held);
        (self.sent != Some(rpm)).then_some(rpm)
    }

    /// Forget what the pad was told, so the next reading is sent again.
    pub fn resend(&mut self) {
        self.sent = None;
    }

    /// Record a speed the pad accepted; unconfirmed speeds are sent again.
    pub fn confirm(&mut self, rpm: u16) {
        self.sent = Some(rpm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c() -> Curve {
        default_curve(Preset::Balanced, TempSource::Cpu)
    }

    /// Feed readings, confirming every speed; returns the speeds sent.
    fn feed(ctl: &mut Controller, temps: &[f32]) -> Vec<u16> {
        let curve = c();
        temps
            .iter()
            .filter_map(|t| {
                let r = ctl.update(&curve, Some(*t))?;
                ctl.confirm(r);
                Some(r)
            })
            .collect()
    }

    #[test]
    fn interpolates_and_clamps() {
        let c = c(); // 40 -> 1000, 90 -> 2200, 100 -> 2200
        assert_eq!(speed_at(&c, 20.0), 1000);
        assert_eq!(speed_at(&c, 65.0), 1600);
        assert_eq!(speed_at(&c, 120.0), 2200);
    }

    #[test]
    fn follows_sustained_changes() {
        let mut ctl = Controller::default();
        feed(&mut ctl, &[60.0]);
        assert_eq!(*feed(&mut ctl, &[90.0; 30]).last().unwrap(), 2200);
        let rpm = *feed(&mut ctl, &[40.0; 30]).last().unwrap();
        assert!((1000..=speed_at(&c(), 40.0 + HYSTERESIS_C)).contains(&rpm), "{rpm}");
    }

    #[test]
    fn hot_cpu_gets_its_speed_at_once() {
        let mut ctl = Controller::default();
        feed(&mut ctl, &[50.0]);
        assert_eq!(feed(&mut ctl, &[95.0]), [2200]);
    }

    #[test]
    fn idle_spikes_do_not_shake_the_fan() {
        // Measured on the Blade at idle, every second reading.
        let mut ctl = Controller::default();
        let sent = feed(&mut ctl, &[62.0, 68.0, 62.0, 68.0, 62.0, 71.0, 62.0, 62.0, 69.0, 61.0]);
        assert!(sent.iter().max().unwrap() - sent.iter().min().unwrap() <= 150, "{sent:?}");
        assert!(sent.len() <= 4, "{sent:?}");
    }

    #[test]
    fn unconfirmed_speed_is_retried() {
        let curve = c();
        let mut ctl = Controller::default();
        let first = ctl.update(&curve, Some(70.0));
        assert!(first.is_some());
        assert_eq!(ctl.update(&curve, Some(70.0)), first);
    }

    #[test]
    fn lost_sensor_goes_to_safe_speed() {
        let curve = c();
        let mut ctl = Controller::default();
        ctl.update(&curve, Some(40.0));
        ctl.confirm(1000);
        assert_eq!(ctl.update(&curve, None), None);
        assert_eq!(ctl.update(&curve, None), None);
        assert_eq!(ctl.update(&curve, None), Some(speed_at(&curve, FAILSAFE_C)));
    }

    #[test]
    fn points_are_limited() {
        let mut c = vec![(40.0, 1000), (100.0, 2000)];
        assert!(!remove_point(&mut c, 0), "at least 2 points");
        assert!(add_point(&mut c, 70.4, 1500));
        assert_eq!(c[1], (70.0, 1500));
        assert!(!add_point(&mut c, 70.2, 1500), "same degree");
        for t in 41..=58 {
            add_point(&mut c, t as f32, 1200);
        }
        assert_eq!(c.len(), MAX_POINTS);
    }

    #[test]
    fn default_curves_fit_their_axis() {
        for (p, _) in Preset::ALL {
            for src in [TempSource::Cpu, TempSource::Gpu] {
                let (lo, hi) = src.range();
                let c = default_curve(p, src);
                assert!(c.first().unwrap().0 == lo && c.last().unwrap().0 == hi, "{p:?} {src:?}");
            }
        }
    }
}
