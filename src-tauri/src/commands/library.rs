use super::{blocking, text, CommandResult};
use crate::library::{ClipView, Deleted, ImportResult, VIDEO_EXTENSIONS};
use crate::paths;
use crate::state::AppState;
use crate::storage::{self, StorageInfo};
use anyhow::{anyhow, bail};
use hindsight_media::{trim, CancelToken};
use hindsight_store::{ClipFilter, ClipKind, Collection, LibraryStats};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, State};

#[tauri::command]
pub async fn list_clips(
    state: State<'_, AppState>,
    filter: ClipFilter,
) -> CommandResult<Vec<ClipView>> {
    let lib = state.library.clone();
    blocking(move || {
        Ok(lib
            .store
            .clips(&filter)?
            .into_iter()
            .map(|c| lib.view(c))
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn get_clip(state: State<'_, AppState>, id: i64) -> CommandResult<Option<ClipView>> {
    let lib = state.library.clone();
    blocking(move || Ok(lib.store.clip(id)?.map(|c| lib.view(c)))).await
}

#[tauri::command]
pub fn rename_clip(state: State<AppState>, id: i64, name: String) -> CommandResult<()> {
    state.store.rename_clip(id, &name).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn set_clip_game(state: State<AppState>, id: i64, game: Option<String>) -> CommandResult<()> {
    state.store.set_game(id, game.as_deref()).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn set_favorite(state: State<AppState>, ids: Vec<i64>, favorite: bool) -> CommandResult<()> {
    state.store.set_favorite(&ids, favorite).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn set_trim(
    state: State<AppState>,
    id: i64,
    in_ms: Option<i64>,
    out_ms: Option<i64>,
) -> CommandResult<()> {
    let trim = match (in_ms, out_ms) {
        (Some(a), Some(b)) if b - a >= 100 => Some((a, b)),
        (None, None) => None,
        _ => return Err("The selection is too short.".into()),
    };
    state.store.set_trim(id, trim).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub async fn delete_clips(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    delete_files: bool,
) -> CommandResult<Deleted> {
    let lib = state.library.clone();
    blocking(move || lib.delete(&ids, delete_files)).await
}

#[tauri::command]
pub async fn undo_delete(state: State<'_, AppState>, id: u64) -> CommandResult<usize> {
    let lib = state.library.clone();
    blocking(move || lib.undo_delete(id)).await
}

#[tauri::command]
pub async fn import_files(
    state: State<'_, AppState>,
    files: Vec<PathBuf>,
) -> CommandResult<ImportResult> {
    let lib = state.library.clone();
    blocking(move || {
        let (videos, other): (Vec<PathBuf>, Vec<PathBuf>) = files.into_iter().partition(|f| {
            f.extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .is_some_and(|e| VIDEO_EXTENSIONS.contains(&e.as_str()))
        });
        let mut result = lib.import(&videos);
        result.failed.extend(other.iter().map(|f| {
            format!(
                "{}: not a supported video file",
                f.file_name().unwrap_or_default().to_string_lossy()
            )
        }));
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn trim_clip(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    in_ms: i64,
    out_ms: i64,
    lossless: bool,
) -> CommandResult<ClipView> {
    let lib = state.library.clone();
    let dir = state.paths.clips(&state.settings());
    blocking(move || {
        let clip = lib
            .store
            .clip(id)?
            .ok_or_else(|| anyhow!("The clip no longer exists."))?;
        let source = PathBuf::from(&clip.path);
        if !source.exists() {
            bail!("The file no longer exists: {}", clip.path);
        }
        let tools = lib.tools()?;
        let info = hindsight_media::probe(tools, &source)?;
        let folder = match &clip.game {
            Some(g) => dir.join(paths::safe_name(g)),
            None => dir,
        };
        let out = paths::unique(&folder, &format!("{} (trimmed)", clip.name), "mp4");
        trim::trim(
            tools,
            &source,
            &info,
            in_ms,
            out_ms,
            lossless,
            &out,
            &CancelToken::default(),
            |p| {
                let _ = app.emit("trim-progress", p);
            },
        )?;
        let added = lib.add_file(&out, ClipKind::Clip, clip.game.clone(), None)?;
        lib.changed();
        Ok(lib.view(added))
    })
    .await
}

/// What "Replace original" would do: the editor projects it moves, or why it cannot.
#[tauri::command]
pub async fn replace_plan(
    app: AppHandle,
    id: i64,
    in_ms: i64,
    out_ms: i64,
) -> CommandResult<crate::replace::ReplacePlan> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        crate::replace::plan(&app.state::<AppState>(), id, in_ms, out_ms).map_err(text)
    })
    .await
    .map_err(text)?
}

/// Trims the clip's own file: the original goes to the Recycle Bin.
#[tauri::command]
pub async fn replace_clip(
    app: AppHandle,
    id: i64,
    in_ms: i64,
    out_ms: i64,
    lossless: bool,
) -> CommandResult<crate::replace::Replaced> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        crate::replace::replace(&state, id, in_ms, out_ms, lossless, |p| {
            let _ = app.emit("trim-progress", p);
        })
        .map_err(text)
    })
    .await
    .map_err(text)?
}

#[tauri::command]
pub async fn shrink_clips(app: tauri::AppHandle, ids: Vec<i64>) -> CommandResult<crate::shrink::ShrinkSummary> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let ids = if ids.is_empty() {
            crate::shrink::all_candidates(&app.state::<AppState>())
        } else {
            ids
        };
        crate::shrink::shrink(&app, &ids).map_err(text)
    })
    .await
    .map_err(text)?
}

#[tauri::command]
pub async fn shrink_info(app: tauri::AppHandle) -> CommandResult<crate::shrink::ShrinkInfo> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || crate::shrink::info(&app.state::<AppState>()))
        .await
        .map_err(text)
}

#[tauri::command]
pub async fn read_text(
    app: tauri::AppHandle,
    id: i64,
    seconds: f64,
    area: crate::ocr::Area,
) -> CommandResult<crate::ocr::TextRead> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let clip = state.store.clip(id).map_err(text)?.ok_or("The clip no longer exists.")?;
        let tools = state.tools.as_ref().ok_or("Reading text needs FFmpeg, which was not found.")?;
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        crate::ocr::read(tools, Path::new(&clip.path), (clip.width.max(0) as u32, clip.height.max(0) as u32), seconds, area).map_err(text)
    })
    .await
    .map_err(text)?
}

#[tauri::command]
pub fn reveal_clip(state: State<AppState>, id: i64) -> CommandResult<()> {
    let clip = state
        .store
        .clip(id)
        .map_err(text)?
        .ok_or("The clip no longer exists.")?;
    super::system::reveal(Path::new(&clip.path)).map_err(text)
}

#[tauri::command]
pub fn drag_clips(
    app: tauri::AppHandle,
    state: State<AppState>,
    ids: Vec<i64>,
    image: Option<String>,
    grab: Option<(i32, i32)>,
) -> CommandResult<()> {
    let mut paths = Vec::new();
    for id in &ids {
        if let Some(c) = state.store.clip(*id).map_err(text)? {
            paths.push(std::path::PathBuf::from(c.path));
        }
    }
    let picture = image
        .as_deref()
        .and_then(crate::imaging::unbase64)
        .map(|png| crate::dragout::Picture { png, grab: grab.unwrap_or((0, 0)) });
    crate::dragout::start(&app, ids, paths, picture)
}

#[tauri::command]
pub fn list_collections(state: State<AppState>) -> CommandResult<Vec<Collection>> {
    state.store.collections().map_err(text)
}

#[tauri::command]
pub fn create_collection(
    state: State<AppState>,
    name: String,
    clips: Vec<i64>,
) -> CommandResult<i64> {
    let id = state.store.create_collection(&name).map_err(text)?;
    state
        .store
        .set_in_collection(id, &clips, true)
        .map_err(text)?;
    state.library.changed();
    Ok(id)
}

#[tauri::command]
pub fn rename_collection(state: State<AppState>, id: i64, name: String) -> CommandResult<()> {
    state.store.rename_collection(id, &name).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn delete_collection(state: State<AppState>, id: i64) -> CommandResult<()> {
    state.store.delete_collection(id).map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn set_in_collection(
    state: State<AppState>,
    collection: i64,
    clips: Vec<i64>,
    present: bool,
) -> CommandResult<()> {
    state
        .store
        .set_in_collection(collection, &clips, present)
        .map_err(text)?;
    state.library.changed();
    Ok(())
}

#[tauri::command]
pub fn library_stats(state: State<AppState>) -> CommandResult<LibraryStats> {
    state.store.library_stats().map_err(text)
}

#[tauri::command]
pub async fn storage_info(app: AppHandle) -> CommandResult<StorageInfo> {
    blocking(move || {
        use tauri::Manager;
        storage::info(&app.state::<AppState>())
    })
    .await
}

#[tauri::command]
pub async fn run_cleanup(app: AppHandle) -> CommandResult<usize> {
    blocking(move || Ok(storage::run_cleanup(&app, true))).await
}

#[tauri::command]
pub async fn rescan_library(state: State<'_, AppState>) -> CommandResult<usize> {
    let lib = state.library.clone();
    let root = state.paths.library(&state.settings());
    blocking(move || lib.rescan(&root)).await
}

#[tauri::command]
pub async fn clear_cache(state: State<'_, AppState>) -> CommandResult<()> {
    let media = state.media.clone();
    blocking(move || {
        media.clear_cache();
        Ok(())
    })
    .await
}
