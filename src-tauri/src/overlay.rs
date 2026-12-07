use parking_lot::Mutex;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::Relaxed};
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1RenderTarget,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetMonitorInfoW,
    MonitorFromWindow, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetForegroundWindow,
    GetMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_APP, WM_DESTROY, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const SHOW: u32 = WM_APP + 1;
const TIMER: usize = 1;
const WIDTH: f32 = 268.0;
const HEIGHT: f32 = 62.0;
const MARGIN: f32 = 6.0;
const DOWN: f32 = 0.377;

static ALIVE: Mutex<bool> = Mutex::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static MESSAGE: Mutex<Option<(String, String)>> = Mutex::new(None);
static ACCENT: AtomicU32 = AtomicU32::new(0x4c7dff);

pub fn accent_rgb() -> u32 {
    ACCENT.load(Relaxed)
}

pub fn set_accent(name: &str) {
    let rgb = match name {
        "violet" => 0x8b6bff,
        "teal" => 0x18b7a6,
        "rose" => 0xff5d8f,
        "red" => 0xe5262b,
        "amber" => 0xf0a63c,
        "white" | "black" => 0xededf0,
        _ => 0x4c7dff,
    };
    ACCENT.store(rgb, Relaxed);
}

pub fn show(title: &str, detail: &str) {
    *MESSAGE.lock() = Some((title.to_string(), detail.to_string()));
    let mut alive = ALIVE.lock();
    if *alive {
        let h = WINDOW.load(Relaxed);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(h as _)), SHOW, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    *alive = std::thread::Builder::new()
        .name("overlay".into())
        .spawn(|| {
            if let Err(e) = run() {
                log::warn!("overlay: {e}");
                WINDOW.store(0, Relaxed);
                *ALIVE.lock() = false;
            }
        })
        .is_ok();
}

unsafe fn present(h: HWND) {
    let message = MESSAGE.lock().take();
    if let Some((title, detail)) = message {
        if let Err(e) = draw(h, &title, &detail) {
            log::warn!("overlay: {e}");
        }
        SetTimer(Some(h), TIMER, 2200, None);
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        SHOW => {
            present(h);
            LRESULT(0)
        }
        WM_TIMER => {
            let mut alive = ALIVE.lock();
            if MESSAGE.lock().is_some() {
                drop(alive);
                present(h);
                return LRESULT(0);
            }
            *alive = false;
            WINDOW.store(0, Relaxed);
            drop(alive);
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn run() -> Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("HindsightMessage"),
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("HindsightMessage"),
            w!("Hindsight"),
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
        WINDOW.store(h.0 as isize, Relaxed);
        present(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn place(monitor: RECT, w: i32, h: i32, scale: f32) -> POINT {
    let tall = (monitor.bottom - monitor.top) as f32;
    POINT {
        x: monitor.right - w - (MARGIN * scale) as i32,
        y: monitor.top + (tall * DOWN) as i32 - h / 2,
    }
}

unsafe fn draw(h: HWND, title: &str, detail: &str) -> Result<()> {
    let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut info);
    let (mut dx, mut dy) = (96u32, 96u32);
    let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let scale = dx as f32 / 96.0;
    let (w, ht) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);

    let dc = CreateCompatibleDC(None);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -ht,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
    let old = SelectObject(dc, bitmap.into());

    let result = (|| -> Result<()> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target: ID2D1DCRenderTarget =
            factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0 * scale,
                dpiY: 96.0 * scale,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
        target.BindDC(
            dc,
            &RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: ht,
            },
        )?;
        let rt: ID2D1RenderTarget = target.cast()?;
        rt.BeginDraw();
        rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let body = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: WIDTH - 0.5,
                bottom: HEIGHT - 0.5,
            },
            radiusX: 10.0,
            radiusY: 10.0,
        };
        let fill = rt.CreateSolidColorBrush(&color(0.071, 0.075, 0.086, 0.95), None)?;
        let edge = rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 0.10), None)?;
        let rgb = ACCENT.load(Relaxed);
        let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
        let accent = rt.CreateSolidColorBrush(&color(part(16), part(8), part(0), 1.0), None)?;
        let bright = rt.CreateSolidColorBrush(&color(0.95, 0.96, 0.98, 1.0), None)?;
        let dim = rt.CreateSolidColorBrush(&color(0.62, 0.65, 0.71, 1.0), None)?;
        rt.FillRoundedRectangle(&body, &fill);
        rt.DrawRoundedRectangle(&body, &edge, 1.0, None);
        let center = windows_numerics(26.0, HEIGHT / 2.0);
        rt.DrawEllipse(
            &D2D1_ELLIPSE {
                point: center,
                radiusX: 10.0,
                radiusY: 10.0,
            },
            &accent,
            2.5,
            None,
        );
        rt.FillEllipse(
            &D2D1_ELLIPSE {
                point: center,
                radiusX: 4.0,
                radiusY: 4.0,
            },
            &bright,
        );
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let text = |s: &str, size: f32, weight: i32, rect: D2D_RECT_F, brush: &_| -> Result<()> {
            let f = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let wide: Vec<u16> = s.encode_utf16().collect();
            rt.DrawText(
                &wide,
                &f,
                &rect,
                brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            Ok(())
        };
        let left = 50.0;
        let right = WIDTH - 12.0;
        let solid: windows::Win32::Graphics::Direct2D::ID2D1Brush = bright.cast()?;
        let soft: windows::Win32::Graphics::Direct2D::ID2D1Brush = dim.cast()?;
        if detail.is_empty() {
            let r = D2D_RECT_F {
                left,
                top: 20.0,
                right,
                bottom: 46.0,
            };
            text(title, 14.0, 600, r, &solid)?;
        } else {
            let r = D2D_RECT_F {
                left,
                top: 11.0,
                right,
                bottom: 32.0,
            };
            text(title, 14.0, 600, r, &solid)?;
            let r = D2D_RECT_F {
                left,
                top: 31.0,
                right,
                bottom: 52.0,
            };
            text(detail, 12.0, 400, r, &soft)?;
        }
        rt.EndDraw(None, None)?;

        let position = place(info.rcMonitor, w, ht, scale);
        let size = SIZE { cx: w, cy: ht };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            h,
            None,
            Some(&position),
            Some(&size),
            Some(dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )?;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    })();
    SelectObject(dc, old);
    let _ = DeleteObject(bitmap.into());
    let _ = DeleteDC(dc);
    result
}

fn windows_numerics(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(left: i32, top: i32, w: i32, h: i32, scale: f32) -> RECT {
        let (cw, ch) = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        let monitor = RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let p = place(monitor, cw, ch, scale);
        RECT {
            left: p.x,
            top: p.y,
            right: p.x + cw,
            bottom: p.y + ch,
        }
    }

    #[test]
    fn message_is_at_the_right_edge_below_the_corner() {
        let r = at(0, 0, 2560, 1440, 1.0);
        assert!(r.left >= 2187 && r.right <= 2556, "{r:?}");
        assert!(r.top >= 467 && r.bottom <= 617, "{r:?}");
        for (left, top, w, h, scale) in [
            (0, 0, 1920, 1080, 1.0),
            (0, 0, 3840, 2160, 1.5),
            (0, 0, 1366, 768, 1.25),
            (-1080, -400, 1080, 1920, 1.0),
        ] {
            let r = at(left, top, w, h, scale);
            assert!(r.left > left && r.right < left + w, "{r:?}");
            assert!(r.top > top + h / 4 && r.bottom < top + h / 2, "{r:?}");
        }
    }
}
