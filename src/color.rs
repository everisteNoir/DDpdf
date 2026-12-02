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

    // Every mode maps a pixel from its RGB value alone. Most of a page is
    // gray (r == g == b), where luminance equals the channel value, so those
    // pixels are a 256-entry table lookup; the floating-point parts of each
    // mode are tabulated once per call with the same formulas as
    // `transform_pixel`. Other pixels reuse the previous result when equal.
    let tables = ToneTables::new(mode, options);
    let mut gray = [[0_u8; 3]; 256];
    for (value, entry) in gray.iter_mut().enumerate() {
        let value = value as u8;
        *entry = transform_pixel([value; 3], mode, options, &tables);
    }
    // The mapping is per pixel, so a large raster is split across a few
    // threads without changing any result.
    let threads = if pixels.len() >= PARALLEL_MIN_BYTES {
        std::thread::available_parallelism().map_or(1, |cores| cores.get().min(MAX_COLOR_THREADS))
    } else {
        1
    };
    if threads <= 1 {
        transform_chunk(pixels, mode, options, &tables, &gray);
        return;
    }
    // Chunk boundaries stay on whole pixels (multiples of four bytes).
    let chunk_len = pixels.len().div_ceil(threads).next_multiple_of(4);
    std::thread::scope(|scope| {
        for chunk in pixels.chunks_mut(chunk_len) {
            let (tables, gray) = (&tables, &gray);
            scope.spawn(move || transform_chunk(chunk, mode, options, tables, gray));
        }
    });
}

/// Rasters smaller than this (about 256 K pixels) are not worth the cost of
/// starting threads.
const PARALLEL_MIN_BYTES: usize = 1 << 20;
const MAX_COLOR_THREADS: usize = 3;

fn transform_chunk(
    pixels: &mut [u8],
    mode: ColorMode,
    options: ColorOptions,
    tables: &ToneTables,
    gray: &[[u8; 3]; 256],
) {
    let mut last_source = [0_u8; 3];
    let mut last_result = [0_u8; 3];
    let mut have_last = false;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        if pixel[3] == 0 {
            continue;
        }
        let source = [pixel[0], pixel[1], pixel[2]];
        if source[0] == source[1] && source[1] == source[2] {
            pixel[..3].copy_from_slice(&gray[usize::from(source[0])]);
            continue;
        }
        if !have_last || source != last_source {
            last_result = transform_pixel(source, mode, options, tables);
            last_source = source;
            have_last = true;
        }
        pixel[..3].copy_from_slice(&last_result);
    }
}

/// Per-luminance results of the floating-point parts of each mode.
struct ToneTables {
    /// Smart Dark's mid-gray ramp; Warm Paper and Custom's blend between
    /// foreground and background.
    values: [[u8; 3]; 256],
}

impl ToneTables {
    fn new(mode: ColorMode, options: ColorOptions) -> Self {
        let mut values = [[0_u8; 3]; 256];
        for (luminance, entry) in values.iter_mut().enumerate() {
            let luminance = luminance as u8;
            *entry = match mode {
                ColorMode::SmartDark => {
                    let value =
                        (34.0 + (255.0 - f32::from(luminance)) * 0.69).clamp(34.0, 210.0) as u8;
                    [value; 3]
                }
                ColorMode::WarmPaper => {
                    map_neutral_tone([0; 3], luminance, [246, 239, 220], [65, 53, 39])
                }
                ColorMode::Custom => {
                    map_neutral_tone([0; 3], luminance, options.background_rgb, options.text_rgb)
                }
                ColorMode::Original | ColorMode::FullInvert => [0; 3],
            };
        }
        Self { values }
    }
}

#[inline]
fn transform_pixel(
    source: [u8; 3],
    mode: ColorMode,
    options: ColorOptions,
    tables: &ToneTables,
) -> [u8; 3] {
    let max = source[0].max(source[1]).max(source[2]);
    let min = source[0].min(source[1]).min(source[2]);
    let chroma = max.saturating_sub(min);
    let luminance =
        ((u32::from(source[0]) * 2126 + u32::from(source[1]) * 7152 + u32::from(source[2]) * 722)
            / 10_000) as u8;

    match mode {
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
                tables.values[usize::from(luminance)]
            } else {
                source
            }
        }
        ColorMode::WarmPaper | ColorMode::Custom => {
            if options.preserve_color_pixels && chroma > 24 {
                source
            } else {
                tables.values[usize::from(luminance)]
            }
        }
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

    /// The straightforward per-pixel implementation the table version replaced.
    fn reference(source: [u8; 3], mode: ColorMode, options: ColorOptions) -> [u8; 3] {
        let max = source[0].max(source[1]).max(source[2]);
        let min = source[0].min(source[1]).min(source[2]);
        let chroma = max.saturating_sub(min);
        let luminance = ((u32::from(source[0]) * 2126
            + u32::from(source[1]) * 7152
            + u32::from(source[2]) * 722)
            / 10_000) as u8;
        match mode {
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
        }
    }

    #[test]
    fn table_version_matches_the_per_pixel_reference_exactly() {
        let option_sets = [
            ColorOptions::default(),
            ColorOptions {
                preserve_color_pixels: false,
                text_rgb: [12, 200, 7],
                background_rgb: [250, 3, 99],
            },
        ];
        // Every third value of each channel, plus the extremes and every gray.
        let mut values: Vec<u8> = (0..=255).step_by(3).collect();
        values.extend([254, 255]);
        let mut source_pixels: Vec<[u8; 4]> = Vec::new();
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    // Duplicate each pixel so the "same as previous" path runs too.
                    source_pixels.push([r, g, b, 255]);
                    source_pixels.push([r, g, b, 255]);
                }
            }
        }
        source_pixels.extend((0..=255).map(|v| [v, v, v, 255]));
        source_pixels.push([9, 9, 9, 0]);
        for mode in ColorMode::ALL {
            for options in option_sets {
                let mut pixels: Vec<u8> = source_pixels.iter().flatten().copied().collect();
                transform_rgba(&mut pixels, mode, options);
                for (source, result) in source_pixels.iter().zip(pixels.as_chunks::<4>().0) {
                    let expected = if source[3] == 0 {
                        [source[0], source[1], source[2]]
                    } else {
                        reference([source[0], source[1], source[2]], mode, options)
                    };
                    assert_eq!(
                        &result[..3],
                        &expected,
                        "{mode:?} {options:?} source {source:?}"
                    );
                    assert_eq!(result[3], source[3], "alpha must not change");
                }
            }
        }
    }

    #[test]
    fn large_rasters_split_across_threads_give_identical_pixels() {
        // Above the parallel threshold, with colored, gray and transparent pixels.
        let count = PARALLEL_MIN_BYTES / 4 + 1_003;
        let mut seed = 7_u32;
        let mut pixels = Vec::with_capacity(count * 4);
        for _ in 0..count {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let [r, g, b, a] = seed.to_le_bytes();
            let gray = r % 5 < 3;
            pixels.extend_from_slice(&[
                r,
                if gray { r } else { g },
                if gray { r } else { b },
                a | 1,
            ]);
        }
        pixels[8 + 3] = 0;
        for mode in [
            ColorMode::SmartDark,
            ColorMode::WarmPaper,
            ColorMode::FullInvert,
        ] {
            let mut threaded = pixels.clone();
            transform_rgba(&mut threaded, mode, ColorOptions::default());
            let mut expected = pixels.clone();
            for pixel in expected.as_chunks_mut::<4>().0 {
                if pixel[3] != 0 {
                    let result = reference(
                        [pixel[0], pixel[1], pixel[2]],
                        mode,
                        ColorOptions::default(),
                    );
                    pixel[..3].copy_from_slice(&result);
                }
            }
            assert!(threaded == expected, "{mode:?} differs from the reference");
        }
    }
}
