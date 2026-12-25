//! Persistent settings in %APPDATA%\synapse-lite\config.toml.
//! Every field is optional: only settings the user changed are re-applied.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::fan::{Curve, FanMode, FixedPreset, Preset, TempSource, default_curve};
use crate::devices::{BLADE_FAN_DEFAULT, Blade, CoolingPad, Dock, Lighting, PowerMode};
use crate::lighting::Effect;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// «Цвет» slots of the colour picker (up to 16), shared by all devices.
    /// First field: TOML wants plain values before the tables.
    pub custom_colors: Vec<[u8; 3]>,
    pub blade: BladeCfg,
    pub mouse: MouseCfg,
    pub dock: LightCfg,
    pub pad: PadCfg,
    pub game: GameCfg,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BladeCfg {
    /// Performance settings «От сети» / «От батареи».
    pub ac: Option<PerfCfg>,
    pub battery: Option<PerfCfg>,
    /// Allow one full charge, then turn the charge limit back on.
    pub full_charge_once: bool,
    /// Switch the laptop screen to 60 Hz on battery.
    pub battery_60hz: bool,
    /// Refresh rate to return to on mains power.
    pub ac_refresh: Option<u32>,
    // Settings written before the mains/battery split; read once by `load`.
    #[serde(skip_serializing)]
    pub mode: Option<PowerMode>,
    #[serde(skip_serializing)]
    pub cpu_boost: Option<u8>,
    #[serde(skip_serializing)]
    pub gpu_boost: Option<u8>,
    #[serde(skip_serializing)]
    pub fan_rpm: Option<u16>,
    pub charge_limit: Option<u8>,
    pub charge_limit_enabled: Option<bool>,
    pub kbd_brightness: Option<u8>,
    pub kbd_effect: Option<Effect>,
    /// Old name of `kbd_effect`; read once by `load`.
    #[serde(skip_serializing)]
    pub kbd_lighting: Option<Lighting>,
    pub off: LightsOff,
    /// Laptop lighting «От батареи» (unless linked to the mains settings).
    pub kbd_brightness_battery: Option<u8>,
    pub off_battery: LightsOff,
    /// Link button: battery uses the mains settings.
    pub light_linked: bool,
    /// «Когда уровень заряда батареи падает ниже (%)», on battery only.
    pub low_battery: bool,
    pub low_battery_pct: Option<u8>,
    /// Key assignments, «Мультимедийные клавиши», Snap Tap.
    pub keys: crate::keys::KeysCfg,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MouseCfg {
    /// The five «Уровни чувствительности» rows.
    pub stages: Option<Vec<DpiStage>>,
    /// Stages switched on; off = only the active stage's DPI is used.
    pub stages_on: Option<bool>,
    /// Index (0-based) into `stages`.
    pub active: Option<usize>,
    /// Old stage list (X = Y); read once by `load`.
    #[serde(skip_serializing)]
    pub dpi_stages: Option<Vec<u16>>,
    #[serde(skip_serializing)]
    pub active_stage: Option<u8>,
    /// Button assignments, done by the tray's mouse hook.
    pub remap: Vec<crate::keys::MouseMap>,
    /// «Интеллектуальное отслеживание» (saved; see docs/protocol.md).
    pub calibration: Calibration,
    /// Calibration was changed here (only then is it re-applied).
    pub calibration_set: bool,
    pub poll_hz: Option<u16>,
    pub idle_s: Option<u16>,
    pub low_battery_pct: Option<u8>,
    pub free_spin: Option<bool>,
    pub scroll_accel: Option<bool>,
    pub smart_reel: Option<bool>,
    pub effect: Option<Effect>,
    /// Old name of `effect`; read once by `load`.
    #[serde(skip_serializing)]
    pub lighting: Option<Lighting>,
    pub brightness: Option<u8>,
    pub off: LightsOff,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LightCfg {
    pub effect: Option<Effect>,
    /// Old name of `effect`; read once by `load`.
    #[serde(skip_serializing)]
    pub lighting: Option<Lighting>,
    pub brightness: Option<u8>,
    pub off: LightsOff,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PadCfg {
    /// `None`: never set here, the pad keeps its own speed.
    pub fan_mode: Option<FanMode>,
    /// «ПРЕДУСТАНОВКА» of the fixed speed, and the speed chosen in each.
    pub fixed: FixedPreset,
    pub fixed_low: Option<u16>,
    pub fixed_medium: Option<u16>,
    pub fixed_high: Option<u16>,
    /// «РЕЖИМ» of the smart curve, and which temperature it follows.
    pub preset: Preset,
    pub source: TempSource,
    pub curves: Curves,
    /// Old single fixed speed; read once by `load`.
    #[serde(skip_serializing)]
    pub fan_rpm: Option<u16>,
    /// Old name of `off.display`; read once, never written back.
    #[serde(skip_serializing)]
    pub off_with_display: bool,
    pub effect: Option<Effect>,
    /// Old name of `effect`; read once by `load`.
    #[serde(skip_serializing)]
    pub lighting: Option<Lighting>,
    pub brightness: Option<u8>,
    pub off: LightsOff,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FanCfg {
    pub manual: bool,
    pub rpm: u16,
}

impl Default for FanCfg {
    fn default() -> Self {
        FanCfg { manual: false, rpm: BLADE_FAN_DEFAULT }
    }
}

/// One power source's performance settings, as in Synapse.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PerfCfg {
    pub mode: PowerMode,
    pub balanced: FanCfg,
    pub turbo: FanCfg,
    /// Custom mode: 0 Низкая, 1 Средняя, 2 Высокая, 3 Усиление.
    pub cpu: u8,
    /// Custom mode: 0 Низкая, 1 Средняя, 2 Высокая.
    pub gpu: u8,
    /// Custom mode: «Режим максимальной скорости вращения вентиляторов».
    pub max_fan: bool,
}

impl Default for PerfCfg {
    fn default() -> Self {
        PerfCfg { mode: PowerMode::Balanced, balanced: FanCfg::default(), turbo: FanCfg::default(), cpu: 1, gpu: 1, max_fan: false }
    }
}

impl PerfCfg {
    pub fn fan(&self) -> Option<u16> {
        let f = match self.mode {
            PowerMode::Balanced => self.balanced,
            PowerMode::Turbo => self.turbo,
            _ => return None,
        };
        f.manual.then_some(f.rpm)
    }
    /// On battery Synapse offers only Balanced with an automatic fan.
    pub fn for_battery(mut self) -> Self {
        self.mode = PowerMode::Balanced;
        self.balanced.manual = false;
        self
    }
}

/// User curves per smart mode and temperature source (`None` = Synapse default).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Curves {
    pub quiet_cpu: Option<Curve>,
    pub quiet_gpu: Option<Curve>,
    pub balanced_cpu: Option<Curve>,
    pub balanced_gpu: Option<Curve>,
    pub performance_cpu: Option<Curve>,
    pub performance_gpu: Option<Curve>,
}

impl PadCfg {
    pub fn mode(&self) -> Option<FanMode> {
        self.fan_mode
    }
    fn slot(&mut self, p: Preset, s: TempSource) -> &mut Option<Curve> {
        let c = &mut self.curves;
        match (p, s) {
            (Preset::Quiet, TempSource::Cpu) => &mut c.quiet_cpu,
            (Preset::Quiet, TempSource::Gpu) => &mut c.quiet_gpu,
            (Preset::Balanced, TempSource::Cpu) => &mut c.balanced_cpu,
            (Preset::Balanced, TempSource::Gpu) => &mut c.balanced_gpu,
            (Preset::Performance, TempSource::Cpu) => &mut c.performance_cpu,
            (Preset::Performance, TempSource::Gpu) => &mut c.performance_gpu,
        }
    }
    pub fn curve(&self, p: Preset, s: TempSource) -> Curve {
        self.clone().slot(p, s).clone().unwrap_or_else(|| default_curve(p, s))
    }
    /// `None` resets to Synapse's default curve.
    pub fn set_curve(&mut self, p: Preset, s: TempSource, c: Option<Curve>) {
        *self.slot(p, s) = c;
    }
    fn fixed_slot(&mut self, p: FixedPreset) -> &mut Option<u16> {
        match p {
            FixedPreset::Low => &mut self.fixed_low,
            FixedPreset::Medium => &mut self.fixed_medium,
            FixedPreset::High => &mut self.fixed_high,
        }
    }
    /// Speed of a fixed preset, kept inside its band.
    pub fn fixed_rpm(&self, p: FixedPreset) -> u16 {
        let (lo, hi, def) = p.band();
        self.clone().fixed_slot(p).unwrap_or(def).clamp(lo, hi)
    }
    pub fn set_fixed_rpm(&mut self, p: FixedPreset, rpm: Option<u16>) {
        *self.fixed_slot(p) = rpm;
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct DpiStage {
    pub x: u16,
    pub y: u16,
    /// Separate X and Y.
    pub xy: bool,
    pub on: bool,
}

impl Default for DpiStage {
    fn default() -> Self {
        DpiStage { x: 800, y: 800, xy: false, on: true }
    }
}

/// Synapse's default stages: 400 / 800 / 1600 / 3200 / 6400.
pub fn default_stages() -> Vec<DpiStage> {
    [400, 800, 1600, 3200, 6400].map(|v| DpiStage { x: v, y: v, ..DpiStage::default() }).to_vec()
}

impl MouseCfg {
    /// What goes to the mouse: enabled stages as (X, Y) and the active one (1-based).
    pub fn dpi_for_device(&self) -> Option<(Vec<(u16, u16)>, u8)> {
        let stages = self.stages.as_ref()?;
        let active = self.active.unwrap_or(0).min(stages.len().saturating_sub(1));
        let xy = |s: &DpiStage| (s.x, if s.xy { s.y } else { s.x });
        if !self.stages_on.unwrap_or(true) {
            return Some((vec![xy(&stages[active])], 1));
        }
        let on: Vec<usize> = (0..stages.len()).filter(|&i| stages[i].on || i == active).collect();
        let pos = on.iter().position(|&i| i == active).unwrap_or(0);
        Some((on.iter().map(|&i| xy(&stages[i])).collect(), pos as u8 + 1))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Calibration {
    pub asymmetric: bool,
    /// 1 НИЗКАЯ .. 3 ВЫСОКАЯ.
    pub distance: u8,
    /// Asymmetric: lift-off 2-26, landing 1-25 (below lift-off).
    pub lift_off: u8,
    pub landing: u8,
}

impl Default for Calibration {
    fn default() -> Self {
        Calibration { asymmetric: false, distance: 2, lift_off: 13, landing: 12 }
    }
}

/// "ВЫКЛЮЧЕНИЕ ПОДСВЕТКИ": when the tray turns a device's lighting off.
/// Done in software, as Synapse does; the devices have no such timers.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LightsOff {
    /// Shutdown and sleep (USB keeps powering the dock and a charging mouse).
    pub shutdown: bool,
    pub display: bool,
    pub idle: bool,
    pub idle_min: u16,
}

impl Default for LightsOff {
    fn default() -> Self {
        LightsOff { shutdown: true, display: true, idle: false, idle_min: 5 }
    }
}

/// Keyboard shortcuts blocked while the tray process runs.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GameCfg {
    pub enabled: bool,
    /// «Применять только в игре»: only while a full-screen program is in front.
    pub in_game_only: bool,
    pub block_win: bool,
    pub block_alt_tab: bool,
    pub block_alt_f4: bool,
}

/// True on mains power (or when Windows cannot tell).
pub fn on_mains() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetSystemPowerStatus(&mut s) } != 0;
    !ok || s.ACLineStatus != 0
}

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("SYNAPSE_LITE_DIR") {
        return d.into();
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("synapse-lite")
}

pub fn path() -> PathBuf {
    dir().join("config.toml")
}

impl Config {
    pub fn load() -> Config {
        let mut c: Config = std::fs::read_to_string(path())
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        let b = &mut c.blade;
        if let (None, Some(mode)) = (b.ac, b.mode.take()) {
            let mut p = PerfCfg { mode, ..PerfCfg::default() };
            (p.cpu, p.gpu) = (b.cpu_boost.unwrap_or(1), b.gpu_boost.unwrap_or(1));
            if let Some(rpm) = b.fan_rpm.filter(|r| *r > 0) {
                p.balanced = FanCfg { manual: true, rpm };
                p.turbo = p.balanced;
            }
            b.ac = Some(p);
        }
        let m = &mut c.mouse;
        if let (None, Some(old)) = (&m.stages, m.dpi_stages.take()) {
            let mut st: Vec<DpiStage> = old.iter().map(|&v| DpiStage { x: v, y: v, ..DpiStage::default() }).collect();
            st.resize(5, DpiStage { on: false, ..DpiStage::default() });
            m.active = m.active_stage.take().map(|a| (a as usize).saturating_sub(1));
            m.stages = Some(st);
        }
        let up = |e: &mut Option<Effect>, l: &mut Option<Lighting>| {
            if e.is_none() {
                *e = l.take().and_then(Lighting::to_effect);
            }
        };
        up(&mut c.blade.kbd_effect, &mut c.blade.kbd_lighting);
        up(&mut c.mouse.effect, &mut c.mouse.lighting);
        up(&mut c.dock.effect, &mut c.dock.lighting);
        up(&mut c.pad.effect, &mut c.pad.lighting);
        // Old single fixed speed: into the preset whose band holds it.
        if let Some(rpm) = c.pad.fan_rpm.take() {
            if c.pad.fan_mode.is_none() {
                c.pad.fan_mode = Some(if rpm > 0 { FanMode::Fixed } else { FanMode::Off });
            }
            if rpm > 0 {
                let p = [FixedPreset::Low, FixedPreset::Medium, FixedPreset::High]
                    .into_iter()
                    .find(|p| (p.band().0..=p.band().1).contains(&rpm))
                    .unwrap_or(FixedPreset::High);
                c.pad.fixed = p;
                c.pad.set_fixed_rpm(p, Some(rpm));
            }
        }
        if std::mem::take(&mut c.pad.off_with_display) {
            c.pad.off.display = true;
        }
        c
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(dir())?;
        let s = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path().with_extension("tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(tmp, path())
    }

    pub fn apply_blade(&self, d: &Blade) -> Vec<String> {
        let c = &self.blade;
        let mut errs = Vec::new();
        let mut e = |what: &str, r: crate::razer::Result<()>| {
            if let Err(x) = r {
                errs.push(format!("Blade {what}: {x}"));
            }
        };
        // Synapse leaves the laptop in driver mode when it exits; there the
        // Fn keys (volume, brightness, keyboard light) only report to it.
        e("device mode", d.set_normal_mode());
        if let Some(p) = self.perf(on_mains()) {
            e("mode", d.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan));
        }
        if let Some(t) = c.charge_limit {
            e("charge limit", d.set_charge_limit(c.charge_limit_enabled.unwrap_or(true), t));
        }
        if let Some(l) = &c.kbd_effect {
            e("lighting", d.set_kbd_effect(l));
        }
        if let Some(b) = self.kbd_level(on_mains()) {
            e("brightness", d.set_kbd_brightness(b));
        }
        errs
    }

    /// Keyboard brightness for the power source, if saved.
    pub fn kbd_level(&self, mains: bool) -> Option<u8> {
        *self.clone().kbd_level_slot(mains)
    }
    pub fn kbd_level_slot(&mut self, mains: bool) -> &mut Option<u8> {
        let b = &mut self.blade;
        if mains || b.light_linked || b.kbd_brightness_battery.is_none() {
            &mut b.kbd_brightness
        } else {
            &mut b.kbd_brightness_battery
        }
    }

    /// Performance settings for the current power source, if any were saved.
    pub fn perf(&self, mains: bool) -> Option<PerfCfg> {
        if mains {
            self.blade.ac
        } else {
            Some(self.blade.battery.unwrap_or_default().for_battery())
                .filter(|_| self.blade.battery.is_some() || self.blade.ac.is_some())
        }
    }

    pub fn apply_mouse(&self, d: &Dock) -> Vec<String> {
        let c = &self.mouse;
        let mut errs = Vec::new();
        let mut e = |what: &str, r: crate::razer::Result<()>| {
            if let Err(x) = r {
                errs.push(format!("Мышь {what}: {x}"));
            }
        };
        // Driver mode is left over when the program stopped while charging.
        e("device mode", d.mouse_normal_mode());
        if let Some((s, active)) = c.dpi_for_device() {
            e("DPI", d.set_dpi_stages(&s, active));
        }
        if let Some(hz) = c.poll_hz {
            e("polling", d.set_poll_rate(hz));
        }
        if let Some(s) = c.idle_s {
            e("idle", d.set_idle(s));
        }
        if let Some(p) = c.low_battery_pct {
            e("low battery", d.set_low_battery(p));
        }
        if let Some(on) = c.free_spin {
            e("wheel mode", d.set_free_spin(on));
        }
        if let Some(on) = c.scroll_accel {
            e("wheel acceleration", d.set_scroll_accel(on));
        }
        if let Some(on) = c.smart_reel {
            e("smart reel", d.set_smart_reel(on));
        }
        if c.calibration_set {
            let k = c.calibration;
            e("calibration", d.set_calibration(k.asymmetric, k.distance, k.lift_off, k.landing));
        }
        if let Some(l) = &c.effect {
            e("lighting", d.set_mouse_effect(l, c.brightness.unwrap_or(255)));
        } else if let Some(b) = c.brightness {
            e("brightness", d.set_mouse_brightness(b));
        }
        errs
    }

    pub fn apply_dock(&self, d: &Dock) -> Vec<String> {
        let r = match (&self.dock.effect, self.dock.brightness) {
            (Some(l), b) => d.set_dock_effect(l, b.unwrap_or(255)),
            (None, Some(b)) => d.set_dock_brightness(b),
            (None, None) => Ok(()),
        };
        r.err().map(|x| format!("Док lighting: {x}")).into_iter().collect()
    }

    pub fn apply_pad(&self, d: &CoolingPad) -> Vec<String> {
        let c = &self.pad;
        let mut errs = Vec::new();
        // Smart mode is driven by the tray's fan loop, not applied once.
        // Off = the pad keeps its own speed; Smart is the tray's fan loop.
        let fan = match c.mode() {
            Some(FanMode::Fixed) => d.set_fan(Some(c.fixed_rpm(c.fixed))),
            _ => Ok(()),
        };
        if let Err(x) = fan {
            errs.push(format!("Подставка fan: {x}"));
        }
        if let Some(l) = &c.effect {
            if let Err(x) = d.set_effect(l, c.brightness.unwrap_or(255)) {
                errs.push(format!("Подставка lighting: {x}"));
            }
        } else if let Some(Err(x)) = c.brightness.map(|b| d.set_brightness(b)) {
            errs.push(format!("Подставка brightness: {x}"));
        }
        errs
    }
}
