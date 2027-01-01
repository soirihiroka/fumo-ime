//! Native Japanese key topology and directional input. Layout facts are based on
//! the standard 12-key kana/JIS arrangements and Google's BSD-licensed Mozc Godan
//! mapping. Source identities are in ime-japanese/data/sources.json.
use crate::{Alternative, KeyStyle, LayoutAction, LayoutKey, Page};
use ime_core::{Action, JapaneseMode};

fn key(label: &str, action: LayoutAction, width: f32, description: &str) -> LayoutKey {
    LayoutKey {
        label: label.into(),
        action,
        width,
        row_span: 1,
        capsule: false,
        style: KeyStyle::Character,
        hint: String::new(),
        description: description.into(),
        alternatives: Vec::new(),
    }
}
fn text(label: &str) -> LayoutKey {
    key(label, LayoutAction::Input(Action::text(label)), 1., label)
}
fn function(label: &str, action: LayoutAction, description: &str) -> LayoutKey {
    LayoutKey {
        style: KeyStyle::Function,
        ..key(label, action, 1., description)
    }
}
pub(crate) fn kana_modifier() -> LayoutKey {
    let mut cell = function(
        "小",
        input_action(Action::ToggleKana),
        "Small or voiced kana",
    );
    cell.hint = "゛゜".into();
    cell
}
fn input_action(action: Action) -> LayoutAction {
    LayoutAction::Input(action)
}
fn kana_group(kana: &str) -> LayoutKey {
    let mut key = key(
        kana,
        input_action(Action::KanaKey { kana: kana.into() }),
        1.,
        &format!("Kana {kana}"),
    );
    if let Some(choices) = japanese_flick_choices(&key) {
        key.alternatives = choices
            .into_iter()
            .skip(1)
            .filter(|choice| !choice.label.is_empty())
            .collect();
    }
    key
}
/// Standard 12-key: center taps cycle their kana row, flicks select exact kana.
/// Cursor-right confirms the current cycle, allowing e.g. あ→confirm→あ.
pub fn kana12() -> Vec<Vec<LayoutKey>> {
    vec![
        vec![
            function("", input_action(Action::ReverseCycle), "Previous kana"),
            kana_group("あ"),
            kana_group("か"),
            kana_group("さ"),
            function("", input_action(Action::Delete), "Delete"),
        ],
        vec![
            function(
                "",
                input_action(Action::MoveCursor { delta: -1 }),
                "Move cursor left",
            ),
            kana_group("た"),
            kana_group("な"),
            kana_group("は"),
            function(
                "",
                input_action(Action::MoveCursor { delta: 1 }),
                "Confirm kana or move cursor right",
            ),
        ],
        vec![
            function(
                "?123",
                LayoutAction::Page(Page::Symbols),
                "Numbers and symbols",
            ),
            kana_group("ま"),
            kana_group("や"),
            kana_group("ら"),
            function("", input_action(Action::Space), "Space"),
        ],
        vec![
            function("", LayoutAction::Language, "Next language"),
            kana_modifier(),
            kana_group("わ"),
            kana_group("、"),
            LayoutKey {
                capsule: true,
                ..function("", input_action(Action::Enter), "Enter")
            },
        ],
    ]
}

/// Five vowels × three consonant columns, plus the surrounding controls.
pub fn godan() -> Vec<Vec<LayoutKey>> {
    let centers = [
        ['a', 'k', 'h'],
        ['i', 's', 'm'],
        ['u', 't', 'y'],
        ['e', 'n', 'r'],
        ['o', '*', 'w'],
    ];
    centers
        .into_iter()
        .enumerate()
        .map(|(row, letters)| {
            let mut cells = vec![match row {
                0 => function("", input_action(Action::Cancel), "Cancel conversion"),
                1 => function(
                    "",
                    input_action(Action::MoveCursor { delta: -1 }),
                    "Move cursor left",
                ),
                2 => function(
                    "?123",
                    LayoutAction::Page(Page::Symbols),
                    "Numbers and symbols",
                ),
                3 => function("", LayoutAction::Emoji, "Emoji"),
                _ => function("", LayoutAction::Language, "Next language"),
            }];
            for letter in letters {
                let mut cell = key(
                    &letter.to_ascii_uppercase().to_string(),
                    input_action(Action::text(letter.to_string())),
                    1.,
                    &format!("Godan {letter}"),
                );
                if letter == '*' {
                    cell.label = "小".into();
                    cell.description = "Godan kana modifier (small or voiced)".into();
                    cell.action = input_action(Action::ToggleKana);
                }
                if let Some(choices) = japanese_flick_choices(&cell) {
                    cell.alternatives = choices
                        .into_iter()
                        .skip(1)
                        .filter(|c| !c.label.is_empty())
                        .collect();
                }
                if letter == '*' {
                    cell.hint = "゛゜".into();
                }
                cells.push(cell);
            }
            cells.push(match row {
                0 => function("", input_action(Action::Delete), "Delete"),
                1 => function(
                    "",
                    input_action(Action::MoveCursor { delta: 1 }),
                    "Move cursor right",
                ),
                2 => function("変換", input_action(Action::Convert), "Convert Japanese"),
                3 => function("", input_action(Action::Space), "Space"),
                _ => LayoutKey {
                    capsule: true,
                    ..function("", input_action(Action::Enter), "Enter")
                },
            });
            cells
        })
        .collect()
}

/// Direct kana at their JIS physical keyboard positions. Dakuten and handakuten
/// are separate composing marks; the Japanese engine combines them with kana.
pub fn kana_jis() -> Vec<Vec<LayoutKey>> {
    let mut rows = vec![
        "ぬふあうえおやゆよわほへー"
            .chars()
            .map(|c| text(&c.to_string()))
            .collect::<Vec<_>>(),
        "たていすかんなにらせ゛゜"
            .chars()
            .map(|c| text(&c.to_string()))
            .collect(),
        "ちとしはきくまのりれけむ"
            .chars()
            .map(|c| text(&c.to_string()))
            .collect(),
        "つさそひこみもねるめろ"
            .chars()
            .map(|c| text(&c.to_string()))
            .collect(),
    ];
    rows[0].push(function("", input_action(Action::Delete), "Delete"));
    rows[3].insert(0, kana_modifier());
    rows[3].push(LayoutKey {
        capsule: true,
        ..function("", input_action(Action::Enter), "Enter")
    });
    let mut space = function("日本語", input_action(Action::Space), "Space");
    space.width = 5.;
    space.style = KeyStyle::Character;
    rows.push(vec![
        function(
            "?123",
            LayoutAction::Page(Page::Symbols),
            "Numbers and symbols",
        ),
        function("", LayoutAction::Emoji, "Emoji"),
        function("", LayoutAction::Language, "Next language"),
        text("、"),
        space,
        text("。"),
        function("変換", input_action(Action::Convert), "Convert Japanese"),
        function(
            "",
            input_action(Action::MoveCursor { delta: -1 }),
            "Move cursor left",
        ),
        function(
            "",
            input_action(Action::MoveCursor { delta: 1 }),
            "Move cursor right",
        ),
    ]);
    for cell in rows.iter_mut().flatten() {
        let variants = match cell.label.as_str() {
            "あ" => "ぁ",
            "い" => "ぃ",
            "う" => "ぅゔ",
            "え" => "ぇ",
            "お" => "ぉ",
            "つ" => "っづ",
            "や" => "ゃ",
            "ゆ" => "ゅ",
            "よ" => "ょ",
            "わ" => "をゎ",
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
            "て" => "で",
            "と" => "ど",
            "は" => "ばぱ",
            "ひ" => "びぴ",
            "ふ" => "ぶぷ",
            "へ" => "べぺ",
            "ほ" => "ぼぽ",
            "゛" => "「",
            "゜" => "」",
            "め" => "・",
            "ー" => "〜…",
            _ => "",
        };
        cell.alternatives
            .extend(variants.chars().map(|ch| Alternative {
                label: ch.to_string(),
                action: input_action(Action::text(ch.to_string())),
            }));
    }
    rows
}

/// [center, left, up, right, down], independent of pixel density or Taffy sizes.
/// Empty labels denote unused directions and keep their center action.
pub fn japanese_flick_choices(key: &LayoutKey) -> Option<[Alternative; 5]> {
    let (labels, values): ([&str; 5], [&str; 5]) =
        if let LayoutAction::Input(Action::KanaKey { kana }) = &key.action {
            let choices = match kana.as_str() {
                "あ" => ["あ", "い", "う", "え", "お"],
                "か" => ["か", "き", "く", "け", "こ"],
                "さ" => ["さ", "し", "す", "せ", "そ"],
                "た" => ["た", "ち", "つ", "て", "と"],
                "な" => ["な", "に", "ぬ", "ね", "の"],
                "は" => ["は", "ひ", "ふ", "へ", "ほ"],
                "ま" => ["ま", "み", "む", "め", "も"],
                "や" => ["や", "（", "ゆ", "）", "よ"],
                "ら" => ["ら", "り", "る", "れ", "ろ"],
                "わ" => ["わ", "を", "ん", "ー", "〜"],
                "、" => ["、", "。", "？", "！", "…"],
                _ => return None,
            };
            (choices, choices)
        } else if let Some(center) = key.description.strip_prefix("Godan ") {
            match center {
                "a" => (["A", "あっ", "あん", "ゃ", "1"], ["a", "$", "<", "#", "1"]),
                "k" => (["K", "", "Q", "G", "2"], ["k", "", "q", "g", "2"]),
                "h" => (["H", "P", "F", "B", "3"], ["h", "p", "f", "b", "3"]),
                "i" => (["I", "いっ", "いん", "ぃ", "4"], ["i", "%", ">", "+", "4"]),
                "s" => (["S", "", "J", "Z", "5"], ["s", "", "j", "z", "5"]),
                "m" => (["M", "/", "L", "ー", "6"], ["m", "/", "l", "-", "6"]),
                "u" => (["U", "うっ", "うん", "ゅ", "7"], ["u", "&", "{", "^", "7"]),
                "t" => (["T", "", "C", "D", "8"], ["t", "", "c", "d", "8"]),
                "y" => (["Y", "（", "X", "）", "9"], ["y", "(", "x", ")", "9"]),
                "e" => (["E", "えっ", "えん", "ぇ", ""], ["e", "=", "}", "_", ""]),
                "n" => (["N", "：", "ん", "・", "0"], ["n", ":", "\\", ";", "0"]),
                "r" => (["R", "。", "？", "！", "、"], ["r", ".", "?", "!", ","]),
                "o" => (["O", "おっ", "おん", "ょ", ""], ["o", "@", "~", "|", ""]),
                "*" | "kana modifier (small or voiced)" => {
                    (["小", "’", "`", "\"", ""], ["*", "'", "`", "\"", ""])
                }
                "w" => (["W", "「", "V", "」", ""], ["w", "[", "v", "]", ""]),
                _ => return None,
            }
        } else {
            return None;
        };
    Some(std::array::from_fn(|index| Alternative {
        label: labels[index].into(),
        action: if index == 0 || values[index].is_empty() {
            key.action.clone()
        } else {
            input_action(Action::text(values[index]))
        },
    }))
}
pub fn japanese_flick_action(
    key: &LayoutKey,
    dx: f32,
    dy: f32,
    threshold: f32,
) -> Option<LayoutAction> {
    let choices = japanese_flick_choices(key)?;
    let index = if !dx.is_finite() || !dy.is_finite() || dx.hypot(dy) < threshold.max(0.) {
        0
    } else if dx.abs() > dy.abs() {
        if dx < 0. { 1 } else { 3 }
    } else if dy < 0. {
        2
    } else {
        4
    };
    Some(choices[index].action.clone())
}

/// Optional output-script choices that a native language/mode menu can expose.
pub fn japanese_modes() -> [Alternative; 7] {
    [
        ("ひらがな", JapaneseMode::Hiragana),
        ("カタカナ", JapaneseMode::Katakana),
        ("半角ｶﾅ", JapaneseMode::HalfKatakana),
        ("ABC", JapaneseMode::Latin),
        ("ＡＢＣ", JapaneseMode::FullLatin),
        ("123", JapaneseMode::Number),
        ("１２３", JapaneseMode::FullNumber),
    ]
    .map(|(label, mode)| Alternative {
        label: label.into(),
        action: input_action(Action::SetJapaneseMode { mode }),
    })
}
