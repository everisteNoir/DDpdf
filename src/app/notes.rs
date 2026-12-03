//! Notes in the application: the notes of the open documents, where each is
//! anchored, whether its text is still there, and the reader's filters.
//! Storage is in `notes_store`; the list and the markers are drawn by `ui`.

use crate::app::notes_store::{self, Anchor, AnchorKind, Note};
use crate::app::*;
use crate::math::formula;
use std::collections::HashSet;
use std::path::Path;

/// Anchors checked per frame at most; the worker's background queue is small.
const CHECKS_PER_FRAME: usize = 2;
/// Checks outstanding at once.
const MAX_OUTSTANDING_CHECKS: usize = 3;
/// Tags offered with a click.
pub(in crate::app) const SUGGESTED_TAGS: [&str; 4] = ["Important", "Question", "Check", "Exam"];

/// Whether the text a note was made on is still where it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum AnchorStatus {
    Unchecked,
    Requested,
    Attached,
    /// The text is no longer inside the anchor's rectangle. The note stays
    /// where it was; the reader decides where it belongs now.
    Detached,
}

#[derive(Debug, Default)]
struct DocumentNotes {
    fingerprint: Option<String>,
    notes: Vec<Note>,
    status: HashMap<u64, AnchorStatus>,
}

#[derive(Default)]
pub(in crate::app) struct NotesState {
    documents: HashMap<PathBuf, DocumentNotes>,
    /// Notes whose text is being read from the page: it becomes their excerpt.
    awaiting_excerpt: HashSet<u64>,
    pub selected: Option<u64>,
    pub filter_text: String,
    pub filter_tag: Option<String>,
    pub this_page_only: bool,
    /// The note whose deletion waits for a second click.
    pub confirm_delete: Option<u64>,
    /// The text box of the selected note takes the keyboard.
    pub focus_editor: bool,
    /// Where the page menu was opened: view slot and point, as fractions of
    /// the page in the PDF's orientation.
    pub menu_point: Option<(usize, [f32; 2])>,
    pub tag_input: String,
    /// A document with edits not stored yet, and when the last one was made.
    dirty: Option<(PathBuf, Instant)>,
}

impl NotesState {
    pub(in crate::app) fn notes(&self, path: &Path) -> &[Note] {
        self.documents.get(path).map_or(&[], |d| &d.notes)
    }

    pub(in crate::app) fn status(&self, path: &Path, id: u64) -> AnchorStatus {
        self.documents
            .get(path)
            .and_then(|d| d.status.get(&id))
            .copied()
            .unwrap_or(AnchorStatus::Unchecked)
    }

    pub(in crate::app) fn note(&self, path: &Path, id: u64) -> Option<&Note> {
        self.notes(path).iter().find(|note| note.id == id)
    }

    pub(in crate::app) fn forget_document(&mut self, path: &Path) {
        self.flush(Duration::ZERO);
        self.documents.remove(path);
        self.selected = None;
    }

    /// Forgets checks that were never answered (the document was reopened).
    pub(in crate::app) fn forget_outstanding(&mut self, path: &Path) {
        self.awaiting_excerpt.clear();
        if let Some(document) = self.documents.get_mut(path) {
            for status in document.status.values_mut() {
                if *status == AnchorStatus::Requested {
                    *status = AnchorStatus::Unchecked;
                }
            }
        }
    }

    /// Every tag in use, sorted.
    pub(in crate::app) fn tags(&self, path: &Path) -> Vec<String> {
        let mut tags: Vec<String> = self
            .notes(path)
            .iter()
            .flat_map(|note| note.tags.iter().cloned())
            .collect();
        tags.sort_by_key(|tag| tag.to_lowercase());
        tags.dedup_by_key(|tag| tag.to_lowercase());
        tags
    }

    /// The notes that pass the filters: pinned first, then in reading order.
    pub(in crate::app) fn visible(&self, path: &Path, page: usize) -> Vec<u64> {
        let query = folded_words(&self.filter_text);
        let mut shown: Vec<&Note> = self
            .notes(path)
            .iter()
            .filter(|note| !self.this_page_only || note.anchor.page as usize == page)
            .filter(|note| {
                self.filter_tag
                    .as_ref()
                    .is_none_or(|tag| note.tags.iter().any(|own| own.eq_ignore_ascii_case(tag)))
            })
            .filter(|note| matches_query(note, &query))
            .collect();
        shown.sort_by(|a, b| {
            let position = |note: &Note| {
                (
                    note.anchor.page,
                    (note.anchor.rect[1] * 1000.0) as i32,
                    (note.anchor.rect[0] * 1000.0) as i32,
                )
            };
            b.pinned
                .cmp(&a.pinned)
                .then(position(a).cmp(&position(b)))
                .then(a.created.cmp(&b.created))
        });
        shown.into_iter().map(|note| note.id).collect()
    }

    fn document_mut(&mut self, path: &Path) -> &mut DocumentNotes {
        self.documents.entry(path.to_path_buf()).or_default()
    }

    fn save(&self, path: &Path) {
        if let Some(document) = self.documents.get(path) {
            if let Some(fingerprint) = &document.fingerprint {
                notes_store::save(fingerprint, path, &document.notes);
            }
        }
    }

    /// Adds a note and stores it. Returns its id.
    pub(in crate::app) fn add(&mut self, path: &Path, anchor: Anchor) -> u64 {
        let document = self.document_mut(path);
        let id = notes_store::new_id(|id| document.notes.iter().any(|note| note.id == id));
        let now = notes_store::now();
        document.notes.push(Note {
            id,
            anchor,
            text: String::new(),
            tags: Vec::new(),
            pinned: false,
            created: now,
            modified: now,
        });
        document.status.insert(id, AnchorStatus::Unchecked);
        self.save(path);
        self.selected = Some(id);
        self.focus_editor = true;
        id
    }

    /// Changes a note in memory; it is stored a moment after the last edit,
    /// so typing does not write a file at every key.
    pub(in crate::app) fn edit_later(
        &mut self,
        path: &Path,
        id: u64,
        change: impl FnOnce(&mut Note),
    ) {
        let document = self.document_mut(path);
        if let Some(note) = document.notes.iter_mut().find(|note| note.id == id) {
            change(note);
            note.modified = notes_store::now();
            self.dirty = Some((path.to_path_buf(), Instant::now()));
        }
    }

    /// Stores edits that wait, once they are `after` old (or at once with zero).
    pub(in crate::app) fn flush(&mut self, after: Duration) {
        if let Some((path, at)) = self.dirty.clone() {
            if at.elapsed() >= after {
                self.save(&path);
                self.dirty = None;
            }
        }
    }

    pub(in crate::app) fn is_dirty(&self) -> bool {
        self.dirty.is_some()
    }

    /// Changes a note and stores it.
    pub(in crate::app) fn edit(&mut self, path: &Path, id: u64, change: impl FnOnce(&mut Note)) {
        let document = self.document_mut(path);
        if let Some(note) = document.notes.iter_mut().find(|note| note.id == id) {
            change(note);
            note.modified = notes_store::now();
        }
        self.save(path);
    }

    pub(in crate::app) fn delete(&mut self, path: &Path, id: u64) {
        let document = self.document_mut(path);
        document.notes.retain(|note| note.id != id);
        document.status.remove(&id);
        if self.selected == Some(id) {
            self.selected = None;
        }
        self.confirm_delete = None;
        self.save(path);
    }

    /// The text of a note's rectangle has arrived.
    pub(in crate::app) fn anchor_text(&mut self, path: &Path, id: u64, text: Option<String>) {
        let awaiting = self.awaiting_excerpt.remove(&id);
        let document = self.document_mut(path);
        let Some(note) = document.notes.iter_mut().find(|note| note.id == id) else {
            return;
        };
        if awaiting {
            // The note was just made on a selection (or re-anchored to one):
            // what the rectangle holds is the text it belongs to.
            let page = note.anchor.page;
            let rect = note.anchor.rect;
            let excerpt = text.unwrap_or_default();
            let kind = if excerpt.trim().is_empty() {
                AnchorKind::Region
            } else {
                AnchorKind::Text
            };
            let structure = (
                note.anchor.structure_id.take(),
                note.anchor.structure_label.take(),
            );
            note.anchor = Anchor::new(kind, page, rect, &excerpt);
            (note.anchor.structure_id, note.anchor.structure_label) = structure;
            document.status.insert(id, AnchorStatus::Attached);
            self.save(path);
            return;
        }
        let status = match text.as_deref().map(|found| note.anchor.holds(found)) {
            Some(Some(false)) | None => AnchorStatus::Detached,
            Some(Some(true) | None) => AnchorStatus::Attached,
        };
        document.status.insert(id, status);
    }

    /// Notes to ask the worker about next: text anchors not checked yet.
    fn to_check(&self, path: &Path) -> Vec<(u64, u32, [f32; 4])> {
        let Some(document) = self.documents.get(path) else {
            return Vec::new();
        };
        let outstanding = document
            .status
            .values()
            .filter(|status| **status == AnchorStatus::Requested)
            .count();
        let budget = CHECKS_PER_FRAME.min(MAX_OUTSTANDING_CHECKS.saturating_sub(outstanding));
        document
            .notes
            .iter()
            .filter(|note| {
                matches!(note.anchor.kind, AnchorKind::Text | AnchorKind::Structure)
                    && document
                        .status
                        .get(&note.id)
                        .copied()
                        .unwrap_or(AnchorStatus::Unchecked)
                        == AnchorStatus::Unchecked
            })
            .take(budget)
            .map(|note| (note.id, note.anchor.page, note.anchor.rect))
            .collect()
    }

    fn mark_requested(&mut self, path: &Path, id: u64) {
        self.document_mut(path)
            .status
            .insert(id, AnchorStatus::Requested);
    }
}

/// Lower-case words of a filter text, folded as formula search folds them
/// (so `x^2` finds a note that says `x²`).
fn folded_words(text: &str) -> Vec<Vec<char>> {
    text.split_whitespace()
        .map(|word| formula::query(word, false))
        .filter(|word| !word.is_empty())
        .collect()
}

/// Whether every word of the filter is somewhere in the note: its text, tags
/// or excerpt.
fn matches_query(note: &Note, words: &[Vec<char>]) -> bool {
    if words.is_empty() {
        return true;
    }
    let haystack = format!(
        "{} {} {}",
        note.text,
        note.tags.join(" "),
        note.anchor.excerpt
    );
    let chars: Vec<char> = haystack.chars().collect();
    let hay = formula::fold_with_origin(&chars, false).0;
    words.iter().all(|word| {
        hay.windows(word.len())
            .any(|window| window == word.as_slice())
    })
}

impl NotesState {
    /// Reads the stored notes of the document the first time it is seen.
    fn load(&mut self, path: &Path) {
        let document = self.document_mut(path);
        if document.fingerprint.is_some() {
            return;
        }
        document.fingerprint = notes_store::fingerprint(path);
        if let Some(fingerprint) = &document.fingerprint {
            document.notes = notes_store::load(fingerprint);
        }
        document.status.clear();
    }

    fn expect_excerpt(&mut self, id: u64) {
        self.awaiting_excerpt.insert(id);
    }
}

impl DdPdfApp {
    /// The document is ready: its notes are read and their anchors checked.
    pub(in crate::app) fn restore_notes(&mut self) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        self.notes.forget_outstanding(&path);
        self.notes.load(&path);
    }

    /// Checks that the text of every note is still inside its anchor.
    pub(in crate::app) fn drive_note_checks(&mut self) {
        self.notes.flush(Duration::from_millis(800));
        if !self.document_ready || self.page_count == 0 {
            return;
        }
        let (Some(path), Some(worker)) = (self.document_path.clone(), self.worker.as_ref()) else {
            return;
        };
        for (id, page, rect) in self.notes.to_check(&path) {
            if worker
                .check_anchor(self.generation, id, page as usize, rect)
                .is_err()
            {
                return;
            }
            self.notes.mark_requested(&path, id);
        }
    }

    pub(in crate::app) fn record_anchor_text(&mut self, note: u64, text: Option<String>) {
        if let Some(path) = self.document_path.clone() {
            self.notes.anchor_text(&path, note, text);
        }
    }

    pub(in crate::app) fn notes_in_progress(&self) -> bool {
        self.notes.is_dirty()
            || self
                .document_path
                .as_ref()
                .is_some_and(|path| self.notes.needs_check(path))
    }

    pub(in crate::app) fn open_notes_panel(&mut self) {
        self.settings.sidebar_mode = SidebarMode::Notes;
        self.settings.show_sidebar = true;
        self.settings.sidebar_collapsed = false;
    }

    /// A note on the page at a point (fractions of the page).
    pub(in crate::app) fn add_note_at(&mut self, page: usize, point: [f32; 2]) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let [x, y] = point;
        let rect = [x, y, (x + 0.03).min(1.0), (y + 0.02).min(1.0)];
        let anchor = Anchor::new(AnchorKind::Page, page as u32, rect, "");
        self.notes.add(&path, anchor);
        self.open_notes_panel();
    }

    /// A note on the rectangle the reader selected; the text in it is read
    /// from the page and kept with the note.
    pub(in crate::app) fn add_note_to_selection(&mut self) {
        let (Some(path), Some(selection)) = (self.document_path.clone(), self.text_selection)
        else {
            return;
        };
        let raw = self.display_rect_to_pdf_rect(self.views.view(selection.slot), selection.bounds);
        let rect = [
            raw[0].min(raw[2]),
            raw[1].min(raw[3]),
            raw[0].max(raw[2]),
            raw[1].max(raw[3]),
        ];
        let anchor = Anchor::new(AnchorKind::Region, selection.page_index as u32, rect, "");
        let id = self.notes.add(&path, anchor);
        self.request_excerpt(id, selection.page_index, rect);
        self.text_selection = None;
        self.text_selection_dragging = false;
        self.open_notes_panel();
    }

    /// A note on a recognised section or statement.
    pub(in crate::app) fn add_note_to_structure(
        &mut self,
        item: &crate::math::structure::MathItem,
        rect: [f32; 4],
    ) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let mut anchor = Anchor::new(AnchorKind::Structure, item.page, rect, &item.evidence);
        anchor.structure_id = Some(item.id());
        anchor.structure_label = Some(item.label.clone());
        self.notes.add(&path, anchor);
        self.open_notes_panel();
    }

    /// Moves a note to the rectangle now selected, and reads its text again.
    pub(in crate::app) fn reanchor_note(&mut self, id: u64) {
        let (Some(path), Some(selection)) = (self.document_path.clone(), self.text_selection)
        else {
            self.status = "Select a rectangle on the page first, then re-anchor".to_owned();
            return;
        };
        let raw = self.display_rect_to_pdf_rect(self.views.view(selection.slot), selection.bounds);
        let rect = [
            raw[0].min(raw[2]),
            raw[1].min(raw[3]),
            raw[0].max(raw[2]),
            raw[1].max(raw[3]),
        ];
        self.notes.edit(&path, id, |note| {
            note.anchor.page = selection.page_index as u32;
            note.anchor.rect = rect;
            note.anchor.kind = AnchorKind::Region;
        });
        self.request_excerpt(id, selection.page_index, rect);
        self.text_selection = None;
        self.text_selection_dragging = false;
    }

    fn request_excerpt(&mut self, id: u64, page: usize, rect: [f32; 4]) {
        let Some(worker) = self.worker.as_ref() else {
            return;
        };
        match worker.check_anchor(self.generation, id, page, rect) {
            Ok(()) => self.notes.expect_excerpt(id),
            // The note stays a region note: the text could not be read now.
            Err(error) => self.last_error = Some(error),
        }
    }

    /// Shows the note: its page, at its place, chosen in the list.
    pub(in crate::app) fn go_to_note(&mut self, id: u64) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let Some(anchor) = self.notes.note(&path, id).map(|note| note.anchor.clone()) else {
            return;
        };
        self.notes.selected = Some(id);
        let [x0, y0, x1, y1] = anchor.rect;
        self.go_to_page_at(anchor.page as usize, (x0 + x1) * 0.5, (y0 + y1) * 0.5);
    }
}

impl NotesState {
    fn needs_check(&self, path: &Path) -> bool {
        self.documents.get(path).is_some_and(|document| {
            document.notes.iter().any(|note| {
                matches!(note.anchor.kind, AnchorKind::Text | AnchorKind::Structure)
                    && matches!(
                        document
                            .status
                            .get(&note.id)
                            .copied()
                            .unwrap_or(AnchorStatus::Unchecked),
                        AnchorStatus::Unchecked | AnchorStatus::Requested
                    )
            })
        })
    }
}

impl DdPdfApp {
    /// The note markers of one page: a small tag at the top left of each
    /// note's anchor, and the anchor's outline for the note chosen in the list.
    pub(in crate::app) fn draw_note_markers(
        &mut self,
        ui: &mut egui::Ui,
        view: PageView,
        page_index: usize,
        image_rect: Rect,
    ) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        let on_page: Vec<(u64, [f32; 4], AnchorStatus, String)> = self
            .notes
            .notes(&path)
            .iter()
            .filter(|note| note.anchor.page as usize == page_index)
            .map(|note| {
                (
                    note.id,
                    note.anchor.rect,
                    self.notes.status(&path, note.id),
                    note.text.lines().next().unwrap_or("").to_owned(),
                )
            })
            .collect();
        for (id, rect, status, first_line) in on_page {
            if !self.view_shows(view, rect) {
                continue;
            }
            let [x0, y0, x1, y1] = self.transform_pdf_bounds(view, rect);
            let area = Rect::from_min_max(
                egui::pos2(
                    image_rect.left() + x0 * image_rect.width(),
                    image_rect.top() + y0 * image_rect.height(),
                ),
                egui::pos2(
                    image_rect.left() + x1 * image_rect.width(),
                    image_rect.top() + y1 * image_rect.height(),
                ),
            );
            let detached = status == AnchorStatus::Detached;
            let colour = if detached {
                Color32::from_rgb(200, 90, 70)
            } else {
                Color32::from_rgb(235, 170, 40)
            };
            if self.notes.selected == Some(id) {
                ui.painter()
                    .rect_stroke(area, 2.0, egui::Stroke::new(1.5_f32, colour));
            }
            let marker = Rect::from_min_size(
                egui::pos2(area.left() - 4.0, area.top() - 4.0),
                Vec2::splat(15.0),
            );
            let response = ui.interact(
                marker,
                egui::Id::new(("note_marker", self.generation, id)),
                egui::Sense::click(),
            );
            ui.painter().rect_filled(marker, 3.0, colour);
            let ink = Color32::from_rgb(40, 30, 10);
            for (dy, width) in [(4.0, 8.0), (7.5, 8.0), (11.0, 5.0)] {
                ui.painter().hline(
                    (marker.left() + 3.5)..=(marker.left() + 3.5 + width),
                    marker.top() + dy,
                    egui::Stroke::new(1.0_f32, ink),
                );
            }
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                let tip = if detached {
                    format!("{first_line}\n(detached: its text moved)")
                } else if first_line.is_empty() {
                    "(empty note)".to_owned()
                } else {
                    first_line
                };
                response
                    .clone()
                    .on_hover_text(crate::math::formula::readable(&tip));
            }
            if response.clicked() {
                self.notes.selected = Some(id);
                self.open_notes_panel();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with(path: &Path) -> NotesState {
        // No fingerprint, so nothing is written to the configuration folder.
        let mut state = NotesState::default();
        state.document_mut(path);
        state
    }

    fn add(state: &mut NotesState, path: &Path, page: u32, y: f32, text: &str) -> u64 {
        let anchor = Anchor::new(
            AnchorKind::Text,
            page,
            [0.1, y, 0.5, y + 0.1],
            "prime order",
        );
        let id = state.add(path, anchor);
        state.edit(path, id, |note| note.text = text.to_owned());
        id
    }

    #[test]
    fn notes_list_pinned_first_then_in_reading_order() {
        let path = Path::new("book.pdf");
        let mut state = state_with(path);
        let late = add(&mut state, path, 9, 0.2, "late");
        let early_low = add(&mut state, path, 2, 0.6, "early low");
        let early_high = add(&mut state, path, 2, 0.1, "early high");
        assert_eq!(state.visible(path, 0), vec![early_high, early_low, late]);
        state.edit(path, late, |note| note.pinned = true);
        assert_eq!(state.visible(path, 0), vec![late, early_high, early_low]);
    }

    #[test]
    fn filters_by_page_tag_and_words_in_any_spelling() {
        let path = Path::new("book.pdf");
        let mut state = state_with(path);
        let a = add(&mut state, path, 1, 0.1, "Check x² + y² = 1 here");
        let b = add(&mut state, path, 2, 0.1, "A question about groups");
        state.edit(path, b, |note| note.tags.push("Question".to_owned()));
        // The filter folds like formula search: x², x2 and x^2 are one text.
        state.filter_text = "x^2 y2".to_owned();
        assert_eq!(state.visible(path, 0), vec![a]);
        state.filter_text = "z^2".to_owned();
        assert_eq!(state.visible(path, 0), Vec::<u64>::new());
        state.filter_text.clear();
        state.filter_tag = Some("question".to_owned());
        assert_eq!(state.visible(path, 0), vec![b]);
        state.filter_tag = None;
        state.this_page_only = true;
        assert_eq!(state.visible(path, 1), vec![a]);
        assert_eq!(state.tags(path), vec!["Question".to_owned()]);
    }

    #[test]
    fn a_note_made_on_a_selection_keeps_its_text_and_is_never_silently_moved() {
        let path = Path::new("book.pdf");
        let mut state = state_with(path);
        let id = state.add(
            path,
            Anchor::new(AnchorKind::Region, 3, [0.1, 0.1, 0.6, 0.2], ""),
        );
        state.expect_excerpt(id);
        state.anchor_text(
            path,
            id,
            Some("Every group of prime order is cyclic.".to_owned()),
        );
        let note = state.note(path, id).expect("note");
        assert_eq!(note.anchor.kind, AnchorKind::Text);
        assert_eq!(note.anchor.rect, [0.1, 0.1, 0.6, 0.2]);
        assert_eq!(state.status(path, id), AnchorStatus::Attached);
        // A later check: the same text is there, then it is not.
        state.anchor_text(
            path,
            id,
            Some("Every group of prime order is cyclic.".to_owned()),
        );
        assert_eq!(state.status(path, id), AnchorStatus::Attached);
        state.anchor_text(path, id, Some("Definition 2.3. A ring is ...".to_owned()));
        assert_eq!(state.status(path, id), AnchorStatus::Detached);
        // Detached: the note is where it was, not somewhere else.
        assert_eq!(
            state.note(path, id).expect("note").anchor.rect,
            [0.1, 0.1, 0.6, 0.2]
        );
        // An empty selection is a region.
        let empty = state.add(
            path,
            Anchor::new(AnchorKind::Region, 3, [0.1, 0.5, 0.6, 0.6], ""),
        );
        state.expect_excerpt(empty);
        state.anchor_text(path, empty, Some("   ".to_owned()));
        assert_eq!(
            state.note(path, empty).expect("note").anchor.kind,
            AnchorKind::Region
        );
    }

    #[test]
    fn deleting_a_note_forgets_it() {
        let path = Path::new("book.pdf");
        let mut state = state_with(path);
        let id = add(&mut state, path, 1, 0.1, "x");
        state.delete(path, id);
        assert!(state.notes(path).is_empty());
        assert_eq!(state.selected, None);
    }
}
