//! Embeds the icon, the version shown in Explorer, and the manifest: per-monitor DPI, long paths,
//! modern dialogs.
fn main() {
    println!("cargo:rerun-if-changed=paddock.manifest");
    println!("cargo:rerun-if-changed=installer/paddock.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let manifest = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("paddock.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
        let mut r = winresource::WindowsResource::new();
        r.set_icon("installer/paddock.ico").set("ProductName", "Paddock").set("FileDescription", "Paddock").set("LegalCopyright", "MIT License");
        r.compile().expect("the Windows SDK compiles the resources");
    }
}
