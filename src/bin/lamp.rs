//! Diagnostic: describe HID LampArray (usage page 0x59) interfaces, read-only.
use std::ffi::CStr;
use synapse_lite::devices::Rgb;
use synapse_lite::lamps::LampArray;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::*;

fn main() {
    let api = hidapi::HidApi::new().unwrap();
    // lamp fill R G B: host control, one colour on every lamp. lamp auto: give control back.
    let a: Vec<String> = std::env::args().skip(1).collect();
    // lamp geo: lamp attributes, read-only. lamp sweep: short multi-update test, then auto.
    match a.first().map(String::as_str) {
        Some("geo") => return geo(&api),
        Some("sweep") => return sweep(&api),
        _ => {}
    }
    if let Some(cmd) = a.first() {
        let c: Vec<u8> = a[1..].iter().map(|v| v.parse().unwrap()).collect();
        let d = api.device_list().find(|d| d.vendor_id() == 0x1532 && d.usage_page() == 0x59).unwrap();
        let reports = match cmd.as_str() {
            "fill" => vec![vec![6, 0], vec![5, 1, 0, 0, 78, 0, c[0], c[1], c[2], 255]],
            _ => vec![vec![6, 1]],
        };
        for mut r in reports {
            r.resize(51, 0);
            let h = api.open_path(d.path()).unwrap();
            println!("{:02X?} {:?}", &r[..10], h.send_feature_report(&r));
        }
        return;
    }
    for d in api.device_list().filter(|d| d.vendor_id() == 0x1532 && d.usage_page() == 0x59) {
        println!("{:04X} {:?}", d.product_id(), d.path());
        unsafe { show(d.path()) };
    }
}

fn geo(api: &hidapi::HidApi) {
    let t = std::time::Instant::now();
    let l = LampArray::open(api).unwrap();
    println!("read in {:?}: {:?}", t.elapsed(), l.attributes());
    for (a, n) in l.lamp_attributes().iter().zip(l.lamps()) {
        println!(
            "{:3} x {:6} y {:6} z {:5} lat {:5} purp {:#04x} lv {:?} prog {} key {:#04x}  -> {:.3} {:.3}",
            a.id, a.x_um, a.y_um, a.z_um, a.latency_us, a.purposes, a.levels, a.programmable, a.input_binding, n.x, n.y
        );
    }
}

/// A white column sweeping left to right over a dim blue keyboard (~3 s),
/// then a range fill, then control goes back to the firmware.
fn sweep(api: &hidapi::HidApi) {
    let l = LampArray::open(api).unwrap();
    l.set_host_control(true).unwrap();
    let t = std::time::Instant::now();
    let mut frames = 0;
    while t.elapsed().as_secs_f32() < 3.0 {
        let pos = t.elapsed().as_secs_f32() / 3.0;
        let c: Vec<Rgb> = l.lamps().iter().map(|p| if (p.x - pos).abs() < 0.07 { Rgb(255, 255, 255) } else { Rgb(0, 0, 40) }).collect();
        let f = std::time::Instant::now();
        l.send_frame(&c).unwrap();
        if frames == 0 {
            println!("one multi-update frame: {:?}", f.elapsed());
        }
        frames += 1;
    }
    println!("{frames} frames in 3 s");
    l.send_frame(&vec![Rgb(255, 0, 0); l.lamps().len()]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(800));
    l.set_host_control(false).unwrap();
}

unsafe fn show(path: &CStr) {
    unsafe {
        let w: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        let mut h = INVALID_HANDLE_VALUE;
        for access in [GENERIC_READ | GENERIC_WRITE, 0] {
            h = CreateFileW(w.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
            println!("open access {access:#x}: {}", h != INVALID_HANDLE_VALUE);
            if h != INVALID_HANDLE_VALUE { break; }
        }
        let mut pp: PHIDP_PREPARSED_DATA = std::mem::zeroed();
        HidD_GetPreparsedData(h, &mut pp);
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        HidP_GetCaps(pp, &mut caps);
        let mut n = caps.NumberFeatureValueCaps;
        let mut v: Vec<HIDP_VALUE_CAPS> = vec![std::mem::zeroed(); n as usize];
        HidP_GetValueCaps(HidP_Feature, v.as_mut_ptr(), &mut n, pp);
        for c in &v {
            let u = if c.IsRange != 0 { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
            println!("value  id {} coll {:02X} usage {:02X} bits {} count {} max {}", c.ReportID, c.LinkUsage, u, c.BitSize, c.ReportCount, c.LogicalMax);
        }
        let mut n = caps.NumberFeatureButtonCaps;
        let mut b: Vec<HIDP_BUTTON_CAPS> = vec![std::mem::zeroed(); n as usize];
        HidP_GetButtonCaps(HidP_Feature, b.as_mut_ptr(), &mut n, pp);
        for c in &b {
            let u = if c.IsRange != 0 { c.Anonymous.Range.UsageMin } else { c.Anonymous.NotRange.Usage };
            println!("button id {} coll {:02X} usage {:02X}", c.ReportID, c.LinkUsage, u);
        }
        for id in 1..=2u8 {
            let mut buf = vec![0u8; caps.FeatureReportByteLength as usize];
            buf[0] = id;
            let ok = HidD_GetFeature(h, buf.as_mut_ptr().cast(), buf.len() as u32);
            println!("get feature {id}: {} {:02X?}", ok, &buf[..30]);
        }
        HidD_FreePreparsedData(pp);
        CloseHandle(h);
    }
}
