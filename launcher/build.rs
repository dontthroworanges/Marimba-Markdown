fn main() {
    // The app's icon and name, as the app's own exe has them: the launcher is what people run.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../assets/marimba-markdown.ico");
        resource.set("FileDescription", "Marimba Markdown");
        resource.set("ProductName", "Marimba Markdown");
        resource
            .compile()
            .expect("failed to embed the app icon (needs the Windows SDK's rc.exe)");
    }
}
