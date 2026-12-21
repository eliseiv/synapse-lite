//! Live check of mouse commands through the dock: write, read back, restore.
//! `mousetest scan` also runs a pairing scan (the mouse drops off ~10 s).
use synapse_lite::devices::{Dock, scan_results};

fn main() {
    if std::env::args().any(|a| a == "scan") {
        return scan();
    }
    let api = hidapi::HidApi::new().unwrap();
    let d = Dock::open(&api).expect("dock");
    let before = d.mouse_state().expect("mouse asleep?");
    println!("before: poll {} Hz, low {}%, calibration {:?}", before.poll_hz, before.low_battery_pct, before.calibration);

    for (asym, dist, lift, land) in [(false, 1, 13, 12), (false, 3, 13, 12), (true, 0, 13, 12), (true, 0, 26, 25), (true, 0, 2, 1)] {
        let r = d.set_calibration(asym, dist.max(1), lift, land);
        println!("calibration set ({asym}, {dist}, {lift}, {land}) {r:?} -> {:?}", d.calibration());
    }
    let (a, dist) = before.calibration.unwrap_or((false, 2));
    println!("restore calibration {:?} -> {:?}", d.set_calibration(a, dist, 13, 12), d.calibration());

    for p in [50u8, 100, 5] {
        let r = d.set_low_battery(p);
        println!("low battery {p}% {r:?} -> {:?}", d.mouse_state().map(|s| s.low_battery_pct));
    }
    println!("restore low {:?}", d.set_low_battery(before.low_battery_pct));

    println!("poll 1000 {:?} -> {:?}", d.set_poll_rate(1000), d.mouse_state().map(|s| s.poll_hz));
    println!("restore poll {:?} -> {:?}", d.set_poll_rate(before.poll_hz), d.mouse_state().map(|s| s.poll_hz));

}

fn scan() {
    let api = hidapi::HidApi::new().unwrap();
    let d = Dock::open(&api).expect("dock");
    println!("linked before: {:04X?}", d.linked_mouse());
    println!("scan start {:?}", d.start_scan());
    println!("found {:04X?}", scan_results(&api, 15));
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if let Ok(Some(p)) = d.linked_mouse() {
            println!("linked after: {p:04X}");
            return;
        }
    }
    println!("mouse did not come back within 10 s: {:?}", d.linked_mouse());
}
