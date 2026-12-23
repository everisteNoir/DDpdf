//! Finds sections and labelled statements in an extracted page.
//!
//! A statement is recognised where a line begins with its label ("Theorem
//! 2.1.", "Định nghĩa 3", "Proof."). Text that merely mentions a result in
//! running text ("Theorem 2.1 of [3] shows ...") is not a label: after the
//! number there must be a terminator or a capital letter, not a lower-case
//! word. A heading is a short numbered line in a larger type size.

use super::labels::{fold_with_origin, keyword_at_start, HEADING_WORDS};
use super::references::display_words;
use super::{Confidence, Kind, MathItem, Method};
use crate::math::{ExtractedPage, TextBlock, TextLine};

/// A heading is at least this many times the size of the body text.
const HEADING_SIZE: f32 = 1.15;
/// This many headings on one page make it a page of contents.
const CONTENTS_HEADINGS: usize = 5;
const MAX_HEADING_CHARS: usize = 100;
const EVIDENCE_CHARS: usize = 120;
/// How far a parenthesised title or "Proof of ..." may reach.
const TITLE_REACH: usize = 80;
/// Headings this close to the top or bottom edge of a page (as a share of
/// its height) are running heads and feet.
const RUNNING_EDGE: f32 = 0.06;

struct Statement {
    kind: Kind,
    label: String,
    number: Option<String>,
    title: Option<String>,
    confidence: Confidence,
    /// Recognised by a full stop or nothing after the number; prose says
    /// "... by Theorem 2.1. The next ..." the same way.
    weak_stop: bool,
}

/// Fewer characters than this make a page a picture with a page number, not
/// text to read: a scan with no text layer of its own.
const MIN_TEXT_CHARS: usize = 40;

/// Whether the page has text worth reading (not a scan, not a blank page).
pub fn has_text(page: &ExtractedPage) -> bool {
    page.blocks
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| span.text.chars().count())
        .sum::<usize>()
        >= MIN_TEXT_CHARS
}

/// Every section and statement of a page, top to bottom in reading order.
pub fn detect_page(page: &ExtractedPage) -> Vec<MathItem> {
    let body = body_size(page);
    let mut items = Vec::new();
    // Headings whose text ends in a page number, as in a table of contents.
    let mut listed = 0_usize;
    // Blocks taken as the text of a label set apart ("Theorem" … "2.1 Every …").
    let mut taken = Vec::new();
    // Blocks that open an item, and where the text of each statement goes on.
    let mut item_blocks = Vec::new();
    let mut growing: Vec<Growth> = Vec::new();
    for (block_index, block) in page.blocks.iter().enumerate() {
        let texts: Vec<String> = block.lines.iter().map(TextLine::text).collect();
        // Where statements begin: the first line, or a later line only when
        // the label is unmistakable (a lower-confidence one is likely a
        // reference that happens to start a line).
        let mut starts: Vec<(usize, Statement)> = texts
            .iter()
            .enumerate()
            .filter_map(|(index, text)| Some((index, parse_statement(text)?)))
            .filter(|(index, statement)| *index == 0 || statement.confidence == Confidence::High)
            // A line that begins "Proposition 1.2." right under a line that
            // stops in the middle of a sentence ("... follows from Theorem 2.17
            // and"), with the same left edge and the next line's place, is the sentence going
            // on: a mention, not a statement. A statement is indented or set
            // apart.
            .filter(|(index, _)| {
                *index == 0 || {
                    let (line, before) = (&block.lines[*index], &block.lines[*index - 1]);
                    let flush = (line.bounds[0] - before.bounds[0]).abs() < 0.5 * body.max(1.0);
                    // Running text goes on a line about 1.2 body sizes down; a
                    // statement set apart is further.
                    let close = line.bounds[1] - before.bounds[1] < 1.35 * body.max(1.0);
                    !(stops_mid_sentence(&texts[*index - 1]) && flush && close)
                }
            })
            .collect();
        // A paragraph that continues from the previous column can start with
        // "Theorem 4." as a sentence; a real statement starts a paragraph,
        // which is indented, unlike a continuation.
        if let (Some((0, first)), [line, next, ..]) = (starts.first_mut(), block.lines.as_slice()) {
            let flush = (line.bounds[0] - next.bounds[0]).abs() < 0.5 * body.max(1.0);
            // The block before it, in reading order, ends in the middle of a
            // sentence (or there is none on this page): this one continues it.
            let continues = block_index == 0
                || page.blocks[block_index - 1]
                    .lines
                    .last()
                    .is_some_and(|last| !ends_sentence(&last.text()));
            if first.weak_stop && flush && continues {
                first.confidence = first.confidence.min(Confidence::Medium);
            }
        }
        // A label set apart from its text on the same line ("Theorem", then a
        // wide space, then "The ring ...") reads as a block of its own.
        let beside = match (starts.first_mut(), block.lines.as_slice()) {
            (Some((0, first)), [line]) => page
                .blocks
                .get(block_index + 1)
                .and_then(|next| next.lines.first())
                .filter(|next| is_beside(line, next, body))
                .and_then(|next| join_label(first, next)),
            _ => None,
        };
        if beside.is_some() {
            taken.push(block_index + 1);
        }
        for (position, (index, statement)) in starts.iter().enumerate() {
            let end = starts
                .get(position + 1)
                .map_or(block.lines.len(), |next| next.0);
            let mut bounds = union(block.lines[*index..end].iter().map(|line| line.bounds));
            let mut text = texts[*index].clone();
            if let (0, Some((side_text, side_bounds))) = (*index, &beside) {
                text = format!("{} {side_text}", texts[0].trim_end());
                bounds = union([bounds, *side_bounds].into_iter());
            }
            items.push(MathItem {
                kind: statement.kind,
                label: statement.label.clone(),
                number: statement.number.clone(),
                title: statement.title.clone(),
                page: page.page_index,
                bounds: normalised(bounds, page),
                confidence: statement.confidence,
                method: Method::ExplicitLabel,
                evidence: evidence(&text),
                depth: 0,
                open_end: false,
            });
            if position + 1 == starts.len() && statement.kind != Kind::Proof {
                growing.push(Growth {
                    item: items.len() - 1,
                    block: block_index,
                    line: *index,
                    next: block_index + 1 + usize::from(beside.is_some()),
                });
            }
        }
        if !starts.is_empty() {
            item_blocks.push(block_index);
        }
        if starts.is_empty() && !taken.contains(&block_index) {
            if let Some(item) = heading(page, block, page.blocks.get(block_index + 1), &texts, body)
            {
                if texts.iter().any(|text| ends_in_page_number(text)) {
                    listed += 1;
                }
                item_blocks.push(block_index);
                items.push(item);
            }
        }
    }
    for growth in &growing {
        grow_statement(page, body, &item_blocks, growth, &mut items);
    }
    // Many headings on one page, or several of them ending in a page number,
    // are the entries of a contents list: they point at the sections and are
    // not sections themselves.
    let headings = items
        .iter()
        .filter(|item| item.kind == Kind::Section)
        .count();
    if headings >= CONTENTS_HEADINGS || (headings >= 3 && listed >= 2) {
        items.retain(|item| item.kind != Kind::Section);
    }
    items
}

/// Where the text of a statement may go on past the block that holds its
/// label: the item, the block and line of the label, and the next block.
struct Growth {
    item: usize,
    block: usize,
    line: usize,
    next: usize,
}

/// A block stands this far below the text before it (in body sizes) and is
/// still part of the same statement.
const GROW_GAP: f32 = 2.5;
/// A statement is never taller than this share of the page.
const GROW_MAX_HEIGHT: f32 = 0.4;

/// How far the text that starts in a block goes.
struct Extent {
    bounds: [f32; 4],
    /// Its last sentence is finished.
    ended: bool,
    /// Nothing but the foot of the page follows: it may go on overleaf.
    reached_end: bool,
}

/// How far the text from line `line` of block `block` goes: a display that
/// the text goes on from, the words after it ("where ...", "and ..."), the
/// items of a list. Blocks split at a display, so the box of the first block
/// alone stops short of the end of a theorem. `next` is the block to look at
/// first and `item_blocks` the ones that start something else.
fn extent(
    page: &ExtractedPage,
    body: f32,
    item_blocks: &[usize],
    (block, line, next): (usize, usize, usize),
) -> Option<Extent> {
    let block = page.blocks.get(block)?;
    let height = page.page_height.max(1.0);
    let side = column_of(block, page);
    // A statement set in roman has no italic text to follow: only displays and
    // what continues a sentence belong to it.
    let roman = italic_share(page, &block.lines[line..]).is_some_and(|share| share < 0.3);
    let mut last_display = block.lines.last().is_some_and(is_display_line);
    let mut ended = !last_display
        && block
            .lines
            .last()
            .is_some_and(|line| ends_period(&line.text()));
    let mut bounds = union(block.lines[line..].iter().map(|line| line.bounds));
    let top = bounds[1];
    // The blocks that stand side by side at the foot of the text so far: a
    // formula and the condition to its right are read as blocks of their own.
    let mut row = block.bounds;
    let mut reached_end = true;
    for (index, next) in page.blocks.iter().enumerate().skip(next) {
        let gap = next.bounds[1] - bounds[3];
        // A formula set on the line of the label, to the right of it, with the
        // end of the sentence on the line below.
        let beside = next.bounds[0] >= bounds[2] - 0.5 * body
            && next.bounds[1] < bounds[3]
            && next.bounds[3] > top
            && !(side == Side::Left && side_of(next, page) == Side::Right);
        // The foot of the page: below the text, or a page number.
        let foot = next.bounds[1] > (1.0 - RUNNING_EDGE) * height
            || (next.lines.len() == 1
                && next.bounds[1] > FURNITURE_FROM * height
                && is_page_number(&next.lines[0].text()));
        // A part of the display just taken: it starts no higher than its row,
        // though not below what was taken before it.
        let in_row = next.bounds[1] >= row[1] - body && is_display(next);
        if item_blocks.contains(&index)
            || next.lines.is_empty()
            || (side != Side::Both && side_of(next, page) != side && !beside)
            || gap > GROW_GAP * body
            || (gap < -body && !beside && !in_row)
            || foot
            || next.bounds[3] - top > GROW_MAX_HEIGHT * height
        {
            reached_end = foot && !item_blocks.contains(&index);
            break;
        }
        if beside {
            bounds = union([bounds, next.bounds].into_iter());
            continue;
        }
        let display = is_display(next);
        // Display lines at the head of a block of prose: a stray bar or an
        // index beside a formula can glue the next paragraph to it.
        let lead = if display {
            0
        } else {
            next.lines
                .iter()
                .take_while(|line| display_words(&line.text()) < LEAD_WORDS)
                .count()
                .min(next.lines.len() - 1)
        };
        let text = next.lines[lead].text();
        let first = text.trim_start().chars().next().unwrap_or(' ');
        let words_belong = |last_display: bool| {
            let italic = italic_share(page, &next.lines[lead..]).is_some_and(|share| share >= 0.6);
            (italic && !roman) || (last_display && first.is_lowercase()) || starts_list_item(&text)
        };
        let belongs = if display {
            !ended
        } else if lead > 0 {
            starts_list_item(&text) || (!ended && words_belong(true))
        } else {
            words_belong(last_display)
        };
        if !belongs {
            if lead > 0 && !ended {
                // Only the display at its head is part of the statement.
                bounds = union(
                    [
                        bounds,
                        union(next.lines[..lead].iter().map(|line| line.bounds)),
                    ]
                    .into_iter(),
                );
                last_display = true;
            }
            reached_end = false;
            break;
        }
        bounds = union([bounds, next.bounds].into_iter());
        row = if next.bounds[1] < row[3] && next.bounds[3] > row[1] {
            union([row, next.bounds].into_iter())
        } else {
            next.bounds
        };
        // A block of a display and the words after it ends with those words.
        let last = next.lines.last();
        last_display = display && last.is_none_or(is_display_line);
        if !display || !last_display {
            ended = last.is_some_and(|line| ends_period(&line.text()));
        }
    }
    Some(Extent {
        bounds,
        // A statement that closes on a display is taken as finished: the
        // sentence stops there far more often than it goes on overleaf.
        ended: ended || last_display,
        reached_end,
    })
}

/// A bare number or numeral, not an equation number in brackets.
fn is_page_number(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() <= FURNITURE_CHARS && text.chars().all(char::is_alphanumeric)
}

/// A line of fewer words than this is a formula (variables such as "Vn" count
/// as words): on its own in a block, or at the head of one.
const LEAD_WORDS: usize = 4;

/// A short line this far down the page is a page number or a foot line.
const FURNITURE_FROM: f32 = 0.85;
const FURNITURE_CHARS: usize = 8;
/// A line of this many words or fewer near the head of the page is a running
/// head, a page number or a section number, not a paragraph.
const FURNITURE_WORDS: usize = 3;
/// Running heads and page numbers skipped at most, and how far down they stand.
const FURNITURE_LINES: usize = 4;
const FURNITURE_UNTIL: f32 = 0.2;

/// A statement that reaches the foot of the page this far down (a share of
/// the page) with its sentence unfinished goes on overleaf.
const OPEN_END_FROM: f32 = 0.7;

/// Makes a statement take in what follows its label block (see `extent`). The
/// top stays where it is.
fn grow_statement(
    page: &ExtractedPage,
    body: f32,
    item_blocks: &[usize],
    growth: &Growth,
    items: &mut [MathItem],
) {
    let Some(block) = page.blocks.get(growth.block) else {
        return;
    };
    let side = column_of(block, page);
    let Some(grown) = extent(
        page,
        body,
        item_blocks,
        (growth.block, growth.line, growth.next),
    ) else {
        return;
    };
    let item = &mut items[growth.item];
    let bounds = normalised(grown.bounds, page);
    item.bounds = [
        item.bounds[0].min(bounds[0]),
        item.bounds[1],
        item.bounds[2].max(bounds[2]),
        item.bounds[3].max(bounds[3]),
    ];
    // The left column of a page goes on in the right one, not overleaf.
    item.open_end =
        grown.reached_end && !grown.ended && side != Side::Left && item.bounds[3] >= OPEN_END_FROM;
}

/// The text at the head of the page, up to the end of its first paragraph, when
/// the page does not begin with a label or a heading: what a statement of the
/// page before goes on with.
pub(super) fn page_head(page: &ExtractedPage, items: &[MathItem]) -> Option<[f32; 4]> {
    let height = page.page_height.max(1.0);
    let body = body_size(page);
    let starts_something = |block: &TextBlock| {
        items.iter().any(|item| {
            let top = item.bounds[1] * height;
            top >= block.bounds[1] - 0.5 * body && top <= block.bounds[3]
        })
    };
    // Past the running head and the page number, which stand in blocks of a
    // line of a few words, to the first paragraph.
    let furniture = |block: &TextBlock| {
        block.lines.len() == 1
            && block.bounds[1] < FURNITURE_UNTIL * height
            && block.lines[0].text().split_whitespace().count() <= FURNITURE_WORDS
    };
    let (index, block) = page
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| !block.lines.is_empty() && block.bounds[1] >= RUNNING_EDGE * height)
        .find(|(_, block)| !furniture(block))?;
    if page
        .blocks
        .iter()
        .take(index)
        .filter(|block| furniture(block))
        .count()
        > FURNITURE_LINES
        || starts_something(block)
    {
        return None;
    }
    // What carries a sentence over a page begins in the middle of it: with a
    // small letter or a symbol, never with a capital or a number.
    let first = block.lines[0].text().trim_start().chars().next()?;
    if !(first.is_lowercase() || crate::math::formula::is_math_symbol(first)) {
        return None;
    }
    let item_blocks: Vec<usize> = page
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| starts_something(block))
        .map(|(at, _)| at)
        .collect();
    let found = extent(page, body, &item_blocks, (index, 0, index + 1))?;
    Some(normalised(found.bounds, page))
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Left,
    Right,
    Both,
}

/// The column of a block of a statement. A page with no paragraph on its right
/// half has no columns: a short line that ends before the middle is not "left".
fn column_of(block: &TextBlock, page: &ExtractedPage) -> Side {
    if page.blocks.iter().any(|other| {
        side_of(other, page) == Side::Right && other.lines.len() > 1 && !is_display(other)
    }) {
        side_of(block, page)
    } else {
        Side::Both
    }
}

/// The column of a block: one half of the page, or both of them.
fn side_of(block: &TextBlock, page: &ExtractedPage) -> Side {
    let middle = 0.5 * page.page_width;
    let slack = 0.02 * page.page_width;
    if block.bounds[2] <= middle + slack {
        Side::Left
    } else if block.bounds[0] >= middle - slack {
        Side::Right
    } else {
        Side::Both
    }
}

/// Whether a sentence ends: a full stop, not a colon or a bracket.
fn ends_period(text: &str) -> bool {
    // "... is equal to R.)" and "... as claimed.”" end a sentence too.
    text.trim_end()
        .trim_end_matches([')', ']', '”', '"', '’', '\''])
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '?' | '!' | '□' | '∎'))
}

/// A line of symbols with hardly a word.
fn is_display_line(line: &TextLine) -> bool {
    display_words(&line.text()) < 2
}

/// A block of lines of symbols with hardly a word: a display, or the few
/// words that stand beside one ("where", "and").
fn is_display(block: &TextBlock) -> bool {
    let words: usize = block
        .lines
        .iter()
        .map(|line| display_words(&line.text()))
        .sum();
    words < (LEAD_WORDS - 1) * block.lines.len()
}

/// "(a) ...", "(ii) ...", "1) ...": the start of an item of a list.
fn starts_list_item(text: &str) -> bool {
    let text = text.trim_start();
    let Some(close) = text.find(')') else {
        return false;
    };
    let inner = text[..close].trim_start_matches('(');
    close <= 5
        && !inner.is_empty()
        && (inner.chars().all(|c| c.is_ascii_digit())
            || inner.chars().all(|c| matches!(c, 'i' | 'v' | 'x'))
            || (inner.chars().count() == 1 && inner.chars().all(char::is_alphabetic)))
}

/// The share of the letters of words (not of symbols) set in an italic face;
/// `None` when there are hardly any.
fn italic_share(page: &ExtractedPage, lines: &[TextLine]) -> Option<f32> {
    let (mut all, mut italic) = (0_usize, 0_usize);
    for span in lines.iter().flat_map(|line| &line.spans) {
        let slanted = span
            .font
            .and_then(|font| page.fonts.get(usize::from(font)))
            .is_some_and(|font| font.italic);
        for word in span.text.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            let letters = word.chars().count();
            if letters >= 3 && word.chars().all(char::is_alphabetic) {
                all += letters;
                if slanted {
                    italic += letters;
                }
            }
        }
    }
    (all >= 3).then(|| italic as f32 / all as f32)
}

/// "1.2 Round-off errors 17": a title followed by its page number.
fn ends_in_page_number(text: &str) -> bool {
    let mut words = text.split_whitespace().rev();
    let last = words.next().unwrap_or("");
    last.len() <= 4
        && last.chars().all(|c| c.is_ascii_digit())
        && words
            .next()
            .is_some_and(|before| before.chars().any(char::is_alphabetic))
}

/// Whether `next` stands right under `line`, both in a large size: a chapter
/// number set above its title.
fn is_stacked(line: &TextLine, next: &TextLine, body: f32) -> bool {
    let size = |line: &TextLine| {
        line.spans
            .iter()
            .map(|span| span.font_size)
            .fold(0.0, f32::max)
    };
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    let gap = next.bounds[1] - line.bounds[3];
    size(line) >= HEADING_SIZE * body
        && (size(line) - size(next)).abs() < 0.15 * size(line)
        && gap > -0.5 * height
        && gap < 4.0 * height
}

/// Whether `next` continues `line` on the same baseline, to its right, not
/// further than a few em away.
fn is_beside(line: &TextLine, next: &TextLine, body: f32) -> bool {
    let height = (line.bounds[3] - line.bounds[1]).max(1.0);
    let reach = 4.0 * body.max(height);
    (line.bounds[1] - next.bounds[1]).abs() < 0.5 * height
        && next.bounds[0] >= line.bounds[2]
        && next.bounds[0] - line.bounds[2] < reach
}

/// A bare label ("Theorem") followed on its line by text: the label with its
/// number when the text starts with one, and the text to show. Such a label
/// is a statement: it stands alone at the start of a paragraph.
fn join_label(label: &mut Statement, next: &TextLine) -> Option<(String, [f32; 4])> {
    let alone = label.number.is_none() && label.title.is_none();
    let text = next.text();
    let chars: Vec<char> = text.trim_start().chars().collect();
    let first = *chars.first()?;
    if !alone
        || label.confidence != Confidence::Medium
        || !(first.is_uppercase() || first.is_ascii_digit())
    {
        return None;
    }
    if let Some((number, _)) = parse_number(&chars) {
        label.label = format!("{} {number}", label.label);
        label.number = Some(number);
    }
    label.confidence = Confidence::High;
    Some((text, next.bounds))
}

fn evidence(text: &str) -> String {
    text.trim().chars().take(EVIDENCE_CHARS).collect()
}

fn union(boxes: impl Iterator<Item = [f32; 4]>) -> [f32; 4] {
    boxes.fold(
        [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
        |[x0, y0, x1, y1], [a0, b0, a1, b1]| [x0.min(a0), y0.min(b0), x1.max(a1), y1.max(b1)],
    )
}

fn normalised(bounds: [f32; 4], page: &ExtractedPage) -> [f32; 4] {
    let [x0, y0, x1, y1] = bounds;
    let (width, height) = (page.page_width.max(1.0), page.page_height.max(1.0));
    [
        (x0 / width).clamp(0.0, 1.0),
        (y0 / height).clamp(0.0, 1.0),
        (x1 / width).clamp(0.0, 1.0),
        (y1 / height).clamp(0.0, 1.0),
    ]
}

/// The type size most characters of the page are set in; 0 for no text.
fn body_size(page: &ExtractedPage) -> f32 {
    let mut sizes: Vec<(f32, usize)> = page
        .blocks
        .iter()
        .flat_map(|block| &block.lines)
        .flat_map(|line| &line.spans)
        .map(|span| (span.font_size, span.text.chars().count()))
        .collect();
    let total: usize = sizes.iter().map(|(_, count)| count).sum();
    sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut seen = 0;
    for (size, count) in sizes {
        seen += count;
        if seen * 2 >= total {
            return size;
        }
    }
    0.0
}

// ---------------------------------------------------------------------------
// Statements
// ---------------------------------------------------------------------------

fn parse_statement(text: &str) -> Option<Statement> {
    let chars: Vec<char> = text.chars().collect();
    let (folded, origin) = fold_with_origin(text);
    let (kind, keyword_length) = keyword_at_start(&folded)?;
    // Only white space may come before the label.
    let first = *origin.first()?;
    if chars[..first].iter().any(|c| !c.is_whitespace()) {
        return None;
    }
    let keyword_end = origin.get(keyword_length).copied().unwrap_or(chars.len());
    let keyword: String = chars[first..keyword_end].iter().collect();
    let keyword = keyword.trim_end().to_owned();
    // A label is capitalised; a lower-case word at the start of a line is a
    // sentence broken across lines.
    if !keyword.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }
    let rest = &chars[keyword_end..];
    if has_leader_dots(rest) {
        return None;
    }
    // "Theorem 4.1.2(a), p. 9]": the end of a citation begun on the line
    // above, not a statement.
    if ends_a_citation(rest) {
        return None;
    }
    let after_space = skip_spaces(rest);
    let gap = after_space.len() != rest.len();

    // "Proposition (1.6)." puts the number in brackets.
    let bracketed = after_space.first() == Some(&'(');
    let number_part = if bracketed {
        &after_space[1..]
    } else {
        after_space
    };
    let numbered = parse_number(number_part)
        .filter(|(_, consumed)| !bracketed || number_part.get(*consumed) == Some(&')'));
    if let Some((number, consumed)) = numbered {
        let consumed = if bracketed { consumed + 2 } else { consumed };
        let tail = &after_space[consumed..];
        let (confidence, title) = after_number(tail)?;
        // Only "Theorem 4." can be the end of a sentence from the previous column.
        let weak_stop = title.is_none() && tail.first() == Some(&'.');
        return Some(Statement {
            kind,
            label: format!("{keyword} {number}"),
            number: Some(number),
            title,
            confidence,
            weak_stop,
        });
    }
    // No number: "Proof.", "Remark:", "Proof of Theorem 2.1."
    let terminated = after_space.first().is_some_and(|c| is_terminator(*c));
    // "Định lý Leibniz: ..." names the statement instead of numbering it.
    let named =
        if gap && kind != Kind::Proof && after_space.first().is_some_and(|c| c.is_uppercase()) {
            named_statement(after_space)
        } else {
            None
        };
    let confidence = match after_space.first() {
        _ if named.is_some() => Some(Confidence::Medium),
        None => Some(Confidence::Medium),
        Some(_) if terminated => Some(Confidence::High),
        Some('(') => Some(Confidence::Medium),
        Some(_) if kind == Kind::Proof && gap => proof_of(after_space),
        _ => None,
    }?;
    // Vietnamese "Chứng minh" with no punctuation at all stays a candidate.
    Some(Statement {
        kind,
        label: keyword,
        number: None,
        title: named,
        confidence,
        weak_stop: false,
    })
}

/// Whether `text` ends the way a finished sentence or formula line does.
fn ends_sentence(text: &str) -> bool {
    text.trim_end()
        .chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | ':' | '?' | '!' | ')' | ']' | '}' | '□' | '∎'))
}

/// Whether `text` stops on a lower-case word, as a line does that the next
/// line goes on from ("... follows from Theorem 2.17 and").
fn stops_mid_sentence(text: &str) -> bool {
    let word: Vec<char> = text
        .trim_end()
        .chars()
        .rev()
        .take_while(|c| c.is_alphabetic())
        .collect();
    word.len() >= 2 && word.iter().all(|c| c.is_lowercase())
}

fn is_terminator(c: char) -> bool {
    matches!(c, '.' | ':' | '—' | '–')
}

fn skip_spaces(chars: &[char]) -> &[char] {
    let start = chars.iter().position(|c| !c.is_whitespace());
    start.map_or(&[], |start| &chars[start..])
}

/// A "]" after a word or number that closes nothing opened in `chars`. The
/// "]" of an interval "(0, 1]" closes its bracket, and the one of "]0, 1["
/// stands before what it holds.
fn ends_a_citation(chars: &[char]) -> bool {
    let mut open = 0_usize;
    for (at, c) in chars.iter().enumerate() {
        match c {
            '(' | '[' => open += 1,
            ')' => open = open.saturating_sub(1),
            ']' if open > 0 => open -= 1,
            ']' if at > 0 && chars[at - 1].is_alphanumeric() => return true,
            _ => {}
        }
    }
    false
}

/// A table of contents or index line: "Theorem 2.1 . . . . 15": four dots or
/// more, or dots that run on to a page number. The three dots of "e1, . . . ,
/// en" are neither.
fn has_leader_dots(chars: &[char]) -> bool {
    let mut dots = 0_usize;
    for (at, c) in chars.iter().enumerate() {
        dots += match c {
            '.' => 1,
            '…' => 3,
            c if c.is_whitespace() => 0,
            _ => {
                let rest = &chars[at..];
                if dots >= 2
                    && rest.len() <= FURNITURE_CHARS
                    && rest.iter().all(|c| c.is_alphanumeric())
                {
                    return true;
                }
                dots = 0;
                0
            }
        };
        if dots >= 4 {
            return true;
        }
    }
    false
}

/// "of Theorem 2.1." or "của Định lý 2." after "Proof": a candidate when a
/// full stop closes it soon.
/// The name in "Leibniz: ..." or "Menelaus (đảo): ...": a few words, the
/// first capitalised, closed by a colon before any other punctuation.
fn named_statement(chars: &[char]) -> Option<String> {
    let colon = chars.iter().take(TITLE_REACH).position(|c| *c == ':')?;
    let name: String = chars[..colon].iter().collect();
    let name = name.trim();
    let plain = name.chars().all(|c| {
        c.is_alphanumeric() || c.is_whitespace() || matches!(c, '-' | '\'' | '’' | '(' | ')')
    });
    (plain && !name.is_empty() && name.split_whitespace().count() <= 6).then(|| name.to_owned())
}

fn proof_of(chars: &[char]) -> Option<Confidence> {
    let (folded, _) = fold_with_origin(&chars.iter().collect::<String>());
    let of = folded.starts_with("of ") || folded.starts_with("cua ");
    let head: String = chars.iter().take(TITLE_REACH).collect();
    (of && head.contains('.')).then_some(Confidence::Medium)
}

/// A number such as `2.1`, `3`, `1.2a` or `A.4`, and how many characters it
/// takes. A full stop after it is not part of it.
pub(super) fn parse_number(chars: &[char]) -> Option<(String, usize)> {
    let first = *chars.first()?;
    let appendix_letter = first.is_ascii_uppercase() && chars.get(1) == Some(&'.');
    if !(first.is_ascii_digit() || appendix_letter) {
        return None;
    }
    let mut end = 0;
    while end < chars.len() {
        let c = chars[end];
        let part_of_number = c.is_ascii_alphanumeric()
            || (c == '.' && chars.get(end + 1).is_some_and(|next| next.is_ascii_digit()));
        if !part_of_number {
            break;
        }
        end += 1;
    }
    let number: String = chars[..end].iter().collect();
    number
        .chars()
        .any(|c| c.is_ascii_digit())
        .then_some((number, end))
}

/// What follows a number decides whether this is a label.
fn after_number(tail: &[char]) -> Option<(Confidence, Option<String>)> {
    let Some(&next) = tail.first() else {
        return Some((Confidence::High, None));
    };
    if is_terminator(next) {
        return Some((Confidence::High, None));
    }
    let after_space = skip_spaces(tail);
    let Some(&after) = after_space.first() else {
        return Some((Confidence::High, None));
    };
    if after == '(' {
        let inner: String = after_space[1..]
            .iter()
            .take(TITLE_REACH)
            .take_while(|c| **c != ')')
            .collect();
        if inner.chars().any(char::is_alphabetic) {
            return Some((Confidence::High, Some(inner.trim().to_owned())));
        }
        // "(5)": an equation number, so this is a mention.
        return None;
    }
    if is_terminator(after) {
        return Some((Confidence::High, None));
    }
    // "Theorem 2.1 For any ...": a run-in heading without punctuation. A
    // lower-case word is a mention ("Theorem 2.1 of [3]").
    after.is_uppercase().then_some((Confidence::High, None))
}

// ---------------------------------------------------------------------------
// Headings
// ---------------------------------------------------------------------------

fn heading(
    page: &ExtractedPage,
    block: &TextBlock,
    following: Option<&TextBlock>,
    texts: &[String],
    body: f32,
) -> Option<MathItem> {
    let line = block.lines.first()?;
    // A centred line that opens a longer block is a heading set close above
    // its paragraph ("3. Some results on subgroups of GL2(k)").
    let centred_head = block.lines.len() > 1 && is_centred_head(page, block, line);
    if block.lines.len() > 3 && !centred_head {
        return None;
    }
    // "2" and "Preliminaries" far apart on one baseline are two pieces of the
    // extraction: the number and its title, as lines or as blocks.
    let first = texts.first()?.trim();
    let title = match (block.lines.get(1), block.lines.len()) {
        (Some(next), _) => Some((next, texts[1].trim().to_owned())),
        (None, 1) => following
            .and_then(|next| next.lines.first())
            .map(|next| (next, next.text().trim().to_owned())),
        _ => None,
    };
    let joined = match title {
        Some((next, title))
            if !first.is_empty()
                && first.chars().all(|c| c.is_ascii_digit() || c == '.')
                && (is_beside(line, next, body) || is_stacked(line, next, body)) =>
        {
            format!("{first} {title}")
        }
        _ => first.to_owned(),
    };
    let text = joined.as_str();
    if text.chars().count() > MAX_HEADING_CHARS {
        return None;
    }
    // A running foot repeats on every page; it is not a section. A running
    // head that is a numbered title ("1.2 Simple iteration") names the section
    // the page belongs to: it is kept, marked, for books that show nothing else.
    let [_, top, _, bottom] = normalised(line.bounds, page);
    if bottom > 1.0 - RUNNING_EDGE {
        return None;
    }
    let in_head = top < RUNNING_EDGE;
    let size = line
        .spans
        .iter()
        .map(|span| span.font_size)
        .fold(0.0, f32::max);
    let big = body > 0.0 && size >= HEADING_SIZE * body;
    let (folded, _) = fold_with_origin(text);
    let chapter = HEADING_WORDS.iter().any(|word| {
        folded.strip_prefix(word).is_some_and(|rest| {
            rest.starts_with(' ') && rest.trim().chars().any(char::is_alphanumeric)
        })
    });
    let (number, depth, rest, numbered_arabic) = if chapter {
        let number = text.split_whitespace().nth(1).unwrap_or("").to_owned();
        (Some(number), 0, text, false)
    } else {
        let (number, depth, rest, arabic) = split_heading_number(text)?;
        (Some(number), depth, rest, arabic)
    };
    let letters = rest.chars().filter(|c| c.is_alphabetic()).count();
    // "R. George, S. Radenović, ..." is a reference, not a heading.
    if letters < 3 || text.ends_with(',') || (!numbered_arabic && !chapter && text.contains(',')) {
        return None;
    }
    let shouting = {
        let alphabetic: Vec<char> = rest.chars().filter(|c| c.is_alphabetic()).collect();
        alphabetic.len() >= 4 && alphabetic.iter().all(|c| c.is_uppercase())
    };
    // "1. Introduction" set in the size of the text (only bold): a short line
    // of its own, a chapter-level number, no closing punctuation.
    let plain = numbered_arabic
        && (block.lines.len() == 1 || centred_head)
        && size >= if in_head { 0.85 } else { 0.95 } * body
        && text.chars().count() <= 90
        // A line that runs to the right margin is a line of a paragraph.
        && (in_head || normalised(line.bounds, page)[2] < 0.8)
        && rest.chars().next().is_some_and(char::is_uppercase)
        && !text.ends_with(['.', ';', ':', '?', '!'])
        // A title may end in notation ("... GL2(k)"), not in a remark in brackets.
        && (!text.ends_with(')') || ends_in_notation(text))
        && !ends_in_page_number(text);
    if in_head && !plain {
        return None;
    }
    let confidence = match (big, numbered_arabic || chapter, shouting) {
        _ if in_head => Confidence::Medium,
        (true, true, _) => Confidence::High,
        (true, false, _) | (false, _, true) => Confidence::Medium,
        (false, true, false) if plain => Confidence::Medium,
        // "Chapter 4" alone in a block, in the size of the text.
        (false, true, false) if chapter && text.chars().count() <= 60 => Confidence::Medium,
        _ => return None,
    };
    Some(MathItem {
        kind: Kind::Section,
        label: text.to_owned(),
        number,
        title: None,
        page: page.page_index,
        bounds: normalised(
            if centred_head {
                line.bounds
            } else {
                block.bounds
            },
            page,
        ),
        confidence,
        method: if in_head {
            Method::RunningHead
        } else {
            Method::NumberedHeading
        },
        evidence: evidence(text),
        depth,
        open_end: false,
    })
}

/// "... subgroups of GL2(k)": ends in a short argument in brackets that stands
/// against the word before it, in a title without commas. "(at least second
/// order)" and "SL(2, 3)" are not that.
fn ends_in_notation(text: &str) -> bool {
    let Some(open) = text.rfind('(') else {
        return false;
    };
    let inner = &text[open + 1..text.len() - 1];
    !text.contains(',')
        && text[..open]
            .chars()
            .last()
            .is_some_and(char::is_alphanumeric)
        && (1..=4).contains(&inner.chars().count())
        && inner.chars().all(char::is_alphanumeric)
}

/// Whether the first line of a block is set in the middle of it, much
/// narrower than the lines under it: a heading, not the start of a paragraph.
fn is_centred_head(page: &ExtractedPage, block: &TextBlock, line: &TextLine) -> bool {
    let [left, _, right, _] = normalised(line.bounds, page);
    let [block_left, _, block_right, _] = normalised(block.bounds, page);
    let width = (block_right - block_left).max(0.05);
    let (before, after) = (left - block_left, block_right - right);
    (right - left) <= 0.7 * width
        && before >= 0.05 * width
        && (before - after).abs() <= 0.06 * width
}

/// "2.3 Groups", "4. Results", "II. METHOD", "B. Proofs": the number, its
/// depth, the text after it, and whether it is an arabic number.
fn split_heading_number(text: &str) -> Option<(String, u8, &str, bool)> {
    let end = text
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map_or(text.len(), |(index, _)| index);
    let token = &text[..end];
    let rest = text[end..].trim_start();
    if !rest.chars().next()?.is_alphabetic() {
        return None;
    }
    let bare = token.trim_end_matches('.');
    let arabic = !bare.is_empty()
        && bare
            .split('.')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    if arabic {
        return Some((bare.to_owned(), bare.split('.').count() as u8, rest, true));
    }
    let roman = !bare.is_empty() && bare.len() <= 4 && bare.chars().all(|c| "IVXL".contains(c));
    let letter = bare.len() == 1 && bare.chars().all(|c| c.is_ascii_uppercase());
    if token.ends_with('.') && (roman || letter) {
        return Some((bare.to_owned(), if roman { 1 } else { 2 }, rest, false));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{build_page, GlyphText, RawGlyph};

    fn line(text: &str, x: f32, y: f32, size: f32) -> Vec<RawGlyph> {
        let mut glyphs = Vec::new();
        let mut at = x;
        for character in text.chars() {
            let right = at + size * 0.5;
            if character != ' ' {
                glyphs.push(RawGlyph {
                    text: GlyphText::Char(character),
                    bounds: [at, y, right, y + size],
                    size,
                    font: None,
                });
            }
            at = right;
        }
        glyphs
    }

    fn items(lines: &[(&str, f32)]) -> Vec<MathItem> {
        let mut glyphs = Vec::new();
        let mut y = 40.0;
        for (text, size) in lines {
            glyphs.extend(line(text, 50.0, y, *size));
            // A blank band between lines so each is its own block.
            y += size * 3.0;
        }
        detect_page(&build_page(4, 600.0, 800.0, glyphs, Vec::new()))
    }

    fn one(text: &str) -> Option<MathItem> {
        let mut found = items(&[("body text of the page here", 10.0), (text, 10.0)]);
        found.pop()
    }

    #[test]
    fn labels_with_numbers_are_high_confidence() {
        let item = one("Theorem 2.1. Every group of prime order is cyclic.").expect("item");
        assert_eq!(item.kind, Kind::Theorem);
        assert_eq!(item.label, "Theorem 2.1");
        assert_eq!(item.number.as_deref(), Some("2.1"));
        assert_eq!(item.confidence, Confidence::High);
        assert_eq!(item.page, 4);
        assert!(item.evidence.starts_with("Theorem 2.1."));
        let item = one("Lemma 3: If a divides b then a divides bc.").expect("item");
        assert_eq!(
            (item.kind, item.confidence),
            (Kind::Lemma, Confidence::High)
        );
    }

    #[test]
    fn a_statement_goes_on_through_its_display_and_what_follows_it() {
        let found = items(&[
            ("body text of the page here", 10.0),
            ("Theorem 2.1. Let x be a real number, then", 10.0),
            ("x = y + 1", 10.0),
            ("where y is a small number.", 10.0),
            ("The next paragraph is plain text.", 10.0),
        ]);
        let theorem = found
            .iter()
            .find(|item| item.kind == Kind::Theorem)
            .expect("theorem");
        // The fourth line (y = 130, 10 tall) is its last; the fifth is not.
        assert!(theorem.bounds[3] * 800.0 >= 139.0, "{:?}", theorem.bounds);
        assert!(theorem.bounds[3] * 800.0 < 160.0, "{:?}", theorem.bounds);
        // The top has not moved.
        assert!((theorem.bounds[1] * 800.0 - 70.0).abs() < 1.0);
    }

    #[test]
    fn a_formula_of_named_maps_is_a_display_and_the_statement_goes_on_past_it() {
        // "ιL" and "πN" look like words of two letters, but with a Greek letter
        // they are names of maps: the line is a display, so the words after it
        // ("if and only if ...") and the display after those still belong.
        let found = items(&[
            ("body text of the page here", 10.0),
            ("Theorem 2.1. Let M be a module. Then", 10.0),
            ("M = L ⊕ N", 10.0),
            ("α = ιL, β = πN, σ = ιN, ρ = πL", 10.0),
            ("if and only if the following relations hold:", 10.0),
            ("βα = 0, βσ = 1, ρσ = 0, and αρ + σβ = 1.", 10.0),
            ("The next paragraph is plain text.", 10.0),
        ]);
        let theorem = found
            .iter()
            .find(|item| item.kind == Kind::Theorem)
            .expect("theorem");
        // The sixth line (y = 190, 10 tall) is its last; the seventh is not.
        assert!(theorem.bounds[3] * 800.0 >= 199.0, "{:?}", theorem.bounds);
        assert!(theorem.bounds[3] * 800.0 < 220.0, "{:?}", theorem.bounds);
    }

    #[test]
    fn a_statement_that_ended_does_not_take_the_display_after_it() {
        let found = items(&[
            ("body text of the page here", 10.0),
            ("Definition 1. A group is a set with an operation.", 10.0),
            ("x = y + 1", 10.0),
        ]);
        let definition = found
            .iter()
            .find(|item| item.kind == Kind::Definition)
            .expect("definition");
        assert!(
            definition.bounds[3] * 800.0 < 90.0,
            "{:?}",
            definition.bounds
        );
    }

    #[test]
    fn a_title_may_end_in_notation_but_not_in_a_remark_in_brackets() {
        assert!(ends_in_notation("3. Some results on subgroups of GL2(k)"));
        assert!(!ends_in_notation(
            "1. High accuracy (at least second order)"
        ));
        assert!(!ends_in_notation("2. G is SL(2, 3)"));
        assert!(!ends_in_notation(
            "11.6 In the notation of Theorem 11.5, the basis S(n)"
        ));
    }

    #[test]
    fn a_title_in_brackets_is_kept() {
        let item = one("Theorem 4.2 (Lagrange). The order of a subgroup divides.").expect("item");
        assert_eq!(item.title.as_deref(), Some("Lagrange"));
        assert_eq!(item.confidence, Confidence::High);
    }

    #[test]
    fn a_mention_in_running_text_is_not_a_label() {
        assert!(one("Theorem 2.1 of [3] shows that the group is finite.").is_none());
        assert!(one("Theorem 2.1, see also Lemma 3.").is_none());
        assert!(one("Theorems follow from definitions.").is_none());
        assert!(one("Definition 2.1 (5) is used here").is_none());
    }

    #[test]
    fn a_line_that_goes_on_from_a_sentence_is_not_a_statement() {
        assert!(stops_mid_sentence("follows from Theorem 2.17 and"));
        assert!(!stops_mid_sentence("is finite."));
        assert!(!stops_mid_sentence("the map f : A → B"));
        assert!(!stops_mid_sentence("Preliminaries"));
    }

    #[test]
    fn a_table_of_contents_line_is_not_a_label() {
        assert!(one("Theorem 2.1 . . . . . . . . 15").is_none());
        assert!(one("Definition 3.2 ........ 40").is_none());
    }

    #[test]
    fn a_run_in_label_without_punctuation_is_found() {
        let item = one("Theorem 2.1 For any group G the order divides.").expect("item");
        assert_eq!(
            (item.label.as_str(), item.confidence),
            ("Theorem 2.1", Confidence::High)
        );
    }

    #[test]
    fn a_number_in_brackets_is_the_number() {
        let item = one("Proposition (1.6). \u{2014} Let R be a ring, P the polynomial ring.")
            .expect("item");
        assert_eq!(
            (item.label.as_str(), item.number.as_deref()),
            ("Proposition 1.6", Some("1.6"))
        );
        assert_eq!(item.confidence, Confidence::High);
        let item =
            one("Exercise (1.21) (Chinese Remainder Theorem) . \u{2014} Let R be").expect("item");
        assert_eq!(item.label, "Exercise 1.21");
        assert_eq!(item.title.as_deref(), Some("Chinese Remainder Theorem"));
    }

    #[test]
    fn proofs_without_numbers() {
        let item = one("Proof. Let G be a group of prime order.").expect("item");
        assert_eq!(
            (item.kind, item.confidence),
            (Kind::Proof, Confidence::High)
        );
        assert_eq!(item.label, "Proof");
        let item = one("Proof").expect("item");
        assert_eq!(item.confidence, Confidence::Medium);
        let item = one("Proof of Theorem 2.1. We argue by induction.").expect("item");
        assert_eq!(item.kind, Kind::Proof);
        assert!(one("Proofs of these are easy").is_none());
        assert!(one("Proof that follows is short").is_none());
    }

    #[test]
    fn vietnamese_labels_in_any_accent_encoding() {
        let item = one("Định lý 2.1. Mọi nhóm cấp nguyên tố là nhóm cyclic.").expect("item");
        assert_eq!(
            (item.kind, item.label.as_str()),
            (Kind::Theorem, "Định lý 2.1")
        );
        let item = one("Đi\u{0323}nh nghi\u{0303}a 1.3. Mot nhom la").expect("item");
        assert_eq!(item.kind, Kind::Definition);
        let item = one("Chứng minh. Giả sử G là nhóm.").expect("item");
        assert_eq!(item.kind, Kind::Proof);
        let item = one("Bổ đề 3. Nếu a chia hết b.").expect("item");
        assert_eq!(item.kind, Kind::Lemma);
    }

    #[test]
    fn a_label_set_apart_from_its_text_on_the_same_line_is_joined_to_it() {
        let found = |label: &str, text: &str| {
            let mut glyphs = line("body text of the page here", 50.0, 40.0, 10.0);
            glyphs.extend(line(label, 50.0, 100.0, 10.0));
            // A wide space after the label: its own segment.
            glyphs.extend(line(
                text,
                50.0 + label.len() as f32 * 5.0 + 24.0,
                100.0,
                10.0,
            ));
            detect_page(&build_page(4, 600.0, 800.0, glyphs, Vec::new()))
        };
        let items = found("Theorem", "The ring T is a free module");
        let item = items.last().expect("item");
        assert_eq!(
            (item.kind, item.confidence),
            (Kind::Theorem, Confidence::High)
        );
        assert!(item.evidence.starts_with("Theorem The ring"));
        // The bounds cover the text too.
        assert!(item.bounds[2] > 0.3);
        let items = found("Lemma", "2.1 Every group is cyclic");
        let item = items.last().expect("item");
        assert_eq!(item.label, "Lemma 2.1");
        assert_eq!(item.confidence, Confidence::High);
        // Lower-case text beside it is a sentence about the word, not a statement.
        let items = found("Theorem", "is used here");
        assert!(items.iter().all(|item| item.confidence != Confidence::High));
    }

    #[test]
    fn a_page_with_only_a_page_number_has_no_text() {
        let page = |glyphs| build_page(0, 600.0, 800.0, glyphs, Vec::new());
        assert!(!has_text(&page(Vec::new())));
        assert!(!has_text(&page(line("123", 300.0, 760.0, 10.0))));
        let text = "A page of ordinary text, long enough to be read as such.";
        assert!(has_text(&page(line(text, 50.0, 100.0, 10.0))));
    }

    #[test]
    fn a_named_statement_without_a_number_is_a_medium_match() {
        let item = one("Định lý Leibniz: Gọi G là trọng tâm tam giác ABC.").expect("item");
        assert_eq!(item.kind, Kind::Theorem);
        assert_eq!(item.title.as_deref(), Some("Leibniz"));
        assert_eq!(item.confidence, Confidence::Medium);
        // A sentence that merely starts with the word is not one.
        assert!(one("Định lý đảo của định lý Desargues được phát biểu như sau: Cho").is_none());
        assert!(one("Theorem Let G be a group, then the order of a subgroup: divides").is_none());
    }

    #[test]
    fn a_numbered_heading_in_a_larger_size_is_a_section() {
        let found = items(&[
            ("some body text that sets the body size", 10.0),
            ("more body text of the paragraph here", 10.0),
            ("2.3 Subgroups and cosets", 14.0),
        ]);
        let section = found.last().expect("section");
        assert_eq!(section.kind, Kind::Section);
        assert_eq!(section.depth, 2);
        assert_eq!(section.number.as_deref(), Some("2.3"));
        assert_eq!(section.confidence, Confidence::High);
        // The same line at body size is only a guess.
        let plain = items(&[
            ("more body text of the paragraph here", 10.0),
            ("2.3 Subgroups and cosets", 10.0),
        ]);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].confidence, Confidence::Medium);
    }

    #[test]
    fn a_short_numbered_line_of_its_own_in_the_size_of_the_text_is_a_medium_section() {
        let found = items(&[
            ("some body text that sets the body size", 10.0),
            ("1. Introduction", 10.0),
        ]);
        let section = found.last().expect("section");
        assert_eq!(
            (section.kind, section.confidence, section.depth),
            (Kind::Section, Confidence::Medium, 1)
        );
        // A sentence, or a line in a smaller size (a footnote), is not one.
        assert!(items(&[
            ("some body text that sets the body size", 10.0),
            ("2. Prove that every group is finite.", 10.0),
        ])
        .is_empty());
        assert!(items(&[
            ("some body text that sets the body size", 10.0),
            ("1 Supported by a grant", 7.0),
        ])
        .is_empty());
    }

    #[test]
    fn a_chapter_number_above_its_title_in_large_type_is_one_heading() {
        let body = (
            "body text that sets the size of the page and then some more",
            10.0,
        );
        let found = items(&[
            body,
            body,
            body,
            body,
            ("2", 17.2),
            ("Solution of systems of linear equations", 17.2),
        ]);
        assert!(
            found.iter().any(
                |item| item.label == "2 Solution of systems of linear equations"
                    && item.confidence == Confidence::High
            ),
            "{found:?}"
        );
    }

    #[test]
    fn the_entries_of_a_contents_list_are_not_sections() {
        let body = (
            "body text that sets the size of the page and then some more",
            10.0,
        );
        let contents = items(&[
            body,
            body,
            body,
            body,
            ("1 Preliminaries and notation 1", 14.0),
            ("2 Solutions of equations 47", 14.0),
            ("3 Interpolation of functions 105", 14.0),
        ]);
        assert!(contents.is_empty(), "{contents:?}");
        // Two such lines are not a list: the headings stay.
        let few = items(&[
            body,
            body,
            body,
            body,
            ("1 Preliminaries and notation 1", 14.0),
            ("2 Solutions of equations 47", 14.0),
        ]);
        assert_eq!(few.len(), 2);
        // Five headings on a page, whether or not they show page numbers.
        let many: Vec<(&str, f32)> = std::iter::repeat_n(body, 4)
            .chain(
                [
                    "1.1 Elliptic problems",
                    "1.2 Parabolic problems",
                    "1.3 Hyperbolic problems",
                    "1.4 Finite elements",
                    "1.5 Software and methods",
                ]
                .map(|title| (title, 14.0)),
            )
            .collect();
        assert!(items(&many).is_empty());
    }

    #[test]
    fn upper_case_roman_headings_are_medium() {
        let found = items(&[
            ("body text of the paragraph here", 10.0),
            ("I. INTRODUCTION AND OVERVIEW", 10.0),
        ]);
        let section = found.last().expect("section");
        assert_eq!(
            (section.kind, section.confidence),
            (Kind::Section, Confidence::Medium)
        );
    }

    #[test]
    fn a_statement_inside_a_paragraph_block_is_found_with_its_lines() {
        // "Theorem 1:" starts the second line of one block.
        let mut glyphs = line("3) Channel polarization:", 50.0, 100.0, 10.0);
        glyphs.extend(line(
            "Theorem 1: For any B-DMC W, the channels",
            50.0,
            112.0,
            10.0,
        ));
        glyphs.extend(line(
            "polarize in the sense that, for any fixed",
            50.0,
            124.0,
            10.0,
        ));
        let found = detect_page(&build_page(0, 600.0, 800.0, glyphs, Vec::new()));
        let theorem = found
            .iter()
            .find(|item| item.kind == Kind::Theorem)
            .expect("theorem");
        assert_eq!(theorem.confidence, Confidence::High);
        // The region starts at the label's line, not the heading above it.
        assert!(theorem.bounds[1] > 100.0 / 800.0);
    }

    #[test]
    fn a_flush_left_sentence_that_continues_a_paragraph_is_only_medium() {
        let find = |indent: f32| {
            let mut glyphs = line(
                "Theorem 4. Sect. VII gives an analysis of it.",
                50.0 + indent,
                100.0,
                10.0,
            );
            glyphs.extend(line(
                "of the encoder mapping and its cost here.",
                50.0,
                112.0,
                10.0,
            ));
            let found = detect_page(&build_page(0, 600.0, 800.0, glyphs, Vec::new()));
            found.first().map(|item| item.confidence)
        };
        assert_eq!(find(0.0), Some(Confidence::Medium));
        // An indented line starts a paragraph: a real statement.
        assert_eq!(find(12.0), Some(Confidence::High));
    }

    fn lines_at(lines: &[(&str, f32)]) -> ExtractedPage {
        let mut glyphs = Vec::new();
        for (text, y) in lines {
            glyphs.extend(line(text, 50.0, *y, 10.0));
        }
        build_page(0, 600.0, 800.0, glyphs, Vec::new())
    }

    #[test]
    fn a_statement_that_stops_at_the_foot_of_the_page_unfinished_goes_on_overleaf() {
        let open = |last: &str, extra: Option<(&str, f32)>| {
            let mut lines = vec![
                ("some text above the statement of this page", 600.0),
                (last, 700.0),
            ];
            lines.extend(extra);
            let page = lines_at(&lines);
            let items = detect_page(&page);
            items
                .iter()
                .find(|item| item.kind == Kind::Theorem)
                .map(|item| item.open_end)
        };
        // Its sentence is not finished and nothing follows.
        assert_eq!(
            open(
                "Theorem 3.2. Let G be a finite group and suppose that",
                None
            ),
            Some(true)
        );
        // It is finished.
        assert_eq!(
            open("Theorem 3.2. Every group of prime order is cyclic.", None),
            Some(false)
        );
        // An equation number low on the page is no page number.
        let page = lines_at(&[
            ("some text above the statement of this page", 600.0),
            ("Theorem 3.2. Assume that the linear congruence", 700.0),
            ("(4)", 715.0),
            ("has solutions if, and only if, d divides b.", 730.0),
        ]);
        let items = detect_page(&page);
        assert!(items.iter().all(|item| !item.open_end));
        // Another paragraph follows on the page.
        assert_eq!(
            open(
                "Theorem 3.2. Let G be a finite group and suppose that",
                Some(("An ordinary paragraph of the text follows here.", 740.0))
            ),
            Some(false)
        );
        // Far from the foot.
        let page = lines_at(&[
            ("some text above the statement of this page", 100.0),
            (
                "Theorem 3.2. Let G be a finite group and suppose that",
                200.0,
            ),
        ]);
        let items = detect_page(&page);
        assert!(items.iter().all(|item| !item.open_end));
    }

    #[test]
    fn a_formula_beside_the_label_and_the_words_under_it_are_the_statement() {
        let mut glyphs = line(
            "Some ordinary text above the lemma of this page.",
            50.0,
            300.0,
            10.0,
        );
        glyphs.extend(line("Lemma 2.3 (Ribet).", 80.0, 400.0, 10.0));
        glyphs.extend(line("ducible rho.", 50.0, 413.0, 10.0));
        glyphs.extend(line("psi(B) = phi(J) for irre-", 250.0, 398.0, 10.0));
        glyphs.extend(line(
            "Proof. The left-hand side is clear from the above.",
            80.0,
            450.0,
            10.0,
        ));
        let page = build_page(0, 600.0, 800.0, glyphs, Vec::new());
        let items = detect_page(&page);
        let lemma = items
            .iter()
            .find(|item| item.kind == Kind::Lemma)
            .expect("lemma");
        assert!(lemma.bounds[2] > 350.0 / 600.0, "{:?}", lemma.bounds);
        assert!(lemma.bounds[3] > 420.0 / 800.0, "{:?}", lemma.bounds);
    }

    #[test]
    fn a_bar_beside_a_formula_does_not_cut_the_statement_before_its_second_part() {
        let mut glyphs = line(
            "Proposition 1.3. (i) If it is flat then for all n",
            80.0,
            400.0,
            10.0,
        );
        glyphs.extend(line("Hf(Qp, Vln) = HF(Qp, Vln).", 200.0, 430.0, 10.0));
        glyphs.extend(line("|", 230.0, 445.0, 10.0));
        glyphs.extend(line(
            "(ii) If it is ordinary and associated to a group",
            80.0,
            452.0,
            10.0,
        ));
        glyphs.extend(line("group, then for all n,", 50.0, 465.0, 10.0));
        glyphs.extend(line(
            "Proof. Beginning with the first part we define the group.",
            80.0,
            560.0,
            10.0,
        ));
        let page = build_page(0, 600.0, 800.0, glyphs, Vec::new());
        let items = detect_page(&page);
        let proposition = items
            .iter()
            .find(|item| item.kind == Kind::Proposition)
            .expect("proposition");
        assert!(
            proposition.bounds[3] > 470.0 / 800.0,
            "{:?}",
            proposition.bounds
        );
    }

    #[test]
    fn the_head_of_a_page_is_what_a_statement_overleaf_goes_on_with() {
        let page = lines_at(&[
            ("then G is cyclic, as the theorem claims, and", 60.0),
            ("the proof is complete in every respect here.", 72.0),
            ("Remark 4. A later paragraph starts here as usual.", 300.0),
        ]);
        let items = detect_page(&page);
        let head = page_head(&page, &items).expect("head");
        assert!((head[1] - 60.0 / 800.0).abs() < 0.01);
        assert!(head[3] < 100.0 / 800.0);
        // A page that begins with a label has nothing carried over.
        let page = lines_at(&[
            ("Theorem 5. Every group of prime order is cyclic.", 60.0),
            ("some text below it that is quite ordinary here.", 200.0),
        ]);
        let items = detect_page(&page);
        assert_eq!(page_head(&page, &items), None);
    }

    #[test]
    fn ids_are_stable_for_the_same_place() {
        let a = one("Theorem 2.1. Text of the statement here.").expect("item");
        let b = one("Theorem 2.1. Text of the statement here.").expect("item");
        assert_eq!(a.id(), b.id());
        assert!(a.id().starts_with("Theorem 2.1|4|"));
    }

    #[test]
    fn a_list_with_an_ellipsis_is_not_a_contents_line() {
        let item = one("Proposition 3.4. Let v1, . . . , vk be vectors.").expect("item");
        assert_eq!(item.label, "Proposition 3.4");
        assert_eq!(one("Theorem 2.1 . . . . . . . 15"), None);
        assert_eq!(one("Theorem 2.1 ... 15"), None);
    }

    #[test]
    fn the_end_of_a_citation_at_the_start_of_a_line_is_not_a_statement() {
        assert_eq!(one("Theorem 4.1.2(a), p. 9]: the group acts."), None);
        assert!(one("Definition 3.2. Let q be in (1, 2] as before.").is_some());
        assert!(one("Theorem 3. On ]0, 1[ the map is smooth.").is_some());
    }

    #[test]
    fn a_statement_goes_on_past_a_formula_and_the_condition_beside_it() {
        let mut glyphs = line("Theorem 1. For every number n we have", 50.0, 60.0, 10.0);
        glyphs.extend(line("x + y = z", 100.0, 80.0, 10.0));
        glyphs.extend(line("(n = 1),", 300.0, 80.0, 10.0));
        glyphs.extend(line(
            "and the claim holds for all of them.",
            50.0,
            100.0,
            10.0,
        ));
        let items = detect_page(&build_page(0, 600.0, 800.0, glyphs, Vec::new()));
        assert!(items[0].bounds[3] >= 110.0 / 800.0, "{:?}", items[0].bounds);
    }
}
