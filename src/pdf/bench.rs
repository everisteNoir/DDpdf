//! Headless benchmark and comparison runner for the PDF engines
//! (migration phases 0 and 3 in `docs/hayro-migration.md`).
//!
//! ```text
//! ddpdf --bench <file.pdf> [--backend pdfium|hayro|all] [--width PX]
//!       [--pages N] [--search TEXT] [--out DIR] [--compare] [--tiles]
//!       [--color original|smart-dark|warm-paper|full-invert]
//! ```
//!
//! Results go to stdout as `key=value` lines so runs can be diffed and
//! collected by scripts. The release build of DDpdf is a GUI program on
//! Windows, so redirect its output: `ddpdf.exe --bench a.pdf | Out-File r.txt`.

use super::backend::{create_engine, BackendKind, PdfDocumentBackend, RenderError};
use super::{ColorOptionsKey, PdfRenderRequest, PdfTileSpec};
use crate::color::ColorMode;
use eframe::egui::ColorImage;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const BENCH_ARGUMENT: &str = "--bench";

#[derive(Debug, Clone, PartialEq)]
struct BenchOptions {
    file: PathBuf,
    backends: Vec<BackendKind>,
    width: i32,
    max_pages: Option<usize>,
    search: Option<String>,
    out_dir: Option<PathBuf>,
    compare: bool,
    /// Also render the first pages as 512×512 tiles, as the viewer does when zoomed in.
    tiles: bool,
    color_mode: ColorMode,
}

const USAGE: &str = "usage: ddpdf --bench <file.pdf> [--backend pdfium|hayro|all] [--width PX] [--pages N] [--search TEXT] [--out DIR] [--compare] [--tiles] [--color MODE]";

fn parse_options(args: impl IntoIterator<Item = OsString>) -> Result<BenchOptions, String> {
    let mut args = args.into_iter();
    let mut file = None;
    let mut backends = vec![BackendKind::from_env()];
    let mut width = 1200;
    let mut max_pages = None;
    let mut search = None;
    let mut out_dir = None;
    let mut compare = false;
    let mut tiles = false;
    let mut color_mode = ColorMode::Original;
    let value = |args: &mut dyn Iterator<Item = OsString>, flag: &str| {
        args.next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--backend") => {
                let name = value(&mut args, "--backend")?;
                backends = if name.eq_ignore_ascii_case("all") {
                    BackendKind::available().to_vec()
                } else {
                    vec![BackendKind::parse(&name).ok_or_else(|| {
                        format!("backend {name:?} is not compiled into this build")
                    })?]
                };
            }
            Some("--width") => {
                width = value(&mut args, "--width")?
                    .parse()
                    .ok()
                    .filter(|width| (16..=16_000).contains(width))
                    .ok_or("--width must be between 16 and 16000")?;
            }
            Some("--pages") => {
                max_pages = Some(
                    value(&mut args, "--pages")?
                        .parse()
                        .map_err(|_| "--pages must be a number")?,
                );
            }
            Some("--search") => search = Some(value(&mut args, "--search")?),
            Some("--out") => out_dir = Some(PathBuf::from(value(&mut args, "--out")?)),
            Some("--compare") => compare = true,
            Some("--tiles") => tiles = true,
            Some("--color") => {
                color_mode = match value(&mut args, "--color")?.as_str() {
                    "original" => ColorMode::Original,
                    "smart-dark" => ColorMode::SmartDark,
                    "warm-paper" => ColorMode::WarmPaper,
                    "full-invert" => ColorMode::FullInvert,
                    other => return Err(format!("unknown color mode {other:?}")),
                };
            }
            Some(flag) if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ if file.is_none() => file = Some(PathBuf::from(argument)),
            _ => return Err("only one PDF file can be benchmarked at a time".to_owned()),
        }
    }
    if compare {
        backends = BackendKind::available().to_vec();
        if backends.len() < 2 {
            return Err("--compare needs a build with both engines (--features hayro)".to_owned());
        }
    }
    Ok(BenchOptions {
        file: file.ok_or("missing PDF file")?,
        backends,
        width,
        max_pages,
        search,
        out_dir,
        compare,
        tiles,
        color_mode,
    })
}

/// Runs the benchmark and returns the process exit code.
pub fn run(args: impl IntoIterator<Item = OsString>) -> i32 {
    let options = match parse_options(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return 2;
        }
    };
    let mut renders: Vec<(BackendKind, Vec<Option<ColorImage>>)> = Vec::new();
    for kind in &options.backends {
        match bench_backend(*kind, &options) {
            Ok(images) => renders.push((*kind, images)),
            Err(message) => {
                println!("backend={} error={message:?}", kind.name());
                return 1;
            }
        }
    }
    if options.compare {
        print_comparison(&renders);
    }
    0
}

fn bench_backend(
    kind: BackendKind,
    options: &BenchOptions,
) -> Result<Vec<Option<ColorImage>>, String> {
    let engine_started = Instant::now();
    let engine = create_engine(kind)?;
    let engine_time = engine_started.elapsed();

    let mut images = Vec::new();
    let mut session_error = None;
    let open_started = Instant::now();
    engine.with_document(&options.file, &mut |document| {
        let open_time = open_started.elapsed();
        match bench_document(kind, document, options, engine_time, open_time) {
            Ok(rendered) => images = rendered,
            Err(message) => session_error = Some(message),
        }
    })?;
    match session_error {
        Some(message) => Err(message),
        None => Ok(images),
    }
}

fn bench_document(
    kind: BackendKind,
    document: &dyn PdfDocumentBackend,
    options: &BenchOptions,
    engine_time: Duration,
    open_time: Duration,
) -> Result<Vec<Option<ColorImage>>, String> {
    let page_count = document.page_count();
    let pages = options.max_pages.unwrap_or(page_count).min(page_count);
    println!(
        "backend={} file={:?} pages={page_count} rendered_pages={pages} width={}",
        kind.name(),
        options.file,
        options.width
    );
    println!(
        "engine_init_ms={:.2} open_ms={:.2}",
        millis(engine_time),
        millis(open_time)
    );

    let mut render_times = Vec::with_capacity(pages);
    let mut slowest_pages: Vec<(Duration, usize)> = Vec::new();
    let mut images = Vec::with_capacity(pages);
    let mut failures = 0_usize;
    for page_index in 0..pages {
        let started = Instant::now();
        let result = document.render(render_request(
            page_index,
            options.width,
            options.color_mode,
        ));
        render_times.push(started.elapsed());
        slowest_pages.push((started.elapsed(), page_index + 1));
        match result {
            Ok(page) => {
                if let Some(directory) = &options.out_dir {
                    save_png(directory, kind, page_index, &page.image)?;
                }
                images.push(options.compare.then_some(page.image));
            }
            Err(error) => {
                failures += 1;
                let message = match error {
                    RenderError::Failed(message) => message,
                    RenderError::TileUnsupported => "tile unsupported".to_owned(),
                };
                println!("page={} render_error={message:?}", page_index + 1);
                images.push(None);
            }
        }
    }
    // Sum of render calls only; writing PNGs is not engine time.
    slowest_pages.sort_by(|a, b| b.cmp(a));
    let slowest_pages: Vec<String> = slowest_pages
        .iter()
        .take(5)
        .map(|(time, page)| format!("p{page}:{:.0}ms", millis(*time)))
        .collect();
    println!("slowest_pages={}", slowest_pages.join(","));
    let render_total: Duration = render_times.iter().sum();
    let first = render_times.first().copied().unwrap_or_default();
    render_times.sort();
    println!(
        "first_page_ms={:.2} render_total_ms={:.2} render_p50_ms={:.2} render_p95_ms={:.2} render_max_ms={:.2} render_failures={failures}",
        millis(first),
        millis(render_total),
        millis(percentile(&render_times, 0.50)),
        millis(percentile(&render_times, 0.95)),
        millis(render_times.last().copied().unwrap_or_default()),
    );

    if options.tiles {
        bench_tiles(document, options, pages.min(10));
    }

    let text_started = Instant::now();
    let characters: usize = (0..pages)
        .map(|page_index| {
            document
                .page_text(page_index, None)
                .map(|text| text.chars().count())
                .unwrap_or(0)
        })
        .sum();
    println!(
        "text_ms={:.2} text_chars={characters}",
        millis(text_started.elapsed())
    );

    if let Some(query) = &options.search {
        let search_started = Instant::now();
        let hits = document.search(query, false, false);
        println!(
            "search_ms={:.2} search_hits={}",
            millis(search_started.elapsed()),
            hits.len()
        );
        // The same search again: shows what the engine keeps between searches.
        let repeat_started = Instant::now();
        let repeat_hits = document.search(query, false, false).len();
        println!(
            "search_repeat_ms={:.2} search_repeat_hits={repeat_hits}",
            millis(repeat_started.elapsed())
        );
    }
    if let Some(rss) = resident_memory_mb() {
        println!("rss_mb={rss:.1}");
    }
    Ok(images)
}

/// Renders every 512×512 tile of the first `pages` pages at 2× the page width.
fn bench_tiles(document: &dyn PdfDocumentBackend, options: &BenchOptions, pages: usize) {
    const TILE: i32 = 512;
    let full_width = options.width * 2;
    let mut times = Vec::new();
    let mut slowest: Vec<(Duration, usize)> = Vec::new();
    for page_index in 0..pages {
        let base = render_request(page_index, full_width, options.color_mode);
        let Ok(page) = document.render(base) else {
            continue;
        };
        let full_height = page.image.size[1] as i32;
        for y in (0..full_height).step_by(TILE as usize) {
            for x in (0..full_width).step_by(TILE as usize) {
                let mut request = base;
                request.tile = Some(PdfTileSpec {
                    full_width,
                    full_height,
                    x,
                    y,
                    width: TILE.min(full_width - x),
                    height: TILE.min(full_height - y),
                });
                let started = Instant::now();
                if document.render(request).is_ok() {
                    let elapsed = started.elapsed();
                    times.push(elapsed);
                    slowest.push((elapsed, page_index + 1));
                }
            }
        }
    }
    slowest.sort_by(|a, b| b.cmp(a));
    let slowest: Vec<String> = slowest
        .iter()
        .take(5)
        .map(|(time, page)| format!("p{page}:{:.0}ms", millis(*time)))
        .collect();
    println!("slowest_tiles={}", slowest.join(","));
    let total: Duration = times.iter().sum();
    times.sort();
    println!(
        "tiles={} tile_total_ms={:.2} tile_p50_ms={:.2} tile_p95_ms={:.2}",
        times.len(),
        millis(total),
        millis(percentile(&times, 0.50)),
        millis(percentile(&times, 0.95)),
    );
}

fn render_request(page_index: usize, width: i32, color_mode: ColorMode) -> PdfRenderRequest {
    PdfRenderRequest {
        generation: 0,
        page_index,
        target_width: width,
        color_mode,
        color_options: ColorOptionsKey {
            preserve_color_pixels: true,
            text_rgb: [0, 0, 0],
            background_rgb: [255, 255, 255],
        },
        rotation_quarters: 0,
        mirror_pages: false,
        tile: None,
    }
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn percentile(sorted: &[Duration], fraction: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn resident_memory_mb() -> Option<f64> {
    let pid = sysinfo::get_current_pid().ok()?;
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
    Some(system.process(pid)?.memory() as f64 / (1024.0 * 1024.0))
}

fn save_png(
    directory: &Path,
    kind: BackendKind,
    page_index: usize,
    image: &ColorImage,
) -> Result<(), String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    let bytes: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    let buffer = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)
        .ok_or("rendered image has an invalid size")?;
    let path = directory.join(format!("{}-p{:04}.png", kind.name(), page_index + 1));
    buffer
        .save(&path)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

/// Per-page difference between two renders of the same size.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PixelDifference {
    /// Mean absolute difference per channel, 0–255.
    mean: f64,
    /// Share of pixels where some channel differs by more than 32.
    changed_fraction: f64,
}

fn pixel_difference(a: &ColorImage, b: &ColorImage) -> Option<PixelDifference> {
    if a.size != b.size || a.pixels.is_empty() {
        return None;
    }
    let mut total = 0_u64;
    let mut changed = 0_usize;
    for (pa, pb) in a.pixels.iter().zip(&b.pixels) {
        let mut largest = 0;
        for (ca, cb) in pa.to_array().iter().zip(pb.to_array()) {
            let difference = ca.abs_diff(cb);
            total += u64::from(difference);
            largest = largest.max(difference);
        }
        if largest > 32 {
            changed += 1;
        }
    }
    Some(PixelDifference {
        mean: total as f64 / (a.pixels.len() * 4) as f64,
        changed_fraction: changed as f64 / a.pixels.len() as f64,
    })
}

fn print_comparison(renders: &[(BackendKind, Vec<Option<ColorImage>>)]) {
    let Some((baseline_kind, baseline)) = renders.first() else {
        return;
    };
    for (kind, images) in &renders[1..] {
        let mut worst: Option<(usize, PixelDifference)> = None;
        for (page_index, (a, b)) in baseline.iter().zip(images).enumerate() {
            let difference = match (a, b) {
                (Some(a), Some(b)) => pixel_difference(a, b),
                _ => None,
            };
            match difference {
                Some(difference) => {
                    println!(
                        "compare {}-vs-{} page={} mean_diff={:.2} changed_pct={:.2}",
                        baseline_kind.name(),
                        kind.name(),
                        page_index + 1,
                        difference.mean,
                        difference.changed_fraction * 100.0
                    );
                    if worst.is_none_or(|(_, w)| difference.mean > w.mean) {
                        worst = Some((page_index, difference));
                    }
                }
                None => println!(
                    "compare {}-vs-{} page={} not_comparable (failed render or size mismatch)",
                    baseline_kind.name(),
                    kind.name(),
                    page_index + 1
                ),
            }
        }
        if let Some((page_index, difference)) = worst {
            println!(
                "compare_worst page={} mean_diff={:.2} changed_pct={:.2}",
                page_index + 1,
                difference.mean,
                difference.changed_fraction * 100.0
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn options_parse_flags_and_reject_unknown_ones() {
        let options = parse_options(args(&[
            "doc.pdf", "--width", "800", "--pages", "3", "--search", "dragon", "--out", "renders",
        ]))
        .unwrap();
        assert_eq!(options.file, PathBuf::from("doc.pdf"));
        assert_eq!(options.width, 800);
        assert_eq!(options.max_pages, Some(3));
        assert_eq!(options.search.as_deref(), Some("dragon"));
        assert_eq!(options.out_dir, Some(PathBuf::from("renders")));
        assert!(parse_options(args(&["doc.pdf", "--frobnicate"])).is_err());
        assert!(parse_options(args(&["--width", "800"])).is_err());
        assert!(parse_options(args(&["doc.pdf", "--width", "4"])).is_err());
    }

    #[test]
    fn backend_all_selects_every_compiled_engine() {
        let options = parse_options(args(&["doc.pdf", "--backend", "all"])).unwrap();
        assert_eq!(options.backends, BackendKind::available());
    }

    #[test]
    fn pixel_difference_measures_mean_and_changed_share() {
        let white = ColorImage::new([2, 1], Color32::WHITE);
        let mut other = white.clone();
        other.pixels[0] = Color32::from_rgb(155, 255, 255);
        let difference = pixel_difference(&white, &other).unwrap();
        assert!((difference.mean - 100.0 / 8.0).abs() < 1e-9);
        assert!((difference.changed_fraction - 0.5).abs() < 1e-9);
        assert!(pixel_difference(&white, &ColorImage::new([1, 1], Color32::WHITE)).is_none());
    }

    #[test]
    fn percentile_picks_nearest_rank() {
        let times: Vec<Duration> = (1..=10).map(Duration::from_millis).collect();
        assert_eq!(percentile(&times, 0.5), Duration::from_millis(6));
        assert_eq!(percentile(&times, 0.95), Duration::from_millis(10));
        assert_eq!(percentile(&[], 0.5), Duration::ZERO);
    }
}
