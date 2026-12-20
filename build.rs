fn main() {
    println!("cargo:rerun-if-changed=assets/icons/landrop.ico");

    // Build scripts run on the host. Check the *target* OS so cross-compiling
    // Linux binaries from Windows does not try to embed a Windows icon.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icons/landrop.ico");
        resource.set("FileDescription", "LanDrop - 局域网文件共享");
        resource.set("ProductName", "LanDrop");
        resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
        resource.set("LegalCopyright", "Copyright (c) 2026 LanDrop contributors");
        resource
            .compile()
            .expect("failed to compile Windows icon resources (is rc.exe available?)");
    }
}
