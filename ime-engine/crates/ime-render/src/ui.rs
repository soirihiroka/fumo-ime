//! Small reactive control layer shared by native painting, hit testing,
//! accessibility and ink. Layout supplies exact masks; no shape is guessed from
//! a command or its semantic rectangle.
use crate::{SemanticNode, UiCommand};
use ime_layout::Bounds;
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ControlId(pub u64);
impl ControlId {
    pub fn named(kind: &str, value: &str) -> Self {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        kind.hash(&mut hash);
        value.hash(&mut hash);
        Self(hash.finish())
    }
    pub fn command(node: u32, command: &UiCommand) -> Self {
        match command {
            UiCommand::SelectCandidate { id } => Self::named("candidate", id),
            UiCommand::SelectLanguage { id } => Self::named("language", id),
            UiCommand::SendImage { id } => Self::named("image-send", id),
            UiCommand::RemoveImage { id } => Self::named("image-remove", id),
            UiCommand::SelectEmoji { text } => Self::named("emoji", text),
            UiCommand::PasteClipboard { text } => Self::named("clipboard-text", text),
            _ => {
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                "control".hash(&mut hash);
                node.hash(&mut hash);
                Self(hash.finish())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiTransform {
    pub translate_x: f32,
    pub translate_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}
impl Default for UiTransform {
    fn default() -> Self {
        Self {
            translate_x: 0.,
            translate_y: 0.,
            scale_x: 1.,
            scale_y: 1.,
        }
    }
}
impl UiTransform {
    pub fn map(self, p: (f32, f32)) -> (f32, f32) {
        (
            p.0 * self.scale_x + self.translate_x,
            p.1 * self.scale_y + self.translate_y,
        )
    }
    pub fn inverse(self, p: (f32, f32)) -> Option<(f32, f32)> {
        (self.scale_x.abs() > f32::EPSILON && self.scale_y.abs() > f32::EPSILON).then(|| {
            (
                (p.0 - self.translate_x) / self.scale_x,
                (p.1 - self.translate_y) / self.scale_y,
            )
        })
    }
    pub fn compose(self, child: Self) -> Self {
        Self {
            translate_x: self.translate_x + child.translate_x * self.scale_x,
            translate_y: self.translate_y + child.translate_y * self.scale_y,
            scale_x: self.scale_x * child.scale_x,
            scale_y: self.scale_y * child.scale_y,
        }
    }
    pub fn map_bounds(self, b: Bounds) -> Bounds {
        let a = self.map((b.left, b.top));
        let c = self.map((b.right, b.bottom));
        Bounds {
            left: a.0.min(c.0),
            top: a.1.min(c.1),
            right: a.0.max(c.0),
            bottom: a.1.max(c.1),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiShape {
    Rect(Bounds),
    RRect {
        bounds: Bounds,
        radius_x: f32,
        radius_y: f32,
    },
    Circle {
        center: (f32, f32),
        radius: f32,
    },
}
impl UiShape {
    pub fn bounds(&self) -> Bounds {
        match self {
            Self::Rect(b) | Self::RRect { bounds: b, .. } => *b,
            Self::Circle {
                center: (x, y),
                radius: r,
            } => Bounds {
                left: x - r,
                top: y - r,
                right: x + r,
                bottom: y + r,
            },
        }
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        match self {
            Self::Rect(b) => b.contains(x, y),
            Self::Circle { center, radius } => {
                radius.is_finite() && *radius > 0. && (x - center.0).hypot(y - center.1) <= *radius
            }
            Self::RRect {
                bounds: b,
                radius_x,
                radius_y,
            } => {
                if !b.contains(x, y) {
                    return false;
                }
                let w = (b.right - b.left) / 2.;
                let h = (b.bottom - b.top) / 2.;
                let rx = radius_x.max(0.).min(w);
                let ry = radius_y.max(0.).min(h);
                if rx == 0. || ry == 0. {
                    return true;
                }
                let dx = ((x - (b.left + b.right) / 2.).abs() - (w - rx)).max(0.);
                let dy = ((y - (b.top + b.bottom) / 2.).abs() - (h - ry)).max(0.);
                (dx / rx).powi(2) + (dy / ry).powi(2) <= 1.
            }
        }
    }
    pub fn transformed(&self, t: UiTransform) -> Self {
        match self {
            Self::Rect(b) => Self::Rect(t.map_bounds(*b)),
            Self::RRect {
                bounds,
                radius_x,
                radius_y,
            } => Self::RRect {
                bounds: t.map_bounds(*bounds),
                radius_x: radius_x * t.scale_x.abs(),
                radius_y: radius_y * t.scale_y.abs(),
            },
            Self::Circle { center: _, radius } => Self::RRect {
                bounds: t.map_bounds(self.bounds()),
                radius_x: radius * t.scale_x.abs(),
                radius_y: radius * t.scale_y.abs(),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollLayer {
    #[default]
    Fixed,
    Panel,
    PanelHorizontal,
    Candidates,
    CandidatesRtl,
}

#[derive(Clone, Debug)]
pub struct ControlGeometry {
    pub id: ControlId,
    pub node_id: u32,
    pub shape: UiShape,
    pub hit_shape: UiShape,
    pub clips: Vec<UiShape>,
    pub transform: UiTransform,
    pub enabled: bool,
    pub layer: ScrollLayer,
    pub ink_color: u32,
}
impl ControlGeometry {
    pub fn bounds(&self) -> Bounds {
        self.transform.map_bounds(self.shape.bounds())
    }
    pub fn visible_bounds(&self) -> Option<Bounds> {
        let mut b = self.transform.map_bounds(self.hit_shape.bounds());
        for clip in &self.clips {
            let c = clip.bounds();
            b.left = b.left.max(c.left);
            b.top = b.top.max(c.top);
            b.right = b.right.min(c.right);
            b.bottom = b.bottom.min(c.bottom);
        }
        (b.right > b.left && b.bottom > b.top).then_some(b)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.enabled
            && self.clips.iter().all(|clip| clip.contains(x, y))
            && self
                .transform
                .inverse((x, y))
                .is_some_and(|p| self.hit_shape.contains(p.0, p.1))
    }
    pub fn normalize(&self, x: f32, y: f32) -> (f32, f32) {
        let p = self.transform.inverse((x, y)).unwrap_or((x, y));
        let b = self.shape.bounds();
        (
            ((p.0 - b.left) / (b.right - b.left).max(0.001)).clamp(0., 1.),
            ((p.1 - b.top) / (b.bottom - b.top).max(0.001)).clamp(0., 1.),
        )
    }
    pub fn hotspot(&self, p: (f32, f32)) -> (f32, f32) {
        let b = self.shape.bounds();
        (
            b.left + p.0 * (b.right - b.left),
            b.top + p.1 * (b.bottom - b.top),
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct ControlFrame {
    entries: HashMap<ControlId, ControlGeometry>,
    nodes: HashMap<u32, ControlId>,
    order: Vec<ControlId>,
    pub panel_scroll: f32,
    pub candidate_scroll: f32,
    pub version: u64,
}
impl ControlFrame {
    pub fn get(&self, id: ControlId) -> Option<&ControlGeometry> {
        self.entries.get(&id)
    }
    pub fn by_node(&self, id: u32) -> Option<&ControlGeometry> {
        self.nodes.get(&id).and_then(|id| self.entries.get(id))
    }
    pub fn hit(&self, x: f32, y: f32) -> Option<&ControlGeometry> {
        self.order
            .iter()
            .rev()
            .filter_map(|id| self.get(*id))
            .find(|g| g.contains(x, y))
    }
    pub fn project(self: &Arc<Self>, panel: f32, candidates: f32) -> Arc<Self> {
        if self.panel_scroll == panel && self.candidate_scroll == candidates {
            return Arc::clone(self);
        }
        let mut next = (**self).clone();
        for geometry in next.entries.values_mut() {
            match geometry.layer {
                ScrollLayer::Fixed => {}
                ScrollLayer::Panel => {
                    geometry.transform.translate_y -=
                        (panel - self.panel_scroll) * geometry.transform.scale_y
                }
                ScrollLayer::PanelHorizontal => {
                    geometry.transform.translate_x -=
                        (panel - self.panel_scroll) * geometry.transform.scale_x
                }
                ScrollLayer::Candidates => {
                    geometry.transform.translate_x -=
                        (candidates - self.candidate_scroll) * geometry.transform.scale_x
                }
                ScrollLayer::CandidatesRtl => {
                    geometry.transform.translate_x +=
                        (candidates - self.candidate_scroll) * geometry.transform.scale_x
                }
            }
        }
        next.panel_scroll = panel;
        next.candidate_scroll = candidates;
        Arc::new(next)
    }
    pub fn semantic_nodes(&self, nodes: &[(SemanticNode, UiCommand)]) -> Vec<SemanticNode> {
        nodes
            .iter()
            .filter_map(|(node, _)| {
                let mut node = node.clone();
                if let Some(geometry) = self.by_node(node.id) {
                    let b = geometry.visible_bounds()?;
                    node.left = b.left;
                    node.top = b.top;
                    node.right = b.right;
                    node.bottom = b.bottom;
                }
                Some(node)
            })
            .collect()
    }
}

/// Geometry depends on derived UI state, never elapsed ink time. Matching
/// revisions reuse the identical immutable frame without allocating or hashing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlRevision(pub [u64; 7]);
#[derive(Default)]
pub struct ControlFrameBuilder {
    frame: ControlFrame,
    clips: Vec<UiShape>,
    layers: Vec<ScrollLayer>,
    transforms: Vec<UiTransform>,
    cached: Option<Arc<ControlFrame>>,
    revision: Option<ControlRevision>,
    reused: bool,
}
impl ControlFrameBuilder {
    pub fn is_reused(&self) -> bool {
        self.reused
    }
    pub fn begin(&mut self, panel: f32, candidates: f32) {
        self.reused = false;
        self.revision = None;
        self.frame = ControlFrame {
            panel_scroll: panel,
            candidate_scroll: candidates,
            ..Default::default()
        };
        self.clips.clear();
        self.layers.clear();
        self.transforms.clear();
    }
    pub fn begin_revision(&mut self, revision: ControlRevision, panel: f32, candidates: f32) {
        if self.revision == Some(revision) && self.cached.is_some() {
            self.reused = true;
            return;
        }
        self.begin(panel, candidates);
        self.revision = Some(revision);
    }
    pub fn clear(&mut self) {
        if self.reused {
            return;
        }
        self.frame.entries.clear();
        self.frame.nodes.clear();
        self.frame.order.clear();
    }
    pub fn push_clip(&mut self, shape: UiShape) {
        if self.reused {
            return;
        }
        self.clips.push(shape.transformed(self.transform()));
    }
    pub fn pop_clip(&mut self) {
        if self.reused {
            return;
        }
        self.clips.pop();
    }
    pub fn push_layer(&mut self, layer: ScrollLayer) {
        if self.reused {
            return;
        }
        self.layers.push(layer);
    }
    pub fn pop_layer(&mut self) {
        if self.reused {
            return;
        }
        self.layers.pop();
    }
    pub fn push_transform(&mut self, t: UiTransform) {
        if self.reused {
            return;
        }
        self.transforms.push(self.transform().compose(t));
    }
    pub fn pop_transform(&mut self) {
        if self.reused {
            return;
        }
        self.transforms.pop();
    }
    fn transform(&self) -> UiTransform {
        self.transforms.last().copied().unwrap_or_default()
    }
    pub fn register(
        &mut self,
        node: u32,
        command: &UiCommand,
        shape: UiShape,
        enabled: bool,
    ) -> ControlId {
        if self.reused {
            return self
                .cached
                .as_ref()
                .and_then(|f| f.nodes.get(&node))
                .copied()
                .unwrap_or(ControlId(0));
        }
        self.register_keyed(node, ControlId::command(node, command), shape, enabled)
    }
    pub fn register_keyed(
        &mut self,
        node: u32,
        id: ControlId,
        shape: UiShape,
        enabled: bool,
    ) -> ControlId {
        self.register_with_hit(node, id, shape.clone(), shape, enabled)
    }
    pub fn register_with_hit(
        &mut self,
        node: u32,
        id: ControlId,
        shape: UiShape,
        hit_shape: UiShape,
        enabled: bool,
    ) -> ControlId {
        if self.reused {
            return id;
        }
        let geometry = ControlGeometry {
            id,
            node_id: node,
            shape,
            hit_shape,
            clips: self.clips.clone(),
            transform: self.transform(),
            enabled,
            layer: self.layers.last().copied().unwrap_or_default(),
            ink_color: 0,
        };
        // A control may refine its mask or acquire a stable item key after its
        // initial registration. Retire the old identity, including hit order;
        // otherwise an invisible rectangular target survives behind the pill.
        if let Some(previous) = self.frame.nodes.insert(node, id)
            && previous != id
        {
            self.frame.entries.remove(&previous);
            self.frame.order.retain(|old| *old != previous);
        }
        if let Some(previous) = self.frame.entries.insert(id, geometry)
            && previous.node_id != node
            && self.frame.nodes.get(&previous.node_id) == Some(&id)
        {
            self.frame.nodes.remove(&previous.node_id);
        }
        self.frame.order.retain(|previous| *previous != id);
        self.frame.order.push(id);
        id
    }
    pub fn set_ink(&mut self, id: ControlId, color: u32) {
        if self.reused {
            return;
        }
        if let Some(g) = self.frame.entries.get_mut(&id) {
            g.ink_color = color;
        }
    }
    pub fn geometry(&self, id: ControlId) -> Option<&ControlGeometry> {
        if self.reused {
            self.cached.as_ref()?.get(id)
        } else {
            self.frame.get(id)
        }
    }
    pub fn finish(&mut self) -> Arc<ControlFrame> {
        if self.reused {
            return Arc::clone(self.cached.as_ref().unwrap());
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.frame.version = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let frame = Arc::new(std::mem::take(&mut self.frame));
        self.cached = Some(Arc::clone(&frame));
        frame
    }
}

/// Direct manipulation is separate from its release spring. Values come from
/// absolute finger displacement; frame partition never changes drag position.
#[derive(Clone, Copy, Debug)]
pub struct ProgressDrag {
    pub pointer: i64,
    pub origin: f32,
    pub value: f32,
    pub velocity: f32,
    start: f32,
    last: f32,
    at: u64,
}
impl ProgressDrag {
    pub fn new(pointer: i64, position: f32, at: u64, origin: f32) -> Self {
        Self {
            pointer,
            origin,
            value: origin,
            velocity: 0.,
            start: position,
            last: position,
            at,
        }
    }
    pub fn update(&mut self, position: f32, at: u64, extent: f32) -> f32 {
        let extent = extent.max(1.);
        let dt = at.saturating_sub(self.at).max(1) as f32 / 1000.;
        if position != self.last {
            self.velocity = (position - self.last) / dt / extent;
        } else if at.saturating_sub(self.at) > 100 {
            self.velocity = 0.;
        }
        self.value = (self.origin + (position - self.start) / extent).clamp(0., 1.);
        if position != self.last {
            self.last = position;
            self.at = at;
        }
        self.value
    }
    pub fn target(self, velocity_threshold: f32) -> f32 {
        if self.velocity.abs() > velocity_threshold {
            if self.velocity > 0. { 1. } else { 0. }
        } else if self.value >= 0.5 {
            1.
        } else {
            0.
        }
    }
}

/// Height manipulation is measured from the physical window bottom, which
/// stays fixed while Android asynchronously resizes the IME surface.
#[derive(Clone, Copy, Debug)]
pub struct ResizeDrag {
    pub pointer: i64,
    pub bottom_edge: bool,
    start_bottom: f32,
    start_scale: f32,
    unit_grid: f32,
}
impl ResizeDrag {
    pub fn new(pointer: i64, bottom_edge: bool, bottom: f32, scale: f32, grid: f32) -> Self {
        Self {
            pointer,
            bottom_edge,
            start_bottom: bottom,
            start_scale: scale,
            unit_grid: (grid / scale.max(0.01)).max(1.),
        }
    }
    pub fn update(&self, bottom: f32) -> f32 {
        if !bottom.is_finite() {
            return self.start_scale;
        }
        let movement = bottom - self.start_bottom;
        {
            let delta = if self.bottom_edge {
                -movement
            } else {
                movement
            };
            (self.start_scale + delta / self.unit_grid).clamp(0.75, 1.4)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_follows_physical_edges_without_feedback_from_the_new_view_height() {
        let top = ResizeDrag::new(1, false, 300., 1., 500.);
        assert!(
            (top.update(350.) - 1.1).abs() < 0.0001,
            "Dragging the top edge up enlarges the keyboard"
        );
        // Android's new local Y changes when the surface grows, but the
        // bottom-relative point remains350px. It must not enlarge a second time.
        let new_height = 1000.;
        let new_local_y = new_height - 350.;
        assert!((top.update(new_height - new_local_y) - 1.1).abs() < 0.0001);
        let bottom = ResizeDrag::new(2, true, 300., 1., 500.);
        assert!(
            (bottom.update(250.) - 1.1).abs() < 0.0001,
            "Dragging the bottom edge down enlarges the keyboard"
        );
        assert_eq!(top.update(2000.), 1.4);
        assert_eq!(top.update(-2000.), 0.75);
    }
    #[test]
    fn exact_pill_mask_rejects_corner_and_ink_geometry_tracks_scroll() {
        let mut b = ControlFrameBuilder::default();
        b.begin(10., 0.);
        b.push_clip(UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 200.,
            bottom: 100.,
        }));
        b.push_layer(ScrollLayer::Panel);
        let mask = UiShape::RRect {
            bounds: Bounds {
                left: 10.,
                top: 30.,
                right: 190.,
                bottom: 70.,
            },
            radius_x: 20.,
            radius_y: 20.,
        };
        let id = b.register(1, &UiCommand::Settings, mask, true);
        let frame = b.finish();
        assert!(frame.hit(100., 50.).is_some());
        assert!(frame.hit(10., 30.).is_none());
        let moved = frame.project(30., 0.);
        let g = moved.get(id).unwrap();
        assert_eq!(g.bounds().top, 10.);
        assert_eq!(g.hotspot((0.5, 0.5)), (100., 50.));
        assert_eq!(g.transform.map(g.hotspot((0.5, 0.5))), (100., 30.));
        assert_eq!(g.clips[0].bounds().top, 0.);
        assert!(moved.hit(100., 30.).is_some());
        assert!(moved.hit(100., 90.).is_none());
    }
    #[test]
    fn scroll_projection_preserves_modal_scale_and_fixed_clip_chain() {
        let mut b = ControlFrameBuilder::default();
        b.begin(10., 5.);
        b.push_transform(UiTransform {
            translate_x: 10.,
            translate_y: 20.,
            scale_x: 0.8,
            scale_y: 0.9,
        });
        b.push_clip(UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 200.,
            bottom: 200.,
        }));
        b.push_layer(ScrollLayer::Panel);
        let panel = b.register(
            1,
            &UiCommand::Settings,
            UiShape::Rect(Bounds {
                left: 0.,
                top: 60.,
                right: 40.,
                bottom: 100.,
            }),
            true,
        );
        b.pop_layer();
        b.push_layer(ScrollLayer::Candidates);
        let strip = b.register(
            2,
            &UiCommand::Tools,
            UiShape::Rect(Bounds {
                left: 60.,
                top: 0.,
                right: 100.,
                bottom: 40.,
            }),
            true,
        );
        let frame = b.finish();
        let projected = frame.project(30., 25.);
        let old_panel = frame.get(panel).unwrap();
        let new_panel = projected.get(panel).unwrap();
        assert!((old_panel.bounds().top - new_panel.bounds().top - 18.).abs() < 0.001);
        let old_strip = frame.get(strip).unwrap();
        let new_strip = projected.get(strip).unwrap();
        assert!((old_strip.bounds().left - new_strip.bounds().left - 16.).abs() < 0.001);
        assert_eq!(old_panel.clips, new_panel.clips);
        assert_eq!(old_strip.clips, new_strip.clips);
        let center = new_panel.transform.map(new_panel.hotspot((0.5, 0.5)));
        assert!(new_panel.contains(center.0, center.1));
    }
    #[test]
    fn rtl_candidate_projection_moves_touch_and_accessibility_with_the_visible_strip() {
        let mut b = ControlFrameBuilder::default();
        b.begin(0., 0.);
        b.push_clip(UiShape::Rect(Bounds {
            left: 48.,
            top: 0.,
            right: 352.,
            bottom: 48.,
        }));
        b.push_layer(ScrollLayer::CandidatesRtl);
        let id = b.register(
            2000,
            &UiCommand::SelectCandidate {
                id: "שלום".into()
            },
            UiShape::Rect(Bounds {
                left: 200.,
                top: 0.,
                right: 300.,
                bottom: 48.,
            }),
            true,
        );
        let frame = b.finish();
        let moved = frame.project(0., 100.);
        let g = moved.get(id).unwrap();
        assert_eq!(g.bounds().left, 300.);
        assert_eq!(g.visible_bounds().unwrap().right, 352.);
        assert!(moved.hit(325., 24.).is_some());
        assert!(moved.hit(250., 24.).is_none());
        assert!(moved.hit(375., 24.).is_none());
        assert_eq!(frame.get(id).unwrap().bounds().left, 200.);
    }
    #[test]
    fn stable_item_identity_survives_reordering_and_disappearing_controls_have_no_mask() {
        let mut b = ControlFrameBuilder::default();
        let r = UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 100.,
            bottom: 50.,
        });
        let first = b.register(
            2000,
            &UiCommand::SelectCandidate { id: "word".into() },
            r.clone(),
            true,
        );
        let old = b.finish();
        b.begin(0., 0.);
        let next = b.register(
            2007,
            &UiCommand::SelectCandidate { id: "word".into() },
            r,
            true,
        );
        assert_eq!(first, next);
        let frame = b.finish();
        assert!(frame.get(first).is_some());
        assert!(old.get(first).is_some());
        b.begin(0., 0.);
        assert!(b.finish().get(first).is_none());
    }
    #[test]
    fn unchanged_derived_revision_reuses_frame_and_invalidations_retire_controls() {
        let mut b = ControlFrameBuilder::default();
        let rev = ControlRevision([1, 2, 0, 0, 0, 0, 0]);
        b.begin_revision(rev, 0., 0.);
        b.register(
            1,
            &UiCommand::Settings,
            UiShape::Rect(Bounds {
                left: 0.,
                top: 0.,
                right: 48.,
                bottom: 48.,
            }),
            true,
        );
        let first = b.finish();
        for _ in 0..1000 {
            b.begin_revision(rev, 0., 0.);
            b.clear();
            b.push_clip(UiShape::Rect(Bounds {
                left: 0.,
                top: 0.,
                right: 1.,
                bottom: 1.,
            }));
            b.pop_clip();
            let next = b.finish();
            assert!(Arc::ptr_eq(&first, &next));
        }
        b.begin_revision(ControlRevision([1, 3, 0, 0, 0, 0, 0]), 0., 0.);
        let changed = b.finish();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert!(changed.by_node(1).is_none());
        assert_ne!(first.version, changed.version);
    }
    #[test]
    fn simultaneous_instances_of_same_candidate_use_separate_geometry() {
        let mut b = ControlFrameBuilder::default();
        let r = UiShape::Rect(Bounds {
            left: 0.,
            top: 0.,
            right: 50.,
            bottom: 50.,
        });
        let strip = ControlId::named("candidate-strip", "word");
        let grid = ControlId::named("candidate-grid", "word");
        b.register_keyed(2000, strip, r.clone(), true);
        b.register_keyed(2200, grid, r, true);
        let frame = b.finish();
        assert_eq!(frame.by_node(2000).unwrap().id, strip);
        assert_eq!(frame.by_node(2200).unwrap().id, grid);
        assert_ne!(strip, grid);
        assert_eq!(
            ControlId::command(1002, &UiCommand::ExpandCandidates),
            ControlId::command(1002, &UiCommand::CollapseCandidates),
            "The same expand handle must retain ownership while its action changes during drag"
        );
        assert_ne!(
            ControlId::command(1, &UiCommand::SendImage { id: "a".into() }),
            ControlId::command(2, &UiCommand::RemoveImage { id: "a".into() })
        );
    }
    #[test]
    fn replacing_registration_retires_old_hits_and_node_aliases() {
        let mut b = ControlFrameBuilder::default();
        let r = Bounds {
            left: 0.,
            top: 0.,
            right: 48.,
            bottom: 48.,
        };
        let provisional = b.register(1, &UiCommand::Settings, UiShape::Rect(r), true);
        let stable = ControlId::named("pill", "settings");
        b.register_keyed(
            1,
            stable,
            UiShape::Circle {
                center: (24., 24.),
                radius: 16.,
            },
            true,
        );
        let frame = b.finish();
        assert!(frame.get(provisional).is_none());
        assert!(
            frame.hit(1., 1.).is_none(),
            "The replaced rectangular target must disappear"
        );
        assert_eq!(frame.hit(24., 24.).unwrap().id, stable);
        b.begin(0., 0.);
        b.register_keyed(1, stable, UiShape::Rect(r), true);
        b.register_keyed(7, stable, UiShape::Rect(r), true);
        let frame = b.finish();
        assert!(
            frame.by_node(1).is_none(),
            "Reordered IDs cannot leave stale accessibility aliases"
        );
        assert_eq!(frame.by_node(7).unwrap().id, stable);
    }
    #[test]
    fn prediction_drag_tracks_every_finger_position_and_settles_by_speed_or_threshold() {
        let mut drag = ProgressDrag::new(1, 100., 0, 0.);
        assert_eq!(drag.update(125., 100, 100.), 0.25);
        assert_eq!(drag.update(145., 200, 100.), 0.45);
        assert_eq!(drag.target(5.), 0.);
        assert_eq!(drag.update(180., 300, 100.), 0.8);
        assert_eq!(drag.target(5.), 1.);
        let mut flick = ProgressDrag::new(2, 100., 0, 0.);
        assert_eq!(flick.update(120., 10, 100.), 0.2);
        assert_eq!(flick.target(2.), 1.);
        let mut collapse = ProgressDrag::new(3, 100., 0, 1.);
        assert_eq!(collapse.update(80., 10, 100.), 0.8);
        assert_eq!(collapse.target(2.), 0.);
        assert_eq!(collapse.origin, 1., "Cancel restores the pre-drag state");
    }
}
