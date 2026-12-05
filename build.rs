fn main() {
    println!("cargo:rerun-if-changed=assets/ddpdf.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    embed_windows_resources();
}

// `winres` is a Windows-host build dependency, so it only exists when the
// build script itself is compiled on Windows.
#[cfg(windows)]
fn embed_windows_resources() {
    let mut resource = winres::WindowsResource::new();
    resource
        .set_icon("assets/ddpdf.ico")
        .set("FileDescription", "DDpdf - DarkDragon PDF")
        .set("ProductName", "DDpdf")
        .set("CompanyName", "DDpdf contributors")
        .set("OriginalFilename", "ddpdf.exe")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", env!("CARGO_PKG_VERSION"));

    resource.compile().expect(
        "failed to embed DDpdf Windows icon resources; check that Windows SDK rc.exe is installed",
    );
}

#[cfg(not(windows))]
fn embed_windows_resources() {
    println!("cargo:warning=Cross-compiling for Windows from a non-Windows host: the icon and version resources are not embedded.");
}
