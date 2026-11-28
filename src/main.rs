#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Unsafe code is denied project-wide. The one small Windows message hook used
// to preserve Precision Touchpad's synthetic Ctrl+wheel flag is isolated in
// `windows_touchpad.rs` and reviewed separately.
#![deny(unsafe_code)]

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod windows_touchpad;

mod app;
mod color;
mod pdf;
mod settings;

use std::path::PathBuf;
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    let startup_files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let icon = image::load_from_memory(include_bytes!("../assets/ddpdf-icon.png"))
        .expect("embedded DDpdf application icon must be a valid PNG")
        .into_rgba8();
    let icon_width = icon.width();
    let icon_height = icon.height();
    let icon_data = eframe::egui::IconData {
        rgba: icon.into_raw(),
        width: icon_width,
        height: icon_height,
    };
    let viewport = eframe::egui::ViewportBuilder::default()
        .with_title("DDpdf — DarkDragon PDF")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([760.0, 520.0])
        .with_icon(Arc::new(icon_data));
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "DDpdf",
        options,
        Box::new(move |cc| Ok(Box::new(app::DdPdfApp::new(cc, startup_files)))),
    )
}
