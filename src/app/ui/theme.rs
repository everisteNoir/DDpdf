//! Low-cost palettes and egui styles for the Modern and Classic 2010 interfaces.
//!
//! Visual style and Dark / Light colour mode are independent preferences. The
//! Classic palette uses flat fills, square corners and no blurred shadows.

use crate::app::*;

#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct Palette {
    /// Window background behind the application surfaces.
    pub canvas: Color32,
    /// The title row that holds the document tabs.
    pub title_bar: Color32,
    /// Floating cards: sidebar, dock, menus.
    pub card: Color32,
    /// Raised controls on a card: the active tab, the search pill.
    pub raised: Color32,
    pub hover: Color32,
    /// Hairline borders around cards and controls.
    pub stroke: Color32,
    pub stroke_strong: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub text_soft: Color32,
    pub text_muted: Color32,
    /// Field background inside a card (search field).
    pub field: Color32,
    /// The page-number box: a visible surface for an editable control.
    pub page_field: Color32,
    pub danger: Color32,
    /// Main surface corner radius. Classic mode uses nearly square corners.
    pub card_rounding: f32,
    /// Small control corner radius used by custom-painted chrome.
    pub control_rounding: f32,
    /// Enables the compact, flat Classic 2010 treatment.
    pub classic: bool,
}

pub(in crate::app) const ACCENT: Color32 = Color32::from_rgb(0xE1, 0x1D, 0x48);

pub(in crate::app) fn palette(style: UiStyle, theme: UiTheme) -> Palette {
    match (style, theme) {
        (UiStyle::Modern, UiTheme::Dark) => Palette {
            canvas: Color32::from_rgb(0x0A, 0x0A, 0x0C),
            title_bar: Color32::from_rgb(0x07, 0x07, 0x08),
            card: Color32::from_rgb(0x13, 0x13, 0x16),
            raised: Color32::from_rgb(0x1B, 0x1B, 0x1F),
            hover: Color32::from_rgb(0x23, 0x23, 0x28),
            stroke: Color32::from_white_alpha(20),
            stroke_strong: Color32::from_white_alpha(41),
            accent: ACCENT,
            text: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            text_soft: Color32::from_rgb(0xD4, 0xD4, 0xD8),
            text_muted: Color32::from_rgb(0xA1, 0xA1, 0xAA),
            field: Color32::from_rgb(0x0E, 0x0E, 0x10),
            page_field: Color32::from_rgb(0x27, 0x27, 0x2A),
            danger: Color32::from_rgb(0xF8, 0x71, 0x71),
            card_rounding: 16.0,
            control_rounding: 8.0,
            classic: false,
        },
        (UiStyle::Modern, UiTheme::Light) => Palette {
            canvas: Color32::from_rgb(0xEC, 0xEC, 0xEF),
            title_bar: Color32::from_rgb(0xE2, 0xE2, 0xE6),
            card: Color32::from_rgb(0xFA, 0xFA, 0xFB),
            raised: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            hover: Color32::from_rgb(0xE4, 0xE4, 0xE7),
            stroke: Color32::from_black_alpha(22),
            stroke_strong: Color32::from_black_alpha(46),
            accent: Color32::from_rgb(0xBE, 0x12, 0x3C),
            text: Color32::from_rgb(0x18, 0x18, 0x1B),
            text_soft: Color32::from_rgb(0x3F, 0x3F, 0x46),
            text_muted: Color32::from_rgb(0x52, 0x52, 0x5B),
            field: Color32::from_rgb(0xF4, 0xF4, 0xF5),
            page_field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            danger: Color32::from_rgb(0xB9, 0x1C, 0x1C),
            card_rounding: 16.0,
            control_rounding: 8.0,
            classic: false,
        },
        (UiStyle::Classic2010, UiTheme::Light) => Palette {
            // Muted Windows 7 / Office 2010-inspired blue-grey light palette.
            // Flat fills avoid gradient/texture painting and keep this theme cheap.
            canvas: Color32::from_rgb(0xD8, 0xE2, 0xEE),
            title_bar: Color32::from_rgb(0xC9, 0xD9, 0xEC),
            card: Color32::from_rgb(0xF3, 0xF6, 0xFA),
            raised: Color32::from_rgb(0xE4, 0xEC, 0xF5),
            hover: Color32::from_rgb(0xD1, 0xE2, 0xF4),
            stroke: Color32::from_rgb(0xA8, 0xB9, 0xCC),
            stroke_strong: Color32::from_rgb(0x78, 0x96, 0xB8),
            accent: Color32::from_rgb(0x2B, 0x6C, 0xA8),
            text: Color32::from_rgb(0x1D, 0x2C, 0x3B),
            text_soft: Color32::from_rgb(0x3D, 0x50, 0x64),
            text_muted: Color32::from_rgb(0x52, 0x65, 0x79),
            field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            page_field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            danger: Color32::from_rgb(0xA4, 0x2B, 0x25),
            card_rounding: 2.0,
            control_rounding: 2.0,
            classic: true,
        },
        (UiStyle::Classic2010, UiTheme::Dark) => Palette {
            // Blue-grey Classic palette in dark mode; no light-only fallback.
            canvas: Color32::from_rgb(0x1C, 0x27, 0x34),
            title_bar: Color32::from_rgb(0x20, 0x2D, 0x3C),
            card: Color32::from_rgb(0x27, 0x37, 0x49),
            raised: Color32::from_rgb(0x32, 0x45, 0x59),
            hover: Color32::from_rgb(0x3B, 0x53, 0x6B),
            stroke: Color32::from_rgb(0x4A, 0x5F, 0x75),
            stroke_strong: Color32::from_rgb(0x6F, 0x8E, 0xAE),
            accent: Color32::from_rgb(0x79, 0xB8, 0xE8),
            text: Color32::from_rgb(0xF0, 0xF5, 0xFA),
            text_soft: Color32::from_rgb(0xD3, 0xDF, 0xEB),
            text_muted: Color32::from_rgb(0xA4, 0xB6, 0xC8),
            field: Color32::from_rgb(0x18, 0x22, 0x2E),
            page_field: Color32::from_rgb(0x35, 0x49, 0x5E),
            danger: Color32::from_rgb(0xFF, 0x91, 0x86),
            card_rounding: 2.0,
            control_rounding: 2.0,
            classic: true,
        },
    }
}

/// Applies the selected style and colour mode to every egui widget.
/// This is called at startup and only when either appearance setting changes.
pub(in crate::app) fn apply_theme(ctx: &egui::Context, style: UiStyle, theme: UiTheme) {
    let p = palette(style, theme);
    let mut visuals = match theme {
        UiTheme::Dark => egui::Visuals::dark(),
        UiTheme::Light => egui::Visuals::light(),
    };
    visuals.panel_fill = p.canvas;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.field;
    visuals.faint_bg_color = p.raised;
    visuals.code_bg_color = p.raised;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, p.stroke);
    visuals.window_rounding = egui::Rounding::same(if p.classic { 3.0 } else { 14.0 });
    visuals.menu_rounding = egui::Rounding::same(if p.classic { 2.0 } else { 10.0 });

    // Classic mode deliberately skips blurred shadows.
    visuals.window_shadow = if p.classic {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 0.0),
            blur: 0.0,
            spread: 0.0,
            color: Color32::TRANSPARENT,
        }
    } else {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 14.0),
            blur: 34.0,
            spread: 0.0,
            color: Color32::from_black_alpha(150),
        }
    };
    visuals.popup_shadow = if p.classic {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 0.0),
            blur: 0.0,
            spread: 0.0,
            color: Color32::TRANSPARENT,
        }
    } else {
        egui::epaint::Shadow {
            offset: Vec2::new(0.0, 10.0),
            blur: 26.0,
            spread: 0.0,
            color: Color32::from_black_alpha(140),
        }
    };
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent.gamma_multiply(if p.classic { 0.22 } else { 0.45 });
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.error_fg_color = p.danger;

    let rounding = egui::Rounding::same(p.control_rounding);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = p.card;
    widgets.noninteractive.weak_bg_fill = p.card;
    widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke);
    widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, p.text_soft);
    widgets.noninteractive.rounding = rounding;

    widgets.inactive.bg_fill = p.raised;
    widgets.inactive.weak_bg_fill = p.raised;
    widgets.inactive.bg_stroke = if p.classic {
        egui::Stroke::new(1.0_f32, p.stroke)
    } else {
        egui::Stroke::NONE
    };
    widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, p.text_soft);
    widgets.inactive.rounding = rounding;

    widgets.hovered.bg_fill = p.hover;
    widgets.hovered.weak_bg_fill = p.hover;
    widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke_strong);
    widgets.hovered.fg_stroke = egui::Stroke::new(1.5_f32, p.text);
    widgets.hovered.rounding = rounding;
    widgets.hovered.expansion = 0.0;

    widgets.active.bg_fill = p.hover;
    widgets.active.weak_bg_fill = p.hover;
    widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, p.accent);
    widgets.active.fg_stroke = egui::Stroke::new(1.5_f32, p.text);
    widgets.active.rounding = rounding;
    widgets.active.expansion = 0.0;

    widgets.open.bg_fill = p.hover;
    widgets.open.weak_bg_fill = p.hover;
    widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke_strong);
    widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, p.text);
    widgets.open.rounding = rounding;

    ctx.style_mut(|current_style| {
        current_style.visuals = visuals;
        current_style.spacing.item_spacing = if p.classic {
            Vec2::new(6.0, 4.0)
        } else {
            Vec2::new(8.0, 6.0)
        };
        current_style.spacing.button_padding = if p.classic {
            Vec2::new(8.0, 3.0)
        } else {
            Vec2::new(10.0, 5.0)
        };
        current_style.spacing.menu_margin = egui::Margin::same(if p.classic { 4.0 } else { 6.0 });
        current_style.spacing.window_margin =
            egui::Margin::same(if p.classic { 8.0 } else { 14.0 });
        current_style.spacing.interact_size.y = if p.classic { 24.0 } else { 26.0 };
        current_style.spacing.scroll.bar_width = if p.classic { 8.0 } else { 6.0 };
        current_style.spacing.scroll.floating = !p.classic;
    });
}

/// A vertical hairline between groups of controls.
pub(in crate::app) fn divider(ui: &mut egui::Ui, p: &Palette, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, height), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        egui::Stroke::new(1.0_f32, p.stroke_strong),
    );
}

pub(in crate::app) fn mono(size: f32) -> egui::FontId {
    egui::FontId::monospace(size)
}

impl DdPdfApp {
    pub(in crate::app) fn palette(&self) -> Palette {
        palette(self.settings.interface_style, self.settings.interface_theme)
    }
}
