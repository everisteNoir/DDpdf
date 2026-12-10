//! The PDF worker thread: request queues, priorities and the event channel.

use super::*;

pub(super) enum ControlRequest {
    Open {
        generation: u64,
        path: PathBuf,
        password: Option<String>,
    },
    Close {
        generation: u64,
    },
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
    AnalyzeContent {
        generation: u64,
        page_index: usize,
    },
    ExtractStructure {
        generation: u64,
        page_index: usize,
    },
    /// The text inside a note's anchor rectangle, to see whether it is still there.
    CheckAnchor {
        generation: u64,
        note: u64,
        page_index: usize,
        normalized_rect: [f32; 4],
    },
    Render(PdfRenderRequest),
    Search {
        generation: u64,
        search_id: u64,
        query: String,
        match_case: bool,
        whole_word: bool,
        scope: SearchScope,
    },
    ExtractText {
        generation: u64,
        page_index: usize,
        normalized_rect: Option<[f32; 4]>,
    },
    TextUnit {
        generation: u64,
        page_index: usize,
        normalized_point: [f32; 2],
        whole_line: bool,
    },
    ExportText {
        generation: u64,
        destination: PathBuf,
        pages: std::ops::Range<usize>,
    },
    SaveAttachment {
        generation: u64,
        index: u16,
        destination: PathBuf,
    },
    SavePageAttachment {
        generation: u64,
        page_index: usize,
        annotation: u16,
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

/// Stack of the PDF and analysis threads. The default (2 MiB on most systems,
/// 1 MiB for a Windows main thread) is small for the deeply nested content a
/// hostile or odd file can have; a stack that is never used costs only address
/// space, not memory.
const WORKER_STACK_BYTES: usize = 32 << 20;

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
            .name("ddpdf-pdf-worker".to_owned())
            .stack_size(WORKER_STACK_BYTES)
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

    pub fn open(
        &self,
        generation: u64,
        path: PathBuf,
        password: Option<String>,
    ) -> Result<(), String> {
        self.control_tx
            .send(ControlRequest::Open {
                generation,
                path,
                password,
            })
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

    /// Asks for the content bounds of a page (background priority).
    pub fn analyze_content(&self, generation: u64, page_index: usize) -> Result<(), String> {
        self.queue_details_request(Request::AnalyzeContent {
            generation,
            page_index,
        })
    }

    /// Asks for the text inside a note's anchor (background priority).
    pub fn check_anchor(
        &self,
        generation: u64,
        note: u64,
        page_index: usize,
        normalized_rect: [f32; 4],
    ) -> Result<(), String> {
        self.queue_details_request(Request::CheckAnchor {
            generation,
            note,
            page_index,
            normalized_rect,
        })
    }

    /// Asks for the mathematical structure of a page (background priority).
    pub fn extract_structure(&self, generation: u64, page_index: usize) -> Result<(), String> {
        self.queue_details_request(Request::ExtractStructure {
            generation,
            page_index,
        })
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
        scope: SearchScope,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::Search {
            generation,
            search_id,
            query,
            match_case,
            whole_word,
            scope,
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

    /// Asks for the box of the word, or the line, under a point of a page.
    pub fn text_unit(
        &self,
        generation: u64,
        page_index: usize,
        normalized_point: [f32; 2],
        whole_line: bool,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::TextUnit {
            generation,
            page_index,
            normalized_point,
            whole_line,
        }) {
            Ok(()) => {
                self.ring();
                Ok(())
            }
            Err(TrySendError::Full(_)) => Err("PDF worker queue is full; retry shortly".to_owned()),
            Err(TrySendError::Disconnected(_)) => Err("PDF worker has stopped".to_owned()),
        }
    }

    pub fn export_text(
        &self,
        generation: u64,
        destination: PathBuf,
        pages: std::ops::Range<usize>,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::ExportText {
            generation,
            destination,
            pages,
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

    pub fn save_page_attachment(
        &self,
        generation: u64,
        page_index: usize,
        annotation: u16,
        destination: PathBuf,
    ) -> Result<(), String> {
        match self.request_tx.try_send(Request::SavePageAttachment {
            generation,
            page_index,
            annotation,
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
    let engine = create_engine();
    let queues = WorkerQueues {
        control_rx,
        request_rx,
        background_rx,
        wake_rx,
        analysis: AnalysisPool::spawn(&event_tx, analysis_thread_count()),
        event_tx,
    };

    // The engine and its document remain owned by this one worker thread. The
    // UI only receives owned RGBA buffers; no engine handle crosses a thread
    // boundary.
    let mut active_generation = 0_u64;
    let mut next = queues.serve(None, active_generation, engine.name());
    loop {
        match next {
            ControlRequest::Shutdown => return,
            ControlRequest::Close { generation } => {
                active_generation = generation;
                next = queues.serve(None, active_generation, engine.name());
            }
            ControlRequest::Open {
                generation,
                path,
                password,
            } => {
                active_generation = generation;
                let mut after_session = ControlRequest::Shutdown;
                let opened = engine.with_document(&path, password.as_deref(), &mut |document| {
                    let _ = queues.event_tx.send(PdfEvent::DocumentOpened {
                        generation,
                        page_count: document.page_count(),
                        first_page_size: document.first_page_size(),
                        page_labels: document.page_labels(),
                    });
                    after_session = queues.serve(Some(document), generation, engine.name());
                });
                next = match opened {
                    Ok(()) => after_session,
                    Err(OpenError::NeedsPassword) => {
                        let _ = queues.event_tx.send(PdfEvent::PasswordRequired {
                            generation,
                            wrong: password.is_some(),
                        });
                        queues.serve(None, active_generation, engine.name())
                    }
                    Err(OpenError::Failed(message)) => {
                        let _ = queues.event_tx.send(PdfEvent::DocumentOpenFailed {
                            generation,
                            message,
                        });
                        queues.serve(None, active_generation, engine.name())
                    }
                };
            }
        }
    }
}

struct WorkerQueues {
    control_rx: Receiver<ControlRequest>,
    request_rx: Receiver<Request>,
    background_rx: Receiver<Request>,
    wake_rx: Receiver<()>,
    event_tx: EventSender,
    analysis: AnalysisPool,
}

/// Threads that find the structure of pages the worker has read the text of.
///
/// Reading the text takes the engine and stays on the worker thread; deciding
/// what the text holds needs only the text, so it goes to these threads and the
/// worker is free for rendering at once.
struct AnalysisPool {
    jobs: Sender<AnalysisJob>,
}

struct AnalysisJob {
    generation: u64,
    page_index: usize,
    page: crate::math::ExtractedPage,
}

/// Environment variable that sets the number of analysis threads.
const ANALYSIS_THREADS_ENV_VAR: &str = "DDPDF_ANALYSIS_THREADS";
/// Most analysis threads by default: rendering uses the other cores.
const MAX_ANALYSIS_THREADS: usize = 2;

fn analysis_thread_count() -> usize {
    let requested = std::env::var(ANALYSIS_THREADS_ENV_VAR)
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok());
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get());
    requested.unwrap_or_else(|| cores.saturating_sub(1).clamp(1, MAX_ANALYSIS_THREADS))
}

/// The structure of one page and what it refers to.
fn analyse_page(
    page: &crate::math::ExtractedPage,
) -> (
    Option<Vec<crate::math::structure::MathItem>>,
    crate::math::structure::PageReferences,
) {
    let items = crate::math::structure::detect_page(page);
    let references = crate::math::structure::find_references(page, &items);
    (Some(items), references)
}

impl AnalysisPool {
    fn spawn(event_tx: &EventSender, threads: usize) -> Self {
        let (jobs, queue) = mpsc::channel::<AnalysisJob>();
        let queue = Arc::new(std::sync::Mutex::new(queue));
        for number in 0..threads {
            let (queue, event_tx) = (Arc::clone(&queue), event_tx.clone());
            let _ = thread::Builder::new()
                .name(format!("ddpdf-analysis-{number}"))
                .stack_size(WORKER_STACK_BYTES)
                .spawn(move || loop {
                    let job = match queue.lock() {
                        Ok(queue) => queue.recv(),
                        Err(_) => return,
                    };
                    let Ok(job) = job else {
                        return;
                    };
                    // A page the detector cannot handle is reported as read
                    // without result, and the thread goes on to the next page.
                    let (items, references) =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            analyse_page(&job.page)
                        }))
                        .unwrap_or_default();
                    if !event_tx.send(PdfEvent::StructureExtracted {
                        generation: job.generation,
                        page_index: job.page_index,
                        items,
                        references,
                    }) {
                        return;
                    }
                });
        }
        Self { jobs }
    }
}

impl WorkerQueues {
    /// Serves requests for `document` (or discards them when no document is
    /// open) until a control message arrives, and returns that message.
    fn serve(
        &self,
        document: Option<&dyn PdfDocumentBackend>,
        active_generation: u64,
        engine: &'static str,
    ) -> ControlRequest {
        loop {
            // Always apply pending control messages before taking another render job.
            // This makes tab switches responsive even if the old document had several
            // queued prefetch renders waiting behind the current engine operation.
            // Multi-select/open-session flows can enqueue several Open commands in
            // one UI frame. Only the newest document is active; skip opening files
            // that are already superseded before the engine even starts loading them.
            let mut latest_control = None;
            while let Ok(control) = self.control_rx.try_recv() {
                match control {
                    ControlRequest::Shutdown => return ControlRequest::Shutdown,
                    other => latest_control = Some(other),
                }
            }
            if let Some(control) = latest_control {
                return control;
            }

            let request = match receive_worker_request(&self.request_rx, &self.background_rx) {
                WorkerRequestPoll::Request(request) => request,
                // An empty queue is the normal idle state between page renders.
                // Keep the worker alive so a later Open/Render request can reuse
                // the same engine and thread.
                WorkerRequestPoll::Idle => {
                    // Sleep until the UI queues something. A ring that arrived while
                    // the queues were being checked is still pending, so no work is
                    // missed; drain the extra rings so one batch wakes us once.
                    if self.wake_rx.recv().is_err() {
                        return ControlRequest::Shutdown;
                    }
                    while self.wake_rx.try_recv().is_ok() {}
                    continue;
                }
                // Exit only after both request senders have been dropped. Normal
                // application shutdown is handled by ControlRequest::Shutdown.
                WorkerRequestPoll::Disconnected => return ControlRequest::Shutdown,
            };
            if request.generation() != active_generation {
                continue;
            }
            let Some(document) = document else {
                continue;
            };
            // A panic inside the engine on one odd request must not end the
            // worker for good (every tab would be left without rendering).
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.handle(document, request, engine)
            }));
            if outcome.is_err() {
                let _ = self.event_tx.send(PdfEvent::RequestFailed(
                    "Part of this PDF could not be processed and was skipped".to_owned(),
                ));
            }
        }
    }

    fn handle(&self, document: &dyn PdfDocumentBackend, request: Request, engine: &'static str) {
        let event_tx = &self.event_tx;
        match request {
            Request::LoadOutline { generation } => {
                let outline = document.outline();
                let _ = event_tx.send(PdfEvent::OutlineLoaded {
                    generation,
                    outline,
                });
            }
            Request::LoadMetadata { generation } => {
                let mut metadata = document.metadata();
                metadata.push(("PDF engine".to_owned(), engine.to_owned()));
                let _ = event_tx.send(PdfEvent::MetadataLoaded {
                    generation,
                    metadata,
                });
            }
            Request::LoadAttachments { generation } => {
                let attachments = document.attachments();
                let _ = event_tx.send(PdfEvent::AttachmentsLoaded {
                    generation,
                    attachments,
                });
            }
            Request::AnalyzeContent {
                generation,
                page_index,
            } => {
                let bounds = document.analyze_content(page_index);
                let _ = event_tx.send(PdfEvent::ContentAnalyzed {
                    generation,
                    page_index,
                    bounds,
                });
            }
            Request::CheckAnchor {
                generation,
                note,
                page_index,
                normalized_rect,
            } => {
                let text = document.page_text(page_index, Some(normalized_rect));
                let _ = event_tx.send(PdfEvent::AnchorText {
                    generation,
                    note,
                    text,
                });
            }
            Request::ExtractStructure {
                generation,
                page_index,
            } => {
                // A page with no text of its own (a scan) is not read at all.
                match document
                    .extract_page(page_index)
                    .filter(crate::math::structure::has_text)
                {
                    Some(page) => {
                        // The pool decides what the text holds; if it is gone,
                        // this thread does.
                        if let Err(failed) = self.analysis.jobs.send(AnalysisJob {
                            generation,
                            page_index,
                            page,
                        }) {
                            let (items, references) = analyse_page(&failed.0.page);
                            let _ = event_tx.send(PdfEvent::StructureExtracted {
                                generation,
                                page_index,
                                items,
                                references,
                            });
                        }
                    }
                    None => {
                        let _ = event_tx.send(PdfEvent::StructureExtracted {
                            generation,
                            page_index,
                            items: None,
                            references: Default::default(),
                        });
                    }
                }
            }
            Request::LoadSignatures { generation } => {
                let signatures = document.signatures();
                let _ = event_tx.send(PdfEvent::SignaturesLoaded {
                    generation,
                    signatures,
                });
            }
            Request::Render(request) => match document.render(request) {
                Ok(rendered) => {
                    let _ = event_tx.send(PdfEvent::PageRendered {
                        request,
                        image: rendered.image,
                        page_size: rendered.page_size,
                        links: rendered.links,
                    });
                }
                Err(message) => {
                    let _ = event_tx.send(PdfEvent::PageRenderFailed { request, message });
                }
            },
            Request::Search {
                generation,
                search_id,
                query,
                match_case,
                whole_word,
                scope,
            } => {
                let hits = document.search(&query, match_case, whole_word, scope);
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
                let text = document
                    .page_text(page_index, normalized_rect)
                    .unwrap_or_default();
                let _ = event_tx.send(PdfEvent::TextExtracted {
                    generation,
                    page_index,
                    text,
                });
            }
            Request::TextUnit {
                generation,
                page_index,
                normalized_point,
                whole_line,
            } => {
                let bounds = document.text_unit_bounds(page_index, normalized_point, whole_line);
                let _ = event_tx.send(PdfEvent::TextUnitFound {
                    generation,
                    page_index,
                    bounds,
                });
            }
            Request::ExportText {
                generation,
                destination,
                pages,
            } => {
                let export_result = (|| -> Result<usize, String> {
                    let file = std::fs::File::create(&destination)
                        .map_err(|error| format!("Could not create text export: {error}"))?;
                    let mut writer = std::io::BufWriter::new(file);
                    let page_count = pages.len();
                    for page_index in pages {
                        let text = document.page_text(page_index, None).unwrap_or_default();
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
            } => match document.save_attachment(index, &destination) {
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
                        message: format!("Could not save embedded attachment: {error}"),
                    });
                }
            },
            Request::SavePageAttachment {
                generation,
                page_index,
                annotation,
                destination,
            } => match document.save_page_attachment(page_index, annotation, &destination) {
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
                        message: format!("Could not save embedded attachment: {error}"),
                    });
                }
            },
            Request::SaveAllAttachments {
                generation,
                directory,
            } => {
                let mut saved_count = 0_usize;
                let mut failures = Vec::new();
                if let Err(error) = std::fs::create_dir_all(&directory) {
                    failures.push(format!("Could not create output folder: {error}"));
                } else {
                    for attachment in document.attachments() {
                        let safe_name = safe_attachment_filename(&attachment.name);
                        let destination = unique_attachment_path(&directory, &safe_name);
                        match document.save_attachment(attachment.index, &destination) {
                            Ok(_) => saved_count += 1,
                            Err(error) => failures.push(format!("{}: {error}", attachment.name)),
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

impl Request {
    fn generation(&self) -> u64 {
        match self {
            Request::LoadOutline { generation }
            | Request::LoadMetadata { generation }
            | Request::LoadAttachments { generation }
            | Request::LoadSignatures { generation }
            | Request::AnalyzeContent { generation, .. }
            | Request::ExtractStructure { generation, .. }
            | Request::CheckAnchor { generation, .. }
            | Request::Search { generation, .. }
            | Request::ExtractText { generation, .. }
            | Request::TextUnit { generation, .. }
            | Request::ExportText { generation, .. }
            | Request::SaveAttachment { generation, .. }
            | Request::SavePageAttachment { generation, .. }
            | Request::SaveAllAttachments { generation, .. } => *generation,
            Request::Render(request) => request.generation,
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
            crop: None,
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
