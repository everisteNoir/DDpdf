//! Document commands: export, save a copy, print, new window and copy text.

use crate::app::*;

impl DdPdfApp {
    pub(in crate::app) fn export_document_text(&mut self) {
        let Some(path) = self.document_path.as_ref() else {
            self.status = "Open a PDF before exporting text".to_owned();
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
            match worker.export_text(self.generation, destination) {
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
