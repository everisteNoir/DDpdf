//! Writes the 256-pixel copies of the large embedded images.
//!
//! The window icon, the application icon variants and the logo are embedded at
//! 256 × 256 pixels: that is all Windows uses for an icon and more than the
//! 96-point logo needs, and decoding and rescaling 1024-pixel images cost
//! about 270 ms of every start-up. Run this from the repository root after
//! changing one of the 1024-pixel sources:
//!
//! ```text
//! cargo run --release --example make_icons
//! ```

use image::{imageops, ImageBuffer, Rgba};

const SIZE: u32 = 256;

fn main() {
    let jobs = [
        ("assets/ddpdf-icon.png", "assets/ddpdf-icon-256.png"),
        ("assets/dragon-head.png", "assets/dragon-head-256.png"),
        (
            "assets/icons/ddpdf-primary.png",
            "assets/icons/ddpdf-primary-256.png",
        ),
        (
            "assets/icons/ddpdf-obsidian.png",
            "assets/icons/ddpdf-obsidian-256.png",
        ),
        (
            "assets/icons/ddpdf-ivory.png",
            "assets/icons/ddpdf-ivory-256.png",
        ),
        (
            "assets/icons/ddpdf-frost.png",
            "assets/icons/ddpdf-frost-256.png",
        ),
        (
            "assets/icons/ddpdf-ember.png",
            "assets/icons/ddpdf-ember-256.png",
        ),
        (
            "assets/icons/ddpdf-christmas.png",
            "assets/icons/ddpdf-christmas-256.png",
        ),
    ];
    for (from, to) in jobs {
        scaled(from).save(to).expect("write the scaled image");
        println!("{to}");
    }
}

/// Lanczos scaling on premultiplied colour, so that transparent edges get no
/// dark or light fringe.
fn scaled(path: &str) -> image::RgbaImage {
    let source = image::open(path)
        .expect("open the source image")
        .into_rgba8();
    let (width, height) = source.dimensions();
    let mut premultiplied = ImageBuffer::<Rgba<f32>, Vec<f32>>::new(width, height);
    for (x, y, pixel) in source.enumerate_pixels() {
        let alpha = f32::from(pixel[3]) / 255.0;
        let channel = |index: usize| f32::from(pixel[index]) / 255.0 * alpha;
        premultiplied.put_pixel(x, y, Rgba([channel(0), channel(1), channel(2), alpha]));
    }
    let small = imageops::resize(&premultiplied, SIZE, SIZE, imageops::FilterType::Lanczos3);
    let mut out = image::RgbaImage::new(SIZE, SIZE);
    for (x, y, pixel) in small.enumerate_pixels() {
        let alpha = pixel[3].clamp(0.0, 1.0);
        let straight = |value: f32| {
            if alpha > 0.0 {
                ((value / alpha).clamp(0.0, 1.0) * 255.0).round() as u8
            } else {
                0
            }
        };
        out.put_pixel(
            x,
            y,
            Rgba([
                straight(pixel[0]),
                straight(pixel[1]),
                straight(pixel[2]),
                (alpha * 255.0).round() as u8,
            ]),
        );
    }
    out
}
