//! AOSP's actual patterned RippleShader, evaluated by Skia on our GPU canvas.
//! Control geometry supplies the same area mask for painting, hit testing and ink.
use super::*;
use crate::ui::{ControlFrame, ControlGeometry, UiShape};
use skia_safe::{Matrix, RRect, RuntimeEffect, runtime_effect::RuntimeShaderBuilder};

pub(super) struct PatternedRipple {
    builder: Option<RuntimeShaderBuilder>,
}
impl PatternedRipple {
    pub fn new() -> Self {
        Self { builder: None }
    }
    fn prepare(&mut self) {
        // Keep Skia objects on their owning frame thread. Static previews and
        // the first keyboard frame do not compile an animation they are not
        // drawing; an active painter compiles it only once.
        if self.builder.is_none() {
            let _trace = super::super::TraceSection::new(c"FumoRippleShaderCompile");
            let effect = RuntimeEffect::make_for_shader(
                include_str!("../../../assets/aosp-ripple/ripple.sksl"),
                None,
            )
            .expect("Pinned AOSP ripple shader compilation failed");
            self.builder = Some(RuntimeShaderBuilder::new(effect));
        }
    }
    fn uniform(&mut self, name: &str, values: &[f32]) {
        self.builder
            .as_mut()
            .unwrap()
            .set_uniform_float(name, values)
            .expect("AOSP ripple uniform matches its pinned shader");
    }
    pub fn draw(
        &mut self,
        canvas: &Canvas,
        geometry: &ControlGeometry,
        hotspot: (f32, f32),
        sample: crate::ripple::Sample,
        color: u32,
    ) {
        let b = geometry.shape.bounds();
        let w = b.right - b.left;
        let h = b.bottom - b.top;
        if w <= 0. || h <= 0. || sample.progress <= 0. || sample.progress >= 1. {
            return;
        }
        self.prepare();
        canvas.save();
        // Viewport masks stay fixed while a scrolling control's own shape moves.
        for clip in &geometry.clips {
            clip_shape(canvas, clip);
        }
        let transform = geometry.transform;
        canvas.translate((transform.translate_x, transform.translate_y));
        canvas.scale((transform.scale_x, transform.scale_y));
        clip_shape(canvas, &geometry.shape);
        canvas.translate((b.left, b.top));
        self.uniform("in_origin", &[w / 2., h / 2.]);
        self.uniform("in_touch", &[hotspot.0 * w, hotspot.1 * h]);
        self.uniform("in_progress", &[sample.progress]);
        // RippleDrawable.getComputedRadius truncates the default radius to int;
        // RippleShader.setRadius multiplies that radius by 2.3.
        self.uniform("in_maxRadius", &[(w.hypot(h) / 2.).floor() * 2.3]);
        self.uniform("in_resolutionScale", &[1. / w, 1. / h]);
        self.uniform("in_noiseScale", &[2.1 / w, 2.1 / h]);
        let phase = sample.noise_phase;
        self.uniform("in_noisePhase", &[phase * 0.001]);
        self.uniform("in_turbulencePhase", &[phase]);
        let scale = 1.5f64;
        let phase64 = phase as f64;
        for (name, base, speed, angle) in [
            ("in_tCircle1", scale * 0.5, 0.01, scale * 0.55),
            ("in_tCircle2", scale * 0.2, -0.0066, scale * 0.45),
            ("in_tCircle3", scale, -0.0066, scale * 0.35),
        ] {
            self.uniform(
                name,
                &[
                    (base + phase64 * speed * angle.cos()) as f32,
                    (base + phase64 * speed * angle.sin()) as f32,
                ],
            );
        }
        for (name, rate, offset) in [
            ("in_tRotation1", 0.0078125, 1.7),
            ("in_tRotation2", -0.0078125, 2.),
            ("in_tRotation3", 0.0078125, 2.75),
        ] {
            let rotation = phase64 * std::f64::consts::PI * rate + offset * std::f64::consts::PI;
            self.uniform(name, &[rotation.cos() as f32, rotation.sin() as f32]);
        }
        self.uniform(
            "in_color",
            &[
                ((color >> 16) & 255) as f32 / 255.,
                ((color >> 8) & 255) as f32 / 255.,
                (color & 255) as f32 / 255.,
                (color >> 24) as f32 / 255.,
            ],
        );
        // RippleDrawable.DEFAULT_EFFECT_COLOR, not an invented sparkle palette.
        self.uniform("in_sparkleColor", &[1., 1., 1., 141. / 255.]);
        if let Some(shader) = self
            .builder
            .as_mut()
            .unwrap()
            .make_shader(&Matrix::new_identity())
        {
            let mut ink = paint(0xffffffff);
            ink.set_shader(shader);
            canvas.draw_rect(Rect::from_wh(w, h), &ink);
        }
        canvas.restore();
    }
}
fn clip_shape(canvas: &Canvas, shape: &UiShape) {
    match shape {
        UiShape::Rect(b) => {
            canvas.clip_rect(bounds(*b), None, true);
        }
        UiShape::RRect {
            bounds: b,
            radius_x,
            radius_y,
        } => {
            canvas.clip_rrect(
                RRect::new_rect_xy(bounds(*b), *radius_x, *radius_y),
                None,
                true,
            );
        }
        UiShape::Circle { center, radius } => {
            canvas.clip_rrect(
                RRect::new_oval(Rect::from_xywh(
                    center.0 - radius,
                    center.1 - radius,
                    radius * 2.,
                    radius * 2.,
                )),
                None,
                true,
            );
        }
    }
}
impl Painter {
    pub(super) fn ui_ripples(
        &mut self,
        canvas: &Canvas,
        scene: &DrawScene,
        controls: &ControlFrame,
        now: u64,
    ) -> bool {
        let mut active = false;
        for ripple in &scene.ui_ripples {
            let Some(sample) = ripple.sample(now, scene.config.style.animator_scale) else {
                continue;
            };
            // Removed or reparented controls cannot leave ink at old coordinates.
            let Some(geometry) = controls.get(ripple.geometry_id) else {
                continue;
            };
            active |= sample.animating;
            self.ripple_shader.draw(
                canvas,
                geometry,
                ripple.hotspot,
                sample,
                alpha(
                    if geometry.ink_color == 0 {
                        scene.config.style.colors.foreground
                    } else {
                        geometry.ink_color
                    },
                    0.1,
                ),
            );
        }
        active
    }
}
