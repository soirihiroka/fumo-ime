//! UI language must not change the regional glyphs of typed CJK content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextRole {
    Ui,
    Typing,
    Correction,
}

impl TextRole {
    pub(crate) fn locale<'a>(self, ui: &'a str, typing: &'a str) -> &'a str {
        let ui = if ui.is_empty() { "en-US" } else { ui };
        match self {
            Self::Typing | Self::Correction if !typing.is_empty() => typing,
            _ => ui,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TextRole;

    #[test]
    fn ui_changes_do_not_change_japanese_or_traditional_chinese_candidate_glyph_locale() {
        for ui in ["en-US", "es-ES", "zh-Hans", "ja", "ko"] {
            assert_eq!(TextRole::Ui.locale(ui, "ja"), ui);
            assert_eq!(TextRole::Typing.locale(ui, "ja"), "ja");
            assert_eq!(TextRole::Correction.locale(ui, "ja"), "ja");
            assert_eq!(TextRole::Typing.locale(ui, "zh-TW"), "zh-TW");
            assert_eq!(TextRole::Typing.locale(ui, "zh-Hant-HK"), "zh-Hant-HK");
        }
    }

    #[test]
    fn missing_context_has_a_valid_language_fallback() {
        assert_eq!(TextRole::Ui.locale("", "ja"), "en-US");
        assert_eq!(TextRole::Typing.locale("es", ""), "es");
        assert_eq!(TextRole::Typing.locale("", ""), "en-US");
    }

    #[test]
    fn all_layout_control_descriptions_have_native_android_translations() {
        use ime_core::{Action, EditorKind};
        use ime_layout::{Arrangement::*, FormFactor, KeyStyle, LayoutAction, LayoutRequest, Page};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../android/ime-bridge/src/main/kotlin/org/furrysoftwarefoundation/fumokeyboard/bridge/NativeStrings.kt",
        );
        let source = std::fs::read_to_string(path).unwrap();
        let keys: std::collections::BTreeSet<_> = source
            .lines()
            .filter_map(|line| {
                line.trim_start()
                    .strip_prefix('"')?
                    .split_once("\" to ")
                    .map(|(key, _)| key.to_owned())
            })
            .collect();
        let profiles = [
            ("en-US", Qwerty),
            ("en-US", Dvorak),
            ("fr", Azerty),
            ("de", Qwertz),
            ("ru", Cyrillic),
            ("ko", Dubeolsik),
            ("ja", Gojuon),
            ("ja", Kana12),
            ("ja", Godan),
            ("ja", KanaJis),
            ("zh-CN", Pinyin9),
            ("zh-TW", Zhuyin),
            ("zh-TW", Zhuyin9),
            ("zh-CN", Shuangpin),
            ("zh-TW", Cangjie),
            ("zh-TW", Quick),
            ("zh-TW", Stroke),
            ("zh-TW", Q9),
            ("zh-CN", Wubi),
        ];
        for (locale, arrangement) in profiles {
            for form in [
                FormFactor::Compact,
                FormFactor::Tablet,
                FormFactor::LargeTablet,
            ] {
                for page in [
                    Page::Letters,
                    Page::Symbols,
                    Page::MoreSymbols,
                    Page::NumberPad,
                    Page::Numeric,
                    Page::Phone,
                ] {
                    for split in [false, true] {
                        let request = LayoutRequest {
                            locale: locale.parse().unwrap(),
                            arrangement,
                            page,
                            uppercase: false,
                            editor: EditorKind::Text,
                        };
                        let layout = ime_layout::resolve_layout_for_form(request, form, split);
                        for key in layout.rows.iter().flatten() {
                            if key.style == KeyStyle::Spacer
                                || matches!(
                                    key.action,
                                    LayoutAction::Input(
                                        Action::Text { .. } | Action::KanaKey { .. }
                                    )
                                )
                            {
                                continue;
                            }
                            assert!(
                                keys.contains(&key.description),
                                "Missing control translation for {:?}: {locale}/{arrangement:?}/{form:?}/{page:?}/split={split}",
                                key.description
                            );
                        }
                    }
                }
            }
        }
    }
}
