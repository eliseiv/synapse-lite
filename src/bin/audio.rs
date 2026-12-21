//! Diagnostic: print what the audio module sees (read-only).
use synapse_lite::audio;

fn main() {
    match audio::default_playback() {
        Some(e) => println!("default: {} [{:?}, form factor {}]\n  id: {}", e.name, e.kind(), e.form_factor, e.id),
        None => println!("default: none"),
    }
    println!("volume: {:?}  muted: {:?}", audio::volume(), audio::muted());
    if let Some(m) = audio::PeakMeter::new() {
        let peaks: Vec<String> = (0..10)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(33));
                format!("{:.2}", m.peak())
            })
            .collect();
        println!("peak: {}", peaks.join(" "));
    }
    println!("render endpoints (active):");
    for e in audio::render_endpoints(false) {
        println!("  {} [{:?}] thx={} {}", e.name, e.kind(), e.is_thx(), e.id);
    }
    println!("THX device: {:?}", audio::thx_device());
    println!("THX is default: {}", audio::thx_enabled());
    println!("THX service (VSSrv): {:?}", audio::thx_service());
    println!("THX saved state: {:?}", audio::thx_state());
}
