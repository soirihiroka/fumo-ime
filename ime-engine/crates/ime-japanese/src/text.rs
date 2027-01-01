use ime_core::JapaneseMode;
use std::collections::HashMap;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomajiResult {
    pub converted: String,
    pub pending: String,
}
struct RomajiRule {
    committed: String,
    carry: String,
}
struct RomajiTable {
    entries: HashMap<String, RomajiRule>,
    prefixes: std::collections::HashSet<String>,
    max_len: usize,
}
impl RomajiTable {
    fn new(entries: impl IntoIterator<Item = (String, RomajiRule)>) -> Self {
        let entries: HashMap<_, _> = entries.into_iter().collect();
        let mut prefixes = std::collections::HashSet::new();
        for key in entries.keys() {
            for (offset, _) in key.char_indices().skip(1) {
                prefixes.insert(key[..offset].to_owned());
            }
        }
        let max_len = entries.keys().map(String::len).max().unwrap_or(0);
        Self {
            entries,
            prefixes,
            max_len,
        }
    }
}
fn table() -> &'static RomajiTable {
    static T: OnceLock<RomajiTable> = OnceLock::new();
    T.get_or_init(|| {
        let entries: Vec<(String, String)> =
            rmp_serde::from_slice(include_bytes!("../../../data/openwnn-romaji.msgpack"))
                .expect("bundled romaji mapping");
        RomajiTable::new(entries.into_iter().map(|(key, value)| {
            let at = value
                .find(|ch: char| ch.is_ascii_lowercase())
                .unwrap_or(value.len());
            (
                key,
                RomajiRule {
                    committed: value[..at].to_owned(),
                    carry: value[at..].to_owned(),
                },
            )
        }))
    })
}
fn godan_table() -> &'static RomajiTable {
    static T: OnceLock<RomajiTable> = OnceLock::new();
    T.get_or_init(|| {
        RomajiTable::new(
            include_str!("../data/godan-hiragana.tsv")
                .lines()
                .filter_map(|line| {
                    if line.starts_with('#') || line.is_empty() {
                        return None;
                    }
                    let mut values = line.split('\t');
                    let key = values.next()?;
                    let committed = values.next()?;
                    let pending = values.next().unwrap_or("");
                    let (committed, carry) = if pending.chars().any(|c| c.is_ascii_lowercase()) {
                        (committed.to_owned(), pending.to_owned())
                    } else {
                        (committed.to_owned() + pending, String::new())
                    };
                    Some((key.to_owned(), RomajiRule { committed, carry }))
                }),
        )
    })
}
pub fn convert_romaji(input: &str, flush: bool) -> RomajiResult {
    convert_with_table(input, flush, table())
}
/// Mozc's Godan preedit rules include vowel flick shortcuts, for example
/// `k<` → かん and `k$` → かっ. The original data and BSD notice are bundled.
pub fn convert_godan(input: &str, flush: bool) -> RomajiResult {
    convert_with_table(input, flush, godan_table())
}
fn convert_with_table(input: &str, flush: bool, t: &RomajiTable) -> RomajiResult {
    let mut remaining = input.to_ascii_lowercase();
    let mut output = String::new();
    while !remaining.is_empty() {
        if remaining == "n" {
            break;
        }
        // A pending prefix is a hash lookup; scanning the whole romaji table on
        // each character was unnecessary work on the input engine thread.
        if !flush && t.prefixes.contains(&remaining) {
            break;
        }
        let matched = (1..=t.max_len.min(remaining.len())).rev().find_map(|n| {
            remaining
                .get(..n)
                .and_then(|k| t.entries.get(k).map(|v| (n, v)))
        });
        if let Some((n, v)) = matched {
            output.push_str(&v.committed);
            if v.carry.is_empty() {
                remaining.drain(..n);
            } else {
                remaining = format!("{}{}", v.carry, &remaining[n..]);
            }
            continue;
        }
        let mut chars = remaining.chars();
        let first = chars.next().unwrap();
        let second = chars.next();
        if first.is_ascii_alphabetic()
            && first != 'n'
            && !"aeiou".contains(first)
            && second == Some(first)
        {
            output.push('っ');
            remaining.drain(..first.len_utf8());
        } else if first == 'n' && second.is_some_and(|x| !"aeiouy".contains(x)) {
            output.push('ん');
            remaining.drain(..first.len_utf8());
        } else {
            output.push(first);
            remaining.drain(..first.len_utf8());
        }
    }
    if flush && remaining == "n" {
        output.push('ん');
        remaining.clear();
    }
    RomajiResult {
        converted: output,
        pending: remaining,
    }
}
pub fn transform_japanese(text: &str, mode: JapaneseMode) -> String {
    match mode {
        JapaneseMode::Hiragana => text.into(),
        JapaneseMode::Katakana => text
            .chars()
            .map(|c| {
                if ('ぁ'..='ゖ').contains(&c) {
                    char::from_u32(c as u32 + 0x60).unwrap()
                } else {
                    c
                }
            })
            .collect(),
        JapaneseMode::HalfKatakana => half(&transform_japanese(text, JapaneseMode::Katakana)),
        JapaneseMode::FullLatin | JapaneseMode::FullNumber => text
            .chars()
            .map(|c| match c {
                ' ' => '　',
                '!'..='~' => char::from_u32(c as u32 + 0xfee0).unwrap(),
                _ => c,
            })
            .collect(),
        JapaneseMode::Latin | JapaneseMode::Number => text.into(),
    }
}
pub(crate) fn kana_mark(ch: char) -> Option<char> {
    match ch {
        '゛' | 'ﾞ' | '\u{3099}' => Some('\u{3099}'),
        '゜' | 'ﾟ' | '\u{309a}' => Some('\u{309a}'),
        _ => None,
    }
}
pub fn to_hiragana(text: &str) -> String {
    const FULL: &str = "。、「」・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン゛゜";
    const HALF: &str = "｡､｢｣･ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝﾞﾟ";
    text.nfd()
        .map(|ch| {
            let ch = HALF
                .chars()
                .position(|candidate| candidate == ch)
                .and_then(|i| FULL.chars().nth(i))
                .unwrap_or(ch);
            match ch {
                'ァ'..='ヶ' => char::from_u32(ch as u32 - 0x60).unwrap(),
                'ヷ' => 'わ',
                'ヸ' => 'ゐ',
                'ヹ' => 'ゑ',
                'ヺ' => 'を',
                _ => kana_mark(ch).unwrap_or(ch),
            }
        })
        .nfc()
        .collect()
}
fn half(text: &str) -> String {
    const F: &str = "。、「」・ヲァィゥェォャュョッーアイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワン゛゜";
    const H: &str = "｡､｢｣･ｦｧｨｩｪｫｬｭｮｯｰｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜﾝﾞﾟ";
    text.nfd()
        .map(|p| match p {
            '\u{3099}' => 'ﾞ',
            '\u{309a}' => 'ﾟ',
            _ => F
                .chars()
                .position(|x| x == p)
                .and_then(|i| H.chars().nth(i))
                .unwrap_or(p),
        })
        .collect()
}
pub(crate) fn cycle(k: &str) -> Vec<&'static str> {
    match k {
        "あ" => vec!["あ", "い", "う", "え", "お", "ぁ", "ぃ", "ぅ", "ぇ", "ぉ"],
        "か" => vec!["か", "き", "く", "け", "こ"],
        "さ" => vec!["さ", "し", "す", "せ", "そ"],
        "た" => vec!["た", "ち", "つ", "て", "と", "っ"],
        "な" => vec!["な", "に", "ぬ", "ね", "の"],
        "は" => vec!["は", "ひ", "ふ", "へ", "ほ"],
        "ま" => vec!["ま", "み", "む", "め", "も"],
        "や" => vec!["や", "ゆ", "よ", "ゃ", "ゅ", "ょ"],
        "ら" => vec!["ら", "り", "る", "れ", "ろ"],
        "わ" => vec!["わ", "を", "ん", "ゎ", "ー"],
        "、" => vec!["、", "。", "？", "！", "・", "　"],
        _ => Vec::new(),
    }
}
pub(crate) fn toggle(v: &str) -> Option<&'static str> {
    Some(match v {
        "あ" => "ぁ",
        "ぁ" => "あ",
        "い" => "ぃ",
        "ぃ" => "い",
        "う" => "ぅ",
        "ぅ" => "ゔ",
        "ゔ" => "う",
        "え" => "ぇ",
        "ぇ" => "え",
        "お" => "ぉ",
        "ぉ" => "お",
        "か" => "が",
        "が" => "か",
        "き" => "ぎ",
        "ぎ" => "き",
        "く" => "ぐ",
        "ぐ" => "く",
        "け" => "げ",
        "げ" => "け",
        "こ" => "ご",
        "ご" => "こ",
        "さ" => "ざ",
        "ざ" => "さ",
        "し" => "じ",
        "じ" => "し",
        "す" => "ず",
        "ず" => "す",
        "せ" => "ぜ",
        "ぜ" => "せ",
        "そ" => "ぞ",
        "ぞ" => "そ",
        "た" => "だ",
        "だ" => "た",
        "ち" => "ぢ",
        "ぢ" => "ち",
        "つ" => "っ",
        "っ" => "づ",
        "づ" => "つ",
        "て" => "で",
        "で" => "て",
        "と" => "ど",
        "ど" => "と",
        "は" => "ば",
        "ば" => "ぱ",
        "ぱ" => "は",
        "ひ" => "び",
        "び" => "ぴ",
        "ぴ" => "ひ",
        "ふ" => "ぶ",
        "ぶ" => "ぷ",
        "ぷ" => "ふ",
        "へ" => "べ",
        "べ" => "ぺ",
        "ぺ" => "へ",
        "ほ" => "ぼ",
        "ぼ" => "ぽ",
        "ぽ" => "ほ",
        "や" => "ゃ",
        "ゃ" => "や",
        "ゆ" => "ゅ",
        "ゅ" => "ゆ",
        "よ" => "ょ",
        "ょ" => "よ",
        "ゕ" => "か",
        "ゖ" => "け",
        "わ" => "ゎ",
        "ゎ" => "わ",
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn romaji() {
        assert_eq!("きょう", convert_romaji("kyou", true).converted);
        assert_eq!("がっこう", convert_romaji("gakkou", true).converted);
        assert_eq!(
            RomajiResult {
                converted: "か".into(),
                pending: "n".into()
            },
            convert_romaji("kan", false)
        );
        assert_eq!("かん", convert_romaji("kan", true).converted);
        assert_eq!(
            RomajiResult {
                converted: "っ".into(),
                pending: "k".into()
            },
            convert_romaji("kk", false)
        );
    }
    #[test]
    fn scripts() {
        assert_eq!(
            "アイウ",
            transform_japanese("あいう", JapaneseMode::Katakana)
        );
        assert_eq!(
            "ｶﾞﾊﾟｳﾞ",
            transform_japanese("がぱゔ", JapaneseMode::HalfKatakana)
        );
        assert_eq!("Ａ１", transform_japanese("A1", JapaneseMode::FullLatin));
        assert_eq!("がぱゔ", to_hiragana("ガパヴ"));
    }
}
