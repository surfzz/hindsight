mod duplication;
mod probe;
mod wgc;

pub use duplication::DuplicationSource;
pub use probe::BlackProbe;
pub use wgc::WgcSource;

use crate::d3d::{self, D3d};
use crate::error::{EngineError, Result};
use crate::targets::{self, CaptureTarget};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIAdapter1;
use windows::Win32::Graphics::Gdi::HMONITOR;

#[derive(Clone)]
pub struct Frame {
    pub texture: ID3D11Texture2D,
    pub size: (u32, u32),
    pub crop: Option<RECT>,
}

pub trait FrameSource: Send {
    fn latest(&mut self) -> Result<Option<Frame>>;
    fn size(&self) -> (u32, u32);
    fn captured(&self) -> u64;
    fn closed(&self) -> bool {
        false
    }
    fn name(&self) -> &'static str;
    fn lose(&mut self) {}
    fn keeps_latest(&self) -> bool {
        false
    }
}

pub struct NoSource(pub (u32, u32));

impl FrameSource for NoSource {
    fn latest(&mut self) -> Result<Option<Frame>> {
        Ok(None)
    }
    fn size(&self) -> (u32, u32) {
        self.0
    }
    fn captured(&self) -> u64 {
        0
    }
    fn name(&self) -> &'static str {
        "nothing"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fault {
    Freeze,
    Black,
    Lost,
    DeviceLost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptureMethod {
    #[default]
    Auto,
    GraphicsCapture,
    DesktopDuplication,
}

#[derive(Debug, Clone)]
pub struct CaptureOptions {
    pub method: CaptureMethod,
    pub cursor: bool,
    pub fps: u32,
}

pub fn adapter_for(target: &CaptureTarget) -> Result<IDXGIAdapter1> {
    let monitor = match target {
        CaptureTarget::Monitor { device } => targets::find_monitor(device.as_deref()),
        CaptureTarget::Window { hwnd } => targets::monitor_of_window(*hwnd),
    };
    if let Some(m) = monitor {
        if let Some((adapter, _)) = d3d::output_for_monitor(HMONITOR(m.handle as _))? {
            return Ok(adapter);
        }
    }
    d3d::adapters()?
        .into_iter()
        .next()
        .map(|(a, _)| a)
        .ok_or_else(|| EngineError::other("No graphics adapter was found."))
}

pub fn open(
    d3d: &D3d,
    target: &CaptureTarget,
    options: &CaptureOptions,
) -> Result<Box<dyn FrameSource>> {
    match target {
        CaptureTarget::Window { .. } => Ok(Box::new(WgcSource::open(d3d, target, options)?)),
        CaptureTarget::Monitor { device } => {
            let duplication = || -> Result<Box<dyn FrameSource>> {
                Ok(Box::new(DuplicationSource::open(d3d, device.as_deref())?))
            };
            match options.method {
                CaptureMethod::DesktopDuplication => duplication(),
                CaptureMethod::GraphicsCapture => {
                    Ok(Box::new(WgcSource::open(d3d, target, options)?))
                }
                CaptureMethod::Auto => match WgcSource::open(d3d, target, options) {
                    Ok(s) => Ok(Box::new(s)),
                    Err(e) => {
                        log::warn!("graphics capture unavailable ({e}), using duplication");
                        duplication()
                    }
                },
            }
        }
    }
}
