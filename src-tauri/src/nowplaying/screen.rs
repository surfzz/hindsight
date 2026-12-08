use super::card::{Canvas, Pixels};
use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use parking_lot::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorInfo, GetWindowLongPtrW, LoadCursorW, SetWindowLongPtrW, CURSORINFO, CURSOR_SHOWING, GWL_EXSTYLE,
    IDC_ARROW, MA_NOACTIVATE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow, PeekMessageW,
    RegisterClassW, SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow,
    HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

unsafe extern "system" fn proc(
    h: HWND,
    m: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    match m {
        // Clicking a button must never take focus away from the game.
        WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
        // Acts on press, not release, so a button answers at once.
        WM_LBUTTONDOWN => {
            let x = (l.0 & 0xffff) as i16 as i32;
            let y = ((l.0 >> 16) & 0xffff) as i16 as i32;
            *CLICK.lock() = Some(POINT { x, y });
            windows::Win32::Foundation::LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

static CLICK: Mutex<Option<POINT>> = Mutex::new(None);

/// The cursor position, or nothing while a game has the cursor hidden.
pub fn cursor() -> Option<POINT> {
    let mut info = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    unsafe { GetCursorInfo(&mut info) }.ok()?;
    (info.flags.0 & CURSOR_SHOWING.0 != 0).then_some(info.ptScreenPos)
}

pub struct Monitor {
    pub rect: RECT,
    pub scale: f32,
    pub device: String,
}

pub fn monitor() -> Monitor {
    unsafe {
        let m = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let _ = GetMonitorInfoW(m, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let end = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
        Monitor {
            rect: info.monitorInfo.rcMonitor,
            scale: dx as f32 / 96.0,
            device: String::from_utf16_lossy(&info.szDevice[..end]),
        }
    }
}

pub struct Screen {
    hwnd: HWND,
    shown: bool,
    canvas: Option<Canvas>,
    raised: Option<Instant>,
    interactive: bool,
}

impl Screen {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(None)?;
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("HindsightNowPlaying"),
                ..Default::default()
            });
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("HindsightNowPlaying"),
                w!("Hindsight now playing"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            Ok(Self { hwnd, shown: false, canvas: None, raised: None, interactive: false })
        }
    }

    /// Lets clicks land on the overlay instead of passing through to what is below.
    pub fn set_interactive(&mut self, on: bool) {
        if self.interactive == on {
            return;
        }
        self.interactive = on;
        *CLICK.lock() = None;
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT.0 as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { style & !through } else { style | through });
        }
    }

    /// The last click, in the overlay's own pixels.
    pub fn take_click(&self) -> Option<POINT> {
        CLICK.lock().take()
    }

    pub fn pump(&self) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, Some(self.hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    pub fn show(&mut self, p: &Pixels, at: POINT, alpha: f32) -> Result<()> {
        let size = (p.width as i32, p.height as i32);
        if self.canvas.as_ref().is_none_or(|c| c.size() != size) {
            self.canvas = None;
            self.canvas = Canvas::new(size.0, size.1);
        }
        let Some(canvas) = self.canvas.as_mut() else {
            return Ok(());
        };
        canvas.bytes().copy_from_slice(&p.data);
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&SIZE { cx: size.0, cy: size.1 }),
                Some(canvas.dc()),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if !self.shown {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
            if self.raised.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                self.raised = Some(Instant::now());
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        self.set_interactive(false);
        if self.shown {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.shown = false;
            self.raised = None;
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
