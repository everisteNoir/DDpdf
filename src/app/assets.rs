//! Fonts, application icons and the logo.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn filename_text(
        &self,
        text: impl Into<String>,
        size: f32,
    ) -> egui::RichText {
        let text = egui::RichText::new(text);
        let palette = self.palette();
        if palette.classic {
            text.font(super::ui::theme::text_font(&palette, size))
        } else if self.settings.use_system_filename_font && self.system_filename_font_available {
            text.font(egui::FontId::new(
                size,
                egui::FontFamily::Name("ddpdf_system_filename".into()),
            ))
        } else {
            text
        }
    }

    /// Makes the logo shown in the title row and on the start page follow the
    /// application icon chosen in Settings (a built-in one or an imported file);
    /// with the default icon it is the dragon head.
    pub(in crate::app) fn refresh_logo(&mut self, ctx: &egui::Context) {
        let chosen = self
            .settings
            .app_icon_path
            .as_deref()
            .and_then(load_icon_data_from_path)
            .or_else(|| {
                (self.settings.app_icon_variant != AppIconVariant::Crimson)
                    .then(|| load_embedded_icon(self.settings.app_icon_variant))
                    .flatten()
            });
        let image = match chosen {
            Some(icon) => ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            None => {
                let Ok(head) =
                    image::load_from_memory(include_bytes!("../../assets/dragon-head-256.png"))
                else {
                    return;
                };
                let head = head.into_rgba8();
                ColorImage::from_rgba_unmultiplied(
                    [head.width() as usize, head.height() as usize],
                    head.as_raw(),
                )
            }
        };
        self.dragon_logo = ctx.load_texture("ddpdf-logo", image, TextureOptions::LINEAR);
    }

    pub(in crate::app) fn paint_dragon_logo(&self, ui: &mut egui::Ui, size: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
        let rounding = if self.palette().classic { 0.0 } else { 7.0 };
        ui.painter()
            .rect_filled(rect, rounding, Color32::from_rgb(239, 239, 234));
        ui.painter().image(
            self.dragon_logo.id(),
            rect.shrink(2.0),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

pub(in crate::app) fn store_custom_icon(source: &std::path::Path) -> Result<PathBuf, String> {
    let extension = source
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase)
        .ok_or_else(|| "Choose an application icon in PNG or ICO format.".to_owned())?;
    if extension != "png" && extension != "ico" {
        return Err("Only PNG and Windows ICO application icons are supported.".to_owned());
    }

    let config_dir = crate::settings::config_directory()
        .ok_or_else(|| "Could not determine the application config directory.".to_owned())?;
    let icon_dir = config_dir.join("appearance");
    std::fs::create_dir_all(&icon_dir)
        .map_err(|error| format!("Could not create icon settings directory: {error}"))?;
    let destination = icon_dir.join(format!("custom-icon.{extension}"));

    let source = source
        .canonicalize()
        .unwrap_or_else(|_| source.to_path_buf());
    let destination_existing = destination.canonicalize().ok();
    if destination_existing.as_deref() != Some(source.as_path()) {
        std::fs::copy(&source, &destination)
            .map_err(|error| format!("Could not store the custom application icon: {error}"))?;
    }

    // Keep only the currently selected custom format so switching between PNG
    // and ICO does not leave stale copies in the appearance directory.
    let unused_extension = if extension == "png" { "ico" } else { "png" };
    let unused_icon = icon_dir.join(format!("custom-icon.{unused_extension}"));
    let _ = std::fs::remove_file(unused_icon);

    Ok(destination)
}

/// Decode a custom PNG or Windows ICO into the single RGBA image expected by
/// egui/winit. Keep the decoder's image at its original dimensions to avoid
/// unnecessary resampling and preserve transparent pixels.
pub(in crate::app) fn load_icon_data_from_path(path: &str) -> Option<egui::IconData> {
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let decoded = reader.decode().ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return None;
    }
    Some(egui::IconData {
        rgba: decoded.into_raw(),
        width,
        height,
    })
}

pub(in crate::app) fn load_embedded_icon(variant: AppIconVariant) -> Option<egui::IconData> {
    let bytes: &[u8] = match variant {
        AppIconVariant::Crimson => include_bytes!("../../assets/icons/ddpdf-primary-256.png"),
        AppIconVariant::Obsidian => include_bytes!("../../assets/icons/ddpdf-obsidian-256.png"),
        AppIconVariant::Ivory => include_bytes!("../../assets/icons/ddpdf-ivory-256.png"),
        AppIconVariant::Frost => include_bytes!("../../assets/icons/ddpdf-frost-256.png"),
        AppIconVariant::Ember => include_bytes!("../../assets/icons/ddpdf-ember-256.png"),
        AppIconVariant::Christmas => include_bytes!("../../assets/icons/ddpdf-christmas-256.png"),
    };
    let decoded = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = decoded.dimensions();
    Some(egui::IconData {
        rgba: decoded.into_raw(),
        width,
        height,
    })
}

pub(in crate::app) fn install_system_filename_font(ctx: &egui::Context) -> bool {
    // Keep typography entirely system-provided: no extra font assets are bundled
    // and no font decoding work is performed during normal UI frames.
    let mut fonts = egui::FontDefinitions::default();

    let system_font_name = "ddpdf_system_filename".to_owned();
    let system_filename_available = first_readable_font(&system_filename_font_candidates())
        .map(|bytes| {
            fonts
                .font_data
                .insert(system_font_name.clone(), egui::FontData::from_owned(bytes));
            let fallbacks = fonts
                .families
                .get(&egui::FontFamily::Proportional)
                .cloned()
                .unwrap_or_default();
            let mut family = Vec::with_capacity(fallbacks.len() + 1);
            family.push(system_font_name.clone());
            family.extend(fallbacks);
            fonts.families.insert(
                egui::FontFamily::Name(system_font_name.clone().into()),
                family,
            );
            if let Some(proportional) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                proportional.insert(0, system_font_name.clone());
            }
            true
        })
        .unwrap_or(false);

    // Tahoma is a good match for compact Windows-era desktop interfaces. On
    // other systems prefer metrically compatible Arial/Liberation Sans faces.
    // If unavailable, the family still exists and falls back to egui's built-in
    // proportional font, so Classic works offline and on minimal installations.
    let classic_font_name = "ddpdf_classic_ui_font".to_owned();
    let classic_fallbacks = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut classic_family = Vec::with_capacity(classic_fallbacks.len() + 1);
    if let Some(bytes) = first_readable_font(&classic_ui_font_candidates()) {
        fonts
            .font_data
            .insert(classic_font_name.clone(), egui::FontData::from_owned(bytes));
        classic_family.push(classic_font_name);
    }
    classic_family.extend(classic_fallbacks);
    fonts.families.insert(
        egui::FontFamily::Name("ddpdf_classic_ui".into()),
        classic_family,
    );

    if let Some(bytes) = first_readable_font(&monospace_font_candidates()) {
        let mono_name = "ddpdf_system_mono".to_owned();
        fonts
            .font_data
            .insert(mono_name.clone(), egui::FontData::from_owned(bytes));
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.insert(0, mono_name);
        }
    }

    ctx.set_fonts(fonts);
    system_filename_available
}

fn system_filename_font_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::<PathBuf>::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let fonts = PathBuf::from(windir).join("Fonts");
            candidates.push(fonts.join("segoeui.ttf"));
            candidates.push(fonts.join("arial.ttf"));
            candidates.push(fonts.join("tahoma.ttf"));
        }
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\segoeui.ttf"));
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ));
        candidates.push(PathBuf::from("/Library/Fonts/Arial.ttf"));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ));
    }
    candidates
}

fn classic_ui_font_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::<PathBuf>::new();
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let fonts = PathBuf::from(windir).join("Fonts");
            candidates.push(fonts.join("tahoma.ttf"));
            candidates.push(fonts.join("arial.ttf"));
        }
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\tahoma.ttf"));
        candidates.push(PathBuf::from(r"C:\Windows\Fonts\arial.ttf"));
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push(PathBuf::from(
            "/System/Library/Fonts/Supplemental/Arial.ttf",
        ));
        candidates.push(PathBuf::from("/Library/Fonts/Arial.ttf"));
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/liberation2/LiberationSans-Regular.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ));
        candidates.push(PathBuf::from(
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ));
    }
    candidates
}

fn first_readable_font(candidates: &[PathBuf]) -> Option<Vec<u8>> {
    candidates.iter().find_map(|path| std::fs::read(path).ok())
}

/// Monospace font for page numbers, percentages and shortcut hints.
fn monospace_font_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::with_capacity(2);
    #[cfg(target_os = "windows")]
    if let Some(windir) = std::env::var_os("WINDIR") {
        let fonts = PathBuf::from(windir).join("Fonts");
        candidates.push(fonts.join("CascadiaMono.ttf"));
        candidates.push(fonts.join("consola.ttf"));
    }
    #[cfg(target_os = "macos")]
    candidates.push(PathBuf::from("/System/Library/Fonts/SFNSMono.ttf"));
    #[cfg(target_os = "linux")]
    candidates.push(PathBuf::from(
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ));
    candidates
}
