fn main() {
    #[cfg(windows)]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico").set("ProductName", "Markdocs").set("FileDescription", "Markdocs");
        r.compile().expect("no se pudieron incrustar los recursos de Windows");
    }
    println!("cargo::rerun-if-changed=assets/icon.ico");
}
