//! Offline generator: Apache OpenKoreanText frequency table -> native immutable
//! word/prefix/physical-key models. No generated tables are built on the phone.
use ime_korean::{decompose_to_codes, decompose_to_jamo_keys};
use std::{collections::BTreeMap, io::Write, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 2 || args.len() > 3 {
        return Err("expected source-frequency.tsv destination-directory [profane.txt]".into());
    }
    let out = Path::new(&args[1]);
    std::fs::create_dir_all(out)?;
    let mut unique = BTreeMap::<String, u32>::new();
    for line in std::fs::read_to_string(&args[0])?.lines() {
        let Some((word, value)) = line.split_once('\t') else {
            continue;
        };
        if !(1..=24).contains(&word.chars().count())
            || !word.chars().all(|c| ('가'..='힣').contains(&c))
        {
            continue;
        }
        let value = value.parse::<f64>()?;
        if !value.is_finite() || value < 0. {
            continue;
        }
        let weight = (value * 1_000_000.).round().clamp(1., u32::MAX as f64) as u32;
        unique
            .entry(word.into())
            .and_modify(|x| *x = (*x).max(weight))
            .or_insert(weight);
    }
    let blocked: std::collections::BTreeSet<String> = args
        .get(2)
        .map(std::fs::read_to_string)
        .transpose()?
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let blocked_keys: std::collections::BTreeSet<String> =
        blocked.iter().map(|w| decompose_to_jamo_keys(w)).collect();
    let words: Vec<_> = unique.into_iter().collect();
    let mut records = Vec::new();
    let mut offsets = vec![0u32];
    for (word, weight) in &words {
        records.extend_from_slice(&weight.to_le_bytes());
        records.push(u8::from(blocked.contains(word)));
        records.extend_from_slice(word.as_bytes());
        offsets.push(records.len() as u32);
    }
    let mut table = b"FUMOKO01".to_vec();
    table.extend_from_slice(&(words.len() as u32).to_le_bytes());
    for n in offsets {
        table.extend_from_slice(&n.to_le_bytes());
    }
    table.extend_from_slice(&records);
    std::fs::write(out.join("words.bin"), table)?;
    let mut order: Vec<_> = (0..words.len()).collect();
    order.sort_by_key(|id| std::cmp::Reverse(words[*id].1));
    let mut prefixes = BTreeMap::<String, Vec<usize>>::new();
    for id in order {
        let key = decompose_to_jamo_keys(&words[id].0);
        for end in std::iter::once(0)
            .chain(key.char_indices().skip(1).map(|(i, _)| i))
            .chain(std::iter::once(key.len()))
        {
            let bucket = prefixes.entry(key[..end].to_owned()).or_default();
            if bucket.len() < 32 {
                bucket.push(id);
            }
        }
    }
    let mut builder = fst::MapBuilder::memory();
    let mut list = Vec::new();
    for (prefix, ids) in prefixes {
        builder.insert(prefix, list.len() as u64)?;
        list.extend_from_slice(&(ids.len() as u32).to_le_bytes());
        for id in ids {
            list.extend_from_slice(&(id as u32).to_le_bytes());
        }
    }
    std::fs::write(out.join("prefix.fst"), builder.into_inner()?)?;
    std::fs::write(out.join("completions.bin"), list)?;
    let samples: Vec<_> = words
        .iter()
        .map(|(word, weight)| (decompose_to_jamo_keys(word), *weight))
        .collect();
    let model = ime_prediction::CharNGramModel::train_weighted(3, samples.clone());
    std::fs::write(out.join("key-model.bin"), rmp_serde::to_vec_named(&model)?)?;
    let dictionary = ime_latin::LatinDictionary::from_key_sequences(samples);
    let mut compact = b"FUMOLX02".to_vec();
    compact.extend_from_slice(&(dictionary.entries().len() as u32).to_be_bytes());
    for entry in dictionary.entries() {
        compact.extend_from_slice(&(entry.word.len() as u16).to_be_bytes());
        compact.push(entry.frequency);
        compact.push(u8::from(blocked_keys.contains(&entry.word)));
        compact.extend_from_slice(entry.word.as_bytes());
        compact.extend_from_slice(&0u16.to_le_bytes());
    }
    let dictionary = ime_latin::LatinDictionary::from_compact(&compact)?;
    std::fs::write(
        out.join("swipe.bin"),
        ime_latin::compile_dictionary(&dictionary),
    )?;
    let mut receipt = std::fs::File::create(out.join("counts.txt"))?;
    writeln!(
        receipt,
        "words={} physical_code_sample={}",
        words.len(),
        decompose_to_codes("한글")
    )?;
    eprintln!(
        "Compiled {} Korean words, immutable prefixes, next-key and jamo-swipe models",
        words.len()
    );
    Ok(())
}
