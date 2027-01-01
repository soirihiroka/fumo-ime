//! Native Hebrew/Arabic and Hindi InScript. AOSP key order and alternatives
//! are retained in native_tables; geometry and controls use the shared UI.
use crate::native_tables::*;
use crate::*;

fn character(label: &str, text: &str) -> LayoutKey {
    LayoutKey {
        label: label.into(),
        description: text.into(),
        action: LayoutAction::Input(Action::text(text)),
        width: 1.,
        row_span: 1,
        capsule: false,
        style: KeyStyle::Character,
        hint: String::new(),
        alternatives: Vec::new(),
    }
}
fn keys(source: &[KeySpec]) -> Vec<LayoutKey> {
    source
        .iter()
        .map(|(label, text, choices)| {
            let mut key = character(label, text);
            key.alternatives = choices
                .iter()
                .map(|(label, text)| Alternative {
                    label: (*label).into(),
                    action: LayoutAction::Input(Action::text(*text)),
                })
                .collect();
            key.hint = choices
                .first()
                .filter(|(label, _)| label.len() == 1 && label.as_bytes()[0].is_ascii_digit())
                .map_or(String::new(), |(label, _)| (*label).into());
            key
        })
        .collect()
}
fn alternatives(key: &mut LayoutKey, choices: &[&str]) {
    for text in choices {
        let label = if text
            .chars()
            .all(|c| matches!(c as u32,0x0591..=0x05bd|0x05bf|0x05c1..=0x05c2|0x05c4..=0x05c5|0x05c7|0x064b..=0x065f))
        {
            format!("◌{text}")
        } else {
            (*text).into()
        };
        let action = LayoutAction::Input(Action::text(*text));
        if !key
            .alternatives
            .iter()
            .any(|choice| choice.action == action)
        {
            key.alternatives.push(Alternative { label, action });
        }
    }
}
pub fn alphabet_rows(
    request: &LayoutRequest,
    mut rows: Vec<Vec<LayoutKey>>,
) -> Option<Vec<Vec<LayoutKey>>> {
    if request.arrangement != Arrangement::Qwerty || request.editor == EditorKind::Password {
        return None;
    }
    let language = request.locale.id.language.as_str();
    let (top, home, bottom) = match (language, request.uppercase) {
        ("he", _) => (HEBREW_1, HEBREW_2, HEBREW_3),
        ("ar", _) => (ARABIC_1, ARABIC_2, ARABIC_3),
        ("hi", false) => (HINDI_1, HINDI_2, HINDI_3),
        ("hi", true) => (HINDI_SHIFT_1, HINDI_SHIFT_2, HINDI_SHIFT_3),
        _ => return None,
    };
    let shift = rows[2][0].clone();
    let delete = rows[2].last().unwrap().clone();
    rows[0] = keys(top);
    rows[1] = keys(home);
    rows[2] = keys(bottom);
    if language == "hi" {
        rows[2].insert(0, shift);
    }
    rows[2].push(delete);
    if language == "he" {
        if matches!(request.editor, EditorKind::Email | EditorKind::Url) {
            rows[0][0] = character("-", "-");
            rows[0][1] = character("_", "_");
        }
        // Niqqud are on their letter keys, so the common signs are available
        // without an unrelated 17-item palette on alef. Canonical sequences are
        // committed, while isolated marks keep a dotted-circle preview.
        for key in rows.iter_mut().flatten() {
            let choices: &[&str] = match key.label.as_str() {
                "'" => &["\"", "׳", "״"],
                "-" => &["־"],
                "ק" => &["ָ", "ֳ", "ֻ"],
                "ר" => &["ֿ"],
                "ו" => &["וּ", "וֹ"],
                "פ" => &["ַ", "ֲ"],
                "ש" => &["ְ", "שׂ", "שׁ"],
                "ד" => &["ּ"],
                "ע" => &["֫"],
                "ס" => &["ֶ", "ֱ"],
                "ח" => &["ִ", "ֹ"],
                "צ" => &["ֵ"],
                _ => &[],
            };
            alternatives(key, choices);
        }
    }
    if language == "ar"
        && let Some(comma) = rows
            .last_mut()
            .and_then(|row| row.iter_mut().find(|key| key.label == ","))
    {
        comma.label = "،".into();
        comma.description = "،".into();
        comma.action = LayoutAction::Input(Action::text("،"));
        alternatives(comma, &[","]);
    }
    if let Some(period) = rows
        .last_mut()
        .and_then(|row| row.iter_mut().find(|key| key.label == "."))
    {
        match language {
            "ar" => alternatives(
                period,
                &[
                    "،", "؛", "؟", "ـ", "َ", "ُ", "ِ", "ْ", "ّ", "ً", "ٌ", "ٍ", "ٰ", "٠", "١", "٢", "٣",
                    "٤", "٥", "٦", "٧", "٨", "٩",
                ],
            ),
            "he" => alternatives(period, &["׳", "״", "־", "₪", "ֽ"]),
            "hi" => alternatives(
                period,
                &[
                    "।", "॥", "₹", "०", "१", "२", "३", "४", "५", "६", "७", "८", "९", "\u{200c}",
                    "\u{200d}",
                ],
            ),
            _ => {}
        }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn layout(locale: &str, uppercase: bool, editor: EditorKind) -> Layout {
        resolve_layout(LayoutRequest {
            locale: locale.parse().unwrap(),
            arrangement: Arrangement::Qwerty,
            page: Page::Letters,
            uppercase,
            editor,
        })
    }
    #[test]
    fn native_key_order_and_shared_controls_are_preserved() {
        for (locale, first, label) in [
            ("he-IL", "'", "עברית"),
            ("ar-SA", "ض", "العربية"),
            ("hi-IN", "◌ौ", "हिन्दी"),
        ] {
            let l = layout(locale, false, EditorKind::Text);
            assert_eq!(l.rows[0][0].label, first);
            assert!(
                l.rows
                    .iter()
                    .flatten()
                    .any(|k| k.action == LayoutAction::Input(Action::Delete))
            );
            assert!(
                l.rows
                    .iter()
                    .flatten()
                    .any(|k| k.action == LayoutAction::Input(Action::Space) && k.label == label)
            );
            assert_eq!(
                l.rows
                    .iter()
                    .flatten()
                    .filter(|k| k.action == LayoutAction::Shift)
                    .count(),
                usize::from(locale == "hi-IN")
            );
            let password = layout(locale, false, EditorKind::Password);
            assert_eq!(password.rows[0][0].label, "q");
        }
    }
    #[test]
    fn hebrew_letter_menus_commit_canonical_marks_without_duplicate_choices() {
        let l = layout("he-IL", false, EditorKind::Text);
        for (letter, choices) in [
            ("ק", vec!["ָ", "ֳ", "ֻ"]),
            ("ש", vec!["ְ", "שׂ", "שׁ"]),
            ("ו", vec!["וּ", "וֹ"]),
            ("ח", vec!["ִ", "ֹ"]),
            ("'", vec!["\"", "׳", "״"]),
            ("-", vec!["־"]),
        ] {
            let key = l
                .rows
                .iter()
                .flatten()
                .find(|key| key.label == letter)
                .unwrap();
            for text in choices {
                assert!(
                    key.alternatives
                        .iter()
                        .any(|a| a.action == LayoutAction::Input(Action::text(text))),
                    "{letter}: {text}"
                );
            }
            for (i, choice) in key.alternatives.iter().enumerate() {
                assert!(
                    !key.alternatives[..i]
                        .iter()
                        .any(|other| other.action == choice.action)
                );
            }
        }
        let key = l
            .rows
            .iter()
            .flatten()
            .find(|key| key.label == "ק")
            .unwrap();
        assert!(
            key.alternatives
                .iter()
                .any(|a| a.label == "◌ָ" && a.action == LayoutAction::Input(Action::text("ָ")))
        );
    }
    #[test]
    fn hebrew_punctuation_has_no_combining_mark_preview() {
        let l = layout("he-IL", false, EditorKind::Text);
        assert!(
            l.rows
                .iter()
                .flatten()
                .flat_map(|k| &k.alternatives)
                .any(|a| a.label == "־" && a.action == LayoutAction::Input(Action::text("־")))
        );
        assert!(
            !l.rows
                .iter()
                .flatten()
                .flat_map(|k| &k.alternatives)
                .any(|a| a.label == "◌־")
        );
        assert!(
            l.rows
                .iter()
                .flatten()
                .flat_map(|k| &k.alternatives)
                .any(|a| a.action == LayoutAction::Input(Action::text("ֽ")))
        );
    }
    #[test]
    fn arabic_punctuation_and_native_return_labels_keep_ascii_alternatives() {
        let l = layout("ar-SA", false, EditorKind::Text);
        assert!(
            l.rows[3]
                .iter()
                .any(|key| key.action == LayoutAction::Input(Action::text("،")))
        );
        let symbols = resolve_layout(LayoutRequest {
            locale: "ar-SA".parse().unwrap(),
            arrangement: Arrangement::Qwerty,
            page: Page::Symbols,
            uppercase: false,
            editor: EditorKind::Text,
        });
        let question = symbols
            .rows
            .iter()
            .flatten()
            .find(|key| key.label == "؟")
            .unwrap();
        assert_eq!(question.action, LayoutAction::Input(Action::text("؟")));
        assert!(
            question
                .alternatives
                .iter()
                .any(|key| key.action == LayoutAction::Input(Action::text("?")))
        );
        assert!(
            symbols
                .rows
                .iter()
                .flatten()
                .any(|key| key.label == "أبج" && key.action == LayoutAction::Page(Page::Letters))
        );
    }
    #[test]
    fn display_previews_never_leak_into_committed_sequences() {
        let l = layout("hi-IN", false, EditorKind::Text);
        let mark = l.rows.iter().flatten().find(|k| k.label == "◌्").unwrap();
        assert_eq!(mark.action, LayoutAction::Input(Action::text("्")));
        let shifted = layout("hi-IN", true, EditorKind::Text);
        assert!(shifted.rows.iter().flatten().any(|k| k.label == "भ"));
        let ar = layout("ar-SA", false, EditorKind::Text);
        let lam = ar.rows.iter().flatten().find(|k| k.label == "ل").unwrap();
        assert!(
            lam.alternatives
                .iter()
                .any(|a| a.label == "ﻻ" && a.action == LayoutAction::Input(Action::text("لا")))
        );
        for l in [l, shifted, ar, layout("he-IL", false, EditorKind::Text)] {
            for k in l.rows.iter().flatten() {
                for a in &k.alternatives {
                    assert_ne!(a.label, "%");
                }
            }
        }
    }
}
