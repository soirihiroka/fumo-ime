//! Generated foreign-language API. No Android types or hand-written JNI.
use ime_engine::{EngineSettings, Request, Response, SharedEngineError};
use std::sync::Arc;

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum EngineError {
    #[error("{reason}")]
    Engine { reason: String },
    #[error("Input engine failed during a previous call")]
    Poisoned,
}
impl From<SharedEngineError> for EngineError {
    fn from(error: SharedEngineError) -> Self {
        match error {
            SharedEngineError::Engine { reason } => Self::Engine { reason },
            SharedEngineError::Poisoned => Self::Poisoned,
        }
    }
}

/// Serialized access is enforced here for every caller, not assumed by JNI.
#[derive(uniffi::Object)]
pub struct InputEngine {
    engine: Arc<ime_engine::SharedInputEngine>,
}

#[uniffi::export]
impl InputEngine {
    #[uniffi::constructor]
    pub fn new(storage_path: Option<String>) -> Result<Self, EngineError> {
        Ok(Self {
            engine: Arc::new(ime_engine::SharedInputEngine::new(storage_path)?),
        })
    }

    pub fn request(&self, request: Request) -> Result<Response, EngineError> {
        self.engine.request(request).map_err(EngineError::from)
    }

    pub fn shared_handle(&self) -> Arc<ime_engine::SharedInputEngine> {
        self.engine.clone()
    }

    pub fn editor_request(
        &self,
        request: Request,
    ) -> Result<ime_engine::types::EditorUpdate, EngineError> {
        self.engine
            .editor_request(request)
            .map_err(EngineError::from)
    }
}

#[uniffi::export]
pub fn default_settings() -> EngineSettings {
    EngineSettings::default()
}

#[uniffi::export]
pub fn character_deletion_count(before: String, characters: u32) -> u64 {
    ime_composition::character_deletion_count(&before, characters) as u64
}

#[uniffi::export]
pub fn word_deletion_count(before: String, words: u32) -> u64 {
    ime_composition::word_deletion_count(&before, words) as u64
}

#[uniffi::export]
pub fn speech_engine(cache_directory: String) -> std::sync::Arc<ime_speech::SpeechEngine> {
    std::sync::Arc::new(ime_speech::SpeechEngine::new(cache_directory))
}

/// The host owns the job lifetime. Rust checks it between native token evaluations.
#[uniffi::export(callback_interface)]
pub trait PredictionControl: Send + Sync {
    fn is_current(&self) -> bool;
}

#[derive(uniffi::Object)]
pub struct ContextPredictor {
    predictor: std::sync::Mutex<ime_engine::context::Predictor>,
}

#[uniffi::export]
impl ContextPredictor {
    #[uniffi::constructor]
    pub fn new(weights: String, tokenizer: String) -> Result<Self, EngineError> {
        let predictor = ime_engine::context::Predictor::open(weights.as_ref(), tokenizer.as_ref())
            .map_err(|reason| EngineError::Engine {
                reason: reason.into(),
            })?;
        Ok(Self {
            predictor: std::sync::Mutex::new(predictor),
        })
    }

    pub fn suggest(
        &self,
        context: String,
        language: ime_engine::types::Language,
        limit: u32,
        control: Box<dyn PredictionControl>,
    ) -> Result<Vec<String>, EngineError> {
        self.predictor
            .lock()
            .map_err(|_| EngineError::Poisoned)?
            .suggest(&context, language, limit as usize, || control.is_current())
            .map_err(|reason| EngineError::Engine {
                reason: reason.into(),
            })
    }
}
