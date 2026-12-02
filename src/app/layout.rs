//! Page geometry: rows, aspect ratios, rotation and coordinate transforms.

use crate::app::*;

/// What the row height depends on; see `update_page_height_ratio`.
pub(in crate::app) type PageHeightSignature = (usize, usize, u64, bool, [i32; 8], u8, u8, bool);

impl DdPdfApp {
    pub(in crate::app) fn page_row_count(&self) -> usize {
        match self.settings.layout {
            PageLayout::Single => self.page_count,
            PageLayout::Facing if self.settings.facing_step_one => self.page_count,
            PageLayout::Facing => self.page_count.div_ceil(2),
            PageLayout::Book if self.settings.facing_step_one => self.page_count,
            PageLayout::Book => {
                if self.page_count == 0 {
                    0
                } else {
                    1 + self.page_count.saturating_sub(1).div_ceil(2)
                }
            }
        }
    }

    pub(in crate::app) fn pages_for_row(&self, row: usize) -> Vec<usize> {
        let mut pages = match self.settings.layout {
            PageLayout::Single => vec![row],
            PageLayout::Facing if self.settings.facing_step_one => {
                (row..(row + 2).min(self.page_count)).collect()
            }
            PageLayout::Facing => {
                let first = row * 2;
                (first..(first + 2).min(self.page_count)).collect()
            }
            PageLayout::Book if self.settings.facing_step_one => {
                (row..(row + 2).min(self.page_count)).collect()
            }
            PageLayout::Book if row == 0 => vec![0],
            PageLayout::Book => {
                let first = 1 + (row - 1) * 2;
                (first..(first + 2).min(self.page_count)).collect()
            }
        };
        if self.settings.manga_mode && pages.len() == 2 {
            pages.reverse();
        }
        pages
    }

    pub(in crate::app) fn row_for_page(&self, page_index: usize) -> usize {
        match self.settings.layout {
            PageLayout::Single => page_index,
            PageLayout::Facing if self.settings.facing_step_one => page_index,
            PageLayout::Facing => page_index / 2,
            PageLayout::Book if self.settings.facing_step_one => page_index,
            PageLayout::Book if page_index == 0 => 0,
            PageLayout::Book => 1 + (page_index - 1) / 2,
        }
    }

    pub(in crate::app) fn page_aspect_ratio(&self, page_index: usize) -> f32 {
        if !self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false)
        {
            return 1.0 / 1.42;
        }
        let Some([width, height]) = self.page_sizes.get(page_index).copied() else {
            return 1.0 / 1.42;
        };
        let mut width = width.max(1.0);
        let mut height = height.max(1.0);
        let rotation = self.effective_rotation_for_size(width, height);
        // Only the cropped part of the page is shown.
        let [x0, y0, x1, y1] = self
            .crop_for_page(page_index)
            .map_or([0.0, 0.0, 1.0, 1.0], CropKey::rect);
        width *= x1 - x0;
        height *= y1 - y0;
        if rotation % 2 == 1 {
            std::mem::swap(&mut width, &mut height);
        }
        (width / height).clamp(0.1, 5.0)
    }

    pub(in crate::app) fn effective_rotation_for_size(&self, width: f32, height: f32) -> u8 {
        let wide_page_quarter_turn = self.settings.auto_rotate_wide_pages && width > height * 1.08;
        (self.settings.rotation_quarters + u8::from(wide_page_quarter_turn)) % 4
    }

    pub(in crate::app) fn effective_rotation_for_page(&self, page_index: usize) -> u8 {
        if !self
            .page_sizes_known
            .get(page_index)
            .copied()
            .unwrap_or(false)
        {
            return self.settings.rotation_quarters % 4;
        }
        self.page_sizes
            .get(page_index)
            .map(|[width, height]| self.effective_rotation_for_size(*width, *height))
            .unwrap_or(self.settings.rotation_quarters % 4)
    }

    /// The height of a page row, as a multiple of the page width, as worked out
    /// for this frame by [`Self::update_page_height_ratio`].
    pub(in crate::app) fn max_page_height_ratio(&self) -> f32 {
        self.page_height_ratio
    }

    /// Works out the row height once a frame. It follows the tall end of the
    /// pages that are known, but not the single tallest: a fold-out page in a
    /// book must not leave a gap under every other page, so it is the 90th
    /// percentile, and a page taller than that is shrunk to fit its row.
    /// Without a known page the usual page shape is assumed.
    pub(in crate::app) fn update_page_height_ratio(&mut self) {
        // Looking at every page costs more than a frame should for a long book,
        // so it is done again only when something that sets a page's shape has
        // changed: the pages known, the crops, the rotation.
        if self.page_height_signature == Some(self.page_height_signature_now()) {
            return;
        }
        let ratios = self
            .page_sizes
            .iter()
            .zip(self.page_sizes_known.iter())
            .enumerate()
            .filter(|(_, (_, known))| **known)
            .map(|(index, ([width, height], _))| {
                let rotation = self.effective_rotation_for_size(*width, *height);
                let [x0, y0, x1, y1] = self
                    .crop_for_page(index)
                    .map_or([0.0, 0.0, 1.0, 1.0], CropKey::rect);
                let (width, height) = (width.max(1.0) * (x1 - x0), height.max(1.0) * (y1 - y0));
                if rotation.is_multiple_of(2) {
                    height / width
                } else {
                    width / height
                }
            });
        self.page_height_ratio = tall_end_ratio(ratios);
        // Working the ratio out can itself settle a crop, so the signature is
        // taken after it.
        self.page_height_signature = Some(self.page_height_signature_now());
    }

    fn page_height_signature_now(&self) -> PageHeightSignature {
        (
            self.page_sizes_known.iter().filter(|known| **known).count(),
            self.page_sizes.len(),
            self.margins.epoch(),
            self.margins.preview,
            self.margin_options_key(),
            self.settings.column_focus as u8,
            self.settings.rotation_quarters,
            self.settings.auto_rotate_wide_pages,
        )
    }

    /// Maps a box in page coordinates (fractions of the page, as links, text and
    /// search hits use) to coordinates in the shown image: rotated, mirrored and
    /// relative to the Smart Margin crop, so highlights and links line up.
    pub(in crate::app) fn transform_pdf_bounds(
        &self,
        page_index: usize,
        bounds: [f32; 4],
    ) -> [f32; 4] {
        crate::pdf::geometry::to_view(
            self.effective_rotation_for_page(page_index),
            self.settings.mirror_pages,
            self.crop_for_page(page_index).map(CropKey::rect),
            bounds,
        )
    }

    /// Inverse of [`Self::transform_pdf_bounds`]: a box in the shown image
    /// (for example a text selection) back to page coordinates.
    pub(in crate::app) fn display_rect_to_pdf_rect(
        &self,
        page_index: usize,
        bounds: [f32; 4],
    ) -> [f32; 4] {
        crate::pdf::geometry::from_view(
            self.effective_rotation_for_page(page_index),
            self.settings.mirror_pages,
            self.crop_for_page(page_index).map(CropKey::rect),
            bounds,
        )
    }
}

/// The 90th percentile of the page height ratios (so a few tall pages do not
/// set the row height), or the usual page shape when there are none.
fn tall_end_ratio(ratios: impl Iterator<Item = f32>) -> f32 {
    const BUCKET: f32 = 0.01;
    const BUCKETS: usize = 800;
    let mut counts = vec![0_u32; BUCKETS + 1];
    let mut known = 0_u32;
    for ratio in ratios {
        let bucket = ((ratio.clamp(0.2, 8.0) / BUCKET).ceil() as usize).min(BUCKETS);
        counts[bucket] += 1;
        known += 1;
    }
    if known == 0 {
        return 1.42;
    }
    // The bucket holding the percentile, by its upper edge so that the page fits.
    let wanted = (known * 9).div_ceil(10);
    let mut seen = 0;
    let bucket = counts
        .iter()
        .position(|count| {
            seen += count;
            seen >= wanted
        })
        .unwrap_or(BUCKETS);
    (bucket as f32 * BUCKET).clamp(0.2, 8.0)
}

/// Keep the document point under the mouse at the same screen position while zooming.
/// The vertical transform preserves the row and the point within it; horizontal
/// centering margins are accounted for separately when a page fits the viewport.
#[allow(clippy::too_many_arguments)]
pub(in crate::app) fn zoom_anchor_scroll_offset_at_pointer(
    old_offset: Vec2,
    old_row_stride: f32,
    new_row_stride: f32,
    old_slot_width: f32,
    new_slot_width: f32,
    pointer: Vec2,
    content_origin: Vec2,
    viewport_width: f32,
    old_content_width: f32,
    new_content_width: f32,
) -> Vec2 {
    let values = [
        old_row_stride,
        new_row_stride,
        old_slot_width,
        new_slot_width,
        viewport_width,
        old_content_width,
        new_content_width,
        pointer.x,
        pointer.y,
        content_origin.x,
        content_origin.y,
    ];
    if values.iter().any(|value| !value.is_finite())
        || old_row_stride <= 0.0
        || new_row_stride <= 0.0
        || old_slot_width <= 0.0
        || new_slot_width <= 0.0
        || viewport_width <= 0.0
    {
        return old_offset;
    }

    let page_scale = new_slot_width / old_slot_width;

    let old_horizontal_origin =
        content_origin.x + ((viewport_width - old_content_width).max(0.0)) * 0.5;
    let new_horizontal_origin =
        content_origin.x + ((viewport_width - new_content_width).max(0.0)) * 0.5;
    let old_document_x = (old_offset.x + pointer.x - old_horizontal_origin).max(0.0);
    let new_document_x = new_horizontal_origin + old_document_x * page_scale;
    let new_offset_x = (new_document_x - pointer.x).max(0.0);

    let old_document_y = (old_offset.y + pointer.y - content_origin.y).max(0.0);
    let row_index = (old_document_y / old_row_stride).floor();
    let within_row = old_document_y - row_index * old_row_stride;
    let new_document_y = content_origin.y + row_index * new_row_stride + within_row * page_scale;
    let new_offset_y = (new_document_y - pointer.y).max(0.0);

    Vec2::new(new_offset_x, new_offset_y)
}

/// Rebuild a continuous-view scroll position from its logical page row and
/// normalized offset inside that row. This remains stable when zoom/window size
/// changes the row stride between sessions or tab activations.
pub(in crate::app) fn restored_continuous_scroll_offset(
    horizontal_offset: f32,
    row_index: usize,
    row_stride: f32,
    row_fraction: f32,
) -> Vec2 {
    if !row_stride.is_finite() || row_stride <= 0.0 {
        return Vec2::new(horizontal_offset.max(0.0), 0.0);
    }
    let vertical_offset = row_index as f32 * row_stride + row_fraction.clamp(0.0, 1.0) * row_stride;
    Vec2::new(horizontal_offset.max(0.0), vertical_offset.max(0.0))
}

/// Translate a pointer drag into a ScrollArea offset. The document follows the
/// pointer, so its offset changes in the opposite direction and never goes negative.
pub(in crate::app) fn scroll_offset_after_hand_drag(
    current_offset: Vec2,
    pointer_delta: Vec2,
) -> Vec2 {
    Vec2::new(
        (current_offset.x - pointer_delta.x).max(0.0),
        (current_offset.y - pointer_delta.y).max(0.0),
    )
}

#[cfg(test)]
mod tests {
    use super::tall_end_ratio;

    #[test]
    fn a_few_tall_pages_do_not_set_the_row_height() {
        let mut ratios = vec![1.30_f32; 95];
        ratios.extend([2.4; 5]);
        let ratio = tall_end_ratio(ratios.into_iter());
        assert!((1.29..=1.32).contains(&ratio), "{ratio}");
    }

    #[test]
    fn square_and_landscape_pages_get_rows_that_fit_them() {
        // The old floor of 1.42 would have left a third of every row empty.
        let ratio = tall_end_ratio(std::iter::repeat_n(1.0_f32, 20));
        assert!((0.99..=1.02).contains(&ratio), "{ratio}");
        let ratio = tall_end_ratio(std::iter::repeat_n(0.7_f32, 20));
        assert!((0.69..=0.72).contains(&ratio), "{ratio}");
    }

    #[test]
    fn mixed_pages_use_the_taller_shape_and_nothing_known_the_usual_one() {
        let ratios = [0.7_f32, 1.4].into_iter().cycle().take(40);
        assert!(tall_end_ratio(ratios) >= 1.4);
        assert!((tall_end_ratio(std::iter::empty()) - 1.42).abs() < f32::EPSILON);
    }
}
