use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Original,
    SmartDark,
    WarmPaper,
    FullInvert,
    Custom,
}

impl ColorMode {
    pub const ALL: [Self; 5] = [
        Self::Original,
        Self::SmartDark,
        Self::WarmPaper,
        Self::FullInvert,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::SmartDark => "Smart Dark",
            Self::WarmPaper => "Warm Paper",
            Self::FullInvert => "Full Invert",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ColorOptions {
    pub preserve_color_pixels: bool,
    pub text_rgb: [u8; 3],
    pub background_rgb: [u8; 3],
}

impl Default for ColorOptions {
    fn default() -> Self {
        Self {
            preserve_color_pixels: true,
            text_rgb: [35, 38, 44],
            background_rgb: [245, 240, 226],
        }
    }
}

/// Applies a display-only color transform to a rendered page bitmap.
/// The source PDF is never modified.
///
/// SmartDark/WarmPaper/Custom currently use pixel heuristics. They are a first
/// milestone, not semantic PDF-object recoloring: scanned pages and grayscale
/// photographs can therefore need a different mode.
pub fn transform_rgba(pixels: &mut [u8], mode: ColorMode, options: ColorOptions) {
    if mode == ColorMode::Original {
        return;
    }

    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        let source = [pixel[0], pixel[1], pixel[2]];
        let max = source[0].max(source[1]).max(source[2]);
        let min = source[0].min(source[1]).min(source[2]);
        let chroma = max.saturating_sub(min);
        let luminance = ((u32::from(source[0]) * 2126
            + u32::from(source[1]) * 7152
            + u32::from(source[2]) * 722)
            / 10_000) as u8;

        let transformed = match mode {
            ColorMode::Original => source,
            ColorMode::FullInvert => [255 - source[0], 255 - source[1], 255 - source[2]],
            ColorMode::SmartDark => {
                if options.preserve_color_pixels && chroma > 24 {
                    source
                } else if luminance >= 242 && chroma <= 18 {
                    [27, 30, 36]
                } else if luminance <= 105 && chroma <= 20 {
                    let lift = 218_u8.saturating_add(luminance / 5);
                    [lift, lift, lift.saturating_sub(5)]
                } else if chroma <= 20 {
                    let value =
                        (34.0 + (255.0 - f32::from(luminance)) * 0.69).clamp(34.0, 210.0) as u8;
                    [value, value, value]
                } else {
                    source
                }
            }
            ColorMode::WarmPaper => {
                if options.preserve_color_pixels && chroma > 24 {
                    source
                } else {
                    map_neutral_tone(source, luminance, [246, 239, 220], [65, 53, 39])
                }
            }
            ColorMode::Custom => {
                if options.preserve_color_pixels && chroma > 24 {
                    source
                } else {
                    map_neutral_tone(source, luminance, options.background_rgb, options.text_rgb)
                }
            }
        };

        pixel[0] = transformed[0];
        pixel[1] = transformed[1];
        pixel[2] = transformed[2];
    }
}

fn map_neutral_tone(
    _source: [u8; 3],
    luminance: u8,
    background: [u8; 3],
    foreground: [u8; 3],
) -> [u8; 3] {
    let amount = f32::from(luminance) / 255.0;
    [
        blend(foreground[0], background[0], amount),
        blend(foreground[1], background[1], amount),
        blend(foreground[2], background[2], amount),
    ]
}

fn blend(foreground: u8, background: u8, amount: f32) -> u8 {
    (f32::from(foreground) * (1.0 - amount) + f32::from(background) * amount)
        .round()
        .clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_mode_does_not_change_pixels() {
        let mut pixels = [255, 255, 255, 255, 0, 0, 0, 255];
        let original = pixels;
        transform_rgba(&mut pixels, ColorMode::Original, ColorOptions::default());
        assert_eq!(pixels, original);
    }

    #[test]
    fn invert_mode_inverts_rgb_but_keeps_alpha() {
        let mut pixels = [10, 20, 30, 77];
        transform_rgba(&mut pixels, ColorMode::FullInvert, ColorOptions::default());
        assert_eq!(pixels, [245, 235, 225, 77]);
    }

    #[test]
    fn smart_dark_maps_white_page_to_dark_surface() {
        let mut pixels = [255, 255, 255, 255];
        transform_rgba(&mut pixels, ColorMode::SmartDark, ColorOptions::default());
        assert_eq!(pixels, [27, 30, 36, 255]);
    }

    #[test]
    fn smart_dark_can_preserve_saturated_pixels() {
        let mut pixels = [210, 60, 40, 255];
        transform_rgba(&mut pixels, ColorMode::SmartDark, ColorOptions::default());
        assert_eq!(pixels, [210, 60, 40, 255]);
    }
}
