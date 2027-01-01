use ime_lexicon::ReadingIndex;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, OnceLock};
use unicode_normalization::UnicodeNormalization;

const MAGIC: u32 = 0x9BC1_3AFE;
pub(crate) const MAX_WORD_CODEPOINTS: usize = 48;

/// Unicode lowercasing leaves Greek final sigma distinct, whereas lexical
/// case-insensitive lookup must match both σ/ς after an uppercase Σ.
pub(crate) fn fold_turkish(word: &str) -> String {
    word.chars()
        .flat_map(|c| {
            match c {
                'I' => 'ı',
                'İ' => 'i',
                _ => c,
            }
            .to_lowercase()
        })
        .collect()
}
pub(crate) fn fold_case(word: &str) -> String {
    word.nfc()
        .flat_map(char::to_lowercase)
        .map(|c| if c == 'ς' { 'σ' } else { c })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexicalEntry {
    pub word: String,
    pub frequency: u8,
    pub possibly_offensive: bool,
    pub not_a_word: bool,
    pub shortcuts: Vec<(String, u8)>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EntryView<'a> {
    pub word: &'a str,
    pub frequency: u8,
    pub possibly_offensive: bool,
    pub not_a_word: bool,
    pub shortcuts: crate::packed::Shortcuts<'a>,
}
impl<'a> EntryView<'a> {
    pub fn owned(self) -> LexicalEntry {
        LexicalEntry {
            word: self.word.into(),
            frequency: self.frequency,
            possibly_offensive: self.possibly_offensive,
            not_a_word: self.not_a_word,
            shortcuts: self.shortcuts.iter().map(|(s, p)| (s.into(), p)).collect(),
        }
    }
    pub fn from_owned(entry: &'a LexicalEntry) -> Self {
        Self {
            word: &entry.word,
            frequency: entry.frequency,
            possibly_offensive: entry.possibly_offensive,
            not_a_word: entry.not_a_word,
            shortcuts: crate::packed::Shortcuts::Owned(&entry.shortcuts),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictionaryError {
    Truncated,
    BadMagic(u32),
    UnsupportedVersion(u16),
    InvalidCodePoint(u32),
    InvalidAddress(usize),
    InvalidUtf8,
}

impl fmt::Display for DictionaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid Latin dictionary: {self:?}")
    }
}

impl std::error::Error for DictionaryError {}

/// Fully decoded AOSP vocabulary with unigram and next-word indexes.
#[derive(Debug, Clone)]
pub struct LatinDictionary {
    fold: fn(&str) -> String,
    pub(crate) gesture: crate::gesture::GestureLexicon,
    entries: Vec<LexicalEntry>,
    pub(crate) spelling: crate::spelling::SpellingIndex,
    index: Option<ReadingIndex<usize>>,
    pub(crate) packed: Option<Arc<crate::packed::PackedDictionary>>,
    pub(crate) materialized: OnceLock<Vec<LexicalEntry>>,
    #[cfg(test)]
    by_length: OnceLock<HashMap<usize, Vec<usize>>>,
    next_words: HashMap<usize, Vec<(usize, u8)>>,
    pub(crate) continuations: std::collections::BTreeMap<(usize, usize), Vec<(usize, u8)>>,
    pub(crate) case_pairs: std::collections::BTreeMap<(usize, usize), String>,
}

#[derive(Debug)]
struct RawEntry {
    address: usize,
    entry: LexicalEntry,
    bigrams: Vec<(usize, u8)>,
}

impl LatinDictionary {
    pub fn from_aosp_v2(bytes: &[u8]) -> Result<Self, DictionaryError> {
        Self::from_aosp_with_supplement(bytes, Vec::new())
    }

    #[cfg(any(test, feature = "source-data"))]
    pub(crate) fn english_source() -> Result<Self, DictionaryError> {
        let mut dictionary = Self::from_aosp_with_supplement(
            include_bytes!("../../../data/latin/main_en.dict"),
            Self::compact_entries(include_bytes!("../../../data/latin/supplement_en.dict"))?,
        )?;
        dictionary.add_context(include_str!("../../../data/latin/english-context.tsv"));
        Ok(dictionary)
    }

    #[cfg(any(test, feature = "source-data"))]
    fn add_context(&mut self, table: &str) {
        // Resolve folded histories exactly as the runtime does. Prefer the
        // highest-frequency valid surface form for each continuation.
        for line in table.lines() {
            let (phrase, count) = line.split_once('\t').expect("context count");
            let (history, word) = phrase.rsplit_once(' ').expect("context word");
            let Some(target) = self
                .entry_indices(word)
                .filter(|&i| !self.entry(i).not_a_word)
                .max_by_key(|&i| self.entry(i).frequency)
            else {
                continue;
            };
            let n = count.parse::<u32>().expect("positive count");
            let weight = ((1. + n as f64).log2() * 16.).round() as u8;
            let row = if let Some((left, right)) = history.split_once(' ') {
                let (Some(a), Some(b)) = (self.entry_index(left), self.entry_index(right)) else {
                    continue;
                };
                self.continuations.entry((a, b)).or_default()
            } else {
                let Some(id) = self.entry_index(history) else {
                    continue;
                };
                if word.chars().any(char::is_uppercase) {
                    let second = self.entry_index(word).expect("word resolved above");
                    self.case_pairs.insert((id, second), phrase.into());
                }
                self.next_words.entry(id).or_default()
            };
            row.push((target, weight));
        }
        for row in self
            .next_words
            .values_mut()
            .chain(self.continuations.values_mut())
        {
            row.sort_by_key(|&(id, weight)| {
                std::cmp::Reverse((weight, self.entries[id].frequency))
            });
        }
    }

    fn from_aosp_with_supplement(
        bytes: &[u8],
        supplement: Vec<LexicalEntry>,
    ) -> Result<Self, DictionaryError> {
        let mut cursor = Cursor::new(bytes);
        let magic = cursor.u32()?;
        if magic != MAGIC {
            return Err(DictionaryError::BadMagic(magic));
        }
        let version = cursor.u16()?;
        if version < 202 {
            return Err(DictionaryError::UnsupportedVersion(version));
        }
        cursor.u16()?; // option flags
        let body = cursor.u32()? as usize;
        if body < 12 || body >= bytes.len() {
            return Err(DictionaryError::InvalidAddress(body));
        }

        // Header strings always use raw Unicode. The optional table remaps
        // body bytes 0x20..0xff to frequent characters (not Latin-1). In
        // particular, AOSP's Russian dictionary stores Cyrillic this way.
        let mut header = Cursor::new(&bytes[..body]);
        header.position = 12;
        let mut codepoints = Vec::new();
        while header.position() < body {
            let key = header.string()?;
            let value = header.string()?;
            if key == "codePointTable" {
                codepoints = value.chars().collect();
            }
        }

        let mut raw = Vec::new();
        let mut visiting = HashSet::new();
        parse_array(
            bytes,
            body,
            String::new(),
            &codepoints,
            &mut visiting,
            &mut raw,
        )?;
        let address_to_index: HashMap<_, _> = raw
            .iter()
            .enumerate()
            .map(|(index, value)| (value.address, index))
            .collect();
        let mut next_words = HashMap::new();
        for (source, value) in raw.iter().enumerate() {
            let mut links: Vec<_> = value
                .bigrams
                .iter()
                .filter_map(|(address, probability)| {
                    address_to_index
                        .get(address)
                        .map(|target| (*target, *probability))
                })
                .collect();
            links.sort_by_key(|(_, probability)| std::cmp::Reverse(*probability));
            if !links.is_empty() {
                next_words.insert(source, links);
            }
        }

        // Keep the original IDs, frequencies, flags and shortcut triggers.
        // Append only new folded identities before building any indexes.
        let mut entries: Vec<_> = raw.into_iter().map(|value| value.entry).collect();
        if !supplement.is_empty() {
            let mut known: HashSet<_> = entries.iter().map(|e| fold_case(&e.word)).collect();
            entries.extend(
                supplement
                    .into_iter()
                    .filter(|e| known.insert(fold_case(&e.word))),
            );
        }
        let index = ReadingIndex::new(
            entries
                .iter()
                .enumerate()
                .map(|(index, entry)| (fold_case(&entry.word), index)),
        );
        #[cfg(test)]
        let mut by_length: HashMap<usize, Vec<usize>> = HashMap::new();
        #[cfg(test)]
        for (index, entry) in entries.iter().enumerate() {
            by_length
                .entry(entry.word.chars().count())
                .or_default()
                .push(index);
        }
        Ok(Self {
            fold: fold_case,
            spelling: crate::spelling::SpellingIndex::new(&entries),
            gesture: crate::gesture::GestureLexicon::new(&entries),
            entries,
            index: Some(index),
            packed: None,
            materialized: OnceLock::new(),
            #[cfg(test)]
            by_length: OnceLock::from(by_length),
            next_words,
            continuations: Default::default(),
            case_pairs: Default::default(),
        })
    }

    /// Read our lossless compact representation of pinned AOSP combined sources.
    /// Parsing happens once per selected locale, never on a key event.
    pub fn from_compact(bytes: &[u8]) -> Result<Self, DictionaryError> {
        Self::from_compact_for_language(bytes, "")
    }
    pub fn from_compact_for_language(
        bytes: &[u8],
        language: &str,
    ) -> Result<Self, DictionaryError> {
        let fold: fn(&str) -> String = if language == "tr" {
            fold_turkish
        } else {
            fold_case
        };
        let entries = Self::compact_entries(bytes)?;
        let index = ReadingIndex::new(entries.iter().enumerate().map(|(i, e)| (fold(&e.word), i)));
        #[cfg(test)]
        let mut by_length = HashMap::<usize, Vec<usize>>::new();
        #[cfg(test)]
        for (i, entry) in entries.iter().enumerate() {
            by_length
                .entry(entry.word.chars().count())
                .or_default()
                .push(i);
        }
        Ok(Self {
            fold,
            spelling: crate::spelling::SpellingIndex::with_fold(&entries, fold),
            gesture: crate::gesture::GestureLexicon::new(&entries),
            entries,
            index: Some(index),
            packed: None,
            materialized: OnceLock::new(),
            #[cfg(test)]
            by_length: OnceLock::from(by_length),
            next_words: HashMap::new(),
            continuations: Default::default(),
            case_pairs: Default::default(),
        })
    }

    fn compact_entries(bytes: &[u8]) -> Result<Vec<LexicalEntry>, DictionaryError> {
        if bytes.get(..8) != Some(b"FUMOLX02") {
            return Err(DictionaryError::BadMagic(0));
        }
        let mut cursor = Cursor::new(bytes);
        cursor.position = 8;
        let count = cursor.u32()? as usize;
        // Each record needs at least a length, frequency, flags and one scalar.
        if count > bytes.len().saturating_sub(12) / 5 {
            return Err(DictionaryError::Truncated);
        }
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let length = cursor.u16()? as usize;
            let frequency = cursor.u8()?;
            let flags = cursor.u8()?;
            let end = cursor
                .position
                .checked_add(length)
                .ok_or(DictionaryError::Truncated)?;
            let word = std::str::from_utf8(
                bytes
                    .get(cursor.position..end)
                    .ok_or(DictionaryError::Truncated)?,
            )
            .map_err(|_| DictionaryError::InvalidUtf8)?
            .to_owned();
            if word.is_empty() || word.chars().count() > MAX_WORD_CODEPOINTS {
                return Err(DictionaryError::InvalidAddress(cursor.position));
            }
            cursor.position = end;
            let shortcut_count = cursor.u16()? as usize;
            let mut shortcuts = Vec::with_capacity(shortcut_count.min(32));
            for _ in 0..shortcut_count {
                let length = cursor.u16()? as usize;
                let frequency = cursor.u8()?;
                let end = cursor
                    .position
                    .checked_add(length)
                    .ok_or(DictionaryError::Truncated)?;
                let text = std::str::from_utf8(
                    bytes
                        .get(cursor.position..end)
                        .ok_or(DictionaryError::Truncated)?,
                )
                .map_err(|_| DictionaryError::InvalidUtf8)?
                .to_owned();
                cursor.position = end;
                shortcuts.push((text, frequency));
            }
            entries.push(LexicalEntry {
                word,
                frequency,
                possibly_offensive: flags & 1 != 0,
                not_a_word: flags & 2 != 0,
                shortcuts,
            });
        }
        if cursor.position != bytes.len() {
            return Err(DictionaryError::InvalidAddress(cursor.position));
        }
        Ok(entries)
    }

    /// Build a phonetic vocabulary using the same geometry decoder as Latin.
    pub fn from_words(words: impl IntoIterator<Item = (String, u32)>) -> Self {
        Self::from_sequences(words, false)
    }
    /// Language code sequences may use alphabetic Unicode keys (for example
    /// Korean compatibility jamo). This does not relax legacy Latin eligibility.
    pub fn from_key_sequences(words: impl IntoIterator<Item = (String, u32)>) -> Self {
        Self::from_sequences(words, true)
    }
    fn from_sequences(words: impl IntoIterator<Item = (String, u32)>, unicode: bool) -> Self {
        let mut combined = std::collections::BTreeMap::<String, u32>::new();
        for (word, weight) in words {
            if word.chars().count() > 48
                || word.chars().count() < 2
                || !word.chars().all(|c| {
                    (if unicode {
                        ime_core::is_lexical_character(c)
                    } else {
                        c.is_ascii_alphabetic()
                    }) || c == '\''
                })
            {
                continue;
            }
            let value = combined
                .entry(if unicode {
                    word.to_lowercase()
                } else {
                    word.to_ascii_lowercase()
                })
                .or_default();
            *value = value.saturating_add(weight);
        }
        let max = combined.values().copied().max().unwrap_or(1) as f32;
        let entries: Vec<_> = combined
            .into_iter()
            .map(|(word, weight)| LexicalEntry {
                word,
                frequency: ((1. + weight as f32).ln() / (1. + max).ln() * 255.) as u8,
                possibly_offensive: false,
                not_a_word: false,
                shortcuts: vec![],
            })
            .collect();
        let index = ReadingIndex::new(entries.iter().enumerate().map(|(i, e)| (e.word.clone(), i)));
        #[cfg(test)]
        let mut by_length = HashMap::<usize, Vec<usize>>::new();
        #[cfg(test)]
        for (i, entry) in entries.iter().enumerate() {
            by_length.entry(entry.word.len()).or_default().push(i);
        }
        Self {
            fold: fold_case,
            spelling: crate::spelling::SpellingIndex::new(&entries),
            gesture: crate::gesture::GestureLexicon::new(&entries),
            entries,
            index: Some(index),
            packed: None,
            materialized: OnceLock::new(),
            #[cfg(test)]
            by_length: OnceLock::from(by_length),
            next_words: HashMap::new(),
            continuations: Default::default(),
            case_pairs: Default::default(),
        }
    }

    /// Borrow trusted, compiler-validated static vocabulary/index tables. No
    /// source corpus is decoded or indexed. Invalid compiled assets panic;
    /// callers importing arbitrary dictionaries should use the checked readers.
    pub fn from_static_compiled(bytes: &'static [u8]) -> Self {
        Self::from_packed(bytes, "")
    }

    pub(crate) fn from_packed(bytes: &'static [u8], language: &str) -> Self {
        let data = Arc::new(crate::packed::PackedDictionary::new(bytes));
        Self {
            fold: if language == "tr" {
                fold_turkish
            } else {
                fold_case
            },
            entries: Vec::new(),
            index: None,
            spelling: crate::spelling::SpellingIndex::packed(data.clone()),
            gesture: crate::gesture::GestureLexicon::packed(data.clone()),
            packed: Some(data),
            materialized: OnceLock::new(),
            #[cfg(test)]
            by_length: OnceLock::new(),
            next_words: HashMap::new(),
            continuations: Default::default(),
            case_pairs: Default::default(),
        }
    }
    /// Explicit whole-vocabulary compatibility API. Native typing uses borrowed
    /// views and never materializes this collection for bundled dictionaries.
    pub fn entries(&self) -> &[LexicalEntry] {
        if self.packed.is_none() {
            &self.entries
        } else {
            self.materialized
                .get_or_init(|| self.iter_views().map(EntryView::owned).collect())
        }
    }
    pub fn contains(&self, word: &str) -> bool {
        // The source also indexes misspellings as triggers for replacements.
        // A folded spelling may have multiple case variants.
        self.entry_indices(word)
            .any(|id| !self.entry(id).not_a_word)
    }
    pub fn get(&self, word: &str) -> Option<&LexicalEntry> {
        self.entry_index(word).map(|id| &self.entries()[id])
    }
    pub(crate) fn get_view(&self, word: &str) -> Option<EntryView<'_>> {
        self.entry_index(word).map(|id| self.entry(id))
    }
    pub(crate) fn entry_index(&self, word: &str) -> Option<usize> {
        self.entry_indices(word).next()
    }
    pub(crate) fn entry_indices(&self, word: &str) -> crate::packed::Ids<'_> {
        use crate::packed::Ids;
        let word = (self.fold)(word);
        match &self.packed {
            Some(data) => data.lookup(&word),
            None => Ids::Owned(
                self.index
                    .as_ref()
                    .unwrap()
                    .get(&word)
                    .unwrap_or_default()
                    .iter(),
            ),
        }
    }
    pub(crate) fn entry(&self, id: usize) -> EntryView<'_> {
        match &self.packed {
            Some(data) => data.entry(id),
            None => EntryView::from_owned(&self.entries[id]),
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.packed
            .as_ref()
            .map_or(self.entries.len(), |data| data.count)
    }
    pub(crate) fn iter_views(&self) -> impl Iterator<Item = EntryView<'_>> {
        (0..self.len()).map(|id| self.entry(id))
    }
    pub(crate) fn vocabulary(&self) -> crate::packed::Vocabulary<'_> {
        match &self.packed {
            Some(data) => crate::packed::Vocabulary::Packed(data),
            None => crate::packed::Vocabulary::Owned(&self.entries),
        }
    }
    #[cfg(test)]
    pub(crate) fn prefix_indices(&self, prefix: &str) -> Vec<usize> {
        let prefix = (self.fold)(prefix);
        if let Some(data) = &self.packed {
            use fst::{Automaton, IntoStreamer, Streamer};
            let mut stream = data
                .words
                .search(fst::automaton::Str::new(&prefix).starts_with())
                .into_stream();
            let mut ids = Vec::new();
            while let Some((_, value)) = stream.next() {
                ids.extend(data.group(value));
            }
            ids
        } else {
            self.index
                .as_ref()
                .unwrap()
                .prefix(&prefix)
                .flat_map(|(_, ids)| ids.iter().copied())
                .collect()
        }
    }
    #[cfg(test)]
    pub(crate) fn length_indices(&self, length: usize) -> Box<dyn Iterator<Item = usize> + '_> {
        // Oracle-only scratch index. Production packed spelling reads the
        // precompiled per-entry lengths and never builds this collection.
        let by_length = self.by_length.get_or_init(|| {
            let mut groups = HashMap::<usize, Vec<usize>>::new();
            for id in 0..self.len() {
                let len = self.packed.as_ref().map_or_else(
                    || self.entry(id).word.chars().count(),
                    |data| data.length(id),
                );
                groups.entry(len).or_default().push(id);
            }
            groups
        });
        let low = length.saturating_sub(2);
        Box::new(
            (low..=length + 2)
                .flat_map(move |len| by_length.get(&len).into_iter().flatten().copied()),
        )
    }
    pub(crate) fn pair_spelling(&self, left: &str, right: &str) -> Option<&str> {
        let pair = (self.entry_index(left)?, self.entry_index(right)?);
        match &self.packed {
            Some(data) => data.pair_spelling(pair),
            None => self.case_pairs.get(&pair).map(String::as_str),
        }
    }
    pub(crate) fn next_after_pair(
        &self,
        first: usize,
        second: usize,
    ) -> crate::packed::Bigrams<'_> {
        match &self.packed {
            Some(data) => data.next_pair(first, second),
            None => crate::packed::Bigrams::Owned(
                self.continuations
                    .get(&(first, second))
                    .map(Vec::as_slice)
                    .unwrap_or_default()
                    .iter(),
            ),
        }
    }
    pub(crate) fn next_indices(&self, id: usize) -> crate::packed::Bigrams<'_> {
        match &self.packed {
            Some(data) => data.next(id),
            None => crate::packed::Bigrams::Owned(
                self.next_words
                    .get(&id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                    .iter(),
            ),
        }
    }
}

fn parse_array(
    bytes: &[u8],
    address: usize,
    prefix: String,
    codepoints: &[char],
    visiting: &mut HashSet<usize>,
    out: &mut Vec<RawEntry>,
) -> Result<(), DictionaryError> {
    if !visiting.insert(address) {
        return Ok(());
    }
    let mut cursor = Cursor::at(bytes, address, codepoints)?;
    let count = cursor.node_count()?;
    let mut children = Vec::new();
    for _ in 0..count {
        let node_address = cursor.position();
        let flags = cursor.u8()?;
        let chars = if flags & 0x20 != 0 {
            cursor.string()?
        } else {
            cursor.character()?.to_string()
        };
        let terminal = flags & 0x10 != 0;
        let frequency = if terminal { cursor.u8()? } else { 0 };
        let address_size = match flags & 0xC0 {
            0x40 => 1,
            0x80 => 2,
            0xC0 => 3,
            _ => 0,
        };
        let child_address = if address_size == 0 {
            None
        } else {
            let base = cursor.position();
            Some(base + cursor.uint(address_size)?)
        };
        let shortcuts = if flags & 0x08 != 0 {
            cursor.shortcuts()?
        } else {
            Vec::new()
        };
        let bigrams = if flags & 0x04 != 0 {
            cursor.bigrams()?
        } else {
            Vec::new()
        };
        let word = format!("{prefix}{chars}");
        if terminal && word.chars().count() <= MAX_WORD_CODEPOINTS {
            out.push(RawEntry {
                address: node_address,
                entry: LexicalEntry {
                    word: word.clone(),
                    frequency,
                    possibly_offensive: flags & 1 != 0,
                    not_a_word: flags & 2 != 0,
                    shortcuts,
                },
                bigrams,
            });
        }
        if let Some(child) = child_address {
            children.push((child, word));
        }
    }
    for (child, word) in children {
        parse_array(bytes, child, word, codepoints, visiting, out)?;
    }
    Ok(())
}

struct Cursor<'a> {
    bytes: &'a [u8],
    codepoints: &'a [char],
    position: usize,
}
impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            codepoints: &[],
            position: 0,
        }
    }
    fn at(
        bytes: &'a [u8],
        position: usize,
        codepoints: &'a [char],
    ) -> Result<Self, DictionaryError> {
        if position >= bytes.len() {
            Err(DictionaryError::InvalidAddress(position))
        } else {
            Ok(Self {
                bytes,
                codepoints,
                position,
            })
        }
    }
    fn position(&self) -> usize {
        self.position
    }
    fn u8(&mut self) -> Result<u8, DictionaryError> {
        let value = *self
            .bytes
            .get(self.position)
            .ok_or(DictionaryError::Truncated)?;
        self.position += 1;
        Ok(value)
    }
    fn u16(&mut self) -> Result<u16, DictionaryError> {
        Ok(((self.u8()? as u16) << 8) | self.u8()? as u16)
    }
    fn u24(&mut self) -> Result<usize, DictionaryError> {
        Ok(((self.u8()? as usize) << 16) | ((self.u8()? as usize) << 8) | self.u8()? as usize)
    }
    fn u32(&mut self) -> Result<u32, DictionaryError> {
        Ok(((self.u16()? as u32) << 16) | self.u16()? as u32)
    }
    fn uint(&mut self, size: usize) -> Result<usize, DictionaryError> {
        match size {
            1 => Ok(self.u8()? as usize),
            2 => Ok(self.u16()? as usize),
            3 => self.u24(),
            _ => Ok(0),
        }
    }
    fn node_count(&mut self) -> Result<usize, DictionaryError> {
        let first = self.u8()?;
        if first < 0x80 {
            Ok(first as usize)
        } else {
            Ok((((first & 0x7f) as usize) << 8) | self.u8()? as usize)
        }
    }
    fn character(&mut self) -> Result<char, DictionaryError> {
        let first = self.u8()?;
        if first == 0x1f {
            return Err(DictionaryError::InvalidCodePoint(first as u32));
        }
        let cp = if first < 0x20 {
            ((first as u32) << 16) | self.u16()? as u32
        } else if self.codepoints.is_empty() {
            first as u32
        } else {
            *self
                .codepoints
                .get(first as usize - 0x20)
                .ok_or(DictionaryError::InvalidCodePoint(first as u32))? as u32
        };
        char::from_u32(cp).ok_or(DictionaryError::InvalidCodePoint(cp))
    }
    fn string(&mut self) -> Result<String, DictionaryError> {
        let mut value = String::new();
        loop {
            let first = self.u8()?;
            if first == 0x1f {
                break;
            }
            let cp = if first < 0x20 {
                ((first as u32) << 16) | self.u16()? as u32
            } else if self.codepoints.is_empty() {
                first as u32
            } else {
                *self
                    .codepoints
                    .get(first as usize - 0x20)
                    .ok_or(DictionaryError::InvalidCodePoint(first as u32))? as u32
            };
            value.push(char::from_u32(cp).ok_or(DictionaryError::InvalidCodePoint(cp))?);
        }
        Ok(value)
    }
    fn raw_string(&mut self) -> Result<String, DictionaryError> {
        // Shortcut targets are stored independently of the trie codepoint map.
        let codepoints = std::mem::take(&mut self.codepoints);
        let value = self.string();
        self.codepoints = codepoints;
        value
    }
    fn shortcuts(&mut self) -> Result<Vec<(String, u8)>, DictionaryError> {
        let size = self.u16()? as usize;
        if size < 2 {
            return Err(DictionaryError::Truncated);
        }
        let end = self
            .position
            .checked_add(size - 2)
            .ok_or(DictionaryError::Truncated)?;
        if end > self.bytes.len() {
            return Err(DictionaryError::Truncated);
        }
        let mut result = Vec::new();
        while self.position < end {
            let flags = self.u8()?;
            result.push((self.raw_string()?, flags & 0x0f));
            if flags & 0x80 == 0 {
                break;
            }
        }
        self.position = end;
        Ok(result)
    }
    fn bigrams(&mut self) -> Result<Vec<(usize, u8)>, DictionaryError> {
        let mut result = Vec::new();
        loop {
            let flags = self.u8()?;
            let base = self.position;
            let size = match flags & 0x30 {
                0x10 => 1,
                0x20 => 2,
                0x30 => 3,
                _ => 0,
            };
            let offset = self.uint(size)?;
            let target = if flags & 0x40 != 0 {
                base.checked_sub(offset)
                    .ok_or(DictionaryError::InvalidAddress(offset))?
            } else {
                base + offset
            };
            result.push((target, flags & 0x0f));
            if flags & 0x80 == 0 {
                break;
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compact_cyrillic_dictionary(character: u8) -> Vec<u8> {
        let mut bytes = vec![0x9b, 0xc1, 0x3a, 0xfe, 0, 202, 0, 0, 0, 0, 0, 0];
        bytes.extend(b"codePointTable\x1f");
        for ch in "привет".chars() {
            let c = ch as u32;
            bytes.extend([(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        }
        bytes.push(0x1f);
        let header = bytes.len() as u32;
        bytes[8..12].copy_from_slice(&header.to_be_bytes());
        bytes.extend([1, 0x38, character, 0x21, 0x22, 0x23, 0x24, 0x25, 0x1f, 200]);
        // A raw ASCII shortcut with no following shortcut flag.
        bytes.extend([0, 9, 3]);
        bytes.extend(b"hello\x1f");
        bytes
    }
    #[test]
    fn compact_utf8_flags_frequency_and_whitelist_shortcuts_are_validated() {
        let mut bytes = b"FUMOLX02".to_vec();
        bytes.extend(1_u32.to_be_bytes());
        bytes.extend([0, 4, 201, 3]);
        bytes.extend(b"cafe");
        bytes.extend(1_u16.to_be_bytes());
        bytes.extend([0, 5, 15]);
        bytes.extend("café".as_bytes());
        let dictionary = LatinDictionary::from_compact(&bytes).unwrap();
        let entry = dictionary.get("CAFE").unwrap();
        assert_eq!(entry.frequency, 201);
        assert!(entry.possibly_offensive && entry.not_a_word);
        assert_eq!(entry.shortcuts, [("café".into(), 15)]);
        let mut truncated = bytes.clone();
        truncated.pop();
        assert!(matches!(
            LatinDictionary::from_compact(&truncated),
            Err(DictionaryError::Truncated)
        ));
        let mut invalid = bytes.clone();
        invalid[16] = 0xff;
        assert!(matches!(
            LatinDictionary::from_compact(&invalid),
            Err(DictionaryError::InvalidUtf8)
        ));
        let mut trailing = bytes;
        trailing.push(0);
        assert!(matches!(
            LatinDictionary::from_compact(&trailing),
            Err(DictionaryError::InvalidAddress(_))
        ));
    }

    #[test]
    fn restores_header_mapped_characters_and_keeps_shortcuts_raw() {
        let dictionary = LatinDictionary::from_aosp_v2(&compact_cyrillic_dictionary(0x20)).unwrap();
        assert!(dictionary.contains("привет"));
        assert_eq!(dictionary.entries()[0].shortcuts, vec![("hello".into(), 3)]);
        assert_eq!(
            LatinDictionary::from_aosp_v2(&compact_cyrillic_dictionary(0xff)).unwrap_err(),
            DictionaryError::InvalidCodePoint(0xff)
        );
    }

    #[test]
    fn packed_english_preserves_all_entry_fields_scores_and_gesture_order_without_materializing() {
        let source = LatinDictionary::english_source().unwrap();
        let packed =
            LatinDictionary::from_packed(ime_data::bytes!("latin-dictionaries/en.bin"), "en");
        assert_eq!(source.len(), packed.len());
        for id in 0..source.len() {
            assert_eq!(
                packed.entry(id).owned(),
                source.entry(id).owned(),
                "record {id}"
            );
            assert_eq!(
                packed.next_indices(id).collect::<Vec<_>>(),
                source.next_indices(id).collect::<Vec<_>>()
            );
        }
        assert!(!source.continuations.is_empty());
        assert!(!source.case_pairs.is_empty());
        for (&(first, second), spelling) in &source.case_pairs {
            let (a, b) = spelling.split_once(' ').unwrap();
            assert_eq!(packed.entry_index(a), Some(first));
            assert_eq!(packed.entry_index(b), Some(second));
            assert_eq!(packed.pair_spelling(a, b), Some(spelling.as_str()));
        }
        for (&(first, second), links) in &source.continuations {
            assert_eq!(
                &packed.next_after_pair(first, second).collect::<Vec<_>>(),
                links
            );
        }
        let geometry = crate::KeyboardGeometry::qwerty();
        for query in [
            "a", "th", "keyboarf", "it's", "its", "keyboard", "qwerty", "whats", "weather", "i",
            "THE", "niño",
        ] {
            let query = fold_case(query);
            let input = vec![(-1, -1); query.chars().count()];
            assert_eq!(
                packed.spelling.search(&query, &input, &geometry),
                source.spelling.search(&query, &input, &geometry),
                "weighted search {query}"
            );
        }
        for word in ["hello", "keyboard", "it's", "tomorrow"] {
            let strokes: Vec<_> = word
                .chars()
                .enumerate()
                .map(|(i, c)| {
                    let key = geometry.keys.iter().find(|k| k.key.to_char() == Some(c));
                    let (x, y) =
                        key.map_or((0., 0.), |k| (k.x + k.width / 2., k.y + k.height / 2.));
                    ime_core::SwipeStroke {
                        id: i as u64 % 2,
                        points: vec![ime_core::SwipePoint {
                            x,
                            y,
                            time: 100 + i as u64 * 30,
                        }],
                        text: c.to_string(),
                        sliding: false,
                        finished: true,
                    }
                })
                .collect();
            let request = crate::gesture::GestureRequest {
                strokes: &strokes,
                prefix: "",
                geometry: &geometry,
                block_offensive: true,
                limit: 16,
                mode: crate::gesture::GestureMode::Interleaved,
                locale: &icu_locale_core::locale!("en-US"),
            };
            assert_eq!(
                packed
                    .gesture
                    .decode_geometric(request, packed.vocabulary()),
                source
                    .gesture
                    .decode_geometric(request, source.vocabulary()),
                "gesture {word}"
            );
        }
        assert!(
            packed.materialized.get().is_none(),
            "Internal queries must never allocate a whole-vocabulary LexicalEntry collection"
        );
    }

    #[test]
    #[cfg(feature = "source-data")]
    fn packed_custom_source_keeps_codepoint_tables_shortcuts_flags_and_contextual_bigrams() {
        let mut bytes = vec![0x9b, 0xc1, 0x3a, 0xfe, 0, 202, 0, 0, 0, 0, 0, 12, 3, 0x3c];
        bytes.extend(b"hello\x1f");
        bytes.push(220);
        bytes.extend([0, 12, 15]);
        bytes.extend(b"hi there\x1f");
        bytes.push(0x1a);
        let offset = bytes.len();
        bytes.push(0);
        let world = bytes.len();
        bytes.push(0x30);
        bytes.extend(b"world\x1f");
        bytes.push(210);
        bytes.push(0x33);
        bytes.extend(b"taboo\x1f");
        bytes.push(100);
        bytes[offset] = (world - offset) as u8;
        let source = LatinDictionary::from_aosp_v2(&bytes).unwrap();
        assert_eq!(source.next_indices(0).collect::<Vec<_>>(), [(1, 10)]);
        let packed_bytes = crate::packed_compile::compile_dictionary(&source);
        let packed = LatinDictionary::from_packed(Box::leak(packed_bytes.into_boxed_slice()), "en");
        for id in 0..3 {
            assert_eq!(source.entry(id).owned(), packed.entry(id).owned());
            assert_eq!(
                source.next_indices(id).collect::<Vec<_>>(),
                packed.next_indices(id).collect::<Vec<_>>()
            );
        }
        let locale = "en-US".parse().unwrap();
        let mut a = crate::LatinEngine::with_dictionary(Arc::new(source), &locale, None, true);
        let mut b = crate::LatinEngine::with_dictionary(Arc::new(packed), &locale, None, true);
        use ime_session::Engine;
        let session = ime_core::Session {
            locale,
            surrounding_before: "hello ".into(),
            private_mode: true,
            ..Default::default()
        };
        let a = a.start(session.clone());
        let b = b.start(session);
        assert_eq!(
            a.candidates.iter().map(|c| &c.text).collect::<Vec<_>>(),
            b.candidates.iter().map(|c| &c.text).collect::<Vec<_>>()
        );
        assert!(b.candidates.iter().any(|c| c.text == "world"));
        let source = LatinDictionary::from_aosp_v2(&compact_cyrillic_dictionary(0x20)).unwrap();
        let packed_bytes = crate::packed_compile::compile_dictionary(&source);
        let packed = LatinDictionary::from_packed(Box::leak(packed_bytes.into_boxed_slice()), "ru");
        assert_eq!(source.entries(), packed.entries());
        assert!(packed.contains("ПРИВЕТ"));
    }

    #[test]
    fn decodes_complete_english_dictionary() {
        let bytes = include_bytes!("../../../data/latin/main_en.dict");
        let dictionary = LatinDictionary::from_aosp_v2(bytes).unwrap();
        assert!(
            dictionary.entries().len() > 40_000,
            "decoded only {} words",
            dictionary.entries().len()
        );
        for word in ["keyboard", "beautiful", "weather", "tomorrow", "android"] {
            assert!(dictionary.contains(word), "missing {word}");
        }
        // AOSP's bundled English v202 file contains only unigrams. Other compatible v202
        // dictionaries may include bigram attributes, which the same decoder accepts.
    }

    #[test]
    fn decodes_every_bundled_locale() {
        let dictionaries: &[&[u8]] = &[
            include_bytes!("../../../data/latin/main_de.dict"),
            include_bytes!("../../../data/latin/main_en.dict"),
            include_bytes!("../../../data/latin/main_es.dict"),
            include_bytes!("../../../data/latin/main_fr.dict"),
            include_bytes!("../../../data/latin/main_it.dict"),
            include_bytes!("../../../data/latin/main_pt_br.dict"),
            include_bytes!("../../../data/latin/main_ru.dict"),
        ];
        for bytes in dictionaries {
            let dictionary = LatinDictionary::from_aosp_v2(bytes).unwrap();
            assert!(dictionary.entries().len() > 20_000);
        }
    }
}

#[cfg(test)]
mod unicode_code_sequence_tests {
    use super::*;
    #[test]
    fn jamo_vocabularies_are_real_without_relaxing_legacy_ascii_reader() {
        let words = vec![
            ("ㅎㅏㄴㄱㅡㄹ".to_string(), 100),
            ("ㄱㅏ".to_string(), 10),
            ("bad code".to_string(), 10),
            ("123".to_string(), 10),
        ];
        let latin = LatinDictionary::from_words(words.clone());
        assert!(latin.entries().is_empty());
        let keys = LatinDictionary::from_key_sequences(words);
        assert_eq!(keys.entries().len(), 2);
        assert!(keys.contains("ㅎㅏㄴㄱㅡㄹ"));
        assert!(keys.contains("ㄱㅏ"));
    }
}
