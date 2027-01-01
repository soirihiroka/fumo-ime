//! Cached SkParagraph document layout; native glyph bounds drive native hit
//! testing and selection. No Android text widget or frame-by-frame JNI data.
use super::*;
use crate::{DocumentGlyph, DocumentHitMap, DocumentSnapshot};
use skia_safe::Point as SkPoint;
use skia_safe::textlayout::{RectHeightStyle, RectWidthStyle, TextDirection};
use std::sync::Arc;
use taffy::prelude::{
    AlignItems, AvailableSpace, Dimension, FlexDirection, LengthPercentageAuto, NodeId, Size,
    Style, TaffyTree,
};

struct TextLayout {
    text: String,
    width: u32,
    size: u32,
    color: u32,
    locale: String,
    paragraph: Paragraph,
    glyphs: Arc<Vec<DocumentGlyph>>,
    height: f32,
}
#[derive(Default)]
pub(super) struct DocumentPainter {
    layout: Option<TextLayout>,
    last_selection: u64,
}

fn absolute(tree: &TaffyTree<()>, node: NodeId, parent: SkPoint) -> Rect {
    let l = tree.layout(node).unwrap();
    Rect::from_xywh(
        parent.x + l.location.x,
        parent.y + l.location.y,
        l.size.width,
        l.size.height,
    )
}
fn boxes(viewport: Bounds, d: f32) -> [Rect; 5] {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    tree.disable_rounding();
    let button = Style {
        size: Size {
            width: Dimension::length(88. * d),
            height: Dimension::length(56. * d),
        },
        flex_shrink: 0.,
        ..Default::default()
    };
    let cancel = tree.new_leaf(button.clone()).unwrap();
    let title = tree
        .new_leaf(Style {
            flex_grow: 1.,
            min_size: Size {
                width: LengthPercentageAuto::length(0.),
                height: LengthPercentageAuto::length(56. * d),
            },
            ..Default::default()
        })
        .unwrap();
    let save = tree.new_leaf(button).unwrap();
    let header = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::percent(1.),
                    height: Dimension::length(64. * d),
                },
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::CENTER,
                flex_shrink: 0.,
                padding: taffy::Rect::length(8. * d),
                ..Default::default()
            },
            &[cancel, title, save],
        )
        .unwrap();
    let tools = tree
        .new_leaf(Style {
            size: Size {
                width: Dimension::percent(1.),
                height: Dimension::length(40. * d),
            },
            flex_shrink: 0.,
            ..Default::default()
        })
        .unwrap();
    let field = tree
        .new_leaf(Style {
            flex_grow: 1.,
            min_size: Size {
                width: LengthPercentageAuto::length(0.),
                height: LengthPercentageAuto::length(48. * d),
            },
            margin: taffy::Rect {
                left: LengthPercentageAuto::length(16. * d),
                right: LengthPercentageAuto::length(16. * d),
                top: LengthPercentageAuto::length(8. * d),
                bottom: LengthPercentageAuto::length(16. * d),
            },
            ..Default::default()
        })
        .unwrap();
    let root = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::length(viewport.right - viewport.left),
                    height: Dimension::length(viewport.bottom - viewport.top),
                },
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            &[header, tools, field],
        )
        .unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(viewport.right - viewport.left),
            height: AvailableSpace::Definite(viewport.bottom - viewport.top),
        },
    )
    .unwrap();
    let head = absolute(&tree, header, SkPoint::new(viewport.left, viewport.top));
    let origin = SkPoint::new(head.left, head.top);
    [
        absolute(&tree, cancel, origin),
        absolute(&tree, title, origin),
        absolute(&tree, save, origin),
        absolute(&tree, tools, SkPoint::new(viewport.left, viewport.top)),
        absolute(&tree, field, SkPoint::new(viewport.left, viewport.top)),
    ]
}
fn to_bounds(r: Rect) -> Bounds {
    Bounds {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}
fn node(id: u32, label: &str, text: &str, r: Rect, enabled: bool) -> SemanticNode {
    SemanticNode {
        id,
        label: label.into(),
        text: text.into(),
        state: String::new(),
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
        selected: false,
        enabled,
        scrollable: false,
        has_long_click: false,
        alternatives: Vec::new(),
    }
}
fn build_layout(
    fonts: &FontCollection,
    text: &str,
    width: f32,
    size: f32,
    color: u32,
    locale: &str,
) -> TextLayout {
    let rtl = text
        .chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c as u32,0x0590..=0x08ff|0xfb1d..=0xfdff|0xfe70..=0xfefc));
    let mut style = TextStyle::new();
    style
        .set_font_families(&["Roboto", "sans-serif"])
        .set_font_size(size)
        .set_color(Color::from(color));
    style.set_locale(locale);
    let mut para = ParagraphStyle::new();
    para.set_text_style(&style)
        .set_max_lines(None)
        .set_text_align(TextAlign::Start)
        .set_text_direction(if rtl {
            TextDirection::RTL
        } else {
            TextDirection::LTR
        });
    let mut builder = ParagraphBuilder::new(&para, fonts.clone());
    builder.add_text(text);
    builder.add_text("\u{200b}");
    let mut paragraph = builder.build();
    paragraph.layout(width.max(1.));
    let total = text.encode_utf16().count();
    let mut glyphs = Vec::new();
    let mut offset = 0;
    while offset <= total {
        let Some(info) = paragraph.get_glyph_info_at_utf16_offset(offset) else {
            break;
        };
        let r = info.grapheme_layout_bounds;
        let end = info.grapheme_cluster_text_range.end.min(total);
        glyphs.push(DocumentGlyph {
            start: info.grapheme_cluster_text_range.start.min(total) as u32,
            end: end as u32,
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            rtl: info.text_direction == TextDirection::RTL,
        });
        offset = info.grapheme_cluster_text_range.end.max(offset + 1);
    }
    let height = paragraph.height();
    TextLayout {
        text: text.into(),
        width: width.to_bits(),
        size: size.to_bits(),
        color,
        locale: locale.into(),
        paragraph,
        glyphs: Arc::new(glyphs),
        height,
    }
}
fn caret(layout: &TextLayout, position: u32, size: f32) -> Rect {
    if let Some(g) = layout.glyphs.iter().find(|g| g.start == position) {
        let x = if g.rtl { g.right } else { g.left };
        return Rect::new(x, g.top, x + 1., g.bottom.max(g.top + size));
    }
    if let Some(g) = layout.glyphs.iter().rev().find(|g| g.end <= position) {
        let x = if g.rtl { g.left } else { g.right };
        return Rect::new(x, g.top, x + 1., g.bottom.max(g.top + size));
    }
    Rect::new(0., 0., 1., size * 1.3)
}
impl Painter {
    pub(super) fn document(
        &mut self,
        canvas: &Canvas,
        snapshot: &DocumentSnapshot,
        s: &SurfaceStyle,
        viewport: Bounds,
        scroll: f32,
        now: u64,
        nodes: &mut Vec<(SemanticNode, UiCommand)>,
    ) -> DocumentHitMap {
        let d = s.density;
        let [cancel, title, save, tools, field] = boxes(viewport, d);
        canvas.draw_rect(bounds(viewport), &paint(s.colors.background));
        self.label(
            canvas,
            s.text("Cancel"),
            cancel,
            16. * d * s.font_scale,
            s.colors.primary,
            1,
        );
        self.label(
            canvas,
            if s.language_label.is_empty() {
                s.text("Edit clip")
            } else {
                &s.language_label
            },
            title,
            22. * d * s.font_scale,
            s.colors.foreground,
            1,
        );
        let can_save = !snapshot.text.trim().is_empty();
        canvas.draw_round_rect(
            save.with_inset((4. * d, 8. * d)),
            22. * d,
            22. * d,
            &paint(if can_save {
                s.colors.primary_container
            } else {
                s.colors.cap
            }),
        );
        self.label(
            canvas,
            s.text("Save"),
            save,
            16. * d * s.font_scale,
            if can_save {
                s.colors.on_primary_container
            } else {
                s.colors.muted
            },
            1,
        );
        nodes.push((
            node(90001, s.text("Cancel"), "", cancel, true),
            UiCommand::DocumentCancel,
        ));
        nodes.push((
            node(90002, s.text("Save clip"), "", save, can_save),
            UiCommand::DocumentSave,
        ));
        self.ui_controls.register(
            90001,
            &UiCommand::DocumentCancel,
            crate::ui::UiShape::Rect(to_bounds(cancel)),
            true,
        );
        let mask = save.with_inset((4. * d, 8. * d));
        let id = self.ui_controls.register_with_hit(
            90002,
            crate::ui::ControlId::command(90002, &UiCommand::DocumentSave),
            crate::ui::UiShape::RRect {
                bounds: to_bounds(mask),
                radius_x: 22. * d,
                radius_y: 22. * d,
            },
            crate::ui::UiShape::Rect(to_bounds(save)),
            can_save,
        );
        self.ui_controls.set_ink(id, s.colors.on_primary_container);
        let selected = snapshot.selection.selection_start != snapshot.selection.selection_end;
        for (i, (label, command, enabled)) in [
            (
                s.text("Select all"),
                UiCommand::DocumentSelectAll,
                !snapshot.text.is_empty(),
            ),
            (s.text("Copy"), UiCommand::DocumentCopy, selected),
            (s.text("Cut"), UiCommand::DocumentCut, selected),
            (s.text("Paste"), UiCommand::DocumentPaste, true),
        ]
        .into_iter()
        .enumerate()
        {
            let width = tools.width() / 4.;
            let r = Rect::from_xywh(
                tools.left + i as f32 * width,
                tools.top,
                width,
                tools.height(),
            );
            self.label(
                canvas,
                label,
                r,
                14. * d * s.font_scale,
                if enabled {
                    s.colors.primary
                } else {
                    s.colors.muted
                },
                1,
            );
            self.ui_controls.register(
                90003 + i as u32,
                &command,
                crate::ui::UiShape::Rect(to_bounds(r)),
                enabled,
            );
            nodes.push((node(90003 + i as u32, label, "", r, enabled), command));
        }
        canvas.draw_round_rect(field, 12. * d, 12. * d, &paint(s.colors.cap));
        let mut border = paint(if snapshot.focused {
            s.colors.primary
        } else {
            s.colors.outline
        });
        border
            .set_style(skia_safe::paint::Style::Stroke)
            .set_stroke_width(if snapshot.focused { 2. * d } else { d });
        canvas.draw_round_rect(field, 12. * d, 12. * d, &border);
        let padding = 16. * d;
        let width = (field.width() - padding * 2.).max(1.);
        let size = 18. * d * s.font_scale;
        let locale = TextRole::Typing.locale(&self.locale, &self.typing_locale);
        let rebuild = self.document.layout.as_ref().is_none_or(|l| {
            l.text != snapshot.text
                || l.width != width.to_bits()
                || l.size != size.to_bits()
                || l.color != s.colors.foreground
                || l.locale != locale
        });
        if rebuild {
            self.document.layout = Some(build_layout(
                &self.fonts,
                &snapshot.text,
                width,
                size,
                s.colors.foreground,
                locale,
            ));
        }
        let layout = self.document.layout.as_ref().unwrap();
        let local_caret = caret(layout, snapshot.selection.selection_end, size);
        let visible = (field.height() - padding * 2.).max(size * 1.3);
        let limit = (layout.height - visible).max(0.);
        let mut scroll = scroll.clamp(0., limit);
        if self.document.last_selection != snapshot.selection.revision {
            if local_caret.top < scroll {
                scroll = local_caret.top;
            }
            if local_caret.bottom > scroll + visible {
                scroll = local_caret.bottom - visible;
            }
            scroll = scroll.clamp(0., limit);
            self.document.last_selection = snapshot.selection.revision;
        }
        self.panel_limit = limit;
        let origin = (field.left + padding, field.top + padding - scroll);
        canvas.save();
        canvas.clip_rect(field.with_inset((4. * d, 4. * d)), None, true);
        let selection = &snapshot.selection;
        if selection.selection_start != selection.selection_end {
            for rect in layout.paragraph.get_rects_for_range(
                selection.selection_start.min(selection.selection_end) as usize
                    ..selection.selection_start.max(selection.selection_end) as usize,
                RectHeightStyle::Max,
                RectWidthStyle::Tight,
            ) {
                canvas.draw_rect(
                    rect.rect.with_offset(origin),
                    &paint(alpha(s.colors.primary, 0.28)),
                );
            }
        }
        layout.paragraph.paint(canvas, origin);
        if selection.composing_start >= 0 && selection.composing_end > selection.composing_start {
            let mut underline = paint(s.colors.primary);
            underline.set_stroke_width(d);
            for rect in layout.paragraph.get_rects_for_range(
                selection.composing_start as usize..selection.composing_end as usize,
                RectHeightStyle::Tight,
                RectWidthStyle::Tight,
            ) {
                let r = rect.rect.with_offset(origin);
                canvas.draw_line(
                    (r.left, r.bottom + 2. * d),
                    (r.right, r.bottom + 2. * d),
                    &underline,
                );
            }
        }
        let caret = local_caret.with_offset(origin);
        if snapshot.focused
            && selection.selection_start == selection.selection_end
            && (s.animator_scale <= 0. || (now / 500) % 2 == 0)
        {
            canvas.draw_rect(
                Rect::new(caret.left, caret.top, caret.left + 2. * d, caret.bottom),
                &paint(s.colors.primary),
            );
        }
        canvas.restore();
        let glyphs = layout.glyphs.clone();
        let content_height = layout.height + padding * 2.;
        if snapshot.text.is_empty() {
            self.label(
                canvas,
                s.text("Clip text"),
                Rect::new(
                    field.left + padding,
                    field.top + padding,
                    field.right - padding,
                    field.top + padding + size * 1.4,
                ),
                size,
                s.colors.muted,
                1,
            );
        }
        let mut semantic = node(90000, s.text("Clip text"), &snapshot.text, field, true);
        semantic.scrollable = true;
        semantic.has_long_click = true;
        semantic.state = if selection.composing_start >= 0 {
            s.text("Composing").into()
        } else {
            String::new()
        };
        nodes.push((semantic, UiCommand::DocumentFocus));
        DocumentHitMap {
            glyphs,
            origin_x: origin.0,
            origin_y: origin.1,
            field: to_bounds(field),
            caret: to_bounds(caret),
            content_height,
            scroll,
        }
    }
}
