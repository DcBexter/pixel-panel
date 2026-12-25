fn main() {
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    let target = |name: &str| std::env::var(name).unwrap_or_default();
    // Windows loads what the program is linked with before it runs a line of it. LOAD_LIBRARY_SEARCH_SYSTEM32: not from
    // the folder of the program, which is often the one for downloads.
    if target("CARGO_CFG_TARGET_ENV") == "msvc" {
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    #[cfg(windows)]
    if target("CARGO_CFG_TARGET_OS") == "windows" {
        winresource::WindowsResource::new().set_icon("packaging/icon.ico").compile().expect("icon");
    }
}
