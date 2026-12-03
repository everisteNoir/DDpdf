//! Pages shown as views.
//!
//! With **Split columns** on, a page of two columns is read as several "pages":
//! its left column (`5L`), its right column (`5R`), and the slices that span
//! both columns (a title, an abstract, a wide figure) as full-width pages of
//! their own, in reading order. Every view is one rectangle of the page that is
//! rendered like any page, so the single, continuous, facing and book layouts
//! all work on views without knowing about columns.
//!
//! Without the option every page is one view and nothing differs.

use crate::pdf::ContentBounds;

/// Which part of its band a view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Side {
    /// The whole width (a whole page, or a band that spans both columns).
    Whole,
    Left,
    Right,
}

/// What the analysis knows about a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) enum Analysed {
    Unknown,
    /// Blank or unreadable.
    Blank,
    Bounds(ContentBounds),
}

/// One rectangle of a page that is shown as a page of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) struct PageView {
    pub page: usize,
    pub side: Side,
    /// The slice of the page height, as fractions; `None` is all of it.
    pub rows: Option<(f32, f32)>,
    /// Where the two columns divide, as a fraction of the page width.
    pub split: f32,
    /// `L` or `R` after the page label; `None` for a full-width view.
    pub letter: Option<char>,
    /// 1, 2, ... when a page has several views of the same kind, else 0.
    pub number: u8,
}

impl PageView {
    /// The whole of `page`.
    pub(in crate::app) fn whole(page: usize) -> Self {
        Self {
            page,
            side: Side::Whole,
            rows: None,
            split: 0.5,
            letter: None,
            number: 0,
        }
    }

    pub(in crate::app) fn is_whole_page(&self) -> bool {
        self.side == Side::Whole && self.rows.is_none()
    }

    /// The rectangle of the page this view shows, `[x0, y0, x1, y1]`, inside
    /// `base` (the page's Smart Margin box, or the whole page).
    pub(in crate::app) fn rect(&self, base: [f32; 4]) -> [f32; 4] {
        let [x0, y0, x1, y1] = base;
        let (top, bottom) = self
            .rows
            .map_or((y0, y1), |(top, bottom)| (top.max(y0), bottom.min(y1)));
        match self.side {
            Side::Whole => [x0, top, x1, bottom],
            Side::Left => [x0, top, self.split.clamp(x0, x1), bottom],
            Side::Right => [self.split.clamp(x0, x1), top, x1, bottom],
        }
    }

    /// The label of this view: the page's own label and `L` or `R`, with a
    /// number when the page has several bands of the same kind.
    pub(in crate::app) fn label(&self, page_label: &str) -> String {
        let mut label = page_label.to_owned();
        if let Some(letter) = self.letter {
            label.push(letter);
        }
        if self.number > 0 {
            label.push_str(&self.number.to_string());
        }
        label
    }
}

/// The views of a document, in reading order.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::app) struct PageViews {
    /// Pages when every page is a single view (the list is then empty).
    whole_pages: usize,
    list: Vec<PageView>,
    /// The first view of each page, and the number of views at the end.
    first: Vec<usize>,
}

/// Bands shorter than this share of the page are not views of their own.
const MIN_VIEW_HEIGHT: f32 = 0.04;

impl PageViews {
    /// Every page is one view.
    pub(in crate::app) fn whole_pages(page_count: usize) -> Self {
        Self {
            whole_pages: page_count,
            list: Vec::new(),
            first: Vec::new(),
        }
    }

    /// Divides the pages whose analysis found columns. A page not analysed yet
    /// is divided into its two columns when most of the analysed pages are,
    /// and left whole otherwise.
    pub(in crate::app) fn split(page_count: usize, analysis: impl Fn(usize) -> Analysed) -> Self {
        let states: Vec<Analysed> = (0..page_count).map(&analysis).collect();
        let with_columns = |bounds: &ContentBounds| bounds.band_count > 0;
        let (mut columns, mut single) = (0, 0);
        for state in &states {
            if let Analysed::Bounds(bounds) = state {
                if with_columns(bounds) {
                    columns += 1;
                } else {
                    single += 1;
                }
            }
        }
        let assume_columns = columns > single;
        let mut list = Vec::new();
        let mut first = Vec::with_capacity(page_count + 1);
        for (page, state) in states.iter().enumerate() {
            first.push(list.len());
            match state {
                Analysed::Bounds(bounds) if with_columns(bounds) => {
                    list.extend(page_views(page, bounds));
                }
                Analysed::Unknown if assume_columns => list.extend(plain_columns(page)),
                _ => {}
            }
            if list.len() == *first.last().unwrap_or(&0) {
                list.push(PageView::whole(page));
            }
        }
        first.push(list.len());
        Self {
            whole_pages: 0,
            list,
            first,
        }
    }

    pub(in crate::app) fn len(&self) -> usize {
        if self.list.is_empty() {
            self.whole_pages
        } else {
            self.list.len()
        }
    }

    pub(in crate::app) fn page_count(&self) -> usize {
        if self.list.is_empty() {
            self.whole_pages
        } else {
            self.first.len().saturating_sub(1)
        }
    }

    pub(in crate::app) fn is_split(&self) -> bool {
        !self.list.is_empty() && self.list.len() != self.page_count()
    }

    pub(in crate::app) fn view(&self, slot: usize) -> PageView {
        if self.list.is_empty() {
            PageView::whole(slot)
        } else {
            self.list[slot.min(self.list.len() - 1)]
        }
    }

    /// The first view of a page.
    pub(in crate::app) fn first_slot(&self, page: usize) -> usize {
        if self.list.is_empty() {
            page
        } else {
            self.first[page.min(self.first.len().saturating_sub(2))]
        }
    }

    /// How many views a page has.
    pub(in crate::app) fn views_of(&self, page: usize) -> usize {
        if self.list.is_empty() {
            1
        } else {
            let page = page.min(self.first.len().saturating_sub(2));
            self.first[page + 1] - self.first[page]
        }
    }

    /// The `part`-th view of a page (the last one if it has fewer).
    pub(in crate::app) fn slot_of(&self, page: usize, part: usize) -> usize {
        self.first_slot(page) + part.min(self.views_of(page).saturating_sub(1))
    }

    pub(in crate::app) fn page_of(&self, slot: usize) -> usize {
        self.view(slot).page
    }

    pub(in crate::app) fn part_of(&self, slot: usize) -> usize {
        let view = self.view(slot);
        slot.min(self.len().saturating_sub(1)) - self.first_slot(view.page)
    }

    /// The view of `page` that holds the point `(x, y)` (fractions of the
    /// page); the first one when none does.
    pub(in crate::app) fn slot_at(&self, page: usize, x: f32, y: f32) -> usize {
        let first = self.first_slot(page);
        (first..first + self.views_of(page))
            .find(|slot| {
                let [x0, y0, x1, y1] = self.view(*slot).rect([0.0, 0.0, 1.0, 1.0]);
                (x0..=x1).contains(&x) && (y0..=y1).contains(&y)
            })
            .unwrap_or(first)
    }
}

/// A page with two plain columns whose bands are not known yet.
fn plain_columns(page: usize) -> [PageView; 2] {
    let side = |side, letter| PageView {
        page,
        side,
        rows: None,
        split: 0.5,
        letter: Some(letter),
        number: 0,
    };
    [side(Side::Left, 'L'), side(Side::Right, 'R')]
}

/// The views of one analysed page: for every band, the whole band if it spans
/// the page, or its left and right column.
fn page_views(page: usize, bounds: &ContentBounds) -> Vec<PageView> {
    let split = bounds.split.unwrap_or(0.5);
    let bands: Vec<_> = bounds.bands[..usize::from(bounds.band_count)]
        .iter()
        .filter(|band| band.bottom - band.top >= MIN_VIEW_HEIGHT)
        .collect();
    let column_bands = bands.iter().filter(|band| band.columns).count();
    let wide_bands = bands.len() - column_bands;
    let (mut column_seen, mut wide_seen) = (0_u8, 0_u8);
    let mut views = Vec::new();
    for band in bands {
        let rows = Some((band.top, band.bottom));
        if band.columns {
            column_seen += 1;
            let number = if column_bands > 1 { column_seen } else { 0 };
            for (side, letter) in [(Side::Left, 'L'), (Side::Right, 'R')] {
                views.push(PageView {
                    page,
                    side,
                    rows,
                    split,
                    letter: Some(letter),
                    number,
                });
            }
        } else {
            wide_seen += 1;
            views.push(PageView {
                page,
                side: Side::Whole,
                rows,
                split,
                letter: None,
                number: if wide_bands > 1 { wide_seen } else { 0 },
            });
        }
    }
    views
}

impl crate::app::DdPdfApp {
    /// How many pages the layouts work with: the views.
    pub(in crate::app) fn slot_count(&self) -> usize {
        self.views.len()
    }

    /// The view that is shown (the first of the row in a spread).
    pub(in crate::app) fn current_slot(&self) -> usize {
        self.views.slot_of(self.page_index, self.view_part)
    }

    /// Makes a view the current one, and its page the current page.
    pub(in crate::app) fn set_current_slot(&mut self, slot: usize) {
        self.page_index = self.views.page_of(slot);
        self.view_part = self.views.part_of(slot);
    }

    /// The label of a view: "iii", "12L", "Cover".
    pub(in crate::app) fn view_label(&self, slot: usize) -> String {
        let view = self.views.view(slot);
        view.label(&self.page_label(view.page))
    }

    /// Goes to the page or column named by `text`: a view label ("12L",
    /// "iii", "Cover"), a page label, or a page number. False when there is none.
    pub(in crate::app) fn go_to_label(&mut self, text: &str) -> bool {
        let wanted = text.trim().to_lowercase();
        if wanted.is_empty() || self.page_count == 0 {
            return false;
        }
        if let Some(slot) =
            (0..self.slot_count()).find(|slot| self.view_label(*slot).to_lowercase() == wanted)
        {
            self.go_to_slot(slot);
            return true;
        }
        if let Some(page) =
            (0..self.page_count).find(|page| self.page_label(*page).to_lowercase() == wanted)
        {
            self.go_to_page(page);
            return true;
        }
        match wanted.parse::<usize>() {
            Ok(number) if (1..=self.page_count).contains(&number) => {
                self.go_to_page(number - 1);
                true
            }
            _ => false,
        }
    }

    /// Builds the views again when what they depend on has changed: the
    /// option, the document and the analysis of its pages. The reading
    /// position stays on its page.
    pub(in crate::app) fn refresh_views(&mut self) {
        let split = self.settings.split_columns && !self.margins.preview && self.page_count > 0;
        let key = (
            split,
            self.page_count,
            self.generation,
            self.analysis_version(),
        );
        if self.views_key == Some(key) {
            return;
        }
        self.views_key = Some(key);
        let before = self.current_slot();
        self.views = if split {
            PageViews::split(self.page_count, |page| self.analysed(page))
        } else {
            PageViews::whole_pages(self.page_count)
        };
        if self.page_count > 0 {
            self.page_index = self.page_index.min(self.page_count - 1);
            self.view_part = self
                .view_part
                .min(self.views.views_of(self.page_index).saturating_sub(1));
        }
        // Rows were added or removed above the reading position: the
        // continuous view has to find its row again.
        if self.settings.continuous
            && (self.current_slot() != before || self.pending_scroll_to_slot.is_some())
        {
            self.pending_scroll_to_slot = Some(self.current_slot());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Band, MAX_BANDS};

    fn bounds(bands: &[(f32, f32, bool)]) -> ContentBounds {
        let mut list = [Band::default(); MAX_BANDS];
        for (slot, (top, bottom, columns)) in list.iter_mut().zip(bands) {
            *slot = Band {
                top: *top,
                bottom: *bottom,
                columns: *columns,
            };
        }
        ContentBounds {
            rect: [0.1, 0.1, 0.9, 0.9],
            body: [0.1, 0.1, 0.9, 0.9],
            ink: 0.2,
            columns: if bands.is_empty() { 1 } else { 2 },
            bands: list,
            band_count: bands.len() as u8,
            split: (!bands.is_empty()).then_some(0.5),
        }
    }

    fn labels(views: &PageViews, labels: &[&str]) -> Vec<String> {
        (0..views.len())
            .map(|slot| views.view(slot).label(labels[views.page_of(slot)]))
            .collect()
    }

    #[test]
    fn without_the_option_every_page_is_one_view() {
        let views = PageViews::whole_pages(5);
        assert_eq!(views.len(), 5);
        assert!(!views.is_split());
        assert_eq!(views.view(3), PageView::whole(3));
        assert_eq!(views.first_slot(3), 3);
        assert_eq!(views.slot_of(3, 9), 3);
    }

    #[test]
    fn columns_become_left_and_right_views_in_reading_order() {
        let analysis = |page: usize| match page {
            1 => Analysed::Bounds(bounds(&[(0.1, 0.9, true)])),
            _ => Analysed::Bounds(bounds(&[])),
        };
        let views = PageViews::split(3, analysis);
        assert_eq!(views.len(), 4);
        assert!(views.is_split());
        assert_eq!(labels(&views, &["1", "2", "3"]), ["1", "2L", "2R", "3"]);
        assert_eq!(views.first_slot(2), 3);
        assert_eq!(views.views_of(1), 2);
        assert_eq!(views.part_of(2), 1);
        assert_eq!(views.page_of(2), 1);
    }

    #[test]
    fn bands_split_a_page_into_title_columns_and_figure() {
        let analysis = |_| {
            Analysed::Bounds(bounds(&[
                (0.05, 0.25, false),
                (0.25, 0.6, true),
                (0.6, 0.75, false),
                (0.75, 0.95, true),
            ]))
        };
        let views = PageViews::split(1, analysis);
        assert_eq!(
            labels(&views, &["iii"]),
            ["iii1", "iiiL1", "iiiR1", "iii2", "iiiL2", "iiiR2"]
        );
        // The left column of the first band is the left half of its slice.
        let left = views.view(1).rect([0.0, 0.0, 1.0, 1.0]);
        assert_eq!(left, [0.0, 0.25, 0.5, 0.6]);
        let title = views.view(0).rect([0.1, 0.1, 0.9, 0.9]);
        assert_eq!(title, [0.1, 0.1, 0.9, 0.25]);
    }

    #[test]
    fn one_band_of_each_kind_needs_no_number() {
        let analysis = |_| Analysed::Bounds(bounds(&[(0.05, 0.25, false), (0.25, 0.95, true)]));
        let views = PageViews::split(1, analysis);
        assert_eq!(labels(&views, &["7"]), ["7", "7L", "7R"]);
    }

    #[test]
    fn pages_not_analysed_follow_the_majority() {
        let analysis = |page: usize| match page {
            0 | 1 => Analysed::Bounds(bounds(&[(0.1, 0.9, true)])),
            _ => Analysed::Unknown,
        };
        let views = PageViews::split(4, analysis);
        assert_eq!(
            views.len(),
            8,
            "unknown pages are assumed to be two columns"
        );
        let nothing_known = PageViews::split(4, |_| Analysed::Unknown);
        assert_eq!(nothing_known.len(), 4);
        assert!(!nothing_known.is_split());
        let blank = PageViews::split(2, |_| Analysed::Blank);
        assert_eq!(blank.len(), 2);
    }

    #[test]
    fn a_slot_is_found_from_a_point_of_the_page() {
        let analysis = |_| Analysed::Bounds(bounds(&[(0.1, 0.9, true)]));
        let views = PageViews::split(2, analysis);
        assert_eq!(views.slot_at(1, 0.2, 0.5), 2);
        assert_eq!(views.slot_at(1, 0.8, 0.5), 3);
    }

    #[test]
    fn slivers_are_not_views() {
        let analysis = |_| Analysed::Bounds(bounds(&[(0.1, 0.12, false), (0.12, 0.9, true)]));
        let views = PageViews::split(1, analysis);
        assert_eq!(labels(&views, &["1"]), ["1L", "1R"]);
    }
}
