//! Locale-specific alphabet topology and alternatives. Uses the same native
//! LayoutKey records, geometry and interaction engine as the default keyboard.
use crate::*;

fn upper(character: char, locale: &str) -> String {
    match (locale, character) {
        ("tr", 'i') => "İ".into(),
        ("tr", 'ı') => "I".into(),
        (_, 'ß') => "ẞ".into(),
        _ => character.to_uppercase().collect(),
    }
}
fn letter(character: char, uppercase: bool, locale: &str) -> LayoutKey {
    let label = if uppercase {
        upper(character, locale)
    } else {
        character.to_string()
    };
    let choices = accents(locale, character);
    let alternatives = choices
        .chars()
        .filter(|choice| *choice != character)
        .map(|choice| {
            let label = if uppercase {
                upper(choice, locale)
            } else {
                choice.to_string()
            };
            Alternative {
                action: LayoutAction::Input(Action::text(&label)),
                label,
            }
        })
        .collect();
    LayoutKey {
        action: LayoutAction::Input(Action::text(&label)),
        description: label.clone(),
        label,
        width: 1.,
        row_span: 1,
        capsule: false,
        style: KeyStyle::Character,
        hint: String::new(),
        alternatives,
    }
}
fn accents(locale: &str, character: char) -> &'static str {
    match (locale, character) {
        ("es", 'a') => "áàäâãåāæ",
        ("es", 'e') => "éèëêē",
        ("es", 'i') => "íìïîī",
        ("es", 'o') => "óòöôõøōœ",
        ("es", 'u') => "úüùûū",
        ("es", 'n') => "ñń",
        ("fr", 'a') => "àâáäæãåā",
        ("fr", 'e') => "éèêëē",
        ("fr", 'i') => "îïíìī",
        ("fr", 'o') => "ôœöóòõøō",
        ("fr", 'u') => "ùûüúū",
        ("fr", 'c') => "çćč",
        ("de", 'a') => "äáàâæãåā",
        ("de", 'o') => "öóòôœõøō",
        ("de", 'u') => "üúùûū",
        ("de", 's') => "ßśš",
        ("it", 'a') => "àáâäãåāæ",
        ("it", 'e') => "èéêëē",
        ("it", 'i') => "ìíîïī",
        ("it", 'o') => "òóôöõøōœ",
        ("it", 'u') => "ùúûüū",
        ("pt", 'a') => "áàâãäåāæ",
        ("pt", 'e') => "éêèëē",
        ("pt", 'i') => "íìîïī",
        ("pt", 'o') => "óôõòöøōœ",
        ("pt", 'u') => "úüùûū",
        ("pt", 'c') => "çćč",
        ("cs", 'a') => "á",
        ("cs", 'c') => "č",
        ("cs", 'd') => "ď",
        ("cs", 'e') => "ěé",
        ("cs", 'i') => "í",
        ("cs", 'n') => "ň",
        ("cs", 'o') => "ó",
        ("cs", 'r') => "ř",
        ("cs", 's') => "š",
        ("cs", 't') => "ť",
        ("cs", 'u') => "ůú",
        ("cs", 'y') => "ý",
        ("cs", 'z') => "ž",
        ("hr" | "sl" | "sr", 'c') => "čć",
        ("hr" | "sl" | "sr", 'd') => "đ",
        ("hr" | "sl" | "sr", 's') => "š",
        ("hr" | "sl" | "sr", 'z') => "ž",
        ("lt", 'a') => "ą",
        ("lt", 'c') => "č",
        ("lt", 'e') => "ęė",
        ("lt", 'i') => "į",
        ("lt", 's') => "š",
        ("lt", 'u') => "ųū",
        ("lt", 'z') => "ž",
        ("lv", 'a') => "ā",
        ("lv", 'c') => "č",
        ("lv", 'e') => "ē",
        ("lv", 'g') => "ģ",
        ("lv", 'i') => "ī",
        ("lv", 'k') => "ķ",
        ("lv", 'l') => "ļ",
        ("lv", 'n') => "ņ",
        ("lv", 's') => "š",
        ("lv", 'u') => "ū",
        ("lv", 'z') => "ž",
        ("pl", 'a') => "ą",
        ("pl", 'c') => "ć",
        ("pl", 'e') => "ę",
        ("pl", 'l') => "ł",
        ("pl", 'n') => "ń",
        ("pl", 'o') => "ó",
        ("pl", 's') => "ś",
        ("pl", 'z') => "żź",
        ("ro", 'a') => "ăâ",
        ("ro", 'i') => "î",
        ("ro", 's') => "șş",
        ("ro", 't') => "țţ",
        ("tr", 'c') => "ç",
        ("tr", 'g') => "ğ",
        ("tr", 'i') => "ı",
        ("tr", 'ı') => "i",
        ("tr", 'o') => "ö",
        ("tr", 's') => "ş",
        ("tr", 'u') => "ü",
        ("el", 'α') => "ά",
        ("el", 'ε') => "έ",
        ("el", 'η') => "ή",
        ("el", 'ι') => "ίϊΐ",
        ("el", 'ο') => "ό",
        ("el", 'υ') => "ύϋΰ",
        ("el", 'ω') => "ώ",
        ("el", 'σ') => "ς",
        ("nl", 'e') => "ëéèê",
        ("sv" | "fi", 'a') => "äå",
        ("sv" | "fi", 'o') => "ö",
        ("da" | "nb" | "no", 'a') => "åæ",
        ("da" | "nb" | "no", 'o') => "øö",
        ("ru", 'е') => "ё",
        ("ru", 'ь') => "ъ",
        ("ru", 'и') => "й",
        (_, 'a') => "àáâäæãåā",
        (_, 'e') => "éèêëē",
        (_, 'i') => "íîïīì",
        (_, 'o') => "óôöòœøōõ",
        (_, 'u') => "úûüùū",
        (_, 's') => "ßśš",
        (_, 'n') => "ñń",
        (_, 'c') => "çćč",
        (_, 'y') => "ýÿ",
        (_, 'z') => "źżž",
        _ => "",
    }
}

/// Replace just alphabet rows. Controls, email/URL edge keys and symbol routing
/// remain shared; this function runs while resolving a semantic layout change.
pub fn alphabet_rows(
    request: &LayoutRequest,
    mut rows: Vec<Vec<LayoutKey>>,
) -> Vec<Vec<LayoutKey>> {
    if let Some(native) = crate::scripts::alphabet_rows(request, rows.clone()) {
        return native;
    }
    let locale = request.locale.id.language.as_str();
    // Keep the chosen Latin letter order in password editors while retaining
    // the shared ASCII fallback for non-Latin layouts.
    if matches!(locale, "ja" | "zh")
        || (request.editor == EditorKind::Password
            && !matches!(
                request.arrangement,
                Arrangement::Azerty | Arrangement::Qwertz
            ))
    {
        return rows;
    }
    let patterns = match request.arrangement {
        Arrangement::Dvorak => None,
        Arrangement::Azerty => Some(("azertyuiop", "qsdfghjklm", "wxcvbn")),
        Arrangement::Qwertz if request.editor == EditorKind::Password => {
            Some(("qwertzuiop", "asdfghjkl", "yxcvbnm"))
        }
        Arrangement::Qwertz => Some(match locale {
            // Swiss French and Italian put the accented vowels on the
            // three keys occupied by umlauts in Swiss German.
            "fr" | "it" if request.locale.id.region.is_some_and(|r| r.as_str() == "CH") => {
                ("qwertzuiopè", "asdfghjkléà", "yxcvbnm")
            }
            "cs" => ("qwertzuiop", "asdfghjklů", "yxcvbnm"),
            "hr" | "sl" | "sr" => ("qwertzuiopšđ", "asdfghjklčćž", "yxcvbnm"),
            _ => ("qwertzuiopü", "asdfghjklöä", "yxcvbnm"),
        }),
        Arrangement::Cyrillic => Some(if locale == "sr" {
            ("љњертзуиопшђ", "асдфгхјклчћж", "зџцвбнм")
        } else {
            ("йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю")
        }),
        _ => match locale {
            "sv" | "fi" => Some(("qwertyuiopå", "asdfghjklöä", "zxcvbnm")),
            "da" => Some(("qwertyuiopå", "asdfghjklæø", "zxcvbnm")),
            "nb" | "no" => Some(("qwertyuiopå", "asdfghjkløæ", "zxcvbnm")),
            "tr" => Some(("qwertyuıopğü", "asdfghjklşi", "zxcvbnmöç")),
            "el" => Some((";ςερτυθιοπ", "ασδφγηξκλ", "ζχψωβνμ")),
            "es" => Some(("qwertyuiop", "asdfghjklñ", "zxcvbnm")),
            "de" => Some(("qwertyuiopü", "asdfghjklöä", "zxcvbnm")),
            "pt" => Some(("qwertyuiop", "asdfghjklç", "zxcvbnm")),
            _ => None,
        },
    };
    if let Some((top, home, bottom)) = patterns {
        rows[0] = top
            .chars()
            .enumerate()
            .map(|(index, c)| {
                let mut key = letter(c, request.uppercase, locale);
                if index < 10 {
                    key.hint = ((index + 1) % 10).to_string();
                    key.alternatives.insert(
                        0,
                        Alternative {
                            label: key.hint.clone(),
                            action: LayoutAction::Input(Action::text(&key.hint)),
                        },
                    );
                }
                key
            })
            .collect();
        rows[1] = home
            .chars()
            .map(|c| letter(c, request.uppercase, locale))
            .collect();
        // Retain Fumo's dedicated apostrophe even when ñ/ç/umlauts need an edge.
        rows[1].push(LayoutKey {
            width: 0.5,
            ..letter('\'', false, locale)
        });
        let shift = rows[2][0].clone();
        let delete = rows[2].last().unwrap().clone();
        rows[2] = vec![shift];
        rows[2].extend(bottom.chars().map(|c| letter(c, request.uppercase, locale)));
        // Classic French AZERTY keeps punctuation beside its shorter letter row.
        if request.arrangement == Arrangement::Azerty {
            rows[2].extend([',', ';'].into_iter().map(|c| letter(c, false, locale)));
        }
        rows[2].push(delete);
    } else {
        for key in rows.iter_mut().flatten() {
            let Some(c) = key
                .label
                .chars()
                .next()
                .filter(|_| key.label.chars().count() == 1)
            else {
                continue;
            };
            let lower = c.to_lowercase().next().unwrap_or(c);
            let choices = accents(locale, lower);
            if choices.is_empty() {
                continue;
            }
            let numbers: Vec<_> = key
                .alternatives
                .iter()
                .filter(|a| a.label.chars().all(|c| c.is_ascii_digit()))
                .cloned()
                .collect();
            key.alternatives = numbers;
            key.alternatives
                .extend(letter(lower, request.uppercase, locale).alternatives);
        }
    }
    if request.arrangement != Arrangement::Dvorak && !rows[1].iter().any(|k| k.label == "'") {
        let apostrophe = LayoutKey {
            width: 0.5,
            ..letter('\'', false, locale)
        };
        if rows[1].last().is_some_and(|k| k.style == KeyStyle::Spacer) {
            *rows[1].last_mut().unwrap() = apostrophe;
        } else {
            rows[1].push(apostrophe);
        }
    }
    if request.locale.id.region.is_some_and(|r| r.as_str() == "CH") {
        for key in rows.iter_mut().take(2).flatten() {
            let other = match key.label.to_lowercase().as_str() {
                "è" => 'ü',
                "é" => 'ö',
                "à" => 'ä',
                "ü" => 'è',
                "ö" => 'é',
                "ä" => 'à',
                _ => continue,
            };
            let other = letter(other, request.uppercase, locale);
            key.alternatives.insert(
                0,
                Alternative {
                    label: other.label,
                    action: other.action,
                },
            );
        }
    }
    if locale == "es"
        && let Some(period) = rows
            .last_mut()
            .and_then(|row| row.iter_mut().find(|k| k.label == "."))
    {
        for text in ["¿", "¡"] {
            period.alternatives.push(Alternative {
                label: text.into(),
                action: LayoutAction::Input(Action::text(text)),
            });
        }
    }
    rows
}

/// Currency and punctuation alternatives for each locale's shared symbol pages.
pub fn symbol_rows(request: &LayoutRequest, mut rows: Vec<Vec<LayoutKey>>) -> Vec<Vec<LayoutKey>> {
    let language = request.locale.id.language.as_str();
    if matches!(language, "ja" | "zh") || request.editor == EditorKind::Password {
        return rows;
    }
    for key in rows.iter_mut().flatten() {
        if language == "es" && matches!(key.label.as_str(), "!" | "?") {
            let inverted = if key.label == "!" { "¡" } else { "¿" };
            if !key.alternatives.iter().any(|a| a.label == inverted) {
                key.alternatives.push(Alternative {
                    label: inverted.into(),
                    action: LayoutAction::Input(Action::text(inverted)),
                });
            }
        }
        if key.label == "$" {
            let region = request.locale.id.region.as_ref().map(|r| r.as_str());
            let currency = match region {
                Some("GB") => "£",
                Some("IN") => "₹",
                Some("PH") => "₱",
                Some("NG") => "₦",
                Some("KE") => "KSh",
                Some("ZA") => "R",
                Some("CH") => "CHF",
                Some("EG") => "ج.م",
                Some("MA") => "د.م.",
                Some("MD") => "MDL",
                Some("BR") => "R$",
                Some(
                    "ES" | "FR" | "DE" | "IT" | "PT" | "NL" | "FI" | "GR" | "LT" | "LV" | "SI"
                    | "BE",
                ) => "€",
                _ => continue,
            };
            key.alternatives.retain(|a| a.label != currency);
            key.alternatives.insert(
                0,
                Alternative {
                    label: currency.into(),
                    action: LayoutAction::Input(Action::text(currency)),
                },
            );
        }
    }
    rows
}
