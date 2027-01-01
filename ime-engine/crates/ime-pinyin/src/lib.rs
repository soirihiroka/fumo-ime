use ime_core::EngineSettings;
use ime_session::Decoder;
#[cfg(test)]
use ime_session::Engine;
mod dictionary;
#[cfg(feature = "compile-dictionaries")]
pub use dictionary::compile_bundled_dictionaries;
mod key_model;
mod method;
mod swipe_model;
pub use key_model::bundled_key_prediction_model;
mod reading;
pub use method::{ChineseInputMethod, xiaohe_syllable};

use dictionary::{Choice, Dictionary};
use icu_locale_core::locale;
use ime_candidates::CandidateList;
use ime_composition::{TextBuffer, commit, compose};
use ime_core::{Action, Candidate, Composition, Locale, Operation, Session};
use ime_dictionary::{UserDictionary, UserEntry};
use std::{
    io,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

pub struct PinyinEngine {
    swipe: Option<ime_latin::PhoneticSwipe>,
    swipe_snapshot: Option<SwipeCompositionSnapshot>,
    swipe_vocabulary: Option<((ChineseInputMethod, bool), Arc<ime_latin::LatinDictionary>)>,
    swipe_geometry: ime_latin::KeyboardGeometry,
    swipe_dir: Option<PathBuf>,
    expressions: ime_session::ExpressionState,
    dictionary: OnceLock<Arc<Dictionary>>,
    input_method: ChineseInputMethod,
    q9_dictionary: Option<Arc<Dictionary>>,
    q9_path: Option<PathBuf>,
    q9_metadata: Option<(u64, std::time::SystemTime)>,
    user_dictionary: UserDictionary,
    session: Session,
    spelling: TextBuffer,
    fixed: String,
    candidates: CandidateList<Choice>,
    settings: EngineSettings,
    data_ready: bool,
}

#[derive(Default)]
struct SwipeCompositionSnapshot {
    spelling: TextBuffer,
    fixed: String,
}

impl Default for PinyinEngine {
    fn default() -> Self {
        Self {
            swipe: None,
            swipe_snapshot: None,
            swipe_vocabulary: None,
            swipe_geometry: Default::default(),
            swipe_dir: None,
            dictionary: OnceLock::new(),
            input_method: ChineseInputMethod::Pinyin,
            q9_dictionary: None,
            q9_path: None,
            q9_metadata: None,
            user_dictionary: UserDictionary::default(),
            session: Session {
                locale: locale!("zh-CN"),
                ..Session::default()
            },
            spelling: TextBuffer::default(),
            fixed: String::new(),
            candidates: CandidateList::default(),
            expressions: Default::default(),
            settings: EngineSettings::default(),
            data_ready: !ime_data::EXTERNAL_DATA,
        }
    }
}

impl PinyinEngine {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            swipe_dir: path.parent().map(|p| p.join("pinyin-swipe")),
            q9_path: path.parent().map(|p| p.join("q9-table.tsv")),
            user_dictionary: UserDictionary::open(path)?,
            ..Self::default()
        })
    }

    pub fn input_method(&self) -> ChineseInputMethod {
        self.input_method
    }
    pub fn supports_swipe(&self) -> bool {
        matches!(
            self.input_method,
            ChineseInputMethod::Pinyin
                | ChineseInputMethod::Shuangpin
                | ChineseInputMethod::Cangjie
                | ChineseInputMethod::Quick
                | ChineseInputMethod::Wubi
        )
    }
    pub fn set_input_method(
        &mut self,
        method: ChineseInputMethod,
    ) -> Result<Vec<Operation>, String> {
        if method == ChineseInputMethod::Q9 {
            if let Some(path) = &self.q9_path
                && let Ok(metadata) = std::fs::metadata(path)
            {
                let stamp = (
                    metadata.len(),
                    metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
                );
                if self.q9_metadata != Some(stamp) {
                    let source =
                        std::fs::read_to_string(path).map_err(|error| error.to_string())?;
                    self.q9_dictionary = Some(Dictionary::imported_q9(&source)?);
                    self.q9_metadata = Some(stamp);
                    if self.input_method == ChineseInputMethod::Q9 {
                        self.dictionary.take();
                    }
                }
            }
            if self.q9_dictionary.is_none() {
                return Err("Q9 requires your compatible code table. Import a UTF-8 TSV containing code<TAB>text[<TAB>weight] in Chinese input settings.".into());
            }
        }
        if self.input_method == method {
            return Ok(Vec::new());
        }
        let operations = if self.text().is_empty() {
            Vec::new()
        } else {
            let text = self
                .candidates
                .values()
                .find(|choice| choice.consumed == self.spelling.len())
                .map(|choice| self.fixed.clone() + &choice.text)
                .unwrap_or_else(|| self.text());
            self.commit(text)
        };
        self.input_method = method;
        self.swipe = None;
        self.swipe_snapshot = None;
        self.load_dictionary();
        Ok(operations)
    }
    pub fn import_q9_table(&mut self, source: &str) -> Result<usize, String> {
        let dictionary = Dictionary::imported_q9(source)?;
        let count = dictionary.len();
        if let Some(path) = &self.q9_path {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let temporary = path.with_extension("tsv.tmp");
            std::fs::write(&temporary, source).map_err(|e| e.to_string())?;
            std::fs::rename(&temporary, path).map_err(|e| e.to_string())?;
            let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
            self.q9_metadata = Some((
                metadata.len(),
                metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
            ));
        }
        self.q9_dictionary = Some(dictionary.clone());
        if self.input_method == ChineseInputMethod::Q9 {
            self.dictionary = OnceLock::from(dictionary);
        }
        Ok(count)
    }
    fn traditional(&self) -> bool {
        key_model::traditional(&self.session.locale)
    }
    fn load_dictionary(&mut self) {
        self.dictionary.take();
    }
    fn dictionary(&self) -> &Arc<Dictionary> {
        self.dictionary.get_or_init(|| {
            if self.input_method == ChineseInputMethod::Pinyin && !self.traditional() {
                Dictionary::bundled()
            } else if self.input_method == ChineseInputMethod::Q9 {
                self.q9_dictionary
                    .as_ref()
                    .expect("validated Q9 table")
                    .clone()
            } else {
                Dictionary::for_method(self.input_method, self.traditional())
            }
        })
    }

    pub fn reset_swipe_learning(&mut self, locale: &ime_core::Locale) {
        if let Some(swipe) = &mut self.swipe {
            swipe.reset_learning(locale, None);
        } else {
            ime_latin::PhoneticSwipe::reset_saved(self.swipe_dir.clone(), locale, None);
        }
    }
    pub fn reset_swipe_candidate(&mut self, id: &str) {
        if let Some(choice) = self.candidates.get(id) {
            let reading = choice.reading.split_whitespace().collect::<String>();
            if let Some(swipe) = &mut self.swipe {
                swipe.reset_learning(&self.session.locale, Some(&reading));
            } else {
                ime_latin::PhoneticSwipe::reset_saved(
                    self.swipe_dir.clone(),
                    &self.session.locale,
                    Some(&reading),
                );
            }
        }
    }
    pub fn update_geometry(&mut self, geometry: ime_latin::KeyboardGeometry) {
        self.swipe_geometry = geometry.clone();
        if let Some(swipe) = &mut self.swipe {
            swipe.geometry(geometry);
        }
    }
    fn swipe_input(&mut self, action: Action) -> Vec<Operation> {
        if !self.data_ready {
            return Vec::new();
        }
        if self.session.kind != ime_core::EditorKind::Text || !self.supports_swipe() {
            return vec![];
        }
        if let Action::CancelSwipe { id } = &action
            && !self
                .swipe
                .as_ref()
                .is_some_and(|swipe| swipe.has_swipe_contact(*id))
        {
            return Vec::new();
        }
        if matches!(&action,Action::Swipe{strokes} if strokes.is_empty()) {
            return Vec::new();
        }
        if !self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.has_swipe_contacts())
        {
            self.swipe_snapshot = Some(SwipeCompositionSnapshot {
                spelling: self.spelling.clone(),
                fixed: self.fixed.clone(),
            });
        }
        if self.swipe.is_none() {
            let key = (self.input_method, self.traditional());
            if self
                .swipe_vocabulary
                .as_ref()
                .is_none_or(|(old, _)| *old != key)
            {
                self.swipe_vocabulary = Some((
                    key,
                    if self.input_method == ChineseInputMethod::Pinyin {
                        swipe_model::dictionary(self.traditional())
                    } else {
                        Arc::new(ime_latin::LatinDictionary::from_words(
                            self.dictionary().key_training_samples(),
                        ))
                    },
                ));
            }
            let dictionary = self.swipe_vocabulary.as_ref().unwrap().1.clone();
            let mut swipe = ime_latin::PhoneticSwipe::new(
                dictionary,
                &self.session,
                self.swipe_geometry.clone(),
                self.swipe_dir.clone(),
            );
            swipe.sync(self.spelling.as_str());
            self.swipe = Some(swipe);
        }
        let (reading, boundary) = self.swipe.as_mut().unwrap().process(action, &self.settings);
        if !self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.has_swipe_contacts())
        {
            if let Some(snapshot) = self.swipe_snapshot.take() {
                self.spelling = snapshot.spelling;
                self.fixed = snapshot.fixed;
            }
            return self.composing();
        }
        let mut ops = Vec::new();
        if boundary && !self.text().is_empty() {
            let text = self
                .candidates
                .values()
                .next()
                .map(|c| self.fixed.clone() + &c.text)
                .unwrap_or_else(|| self.text());
            ops.extend(self.commit(text));
        }
        // The previous word is already committed. Cancelling a new word must
        // restore its empty starting composition, not resurrect that word.
        if boundary {
            self.swipe_snapshot = Some(SwipeCompositionSnapshot::default());
        }
        self.spelling.set(reading);
        ops.extend(self.composing());
        ops
    }
    pub fn dictionary_entry_count(&self) -> usize {
        self.dictionary().len()
    }
    pub fn flush(&self) -> io::Result<()> {
        self.user_dictionary.flush()
    }
    pub fn clear_learning(&mut self, locale: &Locale) {
        self.user_dictionary.clear_learning(locale);
    }
    pub fn user_dictionary(&mut self) -> &mut UserDictionary {
        &mut self.user_dictionary
    }

    fn clear(&mut self) {
        self.swipe_snapshot = None;
        self.spelling.clear();
        self.fixed.clear();
        self.candidates.clear();
    }

    fn text(&self) -> String {
        self.fixed.clone() + self.spelling.as_str()
    }

    fn composing(&self) -> Vec<Operation> {
        compose(self.text(), self.fixed.len() + self.spelling.cursor())
    }

    fn query_candidates(&mut self) {
        if !self.data_ready {
            self.candidates.clear();
            return;
        }
        if self.spelling.is_empty() {
            self.candidates.clear();
            return;
        }
        let query = method::Query::new(self.input_method, self.spelling.as_str());
        let mut choices = self.dictionary().candidates_where(
            &query.encoded,
            self.settings.candidate_count.max(1),
            &|start, end, reading| query.accepts_segment(start, end, reading),
        );
        choices.retain(|choice| query.accepts_tones(&choice.reading));
        for choice in &mut choices {
            choice.consumed = query
                .positions
                .get(choice.consumed)
                .copied()
                .unwrap_or(self.spelling.len());
        }
        choices.truncate(self.settings.candidate_count.max(1));
        let learning = self.personalizes();
        let spelling = self.spelling.as_str();
        let normalized = spelling.replace('\'', "");
        let namespace = format!("{}:", self.input_method.id());
        let entries: Vec<_> = self
            .user_dictionary
            .entries(&self.session.locale, learning)
            .filter(|entry| {
                let reading = if self.input_method == ChineseInputMethod::Pinyin {
                    if entry.reading.contains(':') {
                        return false;
                    }
                    entry.reading.as_str()
                } else {
                    let Some(reading) = entry.reading.strip_prefix(&namespace) else {
                        return false;
                    };
                    reading
                };
                reading.replace(['\'', ' '], "") == normalized
                    && (!spelling.contains('\'')
                        || reading == spelling
                        || choices.iter().any(|choice| choice.text == entry.text))
            })
            .collect();
        for entry in &entries {
            if !choices.iter().any(|choice| choice.text == entry.text) {
                choices.push(Choice {
                    text: entry.text.clone(),
                    reading: entry
                        .reading
                        .strip_prefix(&namespace)
                        .unwrap_or(&entry.reading)
                        .into(),
                    consumed: self.spelling.len(),
                    score: -100.0,
                    is_correction: false,
                });
            }
        }
        choices.sort_by_key(|choice| {
            std::cmp::Reverse(
                entries
                    .iter()
                    .filter(|entry| entry.text == choice.text)
                    .map(|entry| {
                        if entry.learned {
                            entry.use_count
                        } else {
                            u32::MAX
                        }
                    })
                    .max()
                    .unwrap_or(0),
            )
        });
        self.candidates.replace(choices.into_iter().map(|choice| {
            let candidate = Candidate {
                text: choice.text.clone(),
                reading: reading::display_reading(&choice.text, &choice.reading),
                is_correction: choice.is_correction,
                annotation: entries
                    .iter()
                    .find(|entry| entry.text == choice.text)
                    .map_or("", |entry| if entry.learned { "learned" } else { "user" })
                    .into(),
                ..Candidate::default()
            };
            (candidate, choice)
        }));
    }

    fn commit(&mut self, text: String) -> Vec<Operation> {
        self.clear();
        commit(text)
    }

    fn select(&mut self, id: &str) -> Vec<Operation> {
        let Some(choice) = self.candidates.get(id).cloned() else {
            return Vec::new();
        };
        if self.personalizes() {
            self.user_dictionary.learn(UserEntry {
                locale: self.session.locale.clone(),
                reading: if self.input_method == ChineseInputMethod::Pinyin {
                    choice.reading.split_whitespace().collect()
                } else {
                    format!(
                        "{}:{}",
                        self.input_method.id(),
                        &self.spelling.as_str()[..choice.consumed]
                    )
                },
                text: choice.text.clone(),
                previous: String::new(),
                left_pos: 0,
                right_pos: 0,
                learned: true,
                use_count: 1,
            });
        }
        if choice.consumed == self.spelling.len() && self.fixed.is_empty() {
            if let Some(swipe) = &mut self.swipe {
                swipe.accept(&choice.reading.split_whitespace().collect::<String>());
            }
        } else {
            self.swipe = None;
        }
        self.fixed.push_str(&choice.text);
        self.spelling.consume_prefix(choice.consumed);
        if self.spelling.is_empty() {
            return self.commit(self.fixed.clone());
        }

        self.composing()
    }

    fn input(&mut self, text: &str) -> Vec<Operation> {
        let mut operations = Vec::new();
        for ch in text.chars() {
            if self.input_method.accepts(ch) {
                if self.spelling.as_str().chars().count() >= 64 {
                    operations.push(Operation::Commit { text: self.text() });
                    operations.push(Operation::FinishComposition);
                    self.clear();
                }
                self.spelling.insert(&ch.to_ascii_lowercase().to_string());
            } else {
                if !self.text().is_empty() {
                    // A punctuation boundary accepts a complete conversion;
                    // partial prefix choices must never discard the suffix.
                    self.query_candidates();
                    let converted = self
                        .candidates
                        .values()
                        .find(|choice| choice.consumed == self.spelling.len())
                        .map(|choice| self.fixed.clone() + &choice.text)
                        .unwrap_or_else(|| self.text());
                    operations.extend(self.commit(converted));
                }
                operations.push(Operation::Commit {
                    text: ch.to_string(),
                });
            }
        }

        if !self.text().is_empty() {
            operations.push(Operation::Compose {
                text: self.text(),
                cursor: self.fixed.len() + self.spelling.cursor(),
            });
        }
        operations
    }
}

impl Decoder for PinyinEngine {
    fn personalizes(&self) -> bool {
        self.data_ready
            && self
                .session
                .allows_personalization(self.settings.personalized_suggestions)
    }
    fn expressions(&self) -> &ime_session::ExpressionState {
        &self.expressions
    }
    fn expressions_mut(&mut self) -> &mut ime_session::ExpressionState {
        &mut self.expressions
    }
    fn settings(&self) -> &EngineSettings {
        &self.settings
    }
    fn settings_mut(&mut self) -> &mut EngineSettings {
        &mut self.settings
    }

    fn key_training_samples(&self) -> Vec<(String, u32)> {
        if self.input_method == ChineseInputMethod::Zhuyin {
            self.dictionary().display_training_samples()
        } else {
            self.dictionary().key_training_samples()
        }
    }
    fn session(&self) -> &Session {
        &self.session
    }
    fn composition(&self) -> Composition {
        if let Some(composition) = self.expressions.composition() {
            return composition;
        }
        Composition {
            text: self.text(),
            cursor: self.fixed.len() + self.spelling.cursor(),
            reading: self.spelling.as_str().to_owned(),
            ..Composition::default()
        }
    }
    fn key_context(&self) -> (String, String) {
        (
            self.spelling.before_cursor().to_owned(),
            self.spelling.after_cursor().to_owned(),
        )
    }
    fn suggestions(&mut self) -> Vec<Candidate> {
        self.query_candidates();
        self.candidates.snapshot()
    }
    fn candidate(&self, id: &str) -> Option<&Candidate> {
        self.expressions
            .candidate(id)
            .or_else(|| self.candidates.candidate(id))
    }

    fn begin(&mut self, session: Session) -> Vec<Operation> {
        self.data_ready =
            ime_data::language_ready_for(ime_core::Language::Chinese, &session.locale);
        self.swipe = None;
        self.clear();
        self.session = session;
        self.load_dictionary();
        Vec::new()
    }

    fn apply(&mut self, action: Action) -> Vec<Operation> {
        if let Some(swipe) = &mut self.swipe {
            swipe.configure(&self.settings);
        }
        if matches!(action, Action::Swipe { .. } | Action::CancelSwipe { .. }) {
            return self.swipe_input(action);
        }
        let reset = matches!(action, Action::Cancel);
        let operations = match action {
            Action::Text { text, .. } => self.input(&text),
            Action::SelectCandidate { id } => self.select(&id),
            Action::Space
                if self.input_method != ChineseInputMethod::Pinyin && !self.spelling.is_empty() =>
            {
                if let Some(candidate) = self.candidates.first() {
                    self.select(&candidate.id.clone())
                } else {
                    self.commit(self.text())
                }
            }
            Action::Space => ime_session::literal_space(self),
            Action::Convert => {
                if let Some(candidate) = self.candidates.first() {
                    self.select(&candidate.id.clone())
                } else if !self.text().is_empty() {
                    self.commit(self.text())
                } else {
                    vec![Operation::Commit { text: " ".into() }]
                }
            }
            Action::Enter => {
                if self.text().is_empty() {
                    vec![Operation::PerformEnter]
                } else {
                    self.commit(self.text())
                }
            }
            Action::Delete => {
                if self.spelling.delete_previous() {
                } else if !self.fixed.is_empty() {
                    self.clear();
                } else {
                    return vec![Operation::DeleteSurrounding {
                        before: 1,
                        after: 0,
                    }];
                }

                self.composing()
            }
            Action::MoveCursor { delta } => {
                self.spelling.move_by(delta);
                self.composing()
            }
            Action::Cancel => {
                if self.text().is_empty() {
                    return Vec::new();
                }
                self.clear();
                self.composing()
            }
            _ => Vec::new(),
        };
        if reset {
            self.swipe = None;
        } else if let Some(swipe) = &mut self.swipe {
            swipe.sync(self.spelling.as_str());
        }
        self.swipe_snapshot = None;
        operations
    }

    fn select_text(&mut self, before: &str, after: &str) -> Vec<Operation> {
        self.swipe = None;
        self.session.surrounding_before = before.into();
        self.session.surrounding_after = after.into();
        let active = !self.text().is_empty();
        self.clear();
        if active {
            vec![Operation::FinishComposition]
        } else {
            Vec::new()
        }
    }

    fn end(&mut self) -> Vec<Operation> {
        if self.text().is_empty() {
            Vec::new()
        } else {
            self.commit(self.text())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ime_core::EditorKind;

    fn engine() -> PinyinEngine {
        let mut engine = PinyinEngine::default();
        engine.start(Session {
            generation: 12,
            locale: locale!("zh-CN"),
            ..Session::default()
        });
        engine
    }

    #[test]
    fn real_incremental_mapping_cursor_editing_and_commit() {
        let mut engine = engine();
        for ch in "nihao".chars() {
            engine.process(Action::text(ch.to_string()));
        }
        assert_eq!(engine.candidates.first().unwrap().text, "你好");
        let result = engine.process(Action::Convert);
        assert_eq!(result.generation, 12);
        assert_eq!(
            result.operations[0],
            Operation::Commit {
                text: "你好".into()
            }
        );
        engine.process(Action::text("ni"));
        engine.process(Action::MoveCursor { delta: -1 });
        assert_eq!(engine.process(Action::text("a")).composition.text, "nai");
        assert!(
            engine
                .candidates
                .snapshot()
                .iter()
                .any(|candidate| candidate.text == "奶")
        );
    }

    #[test]
    fn partial_phrase_continues_remaining_spelling_without_fake_clauses() {
        let mut engine = engine();
        let result = engine.process(Action::text("zhongguoren"));
        let id = result
            .candidates
            .iter()
            .find(|candidate| candidate.text == "中国")
            .unwrap()
            .id
            .clone();
        let partial = engine.process(Action::SelectCandidate { id });
        assert_eq!(partial.composition.text, "中国ren");
        assert_eq!(partial.composition.cursor, "中国ren".len());
        assert!(partial.composition.clauses.is_empty());
        assert_eq!(
            engine.process(Action::Convert).operations[0],
            Operation::Commit {
                text: "中国人".into()
            }
        );
    }

    #[test]
    fn cancel_restart_direct_mode_and_unicode_commit() {
        let mut engine = engine();
        engine.process(Action::text("ni"));
        let cancelled = engine.process(Action::Cancel);
        assert_eq!(
            cancelled.operations,
            vec![
                Operation::Compose {
                    text: String::new(),
                    cursor: 0
                },
                Operation::FinishComposition
            ]
        );
        engine.start(Session {
            kind: EditorKind::Password,
            private_mode: true,
            ..Session::default()
        });
        assert_eq!(
            engine.process(Action::text("密碼🔒")).operations,
            vec![Operation::Commit {
                text: "密碼🔒".into()
            }]
        );
    }

    #[test]
    fn learning_is_persistent_but_invisible_in_private_sessions() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("choices.json");
        let session = Session {
            locale: locale!("zh-CN"),
            ..Session::default()
        };
        let mut engine = PinyinEngine::open(file.clone()).unwrap();
        engine.start(session.clone());
        let result = engine.process(Action::text("ni"));
        let choice = result
            .candidates
            .iter()
            .find(|candidate| candidate.text == "泥")
            .unwrap()
            .clone();
        engine.process(Action::SelectCandidate { id: choice.id });
        engine.flush().unwrap();
        let mut reopened = PinyinEngine::open(file).unwrap();
        reopened.start(session.clone());
        assert_eq!(
            reopened.process(Action::text("ni")).candidates[0].text,
            "泥"
        );
        reopened.start(Session {
            private_mode: true,
            ..session.clone()
        });
        assert_ne!(
            reopened.process(Action::text("ni")).candidates[0].text,
            "泥"
        );
        reopened.configure(EngineSettings {
            personalized_suggestions: false,
            ..EngineSettings::default()
        });
        reopened.start(session);
        assert_ne!(
            reopened.process(Action::text("ni")).candidates[0].text,
            "泥"
        );
    }
}

#[cfg(test)]
mod chinese_method_tests {
    use super::*;
    use ime_session::Engine;
    fn mode(method: ChineseInputMethod, locale: &str) -> PinyinEngine {
        let mut engine = PinyinEngine::default();
        engine.set_input_method(method).unwrap();
        engine.start(Session {
            generation: 73,
            locale: locale.parse().unwrap(),
            ..Session::default()
        });
        engine
    }
    fn candidates(engine: &mut PinyinEngine, text: &str) -> Vec<Candidate> {
        engine.process(Action::text(text)).candidates
    }
    #[test]
    fn ambiguous_pinyin_keypad_converts_real_phrases_and_can_commit_them() {
        let mut engine = mode(ChineseInputMethod::Pinyin9, "zh-CN");
        for ch in "64426".chars() {
            engine.process(Action::text(ch.to_string()));
        }
        let words = engine.suggestions();
        assert!(words.iter().any(|c| c.text == "你好"), "{words:?}");
        let choice = words.iter().find(|c| c.text == "你好").unwrap();
        let update = engine.process(Action::SelectCandidate {
            id: choice.id.clone(),
        });
        assert!(update.operations.contains(&Operation::Commit {
            text: "你好".into()
        }));
        assert!(update.composition.text.is_empty());
    }
    #[test]
    fn zhuyin_profiles_never_fall_back_to_simplified_output() {
        for locale in ["zh-TW", "zh-Hant", "zh-Hant-TW", "zh-HK", "zh-CN"] {
            let mut engine = mode(ChineseInputMethod::Zhuyin, locale);
            let mut update = engine.process(Action::Cancel);
            for character in "ㄊㄞˊㄨㄢ".chars() {
                update = engine.process(Action::text(character.to_string()));
            }
            let choice = update
                .candidates
                .iter()
                .find(|candidate| matches!(candidate.text.as_str(), "台灣" | "臺灣"))
                .unwrap_or_else(|| {
                    panic!(
                        "Traditional Zhuyin unavailable for {locale}: {:?}",
                        update.candidates
                    )
                });
            assert!(
                !update
                    .candidates
                    .iter()
                    .any(|candidate| candidate.text == "台湾")
            );
            let id = choice.id.clone();
            let committed = engine.process(Action::SelectCandidate { id });
            assert!(
                committed
                    .operations
                    .iter()
                    .any(|operation| matches!(operation,
                Operation::Commit{text} if matches!(text.as_str(),"台灣"|"臺灣")))
            );
        }
    }
    #[test]
    fn zhuyin_has_traditional_phrase_conversion_tone_constraints_and_unicode_editing() {
        let mut engine = mode(ChineseInputMethod::Zhuyin, "zh-TW");
        let words = candidates(&mut engine, "ㄋㄧˇㄏㄠˇ");
        assert!(words.iter().any(|c| c.text == "你好"), "{words:?}");
        assert!(
            words
                .iter()
                .filter(|c| c.text.chars().count() == 2)
                .all(|c| c.reading.contains('ˇ'))
        );
        assert_eq!(engine.process(Action::Delete).composition.text, "ㄋㄧˇㄏㄠ");
        engine.process(Action::Cancel);
        let wrong_tone = candidates(&mut engine, "ㄋㄧˇㄏㄠˋ");
        assert!(
            wrong_tone
                .iter()
                .filter(|c| c.text == "你好")
                .all(|c| c.reading.ends_with('ˋ'))
        );
        assert!(wrong_tone.iter().any(|c| c.text == "你"));
        engine.process(Action::Cancel);
        let words = candidates(&mut engine, "ㄊㄞˊㄨㄢ");
        assert!(
            words.iter().any(|c| c.text == "台灣" || c.text == "臺灣"),
            "{words:?}"
        );
        let update = engine.process(Action::Space);
        assert!(
            update
                .operations
                .iter()
                .any(|o| matches!(o, Operation::Commit { .. }))
        );
    }
    #[test]
    fn zhuyin_nine_key_and_traditional_pinyin_share_real_vocabulary() {
        let mut engine = mode(ChineseInputMethod::Zhuyin9, "zh-TW");
        // ㄋㄧ -> groups2/7, ㄏㄠ -> groups3/9.
        let words = candidates(&mut engine, "2739");
        assert!(words.iter().any(|c| c.text == "你好"), "{words:?}");
        engine.process(Action::Cancel);
        let words = candidates(&mut engine, "2879");
        assert!(
            words
                .iter()
                .any(|candidate| matches!(candidate.text.as_str(), "台灣" | "臺灣")),
            "{words:?}"
        );
        assert!(!words.iter().any(|candidate| candidate.text == "台湾"));
        let mut engine = mode(ChineseInputMethod::Pinyin, "zh-TW");
        let words = candidates(&mut engine, "taiwan");
        assert!(
            words.iter().any(|c| c.text == "台灣" || c.text == "臺灣"),
            "{words:?}"
        );
    }
    #[test]
    fn cangjie_quick_wubi_and_strokes_query_their_own_real_codes() {
        for (method, code, expected) in [
            (ChineseInputMethod::Cangjie, "onf", "你"),
            (ChineseInputMethod::Quick, "of", "你"),
            (ChineseInputMethod::Wubi, "wqiy", "你"),
            (ChineseInputMethod::Stroke, "3235234", "你"),
        ] {
            let mut engine = mode(method, "zh-TW");
            let words = candidates(&mut engine, code);
            assert!(
                words.iter().any(|c| c.text == expected),
                "{method:?}/{code}: {words:?}"
            );
            assert_eq!(
                engine.process(Action::Delete).composition.text,
                code[..code.len() - 1]
            );
        }
    }
    #[test]
    fn xiaohe_double_pinyin_uses_initial_and_final_codes() {
        for (syllable, code) in [
            ("ni", "ni"),
            ("hao", "hc"),
            ("zhong", "vs"),
            ("guo", "go"),
            ("shuang", "ul"),
            ("xiao", "xn"),
            ("lve", "lt"),
            ("ang", "ah"),
        ] {
            assert_eq!(xiaohe_syllable(syllable).as_deref(), Some(code));
        }
        let mut engine = mode(ChineseInputMethod::Shuangpin, "zh-CN");
        let words = candidates(&mut engine, "nihc");
        assert!(words.iter().any(|c| c.text == "你好"), "{words:?}");
    }
    #[test]
    fn q9_requires_an_explicit_table_and_import_is_validated_and_persistent() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("pinyin-user.json");
        let mut engine = PinyinEngine::open(path.clone()).unwrap();
        assert!(engine.set_input_method(ChineseInputMethod::Q9).is_err());
        assert!(engine.import_q9_table("0\tbad").is_err());
        // Synthetic fixture verifies table-driven behavior, not a claim that
        // these fixture codes are the vendor's Q9 encodings.
        assert_eq!(
            engine
                .import_q9_table("# fixture\n123\t你好\t100\n124\t世界\t90\n")
                .unwrap(),
            2
        );
        engine.set_input_method(ChineseInputMethod::Q9).unwrap();
        engine.start(Session::default());
        let words = candidates(&mut engine, "123");
        assert_eq!(words[0].text, "你好");
        assert!(engine.import_q9_table("123\tbroken\tNaN").is_err());
        drop(engine);
        let mut restored = PinyinEngine::open(path.clone()).unwrap();
        restored.set_input_method(ChineseInputMethod::Q9).unwrap();
        restored.start(Session::default());
        assert_eq!(candidates(&mut restored, "124")[0].text, "世界");
        let mut writer = PinyinEngine::open(path).unwrap();
        writer.import_q9_table("124\t中文詞\t300\n").unwrap();
        restored.set_input_method(ChineseInputMethod::Q9).unwrap();
        restored.start(Session::default());
        assert_eq!(candidates(&mut restored, "124")[0].text, "中文詞");
        restored.process(Action::Cancel);
        candidates(&mut restored, "1249");
        let switched = restored
            .set_input_method(ChineseInputMethod::Zhuyin)
            .unwrap();
        assert!(
            switched.contains(&Operation::Commit {
                text: "1249".into()
            }),
            "A partial prefix conversion must not discard the unconverted suffix: {switched:?}"
        );
    }
    #[test]
    fn switching_schemes_finishes_composition_and_private_learning_stays_private() {
        let mut engine = mode(ChineseInputMethod::Pinyin9, "zh-CN");
        candidates(&mut engine, "64426");
        let operations = engine.set_input_method(ChineseInputMethod::Zhuyin).unwrap();
        assert!(
            operations
                .iter()
                .any(|o| matches!(o, Operation::Commit { .. }))
        );
        assert!(engine.composition().text.is_empty());
        engine.start(Session {
            locale: locale!("zh-TW"),
            private_mode: true,
            ..Session::default()
        });
        let choices = candidates(&mut engine, "ㄋㄧˇ");
        let id = choices.iter().find(|c| c.text == "你").unwrap().id.clone();
        engine.process(Action::SelectCandidate { id });
        assert_eq!(
            engine
                .user_dictionary
                .entries(&locale!("zh-TW"), true)
                .count(),
            0
        );
    }
    #[test]
    fn inactive_chinese_engine_does_not_build_a_dictionary_during_latin_startup() {
        let mut engine = PinyinEngine::default();
        assert!(engine.dictionary.get().is_none());
        engine.configure(EngineSettings::default());
        assert!(engine.dictionary.get().is_none());
        engine.start(Session::default());
        assert!(engine.dictionary.get().is_none());
        engine.process(Action::text("ni"));
        assert!(engine.dictionary.get().is_some());
    }
    #[test]
    fn punctuation_accepts_a_complete_conversion_without_discarding_suffixes() {
        let mut engine = mode(ChineseInputMethod::Pinyin9, "zh-CN");
        let result = engine.process(Action::text("64426。"));
        assert!(result.operations.contains(&Operation::Commit {
            text: "你好".into()
        }));
        assert!(
            result
                .operations
                .contains(&Operation::Commit { text: "。".into() })
        );
    }
    #[test]
    #[ignore = "Run in release mode for an explicit candidate-latency audit"]
    fn native_candidate_latency_audit() {
        for (method, locale, input) in [
            (ChineseInputMethod::Pinyin9, "zh-CN", "64426"),
            (ChineseInputMethod::Zhuyin, "zh-TW", "ㄋㄧˇㄏㄠˇ"),
            (ChineseInputMethod::Zhuyin9, "zh-TW", "2739"),
            (ChineseInputMethod::Shuangpin, "zh-CN", "nihc"),
            (ChineseInputMethod::Cangjie, "zh-TW", "onf"),
            (ChineseInputMethod::Quick, "zh-TW", "of"),
            (ChineseInputMethod::Wubi, "zh-CN", "wqiy"),
            (ChineseInputMethod::Stroke, "zh-CN", "3235234"),
        ] {
            let mut engine = mode(method, locale);
            let cold_start = std::time::Instant::now();
            engine.process(Action::text(input));
            let cold_us = cold_start.elapsed().as_micros();
            engine.process(Action::Cancel);
            let mut samples = Vec::new();
            for _ in 0..40 {
                for ch in input.chars() {
                    let start = std::time::Instant::now();
                    engine.process(Action::text(ch.to_string()));
                    samples.push(start.elapsed().as_nanos());
                }
                engine.process(Action::Cancel);
            }
            samples.sort();
            let p95 = samples[samples.len() * 95 / 100];
            println!(
                "CHINESE_LATENCY method={method:?} first_lookup_us={cold_us} samples={} p50_us={} p95_us={} max_us={}",
                samples.len(),
                samples[samples.len() / 2] / 1000,
                p95 / 1000,
                samples.last().unwrap() / 1000
            );
            assert!(
                p95 < 16_700_000,
                "{method:?} candidate p95 exceeded a 60Hz frame budget"
            );
        }
    }
}
