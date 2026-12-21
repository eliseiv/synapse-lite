//! Diagnostic: print telemetry once a second. `sensors load` adds a 12 s CPU
//! load in the middle to check that the temperature follows the processor.
use std::time::{Duration, Instant};
use synapse_lite::sensors::{Cpu, Gpu, cpu_name};

fn main() {
    let with_load = std::env::args().any(|a| a == "load");
    let cpu = Cpu::new().expect("PDH");
    let gpu = Gpu::new();
    println!("{} / {}", cpu_name(), gpu.as_ref().map_or("no NVIDIA GPU", |g| &g.name));
    for i in 0..if with_load { 26 } else { 4 } {
        if with_load && i == 4 {
            println!("-- load on");
            for _ in 0..std::thread::available_parallelism().map_or(8, |n| n.get()) {
                std::thread::spawn(|| {
                    let t = Instant::now();
                    let mut x = 1.0f64;
                    while t.elapsed() < Duration::from_secs(12) {
                        for _ in 0..10_000 {
                            x = std::hint::black_box((x * 1.000001).sqrt() + 1.0);
                        }
                    }
                });
            }
        }
        std::thread::sleep(Duration::from_secs(1));
        println!("{i:>2} cpu {:?}", cpu.read());
        if i % 8 == 0 {
            println!("   gpu {:?}", gpu.as_ref().map(|g| g.read()));
        }
    }
}
