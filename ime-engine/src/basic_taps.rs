//! Native tap transport while language data is absent. A Swipe frame includes
//! finished taps AND still-held contacts; it is not necessarily a model gesture.
use ime_core::{Action, SwipeStroke};
use std::collections::{BTreeMap, VecDeque};

#[derive(Default)]
pub(crate) struct BasicTaps {
    pending: BTreeMap<u64, SwipeStroke>,
    retired: VecDeque<u64>,
}
impl BasicTaps {
    pub fn clear(&mut self) {
        self.pending.clear();
        self.retired.clear();
    }
    fn retire(&mut self, id: u64) {
        self.retired.push_back(id);
        while self.retired.len() > 256 {
            self.retired.pop_front();
        }
    }
    pub fn actions(&mut self, action: Action) -> Vec<Action> {
        match action {
            Action::Swipe { strokes } => {
                for stroke in strokes {
                    if self.retired.contains(&stroke.id) {
                        continue;
                    }
                    if stroke.sliding {
                        self.pending.remove(&stroke.id);
                        self.retire(stroke.id);
                        continue;
                    }
                    if stroke.points.is_empty()
                        || stroke.points.len() > 257
                        || stroke.text.chars().count() != 1
                        || !stroke
                            .text
                            .chars()
                            .all(|c| ime_core::is_lexical_character(c) || c == '\'')
                        || !stroke
                            .points
                            .iter()
                            .all(|point| point.x.is_finite() && point.y.is_finite())
                        || !stroke
                            .points
                            .windows(2)
                            .all(|points| points[0].time <= points[1].time)
                    {
                        continue;
                    }
                    let update = self.pending.get(&stroke.id).is_none_or(|previous| {
                        !previous.finished
                            && previous.points.last().unwrap().time
                                <= stroke.points.last().unwrap().time
                    });
                    if update {
                        self.pending.insert(stroke.id, stroke);
                    }
                }
                self.drain(false)
            }
            Action::CancelSwipe { id } => {
                self.pending.remove(&id);
                self.retire(id);
                self.drain(false)
            }
            action => {
                // Match the normal decoder's contact retirement at text/control
                // boundaries: finish completed taps, cancel unconfirmed held
                // contacts, then apply the control. Late lifts cannot add ghosts.
                let mut actions = self.finish();
                actions.push(action);
                actions
            }
        }
    }
    pub fn flush(&mut self) -> Vec<Action> {
        self.drain(true)
    }
    pub fn finish(&mut self) -> Vec<Action> {
        let actions = self.flush();
        self.cancel_pending();
        actions
    }

    pub fn cancel_pending(&mut self) {
        for id in std::mem::take(&mut self.pending).into_keys() {
            self.retire(id);
        }
    }
    fn drain(&mut self, barrier: bool) -> Vec<Action> {
        let mut ordered: Vec<_> = self
            .pending
            .iter()
            .map(|(&id, stroke)| (stroke.points[0].time, id))
            .collect();
        ordered.sort_unstable();
        let mut actions = Vec::new();
        for (_, id) in ordered {
            if !self.pending[&id].finished {
                if barrier {
                    continue;
                }
                break;
            }
            let stroke = self.pending.remove(&id).unwrap();
            self.retire(id);
            let point = stroke.points[0];
            actions.push(Action::Text {
                text: stroke.text,
                x: point.x as i32,
                y: point.y as i32,
            });
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ime_core::SwipePoint;
    fn tap(id: u64, text: &str, time: u64, finished: bool) -> SwipeStroke {
        SwipeStroke {
            id,
            text: text.into(),
            sliding: false,
            finished,
            points: vec![SwipePoint {
                x: 12.0,
                y: 34.0,
                time,
            }],
        }
    }
    fn frame(strokes: Vec<SwipeStroke>) -> Action {
        Action::Swipe { strokes }
    }
    fn texts(actions: Vec<Action>) -> Vec<String> {
        actions
            .into_iter()
            .map(|action| match action {
                Action::Text { text, x: 12, y: 34 } => text,
                action => panic!("unexpected action: {action:?}"),
            })
            .collect()
    }
    #[test]
    fn rolling_native_taps_keep_down_order_and_ignore_replayed_finals() {
        let mut taps = BasicTaps::default();
        assert!(
            taps.actions(frame(vec![tap(1, "a", 10, false), tap(2, "ñ", 20, true)]))
                .is_empty()
        );
        assert_eq!(
            texts(taps.actions(frame(vec![tap(1, "a", 10, true)]))),
            ["a", "ñ"]
        );
        assert!(taps.actions(frame(vec![tap(2, "ñ", 20, true)])).is_empty());
    }
    #[test]
    fn cancelled_or_sliding_contacts_do_not_eat_other_finished_taps() {
        let mut taps = BasicTaps::default();
        taps.actions(frame(vec![tap(1, "a", 10, false), tap(2, "b", 20, true)]));
        assert_eq!(texts(taps.actions(Action::CancelSwipe { id: 1 })), ["b"]);
        assert!(taps.actions(frame(vec![tap(1, "a", 10, true)])).is_empty());
        let mut sliding = tap(3, "x", 30, false);
        sliding.sliding = true;
        assert_eq!(
            texts(taps.actions(frame(vec![sliding, tap(4, "c", 40, true)]))),
            ["c"]
        );
    }
    #[test]
    fn space_delete_and_finish_fence_completed_taps_without_committing_held_keys() {
        let mut taps = BasicTaps::default();
        taps.actions(frame(vec![tap(1, "a", 10, false), tap(2, "b", 20, true)]));
        let actions = taps.actions(Action::Space);
        assert!(matches!(&actions[..], [Action::Text{text,..},Action::Space] if text=="b"));
        assert!(taps.actions(frame(vec![tap(1, "a", 10, true)])).is_empty());
        assert_eq!(taps.actions(Action::Delete), [Action::Delete]);
        taps.actions(frame(vec![tap(3, "x", 30, false), tap(4, "y", 40, true)]));
        assert_eq!(texts(taps.finish()), ["y"]);
        assert!(taps.actions(frame(vec![tap(3, "x", 30, true)])).is_empty());
        taps.clear();
        assert_eq!(
            texts(taps.actions(frame(vec![tap(3, "z", 50, true)]))),
            ["z"]
        );
    }
}
