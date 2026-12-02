//! Page geometry: rows, aspect ratios, rotation and coordinate transforms.

use crate::app::*;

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
        if self.effective_rotation_for_size(width, height) % 2 == 1 {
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

    pub(in crate::app) fn max_page_height_ratio(&self) -> f32 {
        self.page_sizes
            .iter()
            .zip(self.page_sizes_known.iter())
            .filter_map(|(size, known)| known.then_some(size))
            .map(|[width, height]| {
                let rotation = self.effective_rotation_for_size(*width, *height);
                if rotation.is_multiple_of(2) {
                    height.max(1.0) / width.max(1.0)
                } else {
                    width.max(1.0) / height.max(1.0)
                }
            })
            .fold(1.42_f32, f32::max)
            .clamp(0.2, 8.0)
    }

    pub(in crate::app) fn transform_pdf_bounds(
        &self,
        page_index: usize,
        bounds: [f32; 4],
    ) -> [f32; 4] {
        let rotation = self.effective_rotation_for_page(page_index);
        let [x0, y0, x1, y1] = bounds;
        let mut points = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        for point in &mut points {
            let (x, y) = *point;
            let (mut x, y) = match rotation % 4 {
                1 => (1.0 - y, x),
                2 => (1.0 - x, 1.0 - y),
                3 => (y, 1.0 - x),
                _ => (x, y),
            };
            // PDFium's render config applies rotation first and horizontal flip second.
            if self.settings.mirror_pages {
                x = 1.0 - x;
            }
            *point = (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0));
        }
        let min_x = points.iter().map(|point| point.0).fold(1.0_f32, f32::min);
        let max_x = points.iter().map(|point| point.0).fold(0.0_f32, f32::max);
        let min_y = points.iter().map(|point| point.1).fold(1.0_f32, f32::min);
        let max_y = points.iter().map(|point| point.1).fold(0.0_f32, f32::max);
        [min_x, min_y, max_x, max_y]
    }

    pub(in crate::app) fn display_rect_to_pdf_rect(
        &self,
        page_index: usize,
        bounds: [f32; 4],
    ) -> [f32; 4] {
        let rotation = self.effective_rotation_for_page(page_index);
        let [x0, y0, x1, y1] = bounds;
        let corners = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)];
        let mut transformed = Vec::with_capacity(4);
        for (mut x, mut y) in corners {
            // Inverse of the render transform: undo the final horizontal mirror,
            // then undo the page rotation.
            if self.settings.mirror_pages {
                x = 1.0 - x;
            }
            match rotation % 4 {
                1 => (x, y) = (y, 1.0 - x),
                2 => (x, y) = (1.0 - x, 1.0 - y),
                3 => (x, y) = (1.0 - y, x),
                _ => {}
            }
            transformed.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
        }
        let min_x = transformed
            .iter()
            .map(|point| point.0)
            .fold(1.0_f32, f32::min);
        let max_x = transformed
            .iter()
            .map(|point| point.0)
            .fold(0.0_f32, f32::max);
        let min_y = transformed
            .iter()
            .map(|point| point.1)
            .fold(1.0_f32, f32::min);
        let max_y = transformed
            .iter()
            .map(|point| point.1)
            .fold(0.0_f32, f32::max);
        [min_x, min_y, max_x, max_y]
    }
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
