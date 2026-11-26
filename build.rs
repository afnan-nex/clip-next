fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=packaging/app.manifest");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = env!("CARGO_PKG_VERSION");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set_manifest_file("packaging/app.manifest");
        res.set("FileDescription", "Universal Recorder");
        res.set("ProductName", "Universal Recorder");
        res.set("FileVersion", version);
        res.set("ProductVersion", version);
        res.compile().expect("Failed to compile Windows resources");
    }
}
