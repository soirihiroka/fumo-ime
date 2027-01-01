//! Borrowed Latin dictionary tables and allocation-free Unicode FST navigation.
use crate::{LexicalEntry, dictionary::EntryView};
use fst::raw;
use std::slice;
pub(crate) const SECTION_COUNT: usize = 14;
// Nine bytes distinguish surface spellings from four- and eight-byte
// continuation rows. Older dictionaries simply have no such keys.
pub(crate) fn case_key((left, right): (usize, usize)) -> [u8; 9] {
    let mut key = [0xff; 9];
    key[1..5].copy_from_slice(&(left as u32).to_be_bytes());
    key[5..].copy_from_slice(&(right as u32).to_be_bytes());
    key
}
const HEADER: usize = 16 + SECTION_COUNT * 16;
pub(crate) fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(data[at..at + 8].try_into().unwrap())
}
#[derive(Debug, Clone)]
pub(crate) struct PackedDictionary {
    pub sections: [&'static [u8]; SECTION_COUNT],
    pub count: usize,
    pub max_extra: usize,
    pub words: fst::Map<&'static [u8]>,
    pub contractions: fst::Map<&'static [u8]>,
    pub gesture: fst::Map<&'static [u8]>,
    pub terminals: fst::Map<&'static [u8]>,
    pub initials: fst::Map<&'static [u8]>,
    shortcuts: fst::Map<&'static [u8]>,
    has_shortcuts: bool,
    bigrams: fst::Map<&'static [u8]>,
}
impl PackedDictionary {
    pub fn new(data: &'static [u8]) -> Self {
        assert!(data.len() >= HEADER && &data[..8] == b"FUMOLT01");
        let mut sections = [&[][..]; SECTION_COUNT];
        for (i, section) in sections.iter_mut().enumerate() {
            let start = u64_at(data, 16 + i * 16) as usize;
            let len = u64_at(data, 24 + i * 16) as usize;
            assert!(start >= HEADER);
            *section = data
                .get(start..start.checked_add(len).unwrap())
                .expect("compiled Latin section");
        }
        let count = u32_at(data, 8) as usize;
        assert_eq!(sections[1].len(), count * 13);
        let shortcuts = map(sections[10]);
        let has_shortcuts = {
            use fst::Streamer;
            let mut stream = shortcuts.stream();
            stream.next().is_some_and(|(key, _)| key.len() == 4)
        };
        Self {
            count,
            max_extra: u32_at(data, 12) as usize,
            words: map(sections[2]),
            contractions: map(sections[4]),
            gesture: map(sections[5]),
            terminals: map(sections[6]),
            initials: map(sections[7]),
            shortcuts,
            has_shortcuts,
            bigrams: map(sections[12]),
            sections,
        }
    }
    pub fn string(&self, offset: u32, len: usize) -> &str {
        std::str::from_utf8(&self.sections[0][offset as usize..offset as usize + len])
            .expect("compiled Latin word UTF8")
    }
    pub fn entry(&self, id: usize) -> EntryView<'_> {
        let r = &self.sections[1][id * 13..id * 13 + 13];
        EntryView {
            word: self.string(u32_at(r, 0), r[8] as usize),
            frequency: r[11],
            possibly_offensive: r[12] & 1 != 0,
            not_a_word: r[12] & 2 != 0,
            shortcuts: Shortcuts::Lookup {
                dictionary: self,
                id,
            },
        }
    }
    pub fn folded(&self, id: usize) -> &str {
        let r = &self.sections[1][id * 13..id * 13 + 13];
        self.string(u32_at(r, 4), r[9] as usize)
    }
    pub fn length(&self, id: usize) -> usize {
        self.sections[1][id * 13 + 10] as usize
    }
    pub fn group(&self, value: u64) -> Ids<'_> {
        if value & 1 == 0 {
            Ids::One(Some((value >> 1) as usize))
        } else {
            let start = (value >> 1) as usize;
            let count = u32_at(self.sections[3], start) as usize;
            Ids::Packed(self.sections[3][start + 4..start + 4 + count * 4].chunks_exact(4))
        }
    }
    pub fn lookup(&self, key: &str) -> Ids<'_> {
        self.words
            .get(key)
            .map_or(Ids::One(None), |value| self.group(value))
    }
    /// Short-prefix frontiers share the group table, with a disjoint FST key
    /// namespace. Older compiled tables simply fall back to complete traversal.
    pub fn completion_frontier(&self, prefix: &str) -> Option<Ids<'_>> {
        let mut key = Vec::with_capacity(6 + prefix.len());
        key.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 1]);
        key.extend_from_slice(prefix.as_bytes());
        self.shortcuts.get(key).map(|value| self.group(value))
    }
    pub fn case_variants(&self, word: &str) -> Option<Ids<'_>> {
        let lower = word.to_lowercase();
        let mut key = Vec::with_capacity(6 + lower.len());
        key.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        key.extend_from_slice(lower.as_bytes());
        self.shortcuts.get(key).map(|value| self.group(value))
    }
    pub fn shortcut_entry_ids(&self) -> Vec<usize> {
        if !self.has_shortcuts {
            return Vec::new();
        }
        use fst::{IntoStreamer, Streamer};
        let mut stream = self.shortcuts.range().le([0xff; 4]).into_stream();
        let mut ids = Vec::new();
        while let Some((key, _)) = stream.next() {
            if key.len() == 4 {
                ids.push(u32::from_be_bytes(key.try_into().unwrap()) as usize);
            }
        }
        ids
    }
    pub fn curve_candidates(
        &self,
        initial: char,
        endings: impl Iterator<Item = char>,
    ) -> Option<Vec<usize>> {
        self.initials.get([0xff; 5])?;
        let mut key = vec![0xff; 5];
        key.push(1);
        let mut chars = [0; 4];
        key.extend_from_slice(initial.encode_utf8(&mut chars).as_bytes());
        key.push(0);
        let prefix_len = key.len();
        let mut ids = Vec::new();
        for ending in endings {
            key.truncate(prefix_len);
            key.extend_from_slice(ending.encode_utf8(&mut chars).as_bytes());
            if let Some(value) = self.initials.get(&key) {
                ids.extend(self.group(value));
            }
        }
        ids.sort_unstable();
        ids.dedup();
        Some(ids)
    }
    pub fn next(&self, id: usize) -> Bigrams<'_> {
        self.context_row(&(id as u32).to_be_bytes())
    }
    pub fn next_pair(&self, first: usize, second: usize) -> Bigrams<'_> {
        let key = ((first as u64) << 32) | second as u64;
        self.context_row(&key.to_be_bytes())
    }
    pub fn pair_spelling(&self, pair: (usize, usize)) -> Option<&str> {
        let value = self.bigrams.get(case_key(pair))?;
        Some(self.string((value >> 32) as u32, value as u32 as usize))
    }
    fn context_row(&self, key: &[u8]) -> Bigrams<'_> {
        let data = self
            .bigrams
            .get(key)
            .map_or(&[][..], |offset| &self.sections[13][offset as usize..]);
        Bigrams::Packed { data, at: 0 }
    }
    pub fn common(&self, block: bool, limit: usize) -> Ids<'_> {
        if limit <= 64 {
            return Ids::Packed(self.sections[if block { 8 } else { 9 }].chunks_exact(4));
        }
        let mut ids: Vec<_> = (0..self.count)
            .filter(|id| {
                let e = self.entry(*id);
                !e.not_a_word && (!block || !e.possibly_offensive)
            })
            .collect();
        ids.sort_by_key(|id| std::cmp::Reverse(self.entry(*id).frequency));
        Ids::Allocated(ids.into_iter())
    }
}
fn map(data: &'static [u8]) -> fst::Map<&'static [u8]> {
    fst::Map::new(data).expect("compiled Latin FST")
}
#[derive(Clone)]
pub(crate) enum Ids<'a> {
    One(Option<usize>),
    Owned(slice::Iter<'a, usize>),
    Packed(slice::ChunksExact<'a, u8>),
    Allocated(std::vec::IntoIter<usize>),
}
impl Iterator for Ids<'_> {
    type Item = usize;
    fn next(&mut self) -> Option<usize> {
        match self {
            Self::One(id) => id.take(),
            Self::Owned(ids) => ids.next().copied(),
            Self::Packed(ids) => ids
                .next()
                .map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize),
            Self::Allocated(ids) => ids.next(),
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub(crate) enum Shortcuts<'a> {
    Lookup {
        dictionary: &'a PackedDictionary,
        id: usize,
    },
    Owned(&'a [(String, u8)]),
    Packed {
        data: &'a [u8],
        strings: &'a [u8],
    },
}
impl<'a> Shortcuts<'a> {
    pub fn iter(self) -> ShortcutIter<'a> {
        let list = match self {
            Self::Lookup { dictionary, id } => Self::Packed {
                data: if !dictionary.has_shortcuts {
                    &[]
                } else {
                    dictionary
                        .shortcuts
                        .get((id as u32).to_be_bytes())
                        .map_or(&[], |offset| &dictionary.sections[11][offset as usize..])
                },
                strings: dictionary.sections[0],
            },
            list => list,
        };
        ShortcutIter { list, at: 0 }
    }
}
pub(crate) struct ShortcutIter<'a> {
    list: Shortcuts<'a>,
    at: usize,
}
impl<'a> Iterator for ShortcutIter<'a> {
    type Item = (&'a str, u8);
    fn next(&mut self) -> Option<Self::Item> {
        let i = self.at;
        self.at += 1;
        match self.list {
            Shortcuts::Lookup { .. } => unreachable!("shortcut lookup resolved by iter"),
            Shortcuts::Owned(values) => values.get(i).map(|(s, p)| (s.as_str(), *p)),
            Shortcuts::Packed { data, strings } => {
                if data.is_empty() || i >= u32_at(data, 0) as usize {
                    return None;
                }
                let at = 4 + i * 7;
                let start = u32_at(data, at) as usize;
                let len = u16::from_le_bytes(data[at + 4..at + 6].try_into().unwrap()) as usize;
                Some((
                    std::str::from_utf8(&strings[start..start + len]).unwrap(),
                    data[at + 6],
                ))
            }
        }
    }
}
pub(crate) enum Bigrams<'a> {
    Owned(slice::Iter<'a, (usize, u8)>),
    Packed { data: &'a [u8], at: usize },
}
impl Iterator for Bigrams<'_> {
    type Item = (usize, u8);
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Owned(values) => values.next().copied(),
            Self::Packed { data, at } => {
                if data.is_empty() || *at >= u32_at(data, 0) as usize {
                    return None;
                }
                let i = 4 + *at * 5;
                *at += 1;
                Some((u32_at(data, i) as usize, data[i + 4]))
            }
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) enum Vocabulary<'a> {
    Owned(&'a [LexicalEntry]),
    Packed(&'a PackedDictionary),
}
impl Vocabulary<'_> {
    pub fn entry(&self, id: usize) -> EntryView<'_> {
        match self {
            Self::Owned(entries) => EntryView::from_owned(&entries[id]),
            Self::Packed(data) => data.entry(id),
        }
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct State {
    pub addr: usize,
    pub output: u64,
}
impl State {
    pub fn root(map: &fst::Map<&[u8]>) -> Self {
        Self {
            addr: map.as_fst().root().addr(),
            output: 0,
        }
    }
    pub fn value(self, map: &fst::Map<&[u8]>) -> Option<u64> {
        let node = map.as_fst().node(self.addr);
        node.is_final()
            .then(|| self.output + node.final_output().value())
    }
}
#[derive(Clone, Copy)]
struct Frame<'a> {
    node: raw::Node<'a>,
    next: usize,
    output: u64,
    partial: u32,
    remaining: u8,
}
pub(crate) struct Chars<'a> {
    fst: &'a raw::Fst<&'static [u8]>,
    stack: [Option<Frame<'a>>; 4],
    depth: usize,
}
impl<'a> Chars<'a> {
    pub fn new(map: &'a fst::Map<&'static [u8]>, state: State) -> Self {
        let mut stack = [None; 4];
        stack[0] = Some(Frame {
            node: map.as_fst().node(state.addr),
            next: 0,
            output: state.output,
            partial: 0,
            remaining: 0,
        });
        Self {
            fst: map.as_fst(),
            stack,
            depth: 1,
        }
    }
}
impl Iterator for Chars<'_> {
    type Item = (char, State);
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if self.depth == 0 {
                return None;
            }
            let frame = self.stack[self.depth - 1].as_mut().unwrap();
            if frame.next == frame.node.len() {
                self.depth -= 1;
                continue;
            }
            let trans = frame.node.transition(frame.next);
            frame.next += 1;
            let state = State {
                addr: trans.addr,
                output: frame.output + trans.out.value(),
            };
            let (partial, remaining) = if frame.remaining == 0 {
                if trans.inp < 128 {
                    return Some((trans.inp as char, state));
                }
                let (width, mask) = if trans.inp < 0xE0 {
                    (2, 0x1f)
                } else if trans.inp < 0xF0 {
                    (3, 0x0f)
                } else {
                    (4, 7)
                };
                ((trans.inp & mask) as u32, width - 1)
            } else {
                (
                    (frame.partial << 6) | u32::from(trans.inp & 0x3f),
                    frame.remaining - 1,
                )
            };
            if remaining == 0 {
                return Some((char::from_u32(partial).expect("compiled UTF8 FST"), state));
            }
            self.stack[self.depth] = Some(Frame {
                node: self.fst.node(state.addr),
                next: 0,
                output: state.output,
                partial,
                remaining,
            });
            self.depth += 1;
        }
    }
}
