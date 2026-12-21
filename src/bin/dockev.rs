//! Prints what a Razer device sends on its interfaces for N seconds (default 20).
//! dockev [secs] [pid hex, default 00A4 = Mouse Dock Pro]
fn main() {
    let secs: u64 = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(20);
    let pid = std::env::args().nth(2).and_then(|a| u16::from_str_radix(&a, 16).ok()).unwrap_or(0x00A4);
    let api = hidapi::HidApi::new().expect("hidapi");
    let devs: Vec<_> = api
        .device_list()
        .filter(|d| d.vendor_id() == 0x1532 && d.product_id() == pid)
        .filter_map(|d| {
            println!("open if={} page={:04X} usage={:04X}", d.interface_number(), d.usage_page(), d.usage());
            d.open_device(&api).ok().map(|h| (d.interface_number(), d.usage_page(), h))
        })
        .collect();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut buf = [0u8; 64];
    while std::time::Instant::now() < end {
        for (i, p, d) in &devs {
            if let Ok(n) = d.read_timeout(&mut buf, 20) {
                if n > 0 {
                    println!("if{i} {p:04X}: {:02X?}", &buf[..n.min(8)]);
                }
            }
        }
    }
}
