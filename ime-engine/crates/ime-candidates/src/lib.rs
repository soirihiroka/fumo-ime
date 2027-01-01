//! Candidate identity, deduplication and selection are shared by all decoders.
use ime_core::Candidate;
use std::{
    cmp::Ordering,
    collections::HashSet,
    hash::Hash,
    sync::atomic::{AtomicU64, Ordering as AtomicOrdering},
};

/// Keep the first occurrence across the entire ranked list, not just adjacent
/// duplicates. Languages supply their own ranking and text normalization.
pub fn unique<T, K: Eq + Hash>(values: &mut Vec<T>, limit: usize, key: impl Fn(&T) -> K) {
    let mut seen = HashSet::new();
    values.retain(|value| seen.insert(key(value)));
    values.truncate(limit);
}

pub fn rank<T, K: Eq + Hash>(
    values: &mut Vec<T>,
    limit: usize,
    compare: impl FnMut(&T, &T) -> Ordering,
    key: impl Fn(&T) -> K,
) {
    values.sort_by(compare);
    unique(values, limit, key);
}

/// A candidate's opaque ID is valid only until the next published list. Payloads
/// stay in Rust; hosts send the ID back instead of reconstructing decoder state.
#[derive(Debug, Clone)]
pub struct CandidateList<T> {
    revision: u64,
    entries: Vec<(Candidate, T)>,
}
impl<T> Default for CandidateList<T> {
    fn default() -> Self {
        Self {
            revision: 0,
            entries: Vec::new(),
        }
    }
}
impl<T> CandidateList<T> {
    pub fn replace(&mut self, values: impl IntoIterator<Item = (Candidate, T)>) {
        static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);
        self.revision = NEXT_REVISION.fetch_add(1, AtomicOrdering::Relaxed);
        self.entries = values
            .into_iter()
            .enumerate()
            .map(|(index, (mut candidate, value))| {
                candidate.id = format!("{}:{index}", self.revision);
                (candidate, value)
            })
            .collect();
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
    pub fn first(&self) -> Option<&Candidate> {
        self.entries.first().map(|(candidate, _)| candidate)
    }
    pub fn get(&self, id: &str) -> Option<&T> {
        self.entries
            .iter()
            .find(|(candidate, _)| candidate.id == id)
            .map(|(_, value)| value)
    }
    pub fn snapshot(&self) -> Vec<Candidate> {
        self.entries
            .iter()
            .map(|(candidate, _)| candidate.clone())
            .collect()
    }
    pub fn candidate(&self, id: &str) -> Option<&Candidate> {
        self.entries
            .iter()
            .find(|(candidate, _)| candidate.id == id)
            .map(|(candidate, _)| candidate)
    }
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, value)| value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_selection_cannot_commit_a_different_word() {
        let mut list = CandidateList::default();
        list.replace([(Candidate::default(), "first")]);
        let stale = list.first().unwrap().id.clone();
        list.replace([(Candidate::default(), "second")]);
        assert_eq!(list.get(&stale), None);
        assert_eq!(list.get(&list.first().unwrap().id), Some(&"second"));
    }
    #[test]
    fn removes_nonadjacent_duplicates_without_reordering() {
        let mut values = vec![("same", 9), ("other", 8), ("same", 7)];
        rank(&mut values, 3, |a, b| b.1.cmp(&a.1), |value| value.0);
        assert_eq!(values, [("same", 9), ("other", 8)]);
    }
}
