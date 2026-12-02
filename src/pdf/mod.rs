//! PDF access. One worker thread owns the PDF engine and the open document;
//! the UI talks to it only through `PdfWorker` and `PdfEvent`. Engines sit
//! behind the DDpdf-owned interface in `backend.rs`.

#[cfg(not(any(feature = "pdfium", feature = "hayro")))]
compile_error!("DDpdf needs at least one PDF engine: enable the `pdfium` or `hayro` feature.");

mod backend;
pub mod bench;
mod document;
#[cfg(feature = "hayro")]
mod hayro;
#[cfg(all(feature = "hayro", feature = "pdfium"))]
pub mod parity;
#[cfg(feature = "pdfium")]
mod pdfium;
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

use self::backend::{create_engine, BackendKind, PdfDocumentBackend, RenderError};
use self::document::unique_attachment_path;

pub use self::document::safe_attachment_filename;
pub use self::types::{
    AttachmentInfo, ColorOptionsKey, OutlineEntry, PdfEvent, PdfLinkArea, PdfLinkTarget,
    PdfRenderRequest, PdfTileSpec, SearchHit, SignatureInfo,
};
pub use self::worker::PdfWorker;
