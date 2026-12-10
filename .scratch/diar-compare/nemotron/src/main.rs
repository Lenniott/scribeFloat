use serde::Serialize;
use std::env;
use std::path::PathBuf;

#[derive(Serialize)]
struct Range {
    speaker_id: usize,
    start_ms: u64,
    end_ms: u64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let wav = PathBuf::from(args.next().expect("wav"));
    let model = PathBuf::from(args.next().expect("model"));
    let mode = args.next().unwrap_or_else(|| "offline".into());

    let mut reader = hound::WavReader::open(&wav)?;
    let spec = reader.spec();
    let pcm: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / 32768.0))
            .collect::<Result<_, _>>()?,
    };

    let config = parakeet_rs::sortformer::DiarizationConfig {
        onset: 0.641,
        offset: 0.561,
        pad_onset: 0.229,
        pad_offset: 0.079,
        min_duration_on: 0.511,
        min_duration_off: 0.296,
        median_window: 11,
    };
    let mut diarizer = parakeet_rs::sortformer::Sortformer::with_config(&model, None, config)?;
    let segments = if mode == "live" {
        use parakeet_rs::sortformer::StreamingProfile;
        diarizer.set_profile(StreamingProfile::low_latency())?;
        let mut out = Vec::new();
        // Simulate ~0.5s mic taps
        let step = 8_000;
        for chunk in pcm.chunks(step) {
            out.extend(diarizer.feed(chunk)?);
        }
        out.extend(diarizer.flush()?);
        out
    } else {
        diarizer.diarize(pcm, 16_000, 1)?
    };
    let ranges: Vec<Range> = segments
        .iter()
        .map(|s| Range {
            speaker_id: s.speaker_id,
            start_ms: s.start * 1000 / 16_000,
            end_ms: s.end * 1000 / 16_000,
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "model": format!("nemotron3-v3-{mode}"),
            "ranges": ranges,
        }))?
    );
    Ok(())
}
