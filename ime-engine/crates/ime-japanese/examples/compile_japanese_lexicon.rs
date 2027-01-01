//! Compile borrowed lexical records, exact/romaji FSTs and ranked kana frontiers.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::PathBuf,
};
use wana_kana::ConvertJapanese;
const FRONTIER: usize = 64;
#[derive(Debug)]
struct Word {
    reading: String,
    text: String,
    roman: String,
    frequency: i32,
    left: u16,
    right: u16,
}
fn u32le(out: &mut Vec<u8>, value: usize) {
    out.extend(u32::try_from(value).unwrap().to_le_bytes());
}
fn index(groups: BTreeMap<String, Vec<usize>>) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut fst = fst::MapBuilder::memory();
    let mut table = Vec::new();
    let mut ids = Vec::new();
    for (i, (reading, words)) in groups.into_iter().enumerate() {
        fst.insert(reading, i as u64).unwrap();
        u32le(&mut table, ids.len() / 4);
        u32le(&mut table, words.len());
        for word in words {
            u32le(&mut ids, word);
        }
    }
    (fst.into_inner().unwrap(), table, ids)
}
fn main() {
    let root = PathBuf::from(std::env::args().nth(1).expect("data directory"));
    let output = PathBuf::from(std::env::args().nth(2).expect("output file"));
    let source = std::fs::read(root.join("japanese.msgpack")).unwrap();
    let records: Vec<(&str, &str, u8, i32, u16, u16)> = rmp_serde::from_slice(&source).unwrap();
    let mut words = Vec::new();
    let mut seen = HashSet::new();
    for (reading, text, _, frequency, left, right) in records {
        if seen.insert((reading, text, left, right)) {
            words.push(Word {
                reading: reading.into(),
                text: text.into(),
                roman: reading.to_romaji(),
                frequency,
                left,
                right,
            });
        }
    }
    let mut exact: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut roman: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut prefixes: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (id, w) in words.iter().enumerate() {
        exact.entry(w.reading.clone()).or_default().push(id);
        roman.entry(w.roman.clone()).or_default().push(id);
        for end in std::iter::once(0)
            .chain(w.reading.char_indices().skip(1).map(|(i, _)| i))
            .chain(std::iter::once(w.reading.len()))
        {
            prefixes
                .entry(w.reading[..end].into())
                .or_default()
                .push(id);
        }
    }
    for ids in exact.values_mut() {
        ids.sort_by_key(|id| std::cmp::Reverse(words[*id].frequency));
    }
    for ids in prefixes.values_mut() {
        ids.sort_by(|a, b| {
            words[*b]
                .frequency
                .cmp(&words[*a].frequency)
                .then(words[*a].reading.len().cmp(&words[*b].reading.len()))
                .then(words[*a].reading.cmp(&words[*b].reading))
                .then(a.cmp(b))
        });
        let mut texts = HashSet::new();
        ids.retain(|id| texts.insert(words[*id].text.as_str()));
        ids.truncate(FRONTIER);
    }
    let prefix_count = prefixes.len();
    let (ef, eg, ei) = index(exact);
    let (rf, rg, ri) = index(roman);
    let (pf, pg, pi) = index(prefixes);
    let mut strings = Vec::new();
    let mut pool = HashMap::<&str, (usize, usize)>::new();
    let mut entries = Vec::new();
    for word in &words {
        for text in [&word.reading, &word.text, &word.roman] {
            let (offset, len) = *pool.entry(text).or_insert_with(|| {
                let result = (strings.len(), text.len());
                strings.extend(text.as_bytes());
                result
            });
            u32le(&mut entries, offset);
            u32le(&mut entries, len);
        }
        entries.extend(word.frequency.to_le_bytes());
        entries.extend(word.left.to_le_bytes());
        entries.extend(word.right.to_le_bytes());
    }
    let source = std::fs::read(root.join("japanese-connections.msgpack")).unwrap();
    let connections: Vec<(u16, u16)> = rmp_serde::from_slice(&source).unwrap();
    let connections: BTreeSet<u32> = connections
        .into_iter()
        .map(|(right, left)| ((right as u32) << 16) | left as u32)
        .collect();
    let connections: Vec<u8> = connections.iter().flat_map(|v| v.to_le_bytes()).collect();
    let sections = [
        strings,
        entries,
        ef,
        eg,
        ei,
        rf,
        rg,
        ri,
        pf,
        pg,
        pi,
        connections,
    ];
    let header = 16 + sections.len() * 16;
    let mut bytes = b"FUMOJP01".to_vec();
    u32le(&mut bytes, words.len());
    u32le(&mut bytes, FRONTIER);
    let mut offset = header;
    for section in &sections {
        bytes.extend((offset as u64).to_le_bytes());
        bytes.extend((section.len() as u64).to_le_bytes());
        offset += section.len();
    }
    for section in sections {
        bytes.extend(section);
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(output, &bytes).unwrap();
    println!(
        "words={} prefixes={} frontier={} bytes={}",
        words.len(),
        prefix_count,
        FRONTIER,
        bytes.len()
    );
}
