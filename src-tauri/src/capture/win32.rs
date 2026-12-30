use super::{build_raw_capture, current_timestamp_ms, CapturedFrame, RawScreenCapture};
use std::mem::size_of;
use std::sync::Once;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, SM_CXSCREEN,
    SM_CYSCREEN,
};

static DPI_INIT: Once = Once::new();

pub(crate) fn ensure_dpi_aware() {
    DPI_INIT.call_once(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

struct ScreenDcGuard(HDC);

impl Drop for ScreenDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseDC(None, self.0);
            }
        }
    }
}

struct MemoryDcGuard(HDC);

impl Drop for MemoryDcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);

impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ::from(self.0));
            }
        }
    }
}

struct SelectedObjectGuard {
    dc: HDC,
    previous: HGDIOBJ,
}

impl Drop for SelectedObjectGuard {
    fn drop(&mut self) {
        if !self.dc.is_invalid() && !self.previous.is_invalid() {
            unsafe {
                let _ = SelectObject(self.dc, self.previous);
            }
        }
    }
}

pub(crate) fn get_screen_dimensions() -> (u32, u32) {
    ensure_dpi_aware();
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(0) as u32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(0) as u32;
        (w, h)
    }
}

fn foreground_window_title() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return String::new();
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize).saturating_add(1)];
        let copied = GetWindowTextW(hwnd, &mut buf);
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

// Scope exclusion to the actual desktop copy, not resizing, UIA or inference.
struct PillExclusion(HWND);

impl Drop for PillExclusion {
    fn drop(&mut self) {
        if unsafe { SetWindowDisplayAffinity(self.0, WDA_NONE) }.is_err() {
            tracing::warn!("Could not restore command bar capture visibility");
        }
    }
}

pub(crate) fn capture_raw_screen(
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
) -> Result<RawScreenCapture, String> {
    capture_agent_screen(prev_sample, max_width, diff_threshold, HWND::default())
}

pub(crate) fn capture_agent_screen(
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
    pill: HWND,
) -> Result<RawScreenCapture, String> {
    ensure_dpi_aware();
    let (width, height) = get_screen_dimensions();
    if width == 0 || height == 0 {
        return Err("Failed to query valid screen dimensions".into());
    }
    let w_i32 = i32::try_from(width).map_err(|_| "Screen width exceeds i32::MAX".to_string())?;
    let h_i32 = i32::try_from(height).map_err(|_| "Screen height exceeds i32::MAX".to_string())?;

    let buffer_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "Screen capture buffer size overflow".to_string())?;
    let mut bgra = vec![0u8; buffer_len];

    unsafe {
        let screen_dc_raw = GetDC(None);
        if screen_dc_raw.is_invalid() {
            return Err("GetDC(None) returned an invalid handle".into());
        }
        let screen_dc = ScreenDcGuard(screen_dc_raw);

        let mem_dc_raw = CreateCompatibleDC(Some(screen_dc.0));
        if mem_dc_raw.is_invalid() {
            return Err("CreateCompatibleDC failed".into());
        }
        let mem_dc = MemoryDcGuard(mem_dc_raw);

        let bitmap_raw = CreateCompatibleBitmap(screen_dc.0, w_i32, h_i32);
        if bitmap_raw.is_invalid() {
            return Err("CreateCompatibleBitmap failed".into());
        }
        let bitmap = BitmapGuard(bitmap_raw);

        let prev_obj = SelectObject(mem_dc.0, HGDIOBJ::from(bitmap.0));
        if prev_obj.is_invalid() {
            return Err("SelectObject failed".into());
        }
        let selected = SelectedObjectGuard {
            dc: mem_dc.0,
            previous: prev_obj,
        };

        let exclusion = if pill.is_invalid() {
            None
        } else {
            SetWindowDisplayAffinity(pill, WDA_EXCLUDEFROMCAPTURE)
                .map_err(|_| "Could not exclude OpenFall from the agent screenshot.")?;
            Some(PillExclusion(pill))
        };
        BitBlt(mem_dc.0, 0, 0, w_i32, h_i32, Some(screen_dc.0), 0, 0, SRCCOPY)
            .map_err(|e| format!("BitBlt failed: {e}"))?;

        drop(exclusion);

        // Deselect bitmap before calling GetDIBits per Win32 documentation.
        drop(selected);

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w_i32,
                biHeight: -h_i32, // Negative height requests top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };

        let lines = GetDIBits(
            screen_dc.0,
            bitmap.0,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if lines == 0 {
            return Err("GetDIBits failed to extract bitmap pixels".into());
        }
        if lines as u32 != height {
            return Err(format!(
                "GetDIBits extracted {lines} scanlines, expected {height}"
            ));
        }
    }

    let foreground_title = foreground_window_title();
    let timestamp_ms = current_timestamp_ms();
    build_raw_capture(
        &bgra,
        width,
        height,
        prev_sample,
        max_width,
        diff_threshold,
        foreground_title,
        timestamp_ms,
    )
}

pub(crate) fn capture_screen(
    prev_sample: Option<&[u8]>,
    max_width: u32,
    diff_threshold: f32,
) -> Result<CapturedFrame, String> {
    capture_raw_screen(prev_sample, max_width, diff_threshold)?.finalize_jpeg(&[], None)
}
