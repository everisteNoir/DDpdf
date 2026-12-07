//! Document commands: export, save a copy, print, new window and copy text.

use crate::app::*;

impl DdPdfApp {
    /// Opens the export dialog, which asks for the pages before the file.
    pub(in crate::app) fn export_document_text(&mut self) {
        if self.document_path.is_none() {
            self.status = "Open a PDF before exporting text".to_owned();
            return;
        }
        self.export_from_input = "1".to_owned();
        self.export_to_input = self.page_count.to_string();
        self.show_export_dialog = true;
    }

    /// Asks where to save and starts the export of the chosen pages.
    pub(in crate::app) fn export_document_text_pages(&mut self, pages: std::ops::Range<usize>) {
        let Some(path) = self.document_path.as_ref() else {
            return;
        };
        let suggested = path
            .file_stem()
            .map(|name| format!("{}.txt", name.to_string_lossy()))
            .unwrap_or_else(|| "document.txt".to_owned());
        let Some(destination) = rfd::FileDialog::new()
            .set_file_name(&suggested)
            .add_filter("Text file", &["txt"])
            .save_file()
        else {
            return;
        };
        if let Some(worker) = self.worker.as_ref() {
            match worker.export_text(self.generation, destination, pages) {
                Ok(()) => {
                    self.pending_text_export = true;
                    self.status = "Extracting text from document…".to_owned();
                    self.last_error = None;
                }
                Err(message) => self.last_error = Some(message),
            }
        }
    }

    pub(in crate::app) fn save_as(&mut self) {
        let Some(source) = self.document_path.clone() else {
            return;
        };
        let default_name = source
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let destination = rfd::FileDialog::new()
            .add_filter("PDF documents", &["pdf"])
            .set_file_name(default_name)
            .save_file();
        let Some(destination) = destination else {
            return;
        };
        let same_file = destination
            .canonicalize()
            .ok()
            .is_some_and(|path| path == source);
        if source == destination || same_file {
            self.status = "Choose a different file name for Save As".to_owned();
            return;
        }
        match std::fs::copy(&source, &destination) {
            Ok(_) => {
                self.status = format!("Saved a copy to {}", destination.display());
                self.settings
                    .recent_files
                    .retain(|item| *item != destination);
                self.settings
                    .recent_files
                    .insert(0, destination.to_string_lossy().into_owned());
                self.settings.recent_files.truncate(12);
            }
            Err(error) => self.last_error = Some(format!("Could not save PDF copy: {error}")),
        }
    }

    pub(in crate::app) fn print_current(&mut self) {
        let Some(path) = self.document_path.clone() else {
            return;
        };
        #[cfg(target_os = "windows")]
        let result = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                "Start-Process -FilePath $env:DDPDF_PRINT_FILE -Verb Print",
            ])
            .env("DDPDF_PRINT_FILE", &path)
            .spawn();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let result = Command::new("lp").arg(&path).spawn();
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        let result: std::io::Result<std::process::Child> = Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Printing is not supported on this platform",
        ));

        match result {
            Ok(_) => self.status = "Sent the document to the system print handler".to_owned(),
            Err(error) => self.last_error = Some(format!("Could not start printing: {error}")),
        }
    }

    pub(in crate::app) fn open_new_window(&mut self) {
        let executable = match std::env::current_exe() {
            Ok(path) => path,
            Err(error) => {
                self.last_error = Some(format!("Could not locate DDpdf executable: {error}"));
                return;
            }
        };
        let new_session_id = new_session_window_id();
        let mut command = Command::new(executable);
        command.arg(SESSION_WINDOW_ARGUMENT).arg(new_session_id);
        if let Some(path) = &self.document_path {
            command.arg(path);
        }
        match command.spawn() {
            Ok(_) => self.status = "Opened a new DDpdf window".to_owned(),
            Err(error) => self.last_error = Some(format!("Could not open a new window: {error}")),
        }
    }

    /// A temporary file to hold an attachment that is opened as a tab.
    fn attachment_temp_path(&self, name: &str) -> Option<PathBuf> {
        let directory = std::env::temp_dir().join("ddpdf-attachments");
        std::fs::create_dir_all(&directory).ok()?;
        Some(directory.join(format!(
            "{}-{}",
            self.generation,
            safe_attachment_filename(name)
        )))
    }

    /// Opens an embedded PDF (one of the document's attachments) as a new tab.
    pub(in crate::app) fn open_attachment_in_tab(&mut self, index: u16, name: &str) {
        if !self.allow_or_block("opening an embedded file") {
            return;
        }
        let Some(destination) = self.attachment_temp_path(name) else {
            self.last_error = Some("Could not make a temporary file".to_owned());
            return;
        };
        if let Some(worker) = self.worker.as_ref() {
            match worker.save_attachment(self.generation, index, destination.clone()) {
                Ok(()) => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_add(1);
                    self.pending_open_attachment = Some(destination);
                    self.status = format!("Opening '{name}'…");
                    self.last_error = None;
                }
                Err(message) => self.last_error = Some(message),
            }
        }
    }

    /// A click on a file-attachment icon: a PDF opens as a tab, any other file is saved.
    pub(in crate::app) fn use_page_attachment(
        &mut self,
        page_index: usize,
        annotation: u16,
        name: &str,
    ) {
        if !self.allow_or_block("opening an embedded file") {
            return;
        }
        let is_pdf = name.to_ascii_lowercase().ends_with(".pdf");
        let destination = if is_pdf {
            self.attachment_temp_path(name)
        } else {
            rfd::FileDialog::new()
                .set_file_name(safe_attachment_filename(name))
                .save_file()
        };
        let Some(destination) = destination else {
            return;
        };
        if let Some(worker) = self.worker.as_ref() {
            match worker.save_page_attachment(
                self.generation,
                page_index,
                annotation,
                destination.clone(),
            ) {
                Ok(()) => {
                    self.pending_attachment_saves = self.pending_attachment_saves.saturating_add(1);
                    if is_pdf {
                        self.pending_open_attachment = Some(destination);
                    }
                    self.status = format!("Saving '{name}'…");
                    self.last_error = None;
                }
                Err(message) => self.last_error = Some(message),
            }
        }
    }

    pub(in crate::app) fn copy_page_text(&mut self) {
        if self.page_count == 0 {
            return;
        }
        let selection = self.text_selection;
        let (page_index, rect) = selection
            .map(|selection| {
                (
                    selection.page_index,
                    Some(self.display_rect_to_pdf_rect(
                        self.views.view(selection.slot),
                        selection.bounds,
                    )),
                )
            })
            .unwrap_or((self.page_index, None));
        if let Some(worker) = self.worker.as_ref() {
            match worker.extract_text(self.generation, page_index, rect) {
                Ok(()) => {
                    self.pending_copy = true;
                    self.status = "Extracting page text…".to_owned();
                }
                Err(error) => self.last_error = Some(error),
            }
        }
    }
}

/// Turns two 1-based page numbers typed by the user into a range of page indexes.
/// A reversed pair is put in order; a number outside the document gives `None`.
pub(in crate::app) fn parse_page_range(
    from: &str,
    to: &str,
    page_count: usize,
) -> Option<std::ops::Range<usize>> {
    let from: usize = from.trim().parse().ok()?;
    let to: usize = to.trim().parse().ok()?;
    let (first, last) = (from.min(to), from.max(to));
    (first >= 1 && last <= page_count).then(|| first - 1..last)
}

#[cfg(test)]
mod tests {
    use super::parse_page_range;

    #[test]
    fn page_range_is_one_based_and_ordered() {
        assert_eq!(parse_page_range("2", "4", 10), Some(1..4));
        assert_eq!(parse_page_range(" 4 ", "2", 10), Some(1..4));
        assert_eq!(parse_page_range("1", "10", 10), Some(0..10));
    }

    #[test]
    fn page_range_rejects_bad_input() {
        assert_eq!(parse_page_range("0", "3", 10), None);
        assert_eq!(parse_page_range("1", "11", 10), None);
        assert_eq!(parse_page_range("a", "3", 10), None);
        assert_eq!(parse_page_range("", "", 10), None);
    }
}
