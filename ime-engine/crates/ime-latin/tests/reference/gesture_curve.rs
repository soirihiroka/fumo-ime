//! Test-only scoring oracle captured before lazy-template optimization.
//! Keeps independent full-template/hypot arithmetic to detect changed candidate
//! membership, near-tie ordering and scoring drift. Not compiled into products.
//! Arc-length gesture matching. Transit keys are geometry, not typed letters.
use crate::KeyboardGeometry;
use ime_core::SwipeStroke;
use std::collections::HashMap;
const SAMPLES: usize = 32;
type Point = (f32, f32);
fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn squared_distance<const DIRECT: bool>(a: Point, b: Point) -> f32 {
    if DIRECT {
        (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
    } else {
        distance(a, b).powi(2)
    }
}
pub(crate) fn sample(path: &[Point]) -> (Vec<Point>, f32) {
    let mut output = Vec::with_capacity(SAMPLES);
    let mut segments = Vec::new();
    let length = sample_into(path, &mut output, &mut segments);
    (output, length)
}
fn sample_into(path: &[Point], output: &mut Vec<Point>, segments: &mut Vec<f32>) -> f32 {
    segments.clear();
    segments.extend(path.windows(2).map(|p| distance(p[0], p[1])));
    let length: f32 = segments.iter().copied().sum();
    output.clear();
    if length < 0.001 {
        output.resize(SAMPLES, path[0]);
        return length;
    }
    let mut segment = 0;
    let mut passed = 0.;
    for i in 0..SAMPLES {
        let target = length * i as f32 / (SAMPLES - 1) as f32;
        while segment + 2 < path.len() && passed + segments[segment] < target {
            passed += segments[segment];
            segment += 1;
        }
        let a = path[segment];
        let b = path[(segment + 1).min(path.len() - 1)];
        let t = ((target - passed) / segments[segment].max(0.001)).clamp(0., 1.);
        output.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
    }
    length
}
fn rounded(path: &[Point], amount: f32, output: &mut Vec<Point>) {
    output.clear();
    output.push(path[0]);
    for p in path.windows(3) {
        output.push((
            p[1].0 * (1. - amount) + p[0].0 * amount,
            p[1].1 * (1. - amount) + p[0].1 * amount,
        ));
        output.push((
            p[1].0 * (1. - amount) + p[2].0 * amount,
            p[1].1 * (1. - amount) + p[2].1 * amount,
        ));
    }
    output.push(*path.last().unwrap());
}
#[derive(Clone, Copy)]
struct Hit {
    id: usize,
    cost: f32,
}
impl PartialEq for Hit {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.cost.to_bits() == other.cost.to_bits()
    }
}
impl Eq for Hit {}
impl PartialOrd for Hit {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Hit {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cost
            .total_cmp(&other.cost)
            .then(self.id.cmp(&other.id))
    }
}
pub(super) fn decode_language<const PRUNE: bool, const DIRECT: bool>(
    stroke: &SwipeStroke,
    prefix: &str,
    geometry: &KeyboardGeometry,
    entries: crate::packed::Vocabulary<'_>,
    indices: impl Iterator<Item = usize>,
    super::Scoring {
        block_offensive,
        limit,
        turkish,
    }: super::Scoring,
) -> Vec<(usize, f32)> {
    if limit == 0 {
        return vec![];
    }
    let width = geometry
        .keys
        .iter()
        .filter(|k| k.key.to_char().is_some_and(char::is_alphabetic))
        .map(|k| k.width)
        .reduce(f32::min)
        .unwrap_or(1.)
        .max(0.01);
    let height = geometry
        .keys
        .iter()
        .map(|k| k.height)
        .reduce(f32::min)
        .unwrap_or(1.)
        .max(0.01);
    fn glyph(c: char, turkish: bool) -> char {
        if turkish && c == 'I' {
            return 'ı';
        }
        if turkish && c == 'İ' {
            return 'i';
        }
        if c.is_ascii() {
            c.to_ascii_lowercase()
        } else {
            c.to_lowercase().next().unwrap_or(c)
        }
    }
    let mut physical = HashMap::<char, Point>::new();
    let mut canonical = HashMap::<char, Point>::new();
    for key in &geometry.keys {
        let Some(raw) = key.key.to_char() else {
            continue;
        };
        let c = glyph(raw, turkish);
        let point = (
            (key.x + key.width / 2.) / width,
            (key.y + key.height / 2.) / height,
        );
        physical.entry(c).or_insert(point);
        let folded = crate::gesture::folded(c);
        if c == folded {
            canonical.insert(folded, *physical.get(&c).unwrap());
        } else {
            canonical.entry(folded).or_insert(point);
        }
    }
    let mut point_cache = HashMap::<char, Option<Point>>::with_capacity(64);
    let mut point_for = |c: char| {
        *point_cache.entry(c).or_insert_with(|| {
            physical
                .get(&glyph(c, turkish))
                .or_else(|| canonical.get(&crate::gesture::folded(c)))
                .copied()
        })
    };
    let Some(raw_initial) = stroke.text.chars().next() else {
        return vec![];
    };
    let initial = crate::gesture::folded(raw_initial);
    let Some(anchor) = point_for(raw_initial) else {
        return vec![];
    };
    let first = stroke.points[0];
    // A systematic thumb offset should not count against every letter.
    let offset = (
        (first.x / width - anchor.0).clamp(-0.35, 0.35),
        (first.y / height - anchor.1).clamp(-0.35, 0.35),
    );
    let path: Vec<_> = stroke
        .points
        .iter()
        .map(|p| (p.x / width - offset.0, p.y / height - offset.1))
        .collect();
    let (observed, length) = sample(&path);
    let end = *observed.last().unwrap();
    let corpus_raw = prefix.chars().next().unwrap_or(raw_initial);
    let corpus_initial = crate::gesture::folded(corpus_raw);
    let selected = if PRUNE {
        if let crate::packed::Vocabulary::Packed(data) = entries {
            // Keep a folded endpoint group if ANY physical alias is near the
            // real endpoint: base и and dedicated й can be far apart.
            let mut endings = std::collections::BTreeSet::new();
            for (&c, &point) in &physical {
                if distance(point, end) <= 1.25 {
                    endings.insert(crate::gesture::folded(c));
                    if turkish && c == 'ı' {
                        endings.insert('i');
                    }
                }
            }
            let mut selected = data.curve_candidates(corpus_initial, endings.iter().copied());
            if turkish && matches!(corpus_raw, 'I' | 'ı') {
                let extra = data.curve_candidates(
                    if corpus_initial == 'i' { 'ı' } else { 'i' },
                    endings.iter().copied(),
                );
                match (&mut selected, extra) {
                    (Some(ids), Some(extra)) => {
                        ids.extend(extra);
                        ids.sort_unstable();
                        ids.dedup();
                    }
                    _ => selected = None,
                }
            }
            selected
        } else {
            None
        }
    } else {
        None
    };
    let uses_index = selected.is_some();
    let prefix: String = prefix
        .chars()
        .map(|c| crate::gesture::folded(glyph(c, turkish)))
        .collect();
    let mut ranked = std::collections::BinaryHeap::<Hit>::new();
    let mut ideal = Vec::with_capacity(64);
    let mut rounded_path = Vec::with_capacity(128);
    let mut template = Vec::with_capacity(SAMPLES);
    let mut template_segments = Vec::with_capacity(128);
    for index in selected
        .into_iter()
        .flatten()
        .chain(indices.filter(|_| !uses_index))
    {
        let entry = entries.entry(index);
        if entry.not_a_word || (block_offensive && entry.possibly_offensive) {
            continue;
        }
        // One normalized scalar corresponds to one source scalar. Match
        // prefixes without allocating a normalized copy of each vocabulary word.
        let mut suffix_start = 0usize;
        let mut original = entry.word.char_indices();
        let mut matches = true;
        for expected in prefix.chars() {
            let Some((at, c)) = original.next() else {
                matches = false;
                break;
            };
            if crate::gesture::folded(glyph(c, turkish)) != expected {
                matches = false;
                break;
            }
            suffix_start = at + c.len_utf8();
        }
        if !matches {
            continue;
        }
        let suffix = &entry.word[suffix_start..];
        let Some(first_char) = suffix.chars().next() else {
            continue;
        };
        if crate::gesture::folded(first_char) != initial
            && glyph(first_char, turkish) != glyph(raw_initial, turkish)
        {
            continue;
        }
        let frequency_bonus = f32::from(entry.frequency) / 255. * 0.4;
        let rejected = |bound: f32, ranked: &std::collections::BinaryHeap<Hit>| {
            PRUNE
                && (bound >= 2.5
                    || (ranked.len() == limit
                        && bound - frequency_bonus > ranked.peek().unwrap().cost))
        };
        let mut best_cost = f32::INFINITY;
        // Contractions accept both the usual letter-only path and an explicit
        // visit to the apostrophe key. Score each complete path, then retain one
        // candidate; adding a key must not make the punctuation detour look wrong.
        let variants = if suffix.contains(['\'', '’']) && point_for('\'').is_some() {
            2
        } else {
            1
        };
        for variant in 0..variants {
            // The endpoint rejects exactly the same paths, before allocating
            // and constructing their full templates.
            let Some(last_char) = suffix
                .chars()
                .rev()
                .find(|c| variant == 1 || !matches!(*c, '\'' | '’'))
            else {
                continue;
            };
            let Some(last_center) = point_for(last_char) else {
                continue;
            };
            if distance(last_center, end) > 1.25 {
                continue;
            }
            ideal.clear();
            for c in suffix
                .chars()
                .filter(|c| variant == 1 || !matches!(*c, '\'' | '’'))
            {
                let Some(point) = point_for(c) else {
                    ideal.clear();
                    break;
                };
                if ideal.last() != Some(&point) {
                    ideal.push(point);
                }
            }
            if ideal.len() < 2 {
                continue;
            }
            let last = *ideal.last().unwrap();
            if distance(last, end) > 1.25 {
                continue;
            }
            let ideal_length: f32 = ideal.windows(2).map(|p| distance(p[0], p[1])).sum();
            if length / ideal_length < 0.45 || length / ideal_length > 1.8 {
                continue;
            }
            let duration = stroke
                .points
                .last()
                .unwrap()
                .time
                .saturating_sub(first.time)
                .max(1) as f32;
            let mut landmarks = 0.;
            for (i, p) in path.iter().enumerate() {
                let before = if i == 0 {
                    first.time
                } else {
                    stroke.points[i - 1].time
                };
                let after = stroke.points.get(i + 1).unwrap_or(&stroke.points[i]).time;
                let weight = after.saturating_sub(before) as f32 / (2. * duration);
                let near = ideal
                    .iter()
                    .map(|q| squared_distance::<DIRECT>(*p, *q))
                    .reduce(f32::min)
                    .unwrap_or(1.);
                landmarks += weight * near.min(1.);
            }
            let endpoint = squared_distance::<DIRECT>(last, end) * 0.35;
            let landmark_cost = landmarks * 0.45;
            if rejected(endpoint + landmark_cost, &ranked) {
                continue;
            }
            let mut cost = f32::INFINITY;
            for amount in [0., 0.12, 0.24] {
                rounded(&ideal, amount, &mut rounded_path);
                let template_length =
                    sample_into(&rounded_path, &mut template, &mut template_segments);
                let length_cost = (length / template_length.max(0.01)).ln().abs() * 0.35;
                let mut sum = 0.;
                let mut aborted = false;
                for (sample, (a, b)) in observed.iter().zip(&template).enumerate() {
                    sum += squared_distance::<DIRECT>(*a, *b);
                    // All remaining terms are nonnegative. The same f32
                    // operation order makes this an exact lower bound, even
                    // at rounding boundaries; ties are never pruned.
                    if sample % 4 == 3
                        && rejected(
                            sum / SAMPLES as f32 + length_cost + endpoint + landmark_cost,
                            &ranked,
                        )
                    {
                        aborted = true;
                        break;
                    }
                }
                if !aborted {
                    cost = cost.min(sum / SAMPLES as f32 + length_cost + endpoint + landmark_cost);
                }
            }
            best_cost = best_cost.min(cost);
        }
        if best_cost < 2.5 {
            let hit = Hit {
                id: index,
                cost: best_cost - frequency_bonus,
            };
            if ranked.len() < limit {
                ranked.push(hit);
            } else if hit < *ranked.peek().unwrap() {
                ranked.pop();
                ranked.push(hit);
            }
        }
    }
    let mut ranked = ranked.into_vec();
    ranked.sort();
    ranked.into_iter().map(|hit| (hit.id, hit.cost)).collect()
}
