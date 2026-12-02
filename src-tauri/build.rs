fn main() {
    // Release builds ask for administrator rights; debug builds (tauri dev, cargo test)
    // run as the caller so they work from a normal terminal.
    let manifest = if std::env::var("PROFILE").as_deref() == Ok("release") {
        include_str!("manifests/release.manifest")
    } else {
        include_str!("manifests/dev.manifest")
    };
    println!("cargo:rerun-if-changed=manifests");

    let windows = tauri_build::WindowsAttributes::new().app_manifest(manifest);
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to run tauri-build");
}
