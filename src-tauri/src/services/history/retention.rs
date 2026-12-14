//! The active Note cache and FTS rows move in and out of Trash together.
//! Manual Keep and a Domain link are independent reasons to keep a Note.
use super::*;
use serde::Deserialize;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub holding_days: u32,
    pub trash_days: u32,
    pub enabled: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lifecycle {
    pub id: String,
    pub title: String,
    pub manual_keep: bool,
    pub linked: bool,
    pub trashed_at: Option<i64>,
    pub unkept_since: i64,
}
#[derive(Serialize)]
pub struct Library {
    pub notes: Vec<Lifecycle>,
    pub policy: Policy,
}

const UNKEPT: &str = "manual_keep=0 AND NOT EXISTS(SELECT 1 FROM domain_decisions d WHERE d.note_id=note_lifecycle.note_id AND d.decision='linked')";
const EXPIRED: &str = "trashed_at <= unixepoch() - (SELECT trash_days FROM retention_policy)*86400";

impl HistoryService {
    pub fn library(&self) -> Result<Library> {
        self.read_store(|conn| {
            let policy = conn.query_row("SELECT holding_days,trash_days,enabled FROM retention_policy", [], |r| Ok(Policy { holding_days: r.get(0)?, trash_days: r.get(1)?, enabled: r.get(2)? }))?;
            let mut stmt = conn.prepare(
                "SELECT n.id,json_extract(n.record,'$.title'),l.manual_keep,
                EXISTS(SELECT 1 FROM domain_decisions d WHERE d.note_id=n.id AND d.decision='linked'),l.trashed_at,l.unkept_since
                FROM notes n JOIN note_lifecycle l ON l.note_id=n.id ORDER BY n.created_at DESC,n.id",
            )?;
            let notes = stmt
                .query_map([], |r| {
                    Ok(Lifecycle {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        manual_keep: r.get(2)?,
                        linked: r.get(3)?,
                        trashed_at: r.get(4)?,
                        unkept_since: r.get(5)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            Ok(Library { notes, policy })
        })
    }
    pub fn configure_retention(&self, policy: Policy) -> Result<()> {
        anyhow::ensure!(
            policy.holding_days > 0 && policy.trash_days > 0,
            "Enter a positive day count"
        );
        self.read_store(|conn| {
            let tx = conn.unchecked_transaction()?;
            if policy.enabled {
                tx.execute("UPDATE note_lifecycle SET unkept_since=unixepoch() WHERE trashed_at IS NULL AND (SELECT enabled FROM retention_policy)=0", [])?;
            }
            tx.execute("UPDATE retention_policy SET holding_days=?1,trash_days=?2,enabled=?3", params![policy.holding_days, policy.trash_days, policy.enabled])?;
            tx.commit()?;
            Ok(())
        })
    }
    pub fn set_manual_keep(&self, ids: &[String], keep: bool) -> Result<()> {
        self.read_store(|conn| {
            let tx = conn.unchecked_transaction()?;
            for id in ids {
                tx.execute("UPDATE note_lifecycle SET manual_keep=?1,unkept_since=unixepoch() WHERE note_id=?2 AND manual_keep<>?1 AND trashed_at IS NULL", params![keep, id])?;
            }
            tx.commit()?;
            Ok(())
        })
    }
    pub fn trash(&self, id: &str) -> Result<()> {
        self.move_to_trash(Some(id))
    }
    pub fn sweep_to_trash(&self) -> Result<()> {
        self.move_to_trash(None)
    }
    fn move_to_trash(&self, id: Option<&str>) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, "")?;
        let tx = connection(&inner)?.unchecked_transaction()?;
        let ids = if let Some(id) = id {
            vec![id.to_owned()]
        } else {
            let mut stmt = tx.prepare(&format!("SELECT note_id FROM note_lifecycle WHERE trashed_at IS NULL AND {UNKEPT} AND (SELECT enabled FROM retention_policy)=1 AND unkept_since<=unixepoch()-(SELECT holding_days FROM retention_policy)*86400"))?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for id in &ids {
            tx.execute("UPDATE note_lifecycle SET trashed_at=unixepoch() WHERE note_id=?1 AND trashed_at IS NULL", [id])?;
            if let Some(key) = tx
                .query_row("SELECT key FROM notes WHERE id=?1", [id], |r| r.get(0))
                .optional()?
            {
                note_search::unindex_note(&tx, key)?;
            }
        }
        tx.commit()?;
        for id in &ids {
            inner.records.remove(id);
        }
        drop(inner);
        for id in ids {
            self.publish(StoreEvent::Deleted(id));
        }
        Ok(())
    }
    pub fn restore(&self, id: &str) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, "")?;
        let tx = connection(&inner)?.unchecked_transaction()?;
        if tx.execute("UPDATE note_lifecycle SET trashed_at=NULL,unkept_since=unixepoch() WHERE note_id=?1 AND trashed_at IS NOT NULL", [id])? == 0 {
            return Ok(());
        }
        let (key, raw): (i64, String) =
            tx.query_row("SELECT key,record FROM notes WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let record = serde_json::from_str(&raw)?;
        note_search::reindex_note(&tx, key, &record)?;
        tx.commit()?;
        inner.records.insert(id.to_owned(), record);
        drop(inner);
        self.publish(StoreEvent::Created(id.to_owned()));
        Ok(())
    }
    pub fn expired_trash(&self) -> Result<Vec<String>> {
        self.read_store(|conn| {
            let mut stmt = conn.prepare(&format!(
                "SELECT note_id FROM note_lifecycle WHERE {EXPIRED}"
            ))?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }
    pub(super) fn expired_record(conn: &Connection, id: &str) -> Result<Option<HistoryRecord>> {
        let raw: Option<String> = conn.query_row(&format!("SELECT n.record FROM notes n JOIN note_lifecycle l ON n.id=l.note_id WHERE n.id=?1 AND {EXPIRED}"), [id], |r| r.get(0)).optional()?;
        Ok(raw.map(|s| serde_json::from_str(&s)).transpose()?)
    }
}
