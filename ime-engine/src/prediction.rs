//! Language-independent next-key prediction for the unified
//! engine. Language decoders provide weighted input spellings, not a second model.
use ime_composition::TextBuffer;
use ime_core::{Action, Language, NextKeyProbability, Operation, Session, Update};
use ime_prediction::{CharNGramModel, KeyboardGeometry};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

fn lower_input(text: &str, turkish: bool) -> String {
    if turkish {
        text.chars()
            .flat_map(|c| {
                match c {
                    'I' => 'ı',
                    'İ' => 'i',
                    _ => c,
                }
                .to_lowercase()
            })
            .collect()
    } else {
        text.to_lowercase()
    }
}

type ModelCache = VecDeque<(&'static str, Arc<CharNGramModel>)>;

pub(crate) struct KeyPrediction {
    model: Option<Arc<CharNGramModel>>,
    context: TextBuffer,
    geometry: KeyboardGeometry,
    direct: bool,
    pub enabled: bool,
    scheme: String,
    language: Language,
    turkish: bool,
}

impl Default for KeyPrediction {
    fn default() -> Self {
        Self {
            model: None,
            context: TextBuffer::default(),
            geometry: KeyboardGeometry { keys: Vec::new() },
            direct: false,
            enabled: true,
            scheme: String::new(),
            language: Language::Latin,
            turkish: false,
        }
    }
}

impl KeyPrediction {
    pub fn suspend(&mut self) {
        self.model = None;
        self.context.clear();
        self.direct = true;
    }
    pub fn set_scheme(&mut self, scheme: &str) {
        if self.scheme != scheme {
            self.scheme = scheme.into();
            self.model = None;
            self.context.clear();
        }
    }
    pub fn start(
        &mut self,
        language: Language,
        session: &Session,
        samples: impl FnOnce() -> Vec<(String, u32)>,
    ) {
        if !ime_data::language_ready_for(language, &session.locale) {
            self.suspend();
            return;
        }
        self.context.clear();
        self.language = language;
        self.turkish = language == Language::Latin && session.locale.id.language.as_str() == "tr";
        self.direct = session.kind.is_direct();
        if self.direct {
            self.model = None;
            return;
        }
        self.sync_context(&session.surrounding_before, "");
        // Only the unified bundled decoder slots call this path. Direct Latin
        // users with custom dictionaries still obtain their own live samples.
        let (id, bytes) = match language {
            Language::Latin => ime_latin::bundled_key_prediction_model_data(&session.locale),
            Language::Japanese => ime_japanese::bundled_key_prediction_model_data(),
            Language::Korean => ime_korean::bundled_key_prediction_model_data(),
            Language::Chinese => {
                let method = if self.scheme.is_empty() {
                    Some(ime_pinyin::ChineseInputMethod::Pinyin)
                } else {
                    ime_pinyin::ChineseInputMethod::from_id(&self.scheme)
                };
                // Imported Q9 tables can change independently of this engine.
                // Train from current samples when no compiled model exists.
                self.model = Some(
                    method
                        .and_then(|method| {
                            ime_pinyin::bundled_key_prediction_model(method, &session.locale)
                        })
                        .unwrap_or_else(|| Arc::new(CharNGramModel::train_weighted(3, samples()))),
                );
                return;
            }
        };
        static MODELS: OnceLock<Mutex<ModelCache>> = OnceLock::new();
        let mut models = MODELS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(position) = models.iter().position(|(key, _)| *key == id) {
            let entry = models.remove(position).unwrap();
            self.model = Some(entry.1.clone());
            models.push_back(entry);
        } else {
            let model: Arc<CharNGramModel> = Arc::new(
                rmp_serde::from_slice(bytes).expect("validated compiled Latin/Japanese key model"),
            );
            models.push_back((id, model.clone()));
            while models.len() > 2 {
                models.pop_front();
            }
            self.model = Some(model);
        }
    }

    pub fn geometry(&mut self, geometry: KeyboardGeometry) {
        self.geometry = geometry;
    }

    pub fn sync_context(&mut self, before: &str, after: &str) {
        if self.direct {
            return;
        }
        // Only a bounded tail/prefix is needed for next-key inference and later
        // caret edits. Do not retain an entire external editor document.
        let before: String = before
            .chars()
            .rev()
            .take(64)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let after: String = after.chars().take(64).collect();
        let before = lower_input(&before, self.turkish);
        let after = lower_input(&after, self.turkish);
        let suffix = after.chars().count() as i32;
        self.context.set(before + &after);
        self.context.move_by(-suffix);
    }

    pub fn observe(&mut self, action: &Action, update: &Update) {
        if self.direct {
            return;
        }
        match action {
            Action::Text { .. } if self.language == Language::Korean => {
                self.context.set(update.composition.reading.clone())
            }
            Action::Text { text, .. }
                if self.language == Language::Japanese && !text.is_ascii() =>
            {
                self.sync_kana_context(update)
            }
            Action::Text { text, .. } => self.context.insert(&lower_input(text, self.turkish)),
            Action::KanaKey { .. } | Action::ReverseCycle | Action::ToggleKana => {
                self.sync_kana_context(update)
            }
            Action::Delete => {
                self.context.delete_previous();
            }
            Action::MoveCursor { delta } => self.context.move_by(*delta),
            Action::Space
            | Action::Enter
            | Action::Convert
            | Action::Cancel
            | Action::SetJapaneseMode { .. } => self.context.clear(),
            Action::SelectCandidate { .. }
                if update
                    .operations
                    .iter()
                    .any(|operation| matches!(operation, Operation::Commit { .. })) =>
            {
                self.context.clear()
            }
            _ => {}
        }
        if self.context.len() > 256 {
            let tail: String = self
                .context
                .before_cursor()
                .chars()
                .rev()
                .take(64)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            self.context.set(tail);
        }
    }

    fn sync_kana_context(&mut self, update: &Update) {
        let composition = &update.composition;
        let reading = &composition.reading;
        self.context.set(reading.clone());
        // Plain kana and halfwidth/katakana display forms can be mapped back
        // exactly. Converted kanji clauses expose no reading cursor, so retain
        // the full canonical reading rather than guessing a byte offset.
        if composition.text.is_char_boundary(composition.cursor)
            && ime_japanese::to_hiragana(&composition.text) == *reading
        {
            let before = ime_japanese::to_hiragana(&composition.text[..composition.cursor])
                .chars()
                .count();
            let after = reading.chars().count().saturating_sub(before);
            self.context.move_by(-(after.min(i32::MAX as usize) as i32));
        }
    }

    pub fn reset_context(&mut self) {
        self.context.clear();
    }

    pub fn probabilities(&self) -> Vec<NextKeyProbability> {
        if !self.enabled || self.direct {
            return Vec::new();
        }
        let Some(model) = &self.model else {
            return Vec::new();
        };
        let mut probabilities = model.probabilities(self.context.before_cursor());
        if !self.geometry.keys.is_empty() {
            probabilities.retain(|probability| {
                self.geometry
                    .keys
                    .iter()
                    .any(|key| key.key == probability.key)
            });
            let total: f32 = probabilities.iter().map(|value| value.probability).sum();
            if total > 0.0 {
                for value in &mut probabilities {
                    value.probability /= total;
                }
            }
        }
        probabilities
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_chinese_start_does_not_collect_decoder_training_samples() {
        let mut prediction = KeyPrediction::default();
        for scheme in [
            "",
            "qwerty",
            "pinyin9",
            "zhuyin",
            "zhuyin9",
            "shuangpin",
            "cangjie",
            "quick",
            "wubi",
            "stroke",
        ] {
            prediction.set_scheme(scheme);
            prediction.start(Language::Chinese, &Session::default(), || {
                panic!("Bundled profile must not open/train its decoder lexicon")
            });
            assert!(!prediction.probabilities().is_empty(), "{scheme}");
        }
    }
    #[test]
    fn bundled_alphabetic_starts_never_collect_decoder_training_samples() {
        let mut prediction = KeyPrediction::default();
        for (language, locale, schemes) in [
            (
                Language::Japanese,
                "ja-JP",
                &["qwerty", "gojuon", "kana12", "godan", "kanajis", "kana_jis"][..],
            ),
            (Language::Japanese, "ja-US", &["kana12"][..]),
            (Language::Latin, "en-US", &["qwerty", "dvorak"][..]),
            (Language::Latin, "es-MX", &["qwerty"][..]),
            (Language::Latin, "pt-PT", &["qwerty"][..]),
            (Language::Latin, "tr-TR", &["qwerty"][..]),
            (Language::Latin, "ru-RU", &["cyrillic"][..]),
        ] {
            let session = Session {
                locale: locale.parse().unwrap(),
                ..Default::default()
            };
            for scheme in schemes {
                prediction.set_scheme(scheme);
                prediction.start(language, &session, || {
                    panic!("Bundled Start must never open/train the lexical corpus")
                });
                assert!(!prediction.probabilities().is_empty(), "{locale}/{scheme}");
            }
        }
    }
    #[test]
    fn kana_cycles_voicing_and_midword_caret_predict_the_actual_reading() {
        use ime_session::Engine;
        let mut engine = ime_japanese::JapaneseEngine::memory();
        engine.set_input_scheme("kana12");
        let session = Session {
            locale: "ja-JP".parse().unwrap(),
            ..Default::default()
        };
        engine.start(session.clone());
        let mut prediction = KeyPrediction::default();
        prediction.start(Language::Japanese, &session, || panic!("compiled model"));
        for (action, expected) in [
            (Action::KanaKey { kana: "あ".into() }, "あ"),
            (Action::KanaKey { kana: "あ".into() }, "い"),
            (Action::ReverseCycle, "あ"),
            (Action::ToggleKana, "ぁ"),
        ] {
            let update = engine.process(action.clone());
            prediction.observe(&action, &update);
            assert_eq!(update.composition.reading, expected);
            assert_eq!(prediction.context.before_cursor(), expected);
            assert_eq!(
                prediction.probabilities(),
                prediction.model.as_ref().unwrap().probabilities(expected)
            );
        }
        assert_ne!(
            prediction.model.as_ref().unwrap().probabilities("ああ"),
            prediction.model.as_ref().unwrap().probabilities("い")
        );
        engine.start(session.clone());
        prediction.start(Language::Japanese, &session, || panic!("compiled model"));
        for action in [
            Action::text("な"),
            Action::MoveCursor { delta: -1 },
            Action::KanaKey { kana: "あ".into() },
            Action::KanaKey { kana: "あ".into() },
        ] {
            let update = engine.process(action.clone());
            prediction.observe(&action, &update);
        }
        assert_eq!(prediction.context.as_str(), "いな");
        assert_eq!(prediction.context.before_cursor(), "い");
        assert_eq!(prediction.context.after_cursor(), "な");
        assert_eq!(
            prediction.probabilities(),
            prediction.model.as_ref().unwrap().probabilities("い")
        );
        for action in [
            Action::SetJapaneseMode {
                mode: ime_core::JapaneseMode::HalfKatakana,
            },
            Action::text("ぱ"),
            Action::MoveCursor { delta: -1 },
            Action::KanaKey { kana: "は".into() },
        ] {
            let update = engine.process(action.clone());
            prediction.observe(&action, &update);
        }
        assert_eq!(prediction.context.as_str(), "はぱ");
        assert_eq!(prediction.context.before_cursor(), "は");
        assert_eq!(prediction.context.after_cursor(), "ぱ");
    }
    #[test]
    fn turkish_typed_and_surrounding_context_use_dotted_and_dotless_casing() {
        let session = Session {
            locale: "tr-TR".parse().unwrap(),
            surrounding_before: "IĞDIR İSTANBUL ".into(),
            ..Default::default()
        };
        let mut prediction = KeyPrediction::default();
        prediction.start(Language::Latin, &session, || panic!("compiled model"));
        assert_eq!(prediction.context.before_cursor(), "ığdır istanbul ");
        prediction.observe(&Action::text("IŞIK İÇİN"), &Update::default());
        assert_eq!(
            prediction.context.before_cursor(),
            "ığdır istanbul ışık için"
        );
        assert_eq!(
            prediction.probabilities(),
            prediction
                .model
                .as_ref()
                .unwrap()
                .probabilities("ığdır istanbul ışık için")
        );
    }
    #[test]
    fn imported_q9_retrains_after_the_code_table_changes() {
        let mut prediction = KeyPrediction::default();
        prediction.set_scheme("q9");
        prediction.start(Language::Chinese, &Session::default(), || {
            vec![("1".into(), 10)]
        });
        let first = prediction.probabilities();
        prediction.start(Language::Chinese, &Session::default(), || {
            vec![("9".into(), 10)]
        });
        assert_ne!(first, prediction.probabilities());
    }
}
