//! PDF access through PDFium. One worker thread owns PDFium and the open
//! document; the UI talks to it only through `PdfWorker` and `PdfEvent`.

mod document;
mod render;
mod search;
mod types;
mod worker;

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

use self::document::{
    collect_attachments, collect_metadata, collect_outline, collect_signatures, first_page_size,
    safe_attachment_filename, unique_attachment_path,
};
use self::render::{render_page, TILE_RENDER_UNSUPPORTED_FORM_WIDGETS};
use self::search::search_document;

pub use self::types::{
    AttachmentInfo, ColorOptionsKey, OutlineEntry, PdfEvent, PdfLinkArea, PdfLinkTarget,
    PdfRenderRequest, PdfTileSpec, SearchHit, SignatureInfo,
};
pub use self::worker::PdfWorker;
