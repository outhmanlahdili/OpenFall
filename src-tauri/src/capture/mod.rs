use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, RgbImage};
#[cfg(test)]
use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod annotate;
pub mod gate;
pub mod settle;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) use win32::capture_agent_screen;

pub(crate) fn foreground_id() -> usize {
    #[cfg(windows)]
    unsafe {
        windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as usize
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub(crate) fn foreground_title() -> String {
    #[cfg(windows)]
    {
        win32::foreground_window_title()
    }
    #[cfg(not(windows))]
    {
        String::new()
    }
}

use crate::uia::UiElement;

const JPEG_QUALITY: u8 = 68;
const SAMPLE_HASH_LEN: usize = 8192;
const DEFAULT_BYTE_TOLERANCE: u8 = 8;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenFrameMeta {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub timestamp_ms: u64,
    pub changed: bool,
}

/// Captured desktop frame ready for vision-language model inference.
///
/// `width` and `height` reflect the physical primary-screen dimensions so
/// normalized `[0..1000]` coordinates map back accurately via [`normalized_to_physical`].
/// `jpeg_bytes` / `jpeg_base64` are proportionally resized to at most `max_width`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub jpeg_bytes: Vec<u8>,
    pub jpeg_base64: String,
    pub sample_hash_bytes: Vec<u8>,
    pub timestamp_ms: u64,
    pub changed: bool,
    pub foreground_title: String,
}

/// Maps normalized [0..1000] vision model coordinates back to physical screen pixels.
pub fn normalized_to_physical(norm_x: u32, norm_y: u32, width: u32, height: u32) -> (i32, i32) {
    let cx = norm_x.min(1000) as f64 / 1000.0;
    let cy = norm_y.min(1000) as f64 / 1000.0;
    let px = (cx * width.saturating_sub(1) as f64).round() as i32;
    let py = (cy * height.saturating_sub(1) as f64).round() as i32;
    (px, py)
}

/// Computes normalized fraction of bytes that differ between two equal-sized frame samples.
pub fn frame_diff_ratio(prev: &[u8], curr: &[u8], byte_tolerance: u8) -> f32 {
    if prev.is_empty() || prev.len() != curr.len() {
        return 1.0;
    }
    let changed = prev
        .iter()
        .zip(curr.iter())
        .filter(|(a, b)| a.abs_diff(**b) > byte_tolerance)
        .count();
    changed as f32 / prev.len() as f32
}

/// Enables Per-Monitor V2 DPI awareness for physical-pixel capture and coordinates.
pub fn ensure_dpi_aware() {
    #[cfg(windows)]
    win32::ensure_dpi_aware();
}

/// Returns the primary monitor dimensions in physical pixels `(width, height)`.
pub fn get_screen_dimensions() -> (u32, u32) {
    #[cfg(windows)]
    {
        win32::get_screen_dimensions()
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

/// Intermediate captured screen frame before annotation and JPEG encoding.
/// Allows OpenFall to check the sensitive-window privacy blocklist and collect
/// UIAutomation elements before spending time encoding or sending pixels.
pub struct RawScreenCapture {
    pub width: u32,
    pub height: u32,
    pub resized: RgbImage,
    pub sample_hash_bytes: Vec<u8>,
    pub timestamp_ms: u64,
    pub changed: bool,
    pub foreground_title: String,
}

impl Drop for RawScreenCapture {
    fn drop(&mut self) {
        zero_sensitive_bytes(self.resized.as_mut());
        zero_sensitive_bytes(&mut self.sample_hash_bytes);
    }
}

impl RawScreenCapture {
    /// Zeroes raw pixel and hash buffers immediately (used for blocked sensitive windows).
    pub fn clear_sensitive(&mut self) {
        zero_sensitive_bytes(self.resized.as_mut());
        zero_sensitive_bytes(&mut self.sample_hash_bytes);
        self.sample_hash_bytes.clear();
    }

    /// Annotates the resized frame with Set-of-Mark element boxes, edge ruler ticks,
    /// and the optional cursor crosshair, then encodes to JPEG + Base64.
    pub fn finalize_jpeg(
        mut self,
        elements: &[UiElement],
        cursor_norm: Option<(u32, u32)>,
    ) -> Result<CapturedFrame, String> {
        if !elements.is_empty() || cursor_norm.is_some() {
            annotate::annotate_frame(&mut self.resized, elements, cursor_norm);
        }

        let mut jpeg_bytes = Vec::new();
        let quality = if self.resized.width() > 1024 { 74 } else { JPEG_QUALITY };
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, quality);
        let encode_res = encoder.encode(
            self.resized.as_raw(),
            self.resized.width(),
            self.resized.height(),
            ExtendedColorType::Rgb8,
        );
        // Zero raw RGB pixels immediately once encoding finishes (or fails).
        zero_sensitive_bytes(self.resized.as_mut());
        if let Err(e) = encode_res {
            zero_sensitive_bytes(&mut jpeg_bytes);
            return Err(format!("JPEG encoding failed: {e}"));
        }

        let jpeg_base64 = BASE64_STANDARD.encode(&jpeg_bytes);
        let sample_hash_bytes = std::mem::take(&mut self.sample_hash_bytes);

        Ok(CapturedFrame {
            width: self.width,
            height: self.height,
            jpeg_bytes,
            jpeg_base64,
            sample_hash_bytes,
            timestamp_ms: self.timestamp_ms,
            changed: self.changed,
            foreground_title: std::mem::take(&mut self.foreground_title),
        })
    }
}

impl CapturedFrame {
    /// Zeroes encoded JPEG bytes and sample hash in place.
    pub fn clear_sensitive(&mut self) {
        zero_sensitive_bytes(&mut self.jpeg_bytes);
        self.jpeg_bytes.clear();
        zero_sensitive_bytes(&mut self.sample_hash_bytes);
        self.sample_hash_bytes.clear();
    }

    /// Moves the sample hash out without cloning the 8 KB buffer.
    pub fn take_sample_hash(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.sample_hash_bytes)
    }
}

/// Maps physical screen pixel coordinates `(x, y)` to normalized `[0..1000]` coordinates.
pub fn physical_to_normalized(x: i32, y: i32, width: u32, height: u32) -> (u32, u32) {
    let max_x = width.saturating_sub(1);
    let max_y = height.saturating_sub(1);
    if max_x == 0 || max_y == 0 {
        return (0, 0);
    }
    let nx = ((x.clamp(0, max_x as i32) as f64 / max_x as f64) * 1000.0).round() as u32;
    let ny = ((y.clamp(0, max_y as i32) as f64 / max_y as f64) * 1000.0).round() as u32;
    (nx.min(1000), ny.min(1000))
}

/// Captures the primary screen into a resized RGB buffer before annotation/encoding.
pub fn capture_raw_screen(
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
) -> Result<RawScreenCapture, String> {
    #[cfg(windows)]
    {
        win32::capture_raw_screen(prev_sample, max_width, diff_threshold)
    }
    #[cfg(not(windows))]
    {
        let _ = (prev_sample, max_width, diff_threshold);
        Err("Screen capture is only supported on Windows".into())
    }
}

/// Captures the primary screen, downscales proportionally to `max_width`,
/// JPEG-encodes, and computes change detection against `prev_sample`.
pub fn capture_screen(
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
) -> Result<CapturedFrame, String> {
    #[cfg(windows)]
    {
        win32::capture_screen(prev_sample, max_width, diff_threshold)
    }
    #[cfg(not(windows))]
    {
        let _ = (prev_sample, max_width, diff_threshold);
        Err("Screen capture is only supported on Windows".into())
    }
}

pub(crate) fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub(crate) fn bgra_to_rgb(bgra: &[u8]) -> Vec<u8> {
    let pixel_count = bgra.len() / 4;
    let mut rgb = vec![0u8; pixel_count * 3];
    for (src, dst) in bgra.as_chunks::<4>().0.iter().zip(rgb.as_chunks_mut::<3>().0) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
    }
    rgb
}

pub(crate) fn target_dimensions(width: u32, height: u32, max_width: u32) -> (u32, u32) {
    if max_width > 0 && width > max_width {
        let ratio = max_width as f64 / width as f64;
        let new_h = ((height as f64 * ratio).round() as u32).max(1);
        (max_width, new_h)
    } else {
        (width, height)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_raw_capture_prescaled(
    bgra: &[u8],
    src_width: u32,
    src_height: u32,
    dst_width: u32,
    dst_height: u32,
    prev_sample: Option<&[u8]>,
    diff_threshold: f32,
    foreground_title: String,
    timestamp_ms: u64,
) -> Result<RawScreenCapture, String> {
    let expected = (dst_width as usize)
        .checked_mul(dst_height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Frame dimensions overflow".to_string())?;
    if bgra.len() < expected {
        return Err(format!(
            "Incomplete frame buffer: got {} bytes, expected {}",
            bgra.len(),
            expected
        ));
    }

    let rgb = bgra_to_rgb(&bgra[..expected]);
    let resized = RgbImage::from_raw(dst_width, dst_height, rgb)
        .ok_or_else(|| "Failed to construct RGB image from captured pixels".to_string())?;

    let sample_hash_bytes = compute_sample_hash(resized.as_raw(), SAMPLE_HASH_LEN);
    let changed = match prev_sample {
        Some(prev) => {
            frame_diff_ratio(prev, &sample_hash_bytes, DEFAULT_BYTE_TOLERANCE) > diff_threshold
        }
        None => true,
    };

    Ok(RawScreenCapture {
        width: src_width,
        height: src_height,
        resized,
        sample_hash_bytes,
        timestamp_ms,
        changed,
        foreground_title,
    })
}

pub(crate) fn zero_sensitive_bytes(buf: &mut [u8]) {
    buf.fill(0);
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

pub(crate) fn compute_sample_hash(rgb_bytes: &[u8], target_len: usize) -> Vec<u8> {
    if rgb_bytes.is_empty() || target_len == 0 {
        return Vec::new();
    }
    if rgb_bytes.len() <= target_len {
        return rgb_bytes.to_vec();
    }
    // Sample complete RGB triplets so aspect ratios where byte_len/target_len
    // is a multiple of 3 (e.g. 1024x576, 1024x640, 1280x800) still detect pure
    // green/blue UI changes instead of inspecting only the red channel.
    let pixel_count = rgb_bytes.len() / 3;
    let sample_pixels = (target_len / 3).max(1);
    if pixel_count <= sample_pixels {
        return rgb_bytes[..pixel_count * 3].to_vec();
    }
    let step = pixel_count as f64 / sample_pixels as f64;
    let mut out = Vec::with_capacity(sample_pixels * 3);
    for i in 0..sample_pixels {
        let px_idx = ((i as f64 * step) as usize).min(pixel_count - 1);
        let offset = px_idx * 3;
        out.extend_from_slice(&rgb_bytes[offset..offset + 3]);
    }
    out
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_raw_capture(
    bgra: &[u8],
    width: u32,
    height: u32,
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
    foreground_title: String,
    timestamp_ms: u64,
) -> Result<RawScreenCapture, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Frame dimensions overflow".to_string())?;
    if bgra.len() < expected {
        return Err(format!(
            "Incomplete frame buffer: got {} bytes, expected {}",
            bgra.len(),
            expected
        ));
    }

    let rgb_full = bgra_to_rgb(&bgra[..expected]);
    let full_img = RgbImage::from_raw(width, height, rgb_full)
        .ok_or_else(|| "Failed to construct RGB image from captured pixels".to_string())?;

    let resized = if max_width > 0 && width > max_width {
        let ratio = max_width as f64 / width as f64;
        let new_h = ((height as f64 * ratio).round() as u32).max(1);
        image::imageops::resize(&full_img, max_width, new_h, FilterType::Triangle)
    } else {
        full_img
    };

    let sample_hash_bytes = compute_sample_hash(resized.as_raw(), SAMPLE_HASH_LEN);
    let changed = match prev_sample {
        Some(prev) => {
            frame_diff_ratio(prev, &sample_hash_bytes, DEFAULT_BYTE_TOLERANCE) > diff_threshold
        }
        None => true,
    };

    Ok(RawScreenCapture {
        width,
        height,
        resized,
        sample_hash_bytes,
        timestamp_ms,
        changed,
        foreground_title,
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_captured_frame(
    bgra: &[u8],
    width: u32,
    height: u32,
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
    foreground_title: String,
    timestamp_ms: u64,
) -> Result<CapturedFrame, String> {
    let raw = build_raw_capture(
        bgra,
        width,
        height,
        prev_sample,
        max_width,
        diff_threshold,
        foreground_title,
        timestamp_ms,
    )?;
    raw.finalize_jpeg(&[], None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_normalized_coords_accurately() {
        assert_eq!(normalized_to_physical(0, 0, 1920, 1080), (0, 0));
        assert_eq!(normalized_to_physical(1000, 1000, 1920, 1080), (1919, 1079));
        assert_eq!(normalized_to_physical(500, 500, 1920, 1080), (960, 540));
    }

    #[test]
    fn detects_frame_diff_ratio() {
        let a = vec![10, 20, 30, 40];
        let b = vec![10, 21, 30, 40];
        assert_eq!(frame_diff_ratio(&a, &b, 2), 0.0);
        let c = vec![10, 200, 30, 40];
        assert!((frame_diff_ratio(&a, &c, 2) - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn converts_bgra_to_rgb() {
        let bgra = vec![10, 20, 30, 255, 40, 50, 60, 128];
        assert_eq!(bgra_to_rgb(&bgra), vec![30, 20, 10, 60, 50, 40]);
    }

    #[test]
    fn sample_hash_bounds_length() {
        let data: Vec<u8> = (0..10_000).map(|i| (i % 256) as u8).collect();
        let sample = compute_sample_hash(&data, SAMPLE_HASH_LEN);
        assert!(sample.len() <= SAMPLE_HASH_LEN);
        assert_eq!(sample.len() % 3, 0);
        assert!(!sample.is_empty());

        let small = vec![1u8, 2, 3];
        assert_eq!(compute_sample_hash(&small, SAMPLE_HASH_LEN), small);
    }

    #[test]
    fn sample_hash_detects_pure_green_and_blue_changes_on_16_9_and_16_10() {
        // 1024x576 and 1024x640 have byte_len/8192 exactly divisible by 3.
        for (w, h) in [(1024usize, 576usize), (1024, 640), (1280, 800)] {
            let mut base = vec![0u8; w * h * 3];
            let base_hash = compute_sample_hash(&base, SAMPLE_HASH_LEN);
            assert_eq!(base_hash.len() % 3, 0);

            // Pure green change (red stays 0)
            for px in base.as_chunks_mut::<3>().0 {
                px[1] = 200;
            }
            let green_hash = compute_sample_hash(&base, SAMPLE_HASH_LEN);
            assert!(
                frame_diff_ratio(&base_hash, &green_hash, DEFAULT_BYTE_TOLERANCE) > 0.30,
                "pure green change missed on {w}x{h}"
            );

            // Pure blue change (red and green stay 0)
            for px in base.as_chunks_mut::<3>().0 {
                px[1] = 0;
                px[2] = 200;
            }
            let blue_hash = compute_sample_hash(&base, SAMPLE_HASH_LEN);
            assert!(
                frame_diff_ratio(&base_hash, &blue_hash, DEFAULT_BYTE_TOLERANCE) > 0.30,
                "pure blue change missed on {w}x{h}"
            );
        }
    }

    #[test]
    fn clear_sensitive_zeroes_pixels_and_hash() {
        let bgra = vec![0xAAu8; 4 * 4 * 4];
        let mut raw =
            build_raw_capture(&bgra, 4, 4, None, 1024, 0.01, "1Password".into(), 1).unwrap();
        assert!(raw.resized.as_raw().iter().any(|&b| b != 0));
        assert!(raw.sample_hash_bytes.iter().any(|&b| b != 0));
        raw.clear_sensitive();
        assert!(raw.resized.as_raw().iter().all(|&b| b == 0));
        assert!(raw.sample_hash_bytes.is_empty());
    }

    #[test]
    fn captured_frame_clear_sensitive_and_take_sample_hash_work() {
        let bgra = vec![0x55u8; 8 * 8 * 4];
        let mut frame =
            build_captured_frame(&bgra, 8, 8, None, 1024, 0.01, "Test".into(), 42).unwrap();
        let taken = frame.take_sample_hash();
        assert!(!taken.is_empty());
        assert!(frame.sample_hash_bytes.is_empty());
        assert!(!frame.jpeg_bytes.is_empty());
        frame.clear_sensitive();
        assert!(frame.jpeg_bytes.is_empty());
    }

    #[test]
    fn builds_jpeg_frame_and_detects_change() {
        let bgra = vec![0x22u8; 4 * 4 * 4];
        let frame1 = build_captured_frame(&bgra, 4, 4, None, 1280, 0.02, "Test".into(), 1234)
            .expect("frame1 should encode");
        assert_eq!(frame1.width, 4);
        assert_eq!(frame1.height, 4);
        assert!(frame1.changed);
        assert!(!frame1.jpeg_bytes.is_empty());
        assert!(!frame1.jpeg_base64.is_empty());
        assert_eq!(frame1.foreground_title, "Test");
        assert_eq!(frame1.timestamp_ms, 1234);

        let frame2 = build_captured_frame(
            &bgra,
            4,
            4,
            Some(&frame1.sample_hash_bytes),
            1280,
            0.02,
            "Test".into(),
            1235,
        )
        .expect("frame2 should encode");
        assert!(!frame2.changed);

        let bgra_alt = vec![0xEEu8; 4 * 4 * 4];
        let frame3 = build_captured_frame(
            &bgra_alt,
            4,
            4,
            Some(&frame1.sample_hash_bytes),
            1280,
            0.02,
            "Test".into(),
            1236,
        )
        .expect("frame3 should encode");
        assert!(frame3.changed);
    }
}
