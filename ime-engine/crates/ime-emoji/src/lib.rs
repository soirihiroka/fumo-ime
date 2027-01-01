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

/// English names and shortcodes use singular nouns. Only match a
/// possible inflection against a complete metadata word, never a prefix
/// of a localized keyword or the user's text in the host editor.
fn noun_stems(term: &str) -> Vec<String> {
    let mut forms = Vec::new();
    if term.len() < 4 || !term.bytes().all(|c| c.is_ascii_alphabetic()) {
        return forms;
    }
    if let Some(root) = term.strip_suffix("ies") {
        forms.push(format!("{root}y"));
    }
    if let Some(root) = term.strip_suffix("es")
        && ["s", "x", "z", "ch", "sh"]
            .iter()
            .any(|suffix| root.ends_with(suffix))
    {
        forms.push(root.into());
    }
    if let Some(root) = term.strip_suffix('s')
        && !root.ends_with('s')
    {
        forms.push(root.into());
    }
    forms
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
        let aliases = expressions::emoji_matches(&query);
        let terms: Vec<_> = query.split_whitespace().collect();
        let Some((last, preceding)) = terms.split_last() else {
            return Ok(Vec::new());
        };
        let stems = noun_stems(last);
        let singular: Vec<_> = stems
            .iter()
            .map(|stem| {
                let phrase = format!("{}{stem}", query.strip_suffix(last).unwrap_or_default());
                let code = phrase.replace(' ', "_");
                (phrase, code)
            })
            .collect();
        let shortcode = query.replace(' ', "_");
        let mut matches = Vec::new();
        let mut grouped = std::collections::HashSet::new();
        // SEARCH lists each base before its tones. A long press exposes
        // variants when the base matches. Explicit tone queries still reach
        // the individual variants when their unmodified base does not match.
        for &(emoji, ref searchable) in SEARCH.iter() {
            let text = emoji.as_str();
            let alias = aliases.get(text);
            let word = |term: &str| {
                searchable.split_whitespace().any(|w| {
                    w == term || w.trim_matches(|c: char| c.is_ascii_punctuation()) == term
                })
            };
            let inflected = stems
                .iter()
                .any(|stem| searchable.contains(stem) && word(stem))
                && preceding.iter().all(|term| word(term));
            if alias.is_none() && !inflected && !terms.iter().all(|term| searchable.contains(term))
            {
                continue;
            }
            let direct = text == query
                || emoji.name().eq_ignore_ascii_case(&query)
                || emoji.shortcodes().any(|name| name == shortcode);
            if !direct && grouped.contains(text) {
                continue;
            }
            if emoji.skin_tone() == Some(emojis::SkinTone::Default)
                && let Some(variants) = emoji.skin_tones()
            {
                grouped.extend(variants.map(|e| e.as_str()));
            }
            let whole_words = terms.iter().all(|term| word(term));
            let priority = if direct {
                0
            } else if inflected
                && singular.iter().any(|(phrase, code)| {
                    emoji.name().eq_ignore_ascii_case(phrase)
                        || emoji.shortcodes().any(|name| name == code)
                })
            {
                1
            } else if whole_words {
                2
            } else if inflected {
                3
            } else if alias == Some(&true) {
                4
            } else if alias.is_some() {
                5
            } else {
                6
            };
            matches.push((priority, emoji));
        }
        // Favor names led by the requested noun and preserve Unicode's
        // ordering of related symbols within each group.
        matches.sort_by_key(|&(priority, emoji)| {
            let leading = match priority {
                2 => emoji.name().starts_with(&query),
                3 => singular
                    .iter()
                    .any(|(phrase, _)| emoji.name().starts_with(phrase)),
                _ => false,
            };
            (priority, !leading)
        });
        Ok(matches.into_iter().map(|(_, e)| Emoji::from(e)).collect())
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
    fn search_prioritizes_complete_meanings_and_groups_available_tones() {
        let mut catalog = EmojiCatalog::new(None).unwrap();
        let mut search = |q| catalog.query(Category::Recent, q, false).unwrap();
        let listening = search("hear");
        let rank = |text| listening.iter().position(|e| e.text == text).unwrap();
        assert!(rank("👂") < rank("❤️"));
        let hearts = search("heart");
        assert_eq!(hearts[0].text, "❤️");
        assert!(hearts.iter().take(12).any(|e| e.text == "💘"));
        let hands = search("thumbs up");
        assert!(hands[0].variants.iter().any(|v| v == "👍🏽"));
        assert!(!hands.iter().any(|e| e.text == "👍🏽"));
        assert_eq!(search("👍🏽")[0].text, "👍🏽");
        assert!(
            search("thumbs up medium skin tone")
                .iter()
                .any(|e| e.text == "👍🏽")
        );
    }

    #[test]
    fn plural_search_finds_singular_unicode_names_without_losing_exact_hits() {
        let mut catalog = EmojiCatalog::new(None).unwrap();
        for (query, expected) in [
            ("hearts", "❤️"),
            ("red hearts", "❤️"),
            ("buses", "🚌"),
            ("foxes", "🦊"),
            ("butterflies", "🦋"),
            ("cars", "🚗"),
        ] {
            let entries = catalog.query(Category::Recent, query, false).unwrap();
            assert!(
                entries.iter().take(14).any(|e| e.text == expected),
                "{query}"
            );
        }
        assert!(
            catalog
                .query(Category::Recent, "flags", false)
                .unwrap()
                .len()
                > 100
        );
        assert_eq!(
            catalog.query(Category::Recent, "dress", false).unwrap()[0].text,
            "👗"
        );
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
