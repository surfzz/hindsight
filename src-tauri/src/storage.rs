use crate::trash::recycle;
use crate::state::AppState;
use hindsight_store::{now_ms, Clip, ClipKind, LibraryStats};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub library: LibraryStats,
    pub library_dir: PathBuf,
    pub disk_free: u64,
    pub disk_total: u64,
    pub cache_bytes: u64,
    pub limit_bytes: u64,
    pub cleanup_count: usize,
    pub cleanup_bytes: i64,
}

pub fn disk_space(path: &Path) -> (u64, u64) {
    let mut p = path;
    while !p.exists() {
        match p.parent() {
            Some(parent) => p = parent,
            None => break,
        }
    }
    let wide: Vec<u16> = p
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let (mut free, mut total) = (0u64, 0u64);
    unsafe {
        let _ = GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        );
    }
    (free, total)
}

pub fn info(state: &AppState) -> anyhow::Result<StorageInfo> {
    let s = state.settings();
    let dir = state.paths.library(&s);
    let (disk_free, disk_total) = disk_space(&dir);
    let plan = plan(state)?;
    Ok(StorageInfo {
        library: state.store.library_stats()?,
        disk_free,
        disk_total,
        cache_bytes: state.media.cache_bytes(),
        limit_bytes: s.storage.max_gb as u64 * 1_000_000_000,
        cleanup_count: plan.len(),
        cleanup_bytes: plan.iter().map(|c| c.size).sum(),
        library_dir: dir,
    })
}

fn plan(state: &AppState) -> anyhow::Result<Vec<Clip>> {
    let s = state.settings().storage;
    let mut kinds = vec![ClipKind::Clip];
    if s.cleanup_recordings {
        kinds.push(ClipKind::Recording);
    }
    let candidates = state.store.cleanup_candidates(&kinds, s.keep_favorites)?;
    let mut used = state.store.library_stats()?.total_bytes;
    let limit = s.max_gb as i64 * 1_000_000_000;
    let oldest = if s.cleanup_days > 0 {
        now_ms() - s.cleanup_days as i64 * 86_400_000
    } else {
        i64::MIN
    };
    let mut out = Vec::new();
    for c in candidates {
        let expired = c.created_at < oldest;
        let over = limit > 0 && used > limit;
        if expired || over {
            used -= c.size;
            out.push(c);
        }
    }
    Ok(out)
}

pub fn run_cleanup(app: &AppHandle, forced: bool) -> usize {
    let state = app.state::<AppState>();
    let s = state.settings();
    if !s.storage.auto_cleanup && !forced {
        return 0;
    }
    let Ok(plan) = plan(&state) else {
        return 0;
    };
    let mut removed = Vec::new();
    for c in plan {
        let path = Path::new(&c.path);
        if path.exists() {
            if let Err(e) = recycle(path) {
                log::warn!("cleanup kept {}: {e}", c.path);
                continue;
            }
        }
        state.media.forget(path);
        removed.push(c.id);
    }
    if removed.is_empty() {
        return 0;
    }
    log::info!("cleanup removed {} clips", removed.len());
    let _ = state.store.remove_clips(&removed);
    state.library.changed();
    state.notify(
        "info",
        &format!(
            "Cleanup moved {} {} to the Recycle Bin",
            removed.len(),
            if removed.len() == 1 { "clip" } else { "clips" }
        ),
        None,
    );
    removed.len()
}
