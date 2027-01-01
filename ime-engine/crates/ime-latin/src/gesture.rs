//! Ordered stroke recognition using the AOSP vocabulary.
//! Single-finger curves and interleaved two-finger words use separate decoders.
//! A composition retains its mode across contact lifts.
use crate::{KeyboardGeometry, LexicalEntry};
use ime_core::SwipeStroke;
use std::collections::HashMap;

#[path = "gesture_interleaved.rs"]
mod interleaved;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum GestureMode {
    #[default]
    Single,
    Interleaved,
}

#[derive(Clone, Copy)]
pub(crate) struct GestureRequest<'a> {
    pub strokes: &'a [SwipeStroke],
    pub prefix: &'a str,
    pub geometry: &'a KeyboardGeometry,
    pub block_offensive: bool,
    pub limit: usize,
    pub mode: GestureMode,
    pub locale: &'a ime_core::Locale,
}

pub(crate) fn folded(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    if c == '’' {
        return '\'';
    }
    let lower = c.to_lowercase().next().unwrap_or(c);
    let mut first = None;
    unicode_normalization::char::decompose_canonical(lower, |part| {
        if first.is_none() {
            first = Some(part);
        }
    });
    first.unwrap_or(c)
}

#[derive(Debug, Clone, Default)]
struct Node {
    edges: Vec<(char, usize)>,
    words: Vec<usize>,
    letter: char,
}

#[derive(Debug, Clone)]
pub(crate) struct GestureLexicon {
    storage: Storage,
}
#[derive(Debug, Clone)]
enum Storage {
    Owned {
        nodes: Vec<Node>,
        initials: HashMap<char, Vec<usize>>,
    },
    Packed(std::sync::Arc<crate::packed::PackedDictionary>),
}
#[derive(Clone, Copy, Debug)]
struct Cursor {
    id: usize,
    state: crate::packed::State,
    letter: char,
}
impl PartialEq for Cursor {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Cursor {}
impl PartialOrd for Cursor {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Cursor {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
// Packed traversal stores its four UTF-8 frames inline. Boxing it would
// allocate for each expanded node in the gesture search.
#[expect(
    clippy::large_enum_variant,
    reason = "keep trie traversal allocation-free"
)]
enum Edges<'a> {
    Owned {
        edges: std::slice::Iter<'a, (char, usize)>,
        nodes: &'a [Node],
    },
    Packed {
        chars: crate::packed::Chars<'a>,
        data: &'a crate::packed::PackedDictionary,
    },
}
impl Iterator for Edges<'_> {
    type Item = (char, Cursor);
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Owned { edges, nodes } => edges.next().map(|(c, id)| {
                (
                    *c,
                    Cursor {
                        id: *id,
                        state: Default::default(),
                        letter: nodes[*id].letter,
                    },
                )
            }),
            Self::Packed { chars, data } => chars.next().map(|(c, state)| {
                (
                    c,
                    Cursor {
                        id: state.value(&data.gesture).expect("compiled gesture prefix") as usize,
                        state,
                        letter: c,
                    },
                )
            }),
        }
    }
}

impl GestureLexicon {
    pub fn new(entries: &[LexicalEntry]) -> Self {
        let mut nodes = vec![Node::default()];
        let mut initials: HashMap<char, Vec<usize>> = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            let mut node = 0;
            if !entry
                .word
                .chars()
                .all(|c| ime_core::is_lexical_character(c) || matches!(c, '\'' | '’'))
            {
                continue;
            }
            if let Some(first) = entry.word.chars().next() {
                initials.entry(folded(first)).or_default().push(index);
            }
            for letter in entry.word.chars().map(folded) {
                node = if let Some((_, next)) = nodes[node].edges.iter().find(|(c, _)| *c == letter)
                {
                    *next
                } else {
                    let next = nodes.len();
                    nodes.push(Node {
                        letter,
                        ..Default::default()
                    });
                    nodes[node].edges.push((letter, next));
                    next
                };
            }
            nodes[node].words.push(index);
        }
        Self {
            storage: Storage::Owned { nodes, initials },
        }
    }

    pub(crate) fn recognize(
        &self,
        request: GestureRequest<'_>,
        entries: crate::packed::Vocabulary<'_>,
    ) -> Recognition {
        #[cfg(feature = "neural")]
        let GestureRequest {
            strokes,
            prefix,
            geometry,
            block_offensive,
            limit,
            mode,
            locale,
        } = request;
        #[cfg(feature = "neural")]
        if mode == GestureMode::Single
            && strokes.len() == 1
            && strokes[0].sliding
            && prefix.is_empty()
            && strokes[0].finished
            && let Storage::Packed(data) = &self.storage
            && let Some(result) =
                crate::neural::decode(&strokes[0], geometry, data, block_offensive, limit, locale)
        {
            return Recognition {
                ranked: result.ranked,
                neural: Some(result.evidence),
            };
        }
        Recognition {
            ranked: self.decode_geometric(request, entries),
            #[cfg(feature = "neural")]
            neural: None,
        }
    }

    pub(crate) fn decode_geometric(
        &self,
        request: GestureRequest<'_>,
        entries: crate::packed::Vocabulary<'_>,
    ) -> Vec<(usize, f32)> {
        let GestureRequest {
            strokes,
            prefix,
            geometry,
            block_offensive,
            limit,
            mode,
            locale,
        } = request;
        if mode == GestureMode::Single && strokes.len() == 1 && strokes[0].sliding {
            let raw_initial = prefix
                .chars()
                .next()
                .or_else(|| strokes[0].text.chars().next());
            let initial = raw_initial.map(folded);
            let turkish = locale.id.language.as_str() == "tr";
            let extra = if turkish && matches!(raw_initial, Some('I' | 'ı')) {
                self.initials(if initial == Some('ı') { 'i' } else { 'ı' })
            } else {
                crate::packed::Ids::One(None)
            };
            super::gesture_curve::decode(
                &strokes[0],
                prefix,
                geometry,
                entries,
                initial
                    .map_or(crate::packed::Ids::One(None), |c| self.initials(c))
                    .chain(extra),
                super::gesture_curve::Scoring {
                    block_offensive,
                    limit,
                    turkish,
                },
            )
        } else {
            interleaved::decode(
                self,
                strokes,
                prefix,
                geometry,
                entries,
                block_offensive,
                limit,
            )
        }
    }
}

impl GestureLexicon {
    pub(crate) fn packed(data: std::sync::Arc<crate::packed::PackedDictionary>) -> Self {
        Self {
            storage: Storage::Packed(data),
        }
    }
    fn root(&self) -> Cursor {
        match &self.storage {
            Storage::Owned { .. } => Cursor {
                id: 0,
                state: Default::default(),
                letter: '\0',
            },
            Storage::Packed(data) => Cursor {
                id: 0,
                state: crate::packed::State::root(&data.gesture),
                letter: '\0',
            },
        }
    }
    fn edges(&self, node: Cursor) -> Edges<'_> {
        match &self.storage {
            Storage::Owned { nodes, .. } => Edges::Owned {
                edges: nodes[node.id].edges.iter(),
                nodes,
            },
            Storage::Packed(data) => Edges::Packed {
                chars: crate::packed::Chars::new(&data.gesture, node.state),
                data,
            },
        }
    }
    fn words(&self, node: Cursor) -> crate::packed::Ids<'_> {
        match &self.storage {
            Storage::Owned { nodes, .. } => crate::packed::Ids::Owned(nodes[node.id].words.iter()),
            Storage::Packed(data) => data
                .terminals
                .get((node.id as u32).to_be_bytes())
                .map_or(crate::packed::Ids::One(None), |value| data.group(value)),
        }
    }
    fn initials(&self, c: char) -> crate::packed::Ids<'_> {
        match &self.storage {
            Storage::Owned { initials, .. } => initials
                .get(&c)
                .map_or(crate::packed::Ids::One(None), |ids| {
                    crate::packed::Ids::Owned(ids.iter())
                }),
            Storage::Packed(data) => {
                let mut key = [0; 4];
                data.initials
                    .get(c.encode_utf8(&mut key).as_bytes())
                    .map_or(crate::packed::Ids::One(None), |value| data.group(value))
            }
        }
    }
}
#[cfg(feature = "source-data")]
impl GestureLexicon {
    pub(crate) fn source_node_count(&self) -> usize {
        let Storage::Owned { nodes, .. } = &self.storage else {
            panic!("source generator needs owned dictionary")
        };
        nodes.len()
    }
    pub(crate) fn source_edges(&self, node: usize) -> &[(char, usize)] {
        let Storage::Owned { nodes, .. } = &self.storage else {
            panic!("source generator")
        };
        &nodes[node].edges
    }
    pub(crate) fn source_words(&self, node: usize) -> &[usize] {
        let Storage::Owned { nodes, .. } = &self.storage else {
            panic!("source generator")
        };
        &nodes[node].words
    }
    pub(crate) fn source_initials(&self) -> Vec<(char, &[usize])> {
        let Storage::Owned { initials, .. } = &self.storage else {
            panic!("source generator")
        };
        initials
            .iter()
            .map(|(c, ids)| (*c, ids.as_slice()))
            .collect()
    }
}

/// Recognition scale is local to one event. Never mix a geometric distance with
/// a neural log likelihood; optional learned proposals share this event's CTC.
pub(crate) struct Recognition {
    pub ranked: Vec<(usize, f32)>,
    #[cfg(feature = "neural")]
    pub neural: Option<crate::neural::Evidence>,
}

#[cfg(test)]
mod fold_oracle {
    #[test]
    fn scalar_normalization_equals_previous_nfd_algorithm() {
        use unicode_normalization::UnicodeNormalization;
        for scalar in 0..=0x10ffff {
            let Some(c) = char::from_u32(scalar) else {
                continue;
            };
            let expected = if c.is_ascii() {
                c.to_ascii_lowercase()
            } else if c == '’' {
                '\''
            } else {
                c.to_lowercase()
                    .next()
                    .unwrap_or(c)
                    .to_string()
                    .nfd()
                    .next()
                    .unwrap_or(c)
            };
            assert_eq!(super::folded(c), expected, "U+{scalar:04X}");
        }
    }
}
