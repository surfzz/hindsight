use crate::progress::{Shared, DONE, FAILED};
use crate::sys;
use crate::work::{self, Plan};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
    D2D_SIZE_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE,
    D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, D2D1_FEATURE_LEVEL_DEFAULT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 460.0;
const H: f32 = 260.0;
const TOP: f32 = 164.0;
const MID: f32 = 212.0;
const PAD: f32 = 28.0;
const TICK: usize = 1;
const QUIT: u32 = WM_APP + 1;
const URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Install,
    Update,
    Uninstall,
}

#[derive(Clone, PartialEq)]
enum Screen {
    Ready,
    Confirm,
    NeedWebView,
    Working,
    Done,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
    Primary,
    Secondary,
    Change,
    Desktop,
}

pub struct Options {
    pub mode: Mode,
    pub dest: PathBuf,
    pub desktop: bool,
    pub launch: bool,
}

struct Gfx {
    d2d: ID2D1Factory,
    title: IDWriteTextFormat,
    body: IDWriteTextFormat,
    label: IDWriteTextFormat,
    strong: IDWriteTextFormat,
    button: IDWriteTextFormat,
    link: IDWriteTextFormat,
    path: IDWriteTextFormat,
    wrap: IDWriteTextFormat,
    dw: IDWriteFactory,
    round: ID2D1StrokeStyle,
    flat: ID2D1StrokeStyle,
    target: Option<ID2D1HwndRenderTarget>,
}

struct Ui {
    hwnd: HWND,
    opts: Options,
    screen: Screen,
    shared: Arc<Shared>,
    shown: f32,
    spin: f32,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    tracking: bool,
    done_at: Option<Instant>,
    dpi: f32,
    gfx: Gfx,
}

fn rgb(hex: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a,
    }
}

const PANEL: u32 = 0x111215;
const CARD: u32 = 0x181A1F;
const RAISED: u32 = 0x24272D;
const HOVER: u32 = 0x2E323A;
const INK: u32 = 0xECEEF2;
const DIM: u32 = 0xA1A8B4;
const FAINT: u32 = 0x737B89;
const ACCENT: u32 = 0x4C7DFF;
const ACCENT_HOVER: u32 = 0x6690FF;
const DANGER: u32 = 0xE5262B;
const DANGER_HOVER: u32 = 0xF0403F;
const ERROR: u32 = 0xFF8A80;
const TRACK: u32 = 0x262930;

fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: l, top: t, right: r, bottom: b }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn pt(x: f32, y: f32) -> windows_numerics::Vector2 {
    windows_numerics::Vector2 { X: x, Y: y }
}

fn family(dw: &IDWriteFactory, wanted: &str, fallback: &'static str) -> String {
    unsafe {
        let mut c: Option<IDWriteFontCollection> = None;
        if dw.GetSystemFontCollection(&mut c, false).is_ok() {
            if let Some(c) = c {
                let mut index = 0u32;
                let mut exists = windows::core::BOOL(0);
                let name = windows::core::HSTRING::from(wanted);
                if c.FindFamilyName(&name, &mut index, &mut exists).is_ok() && exists.as_bool() {
                    return wanted.into();
                }
            }
        }
    }
    fallback.into()
}

fn format(dw: &IDWriteFactory, family: &str, size: f32, weight: DWRITE_FONT_WEIGHT) -> windows::core::Result<IDWriteTextFormat> {
    unsafe {
        let f = dw.CreateTextFormat(
            &windows::core::HSTRING::from(family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("en-us"),
        )?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        Ok(f)
    }
}

impl Gfx {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let display = family(&dw, "Segoe UI Variable Display", "Segoe UI");
            let text = family(&dw, "Segoe UI Variable Text", "Segoe UI");
            let title = format(&dw, &display, 30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let body = format(&dw, &text, 12.5, DWRITE_FONT_WEIGHT_NORMAL)?;
            let label = format(&dw, &text, 14.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            let strong = format(&dw, &text, 14.5, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let button = format(&dw, &text, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            button.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let link = format(&dw, &text, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
            let path = format(&dw, &text, 12.5, DWRITE_FONT_WEIGHT_NORMAL)?;
            let sign = dw.CreateEllipsisTrimmingSign(&path)?;
            let trimming = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: '\\' as u32,
                delimiterCount: 2,
            };
            path.SetTrimming(&trimming, &sign)?;
            let wrap = format(&dw, &text, 13.0, DWRITE_FONT_WEIGHT_NORMAL)?;
            wrap.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            let style = |cap| D2D1_STROKE_STYLE_PROPERTIES {
                startCap: cap,
                endCap: cap,
                dashCap: cap,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            let round = d2d.CreateStrokeStyle(&style(D2D1_CAP_STYLE_ROUND), None)?;
            let flat = d2d.CreateStrokeStyle(&style(D2D1_CAP_STYLE_FLAT), None)?;
            Ok(Self { d2d, title, body, label, strong, button, link, path, wrap, dw, round, flat, target: None })
        }
    }

    fn width(&self, text: &str, format: &IDWriteTextFormat, max: f32) -> f32 {
        unsafe {
            let Ok(layout) = self.dw.CreateTextLayout(&utf16(text), format, max, 100.0) else {
                return 0.0;
            };
            let mut m = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut m).is_ok() {
                m.width
            } else {
                0.0
            }
        }
    }
}

impl Ui {
    fn scale(&self) -> f32 {
        self.dpi / 96.0
    }

    fn primary(&self) -> D2D_RECT_F {
        match self.screen {
            Screen::Confirm => rect(W - PAD - 112.0, MID - 19.0, W - PAD, MID + 19.0),
            Screen::Failed(_) => rect(W - PAD - 96.0, MID - 19.0, W - PAD, MID + 19.0),
            _ => rect(W - PAD - 124.0, MID - 19.0, W - PAD, MID + 19.0),
        }
    }

    fn secondary(&self) -> D2D_RECT_F {
        let p = self.primary();
        rect(p.left - 10.0 - 92.0, p.top, p.left - 10.0, p.bottom)
    }

    fn path_text(&self) -> String {
        self.opts.dest.display().to_string()
    }

    fn change(&self) -> D2D_RECT_F {
        let room = self.primary().left - 20.0 - PAD;
        let link = self.gfx.width("Change", &self.gfx.link, 200.0);
        let path = self.gfx.width(&self.path_text(), &self.gfx.path, room - link - 10.0);
        let x = PAD + path.min(room - link - 10.0) + 10.0;
        rect(x - 4.0, MID - 27.0, x + link + 4.0, MID - 7.0)
    }

    fn desktop(&self) -> D2D_RECT_F {
        let label = self.gfx.width("Desktop shortcut", &self.gfx.body, 300.0);
        rect(PAD - 4.0, MID + 2.0, PAD + 24.0 + label + 4.0, MID + 26.0)
    }

    fn hits(&self) -> Vec<(Hit, D2D_RECT_F)> {
        let close = (Hit::Close, rect(W - 44.0, 12.0, W - 12.0, 44.0));
        match &self.screen {
            Screen::Ready => vec![
                close,
                (Hit::Primary, self.primary()),
                (Hit::Change, self.change()),
                (Hit::Desktop, self.desktop()),
            ],
            Screen::Confirm | Screen::NeedWebView => {
                vec![close, (Hit::Primary, self.primary()), (Hit::Secondary, self.secondary())]
            }
            Screen::Failed(_) => vec![close, (Hit::Primary, self.primary())],
            Screen::Working | Screen::Done => Vec::new(),
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits().into_iter().find(|(_, r)| inside(r, x, y)).map(|(h, _)| h)
    }

    fn start(&mut self) {
        self.screen = Screen::Working;
        self.shown = 0.0;
        self.hover = None;
        let shared = self.shared.clone();
        let mode = self.opts.mode;
        let plan = Plan {
            dest: self.opts.dest.clone(),
            desktop: self.opts.desktop,
            update: mode == Mode::Update,
        };
        let launch = self.opts.launch;
        std::thread::spawn(move || {
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED) };
            let result = if mode == Mode::Uninstall {
                work::uninstall(&shared)
            } else {
                let r = work::install(&plan, &shared);
                if r.is_ok() && launch {
                    work::launch(&plan.dest);
                }
                r
            };
            shared.finish(result);
        });
        unsafe {
            SetTimer(Some(self.hwnd), TICK, 16, None);
        }
        self.redraw();
    }

    fn click(&mut self, hit: Hit) {
        match (hit, &self.screen) {
            (Hit::Close, _) => self.quit(),
            (Hit::Primary, Screen::Ready) => {
                if self.opts.mode == Mode::Install && !sys::webview_installed() {
                    self.screen = Screen::NeedWebView;
                } else {
                    self.start();
                }
            }
            (Hit::Primary, Screen::Confirm) => self.start(),
            (Hit::Primary, Screen::NeedWebView) => self.start(),
            (Hit::Secondary, Screen::NeedWebView) => sys::open_url(URL),
            (Hit::Secondary, Screen::Confirm) | (Hit::Primary, Screen::Failed(_)) => self.quit(),
            (Hit::Change, Screen::Ready) => {
                let from = self.opts.dest.clone();
                if let Some(p) = sys::pick_folder(self.hwnd, &from) {
                    let named = p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("hindsight"));
                    self.opts.dest = if named { p } else { p.join("Hindsight") };
                }
            }
            (Hit::Desktop, Screen::Ready) => self.opts.desktop = !self.opts.desktop,
            _ => {}
        }
        self.redraw();
    }

    fn tick(&mut self) {
        let target = self.shared.progress() as f32;
        self.shown += (target - self.shown) * 0.18;
        self.spin = (self.spin + 7.0) % 360.0;
        match (self.shared.phase(), &self.screen) {
            (DONE, Screen::Working) if self.shown > 0.985 => {
                self.screen = Screen::Done;
                self.shown = 1.0;
                self.done_at = Some(Instant::now());
            }
            (FAILED, Screen::Working) => {
                self.screen = Screen::Failed(self.shared.error());
                unsafe {
                    let _ = KillTimer(Some(self.hwnd), TICK);
                }
            }
            _ => {}
        }
        if self.done_at.is_some_and(|t| t.elapsed().as_millis() > 1300) {
            self.done_at = None;
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TICK);
            }
            self.quit();
            return;
        }
        self.redraw();
    }

    fn quit(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), QUIT, WPARAM(0), LPARAM(0));
        }
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn ensure_target(&mut self) -> Option<ID2D1HwndRenderTarget> {
        if self.gfx.target.is_none() {
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut rc);
            }
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: (rc.right - rc.left).max(1) as u32,
                    height: (rc.bottom - rc.top).max(1) as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            self.gfx.target = unsafe { self.gfx.d2d.CreateHwndRenderTarget(&props, &hwnd_props) }.ok();
        }
        self.gfx.target.clone()
    }

    fn paint(&mut self) {
        let Some(t) = self.ensure_target() else {
            return;
        };
        let rt: ID2D1RenderTarget = match t.cast() {
            Ok(r) => r,
            Err(_) => return,
        };
        unsafe {
            rt.BeginDraw();
            rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.draw(&rt);
            if rt.EndDraw(None, None).is_err() {
                self.gfx.target = None;
            }
        }
    }

    unsafe fn fill(&self, rt: &ID2D1RenderTarget, r: D2D_RECT_F, color: D2D1_COLOR_F, radius: f32) {
        if let Ok(b) = rt.CreateSolidColorBrush(&color, None) {
            if radius > 0.0 {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &b);
            } else {
                rt.FillRectangle(&r, &b);
            }
        }
    }

    unsafe fn text(&self, rt: &ID2D1RenderTarget, s: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, color: D2D1_COLOR_F) {
        if let Ok(b) = rt.CreateSolidColorBrush(&color, None) {
            rt.DrawText(&utf16(s), f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    unsafe fn button(&self, rt: &ID2D1RenderTarget, hit: Hit, r: D2D_RECT_F, label: &str, base: u32, hover: u32, ink: u32) {
        let lit = self.hover == Some(hit);
        let down = lit && self.pressed == Some(hit);
        let color = if lit { hover } else { base };
        let r = if down { rect(r.left, r.top + 1.0, r.right, r.bottom + 1.0) } else { r };
        self.fill(rt, r, rgb(color, 1.0), 8.0);
        self.text(rt, label, &self.gfx.button, r, rgb(ink, 1.0));
    }

    unsafe fn geometry(&self, build: impl Fn(&windows::Win32::Graphics::Direct2D::ID2D1GeometrySink)) -> Option<ID2D1PathGeometry> {
        let g = self.gfx.d2d.CreatePathGeometry().ok()?;
        let sink = g.Open().ok()?;
        build(&sink);
        sink.Close().ok()?;
        Some(g)
    }

    unsafe fn mark(&self, rt: &ID2D1RenderTarget, x: f32, y: f32, size: f32) {
        let k = size / 32.0;
        let p = |a: f32, b: f32| pt(x + a * k, y + b * k);
        let accent = rgb(ACCENT, 1.0);
        let Ok(brush) = rt.CreateSolidColorBrush(&accent, None) else {
            return;
        };
        if let Some(arc) = self.geometry(|s| {
            s.BeginFigure(p(7.6, 13.3), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: p(13.8, 7.3),
                size: D2D_SIZE_F { width: 9.0 * k, height: 9.0 * k },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_LARGE,
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }) {
            rt.DrawGeometry(&arc, &brush, 3.0 * k, &self.gfx.flat);
        }
        if let Some(head) = self.geometry(|s| {
            s.BeginFigure(p(15.6, 3.0), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(p(8.2, 7.6));
            s.AddLine(p(15.4, 12.2));
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
        }) {
            rt.FillGeometry(&head, &brush, None);
        }
        if let Ok(ink) = rt.CreateSolidColorBrush(&rgb(INK, 1.0), None) {
            rt.FillEllipse(&D2D1_ELLIPSE { point: p(16.0, 16.0), radiusX: 4.0 * k, radiusY: 4.0 * k }, &ink);
        }
    }

    unsafe fn glow(&self, rt: &ID2D1RenderTarget, cx: f32, cy: f32) {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgb(ACCENT, 0.16) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgb(ACCENT, 0.0) },
        ];
        let Ok(collection) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else {
            return;
        };
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: pt(cx, cy),
            gradientOriginOffset: pt(0.0, 0.0),
            radiusX: 170.0,
            radiusY: 90.0,
        };
        if let Ok(b) = rt.CreateRadialGradientBrush(&props, None, &collection) {
            rt.FillRectangle(&rect(0.0, 0.0, W, TOP), &b);
        }
    }

    unsafe fn spinner(&self, rt: &ID2D1RenderTarget, cx: f32, cy: f32) {
        let r = 9.0;
        if let Ok(track) = rt.CreateSolidColorBrush(&rgb(TRACK, 1.0), None) {
            rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, &track, 2.5, None);
        }
        let Some(arc) = self.geometry(|s| {
            s.BeginFigure(pt(0.0, -r), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: pt(r, 0.0),
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }) else {
            return;
        };
        let m = windows_numerics::Matrix3x2::rotation(self.spin) * windows_numerics::Matrix3x2::translation(cx, cy);
        rt.SetTransform(&m);
        if let Ok(b) = rt.CreateSolidColorBrush(&rgb(ACCENT, 1.0), None) {
            rt.DrawGeometry(&arc, &b, 2.5, &self.gfx.round);
        }
        rt.SetTransform(&windows_numerics::Matrix3x2::identity());
    }

    unsafe fn check(&self, rt: &ID2D1RenderTarget, cx: f32, cy: f32) {
        if let Ok(b) = rt.CreateSolidColorBrush(&rgb(ACCENT, 1.0), None) {
            rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: 11.0, radiusY: 11.0 }, &b);
        }
        if let Some(g) = self.geometry(|s| {
            s.BeginFigure(pt(cx - 4.5, cy + 0.2), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLine(pt(cx - 1.4, cy + 3.3));
            s.AddLine(pt(cx + 4.8, cy - 3.2));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }) {
            if let Ok(w) = rt.CreateSolidColorBrush(&rgb(0xFFFFFF, 1.0), None) {
                rt.DrawGeometry(&g, &w, 2.2, &self.gfx.round);
            }
        }
    }

    unsafe fn draw(&self, rt: &ID2D1RenderTarget) {
        rt.Clear(Some(&rgb(PANEL, 1.0)));
        let title_w = self.gfx.width("Hindsight", &self.gfx.title, 400.0);
        let size = 44.0;
        let gap = 14.0;
        let group = size + gap + title_w;
        let x = (W - group) / 2.0;
        let cy = 84.0;
        self.glow(rt, W / 2.0, cy);
        self.mark(rt, x, cy - size / 2.0 - 1.0, size);
        self.text(rt, "Hindsight", &self.gfx.title, rect(x + size + gap, cy - 24.0, W, cy + 22.0), rgb(INK, 1.0));
        self.fill(rt, rect(0.0, TOP, W, H), rgb(CARD, 1.0), 0.0);
        self.fill(rt, rect(0.0, TOP, W, TOP + 1.0), rgb(0xFFFFFF, 0.065), 0.0);
        if self.hits().iter().any(|(h, _)| *h == Hit::Close) {
            let r = rect(W - 44.0, 12.0, W - 12.0, 44.0);
            let lit = self.hover == Some(Hit::Close);
            if lit {
                self.fill(rt, r, rgb(HOVER, 1.0), 7.0);
            }
            if let Ok(b) = rt.CreateSolidColorBrush(&rgb(if lit { INK } else { FAINT }, 1.0), None) {
                let (cx, cy, d) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, 5.0);
                rt.DrawLine(pt(cx - d, cy - d), pt(cx + d, cy + d), &b, 1.5, &self.gfx.round);
                rt.DrawLine(pt(cx - d, cy + d), pt(cx + d, cy - d), &b, 1.5, &self.gfx.round);
            }
        }
        let left = rect(PAD, MID - 14.0, W - PAD - 60.0, MID + 14.0);
        let uninstalling = self.opts.mode == Mode::Uninstall;
        match &self.screen {
            Screen::Ready => {
                let link = self.change();
                let room = self.primary().left - 20.0;
                self.text(rt, &self.path_text(), &self.gfx.path, rect(PAD, MID - 27.0, link.left - 6.0, MID - 7.0), rgb(DIM, 1.0));
                let lit = self.hover == Some(Hit::Change);
                self.text(rt, "Change", &self.gfx.link, rect(link.left + 4.0, link.top, link.right + 20.0, link.bottom), rgb(if lit { ACCENT_HOVER } else { ACCENT }, 1.0));
                if lit {
                    self.fill(rt, rect(link.left + 4.0, link.bottom - 1.0, link.right - 4.0, link.bottom), rgb(ACCENT_HOVER, 1.0), 0.0);
                }
                let bx = rect(PAD, MID + 6.0, PAD + 16.0, MID + 22.0);
                if self.opts.desktop {
                    self.fill(rt, bx, rgb(ACCENT, 1.0), 4.0);
                    if let Some(g) = self.geometry(|s| {
                        s.BeginFigure(pt(bx.left + 4.0, bx.top + 8.3), D2D1_FIGURE_BEGIN_HOLLOW);
                        s.AddLine(pt(bx.left + 6.8, bx.top + 11.0));
                        s.AddLine(pt(bx.left + 12.2, bx.top + 5.2));
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }) {
                        if let Ok(w) = rt.CreateSolidColorBrush(&rgb(0xFFFFFF, 1.0), None) {
                            rt.DrawGeometry(&g, &w, 1.8, &self.gfx.round);
                        }
                    }
                } else {
                    let edge = if self.hover == Some(Hit::Desktop) { DIM } else { FAINT };
                    if let Ok(b) = rt.CreateSolidColorBrush(&rgb(edge, 1.0), None) {
                        let r = rect(bx.left + 0.75, bx.top + 0.75, bx.right - 0.75, bx.bottom - 0.75);
                        rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 3.5, radiusY: 3.5 }, &b, 1.5, None);
                    }
                }
                let ink = if self.hover == Some(Hit::Desktop) { INK } else { DIM };
                self.text(rt, "Desktop shortcut", &self.gfx.body, rect(PAD + 24.0, MID + 2.0, room, MID + 26.0), rgb(ink, 1.0));
                self.button(rt, Hit::Primary, self.primary(), "Install", ACCENT, ACCENT_HOVER, 0xFFFFFF);
            }
            Screen::Confirm => {
                self.text(rt, "Uninstall Hindsight?", &self.gfx.strong, rect(PAD, MID - 22.0, W, MID - 2.0), rgb(INK, 1.0));
                self.text(rt, "Clips and settings are kept.", &self.gfx.body, rect(PAD, MID + 1.0, W, MID + 21.0), rgb(DIM, 1.0));
                self.button(rt, Hit::Secondary, self.secondary(), "Cancel", RAISED, HOVER, INK);
                self.button(rt, Hit::Primary, self.primary(), "Uninstall", DANGER, DANGER_HOVER, 0xFFFFFF);
            }
            Screen::NeedWebView => {
                self.text(rt, "WebView2 is missing", &self.gfx.strong, rect(PAD, MID - 22.0, W, MID - 2.0), rgb(INK, 1.0));
                self.text(rt, "Hindsight needs it to run.", &self.gfx.body, rect(PAD, MID + 1.0, W, MID + 21.0), rgb(DIM, 1.0));
                self.button(rt, Hit::Secondary, self.secondary(), "Get it", RAISED, HOVER, INK);
                self.button(rt, Hit::Primary, self.primary(), "Install", ACCENT, ACCENT_HOVER, 0xFFFFFF);
            }
            Screen::Working | Screen::Done => {
                let label = match (&self.screen, uninstalling) {
                    (Screen::Working, false) => "Installing…",
                    (Screen::Working, true) => "Removing Hindsight…",
                    (_, false) if self.opts.launch => "Starting Hindsight…",
                    (_, false) => "Hindsight is installed",
                    (_, true) => "Hindsight was removed",
                };
                self.text(rt, label, &self.gfx.label, left, rgb(INK, 1.0));
                if self.screen == Screen::Working {
                    self.spinner(rt, W - PAD - 12.0, MID);
                } else {
                    self.check(rt, W - PAD - 12.0, MID);
                }
                self.fill(rt, rect(0.0, H - 4.0, W, H), rgb(TRACK, 1.0), 0.0);
                self.fill(rt, rect(0.0, H - 4.0, W * self.shown.clamp(0.0, 1.0), H), rgb(ACCENT, 1.0), 0.0);
            }
            Screen::Failed(message) => {
                let r = rect(PAD, TOP + 16.0, self.primary().left - 16.0, H - 16.0);
                self.text(rt, message, &self.gfx.wrap, r, rgb(ERROR, 1.0));
                self.button(rt, Hit::Primary, self.primary(), "Close", RAISED, HOVER, INK);
            }
        }
    }

    fn mouse(&self, lparam: LPARAM) -> (f32, f32) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
        (x / self.scale(), y / self.scale())
    }
}

fn place(hwnd: HWND, dpi: f32) {
    let s = dpi / 96.0;
    let (w, h) = ((W * s).round() as i32, (H * s).round() as i32);
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let mon = MonitorFromPoint(cursor, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut info);
        let work = info.rcWork;
        let x = work.left + (work.right - work.left - w) / 2;
        let y = work.top + (work.bottom - work.top - h) / 2;
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

unsafe fn state<'a>(hwnd: HWND) -> Option<&'a mut Ui> {
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Ui;
    p.as_mut()
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let Some(ui) = state(hwnd) else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                ui.paint();
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_SIZE => {
                if let Some(t) = &ui.gfx.target {
                    let w = (lparam.0 & 0xFFFF) as u32;
                    let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
                    let _ = t.Resize(&D2D_SIZE_U { width: w.max(1), height: h.max(1) });
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                ui.dpi = (wparam.0 & 0xFFFF) as f32;
                ui.gfx.target = None;
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                ui.redraw();
                LRESULT(0)
            }
            WM_NCHITTEST => {
                let mut p = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
                let (x, y) = (p.x as f32 / ui.scale(), p.y as f32 / ui.scale());
                if ui.hit(x, y).is_some() {
                    LRESULT(HTCLIENT as isize)
                } else {
                    LRESULT(HTCAPTION as isize)
                }
            }
            WM_SETCURSOR => {
                let over = ui.hover.is_some() && (lparam.0 & 0xFFFF) as u32 == HTCLIENT;
                if let Ok(c) = LoadCursorW(None, if over { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let (x, y) = ui.mouse(lparam);
                let h = ui.hit(x, y);
                if h != ui.hover {
                    ui.hover = h;
                    ui.redraw();
                }
                if !ui.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    ui.tracking = TrackMouseEvent(&mut t).is_ok();
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE | WM_NCMOUSEMOVE => {
                ui.tracking = false;
                if ui.hover.is_some() {
                    ui.hover = None;
                    ui.redraw();
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ui.mouse(lparam);
                ui.pressed = ui.hit(x, y);
                SetCapture(hwnd);
                ui.redraw();
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                let (x, y) = ui.mouse(lparam);
                let h = ui.hit(x, y);
                let pressed = ui.pressed.take();
                if h.is_some() && h == pressed {
                    ui.click(h.unwrap_or(Hit::Close));
                } else {
                    ui.redraw();
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let key = wparam.0 as u16;
                if key == VK_RETURN.0 && ui.hits().iter().any(|(h, _)| *h == Hit::Primary) {
                    ui.click(Hit::Primary);
                } else if key == VK_ESCAPE.0 && ui.hits().iter().any(|(h, _)| *h == Hit::Close) {
                    ui.click(Hit::Close);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TICK {
                    ui.tick();
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                if !matches!(ui.screen, Screen::Working | Screen::Done) {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            QUIT => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

pub fn run(opts: Options) -> i32 {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let Ok(gfx) = Gfx::new() else {
            return 1;
        };
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let icon = LoadIconW(Some(instance.into()), PCWSTR(32512 as _)).unwrap_or_default();
        let class = w!("HindsightSetup");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let title = if opts.mode == Mode::Uninstall { w!("Uninstall Hindsight") } else { w!("Hindsight Setup") };
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_APPWINDOW,
            class,
            title,
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            0,
            0,
            W as i32,
            H as i32,
            None,
            None,
            Some(instance.into()),
            None,
        ) else {
            return 1;
        };
        let screen = match opts.mode {
            Mode::Install => Screen::Ready,
            Mode::Uninstall => Screen::Confirm,
            Mode::Update => Screen::Working,
        };
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let ui = Box::new(Ui {
            hwnd,
            opts,
            screen,
            shared: Arc::new(Shared::default()),
            shown: 0.0,
            spin: 0.0,
            hover: None,
            pressed: None,
            tracking: false,
            done_at: None,
            dpi,
            gfx,
        });
        let raw = Box::into_raw(ui);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize);
        let dark = windows::core::BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS { cxLeftWidth: 1, cxRightWidth: 1, cyTopHeight: 1, cyBottomHeight: 1 });
        place(hwnd, dpi);
        if cfg!(feature = "e2e") {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        if (*raw).screen == Screen::Working {
            (*raw).start();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let ui = Box::from_raw(raw);
        if ui.shared.phase() == FAILED || matches!(ui.screen, Screen::Failed(_)) {
            1
        } else if ui.shared.phase() == DONE {
            0
        } else {
            2
        }
    }
}
