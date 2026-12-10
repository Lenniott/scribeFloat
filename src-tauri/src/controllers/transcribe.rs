use crate::services::config::ConfigService;
use crate::services::diarization::DiarizationService;
use crate::services::history::HistoryService;
use crate::services::model::ModelService;
use crate::services::output::OutputService;
use crate::services::transcribe_input::{TranscribeInputItem, TranscribeInputService};
use crate::services::transcription::{
    run_post_capture_transcription, CaptureAudio, CaptureProfile, PostCaptureInput,
    SpeakerEvidenceInput,
};
use crate::types::{
    Config, HistoryRecord, ProcessingStage, TranscribeItemStatus, TranscribeQueueItem,
    TranscribeState, TranscribeStateEvent,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

struct Inner {
    state: TranscribeState,
    /// One audio path staged in the Dock/Open-With popover (not started yet).
    staged_os_path: Option<String>,
    /// Last OS-Open result for Upload to claim on mount (avoids event-before-listener races).
    os_open_handoff: Option<OsOpenHandoff>,
}

/// One file shown in the Upload HUD staging popover.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedOsAudio {
    pub path: String,
    pub display_name: String,
}

/// Payload Upload claims after an OS Open With hand-off.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsOpenHandoff {
    /// Completed/errored queue from a finished batch (preferred when present).
    pub queue: Option<Vec<TranscribeQueueItem>>,
    /// Paths to inspect when the batch never started (e.g. already running / no model).
    pub prefill_paths: Option<Vec<String>>,
}

pub struct TranscribeStartRequest {
    pub input_paths: Vec<String>,
    pub output_folder: Option<String>,
    pub include_timestamps: Option<bool>,
}

/// What to do after a batch finishes (or fails to start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TranscribeFollowUp {
    /// In-app Upload start — no window choreography.
    None,
    /// Dock drop / Open With: staging popover → Transcribe → raise Upload.
    OsOpen,
}

pub struct TranscribeController {
    inner: Mutex<Inner>,
    input: Arc<TranscribeInputService>,
    model: Arc<ModelService>,
    output: Arc<OutputService>,
    history: Arc<HistoryService>,
    config: Arc<ConfigService>,
    diarization: Arc<DiarizationService>,
    app: AppHandle,
}

impl TranscribeController {
    pub fn new(
        input: Arc<TranscribeInputService>,
        model: Arc<ModelService>,
        output: Arc<OutputService>,
        history: Arc<HistoryService>,
        config: Arc<ConfigService>,
        diarization: Arc<DiarizationService>,
        app: AppHandle,
    ) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                state: TranscribeState::Idle,
                staged_os_path: None,
                os_open_handoff: None,
            }),
            input,
            model,
            output,
            history,
            config,
            diarization,
            app,
        })
    }

    /// Claim the latest OS-Open hand-off (if any). Clears stored state.
    pub fn take_os_open_handoff(&self) -> Option<OsOpenHandoff> {
        self.lock().os_open_handoff.take()
    }

    pub fn inspect_inputs(
        &self,
        input_paths: Vec<String>,
    ) -> Result<Vec<TranscribeQueueItem>, String> {
        let items = self.input.expand_inputs(&input_paths)?;
        Ok(items
            .into_iter()
            .map(|item| TranscribeQueueItem {
                id: item.id,
                source_path: item.source_path.to_string_lossy().to_string(),
                display_name: item.display_name,
                source_type: item.source_type,
                duration_ms: item.duration_ms,
                status: TranscribeItemStatus::Queued,
                progress: 0.0,
                transcript_path: None,
                error: None,
            })
            .collect())
    }

    pub fn start(this: Arc<Self>, request: TranscribeStartRequest) -> Result<(), String> {
        Self::start_with_follow_up(this, request, TranscribeFollowUp::None)
    }

    /// Dock drop / Open With: stage one file in the popover; user presses Transcribe.
    pub fn stage_from_os_open(this: Arc<Self>, input_path: String) {
        if this.lock().state == TranscribeState::Transcribing {
            tracing::info!("ignoring Dock/Open With drop while Upload is already running");
            return;
        }
        if let Err(err) = this.set_staged_os_path(input_path) {
            tracing::warn!(error = %err, "failed to stage OS audio path");
            return;
        }
        if let Err(err) = crate::open_upload_hud_window(&this.app) {
            tracing::warn!(error = %err, "failed to open upload HUD for OS open");
        }
    }

    pub fn get_staged_os_audio(&self) -> Option<StagedOsAudio> {
        let path = self.lock().staged_os_path.clone()?;
        Some(staged_os_audio_from_path(&path))
    }

    pub fn set_staged_os_path(&self, input_path: String) -> Result<StagedOsAudio, String> {
        let path = PathBuf::from(input_path.trim());
        if path.as_os_str().is_empty() {
            return Err("no audio path provided".to_string());
        }
        let canonical = path
            .canonicalize()
            .map_err(|e| format!("could not resolve `{}`: {e}", path.display()))?;
        if !crate::services::transcribe_input::is_supported_audio_file(&canonical) {
            return Err(format!(
                "unsupported audio file `{}` (expected wav, mp3, m4a, ogg, flac)",
                canonical.display()
            ));
        }
        if self.lock().state == TranscribeState::Transcribing {
            return Err("transcription is already running".to_string());
        }
        let path_str = canonical.to_string_lossy().into_owned();
        let staged = staged_os_audio_from_path(&path_str);
        self.lock().staged_os_path = Some(path_str);
        let _ = self.app.emit("upload-hud://staged", staged.clone());
        Ok(staged)
    }

    pub fn clear_staged_os_path(&self) {
        self.lock().staged_os_path = None;
    }

    /// Start Upload for the staged Dock/Open With file (one file).
    pub fn start_staged_os_open(this: Arc<Self>) -> Result<(), String> {
        let path = this
            .lock()
            .staged_os_path
            .clone()
            .ok_or_else(|| "drop an audio file first".to_string())?;
        let request = TranscribeStartRequest {
            input_paths: vec![path],
            output_folder: None,
            include_timestamps: None,
        };
        Self::start_with_follow_up(this, request, TranscribeFollowUp::OsOpen)
    }

    pub fn start_with_follow_up(
        this: Arc<Self>,
        request: TranscribeStartRequest,
        follow_up: TranscribeFollowUp,
    ) -> Result<(), String> {
        let cfg = this.config.get();
        let inputs = this.input.expand_inputs(&request.input_paths)?;
        let output_folder =
            resolve_output_folder(&this.output, &cfg, request.output_folder.as_deref())?;
        let include_timestamps = request.include_timestamps.unwrap_or(cfg.include_timestamps);
        let model_path = this.model.default_model_path();
        if !this.model.model_available(&model_path) {
            return Err(
                "No Whisper model available. Reinstall the app to restore the bundled model."
                    .to_string(),
            );
        }
        {
            let mut inner = this.lock();
            if inner.state == TranscribeState::Transcribing {
                return Err("transcribe is already running".to_string());
            }
            inner.state = TranscribeState::Transcribing;
        }

        let model_name = model_path
            .file_stem()
            .map(|s| s.to_string_lossy().replace("ggml-", ""))
            .unwrap_or_else(|| "model".to_string());
        let mut queue = build_queue_items(&inputs);
        this.emit_queue_state(
            TranscribeState::Transcribing,
            queue.clone(),
            Some(0.0),
            Some(ProcessingStage::LoadingModel),
            None,
        );

        tauri::async_runtime::spawn(async move {
            let ctrl = Arc::clone(&this);
            let result = tokio::task::spawn_blocking(move || {
                ctrl.run_batch(
                    inputs,
                    &model_path,
                    &model_name,
                    &output_folder,
                    include_timestamps,
                    &mut queue,
                )
            })
            .await;

            match result {
                Ok(Ok(final_queue)) => {
                    this.lock().state = TranscribeState::Done;
                    this.emit_queue_state(
                        TranscribeState::Done,
                        final_queue.clone(),
                        Some(1.0),
                        None,
                        None,
                    );
                    if follow_up == TranscribeFollowUp::OsOpen {
                        this.store_os_open_handoff(OsOpenHandoff {
                            queue: Some(final_queue.clone()),
                            prefill_paths: None,
                        });
                        Self::schedule_os_open_hand_off(
                            Arc::clone(&this),
                            Some(final_queue),
                            None,
                        );
                    }
                }
                Ok(Err(err)) => {
                    this.lock().state = TranscribeState::Error;
                    this.emit_queue_state(
                        TranscribeState::Error,
                        Vec::new(),
                        None,
                        None,
                        Some(err),
                    );
                    if follow_up == TranscribeFollowUp::OsOpen {
                        Self::schedule_os_open_hand_off(Arc::clone(&this), None, None);
                    }
                }
                Err(err) => {
                    this.lock().state = TranscribeState::Error;
                    this.emit_queue_state(
                        TranscribeState::Error,
                        Vec::new(),
                        None,
                        None,
                        Some(format!("transcribe task failed: {err}")),
                    );
                    if follow_up == TranscribeFollowUp::OsOpen {
                        Self::schedule_os_open_hand_off(Arc::clone(&this), None, None);
                    }
                }
            }
        });

        Ok(())
    }

    fn store_os_open_handoff(&self, handoff: OsOpenHandoff) {
        self.lock().os_open_handoff = Some(handoff);
    }

    fn schedule_os_open_hand_off(
        this: Arc<Self>,
        final_queue: Option<Vec<TranscribeQueueItem>>,
        prefill_paths: Option<Vec<String>>,
    ) {
        tauri::async_runtime::spawn(async move {
            // Brief complete-hold so the popover can flash Done/Error before Upload opens.
            tokio::time::sleep(std::time::Duration::from_millis(450)).await;
            if let Err(err) = crate::open_transcribe_window(&this.app) {
                tracing::warn!(error = %err, "failed to open Upload after OS open");
            }
            // Upload may have just mounted — re-emit after a short beat so listeners exist.
            // Persistent hand-off via `take_os_open_handoff` covers slower mounts.
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            if let Some(queue) = final_queue.as_ref() {
                let _ = this.app.emit("upload://queue-sync", queue);
            }
            if let Some(paths) = prefill_paths.as_ref() {
                let _ = this.app.emit("upload://prefill-paths", paths);
            }
            crate::hide_upload_hud_window(&this.app);
        });
    }

    pub fn open_output_path(&self, path: &str) -> Result<(), String> {
        let canonical = std::fs::canonicalize(Path::new(path))
            .map_err(|e| format!("failed to resolve output path `{path}`: {e}"))?;
        if !canonical.is_file() {
            return Err(format!("`{}` is not a file", canonical.display()));
        }
        // Transcribe only ever writes `.md` transcripts. Restrict the OS "open" hand-off to that
        // extension so this command can't be coerced into launching an arbitrary file type
        // (e.g. an executable or `.app`) via the default handler.
        let is_markdown = canonical
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if !is_markdown {
            return Err("only transcript (.md) files can be opened".to_string());
        }
        // Confine to the configured save folder, matching `SettingsController::open_transcript`.
        // Batch transcribe runs can target a different output folder, but that folder isn't
        // persisted anywhere retrievable at open time, so save_folder is the only base we can
        // reliably confine to here.
        let save_folder = self.config.get().save_folder;
        let base = Path::new(&save_folder)
            .canonicalize()
            .map_err(|_| "save folder is not accessible".to_string())?;
        if !canonical.starts_with(&base) {
            return Err("transcript path is outside the configured save folder".to_string());
        }
        let open_with = self.config.get().open_with_app_path;
        self.output
            .open_file_for_user(canonical.to_string_lossy().as_ref(), open_with.as_deref())
    }

    fn run_batch(
        &self,
        inputs: Vec<TranscribeInputItem>,
        model_path: &Path,
        model_name: &str,
        output_folder: &Path,
        include_timestamps: bool,
        queue: &mut [TranscribeQueueItem],
    ) -> Result<Vec<TranscribeQueueItem>, String> {
        // Snapshot once: history records always go to the save folder; `.md` is an
        // independent opt-in (and may target a different output folder).
        let cfg = self.config.get();
        let save_folder = cfg.save_folder.clone();
        let markdown_on = cfg.save_transcripts_as_markdown;
        for (index, input) in inputs.iter().enumerate() {
            if queue.get(index).is_none() {
                continue;
            }
            queue[index].status = TranscribeItemStatus::Processing;
            queue[index].progress = 0.0;
            queue[index].error = None;
            // The per-item wait here is decode_input, not model loading.
            self.emit_queue_state(
                TranscribeState::Transcribing,
                queue.to_vec(),
                Some(overall_progress(queue)),
                Some(ProcessingStage::PreparingAudio),
                None,
            );

            let decoded = match self.input.decode_input(input) {
                Ok(decoded) => decoded,
                Err(err) => {
                    queue[index].status = TranscribeItemStatus::Error;
                    queue[index].error = Some(err);
                    queue[index].progress = 1.0;
                    self.emit_queue_state(
                        TranscribeState::Transcribing,
                        queue.to_vec(),
                        Some(overall_progress(queue)),
                        Some(ProcessingStage::TranscribingAudio),
                        None,
                    );
                    continue;
                }
            };

            let progress_reporter = {
                let app = self.app.clone();
                let item_id = queue[index].id.clone();
                move |p: f32| {
                    let _ = app.emit(
                        "transcribe://item-progress",
                        serde_json::json!({
                            "item_id": item_id,
                            "progress": p
                        }),
                    );
                }
            };
            let result = match run_post_capture_transcription(
                &self.model,
                PostCaptureInput {
                    profile: CaptureProfile::Upload,
                    audio: CaptureAudio {
                        mic_pcm_16k: &decoded.mic_pcm_16k,
                        speaker_pcm_16k: decoded.speaker_pcm_16k.as_deref(),
                    },
                    model_path,
                    speaker_evidence: Some(SpeakerEvidenceInput::DiarizeOnDemand(
                        self.diarization.as_ref(),
                    )),
                    abort: None,
                    on_model_loaded: None,
                },
                progress_reporter,
            ) {
                Ok(result) => result,
                Err(err) => {
                    queue[index].status = TranscribeItemStatus::Error;
                    queue[index].error = Some(err.to_string());
                    queue[index].progress = 1.0;
                    self.emit_queue_state(
                        TranscribeState::Transcribing,
                        queue.to_vec(),
                        Some(overall_progress(queue)),
                        Some(ProcessingStage::TranscribingAudio),
                        None,
                    );
                    continue;
                }
            };
            let crate::services::transcription::TranscriptResult {
                segments,
                speaker_blocks,
                dual_source,
                model_label,
                ..
            } = result;

            queue[index].progress = 0.98;
            self.emit_queue_state(
                TranscribeState::Transcribing,
                queue.to_vec(),
                Some(overall_progress(queue)),
                Some(ProcessingStage::WritingTranscript),
                None,
            );

            // Markdown is opt-in; write `.md` only when the toggle is on.
            let markdown_path = if markdown_on {
                let output_name = format!("{}_{}.md", slugify(&input.display_name), model_name);
                let transcript_dest = output_folder.join(output_name);
                let write_result = if speaker_blocks.is_empty() {
                    self.output.write_transcript(
                        &segments,
                        &[],
                        &input.display_name,
                        model_name,
                        include_timestamps,
                        &transcript_dest,
                    )
                } else {
                    let cfg = self.config.get();
                    self.output.write_speaker_blocks_transcript(
                        &speaker_blocks,
                        &input.display_name,
                        model_name,
                        &cfg.input_label,
                        &cfg.output_label,
                        &transcript_dest,
                    )
                };
                match write_result {
                    Ok(path) => Some(path),
                    Err(err) => {
                        queue[index].status = TranscribeItemStatus::Error;
                        queue[index].progress = 1.0;
                        queue[index].error = Some(err.to_string());
                        self.emit_queue_state(
                            TranscribeState::Transcribing,
                            queue.to_vec(),
                            Some(overall_progress(queue)),
                            Some(ProcessingStage::WritingTranscript),
                            None,
                        );
                        continue;
                    }
                }
            } else {
                None
            };

            // Persist the canonical record — always, regardless of the markdown toggle.
            let mut record = HistoryRecord::from_transcribe(
                input.display_name.clone(),
                model_label,
                segments.clone(),
                dual_source,
                input.source_path.to_string_lossy().into_owned(),
                markdown_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            );
            record.speaker_blocks = speaker_blocks;
            if let Err(e) = self.history.append(&save_folder, record) {
                tracing::warn!(error = %e, "failed to append transcribe history record");
            } else {
                self.app.emit("note://item-added", ()).ok();
            }

            queue[index].status = TranscribeItemStatus::Done;
            queue[index].progress = 1.0;
            queue[index].transcript_path = markdown_path.map(|p| p.to_string_lossy().to_string());
            queue[index].error = None;

            self.emit_queue_state(
                TranscribeState::Transcribing,
                queue.to_vec(),
                Some(overall_progress(queue)),
                Some(ProcessingStage::WritingTranscript),
                None,
            );
        }

        Ok(queue.to_vec())
    }

    fn emit_queue_state(
        &self,
        state: TranscribeState,
        items: Vec<TranscribeQueueItem>,
        progress: Option<f32>,
        processing_stage: Option<ProcessingStage>,
        error: Option<String>,
    ) {
        let mut event = TranscribeStateEvent::new(state, items);
        event.progress = progress;
        event.processing_stage = processing_stage;
        event.error = error;
        self.app.emit("transcribe://state-changed", event).ok();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn build_queue_items(inputs: &[TranscribeInputItem]) -> Vec<TranscribeQueueItem> {
    inputs
        .iter()
        .map(|input| TranscribeQueueItem {
            id: input.id.clone(),
            source_path: input.source_path.to_string_lossy().to_string(),
            display_name: input.display_name.clone(),
            source_type: input.source_type.clone(),
            duration_ms: input.duration_ms,
            status: TranscribeItemStatus::Queued,
            progress: 0.0,
            transcript_path: None,
            error: None,
        })
        .collect()
}

fn resolve_output_folder(
    output: &OutputService,
    config: &Config,
    output_folder: Option<&str>,
) -> Result<PathBuf, String> {
    let chosen = output_folder.unwrap_or(&config.save_folder).trim();
    if chosen.is_empty() {
        return Err("output folder cannot be empty".to_string());
    }
    let path = Path::new(chosen);
    if !path.is_absolute() {
        return Err(format!("output folder `{chosen}` must be absolute"));
    }
    output.ensure_output_dir(path).map_err(|e| e.to_string())
}

fn staged_os_audio_from_path(path: &str) -> StagedOsAudio {
    let display_name = Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
        .to_string();
    StagedOsAudio {
        path: path.to_string(),
        display_name,
    }
}

fn slugify(name: &str) -> String {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let mut slug: String = stem
        .chars()
        .map(|c| match c {
            ' ' => '_',
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            other => other,
        })
        .collect();
    if slug.is_empty() {
        slug = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    }
    slug
}

fn overall_progress(items: &[TranscribeQueueItem]) -> f32 {
    if items.is_empty() {
        return 0.0;
    }
    let total: f32 = items
        .iter()
        .map(|item| match item.status {
            TranscribeItemStatus::Done | TranscribeItemStatus::Error => 1.0,
            TranscribeItemStatus::Processing => item.progress.clamp(0.0, 1.0),
            TranscribeItemStatus::Queued => 0.0,
        })
        .sum();
    (total / items.len() as f32).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Config, TranscribeItemStatus, TranscribeQueueItem};

    fn make_queue_item(status: TranscribeItemStatus, progress: f32) -> TranscribeQueueItem {
        TranscribeQueueItem {
            id: "test".to_string(),
            source_path: "".to_string(),
            display_name: "".to_string(),
            source_type: crate::types::TranscribeSourceType::SingleAudio,
            duration_ms: 0,
            status,
            progress,
            transcript_path: None,
            error: None,
        }
    }

    #[test]
    fn overall_progress_empty_returns_zero() {
        assert_eq!(overall_progress(&[]), 0.0);
    }

    #[test]
    fn overall_progress_all_done() {
        let items = vec![
            make_queue_item(TranscribeItemStatus::Done, 1.0),
            make_queue_item(TranscribeItemStatus::Done, 1.0),
        ];
        assert_eq!(overall_progress(&items), 1.0);
    }

    #[test]
    fn overall_progress_all_queued() {
        let items = vec![
            make_queue_item(TranscribeItemStatus::Queued, 0.0),
            make_queue_item(TranscribeItemStatus::Queued, 0.0),
        ];
        assert_eq!(overall_progress(&items), 0.0);
    }

    #[test]
    fn overall_progress_mixed() {
        let items = vec![
            make_queue_item(TranscribeItemStatus::Done, 1.0),
            make_queue_item(TranscribeItemStatus::Queued, 0.0),
            make_queue_item(TranscribeItemStatus::Processing, 0.5),
            make_queue_item(TranscribeItemStatus::Error, 1.0),
        ];
        // (1.0 + 0.0 + 0.5 + 1.0) / 4 = 0.625
        let p = overall_progress(&items);
        assert!((p - 0.625).abs() < 1e-5, "expected 0.625, got {p}");
    }

    #[test]
    fn slugify_spaces_become_underscores() {
        assert_eq!(slugify("hello world"), "hello_world");
    }

    #[test]
    fn slugify_strips_extension() {
        assert_eq!(slugify("audio file.wav"), "audio_file");
    }

    #[test]
    fn slugify_replaces_forbidden_chars() {
        let slug = slugify("a/b\\c:d");
        assert!(!slug.contains('/') && !slug.contains('\\') && !slug.contains(':'));
    }

    #[test]
    fn resolve_output_folder_rejects_relative_path() {
        let tmp = tempfile::tempdir().unwrap();
        let output_svc = crate::services::output::OutputService::new();
        let config = Config {
            save_folder: tmp.path().to_string_lossy().to_string(),
            ..Config::default()
        };
        let result = resolve_output_folder(&output_svc, &config, Some("relative/path"));
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("must be absolute"));
    }

    #[test]
    fn resolve_output_folder_rejects_empty() {
        let output_svc = crate::services::output::OutputService::new();
        let config = Config {
            save_folder: String::new(),
            ..Config::default()
        };
        let result = resolve_output_folder(&output_svc, &config, None);
        assert!(result.is_err());
    }
}
