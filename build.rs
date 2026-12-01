fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icon.ico");
        res.set("ProductName", "Hotline Miami Russian Fix");
        res.set("FileDescription", "Русификатор Hotline Miami");
        res.set("OriginalFilename", "HotlineMiamiRUS.exe");
        res.compile().expect("failed to compile resources");
    }
}
