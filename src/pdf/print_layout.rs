//! How pages lie on a sheet of paper. The preview of the Print dialog and the
//! printer get their sheets from the same code, so one shows what the other
//! will put on paper.

use eframe::egui::{Color32, ColorImage};

use super::backend::PdfDocumentBackend;
use super::{ColorOptionsKey, PdfRenderRequest};
use crate::color::ColorMode;

/// Room between pages that share a sheet, in points.
const GAP: f32 = 11.0;
/// A page is never rendered with a longer side than this, in pixels; anything
/// larger on the sheet (a poster, 400%) is scaled up from it.
const MAX_RENDER_SIDE: f32 = 5000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintOrientation {
    /// Whichever way makes the pages largest.
    #[default]
    Auto,
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrintScale {
    /// As large as the paper allows.
    #[default]
    Fit,
    /// A point of the page is a point on paper.
    Actual,
    Percent(u16),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetSetup {
    /// Width and height of the paper, upright, in points.
    pub paper: [f32; 2],
    /// What the printer cannot reach at each side and at top and bottom.
    pub margins: [f32; 2],
    pub per_sheet: usize,
    /// Only for one page to a sheet; shared sheets always fit.
    pub scale: PrintScale,
    pub orientation: PrintOrientation,
    pub grayscale: bool,
}

/// One side of paper.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// The paper the way it is printed on, in points.
    pub paper: [f32; 2],
    pub margins: [f32; 2],
    /// Where each page goes, `[left, top, right, bottom]` from the corner of
    /// the printable area. It may reach past it; that part is lost.
    pub places: Vec<[f32; 4]>,
}

impl Sheet {
    /// The size of what the printer can reach.
    pub fn printable(&self) -> [f32; 2] {
        [0, 1].map(|axis| (self.paper[axis] - 2.0 * self.margins[axis]).max(1.0))
    }
}

/// Lays `pages` (their sizes in points) on one side of paper.
pub fn layout(setup: &SheetSetup, pages: &[[f32; 2]]) -> Sheet {
    let count = setup.per_sheet.max(1);
    let first = pages.first().copied().unwrap_or(setup.paper);
    let turns: &[bool] = match setup.orientation {
        PrintOrientation::Auto => &[false, true],
        PrintOrientation::Portrait => &[false],
        PrintOrientation::Landscape => &[true],
    };
    // The way of turning the paper and of cutting it into cells that shows
    // the first page largest.
    let mut best: Option<(f32, Sheet, usize, [f32; 2])> = None;
    for &turned in turns {
        let swap = |[x, y]: [f32; 2]| if turned { [y, x] } else { [x, y] };
        let sheet = Sheet {
            paper: swap(setup.paper),
            margins: swap(setup.margins),
            places: Vec::new(),
        };
        let area = sheet.printable();
        for columns in (1..=count).filter(|columns| count.is_multiple_of(*columns)) {
            let rows = count / columns;
            let cell = [
                (area[0] - GAP * (columns - 1) as f32) / columns as f32,
                (area[1] - GAP * (rows - 1) as f32) / rows as f32,
            ]
            .map(|side| side.max(1.0));
            let fit = (cell[0] / first[0]).min(cell[1] / first[1]);
            if best.as_ref().is_none_or(|(known, ..)| fit > known + 1e-4) {
                best = Some((fit, sheet.clone(), columns, cell));
            }
        }
    }
    let (_, mut sheet, columns, cell) = best.expect("there is at least one way to cut a sheet");
    for (at, page) in pages.iter().take(count).enumerate() {
        let fit = (cell[0] / page[0]).min(cell[1] / page[1]);
        let scale = match setup.scale {
            _ if count > 1 => fit,
            PrintScale::Fit => fit,
            PrintScale::Actual => 1.0,
            PrintScale::Percent(percent) => f32::from(percent) / 100.0,
        };
        let size = [page[0] * scale, page[1] * scale];
        let corner = [at % columns, at / columns];
        let [left, top] =
            [0, 1].map(|axis| corner[axis] as f32 * (cell[axis] + GAP) + cell[axis] * 0.5);
        sheet.places.push([
            left - size[0] * 0.5,
            top - size[1] * 0.5,
            left + size[0] * 0.5,
            top + size[1] * 0.5,
        ]);
    }
    sheet
}

/// Renders one side of paper at `dpi`: the printable area, pages in place, in
/// the file's own colours or in grays.
pub(super) fn compose(
    document: &dyn PdfDocumentBackend,
    pages: &[usize],
    setup: &SheetSetup,
    dpi: f32,
) -> Result<(Sheet, ColorImage), String> {
    let sizes = pages
        .iter()
        .map(|&page| {
            document
                .page_size(page)
                .ok_or_else(|| format!("Could not access page {}", page + 1))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let sheet = layout(setup, &sizes);
    let per_point = dpi / 72.0;
    let [width, height] = sheet
        .printable()
        .map(|side| (side * per_point).round().max(1.0) as usize);
    let mut canvas = ColorImage::new([width, height], Color32::WHITE);
    for ((&page, size), place) in pages.iter().zip(&sizes).zip(&sheet.places) {
        let target = place.map(|edge| (edge * per_point).round() as i64);
        let longest = size[0].max(size[1]).max(1.0);
        let render_width = ((target[2] - target[0]) as f32)
            .min(size[0] * MAX_RENDER_SIDE / longest)
            .round()
            .max(1.0);
        let rendered = document.render(PdfRenderRequest {
            generation: 0,
            page_index: page,
            target_width: render_width as i32,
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
        })?;
        draw(&mut canvas, &rendered.image, target);
    }
    if setup.grayscale {
        for pixel in &mut canvas.pixels {
            let [red, green, blue, _] = pixel.to_array().map(u32::from);
            let gray = ((red * 299 + green * 587 + blue * 114) / 1000) as u8;
            *pixel = Color32::from_gray(gray);
        }
    }
    Ok((sheet, canvas))
}

/// Puts `image` into `[left, top, right, bottom]` of `canvas`, cut at its edges.
fn draw(canvas: &mut ColorImage, image: &ColorImage, [left, top, right, bottom]: [i64; 4]) {
    let [across, down] = canvas.size.map(|side| side as i64);
    let [width, height] = image.size.map(|side| side as i64);
    if right <= left || bottom <= top || width == 0 || height == 0 {
        return;
    }
    for y in top.max(0)..bottom.min(down) {
        let row = ((y - top) * height / (bottom - top)).min(height - 1);
        for x in left.max(0)..right.min(across) {
            let column = ((x - left) * width / (right - left)).min(width - 1);
            canvas.pixels[(y * across + x) as usize] =
                image.pixels[(row * width + column) as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: [f32; 2] = [595.0, 842.0];

    fn setup(per_sheet: usize, scale: PrintScale) -> SheetSetup {
        SheetSetup {
            paper: A4,
            margins: [12.0, 12.0],
            per_sheet,
            scale,
            orientation: PrintOrientation::Auto,
            grayscale: false,
        }
    }

    fn width(place: [f32; 4]) -> f32 {
        place[2] - place[0]
    }

    #[test]
    fn the_paper_is_turned_and_cut_so_that_pages_are_largest() {
        let one = layout(&setup(1, PrintScale::Fit), &[A4]);
        assert_eq!(one.paper, A4);
        assert!((width(one.places[0]) - 571.0).abs() < 1.0);
        // A wide page turns the sheet.
        assert_eq!(
            layout(&setup(1, PrintScale::Fit), &[[842.0, 595.0]]).paper,
            [842.0, 595.0]
        );
        // Two upright pages stand side by side on a sheet lying down.
        let two = layout(&setup(2, PrintScale::Fit), &[A4, A4]);
        assert_eq!(two.paper, [842.0, 595.0]);
        assert!(two.places[0][2] <= two.places[1][0]);
        // Four make two rows of two.
        let four = layout(&setup(4, PrintScale::Fit), &[A4; 4]);
        assert_eq!(four.paper, A4);
        assert!(four.places[0][3] <= four.places[2][1]);
    }

    #[test]
    fn actual_size_and_percent_keep_the_page_centred() {
        let small = [200.0, 100.0];
        let actual = layout(&setup(1, PrintScale::Actual), &[small]);
        assert!((width(actual.places[0]) - 200.0).abs() < 1e-3);
        let doubled = layout(&setup(1, PrintScale::Percent(200)), &[small]);
        assert!((width(doubled.places[0]) - 400.0).abs() < 1e-3);
        let middle = (doubled.places[0][0] + doubled.places[0][2]) * 0.5;
        assert!((middle - doubled.printable()[0] * 0.5).abs() < 1e-3);
    }

    #[test]
    fn what_reaches_past_the_sheet_is_cut() {
        let mut canvas = ColorImage::new([4, 4], Color32::WHITE);
        draw(
            &mut canvas,
            &ColorImage::new([2, 2], Color32::BLACK),
            [-2, 2, 2, 8],
        );
        let black: Vec<usize> = (0..16)
            .filter(|&at| canvas.pixels[at] == Color32::BLACK)
            .collect();
        assert_eq!(black, [8, 9, 12, 13]);
    }
}
