fn main() {
    // The app's icon and name, as the app's own exe has them: the launcher is what people run.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("../assets/article-manager.ico");
        resource.set("FileDescription", "SharePoint Article Manager");
        resource.set("ProductName", "SharePoint Article Manager");
        resource
            .compile()
            .expect("failed to embed the app icon (needs the Windows SDK's rc.exe)");
    }
}
