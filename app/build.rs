fn main() {
    println!("cargo:rerun-if-changed=../assets/deepl-rust.ico");
    println!("cargo:rerun-if-changed=../assets/icons");
    // winresource is a build dependency only on Windows hosts (Cargo.toml), so the call is too.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        // Resource id 1 is what the tray loads at run time. GPUI brings its own manifest (DPI
        // awareness, common controls), so DeepL Rust's is not added: two would not link.
        resource
            .set_icon_with_id("../assets/deepl-rust.ico", "1")
            .set("FileDescription", "DeepL Rust")
            .set("ProductName", "DeepL Rust")
            .set("OriginalFilename", "deepl-rust.exe")
            .set("LegalCopyright", "MIT License. Not affiliated with DeepL SE.");
        resource.compile().expect("Windows resources compile");
    }
}
