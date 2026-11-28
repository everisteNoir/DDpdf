fn main() {
    println!("cargo:rerun-if-changed=assets/ddpdf.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let mut resource = winres::WindowsResource::new();
    resource
        .set_icon("assets/ddpdf.ico")
        .set("FileDescription", "DDpdf - DarkDragon PDF")
        .set("ProductName", "DDpdf")
        .set("CompanyName", "EveristeNoir")
        .set("OriginalFilename", "ddpdf.exe")
        .set("ProductVersion", env!("CARGO_PKG_VERSION"))
        .set("FileVersion", env!("CARGO_PKG_VERSION"));

    resource.compile().expect(
        "failed to embed DDpdf Windows icon resources; check that Windows SDK rc.exe is installed",
    );
}
