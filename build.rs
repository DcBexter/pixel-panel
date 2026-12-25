fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    // Windows loads what the program is linked with before it runs a line of it. LOAD_LIBRARY_SEARCH_SYSTEM32: not from
    // the folder of the program, which is often the one for downloads.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    #[cfg(windows)]
    if std::path::Path::new("packaging/icon.ico").exists() {
        winresource::WindowsResource::new().set_icon("packaging/icon.ico").compile().expect("icon");
    }
}
