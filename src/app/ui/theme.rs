//! The Floating-Island palette and the egui style built from it.
//!
//! Every colour the redesigned chrome paints comes from [`Palette`], so the
//! dark and light themes stay in step. Contrast: secondary text (`text_muted`)
//! keeps at least 4.5:1 on the canvas in both themes.

use crate::app::*;

#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct Palette {
    /// Window background behind the floating cards.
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
    /// The page-number box: a lighter surface so it reads as a control, not a hole.
    pub page_field: Color32,
    pub danger: Color32,
}

pub(in crate::app) const ACCENT: Color32 = Color32::from_rgb(0xE1, 0x1D, 0x48);

pub(in crate::app) fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::Dark => Palette {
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
        },
        UiTheme::Light => Palette {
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
        },
    }
}

/// Applies the palette, rounding and spacing to every egui widget.
pub(in crate::app) fn apply_theme(ctx: &egui::Context, theme: UiTheme) {
    let p = palette(theme);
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
    visuals.window_rounding = egui::Rounding::same(14.0);
    visuals.menu_rounding = egui::Rounding::same(10.0);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: Vec2::new(0.0, 14.0),
        blur: 34.0,
        spread: 0.0,
        color: Color32::from_black_alpha(150),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: Vec2::new(0.0, 10.0),
        blur: 26.0,
        spread: 0.0,
        color: Color32::from_black_alpha(140),
    };
    visuals.hyperlink_color = p.accent;
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.45);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, p.text);
    visuals.error_fg_color = p.danger;

    let rounding = egui::Rounding::same(8.0);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = p.card;
    widgets.noninteractive.weak_bg_fill = p.card;
    widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, p.stroke);
    widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, p.text_soft);
    widgets.noninteractive.rounding = rounding;

    widgets.inactive.bg_fill = p.raised;
    widgets.inactive.weak_bg_fill = p.raised;
    widgets.inactive.bg_stroke = egui::Stroke::NONE;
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

    ctx.style_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.menu_margin = egui::Margin::same(6.0);
        style.spacing.window_margin = egui::Margin::same(14.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating = true;
    });
}

/// Thin outline button used for secondary actions such as "Open".
pub(in crate::app) fn outline_button(
    ui: &mut egui::Ui,
    p: &Palette,
    text: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.add(
        egui::Button::new(text)
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::new(1.0_f32, p.stroke_strong))
            .rounding(9.0)
            .min_size(Vec2::new(0.0, 32.0)),
    )
}

/// Borderless button that only shows a background on hover.
pub(in crate::app) fn ghost_button(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    min_size: Vec2,
) -> egui::Response {
    ui.add(
        egui::Button::new(text)
            .fill(Color32::TRANSPARENT)
            .stroke(egui::Stroke::NONE)
            .rounding(8.0)
            .min_size(min_size),
    )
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
        palette(self.settings.interface_theme)
    }
}
