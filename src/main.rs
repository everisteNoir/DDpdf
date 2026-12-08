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
mod math;
mod pdf;
mod settings;

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::sync::Arc;

fn parse_startup_arguments<I>(args: I) -> (Vec<PathBuf>, Option<String>)
where
    I: IntoIterator<Item = OsString>,
{
    let mut startup_files = Vec::<PathBuf>::new();
    let mut requested_session_id = None;
    let mut args = args.into_iter();
    while let Some(argument) = args.next() {
        if argument == OsStr::new(settings::SESSION_WINDOW_ARGUMENT) {
            requested_session_id = args.next().and_then(|value| value.into_string().ok());
        } else {
            startup_files.push(PathBuf::from(argument));
        }
    }
    (startup_files, requested_session_id)
}

/// Another DDpdf window is open: leave it the documents to add as tabs and say
/// so. `false` when there is no window to take them (or none took them in time),
/// and this launch starts the app itself.
fn hand_over_to_running_window(files: &[PathBuf]) -> bool {
    if files.is_empty() || !settings::any_session_window_in_use() {
        return false;
    }
    let absolute: Vec<PathBuf> = files
        .iter()
        .filter_map(|file| file.canonicalize().ok())
        .collect();
    if absolute.is_empty() {
        return false;
    }
    let Some(request) = settings::post_open_request(&absolute) else {
        return false;
    };
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if !request.exists() {
            return true;
        }
    }
    settings::withdraw_open_request(&request);
    false
}

fn main() -> eframe::Result<()> {
    app::mark_process_start();
    // Headless engine benchmark; see `pdf::bench` and docs/hayro-migration.md.
    let mut arguments = std::env::args_os().skip(1).peekable();
    if arguments.peek().map(OsString::as_os_str) == Some(OsStr::new(pdf::bench::BENCH_ARGUMENT)) {
        std::process::exit(pdf::bench::run(arguments.skip(1)));
    }

    let (startup_files, requested_session_id) =
        parse_startup_arguments(std::env::args_os().skip(1));
    if requested_session_id.is_none() && hand_over_to_running_window(&startup_files) {
        return Ok(());
    }
    let icon = image::load_from_memory(include_bytes!("../assets/ddpdf-icon-256.png"))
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
        .with_min_inner_size([420.0, 480.0])
        // DDpdf draws its own title row with tabs and window buttons.
        .with_decorations(false)
        .with_icon(Arc::new(icon_data));
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    eframe::run_native(
        "DDpdf",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::DdPdfApp::new(
                cc,
                startup_files,
                requested_session_id,
            )))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::parse_startup_arguments;
    use std::ffi::OsString;
    use std::path::PathBuf;

    #[test]
    fn internal_session_argument_is_not_opened_as_a_pdf() {
        let args = [
            OsString::from("--ddpdf-session-window"),
            OsString::from("window-123"),
            OsString::from(r"C:\PDFs\new-document.pdf"),
        ];

        let (files, session_id) = parse_startup_arguments(args);
        assert_eq!(session_id.as_deref(), Some("window-123"));
        assert_eq!(files, vec![PathBuf::from(r"C:\PDFs\new-document.pdf")]);
    }

    #[test]
    fn ordinary_pdf_arguments_remain_unchanged() {
        let args = [
            OsString::from(r"C:\PDFs\one.pdf"),
            OsString::from(r"C:\PDFs\two.pdf"),
        ];

        let (files, session_id) = parse_startup_arguments(args);
        assert!(session_id.is_none());
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], PathBuf::from(r"C:\PDFs\one.pdf"));
        assert_eq!(files[1], PathBuf::from(r"C:\PDFs\two.pdf"));
    }
}
