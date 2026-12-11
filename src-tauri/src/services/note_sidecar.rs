//! Pre-SQLite editor sidecars: `{save_folder}/.notes/{id}/written.md` + `meta.json`.
//!
//! Read-only. The legacy import overlays them onto records from `history.jsonl` once;
//! after that the Note in `notes.sqlite` is authoritative (ADR-0018).

use crate::types::HistoryRecord;
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct NoteSidecarMeta {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

pub fn note_dir(save_folder: &str, id: &str) -> PathBuf {
    PathBuf::from(save_folder).join(".notes").join(id)
}

fn written_path(save_folder: &str, id: &str) -> PathBuf {
    note_dir(save_folder, id).join("written.md")
}

fn meta_path(save_folder: &str, id: &str) -> PathBuf {
    note_dir(save_folder, id).join("meta.json")
}

fn read_written(save_folder: &str, id: &str) -> Option<String> {
    std::fs::read_to_string(written_path(save_folder, id)).ok()
}

fn read_meta(save_folder: &str, id: &str) -> Option<NoteSidecarMeta> {
    let raw = std::fs::read_to_string(meta_path(save_folder, id)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// True when title still matches the default generated at note creation time.
pub fn is_default_title(record: &HistoryRecord) -> bool {
    let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&record.created_at) else {
        return false;
    };
    let expected = dt
        .with_timezone(&chrono::Local)
        .format("%H:%M %d/%m/%y")
        .to_string();
    record.title == expected
}

/// Empty note: no written body, no transcript segments, default title unchanged.
pub fn record_is_empty(record: &HistoryRecord) -> bool {
    let has_written = record
        .written_content
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    !has_written && record.segments.is_empty() && is_default_title(record)
}

/// Overlay sidecar files onto a record read from `history.jsonl`.
pub fn hydrate_record(save_folder: &str, record: &mut HistoryRecord) {
    if let Some(content) = read_written(save_folder, &record.id) {
        record.word_count = content.split_whitespace().count();
        record.written_content = Some(content);
    }
    if let Some(meta) = read_meta(save_folder, &record.id) {
        if let Some(title) = meta.title.filter(|t| !t.is_empty()) {
            record.title = title;
        }
        if record.tags.is_empty() {
            record.tags = meta.tags;
        }
    }
}

pub fn remove_note_dir(save_folder: &str, id: &str) {
    let _ = std::fs::remove_dir_all(note_dir(save_folder, id));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_folder() -> String {
        let dir =
            std::env::temp_dir().join(format!("scribefloat-sidecar-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        dir.to_string_lossy().to_string()
    }

    #[test]
    fn hydrate_overlays_written_title_and_tags() {
        let folder = temp_folder();
        let mut rec = HistoryRecord::from_written("Original".into());
        std::fs::create_dir_all(note_dir(&folder, &rec.id)).unwrap();
        std::fs::write(written_path(&folder, &rec.id), "two words").unwrap();
        std::fs::write(
            meta_path(&folder, &rec.id),
            r#"{"title":"Renamed","tags":["work"],"keywords":["ignored"]}"#,
        )
        .unwrap();

        hydrate_record(&folder, &mut rec);

        assert_eq!(rec.written_content.as_deref(), Some("two words"));
        assert_eq!(rec.word_count, 2);
        assert_eq!(rec.title, "Renamed");
        assert_eq!(rec.tags, vec!["work"]);
    }

    #[test]
    fn hydrate_without_sidecar_leaves_record_alone() {
        let folder = temp_folder();
        let mut rec = HistoryRecord::from_written("Original".into());
        hydrate_record(&folder, &mut rec);
        assert_eq!(rec.title, "Original");
        assert!(rec.written_content.is_none());
    }

    #[test]
    fn record_is_empty_respects_written_and_title() {
        let mut rec = crate::types::HistoryRecord::from_written("18:02 21/06/26".into());
        rec.created_at = chrono::Utc::now().to_rfc3339();
        rec.title = chrono::Local::now().format("%H:%M %d/%m/%y").to_string();
        assert!(record_is_empty(&rec));
        rec.written_content = Some("hi".into());
        assert!(!record_is_empty(&rec));
    }
}
