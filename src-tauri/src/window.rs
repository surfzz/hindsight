use crate::state::AppState;
use std::sync::atomic::{AtomicBool, Ordering::{AcqRel, Release}};
use tauri::window::Color;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Settings3, ICoreWebView2Settings8, ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
};
use windows_core::Interface;

pub const MAIN: &str = "main";

pub fn background(theme: &str) -> Color {
    match theme {
        "midnight" => Color(23, 23, 26, 255),
        "slate" => Color(43, 48, 58, 255),
        "white" => Color(255, 255, 255, 255),
        "pink" => Color(255, 201, 221, 255),
        _ => Color(29, 31, 36, 255),
    }
}

static OPENING: AtomicBool = AtomicBool::new(false);

fn taken(result: &tauri::Result<WebviewWindow>) -> bool {
    matches!(
        result,
        Err(tauri::Error::WindowLabelAlreadyExists(_) | tauri::Error::WebviewLabelAlreadyExists(_))
    )
}

fn show_existing(app: &AppHandle) -> bool {
    let Some(w) = app.get_webview_window(MAIN) else {
        return false;
    };
    let _ = w.unminimize();
    let _ = w.show();
    activate(&w);
    true
}

fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let s = app.state::<AppState>().settings();
    #[allow(unused_mut)]
    let mut args = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,\
         SpareRendererForSitePerProcess,Translate,MediaRouter,OptimizationHints,\
         AutofillServerCommunication,msEdgeShopping \
         --autoplay-policy=no-user-gesture-required \
         --renderer-process-limit=1 --disable-background-networking \
         --disable-component-update --disable-sync --disable-extensions \
         --disable-domain-reliability --disable-client-side-phishing-detection \
         --no-first-run --no-pings --disable-breakpad --disable-crash-reporter \
         --no-default-browser-check --disable-default-apps",
    );
    #[cfg(feature = "e2e")]
    if let Ok(port) = std::env::var("HINDSIGHT_DEBUG_PORT") {
        args += &format!(" --remote-debugging-port={port}");
    }
    #[allow(unused_mut)]
    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::App("index.html".into()));
    #[cfg(feature = "e2e")]
    if let Some(home) = std::env::var_os("HINDSIGHT_HOME") {
        builder = builder.data_directory(std::path::Path::new(&home).join("webview"));
    }
    builder
        .title("Hindsight")
        .inner_size(1320.0, 840.0)
        .min_inner_size(1040.0, 660.0)
        .center()
        .decorations(false)
        .shadow(true)
        .background_color(background(&s.general.theme))
        .additional_browser_args(&args)
        .visible(false)
        .build()
}

pub fn open(app: &AppHandle) {
    if show_existing(app) || OPENING.swap(true, AcqRel) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let mut result = build(&app);
        for _ in 0..25 {
            if !taken(&result) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
            if show_existing(&app) {
                OPENING.store(false, Release);
                return;
            }
            result = build(&app);
        }
        OPENING.store(false, Release);
        if taken(&result) {
            log::warn!("window: the previous window did not finish closing");
            return;
        }
        let window = match result {
            Ok(w) => w,
            Err(e) => {
                log::error!("window: {e}");
                crate::startup::show_fatal(&format!(
                    "The Hindsight window could not be opened.\n\n{e}"
                ));
                return;
            }
        };
        let _ = window.with_webview(|view| unsafe {
            let settings = view
                .controller()
                .CoreWebView2()
                .and_then(|c| c.Settings())
                .and_then(|s| s.cast::<ICoreWebView2Settings3>());
            if let Ok(s) = &settings {
                let _ = s.SetAreBrowserAcceleratorKeysEnabled(false);
            }
            if let Ok(s) = settings.and_then(|s| s.cast::<ICoreWebView2Settings8>()) {
                let _ = s.SetIsReputationCheckingRequired(false);
            }
        });
        let handle = app.clone();
        window.on_window_event(move |event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let state = handle.state::<AppState>();
                if state.is_quitting() {
                    return;
                }
                if !state.settings().general.close_to_tray {
                    api.prevent_close();
                    state.quit();
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(w) = handle.get_webview_window(MAIN) {
                    set_frugal(&w, !focused);
                }
            }
            WindowEvent::Destroyed => {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    crate::memory::trim();
                });
            }
            _ => {}
        });
    });
}

fn activate(window: &WebviewWindow) {
    if let Ok(h) = window.hwnd() {
        unsafe {
            let _ = SetForegroundWindow(HWND(h.0 as _));
        }
    }
}

fn set_frugal(window: &WebviewWindow, frugal: bool) {
    let minimized = window.is_minimized().unwrap_or(false);
    let _ = window.with_webview(move |view| unsafe {
        let controller = view.controller();
        let _ = controller.SetIsVisible(!minimized);
        let core = controller
            .CoreWebView2()
            .and_then(|c| c.cast::<ICoreWebView2_19>());
        if let Ok(core) = core {
            let _ = core.SetMemoryUsageTargetLevel(if frugal {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            });
        }
    });
}

pub fn reveal(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        if std::env::var("HINDSIGHT_NO_FOCUS").is_err() {
            activate(&w);
        }
    }
}
