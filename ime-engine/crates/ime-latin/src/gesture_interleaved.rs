//! Two-finger search: each contact retains its own ordered stream of key visits.
//! A bounded beam chooses interleavings within 160 ms, rather than flattening
//! fingers into one curve or permitting only one adjacent event swap.
use super::{Cursor, GestureLexicon, folded};
use crate::KeyboardGeometry;
use ime_core::{SwipePoint, SwipeStroke};
use std::collections::HashMap;
const BEAM: usize = 192;
const MAX_VISITS: usize = 128;
const CROSS_FINGER_WINDOW: u64 = 160;

#[derive(Clone)]
struct Visit {
    stroke: u64,
    time: u64,
    point: SwipePoint,
    letter: char,
    skip: f32,
    tap: bool,
}
#[derive(Clone, Copy)]
struct Hypothesis {
    node: Cursor,
    cost: f32,
    consumed: u128,
}

pub(super) fn decode(
    lexicon: &GestureLexicon,
    strokes: &[SwipeStroke],
    prefix: &str,
    geometry: &KeyboardGeometry,
    entries: crate::packed::Vocabulary<'_>,
    block_offensive: bool,
    limit: usize,
) -> Vec<(usize, f32)> {
    let mut initial = lexicon.root();
    for c in prefix.chars().map(folded) {
        let Some((_, next)) = lexicon.edges(initial).find(|(letter, _)| *letter == c) else {
            return vec![];
        };
        initial = next;
    }
    let visits = visits(strokes, geometry);
    if visits.is_empty() || visits.len() > MAX_VISITS {
        return vec![];
    }
    let costs: Vec<HashMap<char, f32>> = visits
        .iter()
        .map(|visit| {
            if visit.tap {
                return HashMap::from([(visit.letter, 0.)]);
            }
            let mut result = HashMap::new();
            for key in &geometry.keys {
                let Some(c) = key.key.to_char() else { continue };
                let dx = (visit.point.x - key.x - key.width / 2.) / key.width.max(0.01);
                let dy = (visit.point.y - key.y - key.height / 2.) / key.height.max(0.01);
                let cost = (dx * dx + dy * dy) * 2.5;
                if cost <= 2.8 {
                    let slot = result.entry(folded(c)).or_insert(f32::INFINITY);
                    *slot = cost.min(*slot);
                }
            }
            result
        })
        .collect();
    // A bit per visit makes the beam bounded and avoids a vector allocation for
    // every candidate. Dependencies enforce each finger's order, even for ties.
    let mut previous = HashMap::new();
    let dependencies: Vec<u128> = visits
        .iter()
        .enumerate()
        .map(|(i, v)| previous.insert(v.stroke, 1u128 << i).unwrap_or(0))
        .collect();
    let mut beam = vec![Hypothesis {
        node: initial,
        cost: 0.,
        consumed: 0,
    }];
    for _ in 0..visits.len() {
        let mut next = Vec::new();
        for state in beam {
            let earliest = visits
                .iter()
                .enumerate()
                .find(|(i, _)| state.consumed & (1u128 << i) == 0)
                .unwrap()
                .1
                .time;
            for (i, visit) in visits.iter().enumerate() {
                let bit = 1u128 << i;
                if state.consumed & bit != 0 || state.consumed & dependencies[i] != dependencies[i]
                {
                    continue;
                }
                let ahead = visit.time.saturating_sub(earliest);
                if ahead > CROSS_FINGER_WINDOW {
                    break;
                }
                let consumed = state.consumed | bit;
                next.push(Hypothesis {
                    consumed,
                    cost: state.cost + visit.skip,
                    ..state
                });
                let ordered = Hypothesis {
                    consumed,
                    cost: state.cost + ahead as f32 / 400.,
                    ..state
                };
                emit(lexicon, ordered, &costs[i], &mut next);
                for (letter, node) in lexicon.edges(state.node) {
                    if state.node.id != 0 && (letter == state.node.letter || letter == '\'') {
                        emit(
                            lexicon,
                            Hypothesis {
                                node,
                                cost: ordered.cost + 0.85,
                                ..ordered
                            },
                            &costs[i],
                            &mut next,
                        );
                    }
                }
            }
        }
        prune(&mut next);
        beam = next;
        if beam.is_empty() {
            break;
        }
    }
    let mut results = Vec::new();
    for state in beam {
        if state.cost > 2.8 + visits.len() as f32 * 0.20 {
            continue;
        }
        for index in lexicon.words(state.node) {
            let entry = entries.entry(index);
            if entry.not_a_word || (block_offensive && entry.possibly_offensive) {
                continue;
            }
            results.push((index, state.cost - f32::from(entry.frequency) / 255. * 0.65));
        }
    }
    results.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    results.dedup_by_key(|r| r.0);
    results.truncate(limit);
    results
}
fn emit(
    lexicon: &GestureLexicon,
    state: Hypothesis,
    costs: &HashMap<char, f32>,
    output: &mut Vec<Hypothesis>,
) {
    for (letter, node) in lexicon.edges(state.node) {
        if let Some(cost) = costs.get(&letter) {
            output.push(Hypothesis {
                node,
                cost: state.cost + cost,
                ..state
            });
        }
    }
}
fn prune(states: &mut Vec<Hypothesis>) {
    states.sort_unstable_by(|a, b| {
        a.consumed
            .cmp(&b.consumed)
            .then(a.node.cmp(&b.node))
            .then(a.cost.total_cmp(&b.cost))
    });
    states.dedup_by_key(|s| (s.consumed, s.node));
    states.sort_unstable_by(|a, b| {
        a.cost
            .total_cmp(&b.cost)
            .then(a.node.cmp(&b.node))
            .then(a.consumed.cmp(&b.consumed))
    });
    states.truncate(BEAM);
}

fn nearest(point: SwipePoint, geometry: &KeyboardGeometry) -> Option<char> {
    geometry
        .keys
        .iter()
        .filter_map(|key| {
            let c = key.key.to_char()?;
            if !ime_core::is_lexical_character(c) && !matches!(c, '\'' | '’') {
                return None;
            }
            let dx = (point.x - key.x - key.width / 2.) / key.width.max(0.01);
            let dy = (point.y - key.y - key.height / 2.) / key.height.max(0.01);
            Some((folded(c), dx * dx + dy * dy))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|v| v.0)
}

fn visits(strokes: &[SwipeStroke], geometry: &KeyboardGeometry) -> Vec<Visit> {
    let mut all = Vec::new();
    for stroke in strokes {
        let Some(&first) = stroke.points.first() else {
            continue;
        };
        if !stroke.sliding {
            if let Some(c) = stroke.text.chars().next() {
                all.push(Visit {
                    stroke: stroke.id,
                    time: first.time,
                    point: first,
                    letter: folded(c),
                    skip: 3.5,
                    tap: true,
                });
            }
            continue;
        }
        // Resample long moves so recognition does not depend on event batching.
        let spacing = geometry
            .keys
            .iter()
            .map(|k| k.width)
            .filter(|w| *w > 0.)
            .reduce(f32::min)
            .unwrap_or(1.)
            * 0.20;
        let mut samples = vec![first];
        for segment in stroke.points.windows(2) {
            let [a, b] = [segment[0], segment[1]];
            let count = (((b.x - a.x).hypot(b.y - a.y) / spacing).ceil() as usize).clamp(1, 64);
            for i in 1..=count {
                if samples.len() >= 2048 {
                    break;
                }
                let t = i as f32 / count as f32;
                samples.push(SwipePoint {
                    x: a.x + (b.x - a.x) * t,
                    y: a.y + (b.y - a.y) * t,
                    time: a.time + ((b.time.saturating_sub(a.time)) as f32 * t) as u64,
                });
            }
        }
        let mut own: Vec<Visit> = vec![];
        for point in samples {
            let Some(letter) = nearest(point, geometry) else {
                continue;
            };
            if let Some(last) = own.last_mut().filter(|v| v.letter == letter) {
                // Pick the closest point to this key, without changing visit order.
                let distance = |p: SwipePoint| {
                    geometry
                        .keys
                        .iter()
                        .filter(|k| k.key.to_char().is_some_and(|c| folded(c) == letter))
                        .map(|k| {
                            ((p.x - k.x - k.width / 2.) / k.width.max(0.01)).powi(2)
                                + ((p.y - k.y - k.height / 2.) / k.height.max(0.01)).powi(2)
                        })
                        .reduce(f32::min)
                        .unwrap_or(f32::INFINITY)
                };
                if distance(point) < distance(last.point) {
                    last.point = point;
                    last.time = point.time;
                }
            } else {
                own.push(Visit {
                    stroke: stroke.id,
                    time: point.time,
                    point,
                    letter,
                    skip: 0.18,
                    tap: false,
                });
            }
        }
        let len = own.len();
        for i in 0..len {
            if i == 0 || i + 1 == len {
                own[i].skip = 3.5;
                continue;
            }
            let a = own[i - 1].point;
            let b = own[i].point;
            let c = own[i + 1].point;
            let ux = b.x - a.x;
            let uy = b.y - a.y;
            let vx = c.x - b.x;
            let vy = c.y - b.y;
            let cosine = (ux * vx + uy * vy) / (ux.hypot(uy) * vx.hypot(vy)).max(0.001);
            if cosine < 0.65 {
                own[i].skip = 1.8;
            }
        }
        all.extend(own);
        if all.len() > MAX_VISITS {
            all.truncate(MAX_VISITS + 1);
            break;
        }
    }
    all.sort_by_key(|v| (v.time, v.stroke));
    all
}
