//! All keyboard pixels are generated here, directly with Rust Skia. The Android
//! adapter neither traverses artwork nor schedules any animation frames.
mod assets;
mod document;
mod effects;
mod panels;
mod popups;
mod ripples;
use crate::text_locale::TextRole;
use crate::{scene::DrawScene, *};
use ime_core::Action;
use ime_layout::{Bounds, KeyStyle, LayoutAction, Page};
use skia_safe::{
    Canvas, Color, Font, FontMgr, FontStyle, Paint, Path, Picture, PictureRecorder, Rect,
    textlayout::{
        FontCollection, Paragraph, ParagraphBuilder, ParagraphStyle, TextAlign, TextStyle,
    },
};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
};

#[path = "icons.rs"]
mod icons;
#[derive(Hash, PartialEq, Eq)]
struct TextKey {
    text: String,
    size: u32,
    color: u32,
    width: u32,
    lines: usize,
    centered: bool,
    bold: bool,
    locale: String,
}
struct KeyArt {
    normal: Picture,
    active: Picture,
}
pub struct RenderOutput {
    pub controls: std::sync::Arc<crate::ui::ControlFrame>,
    pub nodes: Vec<(SemanticNode, UiCommand)>,
    pub animating: bool,
    pub candidate_limit: f32,
    pub panel_limit: f32,
    pub document_hit: Option<DocumentHitMap>,
}
pub struct Painter {
    fonts: FontCollection,
    font_mgr: FontMgr,
    latin_face: Option<skia_safe::Typeface>,
    text: HashMap<TextKey, Paragraph>,
    icons: HashMap<String, Path>,
    keys: HashMap<u64, KeyArt>,
    popups: HashMap<u32, popups::PopupVisual>,
    popup_generation: u64,
    layout_instance: u64,
    flows: HashMap<u64, std::sync::Arc<Vec<Bounds>>>,
    candidate_limit: f32,
    panel_limit: f32,
    assets: assets::Assets,
    media_animating: bool,
    locale: String,
    typing_locale: String,
    document: document::DocumentPainter,
    ui_controls: crate::ui::ControlFrameBuilder,
    ripple_shader: ripples::PatternedRipple,
}
fn paint(color: u32) -> Paint {
    let mut p = Paint::default();
    p.set_anti_alias(true).set_color(Color::from(color));
    p
}
fn alpha(color: u32, amount: f32) -> u32 {
    (color & 0x00ffffff) | ((((color >> 24) as f32 * amount.clamp(0., 1.)) as u32) << 24)
}
fn bounds(rect: Bounds) -> Rect {
    Rect::new(rect.left, rect.top, rect.right, rect.bottom)
}
fn key_cap_rect(g: &ime_layout::KeyGeometry, scene: &DrawScene) -> Rect {
    let s = &scene.config.style;
    let d = s.density;
    let grid = scene.frame;
    let zhuyin = crate::scene::compact_zhuyin(&scene.config, grid.width);
    let padding = if zhuyin {
        3. * d
    } else if scene.config.request.arrangement == ime_layout::Arrangement::Kana12 {
        3. * d
    } else if grid.row_height / d > 50. {
        if s.smallest_width_dp >= 600 {
            6. * d
        } else {
            5. * d
        }
    } else {
        2. * d
    };
    let horizontal = crate::scene::cap_horizontal_inset(&scene.config, grid.width);
    Rect::new(
        g.bounds.left + grid.grid_left + horizontal,
        g.bounds.top + grid.grid_top + padding,
        g.bounds.right + grid.grid_left - horizontal,
        g.bounds.bottom + grid.grid_top - padding,
    )
}
fn key_cap_radius(key: &ime_layout::LayoutKey, d: f32, w: f32, h: f32) -> f32 {
    (if key.capsule { 50. } else { 7. } * d).min(w.min(h) / 2.)
}

impl Painter {
    pub fn new(shared: std::sync::Weak<super::Shared>) -> Self {
        let _startup = super::TraceSection::new(c"FumoPainterCreate");
        {
            let _icu = super::TraceSection::new(c"FumoIcuInit");
            skia_safe::icu::init();
        }
        let font_mgr = {
            let _fonts = super::TraceSection::new(c"FumoFontManager");
            FontMgr::new()
        };
        let mut fonts = FontCollection::new();
        fonts.set_default_font_manager(font_mgr.clone(), None);
        fonts.enable_font_fallback();
        let latin_face = {
            let _face = super::TraceSection::new(c"FumoFontMatch");
            font_mgr.match_family_style("sans-serif", FontStyle::normal())
        };
        Self {
            fonts,
            font_mgr,
            latin_face,
            text: HashMap::new(),
            icons: HashMap::new(),
            keys: HashMap::new(),
            popups: HashMap::new(),
            popup_generation: 0,
            layout_instance: 0,
            flows: HashMap::new(),
            candidate_limit: 0.,
            panel_limit: 0.,
            assets: assets::Assets::new(shared),
            media_animating: false,
            locale: "en-US".into(),
            typing_locale: "en-US".into(),
            document: document::DocumentPainter::default(),
            ui_controls: crate::ui::ControlFrameBuilder::default(),
            ripple_shader: ripples::PatternedRipple::new(),
        }
    }
    fn flow(
        &mut self,
        area: Bounds,
        sizes: &[(f32, f32)],
        wrap: bool,
        gap: f32,
        padding: f32,
    ) -> std::sync::Arc<Vec<Bounds>> {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        for value in [area.left, area.top, area.right, area.bottom, gap, padding] {
            value.to_bits().hash(&mut hash);
        }
        wrap.hash(&mut hash);
        for (w, h) in sizes {
            w.to_bits().hash(&mut hash);
            h.to_bits().hash(&mut hash);
        }
        let key = hash.finish();
        if self.flows.len() > 64 {
            self.flows.clear();
        }
        self.flows
            .entry(key)
            .or_insert_with(|| {
                std::sync::Arc::new(crate::scene::flow_layout(area, sizes, wrap, gap, padding))
            })
            .clone()
    }
    fn paragraph(
        &mut self,
        text: &str,
        size: f32,
        color: u32,
        width: f32,
        lines: usize,
        centered: bool,
    ) -> &Paragraph {
        self.paragraph_for_role(text, size, color, width, lines, centered, TextRole::Ui)
    }
    fn paragraph_for_role(
        &mut self,
        text: &str,
        size: f32,
        color: u32,
        width: f32,
        lines: usize,
        centered: bool,
        role: TextRole,
    ) -> &mut Paragraph {
        let locale = role.locale(&self.locale, &self.typing_locale).to_owned();
        self.paragraph_with_locale(
            text,
            size,
            color,
            width,
            lines,
            centered,
            &locale,
            role == TextRole::Correction,
        )
    }
    fn paragraph_with_locale(
        &mut self,
        text: &str,
        size: f32,
        color: u32,
        width: f32,
        lines: usize,
        centered: bool,
        locale: &str,
        bold: bool,
    ) -> &mut Paragraph {
        let key = TextKey {
            text: text.into(),
            size: size.to_bits(),
            color,
            width: width.max(1.).to_bits(),
            lines,
            centered,
            bold,
            locale: locale.into(),
        };
        if self.text.len() > 1024 {
            self.text.clear();
        }
        self.text.entry(key).or_insert_with(|| {
            let mut style = TextStyle::new();
            style
                .set_font_size(size)
                .set_color(Color::from(color))
                .set_font_families(&["Roboto", "sans-serif"]);
            style.set_locale(locale);
            if bold {
                style.set_font_style(FontStyle::bold());
            }
            let mut paragraph = ParagraphStyle::new();
            paragraph.set_text_style(&style).set_max_lines(lines);
            if ime_core::is_rtl_language(locale) {
                paragraph.set_text_direction(skia_safe::textlayout::TextDirection::RTL);
            }
            paragraph.set_text_align(if centered {
                TextAlign::Center
            } else if ime_core::is_rtl_language(locale) {
                TextAlign::Right
            } else {
                TextAlign::Left
            });
            paragraph.set_ellipsis("…");
            let mut builder = ParagraphBuilder::new(&paragraph, self.fonts.clone());
            builder.add_text(text);
            let mut paragraph = builder.build();
            paragraph.layout(width.max(1.));
            paragraph
        })
    }
    fn label(
        &mut self,
        canvas: &Canvas,
        text: &str,
        rect: Rect,
        size: f32,
        color: u32,
        lines: usize,
    ) {
        self.label_for_role(canvas, text, rect, size, color, lines, TextRole::Ui);
    }
    fn typing_label(
        &mut self,
        canvas: &Canvas,
        text: &str,
        rect: Rect,
        size: f32,
        color: u32,
        lines: usize,
    ) {
        self.label_for_role(canvas, text, rect, size, color, lines, TextRole::Typing);
    }
    fn label_for_role(
        &mut self,
        canvas: &Canvas,
        text: &str,
        rect: Rect,
        size: f32,
        color: u32,
        lines: usize,
        role: TextRole,
    ) {
        let paragraph = self.paragraph_for_role(text, size, color, rect.width(), lines, true, role);
        paragraph.paint(
            canvas,
            (rect.left, rect.center_y() - paragraph.height() / 2.),
        );
    }
    fn key_label(
        &mut self,
        canvas: &Canvas,
        text: &str,
        rect: Rect,
        size: f32,
        color: u32,
        density: f32,
        lines: usize,
        typography: ime_layout::chinese::KeyTypography,
    ) {
        let available_width = (rect.width() - 4. * density).max(1.);
        let available_height = (rect.height() - 6. * density).max(1.);
        if text.chars().count() == 1 {
            let character = text.chars().next().unwrap();
            // A keyboard locale must not select a CJK font for Latin QWERTY
            // labels. Reuse the same primary face whenever it has this glyph;
            // language-sensitive fallback is only for missing scripts.
            let face = self
                .latin_face
                .as_ref()
                .filter(|face| face.unichar_to_glyph(character as i32) != 0)
                .cloned()
                .or_else(|| {
                    self.font_mgr.match_family_style_character(
                        "sans-serif",
                        FontStyle::normal(),
                        &[&self.typing_locale],
                        character as i32,
                    )
                });
            if let Some(face) = face {
                let mut font = Font::from_typeface(face, size);
                let (advance, ink) = font.measure_str(text, None);
                let (_, metrics) = font.metrics();
                let fit = (available_width / advance.max(ink.width()).max(1.))
                    .min(available_height / (metrics.descent - metrics.ascent).max(1.))
                    .min(1.);
                font.set_size(size * fit);
                let (advance, ink) = font.measure_str(text, None);
                let (_, metrics) = font.metrics();
                let punctuation = matches!(
                    character,
                    '、' | '。'
                        | '「'
                        | '」'
                        | '『'
                        | '』'
                        | '（'
                        | '）'
                        | '！'
                        | '？'
                        | '＜'
                        | '＞'
                );
                let origin = if let Some(optical_em) = typography.optical_center_em() {
                    (
                        rect.center_x() - ink.center_x(),
                        rect.center_y() - ink.center_y() + font.size() * optical_em,
                    )
                } else if punctuation {
                    (
                        rect.center_x() - ink.center_x(),
                        rect.center_y() - ink.center_y(),
                    )
                } else {
                    (
                        rect.center_x() - advance / 2.,
                        rect.center_y() - (metrics.ascent + metrics.descent) / 2.,
                    )
                };
                canvas.draw_str(text, origin, &font, &paint(color));
                return;
            }
        }
        // Measure the complete label before layout. Function labels and kana
        // clusters fit their physical cap; they must never turn into an ellipsis.
        let locale = self.typing_locale.clone();
        let full =
            self.paragraph_with_locale(text, size, color, 8192., lines, false, &locale, false);
        let fit = (available_width / full.max_intrinsic_width().max(1.))
            .min(available_height / full.height().max(1.))
            .min(1.);
        let paragraph = self.paragraph_with_locale(
            text,
            size * fit,
            color,
            rect.width(),
            lines,
            true,
            &locale,
            false,
        );
        paragraph.paint(
            canvas,
            (rect.left, rect.center_y() - paragraph.height() / 2.),
        );
    }
    fn typing_text_width(&mut self, text: &str, size: f32, color: u32) -> f32 {
        self.paragraph_for_role(text, size, color, 8192., 1, false, TextRole::Typing)
            .max_intrinsic_width()
            .ceil()
    }
    fn icon(&mut self, canvas: &Canvas, name: &str, rect: Rect, color: u32) {
        if !self.icons.contains_key(name) {
            if let Some(source) = icons::source(name) {
                if let Some(path) = Path::from_svg(source) {
                    self.icons.insert(name.into(), path);
                }
            }
        }
        if let Some(path) = self.icons.get(name) {
            let (extent, top_origin) = match name {
                "bitwarden" => (300., true),
                "push_pin" => (24., true),
                _ => (960., false),
            };
            canvas.save();
            canvas.translate((rect.left, if top_origin { rect.top } else { rect.bottom }));
            canvas.scale((rect.width() / extent, rect.height() / extent));
            canvas.draw_path(path, &paint(color));
            canvas.restore();
        }
    }
    fn shift(&mut self, canvas: &Canvas, rect: Rect, mode: u32, color: u32) {
        canvas.save();
        canvas.translate((rect.left, rect.top));
        canvas.scale((rect.width() / 24., rect.height() / 24.));
        let mut p = paint(color);
        let path = if mode == 0 {
            canvas.translate((0., 0.5));
            p.set_style(skia_safe::paint::Style::Stroke)
                .set_stroke_width(1.6)
                .set_stroke_join(skia_safe::paint::Join::Round);
            Path::from_svg("M12 4L20 12L15 12L15 19L9 19L9 12L4 12Z").unwrap()
        } else {
            canvas.translate((0., if mode == 2 { -1.125 } else { -0.125 }));
            let bottom = if mode == 2 { 18. } else { 20. };
            Path::from_svg(format!("M11.5 4.5Q12 4 12.5 4.5L20.2 12.2Q21 13 19.9 13L16.5 13Q16 13 16 13.5L16 {b1}Q16 {bottom} 15.4 {bottom}L8.6 {bottom}Q8 {bottom} 8 {b1}L8 13.5Q8 13 7.5 13L4.1 13Q3 13 3.8 12.2Z", b1=bottom-0.6)).unwrap()
        };
        canvas.draw_path(&path, &p);
        if mode == 2 {
            canvas.draw_round_rect(Rect::new(8., 20., 16., 22.), 0.4, 0.4, &paint(color));
        }
        canvas.restore();
    }
    pub fn draw(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) -> RenderOutput {
        canvas.clear(if scene.config.style.mode != SurfaceMode::Keyboard {
            Color::from(scene.config.style.colors.background)
        } else {
            Color::TRANSPARENT
        });
        if self.layout_instance != scene.layout_instance {
            self.layout_instance = scene.layout_instance;
            self.popups.clear();
            self.popup_generation = scene.swipe_generation;
        }
        let locale = scene.config.style.ui_locale.clone();
        if self.locale != locale {
            self.locale = locale;
            self.text.clear();
        }
        let typing_locale = scene.layout.locale.to_string();
        if self.typing_locale != typing_locale {
            self.typing_locale = typing_locale;
            self.keys.clear();
        }
        let s = &scene.config.style;
        let f = scene.frame;
        let _viewport = skia_safe::AutoCanvasRestore::guard(canvas, true);
        canvas.translate((f.offset_x, 0.));
        self.ui_controls.begin_revision(
            crate::ui::ControlRevision([
                scene.epoch,
                scene.semantics_epoch,
                scene.expanded.to_bits() as u64,
                scene.back_progress.to_bits() as u64,
                scene.panel_scroll.to_bits() as u64,
                scene.candidate_scroll.to_bits() as u64,
                scene
                    .document
                    .as_ref()
                    .map_or(0, |doc| doc.selection.revision),
            ]),
            scene.panel_scroll,
            scene.candidate_scroll,
        );
        canvas.draw_rect(
            Rect::new(
                -f.offset_x,
                f.margin,
                f.surface_width - f.offset_x,
                f.height,
            ),
            &paint(s.colors.background),
        );
        if s.mode == SurfaceMode::TrailPreview {
            self.trail_preview(canvas, scene, now);
            return RenderOutput {
                controls: self.ui_controls.finish(),
                nodes: Vec::new(),
                animating: s.animator_scale > 0.,
                candidate_limit: 0.,
                panel_limit: 0.,
                document_hit: None,
            };
        }
        let mut nodes = Vec::new();
        self.candidate_limit = 0.;
        self.panel_limit = 0.;
        if let Some(document) = &scene.document {
            let document_hit = self.document(
                canvas,
                document,
                s,
                Bounds {
                    left: 0.,
                    top: f.margin,
                    right: f.width,
                    bottom: f.height - f.bottom,
                },
                scene.panel_scroll,
                now,
                &mut nodes,
            );
            let controls = self.ui_controls.finish();
            let animating = self.ui_ripples(canvas, scene, &controls, now);
            return RenderOutput {
                controls,
                nodes,
                animating,
                candidate_limit: 0.,
                panel_limit: self.panel_limit,
                document_hit: Some(document_hit),
            };
        }
        self.assets.poll(now);
        self.media_animating = false;
        self.clauses(canvas, scene, &mut nodes);
        self.toolbar(canvas, scene, &mut nodes);
        self.quick_emoji(canvas, scene, &mut nodes);
        let unfold = if scene.content.panel == Panel::Keys {
            scene.expanded.clamp(0., 1.)
        } else {
            0.
        };
        if unfold > 0. {
            let grid = Rect::new(0., f.grid_top, f.width, f.grid_top + f.grid_height);
            canvas.save();
            canvas.clip_rect(grid, None, true);
            canvas.save_layer_alpha_f(grid, 1. - 0.35 * unfold);
            canvas.translate((0., f.row_height * 0.45 * unfold));
        }
        self.keys(canvas, scene, now);
        self.effects(canvas, scene, now);
        self.trails(canvas, scene, now);
        let animating = self.popups(canvas, scene, now);
        if unfold > 0. {
            canvas.restore();
            canvas.restore();
        }
        self.panels(canvas, scene, now, &mut nodes);
        self.one_handed_controls(canvas, scene, &mut nodes);
        let reveal = scene.picker_motion.reveal.value;
        if reveal < 1. {
            // Fade the incoming surface without delaying editor input or
            // applying a second resize to the Android IME window.
            canvas.draw_rect(
                Rect::new(0., f.margin, f.width, f.height),
                &paint(alpha(s.colors.background, (1. - reveal) * 0.8)),
            );
        }
        let controls = self.ui_controls.finish();
        let controls_animating = self.ui_ripples(canvas, scene, &controls, now);
        RenderOutput {
            controls,
            nodes,
            animating: animating || self.media_animating || controls_animating,
            candidate_limit: self.candidate_limit,
            panel_limit: self.panel_limit,
            document_hit: None,
        }
    }
    fn keys(&mut self, canvas: &Canvas, scene: &DrawScene, now: u64) {
        let s = &scene.config.style;
        let d = s.density;
        let grid = scene.frame;
        let keys: Vec<_> = scene.layout.rows.iter().flatten().collect();
        let control_row_start = scene
            .layout
            .rows
            .iter()
            .take(scene.layout.rows.len().saturating_sub(1))
            .map(Vec::len)
            .sum::<usize>();
        let compact_zhuyin = crate::scene::compact_zhuyin(&scene.config, grid.width);
        canvas.save();
        canvas.clip_rect(
            Rect::new(
                0.,
                grid.grid_top,
                grid.width,
                grid.grid_top + grid.grid_height,
            ),
            None,
            true,
        );
        for g in scene.geometry.iter() {
            let key = keys[g.index as usize];
            if key.style == KeyStyle::Spacer {
                continue;
            }
            let r = key_cap_rect(g, scene);
            let typography = ime_layout::chinese::key_typography(
                key,
                compact_zhuyin,
                g.index as usize >= control_row_start,
            );
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            key.label.hash(&mut hasher);
            key.hint.hash(&mut hasher);
            key.capsule.hash(&mut hasher);
            (key.style as u8).hash(&mut hasher);
            std::mem::discriminant(&key.action).hash(&mut hasher);
            if let LayoutAction::Input(action) = &key.action {
                std::mem::discriminant(action).hash(&mut hasher);
            }
            s.colors.hash(&mut hasher);
            match &key.action {
                LayoutAction::Shift => s.shift.hash(&mut hasher),
                LayoutAction::Input(Action::Enter) => {
                    s.enter_kind.hash(&mut hasher);
                    s.enter_label.hash(&mut hasher);
                }
                LayoutAction::Input(Action::Space) => s.language_label.hash(&mut hasher),
                LayoutAction::MoveTextCursor { delta }
                | LayoutAction::Input(Action::MoveCursor { delta }) => delta.hash(&mut hasher),
                _ => {}
            }
            r.width().to_bits().hash(&mut hasher);
            r.height().to_bits().hash(&mut hasher);
            d.to_bits().hash(&mut hasher);
            s.font_scale.to_bits().hash(&mut hasher);
            typography.hash(&mut hasher);
            let hash = hasher.finish();
            if !self.keys.contains_key(&hash) {
                if self.keys.len() > 512 {
                    self.keys.clear();
                }
                let normal = self.key_art(key, s, r.width(), r.height(), typography, false);
                let active = self.key_art(key, s, r.width(), r.height(), typography, true);
                self.keys.insert(hash, KeyArt { normal, active });
            }
            let zoom = if s.effect == Effect::Bounce {
                scene
                    .bursts
                    .iter()
                    .rev()
                    .find(|b| b.key == g.index as usize)
                    .map_or(1., |b| {
                        let p = now.saturating_sub(b.started) as f32
                            / (b.duration as f32 * s.animator_scale).max(1.);
                        if p < 0.18 {
                            1. - 0.16 * p / 0.18
                        } else if p < 0.48 {
                            0.84 + 0.30 * ((p - 0.18) / 0.30 * std::f32::consts::FRAC_PI_2).sin()
                        } else {
                            1. + 0.14
                                * (1. - (p - 0.48) / 0.52)
                                * ((p - 0.48) / 0.52 * std::f32::consts::PI * 1.5).cos()
                        }
                    })
            } else {
                1.
            };
            let artwork = &self.keys[&hash];
            canvas.save();
            canvas.translate((r.center_x(), r.center_y()));
            canvas.scale((zoom, zoom));
            canvas.translate((-r.width() / 2., -r.height() / 2.));
            canvas.draw_picture(&artwork.normal, None, None);
            let amount = scene
                .color_amounts
                .get(g.index as usize)
                .copied()
                .unwrap_or(0.)
                .clamp(0., 1.);
            if amount > 0. {
                if amount < 1. {
                    canvas.save_layer_alpha_f(Rect::from_wh(r.width(), r.height()), amount);
                }
                canvas.draw_picture(&artwork.active, None, None);
                if amount < 1. {
                    canvas.restore();
                }
            }
            canvas.restore();
        }
        if s.hit_borders {
            for g in scene
                .hit_geometry
                .as_deref()
                .unwrap_or(scene.geometry.as_slice())
            {
                if keys[g.index as usize].style == KeyStyle::Spacer {
                    continue;
                }
                let mut border = paint(0xff000000);
                border
                    .set_style(skia_safe::paint::Style::Stroke)
                    .set_stroke_width(2. * d);
                canvas.draw_rect(
                    bounds(g.bounds).with_offset((grid.grid_left, grid.grid_top)),
                    &border,
                );
                border.set_color(Color::WHITE).set_stroke_width(d);
                canvas.draw_rect(
                    bounds(g.bounds).with_offset((grid.grid_left, grid.grid_top)),
                    &border,
                );
            }
        }
        canvas.restore();
    }
    fn key_art(
        &mut self,
        key: &ime_layout::LayoutKey,
        s: &SurfaceStyle,
        width: f32,
        height: f32,
        typography: ime_layout::chinese::KeyTypography,
        active: bool,
    ) -> Picture {
        let d = s.density;
        let font_scale = s.font_scale;
        let mut recorder = PictureRecorder::new();
        let canvas = recorder.begin_recording(Rect::from_wh(width, height), false);
        let functional = matches!(key.style, KeyStyle::Function | KeyStyle::Accent)
            && key.action != LayoutAction::Emoji;
        let cap = if active {
            s.colors.primary
        } else if functional {
            s.colors.functional
        } else {
            s.colors.cap
        };
        let foreground = if active {
            s.colors.on_primary
        } else if functional {
            s.colors.functional_foreground
        } else {
            s.colors.foreground
        };
        let radius = key_cap_radius(key, d, width, height);
        canvas.draw_round_rect(Rect::from_wh(width, height), radius, radius, &paint(cap));
        let icon = match &key.action {
            LayoutAction::Shift => Some("shift"),
            LayoutAction::CapsLock => Some("caps_lock"),
            LayoutAction::Tab => Some("tab"),
            LayoutAction::Language => Some("language"),
            LayoutAction::Emoji => Some("sentiment_satisfied"),
            LayoutAction::Settings => Some("settings"),
            LayoutAction::Input(Action::Delete) => Some("backspace"),
            LayoutAction::Input(Action::Cancel | Action::ReverseCycle) => Some("undo"),
            LayoutAction::Input(Action::Space)
                if key.width < 2. || key.style == KeyStyle::Accent =>
            {
                Some("space_bar")
            }
            LayoutAction::Input(Action::MoveCursor { delta })
            | LayoutAction::MoveTextCursor { delta } => Some(if *delta < 0 {
                "arrow_left"
            } else {
                "arrow_right"
            }),
            LayoutAction::Input(Action::Enter) => match s.enter_kind.as_str() {
                "DONE" => Some("check"),
                "SEARCH" => Some("search"),
                "SEND" => Some("send"),
                "NEXT" | "GO" => Some("arrow_forward"),
                "PREVIOUS" => Some("arrow_back"),
                "CUSTOM" => None,
                _ => Some("keyboard_return"),
            },
            _ => None,
        };
        let label = if key.action == LayoutAction::Input(Action::Enter) && !s.enter_label.is_empty()
        {
            s.enter_label.as_str()
        } else if key.action == LayoutAction::Input(Action::Space)
            && key.label != "注音"
            && !s.language_label.is_empty()
        {
            s.language_label.as_str()
        } else {
            &key.label
        };
        if let Some(icon) = icon {
            let side = (if icon == "backspace" {
                28.
            } else if icon == "shift" {
                26.
            } else {
                24.
            } * d)
                .min((width - 6. * d).max(1.))
                .min((height - 6. * d).max(1.));
            let r = Rect::from_xywh((width - side) / 2., (height - side) / 2., side, side);
            match icon {
                "shift" => self.shift(canvas, r, s.shift, foreground),
                "caps_lock" => self.shift(canvas, r, 2, foreground),
                "tab" => {
                    canvas.save();
                    canvas.translate((r.left, r.top));
                    canvas.scale((r.width() / 24., r.height() / 24.));
                    let mut stroke = paint(foreground);
                    stroke
                        .set_style(skia_safe::paint::Style::Stroke)
                        .set_stroke_width(2.);
                    canvas.draw_path(
                        &Path::from_svg("M3 12H17M11 6L17 12L11 18M21 5V19").unwrap(),
                        &stroke,
                    );
                    canvas.restore();
                }
                _ => self.icon(canvas, icon, r, foreground),
            }
        } else {
            let number_pad = key.action == LayoutAction::Page(Page::NumberPad);
            let size = if key.action == LayoutAction::Input(Action::Space) {
                16.
            } else if matches!(key.action, LayoutAction::Page(_)) {
                16.
            } else if label.chars().count() > 1 {
                14.
            } else if let Some(size) = typography.size_sp() {
                size
            } else if matches!(key.action, LayoutAction::Input(Action::KanaKey { .. })) {
                28.
            } else {
                24.
            } * d
                * font_scale;
            if number_pad {
                self.key_label(
                    canvas,
                    "12\n34",
                    Rect::from_wh(width, height),
                    14. * d * font_scale,
                    foreground,
                    d,
                    2,
                    typography,
                );
            } else {
                self.key_label(
                    canvas,
                    label,
                    Rect::from_wh(width, height),
                    size,
                    foreground,
                    d,
                    1,
                    typography,
                );
            }
        }
        if !key.hint.is_empty() {
            let color = if active {
                foreground
            } else {
                alpha(s.colors.muted, 0.75)
            };
            let nominal = 10. * d * font_scale;
            let measure = self.typing_text_width(&key.hint, nominal, color);
            let size = nominal * ((width - 4. * d).max(1.) / measure.max(1.)).min(1.);
            let locale = self.typing_locale.clone();
            let hint =
                self.paragraph_with_locale(&key.hint, size, color, width, 1, false, &locale, false);
            // RTL paragraphs already align at the right edge of this width.
            let x = if ime_core::is_rtl_language(&locale) {
                -2. * d
            } else {
                width - hint.max_intrinsic_width() - 2. * d
            };
            hint.paint(canvas, (x, 2. * d));
        }
        recorder.finish_recording_as_picture(None).unwrap()
    }
}
