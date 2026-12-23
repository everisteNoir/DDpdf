//! PDF access. One worker thread owns the PDF engine and the open document;
//! the UI talks to it only through `PdfWorker` and `PdfEvent`. Engines sit
//! behind the DDpdf-owned interface in `backend.rs`.

mod backend;
pub mod bench;
mod doc_types;
mod document;
pub mod geometry;
mod hayro;
mod print;
mod print_layout;
mod print_system;
mod raster;
mod search;
mod types;
mod worker;

use crate::color::{ColorMode, ColorOptions};
use eframe::egui::ColorImage;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError, TrySendError};
use std::sync::Arc;
use std::thread;

use self::backend::{create_engine, OpenError, PdfDocumentBackend};
use self::document::unique_attachment_path;

pub use self::document::safe_attachment_filename;
pub use self::print::{
    start_print, PreviewRequest, Previewer, PrintEvent, PrintJob, PrintSides, PrintTask,
};
pub use self::print_layout::{PrintOrientation, PrintScale, Sheet, SheetSetup};
pub use self::print_system::{list_printers, printer_info, PrinterInfo, Printers};
pub use self::search::SearchScope;
pub use self::types::{
    AttachmentInfo, Band, ColorOptionsKey, ContentBounds, CropKey, OutlineEntry, PdfEvent,
    PdfLinkArea, PdfLinkTarget, PdfRenderRequest, PdfTileSpec, SearchHit, SignatureInfo, MAX_BANDS,
};
pub use self::worker::PdfWorker;
