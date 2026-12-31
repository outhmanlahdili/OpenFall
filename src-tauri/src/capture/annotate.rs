use crate::uia::UiElement;
use image::{Rgb, RgbImage};

const FG_BOX_COLOR: Rgb<u8> = Rgb([14, 165, 233]); // #0EA5E9 sky-500
const FOCUSED_BOX_COLOR: Rgb<u8> = Rgb([56, 189, 248]); // #38BDF8 sky-400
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

fn glyph_5x7(ch: u8) -> Option<&'static [u8; 7]> {
    if let Some(digit) = ch.checked_sub(b'0').filter(|&d| d < 10) {
        return Some(&DIGITS_5X7[digit as usize]);
    }
    const F: [u8; 7] = [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000];
    const O: [u8; 7] = [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110];
    const C: [u8; 7] = [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110];
    const U: [u8; 7] = [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110];
    const S: [u8; 7] = [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110];
    const E: [u8; 7] = [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111];
    const D: [u8; 7] = [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110];
    match ch {
        b'F' => Some(&F),
        b'O' => Some(&O),
        b'C' => Some(&C),
        b'U' => Some(&U),
        b'S' => Some(&S),
        b'E' => Some(&E),
        b'D' => Some(&D),
        _ => None,
    }
}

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

fn draw_text_badge(img: &mut RgbImage, x: i32, y: i32, text: &str, bg: Rgb<u8>, fg: Rgb<u8>) -> i32 {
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
        if let Some(glyph) = glyph_5x7(ch) {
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
    total_w
}

fn draw_number_badge(img: &mut RgbImage, x: i32, y: i32, value: u32, bg: Rgb<u8>, fg: Rgb<u8>) {
    let text = value.to_string();
    let _ = draw_text_badge(img, x, y, &text, bg, fg);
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

    // Two-pass rendering: outlines first (focused ring on top), then high-contrast ID badges
    // so crowded UI elements never overwrite neighboring badge numbers or focus rings.
    let mut badges: Vec<(i32, i32, u32, Rgb<u8>, bool)> = Vec::with_capacity(elements.len());
    let mut focused_outlines: Vec<(i32, i32, i32, i32)> = Vec::new();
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

        if el.is_taskbar {
            draw_rect_outline(img, x0, y0, x1, y1, TASKBAR_BOX_COLOR);
            badges.push((x0, y0 - 12, el.id, TASKBAR_BOX_COLOR, false));
        } else if el.focused_text_input {
            focused_outlines.push((x0, y0, x1, y1));
            badges.push((x0, y0, el.id, FOCUSED_BOX_COLOR, true));
        } else {
            draw_rect_outline(img, x0, y0, x1, y1, FG_BOX_COLOR);
            badges.push((x0, y0, el.id, FG_BOX_COLOR, false));
        }
    }

    for (x0, y0, x1, y1) in focused_outlines {
        draw_rect_outline(img, x0 - 1, y0 - 1, x1 + 1, y1 + 1, FOCUSED_BOX_COLOR);
        draw_rect_outline(img, x0, y0, x1, y1, FOCUSED_BOX_COLOR);
    }

    for (x0, badge_y, id, color, is_focused) in badges {
        let id_str = id.to_string();
        let badge_w = draw_text_badge(img, x0, badge_y, &id_str, color, RULER_BG);
        if is_focused && x0 + badge_w + 46 < img.width() as i32 {
            let _ = draw_text_badge(img, x0 + badge_w + 2, badge_y, "FOCUSED", FOCUSED_BOX_COLOR, RULER_BG);
        }
    }

    if let Some((cx, cy)) = cursor_norm {
        draw_cursor_crosshair(img, cx, cy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uia::{EditableKind, ValueState};

    fn test_el(id: u32, role: &str, name: &str, bounds: [u32; 4]) -> UiElement {
        UiElement {
            focused_text_input: false,
            id,
            role: role.into(),
            name: name.into(),
            value: None,
            bounds,
            runtime_id: None,
            is_taskbar: false,
            automation_id: None,
            dialog_text: None,
            value_state: ValueState::Unavailable,
            editable_kind: EditableKind::None,
        }
    }

    #[test]
    fn annotate_frame_draws_ruler_elements_and_cursor() {
        let mut img = RgbImage::from_pixel(320, 200, Rgb([20, 20, 20]));
        let baseline = img.clone();

        let mut tb = test_el(42, "button", "Google Chrome", [400, 950, 460, 995]);
        tb.is_taskbar = true;
        let elements = vec![
            test_el(1, "button", "OK", [100, 100, 300, 250]),
            tb,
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
    fn annotate_frame_uses_is_taskbar_flag_not_y_threshold() {
        let mut img = RgbImage::from_pixel(320, 200, Rgb([20, 20, 20]));
        // Top-docked taskbar item (t = 10, well below 930) must use amber.
        let mut top_tb = test_el(1, "button", "Start", [100, 10, 180, 50]);
        top_tb.is_taskbar = true;
        // Foreground button near bottom (t = 940 >= 930) must stay sky-500, not amber.
        let bottom_fg = test_el(2, "button", "Save", [500, 940, 620, 980]);

        annotate_frame(&mut img, &[top_tb, bottom_fg], None);

        let tb_x0 = ((100.0 / 1000.0) * 319.0_f64).round() as u32;
        let tb_y0 = ((10.0 / 1000.0) * 199.0_f64).round() as u32;
        assert_eq!(*img.get_pixel(tb_x0, tb_y0), TASKBAR_BOX_COLOR);

        let fg_x0 = ((500.0 / 1000.0) * 319.0_f64).round() as u32;
        let fg_y0 = ((940.0 / 1000.0) * 199.0_f64).round() as u32;
        assert_eq!(*img.get_pixel(fg_x0, fg_y0), FG_BOX_COLOR);
    }

    #[test]
    fn annotate_frame_highlights_focused_text_input_with_sky400_ring_and_badge() {
        let mut img = RgbImage::from_pixel(320, 200, Rgb([20, 20, 20]));
        let mut focused = test_el(5, "edit", "Message", [200, 400, 700, 560]);
        focused.focused_text_input = true;
        focused.editable_kind = EditableKind::TextPattern;

        annotate_frame(&mut img, &[focused], None);

        assert!(img.pixels().any(|&p| p == FOCUSED_BOX_COLOR));
        let x0 = ((200.0 / 1000.0) * 319.0_f64).round() as u32;
        let y0 = ((400.0 / 1000.0) * 199.0_f64).round() as u32;
        // Double outline places sky-400 one pixel outside the box border.
        assert_eq!(*img.get_pixel(x0 - 1, y0 - 1), FOCUSED_BOX_COLOR);
        // Compact FOCUSED badge sits immediately to the right of the ID badge.
        assert_eq!(*img.get_pixel(x0 + 14, y0), FOCUSED_BOX_COLOR);
    }

    #[test]
    fn annotate_frame_handles_empty_and_out_of_bounds_safely() {
        let mut tiny = RgbImage::from_pixel(0, 0, Rgb([0, 0, 0]));
        annotate_frame(&mut tiny, &[], Some((1500, 1500)));

        let mut img = RgbImage::from_pixel(40, 40, Rgb([0, 0, 0]));
        let bad = vec![test_el(999, "button", "Bad", [900, 900, 2000, 2000])];
        annotate_frame(&mut img, &bad, Some((5000, 5000)));
        assert_eq!(*img.get_pixel(39, 39), RED);
    }

    #[test]
    fn annotate_frame_skips_collapsed_offscreen_badges_and_uses_dark_digits() {
        let mut img = RgbImage::from_pixel(200, 120, Rgb([20, 20, 20]));
        let collapsed = vec![test_el(7, "button", "Offscreen", [1000, 200, 1200, 400])];
        annotate_frame(&mut img, &collapsed, None);
        assert!(img.pixels().all(|&p| p != FG_BOX_COLOR));

        let visible = vec![test_el(1, "button", "OK", [200, 200, 400, 400])];
        annotate_frame(&mut img, &visible, None);
        assert!(img.pixels().any(|&p| p == FG_BOX_COLOR));
        assert!(img.pixels().any(|&p| p == RULER_BG));
        // Badges use high-contrast dark ink on sky-blue rather than low-contrast white.
        assert!(img.pixels().all(|&p| p != WHITE));
    }
}
