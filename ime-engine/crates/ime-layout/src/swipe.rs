//! Lightweight pointer collection. Dictionary work stays on the engine worker.
use ime_core::{Action, SwipePoint, SwipeStroke};
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT_STROKE: AtomicU64 = AtomicU64::new(1);
const MAX_POINTS: usize = 256;

#[derive(Default)]
pub(crate) struct SwipeTracker {
    pub enabled: bool,
    pub strokes: BTreeMap<i64, SwipeStroke>,
    published: Vec<u64>,
    last_emit: u64,
}

impl SwipeTracker {
    pub fn begin(&mut self, pointer: i64, point: SwipePoint, text: String) {
        self.strokes.insert(
            pointer,
            SwipeStroke {
                id: NEXT_STROKE.fetch_add(1, Ordering::Relaxed),
                points: vec![point],
                text,
                sliding: false,
                finished: false,
            },
        );
    }
    pub fn moving(&self) -> bool {
        self.strokes.values().any(|s| s.sliding)
    }
    pub fn record(&mut self, pointer: i64, point: SwipePoint, threshold: f32) {
        let Some(stroke) = self.strokes.get_mut(&pointer) else {
            return;
        };
        if !point.x.is_finite() || !point.y.is_finite() {
            return;
        }
        let last = *stroke.points.last().unwrap();
        if point.time < last.time {
            return;
        }
        let first = stroke.points[0];
        stroke.sliding |= (point.x - first.x).hypot(point.y - first.y) >= threshold;
        if (point.x - last.x).hypot(point.y - last.y) < threshold * 0.08 {
            return;
        }
        if stroke.points.len() == MAX_POINTS {
            // Preserve endpoints while bounding input and FFI allocations on long holds.
            stroke.points = stroke.points.iter().step_by(2).copied().collect();
        }
        stroke.points.push(point);
    }
    pub fn frame(
        &mut self,
        finished: Option<SwipeStroke>,
        time: u64,
        force: bool,
    ) -> Option<Action> {
        if !force && (!self.moving() || time.saturating_sub(self.last_emit) < 32) {
            return None;
        }
        let mut strokes: Vec<_> = self.strokes.values().cloned().collect();
        strokes.extend(finished);
        if strokes.is_empty() {
            return None;
        }
        for stroke in &strokes {
            if !self.published.contains(&stroke.id) {
                self.published.push(stroke.id);
            }
        }
        // Only contacts still owned by this tracker can be cancelled later.
        self.published
            .retain(|id| self.strokes.values().any(|s| s.id == *id));
        self.last_emit = time;
        Some(Action::Swipe { strokes })
    }
    pub fn cancel(&mut self, pointer: i64) -> Option<Action> {
        let stroke = self.strokes.remove(&pointer)?;
        if self.published.contains(&stroke.id) {
            self.published.retain(|id| *id != stroke.id);
            Some(Action::CancelSwipe { id: stroke.id })
        } else {
            None
        }
    }
}
