use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ColorMode {
    #[default]
    Original,
    /// Light text on a dark surface; coloured lines and terms turn the other
    /// way in lightness and keep their hue (`math_dark` and `adaptive_invert`
    /// in older settings); colour photographs are left as they are.
    #[serde(alias = "math_dark", alias = "adaptive_invert")]
    SmartDark,
    #[serde(alias = "math_paper")]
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

    /// Whether the mode leaves colour photographs as they are (Full Invert
    /// turns everything over, as it says).
    pub fn keeps_photos(self) -> bool {
        matches!(self, Self::SmartDark | Self::WarmPaper | Self::Custom)
    }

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
/// SmartDark/WarmPaper/Custom use pixel heuristics (colour photographs are
/// kept by `Photos`, which knows where the PDF puts its images). They are a first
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

/// The parts of a raster that hold colour photographs, as they were before the
/// page was recoloured: put back afterwards, so a photograph keeps its colours
/// (a pixel-by-pixel rule cannot tell the grays of a photograph from the
/// grays of the text next to it).
#[derive(Default)]
pub struct Photos {
    regions: Vec<Region>,
}

struct Region {
    x: usize,
    y: usize,
    /// Width in pixels; the height is what the pixels make.
    width: usize,
    pixels: Vec<u8>,
}

impl Photos {
    /// Copies the `rects` (`[left, top, right, bottom]` in pixels, partly
    /// outside the raster or not) out of an RGBA raster `width` pixels wide.
    pub fn keep(rgba: &[u8], width: usize, rects: &[[f64; 4]]) -> Self {
        let height = rgba.len() / 4 / width.max(1);
        let mut regions = Vec::new();
        for rect in rects {
            let clamp = |value: f64, limit: usize| value.clamp(0.0, limit as f64) as usize;
            let (x0, y0) = (
                clamp(rect[0].floor(), width),
                clamp(rect[1].floor(), height),
            );
            let (x1, y1) = (clamp(rect[2].ceil(), width), clamp(rect[3].ceil(), height));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
            for row in y0..y1 {
                pixels.extend_from_slice(&rgba[(row * width + x0) * 4..(row * width + x1) * 4]);
            }
            regions.push(Region {
                x: x0,
                y: y0,
                width: x1 - x0,
                pixels,
            });
        }
        Self { regions }
    }

    /// Puts the copied pixels back.
    pub fn restore(&self, rgba: &mut [u8], width: usize) {
        for region in &self.regions {
            for (row, pixels) in region.pixels.chunks_exact(region.width * 4).enumerate() {
                let start = ((region.y + row) * width + region.x) * 4;
                rgba[start..start + pixels.len()].copy_from_slice(pixels);
            }
        }
    }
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
    per_mode!(SmartDark, WarmPaper, FullInvert, Custom);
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
    /// Smart Dark's ramp from the page to the text; Warm Paper and Custom's
    /// blend between foreground and background.
    values: [[u8; 3]; 256],
}

impl ToneTables {
    fn new(mode: ColorMode, options: ColorOptions) -> Self {
        let mut values = [[0_u8; 3]; 256];
        for (luminance, entry) in values.iter_mut().enumerate() {
            let luminance = luminance as u8;
            *entry = match mode {
                ColorMode::SmartDark => {
                    map_neutral_tone([0; 3], luminance, SMART_DARK_BACKGROUND, SMART_DARK_TEXT)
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
        ColorMode::WarmPaper | ColorMode::Custom => {
            if options.preserve_color_pixels && chroma > 24 {
                source
            } else {
                tables.values[usize::from(luminance)]
            }
        }
        ColorMode::SmartDark => {
            if options.preserve_color_pixels && chroma > 24 {
                dark_accent(source, luminance, tables)
            } else {
                tables.values[usize::from(luminance)]
            }
        }
    }
}

const SMART_DARK_BACKGROUND: [u8; 3] = [24, 27, 33];
const SMART_DARK_TEXT: [u8; 3] = [228, 228, 222];

/// A coloured pixel (a graph line, a highlighted term) on the dark surface:
/// its lightness goes where the same lightness of gray goes (a dark blue line
/// becomes light, a pale yellow fill becomes a dim one) and its offset from
/// gray stays, so the hue and the strength of the colour survive.
#[inline(always)]
fn dark_accent(source: [u8; 3], luminance: u8, tables: &ToneTables) -> [u8; 3] {
    let neutral = tables.values[usize::from(luminance)];
    let luminance = i32::from(luminance);
    [0, 1, 2].map(|channel| {
        (i32::from(neutral[channel]) + i32::from(source[channel]) - luminance).clamp(0, 255) as u8
    })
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
        assert_eq!(pixels, [24, 27, 33, 255]);
    }

    #[test]
    fn smart_dark_dims_a_bright_colour_and_keeps_its_hue() {
        let mut pixels = [200, 170, 40, 255];
        transform_rgba(&mut pixels, ColorMode::SmartDark, ColorOptions::default());
        assert!(pixels[0] < 200 && pixels[0] > pixels[1] && pixels[1] > pixels[2]);
    }

    #[test]
    fn smart_dark_turns_lightness_over_and_keeps_the_hue_of_colours() {
        let tables = ToneTables::new(ColorMode::SmartDark, ColorOptions::default());
        // A dark blue line becomes a light blue one.
        let dark_blue = dark_accent([20, 30, 160], 40, &tables);
        assert!(dark_blue[2] > dark_blue[0] && dark_blue[2] > dark_blue[1]);
        assert!(dark_blue.iter().map(|&c| u32::from(c)).sum::<u32>() > 20 + 30 + 160 + 150);
        // A pale yellow fill becomes a dim one that is still yellow.
        let yellow = dark_accent([255, 255, 80], 240, &tables);
        assert!(yellow[0] < 120 && yellow[0] > yellow[2], "{yellow:?}");
        // Red stays red.
        let red = dark_accent([200, 40, 40], 85, &tables);
        assert!(red[0] > red[1] && red[0] > red[2], "{red:?}");
    }

    /// The fixed-point table version stays within one level of the formula.
    #[test]
    fn dark_accent_matches_its_formula_within_one_level() {
        let tables = ToneTables::new(ColorMode::SmartDark, ColorOptions::default());
        for luminance in 0..=255_u8 {
            for source in [
                [0, 0, 0],
                [255, 0, 90],
                [20, 30, 160],
                [200, 120, 40],
                [255; 3],
            ] {
                let neutral =
                    map_neutral_tone(source, luminance, SMART_DARK_BACKGROUND, SMART_DARK_TEXT);
                let actual = dark_accent(source, luminance, &tables);
                for channel in 0..3 {
                    let expected = (i32::from(neutral[channel]) + i32::from(source[channel])
                        - i32::from(luminance))
                    .clamp(0, 255);
                    assert!(
                        i32::from(actual[channel]).abs_diff(expected) <= 1,
                        "{luminance} {source:?}: {actual:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_photograph_keeps_its_pixels_whatever_the_mode_does_to_them() {
        // 4 × 2 raster: the photograph is the two middle pixels of both rows.
        let source: Vec<u8> = (0..8_u8).flat_map(|i| [i * 30, 90, 200 - i, 255]).collect();
        let photos = Photos::keep(&source, 4, &[[1.0, 0.0, 3.0, 2.0], [9.0, 9.0, 12.0, 12.0]]);
        let mut pixels = source.clone();
        transform_rgba(&mut pixels, ColorMode::SmartDark, ColorOptions::default());
        assert_ne!(pixels, source);
        photos.restore(&mut pixels, 4);
        for pixel in [1_usize, 2, 5, 6] {
            assert_eq!(
                pixels[pixel * 4..pixel * 4 + 4],
                source[pixel * 4..pixel * 4 + 4]
            );
        }
        // The rest was recoloured.
        assert_ne!(pixels[..4], source[..4]);
    }

    #[test]
    fn settings_saved_with_the_math_modes_still_load() {
        let mode = |name: &str| serde_json::from_str::<ColorMode>(&format!("\"{name}\"")).unwrap();
        assert_eq!(mode("math_dark"), ColorMode::SmartDark);
        assert_eq!(mode("math_paper"), ColorMode::WarmPaper);
        // The mode that was merged into Smart Dark.
        assert_eq!(mode("adaptive_invert"), ColorMode::SmartDark);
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
            ColorMode::SmartDark => {
                if options.preserve_color_pixels && chroma > 24 {
                    dark_accent(source, luminance, tables)
                } else {
                    map_neutral_tone(source, luminance, SMART_DARK_BACKGROUND, SMART_DARK_TEXT)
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
