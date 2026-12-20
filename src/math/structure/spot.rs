//! What a link of the PDF itself lands on: the statement, entry of the list of
//! references, numbered equation or figure that stands at the height the link
//! names, and what goes on from it on the pages after. The app and the web
//! reader both take their peek (and where a click lands) from here.

use super::references::PageReferences;
use super::{Kind, MathItem};

/// A figure or table continues on at most this many pages.
const MAX_CONTINUED_PAGES: usize = 3;

/// What a page has at about `top` (a share of the page from the top): the
/// statement, entry of the references or numbered equation that starts there.
pub fn spot_at(items: &[MathItem], references: &PageReferences, top: f32) -> Option<[f32; 4]> {
    // A link to a figure or table lands on its caption or on the object
    // (hyperref puts the anchor where the float starts), and what it names is
    // all of it.
    if let Some(caption) = references
        .captions
        .iter()
        .find(|caption| top >= caption.bounds[1] - 0.03 && top <= caption.bounds[3])
    {
        return Some(caption.bounds);
    }
    let found = items
        .iter()
        .filter(|item| item.kind != Kind::Section)
        .map(|item| item.bounds)
        .chain(references.entries.iter().map(|entry| entry.bounds))
        .chain(references.equations.iter().map(|label| label.bounds));
    // A destination sits a little above what it names.
    found
        .filter(|bounds| bounds[1] >= top - 0.03 && bounds[1] <= top + 0.06)
        .min_by(|a, b| (a[1] - top).abs().total_cmp(&(b[1] - top).abs()))
}

/// What goes on from the item or caption that stands at `bounds` on a page:
/// the rest of a statement that runs over the page, the rest of a table that
/// has its caption again ("Table 3 (continued)"). `later(n)` gives what the
/// page `n` has, `None` past the end.
pub fn more_after<'a>(
    page: usize,
    items: &[MathItem],
    references: &PageReferences,
    bounds: [f32; 4],
    later: impl Fn(usize) -> Option<&'a PageReferences>,
) -> Vec<(usize, [f32; 4])> {
    if let Some(item) = items.iter().find(|item| item.bounds == bounds) {
        return match later(page + 1) {
            Some(next) if item.open_end => {
                next.head.map(|head| (page + 1, head)).into_iter().collect()
            }
            _ => Vec::new(),
        };
    }
    let Some(caption) = references
        .captions
        .iter()
        .find(|caption| caption.bounds == bounds)
    else {
        return Vec::new();
    };
    let mut parts = Vec::new();
    for next in page + 1..=page + MAX_CONTINUED_PAGES {
        let Some(found) = later(next) else {
            break;
        };
        let Some(again) = found.captions.iter().find(|other| {
            other.continued() && other.target == caption.target && other.number == caption.number
        }) else {
            break;
        };
        parts.push((next, again.bounds));
    }
    parts
}
