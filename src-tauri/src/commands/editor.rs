use super::{blocking, text, CommandResult};
use crate::exports::{ExportJob, ExportRequest};
use crate::media::PreparedMedia;
use crate::paths;
use crate::state::AppState;
use anyhow::{anyhow, bail, Context};
use hindsight_media::export::{self, ExportSettings, RenderedText};
use hindsight_media::project::ProjectDoc;
use hindsight_store::{Project, ProjectSummary};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn list_projects(state: State<AppState>, limit: Option<i64>) -> CommandResult<Vec<ProjectSummary>> {
    state.store.projects(limit.unwrap_or(200)).map_err(text)
}

#[tauri::command]
pub fn get_project(state: State<AppState>, id: i64) -> CommandResult<Option<Project>> {
    state.store.project(id).map_err(text)
}

#[tauri::command]
pub fn create_project(state: State<AppState>, name: String, doc: Value) -> CommandResult<i64> {
    let id = state.store.create_project(&name, &doc).map_err(text)?;
    state.library.changed();
    Ok(id)
}

#[tauri::command]
pub fn save_project(
    state: State<AppState>,
    id: i64,
    doc: Value,
    duration_ms: i64,
    clip_count: i64,
    cover_clip: Option<i64>,
) -> CommandResult<()> {
    state
        .store
        .save_project(id, &doc, duration_ms, clip_count, cover_clip)
        .map_err(text)
}

#[tauri::command]
pub fn rename_project(state: State<AppState>, id: i64, name: String) -> CommandResult<()> {
    state.store.rename_project(id, &name).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn delete_project(state: State<AppState>, id: i64) -> CommandResult<()> {
    state.store.delete_project(id).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub async fn prepare_media(
    app: AppHandle,
    state: State<'_, AppState>,
    path: PathBuf,
    hevc: bool,
) -> CommandResult<PreparedMedia> {
    let media = state.media.clone();
    blocking(move || media.prepare(&app, &path, hevc)).await
}

pub const PICTURE_EXTENSIONS: [&str; 7] = ["gif", "png", "apng", "jpg", "jpeg", "webp", "bmp"];

/// Lets the editor read a picture the user chose for the top of the video.
#[tauri::command]
pub fn register_picture(state: State<AppState>, path: PathBuf) -> CommandResult<String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !PICTURE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(text(anyhow!("This file is not a picture.")));
    }
    if !path.is_file() {
        return Err(text(anyhow!("The picture cannot be found: {}", path.display())));
    }
    Ok(state.media.register(&path))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    bytes: u64,
    kbps: u32,
    fps: f64,
    width: u32,
    height: u32,
    duration: f64,
    encoder: String,
    hardware: bool,
}

#[tauri::command]
pub async fn estimate_export(
    state: State<'_, AppState>,
    doc: ProjectDoc,
    settings: ExportSettings,
) -> CommandResult<Estimate> {
    let lib = state.library.clone();
    blocking(move || {
        let (width, height) = doc.frame_size(settings.resolution);
        let encoder = export::choose_encoder(lib.tools()?, &settings);
        Ok(Estimate {
            bytes: export::estimate_bytes(&doc, &settings),
            kbps: export::video_kbps(&doc, &settings),
            fps: export::output_fps(&doc, &settings),
            width,
            height,
            duration: doc.duration(),
            encoder: encoder.label.to_string(),
            hardware: encoder.hardware,
        })
    })
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextImage {
    id: String,
    image: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartExport {
    name: String,
    project_id: Option<i64>,
    doc: ProjectDoc,
    settings: ExportSettings,
    texts: Vec<TextImage>,
    folder: Option<PathBuf>,
}

#[tauri::command]
pub async fn start_export(
    state: State<'_, AppState>,
    request: StartExport,
) -> CommandResult<u64> {
    let exports = state.exports.clone();
    let default_dir = state.paths.exports(&state.settings());
    let scratch_root = state.paths.cache.join("text");
    let looks = state.paths.luts();
    let mut request = request;
    blocking(move || {
        if request.doc.clips.is_empty() {
            bail!("Add at least one clip to the timeline before exporting.");
        }
        let folder = request
            .folder
            .filter(|f| !f.as_os_str().is_empty())
            .unwrap_or(default_dir);
        std::fs::create_dir_all(&folder)
            .with_context(|| format!("Cannot write to {}", folder.display()))?;
        let path = paths::unique(
            &folder,
            &request.name,
            export::extension(request.settings.format),
        );
        let mut texts = Vec::new();
        let mut scratch = None;
        if !request.texts.is_empty() {
            let dir = scratch_root.join(format!("{}", hindsight_store::now_ms()));
            std::fs::create_dir_all(&dir)?;
            for (i, t) in request.texts.into_iter().enumerate() {
                let data = t
                    .image
                    .strip_prefix("data:image/png;base64,")
                    .ok_or_else(|| anyhow!("Text could not be rendered"))?;
                let image = dir.join(format!("{i}.png"));
                std::fs::write(&image, decode_base64(data)?)?;
                texts.push(RenderedText {
                    id: t.id,
                    image,
                    x: t.x,
                    y: t.y,
                    w: t.w,
                    h: t.h,
                });
            }
            scratch = Some(dir);
        }
        // Each clip's look goes to FFmpeg as its own small table with the strength blended in.
        for (i, clip) in request.doc.clips.iter_mut().enumerate() {
            if !clip.has_lut() {
                continue;
            }
            let dir = match &scratch {
                Some(d) => d.clone(),
                None => {
                    let d = scratch_root.join(format!("{}", hindsight_store::now_ms()));
                    std::fs::create_dir_all(&d)?;
                    scratch = Some(d.clone());
                    d
                }
            };
            let file = dir.join(format!("lut{i}.cube"));
            if let Err(e) = crate::luts::bake(&looks, &clip.lut, clip.lut_strength, &file, i + 1) {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
            clip.lut_file = Some(file.to_string_lossy().into_owned());
        }
        Ok(exports.enqueue(ExportRequest {
            name: request.name,
            project_id: request.project_id,
            doc: request.doc,
            settings: request.settings,
            texts,
            path,
            scratch,
        }))
    })
    .await
}

fn decode_base64(s: &str) -> anyhow::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' => continue,
            _ => bail!("Text could not be rendered"),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Ok(out)
}

#[tauri::command]
pub fn list_exports(state: State<AppState>) -> Vec<ExportJob> {
    state.exports.list()
}

#[tauri::command]
pub fn cancel_export(state: State<AppState>, id: u64) {
    state.exports.cancel(id);
}

#[tauri::command]
pub fn dismiss_export(state: State<AppState>, id: u64) {
    state.exports.dismiss(id);
}

#[cfg(test)]
mod tests {
    use super::decode_base64;

    #[test]
    fn base64() {
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGk=").unwrap(), b"hi");
        assert!(decode_base64("a*b").is_err());
    }
}
