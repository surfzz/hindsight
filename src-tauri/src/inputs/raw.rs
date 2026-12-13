//! Mouse movement and the wheel for the input overlay, read through Raw Input on a hidden window
//! of our own. Only the mouse is registered, never the keyboard, and nothing is hooked or injected.
//! Runs only while the movement pad or the mouse is on, and stops itself when neither is.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use windows::core::{w, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::{
    GetRawInputData, GetRegisteredRawInputDevices, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RIDEV_INPUTSINK, RIDEV_REMOVE, RID_INPUT, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    MSG, WM_DESTROY, WM_INPUT, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

static WANTED: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static DX: AtomicI32 = AtomicI32::new(0);
static DY: AtomicI32 = AtomicI32::new(0);
static WHEEL: AtomicI32 = AtomicI32::new(0);

const TIMER: usize = 1;
const MOUSE_MOVE_ABSOLUTE: u16 = 0x01;
const RI_MOUSE_WHEEL: u16 = 0x0400;

/// Turns the mouse reader on or off. Off takes up to a second to wind down.
pub fn want(on: bool) {
    WANTED.store(on, Relaxed);
    if on && !RUNNING.swap(true, Relaxed) {
        let spawned = std::thread::Builder::new().name("input-mouse".into()).spawn(|| {
            if let Err(e) = run() {
                log::warn!("input overlay: mouse movement is not available: {e}");
            }
            RUNNING.store(false, Relaxed);
        });
        if spawned.is_err() {
            RUNNING.store(false, Relaxed);
        }
    }
}

/// Movement and wheel turns since the last call, then starts counting again.
pub fn take() -> (i32, i32, i32) {
    (DX.swap(0, Relaxed), DY.swap(0, Relaxed), WHEEL.swap(0, Relaxed))
}

fn device(hwnd: HWND, flags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS) -> RAWINPUTDEVICE {
    RAWINPUTDEVICE { usUsagePage: 0x01, usUsage: 0x02, dwFlags: flags, hwndTarget: hwnd }
}

/// Whether the mouse still reports to our window. The app's window library can take the mouse
/// back when it makes a window, so this is checked every second.
unsafe fn registered(hwnd: HWND) -> bool {
    let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
    let mut count = 0u32;
    let _ = GetRegisteredRawInputDevices(None, &mut count, size);
    if count == 0 {
        return false;
    }
    let mut list = vec![RAWINPUTDEVICE::default(); count as usize];
    let got = GetRegisteredRawInputDevices(Some(list.as_mut_ptr()), &mut count, size);
    if got == u32::MAX {
        return false;
    }
    list.iter().take(got as usize).any(|d| d.usUsagePage == 0x01 && d.usUsage == 0x02 && d.hwndTarget == hwnd)
}

unsafe fn register(hwnd: HWND) -> Result<()> {
    RegisterRawInputDevices(&[device(hwnd, RIDEV_INPUTSINK)], std::mem::size_of::<RAWINPUTDEVICE>() as u32)
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_INPUT => {
            let mut raw = RAWINPUT::default();
            let mut size = std::mem::size_of::<RAWINPUT>() as u32;
            let header = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            let got = GetRawInputData(HRAWINPUT(lp.0 as _), RID_INPUT, Some(&mut raw as *mut _ as _), &mut size, header);
            if got != u32::MAX && got > 0 && raw.header.dwType == RIM_TYPEMOUSE.0 {
                let mouse = raw.data.mouse;
                if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE == 0 {
                    DX.fetch_add(mouse.lLastX, Relaxed);
                    DY.fetch_add(mouse.lLastY, Relaxed);
                }
                let buttons = mouse.Anonymous.Anonymous;
                if buttons.usButtonFlags & RI_MOUSE_WHEEL != 0 {
                    let turn = buttons.usButtonData as i16;
                    WHEEL.fetch_add(turn.signum() as i32, Relaxed);
                }
            }
            DefWindowProcW(h, m, wp, lp)
        }
        WM_TIMER => {
            if !WANTED.load(Relaxed) {
                let _ = RegisterRawInputDevices(&[device(HWND::default(), RIDEV_REMOVE)], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
                let _ = DestroyWindow(h);
            } else if !registered(h) {
                if let Err(e) = register(h) {
                    log::warn!("input overlay: mouse registration: {e}");
                }
            }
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
            lpszClassName: w!("HindsightInputMouse"),
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("HindsightInputMouse"),
            w!("Hindsight input"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        register(h)?;
        SetTimer(Some(h), TIMER, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    take();
    Ok(())
}
