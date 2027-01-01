use ime_session::Decoder;
#[cfg(test)]
use ime_session::Engine;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use ime_core::{Action, Candidate, Composition, EditorKind, EngineSettings, Operation, Session};

use ime_candidates::{CandidateList, rank, unique};
use ime_composition::{TextBuffer, commit, compose};

use super::{KeyboardGeometry, LatinDictionary};
use ime_dictionary::UserDictionary;

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct SpellcheckResult {
    pub valid: bool,
    pub suggestions: Vec<String>,
    pub has_recommended_suggestion: bool,
}

#[derive(Debug, Clone)]
struct Ranked {
    word: String,
    score: f32,
    appropriate: bool,
}
#[derive(Debug, Clone)]
struct Correction {
    original: String,
    committed: String,
}
#[derive(Debug, Clone)]
struct Recorrection {
    word: String,
    before: usize,
    after: usize,
    context: String,
}

#[derive(Default)]
struct SwipeComposition {
    mode: super::gesture::GestureMode,
    sealed: Option<(u64, String)>,
    personal: Option<super::gesture_learning::PersonalSwipe>,
    prefix: String,
    suffix: String,
    prefix_from_swipe: bool,
    prefix_gesture: Option<super::gesture_edit::PendingGesture>,
    prefix_input: Vec<(i32, i32)>,
    strokes: Vec<ime_core::SwipeStroke>,
    ranked: Vec<Ranked>,
}

pub struct LatinEngine {
    word_from_swipe: bool,
    custom_dictionary: bool,
    gesture_memory: super::gesture_memory::GestureMemory,
    pending_gesture: Option<super::gesture_edit::PendingGesture>,
    retired_swipes: std::collections::VecDeque<u64>,
    swipe: Option<SwipeComposition>,
    expressions: ime_session::ExpressionState,
    settings: EngineSettings,
    dictionary: Arc<LatinDictionary>,
    personal: UserDictionary,
    geometry: KeyboardGeometry,
    session: Session,
    composing: TextBuffer,
    input: Vec<(i32, i32)>,
    context_before: String,
    context_after: String,
    candidates: CandidateList<Ranked>,
    last_correction: Option<Correction>,
    recorrection: Option<Recorrection>,
}

impl LatinEngine {
    /// Construct without touching any bundled language data. The normal slot
    /// retains learning storage; a temporary basic slot deliberately has none.
    pub fn unloaded(data_dir: Option<PathBuf>) -> Self {
        Self::with_dictionary(
            Arc::new(LatinDictionary::from_words(std::iter::empty())),
            &icu_locale_core::locale!("en-US"),
            data_dir,
            false,
        )
    }
    pub fn basic() -> Self {
        Self::with_dictionary(
            Arc::new(LatinDictionary::from_words(std::iter::empty())),
            &icu_locale_core::locale!("en-US"),
            None,
            true,
        )
    }
    pub fn user_dictionary(&mut self) -> &mut UserDictionary {
        &mut self.personal
    }
    /// Drop the word-local snapshot after explicit history/vocabulary changes.
    pub fn invalidate_swipe_learning(&mut self) {
        if let Some(swipe) = &mut self.swipe {
            swipe.personal = None;
            swipe.ranked.clear();
        }
    }
    pub fn flush(&mut self) -> std::io::Result<()> {
        self.personal.flush()?;
        self.gesture_memory.flush()
    }
    pub fn reset_swipe_learning(&mut self, locale: &ime_core::Locale, word: Option<&str>) {
        self.gesture_memory.reset(locale, word);
        let _ = self.gesture_memory.flush();
        self.pending_gesture = None;
        self.invalidate_swipe_learning();
    }

    pub fn bundled(data_dir: Option<PathBuf>) -> Result<Self, super::DictionaryError> {
        Self::for_locale(&icu_locale_core::locale!("en-US"), data_dir)
    }

    pub fn for_locale(
        locale: &ime_core::Locale,
        data_dir: Option<PathBuf>,
    ) -> Result<Self, super::DictionaryError> {
        let dictionary = bundled_dictionary(locale)?;
        Ok(Self::with_dictionary(dictionary, locale, data_dir, false))
    }
    pub(crate) fn with_dictionary(
        dictionary: Arc<LatinDictionary>,
        locale: &ime_core::Locale,
        data_dir: Option<PathBuf>,
        custom_dictionary: bool,
    ) -> Self {
        Self {
            custom_dictionary,
            word_from_swipe: false,
            swipe: None,
            retired_swipes: Default::default(),
            settings: Default::default(),
            dictionary,
            personal: UserDictionary::new(data_dir.as_ref().map(|path| path.join("latin.msgpack"))),
            gesture_memory: super::gesture_memory::GestureMemory::new(
                data_dir.map(|path| path.join("swipe-trajectories.msgpack")),
            ),
            pending_gesture: None,
            geometry: Default::default(),
            session: Session {
                locale: locale.clone(),
                ..Session::default()
            },
            composing: TextBuffer::default(),
            input: Vec::new(),
            context_before: String::new(),
            context_after: String::new(),
            candidates: CandidateList::default(),
            expressions: Default::default(),
            last_correction: None,
            recorrection: None,
        }
    }
    pub fn update_geometry(&mut self, geometry: KeyboardGeometry) {
        self.geometry = geometry;
    }
    pub fn import_contacts<I: IntoIterator<Item = String>>(&mut self, values: I) {
        if !self.session.private_mode {
            self.personal.import_contacts(&self.session.locale, values);
        }
    }
    pub fn clear_contacts(&mut self) {
        self.personal.clear_contacts();
    }
    pub fn spellcheck(&self, word: &str, limit: usize) -> SpellcheckResult {
        if word.trim().is_empty() {
            return SpellcheckResult::default();
        }
        let valid = self.is_valid(word);
        if valid {
            return SpellcheckResult {
                valid,
                ..Default::default()
            };
        }
        let ranked = self.rank(word, &vec![(-1, -1); word.chars().count()], limit);
        SpellcheckResult {
            valid: false,
            has_recommended_suggestion: ranked
                .first()
                .is_some_and(|r| normalized_similarity(word, &r.word) >= 0.72),
            suggestions: ranked
                .into_iter()
                .map(|r| {
                    preserve_case(
                        word,
                        &r.word,
                        self.settings.lowercase_suggestions,
                        &self.session.locale,
                    )
                })
                .collect(),
        }
    }

    /// Administrative queries do not restart or overwrite the active editor.
    pub fn spellcheck_for_locale(
        &mut self,
        locale: &ime_core::Locale,
        word: &str,
        limit: usize,
    ) -> std::io::Result<SpellcheckResult> {
        let dictionary = bundled_dictionary(locale).map_err(std::io::Error::other)?;
        self.personal.refresh()?;
        let previous_dictionary = std::mem::replace(&mut self.dictionary, dictionary);
        let previous_session = std::mem::replace(
            &mut self.session,
            Session {
                locale: locale.clone(),
                ..Session::default()
            },
        );
        let result = self.spellcheck(word, limit);
        self.session = previous_session;
        self.dictionary = previous_dictionary;
        Ok(result)
    }

    fn is_valid(&self, word: &str) -> bool {
        self.dictionary
            .contains(&lower_for_locale(word, &self.session.locale))
            || (!self.session.private_mode
                && self
                    .personal
                    .word_score(&self.session.locale, word)
                    .is_some())
    }
    fn query_candidates(&mut self) {
        if let Some(swipe) = &self.swipe
            && !swipe.ranked.is_empty()
        {
            self.publish_candidates(swipe.ranked.clone());
            return;
        }
        let candidates = if let Some(recorrection) = &self.recorrection {
            self.word_candidates(
                &recorrection.word,
                &vec![(-1, -1); recorrection.word.chars().count()],
            )
        } else if !self.composing.is_empty() {
            self.word_candidates(self.composing.as_str(), &self.input)
        } else {
            self.predictions()
        };
        self.publish_candidates(candidates);
    }

    /// Move the word surrounding the cursor from editor context into composition.
    /// Used for both insertion and backspace so edits keep one consistent range.
    fn reopen_word(&mut self) -> Option<Operation> {
        if !self.composing.is_empty() {
            return None;
        }
        let word = find_token(&self.context_before, &self.context_after, self.session.kind)?;
        self.composing.set(word.word);
        self.composing.move_by(-(word.after as i32));
        self.input = vec![(-1, -1); self.composing.as_str().chars().count()];
        self.context_before = word.context;
        let tail = self
            .context_after
            .char_indices()
            .nth(word.after)
            .map_or(self.context_after.len(), |(offset, _)| offset);
        self.context_after.drain(..tail);
        Some(Operation::DeleteSurrounding {
            before: word.before,
            after: word.after,
        })
    }
    fn rank(&self, typed: &str, input: &[(i32, i32)], limit: usize) -> Vec<Ranked> {
        let folded = crate::dictionary::fold_case(&lower_for_locale(typed, &self.session.locale));
        struct Scored<'a> {
            word: &'a str,
            score: f32,
            appropriate: bool,
        }
        let mut values = Vec::new();
        if self.personalizes() {
            if let Some(expansion) = self.personal.shortcut(&self.session.locale, typed) {
                values.push(Scored {
                    word: expansion,
                    score: 10_000.0,
                    appropriate: false,
                });
            }
            for (word, score) in self.personal.prefix_words(&self.session.locale, typed) {
                values.push(Scored {
                    word,
                    score: score as f32,
                    appropriate: false,
                });
            }
        }
        let personalized: Vec<_> = if self.personalizes() {
            self.personal
                .entries(&self.session.locale, false)
                .map(|entry| entry.text.as_str())
                .chain(
                    self.personal
                        .contacts(&self.session.locale)
                        .map(|entry| entry.reading.as_str()),
                )
                .collect()
        } else {
            Vec::new()
        };
        for (index, distance) in self.dictionary.spelling.ranked_search(
            &folded,
            input,
            &self.geometry,
            limit,
            &personalized,
        ) {
            let entry = self.dictionary.entry(index);
            if entry.not_a_word
                || (entry.possibly_offensive && self.settings.block_potentially_offensive)
            {
                continue;
            }
            let entry_folded = self.dictionary.spelling.folded(index);
            let contraction = entry_folded.contains(['\'', '’'])
                && entry_folded
                    .chars()
                    .filter(|c| !matches!(c, '\'' | '’'))
                    .eq(folded.chars().filter(|c| !matches!(c, '\'' | '’')));
            if distance > 2.25 && !entry_folded.starts_with(&folded) && !contraction {
                continue;
            }
            let prefix_bonus = if contraction {
                4.0
            } else if entry_folded.starts_with(&folded) {
                2.2
            } else {
                0.0
            };
            let personal = if self.personalizes() {
                self.personal
                    .word_score(&self.session.locale, entry.word)
                    .unwrap_or(0) as f32
                    / 300.0
            } else {
                0.0
            };
            values.push(Scored {
                word: entry.word,
                score: prefix_bonus + entry.frequency as f32 / 80.0 + personal - distance,
                appropriate: distance > 0.0 && distance <= 1.25,
            });
            for (shortcut, probability) in entry.shortcuts.iter() {
                if shortcut.eq_ignore_ascii_case(typed) {
                    values.push(Scored {
                        word: entry.word,
                        score: 8.0 + probability as f32,
                        appropriate: false,
                    });
                }
            }
        }
        // Borrow dictionary strings through ranking; allocate only the winners.
        values.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.word.len().cmp(&b.word.len()))
        });
        let mut seen = std::collections::HashSet::new();
        values
            .into_iter()
            .filter(|value| seen.insert(value.word.to_lowercase()))
            .take(limit)
            .map(|value| Ranked {
                word: value.word.into(),
                score: value.score,
                appropriate: value.appropriate,
            })
            .collect()
    }
    #[cfg(test)]
    fn rank_exhaustive(&self, typed: &str, input: &[(i32, i32)], limit: usize) -> Vec<Ranked> {
        let folded = crate::dictionary::fold_case(&lower_for_locale(typed, &self.session.locale));
        let mut values = Vec::new();
        if self.personalizes() {
            if let Some(expansion) = self.personal.shortcut(&self.session.locale, typed) {
                values.push(Ranked {
                    word: expansion.into(),
                    score: 10_000.0,
                    appropriate: false,
                });
            }
            for (word, score) in self.personal.prefix_words(&self.session.locale, typed) {
                values.push(Ranked {
                    word: word.to_owned(),
                    score: score as f32,
                    appropriate: false,
                });
            }
        }
        let mut scorer = SpellingDistance::new(&folded, input, &self.geometry);
        let mut seen = std::collections::HashSet::new();
        for index in self
            .dictionary
            .prefix_indices(&folded)
            .into_iter()
            .chain(self.dictionary.length_indices(folded.chars().count()))
            .filter(|&i| seen.insert(i))
        {
            let distance = scorer.measure(self.dictionary.spelling.folded(index));
            let entry = self.dictionary.entry(index);
            if entry.not_a_word
                || (entry.possibly_offensive && self.settings.block_potentially_offensive)
            {
                continue;
            }
            let entry_folded = self.dictionary.spelling.folded(index);
            let contraction = entry_folded.contains(['\'', '’'])
                && entry_folded
                    .chars()
                    .filter(|c| !matches!(c, '\'' | '’'))
                    .eq(folded.chars().filter(|c| !matches!(c, '\'' | '’')));
            if distance > 2.25 && !entry_folded.starts_with(&folded) && !contraction {
                continue;
            }
            let prefix_bonus = if contraction {
                4.0
            } else if entry_folded.starts_with(&folded) {
                2.2
            } else {
                0.0
            };
            let personal = if self.personalizes() {
                self.personal
                    .word_score(&self.session.locale, entry.word)
                    .unwrap_or(0) as f32
                    / 300.0
            } else {
                0.0
            };
            values.push(Ranked {
                word: entry.word.to_owned(),
                score: prefix_bonus + entry.frequency as f32 / 80.0 + personal - distance,
                appropriate: distance > 0.0 && distance <= 1.25,
            });
            for (shortcut, probability) in entry.shortcuts.iter() {
                if shortcut.eq_ignore_ascii_case(typed) {
                    values.push(Ranked {
                        word: entry.word.to_owned(),
                        score: 8.0 + probability as f32,
                        appropriate: false,
                    });
                }
            }
        }
        rank(
            &mut values,
            limit,
            |a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| a.word.len().cmp(&b.word.len()))
            },
            |value| value.word.to_lowercase(),
        );
        values
    }
    fn email_candidates(&self, typed: &str) -> Vec<Ranked> {
        let mut values = vec![Ranked {
            word: typed.into(),
            score: f32::MAX,
            appropriate: false,
        }];
        if self.personalizes() {
            let prefix = typed.to_lowercase();
            let mut saved: Vec<_> = self
                .personal
                .entries(&self.session.locale, true)
                .filter(|entry| {
                    is_email_address(&entry.text) && entry.text.to_lowercase().starts_with(&prefix)
                })
                .collect();
            saved.sort_by_key(|entry| std::cmp::Reverse(entry.use_count));
            values.extend(saved.into_iter().map(|entry| Ranked {
                word: entry.text.clone(),
                score: entry.use_count as f32,
                appropriate: false,
            }));
        }
        let (local, prefix) = typed.split_once('@').unwrap_or((typed, ""));
        if !local.is_empty() && !prefix.contains('@') {
            for domain in [
                "gmail.com",
                "outlook.com",
                "yahoo.com",
                "icloud.com",
                "hotmail.com",
                "aol.com",
                "proton.me",
                "protonmail.com",
                "live.com",
                "msn.com",
                "me.com",
                "mac.com",
                "mail.com",
                "gmx.com",
            ] {
                if domain.starts_with(&prefix.to_ascii_lowercase()) {
                    values.push(Ranked {
                        word: format!("{local}@{domain}"),
                        score: 0.0,
                        appropriate: false,
                    });
                }
            }
        }
        unique(&mut values, self.settings.candidate_count.max(1), |value| {
            value.word.to_lowercase()
        });
        values
    }
    fn word_candidates(&self, word: &str, input: &[(i32, i32)]) -> Vec<Ranked> {
        if self.session.kind == EditorKind::Email {
            return self.email_candidates(word);
        }
        let mut values = vec![Ranked {
            word: word.into(),
            score: f32::MAX,
            appropriate: false,
        }];
        values.extend(self.rank(word, input, self.settings.candidate_count));
        unique(&mut values, self.settings.candidate_count.max(1), |value| {
            value.word.to_lowercase()
        });
        for value in &mut values {
            value.word = preserve_case(
                word,
                &value.word,
                self.settings.lowercase_suggestions,
                &self.session.locale,
            );
        }
        values
    }
    fn predictions(&self) -> Vec<Ranked> {
        if self.session.kind == EditorKind::Email {
            return Vec::new();
        }
        let previous = previous_word(&self.context_before);
        if previous.is_empty() {
            return Vec::new();
        }
        let mut values = Vec::new();
        if self.personalizes() {
            for (word, count) in self
                .personal
                .learned_next(&self.session.locale, previous)
                .into_iter()
                .take(self.settings.candidate_count)
            {
                values.push((word.to_owned(), 1000 + count));
            }
        }
        if let Some(index) = self.dictionary.entry_index(previous) {
            for (target, probability) in self.dictionary.next_indices(index) {
                let entry = self.dictionary.entry(target);
                if !(entry.not_a_word
                    || (entry.possibly_offensive && self.settings.block_potentially_offensive))
                {
                    values.push((entry.word.to_owned(), probability as u32));
                }
            }
        }
        // The seven AOSP v202 dictionaries in this source snapshot carry complete unigram
        // vocabularies but no encoded bigrams. Until learning adds contextual counts, expose
        // their highest-frequency valid entries as dictionary-backed predictions.
        if values.is_empty() {
            values.extend(
                self.dictionary
                    .spelling
                    .common(
                        self.settings.block_potentially_offensive,
                        self.settings.candidate_count,
                    )
                    .map(|i| self.dictionary.entry(i))
                    .filter(|entry| {
                        !(entry.not_a_word
                            || (entry.possibly_offensive
                                && self.settings.block_potentially_offensive))
                    })
                    .take(self.settings.candidate_count)
                    .map(|entry| (entry.word.to_owned(), entry.frequency as u32)),
            );
        }
        rank(
            &mut values,
            self.settings.candidate_count,
            |a, b| b.1.cmp(&a.1),
            |value| value.0.to_lowercase(),
        );
        values
            .into_iter()
            .map(|(word, score)| Ranked {
                word: if self.settings.lowercase_suggestions {
                    word.to_lowercase()
                } else {
                    word
                },
                score: score as f32,
                appropriate: false,
            })
            .collect()
    }
    fn publish_candidates(&mut self, values: Vec<Ranked>) {
        self.candidates.replace(values.into_iter().map(|value| {
            let candidate = Candidate {
                text: value.word.clone(),
                ..Candidate::default()
            };
            (candidate, value)
        }));
    }
    fn should_correct(&self, candidate: Option<&Ranked>) -> bool {
        self.settings.auto_correction
            && self.session.allow_auto_correction
            && self.suggests()
            && !matches!(self.session.kind, EditorKind::Url | EditorKind::Email)
            && candidate.is_some_and(|c| {
                c.appropriate
                    && !self.is_valid(self.composing.as_str())
                    && normalized_similarity(self.composing.as_str(), &c.word)
                        >= self.settings.auto_correction_threshold
            })
    }
    fn learn(&mut self, previous_context: &str, word: &str) {
        self.learn_with_origin(previous_context, word, false);
    }
    fn learn_with_origin(&mut self, previous_context: &str, word: &str, selected: bool) {
        let gesture = self.pending_gesture.take();
        if self.personalizes() {
            if let Some(pending) = gesture {
                let explicit = !selected && pending.explicit_remap(word);
                self.gesture_memory
                    .learn(&self.session.locale, word, pending.shape, explicit);
                let _ = self.gesture_memory.flush();
            }
            if self.session.kind == EditorKind::Email {
                if !is_email_address(word) {
                    return;
                }
                self.personal.learn(ime_dictionary::UserEntry {
                    locale: self.session.locale.clone(),
                    reading: word.to_lowercase(),
                    text: word.into(),
                    previous: String::new(),
                    left_pos: 0,
                    right_pos: 0,
                    learned: true,
                    use_count: 1,
                });
            } else {
                self.personal.learn_word(
                    &self.session.locale,
                    previous_word(previous_context),
                    word,
                );
            }
            let _ = self.personal.flush();
        }
    }
    fn commit_composing(&mut self, separator: &str, allow_correction: bool) -> Vec<Operation> {
        self.word_from_swipe = false;
        let typed = self.composing.as_str().to_owned();
        let alternative = self.candidates.values().find(|c| c.word != typed);
        let corrected = if allow_correction && self.should_correct(alternative) {
            alternative.unwrap().word.clone()
        } else {
            typed.clone()
        };
        let previous = self.context_before.clone();
        self.composing.clear();
        self.input.clear();
        let committed = format!("{corrected}{separator}");
        self.context_before.push_str(&committed);
        if corrected != typed {
            self.last_correction = Some(Correction {
                original: typed,
                committed,
            });
        }
        self.learn(&previous, &corrected);
        let mut ops = vec![
            Operation::Commit { text: corrected },
            Operation::FinishComposition,
        ];
        if !separator.is_empty() {
            ops.push(Operation::Commit {
                text: separator.into(),
            });
        }
        ops
    }
    fn separator(&mut self, separator: &str) -> Vec<Operation> {
        let mut operations = Vec::new();
        if self.session.kind == EditorKind::Text
            && separator.chars().count() == 1
            && ".,!?:;…)]}".contains(separator)
            && self.context_before.ends_with(' ')
        {
            self.context_before.pop();
            operations.push(Operation::DeleteSurrounding {
                before: 1,
                after: 0,
            });
        }
        self.context_before.push_str(separator);
        operations.push(Operation::Commit {
            text: separator.into(),
        });
        operations
    }

    pub(crate) fn sync_phonetic_reading(&mut self, reading: &str) {
        self.retire_swipe();
        self.composing.set(reading.to_owned());
        self.input = vec![(-1, -1); reading.chars().count()];
    }
    pub(crate) fn has_swipe_contacts(&self) -> bool {
        self.swipe
            .as_ref()
            .is_some_and(|swipe| !swipe.strokes.is_empty())
    }
    pub(crate) fn has_swipe_contact(&self, id: u64) -> bool {
        self.swipe
            .as_ref()
            .is_some_and(|swipe| swipe.strokes.iter().any(|stroke| stroke.id == id))
    }
    pub(crate) fn completed_single_swipe_at(&self) -> Option<u64> {
        self.swipe
            .as_ref()
            .filter(|swipe| {
                swipe.mode == super::gesture::GestureMode::Single
                    && swipe.strokes.iter().all(|stroke| stroke.finished)
            })
            .and_then(|swipe| swipe.sealed.as_ref().map(|(time, _)| *time))
    }
    pub(crate) fn accept_phonetic_reading(&mut self, reading: &str) {
        self.word_from_swipe = false;
        self.retire_swipe();
        self.learn("", reading);
        self.composing.clear();
        self.input.clear();
    }
    fn retire_swipe(&mut self) {
        if let Some(swipe) = self.swipe.take() {
            if self.personalizes()
                && swipe.prefix.is_empty()
                && swipe.strokes.iter().all(|s| s.finished)
                && swipe.strokes.iter().any(|s| s.sliding)
            {
                self.pending_gesture = super::gesture_memory::Shape::capture(
                    &swipe.strokes,
                    &self.geometry,
                    swipe.mode,
                )
                .map(|shape| {
                    super::gesture_edit::PendingGesture::new(
                        shape,
                        self.composing.as_str().to_owned(),
                    )
                });
            }
            for stroke in swipe.strokes {
                self.retired_swipes.push_back(stroke.id);
            }
            while self.retired_swipes.len() > 256 {
                self.retired_swipes.pop_front();
            }
        }
    }

    fn swipe_update(
        &mut self,
        strokes: Vec<ime_core::SwipeStroke>,
        cancel: Option<u64>,
    ) -> Vec<Operation> {
        // The recognizer is intentionally restricted to Latin prose. Direct editors
        // are also guarded centrally by ime-session before they reach this method.
        if self.session.kind != EditorKind::Text {
            return vec![];
        }
        let strokes: Vec<_> = strokes
            .into_iter()
            .filter(|s| {
                !self.retired_swipes.contains(&s.id)
                    && !s.points.is_empty()
                    && s.points.len() <= 257
                    && s.text.chars().count() == 1
                    && s.text
                        .chars()
                        .all(|c| ime_core::is_lexical_character(c) || c == '\'')
                    && s.points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
                    && s.points.windows(2).all(|p| p[0].time <= p[1].time)
            })
            .collect();
        if self.swipe.is_none() && (cancel.is_some() || strokes.is_empty()) {
            return vec![];
        }
        if cancel.is_none()
            && !strokes.is_empty()
            && self.completed_single_swipe_at().is_some_and(|at| {
                strokes
                    .iter()
                    .all(|stroke| !stroke.sliding && stroke.finished && stroke.points[0].time > at)
            })
        {
            // A completed single-finger word followed by an ordinary native
            // tap is typed text. Re-entering the interleaving search lets its
            // skip transitions silently discard the new letter. Genuine
            // overlapping/interleaved contacts keep their existing window.
            self.retire_swipe();
            let mut strokes = strokes;
            strokes.sort_by_key(|stroke| (stroke.points[0].time, stroke.id));
            let mut operations = Vec::new();
            for stroke in strokes {
                self.retired_swipes.push_back(stroke.id);
                let point = stroke.points[0];
                operations.extend(self.apply(Action::Text {
                    text: stroke.text,
                    x: point.x as i32,
                    y: point.y as i32,
                }));
            }
            while self.retired_swipes.len() > 256 {
                self.retired_swipes.pop_front();
            }
            return operations;
        }
        let mut operations = Vec::new();
        if self.swipe.is_none()
            && self.word_from_swipe
            && self.settings.auto_space_between_swipes
            && self.session.allow_auto_space
            && !self.composing.is_empty()
            && strokes.iter().any(|s| s.sliding)
        {
            operations.extend(self.commit_composing(" ", false));
        }
        if self.swipe.is_none() {
            operations.extend(self.reopen_word());
        }
        let mut swipe = self.swipe.take().unwrap_or_else(|| SwipeComposition {
            prefix: self.composing.before_cursor().to_string(),
            suffix: self.composing.as_str()[self.composing.cursor()..].to_string(),
            prefix_from_swipe: self.word_from_swipe,
            prefix_gesture: self.pending_gesture.clone(),
            prefix_input: self.input.clone(),
            ..Default::default()
        });
        if self.settings.auto_space_between_swipes
            && self.session.allow_auto_space
            && swipe.suffix.is_empty()
            && let Some((time, word)) = swipe.sealed.clone()
            && strokes.iter().any(|s| {
                s.sliding
                    && s.points[0].time > time
                    && (swipe.mode == super::gesture::GestureMode::Single
                        || s.points[0].time.saturating_sub(time) > 180)
            })
        {
            // Single-finger words space on the next slide. Interleaved words
            // retain a short lift/re-touch window for the other thumb's segment.
            // Tentative taps from the new contact are moved with it, not committed.
            let next: Vec<_> = swipe
                .strokes
                .iter()
                .filter(|s| s.points[0].time > time)
                .cloned()
                .collect();
            self.retired_swipes.extend(
                swipe
                    .strokes
                    .iter()
                    .filter(|s| s.points[0].time <= time)
                    .map(|s| s.id),
            );
            while self.retired_swipes.len() > 256 {
                self.retired_swipes.pop_front();
            }
            if self.personalizes() && swipe.prefix.is_empty() {
                let previous: Vec<_> = swipe
                    .strokes
                    .iter()
                    .filter(|s| s.points[0].time <= time)
                    .cloned()
                    .collect();
                self.pending_gesture =
                    super::gesture_memory::Shape::capture(&previous, &self.geometry, swipe.mode)
                        .map(|shape| super::gesture_edit::PendingGesture::new(shape, word.clone()));
            }
            self.composing.set(word);
            if !self.composing.is_empty() {
                operations.extend(self.commit_composing(" ", false));
            }
            swipe = SwipeComposition {
                strokes: next,
                ..Default::default()
            };
        }
        if let Some(id) = cancel {
            swipe.strokes.retain(|s| s.id != id);
            self.retired_swipes.push_back(id);
            while self.retired_swipes.len() > 256 {
                self.retired_swipes.pop_front();
            }
        }
        for stroke in strokes {
            if self.retired_swipes.contains(&stroke.id) {
                continue;
            }
            if let Some(old) = swipe.strokes.iter_mut().find(|s| s.id == stroke.id) {
                // Finished contacts cannot be resurrected by delayed frames.
                if !old.finished
                    && stroke.points.last().unwrap().time >= old.points.last().unwrap().time
                {
                    *old = stroke;
                }
            } else if swipe.strokes.len() < 64 {
                swipe.strokes.push(stroke);
            }
        }
        swipe.strokes.sort_by_key(|s| (s.points[0].time, s.id));
        if swipe.strokes.len() > 1
            && (swipe.sealed.is_none() || swipe.strokes.iter().all(|s| s.finished))
        {
            swipe.mode = super::gesture::GestureMode::Interleaved;
        }
        swipe.ranked.clear();
        let sliding = swipe.strokes.iter().any(|s| s.sliding);
        self.word_from_swipe |= sliding;
        let text = if sliding {
            if self.personalizes() && swipe.personal.is_none() {
                swipe.personal = Some(super::gesture_learning::PersonalSwipe::new(
                    &self.personal,
                    &self.session.locale,
                    previous_word(&self.context_before),
                    &self.dictionary,
                ));
            }
            if !self.personalizes() {
                swipe.personal = None;
            }
            let traces = &swipe.strokes;
            let seed = if swipe.prefix.is_empty() {
                swipe.strokes.first().map(|s| s.text.as_str()).unwrap_or("")
            } else {
                &swipe.prefix
            };
            let request = crate::gesture::GestureRequest {
                strokes: traces,
                prefix: &swipe.prefix,
                geometry: &self.geometry,
                block_offensive: self.settings.block_potentially_offensive,
                limit: self.settings.candidate_count.max(1),
                mode: swipe.mode,
                locale: &self.session.locale,
            };
            let recognition = self
                .dictionary
                .gesture
                .recognize(request, self.dictionary.vocabulary());
            #[cfg(feature = "neural")]
            let evidence = recognition.neural;
            swipe.ranked = recognition
                .ranked
                .into_iter()
                .map(|(index, cost)| Ranked {
                    word: format!(
                        "{}{}",
                        preserve_case(
                            seed,
                            self.dictionary.entry(index).word,
                            self.settings.lowercase_suggestions,
                            &self.session.locale
                        ),
                        swipe.suffix
                    ),
                    score: -cost,
                    appropriate: false,
                })
                .collect();
            #[cfg(feature = "neural")]
            let neural_merged = if let Some(evidence) = evidence.as_ref() {
                let personal_proposals = swipe
                    .personal
                    .as_ref()
                    .map(|personal| {
                        personal.lexicon.decode_geometric(
                            crate::gesture::GestureRequest {
                                limit: request.limit.min(32),
                                ..request
                            },
                            crate::packed::Vocabulary::Owned(&personal.entries),
                        )
                    })
                    .unwrap_or_default();
                let unsupported = swipe.personal.as_ref().and_then(|personal| {
                    personal_proposals
                        .iter()
                        .filter(|(id, _)| !evidence.can_score(&personal.entries[*id].word))
                        .map(|(id, cost)| *cost - personal.bonus(&personal.entries[*id].word))
                        .min_by(f32::total_cmp)
                });
                // The trunk emits 32 time steps. A long/repeated custom code can
                // have no CTC alignment at all. Preserve the existing recognizer
                // for that event only when such a custom word wins the comparable
                // geometric ranking; never inject its distance into neural scores.
                let capacity_fallback = unsupported.map(|unsupported| {
                    let legacy = self
                        .dictionary
                        .gesture
                        .decode_geometric(request, self.dictionary.vocabulary());
                    let mut supported = legacy
                        .iter()
                        .map(|(id, cost)| {
                            *cost
                                - swipe
                                    .personal
                                    .as_ref()
                                    .map_or(0., |p| p.bonus(self.dictionary.entry(*id).word))
                        })
                        .fold(f32::INFINITY, f32::min);
                    if let Some(personal) = &swipe.personal {
                        supported = personal_proposals
                            .iter()
                            .filter(|(id, _)| evidence.can_score(&personal.entries[*id].word))
                            .map(|(id, cost)| *cost - personal.bonus(&personal.entries[*id].word))
                            .fold(supported, f32::min);
                    }
                    (unsupported < supported, legacy)
                });
                if let Some((true, legacy)) = capacity_fallback {
                    swipe.ranked = legacy
                        .into_iter()
                        .map(|(index, cost)| Ranked {
                            word: format!(
                                "{}{}",
                                preserve_case(
                                    seed,
                                    self.dictionary.entry(index).word,
                                    self.settings.lowercase_suggestions,
                                    &self.session.locale
                                ),
                                swipe.suffix
                            ),
                            score: -cost,
                            appropriate: false,
                        })
                        .collect();
                    false
                } else {
                    // Old geometric costs and normalized neural scores have different
                    // origins/scales. Geometry may propose learned words, never rank
                    // them independently above the neural result. Rescore the bounded
                    // union (including bundled candidates) on this same CTC lattice.
                    let mut proposals = std::collections::BTreeMap::<String, (String, f32)>::new();
                    for candidate in &swipe.ranked {
                        let word = candidate
                            .word
                            .strip_suffix(&swipe.suffix)
                            .unwrap_or(&candidate.word);
                        proposals.insert(
                            lower_for_locale(word, &self.session.locale),
                            (word.to_owned(), 0.),
                        );
                    }
                    let mut has_learned_proposal = false;
                    if let Some(personal) = &swipe.personal {
                        for (index, _) in personal_proposals {
                            let word = &personal.entries[index].word;
                            proposals
                                .entry(lower_for_locale(word, &self.session.locale))
                                .or_insert((word.clone(), 0.));
                            has_learned_proposal = true;
                        }
                        has_learned_proposal |= proposals
                            .values()
                            .any(|(word, _)| personal.bonus(word) > 0.);
                    }
                    if self.personalizes()
                        && let Some(shape) = super::gesture_memory::Shape::capture(
                            traces,
                            &self.geometry,
                            swipe.mode,
                        )
                    {
                        let mut memories =
                            self.gesture_memory.candidates(&self.session.locale, &shape);
                        memories.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                        memories.truncate(32);
                        for (word, cost) in memories {
                            if self.settings.block_potentially_offensive
                                && self
                                    .dictionary
                                    .get_view(&word)
                                    .is_some_and(|e| e.possibly_offensive || e.not_a_word)
                            {
                                continue;
                            }
                            let proposal = proposals
                                .entry(lower_for_locale(&word, &self.session.locale))
                                .or_insert((word, 0.));
                            // A prototype is a bounded prior, not standalone evidence.
                            // Multiple prototypes for one word cannot stack bonuses.
                            proposal.1 = proposal.1.max((-cost).clamp(0., 1.));
                            has_learned_proposal = true;
                        }
                    }
                    if has_learned_proposal {
                        // Custom vocabulary has no population frequency. Use the
                        // current best's neutral prior, then its bounded local bonus;
                        // a missing AOSP frequency must not erase custom-word support.
                        let reference = swipe
                            .ranked
                            .first()
                            .and_then(|r| {
                                self.dictionary
                                    .get_view(r.word.strip_suffix(&swipe.suffix).unwrap_or(&r.word))
                            })
                            .map_or(0, |e| e.frequency);
                        let mut rescored = Vec::with_capacity(proposals.len());
                        for (_, (word, memory_bonus)) in proposals {
                            let frequency = self
                                .dictionary
                                .get_view(&word)
                                .map_or(reference, |e| e.frequency);
                            if let Some(score) = evidence.score(&word, frequency) {
                                let prior = swipe.personal.as_ref().map_or(0., |p| p.bonus(&word));
                                rescored.push(Ranked {
                                    word: format!(
                                        "{}{}",
                                        preserve_case(
                                            seed,
                                            &word,
                                            self.settings.lowercase_suggestions,
                                            &self.session.locale
                                        ),
                                        swipe.suffix
                                    ),
                                    score: score + prior + memory_bonus,
                                    appropriate: false,
                                });
                            }
                        }
                        if !rescored.is_empty() {
                            rank(
                                &mut rescored,
                                self.settings.candidate_count.max(1),
                                |a, b| b.score.total_cmp(&a.score),
                                |r| lower_for_locale(&r.word, &self.session.locale),
                            );
                            swipe.ranked = rescored;
                        }
                    }
                    true
                }
            } else {
                false
            };
            #[cfg(not(feature = "neural"))]
            let neural_merged = false;
            if !neural_merged {
                if let Some(personal) = &swipe.personal {
                    for candidate in &mut swipe.ranked {
                        let word = candidate
                            .word
                            .strip_suffix(&swipe.suffix)
                            .unwrap_or(&candidate.word);
                        candidate.score += personal.bonus(word);
                    }
                    for (index, cost) in personal.lexicon.decode_geometric(
                        request,
                        crate::packed::Vocabulary::Owned(&personal.entries),
                    ) {
                        let word = &personal.entries[index].word;
                        swipe.ranked.push(Ranked {
                            word: format!(
                                "{}{}",
                                preserve_case(
                                    seed,
                                    word,
                                    self.settings.lowercase_suggestions,
                                    &self.session.locale
                                ),
                                swipe.suffix
                            ),
                            score: -cost + personal.bonus(word),
                            appropriate: false,
                        });
                    }
                    rank(
                        &mut swipe.ranked,
                        self.settings.candidate_count.max(1),
                        |a, b| b.score.total_cmp(&a.score),
                        |candidate| candidate.word.to_lowercase(),
                    );
                }
                if self.personalizes()
                    && swipe.prefix.is_empty()
                    && let Some(shape) =
                        super::gesture_memory::Shape::capture(traces, &self.geometry, swipe.mode)
                {
                    for (word, cost) in self.gesture_memory.candidates(&self.session.locale, &shape)
                    {
                        if self.settings.block_potentially_offensive
                            && self
                                .dictionary
                                .get_view(&word)
                                .is_some_and(|e| e.possibly_offensive)
                        {
                            continue;
                        }
                        swipe.ranked.push(Ranked {
                            word: format!(
                                "{}{}",
                                preserve_case(
                                    seed,
                                    &word,
                                    self.settings.lowercase_suggestions,
                                    &self.session.locale
                                ),
                                swipe.suffix
                            ),
                            score: -cost,
                            appropriate: false,
                        });
                    }
                    rank(
                        &mut swipe.ranked,
                        self.settings.candidate_count.max(1),
                        |a, b| b.score.total_cmp(&a.score),
                        |r| r.word.to_lowercase(),
                    );
                }
            }
            if self.personalizes()
                && swipe.prefix.is_empty()
                && let Some(shape) =
                    super::gesture_memory::Shape::capture(traces, &self.geometry, swipe.mode)
                && let Some(word) = self
                    .gesture_memory
                    .explicit_remap(&self.session.locale, &shape)
                && !(self.settings.block_potentially_offensive
                    && self
                        .dictionary
                        .get_view(word)
                        .is_some_and(|e| e.possibly_offensive || e.not_a_word))
            {
                let word = format!(
                    "{}{}",
                    preserve_case(
                        seed,
                        word,
                        self.settings.lowercase_suggestions,
                        &self.session.locale
                    ),
                    swipe.suffix
                );
                swipe.ranked.retain(|r| {
                    lower_for_locale(&r.word, &self.session.locale)
                        != lower_for_locale(&word, &self.session.locale)
                });
                // Explicit user mapping has ordering precedence. It does not
                // pretend a geometric distance is a neural likelihood.
                let score = swipe.ranked.first().map_or(0., |r| r.score);
                swipe.ranked.insert(
                    0,
                    Ranked {
                        word,
                        score,
                        appropriate: false,
                    },
                );
                swipe.ranked.truncate(self.settings.candidate_count.max(1));
            }
            // Unrecognized transit keys are not text. Preserve the literal prefix
            // and taps instead of replacing the editor with a path-shaped string.
            swipe
                .ranked
                .first()
                .map(|r| r.word.clone())
                .unwrap_or_else(|| {
                    format!(
                        "{}{}{}",
                        swipe.prefix,
                        swipe
                            .strokes
                            .iter()
                            .filter(|s| !s.sliding)
                            .map(|s| s.text.as_str())
                            .collect::<String>(),
                        swipe.suffix
                    )
                })
        } else {
            if swipe.strokes.iter().any(|s| s.finished)
                && let Some(pending) = &mut self.pending_gesture
            {
                pending.typed(&swipe.prefix);
            }
            format!(
                "{}{}{}",
                swipe.prefix,
                swipe
                    .strokes
                    .iter()
                    .map(|s| s.text.as_str())
                    .collect::<String>(),
                swipe.suffix
            )
        };
        self.composing.set(text);
        self.composing
            .move_by(-(swipe.suffix.chars().count() as i32));
        self.input = if sliding {
            vec![(-1, -1); self.composing.as_str().chars().count()]
        } else {
            std::iter::repeat_n((-1, -1), swipe.prefix.chars().count())
                .chain(swipe.strokes.iter().map(|s| {
                    let point = s.points[0];
                    (point.x as i32, point.y as i32)
                }))
                .chain(std::iter::repeat_n((-1, -1), swipe.suffix.chars().count()))
                .collect()
        };
        let empty = swipe.strokes.is_empty();
        if empty {
            // Cancelling the final contact restores the saved prefix/suffix.
            // An empty iterator is vacuously "all finished", but it is not a
            // completed word and has no final timestamp to seal or learn.
            self.word_from_swipe = swipe.prefix_from_swipe;
            self.pending_gesture = swipe.prefix_gesture;
            self.input = swipe.prefix_input;
        } else {
            if self.word_from_swipe
                && swipe.strokes.iter().all(|s| s.finished)
                && let Some(time) = swipe
                    .strokes
                    .iter()
                    .filter_map(|s| s.points.last())
                    .map(|p| p.time)
                    .max()
            {
                swipe.sealed = Some((time, self.composing.as_str().to_owned()));
            }
            self.swipe = Some(swipe);
        }
        operations.extend(compose(
            self.composing.as_str().to_owned(),
            self.composing.cursor(),
        ));
        operations
    }
}

impl Decoder for LatinEngine {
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
        self.invalidate_swipe_learning();
        self.pending_gesture = None;
        &mut self.settings
    }
    fn predicting(&self) -> bool {
        self.composing.is_empty() && self.recorrection.is_none()
    }

    fn key_training_samples(&self) -> Vec<(String, u32)> {
        self.dictionary
            .iter_views()
            .filter(|entry| !entry.not_a_word && !entry.possibly_offensive)
            .map(|entry| {
                (
                    lower_for_locale(entry.word, &self.session.locale),
                    u32::from(entry.frequency).max(1),
                )
            })
            .collect()
    }
    fn session(&self) -> &Session {
        &self.session
    }
    fn surrounding_text(&self) -> (&str, &str) {
        (&self.context_before, &self.context_after)
    }
    fn composition(&self) -> Composition {
        if let Some(composition) = self.expressions.composition() {
            return composition;
        }
        Composition {
            text: self.composing.as_str().to_owned(),
            cursor: self.composing.cursor(),
            ..Composition::default()
        }
    }
    fn suggestions(&mut self) -> Vec<Candidate> {
        self.query_candidates();
        let correction = self
            .candidates
            .values()
            .find(|candidate| candidate.word != self.composing.as_str())
            .filter(|candidate| self.should_correct(Some(candidate)))
            .map(|candidate| candidate.word.as_str());
        let mut candidates = self.candidates.snapshot();
        for candidate in &mut candidates {
            candidate.is_correction = correction == Some(&candidate.text);
        }
        candidates
    }
    fn candidate(&self, id: &str) -> Option<&Candidate> {
        self.expressions
            .candidate(id)
            .or_else(|| self.candidates.candidate(id))
    }

    fn begin(&mut self, session: Session) -> Vec<Operation> {
        self.swipe = None;
        self.retired_swipes.clear();
        self.pending_gesture = None;
        self.word_from_swipe = false;
        let locale_changed = self.session.locale != session.locale;
        self.session = session;
        if (locale_changed || self.dictionary.len() == 0)
            && !self.custom_dictionary
            && let Ok(dictionary) = bundled_dictionary(&self.session.locale)
        {
            self.dictionary = dictionary;
        }
        self.composing.clear();
        self.input.clear();
        self.context_before = self.session.surrounding_before.clone();
        self.context_after = self.session.surrounding_after.clone();
        self.last_correction = None;
        self.recorrection = None;
        let _ = self.personal.refresh();
        let _ = self.gesture_memory.refresh();

        Vec::new()
    }
    fn apply(&mut self, action: Action) -> Vec<Operation> {
        if !matches!(action, Action::Swipe { .. } | Action::CancelSwipe { .. }) {
            self.retire_swipe();
        }
        if !matches!(action, Action::Delete) {
            self.last_correction = None;
        }
        if !matches!(action, Action::SelectCandidate { .. }) {
            self.recorrection = None;
        }

        if matches!(action, Action::MoveCursor { .. })
            && let Some(pending) = &mut self.pending_gesture
        {
            pending.disqualify();
        }
        if matches!(action, Action::Space | Action::Enter) && self.composing.is_empty() {
            self.pending_gesture = None;
        }
        match action {
            Action::Swipe { strokes } => self.swipe_update(strokes, None),
            Action::CancelSwipe { id } => self.swipe_update(vec![], Some(id)),
            Action::Text { text, x, y } if !text.is_empty() => {
                if text.chars().all(|ch| is_token_char(ch, self.session.kind)) {
                    let mut operations = Vec::new();
                    operations.extend(self.reopen_word());
                    if let Some(pending) = &mut self.pending_gesture {
                        pending.typed(self.composing.as_str());
                    }
                    let position = self.composing.before_cursor().chars().count();
                    self.composing.insert(&text);
                    self.input
                        .splice(position..position, text.chars().map(|_| (x, y)));

                    operations.push(Operation::Compose {
                        text: self.composing.as_str().to_owned(),
                        cursor: self.composing.cursor(),
                    });
                    operations
                } else {
                    if self.composing.is_empty() {
                        // A separator starts a new word, not a delayed rewrite
                        // of a previously erased swipe.
                        self.pending_gesture = None;
                        self.separator(&text)
                    } else {
                        self.commit_composing(&text, true)
                    }
                }
            }
            Action::Space => {
                if !self.composing.is_empty() {
                    self.commit_composing(" ", true)
                } else if self.settings.double_space_period
                    && self.context_before.ends_with(' ')
                    && self
                        .context_before
                        .trim_end()
                        .chars()
                        .last()
                        .is_some_and(|c| c.is_alphanumeric())
                {
                    self.context_before.pop();
                    self.context_before.push_str(". ");

                    vec![
                        Operation::DeleteSurrounding {
                            before: 1,
                            after: 0,
                        },
                        Operation::Commit { text: ". ".into() },
                    ]
                } else {
                    self.context_before.push(' ');

                    vec![Operation::Commit { text: " ".into() }]
                }
            }
            Action::Delete => {
                let before_delete = self.composing.as_str().to_owned();
                if let Some(correction) = self.last_correction.take().filter(|c| {
                    self.composing.is_empty() && self.context_before.ends_with(&c.committed)
                }) {
                    for _ in correction.committed.chars() {
                        self.context_before.pop();
                    }
                    let committed_count = correction.committed.chars().count();
                    self.composing.set(correction.original);
                    self.input = vec![(-1, -1); self.composing.as_str().chars().count()];

                    vec![
                        Operation::DeleteSurrounding {
                            before: committed_count,
                            after: 0,
                        },
                        Operation::Compose {
                            text: self.composing.as_str().to_owned(),
                            cursor: self.composing.len(),
                        },
                    ]
                } else if self.composing.delete_previous() {
                    if let Some(pending) = &mut self.pending_gesture {
                        pending.deleted(&before_delete, self.composing.as_str());
                    }
                    self.input
                        .remove(self.composing.before_cursor().chars().count());

                    compose(self.composing.as_str().to_owned(), self.composing.cursor())
                } else {
                    if let Some((index, _)) = self.context_before.char_indices().next_back() {
                        self.context_before.truncate(index)
                    }
                    let mut operations = vec![Operation::DeleteSurrounding {
                        before: 1,
                        after: 0,
                    }];
                    if let Some(reopen) = self.reopen_word() {
                        operations.push(reopen);
                        operations.extend(compose(
                            self.composing.as_str().to_owned(),
                            self.composing.cursor(),
                        ));
                    }
                    operations
                }
            }
            Action::Enter => {
                let mut ops = if self.composing.is_empty() {
                    Vec::new()
                } else {
                    self.commit_composing("", false)
                };
                ops.push(Operation::PerformEnter);
                self.context_before.push('\n');
                self.candidates.clear();
                ops
            }
            Action::SelectCandidate { id } => {
                self.word_from_swipe = false;
                if let Some(selected) = self.candidates.get(&id).cloned() {
                    if let Some(value) = self.recorrection.take() {
                        let tail = self
                            .context_after
                            .char_indices()
                            .nth(value.after)
                            .map_or(self.context_after.len(), |(offset, _)| offset);
                        self.context_after.drain(..tail);
                        self.context_before = format!("{}{}", value.context, selected.word);
                        self.learn_with_origin(&value.context, &selected.word, true);
                        self.candidates.clear();
                        vec![
                            Operation::DeleteSurrounding {
                                before: value.before,
                                after: value.after,
                            },
                            Operation::Commit {
                                text: selected.word,
                            },
                        ]
                    } else {
                        let previous = self.context_before.clone();
                        let suffix = if self.settings.auto_space_after_candidate
                            && self.session.allow_auto_space
                            && self.session.kind == EditorKind::Text
                        {
                            " "
                        } else {
                            ""
                        };
                        self.composing.clear();
                        self.input.clear();
                        self.context_before.push_str(&selected.word);
                        self.context_before.push_str(suffix);
                        self.learn_with_origin(&previous, &selected.word, true);

                        vec![
                            Operation::Commit {
                                text: format!("{}{suffix}", selected.word),
                            },
                            Operation::FinishComposition,
                        ]
                    }
                } else {
                    Vec::new()
                }
            }
            Action::MoveCursor { delta } => {
                let mut ops = if self.composing.is_empty() {
                    Vec::new()
                } else {
                    self.commit_composing("", false)
                };
                ops.push(Operation::MoveCursor { delta });
                self.candidates.clear();
                ops
            }
            _ => Vec::new(),
        }
    }
    fn select_text(&mut self, before: &str, after: &str) -> Vec<Operation> {
        self.word_from_swipe = false;
        self.retire_swipe();
        self.pending_gesture = None;
        let had = !self.composing.is_empty();
        self.composing.clear();
        self.input.clear();
        self.context_before = before.into();
        self.context_after = after.into();
        self.last_correction = None;
        self.recorrection = find_token(before, after, self.session.kind);
        if had {
            vec![Operation::FinishComposition]
        } else {
            Vec::new()
        }
    }
    fn end(&mut self) -> Vec<Operation> {
        self.retire_swipe();
        if self.composing.is_empty() {
            return Vec::new();
        }
        let word = self.composing.as_str().to_owned();
        let previous = self.context_before.clone();
        self.composing.clear();
        self.input.clear();
        self.context_before.push_str(&word);
        self.learn(&previous, &word);
        self.candidates.clear();
        commit(word)
    }
}

fn bundled_dictionary(
    locale: &ime_core::Locale,
) -> Result<Arc<LatinDictionary>, super::DictionaryError> {
    if !ime_data::language_ready_for(ime_core::Language::Latin, locale) {
        // Never retain missing-data entries in the global two-language cache.
        return Ok(Arc::new(LatinDictionary::from_words(std::iter::empty())));
    }
    // Keep only two recently selected vocabularies. A multilingual tablet must
    // not retain indexes for every language it has ever opened.
    type DictionaryCache = Mutex<Vec<(String, Arc<LatinDictionary>)>>;
    static CACHE: OnceLock<DictionaryCache> = OnceLock::new();
    let key = if locale.id.language.as_str() == "pt"
        && locale.id.region.is_some_and(|r| r.as_str() == "PT")
    {
        "pt-PT".to_string()
    } else {
        locale.id.language.to_string()
    };
    let mut cache = CACHE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if let Some(position) = cache.iter().position(|(cached, _)| cached == &key) {
        let entry = cache.remove(position);
        let dictionary = entry.1.clone();
        cache.push(entry);
        return Ok(dictionary);
    }
    if cache.len() >= 2 {
        cache.remove(0);
    }
    #[cfg(feature = "source-data")]
    let dictionary = Arc::new(source_bundled_dictionary(locale)?);
    #[cfg(not(feature = "source-data"))]
    let dictionary = Arc::new(LatinDictionary::from_packed(
        crate::bundled_bytes::packed(locale),
        locale.id.language.as_str(),
    ));
    cache.push((key, dictionary.clone()));
    Ok(dictionary)
}

#[cfg(feature = "source-data")]
pub(crate) fn source_bundled_dictionary(
    locale: &ime_core::Locale,
) -> Result<LatinDictionary, super::DictionaryError> {
    let bytes = crate::bundled_bytes::source(locale);
    if bytes.starts_with(b"FUMOLX02") {
        LatinDictionary::from_compact_for_language(bytes, locale.id.language.as_str())
    } else {
        LatinDictionary::from_aosp_v2(bytes)
    }
}

// Unicode UAX #29 treats geresh/gershayim as word-internal punctuation.
// Typographic hyphens share the existing hyphenated-word editing contract.
fn is_word_char(ch: char) -> bool {
    ime_core::is_lexical_character(ch)
        || matches!(ch, '\'' | '’' | '׳' | '״' | '-' | '‐' | '‑' | '־')
}
fn previous_word(text: &str) -> &str {
    text.trim_end()
        .rsplit(|c: char| c.is_whitespace() || ".,!?;:…،؛؟।॥".contains(c))
        .find(|v| !v.is_empty())
        .unwrap_or("")
}
fn lower_for_locale(value: &str, locale: &ime_core::Locale) -> String {
    if locale.id.language.as_str() == "tr" {
        value
            .chars()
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
        value.to_lowercase()
    }
}
fn upper_for_locale(value: &str, locale: &ime_core::Locale) -> String {
    if locale.id.language.as_str() == "tr" {
        value
            .chars()
            .flat_map(|c| {
                match c {
                    'i' => 'İ',
                    'ı' => 'I',
                    _ => c,
                }
                .to_uppercase()
            })
            .collect()
    } else {
        value.to_uppercase()
    }
}
fn preserve_case(
    input: &str,
    suggestion: &str,
    prefer_lowercase: bool,
    locale: &ime_core::Locale,
) -> String {
    if input
        .chars()
        .filter(|c| c.is_alphabetic())
        .all(|c| c.is_uppercase())
        && input.chars().count() > 1
    {
        upper_for_locale(suggestion, locale)
    } else if input.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut c = suggestion.chars();
        c.next()
            .map(|f| format!("{}{}", upper_for_locale(&f.to_string(), locale), c.as_str()))
            .unwrap_or_default()
    } else if prefer_lowercase {
        lower_for_locale(suggestion, locale)
    } else {
        suggestion.into()
    }
}
fn normalized_similarity(a: &str, b: &str) -> f32 {
    let d = ime_lexicon::levenshtein(&a.to_lowercase(), &b.to_lowercase()) as f32;
    1.0 - d / a.chars().count().max(b.chars().count()).max(1) as f32
}
/// Query-local cost table: geometry is identical for every dictionary candidate.
/// Keep the same weighted edit distance without repeating key lookup in every DP cell.
#[cfg(test)]
struct SpellingDistance<'a> {
    typed: Vec<char>,
    ascii: Vec<[f32; 128]>,
    input: &'a [(i32, i32)],
    geometry: &'a KeyboardGeometry,
    row: Vec<f32>,
}
#[cfg(test)]
impl<'a> SpellingDistance<'a> {
    fn new(typed: &str, input: &'a [(i32, i32)], geometry: &'a KeyboardGeometry) -> Self {
        let typed: Vec<char> = typed.chars().collect();
        let ascii = typed
            .iter()
            .enumerate()
            .map(|(index, character)| {
                let (x, y) = input.get(index).copied().unwrap_or((-1, -1));
                std::array::from_fn(|candidate| {
                    geometry.substitution_cost(*character, candidate as u8 as char, x, y)
                })
            })
            .collect();
        Self {
            typed,
            ascii,
            input,
            geometry,
            row: Vec::new(),
        }
    }
    fn measure(&mut self, candidate: &str) -> f32 {
        let length = candidate.chars().count();
        self.row.clear();
        self.row.extend((0..=length).map(|value| value as f32));
        for (i, typed) in self.typed.iter().enumerate() {
            let mut diagonal = self.row[0];
            self.row[0] = (i + 1) as f32;
            for (j, character) in candidate.chars().enumerate() {
                let cost = if character.is_ascii() {
                    self.ascii[i][character as usize]
                } else {
                    let (x, y) = self.input.get(i).copied().unwrap_or((-1, -1));
                    self.geometry.substitution_cost(*typed, character, x, y)
                };
                let old = self.row[j + 1];
                self.row[j + 1] = (diagonal + cost).min(self.row[j] + 1.0).min(old + 1.0);
                diagonal = old;
            }
        }
        self.row[length]
    }
}
// Keep an address together across punctuation and cursor edits.
fn is_token_char(ch: char, kind: EditorKind) -> bool {
    if kind == EditorKind::Email {
        ch.is_ascii_alphanumeric() || ".!#$%&'*+-/=?^_`{|}~@".contains(ch)
    } else {
        is_word_char(ch)
    }
}

fn is_email_address(text: &str) -> bool {
    text.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && !domain.contains('@')
            && domain
                .split_once('.')
                .is_some_and(|(first, rest)| !first.is_empty() && !rest.is_empty())
            && text.chars().all(|ch| is_token_char(ch, EditorKind::Email))
    })
}

fn find_token(before: &str, after: &str, kind: EditorKind) -> Option<Recorrection> {
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| !is_token_char(*c, kind))
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let end = after
        .char_indices()
        .find(|(_, c)| !is_token_char(*c, kind))
        .map(|(i, _)| i)
        .unwrap_or(after.len());
    let word = format!("{}{}", &before[start..], &after[..end]);
    (!word.is_empty() && word.chars().count() <= if kind == EditorKind::Email { 254 } else { 48 })
        .then(|| Recorrection {
            word,
            before: before[start..].chars().count(),
            after: after[..end].chars().count(),
            context: before[..start].into(),
        })
}

#[cfg(test)]
mod tests;
