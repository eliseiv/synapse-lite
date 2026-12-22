//! Embeds the program icon so Explorer, Start and the taskbar show the same
//! icon as the tray, and picks the device pictures: `assets/<name>.png` when
//! it exists (not part of the repository), else `assets/placeholder/`.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets");
    let out = std::env::var("OUT_DIR").expect("OUT_DIR");
    for name in ["pad", "blade", "blade_top", "dock", "mouse"] {
        let own = format!("assets/{name}.png");
        let src = if Path::new(&own).exists() { own } else { format!("assets/placeholder/{name}.png") };
        std::fs::copy(&src, Path::new(&out).join(format!("{name}.png"))).unwrap_or_else(|e| panic!("{src}: {e}"));
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        // Windows shows the description when hovering over the taskbar button.
        res.set("FileDescription", "Synapse Lite");
        res.set("ProductName", "Synapse Lite");
        res.compile().expect("icon resource");
    }
}
