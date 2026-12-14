pub mod retention;
use crate::services::legacy_notes;
use crate::services::note_search::{self, NoteSearchHit};
use crate::types::{HistoryListItem, HistoryRecord};
use anyhow::{anyhow, bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::thread::JoinHandle;

pub const NOTES_DB_FILE: &str = "notes.sqlite";
/// Must match `identifier` in `tauri.conf.json`: the CLI resolves the app data folder without Tauri.
const APP_IDENTIFIER: &str = "com.benjamin.scribefloat-v8";
const SCHEMA_VERSION: i64 = 3;
/// Notes per import transaction; the store lock is released between batches.
const IMPORT_BATCH: usize = 100;

/// Published by the store. The only "a Note changed" signal: anything that reacts to Note
/// writes or the legacy import subscribes here instead of being called from write sites.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreEvent {
    Created(String),
    Updated(String),
    Deleted(String),
    Import(ImportStatus),
}

/// Progress of the one-time import of a save folder's pre-SQLite notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum ImportStatus {
    Running {
        folder: String,
        done: usize,
        total: usize,
    },
    Done {
        folder: String,
        imported: usize,
    },
    Failed {
        folder: String,
        error: String,
    },
}

type StoreListener = Box<dyn Fn(&StoreEvent) + Send + Sync>;

/// Owns the canonical Note store: `notes.sqlite` in the app data folder (ADR-0018).
///
/// Every write lands in SQLite first, then in an in-memory cache that serves reads.
/// `save_folder` arguments name the folder whose pre-SQLite `history.jsonl` is imported once,
/// on a background thread; Notes themselves do not belong to a save folder.
pub struct HistoryService {
    self_ref: Weak<HistoryService>,
    db_path: OnceLock<PathBuf>,
    inner: Mutex<HistoryInner>,
    listeners: RwLock<Vec<StoreListener>>,
    legacy_import: AtomicBool,
    import_status: Mutex<Option<ImportStatus>>,
    import_threads: Mutex<Vec<JoinHandle<()>>>,
}

#[derive(Default)]
struct HistoryInner {
    conn: Option<Connection>,
    records: HashMap<String, HistoryRecord>,
    /// Save folders whose legacy import was started in this process.
    checked_folders: HashSet<String>,
}

/// `{OS app data}/{identifier}`, the folder Tauri's `app_data_dir` resolves.
pub fn default_app_data_dir() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library").join("Application Support")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".local").join("share")))?
    };
    Some(base.join(APP_IDENTIFIER))
}

pub fn default_database_path() -> Option<PathBuf> {
    default_app_data_dir().map(|dir| dir.join(NOTES_DB_FILE))
}

impl HistoryService {
    /// A store with no database yet; call [`set_database_path`](Self::set_database_path)
    /// before first use.
    pub fn new() -> Arc<Self> {
        Arc::new_cyclic(|self_ref| Self {
            self_ref: self_ref.clone(),
            db_path: OnceLock::new(),
            inner: Mutex::new(HistoryInner::default()),
            listeners: RwLock::new(Vec::new()),
            legacy_import: AtomicBool::new(true),
            import_status: Mutex::new(None),
            import_threads: Mutex::new(Vec::new()),
        })
    }

    pub fn subscribe(&self, listener: impl Fn(&StoreEvent) + Send + Sync + 'static) {
        self.listeners.write().unwrap().push(Box::new(listener));
    }

    /// Call with the store lock released, so listeners may read the store.
    fn publish(&self, event: StoreEvent) {
        for listener in self.listeners.read().unwrap().iter() {
            listener(&event);
        }
    }

    /// Never import legacy files (the CLI reads the store; only the app migrates).
    pub fn disable_legacy_import(&self) {
        self.legacy_import.store(false, Ordering::SeqCst);
    }

    /// The latest import status in this process, if an import has run.
    pub fn import_status(&self) -> Option<ImportStatus> {
        self.import_status.lock().unwrap().clone()
    }

    /// Start the legacy import for `save_folder` again after a failure.
    pub fn retry_import(&self, save_folder: &str) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.checked_folders.remove(save_folder);
        self.ensure_loaded(&mut inner, save_folder)
    }

    /// Block until every import started so far has finished.
    pub fn wait_for_imports(&self) {
        let handles: Vec<_> = self.import_threads.lock().unwrap().drain(..).collect();
        for handle in handles {
            let _ = handle.join();
        }
    }

    fn set_import_status(&self, status: ImportStatus) {
        *self.import_status.lock().unwrap() = Some(status.clone());
        self.publish(StoreEvent::Import(status));
    }

    pub fn with_database(path: impl Into<PathBuf>) -> Arc<Self> {
        let svc = Self::new();
        let _ = svc.db_path.set(path.into());
        svc
    }

    pub fn set_database_path(&self, path: PathBuf) -> Result<()> {
        if let Some(existing) = self.db_path.get() {
            if *existing != path {
                bail!("note store already uses {}", existing.display());
            }
            return Ok(());
        }
        let _ = self.db_path.set(path);
        Ok(())
    }

    fn ensure_loaded(&self, inner: &mut HistoryInner, save_folder: &str) -> Result<()> {
        if inner.conn.is_none() {
            let path = self
                .db_path
                .get()
                .ok_or_else(|| anyhow!("note store has no database path"))?;
            let conn = open_database(path)?;
            inner.records = load_all(&conn)?;
            inner.conn = Some(conn);
        }
        if !save_folder.is_empty()
            && self.legacy_import.load(Ordering::SeqCst)
            && inner.checked_folders.insert(save_folder.to_string())
        {
            let Some(svc) = self.self_ref.upgrade() else {
                return Ok(());
            };
            let folder = save_folder.to_string();
            let handle = std::thread::Builder::new()
                .name("legacy-note-import".into())
                .spawn(move || svc.run_import(&folder))
                .context("start legacy note import")?;
            self.import_threads.lock().unwrap().push(handle);
        }
        Ok(())
    }

    pub(crate) fn read_store<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, "")?;
        f(connection(&inner)?)
    }

    fn run_import(&self, save_folder: &str) {
        match self.import_folder(save_folder) {
            Ok(None) => {}
            Ok(Some(imported)) => self.set_import_status(ImportStatus::Done {
                folder: save_folder.to_string(),
                imported,
            }),
            // Not recorded as imported, so the next launch (or a retry) tries again.
            Err(e) => {
                tracing::warn!(save_folder, error = %e, "legacy note import failed");
                self.set_import_status(ImportStatus::Failed {
                    folder: save_folder.to_string(),
                    error: format!("{e:#}"),
                });
            }
        }
    }

    /// One-way import of a folder's `history.jsonl` + sidecars, in batches so reads and
    /// writes keep flowing. Notes already in the store win. `None` when there was nothing to do.
    fn import_folder(&self, save_folder: &str) -> Result<Option<usize>> {
        {
            let inner = self.inner.lock().unwrap();
            if folder_imported(connection(&inner)?, save_folder)? {
                return Ok(None);
            }
        }
        let Some(records) = legacy_notes::read_records(save_folder)? else {
            return Ok(None);
        };
        let total = records.len();
        let running = |done| ImportStatus::Running {
            folder: save_folder.to_string(),
            done,
            total,
        };
        self.set_import_status(running(0));
        let mut imported = 0;
        let mut done = 0;
        for batch in records.chunks(IMPORT_BATCH) {
            {
                let mut inner = self.inner.lock().unwrap();
                let conn = connection(&inner)?;
                let tx = conn.unchecked_transaction()?;
                let mut added = Vec::new();
                for record in batch {
                    if write_note(&tx, record, false)? {
                        added.push(record.clone());
                    }
                }
                tx.commit().context("commit legacy note import batch")?;
                imported += added.len();
                for record in added {
                    inner.records.insert(record.id.clone(), record);
                }
            }
            done += batch.len();
            self.set_import_status(running(done));
        }
        {
            let inner = self.inner.lock().unwrap();
            connection(&inner)?.execute(
                "INSERT INTO legacy_imports (save_folder, imported_at, note_count) VALUES (?1, ?2, ?3)",
                params![save_folder, chrono::Utc::now().to_rfc3339(), imported as i64],
            )?;
        }
        tracing::info!(save_folder, count = imported, "imported legacy notes");
        Ok(Some(imported))
    }

    /// Apply `edit` to one Note and persist it. `Ok(None)` when the id is unknown.
    fn modify(
        &self,
        save_folder: &str,
        id: &str,
        edit: impl FnOnce(&mut HistoryRecord) -> Result<()>,
    ) -> Result<Option<HistoryRecord>> {
        let updated = {
            let mut inner = self.inner.lock().unwrap();
            self.ensure_loaded(&mut inner, save_folder)?;
            let Some(current) = inner.records.get(id) else {
                return Ok(None);
            };
            let mut updated = current.clone();
            edit(&mut updated)?;
            put(connection(&inner)?, &updated)?;
            inner.records.insert(updated.id.clone(), updated.clone());
            updated
        };
        self.publish(StoreEvent::Updated(updated.id.clone()));
        Ok(Some(updated))
    }

    /// Store a new Note. Returns its id.
    pub fn append(&self, save_folder: &str, record: HistoryRecord) -> Result<String> {
        let id = record.id.clone();
        {
            let mut inner = self.inner.lock().unwrap();
            self.ensure_loaded(&mut inner, save_folder)?;
            put(connection(&inner)?, &record)?;
            inner.records.insert(id.clone(), record);
        }
        self.publish(StoreEvent::Created(id.clone()));
        Ok(id)
    }

    /// Notes matching `query` (words, `"phrases"`, trailing prefix), best first.
    pub fn search(
        &self,
        save_folder: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<NoteSearchHit>> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, save_folder)?;
        note_search::search(connection(&inner)?, &inner.records, query, limit)
    }

    pub fn set_markdown_path(&self, save_folder: &str, id: &str, md_path: &str) -> Result<()> {
        self.modify(save_folder, id, |record| {
            record.markdown_path = Some(md_path.to_string());
            Ok(())
        })?;
        Ok(())
    }

    /// Rename a speaker label across one note and persist the rewritten record.
    /// Errors when the note is unknown or nothing carried `from_label`.
    pub fn relabel_speaker(
        &self,
        save_folder: &str,
        id: &str,
        from_label: &str,
        to_label: &str,
    ) -> Result<HistoryRecord> {
        self.modify(save_folder, id, |record| {
            if relabel_speaker_blocks(record, from_label, to_label) == 0 {
                bail!("note `{id}` has no speaker labeled `{from_label}`");
            }
            Ok(())
        })?
        .ok_or_else(|| anyhow!("note `{id}` not found"))
    }

    /// Rename a single speaker turn by block index and persist the rewritten record.
    /// Errors when the note is unknown or the index is out of range.
    pub fn relabel_speaker_block(
        &self,
        save_folder: &str,
        id: &str,
        block_index: usize,
        to_label: &str,
    ) -> Result<HistoryRecord> {
        self.modify(save_folder, id, |record| {
            relabel_speaker_block_at(record, block_index, to_label)
        })?
        .ok_or_else(|| anyhow!("note `{id}` not found"))
    }

    /// Replace the written body (raw markdown). Unknown ids are ignored.
    pub fn update_written_content(&self, save_folder: &str, id: &str, content: &str) -> Result<()> {
        self.modify(save_folder, id, |record| {
            record.written_content = Some(content.to_string());
            record.word_count = content.split_whitespace().count();
            Ok(())
        })?;
        Ok(())
    }

    /// Replace the display title. Unknown ids are ignored.
    pub fn update_title(&self, save_folder: &str, id: &str, title: &str) -> Result<()> {
        self.modify(save_folder, id, |record| {
            record.title = title.to_string();
            Ok(())
        })?;
        Ok(())
    }

    /// Replace the tag set: trimmed, blanks dropped, duplicates removed, order kept.
    pub fn update_tags(&self, save_folder: &str, id: &str, tags: Vec<String>) -> Result<()> {
        let mut seen = HashSet::new();
        let tags: Vec<String> = tags
            .into_iter()
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty() && seen.insert(tag.to_lowercase()))
            .collect();
        self.modify(save_folder, id, |record| {
            record.tags = tags;
            Ok(())
        })?
        .ok_or_else(|| anyhow!("note `{id}` not found"))?;
        Ok(())
    }

    /// Attach a transcription pass to an existing note. Timeline shifting, duration, and word
    /// count are owned by `HistoryRecord::attach_transcript`; this method only persists the result.
    pub fn attach_transcript(
        &self,
        save_folder: &str,
        id: &str,
        attachment: crate::types::TranscriptAttachment,
    ) -> Result<()> {
        self.modify(save_folder, id, |record| {
            record.attach_transcript(attachment);
            Ok(())
        })?;
        Ok(())
    }

    /// Delete a Note and scrub it from any imported legacy files. Returns the Note as it was
    /// (so the caller can remove its audio and exports), or `None` if the id is unknown.
    pub fn delete(&self, save_folder: &str, id: &str) -> Result<Option<HistoryRecord>> {
        self.remove_record(save_folder, id, false)
    }
    pub fn purge_expired(&self, save_folder: &str, id: &str) -> Result<Option<HistoryRecord>> {
        self.remove_record(save_folder, id, true)
    }
    fn remove_record(
        &self,
        save_folder: &str,
        id: &str,
        expired_only: bool,
    ) -> Result<Option<HistoryRecord>> {
        let removed = {
            let mut inner = self.inner.lock().unwrap();
            self.ensure_loaded(&mut inner, save_folder)?;

            let conn = connection(&inner)?;
            let tx = conn.unchecked_transaction()?;
            let removed = if expired_only {
                Self::expired_record(&tx, id)?
            } else {
                inner.records.get(id).cloned()
            };
            if removed.is_none() {
                return Ok(None);
            }
            let key: Option<i64> = tx
                .query_row("SELECT key FROM notes WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .optional()?;
            if let Some(key) = key {
                note_search::unindex_note(&tx, key)?;
            }
            tx.execute("DELETE FROM notes WHERE id = ?1", [id])
                .context("delete note")?;
            tx.commit().context("commit note delete")?;
            for folder in imported_folders(conn)? {
                if let Err(e) = legacy_notes::scrub_note(&folder, id) {
                    tracing::warn!(folder, error = %e, "failed to scrub deleted note from legacy files");
                }
            }
            inner.records.remove(id);
            removed
        };
        self.publish(StoreEvent::Deleted(id.to_string()));
        Ok(removed)
    }

    /// All Notes, newest-first by `created_at`.
    /// Prefer [`list_summaries`](Self::list_summaries) for the Notes list; this clones segments.
    pub fn list(&self, save_folder: &str) -> Result<Vec<HistoryRecord>> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, save_folder)?;
        Ok(newest_first(inner.records.values()).cloned().collect())
    }

    /// Lightweight list projection for the Notes list — no segment payload.
    pub fn list_summaries(&self, save_folder: &str) -> Result<Vec<HistoryListItem>> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, save_folder)?;
        Ok(newest_first(inner.records.values())
            .map(HistoryRecord::to_list_item)
            .collect())
    }

    pub fn get(&self, save_folder: &str, id: &str) -> Result<Option<HistoryRecord>> {
        let mut inner = self.inner.lock().unwrap();
        self.ensure_loaded(&mut inner, save_folder)?;
        Ok(inner.records.get(id).cloned())
    }
}

fn newest_first<'a>(
    records: impl Iterator<Item = &'a HistoryRecord>,
) -> impl Iterator<Item = &'a HistoryRecord> {
    let mut sorted: Vec<&HistoryRecord> = records.collect();
    sorted.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    sorted.into_iter()
}

fn connection(inner: &HistoryInner) -> Result<&Connection> {
    inner
        .conn
        .as_ref()
        .ok_or_else(|| anyhow!("note store is not open"))
}

fn open_database(path: &Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("create note store directory")?;
    }
    let conn =
        Connection::open(path).with_context(|| format!("open note store {}", path.display()))?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(conn, rusqlite::TransactionBehavior::Immediate)?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        bail!("notes.sqlite schema {version} is newer than this app supports ({SCHEMA_VERSION})");
    }
    if version < 1 {
        tx.execute_batch(
            "CREATE TABLE notes (
                 id TEXT PRIMARY KEY NOT NULL,
                 record TEXT NOT NULL CHECK (json_valid(record)),
                 kind TEXT GENERATED ALWAYS AS (json_extract(record, '$.kind')) VIRTUAL,
                 created_at TEXT GENERATED ALWAYS AS (json_extract(record, '$.created_at')) VIRTUAL
             );
             CREATE INDEX notes_created_at ON notes (created_at);
             CREATE TABLE legacy_imports (
                 save_folder TEXT PRIMARY KEY NOT NULL,
                 imported_at TEXT NOT NULL,
                 note_count INTEGER NOT NULL
             );
             PRAGMA user_version = 1;",
        )
        .context("create note store schema")?;
    }
    if version < 2 {
        // An INTEGER PRIMARY KEY gives each Note a stable integer key (plain rowids may be
        // renumbered by VACUUM); search index rowids are derived from it.
        tx.execute_batch(&format!(
            "CREATE TABLE notes_v2 (
                 key INTEGER PRIMARY KEY,
                 id TEXT NOT NULL UNIQUE,
                 record TEXT NOT NULL CHECK (json_valid(record)),
                 kind TEXT GENERATED ALWAYS AS (json_extract(record, '$.kind')) VIRTUAL,
                 created_at TEXT GENERATED ALWAYS AS (json_extract(record, '$.created_at')) VIRTUAL
             );
             INSERT INTO notes_v2 (id, record) SELECT id, record FROM notes;
             DROP TABLE notes;
             ALTER TABLE notes_v2 RENAME TO notes;
             CREATE INDEX notes_created_at ON notes (created_at);
             {};",
            note_search::CREATE_TABLE_SQL
        ))
        .context("add search index to note store")?;
        {
            let mut stmt = tx.prepare("SELECT key, record FROM notes")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (key, json) = row?;
                if let Ok(record) = serde_json::from_str::<HistoryRecord>(&json) {
                    note_search::reindex_note(&tx, key, &record)?;
                }
            }
        }
        tx.pragma_update(None, "user_version", 2)?;
    }
    if version < 3 {
        tx.execute_batch(include_str!("domains/schema.sql"))?;
        tx.pragma_update(None, "user_version", 3)?;
        if version == 0 {
            tx.execute("UPDATE retention_policy SET enabled=1", [])?;
        }
    }
    tx.commit().context("commit Note store migration")
}

fn load_all(conn: &Connection) -> Result<HashMap<String, HistoryRecord>> {
    let mut stmt = conn.prepare("SELECT n.id,n.record FROM notes n JOIN note_lifecycle l ON l.note_id=n.id WHERE l.trashed_at IS NULL")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut records = HashMap::new();
    for row in rows {
        let (id, json) = row?;
        match serde_json::from_str::<HistoryRecord>(&json) {
            Ok(record) => {
                records.insert(id, record);
            }
            Err(e) => tracing::warn!(id, error = %e, "skipping unreadable note row"),
        }
    }
    Ok(records)
}

/// Write a Note and its search rows. With `overwrite = false` an existing Note is kept and
/// `Ok(false)` returned. Callers own the transaction.
fn write_note(conn: &Connection, record: &HistoryRecord, overwrite: bool) -> Result<bool> {
    let json = serde_json::to_string(record).context("serialize note")?;
    let sql = if overwrite {
        "INSERT INTO notes (id, record) VALUES (?1, ?2)
         ON CONFLICT (id) DO UPDATE SET record = excluded.record RETURNING key"
    } else {
        "INSERT INTO notes (id, record) VALUES (?1, ?2)
         ON CONFLICT (id) DO NOTHING RETURNING key"
    };
    let key: Option<i64> = conn
        .query_row(sql, params![record.id, json], |row| row.get(0))
        .optional()
        .context("write note")?;
    let Some(key) = key else {
        return Ok(false);
    };
    note_search::reindex_note(conn, key, record)?;
    Ok(true)
}

fn put(conn: &Connection, record: &HistoryRecord) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    write_note(&tx, record, true)?;
    tx.commit().context("commit note write")?;
    Ok(())
}

fn imported_folders(conn: &Connection) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT save_folder FROM legacy_imports")?;
    let folders = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(folders)
}

fn folder_imported(conn: &Connection, save_folder: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM legacy_imports WHERE save_folder = ?1",
            [save_folder],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Rename a speaker across one note: every `speaker_blocks` entry labeled
/// `from` takes `to`, and legacy chunk/session-speaker labels follow so old
/// chunk-tier notes stay self-consistent. Returns how many entries changed.
pub fn relabel_speaker_blocks(record: &mut HistoryRecord, from: &str, to: &str) -> usize {
    let mut changed = 0;
    for label in record
        .speaker_blocks
        .iter_mut()
        .map(|b| &mut b.label)
        .chain(record.speaker_chunks.iter_mut().map(|c| &mut c.label))
        .chain(record.session_speakers.iter_mut().map(|s| &mut s.label))
    {
        if label == from {
            *label = to.to_string();
            changed += 1;
        }
    }
    changed
}

/// Rename a single `speaker_blocks` turn by its index, leaving every other
/// block (including other blocks sharing the same label) untouched. When the
/// block links a legacy `chunk_id`, that one chunk's label follows too — but
/// no other chunk or `session_speakers` entry cascades, unlike
/// [`relabel_speaker_blocks`]'s rename-all.
pub fn relabel_speaker_block_at(
    record: &mut HistoryRecord,
    block_index: usize,
    to: &str,
) -> Result<()> {
    let block = record
        .speaker_blocks
        .get_mut(block_index)
        .ok_or_else(|| anyhow!("block index {block_index} out of range"))?;
    block.label = to.to_string();
    if let Some(chunk_id) = block.chunk_id.clone() {
        if let Some(chunk) = record.speaker_chunks.iter_mut().find(|c| c.id == chunk_id) {
            chunk.label = to.to_string();
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn test_store(folder: &str) -> Arc<HistoryService> {
    HistoryService::with_database(PathBuf::from(folder).join(NOTES_DB_FILE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::note_sidecar;
    use crate::types::{HistoryKind, Segment};

    fn temp_folder() -> String {
        let dir =
            std::env::temp_dir().join(format!("scribefloat-history-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir.to_string_lossy().to_string()
    }

    fn record(text: &str) -> HistoryRecord {
        let segs = vec![Segment {
            start_ms: 0,
            end_ms: 1_000,
            text: text.to_string(),
            source: None,
            speaker: None,
        }];
        HistoryRecord::from_dictate(&segs, text, "tiny".to_string())
    }

    /// A store over `db_folder` whose import of `save_folder` has finished.
    fn imported_store(db_folder: &str, save_folder: &str) -> Arc<HistoryService> {
        let svc = test_store(db_folder);
        svc.list(save_folder).unwrap();
        svc.wait_for_imports();
        svc
    }

    fn write_legacy_log(folder: &str, records: &[&HistoryRecord]) {
        let body: String = records
            .iter()
            .map(|r| serde_json::to_string(r).unwrap() + "\n")
            .collect();
        std::fs::write(legacy_notes::history_path(folder), body).unwrap();
    }

    #[test]
    fn unopened_store_errors_instead_of_guessing_a_path() {
        let svc = HistoryService::new();
        assert!(svc.list("").is_err());
    }

    #[test]
    fn set_database_path_rejects_a_second_location() {
        let svc = HistoryService::new();
        svc.set_database_path("/tmp/a.sqlite".into()).unwrap();
        svc.set_database_path("/tmp/a.sqlite".into()).unwrap();
        assert!(svc.set_database_path("/tmp/b.sqlite".into()).is_err());
    }

    #[test]
    fn list_summaries_matches_list_ids_without_cloning_segments_in_api() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("short");
        rec.segments = (0..200)
            .map(|i| Segment {
                start_ms: i * 1000,
                end_ms: (i + 1) * 1000,
                text: format!("word{i} "),
                source: None,
                speaker: None,
            })
            .collect();
        rec.word_count = 200;
        let id = svc.append(&folder, rec).expect("append");
        let summaries = svc.list_summaries(&folder).expect("summaries");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].id, id);
        assert_eq!(summaries[0].word_count, 200);
        let full = svc.list(&folder).expect("list");
        assert_eq!(full[0].segments.len(), 200);
    }

    #[test]
    fn append_then_list_roundtrip() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let id = svc.append(&folder, record("hello")).expect("append");
        let list = svc.list(&folder).expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id);

        let list2 = test_store(&folder).list(&folder).expect("list2");
        assert_eq!(list2.len(), 1);
        assert_eq!(list2[0].id, id);
    }

    #[test]
    fn append_does_not_write_history_jsonl() {
        let folder = temp_folder();
        test_store(&folder)
            .append(&folder, record("hello"))
            .unwrap();
        assert!(!legacy_notes::history_path(&folder).exists());
    }

    #[test]
    fn list_is_newest_first() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut a = record("first");
        a.created_at = "2026-01-01T00:00:00Z".to_string();
        let mut b = record("second");
        b.created_at = "2026-02-01T00:00:00Z".to_string();
        svc.append(&folder, a).unwrap();
        svc.append(&folder, b).unwrap();
        let list = svc.list(&folder).unwrap();
        assert_eq!(list[0].created_at, "2026-02-01T00:00:00Z");
    }

    #[test]
    fn set_markdown_path_persists() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let id = svc.append(&folder, record("note")).unwrap();
        svc.set_markdown_path(&folder, &id, "/save/note.md")
            .unwrap();

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(got.markdown_path.as_deref(), Some("/save/note.md"));
    }

    #[test]
    fn generated_columns_follow_the_record() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("hello");
        rec.created_at = "2026-03-04T05:06:07Z".into();
        let id = svc.append(&folder, rec).unwrap();
        let conn = Connection::open(PathBuf::from(&folder).join(NOTES_DB_FILE)).unwrap();
        let (kind, created): (String, String) = conn
            .query_row(
                "SELECT kind, created_at FROM notes WHERE id = ?1",
                [&id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(kind, "dictate");
        assert_eq!(created, "2026-03-04T05:06:07Z");
    }

    fn block(label: &str, start: u64, end: u64, text: &str) -> crate::types::SpeakerBlock {
        crate::types::SpeakerBlock {
            label: label.into(),
            start_ms: Some(start),
            end_ms: Some(end),
            text: text.into(),
            chunk_id: None,
        }
    }

    #[test]
    fn relabel_speaker_blocks_renames_all_matches_and_legacy_labels() {
        let mut rec = record("hello");
        rec.speaker_blocks = vec![
            block("Speaker 1", 0, 1_000, "one"),
            block("Speaker 2", 1_000, 2_000, "two"),
            block("Speaker 1", 2_000, 3_000, "three"),
        ];
        rec.speaker_chunks = vec![crate::types::SpeakerChunk {
            id: "chunk-0001".into(),
            start_ms: 0,
            end_ms: 1_000,
            label: "Speaker 1".into(),
            corrections: Vec::new(),
        }];
        rec.session_speakers = vec![crate::types::SessionSpeaker {
            session_speaker_id: "speaker-1".into(),
            label: "Speaker 1".into(),
            start_ms: 0,
            end_ms: 1_000,
            duration_ms: 1_000,
        }];

        let changed = relabel_speaker_blocks(&mut rec, "Speaker 1", "Ben");

        assert_eq!(changed, 4);
        assert_eq!(rec.speaker_blocks[0].label, "Ben");
        assert_eq!(rec.speaker_blocks[1].label, "Speaker 2");
        assert_eq!(rec.speaker_blocks[2].label, "Ben");
        assert_eq!(rec.speaker_chunks[0].label, "Ben");
        assert_eq!(rec.session_speakers[0].label, "Ben");
    }

    #[test]
    fn relabel_speaker_blocks_returns_zero_when_nothing_matches() {
        let mut rec = record("hello");
        rec.speaker_blocks = vec![block("Speaker 1", 0, 1_000, "one")];
        assert_eq!(relabel_speaker_blocks(&mut rec, "Speaker 9", "Ben"), 0);
        assert_eq!(rec.speaker_blocks[0].label, "Speaker 1");
    }

    #[test]
    fn relabel_speaker_block_at_renames_only_that_index() {
        let mut rec = record("hello");
        rec.speaker_blocks = vec![
            block("Speaker 1", 0, 1_000, "one"),
            block("Speaker 1", 1_000, 2_000, "two"),
            block("Speaker 1", 2_000, 3_000, "three"),
        ];

        relabel_speaker_block_at(&mut rec, 1, "Ben").expect("relabel");

        assert_eq!(rec.speaker_blocks[0].label, "Speaker 1");
        assert_eq!(rec.speaker_blocks[1].label, "Ben");
        assert_eq!(rec.speaker_blocks[2].label, "Speaker 1");
    }

    #[test]
    fn relabel_speaker_block_at_errors_on_out_of_range_index() {
        let mut rec = record("hello");
        rec.speaker_blocks = vec![block("Speaker 1", 0, 1_000, "one")];
        assert!(relabel_speaker_block_at(&mut rec, 5, "Ben").is_err());
        assert_eq!(rec.speaker_blocks[0].label, "Speaker 1");
    }

    #[test]
    fn relabel_speaker_block_at_updates_linked_legacy_chunk_only() {
        let mut rec = record("hello");
        rec.speaker_blocks = vec![
            crate::types::SpeakerBlock {
                label: "Speaker 1".into(),
                start_ms: Some(0),
                end_ms: Some(1_000),
                text: "one".into(),
                chunk_id: Some("chunk-0001".into()),
            },
            block("Speaker 1", 1_000, 2_000, "two"),
        ];
        rec.speaker_chunks = vec![
            crate::types::SpeakerChunk {
                id: "chunk-0001".into(),
                start_ms: 0,
                end_ms: 1_000,
                label: "Speaker 1".into(),
                corrections: Vec::new(),
            },
            crate::types::SpeakerChunk {
                id: "chunk-0002".into(),
                start_ms: 1_000,
                end_ms: 2_000,
                label: "Speaker 1".into(),
                corrections: Vec::new(),
            },
        ];

        relabel_speaker_block_at(&mut rec, 0, "Ben").expect("relabel");

        assert_eq!(rec.speaker_blocks[0].label, "Ben");
        assert_eq!(rec.speaker_blocks[1].label, "Speaker 1");
        assert_eq!(rec.speaker_chunks[0].label, "Ben");
        assert_eq!(
            rec.speaker_chunks[1].label, "Speaker 1",
            "unlinked chunk must not cascade"
        );
    }

    #[test]
    fn relabel_speaker_persists_across_reload() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("hello");
        rec.speaker_blocks = vec![
            block("Speaker 1", 0, 1_000, "one"),
            block("Speaker 2", 1_000, 2_000, "two"),
        ];
        let id = svc.append(&folder, rec).expect("append");

        let updated = svc
            .relabel_speaker(&folder, &id, "Speaker 1", "Ben")
            .expect("relabel");
        assert_eq!(updated.speaker_blocks[0].label, "Ben");

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(got.speaker_blocks[0].label, "Ben");
        assert_eq!(got.speaker_blocks[1].label, "Speaker 2");
    }

    #[test]
    fn relabel_speaker_errors_on_unknown_note_or_label() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("hello");
        rec.speaker_blocks = vec![block("Speaker 1", 0, 1_000, "one")];
        let id = svc.append(&folder, rec).expect("append");

        assert!(svc
            .relabel_speaker(&folder, "missing", "Speaker 1", "Ben")
            .is_err());
        assert!(svc
            .relabel_speaker(&folder, &id, "Speaker 9", "Ben")
            .is_err());
        let got = test_store(&folder).get(&folder, &id).unwrap().unwrap();
        assert_eq!(got.speaker_blocks[0].label, "Speaker 1");
    }

    #[test]
    fn relabel_speaker_block_persists_across_reload() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("hello");
        rec.speaker_blocks = vec![
            block("Speaker 1", 0, 1_000, "one"),
            block("Speaker 1", 1_000, 2_000, "two"),
        ];
        let id = svc.append(&folder, rec).expect("append");

        let updated = svc
            .relabel_speaker_block(&folder, &id, 1, "Ben")
            .expect("relabel block");
        assert_eq!(updated.speaker_blocks[0].label, "Speaker 1");
        assert_eq!(updated.speaker_blocks[1].label, "Ben");

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(got.speaker_blocks[0].label, "Speaker 1");
        assert_eq!(got.speaker_blocks[1].label, "Ben");
    }

    #[test]
    fn relabel_speaker_block_errors_on_unknown_note_or_index() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut rec = record("hello");
        rec.speaker_blocks = vec![block("Speaker 1", 0, 1_000, "one")];
        let id = svc.append(&folder, rec).expect("append");

        assert!(svc
            .relabel_speaker_block(&folder, "missing", 0, "Ben")
            .is_err());
        assert!(svc.relabel_speaker_block(&folder, &id, 5, "Ben").is_err());
    }

    #[test]
    fn delete_removes_note_and_returns_it() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let id = svc.append(&folder, record("doomed")).unwrap();
        let removed = svc.delete(&folder, &id).unwrap().expect("returns record");
        assert_eq!(removed.id, id);
        assert!(svc.list(&folder).unwrap().is_empty());
        assert!(svc.delete(&folder, &id).unwrap().is_none());
        assert!(test_store(&folder).list(&folder).unwrap().is_empty());
    }

    #[test]
    fn update_written_content_roundtrips() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let rec = HistoryRecord::from_written("Draft".into());
        let id = svc.append(&folder, rec).expect("append");

        svc.update_written_content(&folder, &id, "# Hello\n\nWorld content here")
            .expect("update");

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(
            got.written_content.as_deref(),
            Some("# Hello\n\nWorld content here")
        );
        assert_eq!(got.word_count, 5);
    }

    #[test]
    fn update_title_roundtrips() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let rec = HistoryRecord::from_written("Old Title".into());
        let id = svc.append(&folder, rec).expect("append");

        svc.update_title(&folder, &id, "new title")
            .expect("update title");

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(got.title, "new title");
    }

    #[test]
    fn editor_updates_ignore_unknown_ids() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        svc.update_title(&folder, "missing", "x").unwrap();
        svc.update_written_content(&folder, "missing", "x").unwrap();
        assert!(svc.list(&folder).unwrap().is_empty());
    }

    #[test]
    fn update_tags_normalizes_persists_and_reaches_the_list() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let id = svc.append(&folder, record("tagged")).unwrap();

        svc.update_tags(
            &folder,
            &id,
            vec![" work ".into(), "".into(), "Work".into(), "meeting".into()],
        )
        .unwrap();

        let got = test_store(&folder).get(&folder, &id).unwrap().unwrap();
        assert_eq!(got.tags, vec!["work", "meeting"]);
        let summaries = svc.list_summaries(&folder).unwrap();
        assert_eq!(summaries[0].tags, vec!["work", "meeting"]);
        assert!(svc
            .update_tags(&folder, "missing", vec!["x".into()])
            .is_err());
    }

    #[test]
    fn attach_transcript_roundtrips() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let rec = HistoryRecord::from_written("Draft".into());
        let id = svc.append(&folder, rec).expect("append");
        let segments = vec![
            Segment {
                start_ms: 0,
                end_ms: 1_000,
                text: "Hello".into(),
                source: None,
                speaker: Some("Speaker 1".into()),
            },
            Segment {
                start_ms: 1_000,
                end_ms: 2_500,
                text: "world".into(),
                source: None,
                speaker: Some("Speaker 2".into()),
            },
        ];

        svc.attach_transcript(
            &folder,
            &id,
            crate::types::TranscriptAttachment {
                segments,
                speaker_blocks: vec![
                    crate::types::SpeakerBlock {
                        label: "Speaker 1".into(),
                        start_ms: Some(0),
                        end_ms: Some(1_000),
                        text: "Hello".into(),
                        chunk_id: None,
                    },
                    crate::types::SpeakerBlock {
                        label: "Speaker 2".into(),
                        start_ms: Some(1_000),
                        end_ms: Some(2_500),
                        text: "world".into(),
                        chunk_id: None,
                    },
                ],
                model: "base".into(),
                ..Default::default()
            },
        )
        .expect("attach transcript");

        let got = test_store(&folder)
            .get(&folder, &id)
            .unwrap()
            .expect("present");
        assert_eq!(got.segments.len(), 2);
        assert_eq!(got.segments[0].speaker.as_deref(), Some("Speaker 1"));
        assert_eq!(got.segments[1].speaker.as_deref(), Some("Speaker 2"));
        assert_eq!(got.speaker_blocks.len(), 2);
        assert_eq!(got.speaker_blocks[0].label, "Speaker 1");
        assert!(got.duration_ms > 0);
        assert_eq!(got.model, "base");
    }

    #[test]
    fn attach_transcript_appends_when_called_twice() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let rec = HistoryRecord::from_written("Draft".into());
        let id = svc.append(&folder, rec).expect("append");

        svc.attach_transcript(
            &folder,
            &id,
            crate::types::TranscriptAttachment {
                segments: vec![Segment {
                    start_ms: 0,
                    end_ms: 1_000,
                    text: "first".into(),
                    source: None,
                    speaker: None,
                }],
                notes: vec![crate::types::Note {
                    id: "note-1".into(),
                    text: "marker".into(),
                    recorded_at_ms: 500,
                }],
                model: "base".into(),
                ..Default::default()
            },
        )
        .expect("first attach");

        svc.attach_transcript(
            &folder,
            &id,
            crate::types::TranscriptAttachment {
                segments: vec![Segment {
                    start_ms: 0,
                    end_ms: 2_000,
                    text: "second".into(),
                    source: None,
                    speaker: None,
                }],
                session_speakers: vec![crate::types::SessionSpeaker {
                    session_speaker_id: "speaker-1".into(),
                    label: "Speaker A".into(),
                    start_ms: 0,
                    end_ms: 2_000,
                    duration_ms: 2_000,
                }],
                notes: vec![crate::types::Note {
                    id: "note-2".into(),
                    text: "second marker".into(),
                    recorded_at_ms: 250,
                }],
                model: "base".into(),
                ..Default::default()
            },
        )
        .expect("second attach");

        let got = svc.get(&folder, &id).unwrap().expect("present");
        assert_eq!(got.segments.len(), 2);
        assert_eq!(got.segments[0].text, "first");
        assert_eq!(got.segments[1].text, "second");
        assert_eq!(got.segments[1].start_ms, 1_000);
        assert_eq!(got.segments[1].end_ms, 3_000);
        assert_eq!(got.notes.len(), 2);
        assert_eq!(got.notes[1].recorded_at_ms, 1_250);
        assert_eq!(got.duration_ms, 3_000);
        assert_eq!(got.session_speakers.len(), 1);
        assert_eq!(got.session_speakers[0].start_ms, 1_000);
        assert_eq!(got.session_speakers[0].end_ms, 3_000);
    }

    #[test]
    fn legacy_import_brings_in_log_and_sidecars_once() {
        let folder = temp_folder();
        let dictated = record("dictated");
        let written = HistoryRecord::from_written("Old".into());
        let mut deleted = record("deleted");
        write_legacy_log(&folder, &[&dictated, &written, &deleted]);
        deleted.deleted = true;
        let mut log = std::fs::read_to_string(legacy_notes::history_path(&folder)).unwrap();
        log.push_str(&(serde_json::to_string(&deleted).unwrap() + "\n"));
        std::fs::write(legacy_notes::history_path(&folder), &log).unwrap();
        let dir = note_sidecar::note_dir(&folder, &written.id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("written.md"), "body text").unwrap();
        std::fs::write(dir.join("meta.json"), r#"{"title":"New","tags":["work"]}"#).unwrap();

        let svc = imported_store(&folder, &folder);
        let list = svc.list(&folder).unwrap();
        assert_eq!(list.len(), 2);
        let got = svc.get(&folder, &written.id).unwrap().unwrap();
        assert_eq!(got.title, "New");
        assert_eq!(got.written_content.as_deref(), Some("body text"));
        assert_eq!(got.tags, vec!["work"]);
        assert_eq!(
            std::fs::read_to_string(legacy_notes::history_path(&folder)).unwrap(),
            log,
            "import leaves the legacy log untouched"
        );

        // Later edits win over the legacy copy; a new process does not re-import.
        svc.update_title(&folder, &written.id, "Edited").unwrap();
        let fresh = imported_store(&folder, &folder);
        assert_eq!(fresh.import_status(), None, "nothing left to import");
        assert_eq!(fresh.list(&folder).unwrap().len(), 2);
        assert_eq!(
            fresh.get(&folder, &written.id).unwrap().unwrap().title,
            "Edited"
        );
    }

    #[test]
    fn notes_follow_the_store_not_the_save_folder() {
        let db_dir = temp_folder();
        let folder_a = temp_folder();
        let folder_b = temp_folder();
        let legacy = record("from b");
        write_legacy_log(&folder_b, &[&legacy]);

        let svc = test_store(&db_dir);
        svc.append(&folder_a, record("in a")).unwrap();
        assert_eq!(svc.list(&folder_a).unwrap().len(), 1);
        svc.list(&folder_b).unwrap();
        svc.wait_for_imports();
        assert_eq!(svc.list(&folder_b).unwrap().len(), 2);
        assert_eq!(svc.list(&folder_a).unwrap().len(), 2);
    }

    #[test]
    fn import_reports_progress_in_batches_then_done() {
        let folder = temp_folder();
        let records: Vec<HistoryRecord> = (0..IMPORT_BATCH + 5)
            .map(|i| record(&format!("legacy {i}")))
            .collect();
        write_legacy_log(&folder, &records.iter().collect::<Vec<_>>());

        let svc = test_store(&folder);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        svc.subscribe(move |event| {
            if let StoreEvent::Import(status) = event {
                sink.lock().unwrap().push(status.clone());
            }
        });
        // Reads do not wait for the import.
        svc.list(&folder).unwrap();
        svc.wait_for_imports();

        let total = IMPORT_BATCH + 5;
        let running = |done| ImportStatus::Running {
            folder: folder.clone(),
            done,
            total,
        };
        let done = ImportStatus::Done {
            folder: folder.clone(),
            imported: total,
        };
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                running(0),
                running(IMPORT_BATCH),
                running(total),
                done.clone()
            ]
        );
        assert_eq!(svc.import_status(), Some(done));
        assert_eq!(svc.list(&folder).unwrap().len(), total);
    }

    #[test]
    fn failed_import_is_reported_and_can_be_retried() {
        let folder = temp_folder();
        // A directory where the log should be makes reading it fail.
        std::fs::create_dir_all(legacy_notes::history_path(&folder)).unwrap();
        let svc = imported_store(&folder, &folder);
        assert!(matches!(
            svc.import_status(),
            Some(ImportStatus::Failed { folder: f, .. }) if f == folder
        ));

        std::fs::remove_dir(legacy_notes::history_path(&folder)).unwrap();
        write_legacy_log(&folder, &[&record("recovered")]);
        svc.retry_import(&folder).unwrap();
        svc.wait_for_imports();
        assert_eq!(
            svc.import_status(),
            Some(ImportStatus::Done {
                folder: folder.clone(),
                imported: 1
            })
        );
        assert_eq!(svc.list(&folder).unwrap().len(), 1);
    }

    #[test]
    fn disabled_import_never_touches_legacy_files() {
        let folder = temp_folder();
        write_legacy_log(&folder, &[&record("legacy")]);
        let svc = test_store(&folder);
        svc.disable_legacy_import();
        assert!(svc.list(&folder).unwrap().is_empty());
        svc.wait_for_imports();
        assert!(svc.list(&folder).unwrap().is_empty());
        assert_eq!(svc.import_status(), None);
    }

    #[test]
    fn deleting_an_imported_note_scrubs_the_legacy_copy() {
        let folder = temp_folder();
        let gone = HistoryRecord::from_written("Gone".into());
        let kept = record("kept");
        write_legacy_log(&folder, &[&gone, &kept]);
        let dir = note_sidecar::note_dir(&folder, &gone.id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("written.md"), "secret").unwrap();

        let svc = imported_store(&folder, &folder);
        svc.delete(&folder, &gone.id).unwrap().expect("deleted");

        let log = std::fs::read_to_string(legacy_notes::history_path(&folder)).unwrap();
        assert!(!log.contains(&gone.id));
        assert!(log.contains(&kept.id));
        assert!(!dir.exists());
    }

    fn hit_ids(svc: &HistoryService, folder: &str, query: &str) -> Vec<String> {
        svc.search(folder, query, 50)
            .unwrap()
            .into_iter()
            .map(|h| h.id)
            .collect()
    }

    #[test]
    fn search_finds_lines_titles_tags_and_prefixes() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let mut scribe = HistoryRecord::from_scribe(
            "Interview".into(),
            "small".into(),
            vec![
                Segment::new(0, 1_000, "We talked about onboarding."),
                Segment::new(1_000, 2_000, "Rollout is next quarter."),
            ],
            Vec::new(),
            false,
            false,
            None,
            None,
            None,
        );
        scribe.tags = vec!["research".into()];
        let scribe_id = svc.append(&folder, scribe).unwrap();
        let written_id = svc
            .append(&folder, HistoryRecord::from_written("Rollout plan".into()))
            .unwrap();
        svc.update_written_content(&folder, &written_id, "Intro.\n\nBudget for café")
            .unwrap();

        assert_eq!(
            hit_ids(&svc, &folder, "onboarding"),
            vec![scribe_id.clone()]
        );
        assert_eq!(hit_ids(&svc, &folder, "onboa"), vec![scribe_id.clone()]);
        assert_eq!(hit_ids(&svc, &folder, "research "), vec![scribe_id.clone()]);
        assert_eq!(hit_ids(&svc, &folder, "cafe"), vec![written_id.clone()]);
        assert_eq!(
            hit_ids(&svc, &folder, "\"next quarter\""),
            vec![scribe_id.clone()]
        );
        assert!(hit_ids(&svc, &folder, "\"quarter next\"").is_empty());
        // Title matches outrank body matches.
        assert_eq!(
            hit_ids(&svc, &folder, "rollout"),
            vec![written_id.clone(), scribe_id.clone()]
        );

        let hit = &svc.search(&folder, "onboarding", 5).unwrap()[0];
        assert_eq!(hit.part, note_search::PartRef::Line(0));
        let highlighted: Vec<&str> = hit
            .snippet
            .iter()
            .filter(|p| p.hit)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(highlighted, vec!["onboarding"]);
        assert!(svc.search(&folder, "  ", 5).unwrap().is_empty());
    }

    #[test]
    fn search_follows_edits_and_deletes() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let id = svc
            .append(&folder, HistoryRecord::from_written("Draft".into()))
            .unwrap();
        svc.update_written_content(&folder, &id, "alpha").unwrap();
        assert_eq!(hit_ids(&svc, &folder, "alpha "), vec![id.clone()]);

        svc.update_written_content(&folder, &id, "beta").unwrap();
        assert!(hit_ids(&svc, &folder, "alpha ").is_empty());
        assert_eq!(hit_ids(&svc, &folder, "beta "), vec![id.clone()]);

        svc.update_tags(&folder, &id, vec!["gamma".into()]).unwrap();
        assert_eq!(hit_ids(&svc, &folder, "gamma "), vec![id.clone()]);

        svc.delete(&folder, &id).unwrap();
        assert!(hit_ids(&svc, &folder, "beta ").is_empty());
        assert!(hit_ids(&svc, &folder, "gamma ").is_empty());
        assert!(hit_ids(&test_store(&folder), &folder, "beta ").is_empty());
    }

    #[test]
    fn imported_notes_are_searchable() {
        let folder = temp_folder();
        write_legacy_log(&folder, &[&record("imported zebra crossing")]);
        assert_eq!(
            hit_ids(&imported_store(&folder, &folder), &folder, "zebra ").len(),
            1
        );
    }

    #[test]
    fn version_one_store_upgrades_and_backfills_the_index() {
        let folder = temp_folder();
        let db = PathBuf::from(&folder).join(NOTES_DB_FILE);
        let rec = record("legacy giraffe line");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE notes (
                     id TEXT PRIMARY KEY NOT NULL,
                     record TEXT NOT NULL CHECK (json_valid(record)),
                     kind TEXT GENERATED ALWAYS AS (json_extract(record, '$.kind')) VIRTUAL,
                     created_at TEXT GENERATED ALWAYS AS (json_extract(record, '$.created_at')) VIRTUAL
                 );
                 CREATE INDEX notes_created_at ON notes (created_at);
                 CREATE TABLE legacy_imports (
                     save_folder TEXT PRIMARY KEY NOT NULL,
                     imported_at TEXT NOT NULL,
                     note_count INTEGER NOT NULL
                 );
                 PRAGMA user_version = 1;",
            )
            .unwrap();
            conn.execute(
                "INSERT INTO notes (id, record) VALUES (?1, ?2)",
                params![rec.id, serde_json::to_string(&rec).unwrap()],
            )
            .unwrap();
        }

        let svc = test_store(&folder);
        assert_eq!(svc.list(&folder).unwrap().len(), 1);
        assert_eq!(hit_ids(&svc, &folder, "giraffe "), vec![rec.id.clone()]);
        let conn = Connection::open(&db).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
    }

    #[test]
    fn newer_schema_is_refused() {
        let folder = temp_folder();
        let db = PathBuf::from(&folder).join(NOTES_DB_FILE);
        Connection::open(&db)
            .unwrap()
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        assert!(test_store(&folder).list(&folder).is_err());
    }

    #[test]
    fn every_write_publishes_one_change_after_commit() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        let reader = Arc::clone(&svc);
        let reader_folder = folder.clone();
        svc.subscribe(move |change| {
            // Listeners run with the store unlocked and see the committed state.
            let present = match change {
                StoreEvent::Created(id) | StoreEvent::Updated(id) | StoreEvent::Deleted(id) => {
                    reader.get(&reader_folder, id).unwrap().is_some()
                }
                StoreEvent::Import(_) => return,
            };
            sink.lock().unwrap().push((change.clone(), present));
        });

        let id = svc
            .append(&folder, HistoryRecord::from_written("Draft".into()))
            .unwrap();
        svc.update_title(&folder, &id, "Renamed").unwrap();
        svc.update_title(&folder, "missing", "ignored").unwrap();
        svc.delete(&folder, &id).unwrap();
        svc.delete(&folder, &id).unwrap();

        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                (StoreEvent::Created(id.clone()), true),
                (StoreEvent::Updated(id.clone()), true),
                (StoreEvent::Deleted(id.clone()), false),
            ]
        );
    }

    #[test]
    fn concurrent_appends_all_persist() {
        let folder = temp_folder();
        let svc = test_store(&folder);
        std::thread::scope(|s| {
            for i in 0..16 {
                let svc = &svc;
                let folder = folder.clone();
                s.spawn(move || {
                    svc.append(&folder, record(&format!("rec-{i}"))).unwrap();
                });
            }
        });
        let list = test_store(&folder).list(&folder).unwrap();
        assert_eq!(list.len(), 16);
        assert_eq!(list[0].kind, HistoryKind::Dictate);
    }
}
