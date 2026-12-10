//! Nemotron-3 speaker diarization: anonymous "who spoke when" spans.
//!
//! Owns the ONNX model lifetime; controllers never touch inference directly.
//! Two capabilities behind small traits so the transcription seam and the live
//! worker loop are testable without model files:
//! - [`Diarizer`]: one full-audio pass (Upload).
//! - [`StreamingDiarizer`]: incremental feed/flush (live Record worker).
//!
//! No identity, no embeddings: output is [`DiarizationRange`] slots 0..=7.

use crate::services::bundled_models;
use crate::types::DiarizationRange;
use anyhow::{anyhow, Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DIARIZATION_MODEL_FILENAME: &str = "nemotron3_diar_v3.onnx";

/// Verified lowercase-hex SHA-256 of the bundled Nemotron-3 ONNX
/// (see scripts/fetch-bundled-models.sh).
pub const DIARIZATION_MODEL_SHA256: &str =
    "c32d6056f1ca52bdd50a74e1e7c66d91e5147bc29f19ffa4c39cbe5452397d15";

/// Pre-Nemotron Sortformer v2 filename — deleted from app-data on upgrade so the
/// old ~469 MB file does not linger beside the new model.
const LEGACY_SORTFORMER_FILENAME: &str = "diar_streaming_sortformer_4spk-v2.onnx";

/// Nemotron emits sample offsets at 16 kHz; the app timeline is ms.
fn samples_to_ms(samples: u64) -> u64 {
    samples * 1_000 / 16_000
}

/// Map one diarization span (16 kHz sample offsets) into the app's ms timeline.
fn range_from_samples(speaker_id: usize, start_samples: u64, end_samples: u64) -> DiarizationRange {
    DiarizationRange {
        speaker_id: speaker_id.min(u8::MAX as usize) as u8,
        start_ms: samples_to_ms(start_samples),
        end_ms: samples_to_ms(end_samples),
    }
}

/// Post-process thresholds formerly exposed as `DiarizationConfig::callhome()`
/// on parakeet-rs 0.3.6. DIHARD3-style sensitivity was tried and reverted
/// (2026-07-17) — it split single speakers into phantom slots. CallHome
/// occasionally under-counts a brief speaker, which is the safer failure mode.
fn diarization_postprocess_config() -> parakeet_rs::sortformer::DiarizationConfig {
    parakeet_rs::sortformer::DiarizationConfig {
        onset: 0.641,
        offset: 0.561,
        pad_onset: 0.229,
        pad_offset: 0.079,
        min_duration_on: 0.511,
        min_duration_off: 0.296,
        median_window: 11,
    }
}

/// Full-audio diarization capability (Upload path). `Err` degrades to a plain
/// transcript at the seam; it never fails the note.
pub trait Diarizer: Sync {
    fn diarize(&self, pcm_16k: &[f32]) -> Result<Vec<DiarizationRange>>;
}

/// Incremental diarization capability driving the live Record worker.
/// Implementations buffer internally and may return zero ranges per feed.
pub trait StreamingDiarizer: Send {
    fn feed(&mut self, pcm_16k: &[f32]) -> Result<Vec<DiarizationRange>>;
    fn flush(&mut self) -> Result<Vec<DiarizationRange>>;
}

/// Drain the PCM channel into the diarizer until every sender is dropped, then
/// flush. First inference error aborts the loop — the recording itself is
/// never affected, the caller just gets no speaker evidence.
fn run_worker_loop(
    diarizer: &mut dyn StreamingDiarizer,
    rx: std::sync::mpsc::Receiver<Vec<f32>>,
) -> Result<Vec<DiarizationRange>> {
    let mut ranges = Vec::new();
    while let Ok(pcm) = rx.recv() {
        ranges.extend(diarizer.feed(&pcm)?);
    }
    ranges.extend(diarizer.flush()?);
    Ok(ranges)
}

/// A live diarization worker attached to one recording session. PCM flows in
/// through [`Self::tap`]; results come back from [`Self::finish`].
pub struct LiveDiarization {
    tx: std::sync::mpsc::Sender<Vec<f32>>,
    handle: std::thread::JoinHandle<Result<Vec<DiarizationRange>>>,
}

impl LiveDiarization {
    fn spawn<D, F>(make_diarizer: F) -> Self
    where
        D: StreamingDiarizer + 'static,
        F: FnOnce() -> Result<D> + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
        let handle = std::thread::Builder::new()
            .name("live-diarization".into())
            .spawn(move || {
                // Model load happens here, not on the caller: early PCM just
                // buffers in the channel until the diarizer is ready.
                let mut diarizer = make_diarizer()?;
                run_worker_loop(&mut diarizer, rx)
            })
            .expect("spawn live-diarization thread");
        Self { tx, handle }
    }

    /// Cheap PCM forwarder for the audio writer thread's 16 kHz tap. Send
    /// errors are ignored: a dead worker must never disturb WAV writes.
    pub fn tap(&self) -> crate::services::audio::Pcm16kTap {
        let tx = self.tx.clone();
        Arc::new(move |pcm_16k: &[f32]| {
            let _ = tx.send(pcm_16k.to_vec());
        })
    }

    /// Close the channel, wait for the final flush, and return the ranges.
    /// `None` on any worker failure (degrade to a plain transcript).
    ///
    /// Callers must drop every tap clone first — for Record that means calling
    /// this only after `MicSession::stop_and_finalize()` joins the writer
    /// thread — or the worker never sees the channel close and this deadlocks.
    pub fn finish(self) -> Option<Vec<DiarizationRange>> {
        drop(self.tx);
        match self.handle.join() {
            Ok(Ok(ranges)) => Some(ranges),
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "live diarization failed — saving plain transcript");
                None
            }
            Err(_) => {
                tracing::warn!("live diarization worker panicked — saving plain transcript");
                None
            }
        }
    }

    /// Discard the session (recording cancelled). Joins the worker so its
    /// ONNX state is released promptly.
    pub fn cancel(self) {
        drop(self.tx);
        let _ = self.handle.join();
    }
}

pub struct DiarizationService {
    model_path: PathBuf,
    /// Installed app resource dir for offline restore. `None` in unit tests.
    resource_dir: Option<PathBuf>,
}

impl DiarizationService {
    pub fn new(model_path: PathBuf) -> Arc<Self> {
        Self::with_resource_dir(model_path, None)
    }

    pub fn with_resource_dir(model_path: PathBuf, resource_dir: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            model_path,
            resource_dir,
        })
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    /// Present and non-empty. Dev builds ship 0-byte placeholder resources, so
    /// zero-length files count as missing. Does not imply SHA-256 trust — use
    /// [`Self::model_integrity_ok`] / [`Self::ensure_model`] before load.
    pub fn model_available(&self) -> bool {
        std::fs::metadata(&self.model_path)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false)
    }

    /// Whether the on-disk diarization file matches the bundled SHA-256.
    pub fn model_integrity_ok(&self) -> bool {
        if !self.model_available() {
            return false;
        }
        bundled_models::file_sha256_hex(&self.model_path)
            .map(|actual| actual == DIARIZATION_MODEL_SHA256.to_ascii_lowercase())
            .unwrap_or(false)
    }

    /// Offline-restore from the signed app bundle when the writable copy is bad.
    ///
    /// Checks the cached (mtime, size) fingerprint first — same pattern as Whisper's
    /// `model_integrity_ok_cached` — so a recording start doesn't re-hash this file
    /// (streamed SHA-256 over the full ONNX model) on every single call.
    pub fn ensure_model(&self) -> bool {
        self.purge_legacy_sortformer();
        if !bundled_models::dest_needs_bundle_restore_cached(
            &self.model_path,
            DIARIZATION_MODEL_SHA256,
        ) {
            return true;
        }
        bundled_models::ensure_bundled_file(
            self.resource_dir.as_deref(),
            &self.model_path,
            DIARIZATION_MODEL_FILENAME,
            DIARIZATION_MODEL_SHA256,
        )
    }

    /// Drop the retired Sortformer v2 weights from the writable models dir.
    fn purge_legacy_sortformer(&self) {
        let Some(dir) = self.model_path.parent() else {
            return;
        };
        let legacy = dir.join(LEGACY_SORTFORMER_FILENAME);
        if legacy.is_file() {
            if let Err(err) = std::fs::remove_file(&legacy) {
                tracing::warn!(
                    path = %legacy.display(),
                    error = %err,
                    "failed to remove legacy Sortformer diarization model"
                );
            } else {
                tracing::info!(
                    path = %legacy.display(),
                    "removed legacy Sortformer diarization model"
                );
            }
        }
        let legacy_integrity = dir.join(format!(".{LEGACY_SORTFORMER_FILENAME}.integrity"));
        let _ = std::fs::remove_file(legacy_integrity);
    }

    /// Spawn the live worker for one recording, or `None` when the model file
    /// is missing or empty (recording proceeds without speaker labels). Integrity
    /// restore and ONNX load run inside the worker via [`Self::load_engine`]
    /// while early PCM buffers in the channel, so Record start never blocks on
    /// SHA-256 or model IO. If load fails in the worker, [`LiveDiarization::finish`]
    /// returns `None` and the note saves as a plain transcript.
    pub fn start_live_session(self: &Arc<Self>) -> Option<LiveDiarization> {
        if !self.model_available() {
            tracing::info!("diarization model missing — recording without speaker labels");
            return None;
        }
        let service = Arc::clone(self);
        Some(LiveDiarization::spawn(move || {
            Ok(NemotronStreaming {
                inner: service.load_engine(true)?,
            })
        }))
    }

    fn load_engine(&self, live: bool) -> Result<parakeet_rs::sortformer::Sortformer> {
        if !self.ensure_model() {
            if !self.model_available() {
                anyhow::bail!(
                    "diarization model missing: {}. Reinstall the app to restore bundled models.",
                    self.model_path.display()
                );
            }
            anyhow::bail!(
                "diarization model failed integrity check. Reinstall the app to restore bundled models."
            );
        }
        let mut engine = parakeet_rs::sortformer::Sortformer::with_config(
            &self.model_path,
            None,
            diarization_postprocess_config(),
        )
        .map_err(|e| anyhow::anyhow!("failed to load diarization model: {e}"))?;
        // Live Record needs low buffer latency so feed()/flush() keep up during
        // capture. Upload's one-shot diarize() uses the offline profile (better
        // accuracy, fewer steps).
        let profile = if live {
            parakeet_rs::sortformer::StreamingProfile::low_latency()
        } else {
            parakeet_rs::sortformer::StreamingProfile::offline()
        };
        engine
            .set_profile(profile)
            .map_err(|e| anyhow::anyhow!("failed to set diarization streaming profile: {e}"))?;
        Ok(engine)
    }
}

/// Adapts the parakeet-rs Sortformer streaming API to [`StreamingDiarizer`],
/// converting sample offsets (absolute across feeds) to ms.
struct NemotronStreaming {
    inner: parakeet_rs::sortformer::Sortformer,
}

impl StreamingDiarizer for NemotronStreaming {
    fn feed(&mut self, pcm_16k: &[f32]) -> Result<Vec<DiarizationRange>> {
        let segments = self
            .inner
            .feed(pcm_16k)
            .map_err(|e| anyhow!("diarization feed failed: {e}"))?;
        Ok(segments
            .iter()
            .map(|s| range_from_samples(s.speaker_id, s.start, s.end))
            .collect())
    }

    fn flush(&mut self) -> Result<Vec<DiarizationRange>> {
        let segments = self
            .inner
            .flush()
            .map_err(|e| anyhow!("diarization flush failed: {e}"))?;
        Ok(segments
            .iter()
            .map(|s| range_from_samples(s.speaker_id, s.start, s.end))
            .collect())
    }
}

impl Diarizer for DiarizationService {
    fn diarize(&self, pcm_16k: &[f32]) -> Result<Vec<DiarizationRange>> {
        // Loaded per call and dropped after: Upload passes are rare, and the
        // engine holds hundreds of MB we don't want resident between notes.
        let mut engine = self.load_engine(false)?;
        let segments = engine
            .diarize(pcm_16k.to_vec(), 16_000, 1)
            .map_err(|e| anyhow::anyhow!("diarization failed: {e}"))
            .context("full-audio diarization pass")?;
        Ok(segments
            .iter()
            .map(|s| range_from_samples(s.speaker_id, s.start, s.end))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service_in(dir: &std::path::Path) -> Arc<DiarizationService> {
        DiarizationService::new(dir.join(DIARIZATION_MODEL_FILENAME))
    }

    #[test]
    fn samples_to_ms_converts_16k_sample_offsets() {
        assert_eq!(samples_to_ms(0), 0);
        assert_eq!(samples_to_ms(16_000), 1_000);
        assert_eq!(samples_to_ms(8_000), 500);
        // 93-minute recording offset: no overflow, exact division not required.
        assert_eq!(samples_to_ms(89_457_060), 5_591_066);
    }

    #[test]
    fn range_from_samples_maps_speaker_and_times() {
        let range = range_from_samples(2, 32_000, 48_000);
        assert_eq!(
            range,
            DiarizationRange {
                speaker_id: 2,
                start_ms: 2_000,
                end_ms: 3_000,
            }
        );
    }

    #[test]
    fn model_available_false_when_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!service_in(dir.path()).model_available());
    }

    #[test]
    fn model_available_false_for_zero_byte_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"").unwrap();
        assert!(!service_in(dir.path()).model_available());
    }

    #[test]
    fn model_available_true_for_non_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"onnx").unwrap();
        assert!(service_in(dir.path()).model_available());
    }

    #[test]
    fn model_integrity_rejects_non_empty_wrong_bytes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"onnx").unwrap();
        let svc = service_in(dir.path());
        assert!(svc.model_available());
        assert!(!svc.model_integrity_ok());
        assert!(!svc.ensure_model()); // no resource_dir to heal from
    }

    #[test]
    fn ensure_model_trusts_cached_fingerprint_without_rehashing() {
        let dir = tempfile::tempdir().unwrap();
        let model_path = dir.path().join(DIARIZATION_MODEL_FILENAME);
        std::fs::write(&model_path, b"not-real-onnx-bytes").unwrap();
        let meta = std::fs::metadata(&model_path).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u64;
        let size = meta.len();
        let cache_path = dir
            .path()
            .join(format!(".{DIARIZATION_MODEL_FILENAME}.integrity"));
        std::fs::write(
            &cache_path,
            format!(
                "{mtime}:{size}:{}",
                DIARIZATION_MODEL_SHA256.to_ascii_lowercase()
            ),
        )
        .unwrap();

        let svc = service_in(dir.path());
        // Content doesn't actually hash to DIARIZATION_MODEL_SHA256, but the fingerprint
        // cache already attests this exact (mtime, size) as verified — ensure_model must
        // trust that and skip the expensive re-hash, same as Whisper's cached path.
        assert!(svc.ensure_model());
    }

    #[test]
    fn ensure_model_false_when_resource_cannot_heal() {
        let dir = tempfile::tempdir().unwrap();
        let resource = dir.path().join("resources");
        let models = dir.path().join("models");
        std::fs::create_dir_all(&resource).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(models.join(DIARIZATION_MODEL_FILENAME), b"corrupt").unwrap();
        let svc = DiarizationService::with_resource_dir(
            models.join(DIARIZATION_MODEL_FILENAME),
            Some(resource),
        );
        // Empty/missing resource cannot heal; restore covered in bundled_models tests.
        assert!(!svc.ensure_model());
        assert!(!svc.model_integrity_ok());
    }

    #[test]
    fn diarize_errors_when_model_missing() {
        let dir = tempfile::tempdir().unwrap();
        let svc = service_in(dir.path());
        let err = svc.diarize(&[0.0; 16_000]).unwrap_err();
        assert!(err.to_string().contains("diarization model"), "{err}");
    }

    #[test]
    fn diarize_errors_when_model_fails_integrity() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"not-onnx").unwrap();
        let svc = service_in(dir.path());
        let err = svc.diarize(&[0.0; 16_000]).unwrap_err();
        assert!(err.to_string().contains("integrity check"), "{err}");
    }

    /// Scripted streaming diarizer: one canned response per feed, then a
    /// canned flush. `Err` entries simulate mid-stream inference failure.
    struct FakeStreaming {
        feeds: std::sync::Mutex<std::collections::VecDeque<Result<Vec<DiarizationRange>>>>,
        flush: std::sync::Mutex<Option<Result<Vec<DiarizationRange>>>>,
        flushed: Arc<std::sync::atomic::AtomicBool>,
    }

    impl FakeStreaming {
        fn new(
            feeds: Vec<Result<Vec<DiarizationRange>>>,
            flush: Result<Vec<DiarizationRange>>,
        ) -> (Self, Arc<std::sync::atomic::AtomicBool>) {
            let flushed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            (
                Self {
                    feeds: std::sync::Mutex::new(feeds.into()),
                    flush: std::sync::Mutex::new(Some(flush)),
                    flushed: Arc::clone(&flushed),
                },
                flushed,
            )
        }
    }

    impl StreamingDiarizer for FakeStreaming {
        fn feed(&mut self, _pcm_16k: &[f32]) -> Result<Vec<DiarizationRange>> {
            self.feeds
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(Vec::new()))
        }

        fn flush(&mut self) -> Result<Vec<DiarizationRange>> {
            self.flushed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            self.flush.lock().unwrap().take().unwrap_or(Ok(Vec::new()))
        }
    }

    fn r(speaker_id: u8, start_ms: u64, end_ms: u64) -> DiarizationRange {
        DiarizationRange {
            speaker_id,
            start_ms,
            end_ms,
        }
    }

    #[test]
    fn worker_loop_accumulates_feeds_then_flush() {
        let (mut fake, _) = FakeStreaming::new(
            vec![
                Ok(vec![r(0, 0, 900)]),
                Ok(vec![]),
                Ok(vec![r(1, 900, 2_000)]),
            ],
            Ok(vec![r(0, 2_000, 2_500)]),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..3 {
            tx.send(vec![0.0f32; 160]).unwrap();
        }
        drop(tx);
        let ranges = run_worker_loop(&mut fake, rx).unwrap();
        assert_eq!(
            ranges,
            vec![r(0, 0, 900), r(1, 900, 2_000), r(0, 2_000, 2_500)]
        );
    }

    #[test]
    fn worker_loop_stops_at_first_feed_error_without_flushing() {
        let (mut fake, flushed) = FakeStreaming::new(
            vec![Ok(vec![r(0, 0, 900)]), Err(anyhow!("onnx died"))],
            Ok(vec![]),
        );
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 0..3 {
            tx.send(vec![0.0f32; 160]).unwrap();
        }
        drop(tx);
        assert!(run_worker_loop(&mut fake, rx).is_err());
        assert!(!flushed.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn worker_loop_flush_only_when_no_pcm_arrives() {
        let (mut fake, flushed) = FakeStreaming::new(vec![], Ok(vec![r(2, 0, 100)]));
        let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
        drop(tx);
        let ranges = run_worker_loop(&mut fake, rx).unwrap();
        assert_eq!(ranges, vec![r(2, 0, 100)]);
        assert!(flushed.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn live_session_tap_feeds_worker_and_finish_returns_ranges() {
        let live = LiveDiarization::spawn(|| {
            Ok(FakeStreaming::new(vec![Ok(vec![r(0, 0, 500)])], Ok(vec![r(1, 500, 900)])).0)
        });
        let tap = live.tap();
        tap(&[0.0f32; 160]);
        drop(tap);
        let ranges = live.finish().expect("worker result");
        assert_eq!(ranges, vec![r(0, 0, 500), r(1, 500, 900)]);
    }

    #[test]
    fn live_session_finish_is_none_when_worker_errors() {
        let live = LiveDiarization::spawn(|| {
            Ok(FakeStreaming::new(vec![Err(anyhow!("onnx died"))], Ok(vec![])).0)
        });
        let tap = live.tap();
        tap(&[0.0f32; 160]);
        drop(tap);
        assert!(live.finish().is_none());
    }

    #[test]
    fn live_session_finish_is_none_when_model_load_fails() {
        let live = LiveDiarization::spawn(|| -> Result<FakeStreaming> { Err(anyhow!("no model")) });
        // PCM sent while the loader is failing must not panic or block.
        let tap = live.tap();
        tap(&[0.0f32; 160]);
        drop(tap);
        assert!(live.finish().is_none());
    }

    #[test]
    fn live_session_cancel_joins_quietly() {
        let live = LiveDiarization::spawn(|| Ok(FakeStreaming::new(vec![], Ok(vec![])).0));
        let tap = live.tap();
        tap(&[0.0f32; 160]);
        drop(tap);
        live.cancel();
    }

    #[test]
    fn start_live_session_none_when_model_missing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(service_in(dir.path()).start_live_session().is_none());
    }

    #[test]
    fn start_live_session_none_for_zero_byte_placeholder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"").unwrap();
        assert!(service_in(dir.path()).start_live_session().is_none());
    }

    /// Caller must not run `ensure_model` (expensive SHA-256). Integrity is
    /// checked on the worker; a corrupt file still spawns so capture never blocks.
    #[test]
    fn start_live_session_spawns_without_caller_integrity_check() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DIARIZATION_MODEL_FILENAME), b"onnx").unwrap();
        let svc = service_in(dir.path());
        assert!(!svc.ensure_model());
        let live = svc
            .start_live_session()
            .expect("non-empty model file should spawn worker without caller-side ensure_model");
        assert!(live.finish().is_none());
    }

    /// Manual smoke test against the real model. Run with:
    /// `DIARIZATION_MODEL=/path/to/nemotron3_diar_v3.onnx cargo test -- --ignored diarize_real_model`
    #[test]
    #[ignore]
    fn diarize_real_model_returns_ranges_for_speech() {
        let model = std::env::var("DIARIZATION_MODEL").expect("set DIARIZATION_MODEL");
        let svc = DiarizationService::new(PathBuf::from(model));
        assert!(svc.model_available());
        // 10 s of alternating 200 Hz / 400 Hz tone bursts is enough for the
        // model to emit at least one span without needing a fixture WAV.
        let mut pcm = vec![0.0f32; 160_000];
        for (i, s) in pcm.iter_mut().enumerate() {
            let t = i as f32 / 16_000.0;
            let hz = if (t as usize) % 4 < 2 { 200.0 } else { 400.0 };
            *s = (t * hz * std::f32::consts::TAU).sin() * 0.4;
        }
        let ranges = svc.diarize(&pcm).unwrap();
        for r in &ranges {
            assert!(r.speaker_id < 8);
            assert!(r.end_ms > r.start_ms);
            assert!(r.end_ms <= 10_000);
        }
    }

    #[test]
    fn ensure_model_purges_legacy_sortformer_weights() {
        let dir = tempfile::tempdir().unwrap();
        let models = dir.path();
        std::fs::write(models.join(LEGACY_SORTFORMER_FILENAME), b"old-onnx").unwrap();
        std::fs::write(
            models.join(format!(".{LEGACY_SORTFORMER_FILENAME}.integrity")),
            b"stale",
        )
        .unwrap();
        let svc = DiarizationService::new(models.join(DIARIZATION_MODEL_FILENAME));
        let _ = svc.ensure_model();
        assert!(!models.join(LEGACY_SORTFORMER_FILENAME).exists());
        assert!(!models
            .join(format!(".{LEGACY_SORTFORMER_FILENAME}.integrity"))
            .exists());
    }
}
