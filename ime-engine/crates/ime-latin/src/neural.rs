//! Single-contact neural recognition over existing borrowed dictionary tables.
//! Typed prefixes, active partial strokes and interleaved contacts retain their
//! existing recognizers and lifecycle. No dictionary/model work on IME startup.
use crate::{
    KeyboardGeometry,
    packed::{Chars, PackedDictionary, State},
};
use ime_core::SwipeStroke;
use ime_gesture::{
    Codebook, Emissions, Graph, Key, KeyId, Search, Terminal, onnx::Model, search_graph, tcn,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};
use unicode_normalization::UnicodeNormalization;

#[cfg(test)]
thread_local! {static MODEL_ACCESSES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

#[cfg(target_os = "android")]
mod android_audit {
    use std::ffi::{CStr, CString, c_char};
    #[link(name = "android")]
    unsafe extern "C" {
        fn ATrace_isEnabled() -> bool;
        fn ATrace_beginSection(name: *const c_char);
        fn ATrace_endSection();
    }
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: i32, tag: *const c_char, text: *const c_char) -> i32;
    }
    pub struct Span(bool);
    impl Span {
        pub fn begin(name: &'static CStr) -> Self {
            let enabled = unsafe { ATrace_isEnabled() };
            if enabled {
                unsafe {
                    ATrace_beginSection(name.as_ptr());
                }
            }
            Self(enabled)
        }
    }
    impl Drop for Span {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    ATrace_endSection();
                }
            }
        }
    }
    pub fn log(priority: i32, message: &str) {
        if let Ok(message) = CString::new(message.replace('\0', " ")) {
            unsafe {
                __android_log_write(priority, c"FumoSwipe".as_ptr(), message.as_ptr());
            }
        }
    }
}
#[cfg(not(target_os = "android"))]
mod android_audit {
    pub struct Span;
    impl Span {
        pub fn begin(_name: &'static std::ffi::CStr) -> Self {
            Self
        }
    }
    pub fn log(_priority: i32, _message: &str) {}
}

fn model() -> Option<&'static Model> {
    #[cfg(test)]
    MODEL_ACCESSES.with(|n| n.set(n.get() + 1));
    static MODEL: OnceLock<Result<Model, String>> = OnceLock::new();
    MODEL
        .get_or_init(|| {
            let _initializing = android_audit::Span::begin(c"FumoNeuralModelInit");
            let result = Model::load(Arc::from(
                include_bytes!("../../../data/gesture-models/tcn-v1.ort").as_slice(),
            ));
            match &result {
                Ok(model) => android_audit::log(
                    4,
                    &format!(
                        "ready model=compose-tcn-v1 runtime={} format=ORT",
                        model.runtime_version()
                    ),
                ),
                Err(error) => android_audit::log(
                    5,
                    &format!("unavailable model=compose-tcn-v1 error={error}"),
                ),
            }
            result
        })
        .as_ref()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ime_core::{Action, Session, SwipePoint};
    use ime_session::{Decoder, Engine};
    #[test]
    fn startup_typing_stationary_and_unfinished_contacts_never_access_model() {
        MODEL_ACCESSES.with(|n| n.set(0));
        let mut engine = crate::LatinEngine::bundled(None).unwrap();
        engine.start(Session::default());
        for character in "typing".chars() {
            engine.apply(Action::text(character.to_string()));
        }
        assert_eq!(MODEL_ACCESSES.with(|n| n.get()), 0);
        engine.start(Session::default());
        let stroke = |id, finished, sliding| ime_core::SwipeStroke {
            id,
            finished,
            sliding,
            text: "a".into(),
            points: vec![
                SwipePoint {
                    x: 0.1,
                    y: 0.5,
                    time: 0,
                },
                SwipePoint {
                    x: 0.2,
                    y: 0.5,
                    time: 20,
                },
                SwipePoint {
                    x: 0.3,
                    y: 0.5,
                    time: 40,
                },
                SwipePoint {
                    x: 0.4,
                    y: 0.5,
                    time: 60,
                },
            ],
        };
        engine.apply(Action::Swipe {
            strokes: vec![stroke(1, true, false)],
        });
        engine.start(Session::default());
        engine.apply(Action::Swipe {
            strokes: vec![stroke(2, false, true)],
        });
        assert_eq!(MODEL_ACCESSES.with(|n| n.get()), 0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Cursor {
    addr: usize,
    output: u64,
    pending: char,
}
impl Cursor {
    fn state(self) -> State {
        State {
            addr: self.addr,
            output: self.output,
        }
    }
    fn from(state: State) -> Self {
        Self {
            addr: state.addr,
            output: state.output,
            pending: '\0',
        }
    }
}
struct PackedGraph<'a> {
    dictionary: &'a PackedDictionary,
    keys: BTreeMap<char, KeyId>,
    block: bool,
}
impl PackedGraph<'_> {
    fn map(&self, c: char) -> Option<(KeyId, Option<char>)> {
        if let Some(&id) = self.keys.get(&c) {
            return Some((id, None));
        }
        let expanded = match c {
            'ß' => Some(('s', 's')),
            'æ' => Some(('a', 'e')),
            'œ' => Some(('o', 'e')),
            'þ' => Some(('t', 'h')),
            _ => None,
        };
        if let Some((a, b)) = expanded {
            return self
                .keys
                .get(&a)
                .copied()
                .filter(|_| self.keys.contains_key(&b))
                .map(|id| (id, Some(b)));
        }
        let folded = c.to_string().nfd().next()?;
        let folded = match folded {
            'ø' => 'o',
            'ł' => 'l',
            'đ' | 'ð' => 'd',
            c => c,
        };
        self.keys.get(&folded).copied().map(|id| (id, None))
    }
    fn walk(&self, node: Cursor, skip: usize, visit: &mut impl FnMut(KeyId, Cursor)) {
        if node.pending != '\0' {
            if let Some(&key) = self.keys.get(&node.pending) {
                visit(
                    key,
                    Cursor {
                        pending: '\0',
                        ..node
                    },
                );
            }
            return;
        }
        for (character, state) in Chars::new(&self.dictionary.words, node.state()) {
            let next = Cursor::from(state);
            if let Some((key, pending)) = self.map(character) {
                visit(
                    key,
                    Cursor {
                        pending: pending.unwrap_or('\0'),
                        ..next
                    },
                );
            } else if skip < 8
                && (matches!(character, '\'' | '’' | '-') || character.is_ascii_digit())
            {
                self.walk(next, skip + 1, visit);
            }
        }
    }
}
impl Graph for PackedGraph<'_> {
    type Cursor = Cursor;
    fn root(&self) -> Cursor {
        Cursor::from(State::root(&self.dictionary.words))
    }
    fn children(&self, node: Cursor, visit: &mut impl FnMut(KeyId, Cursor)) {
        self.walk(node, 0, visit);
    }
    fn terminals(&self, node: Cursor, visit: &mut impl FnMut(Terminal)) {
        if node.pending != '\0' {
            return;
        }
        if let Some(value) = node.state().value(&self.dictionary.words) {
            // Case variants share a raw input path. Retain its best legal entry;
            // every returned ID still resolves to complete original spelling.
            let best =
                self.dictionary
                    .group(value)
                    .filter_map(|id| {
                        let entry = self.dictionary.entry(id);
                        (!entry.not_a_word && (!self.block || !entry.possibly_offensive))
                            .then_some((id, entry.frequency, entry.word.chars().count()))
                    })
                    .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)));
            if let Some((id, frequency, length)) = best {
                visit(Terminal {
                    entry: id as u32,
                    prior: frequency as f64,
                    surface_length: length,
                });
            }
        }
    }
}

pub(crate) fn decode(
    stroke: &SwipeStroke,
    geometry: &KeyboardGeometry,
    dictionary: &PackedDictionary,
    block: bool,
    limit: usize,
    locale: &ime_core::Locale,
) -> Option<Recognition> {
    // These are phonetic/code providers, not Latin word vocabularies. Preserve
    // their validated language recognizers until real CJK training/evaluation
    // supports transfer; English-trained weights regress nihao -> niao.
    if matches!(locale.id.language.as_str(), "ja" | "zh" | "ko") {
        return None;
    }
    // Explicit symbol-key detours are meaningful input. The released letter
    // model has no trained apostrophe class; keep the existing symbol-aware
    // curve recognizer when the contact enters that dedicated cap's core.
    // Letter-only contraction paths still use neural recognition normally.
    if geometry.keys.iter().any(|key| {
        matches!(key.key.to_char(), Some('\'' | '’'))
            && stroke.points.iter().any(|p| {
                (p.x - key.x - key.width * 0.5).abs() <= key.width * 0.3
                    && (p.y - key.y - key.height * 0.5).abs() <= key.height * 0.3
            })
    }) {
        return None;
    }
    static PROFILE: OnceLock<bool> = OnceLock::new();
    let profiling = *PROFILE.get_or_init(|| std::env::var_os("FUMO_NEURAL_PROFILE").is_some());
    let phase = std::time::Instant::now();
    let physical = geometry
        .keys
        .iter()
        .enumerate()
        .filter_map(|(id, key)| {
            let character = key.key.to_char()?;
            ime_core::is_lexical_character(character).then_some((id, key, character))
        })
        .collect::<Vec<_>>();
    if physical.len() < 2 || physical.len() > 128 || stroke.points.len() < 4 {
        return None;
    }
    let left = physical
        .iter()
        .map(|(_, k, _)| k.x)
        .fold(f32::INFINITY, f32::min);
    let top = physical
        .iter()
        .map(|(_, k, _)| k.y)
        .fold(f32::INFINITY, f32::min);
    let right = physical
        .iter()
        .map(|(_, k, _)| k.x + k.width)
        .fold(f32::NEG_INFINITY, f32::max);
    let bottom = physical
        .iter()
        .map(|(_, k, _)| k.y + k.height)
        .fold(f32::NEG_INFINITY, f32::max);
    let width = right - left;
    let height = bottom - top;
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
        return None;
    }
    let book = Codebook::with_physical_aliases(
        physical
            .iter()
            .map(|(id, k, c)| Key {
                native_id: *id as u32,
                code: c.to_string(),
                left: (k.x - left) / width,
                top: (k.y - top) / height,
                right: (k.x + k.width - left) / width,
                bottom: (k.y + k.height - top) / height,
            })
            .collect(),
    )
    .ok()?;
    let points = stroke
        .points
        .iter()
        .map(|p| tcn::Point {
            x: (p.x - left) / width,
            y: (p.y - top) / height,
            t_ms: p.time as f64,
        })
        .collect::<Vec<_>>();
    let xy = tcn::resample(&points).ok()?;
    let features = tcn::features(&xy);
    let geometry_us = phase.elapsed().as_secs_f64() * 1e6;
    let phase = std::time::Instant::now();
    let model = model()?;
    let _decoding = android_audit::Span::begin(c"FumoNeuralSwipe");
    let (coefficients, gates) = match model.infer(&features) {
        Ok(output) => output,
        Err(error) => {
            static FAILURE: OnceLock<()> = OnceLock::new();
            FAILURE.get_or_init(|| {
                android_audit::log(
                    5,
                    &format!("unavailable model=compose-tcn-v1 inference_error={error}"),
                )
            });
            return None;
        }
    };
    let inference_us = phase.elapsed().as_secs_f64() * 1e6;
    let phase = std::time::Instant::now();
    let lp = tcn::SpectralHead::new(&book)
        .emissions(&coefficients, &gates)
        .ok()?;
    let keys = book
        .physical_aliases()
        .iter()
        .enumerate()
        .filter_map(|(id, group)| {
            book.keys()[group[0]]
                .code
                .chars()
                .next()
                .map(|c| (c, id as KeyId))
        })
        .collect();
    let graph = PackedGraph {
        dictionary,
        keys,
        block,
    };
    let mut search = Search::published_tcn();
    search.candidates = 32;
    let head_us = phase.elapsed().as_secs_f64() * 1e6;
    let phase = std::time::Instant::now();
    let result = search_graph(
        &graph,
        Emissions {
            steps: 32,
            keys: book.logical_key_count(),
            values: &lp,
        },
        search,
    )
    .ok()?;
    let search_us = phase.elapsed().as_secs_f64() * 1e6;
    if profiling {
        eprintln!(
            "FUMO_NEURAL_PHASE geometry_us={geometry_us:.3} inference_us={inference_us:.3} head_us={head_us:.3} search_us={search_us:.3} expansions={} cache_hits={} cached_edges={}",
            result.expansion_calls, result.cached_expansion_hits, result.cached_edges
        );
    }
    let best = result.candidates.first()?.score;
    let mut seen = std::collections::HashSet::new();
    let ranked = result
        .candidates
        .into_iter()
        .filter_map(|candidate| {
            let id = candidate.entry as usize;
            let word = dictionary.entry(id).word.to_lowercase();
            seen.insert(word)
                .then_some((id, (best - candidate.score) as f32))
        })
        .take(limit.max(1))
        .collect::<Vec<_>>();
    (!ranked.is_empty()).then_some(Recognition {
        ranked,
        evidence: Evidence {
            values: lp,
            keys: graph.keys,
            turkish: locale.id.language.as_str() == "tr",
        },
    })
}

/// Retained only until this event's bounded learned-candidate merge completes.
/// Both bundled and custom words are evaluated by the same full CTC recurrence;
/// comparing a custom full alignment sum with a pruned beam mass would inflate it.
pub(crate) struct Recognition {
    pub ranked: Vec<(usize, f32)>,
    pub evidence: Evidence,
}
pub(crate) struct Evidence {
    values: Vec<f32>,
    keys: BTreeMap<char, KeyId>,
    turkish: bool,
}
fn add(a: f64, b: f64) -> f64 {
    if a == f64::NEG_INFINITY {
        return b;
    }
    if b == f64::NEG_INFINITY {
        return a;
    }
    let high = a.max(b);
    high + (a.min(b) - high).exp().ln_1p()
}
impl Evidence {
    fn labels(&self, word: &str) -> Option<Vec<usize>> {
        let word = if self.turkish {
            word.replace('I', "ı").replace('İ', "i").to_lowercase()
        } else {
            word.to_lowercase()
        };
        let mut labels = Vec::new();
        for c in word.chars() {
            if let Some(&key) = self.keys.get(&c) {
                labels.push(key as usize);
                continue;
            }
            let expansion = match c {
                'ß' => Some("ss"),
                'æ' => Some("ae"),
                'œ' => Some("oe"),
                'þ' => Some("th"),
                _ => None,
            };
            if let Some(expansion) = expansion {
                for c in expansion.chars() {
                    labels.push(*self.keys.get(&c)? as usize);
                }
                continue;
            }
            if matches!(c, '\'' | '’' | '-') || c.is_ascii_digit() {
                continue;
            }
            let base = c.to_string().nfd().next()?;
            let base = match base {
                'ø' => 'o',
                'ł' => 'l',
                'đ' | 'ð' => 'd',
                c => c,
            };
            labels.push(*self.keys.get(&base)? as usize);
        }
        (!labels.is_empty() && labels.len() <= 96).then_some(labels)
    }
    pub fn can_score(&self, word: &str) -> bool {
        self.labels(word).is_some_and(|labels| {
            labels.len() + labels.windows(2).filter(|pair| pair[0] == pair[1]).count()
                <= self.values.len() / (self.keys.len() + 1)
        })
    }
    pub fn score(&self, word: &str, frequency: u8) -> Option<f32> {
        let labels = self.labels(word)?;
        let blank = self.keys.len();
        let width = blank + 1;
        let states = 2 * labels.len() + 1;
        let mut previous = vec![f64::NEG_INFINITY; states];
        let mut next = previous.clone();
        previous[0] = 0.;
        for row in self.values.chunks_exact(width) {
            for state in 0..states {
                let label = if state % 2 == 0 {
                    blank
                } else {
                    labels[state / 2]
                };
                let mut mass = previous[state];
                if state > 0 {
                    mass = add(mass, previous[state - 1]);
                }
                if state > 1 && state % 2 == 1 && labels[state / 2] != labels[state / 2 - 1] {
                    mass = add(mass, previous[state - 2]);
                }
                next[state] = mass + row[label] as f64;
            }
            std::mem::swap(&mut previous, &mut next);
        }
        let mass = add(previous[states - 1], previous[states - 2]);
        let length = word.chars().count().max(1) as f64;
        let score = mass / length.powf(0.3499) + 0.0351 * frequency as f64 + 0.6065 * length;
        score.is_finite().then_some(score as f32)
    }
}

#[cfg(test)]
mod likelihood_tests {
    use super::*;
    #[test]
    fn full_ctc_likelihood_matches_exhaustive_paths_and_preserves_repeats() {
        let probabilities = [
            [0.55_f64, 0.25, 0.20],
            [0.20, 0.15, 0.65],
            [0.60, 0.25, 0.15],
        ];
        let values = probabilities
            .iter()
            .flatten()
            .map(|p| p.ln() as f32)
            .collect::<Vec<_>>();
        let evidence = Evidence {
            values,
            keys: BTreeMap::from([('a', 0), ('b', 1)]),
            turkish: false,
        };
        for word in ["a", "b", "aa", "ab", "ba", "bb", "aba"] {
            let target = word
                .chars()
                .map(|c| if c == 'a' { 0 } else { 1 })
                .collect::<Vec<_>>();
            let mut mass = 0_f64;
            for a in 0..3 {
                for b in 0..3 {
                    for c in 0..3 {
                        let path = [a, b, c];
                        let collapsed = path
                            .iter()
                            .enumerate()
                            .filter_map(|(i, &v)| {
                                (v != 2 && (i == 0 || path[i - 1] != v)).then_some(v)
                            })
                            .collect::<Vec<_>>();
                        if collapsed == target {
                            // Match f32 network emissions, not rounded source probabilities.
                            mass += (0..3)
                                .map(|i| evidence.values[i * 3 + path[i]] as f64)
                                .sum::<f64>()
                                .exp();
                        }
                    }
                }
            }
            let length = word.len() as f64;
            let expected = (mass.ln() / length.powf(0.3499) + 0.6065 * length) as f32;
            let actual = evidence.score(word, 0);
            if mass == 0. {
                assert!(actual.is_none(), "{word}");
            } else {
                assert!(
                    (actual.unwrap() - expected).abs() < 1e-6,
                    "{word}: {actual:?} vs {expected}"
                );
            }
        }
    }
    #[test]
    fn custom_and_bundled_spellings_use_identical_likelihood_and_prior_units() {
        let evidence = Evidence {
            values: vec![
                (0.7_f32).ln(),
                (0.3_f32).ln(),
                (0.2_f32).ln(),
                (0.8_f32).ln(),
                (0.8_f32).ln(),
                (0.2_f32).ln(),
            ],
            keys: BTreeMap::from([('s', 0)]),
            turkish: false,
        };
        assert_eq!(evidence.labels("ß"), Some(vec![0, 0]));
        assert_eq!(evidence.labels("ss"), Some(vec![0, 0]));
        assert_eq!(evidence.score("SS", 200), evidence.score("ss", 200));
        let low = evidence.score("ss", 0).unwrap();
        let high = evidence.score("ss", 100).unwrap();
        assert!((high - low - 3.51).abs() < 1e-5);
    }
}
