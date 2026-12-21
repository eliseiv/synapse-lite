//! Diagnostic: list every HID interface of Razer devices (VID 0x1532)
//! with report lengths from HidP_GetCaps (read-only, no commands sent).
use hidapi::HidApi;
use std::ffi::CStr;
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDP_CAPS, HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

/// (input, output, feature) report byte lengths, opened with zero access rights.
fn caps(path: &CStr) -> Option<(u16, u16, u16)> {
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut pp: PHIDP_PREPARSED_DATA = std::mem::zeroed();
        let mut out = None;
        if HidD_GetPreparsedData(h, &mut pp) != 0 {
            let mut c: HIDP_CAPS = std::mem::zeroed();
            if HidP_GetCaps(pp, &mut c) >= 0 {
                out = Some((c.InputReportByteLength, c.OutputReportByteLength, c.FeatureReportByteLength));
            }
            HidD_FreePreparsedData(pp);
        }
        CloseHandle(h);
        out
    }
}

use std::time::Duration;
use synapse_lite::razer::{self, Device, Report};

const BLADE_WAIT: Duration = Duration::from_millis(2);
const DOCK_WAIT: Duration = Duration::from_millis(2);
const RELAY_WAIT: Duration = Duration::from_millis(35);
const PAD_WAIT: Duration = Duration::from_millis(5);

/// Send a GET-style query and print the raw reply.
fn q(dev: &Device, label: &str, wait: Duration, tid: u8, class: u8, id: u8, ds: u8, args: &[u8]) -> Option<Report> {
    let req = Report::new(tid, class, id, ds, args);
    match dev.transact(&req, wait) {
        Ok(r) => {
            println!("  {label:<28} {r:?}");
            Some(r)
        }
        Err(e) => {
            println!("  {label:<28} ERROR: {e}");
            None
        }
    }
}

fn queries(api: &HidApi) {
    println!("\n=== Read-only queries ===");

    match Device::open(api, razer::PID_BLADE16_2024) {
        None => println!("Blade 16: control interface not found"),
        Some(d) => {
            println!("Blade 16  ({})", d.path);
            for tid in [0x1F, 0xFF] {
                q(&d, &format!("firmware tid={tid:02X}"), BLADE_WAIT, tid, 0x00, 0x81, 2, &[]);
            }
            q(&d, "serial", BLADE_WAIT, 0x1F, 0x00, 0x82, 0x16, &[]);
            for z in [1u8, 2] {
                if let Some(r) = q(&d, &format!("power zone {z}"), BLADE_WAIT, 0x1F, 0x0D, 0x82, 4, &[0, z, 0, 0]) {
                    println!("      -> mode={} manual_fan={}", r.args()[2], r.args()[3]);
                }
                if let Some(r) = q(&d, &format!("fan zone {z}"), BLADE_WAIT, 0x1F, 0x0D, 0x81, 3, &[0, z, 0]) {
                    println!("      -> {} rpm", r.args()[2] as u32 * 100);
                }
            }
            q(&d, "CPU boost", BLADE_WAIT, 0x1F, 0x0D, 0x87, 3, &[0, 1, 0]);
            q(&d, "GPU boost", BLADE_WAIT, 0x1F, 0x0D, 0x87, 3, &[0, 2, 0]);
            if let Some(r) = q(&d, "battery health optimizer", BLADE_WAIT, 0x1F, 0x07, 0x92, 1, &[0]) {
                let b = r.args()[0];
                println!("      -> enabled={} threshold={}%", b >> 7, b & 0x7F);
            }
            q(&d, "kbd brightness (0E/84)", BLADE_WAIT, 0xFF, 0x0E, 0x84, 2, &[1, 0]);
            q(&d, "kbd brightness (03/83)", BLADE_WAIT, 0x1F, 0x03, 0x83, 3, &[1, 5, 0]);
            q(&d, "logo state", BLADE_WAIT, 0x1F, 0x03, 0x80, 3, &[1, 4, 0]);
        }
    }

    match Device::open(api, razer::PID_MOUSE_DOCK_PRO) {
        None => println!("Mouse Dock Pro: control interface not found"),
        Some(d) => {
            println!("Mouse Dock Pro  ({})", d.path);
            q(&d, "dock firmware", DOCK_WAIT, 0xFF, 0x00, 0x81, 2, &[]);
            q(&d, "dock brightness", DOCK_WAIT, 0xFF, 0x0F, 0x84, 3, &[1, 0, 0]);
            if let Some(r) = q(&d, "slots", DOCK_WAIT, 0x3F, 0x00, 0xBF, 0x1F, &[]) {
                let a = r.args();
                for s in 0..a[0].min(8) as usize {
                    let rec = &a[1 + s * 3..4 + s * 3];
                    println!("      -> slot {}: available={} pid={:02X}{:02X}", s + 1, rec[0], rec[1], rec[2]);
                }
            }
            println!("Basilisk V3 Pro (relay via dock, tid 1F)");
            q(&d, "mouse firmware", RELAY_WAIT, 0x1F, 0x00, 0x81, 2, &[]);
            if let Some(r) = q(&d, "battery", RELAY_WAIT, 0x1F, 0x07, 0x80, 2, &[]) {
                println!("      -> {}%", r.args()[1] as u32 * 100 / 255);
            }
            q(&d, "charging", RELAY_WAIT, 0x1F, 0x07, 0x84, 2, &[]);
            if let Some(r) = q(&d, "DPI", RELAY_WAIT, 0x1F, 0x04, 0x85, 7, &[1]) {
                let a = r.args();
                println!("      -> {}x{}", u16::from_be_bytes([a[1], a[2]]), u16::from_be_bytes([a[3], a[4]]));
            }
            q(&d, "DPI stages", RELAY_WAIT, 0x1F, 0x04, 0x86, 0x26, &[1]);
            q(&d, "poll rate (HyperPolling)", RELAY_WAIT, 0x1F, 0x00, 0xC0, 1, &[]);
            q(&d, "poll rate (plain)", RELAY_WAIT, 0x1F, 0x00, 0x85, 1, &[]);
            if let Some(r) = q(&d, "idle timer", RELAY_WAIT, 0x1F, 0x07, 0x83, 2, &[]) {
                println!("      -> {} s", u16::from_be_bytes([r.args()[0], r.args()[1]]));
            }
            q(&d, "low battery threshold", RELAY_WAIT, 0xFF, 0x07, 0x81, 1, &[]);
        }
    }

    match Device::open(api, razer::PID_COOLING_PAD) {
        None => println!("Cooling Pad: control interface not found"),
        Some(d) => {
            println!("Cooling Pad  ({})", d.path);
            q(&d, "firmware", PAD_WAIT, 0x1F, 0x00, 0x81, 2, &[]);
            q(&d, "brightness", PAD_WAIT, 0x1F, 0x0F, 0x84, 3, &[1, 0, 0]);
            match d.get_feature() {
                Ok(r) => {
                    let b = &r.0;
                    // docs: buffer[11..13] incl. report id => report[10..12]
                    println!("  plain GetFeature              {r:?}");
                    println!("      -> fan (commanded) {} rpm", u16::from_le_bytes([b[10], b[11]]) as u32 * 50);
                }
                Err(e) => println!("  plain GetFeature              ERROR: {e}"),
            }
        }
    }
}

fn main() {
    let api = HidApi::new().expect("hidapi init failed");
    // probe raw <pid> <tid> <class> <id> <size> [args...]   (all hex)
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().is_some_and(|a| a == "raw") {
        let n: Vec<u16> = argv[1..].iter().map(|a| u16::from_str_radix(a, 16).expect("hex")).collect();
        let b: Vec<u8> = n[1..].iter().map(|v| *v as u8).collect();
        let d = Device::open(&api, n[0]).expect("device not found");
        q(&d, "raw", RELAY_WAIT, b[0], b[1], b[2], b[3], &b[4..]);
        return;
    }
    // probe light <brightness 0-255> [R G B]: green or R G B on every device through the app's own
    // functions, then what each device reports back.
    if argv.first().is_some_and(|a| a == "light") {
        use synapse_lite::devices::{Blade, CoolingPad, Dock, Rgb};
        use synapse_lite::lighting::Effect;
        let b: u8 = argv[1].parse().expect("brightness");
        let c: Vec<u8> = argv[2..].iter().map(|a| a.parse().expect("0-255")).collect();
        let l = Effect::Static(if let [r, g, b] = c[..] { Rgb(r, g, b) } else { Rgb(0, 255, 0) });
        if let Some(d) = Blade::open(&api) {
            println!("blade {:?} {:?}", d.set_kbd_effect(&l).and(d.set_kbd_brightness(b)), d.kbd_effect());
            println!("      brightness {:?}", d.state().map(|s| s.kbd_brightness));
        }
        if let Some(d) = Dock::open(&api) {
            println!("dock  {:?} {:?} brightness {:?}", d.set_dock_effect(&l, b), d.dock_effect(), d.dock_brightness());
            println!("mouse {:?} {:?} brightness {:?}", d.set_mouse_effect(&l, b), d.mouse_effect(), d.mouse_brightness());
        }
        if let Some(d) = CoolingPad::open(&api) {
            println!("pad   {:?} {:?} brightness {:?}", d.set_effect(&l, b), d.effect(), d.brightness());
        }
        return;
    }
    if std::env::args().any(|a| a == "-q") {
        return queries(&api);
    }
    let mut devs: Vec<_> = api
        .device_list()
        .filter(|d| d.vendor_id() == 0x1532)
        .collect();
    devs.sort_by_key(|d| (d.product_id(), d.interface_number(), d.usage_page(), d.usage()));

    println!("PID   MI  UPage Usage   In  Out Feat  product / collection");
    for d in devs {
        let (i, o, f) = caps(d.path()).unwrap_or((0, 0, 0));
        let path = d.path().to_string_lossy();
        let col = path
            .split('#')
            .nth(1)
            .and_then(|s| s.split('&').find(|p| p.starts_with("Col")))
            .unwrap_or("-");
        println!(
            "{:04X}  {:<3} {:04X}  {:04X}  {:>4} {:>4} {:>4}  {} {}{}",
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
            d.usage(),
            i,
            o,
            f,
            d.product_string().unwrap_or(""),
            col,
            if f == 91 { "   <-- Razer control (91-byte feature report)" } else { "" }
        );
    }
    queries(&api);
}
