//! Printing. A print job runs on its own thread with its own copy of the
//! document, so the reader stays usable; so does the preview. The pages are
//! laid on sheets by `print_layout` and handed over by `print_system`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

use eframe::egui::ColorImage;

use super::backend::{create_engine, OpenError, PdfDocumentBackend};
use super::print_layout::{compose, Sheet, SheetSetup};
use super::print_system::{cups_takes_the_pdf, spool_cups, spool_windows};

/// Resolution of the sheets sent to the printer.
const PRINT_DPI: f32 = 300.0;
/// Longest side of a previewed sheet of paper, in pixels.
const PREVIEW_SIDE: f32 = 900.0;
/// Deeply nested pages need more than the default stack.
const PRINT_STACK_BYTES: usize = 32 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintSides {
    /// As the printer is set.
    #[default]
    Printer,
    One,
    LongEdge,
    ShortEdge,
}

#[derive(Debug, Clone)]
pub struct PrintJob {
    pub document: PathBuf,
    pub password: Option<String>,
    /// What the printer's queue calls the job.
    pub title: String,
    /// Page indexes, in printing order.
    pub pages: Vec<usize>,
    /// `None` is the system's default printer.
    pub printer: Option<String>,
    pub copies: u16,
    /// The printer's name for the paper; `None` leaves it as it is set.
    pub paper: Option<String>,
    pub sides: PrintSides,
    /// The sheets will be printed on both sides.
    pub two_sided: bool,
    pub setup: SheetSetup,
    /// For a printer that writes a file: where (Windows).
    pub output: Option<PathBuf>,
}

pub enum PrintEvent {
    /// This many sides of paper are ready.
    Prepared(usize),
    /// Handing the job to the system; it can no longer be cancelled.
    Sending,
    Finished(Result<(), String>),
}

/// A job under way.
pub struct PrintTask {
    pub events: Receiver<PrintEvent>,
    cancel: Arc<AtomicBool>,
    sending: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl PrintTask {
    /// Asks the job to stop; nothing is printed if it was still preparing.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// For the end of the app: stops a job that is still preparing and waits
    /// for it to clear its files. A job already handed over is left alone
    /// (the printer may be waiting for an answer).
    pub fn stop(&mut self) {
        self.cancel();
        if !self.sending.load(Ordering::SeqCst) {
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

fn spawn(work: impl FnOnce() + Send + 'static) -> Result<thread::JoinHandle<()>, String> {
    thread::Builder::new()
        .name("ddpdf-print".to_owned())
        .stack_size(PRINT_STACK_BYTES)
        .spawn(work)
        .map_err(|error| format!("Could not start printing: {error}"))
}

pub fn start_print(job: PrintJob) -> Result<PrintTask, String> {
    let (sender, events) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let sending = Arc::new(AtomicBool::new(false));
    let (stop, handed_over) = (Arc::clone(&cancel), Arc::clone(&sending));
    let thread = spawn(move || {
        let result = run(&job, &stop, &handed_over, &sender);
        let _ = sender.send(PrintEvent::Finished(result));
    })?;
    Ok(PrintTask {
        events,
        cancel,
        sending,
        thread: Some(thread),
    })
}

/// A side of paper to preview.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRequest {
    pub pages: Vec<usize>,
    pub setup: SheetSetup,
}

type Preview = (PreviewRequest, Result<(Sheet, ColorImage), String>);

/// Renders previews on its own thread, which ends when this is dropped.
pub struct Previewer {
    requests: Sender<PreviewRequest>,
    pub results: Receiver<Preview>,
}

impl Previewer {
    pub fn new(document: PathBuf, password: Option<String>) -> Self {
        let (requests, asked) = mpsc::channel::<PreviewRequest>();
        let (sender, results) = mpsc::channel::<Preview>();
        let _ = spawn(move || {
            // Only the latest of the requests that have piled up is wanted.
            let next = || {
                asked
                    .recv()
                    .ok()
                    .map(|first| asked.try_iter().last().unwrap_or(first))
            };
            let opened = with_document(&document, password.as_deref(), |document| {
                while let Some(request) = next() {
                    let longest = request.setup.paper[0].max(request.setup.paper[1]);
                    let dpi = PREVIEW_SIDE * 72.0 / longest.max(1.0);
                    let sheet = compose(document, &request.pages, &request.setup, dpi);
                    if sender.send((request, sheet)).is_err() {
                        break;
                    }
                }
            });
            if let Err(error) = opened {
                while let Some(request) = next() {
                    let _ = sender.send((request, Err(error.clone())));
                }
            }
        });
        Self { requests, results }
    }

    pub fn ask(&self, request: PreviewRequest) {
        let _ = self.requests.send(request);
    }
}

fn with_document(
    path: &Path,
    password: Option<&str>,
    mut session: impl FnMut(&dyn PdfDocumentBackend),
) -> Result<(), String> {
    create_engine()
        .with_document(path, password, &mut |document| session(document))
        .map_err(|error| match error {
            OpenError::NeedsPassword => "The PDF needs its password again".to_owned(),
            OpenError::Failed(message) => message,
        })
}

fn run(
    job: &PrintJob,
    cancel: &AtomicBool,
    sending: &AtomicBool,
    events: &Sender<PrintEvent>,
) -> Result<(), String> {
    let hand_over = || {
        sending.store(true, Ordering::SeqCst);
        let _ = events.send(PrintEvent::Sending);
    };
    if !cfg!(windows) && cups_takes_the_pdf(job) {
        hand_over();
        return spool_cups(job, std::slice::from_ref(&job.document), true);
    }
    let folder = new_job_folder()?;
    let result = render_sheets(job, &folder, cancel, events).and_then(|sheets| {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        hand_over();
        if cfg!(windows) {
            spool_windows(job, &folder, PRINT_DPI)
        } else {
            spool_cups(job, &sheets, false)
        }
    });
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// A new, empty folder for the sheets of one job.
fn new_job_folder() -> Result<PathBuf, String> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir().join(format!(
        "ddpdf-print-{}-{now}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&folder).map_err(|error| format!("Could not prepare printing: {error}"))?;
    Ok(folder)
}

/// Renders the sheets of the job as PNG files whose names sort in printing
/// order.
fn render_sheets(
    job: &PrintJob,
    folder: &Path,
    cancel: &AtomicBool,
    events: &Sender<PrintEvent>,
) -> Result<Vec<PathBuf>, String> {
    let mut result = Ok(Vec::new());
    with_document(&job.document, job.password.as_deref(), |document| {
        result = render_each(document, job, folder, cancel, events);
    })?;
    result
}

fn render_each(
    document: &dyn PdfDocumentBackend,
    job: &PrintJob,
    folder: &Path,
    cancel: &AtomicBool,
    events: &Sender<PrintEvent>,
) -> Result<Vec<PathBuf>, String> {
    let sides: Vec<&[usize]> = job.pages.chunks(job.setup.per_sheet.max(1)).collect();
    let mut files = Vec::with_capacity(sides.len() + 1);
    let mut last_size = [1, 1];
    let save = |image: &ColorImage, at: usize| -> Result<PathBuf, String> {
        let [width, height] = image.size;
        let file = folder.join(format!("{at:05}.png"));
        image::save_buffer(
            &file,
            bytemuck::cast_slice(&image.pixels),
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| format!("Could not prepare side {}: {error}", at + 1))?;
        Ok(file)
    };
    for (at, pages) in sides.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(files);
        }
        let (_, image) = compose(document, pages, &job.setup, PRINT_DPI)?;
        last_size = image.size;
        files.push(save(&image, at)?);
        let _ = events.send(PrintEvent::Prepared(at + 1));
    }
    // So that the next copy does not start on the back of the last sheet.
    if job.two_sided && job.copies > 1 && files.len() % 2 == 1 {
        let blank = ColorImage::new(last_size, eframe::egui::Color32::WHITE);
        files.push(save(&blank, files.len())?);
    }
    Ok(files)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::pdf::print_layout::{PrintOrientation, PrintScale};

    pub(in crate::pdf) fn job(document: PathBuf, pages: Vec<usize>) -> PrintJob {
        PrintJob {
            document,
            password: None,
            title: "a.pdf".to_owned(),
            pages,
            printer: Some("Office".to_owned()),
            copies: 2,
            paper: Some("A4".to_owned()),
            sides: PrintSides::Printer,
            two_sided: false,
            setup: SheetSetup {
                paper: [595.0, 842.0],
                margins: [0.0, 0.0],
                per_sheet: 1,
                scale: PrintScale::Fit,
                orientation: PrintOrientation::Auto,
                grayscale: false,
            },
            output: None,
        }
    }

    #[test]
    fn sheets_are_rendered_in_printing_order_at_print_size() {
        let folder = new_job_folder().expect("a folder");
        let path = folder.join("in.pdf");
        std::fs::write(&path, crate::pdf::hayro::tests::sample_pdf()).expect("write PDF");
        let (events, seen) = mpsc::channel();
        let mut asked = job(path, vec![1, 0]);
        asked.two_sided = true;
        let files = render_sheets(&asked, &folder, &AtomicBool::new(false), &events)
            .expect("sheets render");
        let sizes: Vec<(u32, u32)> = files
            .iter()
            .map(|file| image::image_dimensions(file).expect("a PNG"))
            .collect();
        // Page 2 is upright (its /Rotate), page 1 lies down: A4 at 300 dpi.
        assert_eq!(sizes, [(2479, 3508), (3508, 2479)]);
        assert_eq!(seen.try_iter().count(), 2);
        // An odd number of sides printed twice gets an empty back.
        asked.pages = vec![0];
        let files = render_sheets(&asked, &folder, &AtomicBool::new(false), &events)
            .expect("sheets render");
        assert_eq!(files.len(), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
