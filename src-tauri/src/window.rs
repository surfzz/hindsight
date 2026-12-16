use crate::state::AppState;
use hindsight_store::settings::General;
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

/// The colour the window shows before the page paints, so it opens in the theme's colour.
pub fn background(g: &General) -> Color {
    // A layout with its own colours (Settings > Layouts) opens in its frame colour (--app in layouts.css).
    if g.layout_palette() == Some("cutroom") {
        return Color(11, 12, 14, 255);
    }
    match g.theme.as_str() {
        "midnight" => Color(23, 23, 26, 255),
        "slate" => Color(43, 48, 58, 255),
        "white" => Color(255, 255, 255, 255),
        "pink" => Color(255, 201, 221, 255),
        "gradient" => {
            let defaults = General::default();
            let from = hex(&g.gradient_from).or_else(|| hex(&defaults.gradient_from));
            let to = hex(&g.gradient_to).or_else(|| hex(&defaults.gradient_to));
            match (from, to) {
                // The middle of the gradient, like the page's own `--app` colour.
                (Some(a), Some(b)) => {
                    let mid = |i: usize| ((u16::from(a[i]) + u16::from(b[i]) + 1) / 2) as u8;
                    Color(mid(0), mid(1), mid(2), 255)
                }
                _ => Color(29, 31, 36, 255),
            }
        }
        _ => Color(29, 31, 36, 255),
    }
}

fn hex(s: &str) -> Option<[u8; 3]> {
    let digits = s.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(digits, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

/// The theme the page draws its loading screen in. The page keeps the colours it drew
/// last time and uses them only while this key still matches, so a theme picked since
/// never flashes the old one.
fn theme_key(g: &General) -> String {
    if let Some(layout) = g.layout_palette() {
        format!("layout:{layout}")
    } else if g.theme == "gradient" {
        format!("gradient:{}:{}:{}", g.gradient_from, g.gradient_to, g.gradient_angle)
    } else {
        g.theme.clone()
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
        .background_color(background(&s.general))
        .initialization_script(&format!(
            "window.__HS_THEME={};",
            serde_json::to_string(&theme_key(&s.general)).unwrap_or_else(|_| "\"\"".into())
        ))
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
                if *focused {
                    // Imported videos live outside the watched save folder.
                    handle.state::<AppState>().library.check_soon();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn general(theme: &str, from: &str, to: &str) -> General {
        General { theme: theme.into(), gradient_from: from.into(), gradient_to: to.into(), ..General::default() }
    }

    #[test]
    fn a_gradient_window_opens_in_the_middle_colour() {
        assert_eq!(background(&general("gradient", "#13281a", "#4fa866")), Color(49, 104, 64, 255));
    }

    #[test]
    fn a_broken_gradient_colour_falls_back_to_the_default_one() {
        let d = General::default();
        assert_eq!(
            background(&general("gradient", "green", "#zzzzzz")),
            background(&general("gradient", &d.gradient_from, &d.gradient_to))
        );
    }

    #[test]
    fn solid_themes_keep_their_colour() {
        assert_eq!(background(&general("white", "", "")), Color(255, 255, 255, 255));
        assert_eq!(background(&general("unknown", "", "")), Color(29, 31, 36, 255));
    }

    #[test]
    fn the_theme_key_changes_with_the_gradient() {
        assert_eq!(theme_key(&general("slate", "#000000", "#ffffff")), "slate");
        assert_eq!(
            theme_key(&general("gradient", "#13281a", "#4fa866")),
            "gradient:#13281a:#4fa866:135"
        );
    }

    #[test]
    fn a_layout_with_its_own_colours_opens_in_them() {
        let mut g = general("white", "", "");
        g.layout = "cutroom".into();
        assert_eq!(background(&g), Color(11, 12, 14, 255));
        assert_eq!(theme_key(&g), "layout:cutroom");
        g.layout_colors = false;
        assert_eq!(background(&g), Color(255, 255, 255, 255));
        assert_eq!(theme_key(&g), "white");
    }

    #[test]
    fn a_removed_layout_opens_in_the_theme() {
        let mut g = general("white", "", "");
        g.layout = "reel".into();
        assert_eq!(background(&g), Color(255, 255, 255, 255));
        assert_eq!(theme_key(&g), "white");
    }
}
