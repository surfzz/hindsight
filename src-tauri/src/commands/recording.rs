use super::{blocking, CommandResult};
use crate::controller::{LiveStats, Status};
use crate::hotkeys::{self, HotkeyProblem, SkippedHotkey};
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PicturePreview {
    data_url: String,
    width: u32,
    height: u32,
    moving: Option<MovingPreview>,
}

/// What capture keeps of a moving picture.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MovingPreview {
    frames: usize,
    loop_ms: u32,
    kept_width: u32,
    kept_height: u32,
    megabytes: f64,
}

/// A small copy of the overlay picture for the settings page, read the same way capture reads
/// it, so a file that cannot be used shows its problem here first. A moving picture is shown as
/// the file itself, which the page plays with the file's own timing.
#[tauri::command]
pub async fn picture_preview(state: State<'_, AppState>, path: String) -> CommandResult<PicturePreview> {
    let (media, ffmpeg) = (state.media.clone(), state.tools.as_ref().map(|t| t.ffmpeg.clone()));
    blocking(move || {
        use hindsight_engine::picture;
        let path = std::path::PathBuf::from(path.trim());
        if let Some(ffmpeg) = &ffmpeg {
            if let Some(info) = picture::probe_animation(&path, ffmpeg, picture::MAX_SIDE)? {
                let (kw, kh) = info.kept;
                let token = media.register(&path);
                return Ok(PicturePreview {
                    data_url: format!("http://media.localhost/image/{token}"),
                    width: info.width,
                    height: info.height,
                    moving: Some(MovingPreview {
                        frames: info.frames,
                        loop_ms: info.loop_ms(),
                        kept_width: kw,
                        kept_height: kh,
                        megabytes: (info.frames as u64 * kw as u64 * kh as u64 * 4) as f64 / 1048576.0,
                    }),
                });
            }
        }
        let image = picture::load(&path, 480)?;
        let rgba = unpremultiplied_rgba(&image.pixels);
        Ok(PicturePreview {
            data_url: format!(
                "data:image/png;base64,{}",
                crate::imaging::base64(&crate::imaging::png(&rgba, image.width, image.height))
            ),
            width: image.width,
            height: image.height,
            moving: None,
        })
    })
    .await
}

fn unpremultiplied_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for p in bgra.chunks_exact(4) {
        let a = p[3] as u32;
        let back = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
        out.extend_from_slice(&[back(p[2]), back(p[1]), back(p[0]), p[3]]);
    }
    out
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

#[tauri::command]
pub fn skipped_hotkey() -> Option<SkippedHotkey> {
    hotkeys::skipped()
}

#[cfg(test)]
mod tests {
    use super::unpremultiplied_rgba;

    #[test]
    fn the_preview_undoes_premultiplying() {
        assert_eq!(unpremultiplied_rgba(&[0, 0, 128, 128, 10, 20, 30, 0]), vec![255, 0, 0, 128, 0, 0, 0, 0]);
    }
}
