//! Shared phonetic adapter. CJK engines retain ownership of script conversion.
use crate::{KeyboardGeometry, LatinDictionary, LatinEngine};
use ime_core::{Action, EngineSettings, Operation, Session};
use ime_session::Decoder;
use std::{path::PathBuf, sync::Arc};

pub struct PhoneticSwipe {
    engine: LatinEngine,
}
impl PhoneticSwipe {
    pub fn new(
        dictionary: Arc<LatinDictionary>,
        session: &Session,
        geometry: KeyboardGeometry,
        path: Option<PathBuf>,
    ) -> Self {
        let mut engine = LatinEngine::with_dictionary(dictionary, &session.locale, path, true);
        let mut session = session.clone();
        session.surrounding_before.clear();
        session.surrounding_after.clear();
        engine.begin(session);
        engine.update_geometry(geometry);
        Self { engine }
    }
    pub fn has_swipe_contacts(&self) -> bool {
        self.engine.has_swipe_contacts()
    }
    pub fn has_swipe_contact(&self, id: u64) -> bool {
        self.engine.has_swipe_contact(id)
    }
    pub fn completed_single_swipe_at(&self) -> Option<u64> {
        self.engine.completed_single_swipe_at()
    }
    pub fn configure(&mut self, settings: &EngineSettings) {
        let mut settings = settings.clone();
        settings.auto_correction = false;
        if self.engine.settings() != &settings {
            *self.engine.settings_mut() = settings;
        }
    }
    pub fn process(&mut self, action: Action, settings: &EngineSettings) -> (String, bool) {
        self.configure(settings);
        let ops = self.engine.apply(action);
        (
            self.engine.composition().text,
            ops.iter()
                .any(|op| matches!(op,Operation::Commit {text} if text==" ")),
        )
    }
    pub fn sync(&mut self, reading: &str) {
        self.engine.sync_phonetic_reading(reading);
    }
    pub fn accept(&mut self, reading: &str) {
        self.engine.accept_phonetic_reading(reading);
    }
    pub fn geometry(&mut self, geometry: KeyboardGeometry) {
        self.engine.update_geometry(geometry);
    }
    pub fn reset_learning(&mut self, locale: &ime_core::Locale, word: Option<&str>) {
        if let Some(word) = word {
            self.engine.user_dictionary().reset_word(locale, word);
        } else {
            self.engine.user_dictionary().clear_learning(locale);
        }
        self.engine.reset_swipe_learning(locale, word);
        let _ = self.engine.flush();
    }
    pub fn reset_saved(path: Option<PathBuf>, locale: &ime_core::Locale, word: Option<&str>) {
        let mut memory = crate::gesture_memory::GestureMemory::new(
            path.as_ref().map(|p| p.join("swipe-trajectories.msgpack")),
        );
        memory.reset(locale, word);
        let _ = memory.flush();
        let mut words = ime_dictionary::UserDictionary::new(path.map(|p| p.join("latin.msgpack")));
        if let Some(word) = word {
            words.reset_word(locale, word);
        } else {
            words.clear_learning(locale);
        }
        let _ = words.flush();
    }
}
