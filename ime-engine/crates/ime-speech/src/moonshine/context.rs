//! Rust port of Moonshine Voice's MIT-licensed runtime context biaser.
use crate::{SpeechError, failed};
use std::collections::BTreeMap;

#[derive(Default)]
struct Node {
    children: BTreeMap<u32, usize>,
    depth: usize,
}
pub(super) struct Biaser {
    nodes: Vec<Node>,
    active: Vec<usize>,
}
impl Biaser {
    pub fn new(context: &str, tokenizer: &tokenizers::Tokenizer) -> Result<Self, SpeechError> {
        let terms = extract(context, |s| {
            tokenizer.encode(s, false).map(|v| v.len()).unwrap_or(0)
        });
        let mut this = Self {
            nodes: vec![Node::default()],
            active: vec![0],
        };
        for term in terms {
            for variant in [term.clone(), format!(" {term}")] {
                let ids = tokenizer.encode(variant, false).map_err(failed)?;
                this.add(ids.get_ids());
            }
        }
        Ok(this)
    }
    fn add(&mut self, tokens: &[u32]) {
        let mut node = 0;
        for &token in tokens {
            node = if let Some(&child) = self.nodes[node].children.get(&token) {
                child
            } else {
                let child = self.nodes.len();
                let depth = self.nodes[node].depth + 1;
                self.nodes[node].children.insert(token, child);
                self.nodes.push(Node {
                    children: BTreeMap::new(),
                    depth,
                });
                child
            };
        }
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.len() == 1
    }
    pub fn apply(&self, logits: &mut [f32]) {
        let mut bonuses = BTreeMap::<u32, f32>::new();
        for &node in &self.active {
            let bonus = 2. * (1. + ((self.nodes[node].depth + 1) as f32).ln());
            for &token in self.nodes[node].children.keys() {
                bonuses
                    .entry(token)
                    .and_modify(|b| *b = b.max(bonus))
                    .or_insert(bonus);
            }
        }
        for (token, bonus) in bonuses {
            if let Some(logit) = logits.get_mut(token as usize) {
                *logit += bonus;
            }
        }
    }
    pub fn advance(&mut self, token: u32) {
        let mut active = vec![0];
        for &node in &self.active {
            if let Some(&child) = self.nodes[node].children.get(&token) {
                active.push(child);
            }
        }
        self.active = active;
    }
}
fn words(text: &str) -> Vec<String> {
    let text = text
        .replace(['’', '‘'], "'")
        .replace(['“', '”', '–', '—', '…', '\u{a0}'], " ");
    text.split(|c: char| c.is_ascii() && !c.is_ascii_alphanumeric() && c != '\'' && c != '-')
        .filter_map(|word| {
            let word = word.trim_matches(['\'', '-']);
            let word = word
                .strip_suffix("'s")
                .or_else(|| word.strip_suffix("'S"))
                .unwrap_or(word)
                .trim_matches(['\'', '-']);
            (word.chars().count() >= 3 && !word.chars().any(|c| c.is_ascii_digit()))
                .then(|| word.to_owned())
        })
        .collect()
}
fn extract(context: &str, subwords: impl Fn(&str) -> usize) -> Vec<String> {
    let mut surfaces = BTreeMap::<String, (usize, usize)>::new();
    for (index, word) in words(context).into_iter().enumerate() {
        let stats = surfaces.entry(word).or_insert((0, index));
        stats.0 += 1;
    }
    // surface, surface count, total occurrences, first position, subword count
    let mut groups = BTreeMap::<String, (String, usize, usize, usize, usize)>::new();
    for (surface, (count, first)) in surfaces {
        let entry =
            groups
                .entry(surface.to_ascii_lowercase())
                .or_insert((surface.clone(), 0, 0, first, 0));
        entry.2 += count;
        if count > entry.1 || (count == entry.1 && first < entry.3) {
            entry.0 = surface;
            entry.1 = count;
            entry.3 = first;
        }
    }
    let mut candidates: Vec<_> = groups
        .into_values()
        .filter_map(|mut e| {
            e.4 = subwords(&format!(" {}", e.0));
            (e.4 >= 2).then_some(e)
        })
        .collect();
    candidates.sort_by(|a, b| b.2.cmp(&a.2).then(b.4.cmp(&a.4)).then(a.3.cmp(&b.3)));
    candidates.into_iter().take(200).map(|e| e.0).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn context_preserves_common_spelling_and_ignores_digits() {
        assert_eq!(
            words("Tellson’s — IPv6 and Jones'"),
            ["Tellson", "and", "Jones"]
        );
        assert_eq!(
            extract("Ceph ceph Ceph Kubernetes ordinary", |s| {
                if s == " ordinary" { 1 } else { 2 }
            }),
            ["Ceph", "Kubernetes"]
        );
    }
    #[test]
    fn overlapping_terms_use_max_bonus_and_reset_after_divergence() {
        let mut b = Biaser {
            nodes: vec![Node::default()],
            active: vec![0],
        };
        b.add(&[1, 2]);
        b.add(&[2]);
        let mut logits = vec![0.; 4];
        b.apply(&mut logits);
        assert_eq!(logits, [0., 2., 2., 0.]);
        b.advance(1);
        let mut logits = vec![0.; 4];
        b.apply(&mut logits);
        assert!((logits[2] - 2. * (1. + 2f32.ln())).abs() < 1e-6);
        b.advance(3);
        let mut logits = vec![0.; 4];
        b.apply(&mut logits);
        assert_eq!(logits, [0., 2., 2., 0.]);
    }
}
