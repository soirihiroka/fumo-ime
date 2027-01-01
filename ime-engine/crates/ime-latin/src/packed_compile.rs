//! Offline-only Latin compiler. The source reader supplies every legacy entry,
//! folding decision, gesture node ID, shortcut and contextual bigram unchanged.
use crate::{dictionary::LatinDictionary, engine::source_bundled_dictionary};
use ime_core::Locale;
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap},
};
const SECTIONS: usize = 14;
const HEADER: usize = 16 + SECTIONS * 16;
#[derive(Default)]
struct Strings {
    bytes: Vec<u8>,
    offsets: HashMap<String, u32>,
}
impl Strings {
    fn intern(&mut self, text: &str) -> u32 {
        if let Some(offset) = self.offsets.get(text) {
            return *offset;
        }
        let offset = u32::try_from(self.bytes.len()).expect("Latin UTF-8 pool exceeds4GiB");
        self.bytes.extend_from_slice(text.as_bytes());
        self.offsets.insert(text.to_owned(), offset);
        offset
    }
}
#[derive(Default)]
struct Groups {
    bytes: Vec<u8>,
    offsets: HashMap<Vec<usize>, u64>,
}
impl Groups {
    fn encode(&mut self, ids: &[usize]) -> u64 {
        if ids.len() == 1 {
            return (ids[0] as u64) << 1;
        }
        if let Some(offset) = self.offsets.get(ids) {
            return *offset;
        }
        let offset = ((self.bytes.len() as u64) << 1) | 1;
        push32(&mut self.bytes, ids.len());
        for &id in ids {
            push32(&mut self.bytes, id);
        }
        self.offsets.insert(ids.to_vec(), offset);
        offset
    }
}
fn push32(bytes: &mut Vec<u8>, value: usize) {
    bytes.extend_from_slice(
        &u32::try_from(value)
            .expect("Latin index exceedsu32")
            .to_le_bytes(),
    );
}
fn map<K: AsRef<[u8]>>(pairs: impl IntoIterator<Item = (K, u64)>) -> Vec<u8> {
    fst::Map::from_iter(pairs)
        .expect("ordered unique Latin FST keys")
        .into_fst()
        .into_inner()
}
fn gesture_prefixes(
    dictionary: &LatinDictionary,
    node: usize,
    prefix: &mut String,
    builder: &mut fst::MapBuilder<Vec<u8>>,
) {
    builder
        .insert(prefix.as_bytes(), node as u64)
        .expect("ordered gesture prefixes");
    let source = dictionary.gesture.source_edges(node);
    let edges: Cow<'_, [(char, usize)]> = if source.windows(2).all(|pair| pair[0].0 < pair[1].0) {
        Cow::Borrowed(source)
    } else {
        let mut edges = source.to_vec();
        edges.sort_by_key(|edge| edge.0);
        Cow::Owned(edges)
    };
    for &(character, child) in edges.iter() {
        let length = prefix.len();
        prefix.push(character);
        gesture_prefixes(dictionary, child, prefix, builder);
        prefix.truncate(length);
    }
}
/// Complete immutable representation of a selected source vocabulary. This is
/// exported only with source-data; Android product builds never enable it.
pub fn compile_packed_dictionary(locale: &Locale) -> Vec<u8> {
    let dictionary =
        source_bundled_dictionary(locale).expect("valid pinned Latin source dictionary");
    compile_dictionary_with_label(&dictionary, &locale.to_string())
}

pub(crate) fn compile_dictionary(dictionary: &LatinDictionary) -> Vec<u8> {
    compile_dictionary_with_label(dictionary, "custom")
}

fn write_context_row(data: &mut Vec<u8>, links: &[(usize, u8)], count: usize) {
    push32(data, links.len());
    for &(target, weight) in links {
        assert!(target < count);
        push32(data, target);
        data.push(weight);
    }
}

fn compile_dictionary_with_label(dictionary: &LatinDictionary, locale: &str) -> Vec<u8> {
    let entries = dictionary.entries();
    let mut strings = Strings::default();
    let mut groups = Groups::default();
    let mut sections: [Vec<u8>; SECTIONS] = std::array::from_fn(|_| Vec::new());
    let mut folded = BTreeMap::<String, Vec<usize>>::new();
    let mut case_variants = BTreeMap::<String, Vec<usize>>::new();
    let mut completion_prefixes = BTreeMap::<String, Vec<usize>>::new();
    let mut generic_lower = Vec::with_capacity(entries.len());
    let mut folded_lengths = Vec::with_capacity(entries.len());
    let mut contractions = BTreeMap::<String, Vec<usize>>::new();
    let mut max_extra = 0;
    let mut offensive = 0;
    let mut not_word = 0;
    let mut shortcut_count = 0;
    let mut shortcut_keys = Vec::new();
    let mut bigram_keys = Vec::new();
    let mut bigram_count = 0;
    let mut trigram_count = 0;
    for (id, entry) in entries.iter().enumerate() {
        let word = entry.word.as_str();
        let lower = dictionary.spelling.folded(id);
        let original_len = u8::try_from(word.len()).unwrap_or_else(|_| {
            panic!("{locale}: source word too long for packed UTF-8 length: {word:?}")
        });
        let folded_len = u8::try_from(lower.len()).unwrap_or_else(|_| {
            panic!("{locale}: folded word too long for packed UTF-8 length: {lower:?}")
        });
        let characters = word.chars().count();
        let char_len = u8::try_from(characters).expect("source word scalar limit");
        let folded_characters = lower.chars().count();
        max_extra = max_extra.max(folded_characters.saturating_sub(characters));
        folded_lengths.push(folded_characters);
        let generic = word.to_lowercase();
        case_variants.entry(generic.clone()).or_default().push(id);
        generic_lower.push(generic);
        // Count raw completions before filtering not-word entries. Every
        // unindexed prefix must have at most 128 source candidates; even an
        // all-invalid heavy prefix needs an explicitly empty frontier.
        for (at, character) in lower.char_indices() {
            completion_prefixes
                .entry(lower[..at + character.len_utf8()].to_owned())
                .or_default()
                .push(id);
        }
        sections[1].extend_from_slice(&strings.intern(word).to_le_bytes());
        sections[1].extend_from_slice(&strings.intern(lower).to_le_bytes());
        let flags = u8::from(entry.possibly_offensive) | (u8::from(entry.not_a_word) << 1);
        sections[1].extend_from_slice(&[
            original_len,
            folded_len,
            char_len,
            entry.frequency,
            flags,
        ]);
        offensive += usize::from(entry.possibly_offensive);
        not_word += usize::from(entry.not_a_word);
        folded.entry(lower.to_owned()).or_default().push(id);
        if lower.contains(['\'', '’']) {
            contractions
                .entry(lower.chars().filter(|c| !matches!(c, '\'' | '’')).collect())
                .or_default()
                .push(id);
        }
        if !entry.shortcuts.is_empty() {
            shortcut_keys.push((
                (id as u32).to_be_bytes().to_vec(),
                sections[11].len() as u64,
            ));
            push32(&mut sections[11], entry.shortcuts.len());
            for (text, weight) in &entry.shortcuts {
                sections[11].extend_from_slice(&strings.intern(text).to_le_bytes());
                sections[11].extend_from_slice(
                    &u16::try_from(text.len())
                        .expect("source shortcut UTF-8 length")
                        .to_le_bytes(),
                );
                sections[11].push(*weight);
                shortcut_count += 1;
            }
        }
        let next: Vec<_> = dictionary.next_indices(id).collect();
        if !next.is_empty() {
            bigram_keys.push((
                (id as u32).to_be_bytes().to_vec(),
                sections[13].len() as u64,
            ));
            write_context_row(&mut sections[13], &next, entries.len());
            bigram_count += next.len();
        }
    }
    // Four-byte keys remain readable by legacy readers. Two-word
    // histories use two consecutive big-endian IDs in the same FST.
    for (&(first, second), links) in &dictionary.continuations {
        let key = ((first as u64) << 32) | second as u64;
        bigram_keys.push((key.to_be_bytes().to_vec(), sections[13].len() as u64));
        write_context_row(&mut sections[13], links, entries.len());
        trigram_count += links.len();
    }
    for (&pair, spelling) in &dictionary.case_pairs {
        let offset = u64::from(strings.intern(spelling));
        let len = u32::try_from(spelling.len()).expect("pair spelling length");
        bigram_keys.push((
            crate::packed::case_key(pair).to_vec(),
            (offset << 32) | u64::from(len),
        ));
    }
    bigram_keys.sort_by(|a, b| a.0.cmp(&b.0));
    let folded_count = folded.len();
    let contraction_count = contractions.len();
    sections[2] = map(folded
        .into_iter()
        .map(|(word, ids)| (word, groups.encode(&ids))));
    sections[4] = map(contractions
        .into_iter()
        .map(|(word, ids)| (word, groups.encode(&ids))));
    let mut prefixes = fst::MapBuilder::memory();
    gesture_prefixes(dictionary, 0, &mut String::new(), &mut prefixes);
    sections[5] = prefixes.into_inner().expect("gesture prefix FST");
    let nodes = dictionary.gesture.source_node_count();
    let mut terminals = Vec::new();
    for node in 0..nodes {
        let ids = dictionary.gesture.source_words(node);
        if !ids.is_empty() {
            terminals.push(((node as u32).to_be_bytes(), groups.encode(ids)));
        }
    }
    let terminal_count = terminals.len();
    sections[6] = map(terminals);
    let mut initials = dictionary.gesture.source_initials();
    initials.sort_by_key(|(character, _)| *character);
    let initial_count = initials.len();
    let mut initial_keys = Vec::new();
    let mut endings = BTreeMap::<Vec<u8>, Vec<usize>>::new();
    for (initial, ids) in initials {
        initial_keys.push((initial.to_string().into_bytes(), groups.encode(ids)));
        // Use only the original gesture-eligible membership. Other dictionary
        // entries must never enter glide through this endpoint acceleration.
        for &id in ids {
            let word = &entries[id].word;
            let final_character = word.chars().next_back().map(crate::gesture::folded);
            let without_apostrophe = word
                .chars()
                .rev()
                .map(crate::gesture::folded)
                .find(|c| *c != '\'');
            let mut choices = vec![final_character, without_apostrophe];
            choices.sort_unstable();
            choices.dedup();
            for ending in choices.into_iter().flatten() {
                let mut key = vec![0xff; 5];
                key.push(1);
                key.extend_from_slice(initial.to_string().as_bytes());
                key.push(0);
                key.extend_from_slice(ending.to_string().as_bytes());
                endings.entry(key).or_default().push(id);
            }
        }
    }
    let endpoint_count = endings.len();
    initial_keys.push((vec![0xff; 5], 0));
    for (key, mut ids) in endings {
        ids.dedup();
        initial_keys.push((key, groups.encode(&ids)));
    }
    initial_keys.sort_by(|a, b| a.0.cmp(&b.0));
    sections[7] = map(initial_keys);
    for (section, block_offensive) in [(8, true), (9, false)] {
        let mut common: Vec<_> = (0..entries.len())
            .filter(|id| {
                !entries[*id].not_a_word && (!block_offensive || !entries[*id].possibly_offensive)
            })
            .collect();
        common.sort_by_key(|id| (std::cmp::Reverse(entries[*id].frequency), *id));
        for id in common.into_iter().take(64) {
            push32(&mut sections[section], id);
        }
    }
    completion_prefixes.retain(|prefix, ids| prefix.chars().count() <= 2 || ids.len() > 128);
    let completion_count = completion_prefixes.len();
    let case_count = case_variants.len();
    // Extension keys are lexically beyond every four-byte shortcut entry ID.
    // 00 stores all generic-case variants; 01 stores exact base-score frontiers.
    for (lower, ids) in case_variants {
        let mut key = vec![0xff; 5];
        key.push(0);
        key.extend_from_slice(lower.as_bytes());
        shortcut_keys.push((key, groups.encode(&ids)));
    }
    for (prefix, mut ids) in completion_prefixes {
        ids.retain(|id| !entries[*id].not_a_word);
        let prefix_chars = prefix.chars().count();
        let stripped_prefix: String = prefix
            .chars()
            .filter(|c| !matches!(c, '\'' | '’'))
            .collect();
        let score = |id: usize| {
            let lower = dictionary.spelling.folded(id);
            let contraction = lower.contains(['\'', '’'])
                && lower
                    .chars()
                    .filter(|c| !matches!(c, '\'' | '’'))
                    .eq(stripped_prefix.chars());
            let bonus = if contraction { 4.0_f32 } else { 2.2_f32 };
            bonus + entries[id].frequency as f32 / 80.0 - (folded_lengths[id] - prefix_chars) as f32
        };
        ids.sort_by(|a, b| {
            score(*b)
                .total_cmp(&score(*a))
                .then_with(|| entries[*a].word.len().cmp(&entries[*b].word.len()))
                .then_with(|| {
                    dictionary
                        .spelling
                        .folded(*a)
                        .cmp(dictionary.spelling.folded(*b))
                })
                .then(a.cmp(b))
        });
        let mut all = std::collections::HashSet::new();
        let mut safe = std::collections::HashSet::new();
        let mut selected = Vec::new();
        for id in ids {
            if all.len() < 128 && all.insert(generic_lower[id].as_str()) {
                selected.push(id);
            }
            if !entries[id].possibly_offensive
                && safe.len() < 128
                && safe.insert(generic_lower[id].as_str())
            {
                selected.push(id);
            }
            if all.len() == 128 && safe.len() == 128 {
                break;
            }
        }
        selected.sort_unstable();
        selected.dedup();
        let mut key = vec![0xff; 5];
        key.push(1);
        key.extend_from_slice(prefix.as_bytes());
        shortcut_keys.push((key, groups.encode(&selected)));
    }
    shortcut_keys.sort_by(|a, b| a.0.cmp(&b.0));
    sections[10] = map(shortcut_keys);
    sections[12] = map(bigram_keys);
    sections[0] = strings.bytes;
    sections[3] = groups.bytes;
    let mut bytes = vec![0; HEADER];
    bytes[..8].copy_from_slice(b"FUMOLT01");
    bytes[8..12].copy_from_slice(
        &u32::try_from(entries.len())
            .expect("Latin entry count")
            .to_le_bytes(),
    );
    bytes[12..16].copy_from_slice(&u32::try_from(max_extra).unwrap().to_le_bytes());
    for (i, section) in sections.iter().enumerate() {
        let at = 16 + i * 16;
        let offset = bytes.len() as u64;
        bytes[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        bytes[at + 8..at + 16].copy_from_slice(&(section.len() as u64).to_le_bytes());
        bytes.extend_from_slice(section);
    }
    println!(
        "LATIN_SOURCE\t{locale}\tentries={}\toffensive={offensive}\tnot_word={not_word}\tshortcuts={shortcut_count}\tbigrams={bigram_count}\ttrigrams={trigram_count}\tcase_pairs={}\tfolded_groups={folded_count}\tcontraction_groups={contraction_count}\tgesture_nodes={nodes}\tgesture_terminals={terminal_count}\tgesture_initials={initial_count}\tgesture_endpoint_groups={endpoint_count}\tmax_extra={max_extra}\tcompletion_prefixes={completion_count}\tcase_variant_groups={case_count}",
        entries.len(),
        dictionary.case_pairs.len()
    );
    bytes
}
