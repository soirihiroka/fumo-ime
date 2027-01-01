//! Unicode emoji lookup, search and persistent recents, independent of the host UI.
mod expressions;
#[cfg(feature = "compile-expressions")]
pub use expressions::compile_expression_indexes;
pub use expressions::faces;
pub use expressions::{
    contextual_emoji, emoji_continuations, expression_suggestions, inline_emoji, phrase_emoji,
};

/// Match a single Unicode emoji, including skin tones and joined sequences.
pub fn is_emoji(text: &str) -> bool {
    emojis::get(text).is_some()
}

use ime_storage::{Mutation, Store};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Category {
    Recent,
    Smileys,
    People,
    Animals,
    Food,
    Travel,
    Activities,
    Objects,
    Symbols,
    Flags,
}

impl From<emojis::Group> for Category {
    fn from(group: emojis::Group) -> Self {
        match group {
            emojis::Group::SmileysAndEmotion => Self::Smileys,
            emojis::Group::PeopleAndBody => Self::People,
            emojis::Group::AnimalsAndNature => Self::Animals,
            emojis::Group::FoodAndDrink => Self::Food,
            emojis::Group::TravelAndPlaces => Self::Travel,
            emojis::Group::Activities => Self::Activities,
            emojis::Group::Objects => Self::Objects,
            emojis::Group::Symbols => Self::Symbols,
            emojis::Group::Flags => Self::Flags,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct Emoji {
    pub text: String,
    pub name: String,
    pub variants: Vec<String>,
}

impl From<&emojis::Emoji> for Emoji {
    fn from(emoji: &emojis::Emoji) -> Self {
        Self {
            text: emoji.as_str().into(),
            name: emoji.name().into(),
            variants: emoji
                .skin_tones()
                .map(|variants| variants.map(|e| e.as_str().into()).collect())
                .unwrap_or_default(),
        }
    }
}

const COMMON: &[&str] = &[
    "😂", "❤️", "👍", "😭", "🥰", "🔥", "😊", "🙏", "🤣", "😍", "🎉", "😁", "😘", "😅", "🤔", "🙌",
    "👋", "😎", "🥳", "🤗", "😢", "😬", "😄", "🥺", "💕", "😏", "😇", "🫶", "✨", "🤩", "😴", "🤯",
];

/// Fill available space with common expressions for an empty or private
/// history. Each glyph comes from the same Unicode metadata as the picker.
pub fn quick_access(mut recents: Vec<Emoji>) -> Vec<Emoji> {
    for &text in COMMON {
        if !recents.iter().any(|e| e.text == text)
            && let Some(entry) = emojis::get(text)
        {
            recents.push(entry.into());
        }
    }
    recents
}

struct Remember(String);
impl Mutation<Vec<String>> for Remember {
    fn apply(&self, history: &mut Vec<String>) {
        history.retain(|text| text != &self.0);
        history.insert(0, self.0.clone());
        history.truncate(100);
    }
}

pub struct EmojiCatalog {
    recents: Store<Vec<String>, Remember>,
}

impl EmojiCatalog {
    pub fn new(path: Option<PathBuf>) -> io::Result<Self> {
        let mut recents = Store::new(path);
        recents.refresh()?;
        Ok(Self { recents })
    }

    pub fn query(
        &mut self,
        category: Category,
        query: &str,
        personalized: bool,
    ) -> io::Result<Vec<Emoji>> {
        let query = query
            .trim()
            .trim_matches(':')
            .to_lowercase()
            .replace('_', " ");
        if query.is_empty() && category == Category::Recent {
            if !personalized {
                return Ok(Vec::new());
            }
            self.recents.refresh()?;
            return Ok(self
                .recents
                .data()
                .iter()
                .filter_map(|text| emojis::get(text))
                .map(Emoji::from)
                .collect());
        }
        if query.is_empty() {
            return Ok(emojis::iter()
                .filter(|e| Category::from(e.group()) == category)
                .map(Emoji::from)
                .collect());
        }
        // Keep only public Unicode metadata here. Rebuilding thousands of
        // strings for every keypress blocks the renderer during live search.
        static SEARCH: std::sync::LazyLock<Vec<(&emojis::Emoji, String)>> =
            std::sync::LazyLock::new(|| {
                emojis::iter()
                    .flat_map(|emoji| {
                        std::iter::once(emoji).chain(
                            emoji
                                .skin_tones()
                                .into_iter()
                                .flatten()
                                .filter(move |variant| variant.as_str() != emoji.as_str()),
                        )
                    })
                    .map(|e| {
                        (
                            e,
                            format!(
                                "{} {} {}",
                                e.as_str(),
                                e.name(),
                                e.shortcodes()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                                    .replace('_', " ")
                            )
                            .to_lowercase(),
                        )
                    })
                    .collect()
            });
        let aliases: std::collections::HashSet<_> =
            expressions::emoji_matches(&query).into_iter().collect();
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut matches: Vec<_> = SEARCH
            .iter()
            .filter(|(e, searchable)| {
                aliases.contains(e.as_str()) || terms.iter().all(|term| searchable.contains(term))
            })
            .map(|(e, _)| *e)
            .collect();
        matches.sort_by_key(|emoji| {
            !(emoji.as_str() == query
                || emoji.name() == query
                || emoji
                    .shortcodes()
                    .any(|name| name.replace('_', " ") == query))
        });
        Ok(matches.into_iter().map(Emoji::from).collect())
    }

    /// Returns false for non-emoji text; callers must not silently insert it.
    pub fn select(&mut self, text: &str, personalized: bool) -> io::Result<bool> {
        if emojis::get(text).is_none() {
            return Ok(false);
        }
        if personalized {
            self.recents.change(Remember(text.into()));
            self.recents.flush()?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_names_shortcodes_and_variants() {
        let mut catalog = EmojiCatalog::new(None).unwrap();
        let result = catalog.query(Category::Recent, ":rocket:", false).unwrap();
        assert_eq!(result[0].text, "🚀");
        assert!(
            catalog
                .query(Category::Food, "", false)
                .unwrap()
                .iter()
                .any(|e| e.text == "🍕")
        );
        let hand = catalog.query(Category::People, "thumbs up", false).unwrap();
        assert!(hand.iter().any(|e| e.variants.contains(&"👍🏽".into())));
        assert!(!catalog.select("not an emoji", true).unwrap());
    }

    #[test]
    fn every_catalog_emoji_and_variant_is_reachable_without_search_truncation() {
        let mut catalog = EmojiCatalog::new(None).unwrap();
        let mut reachable = std::collections::HashSet::new();
        for category in [
            Category::Smileys,
            Category::People,
            Category::Animals,
            Category::Food,
            Category::Travel,
            Category::Activities,
            Category::Objects,
            Category::Symbols,
            Category::Flags,
        ] {
            for emoji in catalog.query(category, "", false).unwrap() {
                reachable.insert(emoji.text);
                reachable.extend(emoji.variants);
            }
        }
        let expected: std::collections::HashSet<_> = emojis::iter()
            .flat_map(|emoji| {
                std::iter::once(emoji.as_str().to_owned()).chain(
                    emoji
                        .skin_tones()
                        .into_iter()
                        .flatten()
                        .map(|e| e.as_str().to_owned()),
                )
            })
            .collect();
        assert_eq!(reachable, expected);
        println!(
            "Unicode 17 catalog: {} base entries, {} including variants",
            emojis::iter().count(),
            reachable.len()
        );
        assert!(
            catalog
                .query(Category::Recent, "flag", false)
                .unwrap()
                .len()
                > 100
        );
        let toned = catalog.query(Category::People, "👍🏽", false).unwrap();
        assert_eq!(toned[0].text, "👍🏽");
        assert!(
            catalog
                .query(Category::Flags, "china", false)
                .unwrap()
                .iter()
                .any(|e| e.text == "🇨🇳")
        );
    }

    #[test]
    fn recents_reopen_deduplicate_and_respect_privacy() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("emoji.msgpack");
        let mut catalog = EmojiCatalog::new(Some(path.clone())).unwrap();
        catalog.select("🚀", true).unwrap();
        catalog.select("👍🏽", true).unwrap();
        catalog.select("🚀", true).unwrap();
        catalog.select("😎", false).unwrap();
        assert!(
            catalog
                .query(Category::Recent, "", false)
                .unwrap()
                .is_empty()
        );
        let mut reopened = EmojiCatalog::new(Some(path)).unwrap();
        let recents = reopened.query(Category::Recent, "", true).unwrap();
        assert_eq!(
            recents.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
            ["🚀", "👍🏽"]
        );
    }
}

#[cfg(test)]
mod native_keyword_tests {
    use super::*;
    #[test]
    fn native_script_keywords_search_the_same_unicode_catalog() {
        let mut catalog = EmojiCatalog::new(None).unwrap();
        for (query, expected) in [
            ("שמש", "☀"),
            ("شمس", "☀"),
            ("गाय", "🐄"),
            ("りんご", "🍎"),
            ("苹果", "🍎"),
        ] {
            let found = catalog.query(Category::Smileys, query, false).unwrap();
            assert!(
                found
                    .iter()
                    .any(|emoji| emoji.text.replace('\u{fe0f}', "") == expected),
                "{query}: {found:?}"
            );
            assert!(found.iter().all(|emoji| emojis::get(&emoji.text).is_some()));
        }
    }
}
