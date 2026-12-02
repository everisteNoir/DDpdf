//! Smart Margin in the application: the analysis results of the open
//! documents, the crop each page currently uses, and the scheduling of the
//! analysis. The rules themselves are in `smart_margin`.

use crate::app::margin_store::{self, StoredPage};
use crate::app::smart_margin::{document_boxes, page_crop, DocumentBoxes, Gutter, MarginOptions};
use crate::app::*;
use crate::pdf::ContentBounds;
use std::cell::{Cell, RefCell};
use std::path::Path;

/// Pages analysed per frame at most; the worker's background queue is small.
const ANALYSES_PER_FRAME: usize = 2;
/// Analyses outstanding at once.
const MAX_OUTSTANDING_ANALYSES: usize = 4;
/// Pages analysed on each side of the reading position; a long book is not
/// analysed from cover to cover, only where it is being read.
const ANALYSIS_WINDOW: usize = 40;
/// Rendering waits for the first analyses at most this long.
const SETTLE_LIMIT: Duration = Duration::from_millis(1500);
/// Pages on each side of the reading position that must be analysed before
/// anything is rendered, so the first bitmaps already have their final crop.
const SETTLE_PAGES: usize = 6;
/// Analysis results are written at most this often while pages are analysed.
const SAVE_EVERY: Duration = Duration::from_secs(3);
/// A refinement that changes an edge by less than this keeps the crop in use.
const STABLE_WITHIN: f32 = 0.03;

#[derive(Debug, Clone, Copy, PartialEq)]
enum PageAnalysis {
    Unknown,
    Requested,
    /// Blank or unreadable: nothing to measure.
    Blank,
    Known(ContentBounds),
}

/// What is known about the content of one document's pages.
#[derive(Debug, Default)]
struct ContentIndex {
    pages: Vec<PageAnalysis>,
    /// Grows with every result, so caches know to look again.
    version: u64,
    /// The stored analysis of the document was looked for.
    restored: bool,
    /// Results that are not stored yet.
    unsaved: bool,
    saved_at: Option<Instant>,
}

impl ContentIndex {
    fn stored(&self) -> Vec<StoredPage> {
        self.pages
            .iter()
            .map(|page| match page {
                PageAnalysis::Known(bounds) => StoredPage::Known(*bounds),
                PageAnalysis::Blank => StoredPage::Blank,
                PageAnalysis::Unknown | PageAnalysis::Requested => StoredPage::Unknown,
            })
            .collect()
    }
}

/// The crops computed so far for the active document.
#[derive(Default)]
struct MarginCache {
    key: Option<(PathBuf, [i32; 8])>,
    version: u64,
    boxes: DocumentBoxes,
    crops: HashMap<usize, (u64, Option<CropKey>)>,
}

#[derive(Default)]
pub(in crate::app) struct MarginState {
    index: HashMap<PathBuf, ContentIndex>,
    cache: RefCell<MarginCache>,
    /// Counts every change of any crop, so the reading position can be kept.
    epoch: Cell<u64>,
    /// Shows the whole page with the crop outlined instead of applying it.
    pub preview: bool,
    /// When rendering began waiting for the first analyses of the document.
    settle_started: Cell<Option<Instant>>,
}

impl MarginState {
    pub(in crate::app) fn epoch(&self) -> u64 {
        self.epoch.get()
    }

    /// Forgets requests that were never answered (the document was reopened).
    pub(in crate::app) fn forget_outstanding(&mut self, path: &Path) {
        self.settle_started.set(None);
        if let Some(index) = self.index.get_mut(path) {
            for page in &mut index.pages {
                if *page == PageAnalysis::Requested {
                    *page = PageAnalysis::Unknown;
                }
            }
        }
    }

    /// Stores the results of `path` that are not stored yet.
    fn flush(index: &mut ContentIndex, path: &Path) {
        if index.unsaved {
            margin_store::save(path, &index.stored());
            index.unsaved = false;
            index.saved_at = Some(Instant::now());
        }
    }

    /// Stores every document's unsaved results (the application is closing).
    pub(in crate::app) fn flush_all(&mut self) {
        for (path, index) in &mut self.index {
            Self::flush(index, path);
        }
    }

    pub(in crate::app) fn forget_document(&mut self, path: &Path) {
        if let Some(index) = self.index.get_mut(path) {
            Self::flush(index, path);
        }
        self.settle_started.set(None);
        self.index.remove(path);
        self.epoch.set(self.epoch.get().wrapping_add(1));
    }
}

/// Whether the pages around `current` still wait for their analysis.
fn first_pages_pending(pages: Option<&[PageAnalysis]>, page_count: usize, current: usize) -> bool {
    let Some(pages) = pages.filter(|pages| pages.len() == page_count) else {
        return true;
    };
    let current = current.min(page_count - 1);
    let first = current.saturating_sub(SETTLE_PAGES);
    let last = (current + SETTLE_PAGES).min(page_count - 1);
    pages[first..=last]
        .iter()
        .any(|page| matches!(page, PageAnalysis::Unknown | PageAnalysis::Requested))
}

/// Keeps the previous crop when the new one is only a slight refinement of it
/// that the previous crop still contains, so that results arriving one by one
/// do not make the page jump.
pub(in crate::app) fn stabilise(
    previous: Option<CropKey>,
    new: Option<CropKey>,
) -> Option<CropKey> {
    let (Some(old), Some(fresh)) = (previous, new) else {
        return new;
    };
    let (o, n) = (old.rect(), fresh.rect());
    let contains = o[0] <= n[0] && o[1] <= n[1] && o[2] >= n[2] && o[3] >= n[3];
    let close = (0..4).all(|edge| (o[edge] - n[edge]).abs() <= STABLE_WITHIN);
    if contains && close {
        previous
    } else {
        new
    }
}

impl DdPdfApp {
    pub(in crate::app) fn margin_options(&self) -> MarginOptions {
        MarginOptions {
            mode: self.settings.smart_margin,
            padding: self.settings.content_padding.clamp(0.0, 0.2),
            fit_content_width: self.settings.fit_content_width,
            document_wide: self.settings.document_wide_margin,
            preserve_header_footer: self.settings.preserve_header_footer,
            manual: self.settings.manual_margins,
        }
    }

    /// Everything in the settings that decides the crops, as a comparable key.
    pub(in crate::app) fn margin_options_key(&self) -> [i32; 8] {
        let options = self.margin_options();
        [
            options.mode as i32,
            (options.padding * 1000.0) as i32,
            i32::from(options.fit_content_width),
            i32::from(options.document_wide),
            i32::from(options.preserve_header_footer),
            (options.manual[0] * 1000.0) as i32 * 1_000_000
                + (options.manual[1] * 1000.0) as i32 * 1_000,
            (options.manual[2] * 1000.0) as i32 * 1_000_000
                + (options.manual[3] * 1000.0) as i32 * 1_000,
            self.settings.layout as i32 * 4
                + i32::from(self.settings.manga_mode) * 2
                + i32::from(self.settings.facing_step_one),
        ]
    }

    /// Which edge of a page faces the gutter when it is shown next to another.
    fn gutter_side(&self, page_index: usize) -> Option<Gutter> {
        if !matches!(self.settings.layout, PageLayout::Facing | PageLayout::Book) {
            return None;
        }
        let pages = self.pages_for_row(self.row_for_page(page_index));
        if pages.len() != 2 {
            return None;
        }
        // `pages_for_row` already applies right-to-left reading order.
        if pages[0] == page_index {
            Some(Gutter::Right)
        } else {
            Some(Gutter::Left)
        }
    }

    /// The crop used for a page, or `None` to show it whole.
    pub(in crate::app) fn crop_for_page(&self, page_index: usize) -> Option<CropKey> {
        if self.margins.preview {
            return None;
        }
        let crop = self.computed_crop(page_index);
        self.focus_column(page_index, crop)
    }

    /// Whole page, then the left column, then the right one.
    pub(in crate::app) fn cycle_column_focus(&mut self) {
        let current = ColumnFocus::ALL
            .iter()
            .position(|focus| *focus == self.settings.column_focus)
            .unwrap_or(0);
        self.settings.column_focus = ColumnFocus::ALL[(current + 1) % ColumnFocus::ALL.len()];
        self.status = format!("Two-column pages: {}", self.settings.column_focus.label());
    }

    /// Whether the page is known to have two columns that can be shown one at a time.
    fn has_column_split(&self, page_index: usize) -> bool {
        self.document_path
            .as_ref()
            .and_then(|path| self.margins.index.get(path))
            .is_some_and(|index| {
                matches!(
                    index.pages.get(page_index),
                    Some(PageAnalysis::Known(bounds)) if bounds.split.is_some()
                )
            })
    }

    /// Reading a two-column page one column at a time: "next" goes from the
    /// left column to the right one, and only then to the next page, which
    /// begins with its left column (backwards the other way round). Returns
    /// whether the step was the move to the other column.
    pub(in crate::app) fn step_column(&mut self, forward: bool) -> bool {
        let focus = self.settings.column_focus;
        if focus == ColumnFocus::Off || self.settings.layout != PageLayout::Single {
            return false;
        }
        let split = self.has_column_split(self.page_index);
        match (focus, forward) {
            (ColumnFocus::Left, true) if split => self.settings.column_focus = ColumnFocus::Right,
            (ColumnFocus::Right, false) if split => self.settings.column_focus = ColumnFocus::Left,
            _ => {
                // Leaving the page: arrive at the first column going forwards,
                // at the last one going backwards.
                self.settings.column_focus = if forward {
                    ColumnFocus::Left
                } else {
                    ColumnFocus::Right
                };
                return false;
            }
        }
        // The other column starts at the top of the page.
        self.page_pan_offset = Vec2::ZERO;
        if self.settings.continuous {
            self.pending_scroll_to_page = Some(self.page_index);
        }
        self.status = format!("Two-column pages: {}", self.settings.column_focus.label());
        true
    }

    /// With a column in focus, a two-column page is cropped to that column.
    fn focus_column(&self, page_index: usize, crop: Option<CropKey>) -> Option<CropKey> {
        if self.settings.column_focus == ColumnFocus::Off {
            return crop;
        }
        let split = self
            .document_path
            .as_ref()
            .and_then(|path| self.margins.index.get(path))
            .and_then(|index| match index.pages.get(page_index) {
                Some(PageAnalysis::Known(bounds)) => bounds.split.map(|s| (s, bounds.column_top)),
                _ => None,
            });
        let Some((split, top)) = split else {
            return crop;
        };
        let [x0, y0, x1, y1] = crop.map_or([0.0, 0.0, 1.0, 1.0], CropKey::rect);
        // What spans both columns (a title) stays out of a single column's view.
        let y0 = y0.max(top);
        // A little of the gap stays, so text at the column edge is not touched.
        let rect = match self.settings.column_focus {
            ColumnFocus::Left => [x0, y0, split.min(x1), y1],
            _ => [split.max(x0), y0, x1, y1],
        };
        CropKey::from_rect(rect).or(crop)
    }

    /// The crop that Smart Margin would apply, whether or not the preview is showing.
    pub(in crate::app) fn computed_crop(&self, page_index: usize) -> Option<CropKey> {
        if self.settings.smart_margin == SmartMarginMode::Off {
            return None;
        }
        let path = self.document_path.as_ref()?;
        let options = self.margin_options();
        let index = self.margins.index.get(path);
        let version = index.map_or(0, |index| index.version);
        let options_key = self.margin_options_key();
        let mut cache = self.margins.cache.borrow_mut();
        if cache.key.as_ref() != Some(&(path.clone(), options_key)) {
            *cache = MarginCache {
                key: Some((path.clone(), options_key)),
                ..MarginCache::default()
            };
            self.margins
                .epoch
                .set(self.margins.epoch.get().wrapping_add(1));
        }
        if cache.version != version || cache.crops.is_empty() {
            cache.boxes =
                index.map_or_else(DocumentBoxes::default, |index| {
                    document_boxes(
                        index.pages.iter().enumerate().filter_map(
                            |(page, analysis)| match analysis {
                                PageAnalysis::Known(bounds) => Some((page, bounds)),
                                _ => None,
                            },
                        ),
                        &options,
                    )
                });
            cache.version = version;
        }
        if let Some((crop_version, crop)) = cache.crops.get(&page_index) {
            if *crop_version == version {
                return *crop;
            }
        }
        let own = index.and_then(|index| match index.pages.get(page_index) {
            Some(PageAnalysis::Known(bounds)) => Some(*bounds),
            _ => None,
        });
        let aspect = self
            .page_sizes
            .get(page_index)
            .filter(|_| {
                self.page_sizes_known
                    .get(page_index)
                    .copied()
                    .unwrap_or(false)
            })
            .map_or(1.0 / 1.42, |[width, height]| {
                width.max(1.0) / height.max(1.0)
            });
        let fresh = page_crop(
            &options,
            page_index,
            own.as_ref(),
            &cache.boxes,
            aspect,
            self.gutter_side(page_index),
        );
        let previous = cache.crops.get(&page_index).and_then(|(_, crop)| *crop);
        let chosen = stabilise(previous, fresh);
        if cache.crops.get(&page_index).map(|(_, crop)| *crop) != Some(chosen) {
            self.margins
                .epoch
                .set(self.margins.epoch.get().wrapping_add(1));
        }
        cache.crops.insert(page_index, (version, chosen));
        chosen
    }

    /// What to outline on the whole page while the margin preview is on.
    pub(in crate::app) fn preview_crop_rect(&self, page_index: usize) -> Option<[f32; 4]> {
        if !self.margins.preview {
            return None;
        }
        self.computed_crop(page_index).map(CropKey::rect)
    }

    /// Records the analysis of a page.
    pub(in crate::app) fn record_content_analysis(
        &mut self,
        page_index: usize,
        bounds: Option<ContentBounds>,
    ) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let page_count = self.page_count;
        let index = self.margins.index.entry(path).or_default();
        if index.pages.len() != page_count {
            index.pages.resize(page_count, PageAnalysis::Unknown);
        }
        if let Some(slot) = index.pages.get_mut(page_index) {
            *slot = bounds.map_or(PageAnalysis::Blank, PageAnalysis::Known);
            index.version += 1;
            index.unsaved = true;
        }
    }

    /// Takes the stored analysis of the document, if there is one, so that its
    /// pages are cropped without being analysed again.
    pub(in crate::app) fn restore_margin_analysis(&mut self) {
        let analysing = matches!(
            self.settings.smart_margin,
            SmartMarginMode::Auto | SmartMarginMode::Tight
        ) || self.settings.column_focus != ColumnFocus::Off;
        let Some(path) = self.document_path.clone() else {
            return;
        };
        if !analysing || self.page_count == 0 {
            return;
        }
        let page_count = self.page_count;
        let index = self.margins.index.entry(path.clone()).or_default();
        if std::mem::replace(&mut index.restored, true) {
            return;
        }
        if let Some(stored) = margin_store::load(&path, page_count) {
            let known =
                |page: &PageAnalysis| matches!(page, PageAnalysis::Known(_) | PageAnalysis::Blank);
            // Results already in memory (a reopened tab) are newer than the file.
            if index.pages.len() != page_count || !index.pages.iter().any(known) {
                index.pages = stored
                    .into_iter()
                    .map(|page| match page {
                        StoredPage::Known(bounds) => PageAnalysis::Known(bounds),
                        StoredPage::Blank => PageAnalysis::Blank,
                        StoredPage::Unknown => PageAnalysis::Unknown,
                    })
                    .collect();
                index.version += 1;
            }
        }
    }

    /// Asks the worker to analyse pages near the reading position first.
    pub(in crate::app) fn drive_content_analysis(&mut self) {
        let analysing = matches!(
            self.settings.smart_margin,
            SmartMarginMode::Auto | SmartMarginMode::Tight
        ) || self.settings.column_focus != ColumnFocus::Off;
        if !analysing || !self.document_ready || self.page_count == 0 {
            return;
        }
        let (Some(path), Some(worker)) = (self.document_path.clone(), self.worker.as_ref()) else {
            return;
        };
        let page_count = self.page_count;
        let current = self.page_index.min(page_count - 1);
        let generation = self.generation;
        let index = self.margins.index.entry(path.clone()).or_default();
        if index.pages.len() != page_count {
            index.pages.resize(page_count, PageAnalysis::Unknown);
        }
        let outstanding = index
            .pages
            .iter()
            .filter(|page| **page == PageAnalysis::Requested)
            .count();
        // Remember the results, but not for every single page that arrives.
        if index.unsaved && index.saved_at.is_none_or(|at| at.elapsed() >= SAVE_EVERY) {
            MarginState::flush(index, &path);
        }
        let mut budget =
            ANALYSES_PER_FRAME.min(MAX_OUTSTANDING_ANALYSES.saturating_sub(outstanding));
        // Outwards from the reading position: the page, the next, the previous, ...
        for distance in 0..page_count.min(ANALYSIS_WINDOW + 1) {
            if budget == 0 {
                break;
            }
            for page in [current + distance, current.wrapping_sub(distance)] {
                if budget == 0 || page >= page_count || (distance == 0 && page != current) {
                    continue;
                }
                if index.pages[page] != PageAnalysis::Unknown {
                    continue;
                }
                if worker.analyze_content(generation, page).is_err() {
                    // The background queue is full; try again next frame.
                    return;
                }
                index.pages[page] = PageAnalysis::Requested;
                budget -= 1;
            }
        }
    }

    /// True while the pages around the reading position are still being
    /// analysed. Bitmaps rendered now would be drawn for a crop that is about
    /// to change, then drawn again, and every upload costs memory until the
    /// graphics driver lets go of it. The wait is short and bounded.
    pub(in crate::app) fn margins_settling(&self) -> bool {
        let analysing = matches!(
            self.settings.smart_margin,
            SmartMarginMode::Auto | SmartMarginMode::Tight
        ) || self.settings.column_focus != ColumnFocus::Off;
        if !analysing || self.margins.preview || self.page_count == 0 {
            return false;
        }
        let Some(path) = self.document_path.as_ref() else {
            return false;
        };
        let pages = self
            .margins
            .index
            .get(path)
            .map(|index| index.pages.as_slice());
        if !first_pages_pending(pages, self.page_count, self.page_index) {
            return false;
        }
        let started = self.margins.settle_started.get().unwrap_or_else(|| {
            let now = Instant::now();
            self.margins.settle_started.set(Some(now));
            now
        });
        started.elapsed() < SETTLE_LIMIT
    }

    /// True while pages remain to be analysed (keeps the UI repainting).
    pub(in crate::app) fn content_analysis_in_progress(&self) -> bool {
        let analysing = matches!(
            self.settings.smart_margin,
            SmartMarginMode::Auto | SmartMarginMode::Tight
        );
        analysing
            && self
                .document_path
                .as_ref()
                .and_then(|path| self.margins.index.get(path))
                .is_some_and(|index| {
                    let current = self.page_index.min(self.page_count.saturating_sub(1));
                    let first = current.saturating_sub(ANALYSIS_WINDOW);
                    let last = (current + ANALYSIS_WINDOW).min(self.page_count.saturating_sub(1));
                    index.pages.len() != self.page_count
                        || index.pages[first..=last].iter().any(|page| {
                            matches!(page, PageAnalysis::Unknown | PageAnalysis::Requested)
                        })
                })
    }

    /// Keeps the reading position when the crops (and with them the row
    /// heights) change: the top page and the share of its row already scrolled.
    pub(in crate::app) fn keep_reading_position_after_crop_change(&mut self) {
        let epoch = self.margins.epoch();
        if epoch == self.applied_margin_epoch {
            return;
        }
        self.applied_margin_epoch = epoch;
        if !self.settings.continuous
            || self.last_continuous_row_stride <= 0.0
            || self.pending_tab_scroll_offset.is_some()
        {
            return;
        }
        let rows = self.last_continuous_scroll_offset.y / self.last_continuous_row_stride;
        let row = self.row_for_page(self.page_index) as f32;
        // Only meaningful when the remembered offset belongs to the current row.
        if (rows - row).abs() > 1.5 {
            return;
        }
        self.pending_tab_scroll_offset = Some(Vec2::new(self.last_continuous_scroll_offset.x, 0.0));
        self.pending_tab_scroll_fraction = Some((rows - rows.floor()).clamp(0.0, 1.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendering_waits_only_for_the_pages_around_the_reading_position() {
        let mut pages = vec![PageAnalysis::Unknown; 100];
        assert!(first_pages_pending(None, 100, 50), "nothing is known yet");
        assert!(
            first_pages_pending(Some(&pages[..10]), 100, 50),
            "stale index"
        );
        assert!(first_pages_pending(Some(&pages), 100, 50));
        for page in &mut pages[44..=56] {
            *page = PageAnalysis::Blank;
        }
        assert!(!first_pages_pending(Some(&pages), 100, 50));
        // Reading near the start only needs the pages that exist.
        for page in &mut pages[..=SETTLE_PAGES] {
            *page = PageAnalysis::Blank;
        }
        assert!(!first_pages_pending(Some(&pages), 100, 0));
        pages[3] = PageAnalysis::Requested;
        assert!(first_pages_pending(Some(&pages), 100, 0));
    }

    fn key(rect: [f32; 4]) -> Option<CropKey> {
        CropKey::from_rect(rect)
    }

    #[test]
    fn a_slight_refinement_inside_the_current_crop_changes_nothing() {
        let current = key([0.10, 0.10, 0.90, 0.90]);
        let tighter = key([0.11, 0.11, 0.89, 0.89]);
        assert_eq!(stabilise(current, tighter), current);
    }

    #[test]
    fn growth_or_a_big_change_replaces_the_crop() {
        let current = key([0.10, 0.10, 0.90, 0.90]);
        // Content now reaches beyond the current crop: it must grow.
        assert_eq!(
            stabilise(current, key([0.05, 0.10, 0.90, 0.90])),
            key([0.05, 0.10, 0.90, 0.90])
        );
        // A large tightening is a real change.
        assert_eq!(
            stabilise(current, key([0.25, 0.10, 0.90, 0.90])),
            key([0.25, 0.10, 0.90, 0.90])
        );
        // From nothing, or to nothing, there is nothing to keep.
        assert_eq!(stabilise(None, current), current);
        assert_eq!(stabilise(current, None), None);
    }
}
