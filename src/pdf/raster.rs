//! Engine-independent pixel helpers shared by every PDF backend.

use eframe::egui::{Color32, ColorImage};

/// Turns an unmultiplied RGBA buffer into an egui image, reusing the buffer's
/// allocation instead of building a second full-size pixel vector.
#[cfg_attr(not(feature = "pdfium"), allow(dead_code))]
pub(super) fn rgba_into_color_image(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
) -> Result<ColorImage, String> {
    rgba_into_color_image_hinted(width, height, rgba, false)
}

/// Like [`rgba_into_color_image`], but a caller that knows every pixel is
/// opaque (`known_opaque`) skips the premultiplication pass over the buffer.
pub(super) fn rgba_into_color_image_hinted(
    width: usize,
    height: usize,
    mut rgba: Vec<u8>,
    known_opaque: bool,
) -> Result<ColorImage, String> {
    if width == 0 || height == 0 || rgba.len() != width.saturating_mul(height).saturating_mul(4) {
        return Err("Renderer returned an invalid bitmap".to_owned());
    }
    // egui stores premultiplied alpha. Rendered pages are normally opaque, where
    // both forms are identical, so only translucent pixels need rewriting.
    if !known_opaque {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            if pixel[3] != u8::MAX {
                let premultiplied =
                    Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3]);
                pixel.copy_from_slice(&premultiplied.to_array());
            }
        }
    }
    Ok(ColorImage {
        size: [width, height],
        pixels: bytes_into_color32(rgba),
    })
}

pub(super) fn bytes_into_color32(bytes: Vec<u8>) -> Vec<Color32> {
    debug_assert_eq!(bytes.len() % 4, 0);
    // `Color32` is four `u8`s with alignment 1, so bytemuck can reuse the
    // allocation whenever its capacity is a whole number of pixels.
    bytemuck::allocation::try_cast_vec(bytes).unwrap_or_else(|(_, bytes)| {
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]))
            .collect()
    })
}

#[cfg_attr(not(feature = "pdfium"), allow(dead_code))]
pub(super) fn flip_rgba_horizontally(rgba: &mut [u8], width: usize, height: usize) {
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
