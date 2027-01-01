//! Bounded lattice search shared by reading-to-word decoders. A language supplies
//! lexical edges, scores and transition constraints, not its own search loop.

#[derive(Debug, Clone)]
pub struct Edge<T> {
    pub end: usize,
    pub score: f64,
    pub value: T,
}

#[derive(Debug, Clone)]
pub struct Path<T> {
    pub score: f64,
    pub values: Vec<T>,
}

pub fn search<T: Clone>(
    length: usize,
    beam_width: usize,
    mut edges: impl FnMut(usize) -> Vec<Edge<T>>,
    transition: impl Fn(Option<&T>, &T) -> Option<f64>,
) -> Vec<Path<T>> {
    assert!(beam_width > 0);
    let mut paths: Vec<Vec<Path<T>>> = vec![Vec::new(); length + 1];
    paths[0].push(Path {
        score: 0.0,
        values: Vec::new(),
    });
    for start in 0..length {
        let prefixes = std::mem::take(&mut paths[start]);
        if prefixes.is_empty() {
            continue;
        }
        for edge in edges(start) {
            assert!(
                edge.end > start && edge.end <= length,
                "lexical edges must advance within the reading"
            );
            for prefix in &prefixes {
                let Some(transition_score) = transition(prefix.values.last(), &edge.value) else {
                    continue;
                };
                let score = prefix.score + edge.score + transition_score;
                let destination = &mut paths[edge.end];
                let index = destination.partition_point(|path| path.score >= score);
                if index >= beam_width {
                    continue;
                }
                let mut values = prefix.values.clone();
                values.push(edge.value.clone());
                destination.insert(index, Path { score, values });
                destination.truncate(beam_width);
            }
        }
    }
    std::mem::take(&mut paths[length])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retains_a_lower_scoring_prefix_needed_by_a_later_transition() {
        let result = search(
            2,
            4,
            |at| match at {
                0 => vec![
                    Edge {
                        end: 1,
                        score: 10.0,
                        value: 'a',
                    },
                    Edge {
                        end: 1,
                        score: 9.0,
                        value: 'b',
                    },
                ],
                _ => vec![Edge {
                    end: 2,
                    score: 5.0,
                    value: 'c',
                }],
            },
            |previous, next| (previous != Some(&'a') || *next != 'c').then_some(0.0),
        );
        assert_eq!(result[0].values, ['b', 'c']);
        assert_eq!(result[0].score, 14.0);
    }
    #[test]
    fn bounded_search_preserves_stable_order_for_equal_scores() {
        let result = search(
            1,
            2,
            |_| {
                ['a', 'b', 'c']
                    .map(|value| Edge {
                        end: 1,
                        score: 0.0,
                        value,
                    })
                    .to_vec()
            },
            |_, _| Some(0.0),
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].values, ['a']);
        assert_eq!(result[1].values, ['b']);
    }
}
