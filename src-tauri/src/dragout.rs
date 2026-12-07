use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use windows::core::HSTRING;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
};

fn data_object(paths: &[PathBuf]) -> windows::core::Result<IDataObject> {
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .filter(|p| !p.is_null())
            .collect();
        if pidls.is_empty() {
            return Err(windows::Win32::Foundation::E_INVALIDARG.into());
        }
        let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
        let items = SHCreateShellItemArrayFromIDLists(&list);
        for p in pidls {
            ILFree(Some(p));
        }
        items?.BindToHandler(None, &BHID_DataObject)
    }
}

fn button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    let key = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    unsafe { GetAsyncKeyState(key.0 as i32) as u16 & 0x8000 != 0 }
}

pub fn start(app: &AppHandle, paths: Vec<PathBuf>) -> Result<(), String> {
    if !button_down() {
        return Err("Hold the mouse button while dragging.".into());
    }
    let paths: Vec<PathBuf> = paths.into_iter().filter(|p| p.is_file()).collect();
    if paths.is_empty() {
        return Err("The clip file no longer exists.".into());
    }
    let hwnd = app
        .get_webview_window(crate::window::MAIN)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize);
    app.run_on_main_thread(move || {
        if !button_down() {
            return;
        }
        let data = match data_object(&paths) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("drag: {e}");
                return;
            }
        };
        let hwnd = hwnd.map(|h| HWND(h as _));
        if let Err(e) = unsafe { SHDoDragDrop(hwnd, &data, None::<&IDropSource>, DROPEFFECT_COPY) } {
            log::warn!("drag: {e}");
        }
    })
    .map_err(|e| e.to_string())
}
