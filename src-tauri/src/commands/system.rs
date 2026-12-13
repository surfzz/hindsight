use super::{text, CommandResult};
use crate::perf::PerfSample;
use crate::state::AppState;
use anyhow::{bail, Result};
use hindsight_store::Settings;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn update_settings(state: State<AppState>, settings: Settings) -> CommandResult<Settings> {
    state.update_settings(settings).map_err(text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: &'static str,
    ffmpeg: Option<PathBuf>,
    library_dir: PathBuf,
    exports_dir: PathBuf,
    data_dir: PathBuf,
    log_dir: PathBuf,
}

#[tauri::command]
pub fn app_info(state: State<AppState>) -> AppInfo {
    let s = state.settings();
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        ffmpeg: state.tools.as_ref().map(|t| t.ffmpeg.clone()),
        library_dir: state.paths.library(&s),
        exports_dir: state.paths.exports(&s),
        data_dir: state.paths.data.clone(),
        log_dir: state.paths.data.join("logs"),
    }
}

#[tauri::command]
pub async fn list_audio_apps(app: AppHandle) -> CommandResult<crate::appaudio::AudioApps> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>().settings();
        crate::appaudio::list(&s)
    })
    .await
    .map_err(text)
}

#[tauri::command]
pub fn simulate_capture_fault(state: State<AppState>, kind: String) -> CommandResult<()> {
    state.controller.simulate_fault(&kind)
}

#[tauri::command]
pub fn play_clip_sound(volume: u32) {
    crate::sound::set_volume(volume);
    crate::sound::saved();
}

#[tauri::command]
pub fn now_playing_preview(
    config: hindsight_store::settings::NowPlaying,
) -> Option<crate::nowplaying::Preview> {
    crate::nowplaying::preview_for(config)
}

/// Keeps the live input preview running while the Settings tab is open; the tab asks again
/// every few seconds, and the preview stops on its own when it no longer does.
#[tauri::command]
pub fn input_overlay_watch(on: bool) {
    crate::inputs::watch(on);
}

#[tauri::command]
pub fn input_overlay_theme(colors: crate::inputs::ThemeColors) {
    crate::inputs::set_theme(&colors);
}

#[tauri::command]
pub fn startup_state() -> crate::startup::StartupState {
    crate::startup::state()
}

#[tauri::command]
pub async fn perf_sample(state: State<'_, AppState>) -> CommandResult<PerfSample> {
    Ok(state.perf.sample())
}

#[tauri::command]
pub fn perf_stop(state: State<AppState>) {
    state.perf.stop();
}

#[tauri::command]
pub fn open_path(path: PathBuf) -> CommandResult<()> {
    std::fs::create_dir_all(&path).map_err(text)?;
    shell_open(&path).map_err(text)
}

#[tauri::command]
pub fn reveal_path(path: PathBuf) -> CommandResult<()> {
    reveal(&path).map_err(text)
}

pub fn reveal(path: &Path) -> Result<()> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Com::CoInitialize;
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    if !path.exists() {
        bail!("The file no longer exists: {}", path.display());
    }
    let path = path.to_path_buf();
    std::thread::spawn(move || unsafe {
        let _ = CoInitialize(None);
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let item = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
        if !item.is_null() {
            let _ = SHOpenFolderAndSelectItems(item, None, 0);
            ILFree(Some(item));
        }
    });
    Ok(())
}

fn shell_open(dir: &Path) -> Result<()> {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if !dir.is_dir() {
        bail!("The folder no longer exists: {}", dir.display());
    }
    let wide: Vec<u16> = dir
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("explore"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize <= 32 {
        bail!("Explorer could not open {}", dir.display());
    }
    Ok(())
}

#[tauri::command]
pub fn ui_ready(app: AppHandle) {
    crate::window::reveal(&app);
}

#[tauri::command]
pub fn quit_app(state: State<AppState>) {
    state.quit();
}
