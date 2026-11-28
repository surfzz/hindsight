use crate::{now_ms, Store};
use anyhow::{bail, Result};
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipKind {
    Clip,
    Recording,
    Import,
    Export,
}

impl ClipKind {
    fn as_str(self) -> &'static str {
        match self {
            ClipKind::Clip => "clip",
            ClipKind::Recording => "recording",
            ClipKind::Import => "import",
            ClipKind::Export => "export",
        }
    }

    fn parse(s: &str) -> Self {
        match s {
            "recording" => ClipKind::Recording,
            "import" => ClipKind::Import,
            "export" => ClipKind::Export,
            _ => ClipKind::Clip,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub kind: ClipKind,
    pub game: Option<String>,
    pub created_at: i64,
    pub duration_ms: i64,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub size: i64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_tracks: i64,
    pub favorite: bool,
    pub trim_in_ms: Option<i64>,
    pub trim_out_ms: Option<i64>,
    pub project_id: Option<i64>,
    pub probed: bool,
    pub collections: Vec<i64>,
}

#[derive(Debug, Clone)]
pub struct NewClip {
    pub path: String,
    pub name: String,
    pub kind: ClipKind,
    pub game: Option<String>,
    pub created_at: i64,
    pub duration_ms: i64,
    pub width: i64,
    pub height: i64,
    pub fps: f64,
    pub size: i64,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub audio_tracks: i64,
    pub project_id: Option<i64>,
    pub probed: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipSort {
    #[default]
    Newest,
    Oldest,
    Longest,
    Shortest,
    Name,
    Largest,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipFilter {
    pub kinds: Vec<ClipKind>,
    pub search: String,
    pub game: Option<String>,
    pub favorites: bool,
    pub collection: Option<i64>,
    pub sort: ClipSort,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryStats {
    pub total_bytes: i64,
    pub clip_count: i64,
    pub clip_bytes: i64,
    pub recording_count: i64,
    pub recording_bytes: i64,
    pub export_count: i64,
    pub export_bytes: i64,
    pub import_count: i64,
    pub games: Vec<String>,
}

const COLUMNS: &str = "c.id, c.path, c.name, c.kind, c.game, c.created_at, c.duration_ms, c.width, \
     c.height, c.fps, c.size, c.video_codec, c.audio_codec, c.audio_tracks, c.favorite, \
     c.trim_in_ms, c.trim_out_ms, c.project_id, c.probed, \
     (SELECT group_concat(collection_id) FROM collection_clips WHERE clip_id = c.id)";

fn read(row: &Row) -> rusqlite::Result<Clip> {
    let kind: String = row.get(3)?;
    let collections: Option<String> = row.get(19)?;
    Ok(Clip {
        id: row.get(0)?,
        path: row.get(1)?,
        name: row.get(2)?,
        kind: ClipKind::parse(&kind),
        game: row.get(4)?,
        created_at: row.get(5)?,
        duration_ms: row.get(6)?,
        width: row.get(7)?,
        height: row.get(8)?,
        fps: row.get(9)?,
        size: row.get(10)?,
        video_codec: row.get(11)?,
        audio_codec: row.get(12)?,
        audio_tracks: row.get(13)?,
        favorite: row.get(14)?,
        trim_in_ms: row.get(15)?,
        trim_out_ms: row.get(16)?,
        project_id: row.get(17)?,
        probed: row.get(18)?,
        collections: collections
            .map(|s| s.split(',').filter_map(|p| p.parse().ok()).collect())
            .unwrap_or_default(),
    })
}

impl Store {
    pub fn add_clip(&self, c: &NewClip) -> Result<Clip> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO clips(path, name, kind, game, created_at, duration_ms, width, height, fps,
                               size, video_codec, audio_codec, audio_tracks, project_id, probed)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
             ON CONFLICT(path) DO UPDATE SET
                duration_ms = excluded.duration_ms, width = excluded.width,
                height = excluded.height, fps = excluded.fps, size = excluded.size,
                video_codec = excluded.video_codec, audio_codec = excluded.audio_codec,
                audio_tracks = excluded.audio_tracks, probed = excluded.probed",
            params![
                c.path,
                c.name,
                c.kind.as_str(),
                c.game,
                c.created_at,
                c.duration_ms,
                c.width,
                c.height,
                c.fps,
                c.size,
                c.video_codec,
                c.audio_codec,
                c.audio_tracks,
                c.project_id,
                c.probed
            ],
        )?;
        let sql = format!("SELECT {COLUMNS} FROM clips c WHERE c.path = ?1");
        Ok(conn.query_row(&sql, [&c.path], read)?)
    }

    pub fn clip(&self, id: i64) -> Result<Option<Clip>> {
        let sql = format!("SELECT {COLUMNS} FROM clips c WHERE c.id = ?1");
        Ok(self.conn.lock().query_row(&sql, [id], read).optional()?)
    }

    pub fn clip_by_path(&self, path: &str) -> Result<Option<Clip>> {
        let sql = format!("SELECT {COLUMNS} FROM clips c WHERE c.path = ?1 COLLATE NOCASE");
        Ok(self.conn.lock().query_row(&sql, [path], read).optional()?)
    }

    pub fn clips(&self, f: &ClipFilter) -> Result<Vec<Clip>> {
        let mut sql = format!("SELECT {COLUMNS} FROM clips c WHERE 1=1");
        let mut args: Vec<Value> = Vec::new();
        if !f.kinds.is_empty() {
            let marks = vec!["?"; f.kinds.len()].join(",");
            sql += &format!(" AND c.kind IN ({marks})");
            args.extend(f.kinds.iter().map(|k| Value::from(k.as_str().to_string())));
        }
        let search = f.search.trim();
        if !search.is_empty() {
            sql += " AND (c.name LIKE ? ESCAPE '\\' OR c.game LIKE ? ESCAPE '\\')";
            let escaped = search
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_");
            let like = format!("%{escaped}%");
            args.push(Value::from(like.clone()));
            args.push(Value::from(like));
        }
        if let Some(g) = &f.game {
            sql += " AND c.game = ?";
            args.push(Value::from(g.clone()));
        }
        if f.favorites {
            sql += " AND c.favorite = 1";
        }
        if let Some(id) = f.collection {
            sql += " AND EXISTS(SELECT 1 FROM collection_clips cc \
                     WHERE cc.clip_id = c.id AND cc.collection_id = ?)";
            args.push(Value::from(id));
        }
        sql += match f.sort {
            ClipSort::Newest => " ORDER BY c.created_at DESC, c.id DESC",
            ClipSort::Oldest => " ORDER BY c.created_at ASC, c.id ASC",
            ClipSort::Longest => " ORDER BY c.duration_ms DESC, c.id DESC",
            ClipSort::Shortest => " ORDER BY c.duration_ms ASC, c.id DESC",
            ClipSort::Name => " ORDER BY c.name COLLATE NOCASE ASC, c.id DESC",
            ClipSort::Largest => " ORDER BY c.size DESC, c.id DESC",
        };
        if let Some(n) = f.limit {
            sql += " LIMIT ?";
            args.push(Value::from(n));
        }
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), read)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn rename_clip(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("The name cannot be empty.");
        }
        self.conn
            .lock()
            .execute("UPDATE clips SET name = ?2 WHERE id = ?1", params![id, name])?;
        Ok(())
    }

    pub fn set_game(&self, id: i64, game: Option<&str>) -> Result<()> {
        let game = game.map(str::trim).filter(|g| !g.is_empty());
        self.conn
            .lock()
            .execute("UPDATE clips SET game = ?2 WHERE id = ?1", params![id, game])?;
        Ok(())
    }

    pub fn set_favorite(&self, ids: &[i64], favorite: bool) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE clips SET favorite = ?2 WHERE id = ?1",
                params![id, favorite],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_trim(&self, id: i64, trim: Option<(i64, i64)>) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE clips SET trim_in_ms = ?2, trim_out_ms = ?3 WHERE id = ?1",
            params![id, trim.map(|t| t.0), trim.map(|t| t.1)],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_probe(
        &self,
        id: i64,
        duration_ms: i64,
        width: i64,
        height: i64,
        fps: f64,
        size: i64,
        video_codec: Option<&str>,
        audio_codec: Option<&str>,
        audio_tracks: i64,
    ) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE clips SET duration_ms=?2, width=?3, height=?4, fps=?5, size=?6,
                              video_codec=?7, audio_codec=?8, audio_tracks=?9, probed=1
             WHERE id=?1",
            params![
                id,
                duration_ms,
                width,
                height,
                fps,
                size,
                video_codec,
                audio_codec,
                audio_tracks
            ],
        )?;
        Ok(())
    }

    pub fn remove_clips(&self, ids: &[i64]) -> Result<Vec<Clip>> {
        let mut removed = Vec::new();
        for id in ids {
            if let Some(c) = self.clip(*id)? {
                removed.push(c);
            }
        }
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM clips WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn restore_clip(&self, c: &Clip) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO clips(id, path, name, kind, game, created_at, duration_ms, width, height,
                fps, size, video_codec, audio_codec, audio_tracks, favorite, trim_in_ms,
                trim_out_ms, project_id, probed)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            params![
                c.id,
                c.path,
                c.name,
                c.kind.as_str(),
                c.game,
                c.created_at,
                c.duration_ms,
                c.width,
                c.height,
                c.fps,
                c.size,
                c.video_codec,
                c.audio_codec,
                c.audio_tracks,
                c.favorite,
                c.trim_in_ms,
                c.trim_out_ms,
                c.project_id,
                c.probed,
            ],
        )?;
        for id in &c.collections {
            tx.execute(
                "INSERT OR IGNORE INTO collection_clips(collection_id, clip_id)
                 SELECT id, ?2 FROM collections WHERE id = ?1",
                params![id, c.id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn cleanup_candidates(&self, kinds: &[ClipKind], keep_favorites: bool) -> Result<Vec<Clip>> {
        let all = self.clips(&ClipFilter {
            kinds: kinds.to_vec(),
            sort: ClipSort::Oldest,
            ..Default::default()
        })?;
        Ok(all
            .into_iter()
            .filter(|c| !(keep_favorites && c.favorite) && c.collections.is_empty())
            .collect())
    }

    pub fn library_stats(&self) -> Result<LibraryStats> {
        let conn = self.conn.lock();
        let kind = |k: &str| -> Result<(i64, i64)> {
            Ok(conn.query_row(
                "SELECT COUNT(*), COALESCE(SUM(size), 0) FROM clips WHERE kind = ?1",
                [k],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        };
        let (clip_count, clip_bytes) = kind("clip")?;
        let (recording_count, recording_bytes) = kind("recording")?;
        let (export_count, export_bytes) = kind("export")?;
        let (import_count, _) = kind("import")?;
        let mut stmt = conn.prepare(
            "SELECT game FROM clips WHERE game IS NOT NULL GROUP BY game ORDER BY COUNT(*) DESC, game",
        )?;
        let games = stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(LibraryStats {
            total_bytes: clip_bytes + recording_bytes + export_bytes,
            clip_count,
            clip_bytes,
            recording_count,
            recording_bytes,
            export_count,
            export_bytes,
            import_count,
            games,
        })
    }

    pub fn collections(&self) -> Result<Vec<Collection>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT c.id, c.name, (SELECT COUNT(*) FROM collection_clips WHERE collection_id = c.id)
             FROM collections c ORDER BY c.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Collection {
                id: r.get(0)?,
                name: r.get(1)?,
                count: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_collection(&self, name: &str) -> Result<i64> {
        let name = name.trim();
        if name.is_empty() {
            bail!("The name cannot be empty.");
        }
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO collections(name, created_at) VALUES(?1, ?2)",
            params![name, now_ms()],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn rename_collection(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("The name cannot be empty.");
        }
        self.conn.lock().execute(
            "UPDATE collections SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    pub fn delete_collection(&self, id: i64) -> Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM collections WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn set_in_collection(&self, collection: i64, clips: &[i64], present: bool) -> Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for clip in clips {
            if present {
                tx.execute(
                    "INSERT OR IGNORE INTO collection_clips(collection_id, clip_id) VALUES(?1, ?2)",
                    params![collection, clip],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM collection_clips WHERE collection_id = ?1 AND clip_id = ?2",
                    params![collection, clip],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(path: &str, name: &str, game: Option<&str>, at: i64) -> NewClip {
        NewClip {
            path: path.into(),
            name: name.into(),
            kind: ClipKind::Clip,
            game: game.map(Into::into),
            created_at: at,
            duration_ms: at,
            width: 1920,
            height: 1080,
            fps: 60.0,
            size: 100,
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            audio_tracks: 1,
            project_id: None,
            probed: true,
        }
    }

    #[test]
    fn filters_sorts_and_searches() {
        let s = Store::in_memory().unwrap();
        s.add_clip(&clip("a", "Ace on 100% Dust", Some("CS2"), 1)).unwrap();
        s.add_clip(&clip("b", "Boat fail", Some("GTA"), 2)).unwrap();
        let c = s.add_clip(&clip("c", "clutch", Some("CS2"), 3)).unwrap();
        s.set_favorite(&[c.id], true).unwrap();

        let names = |f: ClipFilter| -> Vec<String> {
            s.clips(&f).unwrap().into_iter().map(|c| c.name).collect()
        };
        assert_eq!(
            names(ClipFilter::default()),
            ["clutch", "Boat fail", "Ace on 100% Dust"]
        );
        assert_eq!(
            names(ClipFilter {
                game: Some("CS2".into()),
                sort: ClipSort::Oldest,
                ..Default::default()
            }),
            ["Ace on 100% Dust", "clutch"]
        );
        assert_eq!(
            names(ClipFilter {
                search: "100%".into(),
                ..Default::default()
            }),
            ["Ace on 100% Dust"]
        );
        assert_eq!(
            names(ClipFilter {
                favorites: true,
                ..Default::default()
            }),
            ["clutch"]
        );
    }

    #[test]
    fn collections_follow_their_clips() {
        let s = Store::in_memory().unwrap();
        let a = s.add_clip(&clip("a", "a", None, 1)).unwrap();
        let id = s.create_collection("Montage").unwrap();
        s.set_in_collection(id, &[a.id], true).unwrap();
        assert_eq!(s.clip(a.id).unwrap().unwrap().collections, vec![id]);
        assert!(s
            .cleanup_candidates(&[ClipKind::Clip], true)
            .unwrap()
            .is_empty());
        s.delete_collection(id).unwrap();
        assert!(s.clip(a.id).unwrap().unwrap().collections.is_empty());
    }

    #[test]
    fn adding_the_same_path_keeps_the_entry() {
        let s = Store::in_memory().unwrap();
        let a = s.add_clip(&clip("a", "first", None, 1)).unwrap();
        s.rename_clip(a.id, "renamed").unwrap();
        let again = s.add_clip(&clip("a", "first", None, 1)).unwrap();
        assert_eq!((again.id, again.name.as_str()), (a.id, "renamed"));
    }
}
