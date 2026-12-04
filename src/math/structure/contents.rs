//! The table of contents a document prints for itself: lines such as
//! "1.2 Simple iteration . . . . 17" or "Preface vi". Only what is written is
//! taken: the entry, and the number of the page it says it is on.

use super::references::{has_leader_dots, normalise};
use crate::math::{ExtractedPage, TextLine};
use serde::{Deserialize, Serialize};

/// A page with fewer entries than this is not a page of contents.
const MIN_ENTRIES: usize = 4;
const MAX_TITLE_CHARS: usize = 120;
/// Fewer entries than this are not taken for a table of contents.
const MIN_TABLE_ENTRIES: usize = 5;

/// One line of a table of contents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContentsEntry {
    /// "1.2", "A", or nothing ("Preface").
    pub number: String,
    pub title: String,
    /// The page as the entry writes it: "17", "vi".
    pub printed: String,
    /// 1 for a chapter ("1"), 2 for a section ("1.2") or a lettered part ("A.").
    pub depth: u8,
    /// The top of the line, as a share of the page.
    pub top: f32,
}

/// An entry and the page that shows the number it names.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed<'a> {
    pub entry: &'a ContentsEntry,
    pub page: Option<usize>,
}

/// The entries of a table of contents placed on the pages: `labels` is what
/// each page shows as its number. `None` when there are too few entries, or
/// too few of them can be placed to trust the table.
pub fn place<'a>(
    entries: impl IntoIterator<Item = &'a ContentsEntry>,
    labels: &[String],
) -> Option<Vec<Placed<'a>>> {
    let mut found = Vec::new();
    let mut last = 0;
    for entry in entries {
        let page = labels.iter().position(|label| *label == entry.printed);
        // A list of figures after the contents starts over: it ends them.
        if let Some(page) = page {
            if page < last {
                break;
            }
            last = page;
        }
        found.push(Placed { entry, page });
    }
    let placed = found.iter().filter(|found| found.page.is_some()).count();
    (found.len() >= MIN_TABLE_ENTRIES && placed * 10 >= found.len() * 6).then_some(found)
}

/// The entries of a page, when it has enough of them to be a page of contents.
pub fn contents_entries(page: &ExtractedPage, lines: &[&TextLine]) -> Vec<ContentsEntry> {
    // Most pages are not one: a page of contents has several lines that end in
    // a page number, which is cheap to see before any text is built.
    let numbered = lines
        .iter()
        .filter(|line| {
            line.spans
                .last()
                .and_then(|span| span.text.trim_end().chars().last())
                .is_some_and(|c| c.is_ascii_digit())
        })
        .count();
    if numbered < MIN_ENTRIES {
        return Vec::new();
    }
    let mut found: Vec<ContentsEntry> = rows(lines)
        .into_iter()
        .filter_map(|(top, text)| {
            let mut entry = parse_entry(&text)?;
            entry.top = normalise([0.0, top, 0.0, top], page)[1];
            Some(entry)
        })
        .collect();
    if found.len() < MIN_ENTRIES {
        found.clear();
    }
    found
}

/// The lines level with each other joined into rows, left to right: a
/// contents page is often set as columns (number, title, page), and the
/// extraction gives each column its own lines. Each row comes with its top.
fn rows(lines: &[&TextLine]) -> Vec<(f32, String)> {
    let mut sorted: Vec<&TextLine> = lines.to_vec();
    sorted.sort_by(|a, b| (a.bounds[1] + a.bounds[3]).total_cmp(&(b.bounds[1] + b.bounds[3])));
    let mut rows: Vec<(f32, f32, Vec<&TextLine>)> = Vec::new();
    for line in sorted {
        let middle = 0.5 * (line.bounds[1] + line.bounds[3]);
        let height = (line.bounds[3] - line.bounds[1]).max(1.0);
        match rows.last_mut() {
            Some((anchor, size, row)) if (middle - *anchor).abs() <= 0.5 * size.min(height) => {
                row.push(line)
            }
            _ => rows.push((middle, height, vec![line])),
        }
    }
    rows.into_iter()
        .map(|(_, _, mut row)| {
            row.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
            let top = row
                .iter()
                .map(|line| line.bounds[1])
                .fold(f32::MAX, f32::min);
            let text: Vec<String> = row
                .iter()
                .map(|line| line.text().trim().to_owned())
                .collect();
            (top, text.join(" "))
        })
        .collect()
}

fn parse_entry(text: &str) -> Option<ContentsEntry> {
    let chars: Vec<char> = text.trim().chars().collect();
    let dotted = has_leader_dots(text);
    // The page: the run of letters and digits at the end, set off from the
    // title by a space or by leader dots.
    let start = chars
        .iter()
        .rposition(|c| !c.is_ascii_alphanumeric())
        .map_or(0, |at| at + 1);
    let printed: String = chars[start..].iter().collect();
    let arabic = !printed.is_empty()
        && printed.len() <= 4
        && printed.chars().all(|c| c.is_ascii_digit())
        && !printed.starts_with('0');
    let roman = dotted
        && !printed.is_empty()
        && printed.len() <= 7
        && printed.chars().all(|c| "ivxlcdm".contains(c));
    if start == 0 || !(arabic || roman) {
        return None;
    }
    let before = &chars[..start];
    if !before
        .last()
        .is_some_and(|c| c.is_whitespace() || matches!(c, '.' | '…' | '·'))
    {
        return None;
    }
    let head: String = before.iter().collect();
    let head = head.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '.' | '…' | '·'));
    let (number, depth, title) = split_number(head);
    // Without leader dots a number in front is what tells a line of contents
    // from a line of prose that happens to end in a number.
    if !dotted && number.is_empty() {
        return None;
    }
    let title = title.trim();
    if title.chars().filter(|c| c.is_alphabetic()).count() < 3
        || !title.chars().next().is_some_and(char::is_alphabetic)
        || title.chars().count() > MAX_TITLE_CHARS
    {
        return None;
    }
    Some(ContentsEntry {
        number,
        title: title.to_owned(),
        printed,
        depth,
        top: 0.0,
    })
}

/// "1.2 Title" → ("1.2", 2, "Title"); "A. Text" → ("A", 2, "Text"); a title
/// with no number in front → ("", 1, title).
fn split_number(head: &str) -> (String, u8, &str) {
    let head = head.trim_start();
    let (token, rest) = head.split_once(char::is_whitespace).unwrap_or((head, ""));
    let digits = token.trim_end_matches('.');
    let numeric = !digits.is_empty()
        && digits.split('.').all(|part| {
            !part.is_empty() && part.len() <= 3 && part.chars().all(|c| c.is_ascii_digit())
        });
    if numeric {
        let depth = digits.split('.').count().min(4) as u8;
        return (digits.to_owned(), depth, rest);
    }
    let mut letters = token.chars();
    if let (Some(letter), Some('.'), None) = (letters.next(), letters.next(), letters.next()) {
        if letter.is_ascii_uppercase() {
            return (letter.to_string(), 2, rest);
        }
    }
    (String::new(), 1, head)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Option<(String, u8, String, String)> {
        parse_entry(text).map(|e| (e.number, e.depth, e.title, e.printed))
    }

    #[test]
    fn numbered_lines_with_or_without_leader_dots_are_entries() {
        let want = |n: &str, d: u8, t: &str, p: &str| Some((n.into(), d, t.into(), p.into()));
        assert_eq!(
            entry("1.2 Simple iteration 17"),
            want("1.2", 2, "Simple iteration", "17")
        );
        assert_eq!(
            entry("1. Rings and Ideals . . . . . . 2"),
            want("1", 1, "Rings and Ideals", "2")
        );
        assert_eq!(entry("A. Text . . . . . . 11"), want("A", 2, "Text", "11"));
        assert_eq!(
            entry("Preface . . . . . . vi"),
            want("", 1, "Preface", "vi")
        );
        assert_eq!(
            entry("Contents.......................12"),
            want("", 1, "Contents", "12")
        );
    }

    fn entries(pages: &[&str]) -> Vec<ContentsEntry> {
        pages
            .iter()
            .enumerate()
            .map(|(at, printed)| ContentsEntry {
                number: (at + 1).to_string(),
                title: format!("Title {at}"),
                printed: (*printed).to_owned(),
                depth: 1,
                top: 0.0,
            })
            .collect()
    }

    #[test]
    fn entries_are_placed_on_the_page_that_shows_their_number() {
        // Pages 0 and 1 show roman numbers, the others 1, 2, 3 ...
        let labels: Vec<String> = ["i", "ii", "1", "2", "3", "4", "5", "6"]
            .iter()
            .map(|label| (*label).to_owned())
            .collect();
        let table = entries(&["ii", "1", "2", "4", "6", "99"]);
        let placed = place(&table, &labels).expect("a table");
        let pages: Vec<Option<usize>> = placed.iter().map(|found| found.page).collect();
        assert_eq!(
            pages,
            vec![Some(1), Some(2), Some(3), Some(5), Some(7), None]
        );
        // A list of figures after the contents starts over and is left out.
        let table = entries(&["1", "2", "3", "4", "5", "1", "2"]);
        assert_eq!(place(&table, &labels).expect("a table").len(), 5);
        // Too few, or too few that can be placed: not a table.
        assert!(place(&entries(&["1", "2", "3"]), &labels).is_none());
        assert!(place(&entries(&["1", "88", "89", "90", "91"]), &labels).is_none());
    }

    #[test]
    fn prose_and_references_are_not_entries() {
        // No number in front and no leader dots: a line of prose.
        assert_eq!(entry("as we show in the next section 17"), None);
        // A page that is not a number.
        assert_eq!(entry("1.2 Simple iteration G2"), None);
        assert_eq!(entry("1.2 Simple iteration"), None);
        // A year after a numbered reference is too long to be a page.
        assert_eq!(entry("12. A. Author, A title, 19990"), None);
    }
}
