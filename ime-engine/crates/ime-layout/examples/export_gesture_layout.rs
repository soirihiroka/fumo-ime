//! Export actual native Taffy geometry for offline gesture training/evaluation.
use ime_core::{Action, EditorKind};
use ime_layout::{Arrangement, FormFactor, LayoutAction, LayoutRequest, Page};
use serde_json::json;
fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let value = |flag: &str, default: &str| {
        args.iter()
            .position(|v| v == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
            .unwrap_or_else(|| default.into())
    };
    let locale = value("--locale", "en-US").parse().expect("invalid locale");
    let arrangement: Arrangement = serde_json::from_value(json!(value("--arrangement", "Qwerty")))
        .expect("use the actual Rust Arrangement name");
    let density: f32 = value("--density", "1").parse().unwrap();
    let width_dp: f32 = value("--width-dp", "393").parse().unwrap();
    let height_dp: f32 = value("--grid-height-dp", "201").parse().unwrap();
    assert!(
        density.is_finite()
            && density > 0.
            && width_dp.is_finite()
            && width_dp > 0.
            && height_dp.is_finite()
            && height_dp > 0.
    );
    let form_name = value("--form", "compact");
    let form = match form_name.as_str() {
        "compact" => FormFactor::Compact,
        "tablet" => FormFactor::Tablet,
        "large_tablet" => FormFactor::LargeTablet,
        _ => panic!("invalid form"),
    };
    let uppercase = args.iter().any(|v| v == "--uppercase");
    let split = args.iter().any(|v| v == "--split");
    let request = LayoutRequest {
        locale,
        arrangement,
        page: Page::Letters,
        uppercase,
        editor: EditorKind::Text,
    };
    let layout = ime_layout::resolve_layout_for_form(request.clone(), form, split);
    let flat = layout.rows.iter().flatten().collect::<Vec<_>>();
    let geometry = ime_layout::geometry(
        layout.clone(),
        width_dp * density,
        height_dp * density / layout.rows.len() as f32,
        split,
    );
    let keys=geometry.iter().map(|g|{
        let key=flat[g.index as usize];
        let code=match &key.action {LayoutAction::Input(Action::Text{text,..})=>Some(text.as_str()),_=>None};
        let kana_group=match &key.action {LayoutAction::Input(Action::KanaKey{kana})=>Some(kana.as_str()),_=>None};
        json!({"key_id":g.index,"label":key.label,"code":code,"kana_group":kana_group,"action":key.action,
            "alternatives":key.alternatives,"left":g.bounds.left,"top":g.bounds.top,"right":g.bounds.right,"bottom":g.bounds.bottom})
    }).collect::<Vec<_>>();
    println!("{}",serde_json::to_string_pretty(&json!({"schema":"fumo.native-gesture-layout.v1","layout_id":layout.id,
        "locale":request.locale.to_string(),"arrangement":arrangement,"input_scheme":arrangement.input_scheme(),"form":form_name,
        "density":density,"width_dp":width_dp,"grid_height_dp":height_dp,"uppercase":uppercase,"split":split,
        "canvas_width":width_dp*density,"canvas_height":height_dp*density,"keys":keys,
        "geometry_source":"ime_layout::resolve_layout_for_form + native Taffy geometry; key grid only"})).unwrap());
}
