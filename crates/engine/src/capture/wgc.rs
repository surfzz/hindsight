use super::{CaptureOptions, Frame, FrameSource};
use crate::d3d::D3d;
use crate::error::{EngineError, Result, WinContext};
use crate::targets::{self, CaptureTarget};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use windows::core::{factory, IInspectable, Interface};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
    GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;

const BUFFERS: i32 = 4;

struct Shared {
    closed: AtomicBool,
}

pub struct WgcSource {
    shared: Arc<Shared>,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    device: IDirect3DDevice,
    pool_size: SizeInt32,
    captured: u64,
    held: Option<Direct3D11CaptureFrame>,
    hwnd: Option<isize>,
    size: (u32, u32),
    crop: Option<RECT>,
    crop_checked: i64,
    last_content: (i32, i32),
}

unsafe impl Send for WgcSource {}

impl WgcSource {
    pub fn open(d3d: &D3d, target: &CaptureTarget, options: &CaptureOptions) -> Result<Self> {
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(EngineError::CaptureUnsupported);
        }
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .ctx("Open graphics capture")?;
        let (item, hwnd, refresh): (GraphicsCaptureItem, Option<isize>, u32) = match target {
            CaptureTarget::Monitor { device } => {
                let m = targets::find_monitor(device.as_deref()).ok_or(EngineError::TargetGone)?;
                let item = unsafe { interop.CreateForMonitor(HMONITOR(m.handle as _)) }
                    .ctx("Capture monitor")?;
                (item, None, m.refresh)
            }
            CaptureTarget::Window { hwnd } => {
                if !targets::window_alive(*hwnd) {
                    return Err(EngineError::TargetGone);
                }
                let item = unsafe { interop.CreateForWindow(HWND(*hwnd as _)) }
                    .ctx("Capture window")?;
                let refresh = targets::monitor_of_window(*hwnd).map_or(60, |m| m.refresh);
                (item, Some(*hwnd), refresh)
            }
        };

        let dxgi: IDXGIDevice = d3d.device.cast().ctx("Query DXGI device")?;
        let device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
            .and_then(|d| d.cast())
            .ctx("Share Direct3D device")?;

        let size = item.Size().ctx("Read capture size")?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err(EngineError::TargetGone);
        }
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            BUFFERS,
            size,
        )
        .ctx("Create frame pool")?;
        let session = pool.CreateCaptureSession(&item).ctx("Create capture session")?;
        let _ = session.SetIsCursorCaptureEnabled(options.cursor);
        request_borderless();
        if let Err(e) = session.SetIsBorderRequired(false) {
            log::info!("capture border stays visible: {e}");
        }
        let _ = session.SetMinUpdateInterval(TimeSpan {
            Duration: min_update_interval(options.fps, refresh),
        });

        let shared = Arc::new(Shared {
            closed: AtomicBool::new(false),
        });

        let s = shared.clone();
        item.Closed(&TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(
            move |_, _| {
                s.closed.store(true, Relaxed);
                Ok(())
            },
        ))
        .ctx("Watch capture target")?;

        session.StartCapture().ctx("Start capture")?;

        let crop = hwnd.and_then(targets::client_crop);
        let full = (size.Width as u32, size.Height as u32);
        Ok(Self {
            shared,
            pool,
            session,
            device,
            pool_size: size,
            captured: 0,
            held: None,
            hwnd,
            size: match (hwnd, crop) {
                (Some(h), Some(c)) => crate::convert::window_base_size(
                    ((c.right - c.left) as u32, (c.bottom - c.top) as u32),
                    targets::window_monitor_size(h),
                ),
                _ => full,
            },
            crop,
            crop_checked: 0,
            last_content: (0, 0),
        })
    }
}

fn request_borderless() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let asked = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless);
        if let Ok(op) = asked {
            let _ = op.join();
        }
    });
}

fn min_update_interval(fps: u32, refresh: u32) -> i64 {
    const FLOOR: i64 = 10_000;
    let tick = 1e7 / fps as f64;
    let vsync = 1e7 / refresh.max(30) as f64;
    ((tick - vsync * 1.05) as i64).max(FLOOR)
}

impl FrameSource for WgcSource {
    fn latest(&mut self) -> Result<Option<Frame>> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            self.captured += 1;
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let content = frame.ContentSize().ctx("Read frame size")?;
        if content.Width > 0 && content.Height > 0 && content != self.pool_size {
            self.pool_size = content;
            self.pool
                .Recreate(
                    &self.device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    BUFFERS,
                    content,
                )
                .ctx("Resize frame pool")?;
        }
        let access: IDirect3DDxgiInterfaceAccess = frame
            .Surface()
            .and_then(|s| s.cast())
            .ctx("Read frame surface")?;
        let texture: ID3D11Texture2D =
            unsafe { access.GetInterface() }.ctx("Read frame texture")?;
        if let Some(old) = self.held.replace(frame) {
            let _ = old.Close();
        }

        let now = crate::clock::now();
        let resized = self.last_content != (content.Width, content.Height);
        if let Some(hwnd) = self.hwnd {
            if resized || now - self.crop_checked > crate::clock::TICKS_PER_SEC / 4 {
                self.crop = targets::client_crop(hwnd);
                self.crop_checked = now;
            }
        }
        self.last_content = (content.Width, content.Height);
        let mut desc = Default::default();
        unsafe { texture.GetDesc(&mut desc) };
        let w = (content.Width.max(1) as u32).min(desc.Width);
        let h = (content.Height.max(1) as u32).min(desc.Height);
        let crop = match self.crop {
            Some(c) => Some(RECT {
                left: c.left.min(w as i32),
                top: c.top.min(h as i32),
                right: c.right.min(w as i32),
                bottom: c.bottom.min(h as i32),
            }),
            None if (w, h) != (desc.Width, desc.Height) => Some(RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            }),
            None => None,
        };
        Ok(Some(Frame {
            texture,
            size: (desc.Width, desc.Height),
            crop,
        }))
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn captured(&self) -> u64 {
        self.captured
    }

    fn closed(&self) -> bool {
        self.shared.closed.load(Relaxed)
            || self.hwnd.is_some_and(|h| !targets::window_alive(h))
    }

    fn keeps_latest(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "Windows Graphics Capture"
    }

    fn lose(&mut self) {
        self.shared.closed.store(true, Relaxed);
    }
}

impl Drop for WgcSource {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        if let Some(f) = self.held.take() {
            let _ = f.Close();
        }
    }
}
