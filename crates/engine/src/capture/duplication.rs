use super::{Frame, FrameSource};
use crate::d3d::{self, D3d};
use crate::error::{EngineError, Result, WinContext};
use crate::targets;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::{
    IDXGIOutput1, IDXGIOutputDuplication, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO,
};
use windows::Win32::Graphics::Gdi::HMONITOR;

pub struct DuplicationSource {
    d3d: D3d,
    device_name: Option<String>,
    duplication: Option<IDXGIOutputDuplication>,
    holding: bool,
    size: (u32, u32),
    captured: u64,
    retry_at: i64,
}

unsafe impl Send for DuplicationSource {}

impl DuplicationSource {
    pub fn open(d3d: &D3d, device: Option<&str>) -> Result<Self> {
        let mut source = Self {
            d3d: d3d.clone(),
            device_name: device.map(str::to_owned),
            duplication: None,
            holding: false,
            size: (0, 0),
            captured: 0,
            retry_at: 0,
        };
        source.connect()?;
        Ok(source)
    }

    fn connect(&mut self) -> Result<()> {
        let monitor = targets::find_monitor(self.device_name.as_deref())
            .ok_or(EngineError::TargetGone)?;
        let (_, output) = d3d::output_for_monitor(HMONITOR(monitor.handle as _))?
            .ok_or(EngineError::TargetGone)?;
        let output: IDXGIOutput1 = output.cast().ctx("Query output")?;
        let duplication =
            unsafe { output.DuplicateOutput(&self.d3d.device) }.ctx("Duplicate desktop")?;
        let desc = unsafe { duplication.GetDesc() };
        self.size = (desc.ModeDesc.Width, desc.ModeDesc.Height);
        self.duplication = Some(duplication);
        self.holding = false;
        Ok(())
    }
}

impl FrameSource for DuplicationSource {
    fn latest(&mut self) -> Result<Option<Frame>> {
        let now = crate::clock::now();
        if self.duplication.is_none() {
            if now < self.retry_at {
                return Ok(None);
            }
            self.retry_at = now + crate::clock::TICKS_PER_SEC / 2;
            match self.connect() {
                Ok(()) => log::info!("capture: desktop duplication reconnected"),
                Err(_) => return Ok(None),
            }
        }
        let Some(dup) = self.duplication.clone() else {
            return Ok(None);
        };
        unsafe {
            if std::mem::take(&mut self.holding) {
                let _ = dup.ReleaseFrame();
            }
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource = None;
            match dup.AcquireNextFrame(0, &mut info, &mut resource) {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                    log::info!("capture: desktop duplication access lost, reconnecting");
                    self.duplication = None;
                    return Ok(None);
                }
                Err(e) => return Err(e).ctx("Acquire desktop frame"),
            }
            self.holding = true;
            if info.LastPresentTime == 0 {
                return Ok(None);
            }
            let Some(resource) = resource else {
                return Ok(None);
            };
            self.captured += info.AccumulatedFrames.max(1) as u64;
            let texture: ID3D11Texture2D = resource.cast().ctx("Read desktop texture")?;
            Ok(Some(Frame {
                texture,
                size: self.size,
                crop: None,
            }))
        }
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn captured(&self) -> u64 {
        self.captured
    }

    fn name(&self) -> &'static str {
        "Desktop Duplication"
    }

    fn lose(&mut self) {
        if std::mem::take(&mut self.holding) {
            if let Some(dup) = &self.duplication {
                unsafe {
                    let _ = dup.ReleaseFrame();
                }
            }
        }
        log::info!("capture: desktop duplication access lost (simulated), reconnecting");
        self.duplication = None;
    }
}

impl Drop for DuplicationSource {
    fn drop(&mut self) {
        if let (true, Some(dup)) = (self.holding, &self.duplication) {
            unsafe {
                let _ = dup.ReleaseFrame();
            }
        }
    }
}
