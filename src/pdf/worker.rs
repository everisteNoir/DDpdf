use crate::color::{transform_rgba, ColorMode, ColorOptions};
use eframe::egui::{Color32, ColorImage};
use pdfium_render::prelude::*;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{
    self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, TrySendError,
};
use std::sync::Arc;
use std::thread;

const TILE_RENDER_UNSUPPORTED_FORM_WIDGETS: &str = "DDPDF_TILE_UNSUPPORTED_FORM_WIDGETS";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfRenderRequest {
    pub generation: u64,
    pub page_index: usize,
    /// Width of the complete rendered page, including when this is a tile request.
    pub target_width: i32,
    pub color_mode: ColorMode,
    pub color_options: ColorOptionsKey,
    pub rotation_quarters: u8,
    pub mirror_pages: bool,
    /// `None` renders the complete page. `Some` renders only the requested output-pixel tile.
    pub tile: Option<PdfTileSpec>,
}

/// A rectangle in the complete, rotated page raster coordinate space.
/// The renderer allocates only `width × height` pixels for this request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PdfTileSpec {
    pub full_width: i32,
    pub full_height: i32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorOptionsKey {
    pub preserve_color_pixels: bool,
    pub text_rgb: [u8; 3],
    pub background_rgb: [u8; 3],
}

impl From<ColorOptions> for ColorOptionsKey {
    fn from(value: ColorOptions) -> Self {
        Self {
            preserve_color_pixels: value.preserve_color_pixels,
            text_rgb: value.text_rgb,
            background_rgb: value.background_rgb,
        }
    }
}

impl From<ColorOptionsKey> for ColorOptions {
    fn from(value: ColorOptionsKey) -> Self {
        Self {
            preserve_color_pixels: value.preserve_color_pixels,
            text_rgb: value.text_rgb,
            background_rgb: value.background_rgb,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutlineEntry {
    pub title: String,
    pub page_index: Option<usize>,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct AttachmentInfo {
    pub index: u16,
    pub name: String,
    pub size_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct SignatureInfo {
    pub index: u16,
    pub reason: Option<String>,
    pub signing_date: Option<String>,
    pub contents_size: usize,
}

#[derive(Debug, Clone)]
pub struct SearchHit {
    pub page_index: usize,
    pub preview: String,
    /// One or more normalized highlight rectangles in top-left page coordinates.
    pub bounds: Vec<[f32; 4]>,
}

#[derive(Debug, Clone)]
pub enum PdfLinkTarget {
    InternalPage(usize),
    ExternalUri(String),
}

#[derive(Debug, Clone)]
pub struct PdfLinkArea {
    /// Normalized coordinates in top-left origin order: x0, y0, x1, y1.
    pub bounds: [f32; 4],
    pub target: PdfLinkTarget,
}

/// Raster output and clickable link areas produced by rendering one PDF page or tile.
type RenderedPageData = (ColorImage, [f32; 2], Vec<PdfLinkArea>);

#[derive(Debug)]
pub enum PdfEvent {
    DocumentOpened {
        generation: u64,
        page_count: usize,
        first_page_size: [f32; 2],
    },
    OutlineLoaded {
        generation: u64,
        outline: Vec<OutlineEntry>,
    },
    MetadataLoaded {
        generation: u64,
        metadata: Vec<(String, String)>,
    },
    AttachmentsLoaded {
        generation: u64,
        attachments: Vec<AttachmentInfo>,
    },
    SignaturesLoaded {
        generation: u64,
        signatures: Vec<SignatureInfo>,
    },
    DocumentOpenFailed {
        generation: u64,
        message: String,
    },
    PageRendered {
        request: PdfRenderRequest,
        /// Ready for upload: converted on the worker so the UI thread does no
        /// per-pixel work and holds no second copy of the bitmap.
        image: ColorImage,
        page_size: [f32; 2],
        links: Vec<PdfLinkArea>,
    },
    PageRenderFailed {
        request: PdfRenderRequest,
        message: String,
    },
    /// High-resolution tile rendering is intentionally skipped for a page with
    /// interactive form widgets because PDFium's matrix+clip path cannot draw
    /// form data. The full-page preview remains available underneath.
    TileRenderingUnsupported {
        generation: u64,
        page_index: usize,
    },
    SearchCompleted {
        generation: u64,
        search_id: u64,
        hits: Vec<SearchHit>,
    },
    TextExtracted {
        generation: u64,
        page_index: usize,
        text: String,
    },
    DocumentTextExported {
        generation: u64,
        path: PathBuf,
        page_count: usize,
    },
    DocumentTextExportFailed {
        generation: u64,
        message: String,
    },
    AttachmentSaved {
        generation: u64,
        name: String,
        path: PathBuf,
    },
    AttachmentSaveFailed {
        generation: u64,
        message: String,
    },
    AttachmentsSaved {
        generation: u64,
        saved_count: usize,
        failures: Vec<String>,
        directory: PathBuf,
    },
    WorkerFailed(String),
}

enum ControlRequest {
    Open { generation: u64, path: PathBuf },
    Close { generation: u64 },
    Shutdown,
}

enum Request {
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
struct EventSender {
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
    event_rx: Receiver<PdfEvent>,
}

impl PdfWorker {
    /// `wake` is called after each event is queued, so the UI can repaint and
    /// collect it without polling.
    pub fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let (control_tx, control_rx) = mpsc::channel::<ControlRequest>();
        let (request_tx, request_rx) = mpsc::sync_channel::<Request>(12);
        let (background_tx, background_rx) = mpsc::sync_channel::<Request>(4);
        let (event_tx, event_rx) = mpsc::channel::<PdfEvent>();
        let event_tx = EventSender {
            tx: event_tx,
            wake: Arc::new(wake),
        };

        let startup_error_tx = event_tx.clone();
        let spawn_result = thread::Builder::new()
            .name("ddpdfium-worker".to_owned())
            .spawn(move || worker_main(control_rx, request_rx, background_rx, event_tx));

        if let Err(error) = spawn_result {
            let _ = startup_error_tx.send(PdfEvent::WorkerFailed(format!(
                "Could not start PDF worker: {error}"
            )));
        }

        Self {
            control_tx,
            request_tx,
            background_tx,
            event_rx,
        }
    }

    pub fn open(&self, generation: u64, path: PathBuf) -> Result<(), String> {
        self.control_tx
            .send(ControlRequest::Open { generation, path })
            .map_err(|error| format!("PDF worker is unavailable: {error}"))
    }

    pub fn close(&self, generation: u64) -> Result<(), String> {
        self.control_tx
            .send(ControlRequest::Close { generation })
            .map_err(|error| format!("PDF worker is unavailable: {error}"))
    }

    fn queue_details_request(&self, request: Request) -> Result<(), String> {
        match self.background_tx.try_send(request) {
            Ok(()) => Ok(()),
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
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("Render queue is full; retrying shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn prefetch_page(&self, request: PdfRenderRequest) -> Result<(), String> {
        match self.background_tx.try_send(Request::Render(request)) {
            Ok(()) => Ok(()),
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
            Ok(()) => Ok(()),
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
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn export_text(&self, generation: u64, destination: PathBuf) -> Result<(), String> {
        match self.request_tx.try_send(Request::ExportText {
            generation,
            destination,
        }) {
            Ok(()) => Ok(()),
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
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn save_all_attachments(&self, generation: u64, directory: PathBuf) -> Result<(), String> {
        match self.request_tx.try_send(Request::SaveAllAttachments {
            generation,
            directory,
        }) {
            Ok(()) => Ok(()),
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
    }
}

fn worker_main(
    control_rx: Receiver<ControlRequest>,
    request_rx: Receiver<Request>,
    background_rx: Receiver<Request>,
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
            WorkerRequestPoll::Idle => continue,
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

enum WorkerRequestPoll {
    Request(Request),
    /// No work arrived before the short wait expired; the worker remains alive.
    Idle,
    /// Both request producers have gone away; the worker can terminate.
    Disconnected,
}

fn receive_worker_request(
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

    match background_rx.try_recv() {
        Ok(request) => return WorkerRequestPoll::Request(request),
        Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
    }

    // Wait briefly on the visible queue so the loop can re-check the separate
    // control channel (Open/Close/Shutdown) frequently. A timeout is NOT a
    // shutdown signal: it simply means the worker is temporarily idle.
    match priority_rx.recv_timeout(std::time::Duration::from_millis(8)) {
        Ok(request) => WorkerRequestPoll::Request(request),
        Err(RecvTimeoutError::Timeout) => match background_rx.try_recv() {
            Ok(request) => WorkerRequestPoll::Request(request),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => WorkerRequestPoll::Idle,
        },
        Err(RecvTimeoutError::Disconnected) => match background_rx.try_recv() {
            Ok(request) => WorkerRequestPoll::Request(request),
            Err(TryRecvError::Empty) => WorkerRequestPoll::Idle,
            Err(TryRecvError::Disconnected) => WorkerRequestPoll::Disconnected,
        },
    }
}

fn safe_attachment_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
                )
            {
                '_'
            } else {
                character
            }
        })
        .collect();
    let sanitized = sanitized.trim().trim_matches('.').trim().to_owned();
    if sanitized.is_empty() {
        return "attachment.bin".to_owned();
    }
    let stem = sanitized
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0');
    if reserved {
        format!("_{sanitized}")
    } else {
        sanitized
    }
}

fn unique_attachment_path(directory: &std::path::Path, name: &str) -> PathBuf {
    let original = directory.join(name);
    if !original.exists() {
        return original;
    }
    let path = std::path::Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("attachment");
    let extension = path.extension().and_then(|value| value.to_str());
    for suffix in 2..=99_999 {
        let filename = match extension {
            Some(extension) if !extension.is_empty() => format!("{stem} ({suffix}).{extension}"),
            _ => format!("{stem} ({suffix})"),
        };
        let candidate = directory.join(filename);
        if !candidate.exists() {
            return candidate;
        }
    }
    directory.join(format!("{stem}-{}", std::process::id()))
}

fn collect_attachments(document: &PdfDocument<'_>) -> Vec<AttachmentInfo> {
    document
        .attachments()
        .iter()
        .enumerate()
        .map(|(index, attachment)| AttachmentInfo {
            // Pdfium exposes attachment indices as u16.
            index: u16::try_from(index).unwrap_or(u16::MAX),
            name: attachment.name(),
            size_bytes: attachment.len(),
        })
        .collect()
}

fn collect_signatures(document: &PdfDocument<'_>) -> Vec<SignatureInfo> {
    document
        .signatures()
        .iter()
        .enumerate()
        .map(|(index, signature)| SignatureInfo {
            index: u16::try_from(index).unwrap_or(u16::MAX),
            reason: signature.reason(),
            signing_date: signature.signing_date(),
            contents_size: signature.bytes().len(),
        })
        .collect()
}

fn first_page_size(document: &PdfDocument<'_>) -> [f32; 2] {
    document
        .pages()
        .get(0)
        .map(|page| [page.width().value.max(1.0), page.height().value.max(1.0)])
        .unwrap_or([612.0, 792.0])
}

fn collect_outline(document: &PdfDocument<'_>) -> Vec<OutlineEntry> {
    fn append_level<'a>(
        mut current: Option<PdfBookmark<'a>>,
        depth: usize,
        output: &mut Vec<OutlineEntry>,
    ) {
        while let Some(bookmark) = current {
            if output.len() >= 20_000 {
                break;
            }
            // Capture the next sibling before descending into the child branch.
            let next_sibling = bookmark.next_sibling();
            let first_child = bookmark.first_child();
            if let Some(title) = bookmark.title() {
                let page_index = bookmark
                    .destination()
                    .and_then(|destination| destination.page_index().ok())
                    .map(usize::from);
                output.push(OutlineEntry {
                    title,
                    page_index,
                    depth,
                });
            }
            if depth < 64 {
                append_level(first_child, depth.saturating_add(1), output);
            }
            current = next_sibling;
        }
    }

    let mut output = Vec::new();
    append_level(document.bookmarks().root(), 0, &mut output);
    output
}

fn collect_metadata(document: &PdfDocument<'_>) -> Vec<(String, String)> {
    let mut metadata: Vec<(String, String)> = document
        .metadata()
        .iter()
        .map(|tag| {
            let label = match tag.tag_type() {
                PdfDocumentMetadataTagType::Title => "Title",
                PdfDocumentMetadataTagType::Author => "Author",
                PdfDocumentMetadataTagType::Subject => "Subject",
                PdfDocumentMetadataTagType::Keywords => "Keywords",
                PdfDocumentMetadataTagType::Creator => "Creator",
                PdfDocumentMetadataTagType::Producer => "Producer",
                PdfDocumentMetadataTagType::CreationDate => "Creation date",
                PdfDocumentMetadataTagType::ModificationDate => "Modification date",
            };
            (label.to_owned(), tag.value().to_owned())
        })
        .collect();

    if let Ok(first_page) = document.pages().get(0) {
        metadata.push((
            "First page size".to_owned(),
            format!(
                "{:.1} × {:.1} pt",
                first_page.width().value,
                first_page.height().value
            ),
        ));
    }
    metadata
}

fn search_document(
    document: &PdfDocument<'_>,
    query: &str,
    match_case: bool,
    whole_word: bool,
) -> Vec<SearchHit> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }

    let normalized_query = if match_case {
        query.to_owned()
    } else {
        query.to_lowercase()
    };
    let query_chars: Vec<char> = normalized_query.chars().collect();
    let mut hits: Vec<SearchHit> = Vec::new();

    for page_index in 0..usize::from(document.pages().len()) {
        let Ok(page_number) = u16::try_from(page_index) else {
            break;
        };
        let Ok(page) = document.pages().get(page_number) else {
            continue;
        };
        let Ok(page_text) = page.text() else {
            continue;
        };

        let page_width = page.width().value.max(1.0);
        let page_height = page.height().value.max(1.0);
        let mut original_chars = Vec::new();
        let mut glyph_bounds: Vec<Option<[f32; 4]>> = Vec::new();
        for character in page_text.chars().iter() {
            let Some(value) = character.unicode_char() else {
                continue;
            };
            let bounds = character
                .tight_bounds()
                .or_else(|_| character.loose_bounds())
                .ok()
                .map(|rect| {
                    [
                        (rect.left().value / page_width).clamp(0.0, 1.0),
                        (1.0 - rect.top().value / page_height).clamp(0.0, 1.0),
                        (rect.right().value / page_width).clamp(0.0, 1.0),
                        (1.0 - rect.bottom().value / page_height).clamp(0.0, 1.0),
                    ]
                });
            original_chars.push(value);
            glyph_bounds.push(bounds);
        }

        // Keep a one-to-one character map for ordinary case folding. Characters whose
        // lowercase representation expands to multiple codepoints are retained as-is;
        // this avoids corrupting the geometry-to-text index mapping.
        let normalized_chars: Vec<char> = original_chars
            .iter()
            .map(|character| {
                if match_case {
                    *character
                } else {
                    let mut lower = character.to_lowercase();
                    let first = lower.next().unwrap_or(*character);
                    if lower.next().is_some() {
                        *character
                    } else {
                        first
                    }
                }
            })
            .collect();

        if query_chars.len() > normalized_chars.len() {
            continue;
        }

        for match_offset in 0..=normalized_chars.len() - query_chars.len() {
            if normalized_chars[match_offset..match_offset + query_chars.len()] != query_chars {
                continue;
            }
            let match_end = match_offset + query_chars.len();
            if whole_word {
                let before_is_word =
                    match_offset > 0 && is_word_character(normalized_chars[match_offset - 1]);
                let after_is_word = match_end < normalized_chars.len()
                    && is_word_character(normalized_chars[match_end]);
                if before_is_word || after_is_word {
                    continue;
                }
            }

            let preview_start = match_offset.saturating_sub(45);
            let preview_end = (match_end + 75).min(original_chars.len());
            let preview: String = original_chars[preview_start..preview_end]
                .iter()
                .copied()
                .collect();
            let bounds = merge_glyph_bounds(&glyph_bounds[match_offset..match_end]);
            hits.push(SearchHit {
                page_index,
                preview: preview.split_whitespace().collect::<Vec<_>>().join(" "),
                bounds,
            });
            if hits.len() >= 2_000 {
                return hits;
            }
        }
    }
    hits
}

fn merge_glyph_bounds(glyphs: &[Option<[f32; 4]>]) -> Vec<[f32; 4]> {
    let mut lines: Vec<[f32; 4]> = Vec::new();
    for bounds in glyphs.iter().flatten().copied() {
        if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
            continue;
        }
        let center_y = (bounds[1] + bounds[3]) * 0.5;
        if let Some(line) = lines.iter_mut().find(|line| {
            let line_center_y = (line[1] + line[3]) * 0.5;
            (center_y - line_center_y).abs() <= 0.012
        }) {
            line[0] = line[0].min(bounds[0]);
            line[1] = line[1].min(bounds[1]);
            line[2] = line[2].max(bounds[2]);
            line[3] = line[3].max(bounds[3]);
        } else {
            lines.push(bounds);
        }
    }
    lines
}

fn is_word_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

fn collect_page_links(page: &PdfPage<'_>) -> Vec<PdfLinkArea> {
    let width = page.width().value.max(1.0);
    let height = page.height().value.max(1.0);
    let mut result = Vec::new();

    for link in page.links().iter() {
        let Ok(rect) = link.rect() else {
            continue;
        };
        let target = if let Some(destination) = link.destination() {
            destination
                .page_index()
                .ok()
                .map(usize::from)
                .map(PdfLinkTarget::InternalPage)
        } else {
            link.action().and_then(|action| match action {
                PdfAction::Uri(uri) => uri.uri().ok().and_then(|uri| {
                    let safe = uri.starts_with("https://")
                        || uri.starts_with("http://")
                        || uri.starts_with("mailto:");
                    safe.then_some(PdfLinkTarget::ExternalUri(uri))
                }),
                _ => None,
            })
        };
        let Some(target) = target else {
            continue;
        };

        let x0 = (rect.left().value / width).clamp(0.0, 1.0);
        let x1 = (rect.right().value / width).clamp(0.0, 1.0);
        let y0 = (1.0 - rect.top().value / height).clamp(0.0, 1.0);
        let y1 = (1.0 - rect.bottom().value / height).clamp(0.0, 1.0);
        if x1 > x0 && y1 > y0 {
            result.push(PdfLinkArea {
                bounds: [x0, y0, x1, y1],
                target,
            });
        }
    }
    result
}

fn bind_pdfium() -> Result<Box<dyn PdfiumLibraryBindings>, String> {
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

fn render_page(
    document: &PdfDocument<'_>,
    request: PdfRenderRequest,
) -> Result<RenderedPageData, String> {
    let page_number = u16::try_from(request.page_index)
        .map_err(|_| "Page index exceeds PDFium's page-number range".to_owned())?;
    let page = document.pages().get(page_number).map_err(|error| {
        format!(
            "Could not access page {}: {error:?}",
            request.page_index + 1
        )
    })?;
    let page_size = [page.width().value.max(1.0), page.height().value.max(1.0)];

    if let Some(tile) = request.tile {
        return render_page_tile(&page, request, tile, page_size);
    }

    // Reverse byte order makes PDFium write RGBA directly, so `as_rgba_bytes`
    // returns its single buffer copy instead of copying again to swap channels.
    let mut render_config = PdfRenderConfig::new()
        // Page views request at least 420 px; sidebar thumbnails ask for 190 px
        // and are rendered at that size instead of being inflated to 320 px.
        .set_target_width(request.target_width.max(160))
        .set_reverse_byte_order(true);
    let rotation = match request.rotation_quarters % 4 {
        1 => Some(PdfPageRenderRotation::Degrees90),
        2 => Some(PdfPageRenderRotation::Degrees180),
        3 => Some(PdfPageRenderRotation::Degrees270),
        _ => None,
    };
    if let Some(rotation) = rotation {
        render_config = render_config.rotate(rotation, true);
    }
    if request.mirror_pages {
        // PDFium applies transformations at render time; the source document remains unchanged.
        render_config = render_config.flip_horizontally().map_err(|error| {
            format!(
                "Could not mirror page {}: {error:?}",
                request.page_index + 1
            )
        })?;
    }
    let bitmap = page.render_with_config(&render_config).map_err(|error| {
        format!(
            "Could not render page {}: {error:?}",
            request.page_index + 1
        )
    })?;

    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    if width == 0 || height == 0 {
        return Err("PDFium returned an empty page bitmap".to_owned());
    }

    let links = collect_page_links(&page);
    let mut rgba = bitmap.as_rgba_bytes();
    drop(bitmap);
    transform_rgba(&mut rgba, request.color_mode, request.color_options.into());
    Ok((
        rgba_into_color_image(width, height, rgba)?,
        page_size,
        links,
    ))
}

fn tile_output_matrix(
    page_width: f32,
    page_height: f32,
    full_width: i32,
    full_height: i32,
    rotation_quarters: u8,
    offset_x: i32,
    offset_y: i32,
) -> Result<PdfMatrix, String> {
    if !page_width.is_finite()
        || !page_height.is_finite()
        || page_width <= 0.0
        || page_height <= 0.0
        || full_width <= 0
        || full_height <= 0
    {
        return Err("Invalid page or raster dimensions for tile rendering".to_owned());
    }

    // PdfMatrix composes these calls so the translation vector is rotated too.
    // Therefore the pre-rotation offsets differ from PdfRenderConfig's internal
    // page-origin shifts: choose the inverse-rotated vector that moves the
    // rotated page's bounding box back to the positive raster quadrant.
    //
    // With clockwise PDF-space rotations:
    //   90:  (x, y) -> ( y, -x), so (-page_width, 0) becomes (0, page_width).
    //   180: (x, y) -> (-x, -y), so (-page_width, -page_height) becomes
    //        (page_width, page_height).
    //   270: (x, y) -> (-y, x), so (0, -page_height) becomes
    //        (page_height, 0).
    // These offsets keep all four rotated page corners inside the full raster
    // before the final tile-pixel translation is applied.
    let (delta_x, delta_y, rotated_width, rotated_height, degrees) = match rotation_quarters % 4 {
        1 => (-page_width, 0.0, page_height, page_width, 90.0),
        2 => (-page_width, -page_height, page_width, page_height, 180.0),
        3 => (0.0, -page_height, page_height, page_width, 270.0),
        _ => (0.0, 0.0, page_width, page_height, 0.0),
    };
    let scale_x = full_width as f32 / rotated_width;
    let scale_y = full_height as f32 / rotated_height;
    if !scale_x.is_finite() || !scale_y.is_finite() || scale_x <= 0.0 || scale_y <= 0.0 {
        return Err("Invalid scale for PDF tile rendering".to_owned());
    }

    let mut matrix = PdfMatrix::identity();
    if delta_x != 0.0 || delta_y != 0.0 {
        matrix = matrix
            .translate(PdfPoints::new(delta_x), PdfPoints::new(delta_y))
            .map_err(|error| format!("Could not position PDF tile transform: {error:?}"))?;
    }
    if degrees != 0.0 {
        matrix = matrix
            .rotate_clockwise_degrees(degrees)
            .map_err(|error| format!("Could not rotate PDF tile transform: {error:?}"))?;
    }

    // Tile translation is appended after rotation and scaling, so its values
    // are in output pixels rather than PDF points.
    matrix = matrix
        .scale(scale_x, scale_y)
        .and_then(|matrix| {
            matrix.translate(
                PdfPoints::new(-(offset_x as f32)),
                PdfPoints::new(-(offset_y as f32)),
            )
        })
        .map_err(|error| format!("Could not scale PDF tile transform: {error:?}"))?;

    Ok(matrix)
}

fn render_page_tile(
    page: &PdfPage<'_>,
    request: PdfRenderRequest,
    tile: PdfTileSpec,
    page_size: [f32; 2],
) -> Result<RenderedPageData, String> {
    let valid = tile.full_width > 0
        && tile.full_height > 0
        && tile.x >= 0
        && tile.y >= 0
        && tile.width > 0
        && tile.height > 0
        && tile.x.saturating_add(tile.width) <= tile.full_width
        && tile.y.saturating_add(tile.height) <= tile.full_height
        && tile.width <= 1024
        && tile.height <= 1024;
    if !valid {
        return Err("Invalid PDF tile geometry".to_owned());
    }

    // Pdfium can render form widgets with its ordinary full-page pipeline, but
    // the custom matrix+clip pipeline used for partial bitmaps disables form
    // data. Keep the low-resolution full-page preview for such pages instead
    // of painting opaque high-resolution tiles over visible widget appearances.
    if page
        .annotations()
        .iter()
        .any(|annotation| annotation.as_form_field().is_some())
    {
        return Err(TILE_RENDER_UNSUPPORTED_FORM_WIDGETS.to_owned());
    }

    // A mirrored tile maps to the corresponding horizontal source rectangle,
    // then only this small tile buffer is flipped in memory. This preserves the
    // displayed-coordinate tile grid without mutating the source PDF page.
    let source_x = if request.mirror_pages {
        tile.full_width - tile.x - tile.width
    } else {
        tile.x
    };
    let mut bitmap = PdfBitmap::empty(
        tile.width,
        tile.height,
        PdfBitmapFormat::BGRA,
        page.bindings(),
    )
    .map_err(|error| format!("Could not allocate tile bitmap: {error:?}"))?;

    // pdfium-render 0.8.37 (PDFium API 7543) predates PdfRenderConfig::set_origin(),
    // which was added in 0.9.3. Use the matrix + clipping APIs already available
    // in 0.8.37. PDFium writes directly into the small tile bitmap; no full-size
    // high-resolution page bitmap is allocated.
    let matrix = tile_output_matrix(
        page.width().value,
        page.height().value,
        tile.full_width,
        tile.full_height,
        request.rotation_quarters,
        source_x,
        tile.y,
    )?;

    let config = PdfRenderConfig::new()
        .set_fixed_size(tile.full_width, tile.full_height)
        .reset_matrix(matrix)
        .map_err(|error| format!("Could not apply PDF tile transform: {error:?}"))?
        .clip(0, 0, tile.width, tile.height)
        .set_reverse_byte_order(true);
    page.render_into_bitmap_with_config(&mut bitmap, &config)
        .map_err(|error| format!("Could not render PDF tile: {error:?}"))?;

    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;
    let mut rgba = bitmap.as_rgba_bytes();
    drop(bitmap);
    if request.mirror_pages {
        flip_rgba_horizontally(&mut rgba, width, height);
    }
    transform_rgba(&mut rgba, request.color_mode, request.color_options.into());
    Ok((
        rgba_into_color_image(width, height, rgba)?,
        page_size,
        Vec::new(),
    ))
}

/// Turns an unmultiplied RGBA buffer into an egui image, reusing the buffer's
/// allocation instead of building a second full-size pixel vector.
fn rgba_into_color_image(
    width: usize,
    height: usize,
    mut rgba: Vec<u8>,
) -> Result<ColorImage, String> {
    if width == 0 || height == 0 || rgba.len() != width.saturating_mul(height).saturating_mul(4) {
        return Err("Renderer returned an invalid bitmap".to_owned());
    }
    // egui stores premultiplied alpha. Rendered pages are normally opaque, where
    // both forms are identical, so only translucent pixels need rewriting.
    for pixel in rgba.chunks_exact_mut(4) {
        if pixel[3] != u8::MAX {
            let premultiplied =
                Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3]);
            pixel.copy_from_slice(&premultiplied.to_array());
        }
    }
    Ok(ColorImage {
        size: [width, height],
        pixels: bytes_into_color32(rgba),
    })
}

fn bytes_into_color32(bytes: Vec<u8>) -> Vec<Color32> {
    debug_assert_eq!(bytes.len() % 4, 0);
    // `Color32` is four `u8`s with alignment 1, so bytemuck can reuse the
    // allocation whenever its capacity is a whole number of pixels.
    bytemuck::allocation::try_cast_vec(bytes).unwrap_or_else(|(_, bytes)| {
        bytes
            .chunks_exact(4)
            .map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]))
            .collect()
    })
}

fn flip_rgba_horizontally(rgba: &mut [u8], width: usize, height: usize) {
    let Some(row_bytes) = width.checked_mul(4) else {
        return;
    };
    if rgba.len() != row_bytes.saturating_mul(height) {
        return;
    }
    for row in rgba.chunks_exact_mut(row_bytes) {
        for x in 0..(width / 2) {
            let left = x * 4;
            let right = (width - 1 - x) * 4;
            for channel in 0..4 {
                row.swap(left + channel, right + channel);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::color::ColorMode;
    use pdfium_render::prelude::PdfPoints;
    use std::sync::mpsc;

    use super::{
        receive_worker_request, ColorOptionsKey, PdfRenderRequest, Request, WorkerRequestPoll,
    };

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

        // This reproduces the v0.2.7 regression: a quiet 8 ms interval must
        // not be interpreted as a disconnected worker.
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
    #[test]
    fn tile_matrix_maps_unrotated_page_to_full_raster_then_offsets_tile() {
        let matrix = super::tile_output_matrix(600.0, 800.0, 1200, 1600, 0, 512, 256)
            .expect("valid tile matrix");
        let (left_top_x, left_top_y) =
            matrix.apply_to_points(PdfPoints::new(0.0), PdfPoints::new(0.0));
        let (right_bottom_x, right_bottom_y) =
            matrix.apply_to_points(PdfPoints::new(600.0), PdfPoints::new(800.0));
        assert!((left_top_x.value + 512.0).abs() < 0.01);
        assert!((left_top_y.value + 256.0).abs() < 0.01);
        assert!((right_bottom_x.value - 688.0).abs() < 0.01);
        assert!((right_bottom_y.value - 1344.0).abs() < 0.01);
    }

    #[test]
    fn tile_matrix_preserves_raster_bounds_for_all_quarter_turns() {
        for rotation in 0..4 {
            let matrix = super::tile_output_matrix(600.0, 800.0, 1600, 1200, rotation, 300, 200)
                .expect("valid rotated tile matrix");
            let corners = [(0.0, 0.0), (600.0, 0.0), (0.0, 800.0), (600.0, 800.0)];
            let mapped: Vec<_> = corners
                .iter()
                .map(|(x, y)| matrix.apply_to_points(PdfPoints::new(*x), PdfPoints::new(*y)))
                .collect();
            let min_x = mapped
                .iter()
                .map(|point| point.0.value)
                .fold(f32::INFINITY, f32::min);
            let max_x = mapped
                .iter()
                .map(|point| point.0.value)
                .fold(f32::NEG_INFINITY, f32::max);
            let min_y = mapped
                .iter()
                .map(|point| point.1.value)
                .fold(f32::INFINITY, f32::min);
            let max_y = mapped
                .iter()
                .map(|point| point.1.value)
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (min_x + 300.0).abs() < 0.1,
                "rotation {rotation}: min_x={min_x}"
            );
            assert!(
                (max_x - 1300.0).abs() < 0.1,
                "rotation {rotation}: max_x={max_x}"
            );
            assert!(
                (min_y + 200.0).abs() < 0.1,
                "rotation {rotation}: min_y={min_y}"
            );
            assert!(
                (max_y - 1000.0).abs() < 0.1,
                "rotation {rotation}: max_y={max_y}"
            );
        }
    }

    #[test]
    fn tile_matrix_rejects_invalid_geometry() {
        assert!(super::tile_output_matrix(0.0, 800.0, 1200, 1600, 0, 0, 0).is_err());
        assert!(super::tile_output_matrix(600.0, 800.0, 0, 1600, 0, 0, 0).is_err());
    }

    #[test]
    fn horizontal_tile_flip_swaps_complete_rgba_pixels() {
        let mut pixels = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        super::flip_rgba_horizontally(&mut pixels, 3, 1);
        assert_eq!(pixels, vec![9, 10, 11, 12, 5, 6, 7, 8, 1, 2, 3, 4]);
    }

    #[test]
    fn opaque_rgba_becomes_color_image_unchanged() {
        let rgba = vec![10, 20, 30, 255, 40, 50, 60, 255];
        let image = super::rgba_into_color_image(2, 1, rgba).unwrap();
        assert_eq!(image.size, [2, 1]);
        assert_eq!(
            image.pixels,
            vec![
                eframe::egui::Color32::from_rgb(10, 20, 30),
                eframe::egui::Color32::from_rgb(40, 50, 60),
            ]
        );
    }

    #[test]
    fn translucent_rgba_is_premultiplied() {
        let image = super::rgba_into_color_image(1, 1, vec![200, 100, 50, 128]).unwrap();
        assert_eq!(
            image.pixels[0],
            eframe::egui::Color32::from_rgba_unmultiplied(200, 100, 50, 128)
        );
    }

    #[test]
    fn rgba_with_wrong_length_is_rejected() {
        assert!(super::rgba_into_color_image(2, 2, vec![0; 12]).is_err());
        assert!(super::rgba_into_color_image(0, 1, Vec::new()).is_err());
    }

    #[test]
    fn spare_capacity_falls_back_to_copy() {
        let mut bytes = Vec::with_capacity(11);
        bytes.extend_from_slice(&[1, 2, 3, 255, 4, 5, 6, 255]);
        let pixels = super::bytes_into_color32(bytes);
        assert_eq!(
            pixels,
            vec![
                eframe::egui::Color32::from_rgb(1, 2, 3),
                eframe::egui::Color32::from_rgb(4, 5, 6),
            ]
        );
    }
}
