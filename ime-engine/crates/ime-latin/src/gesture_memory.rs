//! Bounded, local trajectory prototypes, trained only when a word is committed.
use crate::KeyboardGeometry;
use ime_core::{Locale, SwipeStroke};
use ime_storage::{Mutation, Store};
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Trace {
    sliding: bool,
    tap: String,
    onset: f32,
    points: Vec<(f32, f32)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Shape {
    layout: String,
    traces: Vec<Trace>,
    #[serde(default)]
    interleaved: bool,
}
impl Shape {
    pub fn capture(
        strokes: &[SwipeStroke],
        geometry: &KeyboardGeometry,
        mode: super::gesture::GestureMode,
    ) -> Option<Self> {
        if strokes.is_empty() || strokes.len() > 8 || !strokes.iter().any(|s| s.sliding) {
            return None;
        }
        let letters: Vec<_> = geometry
            .keys
            .iter()
            .filter(|k| k.key.to_char().is_some_and(ime_core::is_lexical_character))
            .collect();
        let width = letters.iter().map(|k| k.width).reduce(f32::min)?.max(0.01);
        let height = letters.iter().map(|k| k.height).reduce(f32::min)?.max(0.01);
        let layout = letters
            .iter()
            .map(|k| {
                format!(
                    "{}:{:.2},{:.2};",
                    k.key.to_char().unwrap().to_lowercase(),
                    k.x / width,
                    k.y / height
                )
            })
            .collect();
        let start = strokes
            .iter()
            .filter_map(|s| s.points.first())
            .map(|p| p.time)
            .min()?;
        let end = strokes
            .iter()
            .filter_map(|s| s.points.last())
            .map(|p| p.time)
            .max()?;
        let duration = end.saturating_sub(start).max(1) as f32;
        let mut ordered: Vec<_> = strokes.iter().collect();
        ordered.sort_by_key(|s| (s.points[0].time, s.id));
        let traces = ordered
            .iter()
            .map(|s| {
                let path: Vec<_> = s
                    .points
                    .iter()
                    .map(|p| (p.x / width, p.y / height))
                    .collect();
                Trace {
                    sliding: s.sliding,
                    tap: if s.sliding {
                        String::new()
                    } else {
                        s.text.to_lowercase()
                    },
                    onset: s.points[0].time.saturating_sub(start) as f32 / duration,
                    points: if s.sliding {
                        super::gesture_curve::sample(&path).0
                    } else {
                        vec![path[0]]
                    },
                }
            })
            .collect();
        Some(Self {
            layout,
            traces,
            interleaved: mode == super::gesture::GestureMode::Interleaved,
        })
    }
    fn distance(&self, other: &Self) -> f32 {
        // Older stores did not have a mode flag; their multi-contact records
        // are still interleaved. A cancelled second finger must not turn this
        // word's learning back into a single-finger template.
        if (self.interleaved || self.traces.len() > 1)
            != (other.interleaved || other.traces.len() > 1)
            || self.layout != other.layout
            || self.traces.len() != other.traces.len()
        {
            return f32::INFINITY;
        }
        let mut total = 0.;
        let mut count = 0;
        for (a, b) in self.traces.iter().zip(&other.traces) {
            if a.sliding != b.sliding || a.tap != b.tap || a.points.len() != b.points.len() {
                return f32::INFINITY;
            }
            for (p, q) in a.points.iter().zip(&b.points) {
                total +=
                    (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2) + (a.onset - b.onset).powi(2) * 0.15;
                count += 1;
            }
        }
        total / count.max(1) as f32
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Prototype {
    locale: Locale,
    word: String,
    shape: Shape,
    uses: u32,
    /// Old/unknown records and ordinary acceptance remain bounded priors.
    #[serde(default)]
    explicit_remap: bool,
}
#[derive(Debug)]
enum Change {
    Learn(Prototype),
    Reset(Locale, Option<String>),
}
impl Mutation<Vec<Prototype>> for Change {
    fn apply(&self, entries: &mut Vec<Prototype>) {
        match self {
            Self::Reset(locale, word) => entries
                .retain(|e| &e.locale != locale || word.as_ref().is_some_and(|w| &e.word != w)),
            Self::Learn(value) => {
                // A corrected label replaces an indistinguishable earlier guess.
                entries.retain(|e| {
                    e.locale != value.locale
                        || (e.explicit_remap && !value.explicit_remap)
                        || e.word == value.word
                        || e.shape.distance(&value.shape) > 0.025
                });
                let mut value = value.clone();
                if let Some(i) = entries.iter().position(|e| {
                    e.locale == value.locale
                        && e.word == value.word
                        && e.explicit_remap == value.explicit_remap
                        && e.shape.distance(&value.shape)
                            < if value.explicit_remap { 0.025 } else { 0.12 }
                }) {
                    let old = entries.remove(i);
                    value.uses = old.uses.saturating_add(1);
                    let alpha = 1. / value.uses.min(8) as f32;
                    for (a, b) in value.shape.traces.iter_mut().zip(old.shape.traces) {
                        for (p, q) in a.points.iter_mut().zip(b.points) {
                            p.0 = q.0 + (p.0 - q.0) * alpha;
                            p.1 = q.1 + (p.1 - q.1) * alpha;
                        }
                        a.onset = b.onset + (a.onset - b.onset) * alpha;
                    }
                }
                while entries
                    .iter()
                    .filter(|e| {
                        e.locale == value.locale
                            && e.word == value.word
                            && e.explicit_remap == value.explicit_remap
                    })
                    .count()
                    >= 4
                {
                    let i = entries
                        .iter()
                        .position(|e| {
                            e.locale == value.locale
                                && e.word == value.word
                                && e.explicit_remap == value.explicit_remap
                        })
                        .unwrap();
                    entries.remove(i);
                }
                entries.push(value);
                if entries.len() > 512 {
                    // Accepted guesses must not evict deliberate remappings.
                    let index = entries.iter().position(|p| !p.explicit_remap).unwrap_or(0);
                    entries.remove(index);
                }
            }
        }
    }
}
pub(crate) struct GestureMemory {
    store: Store<Vec<Prototype>, Change>,
}
impl GestureMemory {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            store: Store::new(path),
        }
    }
    pub fn refresh(&mut self) -> io::Result<()> {
        self.store.refresh()
    }
    pub fn flush(&self) -> io::Result<()> {
        self.store.flush()
    }
    pub fn learn(&mut self, locale: &Locale, word: &str, shape: Shape, explicit_remap: bool) {
        if word.is_empty()
            || word.chars().count() > 48
            || !word
                .chars()
                .all(|c| ime_core::is_lexical_character(c) || matches!(c, '\'' | '’'))
        {
            return;
        }
        self.store.change(Change::Learn(Prototype {
            locale: locale.clone(),
            word: word.to_lowercase(),
            shape,
            uses: 1,
            explicit_remap,
        }));
    }
    pub fn reset(&mut self, locale: &Locale, word: Option<&str>) {
        self.store
            .change(Change::Reset(locale.clone(), word.map(str::to_lowercase)));
    }
    /// A deliberate complete-word rewrite is a user-authored local mapping,
    /// not a population likelihood or a general vocabulary boost. Shape distance
    /// .025 is at most .158 physical-key RMS over the complete trajectory.
    pub fn explicit_remap(&self, locale: &Locale, shape: &Shape) -> Option<&str> {
        self.store
            .data()
            .iter()
            .filter(|p| &p.locale == locale && p.explicit_remap)
            .filter_map(|p| {
                let distance = p.shape.distance(shape);
                (distance <= 0.025).then_some((p, distance))
            })
            .min_by(|(a, ad), (b, bd)| {
                ad.total_cmp(bd)
                    .then(b.uses.cmp(&a.uses))
                    .then(a.word.cmp(&b.word))
            })
            .map(|(p, _)| p.word.as_str())
    }
    pub fn candidates(&self, locale: &Locale, shape: &Shape) -> Vec<(String, f32)> {
        self.store
            .data()
            .iter()
            .filter(|p| &p.locale == locale)
            .filter_map(|p| {
                let distance = p.shape.distance(shape);
                (distance < 0.40).then(|| {
                    (
                        p.word.clone(),
                        distance * 1.5 - 0.75 - (p.uses as f32).ln().min(4.) * 0.05,
                    )
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shape(offset: f32) -> Shape {
        let stroke = SwipeStroke {
            id: 1,
            text: "h".into(),
            finished: true,
            sliding: true,
            points: vec![
                ime_core::SwipePoint {
                    x: 1.,
                    y: 1. + offset,
                    time: 0,
                },
                ime_core::SwipePoint {
                    x: 2.,
                    y: 1. + offset,
                    time: 100,
                },
            ],
        };
        Shape::capture(
            &[stroke],
            &KeyboardGeometry::qwerty(),
            super::super::gesture::GestureMode::Single,
        )
        .unwrap()
    }
    #[test]
    fn legacy_records_default_to_bounded_history_without_losing_words() {
        #[derive(Serialize)]
        struct Legacy {
            locale: Locale,
            word: String,
            shape: Shape,
            uses: u32,
        }
        let bytes = rmp_serde::to_vec_named(&vec![Legacy {
            locale: ime_core::Session::default().locale,
            word: "his".into(),
            shape: shape(0.),
            uses: 12,
        }])
        .unwrap();
        let entries: Vec<Prototype> = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(entries[0].word, "his");
        assert_eq!(entries[0].uses, 12);
        assert!(!entries[0].explicit_remap);
    }
    #[test]
    fn normal_learning_cannot_promote_erase_or_evict_an_explicit_mapping() {
        let locale = ime_core::Session::default().locale;
        let mut memory = GestureMemory::new(None);
        memory.learn(&locale, "world", shape(0.), true);
        for _ in 0..8 {
            memory.learn(&locale, "world", shape(0.01), false);
            memory.learn(&locale, "help", shape(0.), false);
        }
        assert_eq!(memory.explicit_remap(&locale, &shape(0.)), Some("world"));
        let explicit = memory
            .store
            .data()
            .iter()
            .find(|p| p.explicit_remap)
            .unwrap();
        assert_eq!(explicit.uses, 1); // normal acceptance did not promote it
        assert!(memory.explicit_remap(&locale, &shape(0.3)).is_none());
        for i in 0..520 {
            memory.learn(
                &locale,
                &format!("word{}", char::from_u32(0x400 + i).unwrap()),
                shape(i as f32),
                false,
            );
        }
        assert!(memory.store.data().len() <= 512);
        assert_eq!(memory.explicit_remap(&locale, &shape(0.)), Some("world"));
        memory.reset(&locale, Some("world"));
        assert!(memory.explicit_remap(&locale, &shape(0.)).is_none());
    }
}
