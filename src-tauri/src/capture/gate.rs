use super::zero_sensitive_bytes;
use image::RgbImage;

pub const THUMB_W: u32 = 96;
pub const THUMB_H: u32 = 60;
pub const CELL_SIZE: u32 = 4;
pub const CARET_MAX_W: u32 = 4;
pub const CARET_MAX_H: u32 = 48;
pub const DEFAULT_MAD_THRESHOLD: f32 = 1.5;
pub const LOCAL_PER_THRESHOLD: f32 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChangeVerdict {
    pub changed: bool,
    pub score: f32,
    /// Bounding box `(x, y, width, height)` in frame pixel coordinates when a change is detected.
    pub changed_rect: Option<(u32, u32, u32, u32)>,
}

/// Three-stage frame change gate:
/// 1. Exact raw-byte equality fast path (`changed = false`, zero allocation).
/// 2. `96x60` grayscale thumbnail mean absolute difference (MAD).
/// 3. `4x4` cell local max diff with `4x48 px` caret-blink suppression.
pub struct ChangeGate {
    mad_threshold: f32,
    local_threshold: f32,
    prev_w: u32,
    prev_h: u32,
    prev_raw: Vec<u8>,
    prev_luma: Vec<u8>,
    prev_thumb: Vec<u8>,
    scratch_luma: Vec<u8>,
    scratch_thumb: Vec<u8>,
}

impl Default for ChangeGate {
    fn default() -> Self {
        Self::new(DEFAULT_MAD_THRESHOLD)
    }
}

impl Drop for ChangeGate {
    fn drop(&mut self) {
        self.clear_sensitive();
    }
}

impl ChangeGate {
    pub fn new(mad_threshold: f32) -> Self {
        let mad = mad_threshold.max(0.0);
        Self {
            mad_threshold: mad,
            local_threshold: (mad * LOCAL_PER_THRESHOLD).max(6.0),
            prev_w: 0,
            prev_h: 0,
            prev_raw: Vec::new(),
            prev_luma: Vec::new(),
            prev_thumb: Vec::new(),
            scratch_luma: Vec::new(),
            scratch_thumb: Vec::new(),
        }
    }

    pub fn with_thresholds(mad_threshold: f32, local_threshold: f32) -> Self {
        let mut gate = Self::new(mad_threshold);
        gate.local_threshold = local_threshold.max(0.0);
        gate
    }

    /// Zeroes and clears all retained pixel buffers.
    pub fn clear_sensitive(&mut self) {
        zero_sensitive_bytes(&mut self.prev_raw);
        zero_sensitive_bytes(&mut self.prev_luma);
        zero_sensitive_bytes(&mut self.prev_thumb);
        zero_sensitive_bytes(&mut self.scratch_luma);
        zero_sensitive_bytes(&mut self.scratch_thumb);
        self.prev_raw.clear();
        self.prev_luma.clear();
        self.prev_thumb.clear();
        self.scratch_luma.clear();
        self.scratch_thumb.clear();
        self.prev_w = 0;
        self.prev_h = 0;
    }

    pub fn check_rgb(&mut self, img: &RgbImage) -> ChangeVerdict {
        self.check(img.width(), img.height(), img.as_raw())
    }

    /// Evaluates whether an RGB8 frame changed meaningfully relative to the last accepted frame.
    pub fn check(&mut self, width: u32, height: u32, rgb_bytes: &[u8]) -> ChangeVerdict {
        let pixel_count = match (width as usize).checked_mul(height as usize) {
            Some(n) => n,
            None => {
                return ChangeVerdict {
                    changed: true,
                    score: 255.0,
                    changed_rect: None,
                };
            }
        };
        let expected = match pixel_count.checked_mul(3) {
            Some(n) => n,
            None => {
                return ChangeVerdict {
                    changed: true,
                    score: 255.0,
                    changed_rect: None,
                };
            }
        };
        if rgb_bytes.len() < expected || pixel_count == 0 {
            return ChangeVerdict {
                changed: false,
                score: 0.0,
                changed_rect: None,
            };
        }
        let raw = &rgb_bytes[..expected];

        // Stage 1: exact raw-byte equality fast path (zero allocations, zero conversions).
        if self.prev_w == width && self.prev_h == height && self.prev_raw.as_slice() == raw {
            return ChangeVerdict {
                changed: false,
                score: 0.0,
                changed_rect: None,
            };
        }

        rgb_to_luma_into(raw, &mut self.scratch_luma);
        downsample_thumb_into(
            &self.scratch_luma,
            width,
            height,
            THUMB_W,
            THUMB_H,
            &mut self.scratch_thumb,
        );

        // First frame or resized frame always counts as changed.
        if self.prev_raw.is_empty() || self.prev_w != width || self.prev_h != height {
            self.commit_frame(width, height, raw);
            return ChangeVerdict {
                changed: true,
                score: 255.0,
                changed_rect: Some((0, 0, width, height)),
            };
        }

        // Stage 2: 96x60 grayscale thumbnail MAD.
        let score = mad_u8(&self.prev_thumb, &self.scratch_thumb);
        let pixel_thresh = self.local_threshold.round().clamp(1.0, 255.0) as u8;
        if score >= self.mad_threshold {
            let rect = diff_bounding_rect(&self.prev_luma, &self.scratch_luma, width, height, pixel_thresh)
                .or(Some((0, 0, width, height)));
            self.commit_frame(width, height, raw);
            return ChangeVerdict {
                changed: true,
                score,
                changed_rect: rect,
            };
        }

        // Stage 3: 4x4 cell max diff + 4x48 px caret-blink suppression.
        let max_cell_diff = max_cell_mad(&self.prev_luma, &self.scratch_luma, width, height, CELL_SIZE);
        if max_cell_diff > self.local_threshold {
            let rect = diff_bounding_rect(&self.prev_luma, &self.scratch_luma, width, height, pixel_thresh);
            if let Some((x, y, w, h)) = rect {
                if w <= CARET_MAX_W && h <= CARET_MAX_H {
                    // Suppress thin blinking text caret; retain previous baseline frame.
                    return ChangeVerdict {
                        changed: false,
                        score,
                        changed_rect: None,
                    };
                }
                self.commit_frame(width, height, raw);
                return ChangeVerdict {
                    changed: true,
                    score: max_cell_diff.max(score),
                    changed_rect: Some((x, y, w, h)),
                };
            }
        }

        ChangeVerdict {
            changed: false,
            score,
            changed_rect: None,
        }
    }

    fn commit_frame(&mut self, width: u32, height: u32, raw: &[u8]) {
        self.prev_w = width;
        self.prev_h = height;
        if self.prev_raw.len() != raw.len() {
            zero_sensitive_bytes(&mut self.prev_raw);
            self.prev_raw.resize(raw.len(), 0);
        }
        self.prev_raw.copy_from_slice(raw);
        std::mem::swap(&mut self.prev_luma, &mut self.scratch_luma);
        std::mem::swap(&mut self.prev_thumb, &mut self.scratch_thumb);
    }
}

fn rgb_to_luma_into(rgb: &[u8], out: &mut Vec<u8>) {
    let pixels = rgb.len() / 3;
    out.clear();
    out.reserve(pixels.saturating_sub(out.capacity()));
    for px in rgb.as_chunks::<3>().0 {
        let luma = (u32::from(px[0]) * 299 + u32::from(px[1]) * 587 + u32::from(px[2]) * 114 + 500) / 1000;
        out.push(luma.min(255) as u8);
    }
}

fn downsample_thumb_into(
    luma: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    out: &mut Vec<u8>,
) {
    let target_len = (dst_w as usize) * (dst_h as usize);
    out.clear();
    out.resize(target_len, 0);
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return;
    }

    for ty in 0..dst_h {
        let y0 = (u64::from(ty) * u64::from(src_h) / u64::from(dst_h)) as u32;
        let y1 = ((u64::from(ty + 1) * u64::from(src_h) / u64::from(dst_h)) as u32)
            .max(y0 + 1)
            .min(src_h);
        for tx in 0..dst_w {
            let x0 = (u64::from(tx) * u64::from(src_w) / u64::from(dst_w)) as u32;
            let x1 = ((u64::from(tx + 1) * u64::from(src_w) / u64::from(dst_w)) as u32)
                .max(x0 + 1)
                .min(src_w);
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in y0..y1 {
                let row = (y as usize) * (src_w as usize);
                for x in x0..x1 {
                    sum += u64::from(luma[row + x as usize]);
                    count += 1;
                }
            }
            out[(ty as usize) * (dst_w as usize) + tx as usize] =
                sum.checked_div(count).unwrap_or(0) as u8;
        }
    }
}

fn mad_u8(a: &[u8], b: &[u8]) -> f32 {
    if a.is_empty() || a.len() != b.len() {
        return 255.0;
    }
    let sum: u64 = a.iter().zip(b.iter()).map(|(&x, &y)| u64::from(x.abs_diff(y))).sum();
    sum as f32 / a.len() as f32
}

fn max_cell_mad(prev: &[u8], curr: &[u8], width: u32, height: u32, cell: u32) -> f32 {
    if prev.len() != curr.len() || width == 0 || height == 0 || cell == 0 {
        return 255.0;
    }
    let mut best = 0.0f32;
    let mut y = 0u32;
    while y < height {
        let y_end = (y + cell).min(height);
        let mut x = 0u32;
        while x < width {
            let x_end = (x + cell).min(width);
            let mut sum = 0u64;
            let mut count = 0u64;
            for cy in y..y_end {
                let row = (cy as usize) * (width as usize);
                for cx in x..x_end {
                    let idx = row + cx as usize;
                    sum += u64::from(prev[idx].abs_diff(curr[idx]));
                    count += 1;
                }
            }
            if count > 0 {
                let cell_mad = sum as f32 / count as f32;
                if cell_mad > best {
                    best = cell_mad;
                }
            }
            x += cell;
        }
        y += cell;
    }
    best
}

fn diff_bounding_rect(
    prev: &[u8],
    curr: &[u8],
    width: u32,
    height: u32,
    threshold: u8,
) -> Option<(u32, u32, u32, u32)> {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut found = false;

    for y in 0..height {
        let row = (y as usize) * (width as usize);
        for x in 0..width {
            let idx = row + x as usize;
            if prev[idx].abs_diff(curr[idx]) > threshold {
                if !found {
                    min_x = x;
                    max_x = x;
                    min_y = y;
                    max_y = y;
                    found = true;
                } else {
                    if x < min_x {
                        min_x = x;
                    }
                    if x > max_x {
                        max_x = x;
                    }
                    if y < min_y {
                        min_y = y;
                    }
                    if y > max_y {
                        max_y = y;
                    }
                }
            }
        }
    }

    found.then_some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint_rect(rgb: &mut [u8], width: u32, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
        for py in y..(y + h) {
            for px in x..(x + w) {
                let idx = ((py * width + px) * 3) as usize;
                rgb[idx..idx + 3].copy_from_slice(&color);
            }
        }
    }

    #[test]
    fn stage1_identical_frame_is_unchanged_with_zero_score() {
        let mut gate = ChangeGate::default();
        let frame = vec![30u8; 320 * 180 * 3];

        let first = gate.check(320, 180, &frame);
        assert!(first.changed);
        assert_eq!(first.changed_rect, Some((0, 0, 320, 180)));

        let second = gate.check(320, 180, &frame);
        assert!(!second.changed);
        assert_eq!(second.score, 0.0);
        assert_eq!(second.changed_rect, None);
    }

    #[test]
    fn stage3_suppresses_caret_blink_up_to_4x48() {
        let w = 320u32;
        let h = 180u32;
        let base = vec![20u8; (w * h * 3) as usize];
        let mut with_caret = base.clone();
        // Typical 2x20 blinking caret
        paint_rect(&mut with_caret, w, 100, 60, 2, 20, [245, 245, 245]);

        let mut gate = ChangeGate::default();
        assert!(gate.check(w, h, &base).changed);
        let verdict = gate.check(w, h, &with_caret);
        assert!(!verdict.changed, "2x20 caret blink must be suppressed: {verdict:?}");
        assert_eq!(verdict.changed_rect, None);

        // Exact boundary 4x48 caret
        let mut max_caret = base.clone();
        paint_rect(&mut max_caret, w, 100, 40, CARET_MAX_W, CARET_MAX_H, [255, 255, 255]);
        let boundary_verdict = gate.check(w, h, &max_caret);
        assert!(!boundary_verdict.changed, "4x48 caret blink must be suppressed: {boundary_verdict:?}");

        // Caret turning off again stays unchanged
        let off = gate.check(w, h, &base);
        assert!(!off.changed);
    }

    #[test]
    fn stage3_detects_single_typed_character_and_thin_progress_bar() {
        let w = 320u32;
        let h = 180u32;
        let base = vec![20u8; (w * h * 3) as usize];
        let mut typed = base.clone();
        // Single 8x16 character glyph box
        paint_rect(&mut typed, w, 100, 60, 8, 16, [240, 240, 240]);

        let mut gate = ChangeGate::default();
        assert!(gate.check(w, h, &base).changed);
        let char_verdict = gate.check(w, h, &typed);
        assert!(char_verdict.changed, "1-char 8x16 edit must be detected: {char_verdict:?}");
        assert_eq!(char_verdict.changed_rect, Some((100, 60, 8, 16)));

        // Thin horizontal progress bar (width 24 > CARET_MAX_W, height 2)
        let mut bar = typed.clone();
        paint_rect(&mut bar, w, 40, 120, 24, 2, [14, 165, 233]);
        let bar_verdict = gate.check(w, h, &bar);
        assert!(bar_verdict.changed, "thin horizontal progress bar must be detected: {bar_verdict:?}");
        assert_eq!(bar_verdict.changed_rect, Some((40, 120, 24, 2)));
    }

    #[test]
    fn stage2_detects_global_change_and_clear_sensitive_zeroes_state() {
        let w = 160u32;
        let h = 100u32;
        let a = vec![10u8; (w * h * 3) as usize];
        let b = vec![90u8; (w * h * 3) as usize];
        let mut gate = ChangeGate::default();
        assert!(gate.check(w, h, &a).changed);
        let changed = gate.check(w, h, &b);
        assert!(changed.changed);
        assert!(changed.score >= DEFAULT_MAD_THRESHOLD);
        assert_eq!(changed.changed_rect, Some((0, 0, w, h)));

        gate.clear_sensitive();
        assert!(gate.prev_raw.is_empty());
        assert!(gate.prev_luma.is_empty());
        assert!(gate.prev_thumb.is_empty());
    }
}
