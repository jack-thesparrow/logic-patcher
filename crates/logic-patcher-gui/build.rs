//! Embed the application icon (and version info) into the Windows binary
//! so Explorer, the taskbar, and Alt-Tab show it. No-op on other platforms.

#[cfg(windows)]
fn main() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let icon_path = manifest_dir.join("../../assets/icon.ico");
    println!("cargo:rerun-if-changed={}", icon_path.display());
    let mut res = winres::WindowsResource::new();
    res.set_icon(icon_path.to_str().expect("icon path is valid UTF-8"));
    res.set("ProductName", "Logic Patcher");
    res.set(
        "FileDescription",
        "Logic Patcher — patch student identity in .logic files",
    );
    res.set("LegalCopyright", "Copyright (c) Rahul Tudu");
    if let Err(err) = res.compile() {
        eprintln!("warning: failed to embed Windows resources: {err}");
    }
}

#[cfg(not(windows))]
fn main() {}
