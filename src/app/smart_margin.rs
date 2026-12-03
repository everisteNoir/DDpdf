//! Smart Margin: choosing the part of each page that is shown.
//!
//! Everything here works on fractions of the page (as displayed with its own
//! `/Rotate`, top-left origin) and never touches the PDF. The rules are
//! conservative on purpose:
//!
//! * A page is never cropped inside its own content: the crop of a page is
//!   the union of the document-wide box and the page's own content box.
//! * Padding is added around the content, and at most [`MAX_CROP`] of any
//!   side is removed.
//! * Pages that look blank or nearly so are not trusted: they use the
//!   document-wide box, or no crop at all.
//! * In book layouts the margin on the gutter side is only half removed.

use crate::pdf::{ContentBounds, CropKey};
use crate::settings::SmartMarginMode;

/// The most that may be cut from one side of a page.
pub const MAX_CROP: f32 = 0.35;
/// Crops are snapped outwards to this grid, so that analysis noise does not
/// change the crop (and with it every cache key) from one refinement to the next.
const SNAP: f32 = 0.005;
/// Pages with less ink than this (share of the analysed raster) are not
/// trusted to describe the document's margins.
const TRUSTED_INK: f32 = 0.004;
/// A content box smaller than this share of the page is not trusted either.
const TRUSTED_AREA: f32 = 0.08;
/// Edges of the document-wide box are these percentiles of the pages' edges.
const EDGE_PERCENTILE: f32 = 0.05;
/// Pages that must have been analysed before a document-wide box is used.
const MIN_PAGES_FOR_DOCUMENT_BOX: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarginOptions {
    pub mode: SmartMarginMode,
    /// Space kept around the content, as a share of the content's width.
    pub padding: f32,
    /// `false` crops only the top and bottom margins.
    pub fit_content_width: bool,
    /// Use one box for the whole document (with per-page growth), not each page's own.
    pub document_wide: bool,
    /// `true`: header, footer and page number count as content.
    pub preserve_header_footer: bool,
    /// Manual mode: margins to remove as shares of the page: left, top, right, bottom.
    pub manual: [f32; 4],
}

impl Default for MarginOptions {
    fn default() -> Self {
        Self {
            mode: SmartMarginMode::Off,
            padding: 0.02,
            fit_content_width: true,
            document_wide: true,
            preserve_header_footer: true,
            manual: [0.0; 4],
        }
    }
}

/// Which edge of a page faces the gutter of a two-page spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gutter {
    Left,
    Right,
}

/// The document-wide content boxes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DocumentBoxes {
    /// Pages of both parities together (single page and continuous views).
    pub all: Option<[f32; 4]>,
    /// Pages 0, 2, 4, ... and pages 1, 3, 5, ... separately (spreads).
    pub even: Option<[f32; 4]>,
    pub odd: Option<[f32; 4]>,
}

/// The box used from one page's analysis, honouring the header/footer option.
fn used_box(bounds: &ContentBounds, preserve_header_footer: bool) -> [f32; 4] {
    if preserve_header_footer {
        bounds.rect
    } else {
        bounds.body
    }
}

fn trusted(bounds: &ContentBounds, used: [f32; 4]) -> bool {
    let area = (used[2] - used[0]) * (used[3] - used[1]);
    bounds.ink >= TRUSTED_INK && area >= TRUSTED_AREA
}

fn percentile(values: &mut [f32], fraction: f32) -> f32 {
    values.sort_by(f32::total_cmp);
    values[(((values.len() - 1) as f32) * fraction).round() as usize]
}

/// An outward-leaning box over `boxes`: the low percentile of the left and
/// top edges and the high percentile of the right and bottom edges.
fn outer_box(boxes: &[[f32; 4]]) -> Option<[f32; 4]> {
    if boxes.len() < MIN_PAGES_FOR_DOCUMENT_BOX {
        return None;
    }
    let edge = |index: usize, fraction: f32| {
        let mut values: Vec<f32> = boxes.iter().map(|rect| rect[index]).collect();
        percentile(&mut values, fraction)
    };
    Some([
        edge(0, EDGE_PERCENTILE),
        edge(1, EDGE_PERCENTILE),
        edge(2, 1.0 - EDGE_PERCENTILE),
        edge(3, 1.0 - EDGE_PERCENTILE),
    ])
}

/// The document-wide boxes from the analysed pages (`(page index, bounds)`).
pub fn document_boxes<'a>(
    pages: impl Iterator<Item = (usize, &'a ContentBounds)>,
    options: &MarginOptions,
) -> DocumentBoxes {
    let mut all = Vec::new();
    let mut even = Vec::new();
    let mut odd = Vec::new();
    let mut untrusted = Vec::new();
    for (index, bounds) in pages {
        let used = used_box(bounds, options.preserve_header_footer);
        if trusted(bounds, used) {
            all.push(used);
            if index.is_multiple_of(2) {
                even.push(used);
            } else {
                odd.push(used);
            }
        } else {
            untrusted.push(used);
        }
    }
    // A document of nothing but sparse pages still gets a box.
    if all.is_empty() {
        all = untrusted;
    }
    DocumentBoxes {
        all: outer_box(&all),
        even: outer_box(&even),
        odd: outer_box(&odd),
    }
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// Pads a box, then limits how much of each side may be cut.
fn pad_and_limit(rect: [f32; 4], padding: f32, page_aspect: f32) -> [f32; 4] {
    let pad_x = (rect[2] - rect[0]) * padding;
    // The same physical padding vertically: a share of the height is a share
    // of the width times width/height.
    let pad_y = pad_x * page_aspect;
    [
        (rect[0] - pad_x).clamp(0.0, MAX_CROP),
        (rect[1] - pad_y).clamp(0.0, MAX_CROP),
        (rect[2] + pad_x).clamp(1.0 - MAX_CROP, 1.0),
        (rect[3] + pad_y).clamp(1.0 - MAX_CROP, 1.0),
    ]
}

/// Rounds a crop outwards to the snapping grid.
fn snap_outward(rect: [f32; 4]) -> [f32; 4] {
    [
        (rect[0] / SNAP).floor() * SNAP,
        (rect[1] / SNAP).floor() * SNAP,
        ((rect[2] / SNAP).ceil() * SNAP).min(1.0),
        ((rect[3] / SNAP).ceil() * SNAP).min(1.0),
    ]
}

/// The crop of one page, or `None` to show the whole page.
///
/// * `page` is the page's own analysis, if it has been analysed.
/// * `boxes` are the document-wide boxes.
/// * `page_aspect` is the page's width over its height.
/// * `gutter` is the edge facing the gutter in spread layouts.
pub fn page_crop(
    options: &MarginOptions,
    page_index: usize,
    page: Option<&ContentBounds>,
    boxes: &DocumentBoxes,
    page_aspect: f32,
    gutter: Option<Gutter>,
) -> Option<CropKey> {
    let rect = match options.mode {
        SmartMarginMode::Off => return None,
        SmartMarginMode::Manual => {
            let [left, top, right, bottom] =
                options.manual.map(|margin| margin.clamp(0.0, MAX_CROP));
            [left, top, 1.0 - right, 1.0 - bottom]
        }
        SmartMarginMode::Auto | SmartMarginMode::Tight => {
            let own = page.and_then(|bounds| {
                let used = used_box(bounds, options.preserve_header_footer);
                trusted(bounds, used).then_some(used)
            });
            // In spreads the two parities have different inner margins.
            let document = if gutter.is_some() {
                let parity = if page_index.is_multiple_of(2) {
                    boxes.even
                } else {
                    boxes.odd
                };
                parity.or(boxes.all)
            } else {
                boxes.all
            };
            let content = match (options.document_wide, document, own) {
                (true, Some(document), Some(own)) => union(document, own),
                (true, Some(document), None) => document,
                (_, None, Some(own)) | (false, _, Some(own)) => own,
                // Nothing trustworthy is known yet.
                _ => return None,
            };
            let padding = if options.mode == SmartMarginMode::Tight {
                options.padding * 0.4
            } else {
                options.padding
            };
            let mut rect = pad_and_limit(content, padding, page_aspect);
            if let Some(gutter) = gutter {
                // Keep half of the blank margin on the gutter side.
                match gutter {
                    Gutter::Left => rect[0] /= 2.0,
                    Gutter::Right => rect[2] = 1.0 - (1.0 - rect[2]) / 2.0,
                }
            }
            rect
        }
    };
    let mut rect = snap_outward(rect);
    if !options.fit_content_width {
        rect[0] = 0.0;
        rect[2] = 1.0;
    }
    CropKey::from_rect(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(rect: [f32; 4]) -> ContentBounds {
        ContentBounds {
            rect,
            body: rect,
            ink: 0.05,
            columns: 1,
            split: None,
            bands: [crate::pdf::Band::default(); crate::pdf::MAX_BANDS],
            band_count: 0,
        }
    }

    fn options(mode: SmartMarginMode) -> MarginOptions {
        MarginOptions {
            mode,
            ..MarginOptions::default()
        }
    }

    fn crop(
        options: &MarginOptions,
        page_index: usize,
        page: Option<&ContentBounds>,
        boxes: &DocumentBoxes,
        gutter: Option<Gutter>,
    ) -> Option<[f32; 4]> {
        page_crop(options, page_index, page, boxes, 0.75, gutter).map(CropKey::rect)
    }

    /// Twelve pages of body text between 12% and 88% of the page, one with a figure.
    fn typical_pages() -> Vec<ContentBounds> {
        (0..12)
            .map(|index| {
                if index == 5 {
                    bounds([0.05, 0.10, 0.95, 0.90])
                } else {
                    bounds([0.12, 0.10, 0.88, 0.90])
                }
            })
            .collect()
    }

    fn boxes_of(pages: &[ContentBounds], options: &MarginOptions) -> DocumentBoxes {
        document_boxes(pages.iter().enumerate(), options)
    }

    #[test]
    fn off_never_crops_and_manual_ignores_the_analysis() {
        let pages = typical_pages();
        let off = options(SmartMarginMode::Off);
        assert_eq!(
            crop(&off, 0, Some(&pages[0]), &boxes_of(&pages, &off), None),
            None
        );
        let mut manual = options(SmartMarginMode::Manual);
        manual.manual = [0.10, 0.05, 0.10, 0.05];
        let rect = crop(&manual, 0, None, &DocumentBoxes::default(), None).expect("manual crop");
        assert!(rect[0] >= 0.095 && rect[1] >= 0.045 && rect[2] <= 0.905 && rect[3] <= 0.955);
        assert!((rect[0] - 0.10).abs() <= SNAP && (rect[3] - 0.95).abs() <= SNAP);
    }

    #[test]
    fn auto_keeps_all_content_and_the_padding() {
        let pages = typical_pages();
        let auto = options(SmartMarginMode::Auto);
        let boxes = boxes_of(&pages, &auto);
        let rect = crop(&auto, 0, Some(&pages[0]), &boxes, None).expect("crop");
        // The content (0.12..0.88) lies inside the crop, with some air around it.
        assert!(
            rect[0] < 0.12 && rect[2] > 0.88 && rect[1] < 0.10 && rect[3] > 0.90,
            "{rect:?}"
        );
        assert!(rect[0] > 0.08 && rect[2] < 0.92, "{rect:?}");
    }

    #[test]
    fn a_page_that_sticks_out_grows_its_own_crop_but_not_the_others() {
        let pages = typical_pages();
        let auto = options(SmartMarginMode::Auto);
        let boxes = boxes_of(&pages, &auto);
        let wide = crop(&auto, 5, Some(&pages[5]), &boxes, None).expect("crop");
        let normal = crop(&auto, 4, Some(&pages[4]), &boxes, None).expect("crop");
        // The figure page is not cut inside its content ...
        assert!(wide[0] <= 0.05 && wide[2] >= 0.95, "{wide:?}");
        // ... and a one-page outlier does not widen every other page.
        assert!(normal[0] > 0.07 && normal[2] < 0.93, "{normal:?}");
    }

    #[test]
    fn tight_removes_more_than_auto() {
        let pages = typical_pages();
        let auto = options(SmartMarginMode::Auto);
        let tight = options(SmartMarginMode::Tight);
        let boxes = boxes_of(&pages, &auto);
        let a = crop(&auto, 0, Some(&pages[0]), &boxes, None).unwrap();
        let t = crop(&tight, 0, Some(&pages[0]), &boxes, None).unwrap();
        assert!(
            t[0] >= a[0] && t[2] <= a[2] && (t[0] > a[0] || t[2] < a[2]),
            "{a:?} {t:?}"
        );
    }

    #[test]
    fn until_enough_pages_are_known_nothing_is_cropped_in_document_wide_mode() {
        let auto = options(SmartMarginMode::Auto);
        let two = [bounds([0.2, 0.2, 0.8, 0.8]), bounds([0.2, 0.2, 0.8, 0.8])];
        let boxes = boxes_of(&two, &auto);
        assert_eq!(boxes.all, None);
        // With only its own analysis a page may still be cropped to itself.
        assert!(crop(&auto, 0, Some(&two[0]), &boxes, None).is_some());
        // With nothing at all it is not.
        assert_eq!(crop(&auto, 0, None, &boxes, None), None);
    }

    #[test]
    fn nearly_blank_pages_do_not_define_or_receive_their_own_crop() {
        let mut pages = typical_pages();
        pages[3] = ContentBounds {
            rect: [0.45, 0.45, 0.55, 0.50],
            body: [0.45, 0.45, 0.55, 0.50],
            ink: 0.0005,
            columns: 1,
            split: None,
            bands: [crate::pdf::Band::default(); crate::pdf::MAX_BANDS],
            band_count: 0,
        };
        let auto = options(SmartMarginMode::Auto);
        let boxes = boxes_of(&pages, &auto);
        // The sparse page uses the document-wide crop rather than a tiny one.
        let rect = crop(&auto, 3, Some(&pages[3]), &boxes, None).expect("crop");
        assert!(rect[0] < 0.12 && rect[2] > 0.88, "{rect:?}");
    }

    #[test]
    fn header_and_footer_are_kept_unless_the_option_is_cleared() {
        let page = |rect, body| ContentBounds {
            rect,
            body,
            ink: 0.05,
            columns: 1,
            split: None,
            bands: [crate::pdf::Band::default(); crate::pdf::MAX_BANDS],
            band_count: 0,
        };
        let pages: Vec<ContentBounds> = (0..8)
            .map(|_| page([0.1, 0.03, 0.9, 0.97], [0.1, 0.12, 0.9, 0.88]))
            .collect();
        let mut keep = options(SmartMarginMode::Auto);
        keep.preserve_header_footer = true;
        let mut drop = keep;
        drop.preserve_header_footer = false;
        let kept = crop(&keep, 0, Some(&pages[0]), &boxes_of(&pages, &keep), None).unwrap();
        let trimmed = crop(&drop, 0, Some(&pages[0]), &boxes_of(&pages, &drop), None).unwrap();
        assert!(kept[1] < 0.03 && kept[3] > 0.97, "{kept:?}");
        assert!(trimmed[1] > 0.08 && trimmed[3] < 0.92, "{trimmed:?}");
    }

    #[test]
    fn without_fit_content_width_only_the_vertical_margins_go() {
        let pages = typical_pages();
        let mut auto = options(SmartMarginMode::Auto);
        auto.fit_content_width = false;
        let rect = crop(&auto, 0, Some(&pages[0]), &boxes_of(&pages, &auto), None).unwrap();
        assert_eq!((rect[0], rect[2]), (0.0, 1.0));
        assert!(rect[1] > 0.0 || rect[3] < 1.0);
    }

    #[test]
    fn spreads_use_each_parity_and_keep_half_the_gutter_margin() {
        // Odd pages have a wide left margin, even pages a wide right margin.
        let pages: Vec<ContentBounds> = (0..12)
            .map(|index| {
                if index % 2 == 0 {
                    bounds([0.08, 0.1, 0.78, 0.9])
                } else {
                    bounds([0.22, 0.1, 0.92, 0.9])
                }
            })
            .collect();
        let auto = options(SmartMarginMode::Auto);
        let boxes = boxes_of(&pages, &auto);
        // An even page sits on the left of a spread: its gutter is its right edge.
        let even = crop(&auto, 4, Some(&pages[4]), &boxes, Some(Gutter::Right)).unwrap();
        // 22% blank on the right: at most half of it may be removed.
        assert!(even[2] >= 0.89, "{even:?}");
        assert!(even[0] > 0.04 && even[0] < 0.08, "{even:?}");
        let odd = crop(&auto, 5, Some(&pages[5]), &boxes, Some(Gutter::Left)).unwrap();
        assert!(odd[0] <= 0.11 && odd[2] < 0.96, "{odd:?}");
        // In a single column of pages the two parities are merged.
        let single = crop(&auto, 4, Some(&pages[4]), &boxes, None).unwrap();
        assert!(single[0] < 0.1 && single[2] > 0.9, "{single:?}");
    }

    #[test]
    fn no_side_loses_more_than_the_limit() {
        // Content in a small central box.
        let pages: Vec<ContentBounds> = (0..8).map(|_| bounds([0.45, 0.45, 0.55, 0.55])).collect();
        let auto = options(SmartMarginMode::Auto);
        let rect = crop(&auto, 0, Some(&pages[0]), &boxes_of(&pages, &auto), None).unwrap();
        assert!(rect[0] <= MAX_CROP + SNAP && rect[1] <= MAX_CROP + SNAP);
        assert!(rect[2] >= 1.0 - MAX_CROP - SNAP && rect[3] >= 1.0 - MAX_CROP - SNAP);
    }

    #[test]
    fn crops_are_snapped_outward_so_small_changes_keep_the_same_key() {
        let auto = options(SmartMarginMode::Auto);
        let a: Vec<ContentBounds> = (0..8)
            .map(|_| bounds([0.1260, 0.1002, 0.8740, 0.8999]))
            .collect();
        let b: Vec<ContentBounds> = (0..8)
            .map(|_| bounds([0.1268, 0.1009, 0.8732, 0.8991]))
            .collect();
        let ka = page_crop(&auto, 0, Some(&a[0]), &boxes_of(&a, &auto), 0.75, None);
        let kb = page_crop(&auto, 0, Some(&b[0]), &boxes_of(&b, &auto), 0.75, None);
        assert_eq!(ka, kb);
    }

    #[test]
    fn a_crop_that_would_cover_the_whole_page_is_no_crop() {
        let pages: Vec<ContentBounds> = (0..8).map(|_| bounds([0.0, 0.0, 1.0, 1.0])).collect();
        let auto = options(SmartMarginMode::Auto);
        assert_eq!(
            crop(&auto, 0, Some(&pages[0]), &boxes_of(&pages, &auto), None),
            None
        );
    }
}
