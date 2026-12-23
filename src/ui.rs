//! Settings window (egui). Runs as its own process and exits when closed.
//! Device I/O happens on a worker thread so the window never stalls.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Align2, Color32, Layout, RichText, Sense, Ui, pos2, vec2};
use synapse_lite::config::{Config, FanCfg, PerfCfg, on_mains};
use synapse_lite::display::{self, Panel};
use synapse_lite::devices::{
    BLADE_FAN_MAX, BLADE_FAN_MIN, Blade, BladeState, CoolingPad, Dock, MouseState,
    PowerMode,
};
use synapse_lite::sensors::{Cpu, Gpu, Reading, cpu_name};

use crate::widgets::*;

#[path = "ui_setup.rs"]
mod setup;
#[path = "ui_light.rs"]
mod light;
#[path = "ui_pad.rs"]
mod pad_page;
#[path = "ui_sound.rs"]
mod sound;
#[path = "ui_mouse.rs"]
mod mouse;
use light::{Light, LightEdit};

// ------------------------------------------------------------------ worker

struct Devs {
    blade: Option<Blade>,
    dock: Option<Dock>,
    pad: Option<CoolingPad>,
}

type Job = Box<dyn FnOnce(&Devs) -> Result<String, String> + Send>;


/// Device state at start-up.
struct Loaded {
    panel: Option<Panel>,
    blade: Option<(BladeState, Option<synapse_lite::lighting::Effect>)>,
    dock: Option<Light>,
    paired: Option<u16>,
    pad: Option<Light>,
    pad_on: bool,
}

enum Msg {
    Loaded(Loaded),
    /// The pad was switched on or off (off: it stays on USB, see `pad_runs`).
    PadOn(bool),
    /// The laptop's performance mode changed (FN + P, tray, a command).
    Mode(PowerMode),
    /// Saved keyboard brightness, mains and battery (Fn keys, commands).
    KbdLevel(Option<u8>, Option<u8>),
    /// Dock or pad unplugged.
    Gone { dock: bool, pad: bool },
    /// A missing device is there again: read everything anew.
    Appeared,
    Mouse(Option<(MouseState, Light)>),
    Battery(u8, bool),
    Telemetry(Reading, Reading),
    Fans(Option<u16>, Option<u16>),
    Names(String, String),
    Done(Result<String, String>),
}

/// Is the pad switched on? Off, it still answers, with its fan at 0 although
/// the program has set a speed. `None`: no answer.
fn pad_runs(p: &CoolingPad) -> Option<bool> {
    use synapse_lite::fan::FanMode;
    let rpm = p.fan_speed().ok()?;
    Some(rpm > 0 || !matches!(Config::load().pad.mode(), Some(FanMode::Fixed | FanMode::Smart)))
}

fn worker(rx: Receiver<Job>, tx: Sender<Msg>, ctx: egui::Context, telemetry: Arc<AtomicBool>) {
    let mut api = hidapi::HidApi::new().ok();
    let mut devs = match &api {
        Some(api) => Devs { blade: Blade::open(api), dock: Dock::open(api), pad: CoolingPad::open(api) },
        None => Devs { blade: None, dock: None, pad: None },
    };
    let send = |m: Msg| {
        let _ = tx.send(m);
        ctx.request_repaint();
    };
    // The keyboard cannot report a painted colour, so make it match the saved one.
    if let (Some(b), Some(l @ synapse_lite::lighting::Effect::Static(_))) = (&devs.blade, Config::load().blade.kbd_effect) {
        let _ = b.set_kbd_effect(&l);
    }
    let mut pad_on = devs.pad.as_ref().is_some_and(|p| pad_runs(p).unwrap_or(false));
    send(Msg::Loaded(Loaded {
        pad_on,
        panel: display::panel(),
        blade: devs.blade.as_ref().and_then(|b| Some((b.state().ok()?, b.kbd_effect().ok().flatten()))),
        dock: devs.dock.as_ref().map(|d| (d.dock_effect().ok().flatten(), d.dock_brightness().unwrap_or(0))),
        paired: devs.dock.as_ref().and_then(|d| d.paired_mouse().ok().flatten()),
        pad: devs.pad.as_ref().map(|p| (p.effect().ok().flatten(), p.brightness().unwrap_or(0))),
    }));

    let mut sensors: Option<(Option<Cpu>, Option<Gpu>)> = None;
    let mut mouse_ok = false;
    let mut mouse_at = Instant::now();
    // Pad: readings in a row that say «off», or no answer. Dock: no answer.
    let (mut pad_off, mut pad_lost, mut dock_lost) = (0u8, 0u8, 0u8);
    let mut kbd = (None, None);
    let mut mode = devs.blade.as_ref().and_then(|b| b.mode().ok());
    let mut watch_at = Instant::now() + Duration::from_secs(2);
    let mut search_at = Instant::now() + Duration::from_secs(5);
    loop {
        if Instant::now() >= watch_at {
            watch_at = Instant::now() + Duration::from_secs(2);
            let c = Config::load().blade;
            if kbd != (c.kbd_brightness, c.kbd_brightness_battery) {
                kbd = (c.kbd_brightness, c.kbd_brightness_battery);
                send(Msg::KbdLevel(kbd.0, kbd.1));
            }
            if let Some(m) = devs.blade.as_ref().and_then(|b| b.mode().ok()).filter(|m| mode != Some(*m)) {
                mode = Some(m);
                send(Msg::Mode(m));
            }
            match devs.pad.as_ref().map(pad_runs) {
                Some(Some(true)) => {
                    (pad_off, pad_lost) = (0, 0);
                    if !pad_on {
                        pad_on = true;
                        send(Msg::PadOn(true));
                    }
                }
                Some(Some(false)) => {
                    pad_lost = 0;
                    pad_off = pad_off.saturating_add(1);
                    if pad_on && pad_off >= 3 {
                        pad_on = false;
                        send(Msg::PadOn(false));
                    }
                }
                Some(None) => pad_lost += 1,
                None => {}
            }
            if let Some(d) = &devs.dock {
                dock_lost = if d.dock_brightness().is_ok() { 0 } else { dock_lost + 1 };
            }
            let gone = (dock_lost >= 2, pad_lost >= 2);
            if gone.0 {
                (devs.dock, dock_lost, mouse_ok) = (None, 0, false);
            }
            if gone.1 {
                (devs.pad, pad_lost, pad_on) = (None, 0, false);
            }
            if gone.0 || gone.1 {
                send(Msg::Gone { dock: gone.0, pad: gone.1 });
            }
        }
        if (devs.dock.is_none() || devs.pad.is_none()) && Instant::now() >= search_at {
            search_at = Instant::now() + Duration::from_secs(5);
            if let Some(api) = api.as_mut() {
                let _ = api.refresh_devices();
                let found = (devs.dock.is_none() && Dock::open(api).is_some())
                    || (devs.pad.is_none() && CoolingPad::open(api).is_some());
                if found {
                    send(Msg::Appeared); // the window starts a new worker
                    return;
                }
            }
        }
        if let Some(d) = devs.dock.as_ref().filter(|_| Instant::now() >= mouse_at) {
            let linked = matches!(d.linked_mouse(), Ok(Some(_)));
            if linked && !mouse_ok {
                if let Ok(s) = d.mouse_state() {
                    mouse_ok = true;
                    let light = (d.mouse_effect().ok().flatten(), d.mouse_brightness().unwrap_or(255));
                    send(Msg::Mouse(Some((s, light))));
                }
            } else if linked {
                if let Ok((p, c)) = d.mouse_battery() {
                    send(Msg::Battery(p, c));
                }
            } else if mouse_ok {
                mouse_ok = false;
                send(Msg::Mouse(None));
            }
            mouse_at = Instant::now() + Duration::from_secs(if mouse_ok { 5 } else { 2 });
        }
        if telemetry.load(Relaxed) {
            let (cpu, gpu) = sensors.get_or_insert_with(|| {
                let s = (Cpu::new(), Gpu::new());
                send(Msg::Names(cpu_name(), s.1.as_ref().map_or("—".into(), |g| g.name.clone())));
                s
            });
            if let Some(b) = &devs.blade {
                send(Msg::Fans(b.fan_rpm(1).ok(), b.fan_rpm(2).ok()));
            }
            send(Msg::Telemetry(
                cpu.as_ref().map(|c| c.read()).unwrap_or_default(),
                gpu.as_ref().map(|g| g.read()).unwrap_or_default(),
            ));
        } else {
            sensors = None; // lets the discrete GPU sleep
        }
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(job) => send(Msg::Done(job(&devs))),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn blade(d: &Devs) -> Result<&Blade, String> {
    d.blade.as_ref().ok_or_else(|| "Blade не подключён".into())
}
fn dock(d: &Devs) -> Result<&Dock, String> {
    d.dock.as_ref().ok_or_else(|| "Док не подключён".into())
}
fn pad(d: &Devs) -> Result<&CoolingPad, String> {
    d.pad.as_ref().ok_or_else(|| "Подставка не подключена".into())
}
fn done(r: synapse_lite::razer::Result<()>, ok: impl Into<String>) -> Result<String, String> {
    r.map(|_| ok.into()).map_err(|e| e.to_string())
}

// --------------------------------------------------------------------- app

#[derive(PartialEq, Clone, Copy, Debug)]
enum Page {
    Home,
    Pad,
    Blade,
    Dock,
    Mouse,
}

impl Page {
    /// Title in the middle of the window, as in Synapse.
    fn title(self) -> &'static str {
        match self {
            Page::Home => "SYNAPSE LITE",
            Page::Pad => "RAZER LAPTOP COOLING PAD",
            Page::Blade => "RAZER BLADE 16 MERCURY",
            Page::Dock => "RAZER MOUSE DOCK PRO",
            Page::Mouse => "RAZER BASILISK V3 PRO WHITE EDITION",
        }
    }
    /// Name in the top tab bar.
    fn tab_name(self) -> &'static str {
        match self {
            Page::Home => "SYNAPSE",
            Page::Pad => "LAPTOP COOLING PAD",
            Page::Blade => "BLADE 16 MERCURY",
            Page::Dock => "MOUSE DOCK PRO",
            Page::Mouse => "BASILISK V3 PRO WHITE EDITION",
        }
    }
    /// Name and edition on the home page cards.
    fn card_name(self) -> (&'static str, &'static str) {
        match self {
            Page::Home | Page::Blade => ("RAZER BLADE 16", "MERCURY"),
            Page::Pad => ("RAZER LAPTOP COOLING PAD", ""),
            Page::Dock => ("RAZER MOUSE DOCK PRO", ""),
            Page::Mouse => ("RAZER BASILISK V3 PRO", "WHITE EDITION"),
        }
    }
    fn tabs(self) -> &'static [&'static str] {
        match self {
            Page::Home => &["ИНФОРМАЦИОННАЯ ПАНЕЛЬ"],
            Page::Pad => &["ПРОИЗВОДИТЕЛЬНОСТЬ", "ПОДСВЕТКА"],
            Page::Dock => &["НАСТРОЙКА", "ПОДСВЕТКА"],
            Page::Blade => &["НАСТРОЙКА", "ПРОИЗВОДИТЕЛЬНОСТЬ", "ЭКРАН", "ЗВУК", "АККУМУЛЯТОР", "ПОДСВЕТКА"],
            Page::Mouse => &["НАСТРОЙКА", "ПРОИЗВОДИТЕЛЬНОСТЬ", "ПОДСВЕТКА", "ПИТАНИЕ", "КАЛИБРОВКА"],
        }
    }
}

struct Images {
    pad: egui::TextureHandle,
    blade: egui::TextureHandle,
    blade_top: egui::TextureHandle,
    dock: egui::TextureHandle,
    mouse: egui::TextureHandle,
}

impl Images {
    fn load(ctx: &egui::Context) -> Self {
        let tex = |name: &str, bytes: &[u8]| {
            let i = image::load_from_memory(bytes).expect("embedded png").to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            let c = egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw());
            ctx.load_texture(name, c, egui::TextureOptions::LINEAR)
        };
        Images {
            pad: tex("pad", include_bytes!(concat!(env!("OUT_DIR"), "/pad.png"))),
            blade: tex("blade", include_bytes!(concat!(env!("OUT_DIR"), "/blade.png"))),
            blade_top: tex("blade_top", include_bytes!(concat!(env!("OUT_DIR"), "/blade_top.png"))),
            dock: tex("dock", include_bytes!(concat!(env!("OUT_DIR"), "/dock.png"))),
            mouse: tex("mouse", include_bytes!(concat!(env!("OUT_DIR"), "/mouse.png"))),
        }
    }
    fn of(&self, p: Page) -> &egui::TextureHandle {
        match p {
            Page::Pad => &self.pad,
            Page::Blade | Page::Home => &self.blade,
            Page::Dock => &self.dock,
            Page::Mouse => &self.mouse,
        }
    }
}

fn paint_image(p: &egui::Painter, t: &egui::TextureHandle, center: egui::Pos2, max: egui::Vec2, tint: Color32) {
    let s = t.resolution_vec2();
    let at = egui::Rect::from_center_size(center, s * (max.y / s.y).min(max.x / s.x));
    p.image(t.id(), at, egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
}

struct App {
    jobs: Sender<Job>,
    msgs: Receiver<Msg>,
    telemetry: Arc<AtomicBool>,
    cfg: Config,
    img: Images,
    page: Page,
    tab: usize,
    loading: bool,
    busy: usize,
    status: Option<(Result<String, String>, Instant)>,

    cpu: Reading,
    cpu_max: Reading,
    gpu: Reading,
    gpu_max: Reading,
    names: (String, String),
    fahrenheit: bool,
    percent: bool,

    has_blade: bool,
    /// Performance settings being edited: mains and battery.
    perf: [PerfCfg; 2],
    /// Which of the two the «От сети / От батареи» switch shows.
    perf_battery: bool,
    /// Mode the laptop reports right now.
    mode: PowerMode,
    charge_on: bool,
    charge: u16,
    full_charge_once: bool,
    panel: Option<Panel>,

    has_dock: bool,
    mouse: Option<MouseState>,
    /// Active DPI stage (0-based) as read from the mouse.
    active: u8,
    mouse_edit: setup::KeyEdit,
    pairing: mouse::Pairing,
    confirm_unpair: bool,
    /// Mouse paired with the dock (even while asleep).
    paired: Option<u16>,
    pair_tx: Sender<Vec<u16>>,
    pair_rx: Receiver<Vec<u16>>,

    /// Connected and switched on.
    has_pad: bool,
    /// Connected but switched off.
    pad_off: bool,
    /// Smart curve being edited (until the mode or source changes).
    pad_curve: Option<synapse_lite::fan::Curve>,
    /// Laptop fan speeds (CPU side, GPU side) for the tables.
    fans: (Option<u16>, Option<u16>),

    light_blade: LightEdit,
    light_mouse: LightEdit,
    light_dock: LightEdit,
    light_pad: LightEdit,
    key_edit: setup::KeyEdit,
    /// ЗВУК tab state, read when the tab is first shown.
    sound: Option<sound::Sound>,
    /// Laptop lighting cards show «От батареи».
    light_battery_tab: bool,
}

fn peak(max: &mut Reading, now: &Reading) {
    let m = |a: &mut Option<f32>, b: Option<f32>| {
        if let Some(b) = b {
            *a = Some(a.map_or(b, |a| a.max(b)));
        }
    };
    m(&mut max.temp, now.temp);
    m(&mut max.load, now.load);
    m(&mut max.mhz, now.mhz);
    m(&mut max.watts, now.watts);
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        let (jtx, jrx) = mpsc::channel();
        let (pair_tx, pair_rx) = mpsc::channel();
        let (mtx, mrx) = mpsc::channel();
        let telemetry = Arc::new(AtomicBool::new(false));
        let (c, t) = (ctx.clone(), telemetry.clone());
        thread::spawn(move || worker(jrx, mtx, c, t));
        let cfg = Config::load();
        // `--ui pad 1` opens the given page and tab.
        let arg = |n| std::env::args().nth(n);
        let page = match arg(2).as_deref() {
            Some("pad") => Page::Pad,
            Some("blade") => Page::Blade,
            Some("dock") => Page::Dock,
            Some("mouse") => Page::Mouse,
            _ => Page::Home,
        };
        let tab = arg(3).and_then(|s| s.parse().ok()).filter(|t| *t < page.tabs().len()).unwrap_or(0);
        App {
            jobs: jtx,
            msgs: mrx,
            telemetry,
            img: Images::load(ctx),
            page,
            tab,
            loading: true,
            busy: 0,
            status: None,
            cpu: Reading::default(),
            cpu_max: Reading::default(),
            gpu: Reading::default(),
            gpu_max: Reading::default(),
            names: Default::default(),
            fahrenheit: false,
            percent: true,
            has_blade: false,
            perf: [cfg.blade.ac.unwrap_or_default(), cfg.blade.battery.unwrap_or_default().for_battery()],
            perf_battery: !on_mains(),
            mode: PowerMode::Balanced,
            charge_on: false,
            charge: 80,
            full_charge_once: cfg.blade.full_charge_once,
            panel: None,
            has_dock: false,
            mouse: None,
            active: 0,
            mouse_edit: setup::KeyEdit::default(),
            pairing: mouse::Pairing::Closed,
            confirm_unpair: false,
            paired: None,
            pair_tx,
            pair_rx,
            has_pad: false,
            pad_off: false,
            pad_curve: None,
            fans: (None, None),
            light_blade: LightEdit::new(cfg.blade.kbd_effect),
            light_mouse: LightEdit::new(cfg.mouse.effect),
            light_dock: LightEdit::new(cfg.dock.effect),
            light_pad: LightEdit::new(cfg.pad.effect),
            light_battery_tab: !on_mains(),
            key_edit: setup::KeyEdit::default(),
            sound: None,
            cfg,
        }
    }

    /// Change the saved settings. Re-reads the file first: the tray edits it too.
    fn save(&mut self, f: impl FnOnce(&mut Config)) {
        self.cfg = Config::load();
        f(&mut self.cfg);
        if let Err(e) = self.cfg.save() {
            self.note(Err(format!("Настройки не сохранены: {e}")));
        }
    }

    /// Save the setting and send it to the device.
    fn run(
        &mut self,
        f: impl FnOnce(&Devs) -> Result<String, String> + Send + 'static,
        save: impl FnOnce(&mut Config),
    ) {
        self.save(save);
        self.busy += 1;
        let _ = self.jobs.send(Box::new(f));
    }

    fn note(&mut self, r: Result<String, String>) {
        self.status = Some((r, Instant::now()));
    }

    fn poll_msgs(&mut self, ctx: &egui::Context) {
        let mut reload = false;
        if let Ok(found) = self.pair_rx.try_recv() {
            self.pairing = if found.is_empty() { mouse::Pairing::NotFound } else { mouse::Pairing::Found(found) };
        }
        while let Ok(m) = self.msgs.try_recv() {
            match m {
                Msg::Loaded(l) => {
                    self.paired = l.paired;
                    self.loading = false;
                    self.has_blade = l.blade.is_some();
                    self.has_dock = l.dock.is_some();
                    self.has_pad = l.pad.is_some() && l.pad_on;
                    self.pad_off = l.pad.is_some() && !l.pad_on;
                    self.panel = l.panel;
                    if let Some((b, light)) = &l.blade {
                        self.mode = PowerMode::from_u8(b.mode);
                        if on_mains() {
                            self.perf[0].mode = self.mode;
                        }
                        // Nothing saved yet: show what the laptop is doing now.
                        if self.cfg.blade.ac.is_none() && on_mains() {
                            let p = &mut self.perf[0];
                            p.mode = self.mode;
                            (p.cpu, p.gpu) = (b.cpu_boost.min(3), b.gpu_boost.min(2));
                            let fan = FanCfg { manual: b.manual_fan, rpm: b.fan_rpm.clamp(BLADE_FAN_MIN, BLADE_FAN_MAX) };
                            match self.mode {
                                PowerMode::Balanced => p.balanced = fan,
                                PowerMode::Turbo => p.turbo = fan,
                                _ => {}
                            }
                        }
                        self.charge_on = b.bho_enabled;
                        self.charge = b.bho_threshold.clamp(50, 100) as u16;
                        // The keyboard cannot name a painted colour: the saved effect wins.
                        self.light_blade.set((self.cfg.blade.kbd_effect.or(*light), b.kbd_brightness));
                        // The saved value: the laptop may be dark because of idling.
                        let c = &self.cfg.blade;
                        self.light_blade.set_saved(c.kbd_brightness, c.kbd_brightness_battery);
                    }
                    if let Some(x) = l.dock {
                        self.light_dock.set(x);
                    }
                    if let Some(x) = l.pad {
                        self.light_pad.set(x);
                    }
                }
                Msg::Mouse(m) => {
                    if let Some((s, light)) = &m {
                        self.active = s.active_stage.saturating_sub(1);
                        if let (Some((asymmetric, distance)), false) = (s.calibration, self.cfg.mouse.calibration_set) {
                            let c = &mut self.cfg.mouse.calibration;
                            (c.asymmetric, c.distance) = (asymmetric, distance);
                        }
                        self.light_mouse.set(*light);
                    }
                    self.mouse = m.map(|m| m.0);
                }
                Msg::KbdLevel(mains, battery) => self.light_blade.set_saved(mains, battery),
                Msg::Mode(m) => {
                    self.mode = m;
                    if on_mains() {
                        self.perf[0].mode = m;
                    }
                }
                Msg::PadOn(on) => (self.has_pad, self.pad_off) = (on, !on),
                Msg::Gone { dock, pad } => {
                    if dock {
                        (self.has_dock, self.mouse) = (false, None);
                    }
                    if pad {
                        (self.has_pad, self.pad_off) = (false, false);
                    }
                }
                Msg::Appeared => reload = true,
                Msg::Battery(p, c) => {
                    if let Some(m) = &mut self.mouse {
                        (m.battery_pct, m.charging) = (p, c);
                    }
                }
                Msg::Fans(a, b) => self.fans = (a, b),
                Msg::Telemetry(c, g) => {
                    peak(&mut self.cpu_max, &c);
                    peak(&mut self.gpu_max, &g);
                    (self.cpu, self.gpu) = (c, g);
                }
                Msg::Names(c, g) => self.names = (c, g),
                Msg::Done(r) => {
                    self.busy = self.busy.saturating_sub(1);
                    if self.pairing == mouse::Pairing::Pairing {
                        let text = match &r { Ok(_) => "Сопряжение завершено.".into(), Err(e) => format!("Сбой сопряжения: {e}") };
                        self.pairing = mouse::Pairing::Done(text);
                    }
                    self.note(r);
                }
            }
        }
        if reload {
            self.reload(ctx);
        }
    }

    fn open(&mut self, p: Page, tab: usize) {
        (self.page, self.tab) = (p, tab);
    }

    // ------------------------------------------------------------- chrome

    /// Start over: reopen the devices and read them again (Synapse's ⟳).
    fn reload(&mut self, ctx: &egui::Context) {
        let (jtx, jrx) = mpsc::channel();
        let (mtx, mrx) = mpsc::channel();
        let telemetry = Arc::new(AtomicBool::new(false));
        let (c, t) = (ctx.clone(), telemetry.clone());
        thread::spawn(move || worker(jrx, mtx, c, t));
        // The old worker ends once its channel is gone.
        (self.jobs, self.msgs, self.telemetry) = (jtx, mrx, telemetry);
        self.cfg = Config::load();
        (self.loading, self.busy, self.mouse, self.sound, self.pad_curve) = (true, 0, None, None, None);
    }

    /// Synapse's header: black bar with a tab per device, then back /
    /// forward / reload with the page title, then the page's tabs.
    fn header(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let w = ui.available_width();
        let nav = self.history(ui);

        // Row 1: tabs.
        let (bar, _) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
        ui.painter().rect_filled(bar, 0, Color32::BLACK);
        let present = |p: Page| {
            self.loading
                || match p {
                    Page::Home => true,
                    Page::Pad => self.has_pad,
                    Page::Blade => self.has_blade,
                    Page::Dock | Page::Mouse => self.has_dock,
                }
        };
        let order = [Page::Home, Page::Dock, Page::Pad, Page::Mouse, Page::Blade];
        let shown: Vec<Page> = order.into_iter().filter(|p| present(*p)).collect();
        let mut x = bar.left() + 8.0;
        let mut go = None;
        for p in shown {
            let (right, clicked) = self.top_tab(ui, p, x, bar);
            x = right + 4.0;
            if clicked.is_some() {
                go = clicked;
            }
        }

        // Row 2: navigation and title.
        let (row, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        ui.painter().rect_filled(row, 0, BG);
        let icon = |ui: &mut Ui, cx: f32, key: &str, on: bool| {
            let r = egui::Rect::from_center_size(pos2(row.left() + cx, row.center().y), vec2(30.0, 30.0));
            let resp = ui.interact(r, ui.scope_id().with(key), if on { Sense::click() } else { Sense::hover() });
            let c = if !on { Color32::from_gray(0x55) } else if resp.hovered() { Color32::WHITE } else { TEXT };
            (r.center(), c, on && resp.clicked())
        };
        let (m, c, back) = icon(ui, 26.0, "back", nav.0);
        ui.painter().line(vec![m + vec2(3.5, -7.0), m + vec2(-3.5, 0.0), m + vec2(3.5, 7.0)], egui::Stroke::new(2.0, c));
        let (m, c, fwd) = icon(ui, 66.0, "fwd", nav.1);
        ui.painter().line(vec![m + vec2(-3.5, -7.0), m + vec2(3.5, 0.0), m + vec2(-3.5, 7.0)], egui::Stroke::new(2.0, c));
        let (m, c, reload) = icon(ui, 107.0, "reload", true);
        paint_reload(ui.painter(), m, c);
        ui.painter().text(row.center(), Align2::CENTER_CENTER, self.page.title(), egui::FontId::proportional(14.0), TEXT);

        // Row 3: the page's tabs, centred; the mouse's charge on the right.
        let (row, _) = ui.allocate_exact_size(vec2(w, 44.0), Sense::hover());
        let items = self.page.tabs();
        let total: f32 = items
            .iter()
            .map(|s| ui.painter().layout_no_wrap(s.to_string(), tab_font(), TEXT).size().x + 24.0)
            .sum::<f32>()
            + TAB_GAP * (items.len().max(1) - 1) as f32;
        let at = egui::Rect::from_center_size(row.center() + vec2(0.0, -2.0), vec2(total, 30.0));
        let mut tab = self.tab;
        ui.scope_builder(egui::UiBuilder::new().max_rect(at).layout(Layout::left_to_right(Align::Center)), |ui| {
            tabs(ui, &mut tab, items)
        });
        if tab != self.tab {
            self.open(self.page, tab);
        }
        if let (Page::Mouse, Some(m)) = (self.page, &self.mouse) {
            let b = egui::Rect::from_center_size(pos2(row.right() - 56.0, at.center().y), vec2(11.0, 20.0));
            paint_battery(ui.painter(), b, m.battery_pct, m.charging);
            let f = egui::FontId::proportional(14.5);
            ui.painter().text(b.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, format!("{} %", m.battery_pct), f, TEXT);
        }
        let (sep, _) = ui.allocate_exact_size(vec2(w, 4.0), Sense::hover());
        ui.painter().rect_filled(sep.with_max_y(sep.top() + 2.0).shrink2(vec2(6.0, 0.0)), 0, Color32::BLACK);

        if let Some(p) = go {
            self.open(p, 0);
        }
        if back || fwd {
            self.step_history(ui, back);
        }
        if reload {
            self.reload(ui.ctx());
        }
    }

    /// Remember where we were, for the ‹ and › buttons. Returns whether each can go.
    fn history(&self, ui: &Ui) -> (bool, bool) {
        let id = egui::Id::unique("page history");
        let cur = (self.page, self.tab);
        ui.data_mut(|d| {
            let h: &mut History = d.get_temp_mut_or_default(id);
            if h.last != Some(cur) {
                if let Some(l) = h.last {
                    h.back.push(l);
                    h.fwd.clear();
                }
                h.last = Some(cur);
            }
            (!h.back.is_empty(), !h.fwd.is_empty())
        })
    }

    fn step_history(&mut self, ui: &Ui, back: bool) {
        let id = egui::Id::unique("page history");
        let cur = (self.page, self.tab);
        let to = ui.data_mut(|d| {
            let h: &mut History = d.get_temp_mut_or_default(id);
            let (from, into) = if back { (&mut h.back, &mut h.fwd) } else { (&mut h.fwd, &mut h.back) };
            let to = from.pop()?;
            into.push(cur);
            h.last = Some(to);
            Some(to)
        });
        if let Some((p, t)) = to {
            self.open(p, t);
        }
    }

    /// One tab of the black bar; returns its right edge and the page to open.
    fn top_tab(&self, ui: &mut Ui, p: Page, x: f32, bar: egui::Rect) -> (f32, Option<Page>) {
        let font = egui::FontId::proportional(12.0);
        let g = ui.painter().layout_no_wrap(p.tab_name().into(), font, Color32::PLACEHOLDER);
        let active = self.page == p;
        let text_w = g.size().x.min(178.0);
        let r = egui::Rect::from_min_max(pos2(x, bar.top() + 8.0), pos2(x + 14.0 + 20.0 + 10.0 + text_w + 14.0, bar.bottom()));
        let resp = ui.interact(r, ui.scope_id().with(("top", p as u8)), Sense::click());
        let pt = ui.painter();
        let back = if active { BG } else { Color32::BLACK };
        if active {
            let round = egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
            // Outline open at the bottom: the row below is painted over it.
            pt.rect(r.with_max_y(r.bottom() + 3.0), round, BG, egui::Stroke::new(1.0, GREEN), egui::StrokeKind::Inside);
        }
        let hover = resp.hovered();
        let c = if active { TEXT } else if hover { Color32::WHITE } else { Color32::from_gray(0xAA) };
        let icon = pos2(r.left() + 24.0, r.center().y);
        paint_device_icon(pt, p, icon, if active || hover { TEXT } else { Color32::from_gray(0xAA) });
        // Hovering the open device's tab shows the «X» that closes it.
        let close = active && p != Page::Home && hover;
        let room = if close { text_w.min(r.right() - 14.0 - 24.0 - (r.left() + 44.0)) } else { text_w };
        let text_at = pos2(r.left() + 44.0, r.center().y - g.size().y / 2.0);
        let clip = egui::Rect::from_min_size(pos2(text_at.x, r.top()), vec2(room, r.height()));
        let cut = g.size().x > room;
        pt.with_clip_rect(clip).galley(text_at, g, c);
        if cut {
            // Long names fade out, as in Synapse.
            let f = egui::Rect::from_min_max(pos2(clip.right() - 18.0, r.top() + 4.0), pos2(clip.right(), r.bottom() - 4.0));
            let mut mesh = egui::Mesh::default();
            for (q, col) in [(f.left_top(), Color32::TRANSPARENT), (f.left_bottom(), Color32::TRANSPARENT), (f.right_top(), back), (f.right_bottom(), back)] {
                mesh.colored_vertex(q, col);
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(1, 2, 3);
            pt.add(egui::Shape::mesh(mesh));
        }
        let mut go = None;
        if close {
            let xc = pos2(r.right() - 22.0, r.center().y);
            let on_x = ui.input(|i| i.pointer.hover_pos()).is_some_and(|m| (m - xc).length() < 10.0);
            let st = egui::Stroke::new(1.6, if on_x { Color32::WHITE } else { TEXT });
            let d = 6.0;
            pt.line_segment([xc - vec2(d, d), xc + vec2(d, d)], st);
            pt.line_segment([xc + vec2(-d, d), xc + vec2(d, -d)], st);
            if resp.clicked() && on_x {
                go = Some(Page::Home);
            }
        }
        if resp.clicked() && !active {
            go = Some(p);
        }
        let resp = if active || p == Page::Home { resp } else { resp.on_hover_text(p.title()) };
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        (r.right(), go)
    }

    fn home(&mut self, ui: &mut Ui) {
        // «▾ УСТРОЙСТВА», folds away like in Synapse.
        let id = ui.make_persistent_id("home devices");
        let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(true);
        ui.add_space(2.0);
        let (r, resp) = ui.allocate_exact_size(vec2(160.0, 20.0), Sense::click());
        let m = pos2(r.left() + 5.0, r.center().y);
        let tri = if open {
            vec![m + vec2(-4.5, -2.5), m + vec2(4.5, -2.5), m + vec2(0.0, 3.0)]
        } else {
            vec![m + vec2(-2.5, -4.5), m + vec2(-2.5, 4.5), m + vec2(3.0, 0.0)]
        };
        let c = if resp.hovered() { Color32::WHITE } else { TEXT };
        ui.painter().add(egui::Shape::convex_polygon(tri, c, egui::Stroke::NONE));
        ui.painter().text(pos2(r.left() + 21.0, r.center().y), Align2::LEFT_CENTER, "УСТРОЙСТВА", egui::FontId::proportional(14.0), c);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(id, open));
        }
        if !open {
            return;
        }
        ui.add_space(-6.0);
        let gap = 20.0;
        let cols = ((ui.available_width() + gap) / (220.0 + gap)).floor().clamp(1.0, 4.0);
        let w = ((ui.available_width() - gap * (cols - 1.0)) / cols).floor();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, gap);
            for (p, ok) in [
                (Page::Blade, self.has_blade),
                (Page::Pad, self.has_pad),
                (Page::Dock, self.has_dock),
                (Page::Mouse, self.mouse.is_some()),
            ] {
                // Synapse shows no card for a device that is switched off.
                if p == Page::Pad && self.pad_off {
                    continue;
                }
                let (rect, r) = ui.allocate_exact_size(vec2(w, 220.0), Sense::click());
                let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                let pt = ui.painter();
                pt.rect_filled(rect, 4, CARD);
                if r.hovered() {
                    pt.rect_stroke(rect, 4, egui::Stroke::new(1.0, GREEN), egui::StrokeKind::Inside);
                }
                let tint = if ok { Color32::WHITE } else { Color32::from_gray(0x60) };
                let x = rect.center().x;
                paint_image(pt, self.img.of(p), pos2(x, rect.top() + 78.0), vec2((w - 60.0).min(190.0), 112.0), tint);
                let (name, sub) = p.card_name();
                let f = egui::FontId::proportional(14.0);
                pt.text(pos2(x, rect.top() + 158.0), Align2::CENTER_CENTER, name, f, TEXT);
                let f = egui::FontId::proportional(12.0);
                let mut y = rect.top() + 175.0;
                if !sub.is_empty() {
                    pt.text(pos2(x, y), Align2::CENTER_CENTER, sub, f.clone(), DIM);
                    y += 15.0;
                }
                let missing = match (ok, p) {
                    (true, _) => "",
                    (false, Page::Mouse) if self.has_dock => "Спит — пошевелите мышью",
                    _ if self.loading => "",
                    _ => "Не подключено",
                };
                pt.text(pos2(x, y), Align2::CENTER_CENTER, missing, f, DIM);
                if let (Page::Mouse, Some(m)) = (p, &self.mouse) {
                    let b = egui::Rect::from_min_size(rect.right_top() + vec2(-28.0, 14.0), vec2(10.0, 20.0));
                    paint_battery(pt, b, m.battery_pct, m.charging);
                    let at = b.left_center() - vec2(9.0, 0.0);
                    pt.text(at, Align2::RIGHT_CENTER, format!("{}%", m.battery_pct), egui::FontId::proportional(14.0), TEXT);
                }
                if r.clicked() {
                    self.open(p, 0);
                }
            }
        });
    }

    fn temp(&self, t: Option<f32>) -> String {
        match t {
            None => "—".into(),
            Some(t) if self.fahrenheit => format!("{:.1} °F", t * 1.8 + 32.0),
            Some(t) => format!("{t:.1} °C"),
        }
    }

    // Laptop tabs ПРОИЗВОДИТЕЛЬНОСТЬ, ЭКРАН, АККУМУЛЯТОР: ui_blade.rs.

    fn content(&mut self, ui: &mut Ui) {
        if self.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Подключение к устройствам…");
            });
            return;
        }
        let missing = match self.page {
            Page::Pad if self.pad_off => "Подставка выключена. Включите её кнопкой питания — страница откроется сама.",
            Page::Pad if !self.has_pad => "Laptop Cooling Pad не найден.",
            Page::Blade if !self.has_blade => "Blade 16 не найден.",
            Page::Dock | Page::Mouse if !self.has_dock => "Mouse Dock Pro не найден.",
            Page::Mouse if self.mouse.is_none() => "Мышь спит — пошевелите ею, страница откроется сама.",
            _ => "",
        };
        if !missing.is_empty() {
            card(ui, |ui| ui.label(missing));
            return;
        }
        match (self.page, self.tab) {
            (Page::Home, _) => self.home(ui),
            (Page::Pad, 0) => self.pad_page(ui),
            (Page::Blade, 0) => self.blade_setup(ui),
            (Page::Blade, 1) => self.blade_performance(ui),
            (Page::Blade, 2) => self.blade_screen(ui),
            (Page::Blade, 3) => self.blade_sound(ui),
            (Page::Blade, 4) => self.blade_battery(ui),
            (Page::Mouse, 0) => self.mouse_setup(ui),
            (Page::Mouse, 1) => self.mouse_performance(ui),
            (Page::Mouse, 3) => self.mouse_power(ui),
            (Page::Mouse, 4) => self.mouse_calibration(ui),
            (Page::Dock, 0) => self.dock_setup(ui),
            _ => two_columns(
                ui,
                self,
                |s, ui| s.brightness_cards(ui),
                |s, ui| card(ui, |ui| s.effects_card(ui)),
            ),
        }
    }
}

/// Pages visited, for the ‹ › buttons.
#[derive(Clone, Default)]
struct History {
    back: Vec<(Page, usize)>,
    fwd: Vec<(Page, usize)>,
    last: Option<(Page, usize)>,
}

/// Round arrow of the reload button.
fn paint_reload(p: &egui::Painter, m: egui::Pos2, c: Color32) {
    let r = 7.5;
    let at = |a: f32| m + r * vec2(a.cos(), a.sin());
    let start = -1.1_f32;
    let pts: Vec<egui::Pos2> = (0..=28).map(|i| at(start + 0.35 + i as f32 / 28.0 * 5.3)).collect();
    p.add(egui::Shape::line(pts, egui::Stroke::new(2.0, c)));
    let tip = at(start);
    p.add(egui::Shape::convex_polygon(
        vec![tip + vec2(-4.5, -3.5), tip + vec2(3.5, 2.5), tip + vec2(-3.5, 4.0)],
        c,
        egui::Stroke::NONE,
    ));
}

/// Line icons of the top tab bar (Synapse logo for the home tab).
fn paint_device_icon(p: &egui::Painter, page: Page, m: egui::Pos2, c: Color32) {
    let st = egui::Stroke::new(1.4, c);
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| egui::Rect::from_min_max(m + vec2(x0, y0), m + vec2(x1, y1));
    match page {
        Page::Home => {
            p.circle_filled(m, 10.5, GREEN);
            for k in 0..3 {
                let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 3.0;
                let d = vec2(a.cos(), a.sin());
                let side = vec2(-d.y, d.x);
                p.line(vec![m + d * 1.5, m + d * 4.5 + side * 1.2, m + d * 6.5 - side * 1.2], egui::Stroke::new(1.8, Color32::BLACK));
            }
            p.circle_filled(m, 1.8, Color32::BLACK);
        }
        Page::Dock | Page::Pad => {
            // Plug with prongs, cable, and the round connector beside it.
            p.rect_stroke(r(-8.5, -3.5, -2.5, 3.5), 1, st, egui::StrokeKind::Middle);
            p.line_segment([m + vec2(-7.0, -3.5), m + vec2(-7.0, -7.0)], st);
            p.line_segment([m + vec2(-4.0, -3.5), m + vec2(-4.0, -7.0)], st);
            p.line(vec![m + vec2(-5.5, 3.5), m + vec2(-5.5, 7.5), m + vec2(5.5, 7.5), m + vec2(5.5, 6.0)], st);
            p.rect_stroke(r(2.0, -6.0, 9.0, 6.0), 3, st, egui::StrokeKind::Middle);
            p.line_segment([m + vec2(4.0, -1.5), m + vec2(7.0, -1.5)], st);
        }
        Page::Mouse => {
            p.rect_stroke(r(-5.0, -8.5, 5.0, 8.5), 5, st, egui::StrokeKind::Middle);
            p.line_segment([m + vec2(0.0, -5.5), m + vec2(0.0, -2.5)], st);
        }
        Page::Blade => {
            p.rect_stroke(r(-7.5, -6.5, 7.5, 3.5), 1, st, egui::StrokeKind::Middle);
            p.line(vec![m + vec2(-9.5, 5.5), m + vec2(9.5, 5.5), m + vec2(8.0, 7.0), m + vec2(-8.0, 7.0), m + vec2(-9.5, 5.5)], st);
        }
    }
}

fn mode_level(m: PowerMode) -> f32 {
    match m {
        PowerMode::Silent => 0.1,
        PowerMode::Balanced => 0.5,
        PowerMode::Turbo => 0.9,
        PowerMode::Custom => 0.3,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.poll_msgs(&ui.ctx().clone());
        let live = matches!((self.page, self.tab), (Page::Pad, 0));
        // Not while minimised: polling keeps the discrete GPU awake.
        let minimized = ui.input(|i| i.viewport().minimized.unwrap_or(false));
        self.telemetry.store(live && !minimized, Relaxed);

        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(BG))
            .show_separator_line(false)
            .resizable(false)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_height(22.0);
                if self.busy > 0 {
                    ui.spinner();
                }
                match &self.status {
                    Some((Err(e), _)) => {
                        ui.label(RichText::new(format!("Ошибка: {e}")).color(Color32::LIGHT_RED));
                    }
                    Some((Ok(s), t)) if t.elapsed() < Duration::from_secs(6) => {
                        ui.label(RichText::new(s).color(GREEN));
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                    _ => {}
                }
            });
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let full = ui.available_width();
                // Synapse keeps ~45 px margins at any width (laptop pages so far).
                let w = if self.page == Page::Blade { full - 74.0 } else { (full - 48.0).min(1220.0) };
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space((full - w) / 2.0);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = vec2(10.0, 14.0);
                        self.content(ui);
                        ui.add_space(14.0);
                    });
                });
            });
        });
    }
}

/// SYNAPSE_LITE_SIZE=WxH: window size for screenshot runs (whole page in one picture).
fn test_size() -> Option<[f32; 2]> {
    let v = std::env::var("SYNAPSE_LITE_SIZE").ok()?;
    let (w, h) = v.split_once('x')?;
    Some([w.parse().ok()?, h.parse().ok()?])
}

pub fn run() {
    crate::ensure_tray();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Synapse Lite")
            .with_inner_size(test_size().unwrap_or([1240.0, 820.0]))
            .with_min_inner_size([760.0, 480.0])
            .with_icon({
                let (rgba, width, height) = crate::icon_rgba(64);
                egui::IconData { rgba, width, height }
            }),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Synapse Lite",
        opts,
        Box::new(|cc| {
            setup(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx)))
        }),
    );
}
