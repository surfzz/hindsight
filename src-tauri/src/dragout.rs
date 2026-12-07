use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::HSTRING;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ole::{IDropSource, DROPEFFECT_COPY, DROPEFFECT_NONE};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, CLSID_DragDropHelper, IDragSourceHelper, ILCreateFromPathW, ILFree,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHDRAGIMAGE,
};

pub struct Picture {
    pub png: Vec<u8>,
    pub grab: (i32, i32),
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DragEnd {
    ids: Vec<i64>,
    dropped: bool,
}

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

fn attach_picture(data: &IDataObject, picture: &Picture) -> Result<(), String> {
    let image = tauri::image::Image::from_bytes(&picture.png).map_err(|e| e.to_string())?;
    let (w, h) = (image.width() as i32, image.height() as i32);
    if w <= 0 || h <= 0 || w > 1024 || h > 1024 {
        return Err("bad drag image size".into());
    }
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| e.to_string())?;
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
        for (px, src) in out.chunks_exact_mut(4).zip(image.rgba().chunks_exact(4)) {
            let a = src[3] as u32;
            px[0] = (src[2] as u32 * a / 255) as u8;
            px[1] = (src[1] as u32 * a / 255) as u8;
            px[2] = (src[0] as u32 * a / 255) as u8;
            px[3] = a as u8;
        }
        let helper: IDragSourceHelper =
            CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let shdi = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: w, cy: h },
            ptOffset: POINT {
                x: picture.grab.0.clamp(0, w),
                y: picture.grab.1.clamp(0, h),
            },
            hbmpDragImage: bitmap,
            crColorKey: COLORREF(0xFFFF_FFFF),
        };
        if let Err(e) = helper.InitializeFromBitmap(&shdi, data) {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            return Err(e.to_string());
        }
    }
    Ok(())
}

fn button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    let key = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    unsafe { GetAsyncKeyState(key.0 as i32) as u16 & 0x8000 != 0 }
}

pub fn start(app: &AppHandle, ids: Vec<i64>, paths: Vec<PathBuf>, picture: Option<Picture>) -> Result<(), String> {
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
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let finish = |dropped: bool| {
            let _ = handle.emit("drag-end", DragEnd { ids: ids.clone(), dropped });
        };
        if !button_down() {
            finish(false);
            return;
        }
        let data = match data_object(&paths) {
            Ok(d) => d,
            Err(e) => {
                log::warn!("drag: {e}");
                finish(false);
                return;
            }
        };
        if let Some(p) = &picture {
            if let Err(e) = attach_picture(&data, p) {
                log::warn!("drag image: {e}");
            }
        }
        let hwnd = hwnd.map(|h| HWND(h as _));
        let effect = unsafe { SHDoDragDrop(hwnd, &data, None::<&IDropSource>, DROPEFFECT_COPY) };
        match effect {
            Ok(e) => finish(e != DROPEFFECT_NONE),
            Err(e) => {
                log::warn!("drag: {e}");
                finish(false);
            }
        }
    })
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_attaches_to_the_dragged_files() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let file = std::env::temp_dir().join(format!("hindsight-drag-{}.mp4", std::process::id()));
        std::fs::write(&file, b"clip").unwrap();
        let data = data_object(std::slice::from_ref(&file)).unwrap();
        let rgba: Vec<u8> = (0..40 * 24).flat_map(|i| [i as u8, 90, 200, 255]).collect();
        let png = crate::imaging::png(&rgba, 40, 24);
        attach_picture(&data, &Picture { png, grab: (20, 10) }).unwrap();
        assert!(data_object(&[file.with_extension("missing")]).is_err());
        let _ = std::fs::remove_file(file);
    }
}
