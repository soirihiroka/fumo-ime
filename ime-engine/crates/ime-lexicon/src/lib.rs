//! Shared dictionary indexing; source formats and word scoring belong to the
//! language decoders. Lookup and string-distance algorithms use existing crates.
use fst::{Automaton, IntoStreamer, Streamer};
use levenshtein_automata::LevenshteinAutomatonBuilder;
use std::collections::BTreeMap;
use std::sync::OnceLock;
pub use strsim::{levenshtein, normalized_levenshtein};

#[derive(Debug, Clone)]
pub struct ReadingIndex<T> {
    index: fst::Map<Vec<u8>>,
    groups: Vec<(String, Vec<T>)>,
}

impl<T> ReadingIndex<T> {
    pub fn new(entries: impl IntoIterator<Item = (String, T)>) -> Self {
        let mut groups: BTreeMap<String, Vec<T>> = BTreeMap::new();
        for (reading, value) in entries {
            groups.entry(reading).or_default().push(value);
        }
        let groups: Vec<_> = groups.into_iter().collect();
        // BTreeMap guarantees the strict ordering required by the FST builder.
        let index = fst::Map::from_iter(
            groups
                .iter()
                .enumerate()
                .map(|(index, (key, _))| (key, index as u64)),
        )
        .expect("unique, ordered dictionary keys");
        Self { index, groups }
    }
    pub fn get(&self, reading: &str) -> Option<&[T]> {
        self.index
            .get(reading)
            .map(|index| self.groups[index as usize].1.as_slice())
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[T])> {
        self.groups
            .iter()
            .map(|(key, values)| (key.as_str(), values.as_slice()))
    }
    pub fn prefix<'a>(&'a self, prefix: &str) -> impl Iterator<Item = (&'a str, &'a [T])> {
        let mut stream = self
            .index
            .search(fst::automaton::Str::new(prefix).starts_with())
            .into_stream();
        let mut indices = Vec::new();
        while let Some((_, index)) = stream.next() {
            indices.push(index as usize);
        }
        indices.into_iter().map(|index| {
            (
                self.groups[index].0.as_str(),
                self.groups[index].1.as_slice(),
            )
        })
    }

    /// One missing, extra, substituted or transposed character. Traverse the
    /// reading index instead of scanning the dictionary for every keystroke.
    pub fn fuzzy(&self, query: &str) -> Vec<(&str, &[T])> {
        let length = query.chars().count();
        if !(2..=32).contains(&length) || (query.is_ascii() && length < 3) {
            return Vec::new();
        }
        static BUILDER: OnceLock<LevenshteinAutomatonBuilder> = OnceLock::new();
        let automaton = BUILDER
            .get_or_init(|| LevenshteinAutomatonBuilder::new(1, true))
            .build_dfa(query);
        let mut stream = self.index.search(&automaton).into_stream();
        let mut matches = Vec::new();
        while let Some((_, index)) = stream.next() {
            let (reading, values) = &self.groups[index as usize];
            if reading != query {
                matches.push((reading.as_str(), values.as_slice()));
            }
        }
        matches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fuzzy_readings_share_substitution_insertion_deletion_and_transposition() {
        let index =
            ReadingIndex::new([("cao".into(), 1), ("nihon".into(), 2), ("にほん".into(), 3)]);
        for query in ["cso", "caoo", "cxo", "coa"] {
            assert!(
                index
                    .fuzzy(query)
                    .iter()
                    .any(|(reading, _)| *reading == "cao"),
                "{query}"
            );
        }
        for query in ["nihkn", "nihn", "nihonn", "nihno"] {
            assert!(
                index
                    .fuzzy(query)
                    .iter()
                    .any(|(reading, _)| *reading == "nihon"),
                "{query}"
            );
        }
        assert!(
            index
                .fuzzy("にほむ")
                .iter()
                .any(|(reading, _)| *reading == "にほん")
        );
        assert!(index.fuzzy("c").is_empty());
        assert!(index.fuzzy("zzzzzz").is_empty());
        assert!(
            !index
                .fuzzy("cao")
                .iter()
                .any(|(reading, _)| *reading == "cao")
        );
    }
    #[test]
    fn one_index_handles_latin_hiragana_and_pinyin_keys() {
        let index = ReadingIndex::new([
            ("keyboard".into(), "keyboard"),
            ("にほん".into(), "日本"),
            ("nihao".into(), "你好"),
            ("nihao".into(), "你号"),
        ]);
        assert_eq!(index.get("nihao").unwrap(), &["你好", "你号"]);
        assert_eq!(index.prefix("に").next().unwrap().1, &["日本"]);
        assert_eq!(index.prefix("key").next().unwrap().1, &["keyboard"]);
        assert!(index.get("missing").is_none());
    }
}
