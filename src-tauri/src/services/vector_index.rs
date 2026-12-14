//! SQLite owns derived vectors. Inference runs outside the store lock. A changed
//! or deleted Note cannot publish passages from its previous revision.
use super::context_search::{chunk_records, ContextChunk, EmbeddingProvider, NoteSource};
use super::history::HistoryService;
use crate::types::HistoryRecord;
use anyhow::{ensure, Result};
use rusqlite::params;

pub(crate) type IndexedPassage = (ContextChunk, Vec<f32>);

// Version the stored passage format together with the chunking rules.
const INDEX_VERSION: &str = "speaker-chunks-v2";
pub(crate) fn pending(history: &HistoryService) -> Result<bool> {
    let version = format!(
        "{INDEX_VERSION}/{}",
        super::context_search::DEFAULT_MODEL_ID
    );
    history.read_store(|conn| Ok(conn.query_row("SELECT EXISTS(SELECT 1 FROM note_lifecycle l LEFT JOIN indexed_notes i USING(note_id) WHERE l.trashed_at IS NULL AND i.version IS NOT ?1)", [version], |r| r.get(0))?))
}
fn version(provider: &dyn EmbeddingProvider) -> String {
    format!("{INDEX_VERSION}/{}", provider.model_id())
}

pub(crate) fn refresh(
    history: &HistoryService,
    provider: &mut dyn EmbeddingProvider,
) -> Result<()> {
    let version = version(provider);
    let pending = history.read_store(|conn| {
        let mut stmt = conn.prepare(
            "SELECT n.id, n.record FROM notes n
            JOIN note_lifecycle l ON l.note_id=n.id
            LEFT JOIN indexed_notes i ON i.note_id=n.id WHERE l.trashed_at IS NULL AND i.version IS NOT ?1",
        )?;
        let rows = stmt.query_map([&version], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    for (id, raw) in pending {
        let record: HistoryRecord = serde_json::from_str(&raw)?;
        let chunks = chunk_records(std::slice::from_ref(&record), provider)?;
        let references = NoteSource::new(&record).references(&chunks)?;
        let texts: Vec<_> = chunks.iter().map(|c| c.text.clone()).collect();
        let embeddings = if texts.is_empty() {
            Vec::new()
        } else {
            provider.embed_documents(&texts)?
        };
        ensure!(
            chunks.len() == embeddings.len(),
            "Missing passage embeddings"
        );
        history.read_store(|conn| {
            let tx = conn.unchecked_transaction()?;
            let current: bool = tx.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE id=?1 AND record=?2)", params![id, raw], |r| r.get(0))?;
            if !current {
                return Ok(());
            }
            tx.execute("DELETE FROM indexed_notes WHERE note_id=?1", [&id])?;
            tx.execute("INSERT INTO indexed_notes(note_id,version) VALUES(?1,?2)", params![id, version])?;
            {
                let mut insert = tx.prepare("INSERT INTO search_chunks(note_id,ordinal,passage,embedding) VALUES(?1,?2,?3,?4)")?;
                for (ordinal, (chunk, vector)) in references.iter().zip(embeddings).enumerate() {
                    let bytes: Vec<_> = vector.into_iter().flat_map(f32::to_le_bytes).collect();
                    insert.execute(params![id, ordinal, serde_json::to_string(chunk)?, bytes])?;
                }
            }
            tx.commit()?;
            Ok(())
        })?;
    }
    Ok(())
}

pub(crate) fn passages(
    history: &HistoryService,
    provider: &dyn EmbeddingProvider,
) -> Result<Vec<IndexedPassage>> {
    history.read_store(|conn| {
        // Read the Note and its coordinates in a single SQLite snapshot.
        let tx = conn.unchecked_transaction()?;
        let mut sources = tx.prepare("SELECT n.id,n.record FROM notes n JOIN indexed_notes i ON i.note_id=n.id JOIN note_lifecycle l ON l.note_id=n.id WHERE i.version=?1 AND l.trashed_at IS NULL ORDER BY n.id")?;
        let mut chunks = tx.prepare("SELECT ordinal,passage,embedding FROM search_chunks WHERE note_id=?1 ORDER BY ordinal")?;
        let mut notes = sources.query([version(provider)])?;
        let mut result = Vec::new();
        while let Some(note) = notes.next()? {
            let record: HistoryRecord = serde_json::from_str(&note.get::<_, String>(1)?)?;
            let source = NoteSource::new(&record);
            let mut rows = chunks.query([note.get::<_, String>(0)?])?;
            while let Some(row) = rows.next()? {
                let bytes: Vec<u8> = row.get(2)?;
                let (floats, remainder) = bytes.as_chunks::<4>();
                ensure!(remainder.is_empty(), "Incomplete passage embedding");
                let chunk = source.resolve(row.get(0)?, serde_json::from_str(&row.get::<_, String>(1)?)?)?;
                result.push((chunk, floats.iter().copied().map(f32::from_le_bytes).collect()));
            }
        }
        Ok(result)
    })
}
