//! Synapse's on-screen notice for a DPI stage change: bottom-right of the primary screen, green frame, green
//! upper-case title, big DPI value, a bar with the value's share of
//! 100..30000 and the mouse name; closes 3 s after the last change.
//!
//! The tray starts `synapse-lite --osd <dpi> <up|down>`. While one notice is
//! open, later changes are written to a small file it watches, so quick
//! presses update the same window.

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Stroke};
use std::time::{Duration, Instant, SystemTime};

const SHOW_FOR: Duration = Duration::from_secs(3);
const DPI_MIN: f32 = 100.0;
const DPI_MAX: f32 = 30000.0;
const SIZE: [f32; 2] = [384.0, 250.0];
const TITLE: &str = "Synapse Lite DPI";

fn state_file() -> std::path::PathBuf {
    std::env::temp_dir().join("synapse-lite-osd.txt")
}

fn parse(s: &str) -> Option<(u16, bool)> {
    let mut it = s.split_whitespace();
    let dpi = it.next()?.parse().ok()?;
    Some((dpi, it.next() != Some("down")))
}

/// Called by the tray: update the open notice, or open one.
pub fn show(dpi: u16, up: bool) {
    let text = format!("{dpi} {}", if up { "up" } else { "down" });
    let _ = std::fs::write(state_file(), &text);
    if crate::single_instance_taken("Local\\SynapseLite.OSD") {
        return; // the open notice picks the file up
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--osd").args(text.split(' ')).spawn();
    }
}

struct Osd {
    dpi: u16,
    up: bool,
    until: Instant,
    seen: Option<SystemTime>,
    styled: bool,
}

/// Square corners and a green frame: Windows 11 otherwise rounds the corners
/// and draws its own grey border over ours.
fn square_corners() -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE};
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let t: Vec<u16> = TITLE.encode_utf16().chain([0]).collect();
    unsafe {
        let h = FindWindowW(std::ptr::null(), t.as_ptr());
        if h.is_null() {
            return false;
        }
        let corner: u32 = 1; // DWMWCP_DONOTROUND
        let green: u32 = 0x002C_D644; // COLORREF 0x00BBGGRR
        DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const u32 as *const _, 4);
        DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR as u32, &green as *const u32 as *const _, 4);
    }
    true
}

impl eframe::App for Osd {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.styled {
            self.styled = square_corners();
        }
        // Later presses: a newer state file restarts the timer.
        if let Ok(m) = std::fs::metadata(state_file()).and_then(|m| m.modified()) {
            if self.seen.is_some_and(|s| s != m) {
                if let Some((d, up)) = std::fs::read_to_string(state_file()).ok().as_deref().and_then(parse) {
                    self.dpi = d;
                    self.up = up;
                    self.until = Instant::now() + SHOW_FOR;
                }
            }
            self.seen = Some(m);
        }
        if Instant::now() >= self.until {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(100));

        let green = Color32::from_rgb(0x44, 0xD6, 0x2C);
        let r = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(r, 0, Color32::from_rgb(0x11, 0x11, 0x11));
        // The green frame is the window border (see square_corners).

        // Logo: green disc with the three-arm mark.
        let c = r.min + vec2(30.0, 30.0);
        p.circle_filled(c, 10.0, green);
        for a in [90f32, 210.0, 330.0] {
            let d = vec2(a.to_radians().cos(), -a.to_radians().sin()) * 5.0;
            p.line_segment([c, c + d], Stroke::new(2.0, Color32::BLACK));
            p.circle_filled(c + d, 1.8, Color32::BLACK);
        }
        let title = if self.up {
            "ПРОКРУТКА УРОВНЕЙ\nЧУВСТВИТЕЛЬНОСТИ ВПЕРЕД"
        } else {
            "ПРОКРУТКА УРОВНЕЙ\nЧУВСТВИТЕЛЬНОСТИ НАЗАД"
        };
        let x = r.left() + 61.0;
        p.text(pos2(x, r.top() + 20.0), Align2::LEFT_TOP, title, FontId::proportional(15.5), green);

        let light = Color32::from_rgb(0xCC, 0xCC, 0xCC);
        let num = p.text(pos2(x, r.top() + 147.0), Align2::LEFT_BOTTOM, self.dpi.to_string(), FontId::proportional(40.0), light);
        p.text(pos2(num.right() + 6.0, r.top() + 141.0), Align2::LEFT_BOTTOM, "DPI", FontId::proportional(17.0), Color32::from_gray(0x80));

        let bar = Rect::from_min_max(pos2(x, r.top() + 158.0), pos2(r.right() - 20.0, r.top() + 172.0));
        p.rect_filled(bar, 7, Color32::from_rgb(0x21, 0x4D, 0x19));
        let share = ((self.dpi as f32 - DPI_MIN) / (DPI_MAX - DPI_MIN)).clamp(0.0, 1.0);
        let knob = pos2(bar.left() + 7.0 + share * (bar.width() - 14.0), bar.center().y);
        p.circle_filled(knob, 7.0, green);

        p.text(pos2(x, r.top() + 188.0), Align2::LEFT_TOP, "Razer Basilisk V3 Pro White Edition", FontId::proportional(14.0), light);
    }
}

/// `--osd <dpi> <up|down>`
pub fn run() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let Some((dpi, up)) = parse(&args.join(" ")) else { return };
    // Bottom right of the primary screen's work area.
    let (x, y) = work_area_corner();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(SIZE)
            .with_position(pos2(x - SIZE[0] - 16.0, y - SIZE[1] - 16.0))
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Synapse Lite OSD",
        opts,
        Box::new(move |cc| {
            crate::widgets::setup(&cc.egui_ctx);
            Ok(Box::new(Osd { dpi, up, until: Instant::now() + SHOW_FOR, seen: None, styled: false }))
        }),
    );
}

/// Bottom-right corner of the primary work area, in logical points.
fn work_area_corner() -> (f32, f32) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWORKAREA};
    let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as *mut _, 0);
        let scale = GetDpiForSystem().max(96) as f32 / 96.0;
        (r.right as f32 / scale, r.bottom as f32 / scale)
    }
}
