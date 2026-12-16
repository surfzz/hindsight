//! Imported LUTs (colour looks). Each one is copied into the app's data folder as a plain
//! `.cube` table, so moving or deleting the original file breaks nothing, and listed in
//! `index.json` with the name the user sees.

use anyhow::{anyhow, bail, Context, Result};
use hindsight_engine::lut::{self, GpuLut, Table};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// More than this many looks is almost certainly a mistake (a whole folder picked by accident).
const MAX_LUTS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LutInfo {
    pub id: String,
    pub name: String,
    /// Grid points per side of the stored table.
    pub size: u32,
    /// The kind of file it came from, like "cube" or "3dl".
    pub format: String,
    /// The original file name, for the user's reference only.
    pub source: String,
    pub added: i64,
}

fn index_path(dir: &Path) -> PathBuf {
    dir.join("index.json")
}

fn table_path(dir: &Path, id: &str) -> Result<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        bail!("That look is not known.");
    }
    Ok(dir.join(format!("{id}.cube")))
}

pub fn list(dir: &Path) -> Vec<LutInfo> {
    let Ok(text) = std::fs::read_to_string(index_path(dir)) else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<LutInfo>>(&text) {
        Ok(mut v) => {
            v.retain(|l| table_path(dir, &l.id).is_ok_and(|p| p.exists()));
            v
        }
        Err(e) => {
            log::warn!("luts: the list cannot be read: {e}");
            Vec::new()
        }
    }
}

fn save(dir: &Path, list: &[LutInfo]) -> Result<()> {
    let tmp = dir.join("index.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(list)?)?;
    std::fs::rename(&tmp, index_path(dir)).context("The list of looks could not be saved")?;
    Ok(())
}

fn clean_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    let name: String = name.chars().take(80).collect();
    if name.is_empty() {
        "Look".into()
    } else {
        name
    }
}

/// Reads `file`, checks it, and keeps a copy. Errors are messages for the user.
pub fn import(dir: &Path, file: &Path, ffmpeg: Option<&Path>) -> Result<LutInfo> {
    let mut all = list(dir);
    if all.len() >= MAX_LUTS {
        bail!("Hindsight keeps up to {MAX_LUTS} looks. Remove some before adding more.");
    }
    let imported = lut::read(file, ffmpeg).map_err(|e| anyhow!(e))?;
    std::fs::create_dir_all(dir).context("The looks folder cannot be made")?;
    let added = hindsight_store::now_ms();
    let mut id = format!("{added:x}");
    let mut n = 1;
    while all.iter().any(|l| l.id == id) {
        n += 1;
        id = format!("{added:x}-{n}");
    }
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = clean_name(if stem.trim().is_empty() { imported.title.as_deref().unwrap_or("") } else { &stem });
    let path = table_path(dir, &id)?;
    std::fs::write(&path, imported.table.to_cube(&name)).context("The look could not be copied")?;
    let info = LutInfo {
        id,
        name,
        size: imported.table.size as u32,
        format: imported.format.to_string(),
        source: file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        added,
    };
    all.push(info.clone());
    if let Err(e) = save(dir, &all) {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    log::info!("luts: added a {} look, {} points", info.format, info.size);
    Ok(info)
}

pub fn rename(dir: &Path, id: &str, name: &str) -> Result<LutInfo> {
    let mut all = list(dir);
    let l = all.iter_mut().find(|l| l.id == id).ok_or_else(|| anyhow!("That look is not there any more."))?;
    l.name = clean_name(name);
    let out = l.clone();
    save(dir, &all)?;
    Ok(out)
}

pub fn remove(dir: &Path, id: &str) -> Result<()> {
    let path = table_path(dir, id)?;
    let mut all = list(dir);
    all.retain(|l| l.id != id);
    save(dir, &all)?;
    let _ = std::fs::remove_file(path);
    cache().lock().retain(|(k, _), _| k != id);
    Ok(())
}

/// The stored table of look `id`.
pub fn table(dir: &Path, id: &str) -> Result<Table> {
    let path = table_path(dir, id)?;
    let text = std::fs::read_to_string(&path).map_err(|_| anyhow!("This look is not in Hindsight any more."))?;
    let (table, _, _) = lut::parse_cube(&text).map_err(|e| anyhow!("The stored look cannot be read: {e}"))?;
    Ok(table)
}

/// The table as bytes for the editor preview: the grid size as a little-endian `u32`, then
/// red, green and blue `f32`s with red changing fastest.
pub fn table_bytes(dir: &Path, id: &str) -> Result<Vec<u8>> {
    let t = table(dir, id)?;
    let mut out = Vec::with_capacity(4 + t.data.len() * 12);
    out.extend_from_slice(&(t.size as u32).to_le_bytes());
    for c in &t.data {
        for v in c {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    Ok(out)
}

type GpuCache = HashMap<(String, u32), Arc<GpuLut>>;

fn cache() -> &'static Mutex<GpuCache> {
    static CACHE: OnceLock<Mutex<GpuCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Look `id` at `strength` for the capture, kept so the graphics card gets a new copy only
/// when the look or its strength changes. `None` when there is nothing to show or the look
/// is gone (said once in the log).
pub fn for_capture(dir: &Path, id: &str, strength: f32) -> Option<Arc<GpuLut>> {
    if id.trim().is_empty() || strength <= 0.001 {
        return None;
    }
    let key = (id.to_string(), (strength.clamp(0.0, 1.0) * 1000.0).round() as u32);
    if let Some(l) = cache().lock().get(&key) {
        return Some(l.clone());
    }
    match table(dir, id) {
        Ok(t) => {
            let l = Arc::new(GpuLut::new(&t, key.1 as f32 / 1000.0));
            let mut c = cache().lock();
            if c.len() > 16 {
                c.clear();
            }
            c.insert(key, l.clone());
            Some(l)
        }
        Err(e) => {
            static WARNED: OnceLock<()> = OnceLock::new();
            if WARNED.set(()).is_ok() {
                log::warn!("capture: a per-game look is left out: {e}");
            }
            None
        }
    }
}

/// Writes look `id` at `strength` as `file` for the export. The message names the clip.
pub fn bake(dir: &Path, id: &str, strength: f64, file: &Path, clip: usize) -> Result<()> {
    let t = table(dir, id).map_err(|_| {
        anyhow!("Clip {clip} uses a look that is no longer in Hindsight. Pick another look for it or turn the look off.")
    })?;
    std::fs::write(file, t.mixed(strength.clamp(0.0, 1.0) as f32).to_cube("Hindsight export"))
        .context("The look could not be prepared for the export")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_rename_remove_and_bake() {
        let root = std::env::temp_dir().join(format!("hindsight-luts-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let dir = root.join("luts");
        let src = root.join("Warm Film.lut");
        let mut cube = String::from("TITLE \"x\"\nLUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    cube += &format!("{} {g} {r}\n", b);
                }
            }
        }
        std::fs::write(&src, &cube).unwrap();
        let a = import(&dir, &src, None).unwrap();
        assert_eq!((a.name.as_str(), a.format.as_str(), a.size, a.source.as_str()), ("Warm Film", "cube", 2, "Warm Film.lut"));
        // The original can go away; the copy stays.
        std::fs::remove_file(&src).unwrap();
        let t = table(&dir, &a.id).unwrap();
        assert_eq!(t.data[1], [0.0, 0.0, 1.0]);
        let bytes = table_bytes(&dir, &a.id).unwrap();
        assert_eq!(bytes.len(), 4 + 8 * 12);
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 2);
        assert!(for_capture(&dir, &a.id, 0.5).is_some());
        assert!(for_capture(&dir, &a.id, 0.0).is_none());

        let r = rename(&dir, &a.id, "  Teal\nOrange  ").unwrap();
        assert_eq!(r.name, "TealOrange");
        assert_eq!(list(&dir)[0].name, "TealOrange");

        let out = root.join("lut0.cube");
        bake(&dir, &a.id, 0.5, &out, 1).unwrap();
        let (baked, _, _) = lut::parse_cube(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert!((baked.data[1][0] - 0.5).abs() < 1e-5 && (baked.data[1][2] - 0.5).abs() < 1e-5);

        // A bad file is refused with a reason and leaves nothing behind.
        let bad = root.join("bad.cube");
        std::fs::write(&bad, "LUT_3D_SIZE 2\n1 2\n").unwrap();
        assert!(import(&dir, &bad, None).is_err());
        assert_eq!(list(&dir).len(), 1);

        remove(&dir, &a.id).unwrap();
        assert!(list(&dir).is_empty());
        assert!(for_capture(&dir, &a.id, 0.5).is_none());
        let e = bake(&dir, &a.id, 1.0, &out, 3).unwrap_err().to_string();
        assert!(e.starts_with("Clip 3 uses a look"), "{e}");
        assert!(table_path(&dir, "../x").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
