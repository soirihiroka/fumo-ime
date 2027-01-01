//! Full host oracle: checked source readers versus the immutable runtime tables.
use crate::{
    dictionary::LatinDictionary, engine::source_bundled_dictionary, packed::PackedDictionary,
};
use fst::{IntoStreamer, Streamer};
const LOCALES: [(&str, &str); 26] = [
    ("en-US", "en"),
    ("he-IL", "he"),
    ("ar-SA", "ar"),
    ("hi-IN", "hi"),
    ("de-DE", "de"),
    ("es-ES", "es"),
    ("fr-FR", "fr"),
    ("it-IT", "it"),
    ("pt-BR", "pt"),
    ("ru-RU", "ru"),
    ("cs-CZ", "cs"),
    ("da-DK", "da"),
    ("el-GR", "el"),
    ("fi-FI", "fi"),
    ("hr-HR", "hr"),
    ("lt-LT", "lt"),
    ("lv-LV", "lv"),
    ("nb-NO", "nb"),
    ("nl-NL", "nl"),
    ("pl-PL", "pl"),
    ("pt-PT", "pt-PT"),
    ("ro-RO", "ro"),
    ("sl-SI", "sl"),
    ("sr-RS", "sr"),
    ("sv-SE", "sv"),
    ("tr-TR", "tr"),
];
fn gesture_nodes(
    source: &crate::gesture::GestureLexicon,
    data: &PackedDictionary,
    node: usize,
    prefix: &mut String,
) {
    assert_eq!(
        data.gesture.get(prefix.as_bytes()),
        Some(node as u64),
        "gesture prefix {prefix}"
    );
    let expected = source.source_words(node);
    let actual = data.terminals.get((node as u32).to_be_bytes());
    match actual {
        None => assert!(expected.is_empty()),
        Some(value) => assert!(data.group(value).eq(expected.iter().copied())),
    }
    for &(c, child) in source.source_edges(node) {
        let start = prefix.len();
        prefix.push(c);
        gesture_nodes(source, data, child, prefix);
        prefix.truncate(start);
    }
}
fn audit_completion_bounds(data: &PackedDictionary, tag: &str) {
    fn close(
        data: &PackedDictionary,
        previous: &str,
        depth: usize,
        start: usize,
        end: usize,
        tag: &str,
        heavy: &mut usize,
    ) {
        if end - start <= 128 {
            return;
        }
        let prefix: String = previous.chars().take(depth).collect();
        let ids = data.completion_frontier(&prefix).unwrap_or_else(|| {
            panic!(
                "unbounded completion subtree {tag}/{prefix}: {} records",
                end - start
            )
        });
        let ids: Vec<_> = ids.collect();
        assert!(ids.len() <= 256, "{tag}/{prefix} oversized frontier");
        for id in ids {
            assert!(
                id < data.count
                    && data.folded(id).starts_with(&prefix)
                    && !data.entry(id).not_a_word,
                "{tag}/{prefix}/{id}"
            );
        }
        *heavy += 1;
    }
    // Independently count every subtree through the lexically streamed FST.
    // Scratch space is only one previous word and its open prefix stack.
    let mut stream = data.words.stream();
    let mut previous = String::new();
    let mut stack = Vec::<(usize, usize)>::new();
    let mut count = 0usize;
    let mut heavy = 0usize;
    while let Some((bytes, value)) = stream.next() {
        let word = std::str::from_utf8(bytes).unwrap();
        let common = previous
            .chars()
            .zip(word.chars())
            .take_while(|(a, b)| a == b)
            .count();
        while stack.last().is_some_and(|&(depth, _)| depth > common) {
            let (depth, start) = stack.pop().unwrap();
            close(data, &previous, depth, start, count, tag, &mut heavy);
        }
        for depth in common + 1..=word.chars().count() {
            stack.push((depth, count));
        }
        count += data.group(value).count();
        previous.clear();
        previous.push_str(word);
    }
    while let Some((depth, start)) = stack.pop() {
        close(data, &previous, depth, start, count, tag, &mut heavy);
    }
    assert_eq!(count, data.count, "{tag}: FST record completeness");
    eprintln!("{tag}: every completion subtree bounded, {heavy} compiled heavy prefixes");
}
#[test]
#[ignore = "Full26-locale vocabulary/weighted-score/gesture-order source oracle"]
fn all_packed_vocabularies_and_indexes_equal_legacy_source() {
    for (tag, file) in LOCALES {
        let locale = tag.parse().unwrap();
        let source = source_bundled_dictionary(&locale).unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../data/latin-dictionaries/{file}.bin"));
        let bytes = Box::leak(std::fs::read(path).unwrap().into_boxed_slice());
        let packed = LatinDictionary::from_packed(bytes, locale.id.language.as_str());
        assert_eq!(source.len(), packed.len(), "{tag}");
        for id in 0..source.len() {
            assert_eq!(
                source.entry(id).owned(),
                packed.entry(id).owned(),
                "{tag}/{id}"
            );
            assert_eq!(
                source.spelling.folded(id),
                packed.spelling.folded(id),
                "{tag}/{id} folded"
            );
            assert_eq!(
                source.entry_index(source.entry(id).word),
                packed.entry_index(source.entry(id).word),
                "{tag}/{id} lookup"
            );
            assert!(
                source.next_indices(id).eq(packed.next_indices(id)),
                "{tag}/{id} bigram"
            );
        }
        let data = packed.packed.as_ref().unwrap();
        for (&pair, spelling) in &source.case_pairs {
            assert_eq!(data.pair_spelling(pair), Some(spelling.as_str()));
        }
        audit_completion_bounds(data, tag);
        assert_eq!(data.gesture.len(), source.gesture.source_node_count());
        gesture_nodes(&source.gesture, data, 0, &mut String::new());
        for (c, ids) in source.gesture.source_initials() {
            let mut bytes = [0; 4];
            let value = data
                .initials
                .get(c.encode_utf8(&mut bytes).as_bytes())
                .unwrap();
            assert!(data.group(value).eq(ids.iter().copied()));
        }
        for block in [false, true] {
            for limit in [1, 6, 48, 64, 80] {
                let expected: Vec<_> = source
                    .spelling
                    .common(block, limit)
                    .filter(|id| {
                        let e = source.entry(*id);
                        !e.not_a_word && (!block || !e.possibly_offensive)
                    })
                    .take(limit)
                    .collect();
                let actual: Vec<_> = packed.spelling.common(block, limit).take(limit).collect();
                assert_eq!(expected, actual, "{tag} common/{block}/{limit}");
            }
        }
        let words: Vec<_> = source
            .spelling
            .common(true, 8)
            .filter(|id| {
                let e = source.entry(*id);
                !e.not_a_word && !e.possibly_offensive && e.word.chars().count() >= 3
            })
            .take(4)
            .map(|id| source.spelling.folded(id).to_owned())
            .collect();
        let mut queries = Vec::new();
        for word in &words {
            queries.push(word.clone());
            queries.push(word.chars().take(1).collect());
            queries.push(word.chars().take(3).collect());
            let mut typo = word.clone();
            typo.pop();
            typo.push('x');
            queries.push(typo);
        }
        for query in queries {
            for positioned in [false, true] {
                let input = vec![if positioned { (2, 1) } else { (-1, -1) }; query.chars().count()];
                let geometry = crate::KeyboardGeometry::qwerty();
                assert_eq!(
                    source.spelling.search(&query, &input, &geometry),
                    packed.spelling.search(&query, &input, &geometry),
                    "{tag}/{query}/{positioned}"
                );
            }
        }
        // Iterating a compiled FST is also a complete vocabulary reachability
        // check: every terminal's entry IDs refer to that exact folded spelling.
        let mut stream = data.words.stream().into_stream();
        let mut indexed = 0;
        while let Some((key, value)) = stream.next() {
            for id in data.group(value) {
                assert_eq!(key, data.folded(id).as_bytes());
                indexed += 1;
            }
        }
        assert_eq!(indexed, source.len());
        assert!(packed.materialized.get().is_none());
        println!(
            "{tag}: {} full records/lookups + all gesture nodes, initial/terminal IDs, common lists, weighted scores and reachability exactly match source",
            source.len()
        );
    }
}
