use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD,
    REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ,
    RRF_SUBKEY_WOW6432KEY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW, SHCreateItemFromParsingName,
    SHGetKnownFolderPath, ShellExecuteW, ShellLink, FOLDERID_Desktop, FOLDERID_Programs,
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, KF_FLAG_DEFAULT, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

#[cfg(not(feature = "e2e"))]
pub const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Hindsight");
#[cfg(feature = "e2e")]
pub const UNINSTALL: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Hindsight e2e");
#[cfg(not(feature = "e2e"))]
const OLD_KEY: PCWSTR = w!(r"Software\Hindsight");
#[cfg(feature = "e2e")]
const OLD_KEY: PCWSTR = w!(r"Software\Hindsight e2e");
#[cfg(not(feature = "e2e"))]
const NAME: PCWSTR = w!("Hindsight");
#[cfg(feature = "e2e")]
const NAME: PCWSTR = w!("Hindsight e2e");
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const WEBVIEW: &str = r"Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute())
}

#[cfg(feature = "e2e")]
pub fn test_home() -> PathBuf {
    env_dir("HINDSIGHT_SETUP_HOME").expect("HINDSIGHT_SETUP_HOME")
}

#[cfg(not(feature = "e2e"))]
pub fn local_appdata() -> PathBuf {
    env_dir("LOCALAPPDATA").unwrap_or_else(|| PathBuf::from(r"C:\Users\Public"))
}

#[cfg(feature = "e2e")]
pub fn local_appdata() -> PathBuf {
    test_home().join("AppData").join("Local")
}

#[cfg(not(feature = "e2e"))]
pub fn temp() -> PathBuf {
    std::env::temp_dir()
}

#[cfg(feature = "e2e")]
pub fn temp() -> PathBuf {
    test_home().join("temp")
}

pub fn default_dir() -> PathBuf {
    local_appdata().join("Hindsight")
}

pub fn cache_dir() -> PathBuf {
    local_appdata().join("Hindsight").join("cache")
}

pub fn webview_dir() -> PathBuf {
    local_appdata().join("app.hindsight.desktop")
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

#[cfg(not(feature = "e2e"))]
pub fn programs() -> Option<PathBuf> {
    known(&FOLDERID_Programs)
}

#[cfg(not(feature = "e2e"))]
pub fn desktop() -> Option<PathBuf> {
    known(&FOLDERID_Desktop)
}

#[cfg(feature = "e2e")]
pub fn programs() -> Option<PathBuf> {
    let _ = (known, FOLDERID_Programs, FOLDERID_Desktop);
    Some(test_home().join("programs"))
}

#[cfg(feature = "e2e")]
pub fn desktop() -> Option<PathBuf> {
    Some(test_home().join("desktop"))
}

fn read_value(root: HKEY, key: PCWSTR, name: PCWSTR, multi: bool, flags_extra: u32) -> Option<Vec<u16>> {
    let flags = if multi { RRF_RT_REG_MULTI_SZ } else { RRF_RT_REG_SZ };
    let flags = windows::Win32::System::Registry::REG_ROUTINE_FLAGS(flags.0 | flags_extra);
    let mut size = 0u32;
    unsafe {
        RegGetValueW(root, key, name, flags, None, None, Some(&mut size)).ok().ok()?;
        let mut buf = vec![0u16; size as usize / 2 + 1];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(root, key, name, flags, None, Some(buf.as_mut_ptr() as _), Some(&mut size))
            .ok()
            .ok()?;
        buf.truncate(size as usize / 2);
        Some(buf)
    }
}

fn read_string(root: HKEY, key: PCWSTR, name: PCWSTR) -> Option<String> {
    read_value(root, key, name, false, 0).map(|b| text(&b))
}

pub fn installed_at() -> Option<PathBuf> {
    let s = read_string(HKEY_CURRENT_USER, UNINSTALL, w!("InstallLocation"))?;
    let s = s.trim().trim_matches('"').trim();
    let p = PathBuf::from(s);
    (p.is_absolute() && !s.is_empty()).then_some(p)
}

pub fn installed_files() -> Option<Vec<String>> {
    let buf = read_value(HKEY_CURRENT_USER, UNINSTALL, w!("Files"), true, 0)?;
    let list: Vec<String> = buf
        .split(|c| *c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    (!list.is_empty()).then_some(list)
}

pub struct Key(HKEY);

impl Key {
    pub fn create(path: PCWSTR) -> Result<Self, String> {
        let mut h = HKEY::default();
        let r = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path,
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut h,
                None,
            )
        };
        r.ok().map_err(|e| e.message())?;
        Ok(Self(h))
    }

    pub fn string(&self, name: &str, value: &str) -> Result<(), String> {
        let data: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        self.raw(name, REG_SZ, &data)
    }

    pub fn multi(&self, name: &str, values: &[String]) -> Result<(), String> {
        let mut data: Vec<u16> = Vec::new();
        for v in values {
            data.extend(v.encode_utf16());
            data.push(0);
        }
        data.push(0);
        self.raw(name, REG_MULTI_SZ, &data)
    }

    pub fn dword(&self, name: &str, value: u32) -> Result<(), String> {
        let name = HSTRING::from(name);
        let r = unsafe { RegSetValueExW(self.0, &name, None, REG_DWORD, Some(&value.to_le_bytes())) };
        r.ok().map_err(|e| e.message())
    }

    fn raw(&self, name: &str, kind: windows::Win32::System::Registry::REG_VALUE_TYPE, data: &[u16]) -> Result<(), String> {
        let name = HSTRING::from(name);
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let r = unsafe { RegSetValueExW(self.0, &name, None, kind, Some(bytes)) };
        r.ok().map_err(|e| e.message())
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

pub fn forget_install() {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, OLD_KEY);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
    }
}

pub fn forget_old_key() {
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, OLD_KEY);
    }
}

fn text(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(buf.len())])
}

pub fn webview_installed() -> bool {
    let key = HSTRING::from(format!(r"SOFTWARE\{WEBVIEW}"));
    let key = PCWSTR(key.as_ptr());
    let ok = |v: Option<String>| v.is_some_and(|s| !s.is_empty() && s != "0.0.0.0");
    let machine32 = read_value(HKEY_LOCAL_MACHINE, key, w!("pv"), false, RRF_SUBKEY_WOW6432KEY.0).map(|b| text(&b));
    let machine = read_string(HKEY_LOCAL_MACHINE, key, w!("pv"));
    let user = read_string(HKEY_CURRENT_USER, key, w!("pv"));
    if ok(machine32) || ok(machine) || ok(user) {
        return true;
    }
    let roots = [
        env_dir("ProgramFiles(x86)"),
        env_dir("ProgramFiles"),
        Some(local_appdata()),
    ];
    roots.into_iter().flatten().any(|r| {
        std::fs::read_dir(r.join(r"Microsoft\EdgeWebView\Application"))
            .map(|d| d.flatten().any(|e| e.path().join("msedgewebview2.exe").is_file()))
            .unwrap_or(false)
    })
}

pub fn shortcut(link: &Path, target: &Path, dir: &Path) -> Result<(), String> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        let t = HSTRING::from(target.as_os_str());
        l.SetPath(&t).map_err(|e| e.message())?;
        l.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(|e| e.message())?;
        l.SetIconLocation(&t, 0).map_err(|e| e.message())?;
        let f: IPersistFile = l.cast().map_err(|e| e.message())?;
        f.Save(&HSTRING::from(link.as_os_str()), true).map_err(|e| e.message())
    }
}

pub fn running_in(dir: &Path) -> Vec<u32> {
    let me = unsafe { GetCurrentProcessId() };
    let prefix = dir.to_string_lossy().to_lowercase();
    let prefix = format!("{}\\", prefix.trim_end_matches('\\'));
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if e.th32ProcessID != me && e.th32ProcessID != 0 {
                if let Some(path) = image(e.th32ProcessID) {
                    if path.to_lowercase().starts_with(&prefix) {
                        out.push(e.th32ProcessID);
                    }
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn image(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub fn close_running(dir: &Path, patience: Duration) {
    let until = Instant::now() + patience;
    while !running_in(dir).is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(200));
    }
    for pid in running_in(dir) {
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let _ = TerminateProcess(h, 1);
                if WaitForSingleObject(h, 5000) != WAIT_OBJECT_0 {
                    std::thread::sleep(Duration::from_millis(200));
                }
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn pick_folder(owner: HWND, start: &Path) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = d.GetOptions().ok()?;
        d.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let mut from = start.to_path_buf();
        while !from.is_dir() {
            from = from.parent()?.to_path_buf();
        }
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(from.as_os_str()), None) {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(owner)).ok()?;
        let item = d.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn open_url(url: &str) {
    unsafe {
        let _ = ShellExecuteW(None, w!("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
}
