//! Download and transcribe a 16 kHz mono PCM WAV without any external runtime.
//! cargo run --release -p ime-speech --example transcribe -- CACHE AUDIO.wav tiny cpu
use ime_core::Language;
use ime_speech::{Backend, DownloadProgress, ModelId, Precision, SpeechEngine};
use std::{error::Error, time::Instant};
struct Progress;
impl DownloadProgress for Progress {
    fn update(&self, _: u64, _: u64) -> bool {
        true
    }
}
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 5 {
        return Err("Usage: transcribe CACHE AUDIO.wav tiny|small|medium|tiny-ja|small-ja|tiny-zh cpu|vulkan|hexagon|auto".into());
    }
    let id = match args[3].as_str() {
        "tiny" => ModelId::EnglishTiny,
        "medium" => ModelId::EnglishMedium,
        "small" => ModelId::EnglishSmall,
        "tiny-ja" => ModelId::JapaneseTiny,
        "small-ja" => ModelId::JapaneseSmall,
        "tiny-zh" => ModelId::ChineseTiny,
        _ => return Err("Unknown model".into()),
    };
    let backend = match args[4].as_str() {
        "cpu" => Backend::Cpu,
        "vulkan" => Backend::Vulkan,
        "auto" => Backend::Auto,
        "hexagon" => Backend::Hexagon,
        "qnn" => Backend::Qnn,
        _ => return Err("Unknown backend".into()),
    };
    let mut wav = hound::WavReader::open(&args[2])?;
    let spec = wav.spec();
    if spec.channels != 1
        || spec.sample_rate != 16000
        || spec.bits_per_sample != 16
        || spec.sample_format != hound::SampleFormat::Int
    {
        return Err("Expected 16 kHz mono signed 16-bit PCM WAV".into());
    }
    let samples = wav
        .samples::<i16>()
        .map(|x| x.map(|x| x as f32 / 32768.))
        .collect::<Result<Vec<_>, _>>()?;
    let engine = SpeechEngine::new(args[1].clone());
    engine.download(id, Box::new(Progress))?;
    for pass in 1..=2 {
        let start = Instant::now();
        let result = engine.transcribe(
            id,
            backend,
            Precision::Auto,
            match id {
                ModelId::JapaneseTiny | ModelId::JapaneseSmall => Language::Japanese,
                ModelId::ChineseTiny => Language::Chinese,
                _ => Language::Latin,
            },
            samples.clone(),
        )?;
        println!(
            "{pass}: {:?} ({:.2}s): {}",
            result.backend,
            start.elapsed().as_secs_f64(),
            result.text
        );
    }
    Ok(())
}
