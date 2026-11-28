use windows::core::{w, GUID};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{RegisterPowerSettingNotification, POWERBROADCAST_SETTING};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    DEVICE_NOTIFY_WINDOW_HANDLE, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    PBT_POWERSETTINGCHANGE, WM_DISPLAYCHANGE, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

const DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayEvent {
    Changed,
    DisplayOff,
    DisplayOn,
    Locked,
    Unlocked,
    Sleeping,
    Woke,
}

type Sink = Box<dyn Fn(DisplayEvent) + Send>;

thread_local! {
    static SINK: std::cell::RefCell<Option<Sink>> = const { std::cell::RefCell::new(None) };
}

fn send(e: DisplayEvent) {
    SINK.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(e);
        }
    });
}

pub fn watch(sink: impl Fn(DisplayEvent) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("display-watch".into())
        .spawn(move || {
            SINK.with(|s| *s.borrow_mut() = Some(Box::new(sink)));
            if let Err(e) = run() {
                log::warn!("display changes will not be noticed: {e}");
            }
        });
    if let Err(e) = spawned {
        log::warn!("display watch: {e}");
    }
}

fn run() -> windows::core::Result<()> {
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: w!("HindsightDisplayWatch"),
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("HindsightDisplayWatch"),
            w!("Hindsight display watch"),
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
        if let Err(e) = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION) {
            log::warn!("lock and unlock will not be noticed: {e}");
        }
        if let Err(e) =
            RegisterPowerSettingNotification(HANDLE(h.0), &DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE)
        {
            log::warn!("the display turning on will not be noticed: {e}");
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_DISPLAYCHANGE => send(DisplayEvent::Changed),
        WM_WTSSESSION_CHANGE => match wp.0 as u32 {
            WTS_SESSION_LOCK => send(DisplayEvent::Locked),
            WTS_SESSION_UNLOCK => send(DisplayEvent::Unlocked),
            _ => {}
        },
        WM_POWERBROADCAST => match wp.0 as u32 {
            PBT_APMSUSPEND => send(DisplayEvent::Sleeping),
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => send(DisplayEvent::Woke),
            PBT_POWERSETTINGCHANGE if lp.0 != 0 => {
                let setting = &*(lp.0 as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting == DISPLAY_STATE && setting.DataLength >= 1 {
                    match setting.Data[0] {
                        0 => send(DisplayEvent::DisplayOff),
                        1 => send(DisplayEvent::DisplayOn),
                        _ => {}
                    }
                }
            }
            _ => {}
        },
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}
