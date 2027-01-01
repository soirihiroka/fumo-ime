//! Language-neutral boundary between a spatial model and language conversion.
//!
//! This crate does not initialize a model, load dictionaries, render, or commit
//! editor text. An owner lazily supplies emissions for one completed contact.
//! The language engine retains composition/cancellation, multi-contact handling,
//! conversion, personalization and flick/toggle behavior. Key indices are dense
//! indices into the supplied runtime geometry, not English character classes.
use std::collections::{BTreeMap, BTreeSet, HashMap};
#[cfg(feature = "onnx")]
pub mod onnx;
pub mod tcn;

pub type KeyId = u16;
pub type EntryId = u32;
const NEG: f64 = f64::NEG_INFINITY;

#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    /// Stable native layout index, independent of the dense model index.
    pub native_id: u32,
    /// Physical input code, e.g. `a`, `ㄱ`, `ㄅ`, `3`; never final CJK text.
    pub code: String,
    /// Physical rectangle in a single coordinate system shared with the trace.
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug)]
pub struct Codebook {
    keys: Vec<Key>,
    aliases: Vec<Vec<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Geometry,
    DuplicateCode,
    UnknownCode(char),
    KeyOutOfRange,
    EmptySequence,
    InvalidPrior,
    Emissions,
    SearchLimits,
}

impl Codebook {
    pub fn new(keys: Vec<Key>) -> Result<Self, Error> {
        Self::build(keys, false)
    }
    /// Explicit split-key policy: duplicate physical keys with the same input
    /// code are alternative centers, never whichever key was inserted last.
    pub fn with_physical_aliases(keys: Vec<Key>) -> Result<Self, Error> {
        Self::build(keys, true)
    }
    fn build(keys: Vec<Key>, allow_aliases: bool) -> Result<Self, Error> {
        if keys.is_empty() || keys.len() > 128 {
            return Err(Error::Geometry);
        }
        let mut ids = BTreeSet::new();
        let mut codes = BTreeMap::<&str, usize>::new();
        let mut aliases = Vec::<Vec<usize>>::new();
        for (physical, k) in keys.iter().enumerate() {
            if k.code.is_empty()
                || !ids.insert(k.native_id)
                || ![k.left, k.top, k.right, k.bottom]
                    .iter()
                    .all(|v| v.is_finite())
                || k.right <= k.left
                || k.bottom <= k.top
            {
                return Err(Error::Geometry);
            }
            if let Some(&logical) = codes.get(k.code.as_str()) {
                if !allow_aliases {
                    return Err(Error::DuplicateCode);
                }
                aliases[logical].push(physical);
            } else {
                codes.insert(k.code.as_str(), aliases.len());
                aliases.push(vec![physical]);
            }
        }
        Ok(Self { keys, aliases })
    }
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }
    pub fn logical_key_count(&self) -> usize {
        self.aliases.len()
    }
    pub fn physical_aliases(&self) -> &[Vec<usize>] {
        &self.aliases
    }
    /// Strict scalar mapping for already-normalized language input codes.
    /// Language-specific case folding/romanization stays with the caller.
    pub fn encode_chars(&self, codes: &str) -> Result<Vec<KeyId>, Error> {
        codes
            .chars()
            .map(|c| {
                self.aliases
                    .iter()
                    .position(|group| {
                        let k = &self.keys[group[0]];
                        let mut it = k.code.chars();
                        it.next() == Some(c) && it.next().is_none()
                    })
                    .map(|i| i as KeyId)
                    .ok_or(Error::UnknownCode(c))
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelPolicy {
    /// Standard CTC: adjacent repeated codes need a separating blank.
    PreserveRepeats,
    /// The released OpenSwipe v1 checkpoint was trained on collapsed visits.
    /// This collapses SEARCH labels only; full original terminal codes remain.
    CollapseAdjacentVisits,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub codes: Vec<KeyId>,
    /// Complete canonical reading, including repeated consonants/vowels/tones.
    pub reading: String,
    pub text: String,
    /// External language prior. Scoring declares its units explicitly: a log
    /// prior for LogProbability, publisher frequency units for PublishedTcn.
    pub prior: f64,
}

#[derive(Default, Debug)]
struct Node {
    children: BTreeMap<KeyId, usize>,
    terminals: Vec<EntryId>,
    best_prior: f64,
    depth: usize,
}

#[derive(Debug)]
pub struct Lexicon {
    entries: Vec<Entry>,
    nodes: Vec<Node>,
    keys: usize,
    policy: LabelPolicy,
}

impl Lexicon {
    /// Build offline or on an owning worker, never on the rendering thread.
    /// A production packed-trie adapter may expose the same search contract.
    pub fn new(keys: usize, policy: LabelPolicy, entries: Vec<Entry>) -> Result<Self, Error> {
        if keys == 0 || keys > 128 {
            return Err(Error::Geometry);
        }
        let mut nodes = vec![Node {
            best_prior: NEG,
            ..Node::default()
        }];
        for (id, entry) in entries.iter().enumerate() {
            if entry.codes.is_empty() || entry.codes.len() > 128 {
                return Err(Error::EmptySequence);
            }
            if !entry.prior.is_finite() {
                return Err(Error::InvalidPrior);
            }
            let mut at = 0;
            let mut last = None;
            nodes[at].best_prior = nodes[at].best_prior.max(entry.prior);
            for &code in &entry.codes {
                if code as usize >= keys {
                    return Err(Error::KeyOutOfRange);
                }
                if policy == LabelPolicy::CollapseAdjacentVisits && last == Some(code) {
                    continue;
                }
                last = Some(code);
                let next = if let Some(&next) = nodes[at].children.get(&code) {
                    next
                } else {
                    let next = nodes.len();
                    nodes.push(Node {
                        best_prior: NEG,
                        depth: nodes[at].depth + 1,
                        ..Node::default()
                    });
                    nodes[at].children.insert(code, next);
                    next
                };
                at = next;
                nodes[at].best_prior = nodes[at].best_prior.max(entry.prior);
            }
            // Several distinct full readings may share a collapsed model path.
            nodes[at].terminals.push(id as EntryId);
        }
        Ok(Self {
            entries,
            nodes,
            keys,
            policy,
        })
    }
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(id as usize)
    }
    pub fn policy(&self) -> LabelPolicy {
        self.policy
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Row-major normalized log probabilities: T rows × (K physical keys + blank).
/// Blank is column K. Frame sampling/features remain model-specific.
pub struct Emissions<'a> {
    pub steps: usize,
    pub keys: usize,
    pub values: &'a [f32],
}

#[derive(Clone, Copy, Debug)]
pub struct Search {
    pub beam: usize,
    pub keys_per_step: usize,
    pub candidates: usize,
    pub scoring: Scoring,
}
#[derive(Clone, Copy, Debug)]
pub enum Scoring {
    LogProbability {
        prior_weight: f64,
    },
    /// The pinned English checkpoint's length-aware search/ranking constants.
    /// Kept explicit; changing language does not imply they were validated there.
    PublishedTcn,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            beam: 48,
            keys_per_step: 8,
            candidates: 10,
            scoring: Scoring::LogProbability { prior_weight: 0.06 },
        }
    }
}
impl Search {
    pub fn published_tcn() -> Self {
        Self {
            beam: 100,
            keys_per_step: 128,
            candidates: 10,
            scoring: Scoring::PublishedTcn,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub entry: EntryId,
    pub log_path: f64,
    pub score: f64,
}

#[derive(Default, Debug)]
pub struct SearchResult {
    pub candidates: Vec<Candidate>,
    pub peak_states: usize,
    pub transitions: usize,
    pub expansion_calls: usize,
    pub cached_expansion_hits: usize,
    pub cached_edges: usize,
}

/// Read-only lexicon boundary. Implementations can borrow an existing packed
/// dictionary/FST and materialize only final candidates; no whole-trie decoding.
/// Children are already mapped to model/logical keys by the language adapter.
pub trait Graph {
    type Cursor: Copy + Ord + std::hash::Hash;
    fn root(&self) -> Self::Cursor;
    fn children(&self, node: Self::Cursor, visit: &mut impl FnMut(KeyId, Self::Cursor));
    fn terminals(&self, node: Self::Cursor, visit: &mut impl FnMut(Terminal));
    fn best_prior(&self, _node: Self::Cursor) -> f64 {
        0.
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Terminal {
    pub entry: EntryId,
    pub prior: f64,
    pub surface_length: usize,
}
impl Graph for Lexicon {
    type Cursor = usize;
    fn root(&self) -> usize {
        0
    }
    fn children(&self, node: usize, visit: &mut impl FnMut(KeyId, usize)) {
        for (&key, &next) in &self.nodes[node].children {
            visit(key, next);
        }
    }
    fn terminals(&self, node: usize, visit: &mut impl FnMut(Terminal)) {
        for &entry in &self.nodes[node].terminals {
            let payload = &self.entries[entry as usize];
            visit(Terminal {
                entry,
                prior: payload.prior,
                surface_length: payload.text.chars().count(),
            });
        }
    }
    fn best_prior(&self, node: usize) -> f64 {
        self.nodes[node].best_prior
    }
}
#[derive(Clone, Copy)]
struct State<C> {
    node: C,
    depth: usize,
    last: Option<KeyId>,
    blank: f64,
    nonblank: f64,
    rank: f64,
}
fn add(a: f64, b: f64) -> f64 {
    if a == NEG {
        return b;
    }
    if b == NEG {
        return a;
    }
    let high = a.max(b);
    high + (-(a - b).abs()).exp().ln_1p()
}
fn update<C: Copy + Ord + std::hash::Hash>(
    states: &mut HashMap<C, State<C>>,
    node: C,
    depth: usize,
    last: Option<KeyId>,
    blank: bool,
    value: f64,
) {
    if value == NEG {
        return;
    }
    let state = states.entry(node).or_insert(State {
        node,
        depth,
        last,
        blank: NEG,
        nonblank: NEG,
        rank: 0.,
    });
    debug_assert_eq!(state.last, last);
    debug_assert_eq!(state.depth, depth);
    let target = if blank {
        &mut state.blank
    } else {
        &mut state.nonblank
    };
    *target = add(*target, value);
}

/// Bounded CTC search over either an owned or immutable externally packed graph.
/// Beam/key truncation is explicit and approximate, never described as exhaustive.
pub fn search_graph<G: Graph>(
    graph: &G,
    e: Emissions<'_>,
    cfg: Search,
) -> Result<SearchResult, Error> {
    search_impl::<true, G>(graph, e, cfg)
}
fn search_impl<const CACHE: bool, G: Graph>(
    graph: &G,
    e: Emissions<'_>,
    cfg: Search,
) -> Result<SearchResult, Error> {
    if e.keys == 0
        || e.keys > 128
        || e.steps == 0
        || e.steps > 512
        || e.values.len() != e.steps * (e.keys + 1)
        || e.values.chunks(e.keys + 1).any(|r| {
            r.iter()
                .any(|v| v.is_nan() || *v == f32::INFINITY || *v > 0.001)
                || !r.iter().any(|v| v.is_finite())
        })
    {
        return Err(Error::Emissions);
    }
    if cfg.beam == 0
        || cfg.beam > 256
        || cfg.keys_per_step == 0
        || cfg.keys_per_step > 128
        || cfg.candidates == 0
        || cfg.candidates > 32
        || matches!(cfg.scoring,Scoring::LogProbability{prior_weight}if !prior_weight.is_finite()||prior_weight<0.)
    {
        return Err(Error::SearchLimits);
    }
    let mut states = vec![State {
        node: graph.root(),
        depth: 0,
        last: None,
        blank: 0.,
        nonblank: NEG,
        rank: 0.,
    }];
    let divisor = std::array::from_fn::<f64, 513, _>(|depth| (depth.max(1) as f64).powf(0.2582));
    let mut result = SearchResult::default();
    // Pure immutable graph expansions repeat across blank/repeat frames. Bound
    // this per-contact cache by BOTH entries and edges; overflow uses the exact
    // original walker, never a truncated candidate list or persistent cache.
    let mut cache = HashMap::<G::Cursor, Vec<(KeyId, G::Cursor)>>::new();
    let mut next = HashMap::<G::Cursor, State<G::Cursor>>::with_capacity(cfg.beam * 4);
    for row in e.values.chunks(e.keys + 1) {
        let mut allowed = [true; 128];
        if cfg.keys_per_step < e.keys {
            allowed.fill(false);
            let mut keys = (0..e.keys).collect::<Vec<_>>();
            keys.sort_by(|a, b| row[*b].total_cmp(&row[*a]).then(a.cmp(b)));
            for key in keys.into_iter().take(cfg.keys_per_step) {
                allowed[key] = true;
            }
        }
        next.clear();
        for state in &states {
            let total = add(state.blank, state.nonblank);
            update(
                &mut next,
                state.node,
                state.depth,
                state.last,
                true,
                total + row[e.keys] as f64,
            );
            if let Some(last) = state.last {
                update(
                    &mut next,
                    state.node,
                    state.depth,
                    state.last,
                    false,
                    state.nonblank + row[last as usize] as f64,
                );
            }
            let mut expand = |key: KeyId, child: G::Cursor| {
                if key as usize >= e.keys || !allowed[key as usize] {
                    return;
                }
                let source = if state.last == Some(key) {
                    state.blank
                } else {
                    total
                };
                update(
                    &mut next,
                    child,
                    state.depth + 1,
                    Some(key),
                    false,
                    source + row[key as usize] as f64,
                );
                result.transitions += 1;
            };
            if CACHE && let Some(children) = cache.get(&state.node) {
                for &(key, child) in children {
                    expand(key, child);
                }
                result.cached_expansion_hits += 1;
            } else {
                let mut children = Vec::new();
                let mut overflow = false;
                graph.children(state.node, &mut |key, child| {
                    expand(key, child);
                    if CACHE && !overflow {
                        if children.len() < 512 {
                            children.push((key, child));
                        } else {
                            overflow = true;
                        }
                    }
                });
                result.expansion_calls += 1;
                if CACHE
                    && !overflow
                    && cache.len() < 4096
                    && result.cached_edges + children.len() <= 32768
                {
                    result.cached_edges += children.len();
                    cache.insert(state.node, children);
                }
            }
        }
        states.clear();
        states.extend(next.values().copied().map(|mut state| {
            let path = add(state.blank, state.nonblank);
            state.rank = match cfg.scoring {
                Scoring::LogProbability { prior_weight } => {
                    path + prior_weight * graph.best_prior(state.node)
                }
                Scoring::PublishedTcn => path / divisor[state.depth] + 0.9722 * state.depth as f64,
            };
            state
        }));
        states.sort_by(|a, b| b.rank.total_cmp(&a.rank).then(a.node.cmp(&b.node)));
        states.truncate(cfg.beam);
        result.peak_states = result.peak_states.max(states.len());
    }
    for state in states {
        let log_path = add(state.blank, state.nonblank);
        graph.terminals(state.node, &mut |payload| {
            let score = match cfg.scoring {
                Scoring::LogProbability { prior_weight } => log_path + prior_weight * payload.prior,
                Scoring::PublishedTcn => {
                    let length = payload.surface_length.max(1) as f64;
                    log_path / length.powf(0.3499) + 0.0351 * payload.prior + 0.6065 * length
                }
            };
            result.candidates.push(Candidate {
                entry: payload.entry,
                log_path,
                score,
            });
        });
    }
    result
        .candidates
        .sort_by(|a, b| b.score.total_cmp(&a.score).then(a.entry.cmp(&b.entry)));
    result.candidates.truncate(cfg.candidates);
    Ok(result)
}
impl Lexicon {
    pub fn search(&self, e: Emissions<'_>, cfg: Search) -> Result<SearchResult, Error> {
        if e.keys != self.keys {
            return Err(Error::Emissions);
        }
        search_graph(self, e, cfg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(codes: &[KeyId], reading: &str, text: &str) -> Entry {
        Entry {
            codes: codes.to_vec(),
            reading: reading.into(),
            text: text.into(),
            prior: 0.,
        }
    }
    fn cfg() -> Search {
        Search {
            beam: 256,
            keys_per_step: 128,
            candidates: 32,
            scoring: Scoring::LogProbability { prior_weight: 0. },
        }
    }
    #[test]
    fn unicode_geometry_has_no_latin_class_restriction() {
        let codes = ["ㄱ", "ㄅ", "3", "ˊ", "あ"];
        let book = Codebook::new(
            codes
                .iter()
                .enumerate()
                .map(|(i, c)| Key {
                    native_id: 50 + i as u32,
                    code: (*c).into(),
                    left: i as f32,
                    top: 0.,
                    right: i as f32 + 0.8,
                    bottom: 1.,
                })
                .collect(),
        )
        .unwrap();
        assert_eq!(book.encode_chars("ㄱㄅ3ˊあ").unwrap(), vec![0, 1, 2, 3, 4]);
        assert_eq!(book.encode_chars("a"), Err(Error::UnknownCode('a')));
    }
    #[test]
    fn collapsed_korean_japanese_chinese_aliases_keep_full_original_payload() {
        for (a, b, text_a, text_b) in [
            ("gkrry", "gkry", "학교", "하교"),
            ("konnichiha", "konichiha", "こんにちは", "こにちは"),
            ("3334", "334", "字一", "字二"),
        ] {
            let mut chars = a.chars().chain(b.chars()).collect::<Vec<_>>();
            chars.sort();
            chars.dedup();
            let encode = |s: &str| {
                s.chars()
                    .map(|c| chars.iter().position(|v| *v == c).unwrap() as KeyId)
                    .collect::<Vec<_>>()
            };
            let original = encode(a);
            let mut path = original.clone();
            path.dedup();
            let lex = Lexicon::new(
                chars.len(),
                LabelPolicy::CollapseAdjacentVisits,
                vec![entry(&original, a, text_a), entry(&encode(b), b, text_b)],
            )
            .unwrap();
            let mut values = vec![f32::NEG_INFINITY; path.len() * (chars.len() + 1)];
            for (t, key) in path.iter().enumerate() {
                values[t * (chars.len() + 1) + *key as usize] = 0.;
            }
            let out = lex
                .search(
                    Emissions {
                        steps: path.len(),
                        keys: chars.len(),
                        values: &values,
                    },
                    cfg(),
                )
                .unwrap();
            assert_eq!(out.candidates.len(), 2);
            assert_eq!(lex.entry(out.candidates[0].entry).unwrap().codes, original);
            assert_eq!(lex.entry(out.candidates[0].entry).unwrap().reading, a);
            assert_eq!(lex.entry(out.candidates[0].entry).unwrap().text, text_a);
            assert_eq!(lex.entry(out.candidates[1].entry).unwrap().reading, b);
        }
    }
    #[test]
    fn standard_ctc_separates_repeats_only_with_blank() {
        let lex = Lexicon::new(
            1,
            LabelPolicy::PreserveRepeats,
            vec![entry(&[0], "a", "a"), entry(&[0, 0], "aa", "aa")],
        )
        .unwrap();
        let no_blank = [0., f32::NEG_INFINITY, 0., f32::NEG_INFINITY];
        let out = lex
            .search(
                Emissions {
                    steps: 2,
                    keys: 1,
                    values: &no_blank,
                },
                cfg(),
            )
            .unwrap();
        assert_eq!(
            out.candidates.iter().map(|c| c.entry).collect::<Vec<_>>(),
            vec![0]
        );
        let blank = [
            0.,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            0.,
            0.,
            f32::NEG_INFINITY,
        ];
        let out = lex
            .search(
                Emissions {
                    steps: 3,
                    keys: 1,
                    values: &blank,
                },
                cfg(),
            )
            .unwrap();
        assert_eq!(out.candidates[0].entry, 1);
    }
    #[test]
    fn exhaustive_small_path_oracle_matches_prefix_ctc_probabilities() {
        let lex = Lexicon::new(
            2,
            LabelPolicy::PreserveRepeats,
            vec![
                entry(&[0], "a", "a"),
                entry(&[1], "b", "b"),
                entry(&[0, 0], "aa", "aa"),
                entry(&[0, 1], "ab", "ab"),
                entry(&[1, 0], "ba", "ba"),
            ],
        )
        .unwrap();
        let probabilities = [
            [0.6_f32, 0.25, 0.15],
            [0.2, 0.3, 0.5],
            [0.45, 0.4, 0.15],
            [0.3, 0.2, 0.5],
        ];
        let values = probabilities
            .iter()
            .flatten()
            .map(|p| p.ln())
            .collect::<Vec<_>>();
        let out = lex
            .search(
                Emissions {
                    steps: 4,
                    keys: 2,
                    values: &values,
                },
                cfg(),
            )
            .unwrap();
        let mut sums = vec![0_f32; lex.len()];
        for mut number in 0..3usize.pow(4) {
            let mut emitted = Vec::new();
            let mut last = None;
            let mut p = 1.;
            for row in probabilities {
                let key = number % 3;
                number /= 3;
                p *= row[key];
                if key != 2 && last != Some(key) {
                    emitted.push(key as KeyId);
                }
                last = Some(key);
            }
            for (i, e) in lex.entries.iter().enumerate() {
                if e.codes == emitted {
                    sums[i] += p;
                }
            }
        }
        assert_eq!(out.candidates.len(), lex.len());
        for candidate in out.candidates {
            assert!(
                (candidate.log_path.exp() - sums[candidate.entry as usize] as f64).abs() < 1e-6
            );
        }
    }
    #[test]
    fn bounded_states_and_no_cross_contact_search_history() {
        let lex = Lexicon::new(
            2,
            LabelPolicy::PreserveRepeats,
            (0..32)
                .map(|i| {
                    entry(
                        &(0..5).map(|j| ((i >> j) & 1) as KeyId).collect::<Vec<_>>(),
                        "code",
                        "字",
                    )
                })
                .collect(),
        )
        .unwrap();
        let values = vec![(1_f32 / 3.).ln(); 128 * 3];
        let config = Search {
            beam: 4,
            candidates: 3,
            ..Search::default()
        };
        let a = lex
            .search(
                Emissions {
                    steps: 128,
                    keys: 2,
                    values: &values,
                },
                config,
            )
            .unwrap();
        let b = lex
            .search(
                Emissions {
                    steps: 128,
                    keys: 2,
                    values: &values,
                },
                config,
            )
            .unwrap();
        assert!(a.peak_states <= 4);
        assert_eq!(a.candidates, b.candidates);
        assert!(a.candidates.len() <= 3);
        let bad = [f32::NAN, 0., 0.];
        assert!(matches!(
            lex.search(
                Emissions {
                    steps: 1,
                    keys: 2,
                    values: &bad
                },
                cfg()
            ),
            Err(Error::Emissions)
        ));
    }
    #[test]
    fn cached_expansions_preserve_every_candidate_score_and_contact_isolation() {
        let lex = Lexicon::new(
            2,
            LabelPolicy::PreserveRepeats,
            vec![
                entry(&[0], "a", "a"),
                entry(&[0, 0], "aa", "aa"),
                entry(&[0, 1], "ab", "ab"),
                entry(&[1, 0], "ba", "ba"),
            ],
        )
        .unwrap();
        let values = vec![(1_f32 / 3.).ln(); 32 * 3];
        let e = || Emissions {
            steps: 32,
            keys: 2,
            values: &values,
        };
        let scalar = search_impl::<false, _>(&lex, e(), Search::published_tcn()).unwrap();
        let cached = search_impl::<true, _>(&lex, e(), Search::published_tcn()).unwrap();
        let bits = |r: &SearchResult| {
            r.candidates
                .iter()
                .map(|c| (c.entry, c.log_path.to_bits(), c.score.to_bits()))
                .collect::<Vec<_>>()
        };
        assert_eq!(bits(&scalar), bits(&cached));
        assert_eq!(scalar.transitions, cached.transitions);
        assert!(cached.cached_expansion_hits > 0);
        assert!(cached.expansion_calls < scalar.expansion_calls);
        assert!(cached.cached_edges <= 32768);
        let next = search_impl::<true, _>(&lex, e(), Search::published_tcn()).unwrap();
        assert_eq!(next.expansion_calls, cached.expansion_calls);
        assert_eq!(bits(&next), bits(&cached));
    }
    #[test]
    fn overwide_graph_expansion_uses_exact_uncached_fallback() {
        struct Wide;
        impl Graph for Wide {
            type Cursor = usize;
            fn root(&self) -> usize {
                0
            }
            fn children(&self, node: usize, visit: &mut impl FnMut(KeyId, usize)) {
                if node == 0 {
                    for i in 1..601 {
                        visit((i % 2) as KeyId, i);
                    }
                }
            }
            fn terminals(&self, node: usize, visit: &mut impl FnMut(Terminal)) {
                if node > 0 {
                    visit(Terminal {
                        entry: node as u32,
                        prior: 0.,
                        surface_length: 1,
                    });
                }
            }
        }
        let values = vec![(1_f32 / 3.).ln(); 4 * 3];
        let e = || Emissions {
            steps: 4,
            keys: 2,
            values: &values,
        };
        let scalar = search_impl::<false, _>(&Wide, e(), Search::published_tcn()).unwrap();
        let cached = search_impl::<true, _>(&Wide, e(), Search::published_tcn()).unwrap();
        assert_eq!(scalar.candidates, cached.candidates);
        assert_eq!(scalar.transitions, cached.transitions);
        assert_eq!(cached.cached_edges, 0);
    }
}
