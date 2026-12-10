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
    let wav = PathBuf::from(args.next().expect("usage: diar_v2 <wav16k> <model.onnx>"));
    let model = PathBuf::from(args.next().expect("usage: diar_v2 <wav16k> <model.onnx>"));

    let mut reader = hound::WavReader::open(&wav)?;
    let spec = reader.spec();
    assert_eq!(spec.sample_rate, 16_000, "expected 16 kHz wav");
    assert_eq!(spec.channels, 1, "expected mono wav");
    let pcm: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>()?,
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / 32768.0))
            .collect::<Result<_, _>>()?,
    };

    let mut diarizer = parakeet_rs::sortformer::Sortformer::with_config(
        &model,
        None,
        parakeet_rs::sortformer::DiarizationConfig::callhome(),
    )?;
    let segments = diarizer.diarize(pcm, 16_000, 1)?;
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
            "model": "sortformer-v2",
            "ranges": ranges,
        }))?
    );
    Ok(())
}