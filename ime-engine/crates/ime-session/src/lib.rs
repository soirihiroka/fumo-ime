//! The single input-event loop. Language decoders change their state and return
//! editor effects; this coordinator always recomputes suggestions and publishes
//! one coherent snapshot after the event.
use ime_core::{Action, Candidate, Composition, EngineSettings, Operation, Session, Update};

mod expressions;
pub use expressions::ExpressionState;

pub trait Decoder {
    fn expressions(&self) -> &ExpressionState;
    fn expressions_mut(&mut self) -> &mut ExpressionState;
    fn settings(&self) -> &EngineSettings;
    fn settings_mut(&mut self) -> &mut EngineSettings;
    fn begin(&mut self, session: Session) -> Vec<Operation>;
    fn apply(&mut self, action: Action) -> Vec<Operation>;
    fn select_text(&mut self, before: &str, after: &str) -> Vec<Operation>;
    fn end(&mut self) -> Vec<Operation>;
    fn session(&self) -> &Session;
    /// Editor text outside the active composition, or around the caret when idle.
    fn surrounding_text(&self) -> (&str, &str) {
        (
            &self.session().surrounding_before,
            &self.session().surrounding_after,
        )
    }
    fn composition(&self) -> Composition;
    /// Current input spelling around the caret. Native contact snapshots can
    /// revise/replay a composition; predictors must read its resolved state
    /// instead of appending each stroke's starting letter as a fresh keystroke.
    fn key_context(&self) -> (String, String) {
        let composition = self.composition();
        let (before, after) = self.surrounding_text();
        let (prefix, suffix) = composition.text.split_at(composition.cursor);
        (format!("{before}{prefix}"), format!("{suffix}{after}"))
    }
    fn suggestions(&mut self) -> Vec<Candidate>;
    /// Static language model support for text predictions competing for
    /// space with keyword associations. No user history is consulted.
    fn continuation_count(&self, _word: &str) -> usize {
        0
    }
    fn candidate(&self, id: &str) -> Option<&Candidate>;
    fn undo_correction_id(&self) -> Option<&str> {
        None
    }
    /// Input-key spellings with corpus weights, in the same format for every language.
    fn key_training_samples(&self) -> Vec<(String, u32)>;

    fn personalizes(&self) -> bool {
        self.session()
            .allows_personalization(self.settings().personalized_suggestions)
    }

    fn suggests(&self) -> bool {
        self.settings().suggestions
            && self.session().allow_suggestions
            && !self.session().kind.is_direct()
    }

    fn predicting(&self) -> bool {
        self.composition().text.is_empty()
    }
}

/// Host-facing lifecycle. Every decoder receives exactly the same event flow.
pub trait Engine: Decoder {
    fn configure(&mut self, settings: EngineSettings) -> Update;
    fn start(&mut self, session: Session) -> Update;
    fn process(&mut self, action: Action) -> Update;
    fn selection_changed(&mut self, before: &str, after: &str) -> Update;
    fn finish(&mut self) -> Update;
}

impl<T: Decoder> Engine for T {
    fn configure(&mut self, settings: EngineSettings) -> Update {
        *self.settings_mut() = settings;
        update(self, Vec::new())
    }
    fn start(&mut self, session: Session) -> Update {
        *self.expressions_mut() = ExpressionState::default();
        let operations = self.begin(session);
        update(self, operations)
    }
    fn process(&mut self, action: Action) -> Update {
        let operations = if self.session().kind.is_direct() {
            direct_input(action)
        } else if let Some(operations) = expressions::process(self, &action) {
            operations
        } else if action == Action::Space && {
            let composition = self.composition();
            composition.cursor < composition.text.len()
                || self.surrounding_text().1.starts_with(char::is_alphanumeric)
        } {
            literal_space(self)
        } else {
            self.apply(action)
        };
        update(self, operations)
    }
    fn selection_changed(&mut self, before: &str, after: &str) -> Update {
        let had_shortcode = self.expressions().composition().is_some();
        *self.expressions_mut() = ExpressionState::default();
        let mut operations = self.select_text(before, after);
        if had_shortcode && !operations.contains(&Operation::FinishComposition) {
            operations.push(Operation::FinishComposition);
        }
        update(self, operations)
    }
    fn finish(&mut self) -> Update {
        let operations = expressions::finish(self).unwrap_or_else(|| self.end());
        *self.expressions_mut() = ExpressionState::default();
        update(self, operations)
    }
}

// Password/numeric editors have the same semantics in every language: insert
// the supplied text directly and leave composition/conversion state untouched.
fn direct_input(action: Action) -> Vec<Operation> {
    match action {
        Action::Text { text, .. } | Action::KanaKey { kana: text } => {
            vec![Operation::Commit { text }]
        }
        Action::Space => vec![Operation::Commit { text: " ".into() }],
        Action::Enter => vec![Operation::PerformEnter],
        Action::Delete => vec![Operation::DeleteSurrounding {
            before: 1,
            after: 0,
        }],
        Action::MoveCursor { delta } => vec![Operation::MoveCursor { delta }],
        _ => Vec::new(),
    }
}

/// Leave the displayed composition intact and insert at the existing caret.
/// This is an edit, not a word-completion or conversion event: no learning,
/// correction, cursor movement, or replacement of surrounding text.
pub fn literal_space(decoder: &mut impl Decoder) -> Vec<Operation> {
    let composition = decoder.composition();
    let (prefix, suffix) = composition.text.split_at(composition.cursor);
    let (before, after) = decoder.surrounding_text();
    let before = format!("{before}{prefix} ");
    let after = format!("{suffix}{after}");
    let _ = decoder.select_text(&before, &after);
    vec![
        Operation::FinishComposition,
        Operation::Commit { text: " ".into() },
    ]
}

/// Also used when preferences change without an editor event.
pub fn update(decoder: &mut (impl Decoder + ?Sized), operations: Vec<Operation>) -> Update {
    let words = decoder.suggestions();
    let mut candidates = expressions::suggestions(decoder, words);
    let settings = decoder.settings();
    let predicting = decoder.predicting() && decoder.expressions().composition().is_none();
    if !decoder.suggests() || (predicting && !settings.next_word_predictions) {
        candidates.clear();
    }
    candidates.truncate(settings.candidate_count);
    Update {
        generation: decoder.session().generation,
        composition: decoder.composition(),
        candidates,
        predicting,
        undo_correction_id: decoder.undo_correction_id().map(str::to_owned),
        operations,
        next_keys: Vec::new(),
    }
}
