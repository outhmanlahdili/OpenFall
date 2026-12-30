use crate::uia::UiElement;
use image::{Rgb, RgbImage};

const FG_BOX_COLOR: Rgb<u8> = Rgb([14, 165, 233]); // #0EA5E9 sky-blue
const TASKBAR_BOX_COLOR: Rgb<u8> = Rgb([245, 158, 11]); // #F59E0B amber
const RULER_COLOR: Rgb<u8> = Rgb([148, 163, 184]); // #94A3B8 slate-400
const RULER_BG: Rgb<u8> = Rgb([15, 23, 42]); // #0F172A slate-900
const WHITE: Rgb<u8> = Rgb([255, 255, 255]);
const RED: Rgb<u8> = Rgb([239, 68, 68]); // #EF4444

/// Crisp 5x7 bitmap font for ASCII digits '0'..='9'. Each byte's lower 5 bits represent a row.
const DIGITS_5X7: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111], // 2
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110], // 5
    [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110], // 9
];

#[inline]
fn set_px(img: &mut RgbImage, x: i32, y: i32, color: Rgb<u8>) {
    if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
        img.put_pixel(x as u32, y as u32, color);
    }
}

fn fill_rect(img: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: Rgb<u8>) {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(img.width() as i32);
    let y1 = (y + h).min(img.height() as i32);
    for py in y0..y1 {
        for px in x0..x1 {
            img.put_pixel(px as u32, py as u32, color);
        }
    }
}

fn draw_rect_outline(img: &mut RgbImage, x0: i32, y0: i32, x1: i32, y1: i32, color: Rgb<u8>) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    for x in x0..=x1 {
        set_px(img, x, y0, color);
        set_px(img, x, y1, color);
    }
    for y in y0..=y1 {
        set_px(img, x0, y, color);
        set_px(img, x1, y, color);
    }
}

fn draw_number_badge(img: &mut RgbImage, x: i32, y: i32, value: u32, bg: Rgb<u8>, fg: Rgb<u8>) {
    let text = value.to_string();
    let pad_x = 2;
    let pad_y = 2;
    let glyph_w = 5;
    let glyph_h = 7;
    let spacing = 1;
    let total_w = pad_x * 2 + (text.len() as i32) * glyph_w + (text.len().saturating_sub(1) as i32) * spacing;
    let total_h = pad_y * 2 + glyph_h;

    let max_x = (img.width() as i32 - total_w).max(0);
    let max_y = (img.height() as i32 - total_h).max(0);
    let bx = x.clamp(0, max_x);
    let by = y.clamp(0, max_y);

    fill_rect(img, bx, by, total_w, total_h, bg);

    let mut cursor_x = bx + pad_x;
    for ch in text.bytes() {
        if let Some(digit) = ch.checked_sub(b'0').filter(|&d| d < 10) {
            let glyph = &DIGITS_5X7[digit as usize];
            for (row_idx, &row_bits) in glyph.iter().enumerate() {
                for col_idx in 0..5 {
                    if (row_bits >> (4 - col_idx)) & 1 == 1 {
                        set_px(img, cursor_x + col_idx, by + pad_y + row_idx as i32, fg);
                    }
                }
            }
        }
        cursor_x += glyph_w + spacing;
    }
}

fn draw_ruler_ticks(img: &mut RgbImage) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    if w < 120 || h < 120 {
        return;
    }

    for mark in (100..=900).step_by(100) {
        let tx = ((mark as f64 / 1000.0) * (w - 1) as f64).round() as i32;
        let ty = ((mark as f64 / 1000.0) * (h - 1) as f64).round() as i32;

        // Top edge X ticks
        for y in 0..5 {
            set_px(img, tx, y, RULER_COLOR);
        }
        draw_number_badge(img, tx - 9, 5, mark, RULER_BG, RULER_COLOR);

        // Left edge Y ticks
        for x in 0..5 {
            set_px(img, x, ty, RULER_COLOR);
        }
        draw_number_badge(img, 5, ty - 5, mark, RULER_BG, RULER_COLOR);
    }
}

fn draw_cursor_crosshair(img: &mut RgbImage, norm_x: u32, norm_y: u32) {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return;
    }
    let cx = ((norm_x.min(1000) as f64 / 1000.0) * w.saturating_sub(1) as f64).round() as i32;
    let cy = ((norm_y.min(1000) as f64 / 1000.0) * h.saturating_sub(1) as f64).round() as i32;

    // White halo for contrast on dark backgrounds
    for d in -9..=9 {
        set_px(img, cx + d, cy - 1, WHITE);
        set_px(img, cx + d, cy + 1, WHITE);
        set_px(img, cx - 1, cy + d, WHITE);
        set_px(img, cx + 1, cy + d, WHITE);
    }
    // Red crosshair core
    for d in -8..=8 {
        set_px(img, cx + d, cy, RED);
        set_px(img, cx, cy + d, RED);
    }
    fill_rect(img, cx - 1, cy - 1, 3, 3, WHITE);
    set_px(img, cx, cy, RED);
}

/// Annotates a resized screenshot with:
/// - Subtle normalized `[100..900]` edge ruler ticks along top (X) and left (Y)
/// - Set-of-Mark colored bounding boxes & numbered ID badges for each `UiElement`
/// - High-visibility red/white crosshair (`+`) at the current cursor position
pub fn annotate_frame(
    img: &mut RgbImage,
    elements: &[UiElement],
    cursor_norm: Option<(u32, u32)>,
) {
    let w = img.width();
    let h = img.height();
    if w == 0 || h == 0 {
        return;
    }

    draw_ruler_ticks(img);

    let max_x = w.saturating_sub(1) as f64;
    let max_y = h.saturating_sub(1) as f64;

    // Two-pass rendering: outlines first, then high-contrast ID badges on top
    // so crowded UI elements never overwrite neighboring badge numbers.
    let mut badges: Vec<(i32, i32, u32, Rgb<u8>)> = Vec::with_capacity(elements.len());
    for el in elements {
        let [l, t, r, b] = el.bounds;
        if r <= l || b <= t {
            continue;
        }
        let x0 = ((l.min(1000) as f64 / 1000.0) * max_x).round() as i32;
        let y0 = ((t.min(1000) as f64 / 1000.0) * max_y).round() as i32;
        let x1 = ((r.min(1000) as f64 / 1000.0) * max_x).round() as i32;
        let y1 = ((b.min(1000) as f64 / 1000.0) * max_y).round() as i32;
        if x1 <= x0 || y1 <= y0 {
            continue;
        }

        let (color, badge_y) = if t >= 930 {
            (TASKBAR_BOX_COLOR, y0 - 12)
        } else {
            (FG_BOX_COLOR, y0)
        };
        draw_rect_outline(img, x0, y0, x1, y1, color);
        badges.push((x0, badge_y, el.id, color));
    }

    for (x0, badge_y, id, color) in badges {
        draw_number_badge(img, x0, badge_y, id, color, RULER_BG);
    }

    if let Some((cx, cy)) = cursor_norm {
        draw_cursor_crosshair(img, cx, cy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotate_frame_draws_ruler_elements_and_cursor() {
        let mut img = RgbImage::from_pixel(320, 200, Rgb([20, 20, 20]));
        let baseline = img.clone();

        let elements = vec![
            UiElement {
                focused_text_input: false,
                id: 1,
                role: "button".into(),
                name: "OK".into(),
                value: None,
                bounds: [100, 100, 300, 250],
            },
            UiElement {
                focused_text_input: false,
                id: 42,
                role: "button".into(),
                name: "Google Chrome".into(),
                value: None,
                bounds: [400, 950, 460, 995],
            },
        ];

        annotate_frame(&mut img, &elements, Some((500, 500)));

        assert_ne!(img.as_raw(), baseline.as_raw());
        // Red crosshair center pixel
        assert_eq!(*img.get_pixel(160, 100), RED);
        // Foreground box outline uses sky-blue
        let has_fg_blue = img.pixels().any(|&p| p == FG_BOX_COLOR);
        assert!(has_fg_blue);
        // Taskbar box outline uses amber and its badge sits cleanly above y0
        let has_taskbar_amber = img.pixels().any(|&p| p == TASKBAR_BOX_COLOR);
        assert!(has_taskbar_amber);
        let tb_x0 = ((400.0 / 1000.0) * 319.0_f64).round() as u32;
        let tb_y0 = ((950.0 / 1000.0) * 199.0_f64).round() as u32;
        assert_eq!(*img.get_pixel(tb_x0, tb_y0 - 12), TASKBAR_BOX_COLOR);
    }

    #[test]
    fn annotate_frame_handles_empty_and_out_of_bounds_safely() {
        let mut tiny = RgbImage::from_pixel(0, 0, Rgb([0, 0, 0]));
        annotate_frame(&mut tiny, &[], Some((1500, 1500)));

        let mut img = RgbImage::from_pixel(40, 40, Rgb([0, 0, 0]));
        let bad = vec![UiElement {
            focused_text_input: false,
            id: 999,
            role: "button".into(),
            name: "Bad".into(),
            value: None,
            bounds: [900, 900, 2000, 2000],
        }];
        annotate_frame(&mut img, &bad, Some((5000, 5000)));
        assert_eq!(*img.get_pixel(39, 39), RED);
    }

    #[test]
    fn annotate_frame_skips_collapsed_offscreen_badges_and_uses_dark_digits() {
        let mut img = RgbImage::from_pixel(200, 120, Rgb([20, 20, 20]));
        let collapsed = vec![UiElement {
            focused_text_input: false,
            id: 7,
            role: "button".into(),
            name: "Offscreen".into(),
            value: None,
            bounds: [1000, 200, 1200, 400],
        }];
        annotate_frame(&mut img, &collapsed, None);
        assert!(img.pixels().all(|&p| p != FG_BOX_COLOR));

        let visible = vec![UiElement {
            focused_text_input: false,
            id: 1,
            role: "button".into(),
            name: "OK".into(),
            value: None,
            bounds: [200, 200, 400, 400],
        }];
        annotate_frame(&mut img, &visible, None);
        assert!(img.pixels().any(|&p| p == FG_BOX_COLOR));
        assert!(img.pixels().any(|&p| p == RULER_BG));
        // Badges use high-contrast dark ink on sky-blue rather than low-contrast white.
        assert!(img.pixels().all(|&p| p != WHITE));
    }
}
