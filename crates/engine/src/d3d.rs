use crate::error::{EngineError, Result, WinContext};
use serde::Serialize;
use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
    D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput,
    DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::HMONITOR;

#[derive(Clone)]
pub struct D3d {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub adapter: IDXGIAdapter1,
    pub info: AdapterInfo,
}

unsafe impl Send for D3d {}
unsafe impl Sync for D3d {}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub luid: i64,
    pub dedicated_memory: u64,
}

pub fn luid_to_i64(l: LUID) -> i64 {
    ((l.HighPart as i64) << 32) | l.LowPart as i64
}

pub fn i64_to_luid(v: i64) -> LUID {
    LUID {
        LowPart: v as u32,
        HighPart: (v >> 32) as i32,
    }
}

fn factory() -> Result<IDXGIFactory1> {
    unsafe { CreateDXGIFactory1() }.ctx("Create DXGI factory")
}

pub fn adapters() -> Result<Vec<(IDXGIAdapter1, AdapterInfo)>> {
    let factory = factory()?;
    let mut out = Vec::new();
    let mut i = 0;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(i) } {
        i += 1;
        let desc = unsafe { adapter.GetDesc1() }.ctx("Describe adapter")?;
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let end = desc.Description.iter().position(|c| *c == 0).unwrap_or(128);
        out.push((
            adapter,
            AdapterInfo {
                name: String::from_utf16_lossy(&desc.Description[..end]),
                vendor_id: desc.VendorId,
                luid: luid_to_i64(desc.AdapterLuid),
                dedicated_memory: desc.DedicatedVideoMemory as u64,
            },
        ));
    }
    Ok(out)
}

pub fn output_for_monitor(monitor: HMONITOR) -> Result<Option<(IDXGIAdapter1, IDXGIOutput)>> {
    for (adapter, _) in adapters()? {
        let mut i = 0;
        while let Ok(output) = unsafe { adapter.EnumOutputs(i) } {
            i += 1;
            let desc = unsafe { output.GetDesc() }.ctx("Describe output")?;
            if desc.Monitor == monitor {
                return Ok(Some((adapter, output)));
            }
        }
    }
    Ok(None)
}

impl D3d {
    pub fn new(adapter: &IDXGIAdapter1, gpu_priority: i32) -> Result<Self> {
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT
                    | D3D11_CREATE_DEVICE_VIDEO_SUPPORT
                    | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .ctx("Create Direct3D device")?;
        let device: ID3D11Device =
            device.ok_or_else(|| EngineError::other("Direct3D returned no device"))?;
        let context: ID3D11DeviceContext =
            context.ok_or_else(|| EngineError::other("Direct3D returned no context"))?;
        if let Ok(mt) = device.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = mt.SetMultithreadProtected(true);
            }
        }
        let dxgi: IDXGIDevice = device.cast().ctx("Query DXGI device")?;
        unsafe {
            let _ = dxgi.SetGPUThreadPriority(gpu_priority);
        }
        let desc = unsafe { adapter.GetDesc1() }.ctx("Describe adapter")?;
        let end = desc.Description.iter().position(|c| *c == 0).unwrap_or(128);
        Ok(Self {
            device,
            context,
            adapter: adapter.clone(),
            info: AdapterInfo {
                name: String::from_utf16_lossy(&desc.Description[..end]),
                vendor_id: desc.VendorId,
                luid: luid_to_i64(desc.AdapterLuid),
                dedicated_memory: desc.DedicatedVideoMemory as u64,
            },
        })
    }

    pub fn check_removed(&self) -> Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }.map_err(|_| EngineError::DeviceLost)
    }
}
