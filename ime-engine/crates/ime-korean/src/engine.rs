use crate::{HangulComposer, KoreanLexicon, decompose_to_codes, decompose_to_jamo_keys};
use ime_candidates::CandidateList;
use ime_core::{Action, Candidate, Composition, EngineSettings, Operation, Session};
use ime_dictionary::UserDictionary;
use ime_latin::{KeyboardGeometry, PhoneticSwipe};
use ime_session::Decoder;
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock},
};

pub struct KoreanEngine {
    data_ready: bool,
    composer: HangulComposer,
    settings: EngineSettings,
    session: Session,
    user: UserDictionary,
    candidates: CandidateList<String>,
    expressions: ime_session::ExpressionState,
    previous: String,
    geometry: KeyboardGeometry,
    swipe: Option<PhoneticSwipe>,
    swipe_before: Option<HangulComposer>,
    swipe_dir: Option<PathBuf>,
}
impl Default for KoreanEngine {
    fn default() -> Self {
        Self {
            data_ready: !ime_data::EXTERNAL_DATA,
            composer: HangulComposer::new(),
            settings: EngineSettings::default(),
            session: Session {
                locale: "ko-KR".parse().unwrap(),
                ..Default::default()
            },
            user: UserDictionary::new(None),
            candidates: CandidateList::default(),
            expressions: ime_session::ExpressionState::default(),
            previous: String::new(),
            geometry: KeyboardGeometry { keys: Vec::new() },
            swipe: None,
            swipe_before: None,
            swipe_dir: None,
        }
    }
}
impl KoreanEngine {
    pub fn open(path: PathBuf) -> std::io::Result<Self> {
        Ok(Self {
            user: UserDictionary::open(path.clone())?,
            swipe_dir: path.parent().map(|p| p.join("korean-swipe")),
            ..Self::default()
        })
    }
    pub fn user_dictionary(&mut self) -> &mut UserDictionary {
        &mut self.user
    }
    pub fn flush(&self) -> std::io::Result<()> {
        self.user.flush()
    }
    pub fn update_geometry(&mut self, geometry: KeyboardGeometry) {
        self.geometry = geometry.clone();
        if let Some(swipe) = &mut self.swipe {
            swipe.geometry(geometry);
        }
    }
    pub fn reset_swipe_candidate(&mut self, id: &str) {
        if let Some(word) = self.candidates.get(id) {
            let reading = decompose_to_jamo_keys(word);
            if let Some(swipe) = &mut self.swipe {
                swipe.reset_learning(&self.session.locale, Some(&reading));
            }
        }
    }
    pub fn reset_swipe_learning(&mut self, locale: &ime_core::Locale) {
        if let Some(swipe) = &mut self.swipe {
            swipe.reset_learning(locale, None);
        } else {
            PhoneticSwipe::reset_saved(self.swipe_dir.clone(), locale, None);
        }
    }
    fn compose(&self) -> Vec<Operation> {
        let text = self.composer.text();
        let cursor = text.len();
        ime_composition::compose(text, cursor)
    }
    fn learn(&mut self, text: &str) {
        if self.personalizes() {
            self.user
                .learn_word(&self.session.locale, &self.previous, text);
        }
        self.previous = text.to_owned();
    }
    fn commit(&mut self) -> Vec<Operation> {
        self.swipe = None;
        self.swipe_before = None;
        let text = self.composer.commit();
        if text.is_empty() {
            return Vec::new();
        }
        self.learn(&text);
        ime_composition::commit(text)
    }
    fn replace_word(&mut self, text: &str) {
        self.composer.reset();
        for c in decompose_to_codes(text).chars() {
            if !self.composer.feed_physical_code(c, false) {
                self.composer.feed_jamo(c);
            }
        }
    }
    fn input(&mut self, text: &str) -> Vec<Operation> {
        self.swipe = None;
        self.swipe_before = None;
        let mut ops = Vec::new();
        for c in text.chars() {
            if self.session.kind == ime_core::EditorKind::Text
                && (self.composer.feed_jamo(c) || self.composer.feed_physical_code(c, false))
            {
                continue;
            }
            ops.extend(self.commit());
            ops.push(Operation::Commit {
                text: c.to_string(),
            });
        }
        if !self.composer.is_empty() {
            ops.extend(self.compose());
        }
        ops
    }
    fn swipe_input(&mut self, action: Action) -> Vec<Operation> {
        if !self.data_ready {
            return Vec::new();
        }
        if self.session.kind != ime_core::EditorKind::Text {
            return Vec::new();
        }
        if let Action::CancelSwipe { id } = &action
            && !self
                .swipe
                .as_ref()
                .is_some_and(|s| s.has_swipe_contact(*id))
        {
            return Vec::new();
        }
        if matches!(&action,Action::Swipe{strokes}if strokes.is_empty()) {
            return Vec::new();
        }
        if let Action::Swipe { strokes } = &action
            && self
                .swipe
                .as_ref()
                .and_then(|s| s.completed_single_swipe_at())
                .is_some_and(|at| {
                    strokes.iter().all(|s| {
                        !s.sliding && s.finished && !s.points.is_empty() && s.points[0].time > at
                    })
                })
        {
            let mut taps = strokes.iter().collect::<Vec<_>>();
            taps.sort_by_key(|s| (s.points[0].time, s.id));
            let text = taps
                .into_iter()
                .map(|s| s.text.as_str())
                .collect::<String>();
            return self.input(&text);
        }
        if !self.swipe.as_ref().is_some_and(|s| s.has_swipe_contacts()) {
            self.swipe_before = Some(self.composer.clone());
        }
        if self.swipe.is_none() {
            static VOCAB: OnceLock<Arc<ime_latin::LatinDictionary>> = OnceLock::new();
            let dictionary = VOCAB
                .get_or_init(|| {
                    Arc::new(ime_latin::LatinDictionary::from_static_compiled(
                        ime_data::bytes!("korean-lexicon/swipe.bin"),
                    ))
                })
                .clone();
            let mut swipe = PhoneticSwipe::new(
                dictionary,
                &self.session,
                self.geometry.clone(),
                self.swipe_dir.clone(),
            );
            swipe.sync(&self.composer.reading());
            self.swipe = Some(swipe);
        }
        let (reading, boundary) = self.swipe.as_mut().unwrap().process(action, &self.settings);
        if !self.swipe.as_ref().is_some_and(|s| s.has_swipe_contacts()) {
            if let Some(previous) = self.swipe_before.take() {
                self.composer = previous;
            }
            return self.compose();
        }
        let mut ops = Vec::new();
        if boundary {
            let previous = self.composer.commit();
            if !previous.is_empty() {
                self.learn(&previous);
                ops.extend(ime_composition::commit(previous));
            }
            if self.settings.auto_space_between_swipes && self.session.allow_auto_space {
                ops.push(Operation::Commit { text: " ".into() });
            }
            self.swipe_before = Some(HangulComposer::new());
        }
        self.composer.reset();
        for c in reading.chars() {
            if !self.composer.feed_jamo(c) {
                self.composer.feed_physical_code(c, false);
            }
        }
        ops.extend(self.compose());
        ops
    }
    fn update_candidates(&mut self) {
        if !self.data_ready {
            self.candidates.clear();
            return;
        }
        if !self.suggests() {
            self.candidates.clear();
            return;
        }
        let text = self.composer.text();
        let reading = self.composer.reading();
        let limit = self.settings.candidate_count.max(1);
        let mut words = Vec::<(String, u64)>::new();
        if !text.is_empty() {
            words.push((text.clone(), u64::MAX));
        }
        if !text.is_empty() || self.settings.next_word_predictions {
            words.extend(
                KoreanLexicon::bundled()
                    .complete(&reading, 32, self.settings.block_potentially_offensive)
                    .into_iter()
                    .map(|w| (w.text.to_owned(), w.weight as u64)),
            );
        }
        if !self.session.private_mode {
            for entry in self.user.entries(&self.session.locale, self.personalizes()) {
                let key = if entry.reading.is_ascii() {
                    let mut c = HangulComposer::new();
                    for p in entry.reading.chars() {
                        c.feed_physical_code(p, false);
                    }
                    c.reading()
                } else {
                    decompose_to_jamo_keys(&entry.reading)
                };
                if key.starts_with(&reading) {
                    words.push((entry.text.clone(), 1_000_000_000 + entry.use_count as u64));
                }
            }
            if reading.is_empty() && self.personalizes() {
                words.extend(
                    self.user
                        .learned_next(&self.session.locale, &self.previous)
                        .into_iter()
                        .map(|(w, n)| (w.to_owned(), 2_000_000_000 + n as u64)),
                );
            }
        }
        words.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        ime_candidates::unique(&mut words, limit, |(word, _)| word.clone());
        self.candidates.replace(words.into_iter().map(|(word, _)| {
            (
                Candidate {
                    text: word.clone(),
                    reading: decompose_to_jamo_keys(&word),
                    ..Default::default()
                },
                word,
            )
        }));
    }
}
impl Decoder for KoreanEngine {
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
    fn session(&self) -> &Session {
        &self.session
    }
    fn composition(&self) -> Composition {
        if let Some(c) = self.expressions.composition() {
            return c;
        }
        let text = self.composer.text();
        Composition {
            cursor: text.len(),
            text,
            reading: self.composer.reading(),
            ..Default::default()
        }
    }
    fn key_context(&self) -> (String, String) {
        (self.composer.reading(), String::new())
    }
    fn key_training_samples(&self) -> Vec<(String, u32)> {
        KoreanLexicon::bundled()
            .entries()
            .map(|w| (decompose_to_jamo_keys(w.text), w.weight))
            .collect()
    }
    fn suggestions(&mut self) -> Vec<Candidate> {
        self.update_candidates();
        self.candidates.snapshot()
    }
    fn candidate(&self, id: &str) -> Option<&Candidate> {
        self.expressions
            .candidate(id)
            .or_else(|| self.candidates.candidate(id))
    }
    fn begin(&mut self, session: Session) -> Vec<Operation> {
        self.data_ready = ime_data::language_ready_for(ime_core::Language::Korean, &session.locale);
        self.composer.reset();
        self.candidates.clear();
        self.swipe = None;
        self.swipe_before = None;
        self.previous = session
            .surrounding_before
            .split_whitespace()
            .last()
            .unwrap_or("")
            .to_owned();
        self.session = session;
        Vec::new()
    }
    fn apply(&mut self, action: Action) -> Vec<Operation> {
        match action {
            action @ (Action::Swipe { .. } | Action::CancelSwipe { .. }) => {
                self.swipe_input(action)
            }
            Action::Text { text, .. } => self.input(&text),
            Action::Delete => {
                self.swipe = None;
                self.swipe_before = None;
                if self.composer.backspace() {
                    self.compose()
                } else {
                    vec![Operation::DeleteSurrounding {
                        before: 1,
                        after: 0,
                    }]
                }
            }
            Action::Space => {
                let mut ops = self.commit();
                ops.push(Operation::Commit { text: " ".into() });
                ops
            }
            Action::Enter => {
                let mut ops = self.commit();
                ops.push(Operation::PerformEnter);
                ops
            }
            Action::SelectCandidate { id } => {
                let Some(word) = self.candidates.get(&id).cloned() else {
                    return Vec::new();
                };
                self.replace_word(&word);
                let mut ops = self.commit();
                if self.settings.auto_space_after_candidate && self.session.allow_auto_space {
                    ops.push(Operation::Commit { text: " ".into() });
                }
                ops
            }
            Action::Cancel => {
                self.swipe = None;
                self.swipe_before = None;
                self.composer.reset();
                self.candidates.clear();
                self.compose()
            }
            Action::MoveCursor { delta } => {
                let mut ops = self.commit();
                ops.push(Operation::MoveCursor { delta });
                ops
            }
            _ => Vec::new(),
        }
    }
    fn select_text(&mut self, before: &str, after: &str) -> Vec<Operation> {
        let had = !self.composer.is_empty();
        self.composer.reset();
        self.swipe = None;
        self.swipe_before = None;
        self.session.surrounding_before = before.into();
        self.session.surrounding_after = after.into();
        self.previous = before.split_whitespace().last().unwrap_or("").into();
        if had {
            vec![Operation::FinishComposition]
        } else {
            Vec::new()
        }
    }
    fn end(&mut self) -> Vec<Operation> {
        self.commit()
    }
}
