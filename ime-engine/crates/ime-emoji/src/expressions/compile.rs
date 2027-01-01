//! Tool-only compilation of the exact source catalog/name indexes.
use super::{ExpressionIndex, Names, catalog};
use std::{collections::HashMap, io, path::Path};
#[derive(Default)]
struct Strings {
    ids: HashMap<String, u32>,
    offsets: Vec<u32>,
    bytes: Vec<u8>,
}
impl Strings {
    fn id(&mut self, text: &str) -> u32 {
        if let Some(id) = self.ids.get(text) {
            return *id;
        }
        let id = self.offsets.len() as u32;
        self.offsets.push(self.bytes.len() as u32);
        self.bytes.extend_from_slice(text.as_bytes());
        self.ids.insert(text.into(), id);
        id
    }
}
fn numbers(bytes: &mut Vec<u8>, values: impl IntoIterator<Item = u32>) {
    for n in values {
        bytes.extend_from_slice(&n.to_le_bytes());
    }
}
fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("writing");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(temp, path)
}
pub fn compile_expression_indexes(output: &Path) -> io::Result<()> {
    std::fs::create_dir_all(output)?;
    let mut strings = Strings::default();
    for (id, source, emoji) in [
        (
            "emoji",
            include_str!("../../../../data/expressions/emoji.catalog"),
            true,
        ),
        (
            "kaomoji",
            include_str!("../../../../data/expressions/kaomoji.catalog"),
            false,
        ),
    ] {
        let index = ExpressionIndex::new(catalog(source, emoji));
        let texts: Vec<_> = index
            .entries
            .iter()
            .map(|entry| strings.id(&entry.text))
            .collect();
        let mut rows = Vec::new();
        let mut links = Vec::new();
        for (alias, indices) in &index.aliases {
            rows.push((strings.id(alias), links.len() as u32, indices.len() as u32));
            links.extend(indices.iter().map(|i| *i as u32));
        }
        let mut bytes = b"FUMOEX01".to_vec();
        numbers(
            &mut bytes,
            [texts.len() as u32, rows.len() as u32, links.len() as u32],
        );
        numbers(&mut bytes, texts.iter().copied());
        for (key, start, count) in &rows {
            numbers(&mut bytes, [*key, *start, *count]);
        }
        numbers(&mut bytes, links);
        write(&output.join(format!("{id}.index")), &bytes)?;
        println!("{id}\t{}\t{}\t{}", texts.len(), rows.len(), bytes.len());
    }
    let index = Names::new();
    let mut entries = Vec::new();
    let mut names = Vec::new();
    let mut words = Vec::new();
    for (text, groups) in &index.entries {
        entries.push((strings.id(text), names.len() as u32, groups.len() as u32));
        for group in groups {
            names.push((words.len() as u32, group.len() as u32));
            words.extend(group.iter().map(|word| strings.id(word)));
        }
    }
    let mut rows = Vec::new();
    let mut links = Vec::new();
    for (word, indices) in &index.words {
        rows.push((strings.id(word), links.len() as u32, indices.len() as u32));
        links.extend(indices.iter().map(|i| *i as u32));
    }
    let mut bytes = b"FUMONM01".to_vec();
    numbers(
        &mut bytes,
        [
            entries.len() as u32,
            names.len() as u32,
            words.len() as u32,
            rows.len() as u32,
            links.len() as u32,
        ],
    );
    for (text, start, count) in &entries {
        numbers(&mut bytes, [*text, *start, *count]);
    }
    for (start, count) in names {
        numbers(&mut bytes, [start, count]);
    }
    numbers(&mut bytes, words);
    for (key, start, count) in &rows {
        numbers(&mut bytes, [*key, *start, *count]);
    }
    numbers(&mut bytes, links);
    write(&output.join("names.index"), &bytes)?;
    println!("names\t{}\t{}\t{}", entries.len(), rows.len(), bytes.len());
    strings.offsets.push(strings.bytes.len() as u32);
    write(
        &output.join("string-offsets.bin"),
        &strings
            .offsets
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect::<Vec<_>>(),
    )?;
    write(&output.join("strings.bin"), &strings.bytes)?;
    println!(
        "strings\t{}\t{}\t{}",
        strings.ids.len(),
        strings.bytes.len(),
        strings.bytes.len() + strings.offsets.len() * 4
    );
    Ok(())
}
