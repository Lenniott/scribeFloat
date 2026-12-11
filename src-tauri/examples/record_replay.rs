//! Replay a mono i16 WAV at capture cadence through Record's mic workers.
//! Usage: cargo run --example record_replay -- WAV OUTPUT_JSON [--warm]
use anyhow::{Context, Result};
use scribefloat_lib::services::{
    audio::{pcm_as_saved_wav, resample_linear},
    diarization::{DiarizationService, DIARIZATION_MODEL_FILENAME},
    model::ModelService,
    streaming_transcription::{LiveAsrHooks, StreamingTranscription},
    transcription::{
        run_post_capture_with_mic_segments, CaptureAudio, CaptureProfile, PostCaptureInput,
        SpeakerEvidenceInput,
    },
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SAMPLE_RATE: u32 = 16_000;

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    let mut args = std::env::args_os().skip(1);
    let wav = args.next().context("missing WAV input")?;
    let output = args.next().context("missing OUTPUT_JSON")?;
    let warm = match args.next() {
        None => false,
        Some(arg) if arg == "--warm" => true,
        _ => anyhow::bail!("expected WAV OUTPUT_JSON [--warm]"),
    };
    anyhow::ensure!(args.next().is_none(), "expected WAV OUTPUT_JSON [--warm]");
    let mut reader = hound::WavReader::open(wav)?;
    let spec = reader.spec();
    anyhow::ensure!(
        spec.channels == 1
            && spec.bits_per_sample == 16
            && spec.sample_format == hound::SampleFormat::Int,
        "fixture must be mono i16 WAV"
    );
    let samples = reader
        .samples::<i16>()
        .map(|sample| sample.map(|value| f32::from(value) / 32768.0))
        .collect::<Result<Vec<_>, _>>()?;
    let pcm = resample_linear(&samples, spec.sample_rate, SAMPLE_RATE);
    anyhow::ensure!(!pcm.is_empty(), "WAV has no samples");
    let saved_pcm = pcm_as_saved_wav(&pcm);
    let model_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bundled-models");
    let diarizer = DiarizationService::new(model_dir.join(DIARIZATION_MODEL_FILENAME));
    let model = ModelService::new(model_dir);
    let model_path = model.default_model_path();
    if warm {
        model.preload_context(&model_path);
    }

    let recording = Instant::now();
    let phrase_events = Arc::new(Mutex::new(Vec::new()));
    let events = Arc::clone(&phrase_events);
    let asr = StreamingTranscription::start(
        Arc::clone(&model),
        model_path.clone(),
        LiveAsrHooks {
            on_phrase_committed: Some(Arc::new(move |segments| {
                events.lock().unwrap().push(serde_json::json!({
                    "ready_ms": recording.elapsed().as_secs_f64() * 1000.0,
                    "segments": segments,
                }));
            })),
            ..Default::default()
        },
    )?;
    let diarization = diarizer.start_live_session();
    let diarization_tap = diarization.as_ref().map(|worker| worker.tap());
    let asr_tap = asr.tap();
    let mut fed = 0;
    for packet in pcm.chunks(1280) {
        fed += packet.len();
        let due = Duration::from_secs_f64(fed as f64 / f64::from(SAMPLE_RATE));
        std::thread::sleep(due.saturating_sub(recording.elapsed()));
        asr_tap(packet);
        if let Some(tap) = &diarization_tap {
            tap(packet);
        }
    }
    let stop = Instant::now();
    drop(asr_tap);
    drop(diarization_tap);
    let ranges = diarization.and_then(|worker| worker.finish());
    let diarization_drained_ms = stop.elapsed().as_secs_f64() * 1000.0;
    let (live_segments, asr_fallback) = match asr.finish() {
        Ok(result) => (Some(result.segments), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let workers_drained_ms = stop.elapsed().as_secs_f64() * 1000.0;
    let result = run_post_capture_with_mic_segments(
        &model,
        PostCaptureInput {
            profile: CaptureProfile::Record,
            audio: CaptureAudio {
                mic_pcm_16k: &saved_pcm,
                speaker_pcm_16k: None,
            },
            model_path: &model_path,
            speaker_evidence: ranges.as_deref().map(SpeakerEvidenceInput::LiveRanges),
            abort: None,
            on_model_loaded: None,
        },
        live_segments.clone(),
        |_| {},
    )?;
    let assembled_ms = stop.elapsed().as_secs_f64() * 1000.0;
    let events = phrase_events.lock().unwrap();
    let report = serde_json::json!({
        "preloaded_whisper": warm,
        "audio_ms": fed as f64 / f64::from(SAMPLE_RATE) * 1000.0,
        "diarization_drained_ms": diarization_drained_ms,
        "workers_drained_ms": workers_drained_ms,
        "stop_to_assembled_ms": assembled_ms,
        "asr_fallback": asr_fallback,
        "phrase_events": *events,
        "raw_live_segments": live_segments,
        "diarization_ranges": ranges,
        "segments": result.segments,
        "speaker_blocks": result.speaker_blocks,
    });
    std::fs::write(output, serde_json::to_vec_pretty(&report)?)?;
    eprintln!(
        "assembled {} lines in {assembled_ms:.1} ms after Stop",
        result.segments.len()
    );
    Ok(())
}
