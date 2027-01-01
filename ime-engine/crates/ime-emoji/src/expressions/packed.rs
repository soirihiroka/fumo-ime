//! Borrowed alias and name tables; queries allocate only their matching IDs and
//! returned strings. There is no process-wide parsed catalog or startup work.
use std::ops::Range;
static OFFSETS: &[u8] = include_bytes!("../../../../data/expressions-packed/string-offsets.bin");
static STRINGS: &[u8] = include_bytes!("../../../../data/expressions-packed/strings.bin");
fn number(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}
fn string(id: u32) -> &'static str {
    let at = id as usize * 4;
    std::str::from_utf8(&STRINGS[number(OFFSETS, at) as usize..number(OFFSETS, at + 4) as usize])
        .expect("compiled expression UTF-8")
}
fn prefix_range(bytes: &[u8], base: usize, count: usize, query: &str) -> Range<usize> {
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if string(number(bytes, base + mid * 12)) < query {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    let start = lo;
    hi = count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if string(number(bytes, base + mid * 12)).starts_with(query) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    start..lo
}
pub(super) struct AliasIndex {
    bytes: &'static [u8],
}
pub(super) static EMOJI: AliasIndex = AliasIndex {
    bytes: include_bytes!("../../../../data/expressions-packed/emoji.index"),
};
pub(super) static KAOMOJI: AliasIndex = AliasIndex {
    bytes: include_bytes!("../../../../data/expressions-packed/kaomoji.index"),
};
impl AliasIndex {
    pub(super) fn search(&self, query: &str, limit: usize) -> Vec<String> {
        self.lookup(query, limit, false)
    }
    pub(super) fn exact(&self, query: &str, limit: usize) -> Vec<String> {
        self.lookup(query, limit, true)
    }
    fn lookup(&self, query: &str, limit: usize, exact: bool) -> Vec<String> {
        self.ranked(query, exact)
            .take(limit)
            .map(|(text, _)| text.to_owned())
            .collect()
    }
    pub(super) fn ranked(
        &self,
        query: &str,
        exact: bool,
    ) -> impl Iterator<Item = (&'static str, bool)> {
        let bytes = self.bytes;
        let entry_count = number(bytes, 8) as usize;
        let alias_count = number(bytes, 12) as usize;
        let rows = 20 + entry_count * 4;
        let links = rows + alias_count * 12;
        let mut found = Vec::new();
        for i in prefix_range(bytes, rows, alias_count, query) {
            let at = rows + i * 12;
            let score = u8::from(string(number(bytes, at)) != query);
            if exact && score != 0 {
                // The exact key sorts before all longer prefix matches.
                break;
            }
            let start = number(bytes, at + 4) as usize;
            let count = number(bytes, at + 8) as usize;
            found.extend((start..start + count).map(|i| (score, number(bytes, links + i * 4))));
        }
        found.sort_unstable();
        let mut seen = std::collections::HashSet::new();
        found
            .into_iter()
            .filter(move |&(_, i)| seen.insert(i))
            .map(move |(score, i)| (string(number(bytes, 20 + i as usize * 4)), score == 0))
    }
}
static NAMES: &[u8] = include_bytes!("../../../../data/expressions-packed/names.index");
pub(super) fn names(terms: &[&str], limit: usize) -> Vec<&'static str> {
    let Some(first) = terms.first() else {
        return Vec::new();
    };
    let entries = 28;
    let entry_count = number(NAMES, 8) as usize;
    let name_count = number(NAMES, 12) as usize;
    let word_count = number(NAMES, 16) as usize;
    let index_count = number(NAMES, 20) as usize;
    let groups = entries + entry_count * 12;
    let words = groups + name_count * 8;
    let rows = words + word_count * 4;
    let links = rows + index_count * 12;
    let mut found = Vec::new();
    for i in prefix_range(NAMES, rows, index_count, first) {
        let at = rows + i * 12;
        let start = number(NAMES, at + 4) as usize;
        let count = number(NAMES, at + 8) as usize;
        found.extend((start..start + count).map(|i| number(NAMES, links + i * 4)));
    }
    found.sort_unstable();
    found.dedup();
    found
        .into_iter()
        .filter(|i| {
            let at = entries + *i as usize * 12;
            let start = number(NAMES, at + 4) as usize;
            let count = number(NAMES, at + 8) as usize;
            (start..start + count).any(|name| {
                let at = groups + name * 8;
                let start = number(NAMES, at) as usize;
                let count = number(NAMES, at + 4) as usize;
                terms.iter().all(|term| {
                    (start..start + count)
                        .any(|word| string(number(NAMES, words + word * 4)).starts_with(term))
                })
            })
        })
        .take(limit)
        .map(|i| string(number(NAMES, entries + i as usize * 12)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::{ExpressionIndex, Names, catalog};
    use super::*;
    use std::collections::BTreeSet;
    fn sources() -> [(ExpressionIndex, &'static AliasIndex); 2] {
        [
            (
                ExpressionIndex::new(catalog(
                    include_str!("../../../../data/expressions/emoji.catalog"),
                    true,
                )),
                &EMOJI,
            ),
            (
                ExpressionIndex::new(catalog(
                    include_str!("../../../../data/expressions/kaomoji.catalog"),
                    false,
                )),
                &KAOMOJI,
            ),
        ]
    }
    #[test]
    fn packed_records_preserve_every_expression_alias_and_name() {
        for (source, packed) in sources() {
            let bytes = packed.bytes;
            let entries = number(bytes, 8) as usize;
            let rows = 20 + entries * 4;
            let links = rows + source.aliases.len() * 12;
            assert_eq!(entries, source.entries.len());
            assert_eq!(number(bytes, 12) as usize, source.aliases.len());
            for (i, entry) in source.entries.iter().enumerate() {
                assert_eq!(string(number(bytes, 20 + i * 4)), entry.text);
            }
            for (i, (alias, ids)) in source.aliases.iter().enumerate() {
                let at = rows + i * 12;
                assert_eq!(string(number(bytes, at)), alias);
                assert_eq!(number(bytes, at + 8) as usize, ids.len());
                let start = number(bytes, at + 4) as usize;
                assert_eq!(
                    (start..start + ids.len())
                        .map(|i| number(bytes, links + i * 4) as usize)
                        .collect::<Vec<_>>(),
                    *ids
                );
            }
        }
        let source = Names::new();
        let entry_count = number(NAMES, 8) as usize;
        let groups = 28 + entry_count * 12;
        let words = groups + number(NAMES, 12) as usize * 8;
        let rows = words + number(NAMES, 16) as usize * 4;
        let links = rows + number(NAMES, 20) as usize * 12;
        assert_eq!(entry_count, source.entries.len());
        assert_eq!(number(NAMES, 20) as usize, source.words.len());
        for (i, (text, names)) in source.entries.iter().enumerate() {
            let at = 28 + i * 12;
            assert_eq!(string(number(NAMES, at)), *text);
            assert_eq!(number(NAMES, at + 8) as usize, names.len());
            let start = number(NAMES, at + 4) as usize;
            for (j, name) in names.iter().enumerate() {
                let at = groups + (start + j) * 8;
                let start = number(NAMES, at) as usize;
                let count = number(NAMES, at + 4) as usize;
                assert_eq!(count, name.len());
                assert_eq!(
                    (start..start + count)
                        .map(|i| string(number(NAMES, words + i * 4)))
                        .collect::<Vec<_>>(),
                    name.iter().map(String::as_str).collect::<Vec<_>>()
                );
            }
        }
        for (i, (word, ids)) in source.words.iter().enumerate() {
            let at = rows + i * 12;
            assert_eq!(string(number(NAMES, at)), word);
            assert_eq!(number(NAMES, at + 8) as usize, ids.len());
            let start = number(NAMES, at + 4) as usize;
            assert_eq!(
                (start..start + ids.len())
                    .map(|i| number(NAMES, links + i * 4) as usize)
                    .collect::<Vec<_>>(),
                *ids
            );
        }
    }
    #[test]
    #[ignore = "Explicit exhaustive prefix/ranking oracle against original parsed indexes"]
    fn all_alias_prefixes_and_name_queries_preserve_original_ranking() {
        for (source, packed) in sources() {
            let mut queries = BTreeSet::new();
            for alias in source.aliases.keys() {
                for (end, ch) in alias.char_indices() {
                    queries.insert(alias[..end + ch.len_utf8()].to_owned());
                }
            }
            for query in queries {
                for limit in [1, 8, 48, 4096] {
                    assert_eq!(
                        source.search(&query, limit),
                        packed.search(&query, limit),
                        "{query} limit={limit}"
                    );
                }
            }
        }
        let source = Names::new();
        let mut queries = BTreeSet::new();
        for word in source.words.keys() {
            for (end, ch) in word.char_indices() {
                queries.insert(word[..end + ch.len_utf8()].to_owned());
            }
        }
        for (_, names) in &source.entries {
            for name in names {
                if name.len() > 1 {
                    queries.insert(name.join(" "));
                }
            }
        }
        for query in queries {
            let terms: Vec<_> = query.split_whitespace().collect();
            for limit in [1, 8, 48, 4096] {
                assert_eq!(
                    source.search(&terms, limit),
                    names(&terms, limit),
                    "{query} limit={limit}"
                );
            }
        }
    }
}
