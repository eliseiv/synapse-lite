//! Diagnostic: print the laptop panel as the display module sees it (read-only).
fn main() {
    match synapse_lite::display::panel() {
        Some(p) => println!(
            "adapter: {}\n{}x{} @ {} Hz\nrates: {:?}\ndiscrete only: {}\nbattery rate: {:?}",
            p.adapter, p.width, p.height, p.hz, p.rates, p.discrete_only(), p.battery_hz()
        ),
        None => println!("no display"),
    }
}
