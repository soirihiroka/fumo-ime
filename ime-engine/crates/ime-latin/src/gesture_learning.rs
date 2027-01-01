//! A word-local snapshot of on-device vocabulary and contextual use counts.
//! Rebuilt at word boundaries; raw pointer traces are never persisted.
use crate::{LatinDictionary, LexicalEntry, gesture::GestureLexicon};
use ime_core::Locale;
use ime_dictionary::UserDictionary;
use std::collections::HashMap;

pub(crate) struct PersonalSwipe {
    pub lexicon: GestureLexicon,
    pub entries: Vec<LexicalEntry>,
    bonuses: HashMap<String, f32>,
}
impl PersonalSwipe {
    pub fn new(
        dictionary: &UserDictionary,
        locale: &Locale,
        previous: &str,
        corpus: &LatinDictionary,
    ) -> Self {
        let mut words: HashMap<String, (u32, u32, bool)> = HashMap::new();
        let previous = previous.to_lowercase();
        for entry in dictionary.entries(locale, true) {
            if entry.text.chars().count() > 48
                || entry.text.is_empty()
                || !entry
                    .text
                    .chars()
                    .all(|c| ime_core::is_lexical_character(c) || matches!(c, '\'' | '’'))
            {
                continue;
            }
            let value = words.entry(entry.text.to_lowercase()).or_default();
            value.0 = value.0.saturating_add(entry.use_count);
            if entry.previous == previous {
                value.1 = value.1.saturating_add(entry.use_count);
            }
            value.2 |= !entry.learned;
        }
        let mut words: Vec<_> = words.into_iter().collect();
        words.sort_by(|a, b| {
            b.1.2
                .cmp(&a.1.2)
                .then(b.1.0.cmp(&a.1.0))
                .then(a.0.cmp(&b.0))
        });
        words.truncate(4096);
        let bonuses: HashMap<_, _> = words
            .iter()
            .map(|(word, (uses, context, explicit))| {
                let frequency = (1. + *uses as f32).ln() * 0.22;
                let context = (1. + *context as f32).ln() * 0.28;
                (
                    word.clone(),
                    (frequency + context + if *explicit { 0.4 } else { 0. }).min(1.5),
                )
            })
            .collect();
        let entries: Vec<_> = words
            .into_iter()
            .map(|(word, _)| LexicalEntry {
                possibly_offensive: corpus
                    .get_view(&word)
                    .is_some_and(|e| e.possibly_offensive || e.not_a_word),
                word,
                frequency: 0,
                not_a_word: false,
                shortcuts: vec![],
            })
            .collect();
        Self {
            lexicon: GestureLexicon::new(&entries),
            entries,
            bonuses,
        }
    }
    pub fn bonus(&self, word: &str) -> f32 {
        self.bonuses
            .get(&word.to_lowercase())
            .copied()
            .unwrap_or(0.)
    }
}
