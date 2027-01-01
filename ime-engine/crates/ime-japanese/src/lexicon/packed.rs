//! Immutable compiler-produced tables. Construction borrows static sections;
//! strings and word objects are allocated only for returned candidate outputs.
use super::JapaneseWord;
use fst::{Automaton, IntoStreamer, Streamer};
use levenshtein_automata::LevenshteinAutomatonBuilder;
use std::{collections::HashSet, sync::OnceLock};
use wana_kana::ConvertJapanese;
const HEADER: usize = 16 + 12 * 16;
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}
#[derive(Debug)]
struct Index {
    fst: fst::Map<&'static [u8]>,
    groups: &'static [u8],
    ids: &'static [u8],
}
impl Index {
    fn new(fst: &'static [u8], groups: &'static [u8], ids: &'static [u8]) -> Self {
        assert!(groups.len().is_multiple_of(8) && ids.len().is_multiple_of(4));
        Self {
            fst: fst::Map::new(fst).expect("compiled Japanese FST"),
            groups,
            ids,
        }
    }
    fn ids(&self, group: u64) -> Ids<'_> {
        let at = usize::try_from(group).unwrap() * 8;
        let start = u32_at(self.groups, at) as usize * 4;
        let count = u32_at(self.groups, at + 4) as usize * 4;
        Ids {
            bytes: self.ids[start..start + count].chunks_exact(4),
        }
    }
    fn get(&self, key: &str) -> Ids<'_> {
        self.fst.get(key).map_or_else(
            || Ids {
                bytes: [].chunks_exact(4),
            },
            |group| self.ids(group),
        )
    }
}
pub(super) struct Ids<'a> {
    bytes: std::slice::ChunksExact<'a, u8>,
}
impl Iterator for Ids<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        self.bytes
            .next()
            .map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize)
    }
}
#[derive(Clone, Copy, Debug)]
pub(super) struct WordRef<'a> {
    pub text: &'a str,
    pub reading: &'a str,
    pub roman: &'a str,
    pub frequency: i32,
    pub left: u16,
    pub right: u16,
}
impl WordRef<'_> {
    pub fn owned(self, annotation: &str) -> JapaneseWord {
        JapaneseWord {
            text: self.text.into(),
            reading: self.reading.into(),
            left_pos: self.left,
            right_pos: self.right,
            frequency: self.frequency,
            annotation: annotation.into(),
        }
    }
}
#[derive(Debug)]
pub(super) struct PackedLexicon {
    strings: &'static [u8],
    words: &'static [u8],
    exact: Index,
    roman: Index,
    prefix: Index,
    connections: &'static [u8],
    frontier: usize,
}
impl PackedLexicon {
    pub fn new(bytes: &'static [u8]) -> Self {
        assert!(
            bytes.len() >= HEADER && &bytes[..8] == b"FUMOJP01",
            "compiled Japanese header"
        );
        let mut sections = [&[][..]; 12];
        for (i, section) in sections.iter_mut().enumerate() {
            let start = usize::try_from(u64_at(bytes, 16 + i * 16)).unwrap();
            let len = usize::try_from(u64_at(bytes, 24 + i * 16)).unwrap();
            assert!(start >= HEADER);
            *section = bytes
                .get(start..start.checked_add(len).unwrap())
                .expect("compiled Japanese section");
        }
        assert_eq!(sections[1].len(), u32_at(bytes, 8) as usize * 32);
        assert!(sections[11].len().is_multiple_of(4));
        Self {
            strings: sections[0],
            words: sections[1],
            exact: Index::new(sections[2], sections[3], sections[4]),
            roman: Index::new(sections[5], sections[6], sections[7]),
            prefix: Index::new(sections[8], sections[9], sections[10]),
            connections: sections[11],
            frontier: u32_at(bytes, 12) as usize,
        }
    }
    pub fn len(&self) -> usize {
        self.words.len() / 32
    }
    fn string(&self, offset: u32, len: u32) -> &str {
        std::str::from_utf8(&self.strings[offset as usize..offset as usize + len as usize])
            .expect("compiled Japanese UTF-8")
    }
    pub fn word(&self, id: usize) -> WordRef<'_> {
        let at = id * 32;
        let record = &self.words[at..at + 32];
        WordRef {
            reading: self.string(u32_at(record, 0), u32_at(record, 4)),
            text: self.string(u32_at(record, 8), u32_at(record, 12)),
            roman: self.string(u32_at(record, 16), u32_at(record, 20)),
            frequency: i32::from_le_bytes(record[24..28].try_into().unwrap()),
            left: u16::from_le_bytes(record[28..30].try_into().unwrap()),
            right: u16::from_le_bytes(record[30..32].try_into().unwrap()),
        }
    }
    pub fn exact(&self, reading: &str) -> Ids<'_> {
        self.exact.get(reading)
    }
    pub fn samples(&self) -> Vec<(String, u32)> {
        (0..self.len())
            .flat_map(|id| {
                let w = self.word(id);
                let weight = w.frequency.max(1) as u32;
                [(w.roman.into(), weight), (w.reading.into(), weight)]
            })
            .collect()
    }
    pub fn predict(&self, prefix: &str, limit: usize) -> Vec<JapaneseWord> {
        if limit == 0 {
            return Vec::new();
        }
        if limit <= self.frontier {
            return self
                .prefix
                .get(prefix)
                .take(limit)
                .map(|id| self.word(id).owned(""))
                .collect();
        }
        // Public callers may request more than the UI's compiled frontier. Keep
        // the complete vocabulary/ranking available rather than truncating it.
        let mut stream = self
            .exact
            .fst
            .search(fst::automaton::Str::new(prefix).starts_with())
            .into_stream();
        let mut ids = Vec::new();
        while let Some((_, group)) = stream.next() {
            ids.extend(self.exact.ids(group));
        }
        ids.sort_by(|a, b| {
            let a = self.word(*a);
            let b = self.word(*b);
            b.frequency
                .cmp(&a.frequency)
                .then(a.reading.len().cmp(&b.reading.len()))
        });
        self.unique(ids, limit, "")
    }
    fn unique(
        &self,
        ids: impl IntoIterator<Item = usize>,
        limit: usize,
        annotation: &str,
    ) -> Vec<JapaneseWord> {
        let mut seen = HashSet::new();
        ids.into_iter()
            .filter(|id| seen.insert(self.word(*id).text))
            .take(limit)
            .map(|id| self.word(id).owned(annotation))
            .collect()
    }
    pub fn fuzzy(&self, reading: &str, kana: bool, limit: usize) -> Vec<JapaneseWord> {
        let roman = if !kana {
            reading.to_romaji()
        } else {
            String::new()
        };
        let query = if kana { reading } else { &roman };
        let n = query.chars().count();
        if limit == 0 || !(2..=32).contains(&n) || (query.is_ascii() && n < 3) {
            return Vec::new();
        }
        static BUILDER: OnceLock<LevenshteinAutomatonBuilder> = OnceLock::new();
        let automaton = BUILDER
            .get_or_init(|| LevenshteinAutomatonBuilder::new(1, true))
            .build_dfa(query);
        let index = if kana { &self.exact } else { &self.roman };
        let mut stream = index.fst.search(&automaton).into_stream();
        let mut ids = Vec::new();
        while let Some((key, group)) = stream.next() {
            if key != query.as_bytes() {
                ids.extend(index.ids(group));
            }
        }
        ids.sort_by_key(|id| std::cmp::Reverse(self.word(*id).frequency));
        self.unique(ids, limit, "typo")
    }
    pub fn connects(&self, right: u16, left: u16) -> bool {
        if right == 0 || left == 0 {
            return true;
        }
        let key = ((right as u32) << 16) | left as u32;
        let (mut low, mut high) = (0, self.connections.len() / 4);
        while low < high {
            let mid = (low + high) / 2;
            match u32_at(self.connections, mid * 4).cmp(&key) {
                std::cmp::Ordering::Less => low = mid + 1,
                std::cmp::Ordering::Greater => high = mid,
                std::cmp::Ordering::Equal => return true,
            }
        }
        false
    }
    #[cfg(any(test, feature = "source-data"))]
    pub fn connection_count(&self) -> usize {
        self.connections.len() / 4
    }
}
