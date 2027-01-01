use super::JapaneseWord;
use ime_lexicon::ReadingIndex;
use std::collections::{HashMap, HashSet};
use wana_kana::ConvertJapanese;
#[derive(Debug)]
pub struct SourceLexicon {
    pub(super) words: Vec<JapaneseWord>,
    pub(super) exact: ReadingIndex<usize>,
    romanized: ReadingIndex<usize>,
    pub(super) connections: HashSet<(u16, u16)>,
}
impl SourceLexicon {
    pub fn bundled() -> Self {
        Self::parse(
            include_bytes!("../../../../data/japanese.msgpack"),
            include_bytes!("../../../../data/japanese-connections.msgpack"),
        )
    }
    fn parse(source: &[u8], connections: &[u8]) -> Self {
        let mut words = Vec::new();
        let mut exact: HashMap<String, Vec<usize>> = HashMap::new();
        let mut seen = HashSet::new();
        type Record<'a> = (&'a str, &'a str, u8, i32, u16, u16);
        let records: Vec<Record<'_>> =
            rmp_serde::from_slice(source).expect("bundled Japanese lexicon");
        for (reading, text, _dictionary, frequency, left, right) in records {
            if !seen.insert((reading, text, left, right)) {
                continue;
            }
            let i = words.len();
            words.push(JapaneseWord {
                text: text.into(),
                reading: reading.into(),
                left_pos: left,
                right_pos: right,
                frequency,
                annotation: String::new(),
            });
            exact.entry(reading.into()).or_default().push(i)
        }
        for v in exact.values_mut() {
            v.sort_by_key(|i| std::cmp::Reverse(words[*i].frequency))
        }
        let connections =
            rmp_serde::from_slice(connections).expect("bundled Japanese POS connections");
        let exact = ReadingIndex::new(exact.into_iter().flat_map(|(reading, indices)| {
            indices
                .into_iter()
                .map(move |index| (reading.clone(), index))
        }));
        let romanized = ReadingIndex::new(
            words
                .iter()
                .enumerate()
                .map(|(index, word)| (word.reading.to_romaji(), index)),
        );
        Self {
            words,
            exact,
            romanized,
            connections,
        }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
    pub fn len(&self) -> usize {
        self.words.len()
    }
    pub fn key_training_samples(&self) -> Vec<(String, u32)> {
        self.words
            .iter()
            .flat_map(|word| {
                let weight = word.frequency.max(1) as u32;
                [
                    (word.reading.to_romaji(), weight),
                    (word.reading.clone(), weight),
                ]
            })
            .collect()
    }
    pub fn exact(&self, reading: &str) -> impl Iterator<Item = &JapaneseWord> {
        self.exact
            .get(reading)
            .into_iter()
            .flatten()
            .map(|i| &self.words[*i])
    }
    pub fn predict(&self, prefix: &str, limit: usize) -> Vec<JapaneseWord> {
        let mut out: Vec<_> = self
            .exact
            .prefix(prefix)
            .flat_map(|(_, indices)| indices.iter().map(|index| self.words[*index].clone()))
            .collect();
        out.sort_by_key(|w| (std::cmp::Reverse(w.frequency), w.reading.len()));
        ime_candidates::unique(&mut out, limit, |word| word.text.clone());
        out
    }
    pub fn fuzzy(&self, reading: &str, kana: bool, limit: usize) -> Vec<JapaneseWord> {
        let matches = if kana {
            self.exact.fuzzy(reading)
        } else {
            self.romanized.fuzzy(&reading.to_romaji())
        };
        let mut words: Vec<_> = matches
            .into_iter()
            .flat_map(|(_, indices)| indices.iter())
            .map(|index| {
                let mut word = self.words[*index].clone();
                word.annotation = "typo".into();
                word
            })
            .collect();
        words.sort_by_key(|word| std::cmp::Reverse(word.frequency));
        ime_candidates::unique(&mut words, limit, |word| word.text.clone());
        words
    }
    pub fn connects(&self, right: u16, left: u16) -> bool {
        right == 0 || left == 0 || self.connections.contains(&(right, left))
    }
}
