//! Where a point of a page ends up when the page is shown rotated, mirrored
//! and cropped, and back.
//!
//! "Page coordinates" are fractions of the page as displayed with its own
//! `/Rotate`, top-left origin: the coordinates of links, text boxes, search
//! hits and Smart Margin crops. "View coordinates" are fractions of the image
//! that is shown, which is the cropped page after the reader's rotation (in
//! quarter turns, clockwise) and an optional horizontal mirror. The renderer
//! applies the rotation first and the mirror second; so do these functions.

/// A page point as it lies on the whole page once rotated and mirrored.
pub fn displayed_point(rotation: u8, mirror: bool, (x, y): (f32, f32)) -> (f32, f32) {
    let (x, y) = match rotation % 4 {
        1 => (1.0 - y, x),
        2 => (1.0 - x, 1.0 - y),
        3 => (y, 1.0 - x),
        _ => (x, y),
    };
    if mirror {
        (1.0 - x, y)
    } else {
        (x, y)
    }
}

/// Inverse of [`displayed_point`].
pub fn source_point(rotation: u8, mirror: bool, (mut x, mut y): (f32, f32)) -> (f32, f32) {
    if mirror {
        x = 1.0 - x;
    }
    match rotation % 4 {
        1 => (x, y) = (y, 1.0 - x),
        2 => (x, y) = (1.0 - x, 1.0 - y),
        3 => (x, y) = (1.0 - y, x),
        _ => {}
    }
    (x, y)
}

fn bounding_box(points: [(f32, f32); 4]) -> [f32; 4] {
    [
        points
            .iter()
            .map(|point| point.0)
            .fold(f32::INFINITY, f32::min),
        points
            .iter()
            .map(|point| point.1)
            .fold(f32::INFINITY, f32::min),
        points
            .iter()
            .map(|point| point.0)
            .fold(f32::NEG_INFINITY, f32::max),
        points
            .iter()
            .map(|point| point.1)
            .fold(f32::NEG_INFINITY, f32::max),
    ]
}

fn corners([x0, y0, x1, y1]: [f32; 4]) -> [(f32, f32); 4] {
    [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
}

/// The shown part of the whole rotated, mirrored page: `[x0, y0, x1, y1]`
/// (the whole page, `[0, 0, 1, 1]`, without a crop).
pub fn displayed_crop(rotation: u8, mirror: bool, crop: Option<[f32; 4]>) -> [f32; 4] {
    let Some(crop) = crop else {
        return [0.0, 0.0, 1.0, 1.0];
    };
    bounding_box(corners(crop).map(|corner| displayed_point(rotation, mirror, corner)))
}

/// A box in page coordinates as it appears in the shown image. Parts outside
/// the crop are clipped to its edge.
pub fn to_view(rotation: u8, mirror: bool, crop: Option<[f32; 4]>, bounds: [f32; 4]) -> [f32; 4] {
    let on_page = corners(bounds).map(|corner| {
        let (x, y) = displayed_point(rotation, mirror, corner);
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    });
    let [x0, y0, x1, y1] = bounding_box(on_page);
    let [c0, c1, c2, c3] = displayed_crop(rotation, mirror, crop);
    let within = |value: f32, low: f32, high: f32| ((value - low) / (high - low)).clamp(0.0, 1.0);
    [
        within(x0, c0, c2),
        within(y0, c1, c3),
        within(x1, c0, c2),
        within(y1, c1, c3),
    ]
}

/// A box in the shown image (a text selection, say) as page coordinates.
pub fn from_view(rotation: u8, mirror: bool, crop: Option<[f32; 4]>, bounds: [f32; 4]) -> [f32; 4] {
    let [c0, c1, c2, c3] = displayed_crop(rotation, mirror, crop);
    let on_page = corners(bounds).map(|(x, y)| (c0 + x * (c2 - c0), c1 + y * (c3 - c1)));
    bounding_box(on_page.map(|corner| {
        let (x, y) = source_point(rotation, mirror, corner);
        (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-5)
    }

    #[test]
    fn rotation_and_mirror_have_exact_inverses() {
        for rotation in 0..4 {
            for mirror in [false, true] {
                for point in [(0.1, 0.2), (0.9, 0.35), (0.5, 0.5), (0.0, 1.0)] {
                    let shown = displayed_point(rotation, mirror, point);
                    let back = source_point(rotation, mirror, shown);
                    assert!(
                        (back.0 - point.0).abs() < 1e-6 && (back.1 - point.1).abs() < 1e-6,
                        "rotation {rotation} mirror {mirror}: {point:?} -> {shown:?} -> {back:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_quarter_turn_moves_the_top_left_corner_to_the_top_right() {
        assert_eq!(displayed_point(1, false, (0.0, 0.0)), (1.0, 0.0));
        assert_eq!(displayed_point(2, false, (0.0, 0.0)), (1.0, 1.0));
        assert_eq!(displayed_point(3, false, (0.0, 0.0)), (0.0, 1.0));
        assert_eq!(displayed_point(0, true, (0.0, 0.0)), (1.0, 0.0));
    }

    #[test]
    fn without_a_crop_the_view_is_the_displayed_page() {
        assert_eq!(displayed_crop(1, true, None), [0.0, 0.0, 1.0, 1.0]);
        let page = [0.2, 0.3, 0.4, 0.5];
        // Rotation 0, no mirror: nothing moves.
        assert!(near(to_view(0, false, None, page), page));
    }

    #[test]
    fn a_crop_makes_its_corners_the_corners_of_the_view() {
        let crop = [0.25, 0.25, 0.75, 0.5];
        for rotation in 0..4 {
            for mirror in [false, true] {
                let view = to_view(rotation, mirror, Some(crop), crop);
                assert!(
                    near(view, [0.0, 0.0, 1.0, 1.0]),
                    "{rotation} {mirror}: {view:?}"
                );
            }
        }
    }

    #[test]
    fn view_boxes_round_trip_through_every_rotation_mirror_and_crop() {
        let crop = Some([0.1, 0.2, 0.8, 0.9]);
        // A box well inside the crop, so nothing is clipped.
        let page = [0.3, 0.4, 0.55, 0.6];
        for rotation in 0..4 {
            for mirror in [false, true] {
                for crop in [None, crop] {
                    let view = to_view(rotation, mirror, crop, page);
                    let back = from_view(rotation, mirror, crop, view);
                    assert!(near(back, page), "{rotation} {mirror} {crop:?}: {back:?}");
                }
            }
        }
    }

    #[test]
    fn parts_outside_the_crop_are_clipped_to_its_edge() {
        let crop = Some([0.2, 0.2, 0.8, 0.8]);
        let view = to_view(0, false, crop, [0.0, 0.5, 0.5, 0.6]);
        assert_eq!(view[0], 0.0, "{view:?}");
        assert!((view[2] - 0.5).abs() < 1e-5, "{view:?}");
    }
}
