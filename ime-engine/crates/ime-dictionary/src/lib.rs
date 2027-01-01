use ime_core::Locale;
use ime_storage::{Mutation, Store};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct UserEntry {
    pub locale: Locale,
    pub reading: String,
    pub text: String,
    #[serde(default)]
    pub previous: String,
    #[serde(default)]
    pub left_pos: u16,
    #[serde(default)]
    pub right_pos: u16,
    #[serde(default)]
    pub learned: bool,
    #[serde(default)]
    pub use_count: u32,
}

/// Portable user vocabulary and learning. All languages share this identity and
/// mutation policy; language-specific POS fields are just stored metadata.
#[derive(Debug, Default)]
pub struct UserDictionary {
    store: Store<Vec<UserEntry>, Change>,
    contacts: Vec<UserEntry>,
    external: Vec<UserEntry>,
}

#[derive(Debug)]
enum Change {
    Add(UserEntry),
    Learn(UserEntry),
    Remove {
        locale: Locale,
        reading: String,
        text: String,
    },
    ClearLearning(Locale),
    ResetWord {
        locale: Locale,
        word: String,
    },
    ClearWords(Locale),
    RemoveWord {
        locale: Locale,
        word: String,
    },
}
impl Mutation<Vec<UserEntry>> for Change {
    fn apply(&self, entries: &mut Vec<UserEntry>) {
        match self {
            Self::Add(entry) => {
                entries.retain(|old| !same_entry(old, entry));
                entries.push(entry.clone());
            }
            Self::Learn(entry) => {
                if let Some(old) = entries.iter_mut().find(|old| same_entry(old, entry)) {
                    old.use_count = old.use_count.saturating_add(1);
                } else {
                    let mut entry = entry.clone();
                    entry.use_count = 1;
                    entries.push(entry);
                }
            }
            Self::Remove {
                locale,
                reading,
                text,
            } => entries.retain(|entry| {
                &entry.locale != locale || &entry.reading != reading || &entry.text != text
            }),
            Self::ClearLearning(locale) => {
                entries.retain(|entry| &entry.locale != locale || !entry.learned)
            }
            Self::ResetWord { locale, word } => entries.retain(|entry| {
                &entry.locale != locale || !entry.learned || entry.text.to_lowercase() != *word
            }),
            Self::ClearWords(locale) => {
                entries.retain(|entry| &entry.locale != locale || entry.learned)
            }
            Self::RemoveWord { locale, word } => entries.retain(|entry| {
                &entry.locale != locale || entry.learned || entry.text.to_lowercase() != *word
            }),
        }
    }
}
fn same_entry(left: &UserEntry, right: &UserEntry) -> bool {
    left.locale == right.locale
        && left.reading == right.reading
        && left.text == right.text
        && left.previous == right.previous
        && left.learned == right.learned
}
impl UserDictionary {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            store: Store::new(path),
            contacts: Vec::new(),
            external: Vec::new(),
        }
    }
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let mut store = Store::new(Some(path));
        store.refresh()?;
        Ok(Self {
            store,
            contacts: Vec::new(),
            external: Vec::new(),
        })
    }
    pub fn entries(&self, locale: &Locale, learning: bool) -> impl Iterator<Item = &UserEntry> {
        self.store
            .data()
            .iter()
            .chain(self.external.iter())
            .filter(move |entry| &entry.locale == locale && (!entry.learned || learning))
    }
    /// Replace host-owned vocabulary without copying it into the user's saved words.
    pub fn replace_external(&mut self, locale: &Locale, words: Vec<UserWord>) {
        self.external.retain(|entry| &entry.locale != locale);
        self.external
            .extend(words.into_iter().map(|word| UserEntry {
                locale: locale.clone(),
                reading: word.shortcut.unwrap_or_else(|| word.word.to_lowercase()),
                text: word.word,
                previous: String::new(),
                left_pos: 0,
                right_pos: 0,
                learned: false,
                use_count: word.frequency.into(),
            }));
    }
    pub fn add(&mut self, entry: UserEntry) {
        self.store.change(Change::Add(entry));
    }
    pub fn learn(&mut self, mut entry: UserEntry) {
        entry.learned = true;
        self.store.change(Change::Learn(entry));
    }
    pub fn remove(&mut self, locale: &Locale, reading: &str, text: &str) {
        self.store.change(Change::Remove {
            locale: locale.clone(),
            reading: reading.into(),
            text: text.into(),
        });
    }
    pub fn clear_learning(&mut self, locale: &Locale) {
        self.store.change(Change::ClearLearning(locale.clone()));
    }
    /// Restore corpus ranking by removing this word's learned entries across
    /// readings and previous-word contexts. Explicit vocabulary stays intact.
    pub fn reset_word(&mut self, locale: &Locale, word: &str) {
        self.store.change(Change::ResetWord {
            locale: locale.clone(),
            word: word.to_lowercase(),
        });
    }
    pub fn refresh(&mut self) -> io::Result<()> {
        self.store.refresh()
    }
    pub fn flush(&self) -> io::Result<()> {
        self.store.flush()
    }

    pub fn words(&self, locale: &Locale) -> Vec<UserWord> {
        let mut words: Vec<_> = self
            .store
            .data()
            .iter()
            .filter(|entry| &entry.locale == locale && !entry.learned)
            .map(|entry| UserWord {
                word: entry.text.clone(),
                frequency: entry.use_count.min(255) as u8,
                shortcut: (entry.reading != entry.text.to_lowercase())
                    .then(|| entry.reading.clone()),
            })
            .collect();
        words.sort_by_key(|word| word.word.to_lowercase());
        words
    }
    pub fn add_word(
        &mut self,
        locale: &Locale,
        word: String,
        frequency: u8,
        shortcut: Option<String>,
    ) {
        self.remove_word(locale, &word);
        self.add(UserEntry {
            locale: locale.clone(),
            reading: shortcut.unwrap_or_else(|| word.to_lowercase()),
            text: word,
            previous: String::new(),
            left_pos: 0,
            right_pos: 0,
            learned: false,
            use_count: frequency.into(),
        });
    }
    pub fn remove_word(&mut self, locale: &Locale, word: &str) -> bool {
        let word = word.to_lowercase();
        let exists = self
            .entries(locale, false)
            .any(|entry| entry.text.to_lowercase() == word);
        self.store.change(Change::RemoveWord {
            locale: locale.clone(),
            word,
        });
        exists
    }
    pub fn clear_words(&mut self, locale: &Locale) {
        self.store.change(Change::ClearWords(locale.clone()));
    }
    pub fn import_contacts(&mut self, locale: &Locale, names: impl IntoIterator<Item = String>) {
        self.contacts.retain(|entry| &entry.locale != locale);
        for name in names {
            for word in name
                .split(|ch: char| !(ch.is_alphabetic() || "'’".contains(ch)))
                .filter(|word| word.chars().count() >= 2)
            {
                self.contacts.push(UserEntry {
                    locale: locale.clone(),
                    reading: word.to_lowercase(),
                    text: word.into(),
                    previous: String::new(),
                    left_pos: 0,
                    right_pos: 0,
                    learned: false,
                    use_count: 40,
                });
            }
        }
    }
    pub fn clear_contacts(&mut self) {
        self.contacts.clear();
    }
    pub fn contacts(&self, locale: &Locale) -> impl Iterator<Item = &UserEntry> {
        self.contacts
            .iter()
            .filter(move |entry| &entry.locale == locale)
    }
    pub fn learn_word(&mut self, locale: &Locale, previous: &str, word: &str) {
        self.learn(UserEntry {
            locale: locale.clone(),
            reading: word.to_lowercase(),
            text: word.to_lowercase(),
            previous: previous.to_lowercase(),
            left_pos: 0,
            right_pos: 0,
            learned: true,
            use_count: 1,
        });
    }
    pub fn word_score(&self, locale: &Locale, word: &str) -> Option<u32> {
        self.word_match(locale, word).map(|(_, score)| score)
    }
    pub fn word_match(&self, locale: &Locale, word: &str) -> Option<(&str, u32)> {
        let key = word.to_lowercase();
        self.entries(locale, false)
            .find(|entry| entry.text.to_lowercase() == key)
            .map(|entry| (entry.text.as_str(), 1000 + entry.use_count))
            .or_else(|| {
                self.contacts(locale)
                    .find(|entry| entry.reading == key)
                    .map(|entry| (entry.text.as_str(), 500 + entry.use_count))
            })
    }
    pub fn shortcut(&self, locale: &Locale, reading: &str) -> Option<&str> {
        self.entries(locale, false)
            .find(|entry| {
                entry.reading.eq_ignore_ascii_case(reading)
                    && entry.reading != entry.text.to_lowercase()
            })
            .map(|entry| entry.text.as_str())
    }
    pub fn learned_next(&self, locale: &Locale, previous: &str) -> Vec<(&str, u32)> {
        let mut words: Vec<_> = self
            .entries(locale, true)
            .filter(|entry| entry.learned && entry.previous == previous.to_lowercase())
            .map(|entry| (entry.text.as_str(), entry.use_count))
            .collect();
        words.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        words
    }
    pub fn prefix_words(&self, locale: &Locale, prefix: &str) -> Vec<(&str, u32)> {
        let prefix = prefix.to_lowercase();
        let mut words: Vec<_> = self
            .entries(locale, false)
            .filter(|entry| entry.text.to_lowercase().starts_with(&prefix))
            .map(|entry| (entry.text.as_str(), 1000 + entry.use_count))
            .chain(
                self.contacts(locale)
                    .filter(|entry| entry.reading.starts_with(&prefix))
                    .map(|entry| (entry.text.as_str(), 500 + entry.use_count)),
            )
            .collect();
        words.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        words
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct UserWord {
    pub word: String,
    pub frequency: u8,
    pub shortcut: Option<String>,
}

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

#[cfg(feature = "bindings")]
uniffi::use_remote_type!(ime_core::Locale);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_removes_only_target_learning_across_contexts_and_readings() {
        for (locale, word, other) in [
            ("en-US", "Novelword", "otherword"),
            ("ja-JP", "意味不明", "意味"),
            ("zh-CN", "你好", "你们"),
        ] {
            let locale: Locale = locale.parse().unwrap();
            let unrelated: Locale = "fr-FR".parse().unwrap();
            let mut dictionary = UserDictionary::default();
            dictionary.add_word(&locale, word.into(), 90, None);
            dictionary.learn_word(&unrelated, "", word);
            dictionary.learn_word(&locale, "", other);
            for context in ["", "previous", "another"] {
                dictionary.learn_word(&locale, context, word);
                dictionary.learn_word(&locale, context, word);
            }
            dictionary.reset_word(&locale, &word.to_uppercase());
            assert!(
                !dictionary
                    .entries(&locale, true)
                    .any(|e| e.learned && e.text == word.to_lowercase())
            );
            assert_eq!(dictionary.words(&locale)[0].frequency, 90);
            assert!(
                dictionary
                    .entries(&locale, true)
                    .any(|e| e.learned && e.text == other)
            );
            assert!(dictionary.entries(&unrelated, true).any(|e| e.learned));

            // A word existing solely in learning is removed instead of kept at count zero.
            dictionary.reset_word(&locale, other);
            assert!(!dictionary.entries(&locale, true).any(|e| e.text == other));
            // Repeated resets are harmless, and learning can start afresh afterwards.
            dictionary.reset_word(&locale, other);
            dictionary.learn_word(&locale, "", other);
            assert_eq!(dictionary.learned_next(&locale, ""), vec![(other, 1)]);
        }
    }
}
