#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=assets/ddpdf.ico");

    let mut resources = winres::WindowsResource::new();
    resources
        .set_icon("assets/ddpdf.ico")
        .set("FileDescription", "DDpdf — DarkDragon PDF")
        .set("ProductName", "DDpdf")
        .set("CompanyName", "DDpdf Project")
        .set("OriginalFilename", "ddpdf.exe")
        .set("InternalName", "ddpdf");

    resources
        .compile()
        .expect("Failed to embed DDpdf Windows icon and version resources");
}

#[cfg(not(windows))]
fn main() {
    println!("cargo:rerun-if-changed=assets/ddpdf.ico");
}
