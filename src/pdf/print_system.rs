//! What the operating system knows and does about printing. Windows is asked
//! through `System.Drawing` in PowerShell, Linux and macOS through CUPS.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use super::print::{PrintJob, PrintSides};
use super::print_layout::{PrintOrientation, PrintScale};

/// The printers the system knows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Printers {
    pub default: Option<String>,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    pub name: String,
    /// Width and height in points.
    pub size: [f32; 2],
}

/// What one printer can do.
#[derive(Debug, Clone, PartialEq)]
pub struct PrinterInfo {
    pub papers: Vec<Paper>,
    /// The paper it is set to use.
    pub paper: String,
    /// What it cannot reach at each side and at top and bottom, in points.
    pub margins: [f32; 2],
    pub duplex: bool,
    /// It is set to print on both sides.
    pub two_sided: bool,
    pub color: bool,
}

impl Default for PrinterInfo {
    /// What is assumed of a printer that cannot be asked.
    fn default() -> Self {
        let paper = |name: &str, width: f32, height: f32| Paper {
            name: name.to_owned(),
            size: [width, height],
        };
        Self {
            papers: vec![
                paper("A4", 595.0, 842.0),
                paper("Letter", 612.0, 792.0),
                paper("Legal", 612.0, 1008.0),
                paper("A3", 842.0, 1191.0),
                paper("A5", 420.0, 595.0),
            ],
            paper: "A4".to_owned(),
            margins: [12.0, 12.0],
            duplex: true,
            two_sided: false,
            color: true,
        }
    }
}

/// Lists the default printer and every printer, a line each.
const LIST_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing
$settings = New-Object System.Drawing.Printing.PrinterSettings
if ($settings.IsValid) { 'default ' + $settings.PrinterName }
foreach ($name in [System.Drawing.Printing.PrinterSettings]::InstalledPrinters) { 'printer ' + $name }
"#;

/// Describes one printer. Lengths are in hundredths of an inch.
const INFO_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Drawing
$settings = New-Object System.Drawing.Printing.PrinterSettings
$settings.PrinterName = $env:DDPDF_PRINT_PRINTER
if (-not $settings.IsValid) { throw 'The printer is not available.' }
$page = $settings.DefaultPageSettings
'duplex ' + [int]$settings.CanDuplex
'twosided ' + [int]($settings.Duplex -eq 'Vertical' -or $settings.Duplex -eq 'Horizontal')
'color ' + [int]$settings.SupportsColor
'margins ' + [int]$page.HardMarginX + ' ' + [int]$page.HardMarginY
'uses ' + $page.PaperSize.PaperName
foreach ($paper in $settings.PaperSizes) { 'paper ' + $paper.Width + ' ' + $paper.Height + ' ' + $paper.PaperName }
"#;

/// Prints the PNG files of a folder in name order, each the printable area of
/// a side of paper at `DDPDF_PRINT_DPI`. It deletes them when done, in case the
/// app has quit. No double quotes: the script is one command-line argument.
const PRINT_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$files = @()
$failed = $false
try {
    [Console]::OutputEncoding = [System.Text.Encoding]::UTF8
    Add-Type -AssemblyName System.Drawing
    $files = @(Get-ChildItem -LiteralPath $env:DDPDF_PRINT_DIR -Filter '*.png' | Sort-Object Name)
    $sheets = @(for ($copy = 0; $copy -lt [int]$env:DDPDF_PRINT_COPIES; $copy++) { $files })
    $document = New-Object System.Drawing.Printing.PrintDocument
    if ($env:DDPDF_PRINT_PRINTER) { $document.PrinterSettings.PrinterName = $env:DDPDF_PRINT_PRINTER }
    if (-not $document.PrinterSettings.IsValid) { throw 'The printer is not available.' }
    if ($env:DDPDF_PRINT_OUTPUT) {
        $document.PrinterSettings.PrintToFile = $true
        $document.PrinterSettings.PrintFileName = $env:DDPDF_PRINT_OUTPUT
    }
    if ($env:DDPDF_PRINT_SIDES) { $document.PrinterSettings.Duplex = $env:DDPDF_PRINT_SIDES }
    if ($env:DDPDF_PRINT_PAPER) {
        foreach ($paper in $document.PrinterSettings.PaperSizes) {
            if ($paper.PaperName -eq $env:DDPDF_PRINT_PAPER) {
                $document.DefaultPageSettings.PaperSize = $paper
                break
            }
        }
    }
    if ($env:DDPDF_PRINT_GRAY) { $document.DefaultPageSettings.Color = $false }
    $document.DocumentName = $env:DDPDF_PRINT_NAME
    $document.PrintController = New-Object System.Drawing.Printing.StandardPrintController
    $script:next = 0
    $document.add_QueryPageSettings({
        param($from, $e)
        $image = [System.Drawing.Image]::FromFile($sheets[$script:next].FullName)
        $e.PageSettings.Landscape = $image.Width -gt $image.Height
        $image.Dispose()
    })
    $document.add_PrintPage({
        param($from, $e)
        $image = [System.Drawing.Image]::FromFile($sheets[$script:next].FullName)
        $area = $e.Graphics.VisibleClipBounds
        $width = $image.Width * 100 / [double]$env:DDPDF_PRINT_DPI
        $height = $image.Height * 100 / [double]$env:DDPDF_PRINT_DPI
        $e.Graphics.DrawImage($image, [single](($area.Width - $width) / 2), [single](($area.Height - $height) / 2), [single]$width, [single]$height)
        $image.Dispose()
        $script:next++
        $e.HasMorePages = $script:next -lt $sheets.Count
    })
    $document.Print()
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    $failed = $true
} finally {
    foreach ($file in $files) { [System.IO.File]::Delete($file.FullName) }
}
if ($failed) { exit 1 }
"#;

/// PowerShell running `script`, with no console window.
fn powershell(script: &str) -> Command {
    let mut command = Command::new("powershell.exe");
    command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Runs a command to its end; what it wrote, or why it failed.
fn output_of(mut command: Command) -> Result<String, String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Could not start printing: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if message.is_empty() {
        "The system could not print".to_owned()
    } else {
        format!("The system could not print: {message}")
    })
}

/// Asks the system on another thread (it can take a moment).
fn ask<T: Send + 'static>(
    question: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Receiver<Result<T, String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(question());
    });
    receiver
}

pub fn list_printers() -> Receiver<Result<Printers, String>> {
    ask(|| {
        if cfg!(windows) {
            return output_of(powershell(LIST_SCRIPT)).map(|text| read_printers(&text));
        }
        // In the C locale, so that the line about the default reads the same.
        let lpstat = |option: &str| {
            let mut command = Command::new("lpstat");
            command.arg(option).env("LC_ALL", "C");
            output_of(command)
        };
        let names = lpstat("-e")?;
        let default = lpstat("-d").unwrap_or_default();
        Ok(Printers {
            default: default
                .split_once("destination: ")
                .map(|(_, name)| name.trim().to_owned()),
            names: names.lines().map(|line| line.trim().to_owned()).collect(),
        })
    })
}

pub fn printer_info(name: String) -> Receiver<Result<PrinterInfo, String>> {
    ask(move || {
        if cfg!(windows) {
            let mut command = powershell(INFO_SCRIPT);
            command.env("DDPDF_PRINT_PRINTER", &name);
            return output_of(command).map(|text| read_info(&text));
        }
        Ok(PrinterInfo::default())
    })
}

/// Reads what `LIST_SCRIPT` wrote.
fn read_printers(text: &str) -> Printers {
    let mut printers = Printers::default();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("default ") {
            printers.default = Some(name.trim().to_owned());
        } else if let Some(name) = line.strip_prefix("printer ") {
            printers.names.push(name.trim().to_owned());
        }
    }
    printers
}

/// Reads what `INFO_SCRIPT` wrote.
fn read_info(text: &str) -> PrinterInfo {
    let points = |hundredths: &str| hundredths.parse::<f32>().ok().map(|value| value * 0.72);
    let mut info = PrinterInfo {
        papers: Vec::new(),
        ..PrinterInfo::default()
    };
    for line in text.lines() {
        let Some((what, value)) = line.trim().split_once(' ') else {
            continue;
        };
        match what {
            "duplex" => info.duplex = value == "1",
            "twosided" => info.two_sided = value == "1",
            "color" => info.color = value == "1",
            "uses" => info.paper = value.to_owned(),
            "margins" => {
                if let Some((x, y)) = value.split_once(' ') {
                    if let (Some(x), Some(y)) = (points(x), points(y)) {
                        info.margins = [x, y];
                    }
                }
            }
            "paper" => {
                let mut fields = value.splitn(3, ' ');
                let width = fields.next().and_then(points);
                let height = fields.next().and_then(points);
                if let (Some(width), Some(height), Some(name)) = (width, height, fields.next()) {
                    if width > 0.0 && height > 0.0 {
                        info.papers.push(Paper {
                            name: name.to_owned(),
                            size: [width, height],
                        });
                    }
                }
            }
            _ => {}
        }
    }
    if info.papers.is_empty() {
        info.papers = PrinterInfo::default().papers;
    }
    info
}

/// Sends the sheets in `folder` to the printer (Windows).
pub(super) fn spool_windows(job: &PrintJob, folder: &Path, dpi: f32) -> Result<(), String> {
    let mut command = powershell(PRINT_SCRIPT);
    command
        .env("DDPDF_PRINT_DIR", folder)
        .env("DDPDF_PRINT_DPI", format!("{dpi:.0}"))
        .env("DDPDF_PRINT_NAME", &job.title)
        .env("DDPDF_PRINT_COPIES", job.copies.max(1).to_string())
        .env("DDPDF_PRINT_PRINTER", job.printer.as_deref().unwrap_or(""))
        .env("DDPDF_PRINT_PAPER", job.paper.as_deref().unwrap_or(""))
        .env(
            "DDPDF_PRINT_SIDES",
            match job.sides {
                PrintSides::Printer => "",
                PrintSides::One => "Simplex",
                PrintSides::LongEdge => "Vertical",
                PrintSides::ShortEdge => "Horizontal",
            },
        )
        .env(
            "DDPDF_PRINT_GRAY",
            if job.setup.grayscale { "1" } else { "" },
        )
        .env(
            "DDPDF_PRINT_OUTPUT",
            job.output.as_deref().unwrap_or(Path::new("")),
        );
    output_of(command).map(drop)
}

/// Page indexes, ascending, as CUPS writes a list of pages: "1-3,5".
fn page_list(pages: &[usize]) -> String {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for &page in pages {
        match ranges.last_mut() {
            Some((_, last)) if *last + 1 == page => *last = page,
            _ => ranges.push((page, page)),
        }
    }
    ranges
        .into_iter()
        .map(|(first, last)| {
            if first == last {
                format!("{}", first + 1)
            } else {
                format!("{}-{}", first + 1, last + 1)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Whether `lp` can do the job from the PDF itself: it cannot open a locked
/// file, scale by a percentage or change the order of pages.
pub(super) fn cups_takes_the_pdf(job: &PrintJob) -> bool {
    job.password.is_none()
        && !matches!(job.setup.scale, PrintScale::Percent(_))
        && job.pages.windows(2).all(|pair| pair[0] < pair[1])
}

/// The options of `lp` for a job; `whole_pdf` when the file sent is the PDF,
/// so that `lp` has to lay out the chosen pages itself. Otherwise the files are
/// finished sheets.
fn cups_options(job: &PrintJob, whole_pdf: bool) -> Vec<String> {
    let mut options = Vec::new();
    if let Some(printer) = &job.printer {
        options.extend(["-d".to_owned(), printer.clone()]);
    }
    options.extend(["-n".to_owned(), job.copies.max(1).to_string()]);
    options.extend(["-t".to_owned(), job.title.clone()]);
    let mut set = |value: String| options.extend(["-o".to_owned(), value]);
    set("collate=true".to_owned());
    if let Some(paper) = &job.paper {
        set(format!("media={paper}"));
    }
    match job.sides {
        PrintSides::Printer => {}
        PrintSides::One => set("sides=one-sided".to_owned()),
        PrintSides::LongEdge => set("sides=two-sided-long-edge".to_owned()),
        PrintSides::ShortEdge => set("sides=two-sided-short-edge".to_owned()),
    }
    if !whole_pdf {
        set("fit-to-page".to_owned());
        return options;
    }
    match job.setup.scale {
        PrintScale::Actual if job.setup.per_sheet <= 1 => set("print-scaling=none".to_owned()),
        _ => set("fit-to-page".to_owned()),
    }
    if job.setup.per_sheet > 1 {
        set(format!("number-up={}", job.setup.per_sheet));
    }
    if job.setup.grayscale {
        set("print-color-mode=monochrome".to_owned());
    }
    match job.setup.orientation {
        PrintOrientation::Auto => {}
        PrintOrientation::Portrait => set("orientation-requested=3".to_owned()),
        PrintOrientation::Landscape => set("orientation-requested=4".to_owned()),
    }
    options.extend(["-P".to_owned(), page_list(&job.pages)]);
    options
}

pub(super) fn spool_cups(job: &PrintJob, files: &[PathBuf], whole_pdf: bool) -> Result<(), String> {
    let mut command = Command::new("lp");
    command
        .args(cups_options(job, whole_pdf))
        .arg("--")
        .args(files);
    output_of(command).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::print::tests::job;

    #[test]
    fn lp_gets_the_chosen_pages_and_options() {
        assert_eq!(page_list(&[0, 1, 2, 4, 6, 7]), "1-3,5,7-8");
        let mut asked = job(PathBuf::new(), vec![2, 3]);
        asked.sides = PrintSides::LongEdge;
        asked.setup.per_sheet = 2;
        assert!(cups_takes_the_pdf(&asked));
        assert_eq!(
            cups_options(&asked, true).join(" "),
            "-d Office -n 2 -t a.pdf -o collate=true -o media=A4 -o sides=two-sided-long-edge \
             -o fit-to-page -o number-up=2 -P 3-4"
        );
        assert!(!cups_options(&asked, false).contains(&"-P".to_owned()));
        asked.pages = vec![3, 2];
        assert!(!cups_takes_the_pdf(&asked));
    }

    #[test]
    fn what_the_system_says_of_printers_is_read() {
        let printers = read_printers("default Office A\r\nprinter Office A\r\nprinter B\r\n");
        assert_eq!(printers.default.as_deref(), Some("Office A"));
        assert_eq!(printers.names, ["Office A", "B"]);
        let info = read_info(
            "duplex 1\r\ntwosided 0\r\ncolor 0\r\nmargins 17 25\r\nuses A4\r\n\
             paper 827 1169 A4\r\npaper 0 0 Custom\r\npaper 850 1100 Letter\r\n",
        );
        assert!(info.duplex && !info.two_sided && !info.color);
        assert_eq!(info.paper, "A4");
        assert_eq!(info.papers.len(), 2);
        assert!((info.papers[0].size[0] - 595.44).abs() < 0.01);
        assert!((info.margins[1] - 18.0).abs() < 0.01);
        assert!([PRINT_SCRIPT, LIST_SCRIPT, INFO_SCRIPT]
            .iter()
            .all(|script| !script.contains('"')));
    }
}
