//! Turns the glyphs of a page into lines and blocks in reading order.
//!
//! Glyphs are clustered into lines by vertical overlap (a superscript still
//! belongs to its line), lines are cut at wide horizontal gaps into segments,
//! and the segments are ordered with a recursive XY-cut: a page is cut where
//! blank bands run across it, top part first, and where blank strips run down
//! it, left part first. A title above two columns therefore reads before the
//! left column, which reads before the right one.

use super::model::{
    ExtractedPage, ExtractionStatus, FontInfo, RawGlyph, TextBlock, TextLine, TextSpan,
};
use std::collections::BTreeMap;

/// More glyphs than a page of text can hold; the rest are dropped.
const MAX_GLYPHS: usize = 400_000;
/// A blank band across a region at least this many glyph heights high cuts it.
const HORIZONTAL_CUT: f32 = 0.5;
/// A blank strip down a region at least this many glyph heights wide cuts it.
const VERTICAL_CUT: f32 = 0.8;
/// A line is cut into segments at gaps this many (local) glyph heights wide.
const SEGMENT_GAP: f32 = 0.8;
/// A gap this many glyph heights wide between glyphs is a space.
const WORD_GAP: f32 = 0.15;
/// Sizes closer than this are the same size.
const SAME_SIZE: f32 = 0.03;
/// Consecutive lines whose sizes differ by more than this are separate blocks.
const BLOCK_SIZE_STEP: f32 = 0.2;
const MAX_CUT_DEPTH: usize = 48;

struct Segment {
    line: usize,
    /// Glyph indices, left to right.
    glyphs: Vec<usize>,
    bounds: [f32; 4],
}

pub fn build_page(
    page_index: u32,
    page_width: f32,
    page_height: f32,
    mut glyphs: Vec<RawGlyph>,
    fonts: Vec<FontInfo>,
) -> ExtractedPage {
    glyphs.retain(|glyph| {
        !glyph.text.is_blank()
            && glyph.bounds.iter().all(|value| value.is_finite())
            && glyph.bounds[2] > glyph.bounds[0]
            && glyph.bounds[3] > glyph.bounds[1]
    });
    let mut status = ExtractionStatus::Complete;
    if glyphs.is_empty() {
        status = ExtractionStatus::NoText;
    } else if limit_glyphs(&mut glyphs, MAX_GLYPHS) {
        status = ExtractionStatus::Truncated;
    }
    let blocks = if glyphs.is_empty() {
        Vec::new()
    } else {
        blocks_in_reading_order(&glyphs)
    };
    ExtractedPage {
        page_index,
        page_width,
        page_height,
        blocks,
        fonts,
        status,
    }
}

/// Keeps the first `maximum` glyphs; true when some were dropped.
fn limit_glyphs(glyphs: &mut Vec<RawGlyph>, maximum: usize) -> bool {
    let dropped = glyphs.len() > maximum;
    glyphs.truncate(maximum);
    dropped
}

fn blocks_in_reading_order(glyphs: &[RawGlyph]) -> Vec<TextBlock> {
    let unit = median_height(glyphs);
    let lines = cluster_lines(glyphs);
    let segments = split_segments(glyphs, &lines);
    let mut leaves = Vec::new();
    cut(
        (0..segments.len()).collect(),
        &segments,
        unit,
        &mut leaves,
        0,
    );

    let mut blocks = Vec::new();
    let mut next_line_id = 0_u32;
    for leaf in leaves {
        for lines in block_lines(glyphs, &segments, &leaf) {
            let mut text_lines = Vec::with_capacity(lines.len());
            for glyph_order in lines {
                text_lines.push(build_line(glyphs, &glyph_order, next_line_id));
                next_line_id += 1;
            }
            let bounds = union(text_lines.iter().map(|line| line.bounds));
            let order = blocks.len() as u32;
            blocks.push(TextBlock {
                block_id: order,
                bounds,
                lines: text_lines,
                reading_order: order,
            });
        }
    }
    blocks
}

fn median_height(glyphs: &[RawGlyph]) -> f32 {
    let mut heights: Vec<f32> = glyphs
        .iter()
        .map(|glyph| glyph.bounds[3] - glyph.bounds[1])
        .collect();
    let middle = heights.len() / 2;
    let (_, median, _) = heights.select_nth_unstable_by(middle, f32::total_cmp);
    median.max(1.0)
}

fn centre_y(glyph: &RawGlyph) -> f32 {
    (glyph.bounds[1] + glyph.bounds[3]) * 0.5
}

/// Groups glyph indices into lines: sweeping from the top, a glyph joins the
/// current line when it overlaps it vertically by half of the shorter of the
/// two. The line's band is the average of its glyphs, the taller ones counting
/// for more, and not all that they cover: a big operator or a tall bracket
/// reaches into the next line and would pull that line in with it.
fn cluster_lines(glyphs: &[RawGlyph]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..glyphs.len()).collect();
    order.sort_by(|a, b| centre_y(&glyphs[*a]).total_cmp(&centre_y(&glyphs[*b])));
    let mut lines: Vec<Vec<usize>> = Vec::new();
    // Sums over the current line, weighted by height: tops, bottoms, weights.
    let (mut tops, mut bottoms, mut weights) = (0.0_f64, 0.0_f64, 0.0_f64);
    for index in order {
        let [_, y0, _, y1] = glyphs[index].bounds;
        let joins = !lines.is_empty() && {
            let top = (tops / weights) as f32;
            let bottom = (bottoms / weights) as f32;
            let overlap = y1.min(bottom) - y0.max(top);
            overlap >= 0.5 * (y1 - y0).min(bottom - top)
        };
        if !joins {
            lines.push(Vec::new());
            (tops, bottoms, weights) = (0.0, 0.0, 0.0);
        }
        let weight = f64::from(y1 - y0).powi(2);
        tops += weight * f64::from(y0);
        bottoms += weight * f64::from(y1);
        weights += weight;
        if let Some(line) = lines.last_mut() {
            line.push(index);
        }
    }
    lines
}

/// Cuts every line where the gap between two glyphs is `SEGMENT_GAP` times
/// the taller of them or more (the gutter between two columns), so a title in
/// a large size is not cut at its wider spaces.
fn split_segments(glyphs: &[RawGlyph], lines: &[Vec<usize>]) -> Vec<Segment> {
    let height = |index: usize| glyphs[index].bounds[3] - glyphs[index].bounds[1];
    let mut segments = Vec::new();
    for (line_index, line) in lines.iter().enumerate() {
        let mut sorted = line.clone();
        sorted.sort_by(|a, b| glyphs[*a].bounds[0].total_cmp(&glyphs[*b].bounds[0]));
        let mut current: Vec<usize> = Vec::new();
        let mut reach = f32::MIN;
        let mut tallest = 0.0_f32;
        for index in sorted {
            let gap = glyphs[index].bounds[0] - reach;
            if !current.is_empty() && gap >= SEGMENT_GAP * tallest.max(height(index)) {
                segments.push(segment(glyphs, line_index, std::mem::take(&mut current)));
                reach = f32::MIN;
                tallest = 0.0;
            }
            reach = reach.max(glyphs[index].bounds[2]);
            tallest = tallest.max(height(index));
            current.push(index);
        }
        if !current.is_empty() {
            segments.push(segment(glyphs, line_index, current));
        }
    }
    segments
}

fn segment(glyphs: &[RawGlyph], line: usize, members: Vec<usize>) -> Segment {
    let bounds = union(members.iter().map(|index| glyphs[*index].bounds));
    Segment {
        line,
        glyphs: members,
        bounds,
    }
}

fn union(boxes: impl Iterator<Item = [f32; 4]>) -> [f32; 4] {
    boxes.fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[x0, y0, x1, y1], [a0, b0, a1, b1]| [x0.min(a0), y0.min(b0), x1.max(a1), y1.max(b1)],
    )
}

/// Recursive XY-cut over segment indices. Pieces that can not be cut further
/// are appended to `leaves` in reading order.
fn cut(
    members: Vec<usize>,
    segments: &[Segment],
    unit: f32,
    leaves: &mut Vec<Vec<usize>>,
    depth: usize,
) {
    if members.len() <= 1 || depth >= MAX_CUT_DEPTH {
        leaves.push(members);
        return;
    }
    let pieces = find_gap(&members, segments, 1, unit * HORIZONTAL_CUT)
        .or_else(|| find_gap(&members, segments, 0, unit * VERTICAL_CUT));
    match pieces {
        Some((first, second)) => {
            cut(first, segments, unit, leaves, depth + 1);
            cut(second, segments, unit, leaves, depth + 1);
        }
        None => leaves.push(members),
    }
}

/// Splits `members` at the first blank band (`axis` 1, a gap between tops
/// and bottoms) or blank strip (`axis` 0) at least `minimum` wide.
fn find_gap(
    members: &[usize],
    segments: &[Segment],
    axis: usize,
    minimum: f32,
) -> Option<(Vec<usize>, Vec<usize>)> {
    let mut sorted = members.to_vec();
    sorted.sort_by(|a, b| segments[*a].bounds[axis].total_cmp(&segments[*b].bounds[axis]));
    let mut reach = f32::MIN;
    for (position, index) in sorted.iter().enumerate() {
        let [low, high] = [
            segments[*index].bounds[axis],
            segments[*index].bounds[axis + 2],
        ];
        if position > 0 && low - reach >= minimum {
            return Some((sorted[..position].to_vec(), sorted[position..].to_vec()));
        }
        reach = reach.max(high);
    }
    None
}

/// The lines of one leaf as glyph indices left to right, top line first, split
/// into blocks where the type size changes a lot (a heading above its text).
fn block_lines(glyphs: &[RawGlyph], segments: &[Segment], leaf: &[usize]) -> Vec<Vec<Vec<usize>>> {
    let mut by_line: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for index in leaf {
        by_line
            .entry(segments[*index].line)
            .or_default()
            .push(*index);
    }
    let mut lines: Vec<(f32, f32, Vec<usize>)> = by_line
        .into_values()
        .map(|mut members| {
            members.sort_by(|a, b| segments[*a].bounds[0].total_cmp(&segments[*b].bounds[0]));
            let top = members
                .iter()
                .map(|index| segments[*index].bounds[1])
                .fold(f32::MAX, f32::min);
            let order: Vec<usize> = members
                .iter()
                .flat_map(|index| segments[*index].glyphs.iter().copied())
                .collect();
            let size = order
                .iter()
                .map(|index| glyphs[*index].size)
                .fold(0.0_f32, f32::max);
            (top, size, order)
        })
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut blocks: Vec<Vec<Vec<usize>>> = Vec::new();
    let mut previous_size = 0.0_f32;
    for (_, size, order) in lines {
        let step = (size - previous_size).abs() > BLOCK_SIZE_STEP * size.max(previous_size);
        if blocks.is_empty() || (step && previous_size > 0.0) {
            blocks.push(Vec::new());
        }
        if let Some(block) = blocks.last_mut() {
            block.push(order);
        }
        previous_size = size;
    }
    blocks
}

fn same_size(a: f32, b: f32) -> bool {
    (a - b).abs() <= SAME_SIZE * a.max(b)
}

/// One line from glyph indices left to right: spans change with the font or
/// size, and a gap between glyphs becomes a space.
fn build_line(glyphs: &[RawGlyph], order: &[usize], line_id: u32) -> TextLine {
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut previous: Option<&RawGlyph> = None;
    for index in order {
        let glyph = &glyphs[*index];
        let spaced = previous.is_some_and(|before| {
            let height =
                (glyph.bounds[3] - glyph.bounds[1]).max(before.bounds[3] - before.bounds[1]);
            glyph.bounds[0] - before.bounds[2] > WORD_GAP * height
        });
        let continues = spans
            .last()
            .is_some_and(|span| span.font == glyph.font && same_size(span.font_size, glyph.size));
        // Each character of the glyph with the horizontal room it takes.
        let letters: Vec<char> = glyph.text.chars().collect();
        let width = (glyph.bounds[2] - glyph.bounds[0]) / letters.len().max(1) as f32;
        let edges = (0..letters.len()).map(|at| {
            let left = glyph.bounds[0] + width * at as f32;
            [left, left + width]
        });
        let gap = previous.map(|before| [before.bounds[2], glyph.bounds[0].max(before.bounds[2])]);
        if let (true, Some(span), Some(gap)) = (spaced, spans.last_mut(), gap) {
            span.text.push(' ');
            span.edges.push(gap);
        }
        if continues {
            if let Some(span) = spans.last_mut() {
                span.text.extend(letters.iter());
                span.edges.extend(edges);
                span.bounds = union([span.bounds, glyph.bounds].into_iter());
            }
        } else {
            spans.push(TextSpan {
                text: letters.iter().collect(),
                bounds: glyph.bounds,
                font_size: glyph.size,
                font: glyph.font,
                edges: edges.collect(),
            });
        }
        previous = Some(glyph);
    }
    let bounds = union(spans.iter().map(|span| span.bounds));
    TextLine {
        line_id,
        bounds,
        spans,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::GlyphText;

    /// A line of text: each character is `size / 2` wide and `size` high;
    /// a space leaves a gap.
    fn line(text: &str, x: f32, y: f32, size: f32, font: Option<u16>) -> Vec<RawGlyph> {
        let mut glyphs = Vec::new();
        let mut at = x;
        for character in text.chars() {
            let right = at + size * 0.5;
            if character != ' ' {
                glyphs.push(RawGlyph {
                    text: GlyphText::Char(character),
                    bounds: [at, y, right, y + size],
                    size,
                    font,
                });
            }
            at = right;
        }
        glyphs
    }

    fn page(glyphs: Vec<RawGlyph>) -> ExtractedPage {
        build_page(0, 600.0, 800.0, glyphs, Vec::new())
    }

    fn texts(page: &ExtractedPage) -> Vec<String> {
        page.blocks
            .iter()
            .map(|block| {
                block
                    .lines
                    .iter()
                    .map(TextLine::text)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect()
    }

    #[test]
    fn a_page_without_glyphs_reports_no_text() {
        let page = page(Vec::new());
        assert_eq!(page.status, ExtractionStatus::NoText);
        assert!(page.blocks.is_empty());
    }

    #[test]
    fn lines_of_a_paragraph_form_one_block_in_order() {
        let mut glyphs = line("second line here", 50.0, 112.0, 10.0, None);
        glyphs.extend(line("first line of text", 50.0, 100.0, 10.0, None));
        let page = page(glyphs);
        assert_eq!(texts(&page), ["first line of text\nsecond line here"]);
        assert_eq!(page.status, ExtractionStatus::Complete);
    }

    #[test]
    fn a_blank_band_starts_a_new_block() {
        let mut glyphs = line("paragraph one", 50.0, 100.0, 10.0, None);
        glyphs.extend(line("paragraph two", 50.0, 130.0, 10.0, None));
        assert_eq!(texts(&page(glyphs)), ["paragraph one", "paragraph two"]);
    }

    #[test]
    fn a_title_reads_before_the_left_column_and_the_left_before_the_right() {
        let mut glyphs = line("Wide title across", 150.0, 40.0, 20.0, Some(1));
        // Right column first in the stream, to show the order does not depend on it.
        for (row, text) in ["right one", "right two"].into_iter().enumerate() {
            glyphs.extend(line(text, 320.0, 100.0 + row as f32 * 12.0, 10.0, None));
        }
        for (row, text) in ["left one", "left two"].into_iter().enumerate() {
            glyphs.extend(line(text, 50.0, 100.0 + row as f32 * 12.0, 10.0, None));
        }
        assert_eq!(
            texts(&page(glyphs)),
            [
                "Wide title across",
                "left one\nleft two",
                "right one\nright two"
            ]
        );
    }

    #[test]
    fn a_superscript_stays_on_its_line() {
        let mut glyphs = line("x", 50.0, 100.0, 10.0, None);
        glyphs.extend(line("2", 55.0, 97.0, 7.0, None));
        glyphs.extend(line("+ y", 62.0, 100.0, 10.0, None));
        let page = page(glyphs);
        assert_eq!(page.blocks.len(), 1);
        assert_eq!(page.blocks[0].lines.len(), 1);
        assert_eq!(page.blocks[0].lines[0].text(), "x2 + y");
    }

    #[test]
    fn spans_follow_font_and_size_and_words_get_spaces() {
        let mut glyphs = line("Theorem", 50.0, 100.0, 10.0, Some(2));
        glyphs.extend(line(" 2.1", 85.0, 100.0, 10.0, Some(2)));
        glyphs.extend(line(" text", 105.0, 100.0, 10.0, Some(3)));
        let page = page(glyphs);
        let line = &page.blocks[0].lines[0];
        assert_eq!(line.spans.len(), 2);
        assert_eq!(line.spans[0].font, Some(2));
        assert_eq!(line.text(), "Theorem 2.1 text");
    }

    #[test]
    fn a_heading_in_a_larger_size_is_its_own_block() {
        let mut glyphs = line("Heading", 50.0, 100.0, 16.0, None);
        glyphs.extend(line("body text starts", 50.0, 118.0, 10.0, None));
        assert_eq!(texts(&page(glyphs)), ["Heading", "body text starts"]);
    }

    #[test]
    fn a_far_equation_number_is_a_block_of_its_own() {
        let mut glyphs = line("a = b + c", 120.0, 100.0, 10.0, None);
        glyphs.extend(line("(5)", 500.0, 100.0, 10.0, None));
        assert_eq!(texts(&page(glyphs)), ["a = b + c", "(5)"]);
    }

    #[test]
    fn glyphs_beyond_the_limit_are_dropped_and_reported() {
        let mut glyphs = line("abcdef", 0.0, 0.0, 10.0, None);
        assert!(limit_glyphs(&mut glyphs, 4));
        assert_eq!(glyphs.len(), 4);
        assert!(!limit_glyphs(&mut glyphs, 4));
    }

    #[test]
    fn every_character_of_a_span_has_its_own_edges() {
        let page = page(line("see [12]", 100.0, 100.0, 10.0, None));
        let span = &page.blocks[0].lines[0].spans[0];
        assert_eq!(span.edges.len(), span.text.chars().count());
        // "[" is the fifth character: after "see " at 5 points a character.
        assert!((span.edges[4][0] - 120.0).abs() < 1e-3, "{:?}", span.edges);
        assert!(span
            .edges
            .windows(2)
            .all(|pair| pair[0][1] <= pair[1][1] + 1e-3));
    }

    #[test]
    fn a_tall_symbol_between_two_lines_does_not_join_them() {
        let mut glyphs = line("aaaa", 50.0, 100.0, 10.0, None);
        glyphs.extend(line("bbbb", 50.0, 112.0, 10.0, None));
        glyphs.push(RawGlyph {
            text: GlyphText::Char('∑'),
            bounds: [72.0, 105.0, 82.0, 119.0],
            size: 10.0,
            font: None,
        });
        assert_eq!(texts(&page(glyphs)), ["aaaa∑\nbbbb"]);
    }
}
