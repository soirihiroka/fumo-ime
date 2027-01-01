use ime_core::{Action, EditorKind};
use ime_layout::*;
fn request(locale: &str, arrangement: Arrangement) -> LayoutRequest {
    LayoutRequest {
        locale: locale.parse().unwrap(),
        arrangement,
        page: Page::Letters,
        uppercase: false,
        editor: EditorKind::Text,
    }
}
fn text(key: &LayoutKey) -> Option<&str> {
    match &key.action {
        LayoutAction::Input(Action::Text { text, .. }) => Some(text),
        _ => None,
    }
}
#[test]
fn locale_topologies_include_direct_letters_and_preserve_apostrophe() {
    for (locale, arrangement, first, home) in [
        ("es-ES", Arrangement::Qwerty, "qwertyuiop", "asdfghjklñ'"),
        ("es-MX", Arrangement::Qwerty, "qwertyuiop", "asdfghjklñ'"),
        ("fr-FR", Arrangement::Azerty, "azertyuiop", "qsdfghjklm'"),
        ("de-DE", Arrangement::Qwertz, "qwertzuiopü", "asdfghjklöä'"),
        ("pt-BR", Arrangement::Qwerty, "qwertyuiop", "asdfghjklç'"),
        (
            "ru-RU",
            Arrangement::Cyrillic,
            "йцукенгшщзхъ",
            "фывапролджэ'",
        ),
    ] {
        let layout = resolve_layout(request(locale, arrangement));
        assert_eq!(
            layout.rows[0].iter().filter_map(text).collect::<String>(),
            first
        );
        assert_eq!(
            layout.rows[1].iter().filter_map(text).collect::<String>(),
            home
        );
        assert_eq!(layout.rows[2][0].action, LayoutAction::Shift);
        assert_eq!(
            layout.rows[2].last().unwrap().action,
            LayoutAction::Input(Action::Delete)
        );
        assert!(
            layout.rows[3]
                .iter()
                .any(|k| k.action == LayoutAction::Input(Action::Space))
        );
        for split in [false, true] {
            let geometry = geometry(layout.clone(), 1080., 154., split);
            for g in geometry {
                assert!(g.bounds.right <= 1080.01 && g.bounds.left >= 0.);
            }
        }
    }
}
#[test]
fn localized_accents_case_and_passwords_keep_correct_actions() {
    for (locale, arrangement, letter, accent) in [
        ("es-ES", Arrangement::Qwerty, "a", "á"),
        ("fr-FR", Arrangement::Azerty, "e", "é"),
        ("de-DE", Arrangement::Qwertz, "s", "ß"),
        ("it-IT", Arrangement::Qwerty, "e", "è"),
        ("pt-BR", Arrangement::Qwerty, "a", "ã"),
        ("ru-RU", Arrangement::Cyrillic, "е", "ё"),
    ] {
        let lower = resolve_layout(request(locale, arrangement));
        let key = lower
            .rows
            .iter()
            .flatten()
            .find(|k| k.label == letter)
            .unwrap();
        assert!(key.alternatives.iter().any(|a|a.label==accent&&a.action==LayoutAction::Input(Action::text(accent))),"{locale} {letter}");
        let mut upper_request = request(locale, arrangement);
        upper_request.uppercase = true;
        let upper = resolve_layout(upper_request.clone());
        assert!(
            upper
                .rows
                .iter()
                .flatten()
                .any(|k| k.label == letter.to_uppercase())
        );
        upper_request.editor = EditorKind::Password;
        let password = resolve_layout(upper_request);
        assert!(
            password.rows[0]
                .iter()
                .filter_map(text)
                .all(|s| s.is_ascii())
        );
    }
}
#[test]
fn spanish_has_both_inverted_punctuation_and_angle_brackets() {
    for page in [Page::Letters, Page::Symbols, Page::MoreSymbols] {
        let mut config = request("es-ES", Arrangement::Qwerty);
        config.page = page;
        let layout = resolve_layout(config);
        let labels: Vec<_> = layout
            .rows
            .iter()
            .flatten()
            .flat_map(|k| k.alternatives.iter().map(|a| a.label.as_str()))
            .collect();
        if page != Page::MoreSymbols {
            assert!(labels.contains(&"¿") && labels.contains(&"¡"));
        }
        if page == Page::MoreSymbols {
            assert!(layout.rows[3].iter().any(|k| k.label == "<"));
            assert!(layout.rows[3].iter().any(|k| k.label == ">"));
        }
    }
}

#[test]
fn expanded_native_alphabets_accents_case_and_geometry() {
    for (locale, arrangement, direct, base, accent) in [
        ("cs-CZ", Arrangement::Qwertz, "ů", "r", "ř"),
        ("da-DK", Arrangement::Qwerty, "æøå", "a", "æ"),
        ("el-GR", Arrangement::Qwerty, "αωσς", "α", "ά"),
        ("fi-FI", Arrangement::Qwerty, "äöå", "a", "ä"),
        ("hr-HR", Arrangement::Qwertz, "šđčćž", "c", "č"),
        ("lt-LT", Arrangement::Qwerty, "", "e", "ė"),
        ("lv-LV", Arrangement::Qwerty, "", "g", "ģ"),
        ("nb-NO", Arrangement::Qwerty, "æøå", "o", "ø"),
        ("nl-NL", Arrangement::Qwerty, "", "e", "ë"),
        ("pl-PL", Arrangement::Qwerty, "", "l", "ł"),
        ("ro-RO", Arrangement::Qwerty, "", "t", "ț"),
        ("sl-SI", Arrangement::Qwertz, "šđčćž", "c", "č"),
        ("sr-RS", Arrangement::Cyrillic, "љњјћђџж", "ј", ""),
        ("sv-SE", Arrangement::Qwerty, "äöå", "a", "ä"),
        ("tr-TR", Arrangement::Qwerty, "ıiğüöçş", "i", "ı"),
    ] {
        let layout = resolve_layout(request(locale, arrangement));
        for c in direct.chars() {
            assert!(
                layout
                    .rows
                    .iter()
                    .flatten()
                    .any(|k| k.label == c.to_string()),
                "{locale}: missing direct {c}"
            );
        }
        assert!(layout.rows[1].iter().any(|k| k.label == "'"));
        if !accent.is_empty() {
            let key = layout
                .rows
                .iter()
                .flatten()
                .find(|k| k.label == base)
                .unwrap();
            assert!(
                key.alternatives
                    .iter()
                    .any(|a| a.label == accent
                        && a.action == LayoutAction::Input(Action::text(accent))),
                "{locale}: missing {base}->{accent}"
            );
        }
        for (width, height, split) in [(360., 220., false), (1080., 300., true)] {
            for key in geometry(layout.clone(), width, height, split) {
                assert!(key.bounds.left >= 0. && key.bounds.right <= width + 0.01);
            }
        }
    }
    let mut config = request("tr-TR", Arrangement::Qwerty);
    config.uppercase = true;
    let upper = resolve_layout(config);
    for label in ["İ", "I", "Ğ", "Ş", "Ç", "Ö", "Ü"] {
        assert!(upper.rows.iter().flatten().any(|k| k.label == label));
    }
}

#[test]
fn regional_layouts_expose_local_letters_and_currency_actions() {
    for (tag, arrangement, top, home, currency) in [
        ("en-GB", Arrangement::Qwerty, 'q', 'a', "£"),
        ("en-IN", Arrangement::Qwerty, 'q', 'a', "₹"),
        ("nl-BE", Arrangement::Azerty, 'a', 'q', "€"),
        ("fr-BE", Arrangement::Azerty, 'a', 'q', "€"),
        ("fr-CH", Arrangement::Qwertz, 'è', 'é', "CHF"),
        ("it-CH", Arrangement::Qwertz, 'è', 'à', "CHF"),
        ("de-CH", Arrangement::Qwertz, 'ü', 'ö', "CHF"),
        ("ar-MA", Arrangement::Qwerty, 'ض', 'ش', "د.م."),
        ("ar-EG", Arrangement::Qwerty, 'ض', 'ش', "ج.م"),
    ] {
        let mut config = request(tag, arrangement);
        let layout = resolve_layout(config.clone());
        for (row, letter) in [top, home].into_iter().enumerate() {
            assert!(
                layout.rows[row]
                    .iter()
                    .filter_map(text)
                    .any(|t| t == letter.to_string()),
                "{tag}"
            );
        }
        config.page = Page::Symbols;
        let symbols = resolve_layout(config);
        let choices = &symbols
            .rows
            .iter()
            .flatten()
            .find(|k| k.label == "$")
            .unwrap()
            .alternatives;
        assert_eq!(
            choices[0].action,
            LayoutAction::Input(Action::text(currency)),
            "{tag}"
        );
        assert_eq!(choices.iter().filter(|a| a.label == currency).count(), 1);
    }
}
