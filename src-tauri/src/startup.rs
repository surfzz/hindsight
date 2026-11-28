use anyhow::{bail, Result};
use serde::Serialize;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
#[cfg(not(feature = "e2e"))]
const NAME: PCWSTR = w!("Hindsight");
#[cfg(feature = "e2e")]
const NAME: PCWSTR = w!("Hindsight test build");
const REFUSED: &str = "Windows did not allow changing startup programs.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupState {
    pub registered: bool,
    pub blocked: bool,
}

fn command(minimized: bool) -> Result<String> {
    let exe = std::env::current_exe()?;
    let mut command = format!("\"{}\"", exe.display());
    if minimized {
        command += " --minimized";
    }
    Ok(command)
}

fn registered() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as _),
            Some(&mut size),
        )
    };
    r.is_ok()
        .then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

pub fn state() -> StartupState {
    let mut mark = [0u8; 16];
    let mut size = mark.len() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED,
            NAME,
            RRF_RT_REG_BINARY,
            None,
            Some(mark.as_mut_ptr() as _),
            Some(&mut size),
        )
    };
    let registered = registered().is_some();
    StartupState {
        registered,
        blocked: registered && r.is_ok() && size > 0 && mark[0] & 1 == 1,
    }
}

pub fn set(on: bool, minimized: bool) -> Result<()> {
    if on {
        register(minimized)?;
        delete(APPROVED)
    } else {
        delete(RUN)
    }
}

pub fn refresh(on: bool, minimized: bool) {
    let Ok(wanted) = command(minimized) else {
        return;
    };
    if on && registered().is_some_and(|have| have != wanted) {
        if let Err(e) = register(minimized) {
            log::warn!("startup entry: {e}");
        }
    }
}

fn register(minimized: bool) -> Result<()> {
    let bytes: Vec<u8> = command(minimized)?
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_SET_VALUE, &mut key).is_err() {
            bail!(REFUSED);
        }
        let r = RegSetValueExW(key, NAME, None, REG_SZ, Some(&bytes));
        let _ = RegCloseKey(key);
        if r.is_err() {
            bail!(REFUSED);
        }
    }
    Ok(())
}

fn delete(key: PCWSTR) -> Result<()> {
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) };
    if r.is_err() && r != ERROR_FILE_NOT_FOUND {
        bail!(REFUSED);
    }
    Ok(())
}

pub fn show_fatal(message: &str) {
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("Hindsight"),
            MB_OK | MB_ICONERROR,
        );
    }
}
