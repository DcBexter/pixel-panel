fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    #[cfg(windows)]
    if std::path::Path::new("packaging/icon.ico").exists() {
        winresource::WindowsResource::new().set_icon("packaging/icon.ico").compile().expect("icon");
    }
}
