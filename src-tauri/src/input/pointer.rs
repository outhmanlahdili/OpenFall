//! Window-local pointer input. Never move or borrow the user's system pointer.
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassLongW, GetClientRect, GetForegroundWindow, GetWindowRect,
    GetWindowThreadProcessId, PostMessageW, SetForegroundWindow, WindowFromPoint, CS_DBLCLKS,
    GA_ROOT, GCL_STYLE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

type Position = (i32, i32);

fn packed((x, y): Position) -> LPARAM {
    LPARAM(((x as u16 as u32) | ((y as u16 as u32) << 16)) as isize)
}

pub(crate) fn foreground_center(width: u32, height: u32) -> Position {
    let mut rect = RECT::default();
    let foreground = unsafe { GetForegroundWindow() };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(foreground, Some(&mut pid)) };
    if pid != std::process::id() && unsafe { GetWindowRect(foreground, &mut rect) }.is_ok() {
        let center = (
            rect.left.midpoint(rect.right),
            rect.top.midpoint(rect.bottom),
        );
        if (center.0 as u32) < width && (center.1 as u32) < height {
            return center;
        }
    }
    ((width / 2) as i32, (height / 2) as i32)
}

pub(crate) fn scroll_position((x, y): Position, width: u32, height: u32) -> Position {
    let root = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    if root == unsafe { GetForegroundWindow() } {
        (x, y)
    } else {
        foreground_center(width, height)
    }
}

// Keep a drag bound to the original child window even when crossing siblings.
pub(crate) struct Target {
    hwnd: HWND,
    root: HWND,
    position: Position,
    release: Option<u32>,
}

impl Target {
    pub fn at((x, y): Position) -> Result<Self, String> {
        let hwnd = unsafe { WindowFromPoint(POINT { x, y }) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 || pid == std::process::id() {
            return Err("Pointer target not found in current view".into());
        }
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        let target = Self {
            hwnd,
            root,
            position: (x, y),
            release: None,
        };
        let (cx, cy) = target.client_position()?;
        let mut rect = RECT::default();
        unsafe { GetClientRect(hwnd, &mut rect) }.map_err(|err| err.to_string())?;
        if cx < 0 || cy < 0 || cx >= rect.right || cy >= rect.bottom {
            return Err("The independent pointer cannot operate this window border.".into());
        }
        Ok(target)
    }

    fn client_position(&self) -> Result<Position, String> {
        let mut point = POINT {
            x: self.position.0,
            y: self.position.1,
        };
        if !unsafe { ScreenToClient(self.hwnd, &mut point) }.as_bool() {
            return Err("Pointer target not found in current view".into());
        }
        Ok((point.x, point.y))
    }

    fn send(&self, message: u32, flags: usize, position: Position) -> Result<(), String> {
        unsafe { PostMessageW(Some(self.hwnd), message, WPARAM(flags), packed(position)) }
            .map_err(|err| format!("Window rejected independent pointer input: {err}"))
    }

    pub fn press(&mut self, right: bool) -> Result<(), String> {
        if unsafe { GetForegroundWindow() } != self.root {
            let _ = unsafe { SetForegroundWindow(self.root) };
        }
        let (x, y) = self.position;
        if unsafe { WindowFromPoint(POINT { x, y }) } != self.hwnd {
            return Err("Pointer target not found in current view".into());
        }
        let pos = self.client_position()?;
        self.send(WM_MOUSEMOVE, 0, pos)?;
        let (down, up, flag) = if right {
            (WM_RBUTTONDOWN, WM_RBUTTONUP, 2)
        } else {
            (WM_LBUTTONDOWN, WM_LBUTTONUP, 1)
        };
        self.send(down, flag, pos)?;
        self.release = Some(up);
        Ok(())
    }

    pub fn drag_to(&mut self, position: Position) -> Result<(), String> {
        self.position = position;
        self.send(WM_MOUSEMOVE, 1, self.client_position()?)
    }

    pub fn release(&mut self) -> Result<(), String> {
        if let Some(up) = self.release {
            self.send(up, 0, self.client_position()?)?;
            self.release = None;
        }
        Ok(())
    }

    pub fn click(mut self, right: bool, double: bool) -> Result<(), String> {
        self.press(right)?;
        self.release()?;
        if double {
            let style = unsafe { GetClassLongW(self.hwnd, GCL_STYLE) };
            let down = if style & CS_DBLCLKS.0 != 0 {
                WM_LBUTTONDBLCLK
            } else {
                WM_LBUTTONDOWN
            };
            self.send(down, 1, self.client_position()?)?;
            self.release = Some(WM_LBUTTONUP);
            self.release()?;
        }
        Ok(())
    }

    pub fn scroll(&self, delta: i32) -> Result<(), String> {
        // WM_MOUSEWHEEL uniquely takes screen coordinates.
        self.send(WM_MOUSEWHEEL, (delta as u16 as usize) << 16, self.position)
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        let _ = self.release();
    }
}
