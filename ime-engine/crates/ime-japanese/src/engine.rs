use crate::converter::{Clause, candidates, phrase_candidates, segment};
use crate::text::{convert_godan, convert_romaji, cycle, kana_mark, toggle};
use crate::{JapaneseLexicon, JapaneseWord, to_hiragana, transform_japanese};
use ime_candidates::{CandidateList, rank};
use ime_composition::{TextBuffer, commit, compose};
use ime_core::EngineSettings;
use ime_core::{
    Action, Candidate, ClauseRange, Composition, EditorKind, JapaneseMode, Operation, Session,
};
use ime_dictionary::{UserDictionary, UserEntry};
use ime_session::Decoder;
#[cfg(test)]
use ime_session::Engine;
use std::io;
use std::path::PathBuf;
use wana_kana::ConvertJapanese;

#[derive(Clone)]
struct SwipeCompositionSnapshot {
    reading: TextBuffer,
    pending: String,
    clauses: Vec<Clause>,
    selected: i32,
    last_key: Option<String>,
    cycle_index: usize,
    kana_keyboard: bool,
    prediction_dismissed: bool,
}
impl Default for SwipeCompositionSnapshot {
    fn default() -> Self {
        Self {
            reading: TextBuffer::default(),
            pending: String::new(),
            clauses: Vec::new(),
            selected: -1,
            last_key: None,
            cycle_index: 0,
            kana_keyboard: false,
            prediction_dismissed: false,
        }
    }
}
pub struct JapaneseEngine {
    swipe: Option<ime_latin::PhoneticSwipe>,
    swipe_snapshot: Option<SwipeCompositionSnapshot>,
    swipe_geometry: ime_latin::KeyboardGeometry,
    swipe_dir: Option<PathBuf>,
    expressions: ime_session::ExpressionState,
    lexicon: std::sync::OnceLock<&'static JapaneseLexicon>,
    user: UserDictionary,
    session: Session,
    settings: EngineSettings,
    mode: JapaneseMode,
    reading: TextBuffer,
    pending: String,
    candidates: CandidateList<JapaneseWord>,
    clauses: Vec<Clause>,
    selected: i32,
    last_key: Option<String>,
    cycle_index: usize,
    kana_keyboard: bool,
    input_scheme: String,
    prediction_dismissed: bool,
    previous: Option<JapaneseWord>,
    data_ready: bool,
}
impl Default for JapaneseEngine {
    fn default() -> Self {
        Self::memory()
    }
}
impl JapaneseEngine {
    pub fn memory() -> Self {
        Self::with_user(UserDictionary::default())
    }
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let directory = path.parent().map(|p| p.join("japanese-swipe"));
        let mut engine = Self::with_user(UserDictionary::open(path)?);
        engine.swipe_dir = directory;
        Ok(engine)
    }
    fn with_user(user: UserDictionary) -> Self {
        Self {
            swipe: None,
            swipe_snapshot: None,
            swipe_geometry: Default::default(),
            swipe_dir: None,
            lexicon: std::sync::OnceLock::new(),
            user,
            session: Session::default(),
            settings: EngineSettings::default(),
            mode: JapaneseMode::Hiragana,
            reading: TextBuffer::default(),
            pending: String::new(),
            candidates: CandidateList::default(),
            expressions: Default::default(),
            clauses: Vec::new(),
            selected: -1,
            last_key: None,
            cycle_index: 0,
            kana_keyboard: false,
            input_scheme: "qwerty".into(),
            prediction_dismissed: false,
            previous: None,
            data_ready: !ime_data::EXTERNAL_DATA,
        }
    }
    fn lexicon(&self) -> &'static JapaneseLexicon {
        // English startup constructs all lightweight decoder shells, but the
        // Japanese corpus and its indexes load only on a Japanese lookup.
        self.lexicon.get_or_init(JapaneseLexicon::bundled)
    }
    /// Layout selection configures preedit semantics before the next session.
    /// Display modes (hiragana/katakana/Latin) remain independent of the layout.
    pub fn set_input_scheme(&mut self, scheme: &str) -> bool {
        let scheme = match scheme {
            "kana_jis" => "kanajis",
            other => other,
        };
        if !matches!(
            scheme,
            "qwerty" | "dvorak" | "gojuon" | "kana12" | "kana12_flick" | "godan" | "kanajis"
        ) {
            return false;
        }
        if self.input_scheme != scheme {
            self.input_scheme = scheme.into();
            self.swipe = None;
            self.swipe_snapshot = None;
            self.reset_composition();
        }
        true
    }
    fn preedit(&self, input: &str, flush: bool) -> crate::RomajiResult {
        if self.input_scheme == "godan" {
            convert_godan(input, flush)
        } else {
            convert_romaji(input, flush)
        }
    }
    fn insert_direct_kana(&mut self, text: &str) {
        let normalized = to_hiragana(text);
        for ch in normalized.chars() {
            if let Some(mark) = kana_mark(ch)
                && let Some(previous) = self.reading.previous()
            {
                use unicode_normalization::UnicodeNormalization;
                let combined = (previous.to_owned() + &mark.to_string())
                    .nfc()
                    .collect::<String>();
                if combined.chars().count() == 1 {
                    self.reading.replace_previous(&combined);
                    continue;
                }
            }
            self.insert(&ch.to_string());
        }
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
            let reading = choice.reading.to_romaji();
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
    fn roman_reading(&self) -> String {
        self.reading.as_str().to_romaji() + &self.pending
    }
    fn capture_swipe_composition(&self) -> SwipeCompositionSnapshot {
        SwipeCompositionSnapshot {
            reading: self.reading.clone(),
            pending: self.pending.clone(),
            clauses: self.clauses.clone(),
            selected: self.selected,
            last_key: self.last_key.clone(),
            cycle_index: self.cycle_index,
            kana_keyboard: self.kana_keyboard,
            prediction_dismissed: self.prediction_dismissed,
        }
    }
    fn restore_swipe_composition(&mut self, snapshot: SwipeCompositionSnapshot) {
        self.reading = snapshot.reading;
        self.pending = snapshot.pending;
        self.clauses = snapshot.clauses;
        self.selected = snapshot.selected;
        self.last_key = snapshot.last_key;
        self.cycle_index = snapshot.cycle_index;
        self.kana_keyboard = snapshot.kana_keyboard;
        self.prediction_dismissed = snapshot.prediction_dismissed;
    }
    fn swipe_input(&mut self, action: Action) -> Vec<Operation> {
        if !self.data_ready {
            return Vec::new();
        }
        if self.session.kind != EditorKind::Text || self.direct() {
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
        let literal_taps = if let Action::Swipe { strokes } = &action {
            self.swipe
                .as_ref()
                .and_then(|swipe| swipe.completed_single_swipe_at())
                .filter(|at| {
                    strokes.iter().all(|stroke| {
                        !stroke.sliding
                            && stroke.finished
                            && !stroke.points.is_empty()
                            && stroke.points.len() <= 257
                            && stroke.points[0].time > *at
                            && stroke.text.chars().count() == 1
                            && stroke.text.chars().all(|c| c.is_alphabetic() || c == '\'')
                            && stroke
                                .points
                                .iter()
                                .all(|point| point.x.is_finite() && point.y.is_finite())
                            && stroke
                                .points
                                .windows(2)
                                .all(|pair| pair[0].time <= pair[1].time)
                    })
                })
                .map(|_| {
                    let mut ordered = strokes.iter().collect::<Vec<_>>();
                    ordered.sort_by_key(|stroke| (stroke.points[0].time, stroke.id));
                    ordered
                        .into_iter()
                        .map(|stroke| stroke.text.as_str())
                        .collect::<String>()
                })
        } else {
            None
        };
        if !self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.has_swipe_contacts())
        {
            self.swipe_snapshot = Some(self.capture_swipe_composition());
        }
        if self.swipe.is_none() {
            static VOCABULARY: std::sync::OnceLock<std::sync::Arc<ime_latin::LatinDictionary>> =
                std::sync::OnceLock::new();
            let dictionary = VOCABULARY
                .get_or_init(|| {
                    #[cfg(feature = "source-data")]
                    {
                        std::sync::Arc::new(ime_latin::LatinDictionary::from_words(
                            self.lexicon().key_training_samples(),
                        ))
                    }
                    #[cfg(not(feature = "source-data"))]
                    {
                        std::sync::Arc::new(ime_latin::LatinDictionary::from_static_compiled(
                            ime_data::bytes!("japanese-lexicon/swipe.bin"),
                        ))
                    }
                })
                .clone();
            let mut swipe = ime_latin::PhoneticSwipe::new(
                dictionary,
                &self.session,
                self.swipe_geometry.clone(),
                self.swipe_dir.clone(),
            );
            swipe.sync(&self.roman_reading());
            self.swipe = Some(swipe);
        }
        let finished = matches!(&action,Action::Swipe {strokes} if strokes.iter().all(|s|s.finished) && strokes.iter().any(|s|s.sliding));
        let (reading, boundary) = self.swipe.as_mut().unwrap().process(action, &self.settings);
        if let Some(text) = literal_taps {
            // The recognized word is already kana, including a confirmed final
            // ん. Feeding its romaji back through conversion with the new tap
            // would turn にほん + a into にほな. Start the typed suffix from the
            // existing canonical kana while the adapter retires its contacts.
            return self.apply(Action::text(text));
        }
        if !self
            .swipe
            .as_ref()
            .is_some_and(|swipe| swipe.has_swipe_contacts())
        {
            if let Some(snapshot) = self.swipe_snapshot.take() {
                self.restore_swipe_composition(snapshot);
            }
            return self.compose_ops();
        }
        self.prediction_dismissed = false;
        if boundary {
            self.swipe_snapshot = Some(SwipeCompositionSnapshot::default());
        }
        let mut ops = Vec::new();
        if boundary && !self.composition_text().is_empty() {
            let word = self.candidates.values().next().cloned();
            if let Some(word) = word {
                self.learn(std::slice::from_ref(&word));
                ops.extend(commit(word.text));
            } else {
                ops.extend(commit(self.composition_text()));
            }
        }
        self.clauses.clear();
        self.selected = -1;
        self.last_key = None;
        self.kana_keyboard = false;
        let converted = convert_romaji(&reading, finished);
        self.reading.set(converted.converted);
        self.pending = converted.pending;
        ops.extend(self.compose_ops());
        ops
    }
    pub fn flush(&self) -> io::Result<()> {
        self.user.flush()
    }
    /// Resolve the native Japanese Space control without changing the explicit
    /// literal-space API. Kana composition converts/cycles; empty and direct
    /// alphanumeric editors insert a real separator.
    pub fn contextual_space_action(&self) -> Action {
        if self.session.kind != EditorKind::Text
            || self.direct()
            || (self.reading.is_empty() && self.pending.is_empty() && self.clauses.is_empty())
        {
            Action::Space
        } else {
            Action::Convert
        }
    }
    pub fn user_dictionary(&mut self) -> &mut UserDictionary {
        &mut self.user
    }
    fn direct(&self) -> bool {
        matches!(
            self.mode,
            JapaneseMode::Latin
                | JapaneseMode::FullLatin
                | JapaneseMode::Number
                | JapaneseMode::FullNumber
        )
    }

    fn insert(&mut self, value: &str) {
        self.reading.insert(value)
    }
    fn flush_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let r = self.preedit(&self.pending, true);
        self.insert(&(r.converted + r.pending.as_str()));
        self.pending.clear()
    }
    fn pending_display(&self) -> String {
        let r = self.preedit(&self.pending, false);
        r.converted + r.pending.as_str()
    }
    fn rendered(&self) -> String {
        transform_japanese(self.reading.as_str(), self.mode)
    }
    fn composition_text(&self) -> String {
        if self.clauses.is_empty() {
            let mut out = transform_japanese(self.reading.before_cursor(), self.mode);
            out.push_str(&transform_japanese(&self.pending_display(), self.mode));
            out.push_str(&transform_japanese(self.reading.after_cursor(), self.mode));
            out
        } else {
            self.clauses
                .iter()
                .map(|c| c.word().text.as_str())
                .collect()
        }
    }
    fn composition_cursor(&self) -> usize {
        if self.clauses.is_empty() {
            transform_japanese(self.reading.before_cursor(), self.mode).len()
                + transform_japanese(&self.pending_display(), self.mode).len()
        } else {
            self.clauses
                .iter()
                .take(self.selected.max(0) as usize + 1)
                .map(|c| c.word().text.len())
                .sum()
        }
    }
    fn compose_ops(&self) -> Vec<Operation> {
        compose(self.composition_text(), self.composition_cursor())
    }
    fn query_candidates(&mut self) {
        if !self.data_ready {
            self.candidates.clear();
            return;
        }
        if !self.clauses.is_empty() {
            self.refresh_clause();
            return;
        }
        if !self.direct()
            && !self.prediction_dismissed
            && self.reading.is_empty()
            && !self.pending.is_empty()
        {
            self.set_candidates(vec![JapaneseWord::pseudo(
                self.composition_text(),
                self.pending.clone(),
                -1000,
            )]);
            return;
        }
        if self.direct()
            || self.prediction_dismissed
            || (self.reading.is_empty() && self.previous.is_none())
        {
            self.candidates.clear();
            return;
        }
        // A trailing n can mean ん for candidate lookup while remaining pending
        // in the editor, so a following vowel can still form na/ni/etc.
        let terminal_n = self.pending == "n";
        let key = if terminal_n {
            self.reading.before_cursor().to_owned() + "ん" + self.reading.after_cursor()
        } else {
            self.reading.as_str().to_owned()
        };
        let previous = self.previous.as_ref();
        let mut words: Vec<_> = self
            .user
            .entries(&self.session.locale, self.personalizes())
            .filter(|e| {
                if key.is_empty() {
                    previous.is_some_and(|p| e.previous == p.text)
                } else {
                    e.reading.starts_with(&key)
                }
            })
            .map(entry_word)
            .collect();
        let limit = self.settings.candidate_count;
        words.extend(self.lexicon().predict(&key, limit));
        let complete_reading = terminal_n
            || (self
                .swipe
                .as_ref()
                .is_some_and(|swipe| swipe.has_swipe_contacts())
                && self.pending.is_empty());
        if complete_reading {
            words.extend(self.lexicon().exact(&key));
        }
        rank(
            &mut words,
            limit,
            |a, b| {
                (complete_reading && b.reading == key)
                    .cmp(&(complete_reading && a.reading == key))
                    .then(b.frequency.cmp(&a.frequency))
            },
            |word| word.text.clone(),
        );
        if !key.is_empty() {
            let (phrases, literal): (Vec<_>, Vec<_>) = phrase_candidates(
                self.lexicon(),
                &self.user,
                &self.session.locale,
                !self.personalizes(),
                &key,
                limit,
            )
            .into_iter()
            .partition(|word| word.annotation != "literal");
            words.extend(phrases);
            let reading = self.reading.before_cursor().to_owned()
                + &self.pending_display()
                + self.reading.after_cursor();
            words.extend(self.lexicon().fuzzy(&reading, self.kana_keyboard, limit));
            words.extend(literal);
            words.extend(
                candidates(
                    self.lexicon(),
                    &self.user,
                    &self.session.locale,
                    !self.personalizes(),
                    &key,
                )
                .into_iter()
                .filter(|word| word.frequency < 0),
            );
        }
        ime_candidates::unique(&mut words, limit, |word| word.text.clone());
        self.set_candidates(words)
    }
    fn refresh_clause(&mut self) {
        let private = !self.personalizes();
        let lexicon = self.lexicon();
        for clause in &mut self.clauses {
            clause.choices = candidates(
                lexicon,
                &self.user,
                &self.session.locale,
                private,
                &clause.selected.reading,
            );
        }
        let words = self
            .clauses
            .get(self.selected.max(0) as usize)
            .map(|c| c.choices.clone())
            .unwrap_or_default();
        self.set_candidates(words)
    }
    fn set_candidates(&mut self, words: Vec<JapaneseWord>) {
        self.candidates.replace(words.into_iter().map(|word| {
            let candidate = Candidate {
                text: word.text.clone(),
                reading: word.reading.clone(),
                annotation: word.annotation.clone(),
                is_correction: word.annotation == "typo",
                ..Candidate::default()
            };
            (candidate, word)
        }));
    }

    fn reset_composition(&mut self) {
        self.reading.clear();
        self.pending.clear();
        self.candidates.clear();
        self.clauses.clear();
        self.selected = -1;
        self.last_key = None;
        self.cycle_index = 0;
        self.prediction_dismissed = false;
        self.kana_keyboard = false
    }
    fn learn(&mut self, words: &[JapaneseWord]) {
        if !self.personalizes() {
            return;
        }
        let mut previous = self
            .previous
            .as_ref()
            .map(|w| w.text.clone())
            .unwrap_or_default();
        for word in words {
            self.user.learn(UserEntry {
                locale: self.session.locale.clone(),
                reading: word.reading.clone(),
                text: word.text.clone(),
                previous: previous.clone(),
                left_pos: word.left_pos,
                right_pos: word.right_pos,
                learned: true,
                use_count: 1,
            });
            previous = word.text.clone()
        }
        let _ = self.user.flush();
    }
    fn commit_words(&mut self, words: Vec<JapaneseWord>) -> Vec<Operation> {
        if let Some(swipe) = &mut self.swipe {
            swipe.accept(
                &words
                    .iter()
                    .map(|w| w.reading.to_romaji())
                    .collect::<String>(),
            );
        }
        let text: String = words.iter().map(|w| w.text.as_str()).collect();
        self.learn(&words);
        self.previous = words.last().cloned();
        self.reset_composition();

        commit(text)
    }
    fn commit_conversion(&mut self, ops: &mut Vec<Operation>) {
        if self.clauses.is_empty() {
            return;
        }
        let words: Vec<_> = self.clauses.iter().map(|c| c.word().clone()).collect();
        let text: String = words.iter().map(|w| w.text.as_str()).collect();
        self.learn(&words);
        self.previous = words.last().cloned();
        self.reset_composition();
        ops.push(Operation::Commit { text });
        ops.push(Operation::FinishComposition)
    }
}
impl Decoder for JapaneseEngine {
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
        self.lexicon().key_training_samples()
    }
    fn session(&self) -> &Session {
        &self.session
    }
    fn composition(&self) -> Composition {
        if let Some(composition) = self.expressions.composition() {
            return composition;
        }
        let text = self.composition_text();
        let clauses = if self.clauses.is_empty() {
            if text.is_empty() {
                Vec::new()
            } else {
                vec![ClauseRange {
                    start: 0,
                    end: text.len(),
                }]
            }
        } else {
            let mut at = 0;
            self.clauses
                .iter()
                .map(|c| {
                    let start = at;
                    at += c.word().text.len();
                    ClauseRange { start, end: at }
                })
                .collect()
        };
        Composition {
            text,
            cursor: self.composition_cursor(),
            reading: self.reading.as_str().to_owned(),
            clauses,
            selected_clause: self.selected,
        }
    }
    fn key_context(&self) -> (String, String) {
        // Keep the model in the physical layout's alphabet, including pending
        // romaji which is not yet part of composition.reading.
        if matches!(self.input_scheme.as_str(), "qwerty" | "dvorak" | "godan") {
            (
                self.reading.before_cursor().to_romaji() + &self.pending,
                self.reading.after_cursor().to_romaji(),
            )
        } else {
            (
                self.reading.before_cursor().to_owned(),
                self.reading.after_cursor().to_owned(),
            )
        }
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
            ime_data::language_ready_for(ime_core::Language::Japanese, &session.locale);
        self.swipe = None;
        self.swipe_snapshot = None;
        self.reset_composition();
        self.previous = None;
        self.mode = match session.kind {
            EditorKind::Password => JapaneseMode::Latin,
            EditorKind::Number | EditorKind::Phone | EditorKind::DateTime => JapaneseMode::Number,
            _ => JapaneseMode::Hiragana,
        };
        self.session = session;
        Vec::new()
    }
    fn apply(&mut self, action: Action) -> Vec<Operation> {
        if let Some(swipe) = &mut self.swipe {
            swipe.configure(&self.settings);
        }
        if matches!(action, Action::Swipe { .. } | Action::CancelSwipe { .. }) {
            return self.swipe_input(action);
        }
        self.prediction_dismissed = matches!(action, Action::Cancel) && self.clauses.is_empty();
        self.swipe_snapshot = None;
        let reset = matches!(
            action,
            Action::Cancel | Action::SetJapaneseMode { .. } | Action::KanaKey { .. }
        );
        let operations = match action {
            Action::Swipe { .. } | Action::CancelSwipe { .. } => unreachable!(),
            Action::Text { text, .. } => {
                let mut ops = Vec::new();
                self.commit_conversion(&mut ops);
                self.last_key = None;
                self.prediction_dismissed = false;
                self.kana_keyboard = text
                    .chars()
                    .any(|ch| ('ぁ'..='ヿ').contains(&ch) || ('ｦ'..='ﾟ').contains(&ch));
                if self.direct() {
                    let value = transform_japanese(&text, self.mode);
                    self.insert(&value)
                } else {
                    for ch in text.chars() {
                        if ch.is_ascii() {
                            self.pending.push(ch);
                            let r = self.preedit(&self.pending, false);
                            self.insert(&r.converted);
                            self.pending = r.pending
                        } else {
                            self.flush_pending();
                            self.insert_direct_kana(&ch.to_string())
                        }
                    }
                }

                ops.extend(self.compose_ops());
                ops
            }
            Action::KanaKey { kana } => {
                let mut ops = Vec::new();
                self.commit_conversion(&mut ops);
                self.flush_pending();
                self.kana_keyboard = true;
                if self.direct() {
                    self.last_key = None;
                    self.insert(&transform_japanese(&kana, self.mode));
                    ops.extend(self.compose_ops());
                    return ops;
                }
                let values = cycle(&kana);
                if values.is_empty() {
                    self.last_key = None;
                    self.insert_direct_kana(&kana);

                    ops.extend(self.compose_ops());
                    return ops;
                }
                if self.last_key.as_deref() == Some(&kana) && self.reading.cursor() > 0 {
                    self.cycle_index = (self.cycle_index + 1) % values.len();
                    self.reading.replace_previous(values[self.cycle_index]);
                } else {
                    self.last_key = Some(kana);
                    self.cycle_index = 0;
                    self.insert(values[0])
                }

                ops.extend(self.compose_ops());
                ops
            }
            Action::ReverseCycle => {
                if !self.clauses.is_empty() {
                    return self.cycle_clause(-1);
                }
                if let Some(key) = self.last_key.clone() {
                    let values = cycle(&key);
                    if !values.is_empty() && self.reading.cursor() > 0 {
                        self.cycle_index = (self.cycle_index + values.len() - 1) % values.len();
                        self.reading.replace_previous(values[self.cycle_index]);
                    }
                }
                self.compose_ops()
            }
            Action::ToggleKana => {
                if !self.clauses.is_empty() {
                    return Vec::new();
                }
                self.flush_pending();
                if self.reading.cursor() > 0
                    && let Some(value) = self
                        .reading
                        .previous()
                        .and_then(|previous| toggle(&to_hiragana(previous)))
                {
                    self.reading.replace_previous(value);
                    self.last_key = None;
                }
                self.compose_ops()
            }
            Action::Delete => {
                if !self.clauses.is_empty() {
                    self.clauses.clear();
                    self.selected = -1
                }
                self.last_key = None;
                if !self.pending.is_empty() {
                    self.pending.pop();
                } else if self.reading.delete_previous() {
                } else {
                    return vec![Operation::DeleteSurrounding {
                        before: 1,
                        after: 0,
                    }];
                }

                self.compose_ops()
            }
            Action::MoveCursor { delta } => {
                if !self.clauses.is_empty() {
                    return self.change_clause(delta);
                }
                self.flush_pending();
                self.last_key = None;
                self.reading.move_by(delta);

                self.compose_ops()
            }
            Action::Space => ime_session::literal_space(self),
            Action::Convert => {
                if self.direct() {
                    let s = transform_japanese(" ", self.mode);
                    self.insert(&s);

                    return self.compose_ops();
                }
                self.flush_pending();
                if !self.data_ready {
                    // Romaji/kana conversion is built in. Kanji segmentation
                    // requires the downloaded lexicon; retain canonical kana.
                    return self.compose_ops();
                }
                if self.reading.is_empty() {
                    return vec![Operation::Commit { text: " ".into() }];
                }
                if self.clauses.is_empty() {
                    self.clauses = segment(
                        self.lexicon(),
                        &self.user,
                        &self.session.locale,
                        !self.personalizes(),
                        self.reading.as_str(),
                    );
                    self.selected = 0;

                    self.compose_ops()
                } else {
                    self.cycle_clause(1)
                }
            }
            Action::ChangeClause { delta } => self.change_clause(delta),
            Action::Cancel => {
                if self.clauses.is_empty() {
                    self.candidates.clear()
                } else {
                    self.clauses.clear();
                    self.selected = -1;
                }
                self.compose_ops()
            }
            Action::SelectCandidate { id } => {
                let Some(word) = self.candidates.get(&id).cloned() else {
                    return Vec::new();
                };
                if self.clauses.is_empty() {
                    self.commit_words(vec![word])
                } else {
                    let i = self.selected as usize;
                    let Some(choice) = self.clauses[i]
                        .choices
                        .iter()
                        .position(|w| w.text == word.text)
                    else {
                        return Vec::new();
                    };
                    self.clauses[i].selected = self.clauses[i].choices[choice].clone();
                    if i + 1 == self.clauses.len() {
                        let words = self.clauses.iter().map(|c| c.word().clone()).collect();
                        self.commit_words(words)
                    } else {
                        self.selected += 1;

                        self.compose_ops()
                    }
                }
            }
            Action::SetJapaneseMode { mode } => {
                self.flush_pending();
                let text = self.composition_text();
                self.reset_composition();
                self.mode = mode;

                if text.is_empty() {
                    Vec::new()
                } else {
                    commit(text)
                }
            }
            Action::Enter => {
                if !self.clauses.is_empty() {
                    let words = self.clauses.iter().map(|c| c.word().clone()).collect();
                    self.commit_words(words)
                } else {
                    self.flush_pending();
                    let text = self.rendered();
                    if text.is_empty() {
                        vec![Operation::PerformEnter]
                    } else {
                        let word =
                            JapaneseWord::pseudo(text.clone(), self.reading.as_str().to_owned(), 0);
                        self.learn(std::slice::from_ref(&word));
                        self.previous = Some(word);
                        self.reset_composition();

                        vec![Operation::Commit { text }, Operation::FinishComposition]
                    }
                }
            }
        };
        if reset {
            self.swipe = None;
            self.swipe_snapshot = None;
        } else {
            let reading = self.roman_reading();
            if let Some(swipe) = &mut self.swipe {
                swipe.sync(&reading);
            }
        }
        operations
    }
    fn select_text(&mut self, before: &str, after: &str) -> Vec<Operation> {
        self.swipe = None;
        self.swipe_snapshot = None;
        self.session.surrounding_before = before.into();
        self.session.surrounding_after = after.into();
        let had = !self.composition_text().is_empty();
        self.reset_composition();
        self.previous = None;
        if had {
            vec![Operation::FinishComposition]
        } else {
            Vec::new()
        }
    }
    fn end(&mut self) -> Vec<Operation> {
        self.flush_pending();
        let text = self.composition_text();
        self.reset_composition();
        if text.is_empty() {
            Vec::new()
        } else {
            commit(text)
        }
    }
}
impl JapaneseEngine {
    fn cycle_clause(&mut self, delta: i32) -> Vec<Operation> {
        let Some(c) = self.clauses.get_mut(self.selected.max(0) as usize) else {
            return Vec::new();
        };
        if c.choices.is_empty() {
            return Vec::new();
        }
        let current = c
            .choices
            .iter()
            .position(|word| word.text == c.selected.text);
        let next = current.map_or(if delta < 0 { c.choices.len() - 1 } else { 0 }, |index| {
            (index as i32 + delta).rem_euclid(c.choices.len() as i32) as usize
        });
        c.selected = c.choices[next].clone();

        self.compose_ops()
    }
    fn change_clause(&mut self, delta: i32) -> Vec<Operation> {
        if self.clauses.is_empty() {
            return self.apply(Action::MoveCursor { delta });
        }
        self.selected = (self.selected + delta).clamp(0, self.clauses.len() as i32 - 1);

        self.compose_ops()
    }
}
fn entry_word(e: &UserEntry) -> JapaneseWord {
    JapaneseWord {
        text: e.text.clone(),
        reading: e.reading.clone(),
        left_pos: e.left_pos,
        right_pos: e.right_pos,
        frequency: if e.learned {
            600 + e.use_count.min(399) as i32
        } else {
            500 + e.use_count.min(99) as i32
        },
        annotation: if e.learned { "learned" } else { "user" }.into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "source-data")]
    #[ignore = "full source phonetic vocabulary/index regeneration oracle"]
    fn static_swipe_vocabulary_equals_exact_source_pipeline() {
        let samples = JapaneseEngine::memory().key_training_samples();
        let source = ime_latin::LatinDictionary::from_words(samples);
        let bytes = ime_data::bytes!("japanese-lexicon/swipe.bin");
        assert_eq!(ime_latin::compile_dictionary(&source), bytes.as_slice());
        let packed = ime_latin::LatinDictionary::from_static_compiled(bytes);
        assert_eq!(source.entries(), packed.entries());
    }
    fn engine() -> JapaneseEngine {
        JapaneseEngine::default()
    }
    fn text(value: &str) -> Action {
        Action::text(value)
    }

    #[test]
    fn construction_configuration_and_empty_sessions_do_not_load_the_lexicon() {
        let started = std::time::Instant::now();
        let mut memory = JapaneseEngine::memory();
        assert!(memory.lexicon.get().is_none());
        memory.configure(EngineSettings::default());
        assert!(memory.lexicon.get().is_none());
        memory.start(Session::default());
        assert!(memory.lexicon.get().is_none());
        memory.process(text("n"));
        assert!(
            memory.lexicon.get().is_none(),
            "A pending consonant needs no dictionary lookup"
        );
        println!(
            "JAPANESE_LAZY_CONSTRUCTION memory_configure_start_pending_us={:.3}",
            started.elapsed().as_secs_f64() * 1e6
        );
        let storage = tempfile::tempdir().unwrap();
        let mut persisted = JapaneseEngine::open(storage.path().join("user.msgpack")).unwrap();
        assert!(persisted.lexicon.get().is_none());
        persisted.start(Session {
            kind: EditorKind::Password,
            ..Default::default()
        });
        persisted.process(text("password"));
        assert!(
            persisted.lexicon.get().is_none(),
            "Direct editors must never load a conversion model"
        );
        memory.process(text("i"));
        assert!(
            memory.lexicon.get().is_some(),
            "The first real Japanese reading loads the model"
        );
    }
    #[test]
    fn qwerty_romaji_and_utf8_cursor_editing() {
        let mut e = engine();
        let s = Session {
            generation: 42,
            ..Session::default()
        };
        e.start(s);
        assert_eq!("きょう", e.process(text("kyou")).composition.text);
        assert_eq!(
            6,
            e.process(Action::MoveCursor { delta: -1 })
                .composition
                .cursor
        );
        let u = e.process(text("a"));
        assert_eq!("きょあう", u.composition.text);
        assert_eq!(9, u.composition.cursor);
        assert_eq!(42, u.generation);
    }

    #[test]
    fn pending_romaji_remains_selectable_and_gojuon_uses_the_same_engine() {
        let mut e = engine();
        e.start(Session::default());
        let update = e.process(text("k"));
        let literal = update
            .candidates
            .iter()
            .find(|c| c.text == "k")
            .expect("pending letter candidate");
        let selected = e.process(Action::SelectCandidate {
            id: literal.id.clone(),
        });
        assert!(
            selected
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit {text} if text=="k"))
        );
        e.start(Session::default());
        e.process(text("は"));
        assert_eq!(e.process(Action::ToggleKana).composition.text, "ば");
        assert_eq!(e.process(Action::ToggleKana).composition.text, "ぱ");
        e.process(text("つ"));
        assert_eq!(e.process(Action::ToggleKana).composition.text, "ぱっ");
    }
    #[test]
    fn native_japanese_space_converts_cycles_and_keeps_literal_space_distinct() {
        let mut e = engine();
        e.start(Session {
            locale: "ja-JP".parse().unwrap(),
            private_mode: true,
            ..Session::default()
        });
        assert_eq!(e.contextual_space_action(), Action::Space);
        let empty = e.process(e.contextual_space_action());
        assert!(
            empty
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text} if text==" "))
        );
        e.process(text("にほん"));
        assert_eq!(e.contextual_space_action(), Action::Convert);
        let first = e.process(e.contextual_space_action());
        assert_eq!(first.composition.text, "日本");
        assert!(
            !first
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text} if text==" "))
        );
        let second = e.process(e.contextual_space_action());
        assert!(!second.composition.text.is_empty());
        assert_ne!(second.composition.text, first.composition.text);
        assert!(!second.composition.clauses.is_empty());
        let literal = e.process(Action::Space);
        assert!(literal.composition.text.is_empty());
        assert!(
            literal
                .operations
                .iter()
                .any(|op| matches!(op,Operation::Commit{text} if text==" "))
        );
    }
    #[test]
    fn native_japanese_space_finishes_direct_alphanumeric_without_conversion() {
        for mode in [
            JapaneseMode::Latin,
            JapaneseMode::FullLatin,
            JapaneseMode::Number,
            JapaneseMode::FullNumber,
        ] {
            let mut e = engine();
            e.start(Session {
                private_mode: true,
                ..Session::default()
            });
            e.process(Action::SetJapaneseMode { mode });
            let displayed = e.process(text("abc12")).composition.text;
            assert_eq!(e.contextual_space_action(), Action::Space);
            let update = e.process(e.contextual_space_action());
            assert!(update.composition.text.is_empty());
            assert!(
                update
                    .operations
                    .iter()
                    .any(|op| matches!(op,Operation::Commit{text} if text==" "))
            );
            assert!(e.surrounding_text().0.ends_with(&format!("{displayed} ")));
        }
    }
    #[test]
    fn unresolved_n_flushes_before_real_dictionary_conversion() {
        let mut e = engine();
        e.start(Session::default());
        assert_eq!("n", e.process(text("n")).composition.text);
        let u = e.process(Action::Convert);
        assert_eq!("ん", u.composition.reading);
        let mut e = engine();
        e.start(Session::default());
        e.process(text("nihon"));
        let u = e.process(Action::Convert);
        assert_eq!("日本", u.composition.text);
    }
    #[test]
    fn multitap_reverse_and_dakuten() {
        let mut e = engine();
        e.start(Session::default());
        assert_eq!(
            "か",
            e.process(Action::KanaKey { kana: "か".into() })
                .composition
                .text
        );
        assert_eq!(
            "き",
            e.process(Action::KanaKey { kana: "か".into() })
                .composition
                .text
        );
        assert_eq!("か", e.process(Action::ReverseCycle).composition.text);
        assert_eq!("が", e.process(Action::ToggleKana).composition.text);
    }
    #[test]
    fn katakana_mode_queries_canonical_hiragana() {
        let mut e = engine();
        e.start(Session::default());
        e.process(Action::SetJapaneseMode {
            mode: JapaneseMode::Katakana,
        });
        let u = e.process(text("ka"));
        assert_eq!("カ", u.composition.text);
        assert!(u.candidates.iter().any(|c| c.reading.starts_with('か')));
    }
    #[test]
    fn conversion_exposes_clause_navigation() {
        let mut e = engine();
        e.start(Session::default());
        e.process(text("toukyoudaigaku"));
        let u = e.process(Action::Convert);
        assert!(!u.composition.clauses.is_empty());
        assert_eq!(0, u.composition.selected_clause);
        let u = e.process(Action::ChangeClause { delta: 1 });
        assert!(u.composition.selected_clause >= 0);
    }
    #[test]
    fn selecting_prediction_learns_context() {
        let mut e = engine();
        e.start(Session::default());
        let u = e.process(text("toukyou"));
        let tokyo = u
            .candidates
            .iter()
            .find(|c| c.text == "東京")
            .unwrap()
            .id
            .clone();
        let u = e.process(Action::SelectCandidate { id: tokyo });
        assert!(
            matches!(u.operations.as_slice(),[Operation::Commit{text},Operation::FinishComposition] if text=="東京")
        );
        assert!(
            e.user
                .entries(&e.session.locale, true)
                .any(|x| x.text == "東京" && x.learned)
        );
    }
    #[test]
    fn private_reads_user_but_hides_learning_and_does_not_write() {
        let mut e = engine();
        let locale = Session::default().locale;
        e.user.add(UserEntry {
            locale: locale.clone(),
            reading: "ふも".into(),
            text: "Fumo".into(),
            previous: String::new(),
            left_pos: 0,
            right_pos: 0,
            learned: false,
            use_count: 1,
        });
        e.user.learn(UserEntry {
            locale: locale.clone(),
            reading: "ふも".into(),
            text: "秘密".into(),
            previous: String::new(),
            left_pos: 0,
            right_pos: 0,
            learned: true,
            use_count: 1,
        });
        let s = Session {
            private_mode: true,
            ..Session::default()
        };
        e.start(s);
        let u = e.process(text("fumo"));
        assert!(
            u.candidates
                .iter()
                .any(|c| c.text == "Fumo" && c.annotation == "user")
        );
        assert!(!u.candidates.iter().any(|c| c.text == "秘密"));
        let id = u
            .candidates
            .iter()
            .find(|c| c.text == "Fumo")
            .unwrap()
            .id
            .clone();
        e.process(Action::SelectCandidate { id });
        assert_eq!(
            1,
            e.user.entries(&locale, true).filter(|x| x.learned).count()
        );
    }
    #[test]
    fn full_width_direct_and_empty_delete_operations() {
        let mut e = engine();
        e.start(Session::default());
        e.process(Action::SetJapaneseMode {
            mode: JapaneseMode::FullLatin,
        });
        assert_eq!("Ａ１　", e.process(text("A1 ")).composition.text);
        e.process(Action::Enter);
        assert!(matches!(
            e.process(Action::Delete).operations.as_slice(),
            [Operation::DeleteSurrounding {
                before: 1,
                after: 0
            }]
        ));
    }
    #[test]
    fn deleting_last_character_clears_composition() {
        let mut e = engine();
        e.start(Session::default());
        e.process(text("a"));
        let u = e.process(Action::Delete);
        assert!(u.composition.text.is_empty());
        assert!(
            matches!(u.operations.as_slice(),[Operation::Compose{text,cursor:0},Operation::FinishComposition] if text.is_empty())
        );
    }
    #[test]
    fn editor_kinds_start_direct_modes() {
        for kind in [
            EditorKind::Number,
            EditorKind::Phone,
            EditorKind::DateTime,
            EditorKind::Password,
        ] {
            let mut e = engine();
            let s = Session {
                kind,
                ..Session::default()
            };
            e.start(s);
            let u = e.process(text("12"));
            assert!(u.composition.text.is_empty());
            assert_eq!(u.operations, vec![Operation::Commit { text: "12".into() }]);
            assert!(u.candidates.is_empty());
        }
    }
    #[test]
    fn disabled_learning_keeps_user_dictionary_visible() {
        let mut e = engine();
        let locale = Session::default().locale;
        e.user.add(UserEntry {
            locale: locale.clone(),
            reading: "ふも".into(),
            text: "Fumo".into(),
            previous: String::new(),
            left_pos: 0,
            right_pos: 0,
            learned: false,
            use_count: 1,
        });
        e.configure(EngineSettings {
            personalized_suggestions: false,
            ..EngineSettings::default()
        });
        e.start(Session::default());
        let u = e.process(text("fumo"));
        let id = u
            .candidates
            .iter()
            .find(|c| c.text == "Fumo")
            .unwrap()
            .id
            .clone();
        e.process(Action::SelectCandidate { id });
        assert!(!e.user.entries(&locale, true).any(|x| x.learned));
    }
    #[test]
    fn external_selection_finishes_without_learning() {
        let mut e = engine();
        e.start(Session::default());
        e.process(text("kana"));
        let u = e.selection_changed("outside", "cursor");
        assert!(u.composition.text.is_empty());
        assert_eq!(vec![Operation::FinishComposition], u.operations);
        assert!(!e.user.entries(&e.session.locale, true).any(|x| x.learned));
        assert_eq!("あ", e.process(text("a")).composition.text);
    }
    #[test]
    fn cancel_restores_reading_after_conversion() {
        let mut e = engine();
        e.start(Session::default());
        e.process(text("nihon"));
        e.process(Action::Convert);
        let u = e.process(Action::Cancel);
        assert_eq!("にほん", u.composition.text);
    }
    #[test]
    fn persistence_round_trip_and_clear_learning() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("ja.json");
        {
            let mut e = JapaneseEngine::open(path.clone()).unwrap();
            e.start(Session::default());
            let u = e.process(text("nihon"));
            let id = u
                .candidates
                .iter()
                .find(|c| c.text == "日本")
                .unwrap()
                .id
                .clone();
            e.process(Action::SelectCandidate { id });
            e.flush().unwrap();
        }
        {
            let mut e = JapaneseEngine::open(path).unwrap();
            let locale = Session::default().locale;
            assert!(
                e.user_dictionary()
                    .entries(&locale, true)
                    .any(|x| x.text == "日本")
            );
            e.user_dictionary().clear_learning(&locale);
            assert!(
                !e.user_dictionary()
                    .entries(&locale, true)
                    .any(|x| x.learned)
            );
        }
    }
}
