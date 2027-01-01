// Alphabet accents and symbol alternatives derive from AOSP LatinIME (Apache-2.0).
use crate::*;

fn input(value: &str) -> LayoutKey {
    LayoutKey {
        label: value.into(),
        action: LayoutAction::Input(Action::text(value)),
        width: 1.,
        row_span: 1,
        capsule: false,
        style: KeyStyle::Character,
        hint: String::new(),
        description: value.into(),
        alternatives: vec![],
    }
}
fn control(label: &str, action: LayoutAction, width: f32, description: &str) -> LayoutKey {
    LayoutKey {
        label: label.into(),
        action,
        width,
        description: description.into(),
        style: KeyStyle::Function,
        ..input("")
    }
}
fn command(label: &str, action: Action, width: f32, description: &str) -> LayoutKey {
    let capsule = action == Action::Enter;
    LayoutKey {
        capsule,
        ..control(label, LayoutAction::Input(action), width, description)
    }
}
fn spacer(width: f32) -> LayoutKey {
    LayoutKey {
        width,
        style: KeyStyle::Spacer,
        ..input("")
    }
}
fn chars(value: &str) -> Vec<LayoutKey> {
    value
        .chars()
        .map(|c| {
            if c == ' ' {
                spacer(1.)
            } else {
                input(&c.to_string())
            }
        })
        .collect()
}
fn page(label: &str, target: Page, width: f32) -> LayoutKey {
    let description = match target {
        Page::Letters => "Letters",
        Page::Symbols => "Numbers and symbols",
        Page::MoreSymbols => "More symbols",
        Page::NumberPad => "Number pad",
        _ => "Numbers",
    };
    LayoutKey {
        capsule: target == Page::Letters,
        ..control(label, LayoutAction::Page(target), width, description)
    }
}
fn alternatives(key: &mut LayoutKey, values: &str) {
    key.alternatives.extend(values.chars().map(|c| Alternative {
        label: c.to_string(),
        action: LayoutAction::Input(Action::text(c.to_string())),
    }));
}
fn letter_row(value: &str, uppercase: bool) -> Vec<LayoutKey> {
    chars(value)
        .into_iter()
        .map(|mut key| {
            let accent = match key.label.as_str() {
                "a" => "àáâäæãåā",
                "e" => "éèêëē",
                "i" => "íîïīì",
                "o" => "óôöòœøōõ",
                "u" => "úûüùū",
                "s" => "ß",
                "n" => "ñ",
                "c" => "ç",
                _ => "",
            };
            alternatives(&mut key, accent);
            if uppercase && key.style != KeyStyle::Spacer {
                key.label = key.label.to_uppercase();
                key.description = key.label.clone();
                key.action = LayoutAction::Input(Action::text(&key.label));
                for choice in &mut key.alternatives {
                    choice.label = choice.label.to_uppercase();
                    choice.action = LayoutAction::Input(Action::text(&choice.label));
                }
            }
            key
        })
        .collect()
}
fn bottom(locale: &Locale, letters: bool) -> Vec<LayoutKey> {
    let japanese = locale.id.language.as_str() == "ja";
    let mut comma = input(",");
    comma.style = KeyStyle::Accent;
    let mut period = input(".");
    period.style = KeyStyle::Accent;
    alternatives(&mut period, "…?!");
    let space = LayoutKey {
        style: KeyStyle::Character,
        ..command("", Action::Space, 4., "Space")
    };
    let middle = if letters {
        control("", LayoutAction::Emoji, 1., "Emoji")
    } else {
        LayoutKey {
            style: KeyStyle::Character,
            ..page("12\n34", Page::NumberPad, 1.)
        }
    };
    vec![
        LayoutKey {
            capsule: true,
            ..page(
                if letters {
                    "?123"
                } else if japanese {
                    "あいう"
                } else {
                    "ABC"
                },
                if letters {
                    Page::Symbols
                } else {
                    Page::Letters
                },
                1.5,
            )
        },
        comma,
        middle,
        space,
        period,
        command("", Action::Enter, 1.5, "Enter"),
    ]
}

/// Form factors change the key topology, not just the size of a phone grid.
/// Selection belongs to the native viewport model; Android sends display facts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormFactor {
    Compact,
    Tablet,
    LargeTablet,
}

pub fn resolve_layout_for_form(request: LayoutRequest, form: FormFactor, split: bool) -> Layout {
    let mut layout = resolve_layout(request.clone());
    let letters = request.page == Page::Letters
        && !matches!(
            request.editor,
            EditorKind::Number | EditorKind::Phone | EditorKind::DateTime
        );
    let specialized = matches!(
        request.arrangement,
        Arrangement::Gojuon
            | Arrangement::Kana12
            | Arrangement::Godan
            | Arrangement::KanaJis
            | Arrangement::Pinyin9
            | Arrangement::Zhuyin
            | Arrangement::Zhuyin9
            | Arrangement::Shuangpin
            | Arrangement::Cangjie
            | Arrangement::Quick
            | Arrangement::Stroke
            | Arrangement::Q9
            | Arrangement::Wubi
    );
    if form == FormFactor::LargeTablet && !split && !specialized {
        if letters {
            // Measured desktop tablet control-to-letter ratios. The separate
            // tablet footer below retains Fumo's dedicated apostrophe.
            let mut top = vec![control("", LayoutAction::Tab, 68. / 65., "Tab")];
            top.extend(layout.rows[0].clone());
            top.push(command("", Action::Delete, 68. / 65., "Delete"));
            let mut home = vec![control("", LayoutAction::CapsLock, 84. / 65., "Caps Lock")];
            home.extend(
                layout.rows[1]
                    .iter()
                    .filter(|k| k.style != KeyStyle::Spacer)
                    .cloned()
                    .map(|mut key| {
                        if key.label == "'" {
                            key.width = 0.75;
                        }
                        key
                    }),
            );
            // Non-English profiles retain their locale-specific home-row key.
            if !home.iter().any(|k| k.label == "'") {
                home.push(LayoutKey {
                    width: 0.75,
                    ..input("'")
                });
            }
            home.push(command("", Action::Enter, 113. / 65., "Enter"));
            let mut lower = vec![control("", LayoutAction::Shift, 116. / 65., "Shift")];
            lower.extend(
                layout.rows[2]
                    .iter()
                    .filter(|k| k.style == KeyStyle::Character)
                    .cloned(),
            );
            lower.extend([layout.rows[3][1].clone(), layout.rows[3][4].clone()]);
            lower.push(control("", LayoutAction::Shift, 85. / 65., "Shift"));
            layout.rows = vec![
                top,
                home,
                lower,
                tablet_bottom(&layout.locale, Page::Letters),
            ];
        } else if matches!(request.page, Page::Symbols | Page::MoreSymbols) {
            // The desktop tablet moves Delete/Enter to the right edge of the
            // top/home rows, retaining symbols and cursor arrows on both pages.
            let mut top = vec![control("", LayoutAction::Tab, 68. / 65., "Tab")];
            top.extend(layout.rows[0].clone());
            top.push(command("", Action::Delete, 68. / 65., "Delete"));
            let mut home = vec![control("", LayoutAction::CapsLock, 84. / 65., "Caps Lock")];
            home.extend(
                layout.rows[1]
                    .iter()
                    .filter(|k| k.style != KeyStyle::Spacer)
                    .cloned(),
            );
            home.push(command("", Action::Enter, 113. / 65., "Enter"));
            let switch = layout.rows[2][0].clone();
            let mut lower = vec![LayoutKey {
                width: 116. / 65.,
                ..switch.clone()
            }];
            lower.extend(layout.rows[2].iter().skip(1).take(7).cloned());
            lower.extend(
                layout.rows[3]
                    .iter()
                    .filter(|k| matches!(&k.action, LayoutAction::Input(Action::Text { .. })))
                    .cloned(),
            );
            lower.push(LayoutKey {
                width: 85. / 65.,
                ..switch
            });
            layout.rows = vec![
                top,
                home,
                lower,
                tablet_bottom(&layout.locale, request.page),
            ];
        }
    } else if split
        && letters
        && !specialized
        && matches!(
            request.arrangement,
            Arrangement::Qwerty | Arrangement::Dubeolsik
        )
    {
        // The boundary letters are reachable by either thumb. Both cells share
        // an action but have independent geometry and pointer identities.
        for (row, letter) in [(1, "g"), (2, "v")] {
            if let Some(index) = layout.rows[row]
                .iter()
                .position(|key| key.label.eq_ignore_ascii_case(letter))
            {
                let duplicate = layout.rows[row][index].clone();
                layout.rows[row].insert(index + 1, duplicate);
            }
        }
    }
    let tablet_alphabet = form != FormFactor::Compact
        && !specialized
        && matches!(
            request.arrangement,
            Arrangement::Qwerty
                | Arrangement::Dvorak
                | Arrangement::Azerty
                | Arrangement::Qwertz
                | Arrangement::Cyrillic
        );
    if tablet_alphabet {
        // Extra tablet punctuation consumes Space width, not the letter row's
        // cell budget. Compact phone apostrophe placement stays unchanged.
        let mut apostrophe = None;
        let footer_has_space = layout.rows.last().is_some_and(|row| {
            row.iter()
                .any(|key| key.action == LayoutAction::Input(Action::Space))
        });
        if letters
            && footer_has_space
            && layout.rows.len() >= 4
            && let Some(index) = layout.rows[1]
                .iter()
                .position(|key| key.action == LayoutAction::Input(Action::text("'")))
        {
            let old = layout.rows[1].remove(index);
            let width = old.width;
            apostrophe = Some(LayoutKey { width: 1., ..old });
            if form == FormFactor::LargeTablet && !split {
                layout.rows[1].insert(index, spacer(4. / 65.));
            } else if split {
                layout.rows[1].retain(|key| key.style != KeyStyle::Spacer);
                layout.rows[1].insert(0, spacer(1. / 3.));
                layout.rows[1].push(spacer(1. / 3.));
            } else {
                layout.rows[1].insert(index, spacer(width));
            }
        }
        if split && layout.rows.len() >= 4 {
            for key in &mut layout.rows[2] {
                if key.action == LayoutAction::Shift
                    || key.action == LayoutAction::Input(Action::Delete)
                    || matches!(key.action, LayoutAction::Page(_))
                {
                    key.width = 4. / 3.;
                }
            }
            let footer = layout.rows.last_mut().unwrap();
            if footer.len() >= 2 {
                footer.first_mut().unwrap().width = 4. / 3.;
                footer.last_mut().unwrap().width = 4. / 3.;
            }
            if let Some(space) = footer
                .iter_mut()
                .find(|key| key.action == LayoutAction::Input(Action::Space))
            {
                space.width = 5.;
            }
        }
        if let Some(apostrophe) = apostrophe {
            let footer = layout.rows.last_mut().unwrap();
            let index = footer
                .iter()
                .position(|key| key.action == LayoutAction::Input(Action::Space))
                .unwrap();
            footer[index].width = (footer[index].width - 1.).max(1.);
            footer.insert(index, apostrophe);
        }
    }
    layout.id.push_str(&format!("/{form:?}/{split}"));
    layout
}

fn tablet_bottom(locale: &Locale, which: Page) -> Vec<LayoutKey> {
    let letters = which == Page::Letters;
    let switch = if letters {
        page("?123", Page::Symbols, 58. / 65.)
    } else {
        page(
            if locale.id.language.as_str() == "ja" {
                "あいう"
            } else {
                "ABC"
            },
            Page::Letters,
            58. / 65.,
        )
    };
    let space = LayoutKey {
        style: KeyStyle::Character,
        label: match locale.id.language.as_str() {
            "ja" => "日本語",
            "zh" => "中文",
            "he" => "עברית",
            "ar" => "العربية",
            "hi" => "हिन्दी",
            _ => "English",
        }
        .into(),
        ..command("", Action::Space, 424. / 65., "Space")
    };
    vec![
        switch.clone(),
        if letters {
            control("", LayoutAction::Emoji, 58. / 65., "Emoji")
        } else {
            page("12\n34", Page::NumberPad, 58. / 65.)
        },
        control("", LayoutAction::Language, 1., "Next language"),
        space,
        control(
            "",
            LayoutAction::MoveTextCursor { delta: -1 },
            58. / 65.,
            "Move cursor left",
        ),
        control(
            "",
            LayoutAction::MoveTextCursor { delta: 1 },
            58. / 65.,
            "Move cursor right",
        ),
        LayoutKey {
            width: 1.,
            ..switch
        },
    ]
}

pub fn resolve_layout(mut request: LayoutRequest) -> Layout {
    // Technical fields need Latin letters and ASCII address punctuation rather
    // than kana/Pinyin keys or locale-specific full-width punctuation.
    if matches!(request.editor, EditorKind::Raw | EditorKind::Password)
        || (matches!(request.editor, EditorKind::Url | EditorKind::Email)
            && matches!(request.locale.id.language.as_str(), "ja" | "zh" | "ko"))
    {
        request.locale = "en-US".parse().unwrap();
        if matches!(
            request.arrangement,
            Arrangement::Gojuon
                | Arrangement::Kana12
                | Arrangement::Godan
                | Arrangement::KanaJis
                | Arrangement::Pinyin9
                | Arrangement::Zhuyin
                | Arrangement::Zhuyin9
                | Arrangement::Shuangpin
                | Arrangement::Cangjie
                | Arrangement::Quick
                | Arrangement::Stroke
                | Arrangement::Q9
                | Arrangement::Wubi
                | Arrangement::Dubeolsik
        ) {
            request.arrangement = Arrangement::Qwerty;
        }
    }
    let japanese = request.locale.id.language.as_str() == "ja";
    let actual_page = match request.editor {
        EditorKind::Number | EditorKind::DateTime => Page::Numeric,
        EditorKind::Phone => Page::Phone,
        // Password/email/URL fields require direct ASCII access even with a kana layout selected.
        _ => request.page,
    };
    let mut rows = match actual_page {
        Page::Letters
            if japanese
                && request.editor == EditorKind::Text
                && request.arrangement == Arrangement::Kana12 =>
        {
            crate::japanese::kana12()
        }
        Page::Letters
            if japanese
                && request.editor == EditorKind::Text
                && request.arrangement == Arrangement::Godan =>
        {
            crate::japanese::godan()
        }
        Page::Letters
            if japanese
                && request.editor == EditorKind::Text
                && request.arrangement == Arrangement::KanaJis =>
        {
            crate::japanese::kana_jis()
        }
        Page::Letters
            if japanese
                && request.arrangement == Arrangement::Gojuon
                && request.editor == EditorKind::Text =>
        {
            gojuon()
        }
        Page::Letters
            if request.locale.id.language.as_str() == "zh"
                && request.editor == EditorKind::Text =>
        {
            crate::chinese::rows(&request, request.arrangement.input_scheme())
                .unwrap_or_else(|| alphabet(&request))
        }
        Page::Letters
            if request.locale.id.language.as_str() == "ko"
                && request.editor == EditorKind::Text =>
        {
            crate::korean::rows(request.uppercase, alphabet(&request))
        }
        Page::Letters => crate::latin::alphabet_rows(&request, alphabet(&request)),
        Page::Symbols | Page::MoreSymbols => {
            crate::latin::symbol_rows(&request, symbols(&request.locale, actual_page))
        }
        Page::NumberPad => number_pad(&request.locale),
        Page::Numeric | Page::Phone => {
            let mut rows = numeric(actual_page == Page::Phone);
            if request.editor == EditorKind::DateTime {
                rows[1][3] = input("/");
                rows[3][0] = input(":");
                for key in rows.iter_mut().flatten() {
                    key.width = 2.5;
                    key.capsule = true;
                }
            }
            rows
        }
    };
    for key in rows.iter_mut().flatten() {
        if key.action == LayoutAction::Page(Page::Letters) {
            let label = match request.locale.id.language.as_str() {
                "he" => Some("אבג"),
                "ar" => Some("أبج"),
                "hi" => Some("अआ"),
                _ => None,
            };
            if let Some(label) = label {
                key.label = label.into();
            }
        }
        if request.locale.id.language.as_str() == "ar"
            && matches!(actual_page, Page::Symbols | Page::MoreSymbols)
        {
            let localized = match key.label.as_str() {
                "?" => Some("؟"),
                ";" => Some("؛"),
                "," => Some("،"),
                _ => None,
            };
            if let Some(text) = localized {
                let ascii = key.label.clone();
                key.label = text.into();
                key.description = text.into();
                key.action = LayoutAction::Input(Action::text(text));
                key.alternatives.push(Alternative {
                    label: ascii.clone(),
                    action: LayoutAction::Input(Action::text(ascii)),
                });
            }
        }
        if japanese
            && matches!(
                actual_page,
                Page::Symbols | Page::MoreSymbols | Page::NumberPad
            )
        {
            localize_japanese(key);
        }
        if japanese && key.action == LayoutAction::Input(Action::text("。")) {
            key.alternatives.clear();
            alternatives(key, "、？！…・「」");
        }
        if key.action == LayoutAction::Input(Action::Space)
            && key.width >= 2.
            && !(request.arrangement == Arrangement::Zhuyin
                && actual_page == Page::Letters
                && request.editor == EditorKind::Text)
        {
            key.label = match request.locale.id.language.as_str() {
                "ja" => "日本語",
                "zh" => "中文",
                "he" => "עברית",
                "ar" => "العربية",
                "hi" => "हिन्दी",
                _ => "English",
            }
            .into();
        }
    }
    Layout {
        id: format!(
            "{}/{:?}/{:?}/{:?}/{}",
            request.locale, request.arrangement, actual_page, request.editor, request.uppercase
        ),
        locale: request.locale,
        rows,
    }
}

fn alphabet(request: &LayoutRequest) -> Vec<Vec<LayoutKey>> {
    let dvorak = request.arrangement == Arrangement::Dvorak;
    let japanese =
        request.locale.id.language.as_str() == "ja" && request.editor != EditorKind::Password;
    let upper = request.uppercase;
    let mut first = letter_row(if dvorak { "',.pyfgcrl" } else { "qwertyuiop" }, upper);
    for (i, key) in first.iter_mut().enumerate() {
        key.hint = ((i + 1) % 10).to_string();
        key.alternatives.insert(
            0,
            Alternative {
                label: key.hint.clone(),
                action: LayoutAction::Input(Action::text(&key.hint)),
            },
        );
    }
    let mut second = letter_row(if dvorak { "aoeuidhtns" } else { "asdfghjkl" }, upper);
    if !dvorak {
        if !japanese {
            second.insert(0, spacer(0.5));
        }
        // English uses the half-width margin for an apostrophe.
        // Japanese keeps a full-width prolonged sound mark.
        let edge = match request.locale.id.language.as_str() {
            "ja" if japanese => input("ー"),
            "en" => input("'"),
            _ => spacer(0.5),
        };
        second.push(LayoutKey {
            width: if japanese { 1. } else { 0.5 },
            ..edge
        });
    }
    let mut third = vec![control("", LayoutAction::Shift, 1.5, "Shift")];
    third.extend(letter_row(
        if dvorak { "jkxbmwv" } else { "zxcvbnm" },
        upper,
    ));
    third.push(command("", Action::Delete, 1.5, "Delete"));
    let mut last = bottom(&request.locale, true);
    if dvorak {
        last[1] = input(if upper { "Q" } else { "q" });
        last[4] = input(if upper { "Z" } else { "z" });
    }
    if japanese {
        last[1] = LayoutKey {
            style: KeyStyle::Accent,
            ..input("、")
        };
        last[4] = input("。");
    } else if request.locale.id.language.as_str() == "zh" {
        last[1] = LayoutKey {
            style: KeyStyle::Accent,
            ..input("，")
        };
        last[4] = LayoutKey {
            style: KeyStyle::Accent,
            ..input("。")
        };
    }
    match request.editor {
        EditorKind::Email => last[1] = input("@"),
        EditorKind::Url => last[1] = input("/"),
        _ => {}
    }
    for key in &mut last {
        if matches!(&key.action,LayoutAction::Input(Action::Text {text,..}) if text=="," || text=="、")
        {
            key.alternatives = vec![
                Alternative {
                    label: "Emoji".into(),
                    action: LayoutAction::Emoji,
                },
                Alternative {
                    label: "Settings".into(),
                    action: LayoutAction::Settings,
                },
            ];
        }
    }
    vec![first, second, third, last]
}

fn symbols(locale: &Locale, which: Page) -> Vec<Vec<LayoutKey>> {
    let more = which == Page::MoreSymbols;
    let mut rows = vec![
        chars(if more {
            "~`|•√π÷×§∆"
        } else {
            "1234567890"
        }),
        chars(if more {
            "£¢€¥^°={}\\"
        } else {
            "@#$_&-+()/"
        }),
    ];
    let mut third = vec![page(
        if more { "?123" } else { "=\\<" },
        if more {
            Page::Symbols
        } else {
            Page::MoreSymbols
        },
        1.5,
    )];
    third.extend(chars(if more { "%©®™✓[]" } else { "*\"':;!?" }));
    third.push(command("", Action::Delete, 1.5, "Delete"));
    rows.push(third);
    rows.push(bottom(locale, false));
    if more {
        // Place angle brackets next to ABC and Enter on the second page.
        rows[3][1] = input("<");
        rows[3][1].style = KeyStyle::Accent;
        rows[3][4] = input(">");
        rows[3][4].style = KeyStyle::Accent;
    }
    for key in rows.iter_mut().flatten() {
        let choices = match key.label.as_str() {
            "$" => "¢£€¥₱",
            "%" => "‰",
            "-" => "_–—·",
            "+" => "±",
            "*" => "†‡★",
            "\"" => "“”„«»",
            "'" => "‘’‚‹›",
            "!" => "¡",
            "?" => "¿",
            "(" => "[{<",
            ")" => "]}>",
            "•" => "♪♥♠♦♣",
            "π" => "Π",
            "§" => "¶",
            "¶" => "§",
            "<" => "≤‹«⟨",
            ">" => "≥›»⟩",
            "^" => "↑↓←→",
            "°" => "′″",
            "=" => "≠≈∞",
            "1" => "¹½⅓¼⅛",
            "2" => "²⅔",
            "3" => "³¾⅜",
            "4" => "⁴",
            "5" => "⁵⅝",
            "6" => "⁶",
            "7" => "⁷⅞",
            "8" => "⁸",
            "9" => "⁹",
            "0" => "⁰∅",
            _ => "",
        };
        alternatives(key, choices);
    }
    rows
}

fn number_pad(locale: &Locale) -> Vec<Vec<LayoutKey>> {
    let mut rows = vec![];
    for (digits, left, right) in [
        ("123", "+", command("", Action::Delete, 2., "Delete")),
        ("456", "-", input(".")),
        ("789", "*", command("", Action::Space, 2., "Space")),
    ] {
        let mut row = vec![input(left)];
        row.extend(chars(digits));
        row.push(right);
        for key in &mut row {
            key.width = 2.;
        }
        rows.push(row);
    }
    rows.push(vec![
        page("?123", Page::Symbols, 2.),
        LayoutKey {
            width: 2.,
            ..input("/")
        },
        LayoutKey {
            width: 2.,
            ..input("0")
        },
        page(
            if locale.id.language.as_str() == "ja" {
                "あいう"
            } else {
                "ABC"
            },
            Page::Letters,
            2.,
        ),
        command("", Action::Enter, 2., "Enter"),
    ]);
    rows
}
fn numeric(phone: bool) -> Vec<Vec<LayoutKey>> {
    let mut minus = input("-");
    minus.style = KeyStyle::Function;
    let space = LayoutKey {
        style: KeyStyle::Accent,
        ..command("", Action::Space, 2.5, "Space")
    };
    let mut rows = vec![
        vec![input("1"), input("2"), input("3"), minus],
        vec![input("4"), input("5"), input("6"), space],
        vec![
            input("7"),
            input("8"),
            input("9"),
            command("", Action::Delete, 2.5, "Delete"),
        ],
        vec![
            input(","),
            input("0"),
            input("."),
            command("", Action::Enter, 2.5, "Enter"),
        ],
    ];
    if phone {
        for key in rows.iter_mut().flatten() {
            key.hint = match key.label.as_str() {
                "2" => "ABC",
                "3" => "DEF",
                "4" => "GHI",
                "5" => "JKL",
                "6" => "MNO",
                "7" => "PQRS",
                "8" => "TUV",
                "9" => "WXYZ",
                "0" => "+",
                _ => "",
            }
            .into();
        }
        alternatives(&mut rows[3][1], "+");
        // Dedicated dialling characters; pause/wait remain available on long press.
        rows[3][0] = input("*");
        alternatives(&mut rows[3][0], ",;");
        rows[3][2] = input("#");
    }
    for key in rows.iter_mut().flatten() {
        key.width = 2.5;
        key.capsule = true;
    }
    rows
}
fn localize_japanese(key: &mut LayoutKey) {
    fn japanese(text: &str) -> String {
        match text {
            "$" => "¥".into(),
            "," => "、".into(),
            "." => "。".into(),
            "\"" => "「".into(),
            "'" => "」".into(),
            _ => text
                .chars()
                .map(|c| {
                    if c.is_ascii_punctuation() {
                        char::from_u32(c as u32 + 0xfee0).unwrap()
                    } else {
                        c
                    }
                })
                .collect(),
        }
    }
    let LayoutAction::Input(Action::Text { text, .. }) = &key.action else {
        return;
    };
    let extra = match text.as_str() {
        "1" => "☆♪→",
        "2" => "¥$€",
        "3" => "％°＃",
        "4" => "○＊・",
        "5" => "＋×÷",
        "6" => "＜＝＞",
        "7" => "「」：",
        "8" => "〒々〆",
        "9" => "＾｜＼",
        "0" => "～…＠",
        _ => "",
    };
    key.label = japanese(text);
    key.description = key.label.clone();
    key.action = LayoutAction::Input(Action::text(&key.label));
    for choice in &mut key.alternatives {
        choice.label = japanese(&choice.label);
        choice.action = LayoutAction::Input(Action::text(&choice.label));
    }
    alternatives(key, extra);
    let mut seen = std::collections::HashSet::new();
    key.alternatives
        .retain(|a| a.label != key.label && seen.insert(a.label.clone()));
}
fn gojuon() -> Vec<Vec<LayoutKey>> {
    let mut rows = vec![];
    let kana = [
        "わらやまはなたさかあ",
        "をり みひにちしきい",
        "んるゆむふぬつすくう",
        "ーれ めへねてせけえ",
        " ろよもほのとそこお",
    ];
    for (index, letters) in kana.into_iter().enumerate() {
        // Keep the kana matrix at ten equal columns. Punctuation uses the
        // otherwise empty や-column cells, rather than stealing another full
        // column from every kana on compact screens.
        let left = match index {
            0 => command("", Action::Cancel, 1., "Cancel conversion"),
            1 => control("", LayoutAction::Emoji, 1., "Emoji"),
            2 => page("?123", Page::Symbols, 1.),
            3 => LayoutKey {
                row_span: 2,
                ..control("", LayoutAction::Language, 1., "Switch language")
            },
            _ => spacer(1.),
        };
        let mut row = vec![left];
        row.extend(chars(letters));
        if index == 1 {
            row[3] = input("、");
            alternatives(&mut row[3], "？！「」『』・");
        } else if index == 3 {
            row[3] = input("。");
            alternatives(&mut row[3], "？！…「」『』");
        } else if index == 4 {
            row[1] = crate::japanese::kana_modifier();
        }
        match index {
            0 => row.push(command("", Action::Delete, 1., "Delete")),
            1 => row.push(command("", Action::Space, 1., "Space")),
            2 => row.push(command("変換", Action::Convert, 1., "Convert Japanese")),
            3 => row.push(LayoutKey {
                row_span: 2,
                ..command("", Action::Enter, 1., "Enter")
            }),
            _ => row.push(spacer(1.)),
        }
        for key in &mut row {
            let choices = match key.label.as_str() {
                "あ" => "ぁ",
                "い" => "ぃ",
                "う" => "ぅゔ",
                "え" => "ぇ",
                "お" => "ぉ",
                "か" => "がゕ",
                "き" => "ぎ",
                "く" => "ぐ",
                "け" => "げゖ",
                "こ" => "ご",
                "さ" => "ざ",
                "し" => "じ",
                "す" => "ず",
                "せ" => "ぜ",
                "そ" => "ぞ",
                "た" => "だ",
                "ち" => "ぢ",
                "つ" => "っづ",
                "て" => "で",
                "と" => "ど",
                "は" => "ばぱ",
                "ひ" => "びぴ",
                "ふ" => "ぶぷ",
                "へ" => "べぺ",
                "ほ" => "ぼぽ",
                "や" => "ゃ",
                "ゆ" => "ゅ",
                "よ" => "ょ",
                "わ" => "ゎ",
                _ => "",
            };
            alternatives(key, choices);
        }
        rows.push(row);
    }
    rows
}

impl Layout {
    /// Keep the number row's fractions and superscripts in sync with Symbols.
    /// The top letter row retains accent alternatives, without duplicate digits.
    pub fn add_number_row(&mut self) {
        if let Some(first) = self.rows.first_mut() {
            for key in first {
                if key.hint.len() == 1 && key.hint.as_bytes()[0].is_ascii_digit() {
                    key.alternatives.retain(|alt| alt.label != key.hint);
                    key.hint.clear();
                }
            }
        }
        let digits = symbols(&self.locale, Page::Symbols).remove(0);
        self.rows.insert(0, digits);
        self.id.push_str("/digits");
    }

    /// Apply optional compact controls after locale-specific substitutions.
    /// Never remove an address key, a letter, or a dedicated script control.
    pub fn customize_footer(&mut self, utility: Option<LayoutAction>, comma: bool, period: bool) {
        let Some(row) = self.rows.last_mut() else {
            return;
        };
        let has_globe = row.iter().any(|key| key.action == LayoutAction::Language);
        if !row
            .iter()
            .any(|key| key.action == LayoutAction::Input(Action::Space))
        {
            return;
        }
        let mut reclaimed = 0.;
        row.retain_mut(|key| {
            let remove = match &key.action {
                LayoutAction::Emoji => match utility {
                    Some(LayoutAction::Language) if !has_globe => {
                        *key = control("", LayoutAction::Language, key.width, "Next language");
                        false
                    }
                    Some(LayoutAction::Emoji) => false,
                    _ => true,
                },
                LayoutAction::Input(Action::Text { text, .. }) => {
                    (!comma && matches!(text.as_str(), "," | "、" | "，" | "،"))
                        || (!period && matches!(text.as_str(), "." | "。" | "।"))
                }
                _ => false,
            };
            if remove {
                reclaimed += key.width;
            }
            !remove
        });
        if let Some(key) = row
            .iter_mut()
            .find(|key| key.action == LayoutAction::Input(Action::Space))
        {
            key.width += reclaimed;
        }
    }
}
