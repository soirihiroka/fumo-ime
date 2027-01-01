use super::*;
fn config() -> SurfaceConfiguration {
    SurfaceConfiguration {
        session: 1,
        editor_generation: 10,
        active_language_id: "en_US:qwerty".into(),
        request: ime_layout::LayoutRequest {
            locale: "en-US".parse().unwrap(),
            arrangement: Arrangement::Qwerty,
            page: ime_layout::Page::Letters,
            uppercase: false,
            editor: ime_core::EditorKind::Text,
        },
        languages: Vec::new(),
        style: SurfaceStyle {
            colors: Palette::default(),
            density: 1.,
            font_scale: 1.,
            screen_width_dp: 411,
            screen_height_dp: 891,
            smallest_width_dp: 411,
            viewport_height: 0.,
            viewport_top: 0.,
            status_top: 0.,
            diagonal_inches: 6.,
            navigation_bottom: 0.,
            inline_height: 0.,
            height_scale: 1.,
            height_revision: 0,
            animator_scale: 1.,
            mode: SurfaceMode::Keyboard,
            effect: Effect::None,
            previews: true,
            swipe: false,
            split: false,
            tablet_layout: TabletLayout::Auto,
            one_handed: OneHanded::Off,
            hit_borders: false,
            shift: 0,
            enter_kind: "RETURN".into(),
            enter_label: String::new(),
            language_label: "English".into(),
            language: "LATIN".into(),
            trail_color: 0xffaabbcc,
            trail_color_second: 0xffccbbaa,
            trail_thickness: 1.,
            trail_taper: 1.,
            trail_head: true,
            trail_glow: false,
            ui_locale: "en".into(),
            key_options: KeyOptions::default(),
            ui_strings: Default::default(),
        },
    }
}
fn node(id: u32, command: UiCommand) -> (SemanticNode, UiCommand) {
    (
        SemanticNode {
            id,
            label: "test".into(),
            text: String::new(),
            state: String::new(),
            left: 0.,
            top: 0.,
            right: 48.,
            bottom: 48.,
            selected: false,
            enabled: true,
            scrollable: false,
            has_long_click: true,
            alternatives: Vec::new(),
        },
        command,
    )
}
#[test]
fn app_language_localizes_controls_without_changing_typed_keys() {
    let mut configuration = config();
    configuration.style.ui_locale = "es".into();
    configuration.style.enter_kind = "SEARCH".into();
    configuration.style.shift = 1;
    configuration.style.ui_strings = [
        ("Space".into(), "Espacio".into()),
        ("Search".into(), "Buscar".into()),
        ("Shift on".into(), "Mayúsculas activadas".into()),
        ("Kana %1$s".into(), "Kana: %1$s".into()),
    ]
    .into_iter()
    .collect();
    let mut scene = Scene::new(configuration.clone(), 411.);
    let nodes = scene.key_nodes();
    assert!(nodes.iter().any(|node| node.label == "Espacio"));
    assert!(nodes.iter().any(|node| node.label == "Buscar"));
    assert!(
        nodes
            .iter()
            .any(|node| node.state == "Mayúsculas activadas")
    );
    assert!(
        nodes
            .iter()
            .any(|node| node.label == "q" && node.text == "q")
    );
    assert_eq!(configuration.style.key_description("Kana あ"), "Kana: あ");
    assert_eq!(
        configuration.style.text("Untranslated fallback"),
        "Untranslated fallback"
    );
    configuration.style.enter_label = "Find in document".into();
    scene.configure(configuration, 411.);
    assert!(
        scene
            .key_nodes()
            .iter()
            .any(|node| node.label == "Find in document")
    );
}
fn set_controls(scene: &mut Scene, nodes: Vec<(SemanticNode, UiCommand)>) {
    let mut b = crate::ui::ControlFrameBuilder::default();
    b.begin(scene.panel_scroll, scene.candidate_scroll);
    for (n, c) in &nodes {
        b.register(
            n.id,
            c,
            crate::ui::UiShape::Rect(Bounds {
                left: n.left,
                top: n.top,
                right: n.right,
                bottom: n.bottom,
            }),
            n.enabled,
        );
    }
    scene.controls = b.finish();
    scene.ui_nodes = nodes;
}

mod feedback;
mod geometry;
mod language_picker;
mod lifecycle;
mod panels;
mod typing;

fn language_scene(count: usize) -> Scene {
    let mut c = config();
    c.style.viewport_height = 760.;
    c.style.swipe = true;
    c.languages = (0..count)
        .map(|i| ime_layout::Alternative {
            label: format!("Language {i}\nQWERTY"),
            action: LayoutAction::SelectLanguage {
                id: if i == 0 {
                    "en_US:qwerty".into()
                } else {
                    format!("language-{i}")
                },
            },
        })
        .collect();
    Scene::new(c, 411.)
}
fn space_position(scene: &Scene) -> (f32, f32) {
    let keys: Vec<_> = scene.layout.rows.iter().flatten().collect();
    let b = scene
        .geometry
        .iter()
        .find(|g| keys[g.index as usize].action == LayoutAction::Input(Action::Space))
        .unwrap()
        .bounds;
    (
        (b.left + b.right) / 2. + scene.frame.grid_left,
        (b.top + b.bottom) / 2. + scene.frame.grid_top,
    )
}
