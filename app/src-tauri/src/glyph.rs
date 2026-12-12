//! The menu-bar glyph: the open ring of the CORTEX mark with its dot, drawn here so the app needs
//! no image decoder. A template image (black with alpha): macOS tints it for a light or dark bar.
//! Windows has no template images and its taskbar may be light or dark, so there the glyph is a
//! middle grey that reads on both (D-104).

/// Edge of the glyph in pixels (18 pt at 2x, the height of a menu-bar item).
pub const SIZE: u32 = 36;

/// The colour of the glyph: black for the Mac's template, a middle grey on Windows.
const INK: [u8; 3] = if cfg!(windows) { [150; 3] } else { [0; 3] };

/// Whether a point (unit square, y down, centre 0.5/0.5) belongs to the mark.
fn inside(x: f32, y: f32) -> bool {
    let (dx, dy) = (x - 0.5, 0.5 - y);
    let r = dx.hypot(dy);
    // the dot at the upper end of the opening
    let (ax, ay) = (0.34 * 0.36_f32.cos(), 0.34 * 0.36_f32.sin());
    if (dx - ax).hypot(dy - ay) <= 0.085 {
        return true;
    }
    // the ring, open towards the right (from −38° to +50°)
    let deg = dy.atan2(dx).to_degrees();
    (0.27..=0.40).contains(&r) && !(-38.0..=50.0).contains(&deg)
}

/// The glyph as RGBA rows, [`SIZE`] × [`SIZE`], anti-aliased by 4 × 4 samples per pixel.
pub fn rgba() -> Vec<u8> {
    const SUB: u32 = 4;
    let mut out = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            let mut hit = 0_u32;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = (f64::from(px * SUB + sx) + 0.5) / f64::from(SIZE * SUB);
                    let y = (f64::from(py * SUB + sy) + 0.5) / f64::from(SIZE * SUB);
                    #[allow(clippy::cast_possible_truncation)]
                    if inside(x as f32, y as f32) {
                        hit += 1;
                    }
                }
            }
            let alpha = u8::try_from(hit * 255 / (SUB * SUB)).unwrap_or(u8::MAX);
            out.extend_from_slice(&[INK[0], INK[1], INK[2], alpha]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(img: &[u8], x: u32, y: u32) -> u8 {
        img[((y * SIZE + x) * 4 + 3) as usize]
    }

    #[test]
    fn has_the_size_and_is_a_template() {
        let img = rgba();
        assert_eq!(img.len(), (SIZE * SIZE * 4) as usize);
        // one colour only: on the Mac black (the colour comes from the menu bar), on Windows grey
        assert!(img.chunks(4).all(|p| p[..3] == INK));
        assert_eq!(INK == [0; 3], !cfg!(windows));
    }

    #[test]
    fn ring_is_open_to_the_right_and_empty_inside() {
        let img = rgba();
        let mid = SIZE / 2;
        // the left side of the ring is drawn, its centre and the opening on the right are not
        assert_eq!(alpha(&img, 6, mid), 255);
        assert_eq!(alpha(&img, mid, mid), 0);
        assert_eq!(alpha(&img, SIZE - 7, mid + 1), 0);
        // the corners stay clear
        assert_eq!(alpha(&img, 0, 0), 0);
        assert_eq!(alpha(&img, SIZE - 1, SIZE - 1), 0);
        // the dot sits up right
        assert_eq!(alpha(&img, 29, 14), 255);
    }
}
