//! Puts the app icon into the exe (Explorer, pinned taskbar button).

fn main() {
    println!("cargo:rerun-if-changed=assets/rsdraw.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rsdraw.ico");
        res.compile().expect("could not add the app icon to the exe");
    }
}
