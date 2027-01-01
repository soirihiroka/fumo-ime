//! Word-local provenance travels with the pending shape, including cancel restore.
use super::gesture_memory::Shape;
#[derive(Clone)]
pub(crate) struct PendingGesture {
    pub shape: Shape,
    original: String,
    edit: Edit,
}
#[derive(Clone)]
enum Edit {
    Erasing(String),
    Erased,
    Retyped,
    Unrelated,
}
impl PendingGesture {
    pub fn new(shape: Shape, original: String) -> Self {
        Self {
            shape,
            edit: Edit::Erasing(original.clone()),
            original,
        }
    }
    pub fn deleted(&mut self, before: &str, after: &str) {
        self.edit = match &self.edit {
            Edit::Erasing(expected)
                if before == expected
                    && before.starts_with(after)
                    && before.chars().count() == after.chars().count() + 1 =>
            {
                if after.is_empty() {
                    Edit::Erased
                } else {
                    Edit::Erasing(after.into())
                }
            }
            Edit::Retyped => {
                if after.is_empty() {
                    Edit::Erased
                } else {
                    Edit::Retyped
                }
            }
            _ => Edit::Unrelated,
        };
    }
    pub fn typed(&mut self, before: &str) {
        self.edit = match self.edit {
            Edit::Erased if before.is_empty() => Edit::Retyped,
            Edit::Retyped => Edit::Retyped,
            _ => Edit::Unrelated,
        };
    }
    pub fn disqualify(&mut self) {
        self.edit = Edit::Unrelated;
    }
    pub fn explicit_remap(&self, word: &str) -> bool {
        matches!(self.edit, Edit::Retyped) && word.to_lowercase() != self.original.to_lowercase()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pending() -> PendingGesture {
        let geometry = crate::KeyboardGeometry::qwerty();
        let stroke = ime_core::SwipeStroke {
            id: 1,
            text: "h".into(),
            sliding: true,
            finished: true,
            points: vec![
                ime_core::SwipePoint {
                    x: 1.,
                    y: 1.,
                    time: 1,
                },
                ime_core::SwipePoint {
                    x: 2.,
                    y: 1.,
                    time: 2,
                },
            ],
        };
        PendingGesture::new(
            Shape::capture(
                &[stroke],
                &geometry,
                super::super::gesture::GestureMode::Single,
            )
            .unwrap(),
            "help".into(),
        )
    }
    #[test]
    fn only_complete_erasure_then_manual_input_is_explicit() {
        let mut p = pending();
        p.deleted("help", "hel");
        p.typed("hel");
        assert!(!p.explicit_remap("world"));
        let mut p = pending();
        for (a, b) in [("help", "hel"), ("hel", "he"), ("he", "h"), ("h", "")] {
            p.deleted(a, b);
        }
        p.typed("");
        assert!(p.explicit_remap("world"));
        assert!(!p.explicit_remap("help"));
        let snapshot = p.clone();
        p.disqualify();
        assert!(!p.explicit_remap("world"));
        assert!(snapshot.explicit_remap("world"));
    }
}
