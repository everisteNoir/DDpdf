//! Remembering where the content of a document's pages is, between sessions.
//!
//! Smart Margin has to analyse pages before it can crop them, and a reader
//! comes back to the same books again and again. The analysis of each document
//! is kept in a small file in the configuration directory, named after the
//! document's path, size and modification time and after the version of the
//! analysis, so a changed file or a changed analysis is simply not found.

use crate::pdf::ContentBounds;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Bump when the analysis changes what it reports for a page.
const ANALYSIS_VERSION: u32 = 2;
/// Analysis files kept; the least recently written go first.
const KEPT_FILES: usize = 200;
/// Larger files are not read (a damaged or foreign file).
const MAX_FILE_BYTES: u64 = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) enum StoredPage {
    Unknown,
    Blank,
    Known(ContentBounds),
}

#[derive(Serialize, Deserialize)]
struct StoredAnalysis {
    version: u32,
    pages: Vec<StoredPage>,
}

/// The stored analysis of `document`, if it is there and fits `page_count` pages.
pub(super) fn load(document: &Path, page_count: usize) -> Option<Vec<StoredPage>> {
    let directory = directory()?;
    load_from(&directory, document, page_count)
}

pub(super) fn save(document: &Path, pages: &[StoredPage]) {
    if let Some(directory) = directory() {
        // A failed write only means the analysis is done again next time.
        let _ = save_to(&directory, document, pages);
    }
}

fn directory() -> Option<PathBuf> {
    crate::settings::config_directory().map(|directory| directory.join("margins"))
}

/// A name for the document as it is now: path, size, modification time and
/// analysis version, hashed (FNV-1a, so the name does not depend on the Rust version).
fn file_name(document: &Path) -> Option<String> {
    let metadata = std::fs::metadata(document).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut feed = |bytes: &[u8]| {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    feed(document.to_string_lossy().as_bytes());
    feed(&metadata.len().to_le_bytes());
    feed(&modified.as_secs().to_le_bytes());
    feed(&modified.subsec_nanos().to_le_bytes());
    feed(&ANALYSIS_VERSION.to_le_bytes());
    Some(format!("{hash:016x}.json"))
}

fn load_from(directory: &Path, document: &Path, page_count: usize) -> Option<Vec<StoredPage>> {
    let file = directory.join(file_name(document)?);
    if std::fs::metadata(&file).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let stored: StoredAnalysis = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    (stored.version == ANALYSIS_VERSION && stored.pages.len() == page_count).then_some(stored.pages)
}

fn save_to(directory: &Path, document: &Path, pages: &[StoredPage]) -> std::io::Result<()> {
    let Some(name) = file_name(document) else {
        return Ok(());
    };
    std::fs::create_dir_all(directory)?;
    let bytes = serde_json::to_vec(&StoredAnalysis {
        version: ANALYSIS_VERSION,
        pages: pages.to_vec(),
    })
    .map_err(std::io::Error::other)?;
    // Written beside the target and renamed, so a reader never sees half a file.
    let temporary = directory.join(format!("{name}.tmp"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, directory.join(name))?;
    prune(directory);
    Ok(())
}

/// Removes the oldest analysis files beyond `KEPT_FILES`.
fn prune(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    if files.len() <= KEPT_FILES {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - KEPT_FILES] {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("margin-store-tests")
            .join(name);
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("scratch directory");
        directory
    }

    fn bounds(rect: [f32; 4]) -> ContentBounds {
        ContentBounds {
            rect,
            body: rect,
            ink: 0.1,
            columns: 2,
            split: Some(0.5),
            bands: [crate::pdf::Band::default(); crate::pdf::MAX_BANDS],
            band_count: 0,
        }
    }

    #[test]
    fn an_analysis_comes_back_for_the_same_file_and_not_for_a_changed_one() {
        let directory = scratch("round-trip");
        let document = directory.join("book.pdf");
        std::fs::write(&document, b"%PDF-1.4 one").expect("document");
        let pages = vec![
            StoredPage::Known(bounds([0.1, 0.1, 0.9, 0.9])),
            StoredPage::Blank,
            StoredPage::Unknown,
        ];
        save_to(&directory, &document, &pages).expect("saved");
        assert_eq!(load_from(&directory, &document, 3), Some(pages));
        // A different page count is another document.
        assert_eq!(load_from(&directory, &document, 4), None);
        // A changed file (here: another size) finds nothing.
        std::fs::write(&document, b"%PDF-1.4 changed").expect("document");
        assert_eq!(load_from(&directory, &document, 3), None);
    }

    #[test]
    fn damaged_files_are_ignored() {
        let directory = scratch("damaged");
        let document = directory.join("book.pdf");
        std::fs::write(&document, b"%PDF-1.4").expect("document");
        let name = file_name(&document).expect("name");
        std::fs::write(directory.join(name), b"{ not json").expect("file");
        assert_eq!(load_from(&directory, &document, 1), None);
    }

    #[test]
    fn the_oldest_files_are_pruned() {
        let directory = scratch("prune");
        for index in 0..KEPT_FILES + 5 {
            std::fs::write(directory.join(format!("{index:04}.json")), b"{}").expect("file");
        }
        prune(&directory);
        let left = std::fs::read_dir(&directory).expect("directory").count();
        assert_eq!(left, KEPT_FILES);
    }
}
