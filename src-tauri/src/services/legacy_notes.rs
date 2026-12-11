//! The pre-SQLite note store: `{save_folder}/history.jsonl` plus `.notes/` sidecars.
//!
//! Read once per save folder by the import in `HistoryService` (ADR-0018). Never appended to.
//! The files stay in place as a backup, so deleting a Note scrubs it from them too.

use crate::services::note_sidecar;
use crate::types::HistoryRecord;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;

pub fn history_path(save_folder: &str) -> PathBuf {
    PathBuf::from(save_folder).join("history.jsonl")
}

/// Live records from a legacy log: last line per id wins, tombstoned ids dropped, sidecars
/// overlaid. `None` when the folder has no `history.jsonl`.
pub fn read_records(save_folder: &str) -> Result<Option<Vec<HistoryRecord>>> {
    let path = history_path(save_folder);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path).context("read legacy history.jsonl")?;
    let lines: Vec<&str> = raw.lines().collect();
    let last = lines.len().saturating_sub(1);
    let mut order: Vec<String> = Vec::new();
    let mut latest: HashMap<String, HistoryRecord> = HashMap::new();
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<HistoryRecord>(line) {
            Ok(record) => {
                if !latest.contains_key(&record.id) {
                    order.push(record.id.clone());
                }
                latest.insert(record.id.clone(), record);
            }
            // A corrupt trailing line is a partial append after a crash.
            Err(e) if i != last => {
                tracing::warn!(line = i, error = %e, "skipping corrupt legacy history.jsonl line");
            }
            Err(_) => {}
        }
    }
    let records = order
        .into_iter()
        .filter_map(|id| latest.remove(&id))
        .filter(|record| !record.deleted)
        .map(|mut record| {
            note_sidecar::hydrate_record(save_folder, &mut record);
            record
        })
        .collect();
    Ok(Some(records))
}

/// Remove every trace of `id` from a legacy folder: its `history.jsonl` lines and sidecars.
pub fn scrub_note(save_folder: &str, id: &str) -> Result<()> {
    note_sidecar::remove_note_dir(save_folder, id);
    let path = history_path(save_folder);
    if !path.exists() {
        return Ok(());
    }
    let raw = std::fs::read_to_string(&path).context("read legacy history.jsonl")?;
    let kept: Vec<&str> = raw
        .lines()
        .filter(|line| {
            serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|value| value.get("id").and_then(|v| v.as_str()).map(|v| v != id))
                .unwrap_or(true)
        })
        .collect();
    if kept.len() == raw.lines().count() {
        return Ok(());
    }
    let tmp = path.with_extension("jsonl.tmp");
    {
        let mut file = std::fs::File::create(&tmp).context("create legacy history.jsonl.tmp")?;
        for line in kept {
            file.write_all(line.as_bytes())?;
            file.write_all(b"\n")?;
        }
        file.sync_all()?;
    }
    std::fs::rename(&tmp, &path).context("replace legacy history.jsonl")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Segment;

    fn temp_folder() -> String {
        let dir = std::env::temp_dir().join(format!("scribefloat-legacy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir.to_string_lossy().to_string()
    }

    fn record(text: &str) -> HistoryRecord {
        HistoryRecord::from_dictate(&[Segment::new(0, 1_000, text)], text, "tiny".into())
    }

    fn write_lines(folder: &str, lines: &[String]) {
        std::fs::write(history_path(folder), lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn missing_log_reads_as_none() {
        assert!(read_records(&temp_folder()).unwrap().is_none());
    }

    #[test]
    fn last_writer_wins_and_tombstones_drop() {
        let folder = temp_folder();
        let keep = record("keep");
        let mut keep_v2 = keep.clone();
        keep_v2.title = "Keep v2".into();
        let doomed = record("doomed");
        let mut tombstone = doomed.clone();
        tombstone.deleted = true;
        write_lines(
            &folder,
            &[&keep, &doomed, &keep_v2, &tombstone]
                .iter()
                .map(|r| serde_json::to_string(r).unwrap())
                .collect::<Vec<_>>(),
        );

        let records = read_records(&folder).unwrap().unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, keep.id);
        assert_eq!(records[0].title, "Keep v2");
    }

    #[test]
    fn corrupt_lines_are_skipped() {
        let folder = temp_folder();
        let good = serde_json::to_string(&record("good")).unwrap();
        let good_two = serde_json::to_string(&record("good two")).unwrap();
        write_lines(
            &folder,
            &[
                good,
                "{ not json }".into(),
                good_two,
                "{ partial trailing".into(),
            ],
        );
        assert_eq!(read_records(&folder).unwrap().unwrap().len(), 2);
    }

    #[test]
    fn scrub_removes_only_that_note() {
        let folder = temp_folder();
        let keep = record("keep");
        let gone = record("gone");
        write_lines(
            &folder,
            &[
                serde_json::to_string(&keep).unwrap(),
                serde_json::to_string(&gone).unwrap(),
                serde_json::to_string(&gone).unwrap(),
            ],
        );
        std::fs::create_dir_all(note_sidecar::note_dir(&folder, &gone.id)).unwrap();

        scrub_note(&folder, &gone.id).unwrap();

        let raw = std::fs::read_to_string(history_path(&folder)).unwrap();
        assert!(!raw.contains(&gone.id));
        assert!(raw.contains(&keep.id));
        assert!(!note_sidecar::note_dir(&folder, &gone.id).exists());
    }
}
