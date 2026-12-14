use crate::services::{
    domains::{self, Catalog, Decision, Domain, DomainWorkspace, Review},
    history::retention::{Library, Policy},
};
use std::sync::Arc;
use tauri::State;

async fn worker<T: Send + 'static>(
    state: &Arc<DomainWorkspace>,
    f: impl FnOnce(&DomainWorkspace) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, String> {
    let state = state.clone();
    tauri::async_runtime::spawn_blocking(move || f(&state))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}
type Workspace<'a> = State<'a, Arc<DomainWorkspace>>;
#[tauri::command]
pub async fn domain_catalog(state: Workspace<'_>) -> Result<Catalog, String> {
    worker(&state, |s| domains::catalog(&s.history)).await
}
#[tauri::command]
pub async fn domain_save(state: Workspace<'_>, domain: Domain) -> Result<(), String> {
    worker(&state, move |s| domains::save(&s.history, &domain)).await
}
#[tauri::command]
pub async fn domain_decide(
    state: Workspace<'_>,
    domain_id: String,
    note_id: String,
    decision: Option<Decision>,
) -> Result<(), String> {
    worker(&state, move |s| {
        domains::decide(&s.history, &domain_id, &note_id, decision)
    })
    .await
}
#[tauri::command]
pub async fn domain_preview(state: Workspace<'_>, domain: Domain) -> Result<Review, String> {
    worker(&state, move |s| s.preview(&domain)).await
}
#[tauri::command]
pub async fn note_library(state: Workspace<'_>) -> Result<Library, String> {
    worker(&state, |s| s.history.library()).await
}
#[tauri::command]
pub async fn retention_save(state: Workspace<'_>, policy: Policy) -> Result<(), String> {
    worker(&state, move |s| s.history.configure_retention(policy)).await
}
#[tauri::command]
pub async fn note_keep(state: Workspace<'_>, ids: Vec<String>, keep: bool) -> Result<(), String> {
    worker(&state, move |s| s.history.set_manual_keep(&ids, keep)).await
}
#[tauri::command]
pub async fn note_restore(state: Workspace<'_>, id: String) -> Result<(), String> {
    worker(&state, move |s| s.history.restore(&id)).await
}
