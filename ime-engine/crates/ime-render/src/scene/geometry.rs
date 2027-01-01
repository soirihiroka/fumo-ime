use super::*;
use ime_layout::Layout;
use taffy::prelude::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameLayout {
    pub width: f32,
    pub surface_width: f32,
    pub offset_x: f32,
    pub height: f32,
    pub margin: f32,
    pub toolbar_top: f32,
    pub toolbar_height: f32,
    pub inline_top: f32,
    pub grid_top: f32,
    pub grid_height: f32,
    pub row_height: f32,
    pub grid_left: f32,
    pub grid_width: f32,
    pub split_gap: f32,
    pub bottom: f32,
    pub clause_top: f32,
    pub clause_height: f32,
    pub search_top: f32,
    pub search_height: f32,
    pub quick_height: f32,
    pub reserved_height: f32,
    pub browse_height: f32,
}
fn one_handed_enabled(config: &SurfaceConfiguration) -> bool {
    config.style.one_handed != OneHanded::Off
        && matches!(
            config.style.mode,
            SurfaceMode::Keyboard | SurfaceMode::LayoutPreview
        )
}
fn keyboard_viewport(config: &SurfaceConfiguration, surface_width: f32) -> (f32, f32) {
    if !one_handed_enabled(config) {
        return (surface_width, 0.);
    }
    let d = config.style.density.max(0.1);
    // Keep a phone-sized typing surface on tablets and a reachable fraction on
    // phones. The control gutter always retains a full48dp touch target.
    let width = (surface_width * 0.82)
        .min(360. * d)
        .min((surface_width - 48. * d).max(surface_width * 0.5))
        .max(1.);
    (
        width,
        if config.style.one_handed == OneHanded::Right {
            surface_width - width
        } else {
            0.
        },
    )
}
/// Native controls share the keyboard's local coordinate space, including the
/// otherwise unused side. Painting, touch, accessibility and ink use these same
/// rectangles; no Android overlay or second hit-test layout exists.
pub fn one_handed_controls(
    frame: FrameLayout,
    side: OneHanded,
    density: f32,
) -> Vec<(u32, Bounds, OneHanded, &'static str)> {
    if side == OneHanded::Off || frame.surface_width <= frame.width {
        return Vec::new();
    }
    let d = density.max(0.1);
    let size = 48. * d;
    let gutter = if side == OneHanded::Left {
        Bounds {
            left: frame.width,
            top: frame.grid_top,
            right: frame.surface_width,
            bottom: frame.grid_top + frame.grid_height,
        }
    } else {
        Bounds {
            left: -frame.offset_x,
            top: frame.grid_top,
            right: 0.,
            bottom: frame.grid_top + frame.grid_height,
        }
    };
    let center = if side == OneHanded::Left {
        gutter.left + (gutter.right - gutter.left).min(64. * d) / 2.
    } else {
        gutter.right - (gutter.right - gutter.left).min(64. * d) / 2.
    };
    let left = (center - size / 2.).max(gutter.left);
    let right = (left + size).min(gutter.right);
    let y = (gutter.top + gutter.bottom) / 2. - 52. * d;
    let cells = flow_layout(
        Bounds {
            left,
            top: y,
            right,
            bottom: y + 104. * d,
        },
        &[(right - left, size); 2],
        true,
        8. * d,
        0.,
    );
    vec![
        (
            3400,
            cells[0],
            if side == OneHanded::Left {
                OneHanded::Right
            } else {
                OneHanded::Left
            },
            if side == OneHanded::Left {
                "Move keyboard right"
            } else {
                "Move keyboard left"
            },
        ),
        (3401, cells[1], OneHanded::Off, "Use full-width keyboard"),
    ]
}
fn ordinary_tablet_layout(config: &SurfaceConfiguration) -> bool {
    matches!(
        config.request.arrangement,
        Arrangement::Qwerty
            | Arrangement::Dvorak
            | Arrangement::Azerty
            | Arrangement::Qwertz
            | Arrangement::Cyrillic
    ) && matches!(
        config.request.page,
        ime_layout::Page::Letters | ime_layout::Page::Symbols | ime_layout::Page::MoreSymbols
    ) && !matches!(
        config.request.editor,
        ime_core::EditorKind::Number | ime_core::EditorKind::Phone | ime_core::EditorKind::DateTime
    )
}
fn device_width_dp(config: &SurfaceConfiguration, width: f32) -> f32 {
    if config.style.mode == SurfaceMode::LayoutPreview {
        config.style.screen_width_dp as f32
    } else {
        width / config.style.density.max(0.1)
    }
}
pub fn form_factor(config: &SurfaceConfiguration, width: f32) -> FormFactor {
    let s = &config.style;
    if one_handed_enabled(config)
        || !matches!(s.mode, SurfaceMode::Keyboard | SurfaceMode::LayoutPreview)
        || s.smallest_width_dp < 600
        || device_width_dp(config, width) < 600.
    {
        FormFactor::Compact
    } else if s.diagonal_inches >= 8.0
        || (s.tablet_layout == TabletLayout::Desktop && ordinary_tablet_layout(config))
    {
        FormFactor::LargeTablet
    } else {
        FormFactor::Tablet
    }
}
/// Automatic tablet layouts keep compact rows below 720dp and thumb-reachable
/// split rows above it, in either orientation. The explicit desktop mode retains
/// Tab/Caps Lock/cursor topology. Full width disables tablet splitting without
/// changing its natural form factor. Special kana/phonetic/numeric grids stay intact.
/// Previews use the device width, not the thumbnail width, for the same policy.
pub fn effective_split(config: &SurfaceConfiguration, width: f32) -> bool {
    if one_handed_enabled(config) {
        return false;
    }
    if form_factor(config, width) == FormFactor::Compact {
        return config.style.split;
    }
    // An explicit full-width tablet choice also overrides the independent
    // landscape preference, including specialized kana/phonetic grids.
    if config.style.tablet_layout == TabletLayout::FullWidth {
        return false;
    }
    if !ordinary_tablet_layout(config) {
        return config.style.split;
    }
    match config.style.tablet_layout {
        TabletLayout::Auto => config.style.split || device_width_dp(config, width) >= 720.,
        TabletLayout::Split => true,
        TabletLayout::Desktop | TabletLayout::FullWidth => false,
    }
}
// A preview is the actual keyboard scaled into its card. Geometry, font sizes,
// cap padding and icons must all use this same density, rather than shrinking
// only the grid while painting labels at the phone's physical density.
pub(super) fn presentation_configuration(
    mut config: SurfaceConfiguration,
    width: f32,
) -> SurfaceConfiguration {
    if config.style.mode == SurfaceMode::LayoutPreview {
        config.style.density = width.max(1.) / config.style.screen_width_dp.max(1) as f32;
    }
    config
}
pub(super) fn allows_glide(config: &SurfaceConfiguration) -> bool {
    // Every language's gesture decoder accepts prose only. Even stationary
    // letter contacts use that transport, so enabling it in address fields
    // silently drops ordinary taps before they reach the editor.
    config.style.swipe
        && config.request.editor == ime_core::EditorKind::Text
        && matches!(
            config.request.arrangement,
            Arrangement::Qwerty
                | Arrangement::Dvorak
                | Arrangement::Azerty
                | Arrangement::Qwertz
                | Arrangement::Cyrillic
        )
}
fn number_row(config: &SurfaceConfiguration) -> bool {
    use ime_core::EditorKind;
    let request = &config.request;
    matches!(
        config.style.mode,
        SurfaceMode::Keyboard | SurfaceMode::LayoutPreview
    ) && matches!(
        request.arrangement,
        Arrangement::Qwerty | Arrangement::Qwertz | Arrangement::Azerty
    ) && !matches!(
        request.editor,
        EditorKind::Number | EditorKind::Phone | EditorKind::DateTime | EditorKind::Raw
    ) && if request.editor == EditorKind::Password {
        config.style.key_options.password_number_row
    } else {
        config.style.key_options.number_row
    }
}

fn emoji_row(config: &SurfaceConfiguration) -> bool {
    config.style.mode == SurfaceMode::Keyboard
        && config.request.editor == ime_core::EditorKind::Text
        && match config.request.page {
            ime_layout::Page::Letters => config.style.key_options.emoji_row,
            ime_layout::Page::Symbols | ime_layout::Page::MoreSymbols => {
                config.style.key_options.symbols_emoji_row
            }
            _ => false,
        }
}

pub(super) fn native_layout(config: &SurfaceConfiguration, width: f32) -> Layout {
    let mut layout = resolve_layout_for_form(
        config.request.clone(),
        form_factor(config, width),
        effective_split(config, width),
    );
    if config.request.page == ime_layout::Page::Letters
        && matches!(
            config.style.mode,
            SurfaceMode::Keyboard | SurfaceMode::LayoutPreview
        )
        && matches!(
            config.request.editor,
            ime_core::EditorKind::Text
                | ime_core::EditorKind::Password
                | ime_core::EditorKind::Email
                | ime_core::EditorKind::Url
        )
        && ordinary_tablet_layout(config)
    {
        let options = config.style.key_options;
        let utility = match options.utility {
            UtilityKey::Language => Some(LayoutAction::Language),
            UtilityKey::Emoji => Some(LayoutAction::Emoji),
            UtilityKey::None => None,
        };
        let address = matches!(
            config.request.editor,
            ime_core::EditorKind::Email | ime_core::EditorKind::Url
        );
        layout.customize_footer(utility, options.comma, options.period || address);
        if number_row(config) {
            layout.add_number_row();
        }
    }
    if config.style.mode == SurfaceMode::EffectPreview {
        let keys: Vec<_> = layout.rows.iter().flatten().cloned().collect();
        layout.rows = vec![
            ['F', 'U', 'M', 'O']
                .into_iter()
                .filter_map(|letter| {
                    keys.iter()
                        .find(|key| key.label.eq_ignore_ascii_case(&letter.to_string()))
                        .cloned()
                })
                .collect(),
        ];
    }
    layout
}
/// Taiwan Zhuyin needs four symbol rows and a control row on compact
/// portrait keyboards and their scaled previews.
pub(crate) fn compact_zhuyin(config: &SurfaceConfiguration, width: f32) -> bool {
    matches!(
        config.style.mode,
        SurfaceMode::Keyboard | SurfaceMode::LayoutPreview
    ) && form_factor(config, width) == FormFactor::Compact
        && config.style.screen_width_dp <= config.style.screen_height_dp
        && config.request.locale.id.language.as_str() == "zh"
        && config.request.arrangement == Arrangement::Zhuyin
        && config.request.page == ime_layout::Page::Letters
        && config.request.editor == ime_core::EditorKind::Text
}
pub(super) fn native_interaction(
    config: &SurfaceConfiguration,
    layout: Layout,
    frame: &FrameLayout,
) -> KeyboardInteraction {
    let interaction = if compact_zhuyin(config, frame.width) {
        let unit = frame.grid_height / 228.;
        KeyboardInteraction::with_row_heights(
            layout,
            frame.grid_width,
            &[
                45.2 * unit,
                45.2 * unit,
                45.2 * unit,
                45.2 * unit,
                47.2 * unit,
            ],
            frame.split_gap,
            config.style.density,
        )
    } else if form_factor(config, frame.width) != FormFactor::Compact
        && ordinary_tablet_layout(config)
    {
        KeyboardInteraction::with_spanning_space(
            layout,
            frame.grid_width,
            frame.row_height,
            frame.split_gap,
            config.style.density,
        )
    } else {
        KeyboardInteraction::with_gap(
            layout,
            frame.grid_width,
            frame.row_height,
            frame.split_gap,
            config.style.density,
        )
    };
    interaction
        .with_keycap_inset(cap_horizontal_inset(config, frame.width))
        .with_popup_top(frame.margin - frame.grid_top)
}
pub fn cap_horizontal_inset(config: &SurfaceConfiguration, width: f32) -> f32 {
    let d = config.style.density;
    if compact_zhuyin(config, width) {
        2.2 * d
    } else if form_factor(config, width) == FormFactor::Tablet
        && !effective_split(config, width)
        && config.style.screen_width_dp > config.style.screen_height_dp
    {
        6. * d
    } else if form_factor(config, width) != FormFactor::Compact {
        5. * d
    } else {
        ime_layout::COMPACT_KEYCAP_HORIZONTAL_INSET_DP * d
    }
}
pub fn frame_layout(
    config: &SurfaceConfiguration,
    layout: &Layout,
    width: f32,
    clauses: bool,
    search: bool,
) -> FrameLayout {
    let s = &config.style;
    let d = s.density.max(0.1);
    let surface_width = width;
    let (width, offset_x) = keyboard_viewport(config, surface_width);
    if s.mode == SurfaceMode::TrailPreview {
        let grid = 128. * d;
        return FrameLayout {
            width,
            surface_width,
            offset_x,
            height: grid,
            margin: 0.,
            toolbar_top: 0.,
            toolbar_height: 0.,
            inline_top: 0.,
            grid_top: 0.,
            grid_height: grid,
            row_height: grid / 4.,
            grid_left: 0.,
            grid_width: width,
            split_gap: 0.,
            bottom: 0.,
            clause_top: 0.,
            clause_height: 0.,
            search_top: 0.,
            search_height: 0.,
            quick_height: 0.,
            reserved_height: 0.,
            browse_height: 0.,
        };
    }
    if s.mode == SurfaceMode::ClipboardEditor {
        let height = if s.viewport_height > 0. {
            s.viewport_height
        } else {
            s.screen_height_dp as f32 * d
        };
        let top = s.status_top.max(0.);
        let bottom = s.navigation_bottom.max(0.);
        let grid = (height - top - bottom - 64. * d).max(1.);
        return FrameLayout {
            width,
            surface_width,
            offset_x,
            height,
            margin: top,
            toolbar_top: top,
            toolbar_height: 64. * d,
            inline_top: top,
            grid_top: top + 64. * d,
            grid_height: grid,
            row_height: grid / 4.,
            grid_left: 0.,
            grid_width: width,
            split_gap: 0.,
            bottom,
            clause_top: 0.,
            clause_height: 0.,
            search_top: 0.,
            search_height: 0.,
            quick_height: 0.,
            reserved_height: 0.,
            browse_height: 0.,
        };
    }
    if s.mode == SurfaceMode::MediaLibrary {
        let height = if s.viewport_height > 0. {
            s.viewport_height
        } else {
            s.screen_height_dp as f32 * d
        };
        let top = s.status_top.max(0.);
        let bottom = s.navigation_bottom.max(0.);
        let toolbar = 64. * d;
        let grid = (height - top - bottom - toolbar).max(1.);
        return FrameLayout {
            width,
            surface_width,
            offset_x,
            height,
            margin: top,
            toolbar_top: top,
            toolbar_height: toolbar,
            inline_top: top,
            grid_top: top + toolbar,
            grid_height: grid,
            row_height: grid / 4.,
            grid_left: 0.,
            grid_width: width,
            split_gap: 0.,
            bottom,
            clause_top: 0.,
            clause_height: 0.,
            search_top: 0.,
            search_height: 0.,
            quick_height: 0.,
            reserved_height: 0.,
            browse_height: 0.,
        };
    }
    let landscape = s.screen_width_dp > s.screen_height_dp;
    let form = form_factor(config, width);
    let tablet = form != FormFactor::Compact;
    let split = effective_split(config, width);
    let rows = layout.rows.len().max(1) as f32;
    let row_dp = if form == FormFactor::LargeTablet {
        66.
    } else if tablet {
        56.
    } else if landscape {
        43.
    } else {
        50.2
    };
    let scale = s.height_scale.clamp(0.7, 1.5) * d;
    let zhuyin = compact_zhuyin(config, width);
    let baseline = if zhuyin { 228. } else { 4. * row_dp } * scale;
    // Keep the same viewport on Symbols, which already has digits.
    let grid = if s.mode == SurfaceMode::EffectPreview {
        rows * row_dp * scale
    } else if number_row(config) && (!landscape || tablet) && !zhuyin {
        4.8 * row_dp * scale
    } else {
        baseline
    };
    let preview = s.mode != SurfaceMode::Keyboard && s.mode != SurfaceMode::MediaLibrary;
    let margin = if preview && s.mode != SurfaceMode::EffectPreview {
        0.
    } else {
        64. * d
    };
    let toolbar = if preview && s.mode != SurfaceMode::LayoutPreview {
        0.
    } else {
        (if zhuyin {
            49.
        } else if landscape && !tablet {
            44.
        } else {
            48.
        }) * d
    };
    let clause = if clauses && !preview { 32. * d } else { 0. };
    // The navigation inset is a lower bound on the bottom gutter.
    let bottom = if preview {
        0.
    } else {
        s.navigation_bottom.max(
            if zhuyin {
                55.
            } else if form == FormFactor::LargeTablet {
                54.
            } else if tablet {
                50.
            } else if landscape {
                48.
            } else {
                54.
            } * d,
        )
    };
    let inline = if preview { 0. } else { s.inline_height.max(0.) };
    // On a tall display the picker stacks two result rows above the
    // query and a separate word/conversion strip just above the keys.
    let chrome = margin + clause + inline + toolbar + bottom;
    let available = s.viewport_height - s.status_top;
    let tall_search = !landscape && !preview && chrome + grid + 164. * d <= available;
    let search_height = if !search || preview {
        0.
    } else if tall_search {
        164. * d
    } else {
        44. * d
    };
    let quick_height = if !search && emoji_row(config) {
        44. * d
    } else {
        0.
    };
    let height = margin + clause + inline + toolbar + quick_height + search_height + grid + bottom;
    // Keep one GPU buffer across keyboard, browse and search transitions.
    // Search can now be taller than browse. It must not resize the tray,
    // nor move the keys when the optional number row is toggled.
    let (browse_height, reserved_height) = if !preview && s.viewport_height > 0. {
        let tray = if landscape {
            0.
        } else {
            (chrome + baseline + 124. * scale).min(available)
        };
        let browse = tray.max(chrome + grid + 44. * d);
        let max_grid = if zhuyin {
            baseline
        } else {
            4.8 * row_dp * scale
        };
        let reserved = if landscape {
            browse
        } else {
            browse.max((chrome + max_grid + 164. * d).min(available))
        };
        (browse, reserved)
    } else {
        (height, height)
    };
    let mut tree: TaffyTree<()> = TaffyTree::new();
    tree.disable_rounding();
    let mut children = Vec::new();
    for h in [
        margin,
        clause,
        inline,
        toolbar,
        search_height + quick_height,
        grid,
        bottom,
    ] {
        children.push(
            tree.new_leaf(Style {
                size: Size {
                    width: Dimension::from_length(width),
                    height: Dimension::from_length(h),
                },
                flex_shrink: 0.,
                ..Default::default()
            })
            .unwrap(),
        );
    }
    let root = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::from_length(width),
                    height: Dimension::from_length(height),
                },
                flex_direction: FlexDirection::Column,
                ..Default::default()
            },
            &children,
        )
        .unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        },
    )
    .unwrap();
    let toolbar_box = tree.layout(children[3]).unwrap();
    let grid_box = tree.layout(children[5]).unwrap();
    // Pixel measurements at 320/400/480dpi: medium split caps begin at
    // 35dp portrait /47dp landscape; larger tablets use 12dp /24dp margins.
    // Cap painting adds its own 5dp inner padding to these grid margins.
    let inset = if zhuyin {
        2.2 * d
    } else if tablet && split {
        (if form == FormFactor::LargeTablet {
            if landscape { 19. } else { 7. }
        } else if landscape {
            42.
        } else {
            30.
        }) * d
    } else if form == FormFactor::Tablet {
        if landscape { 20. * d } else { 10. * d }
    } else if tablet {
        if landscape { 19. * d } else { 7. * d }
    } else if grid > rows * 50. * scale {
        2. * d
    } else {
        0.
    };
    let grid_width = (width - 2. * inset).max(1.);
    // Split keys keep thumb-sized caps as a tablet grows. The excess goes into
    // the middle gutter rather than stretching every key with the display.
    let split_gap = if !split {
        0.
    } else if tablet {
        (grid_width
            - if form == FormFactor::LargeTablet {
                630. * d
            } else {
                550. * d
            })
        .max(grid_width * 0.12)
    } else {
        grid_width * 0.12
    };
    FrameLayout {
        width,
        surface_width,
        offset_x,
        height,
        margin,
        toolbar_top: toolbar_box.location.y,
        toolbar_height: toolbar,
        inline_top: margin + clause,
        grid_top: grid_box.location.y,
        grid_height: grid,
        row_height: grid / rows,
        grid_left: inset,
        grid_width,
        split_gap,
        bottom,
        clause_top: margin,
        clause_height: clause,
        search_top: toolbar_box.location.y + toolbar,
        search_height,
        quick_height,
        reserved_height,
        browse_height,
    }
}

/// Put the strongest next word in the middle of a three-column strip.
/// Preserve the original order if both word choices would not be visible.
/// Candidate IDs and the expanded list always stay in engine order.
#[cfg(any(target_os = "android", test))]
pub(crate) fn center_prediction(
    update: &ime_core::Update,
    sizes: &[(f32, f32)],
    width: f32,
) -> bool {
    update.predicting
        && update.composition.text.is_empty()
        && sizes.len() >= 3
        && sizes[0].0 + sizes[1].0 <= width
        && update
            .candidates
            .iter()
            .take(2)
            .all(|c| c.annotation.is_empty() && !c.is_correction && !ime_emoji::is_emoji(&c.text))
}

/// Fit the first three choices across the toolbar. Two emoji can share the
/// final column. Long labels borrow space from shorter neighbours, and if
/// the minimum widths cannot fit the whole row stays horizontally scrollable.
#[cfg(any(target_os = "android", test))]
pub(crate) fn balance_suggestions(sizes: &mut [(f32, f32)], width: f32, emoji_pair: bool) {
    if sizes.is_empty() {
        return;
    }
    let split = emoji_pair && sizes.len() >= 4;
    let count = sizes.len().min(if split { 4 } else { 3 });
    let mut remaining = width;
    let mut pending = [true; 4];
    let mut weight = count as f32 - if split { 1. } else { 0. };
    let share = |i| if split && i >= 2 { 0.5 } else { 1. };
    loop {
        let unit = remaining / weight;
        let Some(i) = (0..count).find(|&i| pending[i] && sizes[i].0 > unit * share(i)) else {
            for i in 0..count {
                if pending[i] {
                    sizes[i].0 = unit * share(i);
                }
            }
            break;
        };
        pending[i] = false;
        remaining -= sizes[i].0;
        weight -= share(i);
        if remaining <= 0. || weight <= 0. {
            break;
        }
    }
}

/// All control/card positioning uses the same layout engine as the key grid.
/// Rendering caches these results by semantic revision, never recomputes on an
/// animation tick. The caller may offset/clip a computed flow while scrolling.
pub fn flow_layout(
    area: Bounds,
    sizes: &[(f32, f32)],
    wrap: bool,
    gap: f32,
    padding: f32,
) -> Vec<Bounds> {
    let mut tree: TaffyTree<()> = TaffyTree::new();
    tree.disable_rounding();
    let children: Vec<_> = sizes
        .iter()
        .map(|(width, height)| {
            tree.new_leaf(Style {
                size: Size {
                    width: Dimension::from_length(*width),
                    height: Dimension::from_length(*height),
                },
                flex_shrink: 0.,
                ..Default::default()
            })
            .unwrap()
        })
        .collect();
    let root = tree
        .new_with_children(
            Style {
                size: Size {
                    width: Dimension::from_length(area.right - area.left),
                    height: Dimension::AUTO,
                },
                flex_direction: FlexDirection::Row,
                flex_wrap: if wrap {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                },
                gap: Size {
                    width: LengthPercentage::from_length(gap),
                    height: LengthPercentage::from_length(gap),
                },
                padding: Rect::length(padding),
                align_items: AlignItems::START,
                ..Default::default()
            },
            &children,
        )
        .unwrap();
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(area.right - area.left),
            height: AvailableSpace::MaxContent,
        },
    )
    .unwrap();
    children
        .iter()
        .map(|node| {
            let l = tree.layout(*node).unwrap();
            Bounds {
                left: area.left + l.location.x,
                top: area.top + l.location.y,
                right: area.left + l.location.x + l.size.width,
                bottom: area.top + l.location.y + l.size.height,
            }
        })
        .collect()
}

pub(super) fn emoji_browse_frame(
    mut frame: FrameLayout,
    config: &SurfaceConfiguration,
    browsing: bool,
) -> FrameLayout {
    if browsing {
        // The full picker uses the quick strip's space for its scrolling grid.
        frame.grid_top -= frame.quick_height;
        frame.grid_height += frame.quick_height;
        frame.quick_height = 0.;
    }
    if browsing && config.style.mode == SurfaceMode::Keyboard && config.style.viewport_height > 0. {
        let s = &config.style;
        let height = if s.screen_width_dp <= s.screen_height_dp {
            frame
                .browse_height
                .min(s.viewport_height - s.status_top)
                .max(frame.height)
        } else {
            frame.height
        };
        frame.grid_height += height - frame.height;
        frame.height = height;
    }
    frame
}

pub(super) fn expand_language_frame(
    mut frame: FrameLayout,
    config: &SurfaceConfiguration,
    open: bool,
) -> FrameLayout {
    if !open || config.style.mode != SurfaceMode::Keyboard {
        return frame;
    }
    let height = (config.style.viewport_height - config.style.status_top).max(frame.height);
    let extra = height - frame.height;
    frame.height = height;
    frame.margin += extra;
    frame.toolbar_top += extra;
    frame.grid_top += extra;
    frame.inline_top += extra;
    frame.clause_top += extra;
    frame.search_top += extra;
    frame
}
