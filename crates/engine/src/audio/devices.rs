use crate::error::{Result, WinContext};
use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, AudioSessionStateActive, EDataFlow, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ctx("Open audio devices")
    }
}

pub fn device_id(device: &IMMDevice) -> String {
    unsafe {
        match device.GetId() {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            }
            Err(_) => String::new(),
        }
    }
}

pub fn default_device(flow: EDataFlow) -> Result<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(flow, eConsole) }.ctx("Open default audio device")
}

pub fn find(flow: EDataFlow, id: Option<&str>) -> Result<IMMDevice> {
    if let Some(id) = id.filter(|s| !s.is_empty()) {
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        let found = unsafe { enumerator()?.GetDevice(PCWSTR(wide.as_ptr())) };
        if let Ok(d) = found {
            if unsafe { d.GetState() }.is_ok_and(|s| s == DEVICE_STATE_ACTIVE) {
                return Ok(d);
            }
        }
        log::warn!("audio device is gone, using the default one");
    }
    default_device(flow)
}

fn friendly_name(device: &IMMDevice) -> String {
    unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|p| p.GetValue(&PKEY_Device_FriendlyName))
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "Audio device".into())
    }
}

const ENUMERATOR: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 24,
};

pub fn is_virtual(device: &IMMDevice) -> bool {
    let name = unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|p| p.GetValue(&ENUMERATOR))
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    matches!(name.to_ascii_uppercase().as_str(), "ROOT" | "SWD" | "SW" | "{0.0.0.00000000}")
}

fn in_use(device: &IMMDevice) -> bool {
    unsafe {
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return false;
        };
        let Ok(all) = manager.GetSessionEnumerator() else {
            return false;
        };
        (0..all.GetCount().unwrap_or(0)).any(|i| {
            all.GetSession(i)
                .and_then(|s| s.GetState())
                .is_ok_and(|s| s == AudioSessionStateActive)
        })
    }
}

pub fn beside(captured: Option<&str>) -> Option<String> {
    let captured = find(eRender, captured).ok()?;
    if !is_virtual(&captured) {
        return None;
    }
    let skip = device_id(&captured);
    let mut real = Vec::new();
    unsafe {
        let all = enumerator().ok()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE).ok()?;
        for i in 0..all.GetCount().unwrap_or(0) {
            let Ok(d) = all.Item(i) else { continue };
            let id = device_id(&d);
            if id != skip && !is_virtual(&d) {
                real.push((!in_use(&d), id));
            }
        }
    }
    real.sort();
    real.into_iter().find(|(idle, _)| !idle).map(|(_, id)| id)
}

pub fn describe_outputs() -> Vec<(String, bool, bool)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(all) = enumerator().and_then(|e| {
            e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                .ctx("List audio devices")
        }) else {
            return out;
        };
        for i in 0..all.GetCount().unwrap_or(0) {
            if let Ok(d) = all.Item(i) {
                out.push((friendly_name(&d), is_virtual(&d), in_use(&d)));
            }
        }
    }
    out
}

fn list(flow: EDataFlow) -> Result<Vec<AudioDevice>> {
    let default = default_device(flow).map(|d| device_id(&d)).unwrap_or_default();
    let mut out = Vec::new();
    unsafe {
        let all = enumerator()?
            .EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)
            .ctx("List audio devices")?;
        for i in 0..all.GetCount().ctx("List audio devices")? {
            let Ok(d) = all.Item(i) else { continue };
            let id = device_id(&d);
            out.push(AudioDevice {
                name: friendly_name(&d),
                is_default: id == default,
                id,
            });
        }
    }
    out.sort_by_key(|d| (!d.is_default, d.name.clone()));
    Ok(out)
}

pub fn list_microphones() -> Result<Vec<AudioDevice>> {
    list(eCapture)
}

pub fn list_outputs() -> Result<Vec<AudioDevice>> {
    list(eRender)
}
