use crate::{Backend, ModelId, Precision, SpeechEngine, SpeechError, failed};
use ime_core::Language;
use std::sync::{Arc, Mutex};

const RATE: usize = 16_000;
const FRAME: usize = RATE / 100;
const PAUSE: usize = RATE * 7 / 10;
const WINDOW: usize = RATE * 12;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct SpeechUpdate {
    /// Full transcript for this recording. Replace the previous hypothesis.
    pub text: String,
    pub is_final: bool,
    /// Stable utterances already committed; provisional_text may be revised.
    pub committed_text: String,
    pub provisional_text: String,
    pub revision: u64,
}

#[derive(Default)]
struct Audio {
    samples: Vec<f32>,
    closed: bool,
    processed: usize,
    committed: String,
    partial: String,
    revision: u64,
    context: String,
}

struct Chunk {
    samples: Vec<f32>,
    seal: bool,
    voiced: bool,
}

impl Audio {
    fn chunk(&self) -> Option<Chunk> {
        if self.samples.is_empty() {
            return None;
        }
        let mut voiced = false;
        let mut quiet = 0;
        let mut end = self.samples.len().min(WINDOW);
        let mut seal = self.closed || self.samples.len() >= WINDOW;
        let energy: Vec<_> = self.samples[..end]
            .chunks(FRAME)
            .map(|frame| (frame.iter().map(|x| x * x).sum::<f32>() / frame.len() as f32).sqrt())
            .collect();
        // Keep quiet, close-miked and normalized recordings intact. A fixed
        // -50 dB gate discarded nearly every frame of the Japanese fixture.
        // Digital silence stays below the floor; loud input keeps the old gate.
        let threshold = energy
            .iter()
            .copied()
            .fold(0f32, f32::max)
            .mul_add(0.03, 0.)
            .clamp(0.00005, 0.003);
        for (i, rms) in energy.into_iter().enumerate() {
            if rms >= threshold {
                voiced = true;
                quiet = 0;
            } else {
                quiet += FRAME.min(end - i * FRAME);
            }
            if quiet >= PAUSE {
                end = ((i + 1) * FRAME).min(end);
                seal = true;
                break;
            }
        }
        // Inference consumes the latest audio, never a backlog of old snapshots.
        if !seal && end < self.processed + RATE {
            return None;
        }
        Some(Chunk {
            samples: self.samples[..end].to_vec(),
            seal,
            voiced,
        })
    }

    fn accept(&mut self, chunk: &Chunk, text: String, language: Language) -> SpeechUpdate {
        self.revision += 1;
        self.partial = text;
        if chunk.seal {
            if !self.partial.is_empty() {
                if !self.committed.is_empty() && language == Language::Latin {
                    self.committed.push(' ');
                }
                self.committed.push_str(&self.partial);
            }
            self.partial.clear();
            self.samples.drain(..chunk.samples.len());
            self.processed = 0;
        } else {
            self.processed = chunk.samples.len();
        }
        let separator = if language == Language::Latin
            && !self.committed.is_empty()
            && !self.partial.is_empty()
        {
            " "
        } else {
            ""
        };
        SpeechUpdate {
            text: format!("{}{separator}{}", self.committed, self.partial),
            is_final: self.closed && self.samples.is_empty(),
            committed_text: self.committed.clone(),
            provisional_text: self.partial.clone(),
            revision: self.revision,
        }
    }
}

/// Audio capture may append concurrently with inference. Only the small audio
/// buffer is locked during append; model inference never holds that lock.
#[cfg_attr(feature = "bindings", derive(uniffi::Object))]
pub struct SpeechStream {
    engine: Arc<SpeechEngine>,
    model: ModelId,
    language: Language,
    backend: Backend,
    precision: Precision,
    audio: Mutex<Audio>,
    inference: Mutex<()>,
}

impl SpeechStream {
    pub(crate) fn new(
        engine: Arc<SpeechEngine>,
        model: ModelId,
        language: Language,
        backend: Backend,
        precision: Precision,
    ) -> Self {
        Self {
            engine,
            model,
            language,
            backend,
            precision,
            audio: Mutex::new(Audio::default()),
            inference: Mutex::new(()),
        }
    }
}

impl Drop for SpeechStream {
    fn drop(&mut self) {
        self.engine.reset_stream();
    }
}

#[cfg_attr(feature = "bindings", uniffi::export)]
impl SpeechStream {
    /// Append 16 kHz mono PCM and return a normalized RMS microphone level.
    pub fn append(&self, samples: Vec<f32>) -> Result<f32, SpeechError> {
        if samples.is_empty() || samples.iter().any(|x| !x.is_finite()) {
            return Err(failed("Expected finite PCM samples"));
        }
        let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
        let mut audio = self.audio.lock().map_err(failed)?;
        if audio.closed {
            return Err(failed("Recording has ended"));
        }
        if audio.samples.len() + samples.len() > RATE * 120 {
            return Err(failed(
                "Speech recognition cannot keep up with microphone input",
            ));
        }
        audio.samples.extend(samples);
        Ok(((20. * rms.max(0.0001).log10() + 60.) / 50.).clamp(0., 1.))
    }

    /// Supply existing editor text as local key-term hints, never forced output.
    pub fn set_context(&self, context: String) -> Result<(), SpeechError> {
        let bounded: String = context
            .chars()
            .rev()
            .take(4096)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.audio.lock().map_err(failed)?.context = bounded;
        Ok(())
    }

    pub fn finish_input(&self) -> Result<(), SpeechError> {
        self.audio.lock().map_err(failed)?.closed = true;
        Ok(())
    }

    /// Call on a background worker. Returns partial text while capture continues,
    /// then a final update after finish_input. Silence seals utterances; a 12 s
    /// limit bounds inference cost during continuous speech.
    pub fn poll(&self) -> Result<Option<SpeechUpdate>, SpeechError> {
        let _inference = self.inference.lock().map_err(failed)?;
        let (chunk, context) = {
            let audio = self.audio.lock().map_err(failed)?;
            if audio.closed && audio.samples.is_empty() {
                return Ok(Some(SpeechUpdate {
                    text: audio.committed.clone(),
                    is_final: true,
                    committed_text: audio.committed.clone(),
                    provisional_text: String::new(),
                    revision: audio.revision,
                }));
            }
            (
                audio.chunk(),
                format!("{} {}", audio.context, audio.committed)
                    .chars()
                    .rev()
                    .take(4096)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<String>(),
            )
        };
        let Some(chunk) = chunk else {
            return Ok(None);
        };
        let text = if chunk.voiced {
            self.engine
                .recognize(
                    self.model,
                    self.backend,
                    self.precision,
                    self.language,
                    crate::SpeechInput {
                        samples: &chunk.samples,
                        final_chunk: chunk.seal,
                        context: &context,
                    },
                )?
                .text
        } else {
            String::new()
        };
        Ok(Some(self.audio.lock().map_err(failed)?.accept(
            &chunk,
            text,
            self.language,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_speech_survives_the_gate_and_digital_silence_still_seals() {
        let mut audio = Audio {
            samples: vec![0.0004; RATE],
            ..Default::default()
        };
        let first = audio.chunk().unwrap();
        assert!(first.voiced);
        assert!(!first.seal);
        audio.accept(&first, "quiet speech".into(), Language::Latin);
        audio.samples.extend(vec![0.; PAUSE]);
        let final_chunk = audio.chunk().unwrap();
        assert!(final_chunk.voiced);
        assert!(final_chunk.seal);
        let silent = Audio {
            samples: vec![0.; RATE],
            ..Default::default()
        }
        .chunk()
        .unwrap();
        assert!(!silent.voiced);
        assert!(silent.seal);
    }

    #[test]
    fn partials_replace_and_pause_seals_without_losing_concurrent_audio() {
        let mut audio = Audio {
            samples: vec![0.1; RATE],
            ..Audio::default()
        };
        let chunk = audio.chunk().unwrap();
        assert!(!chunk.seal);
        assert_eq!(audio.accept(&chunk, "a".into(), Language::Latin).text, "a");
        assert!(audio.chunk().is_none());
        audio.samples.extend(vec![0.; PAUSE]);
        let chunk = audio.chunk().unwrap();
        assert!(chunk.seal);
        audio.samples.extend(vec![0.1; RATE]); // capture during inference
        assert_eq!(
            audio
                .accept(&chunk, "a sentence".into(), Language::Latin)
                .text,
            "a sentence"
        );
        assert_eq!(audio.samples.len(), RATE);
        audio.closed = true;
        let chunk = audio.chunk().unwrap();
        let update = audio.accept(&chunk, "more".into(), Language::Latin);
        assert_eq!(update.text, "a sentence more");
        assert!(update.is_final);
    }

    #[test]
    fn silence_does_not_infer_and_windows_are_bounded() {
        let audio = Audio {
            samples: vec![0.; RATE],
            ..Audio::default()
        };
        assert!(!audio.chunk().unwrap().voiced);
        let audio = Audio {
            samples: vec![0.1; WINDOW * 2],
            ..Audio::default()
        };
        let chunk = audio.chunk().unwrap();
        assert!(chunk.seal);
        assert_eq!(chunk.samples.len(), WINDOW);
    }

    #[test]
    fn empty_final_retracts_hypothesis_and_cjk_has_no_added_spaces() {
        let mut audio = Audio {
            samples: vec![0.1; RATE],
            committed: "日本".into(),
            ..Audio::default()
        };
        let chunk = audio.chunk().unwrap();
        assert_eq!(
            audio.accept(&chunk, "語".into(), Language::Japanese).text,
            "日本語"
        );
        audio.closed = true;
        let chunk = audio.chunk().unwrap();
        assert_eq!(
            audio.accept(&chunk, "".into(), Language::Japanese).text,
            "日本"
        );
    }
}
