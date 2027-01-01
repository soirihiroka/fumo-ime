//! Shared expression lookup; immutable catalogs are compiled offline.
#[cfg(feature = "compile-expressions")]
mod compile;
#[cfg(feature = "compile-expressions")]
pub use compile::compile_expression_indexes;
pub mod faces;
mod packed;

#[cfg(any(test, feature = "compile-expressions"))]
struct Entry {
    text: String,
    aliases: Vec<String>,
}
fn normalize(text: &str) -> String {
    text.to_lowercase()
        .replace(['_', '-', ' ', '\''], "")
        .chars()
        .map(|c| {
            if ('ァ'..='ヶ').contains(&c) {
                char::from_u32(c as u32 - 0x60).unwrap()
            } else {
                c
            }
        })
        .collect()
}
#[cfg(any(test, feature = "compile-expressions"))]
fn catalog(source: &'static str, emoji: bool) -> Vec<Entry> {
    source
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .filter_map(|line| {
            let (text, metadata) = line.split_once('\t').expect("expression catalog separator");
            let mapping: std::collections::BTreeMap<String, Vec<String>> =
                serde_json::from_str(metadata).expect("expression catalog keyword dictionary");
            let text = if emoji {
                emojis::get(text)
                    .or_else(|| emojis::get(&format!("{text}\u{fe0f}")))?
                    .as_str()
                    .to_owned()
            } else {
                text.to_owned()
            };
            Some(Entry {
                text,
                aliases: mapping
                    .values()
                    .flatten()
                    .map(|term| normalize(term))
                    .collect(),
            })
        })
        .collect()
}
#[cfg(test)]
fn search(entries: &[Entry], query: &str, limit: usize) -> Vec<String> {
    let mut matches: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            entry
                .aliases
                .iter()
                .filter_map(|alias| {
                    if alias == query {
                        Some(0)
                    } else if alias.starts_with(query) {
                        Some(1)
                    } else {
                        None
                    }
                })
                .min()
                .map(|score| (score, entry))
        })
        .collect();
    matches.sort_by_key(|(score, _)| *score);
    matches
        .into_iter()
        .take(limit)
        .map(|(_, entry)| entry.text.clone())
        .collect()
}

/// Alias prefixes resolve through an ordered index; rank/order are identical
/// to the catalog scan, including aliases shared by several entries.
#[cfg(any(test, feature = "compile-expressions"))]
struct ExpressionIndex {
    entries: Vec<Entry>,
    aliases: std::collections::BTreeMap<String, Vec<usize>>,
}
#[cfg(any(test, feature = "compile-expressions"))]
impl ExpressionIndex {
    fn new(entries: Vec<Entry>) -> Self {
        let mut aliases = std::collections::BTreeMap::<String, Vec<usize>>::new();
        for (i, entry) in entries.iter().enumerate() {
            for alias in &entry.aliases {
                aliases.entry(alias.clone()).or_default().push(i);
            }
        }
        Self { entries, aliases }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<String> {
        let mut found: Vec<_> = self
            .aliases
            .range(query.to_owned()..)
            .take_while(|(alias, _)| alias.starts_with(query))
            .flat_map(|(alias, indices)| {
                indices
                    .iter()
                    .map(move |&i| (usize::from(alias != query), i))
            })
            .collect();
        found.sort_unstable();
        let mut seen = std::collections::HashSet::new();
        found
            .into_iter()
            .filter(|&(_, i)| seen.insert(i))
            .take(limit)
            .map(|(_, i)| self.entries[i].text.clone())
            .collect()
    }
}

/// The picker shares the same precompiled CLDR keywords as word suggestions.
/// It requests emoji only, so kaomoji never enter the Unicode emoji grid.
pub(super) fn emoji_matches(query: &str) -> std::collections::HashMap<&'static str, bool> {
    let query = normalize(query);
    if query.is_empty() {
        return Default::default();
    }
    // Keep exact CLDR meanings distinct from longer prefix matches.
    let mut aliases = std::collections::HashMap::new();
    for (text, exact) in packed::EMOJI.ranked(&query, false) {
        // Several language entries may refer to the same glyph. Exact
        // aliases are ordered first and should survive deduplication.
        aliases.entry(text).or_insert(exact);
    }
    aliases
}

/// Rank complete meanings separately from prefix search. The picker can
/// enumerate every keyword match, but a typing strip has room for two.
pub fn inline_emoji(term: &str, continuations: usize, limit: usize) -> Vec<String> {
    if limit == 0 || term.is_empty() {
        return Vec::new();
    }
    let key = term.to_lowercase();
    let shortcode = emojis::get_by_shortcode(&key.replace(' ', "_")).map(|e| e.as_str());
    let mut values = packed::EMOJI.exact(&normalize(&key), usize::MAX);
    if let Some(symbol) = shortcode
        && !values.iter().any(|v| v == symbol)
    {
        values.push(symbol.to_owned());
    }
    // Unicode names identify the object more reliably than incidental
    // annotations. Use the picker's common-emoji order to break keyword ties.
    // A broad distribution of possible next words is evidence in favor of
    // ordinary text when the only link is an incidental annotation.
    let mut scored: Vec<_> = values
        .into_iter()
        .filter_map(|text| {
            let emoji = emojis::get(&text)?;
            let name = emoji.name();
            let common = super::COMMON.iter().position(|&e| e == text);
            let direct = shortcode == Some(&text) || name == key;
            let named = name.split(' ').any(|part| part.eq_ignore_ascii_case(&key));
            if continuations >= 128 && !direct && !named {
                return None;
            }
            let relevance =
                4 * i32::from(direct) + 2 * i32::from(common.is_some()) + i32::from(named);
            // For equally relevant names prefer glyphs supported since
            // earlier emoji releases, then the more concise name.
            Some((
                text,
                relevance,
                common.unwrap_or(usize::MAX),
                (emoji.emoji_version(), name.len()),
            ))
        })
        .collect();
    scored.sort_by_key(|&(_, relevance, common, len)| (std::cmp::Reverse(relevance), common, len));
    let best = scored.first().map_or(0, |v| v.1);
    scored
        .into_iter()
        .take_while(|&(_, relevance, _, _)| best < 4 || relevance > 0)
        .take(limit)
        .map(|(text, ..)| text)
        .collect()
}

/// A phrase replacement can consume text before the active composition.
/// Require an exact word boundary in a Unicode name or shortcode. General
/// search aliases lose this distinction during normalization.
pub fn phrase_emoji(first: &str, last: &str) -> Option<&'static str> {
    if first.is_empty()
        || last.is_empty()
        || !first.chars().chain(last.chars()).all(char::is_alphabetic)
    {
        return None;
    }
    let phrase = format!("{first} {last}").to_lowercase();
    if let Some(emoji) = emojis::get_by_shortcode(&phrase.replace(' ', "_")) {
        return Some(emoji.as_str());
    }
    packed::EMOJI
        .exact(&normalize(&phrase), usize::MAX)
        .into_iter()
        .filter_map(|text| emojis::get(&text))
        .find(|emoji| emoji.name().eq_ignore_ascii_case(&phrase))
        .map(|emoji| emoji.as_str())
}

/// After a word boundary, only complete aliases may suggest an emoji.
pub fn emoji_continuations(before: &str, limit: usize) -> Vec<String> {
    contextual_emoji(before, 0, limit)
}

pub fn contextual_emoji(before: &str, continuations: usize, limit: usize) -> Vec<String> {
    let Some(text) = before.strip_suffix(' ') else {
        return Vec::new();
    };
    let mut tokens = text.rsplit(char::is_whitespace);
    let Some(last) = tokens
        .next()
        .filter(|w| !w.is_empty() && w.chars().all(char::is_alphabetic))
    else {
        return Vec::new();
    };
    if let Some(first) = tokens
        .next()
        .filter(|w| !w.is_empty() && w.chars().all(char::is_alphabetic))
    {
        if limit > 0
            && let Some(text) = phrase_emoji(first, last)
        {
            return vec![text.to_owned()];
        }
        let phrase = inline_emoji(&format!("{first} {last}"), 0, limit);
        if !phrase.is_empty() {
            return phrase;
        }
    }
    if last.is_ascii() && last.len() < 3 {
        return Vec::new();
    }
    inline_emoji(last, continuations, limit)
}

/// Shared English, Japanese (including romaji) and Chinese (including pinyin)
/// lookup. Exact gemoji aliases remain unambiguous, e.g. `sob` returns only 😭.
pub fn expression_suggestions(query: &str, limit: usize) -> Vec<String> {
    let trimmed = query.trim_matches(':').to_lowercase();
    if trimmed.is_empty() || limit == 0 {
        return Vec::new();
    }
    let query = normalize(&trimmed);
    if query.is_empty() {
        return Vec::new();
    }
    let emoji = &packed::EMOJI;
    let kaomoji = &packed::KAOMOJI;
    let mut symbols: Vec<String> = suggestions(&trimmed, limit)
        .into_iter()
        .map(str::to_owned)
        .collect();
    if emojis::get_by_shortcode(&trimmed).is_none() {
        symbols.extend(emoji.search(&query, limit));
    }
    let faces = kaomoji.search(&query, limit);
    let mut seen = std::collections::HashSet::new();
    symbols.retain(|text| seen.insert(text.clone()));
    // Keep both kinds visible when a mood matches emoji and kaomoji.
    let split = symbols.len().min(2);
    symbols.splice(split..split, faces);
    symbols.truncate(limit);
    symbols
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multilingual_keywords_and_catalogs() {
        for query in [
            "app",
            "りんご",
            "リンゴ",
            "ringo",
            "苹果",
            "蘋果",
            "pingguo",
        ] {
            let values = expression_suggestions(query, 12);
            assert!(values.iter().any(|v| v == "🍎"), "{query}: {values:?}");
            assert!(values.iter().any(|v| v == "🍏"), "{query}: {values:?}");
        }
        assert_eq!(expression_suggestions(":sob", 8), ["😭"]);
        for query in [
            "shrug",
            "耸肩",
            "songjian",
            "肩をすくめる",
            "katawosukumeru",
        ] {
            assert!(
                expression_suggestions(query, 20).contains(&"¯\\_(ツ)_/¯".into()),
                "{query}"
            );
        }
        for query in ["happy", "うれしい", "ureshii", "开心", "kaixin"] {
            assert!(
                expression_suggestions(query, 8)
                    .iter()
                    .any(|s| emojis::get(s).is_none()),
                "{query}"
            );
        }
        for query in ["adao", "a岛", "cia", "fbi", "kaomoji", "かおもじ", "颜文字"] {
            assert!(!expression_suggestions(query, 8).is_empty(), "{query}");
        }
        assert!(expression_suggestions(":", 8).is_empty());
    }
    #[test]
    fn every_face_is_reachable_by_its_numbered_source_alias() {
        let entries = catalog(
            include_str!("../../../data/expressions/kaomoji.catalog"),
            false,
        );
        assert!(entries.len() >= 500);
        for entry in &entries {
            let alias = entry
                .aliases
                .iter()
                .find(|alias| {
                    alias.starts_with("cia") && alias[3..].parse::<usize>().is_ok()
                        || alias.starts_with("adao") && alias[4..].parse::<usize>().is_ok()
                })
                .unwrap();
            assert!(
                expression_suggestions(alias, 8).contains(&entry.text),
                "{alias}"
            );
        }
    }
}

/// Suggestions use Unicode names and GitHub/gemoji aliases bundled by `emojis`.
/// Match word prefixes (so `app` finds both apples, but not pineapple), and
/// prefer an exact shortcode over broader matches (`sob` means 😭).
#[cfg(test)]
fn suggestions_scan(query: &str, limit: usize) -> Vec<&'static str> {
    let query = query.trim_matches(':').to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    if let Some(emoji) = emojis::get_by_shortcode(&query) {
        return vec![emoji.as_str()];
    }
    let terms: Vec<_> = query
        .split(['_', '-', ' '])
        .filter(|s| !s.is_empty())
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    emojis::iter()
        .filter(|emoji| {
            std::iter::once(emoji.name())
                .chain(emoji.shortcodes())
                .any(|name| {
                    let name = name.to_lowercase();
                    terms.iter().all(|term| {
                        name.split(|c: char| !c.is_alphanumeric())
                            .filter(|word| {
                                !matches!(
                                    *word,
                                    "a" | "an"
                                        | "the"
                                        | "in"
                                        | "of"
                                        | "on"
                                        | "and"
                                        | "with"
                                        | "its"
                                        | "for"
                                )
                            })
                            .any(|word| word.starts_with(term))
                    })
                })
        })
        .take(limit)
        .map(|emoji| emoji.as_str())
        .collect()
}

#[cfg(any(test, feature = "compile-expressions"))]
struct Names {
    entries: Vec<(&'static str, Vec<Vec<String>>)>,
    words: std::collections::BTreeMap<String, Vec<usize>>,
}
#[cfg(any(test, feature = "compile-expressions"))]
impl Names {
    fn new() -> Self {
        let entries: Vec<_> = emojis::iter()
            .map(|emoji| {
                (
                    emoji.as_str(),
                    std::iter::once(emoji.name())
                        .chain(emoji.shortcodes())
                        .map(|name| {
                            name.to_lowercase()
                                .split(|c: char| !c.is_alphanumeric())
                                .filter(|word| {
                                    !word.is_empty()
                                        && !matches!(
                                            *word,
                                            "a" | "an"
                                                | "the"
                                                | "in"
                                                | "of"
                                                | "on"
                                                | "and"
                                                | "with"
                                                | "its"
                                                | "for"
                                        )
                                })
                                .map(str::to_owned)
                                .collect::<Vec<_>>()
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        let mut words = std::collections::BTreeMap::<String, Vec<usize>>::new();
        for (i, (_, names)) in entries.iter().enumerate() {
            for word in names.iter().flatten() {
                words.entry(word.clone()).or_default().push(i);
            }
        }
        Self { entries, words }
    }
}
#[cfg(test)]
impl Names {
    fn search(&self, terms: &[&str], limit: usize) -> Vec<&'static str> {
        let Some(first) = terms.first() else {
            return Vec::new();
        };
        let mut found: Vec<_> = self
            .words
            .range((*first).to_owned()..)
            .take_while(|(word, _)| word.starts_with(first))
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        found.sort_unstable();
        found.dedup();
        found
            .into_iter()
            .filter(|&i| {
                self.entries[i].1.iter().any(|name| {
                    terms
                        .iter()
                        .all(|term| name.iter().any(|word| word.starts_with(term)))
                })
            })
            .take(limit)
            .map(|i| self.entries[i].0)
            .collect()
    }
}

fn suggestions(query: &str, limit: usize) -> Vec<&'static str> {
    let query = query.trim_matches(':').to_lowercase();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    if let Some(emoji) = emojis::get_by_shortcode(&query) {
        return vec![emoji.as_str()];
    }
    let terms: Vec<_> = query
        .split(['_', '-', ' '])
        .filter(|s| !s.is_empty())
        .collect();
    packed::names(&terms, limit)
}

#[cfg(test)]
mod index_tests {
    use super::*;
    #[test]
    fn indexed_names_and_multilingual_aliases_match_exhaustive_search() {
        for query in [
            "app",
            "thumbs up",
            "face",
            "man",
            "red_heart",
            "happy",
            "flag",
            "zzz",
            "a",
            "__",
            "かお",
            "りんご",
            "苹果",
        ] {
            assert_eq!(
                suggestions(query, 48),
                suggestions_scan(query, 48),
                "{query}"
            );
        }
        for (source, emoji) in [
            (
                include_str!("../../../data/expressions/emoji.catalog"),
                true,
            ),
            (
                include_str!("../../../data/expressions/kaomoji.catalog"),
                false,
            ),
        ] {
            let index = ExpressionIndex::new(catalog(source, emoji));
            for query in [
                "a",
                "happy",
                "sad",
                "shrug",
                "かお",
                "うれしい",
                "苹果",
                "ping",
                "adao",
                "cia",
                "zzz",
            ] {
                assert_eq!(
                    index.search(query, 48),
                    search(&index.entries, query, 48),
                    "{query}"
                );
            }
        }
    }
}

#[cfg(test)]
mod latency_audit {
    use super::*;
    #[test]
    #[ignore = "Explicit fresh-process expression lookup audit, no warmup"]
    fn expression_startup_latency_audit() {
        let mut samples = Vec::new();
        for query in [
            "warmup",
            "app",
            ":sob",
            "りんご",
            "リンゴ",
            "苹果",
            "蘋果",
            "pingguo",
            "happy",
            "shrug",
            "adao",
            "cia001",
            "thumbs up",
            "kaomoji",
        ] {
            let begin = std::time::Instant::now();
            let values = expression_suggestions(query, 8);
            let us = begin.elapsed().as_micros();
            println!(
                "EXPRESSION_COLD query={query:?} elapsed_us={us} candidates={}",
                values.len()
            );
            assert!(
                us < 5_000,
                "{query} first expression query exceeded5ms: {us}us"
            );
        }
        for _ in 0..100 {
            for query in ["app", "happy", "りんご", "苹果", "adao", "thumbs up"] {
                let begin = std::time::Instant::now();
                std::hint::black_box(expression_suggestions(query, 8));
                samples.push(begin.elapsed().as_nanos());
            }
        }
        samples.sort();
        println!(
            "EXPRESSION_WARM samples={} p50_us={} p95_us={} max_us={}",
            samples.len(),
            samples[samples.len() / 2] / 1000,
            samples[samples.len() * 95 / 100] / 1000,
            samples.last().unwrap() / 1000
        );
    }
}
