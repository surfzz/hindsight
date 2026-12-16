use super::{blocking, CommandResult};
use crate::luts::{self, LutInfo};
use crate::state::AppState;
use std::path::PathBuf;
use tauri::State;

#[tauri::command]
pub fn lut_list(state: State<AppState>) -> CommandResult<Vec<LutInfo>> {
    Ok(luts::list(&state.paths.luts()))
}

#[tauri::command]
pub async fn lut_import(state: State<'_, AppState>, path: PathBuf) -> CommandResult<LutInfo> {
    let dir = state.paths.luts();
    let ffmpeg = state.tools.as_ref().map(|t| t.ffmpeg.clone());
    blocking(move || luts::import(&dir, &path, ffmpeg.as_deref())).await
}

#[tauri::command]
pub fn lut_rename(state: State<AppState>, id: String, name: String) -> CommandResult<LutInfo> {
    luts::rename(&state.paths.luts(), &id, &name).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub fn lut_remove(state: State<AppState>, id: String) -> CommandResult<()> {
    luts::remove(&state.paths.luts(), &id).map_err(|e| format!("{e:#}"))
}

/// The table for the editor preview, as raw bytes (see `luts::table_bytes`).
#[tauri::command]
pub async fn lut_table(state: State<'_, AppState>, id: String) -> CommandResult<tauri::ipc::Response> {
    let dir = state.paths.luts();
    let bytes = blocking(move || luts::table_bytes(&dir, &id)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}
