use super::{blocking, CommandResult};
use crate::controller::{LiveStats, Status};
use crate::hotkeys::{self, HotkeyProblem};
use crate::state::AppState;
use hindsight_engine::audio::{self, AudioDevice};
use hindsight_engine::encode::{video, EncoderInfo};
use hindsight_engine::targets::{self, MonitorInfo, WindowInfo};
use serde::Serialize;
use tauri::State;

#[tauri::command]
pub fn get_status(state: State<AppState>) -> Status {
    state.controller.status()
}

#[tauri::command]
pub fn get_live(state: State<AppState>) -> LiveStats {
    state.controller.live()
}

#[tauri::command]
pub fn save_replay(state: State<AppState>, seconds: Option<u32>) {
    state.controller.save_replay(seconds);
}

#[tauri::command]
pub async fn start_recording(state: State<'_, AppState>) -> CommandResult<()> {
    let c = state.controller.clone();
    blocking(move || c.start_recording().map_err(anyhow::Error::msg)).await
}

#[tauri::command]
pub async fn stop_recording(state: State<'_, AppState>) -> CommandResult<()> {
    let c = state.controller.clone();
    blocking(move || c.stop_recording().map_err(anyhow::Error::msg)).await
}

#[tauri::command]
pub fn toggle_pause(state: State<AppState>) -> CommandResult<bool> {
    state.controller.toggle_pause()
}

#[tauri::command]
pub fn set_mic_muted(state: State<AppState>, muted: bool) {
    state.controller.set_mic_muted(muted);
}

#[tauri::command]
pub fn set_background_capture(state: State<AppState>, on: bool) -> CommandResult<()> {
    let mut s = state.settings();
    s.recording.background_capture = on;
    state.update_settings(s).map(|_| ()).map_err(super::text)
}

#[tauri::command]
pub fn retry_capture(state: State<AppState>) {
    state.controller.refresh();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sources {
    monitors: Vec<MonitorInfo>,
    windows: Vec<WindowInfo>,
}

#[tauri::command]
pub async fn list_sources() -> CommandResult<Sources> {
    blocking(|| {
        Ok(Sources {
            monitors: targets::monitors(),
            windows: targets::windows(),
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    microphones: Vec<AudioDevice>,
    outputs: Vec<AudioDevice>,
}

#[tauri::command]
pub async fn list_devices() -> CommandResult<Devices> {
    blocking(|| {
        Ok(Devices {
            microphones: audio::list_microphones().unwrap_or_default(),
            outputs: audio::list_outputs().unwrap_or_default(),
        })
    })
    .await
}

#[tauri::command]
pub async fn list_encoders() -> CommandResult<Vec<EncoderInfo>> {
    blocking(|| Ok(video::list_encoders())).await
}

#[tauri::command]
pub fn suspend_hotkeys(on: bool) {
    hotkeys::suspend(on);
}

#[tauri::command]
pub fn listen_for_hotkey(app: tauri::AppHandle, on: bool) {
    hotkeys::listen(&app, on);
}

#[tauri::command]
pub fn hotkey_problems() -> Vec<HotkeyProblem> {
    hotkeys::problems()
}
