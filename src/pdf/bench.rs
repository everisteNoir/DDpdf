//! Headless benchmark for the PDF engine (see `docs/hayro-migration.md`).
//!
//! ```text
//! ddpdf --bench <file.pdf> [--width PX] [--pages N] [--search TEXT]
//!       [--out DIR] [--tiles] [--margins] [--math-extract]
//!       [--color original|smart-dark|warm-paper|full-invert]
//! ```
//!
//! Results go to stdout as `key=value` lines so runs can be diffed and
//! collected by scripts. The release build of DDpdf is a GUI program on
//! Windows, so redirect its output: `ddpdf.exe --bench a.pdf | Out-File r.txt`.

use super::backend::{create_engine, PdfDocumentBackend};
use super::{ColorOptionsKey, PdfRenderRequest, PdfTileSpec, SearchScope};
use crate::color::ColorMode;
use eframe::egui::ColorImage;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const BENCH_ARGUMENT: &str = "--bench";

#[derive(Debug, Clone, PartialEq)]
struct BenchOptions {
    file: PathBuf,
    width: i32,
    max_pages: Option<usize>,
    search: Option<String>,
    /// What `--search` looks through: all, text or formulas.
    scope: SearchScope,
    out_dir: Option<PathBuf>,
    /// Also render the first pages as 512×512 tiles, as the viewer does when zoomed in.
    tiles: bool,
    /// Check Smart Margin analysis against the rendered ink of every page.
    margins: bool,
    /// Extract the structure (blocks, lines, spans) of every page; with
    /// `--out`, also write the first pages with the boxes drawn on them.
    math_extract: bool,
    color_mode: ColorMode,
}

const USAGE: &str = "usage: ddpdf --bench <file.pdf> [--width PX] [--pages N] [--search TEXT [--scope all|text|formulas]] [--out DIR] [--tiles] [--margins] [--math-extract] [--color MODE]";

fn parse_options(args: impl IntoIterator<Item = OsString>) -> Result<BenchOptions, String> {
    let mut args = args.into_iter();
    let mut file = None;
    let mut width = 1200;
    let mut max_pages = None;
    let mut search = None;
    let mut scope = SearchScope::All;
    let mut out_dir = None;
    let mut tiles = false;
    let mut margins = false;
    let mut math_extract = false;
    let mut color_mode = ColorMode::Original;
    let value = |args: &mut dyn Iterator<Item = OsString>, flag: &str| {
        args.next()
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| format!("{flag} needs a value"))
    };
    while let Some(argument) = args.next() {
        match argument.to_str() {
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
            Some("--scope") => {
                scope = match value(&mut args, "--scope")?.as_str() {
                    "all" => SearchScope::All,
                    "text" => SearchScope::Text,
                    "formulas" => SearchScope::Formulas,
                    _ => return Err("--scope must be all, text or formulas".to_owned()),
                }
            }
            Some("--out") => out_dir = Some(PathBuf::from(value(&mut args, "--out")?)),
            Some("--tiles") => tiles = true,
            Some("--margins") => margins = true,
            Some("--math-extract") => math_extract = true,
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
    Ok(BenchOptions {
        file: file.ok_or("missing PDF file")?,
        width,
        max_pages,
        search,
        scope,
        out_dir,
        tiles,
        margins,
        math_extract,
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
    match bench(&options) {
        Ok(()) => 0,
        Err(message) => {
            println!("error={message:?}");
            1
        }
    }
}

fn bench(options: &BenchOptions) -> Result<(), String> {
    let engine_started = Instant::now();
    let engine = create_engine();
    let engine_time = engine_started.elapsed();

    let mut session_error = None;
    let open_started = Instant::now();
    engine.with_document(&options.file, None, &mut |document| {
        let open_time = open_started.elapsed();
        if let Err(message) =
            bench_document(engine.name(), document, options, engine_time, open_time)
        {
            session_error = Some(message);
        }
    })?;
    session_error.map_or(Ok(()), Err)
}

fn bench_document(
    engine: &str,
    document: &dyn PdfDocumentBackend,
    options: &BenchOptions,
    engine_time: Duration,
    open_time: Duration,
) -> Result<(), String> {
    // DDPDF_BENCH_OUTLINE=1 prints the bookmarks of the document.
    if std::env::var_os("DDPDF_BENCH_OUTLINE").is_some() {
        for entry in document.outline() {
            println!(
                "outline depth={} page={:?} {:?}",
                entry.depth, entry.page_index, entry.title
            );
        }
    }
    // The details of a document that are read once it is open (page labels and
    // embedded files) are walked too, so the corpus smoke test covers them.
    if std::env::var_os("DDPDF_BENCH_OUTLINE").is_some() {
        println!(
            "details labels={} attachments={}",
            document.page_labels().len(),
            document.attachments().len()
        );
    }
    let page_count = document.page_count();
    let pages = options.max_pages.unwrap_or(page_count).min(page_count);
    println!(
        "engine={engine} file={:?} pages={page_count} rendered_pages={pages} width={}",
        options.file, options.width
    );
    println!(
        "engine_init_ms={:.2} open_ms={:.2}",
        millis(engine_time),
        millis(open_time)
    );

    let mut render_times = Vec::with_capacity(pages);
    let mut slowest_pages: Vec<(Duration, usize)> = Vec::new();
    let mut failures = 0_usize;
    for page_index in 0..pages {
        let started = Instant::now();
        let result = document.render(render_request(
            page_index,
            options.width,
            options.color_mode,
        ));
        let elapsed = started.elapsed();
        render_times.push(elapsed);
        slowest_pages.push((elapsed, page_index + 1));
        match result {
            Ok(page) => {
                if let Some(directory) = &options.out_dir {
                    save_png(directory, page_index, &page.image)?;
                }
            }
            Err(message) => {
                failures += 1;
                println!("page={} render_error={message:?}", page_index + 1);
            }
        }
    }
    slowest_pages.sort_by(|a, b| b.cmp(a));
    let slowest_pages: Vec<String> = slowest_pages
        .iter()
        .take(5)
        .map(|(time, page)| format!("p{page}:{:.0}ms", millis(*time)))
        .collect();
    println!("slowest_pages={}", slowest_pages.join(","));
    // Sum of render calls only; writing PNGs is not engine time.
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
    if options.margins {
        bench_margins(document, options, pages);
    }
    if options.math_extract {
        bench_math_extract(document, options, pages)?;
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
        let hits = document.search(query, false, false, options.scope);
        println!(
            "search_ms={:.2} search_hits={}",
            millis(search_started.elapsed()),
            hits.len()
        );
        for hit in hits.iter().take(5) {
            println!("hit page={} {}", hit.page_index + 1, hit.preview);
        }
        // The same search again: shows what the engine keeps between searches.
        let repeat_started = Instant::now();
        let repeat_hits = document.search(query, false, false, options.scope).len();
        println!(
            "search_repeat_ms={:.2} search_repeat_hits={repeat_hits}",
            millis(repeat_started.elapsed())
        );
    }
    if let Some(rss) = resident_memory_mb() {
        println!("rss_mb={rss:.1}");
    }
    Ok(())
}

/// Extracts the structure of every page and reports the cost and what was
/// found. With `--out`, the first pages are written with blocks (red) and
/// lines (blue) drawn on the rendered page, to check the reading order by eye.
fn bench_math_extract(
    document: &dyn PdfDocumentBackend,
    options: &BenchOptions,
    pages: usize,
) -> Result<(), String> {
    use crate::math::ExtractionStatus;
    const OVERLAY_PAGES: usize = 6;
    let mut times = Vec::new();
    let (mut blocks, mut lines, mut spans, mut no_text, mut failed) = (0_usize, 0, 0, 0, 0);
    let (mut fonts, mut spans_with_font) = (0_usize, 0_usize);
    let mut found: Vec<crate::math::structure::MathItem> = Vec::new();
    let mut detect_time = Duration::ZERO;
    let mut per_page: Vec<(
        Vec<crate::math::structure::MathItem>,
        crate::math::structure::PageReferences,
    )> = Vec::new();
    let mut reference_time = Duration::ZERO;
    for page_index in 0..pages {
        let started = Instant::now();
        let page = document.extract_page(page_index);
        times.push(started.elapsed());
        let Some(page) = page else {
            failed += 1;
            per_page.push(Default::default());
            continue;
        };
        no_text += usize::from(page.status == ExtractionStatus::NoText);
        // DDPDF_BENCH_LINES=N prints the lines of page N (1-based) as read.
        if std::env::var("DDPDF_BENCH_LINES")
            .ok()
            .and_then(|n| n.parse::<usize>().ok())
            == Some(page_index + 1)
        {
            for block in &page.blocks {
                for line in &block.lines {
                    println!(
                        "line page={} [{:.3} {:.3} {:.3} {:.3}] {:?}",
                        page_index + 1,
                        line.bounds[0] / page.page_width.max(1.0),
                        line.bounds[1] / page.page_height.max(1.0),
                        line.bounds[2] / page.page_width.max(1.0),
                        line.bounds[3] / page.page_height.max(1.0),
                        line.text()
                    );
                }
            }
        }
        let detect_started = Instant::now();
        let items = crate::math::structure::detect_page(&page);
        detect_time += detect_started.elapsed();
        let reference_started = Instant::now();
        let references = crate::math::structure::find_references(&page, &items);
        reference_time += reference_started.elapsed();
        found.extend(items.iter().cloned());
        per_page.push((items, references));
        let references = &per_page[per_page.len() - 1].1;
        // DDPDF_BENCH_OPEN=1 prints the statements that go on overleaf and the
        // pages that have the rest of one at their head.
        if std::env::var_os("DDPDF_BENCH_OPEN").is_some() {
            for item in per_page[per_page.len() - 1]
                .0
                .iter()
                .filter(|item| item.open_end)
            {
                println!("open_end page={} {:?}", page_index + 1, item.label);
            }
            if let Some(head) = references.head {
                println!("head page={} {head:?}", page_index + 1);
            }
        }
        // DDPDF_BENCH_SYMBOLS=1 prints what each page says its symbols are.
        if std::env::var_os("DDPDF_BENCH_SYMBOLS").is_some() {
            for note in references
                .symbols
                .iter()
                .filter(|note| note.meaning.is_some())
            {
                println!(
                    "symbol page={} {} uses={} {:?}",
                    page_index + 1,
                    note.symbol,
                    note.uses,
                    note.meaning
                );
            }
        }
        blocks += page.blocks.len();
        fonts += page.fonts.len();
        for block in &page.blocks {
            lines += block.lines.len();
            for line in &block.lines {
                spans += line.spans.len();
                spans_with_font += line.spans.iter().filter(|span| span.font.is_some()).count();
            }
        }
        // DDPDF_BENCH_OVERLAY=N draws page N (1-based) too, whatever its place.
        let wanted = std::env::var("DDPDF_BENCH_OVERLAY")
            .is_ok_and(|value| value.parse::<usize>().ok() == Some(page_index + 1));
        if let (Some(directory), true) = (&options.out_dir, page_index < OVERLAY_PAGES || wanted) {
            if let Ok(rendered) = document.render(render_request(
                page_index,
                options.width,
                ColorMode::Original,
            )) {
                save_overlay(
                    directory,
                    page_index,
                    &rendered.image,
                    &page,
                    references,
                    &per_page[per_page.len() - 1].0,
                )?;
            }
        }
    }
    let total: Duration = times.iter().sum();
    times.sort();
    println!(
        "math_pages={pages} math_failed={failed} math_no_text={no_text} math_blocks={blocks} math_lines={lines} math_spans={spans} math_fonts={fonts} math_spans_with_font={spans_with_font}"
    );
    println!(
        "math_total_ms={:.2} math_p50_ms={:.2} math_p95_ms={:.2} math_max_ms={:.2}",
        millis(total),
        millis(percentile(&times, 0.50)),
        millis(percentile(&times, 0.95)),
        millis(times.last().copied().unwrap_or_default()),
    );
    use crate::math::structure::{Confidence, Kind};
    let count = |kind: Kind| found.iter().filter(|item| item.kind == kind).count();
    let kinds: Vec<String> = Kind::ALL
        .iter()
        .map(|kind| format!("{}={}", kind.label().to_lowercase(), count(*kind)))
        .collect();
    let level = |level: Confidence| found.iter().filter(|item| item.confidence == level).count();
    println!(
        "math_items={} high={} medium={} low={} {} detect_ms={:.2}",
        found.len(),
        level(Confidence::High),
        level(Confidence::Medium),
        level(Confidence::Low),
        kinds.join(" "),
        millis(detect_time)
    );
    // As the reader settles them once the whole document is read.
    let mut settled: Vec<_> = per_page.iter().map(|(_, found)| found.clone()).collect();
    crate::math::structure::settle_captions(&mut settled);
    for ((_, found), settled) in per_page.iter_mut().zip(settled) {
        *found = settled;
    }
    report_references(&per_page, reference_time);
    let shown = if std::env::var_os("DDPDF_BENCH_ITEMS").is_some() {
        usize::MAX
    } else {
        40
    };
    for item in found.iter().take(shown) {
        println!(
            "item page={} {:?} {:?} {:?} {:?} bounds=[{:.3} {:.3} {:.3} {:.3}]",
            item.page + 1,
            item.kind,
            item.confidence,
            item.label,
            item.evidence.chars().take(60).collect::<String>(),
            item.bounds[0],
            item.bounds[1],
            item.bounds[2],
            item.bounds[3]
        );
    }
    Ok(())
}

fn report_references(
    per_page: &[(
        Vec<crate::math::structure::MathItem>,
        crate::math::structure::PageReferences,
    )],
    reference_time: Duration,
) {
    use crate::math::structure::{Basis, Graph, PageView, Resolution};
    let views: Vec<PageView<'_>> = per_page
        .iter()
        .map(|(items, references)| PageView { items, references })
        .collect();
    let started = Instant::now();
    let graph = Graph::new(&views);
    let graph_time = started.elapsed();
    let count = |wanted: fn(&Resolution) -> bool| {
        graph
            .citations
            .iter()
            .filter(|citation| wanted(&citation.resolution))
            .count()
    };
    let equations: usize = per_page
        .iter()
        .map(|(_, references)| references.equations.len())
        .sum();
    let (mut written, mut inferred, mut proofs) = (0, 0, 0);
    for (page, (items, _)) in per_page.iter().enumerate() {
        for (index, item) in items.iter().enumerate() {
            let relations = graph.relations(crate::math::structure::Loc { page, index });
            if item.kind == crate::math::structure::Kind::Proof {
                proofs += 1;
            }
            match relations.proves.map(|link| link.basis) {
                Some(Basis::Written) => written += 1,
                Some(Basis::Inferred) => inferred += 1,
                None => {}
            }
        }
    }
    println!(
        "math_mentions={} resolved={} by_context={} ambiguous={} unresolved={} equation_labels={equations} proofs={proofs} proof_written={written} proof_inferred={inferred} references_ms={:.2} graph_ms={:.2}",
        graph.citations.len(),
        count(|r| matches!(r, Resolution::Resolved(_))),
        graph
            .citations
            .iter()
            .filter(|citation| citation.by_context)
            .count(),
        count(|r| matches!(r, Resolution::Ambiguous(_))),
        count(|r| matches!(r, Resolution::Unresolved)),
        millis(reference_time),
        millis(graph_time),
    );
    // How far, in pages, the equations chosen by position are from the mention.
    let mut distance = [0_usize; 5];
    for citation in graph.citations.iter().filter(|c| c.by_context) {
        if let Resolution::Resolved(crate::math::structure::Spot::Equation { page, .. }) =
            citation.resolution
        {
            let apart = page.abs_diff(citation.page);
            distance[match apart {
                0 => 0,
                1 => 1,
                2..=3 => 2,
                4..=10 => 3,
                _ => 4,
            }] += 1;
        }
    }
    println!(
        "equations_by_position pages_apart: same={} 1={} 2-3={} 4-10={} more={}",
        distance[0], distance[1], distance[2], distance[3], distance[4]
    );
    let objects = |citation: &&crate::math::structure::Citation| {
        matches!(
            per_page[citation.page].1.mentions[citation.mention].target,
            crate::math::structure::Target::Figure | crate::math::structure::Target::Table
        )
    };
    println!(
        "figure_table_mentions={} resolved={} ambiguous={} unresolved={}",
        graph.citations.iter().filter(objects).count(),
        graph
            .citations
            .iter()
            .filter(objects)
            .filter(|c| matches!(c.resolution, Resolution::Resolved(_)))
            .count(),
        graph
            .citations
            .iter()
            .filter(objects)
            .filter(|c| matches!(c.resolution, Resolution::Ambiguous(_)))
            .count(),
        graph
            .citations
            .iter()
            .filter(objects)
            .filter(|c| matches!(c.resolution, Resolution::Unresolved))
            .count(),
    );
    let is_citation = |citation: &crate::math::structure::Citation| {
        per_page[citation.page].1.mentions[citation.mention].target
            == crate::math::structure::Target::Citation
    };
    for (page, (_, references)) in per_page.iter().enumerate() {
        for caption in &references.captions {
            println!(
                "caption page={} {} [{:.3} {:.3} {:.3} {:.3}] below={} sure={} {:?}",
                page + 1,
                caption.label(),
                caption.bounds[0],
                caption.bounds[1],
                caption.bounds[2],
                caption.bounds[3],
                caption.object_below,
                caption.sure,
                caption.text.chars().take(40).collect::<String>()
            );
        }
        if !references.equations.is_empty() {
            let numbers: Vec<&str> = references
                .equations
                .iter()
                .map(|label| label.number.as_str())
                .collect();
            println!("equation_numbers page={} {}", page + 1, numbers.join(" "));
            if std::env::var_os("DDPDF_BENCH_BOXES").is_some() {
                for label in &references.equations {
                    println!(
                        "equation_box page={} {} {:.3} {:.3} {:.3} {:.3}",
                        page + 1,
                        label.number,
                        label.bounds[0],
                        label.bounds[1],
                        label.bounds[2],
                        label.bounds[3]
                    );
                }
            }
        }
    }
    let toc: Vec<(usize, &crate::math::structure::ContentsEntry)> = per_page
        .iter()
        .enumerate()
        .flat_map(|(page, (_, references))| references.contents.iter().map(move |e| (page, e)))
        .collect();
    println!("contents_entries={}", toc.len());
    for (page, entry) in toc.iter().step_by((toc.len() / 8).max(1)) {
        println!(
            "contents page={} depth={} {:?} {:?} -> {}",
            page + 1,
            entry.depth,
            entry.number,
            entry.title,
            entry.printed
        );
    }
    let printed: Vec<&[crate::math::structure::PrintedNumber]> = per_page
        .iter()
        .map(|(_, references)| references.numbers.as_slice())
        .collect();
    let labels = crate::math::structure::infer_labels(&printed);
    let shown: Vec<String> = labels
        .iter()
        .enumerate()
        .map(|(page, label)| label.clone().unwrap_or_else(|| format!("({})", page + 1)))
        .collect();
    match crate::math::structure::place(toc.iter().map(|(_, entry)| *entry), &shown) {
        Some(placed) => println!(
            "contents_placed={}/{}",
            placed.iter().filter(|found| found.page.is_some()).count(),
            placed.len()
        ),
        None => println!("contents_placed=none"),
    }
    let named = labels.iter().filter(|label| label.is_some()).count();
    let sample: Vec<String> = labels
        .iter()
        .enumerate()
        .step_by((labels.len() / 12).max(1))
        .map(|(page, label)| format!("{}={}", page + 1, label.as_deref().unwrap_or("-")))
        .collect();
    println!(
        "printed_page_numbers named={named}/{} {}",
        labels.len(),
        sample.join(" ")
    );
    let entries: usize = per_page
        .iter()
        .map(|(_, references)| references.entries.len())
        .sum();
    let cited = graph
        .citations
        .iter()
        .filter(|citation| is_citation(citation))
        .count();
    let cited_found = graph
        .citations
        .iter()
        .filter(|citation| {
            is_citation(citation) && matches!(citation.resolution, Resolution::Resolved(_))
        })
        .count();
    println!("bibliography_entries={entries} bracketed={cited} bracketed_resolved={cited_found}");
    for citation in graph
        .citations
        .iter()
        .filter(|citation| is_citation(citation))
        .step_by(7)
        .take(6)
    {
        let mention = &per_page[citation.page].1.mentions[citation.mention];
        let target = match &citation.resolution {
            Resolution::Resolved(crate::math::structure::Spot::Entry { page, index }) => {
                per_page[*page].1.entries[*index]
                    .text
                    .chars()
                    .take(50)
                    .collect()
            }
            _ => "not an entry".to_owned(),
        };
        println!(
            "bracket page={} {:?} -> {target}",
            citation.page + 1,
            mention.text
        );
    }
    if std::env::var_os("DDPDF_BENCH_ITEMS").is_some() {
        for citation in graph
            .citations
            .iter()
            .filter(|citation| is_citation(citation))
            .filter(|citation| !matches!(citation.resolution, Resolution::Resolved(_)))
        {
            let mention = &per_page[citation.page].1.mentions[citation.mention];
            println!(
                "unresolved_bracket page={} {:?} number={:?}",
                citation.page + 1,
                mention.text,
                mention.number
            );
        }
    }
    let all = std::env::var_os("DDPDF_BENCH_ITEMS").is_some();
    // The mentions that did not resolve are the ones worth reading.
    for citation in graph
        .citations
        .iter()
        .filter(|citation| !matches!(citation.resolution, Resolution::Resolved(_)))
        .filter(|citation| !is_citation(citation))
        .step_by(if all { 1 } else { 5 })
        .take(if all { usize::MAX } else { 20 })
    {
        let mention = &per_page[citation.page].1.mentions[citation.mention];
        println!(
            "mention page={} {:?} -> {}",
            citation.page + 1,
            mention.text,
            match &citation.resolution {
                Resolution::Resolved(_) => "resolved".to_owned(),
                Resolution::Ambiguous(spots) => format!(
                    "ambiguous({}) on pages {}",
                    spots.len(),
                    spots
                        .iter()
                        .map(|spot| match spot {
                            crate::math::structure::Spot::Item(loc) => loc.page + 1,
                            crate::math::structure::Spot::Equation { page, .. }
                            | crate::math::structure::Spot::Entry { page, .. }
                            | crate::math::structure::Spot::Caption { page, .. } => page + 1,
                        })
                        .map(|page| page.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
                Resolution::Unresolved => "unresolved".to_owned(),
            }
        );
    }
}

fn save_overlay(
    directory: &Path,
    page_index: usize,
    image: &ColorImage,
    page: &crate::math::ExtractedPage,
    references: &crate::math::structure::PageReferences,
    items: &[crate::math::structure::MathItem],
) -> Result<(), String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    let bytes: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    let mut buffer = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)
        .ok_or("rendered image has an invalid size")?;
    let scale = image.size[0] as f32 / page.page_width.max(1.0);
    let mut outline = |bounds: [f32; 4], colour: [u8; 4]| {
        let [x0, y0, x1, y1] = bounds.map(|value| (value * scale).round() as i64);
        for x in x0..=x1 {
            for y in [y0, y1] {
                put(&mut buffer, x, y, colour);
            }
        }
        for y in y0..=y1 {
            for x in [x0, x1] {
                put(&mut buffer, x, y, colour);
            }
        }
    };
    for block in &page.blocks {
        for line in &block.lines {
            outline(line.bounds, [30, 80, 255, 255]);
        }
        outline(block.bounds, [255, 0, 0, 255]);
    }
    // What the reader takes a peek at: captions with their figure or table
    // (green) and numbered equations (magenta), as shares of the page.
    let (width, height) = (page.page_width, page.page_height);
    let scaled = |b: [f32; 4]| [b[0] * width, b[1] * height, b[2] * width, b[3] * height];
    for item in items {
        outline(scaled(item.bounds), [255, 140, 0, 255]);
    }
    for caption in &references.captions {
        outline(scaled(caption.bounds), [0, 170, 0, 255]);
    }
    for label in &references.equations {
        outline(scaled(label.bounds), [220, 0, 220, 255]);
    }
    let path = directory.join(format!("structure-{:04}.png", page_index + 1));
    buffer
        .save(&path)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

fn put(image: &mut image::RgbaImage, x: i64, y: i64, colour: [u8; 4]) {
    if let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) {
        if x < image.width() && y < image.height() {
            image.put_pixel(x, y, image::Rgba(colour));
        }
    }
}

/// Where a page's content is, per the analysis, against the ink of the
/// rendered page: ink outside the analysed box would be cut by Smart Margin.
fn bench_margins(document: &dyn PdfDocumentBackend, options: &BenchOptions, pages: usize) {
    let mut analysis_times = Vec::new();
    let (mut blank, mut leaking) = (0_usize, 0_usize);
    for page_index in 0..pages {
        let started = Instant::now();
        let bounds = document.analyze_content(page_index);
        analysis_times.push(started.elapsed());
        let Some(bounds) = bounds else {
            blank += 1;
            continue;
        };
        let Ok(page) = document.render(render_request(
            page_index,
            options.width,
            ColorMode::Original,
        )) else {
            continue;
        };
        let leak = ink_outside(&page.image, bounds.rect);
        if leak > 0 {
            leaking += 1;
        }
        println!(
            "margins page={} box=[{:.3},{:.3},{:.3},{:.3}] columns={} split={:?} ink_outside_px={leak} bands={:?}",
            page_index + 1,
            bounds.rect[0],
            bounds.rect[1],
            bounds.rect[2],
            bounds.rect[3],
            bounds.columns,
            bounds.split,
            &bounds.bands[..usize::from(bounds.band_count)]
        );
    }
    let total: Duration = analysis_times.iter().sum();
    println!(
        "margins_pages={pages} margins_blank={blank} margins_leaking_pages={leaking} analysis_total_ms={:.2}",
        millis(total)
    );
}

/// Counts ink pixels outside `rect` (fractions of the image), allowing one
/// pixel of slack for anti-aliasing at the edge. Ink is whatever differs
/// clearly from the page background, the most common colour on the image's
/// border, so dark pages are judged by their own background.
fn ink_outside(image: &ColorImage, rect: [f32; 4]) -> usize {
    use std::collections::HashMap;
    let [width, height] = image.size;
    let mut border: HashMap<[u8; 3], usize> = HashMap::new();
    for (index, pixel) in image.pixels.iter().enumerate() {
        let (x, y) = (index % width, index / width);
        if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
            *border.entry([pixel.r(), pixel.g(), pixel.b()]).or_default() += 1;
        }
    }
    let background = border
        .into_iter()
        .max_by_key(|(_, count)| *count)
        .map_or([255; 3], |(color, _)| color);
    let (x0, y0) = (
        (rect[0] * width as f32) as isize - 1,
        (rect[1] * height as f32) as isize - 1,
    );
    let (x1, y1) = (
        (rect[2] * width as f32).ceil() as isize + 1,
        (rect[3] * height as f32).ceil() as isize + 1,
    );
    image
        .pixels
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let (x, y) = ((index % width) as isize, (index / width) as isize);
            let outside = x < x0 || x >= x1 || y < y0 || y >= y1;
            let differs = [pixel.r(), pixel.g(), pixel.b()]
                .iter()
                .zip(background)
                .any(|(channel, base)| channel.abs_diff(base) > 40);
            outside && differs
        })
        .count()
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
        crop: None,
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

fn save_png(directory: &Path, page_index: usize, image: &ColorImage) -> Result<(), String> {
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("could not create {}: {error}", directory.display()))?;
    let bytes: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_array())
        .collect();
    let buffer = image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)
        .ok_or("rendered image has an invalid size")?;
    let path = directory.join(format!("page-{:04}.png", page_index + 1));
    buffer
        .save(&path)
        .map_err(|error| format!("could not write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    #[test]
    fn options_parse_flags_and_reject_unknown_ones() {
        let options = parse_options(args(&[
            "doc.pdf",
            "--width",
            "800",
            "--pages",
            "3",
            "--search",
            "dragon",
            "--out",
            "renders",
            "--tiles",
            "--color",
            "smart-dark",
        ]))
        .unwrap();
        assert_eq!(options.file, PathBuf::from("doc.pdf"));
        assert_eq!(options.width, 800);
        assert_eq!(options.max_pages, Some(3));
        assert_eq!(options.search.as_deref(), Some("dragon"));
        assert_eq!(options.out_dir, Some(PathBuf::from("renders")));
        assert!(options.tiles);
        assert_eq!(options.color_mode, ColorMode::SmartDark);
        assert!(parse_options(args(&["doc.pdf", "--frobnicate"])).is_err());
        assert!(parse_options(args(&["--width", "800"])).is_err());
        assert!(parse_options(args(&["doc.pdf", "--width", "4"])).is_err());
        assert!(parse_options(args(&["doc.pdf", "--color", "neon"])).is_err());
    }

    #[test]
    fn percentile_picks_nearest_rank() {
        let times: Vec<Duration> = (1..=10).map(Duration::from_millis).collect();
        assert_eq!(percentile(&times, 0.5), Duration::from_millis(6));
        assert_eq!(percentile(&times, 0.95), Duration::from_millis(10));
        assert_eq!(percentile(&[], 0.5), Duration::ZERO);
    }
}
