//! Puts the app icon and the version into the exe (Explorer, pinned taskbar button).

fn main() {
    println!("cargo:rerun-if-changed=assets/rsdraw.ico");
    println!("cargo:rerun-if-changed=VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rsdraw.ico");
        // `VERSION` (`vX.Y`) names the release; the version in `Cargo.toml` is not kept up
        let text = std::fs::read_to_string("VERSION").expect("no VERSION file");
        let version = text.trim().trim_start_matches('v');
        let mut parts = version.split('.').map(|p| p.parse::<u16>().expect("VERSION is not vX.Y"));
        let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        let number = u64::from(major) << 48 | u64::from(minor) << 32;
        res.set("FileVersion", version);
        res.set("ProductVersion", version);
        res.set_version_info(winresource::VersionInfo::FILEVERSION, number);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
        res.compile().expect("could not add the app icon to the exe");
    }
}
