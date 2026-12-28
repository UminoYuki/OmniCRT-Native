fn main() {
    println!("cargo:rerun-if-changed=app.manifest");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let manifest = std::path::Path::new(&dir).join("app.manifest");
        println!("cargo:rustc-link-arg-bin=omnicrt-native=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bin=omnicrt-native=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}