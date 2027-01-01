//! Shared next-character probabilities and spelling proximity costs.

use std::collections::{BTreeMap, BTreeSet};

use ime_key::Key;
use serde::{Deserialize, Serialize};

/// A probability assigned to a possible next Unicode scalar.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct NextKeyProbability {
    pub key: Key,
    pub probability: f32,
}

/// A compact character n-gram model shared by every language decoder.
///
/// Training text is expected to use the keystroke representation for the
/// language: Latin words, Japanese romaji readings, or compact pinyin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharNGramModel {
    order: usize,
    counts: BTreeMap<String, BTreeMap<char, u64>>,
    alphabet: BTreeSet<char>,
}

impl CharNGramModel {
    pub fn train_weighted<I, S>(order: usize, samples: I) -> Self
    where
        I: IntoIterator<Item = (S, u32)>,
        S: AsRef<str>,
    {
        assert!(order > 0, "n-gram order must be positive");
        let mut model = Self {
            order,
            counts: BTreeMap::new(),
            alphabet: BTreeSet::new(),
        };
        for (sample, weight) in samples {
            if weight == 0 {
                continue;
            }
            let mut context = Vec::new();
            for next in sample.as_ref().chars() {
                let next = Key::from_char(next).to_char().unwrap_or(next);
                model.alphabet.insert(next);
                model.increment("", next, weight);
                for length in 1..=context.len().min(order.saturating_sub(1)) {
                    let key: String = context[context.len() - length..].iter().collect();
                    model.increment(&key, next, weight);
                }
                context.push(next);
            }
        }
        model
    }

    pub fn probabilities(&self, context: &str) -> Vec<NextKeyProbability> {
        if self.alphabet.is_empty() {
            return Vec::new();
        }
        // Only the last order-1 scalars can affect a character n-gram. Editor
        // context can be long; bound both normalization and scratch allocation.
        let mut context: Vec<char> = context
            .chars()
            .rev()
            .take(self.order.saturating_sub(1))
            .map(|character| Key::from_char(character).to_char().unwrap_or(character))
            .collect();
        context.reverse();
        let max_length = context.len().min(self.order.saturating_sub(1));
        let mut scores = vec![0.0; self.alphabet.len()];
        let mut total_weight = 0.0;

        // Interpolate all available orders, favoring the longest matching context.
        for length in 0..=max_length {
            let key: String = context[context.len() - length..].iter().collect();
            let Some(counts) = self.counts.get(&key) else {
                continue;
            };
            let total: u64 = counts.values().sum();
            if total == 0 {
                continue;
            }
            let weight = 2_f64.powi(length as i32);
            total_weight += weight;
            for (character, score) in self.alphabet.iter().zip(&mut scores) {
                let count = counts.get(character).copied().unwrap_or(0) as f64;
                let smoothed = (count + 0.25) / (total as f64 + 0.25 * self.alphabet.len() as f64);
                *score += weight * smoothed;
            }
        }

        let mut result: Vec<_> = self
            .alphabet
            .iter()
            .zip(scores)
            .map(|(character, score)| NextKeyProbability {
                key: Key::from_char(*character),
                probability: (score / total_weight) as f32,
            })
            .collect();
        result.sort_by(|left, right| {
            right
                .probability
                .total_cmp(&left.probability)
                .then(left.key.cmp(&right.key))
        });
        result
    }

    pub fn probability(&self, context: &str, next: char) -> f32 {
        self.probabilities(context)
            .into_iter()
            .find(|candidate| candidate.key == Key::from_char(next))
            .map_or(0.0, |candidate| candidate.probability)
    }

    fn increment(&mut self, context: &str, next: char, weight: u32) {
        *self
            .counts
            .entry(context.to_owned())
            .or_default()
            .entry(next)
            .or_default() += u64::from(weight);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct KeyGeometry {
    pub key: Key,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Key positions used to filter predictions and score spelling candidates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(uniffi::Record))]
pub struct KeyboardGeometry {
    pub keys: Vec<KeyGeometry>,
}

impl KeyboardGeometry {
    pub fn qwerty() -> Self {
        let mut keys = Vec::new();
        for (row, (letters, offset)) in [("qwertyuiop", 0.0), ("asdfghjkl", 0.5), ("zxcvbnm", 1.5)]
            .into_iter()
            .enumerate()
        {
            for (column, codepoint) in letters.chars().enumerate() {
                keys.push(KeyGeometry {
                    key: Key::from_char(codepoint),
                    x: column as f32 + offset,
                    y: row as f32,
                    width: 1.0,
                    height: 1.0,
                });
            }
        }
        Self { keys }
    }

    pub fn substitution_cost(&self, typed: char, candidate: char, x: i32, y: i32) -> f32 {
        if typed.eq_ignore_ascii_case(&candidate) {
            return 0.0;
        }
        let candidate_key = Key::from_char(candidate);
        let Some(target) = self.keys.iter().find(|key| key.key == candidate_key) else {
            return 1.0;
        };
        if x >= 0 && y >= 0 {
            let dx = (x as f32 - (target.x + target.width / 2.0)) / target.width.max(1.0);
            let dy = (y as f32 - (target.y + target.height / 2.0)) / target.height.max(1.0);
            return (0.35 + (dx * dx + dy * dy).sqrt() * 0.3).clamp(0.35, 1.25);
        }
        let typed_key = Key::from_char(typed);
        let Some(source) = self.keys.iter().find(|key| key.key == typed_key) else {
            return 1.0;
        };
        let dx = target.x - source.x;
        let dy = target.y - source.y;
        if dx * dx + dy * dy <= 2.1 { 0.65 } else { 1.0 }
    }
}

impl Default for KeyboardGeometry {
    fn default() -> Self {
        Self::qwerty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_trigram_context_changes_next_key_probability() {
        let model = CharNGramModel::train_weighted(
            3,
            [("the", 100), ("that", 40), ("two", 20), ("tea", 5)],
        );
        assert!(model.probability("th", 'e') > model.probability("th", 'a'));
        assert!(model.probability("t", 'h') > model.probability("t", 'w'));
        let sum: f32 = model
            .probabilities("th")
            .iter()
            .map(|value| value.probability)
            .sum();
        assert!((sum - 1.0).abs() < 0.0001);
    }

    #[test]
    fn model_round_trips_as_portable_data() {
        let model = CharNGramModel::train_weighted(3, [("nihon", 10), ("ninja", 2)]);
        let encoded = rmp_serde::to_vec_named(&model).unwrap();
        let decoded: CharNGramModel = rmp_serde::from_slice(&encoded).unwrap();
        assert_eq!(decoded, model);
    }
}

#[cfg(feature = "bindings")]
uniffi::setup_scaffolding!();
