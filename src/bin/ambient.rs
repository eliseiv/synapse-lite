//! Diagnostic: CPU cost of Ambient screen sampling at its normal rate.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

fn cpu_time() -> Duration {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    Duration::from_nanos((t(k) + t(u)) * 100)
}

fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(10);
    let mut s = synapse_lite::ambient::Sampler::new(16, 9).expect("sampler");
    let t = Instant::now();
    let g = s.grab().expect("grab");
    println!("first grab {:?}, centre pixel {:?}", t.elapsed(), g.pixels[4 * 16 + 8]);

    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        s2.store(true, Ordering::Relaxed);
    });
    let (cpu0, wall0) = (cpu_time(), Instant::now());
    let mut n = 0u32;
    let mut grab_max = Duration::ZERO;
    let mut last = Instant::now();
    synapse_lite::ambient::run(16, 9, stop, |_| {
        n += 1;
        grab_max = grab_max.max(last.elapsed());
        last = Instant::now();
    });
    let (cpu, wall) = (cpu_time() - cpu0, wall0.elapsed());
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    println!(
        "{n} grabs in {wall:.1?} ({:.1} Hz); CPU {cpu:.2?} = {:.2}% of one core, {:.2}% of {cores} cores; {:.2} ms per grab",
        n as f32 / wall.as_secs_f32(),
        cpu.as_secs_f32() / wall.as_secs_f32() * 100.0,
        cpu.as_secs_f32() / wall.as_secs_f32() * 100.0 / cores as f32,
        cpu.as_secs_f32() * 1000.0 / n as f32
    );
}
