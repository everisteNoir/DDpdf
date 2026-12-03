//! Finding where a page's content is, for Smart Margin.
//!
//! The analysis is deliberately conservative: it would rather report a larger
//! box than cut off a superscript, a page number or a hairline. It combines
//! two sources, and the box is their union:
//!
//! * a low-resolution raster of the page, in which anything that differs from
//!   the page background counts as ink (vector art, images and scans are seen
//!   this way, whatever the content stream looks like), and
//! * the boxes of every glyph, which are exact even for text too small to
//!   survive the low resolution.
//!
//! From the same raster it splits off a running header and footer and spots
//! two-column text. All results are fractions of the page.

use crate::pdf::{Band, ContentBounds, MAX_BANDS};

/// Width of the raster the page is analysed at.
pub(super) const ANALYSIS_WIDTH: i32 = 480;

/// A channel difference from the background above this makes a pixel ink.
/// Anti-aliased hairlines are far fainter than text, so this is low.
const INK_THRESHOLD: u8 = 20;
/// Rows separated by less than this share of the page height belong to one block.
const BLOCK_GAP: f32 = 0.02;
/// A header or footer must be at least this far from the body.
const HEADER_FOOTER_GAP: f32 = 0.025;
/// A header or footer holds at most this share of the page's ink.
const HEADER_FOOTER_MASS: f32 = 0.12;
/// ... and sits within this share of the page height from the top or bottom edge.
const HEADER_FOOTER_ZONE: f32 = 0.16;

/// Analyses an opaque RGBA raster of a page. `text_boxes` are glyph boxes as
/// `[x0, y0, x1, y1]` fractions of the page. `None` for a blank page.
pub(super) fn analyze(
    rgba: &[u8],
    width: usize,
    height: usize,
    text_boxes: &[[f32; 4]],
) -> Option<ContentBounds> {
    if width < 8 || height < 8 || rgba.len() != width * height * 4 {
        return None;
    }
    let background = background_color(rgba, width, height);
    // One byte per pixel, 1 where it differs from the background: every later
    // step reads this instead of recomputing colour differences.
    let mask: Vec<u8> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| u8::from(is_ink(pixel, background)))
        .collect();
    let mut rows = vec![0_u32; height];
    let mut columns = vec![0_u32; width];
    for (count, line) in rows.iter_mut().zip(mask.chunks_exact(width)) {
        for (column, &inked) in columns.iter_mut().zip(line) {
            *column += u32::from(inked);
        }
        *count = line.iter().map(|&inked| u32::from(inked)).sum();
    }
    let ink = rows.iter().map(|&count| count as usize).sum::<usize>();
    let text_union = union_all(text_boxes.iter().copied());
    if ink < (width * height / 5_000).max(6) && text_union.is_none() {
        return None;
    }

    // One pixel of margin: anti-aliasing can leave a faint fringe the
    // threshold misses.
    let (w, h) = (width as f32, height as f32);
    let raster_box = (ink > 0).then(|| {
        let first = |counts: &[u32]| counts.iter().position(|count| *count > 0).unwrap_or(0);
        let last = |counts: &[u32]| counts.iter().rposition(|count| *count > 0).unwrap_or(0);
        [
            (first(&columns) as f32 - 1.0) / w,
            (first(&rows) as f32 - 1.0) / h,
            (last(&columns) as f32 + 2.0) / w,
            (last(&rows) as f32 + 2.0) / h,
        ]
    });
    let rect = clamp_box(union_all(raster_box.into_iter().chain(text_union))?);

    let body_rows = split_header_footer(&rows, height, ink as u32);
    let body_columns = column_counts(&mask, width, body_rows.0, body_rows.1);
    let mut body_box = body_rect(&body_columns, body_rows, width, height).unwrap_or(rect);
    // Text inside the body band belongs to the body even if it is fainter than the threshold.
    let body_text = text_boxes.iter().copied().filter(|text| {
        let centre = (text[1] + text[3]) * 0.5;
        centre >= body_rows.0 as f32 / h && centre <= (body_rows.1 + 1) as f32 / h
    });
    body_box = clamp_box(union_all(std::iter::once(body_box).chain(body_text))?);
    // The body is never larger than the whole content.
    body_box = intersect(body_box, rect).unwrap_or(rect);

    // A title or abstract spanning the page hides the gap in the upper rows,
    // so the lower part of the body is looked at too.
    let gap = column_gap(&body_columns, width)
        .or_else(|| {
            let lower_start = body_rows.0 + (body_rows.1 - body_rows.0) * 35 / 100;
            let lower = column_counts(&mask, width, lower_start, body_rows.1);
            column_gap(&lower, width)
        })
        // A wide figure or equation in the middle of the page fills the gap
        // for its own rows: look at the rows that have a gap of their own.
        .or_else(|| {
            let rows_with_gap = rows_with_a_gap(&mask, width, &rows, body_rows, &body_columns);
            let mut profile = vec![0_u32; width];
            let mut with_gap = 0_usize;
            for (row, has_gap) in &rows_with_gap {
                if *has_gap {
                    with_gap += 1;
                    for (count, &inked) in profile
                        .iter_mut()
                        .zip(&mask[row * width..(row + 1) * width])
                    {
                        *count += u32::from(inked);
                    }
                }
            }
            let ink_rows = rows_with_gap.len().max(1);
            // Most of the page must be columns for this to be one.
            (with_gap * 100 >= ink_rows * 40)
                .then(|| column_gap(&profile, width))
                .flatten()
        });
    // The body as bands of full width and of two columns.
    let bands = gap
        .map(|(start, length)| {
            column_bands(
                &mask,
                width,
                &rows,
                body_rows,
                &(start..start + length),
                height,
            )
        })
        .unwrap_or_default();
    let two_columns = bands.iter().any(|(_, _, columns)| *columns);
    let mut band_list = [Band::default(); MAX_BANDS];
    let band_count = if bands.len() <= MAX_BANDS && two_columns {
        for (slot, (top, bottom, columns)) in band_list.iter_mut().zip(&bands) {
            *slot = Band {
                top: *top as f32 / h,
                bottom: *bottom as f32 / h,
                columns: *columns,
            };
        }
        bands.len()
    } else {
        0
    };
    Some(ContentBounds {
        rect,
        body: body_box,
        ink: ink as f32 / (width * height) as f32,
        columns: if two_columns { 2 } else { 1 },
        bands: band_list,
        band_count: band_count as u8,
        split: gap
            .filter(|_| two_columns)
            .map(|(start, length)| (start as f32 + length as f32 / 2.0) / width as f32),
    })
}

fn is_ink(pixel: &[u8; 4], background: [u8; 3]) -> bool {
    let difference = |channel: usize| pixel[channel].abs_diff(background[channel]);
    difference(0).max(difference(1)).max(difference(2)) > INK_THRESHOLD
}

/// The page background: the dominant colour of the outer ring of the page,
/// which is background almost everywhere; if the ring is not uniform (a
/// full-bleed image, a scanner shadow) the dominant colour of the whole page.
fn background_color(rgba: &[u8], width: usize, height: usize) -> [u8; 3] {
    let ring = (width.min(height) / 50).max(1);
    let mut edge = Histogram::new();
    for (y, line) in rgba.chunks_exact(width * 4).enumerate() {
        let pixels = line.as_chunks::<4>().0;
        if y < ring || y + ring >= height {
            pixels.iter().for_each(|pixel| edge.add(pixel));
        } else {
            let (left, right) = (
                &pixels[..ring.min(width)],
                &pixels[width.saturating_sub(ring)..],
            );
            left.iter().chain(right).for_each(|pixel| edge.add(pixel));
        }
    }
    match edge.dominant() {
        Some((color, share)) if share >= 0.5 => color,
        _ => {
            // The ring is not uniform: take the dominant colour of the page.
            let mut whole = Histogram::new();
            rgba.as_chunks::<4>()
                .0
                .iter()
                .for_each(|pixel| whole.add(pixel));
            whole.dominant().map_or([255; 3], |(color, _)| color)
        }
    }
}

/// Counts colours in 4-bit-per-channel bins and remembers their mean colour.
struct Histogram {
    counts: Vec<u32>,
    sums: Vec<[u32; 3]>,
    total: u32,
}

impl Histogram {
    fn new() -> Self {
        Self {
            counts: vec![0; 4096],
            sums: vec![[0; 3]; 4096],
            total: 0,
        }
    }

    fn add(&mut self, pixel: &[u8; 4]) {
        let bin = (usize::from(pixel[0] >> 4) << 8)
            | (usize::from(pixel[1] >> 4) << 4)
            | usize::from(pixel[2] >> 4);
        self.counts[bin] += 1;
        self.total += 1;
        for channel in 0..3 {
            self.sums[bin][channel] += u32::from(pixel[channel]);
        }
    }

    /// The mean colour of the fullest bin and the share of pixels in it.
    fn dominant(&self) -> Option<([u8; 3], f32)> {
        let best = (0..4096).max_by_key(|bin| self.counts[*bin])?;
        let count = self.counts[best];
        (count > 0).then(|| {
            (
                [0, 1, 2].map(|channel| (self.sums[best][channel] / count) as u8),
                count as f32 / self.total as f32,
            )
        })
    }
}

fn union_all(boxes: impl Iterator<Item = [f32; 4]>) -> Option<[f32; 4]> {
    boxes.fold(None, |union: Option<[f32; 4]>, next| {
        Some(match union {
            None => next,
            Some(current) => [
                current[0].min(next[0]),
                current[1].min(next[1]),
                current[2].max(next[2]),
                current[3].max(next[3]),
            ],
        })
    })
}

fn intersect(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 4]> {
    let result = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (result[2] > result[0] && result[3] > result[1]).then_some(result)
}

fn clamp_box(rect: [f32; 4]) -> [f32; 4] {
    rect.map(|value| value.clamp(0.0, 1.0))
}

/// Splits off a running header and footer. Returns the first and last row of
/// the body.
fn split_header_footer(rows: &[u32], height: usize, total: u32) -> (usize, usize) {
    // Blocks of consecutive ink rows, joined across small gaps.
    let gap = ((height as f32 * BLOCK_GAP) as usize).max(1);
    let mut blocks: Vec<(usize, usize, u32)> = Vec::new();
    for (y, count) in rows.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        match blocks.last_mut() {
            Some(block) if y - block.1 <= gap => {
                block.1 = y;
                block.2 += count;
            }
            _ => blocks.push((y, y, *count)),
        }
    }
    let (Some(first), Some(last)) = (blocks.first().copied(), blocks.last().copied()) else {
        return (0, 0);
    };
    let mut start = first.0;
    let mut end = last.1;
    let h = height as f32;
    let mass = |block: &(usize, usize, u32)| block.2 as f32 / total.max(1) as f32;
    let mut header_split = false;
    if blocks.len() >= 2 {
        let (head, next) = (blocks[0], blocks[1]);
        if (head.1 as f32) / h <= HEADER_FOOTER_ZONE
            && (next.0 - head.1) as f32 / h >= HEADER_FOOTER_GAP
            && mass(&head) <= HEADER_FOOTER_MASS
        {
            start = next.0;
            header_split = true;
        }
        let (tail, previous) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
        // Keep at least one block as the body.
        if (blocks.len() >= 3 || !header_split)
            && (h - tail.0 as f32) / h <= HEADER_FOOTER_ZONE
            && (tail.0 - previous.1) as f32 / h >= HEADER_FOOTER_GAP
            && mass(&tail) <= HEADER_FOOTER_MASS
        {
            end = previous.1;
        }
    }
    (start, end.max(start))
}

fn column_counts(mask: &[u8], width: usize, first_row: usize, last_row: usize) -> Vec<u32> {
    let mut columns = vec![0_u32; width];
    for line in mask
        .chunks_exact(width)
        .skip(first_row)
        .take(last_row + 1 - first_row)
    {
        for (column, &inked) in columns.iter_mut().zip(line) {
            *column += u32::from(inked);
        }
    }
    columns
}

fn body_rect(
    columns: &[u32],
    rows: (usize, usize),
    width: usize,
    height: usize,
) -> Option<[f32; 4]> {
    let first = columns.iter().position(|count| *count > 0)?;
    let last = columns.iter().rposition(|count| *count > 0)?;
    let (w, h) = (width as f32, height as f32);
    Some([
        (first as f32 - 1.0) / w,
        (rows.0 as f32 - 1.0) / h,
        (last as f32 + 2.0) / w,
        (rows.1 as f32 + 2.0) / h,
    ])
}

/// For each row of the body, whether its ink leaves a gap in the middle of
/// the page: the rows of two columns (or of one column of two), as opposed to
/// the rows of something that spans the page.
fn rows_with_a_gap(
    mask: &[u8],
    width: usize,
    rows: &[u32],
    body_rows: (usize, usize),
    body_columns: &[u32],
) -> Vec<(usize, bool)> {
    let Some(first) = body_columns.iter().position(|count| *count > 0) else {
        return Vec::new();
    };
    let last = body_columns
        .iter()
        .rposition(|count| *count > 0)
        .unwrap_or(first);
    let span = last - first + 1;
    let (from, to) = (first + span * 35 / 100, first + span * 65 / 100);
    let minimum_gap = ((width as f32 * 0.02) as usize).max(3);
    (body_rows.0..=body_rows.1)
        .filter(|row| rows[*row] > 0)
        .map(|row| {
            let line = &mask[row * width..(row + 1) * width];
            let (mut run, mut longest) = (0, 0);
            for &inked in &line[from..=to.min(width - 1)] {
                run = if inked == 0 { run + 1 } else { 0 };
                longest = longest.max(run);
            }
            (row, longest >= minimum_gap)
        })
        .collect()
}

/// Divides the body into bands, top to bottom, as `(top, bottom, columns)` in
/// raster rows (the boundaries lie halfway between the ink of neighbours): a
/// row with ink in the gap between the columns belongs to something that
/// spans both (a title, a wide figure or equation), the others to the two
/// columns. A sliver of either kind is absorbed by its neighbours, since it
/// could not be shown on its own.
fn column_bands(
    mask: &[u8],
    width: usize,
    rows: &[u32],
    body_rows: (usize, usize),
    gap: &std::ops::Range<usize>,
    height: usize,
) -> Vec<(usize, usize, bool)> {
    // Runs of rows with ink: (first row, last row, is two columns).
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for row in (body_rows.0..=body_rows.1).filter(|row| rows[*row] > 0) {
        let columns = !row_spans_gap(mask, width, row, gap);
        match runs.last_mut() {
            Some(run) if run.2 == columns => run.1 = row,
            _ => runs.push((row, row, columns)),
        }
    }
    let thin_full = (height / 80).max(3);
    let thin_columns = (height / 30).max(5);
    // The thinnest run (against its own limit) is absorbed first: two thin
    // runs side by side must not swap places with each other.
    loop {
        let mut merged: Vec<(usize, usize, bool)> = Vec::new();
        for run in runs.drain(..) {
            match merged.last_mut() {
                Some(last) if last.2 == run.2 => last.1 = run.1,
                _ => merged.push(run),
            }
        }
        runs = merged;
        let thinnest = runs
            .iter()
            .enumerate()
            .map(|(index, run)| {
                let limit = if run.2 { thin_columns } else { thin_full };
                (index, (run.1 - run.0 + 1) as f32 / limit as f32)
            })
            .filter(|(_, share)| *share < 1.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match thinnest {
            Some((index, _)) if runs.len() > 1 => runs[index].2 = !runs[index].2,
            _ => break,
        }
    }
    // Contiguous bands: each boundary halfway between two runs.
    let mut bands = Vec::with_capacity(runs.len());
    for (index, run) in runs.iter().enumerate() {
        let top = if index == 0 {
            run.0.saturating_sub(2)
        } else {
            (runs[index - 1].1 + 1 + run.0) / 2
        };
        let bottom = if index + 1 == runs.len() {
            (run.1 + 2).min(height)
        } else {
            (run.1 + 1 + runs[index + 1].0) / 2
        };
        bands.push((top, bottom, run.2));
    }
    bands
}

/// Whether row `y` has ink between the columns.
fn row_spans_gap(mask: &[u8], width: usize, y: usize, gap: &std::ops::Range<usize>) -> bool {
    mask.get(y * width + gap.start..y * width + gap.end)
        .is_some_and(|row| row.iter().any(|&inked| inked != 0))
}

/// Two text columns leave an empty strip near the middle of the body, with
/// a good share of the ink on each side of it. Returns that strip as
/// `(start, length)` in columns of the raster.
fn column_gap(columns: &[u32], width: usize) -> Option<(usize, usize)> {
    let first = columns.iter().position(|count| *count > 0)?;
    let last = columns
        .iter()
        .rposition(|count| *count > 0)
        .unwrap_or(first);
    let span = last - first + 1;
    if span < 40 {
        return None;
    }
    let total: u64 = columns.iter().map(|count| u64::from(*count)).sum();
    let peak = columns.iter().copied().max().unwrap_or(0);
    let empty_limit = (peak / 50).max(1);
    let window_start = first + span * 35 / 100;
    let window_end = first + span * 65 / 100;
    let minimum_gap = ((width as f32 * 0.02) as usize).max(3);
    // Longest run of near-empty columns inside the middle window.
    let (mut best_start, mut best_len, mut run_start, mut run_len) = (0, 0, 0, 0);
    let window_end = window_end.min(columns.len() - 1);
    for (x, count) in columns
        .iter()
        .enumerate()
        .take(window_end + 1)
        .skip(window_start)
    {
        if *count <= empty_limit {
            if run_len == 0 {
                run_start = x;
            }
            run_len += 1;
            if run_len > best_len {
                (best_start, best_len) = (run_start, run_len);
            }
        } else {
            run_len = 0;
        }
    }
    if best_len < minimum_gap {
        return None;
    }
    let left: u64 = columns[first..best_start]
        .iter()
        .map(|count| u64::from(*count))
        .sum();
    let right: u64 = columns[best_start + best_len..=last]
        .iter()
        .map(|count| u64::from(*count))
        .sum();
    (left * 100 >= total * 25 && right * 100 >= total * 25).then_some((best_start, best_len))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 200;
    const H: usize = 280;

    /// A white page with filled rectangles `[x0, y0, x1, y1]` (pixels, end exclusive).
    fn page(background: [u8; 3], rectangles: &[([usize; 4], [u8; 3])]) -> Vec<u8> {
        let mut rgba = Vec::with_capacity(W * H * 4);
        for _ in 0..W * H {
            rgba.extend([background[0], background[1], background[2], 255]);
        }
        for ([x0, y0, x1, y1], color) in rectangles {
            for y in *y0..*y1 {
                for x in *x0..*x1 {
                    let at = (y * W + x) * 4;
                    rgba[at..at + 3].copy_from_slice(color);
                }
            }
        }
        rgba
    }

    const BLACK: [u8; 3] = [0, 0, 0];

    fn near(a: [f32; 4], b: [f32; 4], tolerance: f32) -> bool {
        a.iter().zip(b).all(|(p, q)| (p - q).abs() <= tolerance)
    }

    #[test]
    fn a_blank_page_has_no_content() {
        assert!(analyze(&page([255; 3], &[]), W, H, &[]).is_none());
    }

    #[test]
    fn the_box_hugs_the_ink_with_a_pixel_of_margin() {
        let raster = page([255; 3], &[([40, 60, 160, 220], BLACK)]);
        let bounds = analyze(&raster, W, H, &[]).expect("content");
        let expected = [39.0 / 200.0, 59.0 / 280.0, 161.0 / 200.0, 221.0 / 280.0];
        assert!(near(bounds.rect, expected, 1e-4), "{:?}", bounds.rect);
        assert!(bounds.ink > 0.3);
        assert_eq!(bounds.columns, 1);
    }

    #[test]
    fn tinted_pages_use_their_own_background() {
        let paper = [236, 224, 196];
        let raster = page(paper, &[([50, 50, 150, 100], [20, 20, 20])]);
        let bounds = analyze(&raster, W, H, &[]).expect("content");
        assert!(
            bounds.rect[0] > 0.2 && bounds.rect[2] < 0.8,
            "{:?}",
            bounds.rect
        );
    }

    #[test]
    fn a_one_pixel_hairline_is_content() {
        let raster = page([255; 3], &[([10, 5, 11, 270], [90, 90, 90])]);
        let bounds = analyze(&raster, W, H, &[]).expect("a hairline is content");
        assert!(bounds.rect[0] <= 10.0 / 200.0 && bounds.rect[2] >= 11.0 / 200.0);
        assert!(bounds.rect[1] <= 5.0 / 280.0 && bounds.rect[3] >= 270.0 / 280.0);
    }

    #[test]
    fn glyph_boxes_extend_the_box_beyond_faint_raster_content() {
        let raster = page([255; 3], &[([60, 60, 140, 200], BLACK)]);
        // A tiny superscript above and to the right of the body, too small to
        // reach the threshold in the raster.
        let text = [[0.80, 0.10, 0.82, 0.12]];
        let bounds = analyze(&raster, W, H, &text).expect("content");
        assert!(
            bounds.rect[2] >= 0.82 && bounds.rect[1] <= 0.10,
            "{:?}",
            bounds.rect
        );
        // Glyph boxes alone are enough to call a page non-blank.
        assert!(analyze(&page([255; 3], &[]), W, H, &text).is_some());
    }

    #[test]
    fn a_running_header_and_page_number_are_split_from_the_body() {
        let raster = page(
            [255; 3],
            &[
                ([60, 8, 140, 14], BLACK),    // running header
                ([30, 50, 170, 240], BLACK),  // body
                ([95, 266, 105, 272], BLACK), // page number
            ],
        );
        let bounds = analyze(&raster, W, H, &[]).expect("content");
        // The whole-content box still includes both.
        assert!(bounds.rect[1] <= 8.0 / 280.0 && bounds.rect[3] >= 272.0 / 280.0);
        // The body box does not.
        assert!(bounds.body[1] > 40.0 / 280.0, "{:?}", bounds.body);
        assert!(bounds.body[3] < 250.0 / 280.0, "{:?}", bounds.body);
        assert!(bounds.body[0] <= 30.0 / 200.0 && bounds.body[2] >= 170.0 / 200.0);
    }

    #[test]
    fn a_page_of_one_block_has_no_header_or_footer() {
        let raster = page([255; 3], &[([30, 100, 170, 180], BLACK)]);
        let bounds = analyze(&raster, W, H, &[]).expect("content");
        assert!(
            near(bounds.body, bounds.rect, 0.02),
            "{:?} {:?}",
            bounds.body,
            bounds.rect
        );
    }

    #[test]
    fn two_text_columns_are_recognised() {
        let two = page(
            [255; 3],
            &[([20, 40, 92, 240], BLACK), ([108, 40, 180, 240], BLACK)],
        );
        let found = analyze(&two, W, H, &[]).expect("content");
        assert_eq!(found.columns, 2);
        // The gap is between x = 92 and x = 108 of 200.
        let split = found.split.expect("a split between the columns");
        assert!((split - 0.5).abs() < 0.03, "{split}");
        // Two plain columns are a single band of columns.
        let bands = &found.bands[..usize::from(found.band_count)];
        assert_eq!(bands.len(), 1, "{bands:?}");
        assert!(bands[0].columns);
        // A title across both columns: a full-width band above the columns.
        let titled = page(
            [255; 3],
            &[
                ([20, 40, 180, 60], BLACK),
                ([20, 90, 92, 240], BLACK),
                ([108, 90, 180, 240], BLACK),
            ],
        );
        let found = analyze(&titled, W, H, &[]).expect("content");
        let bands = &found.bands[..usize::from(found.band_count)];
        assert_eq!(bands.len(), 2, "{bands:?}");
        assert!(!bands[0].columns && bands[1].columns);
        // The boundary lies between the title and the columns, and the bands touch.
        assert!(bands[0].bottom > 60.0 / H as f32 && bands[0].bottom < 90.0 / H as f32);
        assert!((bands[0].bottom - bands[1].top).abs() < 1e-6);
        // A figure across both columns in the middle: columns, figure, columns.
        let figure = page(
            [255; 3],
            &[
                ([20, 60, 92, 110], BLACK),
                ([108, 60, 180, 110], BLACK),
                ([20, 125, 180, 170], BLACK),
                ([20, 185, 92, 240], BLACK),
                ([108, 185, 180, 240], BLACK),
            ],
        );
        let found = analyze(&figure, W, H, &[]).expect("content");
        let kinds: Vec<bool> = found.bands[..usize::from(found.band_count)]
            .iter()
            .map(|band| band.columns)
            .collect();
        assert_eq!(kinds, [true, false, true]);
        assert!(found.split.is_some());
        // Text of one column only has no bands.
        let one = page([255; 3], &[([20, 40, 180, 240], BLACK)]);
        assert_eq!(analyze(&one, W, H, &[]).expect("content").columns, 1);
        // A narrow body with a lopsided gap is not two columns.
        let lopsided = page(
            [255; 3],
            &[([20, 40, 60, 240], BLACK), ([150, 40, 152, 240], BLACK)],
        );
        assert_eq!(analyze(&lopsided, W, H, &[]).expect("content").columns, 1);
    }
}
