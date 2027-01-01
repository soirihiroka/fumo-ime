//! Exact weighted spelling search. Shared prefixes share their DP rows; a
//! subtree is skipped only when its lower bound exceeds the existing cutoff.
use crate::{KeyboardGeometry, LexicalEntry};

#[derive(Debug, Clone, Default)]
struct Node {
    children: Vec<(char, usize)>,
    entries: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct SpellingIndex {
    storage: Storage,
}
#[derive(Debug, Clone)]
enum Storage {
    Owned(OwnedIndex),
    Packed(std::sync::Arc<crate::packed::PackedDictionary>),
}
impl SpellingIndex {
    pub fn new(entries: &[LexicalEntry]) -> Self {
        Self::with_fold(entries, crate::dictionary::fold_case)
    }
    pub fn with_fold(entries: &[LexicalEntry], fold: fn(&str) -> String) -> Self {
        Self {
            storage: Storage::Owned(OwnedIndex::with_fold(entries, fold)),
        }
    }
    pub fn packed(data: std::sync::Arc<crate::packed::PackedDictionary>) -> Self {
        Self {
            storage: Storage::Packed(data),
        }
    }
    pub fn folded(&self, id: usize) -> &str {
        match &self.storage {
            Storage::Owned(s) => s.folded(id),
            Storage::Packed(s) => s.folded(id),
        }
    }
    pub fn common(&self, block: bool, limit: usize) -> crate::packed::Ids<'_> {
        match &self.storage {
            Storage::Owned(s) => crate::packed::Ids::Owned(s.common.iter()),
            Storage::Packed(s) => s.common(block, limit),
        }
    }
    pub fn search(
        &self,
        query: &str,
        input: &[(i32, i32)],
        geometry: &KeyboardGeometry,
    ) -> Vec<(usize, f32)> {
        match &self.storage {
            Storage::Owned(s) => s.search(query, input, geometry),
            Storage::Packed(s) => packed_search(s, query, input, geometry, None),
        }
    }
    /// Exact ranking only needs the compiled leading completion set plus all
    /// entries whose score may be changed by personal vocabulary or shortcuts.
    /// The complete DP neighborhood is retained unchanged.
    pub fn ranked_search(
        &self,
        query: &str,
        input: &[(i32, i32)],
        geometry: &KeyboardGeometry,
        limit: usize,
        personalized: &[&str],
    ) -> Vec<(usize, f32)> {
        if let Storage::Packed(data) = &self.storage
            && !query.is_empty()
            && limit <= 128
            && let Some(ids) = data.completion_frontier(query)
        {
            let mut extra: Vec<_> = ids.collect();
            for word in personalized {
                if let Some(ids) = data.case_variants(word) {
                    extra.extend(ids);
                }
            }
            extra.extend(data.shortcut_entry_ids());
            return packed_search(data, query, input, geometry, Some(extra));
        }
        self.search(query, input, geometry)
    }
}

#[derive(Debug, Clone)]
struct OwnedIndex {
    nodes: Vec<Node>,
    folded: Vec<String>,
    lengths: Vec<usize>,
    lexical_position: Vec<usize>,
    max_extra: usize,
    contractions: std::collections::HashMap<String, Vec<usize>>,
    pub common: Vec<usize>,
}

impl OwnedIndex {
    pub fn with_fold(entries: &[LexicalEntry], fold: fn(&str) -> String) -> Self {
        let mut index = Self {
            nodes: vec![Node::default()],
            folded: entries.iter().map(|e| fold(&e.word)).collect(),
            lengths: entries.iter().map(|e| e.word.chars().count()).collect(),
            lexical_position: vec![0; entries.len()],
            max_extra: 0,
            contractions: Default::default(),
            common: (0..entries.len()).collect(),
        };
        let mut lexical: Vec<_> = (0..entries.len()).collect();
        lexical.sort_by(|&a, &b| index.folded[a].cmp(&index.folded[b]).then(a.cmp(&b)));
        for (position, i) in lexical.into_iter().enumerate() {
            index.lexical_position[i] = position;
        }
        index.max_extra = index
            .folded
            .iter()
            .enumerate()
            .map(|(i, word)| word.chars().count().saturating_sub(index.lengths[i]))
            .max()
            .unwrap_or(0);
        index
            .common
            .sort_by_key(|&i| std::cmp::Reverse(entries[i].frequency));
        for (i, word) in index.folded.iter().enumerate() {
            let mut node = 0;
            for ch in word.chars() {
                node = if let Some(&(_, child)) =
                    index.nodes[node].children.iter().find(|&&(c, _)| c == ch)
                {
                    child
                } else {
                    let child = index.nodes.len();
                    index.nodes.push(Node::default());
                    index.nodes[node].children.push((ch, child));
                    child
                };
            }
            index.nodes[node].entries.push(i);
            if word.contains(['\'', '’']) {
                index
                    .contractions
                    .entry(without_apostrophes(word))
                    .or_default()
                    .push(i);
            }
        }
        index
    }

    pub fn folded(&self, index: usize) -> &str {
        &self.folded[index]
    }

    pub fn search(
        &self,
        query: &str,
        input: &[(i32, i32)],
        geometry: &KeyboardGeometry,
    ) -> Vec<(usize, f32)> {
        let costs = Costs::new(query, input, geometry);
        let n = costs.typed.len();
        let mut rows = vec![vec![0.; n + 1]; n + 4 + self.max_extra];
        for (i, cell) in rows[0].iter_mut().enumerate() {
            *cell = i as f32;
        }
        let mut found = Vec::new();
        self.visit(0, 0, &costs, &mut rows, &mut found);
        // Completions have exact distance equal to their excess length. They
        // must survive even outside the fuzzy-search length window/cutoff.
        let mut prefix = Some(0);
        for ch in query.chars() {
            prefix = prefix.and_then(|node| {
                self.nodes[node]
                    .children
                    .iter()
                    .find(|&&(c, _)| c == ch)
                    .map(|&(_, child)| child)
            });
        }
        if let Some(node) = prefix {
            self.completions(node, n, n, &mut found);
        }
        if let Some(indices) = self.contractions.get(&without_apostrophes(query)) {
            for &i in indices {
                if self.lengths[i].abs_diff(n) <= 2 || self.folded[i].starts_with(query) {
                    found.push((i, costs.measure(&self.folded[i])));
                }
            }
        }
        found.sort_unstable_by_key(|&(i, _)| i);
        found.dedup_by_key(|item| item.0);
        // Preserve the exhaustive scan's stable tie order: lexical completions,
        // then original dictionary order within each word-length bucket.
        found.sort_by(|&(a, _), &(b, _)| {
            let ap = self.folded[a].starts_with(query);
            let bp = self.folded[b].starts_with(query);
            bp.cmp(&ap)
                .then_with(|| {
                    if ap && bp {
                        self.lexical_position[a].cmp(&self.lexical_position[b])
                    } else {
                        self.lengths[a].cmp(&self.lengths[b])
                    }
                })
                .then(a.cmp(&b))
        });
        found
    }

    fn completions(&self, node: usize, depth: usize, length: usize, found: &mut Vec<(usize, f32)>) {
        found.extend(
            self.nodes[node]
                .entries
                .iter()
                .map(|&i| (i, (depth - length) as f32)),
        );
        for &(_, child) in &self.nodes[node].children {
            self.completions(child, depth + 1, length, found);
        }
    }

    fn visit(
        &self,
        node: usize,
        depth: usize,
        costs: &Costs<'_>,
        rows: &mut [Vec<f32>],
        found: &mut Vec<(usize, f32)>,
    ) {
        let n = costs.typed.len();
        let distance = rows[depth][n];
        if distance <= 2.25 {
            found.extend(
                self.nodes[node]
                    .entries
                    .iter()
                    .copied()
                    .filter(|&i| self.lengths[i].abs_diff(n) <= 2)
                    .map(|i| (i, distance)),
            );
        }
        if depth >= n + 2 + self.max_extra {
            return;
        }
        for &(ch, child) in &self.nodes[node].children {
            let (before, after) = rows.split_at_mut(depth + 1);
            let previous = &before[depth];
            let next = &mut after[0];
            next[0] = (depth + 1) as f32;
            let mut minimum = next[0];
            for i in 0..n {
                next[i + 1] = (previous[i] + costs.cost(i, ch))
                    .min(previous[i + 1] + 1.)
                    .min(next[i] + 1.);
                minimum = minimum.min(next[i + 1]);
            }
            if minimum <= 2.25 {
                self.visit(child, depth + 1, costs, rows, found);
            }
        }
    }
}

fn without_apostrophes(word: &str) -> String {
    word.chars().filter(|c| !matches!(c, '\'' | '’')).collect()
}

struct Costs<'a> {
    typed: Vec<char>,
    ascii: Vec<[f32; 128]>,
    input: &'a [(i32, i32)],
    targets: std::collections::HashMap<ime_key::Key, &'a crate::KeyGeometry>,
    sources: Vec<Option<&'a crate::KeyGeometry>>,
}
impl<'a> Costs<'a> {
    fn new(typed: &str, input: &'a [(i32, i32)], geometry: &'a KeyboardGeometry) -> Self {
        let typed: Vec<_> = typed.chars().collect();
        // First-match lookup exactly matches KeyboardGeometry::substitution_cost,
        // including duplicate/aliased keys. Resolve geometry once per query,
        // rather than searching the full key list 128 * composing_length times.
        let mut targets = std::collections::HashMap::with_capacity(geometry.keys.len());
        for key in &geometry.keys {
            targets.entry(key.key).or_insert(key);
        }
        let ascii_targets: [Option<&crate::KeyGeometry>; 128] = std::array::from_fn(|c| {
            targets
                .get(&ime_key::Key::from_char(c as u8 as char))
                .copied()
        });
        let sources: Vec<_> = typed
            .iter()
            .map(|&ch| targets.get(&ime_key::Key::from_char(ch)).copied())
            .collect();
        let ascii = typed
            .iter()
            .enumerate()
            .map(|(i, &ch)| {
                let position = input.get(i).copied().unwrap_or((-1, -1));
                std::array::from_fn(|c| {
                    Self::substitution(ch, c as u8 as char, position, ascii_targets[c], sources[i])
                })
            })
            .collect();
        Self {
            typed,
            ascii,
            input,
            targets,
            sources,
        }
    }
    fn substitution(
        typed: char,
        candidate: char,
        (x, y): (i32, i32),
        target: Option<&crate::KeyGeometry>,
        source: Option<&crate::KeyGeometry>,
    ) -> f32 {
        if typed.eq_ignore_ascii_case(&candidate) {
            return 0.;
        }
        let Some(target) = target else { return 1. };
        if x >= 0 && y >= 0 {
            let dx = (x as f32 - (target.x + target.width / 2.)) / target.width.max(1.);
            let dy = (y as f32 - (target.y + target.height / 2.)) / target.height.max(1.);
            return (0.35 + (dx * dx + dy * dy).sqrt() * 0.3).clamp(0.35, 1.25);
        }
        let Some(source) = source else { return 1. };
        let dx = target.x - source.x;
        let dy = target.y - source.y;
        if dx * dx + dy * dy <= 2.1 { 0.65 } else { 1. }
    }
    fn cost(&self, i: usize, ch: char) -> f32 {
        if ch.is_ascii() {
            self.ascii[i][ch as usize]
        } else {
            Self::substitution(
                self.typed[i],
                ch,
                self.input.get(i).copied().unwrap_or((-1, -1)),
                self.targets.get(&ime_key::Key::from_char(ch)).copied(),
                self.sources[i],
            )
        }
    }
    fn measure(&self, word: &str) -> f32 {
        let mut previous: Vec<_> = (0..=self.typed.len()).map(|i| i as f32).collect();
        let mut next = previous.clone();
        for (depth, ch) in word.chars().enumerate() {
            next[0] = (depth + 1) as f32;
            for i in 0..self.typed.len() {
                next[i + 1] = (previous[i] + self.cost(i, ch))
                    .min(previous[i + 1] + 1.)
                    .min(next[i] + 1.);
            }
            std::mem::swap(&mut previous, &mut next);
        }
        previous[self.typed.len()]
    }
}

fn packed_search(
    data: &crate::packed::PackedDictionary,
    query: &str,
    input: &[(i32, i32)],
    geometry: &KeyboardGeometry,
    selected_completions: Option<Vec<usize>>,
) -> Vec<(usize, f32)> {
    use crate::packed::{Chars, State};
    let costs = Costs::new(query, input, geometry);
    let n = costs.typed.len();
    let mut rows = vec![vec![0.; n + 1]; n + 4 + data.max_extra];
    for (i, c) in rows[0].iter_mut().enumerate() {
        *c = i as f32;
    }
    let mut found = Vec::new();
    packed_visit(
        data,
        State::root(&data.words),
        0,
        &costs,
        &mut rows,
        &mut found,
    );
    let mut prefix = Some(State::root(&data.words));
    for c in query.chars() {
        prefix = prefix.and_then(|state| {
            Chars::new(&data.words, state)
                .find(|(letter, _)| *letter == c)
                .map(|(_, state)| state)
        });
    }
    if let Some(selected) = selected_completions {
        for id in selected {
            let folded = data.folded(id);
            if folded.starts_with(query) {
                found.push((id, (folded.chars().count() - n) as f32));
            } else if data.length(id).abs_diff(n) <= 2 {
                let distance = costs.measure(folded);
                if distance <= 2.25 {
                    found.push((id, distance));
                }
            }
        }
    } else if let Some(state) = prefix {
        packed_completions(data, state, n, n, &mut found);
    }
    if let Some(value) = data.contractions.get(without_apostrophes(query)) {
        for id in data.group(value) {
            let folded = data.folded(id);
            if data.length(id).abs_diff(n) <= 2 || folded.starts_with(query) {
                found.push((id, costs.measure(folded)));
            }
        }
    }
    found.sort_unstable_by_key(|&(id, _)| id);
    found.dedup_by_key(|item| item.0);
    found.sort_by(|&(a, _), &(b, _)| {
        let af = data.folded(a);
        let bf = data.folded(b);
        let ap = af.starts_with(query);
        let bp = bf.starts_with(query);
        bp.cmp(&ap)
            .then_with(|| {
                if ap && bp {
                    af.cmp(bf)
                } else {
                    data.length(a).cmp(&data.length(b))
                }
            })
            .then(a.cmp(&b))
    });
    found
}
fn packed_visit(
    data: &crate::packed::PackedDictionary,
    state: crate::packed::State,
    depth: usize,
    costs: &Costs<'_>,
    rows: &mut [Vec<f32>],
    found: &mut Vec<(usize, f32)>,
) {
    let n = costs.typed.len();
    let distance = rows[depth][n];
    if distance <= 2.25
        && let Some(value) = state.value(&data.words)
    {
        found.extend(
            data.group(value)
                .filter(|&id| data.length(id).abs_diff(n) <= 2)
                .map(|id| (id, distance)),
        );
    }
    if depth >= n + 2 + data.max_extra {
        return;
    }
    for (ch, child) in crate::packed::Chars::new(&data.words, state) {
        let (before, after) = rows.split_at_mut(depth + 1);
        let previous = &before[depth];
        let next = &mut after[0];
        next[0] = (depth + 1) as f32;
        let mut minimum = next[0];
        for i in 0..n {
            next[i + 1] = (previous[i] + costs.cost(i, ch))
                .min(previous[i + 1] + 1.)
                .min(next[i] + 1.);
            minimum = minimum.min(next[i + 1]);
        }
        if minimum <= 2.25 {
            packed_visit(data, child, depth + 1, costs, rows, found);
        }
    }
}
fn packed_completions(
    data: &crate::packed::PackedDictionary,
    state: crate::packed::State,
    depth: usize,
    length: usize,
    found: &mut Vec<(usize, f32)>,
) {
    if let Some(value) = state.value(&data.words) {
        found.extend(data.group(value).map(|id| (id, (depth - length) as f32)));
    }
    for (_, child) in crate::packed::Chars::new(&data.words, state) {
        packed_completions(data, child, depth + 1, length, found);
    }
}

#[cfg(test)]
mod geometry_cost_tests {
    #[test]
    fn cached_geometry_costs_match_public_reference_bit_for_bit() {
        let mut extended = crate::KeyboardGeometry::qwerty();
        // Duplicate keys must keep the original first-match target; Unicode
        // and aliased ASCII/control keys retain the public API's semantics.
        extended.keys.push(crate::KeyGeometry {
            key: ime_key::Key::from_char('a'),
            x: 500.,
            y: 700.,
            width: 0.,
            height: -1.,
        });
        for (i, c) in "приветκαλημέραİıéあ\n'".chars().enumerate() {
            extended.keys.push(crate::KeyGeometry {
                key: ime_key::Key::from_char(c),
                x: i as f32 * 20.,
                y: 50.,
                width: 13.,
                height: 17.,
            });
        }
        let typed = "Qwerty actuallykeyboard привет καλημέρα İıéあ\r";
        let mut candidates: Vec<_> = (0u8..=127).map(char::from).collect();
        candidates.extend("приветκαλημέραİıéあ漢字ẞßςσЙй\u{1f431}".chars());
        for geometry in [
            crate::KeyboardGeometry { keys: vec![] },
            crate::KeyboardGeometry::qwerty(),
            extended,
        ] {
            for positioned in [false, true] {
                let input: Vec<_> = typed
                    .chars()
                    .enumerate()
                    .map(|(i, _)| {
                        if positioned {
                            (i as i32 * 7, (i % 4) as i32 * 9)
                        } else {
                            (-1, -1)
                        }
                    })
                    .collect();
                let costs = super::Costs::new(typed, &input, &geometry);
                for (i, ch) in typed.chars().enumerate() {
                    for &candidate in &candidates {
                        let (x, y) = input[i];
                        let expected = geometry.substitution_cost(ch, candidate, x, y);
                        assert_eq!(
                            costs.cost(i, candidate).to_bits(),
                            expected.to_bits(),
                            "{ch}/{candidate:?}/{positioned}/{i}"
                        );
                    }
                }
            }
        }
    }
}
