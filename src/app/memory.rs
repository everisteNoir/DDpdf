//! Releasing cached page bitmaps when the system runs short of memory.
//!
//! Modelled on SumatraPDF's `CachedObjects`: whenever a bitmap is added, the
//! share of cached bytes to release is `memory load % + saving level - 100`.
//! With plenty of free RAM nothing is released; as the machine fills up, a
//! growing share is dropped, oldest first and other documents before the one
//! on screen. The fixed cache limits still apply as an upper bound.

use crate::app::*;
use std::hash::Hash;

/// How long a system memory reading is reused before asking the OS again.
const MEMORY_READING_MAX_AGE: Duration = Duration::from_secs(2);
/// Most recently used entries kept in each cache under memory pressure, so
/// what is on screen never flickers.
const KEEP_RECENT_TILES: usize = MAX_PENDING_TILES;
const KEEP_RECENT_THUMBNAILS: usize = 12;
const KEEP_RECENT_PAGES: usize = 2;

/// Reads how much of the machine's physical memory is in use.
pub(in crate::app) struct SystemMemory {
    system: sysinfo::System,
    read_at: Option<Instant>,
    load_percent: Option<u8>,
}

impl SystemMemory {
    pub(in crate::app) fn new() -> Self {
        Self {
            system: sysinfo::System::new(),
            read_at: None,
            load_percent: None,
        }
    }

    /// Percentage of physical memory in use, or `None` when it is unknown.
    pub(in crate::app) fn load_percent(&mut self) -> Option<u8> {
        if self
            .read_at
            .is_some_and(|read_at| read_at.elapsed() < MEMORY_READING_MAX_AGE)
        {
            return self.load_percent;
        }
        self.system.refresh_memory();
        self.read_at = Some(Instant::now());
        self.load_percent =
            memory_load_percent(self.system.total_memory(), self.system.available_memory());
        self.load_percent
    }
}

pub(in crate::app) fn memory_load_percent(total: u64, available: u64) -> Option<u8> {
    if total == 0 {
        return None;
    }
    let used = total.saturating_sub(available.min(total));
    Some((used.saturating_mul(100) / total) as u8)
}

/// Share of cached bytes (0-100 %) to release for a given system memory load
/// and saving level. Level 0 never releases; level 100 releases all it can.
pub(in crate::app) fn release_percent(memory_load: Option<u8>, saving_level: u8) -> u8 {
    let level = saving_level.min(100);
    if level == 0 {
        return 0;
    }
    if level == 100 {
        return 100;
    }
    let Some(load) = memory_load else {
        return 0;
    };
    (i16::from(load.min(100)) + i16::from(level) - 100).clamp(0, 100) as u8
}

pub(in crate::app) fn texture_bytes(texture: &TextureHandle) -> usize {
    let [width, height] = texture.size();
    width.saturating_mul(height).saturating_mul(4)
}

/// Drops entries oldest-first until `freed` reaches `want`. Only entries for
/// which `eligible` holds are considered, and the newest `keep_recent` entries
/// of `order` are never dropped. Returns how many bytes were released.
pub(in crate::app) fn evict_oldest<K: Eq + Hash + Clone>(
    cache: &mut HashMap<K, TextureHandle>,
    order: &mut VecDeque<K>,
    keep_recent: usize,
    want: usize,
    freed: usize,
    eligible: impl Fn(&K) -> bool,
) -> usize {
    let mut freed = freed;
    let protected_from = order.len().saturating_sub(keep_recent);
    let mut index = 0;
    let mut position = 0;
    while freed < want && index < order.len() && position < protected_from {
        if eligible(&order[index]) {
            let key = order.remove(index).expect("index is in bounds");
            if let Some(texture) = cache.remove(&key) {
                freed = freed.saturating_add(texture_bytes(&texture));
            }
        } else {
            index += 1;
        }
        position += 1;
    }
    freed
}

impl DdPdfApp {
    fn cached_bitmap_bytes(&self) -> usize {
        self.texture_cache
            .values()
            .chain(self.tile_texture_cache.values())
            .chain(self.thumbnail_cache.values())
            .map(texture_bytes)
            .fold(0, usize::saturating_add)
    }

    /// Releases cached bitmaps in proportion to system memory pressure. Called
    /// after each bitmap is added, like SumatraPDF's `TryFreeCachedObjects`.
    pub(in crate::app) fn release_cache_for_memory_pressure(&mut self) {
        let load = self.system_memory.load_percent();
        let percent = release_percent(load, self.settings.memory_saving);
        if percent == 0 {
            return;
        }
        let want = self.cached_bitmap_bytes() / 100 * usize::from(percent);
        self.release_cached_bitmaps(
            want,
            KEEP_RECENT_TILES,
            KEEP_RECENT_THUMBNAILS,
            KEEP_RECENT_PAGES,
        );
    }

    /// Frees up to `want` bytes: other documents first, then high-resolution
    /// tiles, thumbnails and finally page previews, each oldest first while
    /// keeping the most recently drawn entries.
    pub(in crate::app) fn release_cached_bitmaps(
        &mut self,
        want: usize,
        keep_tiles: usize,
        keep_thumbnails: usize,
        keep_pages: usize,
    ) {
        if want == 0 {
            return;
        }
        let current = self.document_path.clone().unwrap_or_default();
        let other_doc = |path: &PathBuf| *path != current;
        // Never release what is on screen: it would only be rendered again.
        let (on_screen, drawing) = (&self.on_screen, &self.drawing);
        let page_free =
            |key: &TextureKey| !on_screen.textures.contains(key) && !drawing.textures.contains(key);
        let tile_free =
            |key: &TileTextureKey| !on_screen.tiles.contains(key) && !drawing.tiles.contains(key);

        let mut freed = evict_oldest(
            &mut self.tile_texture_cache,
            &mut self.tile_texture_order,
            0,
            want,
            0,
            |key| other_doc(&key.document_path) && tile_free(key),
        );
        freed = evict_oldest(
            &mut self.thumbnail_cache,
            &mut self.thumbnail_order,
            0,
            want,
            freed,
            |key| other_doc(&key.document_path) && page_free(key),
        );
        freed = evict_oldest(
            &mut self.texture_cache,
            &mut self.texture_order,
            0,
            want,
            freed,
            |key| other_doc(&key.document_path) && page_free(key),
        );
        freed = evict_oldest(
            &mut self.tile_texture_cache,
            &mut self.tile_texture_order,
            keep_tiles,
            want,
            freed,
            tile_free,
        );
        freed = evict_oldest(
            &mut self.thumbnail_cache,
            &mut self.thumbnail_order,
            keep_thumbnails,
            want,
            freed,
            page_free,
        );
        evict_oldest(
            &mut self.texture_cache,
            &mut self.texture_order,
            keep_pages,
            want,
            freed,
            page_free,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texture(ctx: &egui::Context, name: &str, side: usize) -> TextureHandle {
        ctx.load_texture(
            name,
            ColorImage::new([side, side], Color32::WHITE),
            TextureOptions::LINEAR,
        )
    }

    #[test]
    fn release_follows_sumatra_pressure_formula() {
        // plenty of free memory: nothing released at the default level
        assert_eq!(release_percent(Some(40), 50), 0);
        assert_eq!(release_percent(Some(50), 50), 0);
        // pressure = load + level - 100
        assert_eq!(release_percent(Some(70), 50), 20);
        assert_eq!(release_percent(Some(95), 50), 45);
        assert_eq!(release_percent(Some(70), 80), 50);
        // the extremes ignore the load
        assert_eq!(release_percent(Some(99), 0), 0);
        assert_eq!(release_percent(Some(10), 100), 100);
        assert_eq!(release_percent(None, 100), 100);
        // unknown load releases nothing in between
        assert_eq!(release_percent(None, 50), 0);
    }

    #[test]
    fn memory_load_is_the_used_share_of_physical_memory() {
        assert_eq!(memory_load_percent(16_000, 4_000), Some(75));
        assert_eq!(memory_load_percent(16_000, 16_000), Some(0));
        assert_eq!(memory_load_percent(16_000, 20_000), Some(0));
        assert_eq!(memory_load_percent(0, 0), None);
    }

    #[test]
    fn eviction_drops_oldest_first_and_keeps_recent_entries() {
        let ctx = egui::Context::default();
        let mut cache = HashMap::new();
        let mut order = VecDeque::new();
        for key in 0..5_u32 {
            cache.insert(key, texture(&ctx, "t", 10));
            order.push_back(key);
        }
        // 400 bytes per 10x10 texture; ask for everything but keep the newest 2
        let freed = evict_oldest(&mut cache, &mut order, 2, usize::MAX, 0, |_| true);
        assert_eq!(freed, 3 * 400);
        assert_eq!(order, VecDeque::from(vec![3, 4]));
        assert!(cache.contains_key(&3) && cache.contains_key(&4) && cache.len() == 2);
    }

    #[test]
    fn eviction_stops_once_enough_is_freed_and_honours_eligibility() {
        let ctx = egui::Context::default();
        let mut cache = HashMap::new();
        let mut order = VecDeque::new();
        for key in 0..6_u32 {
            cache.insert(key, texture(&ctx, "t", 10));
            order.push_back(key);
        }
        // only odd keys (say, other documents) may go, and 500 bytes are enough
        let freed = evict_oldest(&mut cache, &mut order, 0, 500, 0, |key| key % 2 == 1);
        assert_eq!(freed, 800);
        assert_eq!(order, VecDeque::from(vec![0, 2, 4, 5]));
        assert_eq!(cache.len(), 4);
    }
}
