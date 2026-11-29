//! The PDF worker thread: request queues, priorities and the event channel.

use super::*;

pub(super) enum ControlRequest {
    Open { generation: u64, path: PathBuf },
    Close { generation: u64 },
    Shutdown,
}

pub(super) enum Request {
    LoadOutline {
        generation: u64,
    },
    LoadMetadata {
        generation: u64,
    },
    LoadAttachments {
        generation: u64,
    },
    LoadSignatures {
        generation: u64,
    },
    Render(PdfRenderRequest),
    Search {
        generation: u64,
        search_id: u64,
        query: String,
        match_case: bool,
        whole_word: bool,
    },
    ExtractText {
        generation: u64,
        page_index: usize,
        normalized_rect: Option<[f32; 4]>,
    },
    ExportText {
        generation: u64,
        destination: PathBuf,
    },
    SaveAttachment {
        generation: u64,
        index: u16,
        destination: PathBuf,
    },
    SaveAllAttachments {
        generation: u64,
        directory: PathBuf,
    },
}

/// Sends worker events to the UI and wakes the UI so it processes them.
///
/// The UI repaints only on demand, so every event must be paired with a wake-up;
/// otherwise a finished render would sit in the channel until the next input event.
#[derive(Clone)]
pub(super) struct EventSender {
    tx: Sender<PdfEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl EventSender {
    /// Returns `false` when the UI side has gone away.
    fn send(&self, event: PdfEvent) -> bool {
        let delivered = self.tx.send(event).is_ok();
        if delivered {
            (self.wake)();
        }
        delivered
    }
}

pub struct PdfWorker {
    // Open/close/shutdown bypass the bounded render queue, so a tab switch is
    // never stuck behind stale page-render requests.
    control_tx: Sender<ControlRequest>,
    request_tx: SyncSender<Request>,
    // Prefetch and document-detail work are deliberately lower priority than
    // visible rendering, search and user-triggered extraction.
    background_tx: SyncSender<Request>,
    // Rung after every queued request or control message. The idle worker
    // blocks on it instead of polling, so it costs nothing while nothing happens.
    wake_tx: Sender<()>,
    event_rx: Receiver<PdfEvent>,
}

impl PdfWorker {
    /// `wake` is called after each event is queued, so the UI can repaint and
    /// collect it without polling.
    pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (control_tx, control_rx) = mpsc::channel::<ControlRequest>();
        let (request_tx, request_rx) = mpsc::sync_channel::<Request>(12);
        let (background_tx, background_rx) = mpsc::sync_channel::<Request>(4);
        let (wake_tx, wake_rx) = mpsc::channel::<()>();
        let (event_tx, event_rx) = mpsc::channel::<PdfEvent>();
        let event_tx = EventSender {
            tx: event_tx,
            wake: Arc::new(wake),
        };

        let startup_error_tx = event_tx.clone();
        let spawn_result = thread::Builder::new()
            .name("ddpdfium-worker".to_owned())
            .spawn(move || worker_main(control_rx, request_rx, background_rx, wake_rx, event_tx));

        if let Err(error) = spawn_result {
            let _ = startup_error_tx.send(PdfEvent::WorkerFailed(format!(
                "Could not start PDF worker: {error}"
            )));
        }

        Self {
            control_tx,
            request_tx,
            background_tx,
            wake_tx,
            event_rx,
        }
    }

    /// Wakes the worker after something was queued for it.
    fn ring(&self) {
        let _ = self.wake_tx.send(());
    }

    pub fn open(&self, generation: u64, path: PathBuf) -> Result<(), String> {
        self.control_tx
            .send(ControlRequest::Open { generation, path })
            .map_err(|error| format!("PDF worker is unavailable: {error}"))?;
        self.ring();
        Ok(())
    }

    pub fn close(&self, generation: u64) -> Result<(), String> {
        self.control_tx
            .send(ControlRequest::Close { generation })
            .map_err(|error| format!("PDF worker is unavailable: {error}"))?;
        self.ring();
        Ok(())
    }

    fn queue_details_request(&self, request: Request) -> Result<(), String> {
        match self.background_tx.try_send(request) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("Background queue is full".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn load_outline(&self, generation: u64) -> Result<(), String> {
        self.queue_details_request(Request::LoadOutline { generation })
    }

    pub fn load_metadata(&self, generation: u64) -> Result<(), String> {
        self.queue_details_request(Request::LoadMetadata { generation })
    }

    pub fn load_attachments(&self, generation: u64) -> Result<(), String> {
        self.queue_details_request(Request::LoadAttachments { generation })
    }

    pub fn load_signatures(&self, generation: u64) -> Result<(), String> {
        self.queue_details_request(Request::LoadSignatures { generation })
    }

    pub fn request_page(&self, request: PdfRenderRequest) -> Result<(), String> {
        match self.request_tx.try_send(Request::Render(request)) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("Render queue is full; retrying shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn prefetch_page(&self, request: PdfRenderRequest) -> Result<(), String> {
        match self.background_tx.try_send(Request::Render(request)) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("Background queue is full".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn search(
        &self,
        generation: u64,
        search_id: u64,
        query: String,
        match_case: bool,
        whole_word: bool,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::Search {
            generation,
            search_id,
            query,
            match_case,
            whole_word,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn extract_text(
        &self,
        generation: u64,
        page_index: usize,
        normalized_rect: Option<[f32; 4]>,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::ExtractText {
            generation,
            page_index,
            normalized_rect,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn export_text(&self, generation: u64, destination: PathBuf) -> Result<(), String> {
        match self.request_tx.try_send(Request::ExportText {
            generation,
            destination,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn save_attachment(
        &self,
        generation: u64,
        index: u16,
        destination: PathBuf,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::SaveAttachment {
            generation,
            index,
            destination,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn save_all_attachments(&self, generation: u64, directory: PathBuf) -> Result<(), String> {
        match self.request_tx.try_send(Request::SaveAllAttachments {
            generation,
            directory,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn try_event(&self) -> Option<PdfEvent> {
        self.event_rx.try_recv().ok()
    }
}

impl Drop for PdfWorker {
    fn drop(&mut self) {
        let _ = self.control_tx.send(ControlRequest::Shutdown);
        self.ring();
    }
}

pub(super) fn worker_main(
    control_rx: Receiver<ControlRequest>,
    request_rx: Receiver<Request>,
    background_rx: Receiver<Request>,
    wake_rx: Receiver<()>,
    event_tx: EventSender,
) {
    let bindings = match bind_pdfium() {
        Ok(bindings) => bindings,
        Err(message) => {
            let _ = event_tx.send(PdfEvent::WorkerFailed(message));
            return;
        }
    };

    // Pdfium and its document remain owned by this one worker thread. The UI only
    // receives owned RGBA buffers; no PDFium handle crosses a thread boundary.
    let pdfium = Pdfium::new(bindings);
    let mut document: Option<PdfDocument<'_>> = None;
    let mut active_generation = 0_u64;
    // A page containing form widgets cannot use PdfRenderConfig's custom
    // matrix+clip path. Remember that fact per document generation so one
    // unsupported page does not repeatedly inspect annotations for every tile.
    let mut tile_unsupported_pages: std::collections::HashSet<(u64, usize)> =
        std::collections::HashSet::new();

    loop {
        // Always apply pending control messages before taking another render job.
        // This makes tab switches responsive even if the old document had several
        // queued prefetch renders waiting behind the current PDFium operation.
        let mut latest_control = None;
        while let Ok(control) = control_rx.try_recv() {
            match control {
                ControlRequest::Shutdown => return,
                other => latest_control = Some(other),
            }
        }
        // Multi-select/open-session flows can enqueue several Open commands in
        // one UI frame. Only the newest document is active; skip opening files
        // that are already superseded before PDFium even starts loading them.
        if let Some(control) = latest_control {
            match control {
                ControlRequest::Shutdown => return,
                ControlRequest::Close { generation } => {
                    active_generation = generation;
                    document = None;
                    tile_unsupported_pages.clear();
                }
                ControlRequest::Open { generation, path } => {
                    active_generation = generation;
                    document = None;
                    tile_unsupported_pages.clear();
                    match pdfium.load_pdf_from_file(&path, None) {
                        Ok(loaded) => {
                            let page_count = usize::from(loaded.pages().len());
                            let fallback_size = first_page_size(&loaded);
                            document = Some(loaded);
                            let _ = event_tx.send(PdfEvent::DocumentOpened {
                                generation,
                                page_count,
                                first_page_size: fallback_size,
                            });
                        }
                        Err(error) => {
                            let _ = event_tx.send(PdfEvent::DocumentOpenFailed {
                                generation,
                                message: format!("Could not open PDF: {error:?}"),
                            });
                        }
                    }
                }
            }
        }

        let request = match receive_worker_request(&request_rx, &background_rx) {
            WorkerRequestPoll::Request(request) => request,
            // An empty queue is the normal idle state between page renders.
            // Keep the worker alive so a later Open/Render request can reuse
            // the same PDFium binding and thread.
            WorkerRequestPoll::Idle => {
                // Sleep until the UI queues something. A ring that arrived while
                // the queues were being checked is still pending, so no work is
                // missed; drain the extra rings so one batch wakes us once.
                if wake_rx.recv().is_err() {
                    return;
                }
                while wake_rx.try_recv().is_ok() {}
                continue;
            }
            // Exit only after both request senders have been dropped. Normal
            // application shutdown is handled by ControlRequest::Shutdown.
            WorkerRequestPoll::Disconnected => break,
        };
        match request {
            Request::LoadOutline { generation } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let outline = collect_outline(document);
                let _ = event_tx.send(PdfEvent::OutlineLoaded {
                    generation,
                    outline,
                });
            }
            Request::LoadMetadata { generation } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let metadata = collect_metadata(document);
                let _ = event_tx.send(PdfEvent::MetadataLoaded {
                    generation,
                    metadata,
                });
            }
            Request::LoadAttachments { generation } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let attachments = collect_attachments(document);
                let _ = event_tx.send(PdfEvent::AttachmentsLoaded {
                    generation,
                    attachments,
                });
            }
            Request::LoadSignatures { generation } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let signatures = collect_signatures(document);
                let _ = event_tx.send(PdfEvent::SignaturesLoaded {
                    generation,
                    signatures,
                });
            }
            Request::Render(request) => {
                if request.generation != active_generation {
                    continue;
                }
                if request.tile.is_some()
                    && tile_unsupported_pages.contains(&(request.generation, request.page_index))
                {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                match render_page(document, request) {
                    Ok((image, page_size, links)) => {
                        let _ = event_tx.send(PdfEvent::PageRendered {
                            request,
                            image,
                            page_size,
                            links,
                        });
                    }
                    Err(message)
                        if request.tile.is_some()
                            && message == TILE_RENDER_UNSUPPORTED_FORM_WIDGETS =>
                    {
                        tile_unsupported_pages.insert((request.generation, request.page_index));
                        let _ = event_tx.send(PdfEvent::TileRenderingUnsupported {
                            generation: request.generation,
                            page_index: request.page_index,
                        });
                    }
                    Err(message) => {
                        let _ = event_tx.send(PdfEvent::PageRenderFailed { request, message });
                    }
                }
            }
            Request::Search {
                generation,
                search_id,
                query,
                match_case,
                whole_word,
            } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let hits = search_document(document, &query, match_case, whole_word);
                let _ = event_tx.send(PdfEvent::SearchCompleted {
                    generation,
                    search_id,
                    hits,
                });
            }
            Request::ExtractText {
                generation,
                page_index,
                normalized_rect,
            } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let text = u16::try_from(page_index)
                    .ok()
                    .and_then(|page_number| document.pages().get(page_number).ok())
                    .and_then(|page| {
                        let page_text = page.text().ok()?;
                        let Some([x0, y0, x1, y1]) = normalized_rect else {
                            return Some(page_text.all());
                        };
                        let page_width = page.width().value.max(1.0);
                        let page_height = page.height().value.max(1.0);
                        let left = x0.min(x1).clamp(0.0, 1.0) * page_width;
                        let right = x0.max(x1).clamp(0.0, 1.0) * page_width;
                        let bottom = (1.0 - y0.max(y1).clamp(0.0, 1.0)) * page_height;
                        let top = (1.0 - y0.min(y1).clamp(0.0, 1.0)) * page_height;
                        Some(
                            page_text
                                .inside_rect(PdfRect::new_from_values(bottom, left, top, right)),
                        )
                    })
                    .unwrap_or_default();
                let _ = event_tx.send(PdfEvent::TextExtracted {
                    generation,
                    page_index,
                    text,
                });
            }
            Request::ExportText {
                generation,
                destination,
            } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let export_result = (|| -> Result<usize, String> {
                    let file = std::fs::File::create(&destination)
                        .map_err(|error| format!("Could not create text export: {error}"))?;
                    let mut writer = std::io::BufWriter::new(file);
                    let page_count = usize::from(document.pages().len());
                    for page_index in 0..page_count {
                        let page_number = u16::try_from(page_index)
                            .map_err(|_| "Document exceeds PDFium page index range".to_owned())?;
                        let page = document.pages().get(page_number).map_err(|error| {
                            format!("Could not read page {}: {error:?}", page_index + 1)
                        })?;
                        let text = page
                            .text()
                            .map(|page_text| page_text.all())
                            .unwrap_or_default();
                        writeln!(writer, "===== Page {} =====", page_index + 1)
                            .and_then(|_| writer.write_all(text.as_bytes()))
                            .and_then(|_| writer.write_all(b"\n\n"))
                            .map_err(|error| format!("Could not write text export: {error}"))?;
                    }
                    writer
                        .flush()
                        .map_err(|error| format!("Could not finish text export: {error}"))?;
                    Ok(page_count)
                })();
                match export_result {
                    Ok(page_count) => {
                        let _ = event_tx.send(PdfEvent::DocumentTextExported {
                            generation,
                            path: destination,
                            page_count,
                        });
                    }
                    Err(message) => {
                        let _ = event_tx.send(PdfEvent::DocumentTextExportFailed {
                            generation,
                            message,
                        });
                    }
                }
            }
            Request::SaveAttachment {
                generation,
                index,
                destination,
            } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let result = document.attachments().get(index).and_then(|attachment| {
                    let name = attachment.name();
                    attachment.save_to_file(&destination).map(|()| name)
                });
                match result {
                    Ok(name) => {
                        let _ = event_tx.send(PdfEvent::AttachmentSaved {
                            generation,
                            name,
                            path: destination,
                        });
                    }
                    Err(error) => {
                        let _ = event_tx.send(PdfEvent::AttachmentSaveFailed {
                            generation,
                            message: format!("Could not save embedded attachment: {error:?}"),
                        });
                    }
                }
            }
            Request::SaveAllAttachments {
                generation,
                directory,
            } => {
                if generation != active_generation {
                    continue;
                }
                let Some(document) = document.as_ref() else {
                    continue;
                };
                let mut saved_count = 0_usize;
                let mut failures = Vec::new();
                if let Err(error) = std::fs::create_dir_all(&directory) {
                    failures.push(format!("Could not create output folder: {error}"));
                } else {
                    for attachment in document.attachments().iter() {
                        let original_name = attachment.name();
                        let safe_name = safe_attachment_filename(&original_name);
                        let destination = unique_attachment_path(&directory, &safe_name);
                        match attachment.save_to_file(&destination) {
                            Ok(()) => saved_count += 1,
                            Err(error) => failures.push(format!("{}: {error:?}", original_name)),
                        }
                        // Keep the report bounded for unusual PDFs with huge attachment lists.
                        if failures.len() >= 100 {
                            failures.push("Additional failures omitted".to_owned());
                            break;
                        }
                    }
                }
                let _ = event_tx.send(PdfEvent::AttachmentsSaved {
                    generation,
                    saved_count,
                    failures,
                    directory,
                });
            }
        }
    }
}

pub(super) enum WorkerRequestPoll {
    Request(Request),
    /// No work arrived before the short wait expired; the worker remains alive.
    Idle,
    /// Both request producers have gone away; the worker can terminate.
    Disconnected,
}

pub(super) fn receive_worker_request(
    priority_rx: &Receiver<Request>,
    background_rx: &Receiver<Request>,
) -> WorkerRequestPoll {
    // Always prefer visible-page work when both queues contain requests.
    match priority_rx.try_recv() {
        Ok(request) => return WorkerRequestPoll::Request(request),
        Err(TryRecvError::Empty) => {}
        Err(TryRecvError::Disconnected) => {
            return match background_rx.try_recv() {
                Ok(request) => WorkerRequestPoll::Request(request),
                Err(TryRecvError::Empty) => WorkerRequestPoll::Idle,
                Err(TryRecvError::Disconnected) => WorkerRequestPoll::Disconnected,
            };
        }
    }

    // Both queues are empty. This is NOT a shutdown signal: the worker simply
    // waits for the next ring (see `worker_main`).
    match background_rx.try_recv() {
        Ok(request) => WorkerRequestPoll::Request(request),
        Err(TryRecvError::Empty | TryRecvError::Disconnected) => WorkerRequestPoll::Idle,
    }
}

pub(super) fn bind_pdfium() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            candidates.push(Pdfium::pdfium_platform_library_name_at_path(directory));
        }
    }
    candidates.push(Pdfium::pdfium_platform_library_name_at_path("."));

    let mut errors = Vec::new();
    for candidate in candidates {
        if !candidate.exists() {
            continue;
        }
        match Pdfium::bind_to_library(&candidate) {
            Ok(bindings) => return Ok(bindings),
            Err(error) => errors.push(format!("{}: {error:?}", candidate.display())),
        }
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => Ok(bindings),
        Err(error) => {
            errors.push(format!("system lookup: {error:?}"));
            Err(format!(
                "Could not load PDFium. Put the matching 64-bit pdfium.dll beside DDpdf.exe. Tried: {}",
                errors.join("; ")
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;
    use std::sync::mpsc;

    fn render_request(page_index: usize) -> PdfRenderRequest {
        PdfRenderRequest {
            generation: 1,
            page_index,
            target_width: 1200,
            color_mode: ColorMode::Original,
            color_options: ColorOptionsKey {
                preserve_color_pixels: true,
                text_rgb: [0, 0, 0],
                background_rgb: [255, 255, 255],
            },
            rotation_quarters: 0,
            mirror_pages: false,
            tile: None,
        }
    }

    #[test]
    fn visible_render_is_selected_before_background_prefetch() {
        let (visible_tx, visible_rx) = mpsc::sync_channel(2);
        let (background_tx, background_rx) = mpsc::sync_channel(2);
        visible_tx
            .send(Request::Render(render_request(7)))
            .expect("visible queue should accept test request");
        background_tx
            .send(Request::Render(render_request(8)))
            .expect("background queue should accept test request");

        let selected = receive_worker_request(&visible_rx, &background_rx);
        assert!(
            matches!(selected, WorkerRequestPoll::Request(Request::Render(request)) if request.page_index == 7)
        );
    }

    #[test]
    fn visible_render_is_selected_before_background_details() {
        let (visible_tx, visible_rx) = mpsc::sync_channel(1);
        let (background_tx, background_rx) = mpsc::sync_channel(1);
        background_tx
            .send(Request::LoadOutline { generation: 8 })
            .expect("background details queue should accept test request");
        visible_tx
            .send(Request::Render(render_request(3)))
            .expect("visible render queue should accept test request");

        let selected = receive_worker_request(&visible_rx, &background_rx);
        assert!(
            matches!(selected, WorkerRequestPoll::Request(Request::Render(request)) if request.page_index == 3)
        );
    }

    #[test]
    fn background_work_runs_when_visible_queue_is_empty() {
        let (_visible_tx, visible_rx) = mpsc::sync_channel(1);
        let (background_tx, background_rx) = mpsc::sync_channel(1);
        background_tx
            .send(Request::LoadOutline { generation: 8 })
            .expect("background queue should accept test request");

        let selected = receive_worker_request(&visible_rx, &background_rx);
        assert!(matches!(
            selected,
            WorkerRequestPoll::Request(Request::LoadOutline { generation: 8 })
        ));
    }

    #[test]
    fn idle_timeout_does_not_terminate_worker_and_later_work_is_received() {
        let (visible_tx, visible_rx) = mpsc::sync_channel(1);
        let (_background_tx, background_rx) = mpsc::sync_channel(1);

        // This reproduces the v0.2.7 regression: an empty queue must not be
        // interpreted as a disconnected worker.
        assert!(matches!(
            receive_worker_request(&visible_rx, &background_rx),
            WorkerRequestPoll::Idle
        ));

        visible_tx
            .send(Request::Render(render_request(12)))
            .expect("worker queue must remain connected after idle timeout");
        assert!(matches!(
            receive_worker_request(&visible_rx, &background_rx),
            WorkerRequestPoll::Request(Request::Render(request)) if request.page_index == 12
        ));
    }

    #[test]
    fn worker_is_disconnected_only_when_both_request_queues_are_closed() {
        let (visible_tx, visible_rx) = mpsc::sync_channel(1);
        let (background_tx, background_rx) = mpsc::sync_channel(1);
        drop(visible_tx);
        drop(background_tx);
        assert!(matches!(
            receive_worker_request(&visible_rx, &background_rx),
            WorkerRequestPoll::Disconnected
        ));
    }
}
