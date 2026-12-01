//! Low-cost palettes and egui styles for the Modern and Classic Respect interfaces.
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
    /// Main surface corner radius. Classic mode uses exactly square corners.
    pub card_rounding: f32,
    /// Small control corner radius used by custom-painted chrome. Zero in Classic.
    pub control_rounding: f32,
    /// Enables the compact, flat Classic Respect treatment.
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
        (UiStyle::ClassicRespect, UiTheme::Light) => Palette {
            // Restrained steel-blue / silver palette from early desktop readers.
            // Flat fills and one-pixel borders keep the theme inexpensive to draw.
            canvas: Color32::from_rgb(0xD9, 0xE0, 0xE7),
            title_bar: Color32::from_rgb(0xC9, 0xD3, 0xDD),
            card: Color32::from_rgb(0xF0, 0xF3, 0xF6),
            raised: Color32::from_rgb(0xE1, 0xE7, 0xED),
            hover: Color32::from_rgb(0xD0, 0xDC, 0xE7),
            stroke: Color32::from_rgb(0xA4, 0xB1, 0xBE),
            stroke_strong: Color32::from_rgb(0x70, 0x88, 0x9F),
            accent: Color32::from_rgb(0x2D, 0x63, 0x8E),
            text: Color32::from_rgb(0x1D, 0x29, 0x35),
            text_soft: Color32::from_rgb(0x3B, 0x4B, 0x5B),
            text_muted: Color32::from_rgb(0x5A, 0x6A, 0x79),
            field: Color32::from_rgb(0xFA, 0xFB, 0xFC),
            page_field: Color32::from_rgb(0xFA, 0xFB, 0xFC),
            danger: Color32::from_rgb(0xA8, 0x3C, 0x35),
            card_rounding: 0.0,
            control_rounding: 0.0,
            classic: true,
        },
        (UiStyle::ClassicRespect, UiTheme::Dark) => Palette {
            // Near-black graphite with restrained steel-blue focus accents.
            // Surfaces are deliberately close in luminance to avoid a layered,
            // modern card look and keep the reading canvas visually quiet.
            canvas: Color32::from_rgb(0x05, 0x07, 0x09),
            title_bar: Color32::from_rgb(0x03, 0x05, 0x07),
            card: Color32::from_rgb(0x09, 0x0C, 0x10),
            raised: Color32::from_rgb(0x10, 0x15, 0x1A),
            hover: Color32::from_rgb(0x17, 0x1E, 0x25),
            stroke: Color32::from_rgb(0x22, 0x2B, 0x34),
            stroke_strong: Color32::from_rgb(0x39, 0x49, 0x58),
            accent: Color32::from_rgb(0x5E, 0x86, 0xA6),
            text: Color32::from_rgb(0xDF, 0xE5, 0xEA),
            text_soft: Color32::from_rgb(0xB8, 0xC3, 0xCC),
            text_muted: Color32::from_rgb(0x7E, 0x8C, 0x98),
            field: Color32::from_rgb(0x04, 0x06, 0x08),
            page_field: Color32::from_rgb(0x0B, 0x0F, 0x13),
            danger: Color32::from_rgb(0xD5, 0x70, 0x70),
            card_rounding: 0.0,
            control_rounding: 0.0,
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
    visuals.window_rounding = egui::Rounding::same(if p.classic { 0.0 } else { 14.0 });
    visuals.menu_rounding = egui::Rounding::same(if p.classic { 0.0 } else { 10.0 });
    if p.classic {
        // Make standard egui buttons look like compact, bordered desktop controls.
        visuals.button_frame = true;
        visuals.collapsing_header_frame = true;
        visuals.indent_has_left_vline = true;
        visuals.striped = false;
    }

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

    widgets.active.bg_fill = if p.classic {
        p.accent.gamma_multiply(0.24)
    } else {
        p.hover
    };
    widgets.active.weak_bg_fill = widgets.active.bg_fill;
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
        if p.classic {
            let family = egui::FontFamily::Name("ddpdf_classic_ui".into());
            current_style.text_styles.insert(
                egui::TextStyle::Heading,
                egui::FontId::new(15.5, family.clone()),
            );
            current_style.text_styles.insert(
                egui::TextStyle::Body,
                egui::FontId::new(12.0, family.clone()),
            );
            current_style.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::new(12.0, family.clone()),
            );
            current_style
                .text_styles
                .insert(egui::TextStyle::Small, egui::FontId::new(10.0, family));
        } else {
            current_style.text_styles = egui::Style::default().text_styles;
        }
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
        current_style.spacing.interact_size = if p.classic {
            Vec2::new(34.0, 24.0)
        } else {
            Vec2::new(40.0, 26.0)
        };
        current_style.spacing.scroll.bar_width = if p.classic { 8.0 } else { 6.0 };
        current_style.spacing.scroll.floating = !p.classic;
    });
}

/// Paints the raised, rectangular face used by hand-drawn Classic controls.
/// Standard egui widgets get the same treatment from `apply_theme`.
pub(in crate::app) fn paint_classic_control(
    painter: &egui::Painter,
    p: &Palette,
    rect: Rect,
    hovered: bool,
    pressed: bool,
    selected: bool,
) {
    if !p.classic {
        return;
    }

    let fill = if pressed {
        p.accent.gamma_multiply(0.24)
    } else if hovered || selected {
        p.hover
    } else {
        p.raised
    };
    let stroke = if pressed || selected {
        p.accent
    } else if hovered {
        p.stroke_strong
    } else {
        p.stroke
    };
    painter.rect(rect, 0.0, fill, egui::Stroke::new(1.0_f32, stroke));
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

/// Font for labels painted manually by the Classic chrome. The named family is
/// installed from a lightweight system font when available, with egui's built-in
/// proportional font retained as a cross-platform fallback.
pub(in crate::app) fn text_font(p: &Palette, size: f32) -> egui::FontId {
    if p.classic {
        egui::FontId::new(size, egui::FontFamily::Name("ddpdf_classic_ui".into()))
    } else {
        egui::FontId::proportional(size)
    }
}

/// Compact UI metadata uses the period-appropriate system sans-serif in Classic
/// instead of the modern monospace treatment used by the Modern interface.
pub(in crate::app) fn compact_font(p: &Palette, size: f32) -> egui::FontId {
    if p.classic {
        text_font(p, size)
    } else {
        egui::FontId::monospace(size)
    }
}

impl DdPdfApp {
    pub(in crate::app) fn palette(&self) -> Palette {
        palette(self.settings.interface_style, self.settings.interface_theme)
    }
}
