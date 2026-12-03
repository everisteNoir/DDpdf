//! Page, tile and thumbnail texture caches and the render requests that fill them.

use crate::app::*;

/// Keys of bitmaps that are on screen (or prefetched for the next row).
#[derive(Debug, Default)]
pub(in crate::app) struct OnScreen {
    pub(in crate::app) textures: HashSet<TextureKey>,
    pub(in crate::app) tiles: HashSet<TileTextureKey>,
}

/// Removes the oldest entry that `protected` does not cover. Returns `false`
/// when every remaining entry is protected, so callers may exceed a limit
/// rather than evict something that is on screen.
pub(in crate::app) fn evict_oldest_unprotected<K: Eq + std::hash::Hash + Clone>(
    cache: &mut HashMap<K, TextureHandle>,
    order: &mut VecDeque<K>,
    protected: impl Fn(&K) -> bool,
) -> bool {
    let Some(position) = order.iter().position(|key| !protected(key)) else {
        return false;
    };
    if let Some(key) = order.remove(position) {
        cache.remove(&key);
    }
    true
}

impl DdPdfApp {
    pub(in crate::app) fn insert_texture(&mut self, key: TextureKey, texture: TextureHandle) {
        self.texture_cache.insert(key.clone(), texture);
        self.texture_order.retain(|existing| existing != &key);
        self.texture_order.push_back(key);
        self.trim_render_caches();
    }

    pub(in crate::app) fn insert_thumbnail(&mut self, key: TextureKey, texture: TextureHandle) {
        self.thumbnail_cache.insert(key.clone(), texture);
        self.thumbnail_order.retain(|existing| existing != &key);
        self.thumbnail_order.push_back(key);
        let (on_screen, drawing) = (&self.on_screen, &self.drawing);
        let protected =
            |key: &TextureKey| on_screen.textures.contains(key) || drawing.textures.contains(key);
        while self.thumbnail_cache.len() > THUMBNAIL_CACHE_LIMIT {
            if !evict_oldest_unprotected(
                &mut self.thumbnail_cache,
                &mut self.thumbnail_order,
                protected,
            ) {
                break;
            }
        }
        self.release_cache_for_memory_pressure();
    }

    /// Marks `key` as recently used in whichever cache holds it.
    /// Returns `false` when it is not cached.
    pub(in crate::app) fn touch_cached_texture(&mut self, key: &TextureKey) -> bool {
        let (cache, order) = if key.target_width == THUMBNAIL_TARGET_WIDTH {
            (&self.thumbnail_cache, &mut self.thumbnail_order)
        } else {
            (&self.texture_cache, &mut self.texture_order)
        };
        if !cache.contains_key(key) {
            return false;
        }
        order.retain(|existing| existing != key);
        order.push_back(key.clone());
        true
    }

    pub(in crate::app) fn insert_tile_texture(
        &mut self,
        key: TileTextureKey,
        texture: TextureHandle,
    ) {
        self.tile_texture_cache.insert(key.clone(), texture);
        self.tile_texture_order.retain(|existing| existing != &key);
        self.tile_texture_order.push_back(key);
        self.trim_render_caches();
    }

    pub(in crate::app) fn trim_render_caches(&mut self) {
        // Enforce per-cache limits first, then the combined byte estimate. When
        // the byte budget is exceeded, discard high-resolution detail tiles before
        // page previews so every visible page retains a low-resolution fallback.
        // Bitmaps on screen are never evicted: when they alone exceed a limit,
        // the limit gives way instead of the cache re-rendering them forever.
        let (on_screen, drawing) = (&self.on_screen, &self.drawing);
        let page_protected =
            |key: &TextureKey| on_screen.textures.contains(key) || drawing.textures.contains(key);
        let tile_protected =
            |key: &TileTextureKey| on_screen.tiles.contains(key) || drawing.tiles.contains(key);
        while self.tile_texture_cache.len() > TILE_TEXTURE_CACHE_LIMIT {
            if !evict_oldest_unprotected(
                &mut self.tile_texture_cache,
                &mut self.tile_texture_order,
                tile_protected,
            ) {
                break;
            }
        }
        while self.texture_cache.len() > TEXTURE_CACHE_LIMIT {
            if !evict_oldest_unprotected(
                &mut self.texture_cache,
                &mut self.texture_order,
                page_protected,
            ) {
                break;
            }
        }
        while self.estimated_texture_cache_bytes() > TEXTURE_CACHE_BUDGET_BYTES {
            if evict_oldest_unprotected(
                &mut self.tile_texture_cache,
                &mut self.tile_texture_order,
                tile_protected,
            ) {
                continue;
            }
            if evict_oldest_unprotected(
                &mut self.texture_cache,
                &mut self.texture_order,
                page_protected,
            ) {
                continue;
            }
            break;
        }
        self.release_cache_for_memory_pressure();
    }

    pub(in crate::app) fn estimated_texture_cache_bytes(&self) -> usize {
        self.texture_cache
            .values()
            .chain(self.tile_texture_cache.values())
            .fold(0_usize, |total, texture| {
                let [width, height] = texture.size();
                total.saturating_add(width.saturating_mul(height).saturating_mul(4))
            })
    }

    pub(in crate::app) fn invalidate_render_cache(&mut self) {
        self.texture_cache.clear();
        self.texture_order.clear();
        self.tile_texture_cache.clear();
        self.tile_texture_order.clear();
        self.thumbnail_cache.clear();
        self.thumbnail_order.clear();
        self.tile_pending.clear();
        self.pending.clear();
        self.background_pending.clear();
        self.zoom_render_debounce_until = None;
    }

    pub(in crate::app) fn color_options(&self) -> ColorOptions {
        ColorOptions {
            preserve_color_pixels: self.settings.preserve_color_pixels,
            text_rgb: self.settings.custom_text_rgb,
            background_rgb: self.settings.custom_background_rgb,
        }
    }

    pub(in crate::app) fn texture_key(&self, view: PageView, target_width: i32) -> TextureKey {
        TextureKey {
            document_path: self.document_path.clone().unwrap_or_default(),
            page_index: view.page,
            target_width,
            color_mode: self.settings.color_mode,
            color_options: self.color_options().into(),
            rotation_quarters: self.effective_rotation_for_page(view.page),
            mirror_pages: self.settings.mirror_pages,
            crop: self.crop_for_view(view),
        }
    }

    /// A key for the whole page, without any Smart Margin crop (thumbnails).
    pub(in crate::app) fn uncropped_texture_key(
        &self,
        page_index: usize,
        target_width: i32,
    ) -> TextureKey {
        TextureKey {
            crop: None,
            ..self.texture_key(PageView::whole(page_index), target_width)
        }
    }

    pub(in crate::app) fn tile_texture_key(
        &self,
        view: PageView,
        tile: PdfTileSpec,
    ) -> TileTextureKey {
        TileTextureKey {
            document_path: self.document_path.clone().unwrap_or_default(),
            page_index: view.page,
            tile,
            color_mode: self.settings.color_mode,
            color_options: self.color_options().into(),
            rotation_quarters: self.effective_rotation_for_page(view.page),
            mirror_pages: self.settings.mirror_pages,
            crop: self.crop_for_view(view),
        }
    }

    pub(in crate::app) fn cached_tile_texture(
        &mut self,
        key: &TileTextureKey,
    ) -> Option<TextureHandle> {
        let texture = self.tile_texture_cache.get(key).cloned()?;
        self.tile_texture_order.retain(|existing| existing != key);
        self.tile_texture_order.push_back(key.clone());
        Some(texture)
    }

    pub(in crate::app) fn request_tile_texture(&mut self, key: &TileTextureKey) {
        if self.tile_texture_cache.contains_key(key) {
            self.tile_texture_order.retain(|existing| existing != key);
            self.tile_texture_order.push_back(key.clone());
            return;
        }
        if !self.document_ready
            || self.margins_settling()
            || self.tile_pending.contains(key)
            || self.tile_pending.len() >= MAX_PENDING_TILES
            || self
                .zoom_render_debounce_until
                .is_some_and(|deadline| Instant::now() < deadline)
        {
            return;
        }
        let request = PdfRenderRequest {
            generation: self.generation,
            page_index: key.page_index,
            target_width: key.tile.full_width,
            color_mode: key.color_mode,
            color_options: key.color_options,
            rotation_quarters: key.rotation_quarters,
            mirror_pages: key.mirror_pages,
            tile: Some(key.tile),
            crop: key.crop,
        };
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        match worker.request_page(request) {
            Ok(()) => {
                self.tile_pending.insert(key.clone());
            }
            Err(message) if message.contains("full") || message.contains("queue is full") => {
                // The next visible frame retries this tile after the queue drains.
            }
            Err(message) => self.last_error = Some(message),
        }
    }

    pub(in crate::app) fn best_cached_texture_key(
        &self,
        requested: &TextureKey,
    ) -> Option<TextureKey> {
        best_cached_resolution(requested, self.texture_cache.keys()).cloned()
    }

    pub(in crate::app) fn has_cached_preview(&self, requested: &TextureKey) -> bool {
        self.texture_cache
            .keys()
            .chain(self.thumbnail_cache.keys())
            .any(|candidate| {
                same_render_variant(candidate, requested)
                    && candidate.target_width != requested.target_width
            })
    }

    pub(in crate::app) fn cached_texture_for_display(
        &mut self,
        requested: &TextureKey,
    ) -> Option<TextureHandle> {
        let Some(key) = self.best_cached_texture_key(requested) else {
            // No page-sized bitmap yet: show the sidebar thumbnail as a blurry
            // placeholder until the real render arrives.
            let key = best_cached_resolution(requested, self.thumbnail_cache.keys())?.clone();
            self.drawing.textures.insert(key.clone());
            return self.thumbnail_cache.get(&key).cloned();
        };
        self.drawing.textures.insert(key.clone());
        self.texture_order.retain(|existing| existing != &key);
        self.texture_order.push_back(key.clone());
        self.texture_cache.get(&key).cloned()
    }

    pub(in crate::app) fn prefetch_next_row(&mut self) {
        if !self.document_ready
            || self.page_count == 0
            || self.last_target_width < 320
            || self.pending.len() >= 4
            || self
                .zoom_render_debounce_until
                .is_some_and(|deadline| Instant::now() < deadline)
        {
            return;
        }
        if !self.settings.smart_prefetch {
            return;
        }
        let current_row = self.row_for_slot(self.current_slot());
        // Warm the row in the direction the reader is moving.
        if current_row != self.prefetch_row {
            self.prefetch_direction = if current_row > self.prefetch_row {
                1
            } else {
                -1
            };
            self.prefetch_row = current_row;
        }
        let next_row = if self.prefetch_direction >= 0 {
            current_row.saturating_add(1)
        } else if let Some(previous) = current_row.checked_sub(1) {
            previous
        } else {
            return;
        };
        if next_row >= self.page_row_count() {
            return;
        }
        // Visible rows have already requested their pages during document_area().
        // Queue only the immediately following row, so navigation is warm without
        // flooding the single PDF worker or growing the memory cache.
        let prefetch_width = if self.last_target_width > TILE_RENDER_THRESHOLD {
            TILE_PREVIEW_WIDTH.min(self.last_target_width)
        } else {
            self.last_target_width
        };
        for slot in self.pages_for_row(next_row) {
            let key = self.texture_key(self.views.view(slot), prefetch_width);
            self.drawing.textures.insert(key.clone());
            self.request_prefetch_texture(&key);
        }
    }

    pub(in crate::app) fn request_document_details_if_needed(&mut self) {
        if !self.document_ready || self.page_count == 0 || self.details_loaded_mask == DETAILS_ALL {
            return;
        }
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        // Load expensive ancillary information only when the user opens the UI
        // that needs it. Normal reading does not pay for attachment/signature scans.
        let sidebar_visible = self.settings.show_sidebar && !self.settings.sidebar_collapsed;
        let want_outline = (sidebar_visible && self.settings.sidebar_mode == SidebarMode::Outline)
            || self.show_command_palette;
        let want_metadata = self.show_properties;
        let want_attachments =
            sidebar_visible && self.settings.sidebar_mode == SidebarMode::Attachments;
        let want_signatures =
            sidebar_visible && self.settings.sidebar_mode == SidebarMode::Signatures;
        let next = if want_outline
            && self.details_requested_mask & DETAILS_OUTLINE == 0
            && self.details_loaded_mask & DETAILS_OUTLINE == 0
        {
            Some((DETAILS_OUTLINE, worker.load_outline(self.generation)))
        } else if want_metadata
            && self.details_requested_mask & DETAILS_METADATA == 0
            && self.details_loaded_mask & DETAILS_METADATA == 0
        {
            Some((DETAILS_METADATA, worker.load_metadata(self.generation)))
        } else if want_attachments
            && self.details_requested_mask & DETAILS_ATTACHMENTS == 0
            && self.details_loaded_mask & DETAILS_ATTACHMENTS == 0
        {
            Some((
                DETAILS_ATTACHMENTS,
                worker.load_attachments(self.generation),
            ))
        } else if want_signatures
            && self.details_requested_mask & DETAILS_SIGNATURES == 0
            && self.details_loaded_mask & DETAILS_SIGNATURES == 0
        {
            Some((DETAILS_SIGNATURES, worker.load_signatures(self.generation)))
        } else {
            None
        };

        if let Some((bit, result)) = next {
            match result {
                Ok(()) => self.details_requested_mask |= bit,
                Err(message)
                    if message.contains("full") || message.contains("Background queue") => {}
                Err(message) => self.last_error = Some(message),
            }
            // Exactly one ancillary operation is queued per frame. Visible pages
            // can jump ahead between these smaller units of background work.
        }
    }

    pub(in crate::app) fn request_texture(&mut self, key: &TextureKey) {
        self.request_texture_with_priority(key, false);
    }

    pub(in crate::app) fn request_prefetch_texture(&mut self, key: &TextureKey) {
        self.request_texture_with_priority(key, true);
    }

    pub(in crate::app) fn request_texture_with_priority(
        &mut self,
        key: &TextureKey,
        background: bool,
    ) {
        if self.touch_cached_texture(key) {
            return;
        }
        if self
            .zoom_render_debounce_until
            .is_some_and(|deadline| Instant::now() < deadline)
            && self.has_cached_preview(key)
        {
            // The closest cached resolution is already being painted. Avoid a burst
            // of PDF renders for every intermediate wheel/pinch zoom step.
            return;
        }
        // During tab reactivation, paint any retained texture immediately but do not
        // send a cache-miss render until the worker confirms the matching document open.
        if !self.document_ready || self.margins_settling() {
            return;
        }
        // Without high-quality zoom a raster within about a third of the wanted
        // size is kept instead of rendering the exact size once zooming stops.
        if !self.settings.high_quality_zoom && !background {
            if let Some(near) = self.best_cached_texture_key(key) {
                let ratio = near.target_width as f32 / key.target_width.max(1) as f32;
                if (0.75..=1.35).contains(&ratio) {
                    return;
                }
            }
        }

        let promoted_background = if background {
            if self.pending.contains(key) || self.background_pending.contains(key) {
                return;
            }
            false
        } else {
            if self.pending.contains(key) {
                return;
            }
            // If the page was queued as speculative prefetch and has become
            // visible, enqueue a priority copy. A late background duplicate is
            // discarded when its result arrives if the visible render won first.
            self.background_pending.remove(key)
        };

        let request = PdfRenderRequest {
            generation: self.generation,
            page_index: key.page_index,
            target_width: key.target_width,
            color_mode: key.color_mode,
            color_options: key.color_options,
            rotation_quarters: key.rotation_quarters,
            mirror_pages: key.mirror_pages,
            tile: None,
            crop: key.crop,
        };
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        let result = if background {
            worker.prefetch_page(request)
        } else {
            worker.request_page(request)
        };
        match result {
            Ok(()) => {
                if background {
                    self.background_pending.insert(key.clone());
                } else {
                    self.pending.insert(key.clone());
                }
            }
            Err(message) if message.contains("full") || message.contains("Background queue") => {
                // The speculative job is still sitting in the background queue if
                // the priority queue rejected its promoted copy; keep de-duplication.
                if promoted_background {
                    self.background_pending.insert(key.clone());
                }
                if !background {
                    self.status = message;
                }
            }
            Err(message) => self.last_error = Some(message),
        }
    }
}

/// How many raster pixels to render per displayed pixel. Slightly more than
/// one keeps text clean; pages shown small are rendered finer still when fine
/// strokes are to be preserved, because fraction bars, radicals and graph
/// lines thinner than a pixel are otherwise lost when the texture is scaled down.
pub(in crate::app) fn render_oversample(fine_strokes: bool, display_pixels: f32) -> f32 {
    if fine_strokes {
        (1.55 - display_pixels / 2400.0).clamp(1.15, 1.5)
    } else {
        1.15
    }
}

pub(in crate::app) fn same_render_variant(left: &TextureKey, right: &TextureKey) -> bool {
    left.document_path == right.document_path
        && left.page_index == right.page_index
        && left.color_mode == right.color_mode
        && left.color_options == right.color_options
        && left.rotation_quarters == right.rotation_quarters
        && left.mirror_pages == right.mirror_pages
        && left.crop == right.crop
}

pub(in crate::app) fn best_cached_resolution<'a>(
    requested: &TextureKey,
    candidates: impl Iterator<Item = &'a TextureKey>,
) -> Option<&'a TextureKey> {
    candidates
        .filter(|candidate| same_render_variant(candidate, requested))
        .min_by_key(|candidate| {
            let distance = candidate.target_width.abs_diff(requested.target_width);
            // At equal distance prefer the sharper (larger) bitmap to avoid blur.
            let lower_resolution_penalty =
                u8::from(candidate.target_width < requested.target_width);
            (distance, lower_resolution_penalty)
        })
}

/// Choose a bounded raster size for a page preview/tile grid. Neither bitmap
/// dimension is allowed to grow without bound for extremely tall/wide PDFs.
pub(in crate::app) fn tile_raster_dimensions(target_width: i32, aspect_ratio: f32) -> (i32, i32) {
    let aspect = if aspect_ratio.is_finite() {
        aspect_ratio.clamp(0.1, 5.0)
    } else {
        1.0 / 1.42
    };
    let mut width = target_width.clamp(320, TILE_MAX_DIMENSION);
    let mut height = (width as f32 / aspect)
        .round()
        .clamp(1.0, TILE_MAX_DIMENSION as f32) as i32;
    if (width as f32 / aspect) > TILE_MAX_DIMENSION as f32 {
        height = TILE_MAX_DIMENSION;
        width = (height as f32 * aspect)
            .round()
            .clamp(320.0, TILE_MAX_DIMENSION as f32) as i32;
    }
    (width, height)
}

/// Return only tile cells which intersect the page's visible screen rectangle.
/// The tile coordinates are in the full, rotated raster coordinate space.
pub(in crate::app) fn visible_tile_specs(
    page_rect: Rect,
    viewport_rect: Rect,
    full_width: i32,
    full_height: i32,
    tile_size: i32,
) -> Vec<PdfTileSpec> {
    if full_width <= 0
        || full_height <= 0
        || tile_size <= 0
        || page_rect.width() <= 0.0
        || page_rect.height() <= 0.0
    {
        return Vec::new();
    }
    let visible = page_rect.intersect(viewport_rect);
    if !visible.is_positive() {
        return Vec::new();
    }
    let x0 = (((visible.left() - page_rect.left()) / page_rect.width()) * full_width as f32)
        .floor()
        .clamp(0.0, full_width as f32) as i32;
    let y0 = (((visible.top() - page_rect.top()) / page_rect.height()) * full_height as f32)
        .floor()
        .clamp(0.0, full_height as f32) as i32;
    let x1 = (((visible.right() - page_rect.left()) / page_rect.width()) * full_width as f32)
        .ceil()
        .clamp(0.0, full_width as f32) as i32;
    let y1 = (((visible.bottom() - page_rect.top()) / page_rect.height()) * full_height as f32)
        .ceil()
        .clamp(0.0, full_height as f32) as i32;
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }

    let first_x = (x0 / tile_size) * tile_size;
    let first_y = (y0 / tile_size) * tile_size;
    let mut result = Vec::new();
    for y in (first_y..y1).step_by(tile_size as usize) {
        for x in (first_x..x1).step_by(tile_size as usize) {
            result.push(PdfTileSpec {
                full_width,
                full_height,
                x,
                y,
                width: tile_size.min(full_width - x),
                height: tile_size.min(full_height - y),
            });
        }
    }

    // Render the tiles nearest the centre of the visible region first. At high
    // zoom this makes the portion the reader is looking at sharpen before the
    // visible page edges, while the per-frame count remains strictly bounded.
    let center_x =
        ((visible.center().x - page_rect.left()) / page_rect.width()) * full_width as f32;
    let center_y =
        ((visible.center().y - page_rect.top()) / page_rect.height()) * full_height as f32;
    result.sort_by(|left, right| {
        let distance = |tile: &PdfTileSpec| {
            let dx = tile.x as f64 + tile.width as f64 * 0.5 - center_x as f64;
            let dy = tile.y as f64 + tile.height as f64 * 0.5 - center_y as f64;
            dx * dx + dy * dy
        };
        distance(left).total_cmp(&distance(right))
    });
    result.truncate(64);
    result
}

#[cfg(test)]
mod tests {
    use super::evict_oldest_unprotected;
    use eframe::egui::{self, Color32, ColorImage, TextureOptions};
    use std::collections::{HashMap, VecDeque};

    #[test]
    fn eviction_skips_protected_entries_and_stops_when_only_they_remain() {
        let ctx = egui::Context::default();
        let mut cache = HashMap::new();
        let mut order = VecDeque::new();
        for key in 0..4_u32 {
            let texture = ctx.load_texture(
                "t",
                ColorImage::new([4, 4], Color32::WHITE),
                TextureOptions::LINEAR,
            );
            cache.insert(key, texture);
            order.push_back(key);
        }
        // 0 and 2 are on screen: the oldest unprotected entry (1) goes first.
        let protected = |key: &u32| *key == 0 || *key == 2;
        assert!(evict_oldest_unprotected(&mut cache, &mut order, protected));
        assert_eq!(order, VecDeque::from(vec![0, 2, 3]));
        assert!(evict_oldest_unprotected(&mut cache, &mut order, protected));
        assert_eq!(order, VecDeque::from(vec![0, 2]));
        // Only on-screen entries are left: nothing more is evicted.
        assert!(!evict_oldest_unprotected(&mut cache, &mut order, protected));
        assert_eq!(cache.len(), 2);
    }
}
