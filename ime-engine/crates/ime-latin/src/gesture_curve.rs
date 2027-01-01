//! Arc-length gesture matching. Transit keys are geometry, not typed letters.
use crate::KeyboardGeometry;
use ime_core::SwipeStroke;
use std::collections::HashMap;
const SAMPLES: usize = 32;
type Point = (f32, f32);
fn distance(a: Point, b: Point) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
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
#[derive(Clone, Copy)]
pub(crate) struct Scoring {
    pub block_offensive: bool,
    pub limit: usize,
    pub turkish: bool,
}

pub(crate) fn decode(
    stroke: &SwipeStroke,
    prefix: &str,
    geometry: &KeyboardGeometry,
    entries: crate::packed::Vocabulary<'_>,
    indices: impl Iterator<Item = usize>,
    scoring: Scoring,
) -> Vec<(usize, f32)> {
    score::<true, true, true>(stroke, prefix, geometry, entries, indices, scoring)
}

fn score<const PRUNE: bool, const DIRECT: bool, const CACHE: bool>(
    stroke: &SwipeStroke,
    prefix: &str,
    geometry: &KeyboardGeometry,
    entries: crate::packed::Vocabulary<'_>,
    indices: impl Iterator<Item = usize>,
    Scoring {
        block_offensive,
        limit,
        turkish,
    }: Scoring,
) -> Vec<(usize, f32)> {
    if limit == 0 {
        return vec![];
    }
    let width = geometry
        .keys
        .iter()
        .filter(|k| k.key.to_char().is_some_and(ime_core::is_lexical_character))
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
        let folded = super::gesture::folded(c);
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
                .or_else(|| canonical.get(&super::gesture::folded(c)))
                .copied()
        })
    };
    let Some(raw_initial) = stroke.text.chars().next() else {
        return vec![];
    };
    let initial = super::gesture::folded(raw_initial);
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
    // Dense contact streams otherwise repeat the same observed-point/key
    // distances for every candidate. Keep short traces on the scalar path;
    // standard native alphabets fit64 centers. Larger custom geometries retain
    // the original scalar minimum without limiting their supported glyphs.
    let mut landmark_centers = if CACHE && path.len() >= 64 {
        physical.values().copied().collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    landmark_centers.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    landmark_centers.dedup();
    let landmark_indexed = CACHE
        && path.len() >= 64
        && landmark_centers.len() <= 64
        && landmark_centers
            .iter()
            .all(|p| p.0.is_finite() && p.1.is_finite());
    fn point_bits(point: Point) -> (u32, u32) {
        (
            if point.0 == 0. { 0 } else { point.0.to_bits() },
            if point.1 == 0. { 0 } else { point.1.to_bits() },
        )
    }
    let landmark_masks = if landmark_indexed {
        landmark_centers
            .iter()
            .enumerate()
            .map(|(i, p)| (point_bits(*p), 1u64 << i))
            .collect::<HashMap<_, _>>()
    } else {
        HashMap::new()
    };
    let landmark_distances = if landmark_indexed {
        path.iter()
            .map(|p| {
                let mut distances = landmark_centers
                    .iter()
                    .enumerate()
                    .map(|(i, q)| (i as u8, squared_distance::<DIRECT>(*p, *q)))
                    .collect::<Vec<_>>();
                distances.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
                distances
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let duration = stroke
        .points
        .last()
        .unwrap()
        .time
        .saturating_sub(first.time)
        .max(1) as f32;
    let landmark_weights = stroke
        .points
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let before = if i == 0 {
                first.time
            } else {
                stroke.points[i - 1].time
            };
            let after = stroke.points.get(i + 1).unwrap_or(&stroke.points[i]).time;
            after.saturating_sub(before) as f32 / (2. * duration)
        })
        .collect::<Vec<_>>();
    // A landmark depends on the set of exact physical centers, not their order.
    // Cache its identical ordered weighted sum; at most4096 sets per decode.
    let mut landmark_sums =
        HashMap::<u64, f32>::with_capacity(if landmark_indexed { 1024 } else { 0 });
    let (observed, length) = sample(&path);
    let end = *observed.last().unwrap();
    let corpus_raw = prefix.chars().next().unwrap_or(raw_initial);
    let corpus_initial = super::gesture::folded(corpus_raw);
    let selected = if PRUNE {
        if let crate::packed::Vocabulary::Packed(data) = entries {
            // Keep a folded endpoint group if ANY physical alias is near the
            // real endpoint: base и and dedicated й can be far apart.
            let mut endings = std::collections::BTreeSet::new();
            for (&c, &point) in &physical {
                if distance(point, end) <= 1.25 {
                    endings.insert(super::gesture::folded(c));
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
        .map(|c| super::gesture::folded(glyph(c, turkish)))
        .collect();
    let mut ranked = std::collections::BinaryHeap::<Hit>::new();
    let mut ideal = Vec::with_capacity(64);
    let mut rounded_path = Vec::with_capacity(128);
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
            if super::gesture::folded(glyph(c, turkish)) != expected {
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
        if super::gesture::folded(first_char) != initial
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
            let mut landmark_mask = 0u64;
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
                    if landmark_indexed {
                        landmark_mask |= landmark_masks[&point_bits(point)];
                    }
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
            let landmarks = if landmark_indexed {
                landmark_sums.get(&landmark_mask).copied()
            } else {
                None
            }
            .unwrap_or_else(|| {
                let mut sum = 0.;
                for (i, p) in path.iter().enumerate() {
                    let near = if landmark_indexed {
                        landmark_distances[i]
                            .iter()
                            .find(|(key, _)| landmark_mask & (1u64 << *key as u32) != 0)
                            .map(|(_, cost)| *cost)
                            .unwrap_or(1.)
                    } else {
                        ideal
                            .iter()
                            .map(|q| squared_distance::<DIRECT>(*p, *q))
                            .reduce(f32::min)
                            .unwrap_or(1.)
                    };
                    sum += landmark_weights[i] * near.min(1.);
                }
                if landmark_indexed && landmark_sums.len() < 4096 {
                    landmark_sums.insert(landmark_mask, sum);
                }
                sum
            });
            let endpoint = squared_distance::<DIRECT>(last, end) * 0.35;
            let landmark_cost = landmarks * 0.45;
            if rejected(endpoint + landmark_cost, &ranked) {
                continue;
            }
            let mut cost = f32::INFINITY;
            for amount in [0., 0.12, 0.24] {
                // Generate only samples the exact lower-bound test consumes.
                // Zero rounding is the original path; duplicate corner points
                // add zero-length segments and do not change interpolation.
                let template_path = if amount == 0. {
                    ideal.as_slice()
                } else {
                    rounded(&ideal, amount, &mut rounded_path);
                    rounded_path.as_slice()
                };
                template_segments.clear();
                template_segments.extend(
                    template_path
                        .windows(2)
                        .map(|points| distance(points[0], points[1])),
                );
                let template_length: f32 = template_segments.iter().copied().sum();
                let length_cost = (length / template_length.max(0.01)).ln().abs() * 0.35;
                // Later templates of this same word cannot improve its score
                // once their partial sum reaches an already completed variant.
                let local_cutoff = cost.min(best_cost);
                if length_cost + endpoint + landmark_cost >= local_cutoff {
                    continue;
                }
                let mut sum = 0.;
                let mut aborted = false;
                let mut segment = 0;
                let mut passed = 0.;
                for (sample, a) in observed.iter().enumerate() {
                    let target = template_length * sample as f32 / (SAMPLES - 1) as f32;
                    while segment + 2 < template_path.len()
                        && passed + template_segments[segment] < target
                    {
                        passed += template_segments[segment];
                        segment += 1;
                    }
                    let left = template_path[segment];
                    let right = template_path[(segment + 1).min(template_path.len() - 1)];
                    let t =
                        ((target - passed) / template_segments[segment].max(0.001)).clamp(0., 1.);
                    let b = (
                        left.0 + (right.0 - left.0) * t,
                        left.1 + (right.1 - left.1) * t,
                    );
                    sum += squared_distance::<DIRECT>(*a, b);
                    // All remaining terms are nonnegative. The same f32
                    // operation order makes this an exact lower bound, even
                    // at rounding boundaries; ties are never pruned.
                    let bound = sum / SAMPLES as f32 + length_cost + endpoint + landmark_cost;
                    if sample % 4 == 3 && (bound >= local_cutoff || rejected(bound, &ranked)) {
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

#[cfg(test)]
mod tests {
    fn native_geometry(tag: &str) -> crate::KeyboardGeometry {
        use ime_layout::{Arrangement, LayoutAction, LayoutRequest, Page};
        let locale: ime_core::Locale = tag.parse().unwrap();
        let arrangement = match locale.id.language.as_str() {
            "de" => Arrangement::Qwertz,
            "fr" => Arrangement::Azerty,
            "ru" | "sr" => Arrangement::Cyrillic,
            _ => Arrangement::Qwerty,
        };
        let layout = ime_layout::resolve_layout(LayoutRequest {
            locale,
            arrangement,
            page: Page::Letters,
            uppercase: false,
            editor: ime_core::EditorKind::Text,
        });
        let keys: Vec<_> = layout.rows.iter().flatten().collect();
        crate::KeyboardGeometry {
            keys: ime_layout::geometry(layout.clone(), 411., 56., false)
                .into_iter()
                .filter_map(|key| {
                    let LayoutAction::Input(ime_core::Action::Text { text, .. }) =
                        &keys[key.index as usize].action
                    else {
                        return None;
                    };
                    let mut chars = text.chars();
                    let c = chars.next()?;
                    if chars.next().is_some() {
                        return None;
                    }
                    Some(crate::KeyGeometry {
                        key: ime_key::Key::from_char(c),
                        x: key.bounds.left,
                        y: key.bounds.top,
                        width: key.bounds.right - key.bounds.left,
                        height: key.bounds.bottom - key.bounds.top,
                    })
                })
                .collect(),
        }
    }
    fn physical_stroke(
        word: &str,
        geometry: &crate::KeyboardGeometry,
        turkish: bool,
    ) -> ime_core::SwipeStroke {
        let points = word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let lower = if turkish && c == 'I' {
                    'ı'
                } else if turkish && c == 'İ' {
                    'i'
                } else {
                    c.to_lowercase().next().unwrap_or(c)
                };
                let key = geometry
                    .keys
                    .iter()
                    .find(|key| key.key.to_char() == Some(lower))
                    .or_else(|| {
                        geometry.keys.iter().find(|key| {
                            key.key.to_char().map(crate::gesture::folded)
                                == Some(crate::gesture::folded(c))
                        })
                    })
                    .unwrap_or_else(|| panic!("missing physical {c}"));
                ime_core::SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: 100 + i as u64 * 90,
                }
            })
            .collect();
        ime_core::SwipeStroke {
            id: 1,
            text: word.chars().next().unwrap().to_string(),
            sliding: true,
            finished: true,
            points,
        }
    }
    #[test]
    fn exact_physical_glyphs_keep_nordic_and_cyrillic_words_correct() {
        use ime_session::Engine;
        for (tag, word, expected) in [
            ("sv-SE", "tack", "tack"),
            ("fi-FI", "kiitos", "kiitos"),
            ("sv-SE", "över", "över"),
            ("fi-FI", "yö", "yö"),
            ("ru-RU", "привет", "привет"),
            ("ru-RU", "свой", "свой"),
            ("tr-TR", "IŞIK", "Işık"),
        ] {
            let locale: ime_core::Locale = tag.parse().unwrap();
            let dictionary = std::sync::Arc::new(crate::LatinDictionary::from_packed(
                crate::bundled_bytes::packed(&locale),
                locale.id.language.as_str(),
            ));
            let mut engine = crate::LatinEngine::with_dictionary(dictionary, &locale, None, false);
            engine.configure(ime_core::EngineSettings {
                candidate_count: 48,
                personalized_suggestions: false,
                lowercase_suggestions: true,
                ..Default::default()
            });
            let geometry = native_geometry(tag);
            engine.update_geometry(geometry.clone());
            engine.start(ime_core::Session {
                locale,
                private_mode: true,
                ..Default::default()
            });
            let update = engine.process(ime_core::Action::Swipe {
                strokes: vec![physical_stroke(word, &geometry, tag == "tr-TR")],
            });
            assert_eq!(
                update.composition.text, expected,
                "{tag}/{word}: {:?}",
                update.candidates
            );
        }
    }
    #[test]
    fn endpoint_index_matches_complete_scoring_for_dedicated_alias_keys() {
        for (tag, word) in [
            ("sv-SE", "tack"),
            ("sv-SE", "över"),
            ("fi-FI", "kiitos"),
            ("fi-FI", "yö"),
            ("ru-RU", "привет"),
            ("ru-RU", "свой"),
            ("tr-TR", "IŞIK"),
        ] {
            let locale: ime_core::Locale = tag.parse().unwrap();
            let turkish = tag == "tr-TR";
            let dictionary = crate::LatinDictionary::from_packed(
                crate::bundled_bytes::packed(&locale),
                locale.id.language.as_str(),
            );
            let geometry = native_geometry(tag);
            let stroke = physical_stroke(word, &geometry, turkish);
            let initial = word.chars().next().map(crate::gesture::folded).unwrap();
            let mut ids = initials(&dictionary, initial);
            if turkish && matches!(word.chars().next(), Some('I' | 'ı')) {
                ids.extend(initials(
                    &dictionary,
                    if initial == 'i' { 'ı' } else { 'i' },
                ));
                ids.sort_unstable();
                ids.dedup();
            }
            for limit in [1, 6, 48, 128] {
                let fast = super::decode(
                    &stroke,
                    "",
                    &geometry,
                    dictionary.vocabulary(),
                    ids.iter().copied(),
                    super::Scoring {
                        block_offensive: true,
                        limit,
                        turkish,
                    },
                );
                let full = super::score::<false, true, true>(
                    &stroke,
                    "",
                    &geometry,
                    dictionary.vocabulary(),
                    ids.iter().copied(),
                    super::Scoring {
                        block_offensive: true,
                        limit,
                        turkish,
                    },
                );
                assert_eq!(fast, full, "{tag}/{word}/{limit}");
            }
        }
    }
    fn initials(dictionary: &crate::LatinDictionary, initial: char) -> Vec<usize> {
        let data = dictionary.packed.as_ref().unwrap();
        let mut bytes = [0; 4];
        data.initials
            .get(initial.encode_utf8(&mut bytes).as_bytes())
            .map(|value| data.group(value).collect())
            .unwrap_or_default()
    }
    #[test]
    fn dense_custom_geometry_with_more_than64_centers_keeps_scalar_scores() {
        let locale = "en-US".parse().unwrap();
        let dictionary =
            crate::LatinDictionary::from_packed(crate::bundled_bytes::packed(&locale), "en");
        let mut geometry = native_geometry("en-US");
        for i in 0..65 {
            geometry.keys.push(crate::KeyGeometry {
                key: ime_key::Key::from_char(char::from_u32(0xe000 + i).unwrap()),
                x: 1000. + i as f32 * 30.,
                y: 1000.,
                width: 30.,
                height: 56.,
            });
        }
        let mut stroke = physical_stroke("keyboard", &geometry, false);
        let points = &stroke.points;
        let first = points[0];
        let last = *points.last().unwrap();
        stroke.points = (0..128)
            .map(|i| {
                if i == 0 {
                    return first;
                }
                if i == 127 {
                    return last;
                }
                let at = (points.len() - 1) as f32 * i as f32 / 127.;
                let left = at.floor() as usize;
                let right = (left + 1).min(points.len() - 1);
                let t = at - left as f32;
                ime_core::SwipePoint {
                    x: points[left].x + (points[right].x - points[left].x) * t,
                    y: points[left].y + (points[right].y - points[left].y) * t,
                    time: first.time + (last.time - first.time) * i / 127,
                }
            })
            .collect();
        let ids = initials(&dictionary, 'k');
        let actual = super::decode(
            &stroke,
            "",
            &geometry,
            dictionary.vocabulary(),
            ids.iter().copied(),
            super::Scoring {
                block_offensive: true,
                limit: 48,
                turkish: false,
            },
        );
        let scalar = super::score::<true, true, false>(
            &stroke,
            "",
            &geometry,
            dictionary.vocabulary(),
            ids.iter().copied(),
            super::Scoring {
                block_offensive: true,
                limit: 48,
                turkish: false,
            },
        );
        assert!(!actual.is_empty());
        assert_eq!(actual, scalar);
    }
    #[test]
    fn cached_segment_resampling_is_bit_exact() {
        fn previous(path: &[(f32, f32)]) -> (Vec<(f32, f32)>, f32) {
            use super::{SAMPLES, distance};
            let length: f32 = path.windows(2).map(|p| distance(p[0], p[1])).sum();
            if length < 0.001 {
                return (vec![path[0]; SAMPLES], length);
            }
            let mut output = Vec::new();
            let mut segment = 0;
            let mut passed = 0.;
            for i in 0..SAMPLES {
                let target = length * i as f32 / (SAMPLES - 1) as f32;
                while segment + 2 < path.len()
                    && passed + distance(path[segment], path[segment + 1]) < target
                {
                    passed += distance(path[segment], path[segment + 1]);
                    segment += 1;
                }
                let a = path[segment];
                let b = path[(segment + 1).min(path.len() - 1)];
                let t = ((target - passed) / distance(a, b).max(0.001)).clamp(0., 1.);
                output.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
            (output, length)
        }
        let mut seed = 1u64;
        for count in 1..=257 {
            let mut path = Vec::new();
            for i in 0..count {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let point = ((seed >> 32) as u32 as f32 / 1e8, (seed as u32) as f32 / 1e8);
                path.push(if i % 3 == 1 { path[i - 1] } else { point });
            }
            assert_eq!(super::sample(&path), previous(&path), "{count}");
        }
        assert_eq!(super::sample(&[(0., 0.); 10]), previous(&[(0., 0.); 10]));
    }
    #[test]
    #[ignore = "all23 native geometries and representative/near-tie curve oracle"]
    fn squared_distances_preserve_all_locale_curve_ranking() {
        all_locale_oracle(None)
    }
    #[test]
    #[ignore = "all23 dense128-point native geometries and independent curve oracle"]
    fn long_traces_preserve_all_locale_curve_ranking() {
        for samples in [64, 128, 257] {
            all_locale_oracle(Some(samples));
        }
    }
    fn all_locale_oracle(sample_count: Option<usize>) {
        use ime_layout::{Arrangement, LayoutAction, LayoutRequest, Page};
        let mut max_difference = 0f32;
        let mut min_gap = f32::INFINITY;
        let mut ties = 0usize;
        let mut cases = 0usize;
        for tag in [
            "en-US", "de-DE", "es-ES", "fr-FR", "it-IT", "pt-BR", "ru-RU", "cs-CZ", "da-DK",
            "el-GR", "fi-FI", "hr-HR", "lt-LT", "lv-LV", "nb-NO", "nl-NL", "pl-PL", "pt-PT",
            "ro-RO", "sl-SI", "sr-RS", "sv-SE", "tr-TR",
        ] {
            let locale: ime_core::Locale = tag.parse().unwrap();
            let engine = crate::LatinDictionary::from_packed(
                crate::bundled_bytes::packed(&locale),
                locale.id.language.as_str(),
            );
            assert!(
                engine
                    .packed
                    .as_ref()
                    .unwrap()
                    .initials
                    .get([0xff; 5])
                    .is_some(),
                "missing endpoint index for {tag}"
            );
            let arrangement = match locale.id.language.as_str() {
                "de" => Arrangement::Qwertz,
                "fr" => Arrangement::Azerty,
                "ru" | "sr" => Arrangement::Cyrillic,
                _ => Arrangement::Qwerty,
            };
            let layout = ime_layout::resolve_layout(LayoutRequest {
                locale: locale.clone(),
                arrangement,
                page: Page::Letters,
                uppercase: false,
                editor: ime_core::EditorKind::Text,
            });
            let keys: Vec<_> = layout.rows.iter().flatten().collect();
            let geometry = crate::KeyboardGeometry {
                keys: ime_layout::geometry(layout.clone(), 411., 56., false)
                    .into_iter()
                    .filter_map(|key| {
                        let LayoutAction::Input(ime_core::Action::Text { text, .. }) =
                            &keys[key.index as usize].action
                        else {
                            return None;
                        };
                        let mut chars = text.chars();
                        let c = chars.next()?;
                        if chars.next().is_some() {
                            return None;
                        }
                        Some(crate::KeyGeometry {
                            key: ime_key::Key::from_char(c),
                            x: key.bounds.left,
                            y: key.bounds.top,
                            width: key.bounds.right - key.bounds.left,
                            height: key.bounds.bottom - key.bounds.top,
                        })
                    })
                    .collect(),
            };
            let words: Vec<_> = engine
                .spelling
                .common(true, 64)
                .map(|id| engine.entry(id).word.to_owned())
                .filter(|word| {
                    word.chars().count() >= 4
                        && word.chars().all(|c| {
                            geometry.keys.iter().any(|k| {
                                k.key.to_char().map(crate::gesture::folded)
                                    == Some(crate::gesture::folded(c))
                            })
                        })
                })
                .take(3)
                .collect();
            assert!(!words.is_empty(), "{tag} lacks representable vocabulary");
            for word in words {
                for jitter in [0., 0.001, 0.1] {
                    let turkish = locale.id.language.as_str() == "tr";
                    let mut stroke = physical_stroke(&word, &geometry, turkish);
                    for (i, point) in stroke.points.iter_mut().enumerate() {
                        point.x += jitter * (i % 2) as f32;
                        point.y -= jitter;
                    }
                    if let Some(count) = sample_count {
                        let points = &stroke.points;
                        let first = points[0];
                        let last = *points.last().unwrap();
                        stroke.points = (0..count)
                            .map(|i| {
                                if i == 0 {
                                    return first;
                                }
                                if i + 1 == count {
                                    return last;
                                }
                                let at = (points.len() - 1) as f32 * i as f32 / (count - 1) as f32;
                                let left = at.floor() as usize;
                                let right = (left + 1).min(points.len() - 1);
                                let t = at - left as f32;
                                ime_core::SwipePoint {
                                    x: points[left].x + (points[right].x - points[left].x) * t,
                                    y: points[left].y + (points[right].y - points[left].y) * t,
                                    time: first.time
                                        + ((last.time - first.time) as u128 * i as u128
                                            / (count - 1) as u128)
                                            as u64,
                                }
                            })
                            .collect();
                    }
                    let raw = word.chars().next().unwrap();
                    let initial = crate::gesture::folded(raw);
                    let mut ids = initials(&engine, initial);
                    if turkish && matches!(raw, 'I' | 'ı') {
                        ids.extend(initials(&engine, if initial == 'i' { 'ı' } else { 'i' }));
                        ids.sort_unstable();
                        ids.dedup();
                    }
                    for limit in [6, 48] {
                        let fast = super::decode(
                            &stroke,
                            "",
                            &geometry,
                            engine.vocabulary(),
                            ids.iter().copied(),
                            super::Scoring {
                                block_offensive: true,
                                limit,
                                turkish,
                            },
                        );
                        if sample_count.is_some() {
                            let scalar = super::score::<true, true, false>(
                                &stroke,
                                "",
                                &geometry,
                                engine.vocabulary(),
                                ids.iter().copied(),
                                super::Scoring {
                                    block_offensive: true,
                                    limit,
                                    turkish,
                                },
                            );
                            assert_eq!(
                                fast, scalar,
                                "bit-identical scalar/cache {tag}/{word}/{jitter}/{limit}"
                            );
                        }
                        let full = super::reference::decode_language::<false, false>(
                            &stroke,
                            "",
                            &geometry,
                            engine.vocabulary(),
                            ids.iter().copied(),
                            super::Scoring {
                                block_offensive: true,
                                limit,
                                turkish,
                            },
                        );
                        assert_eq!(
                            fast.iter().map(|v| v.0).collect::<Vec<_>>(),
                            full.iter().map(|v| v.0).collect::<Vec<_>>(),
                            "{tag}/{word}/{jitter}/{limit}"
                        );
                        cases += 1;
                        for pair in full.windows(2) {
                            let gap = (pair[1].1 - pair[0].1).abs();
                            if gap == 0. {
                                ties += 1
                            } else {
                                min_gap = min_gap.min(gap)
                            }
                        }
                        for (a, b) in fast.iter().zip(&full) {
                            max_difference = max_difference.max((a.1 - b.1).abs());
                            assert!((a.1 - b.1).abs() < 1e-5, "{tag}/{word}: {a:?} != {b:?}");
                        }
                    }
                }
            }
        }
        eprintln!(
            "all23 curve samples={sample_count:?} cases={cases} maximum_cost_delta={max_difference} minimum_positive_adjacent_gap={min_gap} exact_ties={ties}"
        );
    }

    #[test]
    fn bounded_curve_ranking_equals_complete_scoring() {
        let geometry = crate::KeyboardGeometry::qwerty();
        for tag in ["en-US", "fi-FI", "lv-LV"] {
            let locale = tag.parse().unwrap();
            let engine = crate::LatinDictionary::from_packed(
                crate::bundled_bytes::packed(&locale),
                locale.id.language.as_str(),
            );
            for word in ["keyboard", "hello", "kiitos", "paldies"] {
                let stroke = ime_core::SwipeStroke {
                    id: 1,
                    text: word.chars().next().unwrap().to_string(),
                    sliding: true,
                    finished: true,
                    points: word
                        .chars()
                        .enumerate()
                        .map(|(i, c)| {
                            let key = geometry
                                .keys
                                .iter()
                                .find(|key| key.key.to_char() == Some(c))
                                .unwrap();
                            ime_core::SwipePoint {
                                x: key.x + key.width / 2.,
                                y: key.y + key.height / 2.,
                                time: 100 + i as u64 * 90,
                            }
                        })
                        .collect(),
                };
                for limit in [1, 6, 48, 128] {
                    let ids = initials(&engine, word.chars().next().unwrap());
                    let fast = super::decode(
                        &stroke,
                        "",
                        &geometry,
                        engine.vocabulary(),
                        ids.iter().copied(),
                        super::Scoring {
                            block_offensive: true,
                            limit,
                            turkish: false,
                        },
                    );
                    let full = super::reference::decode_language::<false, false>(
                        &stroke,
                        "",
                        &geometry,
                        engine.vocabulary(),
                        ids.iter().copied(),
                        super::Scoring {
                            block_offensive: true,
                            limit,
                            turkish: false,
                        },
                    );
                    assert_eq!(
                        fast.iter().map(|v| v.0).collect::<Vec<_>>(),
                        full.iter().map(|v| v.0).collect::<Vec<_>>(),
                        "{tag}/{word}/{limit}"
                    );
                    for (a, b) in fast.iter().zip(&full) {
                        assert!((a.1 - b.1).abs() < 1e-5, "{tag}/{word}: {a:?} != {b:?}");
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/reference/gesture_curve.rs"]
mod reference;
