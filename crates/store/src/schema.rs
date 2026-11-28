use anyhow::Result;
use rusqlite::Connection;

const MIGRATIONS: &[&str] = &[r#"
CREATE TABLE kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE clips (
    id           INTEGER PRIMARY KEY,
    path         TEXT NOT NULL UNIQUE,
    name         TEXT NOT NULL,
    kind         TEXT NOT NULL,
    game         TEXT,
    created_at   INTEGER NOT NULL,
    duration_ms  INTEGER NOT NULL DEFAULT 0,
    width        INTEGER NOT NULL DEFAULT 0,
    height       INTEGER NOT NULL DEFAULT 0,
    fps          REAL NOT NULL DEFAULT 0,
    size         INTEGER NOT NULL DEFAULT 0,
    video_codec  TEXT,
    audio_codec  TEXT,
    audio_tracks INTEGER NOT NULL DEFAULT 0,
    favorite     INTEGER NOT NULL DEFAULT 0,
    trim_in_ms   INTEGER,
    trim_out_ms  INTEGER,
    project_id   INTEGER,
    probed       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX clips_created ON clips(created_at DESC);
CREATE INDEX clips_kind ON clips(kind);

CREATE TABLE collections (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE TABLE collection_clips (
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    clip_id       INTEGER NOT NULL REFERENCES clips(id) ON DELETE CASCADE,
    PRIMARY KEY (collection_id, clip_id)
);
CREATE INDEX collection_clips_clip ON collection_clips(clip_id);

CREATE TABLE projects (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    doc         TEXT NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    clip_count  INTEGER NOT NULL DEFAULT 0,
    cover_clip  INTEGER,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX projects_updated ON projects(updated_at DESC);
"#];

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
