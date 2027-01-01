use super::*;
use skia_safe::{BlendMode, Color4f, Point, TileMode, Vertices, gradient, vertices::VertexMode};
use std::f32::consts::PI;
impl Painter {
    pub(super) fn effects(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        if !matches!(s.effect, Effect::Ripple | Effect::Glow | Effect::Sparkle) {
            return;
        }
        canvas.save();
        canvas.clip_rect(
            Rect::from_xywh(0., f.grid_top, f.width, f.grid_height),
            None,
            true,
        );
        for burst in &scene.bursts {
            let p = (now.saturating_sub(burst.started) as f32
                / (burst.duration as f32 * s.animator_scale).max(1.))
            .clamp(0., 1.);
            let fade = 1. - p;
            let b = burst.bounds;
            let center = Point::new(
                (b.left + b.right) / 2. + f.grid_left,
                (b.top + b.bottom) / 2. + f.grid_top,
            );
            let extent = (b.right - b.left).min(b.bottom - b.top);
            match s.effect {
                Effect::Ripple => {
                    let Some(sample) = burst.ripple_sample(now, s.animator_scale) else {
                        continue;
                    };
                    let Some(g) = scene.geometry.get(burst.key) else {
                        continue;
                    };
                    let Some(key) = scene.layout.rows.iter().flatten().nth(burst.key) else {
                        continue;
                    };
                    let cap = key_cap_rect(g, scene);
                    let radius = key_cap_radius(key, d, cap.width(), cap.height());
                    let geometry = crate::ui::ControlGeometry {
                        id: crate::ui::ControlId(burst.id),
                        node_id: burst.key as u32,
                        shape: crate::ui::UiShape::RRect {
                            bounds: Bounds {
                                left: cap.left,
                                top: cap.top,
                                right: cap.right,
                                bottom: cap.bottom,
                            },
                            radius_x: radius,
                            radius_y: radius,
                        },
                        hit_shape: crate::ui::UiShape::Rect(g.bounds),
                        clips: Vec::new(),
                        transform: crate::ui::UiTransform::default(),
                        enabled: true,
                        layer: crate::ui::ScrollLayer::Fixed,
                        ink_color: s.colors.foreground,
                    };
                    self.ripple_shader.draw(
                        canvas,
                        &geometry,
                        (0.5, 0.5),
                        sample,
                        alpha(s.colors.foreground, 0.1),
                    );
                }
                Effect::Glow => {
                    let radius = extent * (0.65 + p * 0.8);
                    let mut glow = paint(0xffffffff);
                    let colors = [
                        Color::from(alpha(s.colors.primary, fade * 0.7)),
                        Color::from(alpha(s.colors.secondary, fade * 0.35)),
                        Color::TRANSPARENT,
                    ];
                    let colors = colors.map(Color4f::from);
                    let stops = gradient::Colors::new_evenly_spaced(&colors, TileMode::Clamp, None);
                    let gradient =
                        gradient::Gradient::new(stops, gradient::Interpolation::default());
                    glow.set_shader(gradient::shaders::radial_gradient(
                        (center, radius),
                        &gradient,
                        None,
                    ));
                    canvas.draw_circle(center, radius, &glow);
                    let mut ring = paint(alpha(s.colors.primary, fade * 0.6));
                    ring.set_style(skia_safe::paint::Style::Stroke)
                        .set_stroke_width((2. + fade * 4.) * d);
                    canvas.draw_circle(center, radius * 0.7, &ring);
                }
                Effect::Sparkle => {
                    for index in 0..12 {
                        let angle = index as f32 * PI / 6. + (burst.id % 5) as f32 * 0.17;
                        let (dy, dx) = angle.sin_cos();
                        let distance =
                            extent * (0.25 + p * if index % 2 == 0 { 1.65 } else { 1.2 });
                        let point = Point::new(
                            center.x + dx * distance,
                            center.y + dy * distance + p * p * 14. * d,
                        );
                        let length = (2. + fade * 4.) * d;
                        let color = match index % 3 {
                            0 => 0xffffffff,
                            1 => s.colors.primary,
                            _ => 0xffffd980,
                        };
                        let mut stroke = paint(alpha(color, fade * 0.3));
                        stroke
                            .set_stroke_width(2. * d)
                            .set_stroke_cap(skia_safe::paint::Cap::Round);
                        canvas.draw_line(
                            (point.x - dx * length * 3., point.y - dy * length * 3.),
                            point,
                            &stroke,
                        );
                        stroke.set_color(Color::from(alpha(color, fade)));
                        canvas.draw_line(
                            (point.x - length, point.y),
                            (point.x + length, point.y),
                            &stroke,
                        );
                        canvas.draw_line(
                            (point.x, point.y - length),
                            (point.x, point.y + length),
                            &stroke,
                        );
                    }
                }
                _ => {}
            }
        }
        canvas.restore();
    }
    fn trail_mesh(&mut self, canvas: &Canvas, mesh: crate::trail::Mesh) {
        if mesh.indices.is_empty() {
            return;
        }
        let positions: Vec<_> = mesh
            .positions
            .iter()
            .map(|&(x, y)| Point::new(x, y))
            .collect();
        let colors: Vec<_> = mesh.colors.iter().copied().map(Color::from).collect();
        let vertices = Vertices::new_copy(
            VertexMode::Triangles,
            &positions,
            &positions,
            &colors,
            Some(&mesh.indices),
        );
        canvas.draw_vertices(&vertices, BlendMode::Modulate, &paint(0xffffffff));
    }
    pub(super) fn trail_preview(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) {
        let s = &scene.config.style;
        let f = scene.frame;
        let d = s.density;
        let time = if s.animator_scale > 0. { now } else { 1000 };
        for contact in 0..2 {
            let points: Vec<_> = (0..48)
                .map(|i| {
                    let at = time.saturating_sub((47 - i) * 4);
                    let phase =
                        at as f32 / (350. * s.animator_scale.max(0.1)) + contact as f32 * PI;
                    ime_core::SwipePoint {
                        x: f.width * 0.5 + phase.sin() * f.width * 0.36,
                        y: f.height * 0.5 + (phase * 2.).sin() * f.height * 0.28,
                        time: at,
                    }
                })
                .collect();
            let color = if contact == 0 {
                s.trail_color
            } else {
                s.trail_color_second
            };
            self.trail_mesh(
                canvas,
                crate::trail::ribbon(
                    &points,
                    crate::trail::Style {
                        width: s.trail_thickness * d,
                        taper: s.trail_taper,
                        glow: s.trail_glow,
                        color,
                        age: 0,
                        offset: (0., 0.),
                    },
                ),
            );
            if s.trail_head {
                let last = points.last().unwrap();
                canvas.draw_circle(
                    (last.x, last.y),
                    s.trail_thickness * d * 0.2,
                    &paint(alpha(0xffffffff, 0.65)),
                );
            }
        }
    }
    pub(super) fn trails(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) {
        let s = &scene.config.style;
        let d = s.density;
        let f = scene.frame;
        canvas.save();
        canvas.clip_rect(
            Rect::from_xywh(0., f.grid_top, f.width, f.grid_height),
            None,
            true,
        );
        for trail in &scene.trails {
            let age = now.saturating_sub(trail.moved_at);
            let color = if trail.stroke.id % 2 == 0 {
                s.trail_color
            } else {
                s.trail_color_second
            };
            let mesh = crate::trail::ribbon(
                &trail.stroke.points,
                crate::trail::Style {
                    width: s.trail_thickness * d,
                    taper: s.trail_taper,
                    glow: s.trail_glow,
                    color,
                    age,
                    offset: (f.grid_left, f.grid_top),
                },
            );
            if mesh.indices.is_empty() {
                continue;
            }
            self.trail_mesh(canvas, mesh);
            if s.trail_head {
                if let Some(last) = trail.stroke.points.last() {
                    // A small light center follows the rounded ribbon.
                    let fade = (1. - age as f32 / 220.).clamp(0., 1.).powf(1.5);
                    canvas.draw_circle(
                        (last.x + f.grid_left, last.y + f.grid_top),
                        s.trail_thickness * d * 0.2,
                        &paint(alpha(0xffffffff, fade * 0.65)),
                    );
                }
            }
        }
        canvas.restore();
    }
}
