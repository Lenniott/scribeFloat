use crate::controllers::history::HistoryController;
use crate::controllers::scribe::ScribeController;
use crate::services::history::{HistoryService, ImportStatus, StoreEvent};
use crate::services::note_search::NoteSearchHit;
use crate::types::{
    AppError, DashboardStats, HistoryListItem, HistoryRecord, RelabelScope, TagVocabularyEntry,
};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

pub(crate) const NOTE_ITEM_ADDED_EVENT: &str = "note://item-added";
pub(crate) const NOTE_ITEM_UPDATED_EVENT: &str = "note://item-updated";
pub(crate) const NOTE_IMPORT_STATUS_EVENT: &str = "note://import-status";
const NOTE_SEARCH_DEFAULT_LIMIT: usize = 200;

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct NoteItemUpdatedPayload {
    pub id: String,
}

/// The only place store events become frontend events: every write site and the legacy import
/// publish through `HistoryService`, and this bridge forwards. Deletes are not forwarded; the
/// deleting view refreshes itself.
pub(crate) fn forward_store_events(app: AppHandle, history: &HistoryService) {
    history.subscribe(move |event| {
        match event {
            StoreEvent::Created(_) => app.emit(NOTE_ITEM_ADDED_EVENT, ()),
            StoreEvent::Updated(id) => app.emit(
                NOTE_ITEM_UPDATED_EVENT,
                NoteItemUpdatedPayload { id: id.clone() },
            ),
            StoreEvent::Deleted(id) => app.emit(
                NOTE_ITEM_UPDATED_EVENT,
                NoteItemUpdatedPayload { id: id.clone() },
            ),
            StoreEvent::Import(status) => app.emit(NOTE_IMPORT_STATUS_EVENT, status),
        }
        .ok();
    });
}

/// Run a store read on a worker thread. The first read may open and migrate the database,
/// which must not stall the window.
async fn off_main_thread<T: Send + 'static>(
    ctrl: &Arc<HistoryController>,
    read: impl FnOnce(&HistoryController) -> Result<T, String> + Send + 'static,
) -> Result<T, AppError> {
    let ctrl = Arc::clone(ctrl);
    tauri::async_runtime::spawn_blocking(move || read(&ctrl))
        .await
        .map_err(|e| AppError::from(e.to_string()))?
        .map_err(AppError::from)
}

fn validate_id(id: &str) -> Result<(), AppError> {
    if id.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "history id must not be empty".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_id_rejected() {
        let err = validate_id("").unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
    }

    #[test]
    fn whitespace_only_id_rejected() {
        let err = validate_id("   ").unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
    }

    #[test]
    fn valid_id_accepted() {
        assert!(validate_id("abc123").is_ok());
    }

    #[test]
    fn uuid_style_id_accepted() {
        assert!(validate_id("550e8400-e29b-41d4-a716-446655440000").is_ok());
    }

    #[test]
    fn item_updated_payload_serializes_id() {
        let payload = NoteItemUpdatedPayload {
            id: "note-abc".to_string(),
        };
        assert_eq!(
            serde_json::to_string(&payload).unwrap(),
            r#"{"id":"note-abc"}"#
        );
    }
}

#[tauri::command]
pub async fn history_list(
    ctrl: State<'_, Arc<HistoryController>>,
) -> Result<Vec<HistoryListItem>, AppError> {
    off_main_thread(&ctrl, |ctrl| ctrl.list()).await
}

#[tauri::command]
pub async fn notes_search(
    ctrl: State<'_, Arc<HistoryController>>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<NoteSearchHit>, AppError> {
    let limit = limit.unwrap_or(NOTE_SEARCH_DEFAULT_LIMIT);
    off_main_thread(&ctrl, move |ctrl| ctrl.search(&query, limit)).await
}

#[tauri::command]
pub fn notes_import_status(ctrl: State<'_, Arc<HistoryController>>) -> Option<ImportStatus> {
    ctrl.import_status()
}

#[tauri::command]
pub async fn notes_retry_import(ctrl: State<'_, Arc<HistoryController>>) -> Result<(), AppError> {
    off_main_thread(&ctrl, |ctrl| ctrl.retry_import()).await
}

#[tauri::command]
pub fn history_get_detail(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<HistoryRecord, AppError> {
    validate_id(&id)?;
    ctrl.get_detail(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn history_render_markdown(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<String, AppError> {
    validate_id(&id)?;
    ctrl.render_markdown(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn history_export_markdown(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<String, AppError> {
    validate_id(&id)?;
    ctrl.export_markdown(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn history_delete(ctrl: State<'_, Arc<HistoryController>>, id: String) -> Result<(), AppError> {
    validate_id(&id)?;
    ctrl.delete(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn history_read_legacy(
    ctrl: State<'_, Arc<HistoryController>>,
    path: String,
) -> Result<String, AppError> {
    if path.trim().is_empty() {
        return Err(AppError::InvalidInput("path must not be empty".to_string()));
    }
    ctrl.read_legacy(&path).map_err(AppError::from)
}

#[tauri::command]
pub async fn get_dashboard_stats(
    ctrl: State<'_, Arc<HistoryController>>,
) -> Result<DashboardStats, AppError> {
    off_main_thread(&ctrl, |ctrl| ctrl.dashboard_stats()).await
}

#[tauri::command]
pub async fn history_tag_vocabulary(
    ctrl: State<'_, Arc<HistoryController>>,
) -> Result<Vec<TagVocabularyEntry>, AppError> {
    off_main_thread(&ctrl, |ctrl| ctrl.tag_vocabulary()).await
}

#[tauri::command]
pub fn note_create_empty(ctrl: State<'_, Arc<HistoryController>>) -> Result<String, AppError> {
    ctrl.create_written_note().map_err(AppError::from)
}

#[tauri::command]
pub fn note_save_written_content(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
    content: String,
) -> Result<(), AppError> {
    validate_id(&id)?;
    ctrl.save_written_content(&id, &content)
        .map_err(AppError::from)
}

#[tauri::command]
pub fn note_save_title(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
    title: String,
) -> Result<(), AppError> {
    validate_id(&id)?;
    ctrl.save_title(&id, &title).map_err(AppError::from)
}

#[tauri::command]
pub fn note_is_empty(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<bool, AppError> {
    validate_id(&id)?;
    ctrl.is_empty(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn note_has_metadata(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<bool, AppError> {
    validate_id(&id)?;
    ctrl.has_metadata(&id).map_err(AppError::from)
}

#[tauri::command]
pub fn note_set_tags(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
    tags: Vec<String>,
) -> Result<(), AppError> {
    validate_id(&id)?;
    ctrl.update_tags(&id, tags).map_err(AppError::from)
}

/// `scope: "all"` renames every turn labeled `from_label` (required for that scope);
/// `scope: "one"` renames only the turn at `block_index` (required for that scope).
#[tauri::command]
pub fn note_relabel_speaker(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
    to_label: String,
    scope: RelabelScope,
    from_label: Option<String>,
    block_index: Option<usize>,
) -> Result<HistoryRecord, AppError> {
    validate_id(&id)?;
    ctrl.relabel_speaker(&id, &to_label, scope, from_label.as_deref(), block_index)
        .map_err(AppError::from)
}

#[tauri::command]
pub fn note_attach_transcript(
    history: State<'_, Arc<HistoryController>>,
    scribe: State<'_, Arc<ScribeController>>,
    id: String,
) -> Result<(), AppError> {
    validate_id(&id)?;
    let pending = scribe
        .take_pending_attach()
        .ok_or_else(|| AppError::InvalidInput("no transcript ready to attach".to_string()))?;
    history
        .attach_transcript(&id, pending)
        .map_err(AppError::from)
}

#[tauri::command]
pub fn note_render_transcript_html(
    ctrl: State<'_, Arc<HistoryController>>,
    id: String,
) -> Result<String, AppError> {
    validate_id(&id)?;
    ctrl.render_transcript_html(&id).map_err(AppError::from)
}
