mod packed;
use packed::PackedIndex;
use std::borrow::Cow;
#[cfg(feature = "compile-dictionaries")]
mod compile;
#[cfg(feature = "compile-dictionaries")]
use crate::method;
use crate::method::ChineseInputMethod;
#[cfg(feature = "compile-dictionaries")]
pub use compile::compile_bundled_dictionaries;
use ime_candidates::unique;
use ime_lexicon::ReadingIndex;
use ime_search::{Edge, search};
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
struct Entry {
    text: Cow<'static, str>,
    reading: Cow<'static, str>,
    boundaries: Vec<usize>,
    score: f64,
    training_weight: u32,
}

#[derive(Debug, Clone)]
pub(super) struct Choice {
    pub text: String,
    pub reading: String,
    pub consumed: usize,
    pub score: f64,
    pub is_correction: bool,
}

/// AOSP's complete source vocabulary, searched and segmented entirely in Rust.
#[derive(Debug)]
pub(super) struct Dictionary {
    words: CodeIndex,
    count: usize,
    fuzzy: bool,
    short_prefix: HashMap<String, Vec<(String, Entry)>>,
}

/// Alphabetic Pinyin needs edit-distance FST traversal; exact shape/ambiguous
/// codes use the already ordered groups directly, without rebuilding another
/// map and FST during first activation.
#[derive(Debug)]
enum CodeIndex {
    Fuzzy(ReadingIndex<Entry>),
    Exact(Vec<(String, Vec<Entry>)>),
    Packed(PackedIndex),
}
enum Entries<'a> {
    Owned(std::slice::Iter<'a, Entry>),
    Packed {
        index: &'a PackedIndex,
        range: std::ops::Range<u32>,
    },
}
impl Entries<'_> {
    fn iter(self) -> Self {
        self
    }
}
impl Iterator for Entries<'_> {
    type Item = Entry;
    fn next(&mut self) -> Option<Entry> {
        match self {
            Self::Owned(entries) => entries.next().cloned(),
            Self::Packed { index, range } => range.next().map(|link| index.linked_entry(link)),
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = match self {
            Self::Owned(entries) => entries.len(),
            Self::Packed { range, .. } => range.len(),
        };
        (count, Some(count))
    }
}
impl ExactSizeIterator for Entries<'_> {}
impl CodeIndex {
    fn get(&self, key: &str) -> Option<Entries<'_>> {
        match self {
            Self::Fuzzy(index) => index.get(key).map(|entries| Entries::Owned(entries.iter())),
            Self::Exact(groups) => groups
                .binary_search_by(|(code, _)| code.as_str().cmp(key))
                .ok()
                .map(|i| Entries::Owned(groups[i].1.iter())),
            Self::Packed(index) => index.get(key),
        }
    }
    fn iter<'a>(&'a self) -> Box<dyn Iterator<Item = (&'a str, Entries<'a>)> + 'a> {
        match self {
            Self::Fuzzy(index) => Box::new(
                index
                    .iter()
                    .map(|(key, entries)| (key, Entries::Owned(entries.iter()))),
            ),
            Self::Exact(groups) => Box::new(
                groups
                    .iter()
                    .map(|(code, entries)| (code.as_str(), Entries::Owned(entries.iter()))),
            ),
            Self::Packed(index) => Box::new(
                index
                    .iter()
                    .map(|(key, entries)| -> (&'a str, Entries<'a>) { (key, entries) }),
            ),
        }
    }
    fn prefix<'a>(
        &'a self,
        prefix: &'a str,
    ) -> Box<dyn Iterator<Item = (&'a str, Entries<'a>)> + 'a> {
        match self {
            Self::Fuzzy(index) => Box::new(
                index
                    .prefix(prefix)
                    .map(|(key, entries)| (key, Entries::Owned(entries.iter()))),
            ),
            Self::Exact(groups) => {
                let start = groups.partition_point(|(code, _)| code.as_str() < prefix);
                let end =
                    start + groups[start..].partition_point(|(code, _)| code.starts_with(prefix));
                Box::new(
                    groups[start..end]
                        .iter()
                        .map(|(code, entries)| (code.as_str(), Entries::Owned(entries.iter()))),
                )
            }
            Self::Packed(index) => Box::new(
                index
                    .prefix(prefix)
                    .map(|(key, entries)| -> (&'a str, Entries<'a>) { (key, entries) }),
            ),
        }
    }
    fn fuzzy(&self, query: &str) -> Vec<(&str, Entries<'_>)> {
        match self {
            Self::Fuzzy(index) => index
                .fuzzy(query)
                .into_iter()
                .map(|(key, entries)| (key, Entries::Owned(entries.iter())))
                .collect(),
            Self::Exact(_) => Vec::new(),
            Self::Packed(index) => index.fuzzy(query),
        }
    }
    fn frontier(&self, key: &str) -> Option<Vec<(&str, Entry)>> {
        match self {
            Self::Packed(index) => index.frontier(key),
            _ => None,
        }
    }
}
// The heap root is the worst retained result, so every source entry costs at
// most log(32) comparisons. Borrow until the final frontier avoids repeated
// String/Entry clones and sorting on each candidate insertion.
struct FrontierRef<'a> {
    code: &'a str,
    entry: &'a Entry,
}
impl PartialEq for FrontierRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.entry.score.total_cmp(&other.entry.score).is_eq()
    }
}
impl Eq for FrontierRef<'_> {}
impl PartialOrd for FrontierRef<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for FrontierRef<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.entry.score.total_cmp(&self.entry.score)
    }
}

impl Dictionary {
    pub fn bundled() -> Arc<Self> {
        Self::for_method(ChineseInputMethod::Pinyin, false)
    }

    fn from_records(
        records: impl IntoIterator<Item = (String, String, String, f64)>,
        fuzzy: bool,
    ) -> Self {
        let mut groups: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        let mut count = 0;
        for (code, reading, text, frequency) in records {
            if code.is_empty() || !code.is_ascii() {
                continue;
            }
            let mut offset = 0;
            let boundaries = code
                .split_whitespace()
                .map(|syllable| {
                    offset += syllable.len();
                    offset
                })
                .collect();
            groups
                .entry(code.split_whitespace().collect())
                .or_default()
                .push(Entry {
                    text: text.into(),
                    reading: reading.into(),
                    boundaries,
                    score: (frequency.max(0.0001) / 100_000_000.).ln(),
                    training_weight: frequency as u32,
                });
            count += 1;
        }
        for entries in groups.values_mut() {
            entries.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
        let mut frontiers: HashMap<String, BinaryHeap<FrontierRef<'_>>> = HashMap::new();
        // At ambiguous first/second/third keystrokes, retrieve the pre-ranked
        // frontier instead of scanning every completion in the dictionary.
        for (code, entries) in &groups {
            for length in 1..=3.min(code.len().saturating_sub(1)) {
                let top = frontiers.entry(code[..length].into()).or_default();
                for entry in entries.iter().take(16) {
                    if top.len() < 32
                        || top
                            .peek()
                            .is_some_and(|last| entry.score > last.entry.score)
                    {
                        if top.len() == 32 {
                            top.pop();
                        }
                        top.push(FrontierRef { code, entry });
                    }
                }
            }
        }
        let short_prefix = frontiers
            .into_iter()
            .map(|(prefix, heap)| {
                let mut top = heap.into_vec();
                top.sort_by(|a, b| {
                    b.entry
                        .score
                        .total_cmp(&a.entry.score)
                        .then_with(|| a.code.cmp(b.code))
                });
                (
                    prefix,
                    top.into_iter()
                        .map(|item| (item.code.to_owned(), item.entry.clone()))
                        .collect(),
                )
            })
            .collect();
        let words = if fuzzy {
            CodeIndex::Fuzzy(ReadingIndex::new(groups.into_iter().flat_map(
                |(key, entries)| entries.into_iter().map(move |entry| (key.clone(), entry)),
            )))
        } else {
            CodeIndex::Exact(groups.into_iter().collect())
        };
        Self {
            words,
            count,
            fuzzy,
            short_prefix,
        }
    }
    pub fn for_method(method: ChineseInputMethod, traditional: bool) -> Arc<Self> {
        type Cache = VecDeque<((ChineseInputMethod, bool), Arc<Dictionary>)>;
        static CACHE: OnceLock<std::sync::Mutex<Cache>> = OnceLock::new();
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(i) = cache
            .iter()
            .position(|(key, _)| *key == (method, traditional))
        {
            let entry = cache.remove(i).unwrap();
            let result = entry.1.clone();
            cache.push_back(entry);
            return result;
        }
        let index = PackedIndex::load(method, traditional);
        let count = index.count;
        let dictionary = Arc::new(Self {
            words: CodeIndex::Packed(index),
            count,
            fuzzy: method == ChineseInputMethod::Pinyin,
            short_prefix: HashMap::new(),
        });
        cache.push_back(((method, traditional), dictionary.clone()));
        while cache.len() > 2 {
            cache.pop_front();
        }
        dictionary
    }
    #[cfg(feature = "compile-dictionaries")]
    fn source_for_method(method: ChineseInputMethod, traditional: bool) -> Arc<Self> {
        static CACHE: OnceLock<
            std::sync::Mutex<VecDeque<((ChineseInputMethod, bool), Arc<Dictionary>)>>,
        > = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        {
            let mut cache = cache.lock().unwrap();
            if let Some(i) = cache
                .iter()
                .position(|(key, _)| *key == (method, traditional))
            {
                let value = cache.remove(i).unwrap();
                let dictionary = value.1.clone();
                cache.push_back(value);
                return dictionary;
            }
        }
        let phonetic = matches!(
            method,
            ChineseInputMethod::Pinyin
                | ChineseInputMethod::Pinyin9
                | ChineseInputMethod::Zhuyin
                | ChineseInputMethod::Zhuyin9
                | ChineseInputMethod::Shuangpin
        );
        let dictionary = if phonetic {
            let records: Vec<(String, String, f64)> = if traditional
                || matches!(
                    method,
                    ChineseInputMethod::Zhuyin | ChineseInputMethod::Zhuyin9
                ) {
                rmp_serde::from_slice(include_bytes!("../../../data/bopomofo.msgpack")).unwrap()
            } else {
                let records: Vec<(String, String, f64, u8)> =
                    rmp_serde::from_slice(include_bytes!("../../../data/pinyin.msgpack")).unwrap();
                records
                    .into_iter()
                    .map(|(reading, text, freq, _)| (reading, text, freq))
                    .collect()
            };
            let from_bopomofo = traditional
                || matches!(
                    method,
                    ChineseInputMethod::Zhuyin | ChineseInputMethod::Zhuyin9
                );
            Self::from_records(
                records.into_iter().filter_map(|(reading, text, freq)| {
                    let reading = if from_bopomofo
                        && !matches!(
                            method,
                            ChineseInputMethod::Zhuyin | ChineseInputMethod::Zhuyin9
                        ) {
                        method::bopomofo_pinyin(&reading)?
                    } else {
                        reading
                    };
                    Some((
                        method::encode_reading(method, &reading)?,
                        reading,
                        text,
                        freq,
                    ))
                }),
                method == ChineseInputMethod::Pinyin,
            )
        } else {
            let bytes: &[u8] = match method {
                ChineseInputMethod::Cangjie | ChineseInputMethod::Quick => {
                    include_bytes!("../../../data/cangjie5.msgpack")
                }
                ChineseInputMethod::Stroke => include_bytes!("../../../data/stroke5.msgpack"),
                ChineseInputMethod::Wubi => include_bytes!("../../../data/wubi86.msgpack"),
                _ => &[],
            };
            let records: Vec<(String, String, f64)> =
                rmp_serde::from_slice(bytes).unwrap_or_default();
            Self::from_records(
                records.into_iter().map(|(code, text, freq)| {
                    let code = if method == ChineseInputMethod::Quick && code.len() > 1 {
                        format!("{}{}", &code[..1], &code[code.len() - 1..])
                    } else {
                        code
                    };
                    let reading = if matches!(
                        method,
                        ChineseInputMethod::Cangjie | ChineseInputMethod::Quick
                    ) {
                        cangjie_roots(&code)
                    } else {
                        code.clone()
                    };
                    (code, reading, text, freq)
                }),
                false,
            )
        };
        let dictionary = Arc::new(dictionary);
        let mut cache = cache.lock().unwrap();
        cache.push_back(((method, traditional), dictionary.clone()));
        while cache.len() > 2 {
            cache.pop_front();
        }
        dictionary
    }
    pub fn imported_q9(source: &str) -> Result<Arc<Self>, String> {
        if source.len() > 64 * 1024 * 1024 {
            return Err("Q9 table exceeds 64 MiB".into());
        }
        let mut records = Vec::new();
        for (line_number, line) in source.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<_> = line.split('\t').collect();
            if !(2..=3).contains(&fields.len()) {
                return Err(format!(
                    "Q9 line {} needs code<TAB>text[<TAB>weight]",
                    line_number + 1
                ));
            }
            let code = fields[0];
            let text = fields[1];
            if code.is_empty()
                || code.len() > 16
                || !code.bytes().all(|b| (b'1'..=b'9').contains(&b))
                || text.is_empty()
            {
                return Err(format!("Invalid Q9 code/text on line {}", line_number + 1));
            }
            let weight = match fields.get(2) {
                None | Some(&"") => 1.,
                Some(value) => value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.)
                    .ok_or_else(|| {
                        format!(
                            "Q9 line {} needs a positive numeric weight",
                            line_number + 1
                        )
                    })?,
            };
            records.push((code.into(), code.into(), text.into(), weight));
        }
        if records.is_empty() {
            return Err("Q9 code table is empty".into());
        }
        Ok(Arc::new(Self::from_records(records, false)))
    }

    pub fn len(&self) -> usize {
        self.count
    }
    pub fn key_training_samples(&self) -> Vec<(String, u32)> {
        self.words
            .iter()
            .map(|(reading, entries)| {
                let weight = entries
                    .iter()
                    .map(|entry| entry.training_weight)
                    .fold(0u32, u32::saturating_add)
                    .max(1);
                (reading.to_owned(), weight)
            })
            .collect()
    }

    pub fn display_training_samples(&self) -> Vec<(String, u32)> {
        self.words
            .iter()
            .flat_map(|(_, entries)| {
                entries.iter().map(|entry| {
                    (
                        entry.reading.split_whitespace().collect(),
                        entry.training_weight,
                    )
                })
            })
            .collect()
    }

    #[cfg(test)]
    pub fn candidates(&self, spelling: &str, limit: usize) -> Vec<Choice> {
        self.candidates_where(spelling, limit, &|_, _, _| true)
    }
    pub fn candidates_where(
        &self,
        spelling: &str,
        limit: usize,
        accept: &dyn Fn(usize, usize, &str) -> bool,
    ) -> Vec<Choice> {
        if spelling.is_empty() {
            return Vec::new();
        }
        let clean: String = spelling.chars().filter(|ch| *ch != '\'').collect();
        if clean.is_empty() || !clean.is_ascii() {
            return Vec::new();
        }
        // Map normalized positions back to original spelling so explicit syllable
        // separators survive partial selection and cursor editing.
        let mut positions = vec![0];
        let mut separators = Vec::new();
        for (index, ch) in spelling.char_indices() {
            if ch == '\'' {
                separators.push(positions.len() - 1);
                *positions.last_mut().unwrap() = index + 1;
            } else {
                positions.push(index + 1);
            }
        }
        let mut partial = Vec::new();
        let paths = search(
            clean.len(),
            24,
            |start| {
                let mut edges = Vec::new();
                let respects_separators = |entry: &Entry, end: usize| {
                    !separators.iter().any(|point| {
                        *point > start
                            && *point < end
                            && !entry.boundaries.contains(&(point - start))
                    })
                };
                for end in start + 1..=clean.len() {
                    let Some(entries) = self.words.get(&clean[start..end]) else {
                        continue;
                    };
                    for entry in entries
                        .iter()
                        .filter(|entry| {
                            respects_separators(entry, end) && accept(start, end, &entry.reading)
                        })
                        .take(32)
                    {
                        let choice = Choice {
                            text: entry.text.to_string(),
                            reading: entry.reading.to_string(),
                            consumed: positions[end],
                            score: entry.score,
                            is_correction: false,
                        };
                        if start == 0 {
                            partial.push(choice.clone());
                        }
                        edges.push(Edge {
                            end,
                            score: choice.score,
                            value: choice,
                        });
                    }
                }
                // Complete the final syllable; segmentation and beam pruning are shared.
                let tail = &clean[start..];
                let frontier: Vec<(&str, Entry)> = if let Some(compiled) = self.words.frontier(tail)
                {
                    compiled
                } else if let Some(cached) = self.short_prefix.get(tail) {
                    cached
                        .iter()
                        .map(|(key, entry)| (key.as_str(), entry.clone()))
                        .collect()
                } else {
                    self.words
                        .prefix(tail)
                        .filter(|(key, _)| *key != tail)
                        .flat_map(|(key, entries)| {
                            entries.iter().take(8).map(move |entry| (key, entry))
                        })
                        .collect()
                };
                for (key, entry) in frontier {
                    if key == tail {
                        continue;
                    }
                    let last_start = entry.boundaries.iter().rev().nth(1).copied().unwrap_or(0);
                    if tail.len() <= last_start
                        || !respects_separators(&entry, clean.len())
                        || !accept(start, clean.len(), &entry.reading)
                    {
                        continue;
                    }
                    edges.push(Edge {
                        end: clean.len(),
                        score: entry.score - 4.,
                        value: Choice {
                            text: entry.text.to_string(),
                            reading: entry.reading.to_string(),
                            consumed: spelling.len(),
                            score: entry.score - 4.,
                            is_correction: false,
                        },
                    });
                }
                edges
            },
            |_, _| Some(0.0),
        );
        let complete = paths.into_iter().map(|path| Choice {
            reading: path
                .values
                .iter()
                .map(|choice| choice.reading.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            text: path
                .values
                .iter()
                .map(|choice| choice.text.as_str())
                .collect(),
            consumed: spelling.len(),
            score: path.score,
            is_correction: false,
        });
        partial.sort_by(|a, b| {
            b.consumed
                .cmp(&a.consumed)
                .then_with(|| b.score.total_cmp(&a.score))
        });
        let mut fuzzy: Vec<_> = self
            .words
            .fuzzy(if self.fuzzy { &clean } else { "" })
            .into_iter()
            .flat_map(|(_, entries)| entries.iter().take(limit))
            .map(|entry| Choice {
                text: entry.text.to_string(),
                reading: entry.reading.to_string(),
                consumed: spelling.len(),
                score: entry.score - 5.0,
                is_correction: true,
            })
            .collect();
        // An explicit separator is a boundary constraint, not a typo to erase.
        if !self.fuzzy || !separators.is_empty() {
            fuzzy.clear();
        }
        fuzzy.sort_by(|a, b| b.score.total_cmp(&a.score));
        let (exact, partial): (Vec<_>, Vec<_>) = partial
            .into_iter()
            .partition(|choice| choice.consumed == spelling.len());
        let mut choices: Vec<_> = complete.take((limit / 2).max(1)).chain(exact).collect();
        if choices.is_empty() {
            // With no complete reading, prefer a likely typo over a short prefix.
            choices.extend(fuzzy);
            choices.extend(partial);
        } else {
            // Keep partial phrase selection reachable beside valid full conversions.
            choices.extend(partial);
            choices.extend(fuzzy);
        }
        unique(&mut choices, limit, |choice| choice.text.clone());
        choices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_readings_fill_the_list_before_fuzzy_neighbours() {
        let dictionary = Dictionary::bundled();
        for reading in ["hao", "shi"] {
            let choices = dictionary.candidates(reading, 8);
            assert_eq!(choices.len(), 8);
            assert!(
                choices.iter().all(|choice| !choice.is_correction),
                "{reading}: {choices:?}"
            );
        }
    }

    #[test]
    fn full_dictionary_and_common_phrases() {
        let dictionary = Dictionary::bundled();
        assert_eq!(dictionary.len(), 65_105);
        for (spelling, expected) in [
            ("nihao", "你好"),
            ("zhongguo", "中国"),
            ("zhongguoren", "中国人"),
        ] {
            let candidates = dictionary.candidates(spelling, 50);
            assert_eq!(candidates[0].text, expected, "{spelling}");
        }
    }

    #[test]
    fn apostrophes_constrain_syllable_boundaries() {
        let dictionary = Dictionary::bundled();
        let candidates = dictionary.candidates("xi'an", 50);
        assert!(candidates.iter().any(|word| word.text == "西安"));
        assert!(
            !candidates
                .iter()
                .any(|word| word.text == "先" && word.consumed == 5)
        );
    }

    #[test]
    fn prefix_completion_and_partial_phrase_choices() {
        let dictionary = Dictionary::bundled();
        assert!(
            dictionary
                .candidates("nih", 50)
                .iter()
                .any(|word| word.text == "你好")
        );
        assert!(
            dictionary
                .candidates("zhongguoren", 50)
                .iter()
                .any(|word| word.text == "中国" && word.consumed == 8)
        );
    }
}

#[cfg(feature = "compile-dictionaries")]
fn cangjie_roots(code: &str) -> String {
    const ROOTS: &str = "日月金木水火土竹戈十大中一弓人心手口尸廿山女田難卜重";
    code.bytes()
        .filter_map(|b| ROOTS.chars().nth(b.saturating_sub(b'a') as usize))
        .collect()
}

#[cfg(test)]
mod packed_latency_tests {
    use super::*;
    #[test]
    #[ignore = "Explicit cold dictionary audit, without expression/global engine warmup"]
    fn packed_dictionary_latency_audit() {
        for (method, hant, input) in [
            (ChineseInputMethod::Pinyin, false, "nihao"),
            (ChineseInputMethod::Pinyin, true, "nihao"),
            (ChineseInputMethod::Pinyin9, false, "64426"),
            (ChineseInputMethod::Pinyin9, true, "64426"),
            (ChineseInputMethod::Zhuyin, true, "ㄋㄧˇㄏㄠˇ"),
            (ChineseInputMethod::Zhuyin9, true, "2739"),
            (ChineseInputMethod::Shuangpin, false, "nihc"),
            (ChineseInputMethod::Shuangpin, true, "nihc"),
            (ChineseInputMethod::Cangjie, true, "onf"),
            (ChineseInputMethod::Quick, true, "of"),
            (ChineseInputMethod::Wubi, false, "wqiy"),
            (ChineseInputMethod::Stroke, false, "3235234"),
        ] {
            let begin = std::time::Instant::now();
            let dictionary = Dictionary::for_method(method, hant);
            let open_us = begin.elapsed().as_micros();
            let query = crate::method::Query::new(method, input);
            let choices = dictionary.candidates_where(&query.encoded, 8, &|start, end, reading| {
                query.accepts_segment(start, end, reading)
            });
            let total_us = begin.elapsed().as_micros();
            assert!(!choices.is_empty(), "{method:?} {hant}");
            println!(
                "PACKED_COLD method={method:?} hant={hant} open_us={open_us} first_query_us={} total_us={total_us} candidates={}",
                total_us - open_us,
                choices.len()
            );
            assert!(
                total_us < 20_000,
                "{method:?} cold conversion exceeded20ms: {total_us}us"
            );
        }
    }
}
