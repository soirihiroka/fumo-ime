//! Native Chinese key topologies. Scheme IDs are shared with the decoder through
//! the profile request, while Skia and interaction use these same native cells.
use crate::*;
use ime_core::Action;
/// Native layout typography tokens. A compact ortholinear phonetic cell has
/// the measured smaller Bopomofo face; Latin hints and other scripts retain
/// the ordinary keyboard typography. No decoder words/candidates are involved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyTypography {
    Standard,
    CompactZhuyinPhonetic,
    CompactZhuyinTone,
    CompactZhuyinBottomPhonetic,
}
impl KeyTypography {
    pub fn size_sp(self) -> Option<f32> {
        match self {
            Self::Standard => None,
            Self::CompactZhuyinPhonetic | Self::CompactZhuyinTone => Some(17.25),
            Self::CompactZhuyinBottomPhonetic => Some(20.),
        }
    }
    /// Offset the ink center of Bopomofo letters in em units. Tone accents
    /// keep their normal baseline so they sit above the body glyphs.
    pub fn optical_center_em(self) -> Option<f32> {
        match self {
            Self::CompactZhuyinPhonetic | Self::CompactZhuyinBottomPhonetic => Some(-0.04),
            Self::Standard | Self::CompactZhuyinTone => None,
        }
    }
}
pub fn key_typography(key: &LayoutKey, compact_zhuyin: bool, control_row: bool) -> KeyTypography {
    if compact_zhuyin && let LayoutAction::Input(Action::Text { text, .. }) = &key.action {
        let mut chars = text.chars();
        if let Some(c) = chars.next()
            && chars.next().is_none()
            && key.label == *text
        {
            if ('ㄅ'..='ㄩ').contains(&c) {
                return if control_row {
                    KeyTypography::CompactZhuyinBottomPhonetic
                } else {
                    KeyTypography::CompactZhuyinPhonetic
                };
            }
            if matches!(c, 'ˊ' | 'ˇ' | 'ˋ' | '˙') {
                return KeyTypography::CompactZhuyinTone;
            }
        }
    }
    KeyTypography::Standard
}

fn text(label: &str, value: &str, width: f32) -> LayoutKey {
    LayoutKey {
        label: label.into(),
        description: label.into(),
        action: LayoutAction::Input(Action::text(value)),
        width,
        row_span: 1,
        capsule: false,
        style: KeyStyle::Character,
        hint: String::new(),
        alternatives: Vec::new(),
    }
}
fn control(label: &str, action: LayoutAction, width: f32, description: &str) -> LayoutKey {
    LayoutKey {
        label: label.into(),
        description: description.into(),
        action,
        style: KeyStyle::Function,
        ..text("", "", width)
    }
}
fn input_control(label: &str, action: Action, width: f32, description: &str) -> LayoutKey {
    control(label, LayoutAction::Input(action), width, description)
}
fn base_bottom() -> Vec<LayoutKey> {
    vec![
        control(
            "?123",
            LayoutAction::Page(Page::Symbols),
            1.5,
            "Numbers and symbols",
        ),
        text("，", "，", 1.),
        control("", LayoutAction::Language, 1., "Next language"),
        LayoutKey {
            label: "中文".into(),
            style: KeyStyle::Character,
            ..input_control("", Action::Space, 4., "Space")
        },
        text("。", "。", 1.),
        LayoutKey {
            capsule: true,
            ..input_control("", Action::Enter, 1.5, "Enter")
        },
    ]
}
/// None means the ordinary alphabet/symbol resolver should handle this page.
pub fn rows(request: &LayoutRequest, scheme: &str) -> Option<Vec<Vec<LayoutKey>>> {
    if request.page != Page::Letters
        || matches!(
            request.editor,
            ime_core::EditorKind::Password
                | ime_core::EditorKind::Email
                | ime_core::EditorKind::Url
                | ime_core::EditorKind::Number
                | ime_core::EditorKind::Phone
                | ime_core::EditorKind::DateTime
        )
    {
        return None;
    }
    match scheme {
        "pinyin9" => Some(nine_key(
            ["ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ"],
            request
                .locale
                .id
                .script
                .as_ref()
                .is_some_and(|s| s.as_str() == "Hant")
                || request
                    .locale
                    .id
                    .region
                    .as_ref()
                    .is_some_and(|r| matches!(r.as_str(), "TW" | "HK" | "MO")),
        )),
        "zhuyin9" => Some(zhuyin_nine()),
        "zhuyin" => Some(zhuyin()),
        "cangjie" | "quick" => Some(cangjie()),
        "stroke" => Some(stroke()),
        "q9" => Some(q9()),
        // Shuangpin and Wubi keep their familiar alphabet topology and add their
        // scheme hints to real ASCII action codes.
        "shuangpin" => Some(alphabet_hints(
            "iu ei e uan ue un sh ch uo ie a iong ai en eng ang an ing iang ou ia ao zh in iao ian",
        )),
        "wubi" => Some(alphabet_hints(
            "金 人 月 白 禾 言 立 水 火 之 工 木 大 土 王 目 日 口 田 · 纟 又 女 子 已 山",
        )),
        _ => None,
    }
}
fn nine_key(groups: [&str; 8], traditional: bool) -> Vec<Vec<LayoutKey>> {
    let mut cells = groups.into_iter().enumerate().map(|(i, label)| {
        let number = (i + 2).to_string();
        let mut key = text(label, &number, 1.3333334);
        key.hint = number;
        key
    });
    vec![
        vec![
            control(
                "?123",
                LayoutAction::Page(Page::Symbols),
                1.,
                "Numbers and symbols",
            ),
            text("'", "'", 1.3333334),
            cells.next().unwrap(),
            cells.next().unwrap(),
            input_control("", Action::Delete, 1., "Delete"),
        ],
        vec![
            control("", LayoutAction::Language, 1., "Next language"),
            cells.next().unwrap(),
            cells.next().unwrap(),
            cells.next().unwrap(),
            control("", LayoutAction::Emoji, 1., "Emoji"),
        ],
        vec![
            text("，", "，", 1.),
            cells.next().unwrap(),
            cells.next().unwrap(),
            cells.next().unwrap(),
            input_control(
                if traditional { "選字" } else { "选字" },
                Action::Convert,
                1.,
                "Convert",
            ),
        ],
        vec![
            text("'", "'", 1.),
            text("。", "。", 1.),
            LayoutKey {
                style: KeyStyle::Character,
                ..input_control("中文", Action::Space, 3., "Space")
            },
            input_control("", Action::Enter, 1., "Enter"),
        ],
    ]
}
fn zhuyin_nine() -> Vec<Vec<LayoutKey>> {
    let groups = [
        "ㄅㄆㄇㄈ",
        "ㄉㄊㄋㄌ",
        "ㄍㄎㄏ",
        "ㄐㄑㄒ",
        "ㄓㄔㄕㄖ",
        "ㄗㄘㄙ",
        "ㄧㄨㄩ",
        "ㄚㄛㄜㄝㄞㄟ",
        "ㄠㄡㄢㄣㄤㄥㄦ",
    ];
    let mut rows = Vec::new();
    for row in 0..3 {
        let mut keys = vec![if row == 0 {
            control(
                "?123",
                LayoutAction::Page(Page::Symbols),
                1.,
                "Numbers and symbols",
            )
        } else if row == 1 {
            control("", LayoutAction::Language, 1., "Next language")
        } else {
            control("", LayoutAction::Emoji, 1., "Emoji")
        }];
        for column in 0..3 {
            let n = row * 3 + column;
            let mut key = text(groups[n], &(n + 1).to_string(), 1.3333334);
            key.hint = (n + 1).to_string();
            keys.push(key);
        }
        keys.push(if row == 0 {
            input_control("", Action::Delete, 1., "Delete")
        } else if row == 1 {
            text("'", "'", 1.)
        } else {
            input_control("選字", Action::Convert, 1., "Convert")
        });
        rows.push(keys);
    }
    rows.push(vec![
        text("，", "，", 1.),
        text("。", "。", 1.),
        LayoutKey {
            style: KeyStyle::Character,
            ..input_control("中文", Action::Space, 3., "Space")
        },
        input_control("", Action::Enter, 1., "Enter"),
    ]);
    rows
}
fn zhuyin() -> Vec<Vec<LayoutKey>> {
    // Ortholinear Taiwan Zhuyin: ten columns retain the standard phonetic
    // positions; the extra ㄦ key belongs beside Space, not in an eleventh
    // column which would shrink and displace all four symbol rows.
    let symbols = [
        "ㄅㄉˇˋㄓˊ˙ㄚㄞㄢ",
        "ㄆㄊㄍㄐㄔㄗㄧㄛㄟㄣ",
        "ㄇㄋㄎㄑㄕㄘㄨㄜㄠㄤ",
        "ㄈㄌㄏㄒㄖㄙㄩㄝㄡㄥ",
    ];
    let hints = ["1234567890", "qwertyuiop", "asdfghjkl：", "zxcvbnm…！？"];
    let mut rows = symbols
        .into_iter()
        .zip(hints)
        .map(|(symbols, hints)| {
            symbols
                .chars()
                .zip(hints.chars())
                .map(|(c, hint)| {
                    let mut key = text(&c.to_string(), &c.to_string(), 1.);
                    key.description = match c {
                        'ˊ' => "二聲 · Second tone".into(),
                        'ˇ' => "三聲 · Third tone".into(),
                        'ˋ' => "四聲 · Fourth tone".into(),
                        '˙' => "輕聲 · Neutral tone".into(),
                        _ => format!("注音 {c}"),
                    };
                    key.hint = hint.to_string();
                    // Latin labels are orientation hints, not alternate decoder input.
                    // Punctuation remains reachable without adding a symbol-row column.
                    if "：…！？".contains(hint) {
                        key.alternatives.push(Alternative {
                            label: hint.to_string(),
                            action: LayoutAction::Input(Action::text(hint.to_string())),
                        });
                    }
                    key
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let mut comma = text("，", "，", 1.);
    comma.hint = "。".into();
    comma.alternatives = ["。", "'"]
        .into_iter()
        .map(|value| Alternative {
            label: value.into(),
            action: LayoutAction::Input(Action::text(value)),
        })
        .collect();
    let mut er = text("ㄦ", "ㄦ", 1.);
    er.description = "注音 ㄦ".into();
    er.alternatives.push(Alternative {
        label: "選字".into(),
        action: LayoutAction::Input(Action::Convert),
    });
    rows.push(vec![
        control(
            "?123",
            LayoutAction::Page(Page::Symbols),
            1.5,
            "Numbers and symbols",
        ),
        comma,
        control("", LayoutAction::Language, 1., "Next language"),
        LayoutKey {
            style: KeyStyle::Character,
            ..input_control("注音", Action::Space, 3., "Space")
        },
        er,
        input_control("", Action::Delete, 1., "Delete"),
        LayoutKey {
            capsule: true,
            ..input_control("", Action::Enter, 1.5, "Enter")
        },
    ]);
    rows
}

fn cangjie() -> Vec<Vec<LayoutKey>> {
    let roots = "日月金木水火土竹戈十大中一弓人心手口尸廿山女田難卜重"
        .chars()
        .collect::<Vec<_>>();
    let mut rows = Vec::new();
    for letters in ["qwertyuiop", "asdfghjkl", "zxcvbnm"] {
        let mut row = letters
            .bytes()
            .map(|letter| {
                let label = roots[(letter - b'a') as usize].to_string();
                let mut key = text(&label, &(letter as char).to_string(), 1.);
                key.hint = (letter as char).to_string();
                key
            })
            .collect::<Vec<_>>();
        if rows.len() == 1 {
            row.push(text("'", "'", 1.));
        }
        if rows.len() == 2 {
            row.insert(
                0,
                input_control("重輸", Action::Cancel, 1.5, "Clear composition"),
            );
            row.push(input_control("", Action::Delete, 1.5, "Delete"));
        }
        rows.push(row);
    }
    rows.push(base_bottom());
    rows
}
fn alphabet_hints(hints: &str) -> Vec<Vec<LayoutKey>> {
    let hints = hints.split_whitespace().collect::<Vec<_>>();
    let mut index = 0;
    let mut rows = Vec::new();
    for letters in ["qwertyuiop", "asdfghjkl", "zxcvbnm"] {
        let mut row = letters
            .chars()
            .map(|letter| {
                let mut key = text(&letter.to_string(), &letter.to_string(), 1.);
                key.hint = hints.get(index).copied().unwrap_or("").into();
                index += 1;
                key
            })
            .collect::<Vec<_>>();
        if rows.len() == 1 {
            row.push(text("'", "'", 1.));
        }
        if rows.len() == 2 {
            row.insert(0, control("", LayoutAction::Shift, 1.5, "Shift"));
            row.push(input_control("", Action::Delete, 1.5, "Delete"));
        }
        rows.push(row);
    }
    rows.push(base_bottom());
    rows
}
fn stroke() -> Vec<Vec<LayoutKey>> {
    vec![
        vec![
            text("一", "1", 2.),
            text("丨", "2", 2.),
            text("丿", "3", 2.),
            input_control("", Action::Delete, 1.5, "Delete"),
        ],
        vec![
            text("丶", "4", 2.),
            text("乙", "5", 2.),
            text("'", "'", 2.),
            input_control("选字", Action::Convert, 1.5, "Convert"),
        ],
        base_bottom(),
    ]
}
fn q9() -> Vec<Vec<LayoutKey>> {
    let features = ["一", "丨", "丿", "丶", "乙", "口", "十", "乂", "冂"];
    let mut rows = Vec::new();
    for row in 0..3 {
        let mut keys = Vec::new();
        for column in 0..3 {
            let n = row * 3 + column;
            let mut key = text(features[n], &(n + 1).to_string(), 2.);
            key.hint = (n + 1).to_string();
            keys.push(key);
        }
        keys.push(if row == 0 {
            input_control("", Action::Delete, 1.5, "Delete")
        } else if row == 1 {
            input_control("重輸", Action::Cancel, 1.5, "Clear composition")
        } else {
            input_control("選字", Action::Convert, 1.5, "Convert")
        });
        rows.push(keys);
    }
    rows.push(base_bottom());
    rows
}
