fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../Cargo.toml");
    println!("cargo::rerun-if-changed=../assets/marimba-markdown.ico");
    // The app's icon and name, as the app's own exe has them: the launcher is what people run.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../assets/marimba-markdown.ico");
        resource.set("FileDescription", "Marimba Markdown");
        resource.set("ProductName", "Marimba Markdown");
        // The app's version, not the launcher's own: every signed exe of a release must have the
        // same product version (SignPath Foundation's terms).
        let version = app_version();
        resource.set("ProductVersion", &version);
        resource.set("FileVersion", &version);
        let number = version_number(&version);
        resource.set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
        resource.set_version_info(winresource::VersionInfo::FILEVERSION, number);
        resource
            .compile()
            .expect("failed to embed the app icon (needs the Windows SDK's rc.exe)");
    }
}

/// The app's version, from the `[package]` part of its Cargo.toml.
fn app_version() -> String {
    let manifest = std::fs::read_to_string("../Cargo.toml").expect("the app's Cargo.toml");
    manifest
        .lines()
        .skip_while(|line| line.trim() != "[package]")
        .skip(1)
        .take_while(|line| !line.starts_with('['))
        .find_map(|line| line.strip_prefix("version = \"")?.split('"').next())
        .expect("a version in the app's Cargo.toml")
        .to_string()
}

/// "1.2.3" as Windows' version resource has it: 16 bits for each of four parts.
fn version_number(version: &str) -> u64 {
    let release = version.split(['-', '+']).next().unwrap_or_default();
    let mut parts = release
        .split('.')
        .map(|part| part.parse::<u16>().expect("a number in the app's version"));
    (0..4).fold(0, |number, _| (number << 16) | u64::from(parts.next().unwrap_or(0)))
}
