use crate::{now_ms, Store};
use anyhow::Result;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: i64,
    pub name: String,
    pub duration_ms: i64,
    pub clip_count: i64,
    pub cover_clip: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[serde(flatten)]
    pub summary: ProjectSummary,
    pub doc: Value,
}

const COLUMNS: &str = "id, name, duration_ms, clip_count, cover_clip, created_at, updated_at";

fn summary(r: &rusqlite::Row) -> rusqlite::Result<ProjectSummary> {
    Ok(ProjectSummary {
        id: r.get(0)?,
        name: r.get(1)?,
        duration_ms: r.get(2)?,
        clip_count: r.get(3)?,
        cover_clip: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

impl Store {
    pub fn projects(&self, limit: i64) -> Result<Vec<ProjectSummary>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(&format!(
            "SELECT {COLUMNS} FROM projects ORDER BY updated_at DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit], summary)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn project(&self, id: i64) -> Result<Option<Project>> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                &format!("SELECT {COLUMNS}, doc FROM projects WHERE id = ?1"),
                [id],
                |r| Ok((summary(r)?, r.get::<_, String>(7)?)),
            )
            .optional()?;
        Ok(match row {
            Some((summary, doc)) => Some(Project {
                summary,
                doc: serde_json::from_str(&doc)?,
            }),
            None => None,
        })
    }

    pub fn create_project(&self, name: &str, doc: &Value) -> Result<i64> {
        let now = now_ms();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO projects(name, doc, created_at, updated_at) VALUES(?1, ?2, ?3, ?3)",
            params![name, doc.to_string(), now],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn save_project(
        &self,
        id: i64,
        doc: &Value,
        duration_ms: i64,
        clip_count: i64,
        cover_clip: Option<i64>,
    ) -> Result<()> {
        self.conn.lock().execute(
            "UPDATE projects SET doc=?2, duration_ms=?3, clip_count=?4, cover_clip=?5, updated_at=?6
             WHERE id=?1",
            params![
                id,
                doc.to_string(),
                duration_ms,
                clip_count,
                cover_clip,
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!("The name cannot be empty.");
        }
        self.conn.lock().execute(
            "UPDATE projects SET name = ?2 WHERE id = ?1",
            params![id, name],
        )?;
        Ok(())
    }

    pub fn delete_project(&self, id: i64) -> Result<()> {
        self.conn
            .lock()
            .execute("DELETE FROM projects WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::Store;
    use serde_json::json;

    #[test]
    fn projects_round_trip() {
        let s = Store::in_memory().unwrap();
        let id = s.create_project("Montage", &json!({"clips": []})).unwrap();
        let doc = json!({"clips": [{"in": 1.5}]});
        s.save_project(id, &doc, 4000, 1, Some(7)).unwrap();
        let p = s.project(id).unwrap().unwrap();
        assert_eq!(p.doc, doc);
        assert_eq!(p.summary.duration_ms, 4000);
        s.delete_project(id).unwrap();
        assert!(s.project(id).unwrap().is_none());
    }
}
