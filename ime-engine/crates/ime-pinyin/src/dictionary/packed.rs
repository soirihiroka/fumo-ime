//! Immutable little-endian dictionary tables. Opening a profile reads only its
//! fixed header; groups, entries and UTF-8 stay borrowed from the library image.
use super::{ChineseInputMethod, Entries, Entry};
use fst::{IntoStreamer, Streamer};
use std::{borrow::Cow, sync::OnceLock};
fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
#[derive(Debug)]
pub(super) struct PackedIndex {
    string_offsets: &'static [u8],
    strings: &'static [u8],
    records: &'static [u8],
    bytes: &'static [u8],
    method: ChineseInputMethod,
    groups: usize,
    links: usize,
    prefixes: usize,
    frontiers: usize,
    group_count: usize,
    prefix_count: usize,
    pub(super) count: usize,
    fst: Option<fst::Map<&'static [u8]>>,
}
impl PackedIndex {
    pub(super) fn load(method: ChineseInputMethod, hant: bool) -> Self {
        let bytes: &'static [u8] = match method {
            ChineseInputMethod::Pinyin if hant => {
                ime_data::bytes!("chinese-packed/pinyin-hant.index")
            }
            ChineseInputMethod::Pinyin => {
                ime_data::bytes!("chinese-packed/pinyin-hans.index")
            }
            ChineseInputMethod::Pinyin9 if hant => {
                ime_data::bytes!("chinese-packed/pinyin9-hant.index")
            }
            ChineseInputMethod::Pinyin9 => {
                ime_data::bytes!("chinese-packed/pinyin9-hans.index")
            }
            ChineseInputMethod::Shuangpin if hant => {
                ime_data::bytes!("chinese-packed/shuangpin-hant.index")
            }
            ChineseInputMethod::Shuangpin => {
                ime_data::bytes!("chinese-packed/shuangpin-hans.index")
            }
            ChineseInputMethod::Zhuyin => {
                ime_data::bytes!("chinese-packed/zhuyin.index")
            }
            ChineseInputMethod::Zhuyin9 => {
                ime_data::bytes!("chinese-packed/zhuyin9.index")
            }
            ChineseInputMethod::Cangjie => {
                ime_data::bytes!("chinese-packed/cangjie.index")
            }
            ChineseInputMethod::Quick => {
                ime_data::bytes!("chinese-packed/quick.index")
            }
            ChineseInputMethod::Wubi => {
                ime_data::bytes!("chinese-packed/wubi.index")
            }
            ChineseInputMethod::Stroke => {
                ime_data::bytes!("chinese-packed/stroke.index")
            }
            ChineseInputMethod::Q9 => panic!("Q9 uses validated imported tables"),
        };
        assert_eq!(&bytes[..8], b"FUMOCN01");
        let group_count = u32_at(bytes, 8) as usize;
        let link_count = u32_at(bytes, 12) as usize;
        let prefix_count = u32_at(bytes, 16) as usize;
        let frontier_count = u32_at(bytes, 20) as usize;
        let count = u32_at(bytes, 24) as usize;
        let fuzzy = u32_at(bytes, 28) != 0;
        let fst_len = u32_at(bytes, 32) as usize;
        let groups = 36;
        let links = groups + group_count * 12;
        let prefixes = links + link_count * 4;
        let frontiers = prefixes + prefix_count * 12;
        let fst_start = frontiers + frontier_count * 8;
        assert_eq!(fst_start + fst_len, bytes.len());
        let fst = fuzzy.then(|| fst::Map::new(&bytes[fst_start..]).expect("compiled Pinyin FST"));
        Self {
            string_offsets: ime_data::bytes!("chinese-packed/string-offsets.bin"),
            strings: ime_data::bytes!("chinese-packed/strings.bin"),
            records: ime_data::bytes!("chinese-packed/entries.bin"),
            bytes,
            method,
            groups,
            links,
            prefixes,
            frontiers,
            group_count,
            prefix_count,
            count,
            fst,
        }
    }
    fn string(&self, id: u32) -> &'static str {
        let at = id as usize * 4;
        let start = u32_at(self.string_offsets, at) as usize;
        let end = u32_at(self.string_offsets, at + 4) as usize;
        std::str::from_utf8(&self.strings[start..end]).expect("compiled dictionary UTF-8")
    }
    fn code(&self, index: usize) -> &'static str {
        self.string(u32_at(self.bytes, self.groups + index * 12))
    }
    fn lower_bound(&self, key: &str) -> usize {
        let (mut lo, mut hi) = (0, self.group_count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.code(mid) < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }
    fn group(&self, index: usize) -> (&'static str, Entries<'_>) {
        let at = self.groups + index * 12;
        let start = u32_at(self.bytes, at + 4);
        let count = u32_at(self.bytes, at + 8);
        (
            self.code(index),
            Entries::Packed {
                index: self,
                range: start..start + count,
            },
        )
    }
    pub(super) fn get(&self, key: &str) -> Option<Entries<'_>> {
        let i = self.lower_bound(key);
        (i < self.group_count && self.code(i) == key).then(|| self.group(i).1)
    }
    pub(super) fn iter(&self) -> impl Iterator<Item = (&'static str, Entries<'_>)> {
        (0..self.group_count).map(|i| self.group(i))
    }
    pub(super) fn prefix(&self, key: &str) -> impl Iterator<Item = (&'static str, Entries<'_>)> {
        let start = self.lower_bound(key);
        let (mut lo, mut hi) = (start, self.group_count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.code(mid).starts_with(key) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        (start..lo).map(|i| self.group(i))
    }
    pub(super) fn linked_entry(&self, link: u32) -> Entry {
        self.entry(u32_at(self.bytes, self.links + link as usize * 4))
    }
    fn entry(&self, id: u32) -> Entry {
        let at = id as usize * 20;
        let text = self.string(u32_at(self.records, at));
        let reading = self.string(u32_at(self.records, at + 4));
        let mut offset = 0;
        let boundaries = reading
            .split_whitespace()
            .map(|syllable| {
                offset += match self.method {
                    ChineseInputMethod::Shuangpin => crate::xiaohe_syllable(syllable)
                        .expect("compiled Xiaohe syllable")
                        .len(),
                    ChineseInputMethod::Zhuyin | ChineseInputMethod::Zhuyin9 => syllable
                        .chars()
                        .filter(|c| crate::method::is_bopomofo(*c))
                        .count(),
                    ChineseInputMethod::Cangjie | ChineseInputMethod::Quick => {
                        syllable.chars().count()
                    }
                    _ => syllable.len(),
                };
                offset
            })
            .collect();
        Entry {
            text: Cow::Borrowed(text),
            reading: Cow::Borrowed(reading),
            boundaries,
            score: f64::from_bits(u64::from_le_bytes(
                self.records[at + 8..at + 16].try_into().unwrap(),
            )),
            training_weight: u32_at(self.records, at + 16),
        }
    }
    pub(super) fn frontier(&self, key: &str) -> Option<Vec<(&'static str, Entry)>> {
        let (mut lo, mut hi) = (0, self.prefix_count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let prefix = self.string(u32_at(self.bytes, self.prefixes + mid * 12));
            if prefix < key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo == self.prefix_count {
            return None;
        }
        let at = self.prefixes + lo * 12;
        if self.string(u32_at(self.bytes, at)) != key {
            return None;
        }
        let start = u32_at(self.bytes, at + 4) as usize;
        let count = u32_at(self.bytes, at + 8) as usize;
        Some(
            (start..start + count)
                .map(|i| {
                    let at = self.frontiers + i * 8;
                    let group = u32_at(self.bytes, at) as usize;
                    let entry = u32_at(self.bytes, at + 4);
                    (self.code(group), self.entry(entry))
                })
                .collect(),
        )
    }
    pub(super) fn fuzzy(&self, query: &str) -> Vec<(&'static str, Entries<'_>)> {
        let Some(index) = &self.fst else {
            return Vec::new();
        };
        let length = query.chars().count();
        if !(2..=32).contains(&length) || (query.is_ascii() && length < 3) {
            return Vec::new();
        }
        static BUILDER: OnceLock<levenshtein_automata::LevenshteinAutomatonBuilder> =
            OnceLock::new();
        let automaton = BUILDER
            .get_or_init(|| levenshtein_automata::LevenshteinAutomatonBuilder::new(1, true))
            .build_dfa(query);
        let mut stream = index.search(&automaton).into_stream();
        let mut result = Vec::new();
        while let Some((_, i)) = stream.next() {
            let group = self.group(i as usize);
            if group.0 != query {
                result.push(group);
            }
        }
        result
    }
}
