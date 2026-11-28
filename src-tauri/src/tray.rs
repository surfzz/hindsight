use crate::controller::{CaptureState, Status};
use crate::state::AppState;
use parking_lot::Mutex;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

struct Items {
    save: MenuItem<Wry>,
    record: MenuItem<Wry>,
    background: CheckMenuItem<Wry>,
    mic: CheckMenuItem<Wry>,
    startup: CheckMenuItem<Wry>,
}

static ITEMS: Mutex<Option<Items>> = Mutex::new(None);
static LAST_TIP: Mutex<String> = Mutex::new(String::new());

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let s = state.settings();
    let open = MenuItem::with_id(app, "open", "Open Hindsight", true, None::<&str>)?;
    let save = MenuItem::with_id(app, "save", "Save replay", true, None::<&str>)?;
    let record = MenuItem::with_id(app, "record", "Start recording", true, None::<&str>)?;
    let background = CheckMenuItem::with_id(
        app,
        "background",
        "Background capture",
        true,
        s.recording.background_capture,
        None::<&str>,
    )?;
    let mic = CheckMenuItem::with_id(
        app,
        "mic",
        "Microphone",
        s.audio.microphone,
        s.audio.microphone,
        None::<&str>,
    )?;
    let startup = CheckMenuItem::with_id(
        app,
        "startup",
        "Start with Windows",
        true,
        s.general.launch_on_startup,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &save,
            &record,
            &background,
            &mic,
            &PredefinedMenuItem::separator(app)?,
            &startup,
            &quit,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Hindsight")
        .on_menu_event(|app, event| {
            let state = app.state::<AppState>();
            match event.id().as_ref() {
                "open" => crate::window::open(app),
                "save" => state.controller.save_replay(None),
                "record" => state.controller.toggle_recording(),
                "background" => {
                    let mut s = state.settings();
                    s.recording.background_capture = !s.recording.background_capture;
                    let _ = state.update_settings(s);
                }
                "mic" => {
                    state.controller.toggle_mic();
                }
                "startup" => {
                    let mut s = state.settings();
                    s.general.launch_on_startup = !s.general.launch_on_startup;
                    let _ = state.update_settings(s);
                }
                "quit" => state.quit(),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::window::open(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    *ITEMS.lock() = Some(Items {
        save,
        record,
        background,
        mic,
        startup,
    });
    Ok(())
}

pub fn set_startup(app: &AppHandle, on: bool) {
    let _ = app.run_on_main_thread(move || {
        if let Some(i) = ITEMS.lock().as_ref() {
            let _ = i.startup.set_checked(on);
        }
    });
}

pub fn update(app: &AppHandle, s: &Status) {
    let (handle, status) = (app.clone(), s.clone());
    let _ = app.run_on_main_thread(move || apply(&handle, &status));
}

fn apply(app: &AppHandle, s: &Status) {
    let what = match s.state {
        CaptureState::Off => "Capture off".to_string(),
        CaptureState::Waiting => "Waiting for a game".to_string(),
        CaptureState::Starting => "Starting".to_string(),
        CaptureState::Buffering => format!(
            "Capturing {}",
            s.target.as_ref().map(|t| t.name.as_str()).unwrap_or("")
        ),
        CaptureState::Recording => "Recording".to_string(),
        CaptureState::Paused => "Recording paused".to_string(),
        CaptureState::Error => "Capture problem".to_string(),
    };
    let tip = format!("Hindsight: {what}");
    {
        let mut last = LAST_TIP.lock();
        if *last != tip {
            if let Some(tray) = app.tray_by_id("main") {
                let _ = tray.set_tooltip(Some(&tip));
            }
            *last = tip;
        }
    }
    if let Some(i) = ITEMS.lock().as_ref() {
        let _ = i
            .save
            .set_text(format!("Save last {} seconds", s.replay_seconds));
        let _ = i.record.set_text(if s.recording.is_some() {
            "Stop recording"
        } else {
            "Start recording"
        });
        let _ = i.background.set_checked(s.background_capture);
        let _ = i.mic.set_enabled(s.mic_enabled);
        let _ = i.mic.set_checked(s.mic_enabled && !s.mic_muted);
    }
}
