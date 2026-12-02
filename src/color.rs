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
    MathDark,
    MathPaper,
    AdaptiveInvert,
}

impl ColorMode {
    pub const ALL: [Self; 8] = [
        Self::Original,
        Self::SmartDark,
        Self::WarmPaper,
        Self::FullInvert,
        Self::Custom,
        Self::MathDark,
        Self::MathPaper,
        Self::AdaptiveInvert,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::SmartDark => "Smart Dark",
            Self::WarmPaper => "Warm Paper",
            Self::FullInvert => "Full Invert",
            Self::Custom => "Custom",
            Self::MathDark => "Math Dark",
            Self::MathPaper => "Math Paper",
            Self::AdaptiveInvert => "Adaptive Inversion",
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
    // Each gray value's result, packed as the low three bytes of a pixel.
    let mut gray = [0_u32; 256];
    for (value, entry) in gray.iter_mut().enumerate() {
        let value = value as u8;
        *entry = pack(transform_pixel([value; 3], mode, options, &tables));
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
        let mut chunks = pixels.chunks_mut(chunk_len);
        // The calling thread takes the first chunk itself instead of waiting
        // for threads that were started for all of them.
        let first = chunks.next();
        for chunk in chunks {
            let (tables, gray) = (&tables, &gray);
            scope.spawn(move || transform_chunk(chunk, mode, options, tables, gray));
        }
        if let Some(chunk) = first {
            transform_chunk(chunk, mode, options, &tables, &gray);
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
    gray: &[u32; 256],
) {
    // One loop per mode: the mode is a constant inside each, so the match in
    // `transform_pixel` is resolved at compile time instead of per pixel.
    macro_rules! per_mode {
        ($($mode:ident),*) => {
            match mode {
                ColorMode::Original => {}
                $(ColorMode::$mode => recolor(pixels, gray, |source| {
                    transform_pixel(source, ColorMode::$mode, options, tables)
                }),)*
            }
        };
    }
    per_mode!(
        SmartDark,
        WarmPaper,
        FullInvert,
        Custom,
        MathDark,
        MathPaper,
        AdaptiveInvert
    );
}

fn pack(rgb: [u8; 3]) -> u32 {
    u32::from_le_bytes([rgb[0], rgb[1], rgb[2], 0])
}

/// Recolours every non-transparent pixel: gray ones from the table, the others
/// with `map`, which is skipped for a run of equal pixels.
#[inline(always)]
fn recolor(pixels: &mut [u8], gray: &[u32; 256], map: impl Fn([u8; 3]) -> [u8; 3]) {
    // No colour pixel has the top byte set, so this never matches at first.
    let (mut last_source, mut last_result) = (u32::MAX, 0_u32);
    for bytes in pixels.as_chunks_mut::<4>().0 {
        let pixel = u32::from_le_bytes(*bytes);
        let alpha = pixel & 0xFF00_0000;
        if alpha == 0 {
            continue;
        }
        let [r, g, b, _] = pixel.to_le_bytes();
        // One test for "gray" (a single branch, taken by nearly every pixel of
        // a page of text) instead of two comparisons.
        let result = if (r ^ g) | (g ^ b) == 0 {
            gray[usize::from(r)]
        } else if pixel & 0x00FF_FFFF == last_source {
            last_result
        } else {
            let result = pack(map([r, g, b]));
            (last_source, last_result) = (pixel & 0x00FF_FFFF, result);
            result
        };
        *bytes = (result | alpha).to_le_bytes();
    }
}

/// Per-luminance results of the floating-point parts of each mode.
struct ToneTables {
    /// Smart Dark's mid-gray ramp; Warm Paper and Custom's blend between
    /// foreground and background.
    values: [[u8; 3]; 256],
    /// Math Dark: how far a coloured pixel of each luminance is lifted towards
    /// white, as a 16-bit fraction.
    lift: [u32; 256],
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
                ColorMode::MathDark => {
                    map_neutral_tone([0; 3], luminance, MATH_DARK_BACKGROUND, MATH_DARK_TEXT)
                }
                ColorMode::MathPaper => {
                    map_neutral_tone([0; 3], luminance, MATH_PAPER_BACKGROUND, MATH_PAPER_TEXT)
                }
                ColorMode::Original | ColorMode::FullInvert | ColorMode::AdaptiveInvert => [0; 3],
            };
        }
        let mut lift = [0_u32; 256];
        for (luminance, entry) in lift.iter_mut().enumerate().take(MATH_DARK_MIN_LUMINANCE) {
            let rest = 255 - luminance as u32;
            *entry =
                (((MATH_DARK_MIN_LUMINANCE as u32 - luminance as u32) << 16) + rest / 2) / rest;
        }
        Self { values, lift }
    }
}

#[inline(always)]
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
        ColorMode::WarmPaper | ColorMode::Custom | ColorMode::MathPaper => {
            if options.preserve_color_pixels && chroma > 24 {
                source
            } else {
                tables.values[usize::from(luminance)]
            }
        }
        ColorMode::MathDark => {
            if options.preserve_color_pixels && chroma > 24 {
                math_dark_accent(source, luminance, tables)
            } else {
                tables.values[usize::from(luminance)]
            }
        }
        ColorMode::AdaptiveInvert => adaptive_invert(source, luminance),
    }
}

const MATH_DARK_BACKGROUND: [u8; 3] = [24, 27, 33];
const MATH_DARK_TEXT: [u8; 3] = [228, 228, 222];
const MATH_PAPER_BACKGROUND: [u8; 3] = [250, 247, 238];
const MATH_PAPER_TEXT: [u8; 3] = [28, 28, 32];

/// Luminance below which Math Dark lifts a coloured pixel.
const MATH_DARK_MIN_LUMINANCE: usize = 150;

/// A coloured pixel (a graph line, a highlighted term) on the dark surface:
/// dark saturated colours are lifted towards white until they read, keeping
/// their hue; bright saturated fills are dimmed so they do not glare.
#[inline(always)]
fn math_dark_accent(source: [u8; 3], luminance: u8, tables: &ToneTables) -> [u8; 3] {
    if usize::from(luminance) < MATH_DARK_MIN_LUMINANCE {
        let lift = tables.lift[usize::from(luminance)];
        source.map(|c| {
            let c = u32::from(c);
            (c + (((255 - c) * lift + 32_768) >> 16)) as u8
        })
    } else if luminance > 200 {
        // Sixty per cent, rounded.
        source.map(|c| ((u32::from(c) * 6 + 5) / 10) as u8)
    } else {
        source
    }
}

/// Inverts lightness only: the colour offset from gray is kept, so hue
/// survives (full inversion turns red into cyan). The extremes stop short of
/// pure black and white.
fn adaptive_invert(source: [u8; 3], luminance: u8) -> [u8; 3] {
    let target = (255 - i32::from(luminance)).clamp(20, 235);
    source.map(|c| (target + i32::from(c) - i32::from(luminance)).clamp(0, 255) as u8)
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

    #[test]
    fn math_dark_lifts_dark_colours_keeps_hue_and_dims_bright_fills() {
        let tables = ToneTables::new(ColorMode::MathDark, ColorOptions::default());
        let dark_blue = math_dark_accent([20, 30, 160], 40, &tables);
        assert!(dark_blue[2] > dark_blue[0] && dark_blue[2] > dark_blue[1]);
        assert!(dark_blue.iter().map(|&c| u32::from(c)).sum::<u32>() > 20 + 30 + 160 + 150);
        let yellow = math_dark_accent([255, 255, 80], 240, &tables);
        assert!(yellow[0] < 255 && yellow[2] < 80);
        assert_eq!(
            math_dark_accent([200, 120, 40], 160, &tables),
            [200, 120, 40]
        );
    }

    /// The fixed-point lift stays within one level of the formula it implements.
    #[test]
    fn math_dark_accent_matches_its_formula_within_one_level() {
        let tables = ToneTables::new(ColorMode::MathDark, ColorOptions::default());
        for luminance in 0..=255_u8 {
            for source in [
                [0, 0, 0],
                [255, 0, 90],
                [20, 30, 160],
                [200, 120, 40],
                [255; 3],
            ] {
                let l = f32::from(luminance);
                let expected = if l < 150.0 {
                    let lift = (150.0 - l) / (255.0 - l);
                    source.map(|c| (f32::from(c) + (255.0 - f32::from(c)) * lift).round() as u8)
                } else if luminance > 200 {
                    source.map(|c| (f32::from(c) * 0.6).round() as u8)
                } else {
                    source
                };
                let actual = math_dark_accent(source, luminance, &tables);
                for (a, e) in actual.iter().zip(expected) {
                    assert!(
                        a.abs_diff(e) <= 1,
                        "{luminance} {source:?}: {actual:?} vs {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn adaptive_invert_keeps_the_hue_of_colours() {
        let red = adaptive_invert([200, 40, 40], 85);
        assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
        assert_eq!(adaptive_invert([255; 3], 255), [20; 3]);
        assert_eq!(adaptive_invert([0; 3], 0), [235; 3]);
    }

    /// The straightforward per-pixel implementation the table version replaced.
    fn reference(
        source: [u8; 3],
        mode: ColorMode,
        options: ColorOptions,
        tables: &ToneTables,
    ) -> [u8; 3] {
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
            ColorMode::MathPaper => {
                if options.preserve_color_pixels && chroma > 24 {
                    source
                } else {
                    map_neutral_tone(source, luminance, MATH_PAPER_BACKGROUND, MATH_PAPER_TEXT)
                }
            }
            ColorMode::MathDark => {
                if options.preserve_color_pixels && chroma > 24 {
                    math_dark_accent(source, luminance, tables)
                } else {
                    map_neutral_tone(source, luminance, MATH_DARK_BACKGROUND, MATH_DARK_TEXT)
                }
            }
            ColorMode::AdaptiveInvert => adaptive_invert(source, luminance),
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
                let tables = ToneTables::new(mode, options);
                let mut pixels: Vec<u8> = source_pixels.iter().flatten().copied().collect();
                transform_rgba(&mut pixels, mode, options);
                for (source, result) in source_pixels.iter().zip(pixels.as_chunks::<4>().0) {
                    let expected = if source[3] == 0 {
                        [source[0], source[1], source[2]]
                    } else {
                        reference([source[0], source[1], source[2]], mode, options, &tables)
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

    /// Throughput of the recolouring: `cargo test --release bench_transform -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_transform_throughput() {
        let count = 3_600_000;
        let mut seed = 12345_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        // A text page: mostly white, some anti-aliased gray, a little colour.
        let text: Vec<u8> = (0..count)
            .flat_map(|_| {
                let roll = next() % 100;
                let v = (next() % 256) as u8;
                match roll {
                    0..=91 => [255, 255, 255, 255],
                    92..=97 => [v, v, v, 255],
                    _ => [v, (v / 2).wrapping_add(40), 200, 255],
                }
            })
            .collect();
        // A photograph: colour almost everywhere, smooth with a little noise.
        let photo: Vec<u8> = (0..count)
            .flat_map(|index| {
                let (x, y) = (index % 1800, index / 1800);
                let noise = (next() % 5) as usize;
                [
                    ((x / 8 + y / 16 + noise) % 256) as u8,
                    ((x / 5 + y / 7 + noise) % 256) as u8,
                    ((x / 11 + y / 3 + noise) % 256) as u8,
                    255,
                ]
            })
            .collect();
        for (label, source) in [("text page", &text), ("photograph", &photo)] {
            for mode in ColorMode::ALL {
                let mut pixels = source.clone();
                transform_rgba(&mut pixels, mode, ColorOptions::default());
                let started = std::time::Instant::now();
                for _ in 0..10 {
                    pixels.copy_from_slice(source);
                    transform_rgba(&mut pixels, mode, ColorOptions::default());
                }
                let threaded = started.elapsed().as_secs_f64() * 100.0;
                // The same pixels in pieces too small to be split across threads.
                let started = std::time::Instant::now();
                for _ in 0..10 {
                    pixels.copy_from_slice(source);
                    for piece in pixels.chunks_mut(PARALLEL_MIN_BYTES - 4) {
                        transform_rgba(piece, mode, ColorOptions::default());
                    }
                }
                let single = started.elapsed().as_secs_f64() * 100.0;
                println!("{label:11} {mode:?}: {threaded:.2} ms with threads, {single:.2} ms on one thread (per 3.6 MP)");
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
            let tables = ToneTables::new(mode, ColorOptions::default());
            let mut threaded = pixels.clone();
            transform_rgba(&mut threaded, mode, ColorOptions::default());
            let mut expected = pixels.clone();
            for pixel in expected.as_chunks_mut::<4>().0 {
                if pixel[3] != 0 {
                    let result = reference(
                        [pixel[0], pixel[1], pixel[2]],
                        mode,
                        ColorOptions::default(),
                        &tables,
                    );
                    pixel[..3].copy_from_slice(&result);
                }
            }
            assert!(threaded == expected, "{mode:?} differs from the reference");
        }
    }
}
