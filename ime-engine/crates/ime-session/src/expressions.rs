//! Shared emoji/kaomoji composition and candidates for every language decoder.
use crate::Decoder;
use ime_candidates::CandidateList;
use ime_core::{Action, Candidate, Composition, EditorKind, Operation};

#[derive(Default)]
pub struct ExpressionState {
    shortcode: Option<String>,
    raw: String,
    candidates: CandidateList<String>,
}
impl ExpressionState {
    pub fn composition(&self) -> Option<Composition> {
        self.shortcode.as_ref().map(|text| Composition {
            text: text.clone(),
            cursor: text.len(),
            ..Composition::default()
        })
    }
    pub fn candidate(&self, id: &str) -> Option<&Candidate> {
        self.candidates.candidate(id)
    }
}

// Reset the decoder without committing or learning the replaced reading.
fn replace(decoder: &mut impl Decoder, text: String) -> Vec<Operation> {
    let (before, after) = decoder.surrounding_text();
    let before = format!("{before}{text}");
    let after = after.to_owned();
    *decoder.expressions_mut() = ExpressionState::default();
    let _ = decoder.select_text(&before, &after);
    vec![Operation::Commit { text }, Operation::FinishComposition]
}

pub(crate) fn finish(decoder: &mut impl Decoder) -> Option<Vec<Operation>> {
    let text = decoder.expressions().shortcode.clone()?;
    Some(replace(decoder, text))
}

pub(crate) fn process(decoder: &mut impl Decoder, action: &Action) -> Option<Vec<Operation>> {
    if let Action::SelectCandidate { id } = action
        && decoder.suggests()
        && let Some(text) = decoder.expressions().candidates.get(id).cloned()
    {
        return Some(replace(decoder, text));
    }
    if let Some(mut token) = decoder.expressions().shortcode.clone() {
        match action {
            Action::Text { text, .. } | Action::KanaKey { kana: text }
                if !token[1..].contains(':')
                    && text
                        .chars()
                        .all(|c| c.is_alphanumeric() || "_+-:".contains(c)) =>
            {
                token.push_str(text);
            }
            Action::Delete => {
                token.pop();
            }
            Action::Cancel => {
                token.clear();
            }
            Action::SelectCandidate { .. } => return Some(Vec::new()),
            _ => {
                let mut ops = replace(decoder, token);
                ops.extend(decoder.apply(action.clone()));
                return Some(ops);
            }
        }
        decoder.expressions_mut().shortcode = (!token.is_empty()).then(|| token.clone());
        return Some(vec![Operation::Compose {
            cursor: token.len(),
            text: token,
        }]);
    }
    if let Action::Text { text, .. } = action {
        let (before, _) = decoder.surrounding_text();
        if text.starts_with(':')
            && decoder.composition().text.is_empty()
            && !matches!(decoder.session().kind, EditorKind::Url | EditorKind::Email)
            && before
                .chars()
                .last()
                .is_none_or(|c| c.is_whitespace() || "([{\"".contains(c))
            && text[1..]
                .trim_end_matches(':')
                .chars()
                .all(|c| c.is_alphanumeric() || "_+-".contains(c))
        {
            decoder.expressions_mut().shortcode = Some(text.clone());
            return Some(vec![Operation::Compose {
                text: text.clone(),
                cursor: text.len(),
            }]);
        }
    }
    let empty = decoder.composition().text.is_empty();
    let state = decoder.expressions_mut();
    if empty {
        state.raw.clear();
    }
    match action {
        Action::Text { text, .. } | Action::KanaKey { kana: text } => state.raw.push_str(text),
        Action::Delete => {
            state.raw.pop();
        }
        Action::SelectCandidate { .. } => {}
        _ => state.raw.clear(),
    }
    None
}

pub(crate) fn suggestions(
    decoder: &mut (impl Decoder + ?Sized),
    mut words: Vec<Candidate>,
) -> Vec<Candidate> {
    let composition = decoder.composition();
    let explicit = decoder.expressions().shortcode.is_some();
    let limit = decoder.settings().candidate_count;
    let mut values = Vec::new();
    if !composition.text.is_empty()
        && decoder.suggests()
        && !matches!(decoder.session().kind, EditorKind::Url | EditorKind::Email)
    {
        let query = if explicit {
            composition.text.clone()
        } else {
            decoder.expressions().raw.clone()
        };
        let queries = [
            query.as_str(),
            composition.reading.as_str(),
            composition.text.as_str(),
        ];
        for (index, query) in queries.into_iter().enumerate() {
            if queries[..index].contains(&query) {
                continue;
            }
            if query.is_empty() || (!explicit && query.is_ascii() && query.len() < 3) {
                continue;
            }
            values.extend(ime_emoji::expression_suggestions(query, limit));
            if explicit {
                break;
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    values.retain(|text| seen.insert(text.clone()) && !words.iter().any(|c| c.text == *text));
    // Reserve the first word candidate and expose expressions near the front.
    values.truncate(if explicit {
        limit
    } else {
        limit.saturating_sub(1).min(4)
    });
    decoder
        .expressions_mut()
        .candidates
        .replace(values.into_iter().map(|text| {
            (
                Candidate {
                    text: text.clone(),
                    ..Candidate::default()
                },
                text,
            )
        }));
    let faces = decoder.expressions().candidates.snapshot();
    if explicit {
        return faces;
    }
    let position = words.len().min(1);
    words.splice(position..position, faces);
    words
}
