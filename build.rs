fn main() {
    windows_reactor_setup::as_self_contained();

    // The Fluent icon font, beside the exe as the runtime is, where the icons ask for it
    // (`ms-appx:///`, the exe's folder): the profile's folder, the one OUT_DIR's `build` folder
    // is in (target/<profile>/build/<crate>-<hash>/...).
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let profile = out
        .ancestors()
        .find(|folder| folder.file_name().is_some_and(|name| name == "build"))
        .and_then(std::path::Path::parent);
    if let Some(folder) = profile {
        let font = "FluentSystemIcons-Regular.ttf";
        std::fs::copy(format!("assets/{font}"), folder.join(font))
            .expect("failed to copy the icon font beside the exe");
    }

    // The app's icon, for the exe in Explorer, shortcuts and the taskbar. No rerun-if-changed:
    // that would stop the default rerun on any change, which the runtime copy above relies on.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/article-manager.ico");
        // Markdown files' icon in Explorer (see src/app/default_app.rs, FILE_ICON_ID).
        resource.set_icon_with_id("assets/markdown-file.ico", "2");
        // Task Manager and Explorer show these; they would otherwise be the crate's name.
        resource.set("FileDescription", "SharePoint Article Manager");
        resource.set("ProductName", "SharePoint Article Manager");
        resource
            .compile()
            .expect("failed to embed the app icon (needs the Windows SDK's rc.exe)");
    }
}
