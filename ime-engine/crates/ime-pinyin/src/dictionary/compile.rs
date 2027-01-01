//! Offline compiler; never enabled in the product DSOs.
use super::{ChineseInputMethod, Dictionary, Entry};
use std::{collections::HashMap, io, path::Path};
#[derive(Hash, Eq, PartialEq)]
struct EntryKey {
    text: String,
    reading: String,
    score: u64,
    weight: u32,
}
#[derive(Default)]
struct Tables {
    strings: HashMap<String, u32>,
    offsets: Vec<u32>,
    utf8: Vec<u8>,
    entries: HashMap<EntryKey, u32>,
    records: Vec<u8>,
}
impl Tables {
    fn string(&mut self, text: &str) -> u32 {
        if let Some(id) = self.strings.get(text) {
            return *id;
        }
        let id = self.offsets.len() as u32;
        self.offsets.push(self.utf8.len() as u32);
        self.utf8.extend_from_slice(text.as_bytes());
        self.strings.insert(text.to_owned(), id);
        id
    }
    fn entry(&mut self, entry: &Entry) -> u32 {
        let key = EntryKey {
            text: entry.text.to_string(),
            reading: entry.reading.to_string(),
            score: entry.score.to_bits(),
            weight: entry.training_weight,
        };
        if let Some(id) = self.entries.get(&key) {
            return *id;
        }
        let id = self.entries.len() as u32;
        let text = self.string(&entry.text);
        let reading = self.string(&entry.reading);
        self.records.extend_from_slice(&text.to_le_bytes());
        self.records.extend_from_slice(&reading.to_le_bytes());
        self.records
            .extend_from_slice(&entry.score.to_bits().to_le_bytes());
        self.records
            .extend_from_slice(&entry.training_weight.to_le_bytes());
        self.entries.insert(key, id);
        id
    }
}
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temporary = path.with_extension("writing");
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(temporary, path)
}
pub fn compile_bundled_dictionaries(output: &Path) -> io::Result<()> {
    std::fs::create_dir_all(output)?;
    let mut tables = Tables::default();
    for (id, method, hant) in [
        ("pinyin-hans", ChineseInputMethod::Pinyin, false),
        ("pinyin-hant", ChineseInputMethod::Pinyin, true),
        ("pinyin9-hans", ChineseInputMethod::Pinyin9, false),
        ("pinyin9-hant", ChineseInputMethod::Pinyin9, true),
        ("shuangpin-hans", ChineseInputMethod::Shuangpin, false),
        ("shuangpin-hant", ChineseInputMethod::Shuangpin, true),
        ("zhuyin", ChineseInputMethod::Zhuyin, true),
        ("zhuyin9", ChineseInputMethod::Zhuyin9, true),
        ("cangjie", ChineseInputMethod::Cangjie, true),
        ("quick", ChineseInputMethod::Quick, true),
        ("wubi", ChineseInputMethod::Wubi, false),
        ("stroke", ChineseInputMethod::Stroke, false),
    ] {
        let dictionary = Dictionary::source_for_method(method, hant);
        let mut groups = Vec::new();
        let mut links: Vec<u32> = Vec::new();
        let mut code_ids = HashMap::new();
        let mut fst_keys = Vec::new();
        for (i, (code, entries)) in dictionary.words.iter().enumerate() {
            code_ids.insert(code.to_owned(), i as u32);
            fst_keys.push((code.to_owned(), i as u64));
            groups.push((
                tables.string(code),
                links.len() as u32,
                entries.len() as u32,
            ));
            for entry in entries.iter() {
                links.push(tables.entry(&entry));
            }
        }
        let mut prefixes: Vec<_> = dictionary.short_prefix.iter().collect();
        prefixes.sort_by_key(|(prefix, _)| *prefix);
        let mut frontier_groups = Vec::new();
        let mut frontiers = Vec::new();
        for (prefix, entries) in prefixes {
            frontier_groups.push((
                tables.string(prefix),
                frontiers.len() as u32,
                entries.len() as u32,
            ));
            for (code, entry) in entries {
                frontiers.push((code_ids[code], tables.entry(entry)));
            }
        }
        let fst = if dictionary.fuzzy {
            fst::Map::from_iter(fst_keys)
                .map_err(io::Error::other)?
                .into_fst()
                .into_inner()
        } else {
            Vec::new()
        };
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"FUMOCN01");
        for field in [
            groups.len() as u32,
            links.len() as u32,
            frontier_groups.len() as u32,
            frontiers.len() as u32,
            dictionary.count as u32,
            dictionary.fuzzy as u32,
            fst.len() as u32,
        ] {
            bytes.extend_from_slice(&field.to_le_bytes());
        }
        for (code, start, count) in &groups {
            for field in [code, start, count] {
                bytes.extend_from_slice(&field.to_le_bytes());
            }
        }
        for link in links {
            bytes.extend_from_slice(&link.to_le_bytes());
        }
        for (code, start, count) in &frontier_groups {
            for field in [code, start, count] {
                bytes.extend_from_slice(&field.to_le_bytes());
            }
        }
        for (group, entry) in frontiers {
            bytes.extend_from_slice(&group.to_le_bytes());
            bytes.extend_from_slice(&entry.to_le_bytes());
        }
        bytes.extend_from_slice(&fst);
        write(&output.join(format!("{id}.index")), &bytes)?;
        println!(
            "{id}\t{}\t{}\t{}",
            dictionary.count,
            groups.len(),
            bytes.len()
        );
    }
    tables.offsets.push(tables.utf8.len() as u32);
    write(
        &output.join("string-offsets.bin"),
        &tables
            .offsets
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect::<Vec<_>>(),
    )?;
    write(&output.join("strings.bin"), &tables.utf8)?;
    write(&output.join("entries.bin"), &tables.records)?;
    println!(
        "shared\t{}\t{}\t{}",
        tables.strings.len(),
        tables.entries.len(),
        tables.offsets.len() * 4 + tables.utf8.len() + tables.records.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_packed_vocabulary_entry_and_frontier_matches_source_tables() {
        for (method, hant) in [
            (ChineseInputMethod::Pinyin, false),
            (ChineseInputMethod::Pinyin, true),
            (ChineseInputMethod::Pinyin9, false),
            (ChineseInputMethod::Pinyin9, true),
            (ChineseInputMethod::Shuangpin, false),
            (ChineseInputMethod::Shuangpin, true),
            (ChineseInputMethod::Zhuyin, true),
            (ChineseInputMethod::Zhuyin9, true),
            (ChineseInputMethod::Cangjie, true),
            (ChineseInputMethod::Quick, true),
            (ChineseInputMethod::Wubi, false),
            (ChineseInputMethod::Stroke, false),
        ] {
            let source = Dictionary::source_for_method(method, hant);
            let packed = Dictionary::for_method(method, hant);
            assert_eq!(source.count, packed.count, "{method:?} {hant}");
            let source_groups: Vec<_> = source.words.iter().collect();
            let packed_groups: Vec<_> = packed.words.iter().collect();
            assert_eq!(source_groups.len(), packed_groups.len());
            for ((source_key, source_entries), (packed_key, packed_entries)) in
                source_groups.into_iter().zip(packed_groups)
            {
                assert_eq!(source_key, packed_key);
                assert_eq!(source_entries.len(), packed_entries.len());
                for (source, packed) in source_entries.zip(packed_entries) {
                    assert_eq!(
                        (
                            source.text,
                            source.reading,
                            source.boundaries,
                            source.score.to_bits(),
                            source.training_weight
                        ),
                        (
                            packed.text,
                            packed.reading,
                            packed.boundaries,
                            packed.score.to_bits(),
                            packed.training_weight
                        ),
                        "{method:?} {hant} {source_key}"
                    );
                }
            }
            for (prefix, source_entries) in &source.short_prefix {
                let packed_entries = packed.words.frontier(prefix).expect("compiled frontier");
                assert_eq!(source_entries.len(), packed_entries.len());
                for ((source_key, source), (packed_key, packed)) in
                    source_entries.iter().zip(packed_entries)
                {
                    assert_eq!(source_key, packed_key);
                    assert_eq!(
                        (
                            &source.text,
                            &source.reading,
                            &source.boundaries,
                            source.score.to_bits(),
                            source.training_weight
                        ),
                        (
                            &packed.text,
                            &packed.reading,
                            &packed.boundaries,
                            packed.score.to_bits(),
                            packed.training_weight
                        )
                    );
                }
            }
        }
    }
}
