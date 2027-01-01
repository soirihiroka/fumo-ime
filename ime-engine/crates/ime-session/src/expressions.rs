//! Shared emoji/kaomoji composition and candidates for every language decoder.
use crate::Decoder;
use ime_candidates::CandidateList;
use ime_core::{Action, Candidate, Composition, EditorKind, Operation};

#[derive(Default)]
pub struct ExpressionState {
    shortcode: Option<String>,
    raw: String,
    candidates: CandidateList<Replacement>,
}

#[derive(Clone)]
struct Replacement {
    text: String,
    phrase: Option<String>,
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
        && let Some(selected) = decoder.expressions().candidates.get(id).cloned()
    {
        if let Some(phrase) = selected.phrase {
            let composing = decoder.composition();
            let (before, after) = decoder.surrounding_text();
            let Some(prefix) = phrase
                .strip_suffix(&composing.text)
                .and_then(|p| before.strip_suffix(p))
            else {
                return Some(Vec::new());
            };
            if composing.text.is_empty()
                || composing.cursor != composing.text.len()
                || after.starts_with(char::is_alphanumeric)
            {
                return Some(Vec::new());
            }
            let next = format!("{prefix}{}", selected.text);
            let after = after.to_owned();
            *decoder.expressions_mut() = ExpressionState::default();
            let _ = decoder.select_text(&next, &after);
            return Some(vec![
                Operation::FinishComposition,
                Operation::DeleteSurrounding {
                    before: phrase.chars().count(),
                    after: 0,
                },
                Operation::Commit {
                    text: selected.text,
                },
            ]);
        }
        return Some(replace(decoder, selected.text));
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
    let mut primary = 0;
    let mut phrase = None;
    if composition.text.is_empty()
        && decoder.predicting()
        && decoder.suggests()
        && decoder.settings().emoji_suggestions
        && decoder.settings().next_word_predictions
        && decoder.session().kind == EditorKind::Text
    {
        let before = decoder.surrounding_text().0;
        let last = before.split_whitespace().next_back().unwrap_or_default();
        values =
            ime_emoji::contextual_emoji(before, decoder.continuation_count(last), limit.min(2));
        primary = values.len();
    } else if !composition.text.is_empty()
        && decoder.suggests()
        && (explicit || decoder.settings().emoji_suggestions)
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
        if !explicit {
            // Predict from what Space would insert. Keep broader aliases
            // available after the leading word choices in the scroll strip.
            let term = words
                .iter()
                .find(|c| c.is_correction)
                .map_or(composition.text.as_str(), |c| c.text.as_str());
            if !term.is_ascii() || term.len() >= 3 {
                values = ime_emoji::inline_emoji(term, decoder.continuation_count(term), 2);
            }
            let (before, after) = decoder.surrounding_text();
            if decoder.session().kind == EditorKind::Text
                && composition.cursor == composition.text.len()
                && !after.starts_with(char::is_alphanumeric)
                && let Some(first) = before
                    .strip_suffix(' ')
                    .and_then(|s| s.rsplit(char::is_whitespace).next())
                && let Some(emoji) = ime_emoji::phrase_emoji(first, &composition.text)
            {
                phrase = Some((emoji, format!("{first} {}", composition.text)));
                values.insert(0, emoji.to_owned());
            }
            values.truncate(2);
            primary = values.len();
        }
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
    let mut overflow = values.split_off(primary);
    let mut unique =
        |text: &String| seen.insert(text.clone()) && !words.iter().any(|c| c.text == *text);
    values.retain(&mut unique);
    let leading = values.len();
    overflow.retain(unique);
    values.extend(overflow);
    // Keep the literal and best completion/correction visible together.
    // An explicit shortcode still gets the entire strip.
    let position = words.len().min(2).min(limit);
    values.truncate(if explicit {
        limit
    } else {
        limit.saturating_sub(position).min(4)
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
                Replacement {
                    phrase: phrase
                        .as_ref()
                        .filter(|(emoji, _)| *emoji == text)
                        .map(|(_, source)| source.clone()),
                    text,
                },
            )
        }));
    let mut faces = decoder.expressions().candidates.snapshot();
    if explicit {
        return faces;
    }
    let overflow = faces.split_off(leading.min(faces.len()));
    words.splice(position..position, faces);
    let rest = (position + leading + 1)
        .min(limit.saturating_sub(1))
        .min(words.len());
    words.splice(rest..rest, overflow);
    words
}
