use super::devices;
use crate::targets;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use windows::core::Interface;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    ISimpleAudioVolume, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

#[derive(Debug, Clone, PartialEq)]
pub enum Outputs {
    All,
    One(Option<String>),
}

#[derive(Debug, Clone)]
pub struct AppSession {
    pub pid: u32,
    pub exe: String,
    pub path: Option<PathBuf>,
    pub active: bool,
}

fn outputs(which: &Outputs) -> Vec<IMMDevice> {
    match which {
        Outputs::One(id) => devices::find(eRender, id.as_deref()).into_iter().collect(),
        Outputs::All => unsafe {
            let Ok(all) = devices::enumerator().and_then(|e| {
                e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
                    .map_err(|source| crate::EngineError::Windows {
                        context: "List audio devices",
                        source,
                    })
            }) else {
                return Vec::new();
            };
            (0..all.GetCount().unwrap_or(0))
                .filter_map(|i| all.Item(i).ok())
                .collect()
        },
    }
}

fn each_session(which: &Outputs, mut each: impl FnMut(&IAudioSessionControl2, u32)) {
    for device in outputs(which) {
        unsafe {
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = manager.GetSessionEnumerator() else {
                continue;
            };
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(control) = list.GetSession(i).and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                if control.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                let pid = control.GetProcessId().unwrap_or(0);
                if pid != 0 {
                    each(&control, pid);
                }
            }
        }
    }
}

pub fn exe_of(pid: u32) -> (String, Option<PathBuf>) {
    let path = targets::process_path(pid);
    let exe = path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|f| f.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    (exe, path)
}

pub fn list(which: &Outputs) -> Vec<AppSession> {
    let mut by_pid: HashMap<u32, bool> = HashMap::new();
    each_session(which, |control, pid| {
        let active = unsafe { control.GetState() }.is_ok_and(|s| s == AudioSessionStateActive);
        *by_pid.entry(pid).or_default() |= active;
    });
    by_pid
        .into_iter()
        .map(|(pid, active)| {
            let (exe, path) = exe_of(pid);
            AppSession {
                pid,
                exe,
                path,
                active,
            }
        })
        .collect()
}

pub fn mixer(exe: &str) -> Option<(f32, bool)> {
    let mut found = None;
    let mut names: HashMap<u32, String> = HashMap::new();
    each_session(&Outputs::All, |control, pid| {
        if found.is_some() {
            return;
        }
        let name = names.entry(pid).or_insert_with(|| exe_of(pid).0);
        if name != exe {
            return;
        }
        if let Ok(v) = control.cast::<ISimpleAudioVolume>() {
            unsafe {
                if let (Ok(level), Ok(muted)) = (v.GetMasterVolume(), v.GetMute()) {
                    found = Some((level, muted.as_bool()));
                }
            }
        }
    });
    found
}

pub fn set_mixer(exe: &str, level: f32, muted: bool) -> usize {
    let mut changed = 0;
    let mut names: HashMap<u32, String> = HashMap::new();
    each_session(&Outputs::All, |control, pid| {
        let name = names.entry(pid).or_insert_with(|| exe_of(pid).0);
        if name != exe {
            return;
        }
        let Ok(v) = control.cast::<ISimpleAudioVolume>() else {
            return;
        };
        unsafe {
            let same = v.GetMasterVolume().is_ok_and(|l| (l - level).abs() < 0.005)
                && v.GetMute().is_ok_and(|m| m.as_bool() == muted);
            if same {
                return;
            }
            let ok = v.SetMasterVolume(level, std::ptr::null()).is_ok()
                && v.SetMute(muted, std::ptr::null()).is_ok();
            if ok {
                changed += 1;
            }
        }
    });
    changed
}

pub fn roots(pids: &[u32]) -> Vec<u32> {
    let parents = parents();
    let set: HashSet<u32> = pids.iter().copied().collect();
    pids.iter()
        .copied()
        .filter(|&pid| {
            let mut at = pid;
            for _ in 0..32 {
                match parents.get(&at) {
                    Some(&p) if p != 0 && p != at => {
                        if set.contains(&p) {
                            return false;
                        }
                        at = p;
                    }
                    _ => break,
                }
            }
            true
        })
        .collect()
}

fn parents() -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                out.insert(e.th32ProcessID, e.th32ParentProcessID);
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn per_app_supported() -> bool {
    windows_build() >= 19041
}

pub fn windows_build() -> u32 {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 32];
    let mut len = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows::core::w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            windows::core::w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut len),
        )
    };
    if ok.is_err() {
        return 0;
    }
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_of_a_captured_process_are_left_out() {
        let own = std::process::id();
        let parent = parents().get(&own).copied().unwrap_or(0);
        if parent != 0 {
            assert_eq!(roots(&[own, parent]), vec![parent]);
        }
        assert_eq!(roots(&[own]), vec![own]);
        assert!(windows_build() >= 10240);
    }
}
