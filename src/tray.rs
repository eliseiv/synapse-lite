//! Resident tray process: applies saved settings, quick menu, battery tooltip.
//! One worker thread owns every device handle; the main thread only pumps
//! Win32 messages for the tray icon.
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use synapse_lite::config::{self, Config, GameCfg, LightsOff};
use synapse_lite::keys::KeysCfg;
use synapse_lite::devices::{Blade, CoolingPad, Dock, PowerMode};
use synapse_lite::lighting::Effect;
use synapse_lite::fan::{Controller, FanMode, FixedPreset, TempSource};
use synapse_lite::sensors::{Gpu, cpu_temp};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_APP,
};

use synapse_lite::display;

use crate::{autostart, system};

/// Device status / reconnect interval.
const POLL: Duration = Duration::from_secs(20);
/// Config check, fan curve and keyboard keep-alive interval.
const TICK: Duration = Duration::from_secs(2);
/// How long after start, wake-up or a power source change the laptop may
/// still switch its mode by itself.
const MODE_SETTLE: Duration = Duration::from_secs(20);
/// A longer gap between two passes means the laptop slept.
const SLEPT: Duration = Duration::from_secs(30);
/// While something is dark because of idling, notice input this fast.
const WAKE_TICK: Duration = Duration::from_millis(300);
const WM_WAKE: u32 = WM_APP + 1;

enum Cmd {
    SetMode(PowerMode),
    Reapply,
    Display(bool),
    /// Switched to mains (true) or battery.
    Source(bool),
    /// Sleep or shutdown: darken now, then acknowledge.
    Down(Sender<()>),
    Resume,
    /// Leaving: give every device its lighting back, then acknowledge.
    Quit(Sender<()>),
    /// A mouse button whose function the host carries out (code from the dock).
    MouseButton(u8),
    /// The mouse changed its DPI on its own (it reports the new value).
    MouseDpi(u16),
    /// A command from another program (`--cmd`, see ipc.rs); the answer goes back.
    External(String, Sender<String>),
}

#[derive(Default, Clone)]
struct Status {
    blade: bool,
    mode: Option<u8>,
    dock: bool,
    mouse: Option<(u8, bool)>,
    pad: bool,
    errors: Vec<String>,
}

enum Ev {
    Status(Status),
    /// Settings for the keyboard hook.
    Input(GameCfg, KeysCfg, Vec<synapse_lite::keys::MouseMap>),
    Menu(MenuEvent),
    Tray(TrayIconEvent),
}

fn wake(tid: u32) {
    unsafe { PostThreadMessageW(tid, WM_WAKE, 0, 0) };
}

/// The mouse reports some buttons to the host instead of acting on them
/// (USB capture of Synapse, 2026-12-17): on the dock's interface 1 it sends
/// `04 <code>` on press and `04 00` on release; Synapse then sends the command.
/// 0x52 DPI stage up, 0x53 DPI stage down, 0x54 scroll wheel mode.
/// When the mouse handles DPI itself it reports the new value instead
/// (`05 02 <X> <Y>`, big-endian), and the wheel mode as `05 39 <mode>`.
fn mouse_buttons(tx: Sender<Cmd>) {
    let mut buf = [0u8; 64];
    loop {
        let devs: Vec<hidapi::HidDevice> = hidapi::HidApi::new()
            .map(|api| {
                api.device_list()
                    .filter(|d| {
                        d.vendor_id() == synapse_lite::razer::VID_RAZER
                            && d.product_id() == synapse_lite::razer::PID_MOUSE_DOCK_PRO
                            && d.interface_number() == 1
                    })
                    .filter_map(|d| d.open_device(&api).ok())
                    .collect()
            })
            .unwrap_or_default();
        let log = std::env::var_os("SYNAPSE_LITE_LOG").is_some();
        if log {
            eprintln!("mouse buttons: {} handles", devs.len());
        }
        if devs.is_empty() {
            thread::sleep(Duration::from_secs(5));
            continue;
        }
        // Some collections refuse reads; only the dock going away ends the loop.
        let mut alive = vec![true; devs.len()];
        'read: loop {
            if !alive.contains(&true) {
                break 'read;
            }
            for (i, d) in devs.iter().enumerate() {
                if !alive[i] {
                    continue;
                }
                match d.read_timeout(&mut buf, 25) {
                    Ok(n) if n >= 2 && buf[0] == 0x04 && matches!(buf[1], 0x52..=0x54) => {
                        if log {
                            eprintln!("mouse button {:02X}", buf[1]);
                        }
                        if tx.send(Cmd::MouseButton(buf[1])).is_err() {
                            return;
                        }
                    }
                    // The mouse switched stage itself: 05 02 <X BE> <Y BE>.
                    Ok(n) if n >= 4 && buf[0] == 0x05 && buf[1] == 0x02 => {
                        let dpi = u16::from_be_bytes([buf[2], buf[3]]);
                        if log {
                            eprintln!("mouse dpi {dpi}");
                        }
                        if dpi > 0 && tx.send(Cmd::MouseDpi(dpi)).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {}
                    Err(_) => alive[i] = false,
                }
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
}

// ------------------------------------------------------------------ worker

struct Worker {
    api: Option<hidapi::HidApi>,
    blade: Option<Blade>,
    dock: Option<Dock>,
    pad: Option<CoolingPad>,
    mouse_applied: bool,
    cfg: Config,
    errors: Vec<String>,
    stamp: Option<SystemTime>,
    fan: Controller,
    gpu: Option<Gpu>,
    /// Brightness of each device before the tray turned it off.
    dimmed: Dimmed,
    display_on: bool,
    down: bool,
    quitting: bool,
    /// `lights off` from another program: every device dark until `lights on`.
    forced_dark: bool,
    /// Readings in a row with the pad's fan at 0 although a speed is set:
    /// the pad is switched off (it stays on USB).
    pad_zero: u8,
    /// Mode the laptop reported last.
    hw_mode: Option<PowerMode>,
    /// Keyboard brightness the laptop reported last; `None` after we changed it.
    kbd_level: Option<u8>,
    /// Until then another mode is the laptop's own reset (sleep, power source),
    /// not the user's choice: the saved one is set again.
    restore_until: Instant,
    /// Wall clock of the last pass, to notice that the laptop slept.
    last_pass: SystemTime,
    /// The mouse charges on the dock, with this battery level.
    charging: Option<u8>,
    /// Last DPI the mouse reported, to tell a stage change from a wake-up.
    last_dpi: Option<u16>,
    last_fan: Instant,
    ticks: u32,
    /// Host-drawn effects: settings out, which devices are dark.
    render: Sender<Config>,
    dark: std::sync::Arc<crate::render::Dark>,
}

/// Saved across a shutdown, so the next start can light the devices again.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Dimmed {
    blade: Option<u8>,
    mouse: Option<u8>,
    dock: Option<u8>,
    pad: Option<u8>,
}

fn dimmed_path() -> std::path::PathBuf {
    config::dir().join("dimmed.toml")
}

/// Does a DPI report of the mouse mean that the user switched the stage?
fn dpi_changed(known: Option<u16>, reported: u16) -> bool {
    known.is_some_and(|k| k != reported)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ModeAction {
    Keep,
    /// Set the saved mode again.
    Restore,
    /// The user switched on the laptop (Fn keys): save the new value.
    Adopt,
}

/// Saved value against the laptop's: for the performance mode and the
/// keyboard brightness, which the laptop resets when it hibernates.
fn mode_action<T: PartialEq + Copy>(saved: Option<T>, before: Option<T>, now: T, restoring: bool) -> ModeAction {
    match saved {
        Some(s) if s != now && restoring => ModeAction::Restore,
        Some(s) if s != now && before.is_some_and(|b| b != now) => ModeAction::Adopt,
        _ => ModeAction::Keep,
    }
}

fn want_dark(off: &LightsOff, down: bool, display_on: bool, idle_ms: u64) -> bool {
    (down && off.shutdown)
        || (!display_on && off.display)
        || (off.idle && idle_ms >= off.idle_min.max(1) as u64 * 60_000)
}

impl Worker {
    fn new(render: Sender<Config>, dark: std::sync::Arc<crate::render::Dark>) -> Self {
        Worker {
            api: hidapi::HidApi::new().ok(),
            blade: None,
            dock: None,
            pad: None,
            mouse_applied: false,
            cfg: Config::load(),
            errors: vec![],
            stamp: None,
            fan: Controller::default(),
            gpu: None,
            dimmed: std::fs::read_to_string(dimmed_path())
                .ok()
                .and_then(|s| toml::from_str(&s).ok())
                .unwrap_or_default(),
            display_on: true,
            down: false,
            quitting: false,
            forced_dark: false,
            pad_zero: 0,
            hw_mode: None,
            kbd_level: None,
            restore_until: Instant::now() + MODE_SETTLE,
            last_pass: SystemTime::now(),
            charging: None,
            last_dpi: None,
            last_fan: Instant::now() - TICK,
            ticks: 0,
            render,
            dark,
        }
    }

    /// Open devices that are missing; apply saved settings to newly found ones.
    fn connect(&mut self) {
        if self.blade.is_some() && self.dock.is_some() && self.pad.is_some() {
            return;
        }
        let Some(api) = self.api.as_mut() else { return };
        let _ = api.refresh_devices();
        let had = (self.blade.is_some(), self.dock.is_some(), self.pad.is_some());
        self.cfg = Config::load(); // the settings window may have changed it
        let api = &*api;
        if self.blade.is_none() {
            if let Some(d) = Blade::open(api) {
                self.errors.extend(self.cfg.apply_blade(&d));
                self.blade = Some(d);
                self.restore_until = Instant::now() + MODE_SETTLE;
            }
        }
        if self.dock.is_none() {
            if let Some(d) = Dock::open(api) {
                self.errors.extend(self.cfg.apply_dock(&d));
                self.mouse_applied = false;
                self.dock = Some(d);
            }
        }
        if self.pad.is_none() {
            if let Some(d) = CoolingPad::open(api) {
                self.errors.extend(self.cfg.apply_pad(&d));
                self.pad = Some(d);
            }
        }
        if had != (self.blade.is_some(), self.dock.is_some(), self.pad.is_some()) {
            self.keep_dark("reconnected");
        }
    }

    /// Dark again after something wrote the saved brightness to devices that
    /// are meant to be dark. USB devices reconnect on the way from standby to
    /// hibernation; the dock keeps its own power there, so whatever it was
    /// told last is what it shows until the laptop wakes.
    fn keep_dark(&self, why: &str) {
        let d = &self.dimmed;
        if *d == Dimmed::default() {
            return;
        }
        if let (Some(b), Some(_)) = (&self.blade, d.blade) {
            let _ = b.set_kbd_brightness(0);
        }
        if let (Some(k), Some(_)) = (&self.dock, d.dock) {
            let r = k.set_dock_brightness(0);
            system::power_log(&format!("{why}: dock dark {r:?}, reads {:?}", k.dock_brightness()));
        }
        if let (Some(k), Some(_)) = (&self.dock, d.mouse) {
            if matches!(k.linked_mouse(), Ok(Some(_))) {
                let _ = k.set_mouse_brightness(0);
            }
        }
        if let (Some(p), Some(_)) = (&self.pad, d.pad) {
            let _ = p.set_brightness(0);
        }
    }

    /// The host sets the pad's speed (500 rpm or more), yet its fan stands still.
    fn pad_off(&self) -> bool {
        self.pad_zero >= 3
    }

    /// Keep the saved performance mode and the laptop's real one together:
    /// hibernation may reset the laptop's mode, FN + P changes it without us.
    fn watch_mode(&mut self) {
        let slept = self.last_pass.elapsed().is_ok_and(|d| d > SLEPT);
        self.last_pass = SystemTime::now();
        if slept {
            self.restore_until = Instant::now() + MODE_SETTLE;
        }
        let Some(b) = &self.blade else { return };
        let Ok(now) = b.mode() else { return };
        let before = self.hw_mode.replace(now);
        let fresh = Config::load();
        let mains = config::on_mains();
        let saved = fresh.perf(mains);
        let restoring = Instant::now() < self.restore_until;
        let act = mode_action(saved.map(|p| p.mode), before, now, restoring);
        if before != Some(now) || act != ModeAction::Keep {
            system::power_log(&format!(
                "laptop mode {} (was {}, saved {}): {act:?}",
                now.name(),
                before.map_or("?", |m| m.name()),
                saved.map_or("none", |p| p.mode.name()),
            ));
        }
        match (act, saved) {
            (ModeAction::Restore, Some(p)) => {
                match b.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan) {
                    Ok(()) => self.hw_mode = Some(p.mode),
                    Err(e) => self.errors.push(format!("Режим: {e}")),
                }
            }
            // On battery there is only Balanced to save, as in Synapse.
            (ModeAction::Adopt, Some(mut p)) if mains => {
                p.mode = now;
                self.cfg = fresh;
                self.cfg.blade.ac = Some(p);
                let _ = self.cfg.save();
            }
            _ => {}
        }
    }

    /// Mouse on the dock: mouse and dock show the battery level like Synapse,
    /// afterwards their own lighting again.
    fn watch_charging(&mut self) {
        let Some(d) = &self.dock else { return };
        let now = match d.linked_mouse() {
            Ok(Some(_)) => match d.mouse_battery() {
                Ok((pct, on)) => {
                    // For trying the effect without a flat battery.
                    let fake = std::env::var("SYNAPSE_LITE_FAKE_BATTERY").ok().and_then(|v| v.parse().ok());
                    on.then_some(fake.unwrap_or(pct))
                }
                Err(_) => return, // asleep for a moment
            },
            Ok(None) => None,
            Err(_) => return,
        };
        self.set_charging(now);
    }

    fn set_charging(&mut self, now: Option<u8>) {
        let Some(d) = &self.dock else { return };
        if now.is_some() {
            if let Err(e) = d.host_lighting() {
                self.errors.push(format!("Подсветка при зарядке: {e}"));
            }
        }
        let before = std::mem::replace(&mut self.charging, now);
        if before == now {
            return;
        }
        self.dark.charging.store(now.map_or(0, |p| p + 1), std::sync::atomic::Ordering::Relaxed);
        if now.is_none() {
            // The rendering thread may be in the middle of a frame.
            let _ = self.render.send(self.cfg.clone());
            thread::sleep(Duration::from_millis(150));
            // Nothing chosen in our settings: the effects stored in the devices.
            let mut cfg = self.cfg.clone();
            cfg.mouse.effect = cfg.mouse.effect.or_else(|| d.mouse_effect().ok().flatten());
            cfg.dock.effect = cfg.dock.effect.or_else(|| d.dock_effect().ok().flatten());
            self.errors.extend(cfg.apply_dock(d));
            self.errors.extend(cfg.apply_mouse(d));
            self.keep_dark("mouse taken off the dock");
        }
        if before.is_some() != now.is_some() {
            system::power_log(&format!("mouse charging {before:?} -> {now:?}"));
        }
        let _ = self.render.send(self.cfg.clone());
    }

    /// The same for the keyboard brightness: 0 («ЯРКОСТЬ» off) must survive
    /// hibernation, the Fn brightness keys change the saved value.
    fn watch_brightness(&mut self) {
        let Some(b) = &self.blade else { return };
        if self.dimmed.blade.is_some() {
            self.kbd_level = None;
            return;
        }
        let Ok(now) = b.kbd_brightness() else { return };
        let before = self.kbd_level.replace(now);
        let mut fresh = Config::load();
        let mains = config::on_mains();
        let saved = fresh.kbd_level(mains);
        let restoring = before.is_none() || Instant::now() < self.restore_until;
        let act = mode_action(saved, before, now, restoring);
        if act != ModeAction::Keep {
            system::power_log(&format!("keyboard brightness {now} (was {before:?}, saved {saved:?}): {act:?}"));
        }
        match (act, saved) {
            (ModeAction::Restore, Some(v)) => {
                if b.set_kbd_brightness(v).is_ok() {
                    self.kbd_level = Some(v);
                }
            }
            (ModeAction::Adopt, _) => {
                *fresh.kbd_level_slot(mains) = Some(now);
                self.cfg = fresh;
                let _ = self.cfg.save();
            }
            _ => {}
        }
    }

    fn watch_pad(&mut self) {
        let host = matches!(self.cfg.pad.mode(), Some(FanMode::Fixed | FanMode::Smart));
        match &self.pad {
            Some(p) if host => match p.fan_speed() {
                Ok(0) => self.pad_zero = self.pad_zero.saturating_add(1),
                Ok(_) => self.pad_zero = 0,
                Err(_) => {}
            },
            _ => self.pad_zero = 0,
        }
        if self.pad_zero > 0 {
            self.fan.resend(); // it starts with its own speed once switched on
        }
    }

    fn status(&mut self) -> Status {
        let mut s = Status::default();
        if let Some(b) = &self.blade {
            match b.state() {
                Ok(st) => {
                    s.blade = true;
                    s.mode = Some(st.mode);
                }
                Err(_) => self.blade = None, // unplugged / gone: reconnect next poll
            }
        }
        if let Some(d) = &self.dock {
            match d.linked_mouse() {
                Ok(linked) => {
                    s.dock = true;
                    if linked.is_some() {
                        if !self.mouse_applied {
                            self.errors.extend(self.cfg.apply_mouse(d));
                            self.mouse_applied = true;
                            if self.dimmed.mouse.is_some() {
                                let _ = d.set_mouse_brightness(0);
                            }
                        }
                        s.mouse = d.mouse_battery().ok();
                        // Only while unknown: later reads could overtake the
                        // report of a button press and swallow its notice.
                        if self.last_dpi.is_none() {
                            self.last_dpi = d.mouse_dpi().ok();
                        }
                    }
                }
                Err(_) => self.dock = None,
            }
        }
        if let Some(p) = &self.pad {
            match p.brightness() {
                Ok(_) => s.pad = !self.pad_off(),
                Err(_) => self.pad = None,
            }
        }
        s.errors = std::mem::take(&mut self.errors);
        s
    }

    /// Pick up edits made by the settings window (it applies them to the
    /// devices itself; only the background features live here).
    fn watch_config(&mut self, tx: &Sender<Ev>, main_tid: u32) {
        let stamp = std::fs::metadata(config::path()).and_then(|m| m.modified()).ok();
        if stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        let new = Config::load();
        if new.pad != self.cfg.pad {
            self.fan = Controller::default();
        }
        let _ = tx.send(Ev::Input(new.game, new.blade.keys.clone(), new.mouse.remap.clone()));
        let _ = self.render.send(new.clone());
        wake(main_tid);
        self.cfg = new;
    }

    /// One step of the smart fan curve.
    /// A command from another program (see ipc.rs for the list).
    fn external(&mut self, line: &str) -> Result<String, String> {
        let words: Vec<String> = line.split_whitespace().map(|w| w.to_lowercase()).collect();
        let arg = words.get(1).map(String::as_str).unwrap_or("");
        let num = |lo: u16, hi: u16| -> Result<u16, String> {
            arg.parse::<u16>().ok().filter(|v| (lo..=hi).contains(v)).ok_or(format!("expected a number {lo}-{hi}, got «{arg}»"))
        };
        // Settings the window shows too are saved, then applied like a reload.
        self.cfg = Config::load();
        match words.first().map(String::as_str).unwrap_or("") {
            "lights" => match arg {
                "off" => {
                    self.forced_dark = true;
                    self.reconcile();
                    Ok("lights off".into())
                }
                "on" => {
                    self.forced_dark = false;
                    self.reconcile();
                    Ok("lights on".into())
                }
                _ => {
                    let pct = num(0, 100)?;
                    let v = ((pct as u32 * 255 + 50) / 100) as u8;
                    self.forced_dark = false;
                    self.reconcile();
                    let c = &mut self.cfg;
                    c.blade.kbd_brightness = Some(v);
                    c.blade.kbd_brightness_battery = Some(v);
                    c.mouse.brightness = Some(v);
                    c.dock.brightness = Some(v);
                    c.pad.brightness = Some(v);
                    self.cfg.save().map_err(|e| format!("config: {e}"))?;
                    let mut errs = Vec::new();
                    if let Some(b) = &self.blade {
                        if let Err(e) = b.set_kbd_brightness(v) {
                            errs.push(format!("laptop: {e}"));
                        }
                    }
                    if let Some(d) = &self.dock {
                        if let Err(e) = d.set_dock_brightness(v) {
                            errs.push(format!("dock: {e}"));
                        }
                        if let Err(e) = d.set_mouse_brightness(v) {
                            errs.push(format!("mouse: {e}"));
                        }
                    }
                    if let Some(p) = &self.pad {
                        if let Err(e) = p.set_brightness(v) {
                            errs.push(format!("pad: {e}"));
                        }
                    }
                    if errs.is_empty() { Ok(format!("lights {pct}")) } else { Err(errs.join("; ")) }
                }
            },
            "pad-fan" => {
                let rpm = num(synapse_lite::devices::PAD_FAN_MIN, synapse_lite::devices::PAD_FAN_MAX)?;
                let p = &mut self.cfg.pad;
                // The fixed preset whose range holds the speed.
                let preset = [FixedPreset::Low, FixedPreset::Medium, FixedPreset::High]
                    .into_iter()
                    .find(|f| {
                        let (lo, hi, _) = f.band();
                        (lo..=hi).contains(&rpm)
                    })
                    .unwrap_or(FixedPreset::High);
                p.fan_mode = Some(FanMode::Fixed);
                p.fixed = preset;
                p.set_fixed_rpm(preset, Some(rpm));
                self.pad_now()?;
                Ok(format!("pad-fan {rpm}"))
            }
            "pad-fixed" => {
                let preset = match arg {
                    "low" => FixedPreset::Low,
                    "medium" => FixedPreset::Medium,
                    "high" => FixedPreset::High,
                    _ => return Err(format!("expected low|medium|high, got «{arg}»")),
                };
                self.cfg.pad.fan_mode = Some(FanMode::Fixed);
                self.cfg.pad.fixed = preset;
                self.pad_now()?;
                Ok(format!("pad-fixed {arg} ({} rpm)", self.cfg.pad.fixed_rpm(preset)))
            }
            "pad-preset" => {
                self.cfg.pad.preset = match arg {
                    "quiet" => synapse_lite::fan::Preset::Quiet,
                    "balanced" => synapse_lite::fan::Preset::Balanced,
                    "performance" => synapse_lite::fan::Preset::Performance,
                    _ => return Err(format!("expected quiet|balanced|performance, got «{arg}»")),
                };
                self.cfg.pad.fan_mode = Some(FanMode::Smart);
                self.fan = Controller::default();
                self.pad_now()?;
                Ok(format!("pad-preset {arg}"))
            }
            "pad-off" => {
                self.cfg.pad.fan_mode = Some(FanMode::Off);
                self.cfg.save().map_err(|e| format!("config: {e}"))?;
                Ok("pad-off (the pad's own button sets the speed)".into())
            }
            "perf" => {
                let mode = match arg {
                    "silent" | "quiet" => PowerMode::Silent,
                    "balanced" => PowerMode::Balanced,
                    "turbo" => PowerMode::Turbo,
                    "custom" => PowerMode::Custom,
                    _ => return Err(format!("expected silent|balanced|turbo|custom, got «{arg}»")),
                };
                self.edit_profile(|p| p.mode = mode)?;
                Ok(format!("perf {arg}"))
            }
            "blade-fan" => {
                use synapse_lite::devices::{BLADE_FAN_MAX, BLADE_FAN_MIN};
                let fan = match arg {
                    "auto" => None,
                    "max" => Some(BLADE_FAN_MAX),
                    _ => Some(num(BLADE_FAN_MIN, BLADE_FAN_MAX)?),
                };
                let mut bad = false;
                self.edit_profile(|p| {
                    let f = match p.mode {
                        PowerMode::Balanced => &mut p.balanced,
                        PowerMode::Turbo => &mut p.turbo,
                        _ => {
                            bad = true;
                            return;
                        }
                    };
                    f.manual = fan.is_some();
                    if let Some(r) = fan {
                        f.rpm = r;
                    }
                })?;
                if bad {
                    return Err("laptop fan speed can be set in balanced or turbo mode only (as in Synapse)".into());
                }
                Ok(format!("blade-fan {}", fan.map_or("auto".to_string(), |r| r.to_string())))
            }
            "status" => Ok(self.status_line()),
            "" | "help" => Ok(crate::ipc::HELP.into()),
            other => Err(format!("unknown command «{other}»; {}", crate::ipc::HELP)),
        }
    }

    /// Save the pad settings and apply them now (the fan loop keeps them).
    fn pad_now(&mut self) -> Result<(), String> {
        self.cfg.save().map_err(|e| format!("config: {e}"))?;
        let Some(p) = &self.pad else { return Err("cooling pad not connected".into()) };
        if self.pad_off() {
            return Err("cooling pad is switched off (setting saved)".into());
        }
        if self.cfg.pad.mode() == Some(FanMode::Fixed) {
            p.set_fan(Some(self.cfg.pad.fixed_rpm(self.cfg.pad.fixed))).map_err(|e| format!("pad: {e}"))?;
        } else {
            self.fan_tick();
        }
        Ok(())
    }

    /// Change the laptop profile of the current power source, save, apply.
    fn edit_profile(&mut self, f: impl FnOnce(&mut synapse_lite::config::PerfCfg)) -> Result<(), String> {
        let mains = config::on_mains();
        let b = &mut self.cfg.blade;
        let slot = if mains { &mut b.ac } else { &mut b.battery };
        let mut p = slot.unwrap_or_default();
        f(&mut p);
        *slot = Some(p);
        self.cfg.save().map_err(|e| format!("config: {e}"))?;
        let Some(d) = &self.blade else { return Err("laptop control interface not found".into()) };
        d.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan).map_err(|e| format!("laptop: {e}"))
    }

    /// One line for `status`: key=value pairs.
    fn status_line(&self) -> String {
        let p = &self.cfg.pad;
        let mode = |m: Option<FanMode>| match m {
            Some(FanMode::Fixed) => format!("fixed:{}", p.fixed_rpm(p.fixed)),
            Some(FanMode::Smart) => format!("smart:{:?}", p.preset).to_lowercase(),
            _ => "off".into(),
        };
        // The laptop's real mode, not the saved one.
        let perf = self.blade.as_ref().and_then(|b| b.mode().ok()).map_or("?", |m| m.name());
        let mouse = self.dock.as_ref().and_then(|d| d.mouse_battery().ok());
        format!(
            "lights={} pad={} perf={} laptop={} dock={} pad_connected={} mouse_battery={}",
            if self.forced_dark { "off" } else { "on" },
            mode(p.mode()),
            perf,
            self.blade.is_some(),
            self.dock.is_some(),
            self.pad.is_some() && !self.pad_off(),
            mouse.map_or("?".into(), |(b, c)| format!("{b}{}", if c { "+charging" } else { "" })),
        )
    }

    /// The mouse switched DPI stage itself: show Synapse's notice and keep
    /// the saved active stage in step.
    fn mouse_dpi(&mut self, dpi: u16) {
        // The mouse also reports its DPI when it wakes up or reconnects: only
        // a different value is a stage change. While nothing is known yet
        // (the mouse slept since the tray started) the report is a wake-up.
        let known = self.last_dpi.replace(dpi);
        let changed = dpi_changed(known, dpi);
        system::power_log(&format!("mouse reports DPI {dpi}, known {known:?}, notice {changed}"));
        if !changed {
            return;
        }
        crate::osd::show(dpi, true);
        let m = &mut self.cfg.mouse;
        if let Some(i) = m.stages.as_ref().and_then(|s| s.iter().position(|st| st.x == dpi)) {
            if m.active != Some(i) {
                m.active = Some(i);
                let _ = self.cfg.save();
            }
        }
    }

    /// Carry out a mouse button reported by the dock (see `mouse_buttons`).
    fn mouse_button(&mut self, code: u8) {
        if std::env::var_os("SYNAPSE_LITE_LOG").is_some() {
            eprintln!("mouse button {code:02X}: dock open {}", self.dock.is_some());
        }
        let Some(d) = &self.dock else { return };
        let m = &mut self.cfg.mouse;
        match code {
            0x54 => {
                let on = !m.free_spin.unwrap_or(false);
                if d.set_free_spin(on).is_ok() {
                    m.free_spin = Some(on);
                    let _ = self.cfg.save();
                }
            }
            0x52 | 0x53 => {
                let up = code == 0x52;
                if let Some(stages) = m.stages.clone() {
                    // Next or previous enabled stage, round the end.
                    let n = stages.len();
                    let cur = m.active.unwrap_or(0).min(n.saturating_sub(1));
                    let on = |i: usize| !m.stages_on.unwrap_or(true) || stages[i].on;
                    let next = (1..=n)
                        .map(|k| if up { (cur + k) % n } else { (cur + n * 2 - k) % n })
                        .find(|&i| on(i))
                        .unwrap_or(cur);
                    m.active = Some(next);
                    if let Some((s, a)) = m.dpi_for_device() {
                        if d.set_dpi_stages(&s, a).is_ok() {
                            self.last_dpi = Some(s[a as usize - 1].0);
                            crate::osd::show(s[a as usize - 1].0, up);
                            let _ = self.cfg.save();
                        }
                    }
                } else if let Ok(st) = d.mouse_state() {
                    let n = st.stages.len().max(1) as u8;
                    let a = if up { st.active_stage % n + 1 } else { (st.active_stage + n - 2) % n + 1 };
                    if d.set_dpi_stages(&st.stages, a).is_ok() {
                        if let Some(&(x, _)) = st.stages.get(a as usize - 1) {
                            self.last_dpi = Some(x);
                            crate::osd::show(x, up);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn fan_tick(&mut self) {
        let c = &self.cfg.pad;
        // A fixed speed is repeated: after a replug or a hang the pad falls
        // back to its own speed. A failing pad is opened again.
        if let (Some(pad), Some(FanMode::Fixed)) = (&self.pad, c.mode()) {
            self.gpu = None;
            if pad.set_fan(Some(c.fixed_rpm(c.fixed))).is_err() {
                self.pad = None;
            }
            return;
        }
        let (Some(pad), Some(FanMode::Smart)) = (&self.pad, c.mode()) else {
            self.gpu = None; // polling would keep the discrete GPU awake
            return;
        };
        let cpu = (c.source == TempSource::Cpu).then(cpu_temp).flatten();
        let temp = if cpu.is_some() {
            self.gpu = None;
            cpu
        } else {
            if self.gpu.is_none() {
                self.gpu = Gpu::new();
            }
            self.gpu.as_ref().and_then(|g| g.read().temp)
        };
        // The curve of the chip actually measured.
        let src = if cpu.is_some() { TempSource::Cpu } else { TempSource::Gpu };
        if let Some(rpm) = self.fan.update(&c.curve(c.preset, src), temp) {
            let r = pad.set_fan(Some(rpm));
            if std::env::var_os("SYNAPSE_LITE_LOG").is_some() {
                eprintln!("fan: temp={temp:?} rpm={rpm} result={r:?}");
            }
            match r {
                Ok(()) => self.fan.confirm(rpm),
                Err(e) => {
                    self.errors.push(format!("Подставка: {e}"));
                    self.pad = None; // opened again on the next pass
                }
            }
        }
    }

    /// Turn lighting off or back on according to display, idle and power state.
    fn reconcile(&mut self) {
        let idle = system::idle_ms() as u64;
        let (down, disp) = (self.down, self.display_on);
        let forced = self.forced_dark;
        let want = |o: &LightsOff| !self.quitting && (forced || want_dark(o, down, disp, idle));
        let bc = &self.cfg.blade;
        let mains = config::on_mains();
        let blade_off = if mains || bc.light_linked { &bc.off } else { &bc.off_battery };
        let low = !mains && bc.low_battery && display::battery_percent() < bc.low_battery_pct.unwrap_or(20);
        let w = (
            want(blade_off) || (low && !self.quitting),
            want(&self.cfg.mouse.off),
            want(&self.cfg.dock.off),
            want(&self.cfg.pad.off),
        );
        let before = self.dimmed;

        if let Some(b) = &self.blade {
            let painted = self.cfg.blade.kbd_effect.filter(|l| matches!(l, Effect::Static(_)));
            match (w.0, self.dimmed.blade) {
                (true, None) => {
                    if let Ok(level) = b.kbd_brightness() {
                        // Custom frames follow the brightness command.
                        if b.set_kbd_brightness(0).is_ok() {
                            self.dimmed.blade = Some(level);
                        }
                    }
                }
                (false, Some(level)) => {
                    // The setting may have changed in the dark (power source, window).
                    let level = self.cfg.kbd_level(mains).unwrap_or(level);
                    let lamps = painted.map_or(Ok(()), |l| b.set_kbd_effect(&l));
                    if b.set_kbd_brightness(level).and(lamps).is_ok() {
                        self.dimmed.blade = None;
                    }
                }
                _ => {}
            }
        }
        if let Some(d) = &self.dock {
            match (w.2, self.dimmed.dock) {
                (true, None) => {
                    if let Ok(level) = d.dock_brightness() {
                        if d.set_dock_brightness(0).is_ok() {
                            self.dimmed.dock = Some(level);
                        }
                    }
                }
                (false, Some(level)) => {
                    if d.set_dock_brightness(level).is_ok() {
                        self.dimmed.dock = None;
                    }
                }
                _ => {}
            }
            // The mouse is reachable only while linked; otherwise try again later.
            if w.1 != self.dimmed.mouse.is_some() && matches!(d.linked_mouse(), Ok(Some(_))) {
                match self.dimmed.mouse {
                    None => {
                        if let Ok(level) = d.mouse_brightness() {
                            if d.set_mouse_brightness(0).is_ok() {
                                self.dimmed.mouse = Some(level);
                            }
                        }
                    }
                    Some(level) => {
                        if d.set_mouse_brightness(level).is_ok() {
                            self.dimmed.mouse = None;
                        }
                    }
                }
            }
        }
        if let Some(p) = &self.pad {
            match (w.3, self.dimmed.pad) {
                (true, None) => {
                    if let Ok(level) = p.brightness() {
                        if p.set_brightness(0).is_ok() {
                            self.dimmed.pad = Some(level);
                        }
                    }
                }
                (false, Some(level)) => {
                    if p.set_brightness(level).is_ok() {
                        self.dimmed.pad = None;
                    }
                }
                _ => {}
            }
        }

        if self.dimmed != before {
            self.save_dimmed();
        }
        use std::sync::atomic::Ordering::Relaxed;
        self.dark.keyboard.store(self.dimmed.blade.is_some(), Relaxed);
        self.dark.mouse.store(self.dimmed.mouse.is_some(), Relaxed);
        self.dark.dock.store(self.dimmed.dock.is_some(), Relaxed);
        self.dark.pad.store(self.dimmed.pad.is_some(), Relaxed);
    }

    fn save_dimmed(&self) {
        if self.dimmed == Dimmed::default() {
            let _ = std::fs::remove_file(dimmed_path());
        } else if let Ok(s) = toml::to_string(&self.dimmed) {
            let _ = std::fs::create_dir_all(config::dir());
            let _ = std::fs::write(dimmed_path(), s);
        }
    }

    /// Mains plugged in or pulled: performance profile and panel refresh rate.
    fn power_source(&mut self, mains: bool) {
        self.cfg = Config::load();
        if let (Some(b), Some(p)) = (&self.blade, self.cfg.perf(mains)) {
            if let Err(e) = b.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan) {
                self.errors.push(format!("Режим: {e}"));
            }
        }
        // Keyboard brightness «От сети» / «От батареи».
        if let (Some(b), Some(level), None) = (&self.blade, self.cfg.kbd_level(mains), self.dimmed.blade) {
            let _ = b.set_kbd_brightness(level);
            self.kbd_level = None;
        }
        if !self.cfg.blade.battery_60hz {
            return;
        }
        let Some(panel) = display::panel() else { return };
        if mains {
            if let Some(hz) = self.cfg.blade.ac_refresh.take() {
                let _ = panel.set_hz(hz);
                let _ = self.cfg.save();
            }
        } else if let Some(hz) = panel.battery_hz().filter(|hz| *hz != panel.hz) {
            if panel.set_hz(hz).is_ok() {
                self.cfg.blade.ac_refresh = Some(panel.hz);
                let _ = self.cfg.save();
            }
        }
    }

    /// «Разрешить системе полностью зарядиться один раз»: the limit was turned
    /// off; turn it back on once the battery is full.
    fn full_charge_check(&mut self) {
        let c = &self.cfg.blade;
        let Some(b) = &self.blade else { return };
        if !c.full_charge_once || display::battery_percent() < 100 {
            return;
        }
        let limit = c.charge_limit.unwrap_or(80);
        if b.set_charge_limit(true, limit).is_ok() {
            self.cfg = Config::load();
            self.cfg.blade.full_charge_once = false;
            self.cfg.blade.charge_limit_enabled = Some(true);
            let _ = self.cfg.save();
        }
    }

    fn display(&mut self, on: bool) {
        self.display_on = on;
        // The keyboard may take lamp control back during sleep.
        let painted = self.cfg.blade.kbd_effect.filter(|l| matches!(l, Effect::Static(_)));
        if let (true, Some(b), Some(l), None) = (on, &self.blade, painted, self.dimmed.blade) {
            if let Err(e) = b.set_kbd_effect(&l) {
                self.errors.push(format!("Подсветка клавиатуры: {e}"));
            }
        }
        self.reconcile();
    }

    fn run(mut self, rx: Receiver<Cmd>, tx: Sender<Ev>, main_tid: u32) {
        let mut next_poll = Instant::now();
        loop {
            self.watch_config(&tx, main_tid);
            if Instant::now() >= next_poll {
                next_poll = Instant::now() + POLL;
                self.connect();
                self.full_charge_check();
                self.fan.resend(); // the pad may have been reset or overridden
                let _ = tx.send(Ev::Status(self.status()));
                wake(main_tid);
            }
            if self.last_fan.elapsed() >= TICK {
                self.last_fan = Instant::now();
                self.fan_tick();
                self.watch_pad();
                let before = self.hw_mode;
                self.watch_mode();
                if self.hw_mode != before {
                    next_poll = Instant::now(); // tray menu
                }
                self.watch_brightness();
                if self.ticks % 2 == 1 {
                    self.watch_charging();
                }
                if let Some(b) = &self.blade {
                    let _ = b.keep_alive();
                    // Painted frames fade after a key press; Synapse repeats
                    // them every 5 s.
                    self.ticks = self.ticks.wrapping_add(1);
                    if let (0, Some(e), None) = (self.ticks % 2, self.cfg.blade.kbd_effect, self.dimmed.blade) {
                        let _ = b.hold_effect(&e);
                    }
                }
            }
            self.reconcile();
            let idling = self.dimmed != Dimmed::default() && self.display_on && !self.down;
            match rx.recv_timeout(if idling { WAKE_TICK } else { TICK }) {
                Ok(Cmd::SetMode(m)) => {
                    next_poll = Instant::now();
                    self.cfg = Config::load();
                    // The tray menu changes the mains profile (battery has only Balanced).
                    let mut p = self.cfg.blade.ac.unwrap_or_default();
                    p.mode = m;
                    self.cfg.blade.ac = Some(p);
                    let _ = self.cfg.save();
                    if config::on_mains() {
                        if let Some(b) = &self.blade {
                            if let Err(e) = b.set_profile(p.mode, p.cpu, p.gpu, p.fan(), p.max_fan) {
                                self.errors.push(format!("Режим: {e}"));
                            }
                        }
                    }
                }
                Ok(Cmd::Source(mains)) => {
                    self.restore_until = Instant::now() + MODE_SETTLE;
                    self.power_source(mains);
                }
                Ok(Cmd::Reapply) => {
                    next_poll = Instant::now();
                    self.cfg = Config::load();
                    if let Some(d) = &self.blade {
                        self.errors.extend(self.cfg.apply_blade(d));
                    }
                    if let Some(d) = &self.dock {
                        self.errors.extend(self.cfg.apply_dock(d));
                        self.mouse_applied = false;
                    }
                    if let Some(d) = &self.pad {
                        self.errors.extend(self.cfg.apply_pad(d));
                    }
                    self.keep_dark("settings applied");
                }
                Ok(Cmd::Display(on)) => {
                    system::power_log(if on { "display on" } else { "display off" });
                    self.display(on);
                }
                Ok(Cmd::Down(ack)) => {
                    self.down = true;
                    self.reconcile();
                    self.keep_dark("sleep or shutdown");
                    let _ = ack.send(());
                }
                Ok(Cmd::MouseButton(code)) => self.mouse_button(code),
                Ok(Cmd::MouseDpi(dpi)) => self.mouse_dpi(dpi),
                Ok(Cmd::External(line, reply)) => {
                    let r = self.external(&line);
                    let _ = reply.send(match r {
                        Ok(s) => format!("ok {s}"),
                        Err(e) => format!("error {e}"),
                    });
                    next_poll = Instant::now();
                }
                Ok(Cmd::Resume) => {
                    system::power_log("resume");
                    self.down = false;
                    self.restore_until = Instant::now() + MODE_SETTLE;
                    next_poll = Instant::now(); // devices may have been reset
                }
                Ok(Cmd::Quit(ack)) => {
                    self.quitting = true;
                    self.set_charging(None);
                    self.reconcile();
                    let _ = ack.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

// --------------------------------------------------------------------- UI

/// Same picture as the window and the exe (assets/icon.png).
fn icon() -> tray_icon::Icon {
    let (rgba, w, h) = crate::icon_rgba(32);
    tray_icon::Icon::from_rgba(rgba, w, h).expect("icon")
}

struct Menus {
    modes: Vec<(PowerMode, CheckMenuItem)>,
    mouse: MenuItem,
    settings: MenuItem,
    reapply: MenuItem,
    autostart: CheckMenuItem,
    quit: MenuItem,
}

fn build_menu() -> (Menu, Menus) {
    let menu = Menu::new();
    let power = Submenu::new("Режим ноутбука", true);
    let modes: Vec<_> = PowerMode::ALL
        .iter()
        .filter(|m| **m != PowerMode::Custom)
        .map(|&m| (m, CheckMenuItem::new(m.label(), true, false, None)))
        .collect();
    for (_, item) in &modes {
        power.append(item).unwrap();
    }
    let m = Menus {
        modes,
        mouse: MenuItem::new("Мышь: нет связи", false, None),
        settings: MenuItem::new("Настройки…", true, None),
        reapply: MenuItem::new("Применить настройки заново", true, None),
        autostart: CheckMenuItem::new("Запускать с Windows", true, autostart::is_enabled(), None),
        quit: MenuItem::new("Выход", true, None),
    };
    menu.append_items(&[
        &m.settings,
        &PredefinedMenuItem::separator(),
        &power,
        &m.mouse,
        &PredefinedMenuItem::separator(),
        &m.reapply,
        &m.autostart,
        &PredefinedMenuItem::separator(),
        &m.quit,
    ])
    .unwrap();
    (menu, m)
}

fn update_ui(tray: &TrayIcon, m: &Menus, s: &Status) {
    for (mode, item) in &m.modes {
        item.set_checked(s.mode == Some(*mode as u8));
        item.set_enabled(s.blade);
    }
    let mouse = match s.mouse {
        Some((pct, true)) => format!("Мышь: {pct}% (заряжается)"),
        Some((pct, false)) => format!("Мышь: {pct}%"),
        None if s.dock => "Мышь: спит / нет связи".into(),
        None => "Док не подключён".into(),
    };
    m.mouse.set_text(&mouse);
    let mode = s
        .mode
        .map(|v| PowerMode::from_u8(v).label())
        .unwrap_or("ноутбук не найден");
    let mut tip = format!("Synapse Lite\nРежим: {mode}\n{mouse}");
    if let Some(e) = s.errors.last() {
        tip.push_str(&format!("\nОшибка: {e}"));
    }
    let _ = tray.set_tooltip(Some(tip));
}

pub fn run() {
    let main_tid = unsafe { GetCurrentThreadId() };
    let (ev_tx, ev_rx) = mpsc::channel::<Ev>();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();

    let t = ev_tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = t.send(Ev::Menu(e));
        wake(main_tid);
    })));
    let t = ev_tx.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        let _ = t.send(Ev::Tray(e));
        wake(main_tid);
    }));

    let (menu, m) = build_menu();
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Synapse Lite — подключение…")
        .with_icon(icon())
        .build()
        .expect("tray icon");

    let t = std::sync::Mutex::new(cmd_tx.clone());
    system::watch_power(move |e| {
        let Ok(t) = t.lock() else { return };
        match e {
            system::PowerEvent::Display(on) => drop(t.send(Cmd::Display(on))),
            system::PowerEvent::Source(mains) => drop(t.send(Cmd::Source(mains))),
            system::PowerEvent::Resume => drop(t.send(Cmd::Resume)),
            system::PowerEvent::Down => {
                // Windows waits for us only briefly.
                let (ack, done) = mpsc::channel();
                if t.send(Cmd::Down(ack)).is_ok() {
                    let _ = done.recv_timeout(Duration::from_secs(3));
                }
            }
        }
    });
    let mut hook = crate::hook::Hook::default();

    let (render_tx, render_rx) = mpsc::channel::<Config>();
    let dark = std::sync::Arc::new(crate::render::Dark::default());
    let d = dark.clone();
    thread::spawn(move || crate::render::run(render_rx, d));
    let t = cmd_tx.clone();
    thread::spawn(move || mouse_buttons(t));
    let t = std::sync::Mutex::new(cmd_tx.clone());
    crate::ipc::serve(move |line| {
        let (reply, answer) = mpsc::channel();
        let sent = t.lock().map(|t| t.send(Cmd::External(line, reply)).is_ok()).unwrap_or(false);
        if !sent {
            return "error tray is shutting down".into();
        }
        answer.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| "error no answer from the tray".into())
    });
    thread::spawn(move || Worker::new(render_tx, dark).run(cmd_rx, ev_tx, main_tid));

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r <= 0 {
            break;
        }
        if msg.message != WM_WAKE {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Ok(ev) = ev_rx.try_recv() {
            match ev {
                Ev::Status(s) => update_ui(&tray, &m, &s),
                Ev::Input(g, k, m) => hook.set(g, k, m),
                Ev::Tray(TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }) => crate::open_settings(),
                Ev::Tray(_) => {}
                Ev::Menu(e) => {
                    if e.id == m.quit.id() {
                        let (ack, done) = mpsc::channel();
                        if cmd_tx.send(Cmd::Quit(ack)).is_ok() {
                            let _ = done.recv_timeout(Duration::from_secs(3));
                        }
                        return;
                    } else if e.id == m.settings.id() {
                        crate::open_settings();
                    } else if e.id == m.reapply.id() {
                        let _ = cmd_tx.send(Cmd::Reapply);
                    } else if e.id == m.autostart.id() {
                        autostart::set(m.autostart.is_checked());
                        m.autostart.set_checked(autostart::is_enabled());
                    } else if let Some((mode, _)) = m.modes.iter().find(|(_, i)| e.id == *i.id()) {
                        let _ = cmd_tx.send(Cmd::SetMode(*mode));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_stays_off_after_hibernation() {
        assert_eq!(mode_action(Some(0u8), Some(0), 255, true), ModeAction::Restore);
        assert_eq!(mode_action(Some(0u8), Some(0), 60, false), ModeAction::Adopt); // Fn key
        let mut c = Config::default();
        c.blade.kbd_brightness = Some(0);
        assert_eq!(c.kbd_level(false), Some(0)); // battery not set: same as mains
        c.blade.kbd_brightness_battery = Some(255);
        assert_eq!((c.kbd_level(true), c.kbd_level(false)), (Some(0), Some(255)));
    }

    #[test]
    fn laptop_mode_restored_after_sleep_adopted_after_fn_p() {
        use PowerMode::{Balanced, Turbo};
        let a = |before, now, restoring| mode_action(Some(Balanced), before, now, restoring);
        assert_eq!(a(Some(Balanced), Balanced, true), ModeAction::Keep);
        assert_eq!(a(Some(Balanced), Turbo, true), ModeAction::Restore); // after hibernation
        assert_eq!(a(None, Turbo, true), ModeAction::Restore); // at start
        assert_eq!(a(Some(Balanced), Turbo, false), ModeAction::Adopt); // FN + P
        assert_eq!(mode_action(None, Some(Balanced), Turbo, true), ModeAction::Keep); // nothing saved
    }

    #[test]
    fn dpi_notice_only_for_a_real_change() {
        assert!(!dpi_changed(None, 1600)); // first report after start: wake-up
        assert!(!dpi_changed(Some(1600), 1600)); // wake-up, reconnect
        assert!(dpi_changed(Some(1600), 400)); // button pressed
    }

    #[test]
    fn darkness_follows_the_settings() {
        let all = LightsOff { shutdown: true, display: true, idle: true, idle_min: 5 };
        let none = LightsOff { shutdown: false, display: false, idle: false, idle_min: 5 };
        let five_min = 5 * 60_000;
        assert!(!want_dark(&all, false, true, five_min - 1));
        assert!(want_dark(&all, false, true, five_min));
        assert!(want_dark(&all, false, false, 0));
        assert!(want_dark(&all, true, true, 0));
        assert!(!want_dark(&none, true, false, five_min * 10));
    }
}
