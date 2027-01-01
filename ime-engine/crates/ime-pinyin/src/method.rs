//! Input alphabets are explicit decoder modes. Numeric phonetic keyboards query
//! indexed ambiguous codes; they do not synthesize arbitrary Latin key presses.
#[cfg(feature = "compile-dictionaries")]
use std::collections::HashMap;
#[cfg(feature = "compile-dictionaries")]
use std::sync::OnceLock;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChineseInputMethod {
    Pinyin,
    Pinyin9,
    Zhuyin,
    Zhuyin9,
    Shuangpin,
    Cangjie,
    Quick,
    Stroke,
    Wubi,
    Q9,
}
impl ChineseInputMethod {
    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id {
            "qwerty" | "pinyin" => Self::Pinyin,
            "pinyin9" => Self::Pinyin9,
            "zhuyin" => Self::Zhuyin,
            "zhuyin9" => Self::Zhuyin9,
            "shuangpin" => Self::Shuangpin,
            "cangjie" => Self::Cangjie,
            "quick" => Self::Quick,
            "stroke" => Self::Stroke,
            "wubi" => Self::Wubi,
            "q9" => Self::Q9,
            _ => return None,
        })
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Pinyin => "pinyin",
            Self::Pinyin9 => "pinyin9",
            Self::Zhuyin => "zhuyin",
            Self::Zhuyin9 => "zhuyin9",
            Self::Shuangpin => "shuangpin",
            Self::Cangjie => "cangjie",
            Self::Quick => "quick",
            Self::Stroke => "stroke",
            Self::Wubi => "wubi",
            Self::Q9 => "q9",
        }
    }
    pub fn accepts(self, ch: char) -> bool {
        match self {
            Self::Pinyin | Self::Shuangpin | Self::Cangjie | Self::Quick | Self::Wubi => {
                ch.is_ascii_alphabetic() || ch == '\''
            }
            Self::Pinyin9 => ('2'..='9').contains(&ch) || ch == '\'',
            Self::Zhuyin => is_bopomofo(ch) || is_tone(ch) || ch == '\'',
            Self::Zhuyin9 => ('1'..='9').contains(&ch) || ch == '\'',
            Self::Stroke => ('1'..='5').contains(&ch) || ch == '\'',
            Self::Q9 => ('1'..='9').contains(&ch) || ch == '\'',
        }
    }
}
pub(crate) fn is_bopomofo(ch: char) -> bool {
    ('ㄅ'..='ㄩ').contains(&ch)
}
pub(crate) fn is_tone(ch: char) -> bool {
    matches!(ch, 'ˊ' | 'ˇ' | 'ˋ' | '˙')
}
pub(crate) fn bopomofo_key(ch: char) -> Option<char> {
    const SYMBOLS: &str =
        "ㄅㄆㄇㄈㄉㄊㄋㄌㄍㄎㄏㄐㄑㄒㄓㄔㄕㄖㄗㄘㄙㄧㄨㄩㄚㄛㄜㄝㄞㄟㄠㄡㄢㄣㄤㄥㄦ";
    const KEYS: &str = "1qaz2wsxedcrfv5tgbyhnujm8ik,9ol.0p;/-";
    SYMBOLS
        .chars()
        .position(|c| c == ch)
        .and_then(|n| KEYS.chars().nth(n))
}
#[cfg(feature = "compile-dictionaries")]
pub(crate) fn bopomofo9_key(ch: char) -> Option<char> {
    [
        "ㄅㄆㄇㄈ",
        "ㄉㄊㄋㄌ",
        "ㄍㄎㄏ",
        "ㄐㄑㄒ",
        "ㄓㄔㄕㄖ",
        "ㄗㄘㄙ",
        "ㄧㄨㄩ",
        "ㄚㄛㄜㄝㄞㄟ",
        "ㄠㄡㄢㄣㄤㄥㄦ",
    ]
    .iter()
    .position(|s| s.contains(ch))
    .map(|i| char::from(b'1' + i as u8))
}
#[cfg(feature = "compile-dictionaries")]
pub(crate) fn pinyin9_key(ch: char) -> Option<char> {
    Some(match ch.to_ascii_lowercase() {
        'a'..='c' => '2',
        'd'..='f' => '3',
        'g'..='i' => '4',
        'j'..='l' => '5',
        'm'..='o' => '6',
        'p'..='s' => '7',
        't'..='v' => '8',
        'w'..='z' => '9',
        _ => return None,
    })
}
#[cfg(feature = "compile-dictionaries")]
pub(crate) fn bopomofo_pinyin(reading: &str) -> Option<String> {
    static SYLLABLES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let syllables = SYLLABLES.get_or_init(|| {
        rmp_serde::from_slice::<Vec<(String, String)>>(include_bytes!(
            "../../../data/bopomofo-pinyin.msgpack"
        ))
        .unwrap()
        .into_iter()
        .collect()
    });
    reading
        .split_whitespace()
        .map(|s| syllables.get(s).cloned())
        .collect::<Option<Vec<_>>>()
        .map(|v| v.join(" "))
}
#[cfg(feature = "compile-dictionaries")]
pub(crate) fn encode_reading(method: ChineseInputMethod, reading: &str) -> Option<String> {
    let syllables: Option<Vec<String>> = reading
        .split_whitespace()
        .map(|syllable| match method {
            ChineseInputMethod::Pinyin => Some(syllable.into()),
            ChineseInputMethod::Pinyin9 => syllable.chars().map(pinyin9_key).collect(),
            ChineseInputMethod::Zhuyin => syllable
                .chars()
                .filter(|c| !is_tone(*c))
                .map(bopomofo_key)
                .collect(),
            ChineseInputMethod::Zhuyin9 => syllable
                .chars()
                .filter(|c| !is_tone(*c))
                .map(bopomofo9_key)
                .collect(),
            ChineseInputMethod::Shuangpin => xiaohe_syllable(syllable),
            _ => Some(syllable.into()),
        })
        .collect();
    syllables.map(|v| v.join(" "))
}
pub(crate) struct Query {
    pub encoded: String,
    pub positions: Vec<usize>,
    pub tones: Vec<(usize, char)>,
}
impl Query {
    pub fn new(method: ChineseInputMethod, source: &str) -> Self {
        let mut encoded = String::new();
        let mut positions = vec![0];
        let mut tones = Vec::new();
        for (at, ch) in source.char_indices() {
            let end = at + ch.len_utf8();
            if method == ChineseInputMethod::Zhuyin && is_tone(ch) {
                tones.push((encoded.chars().filter(|c| *c != '\'').count(), ch));
                *positions.last_mut().unwrap() = end;
                continue;
            }
            let code = if method == ChineseInputMethod::Zhuyin {
                bopomofo_key(ch).unwrap_or(ch)
            } else {
                ch.to_ascii_lowercase()
            };
            if code.is_ascii() {
                encoded.push(code);
                positions.push(end);
            }
        }
        Self {
            encoded,
            positions,
            tones,
        }
    }
    pub fn accepts_segment(&self, start: usize, end: usize, reading: &str) -> bool {
        if self.tones.is_empty() {
            return true;
        }
        let mut position = start;
        let mut actual = Vec::new();
        for syllable in reading.split_whitespace() {
            let tone = syllable.chars().find(|c| is_tone(*c)).unwrap_or(' ');
            position += syllable.chars().filter(|c| is_bopomofo(*c)).count();
            actual.push((position, tone));
        }
        self.tones
            .iter()
            .filter(|(at, _)| *at > start && *at <= end)
            .all(|constraint| actual.contains(constraint))
    }
    pub fn accepts_tones(&self, reading: &str) -> bool {
        if self.tones.is_empty() {
            return true;
        }
        let mut position = 0;
        let mut actual = Vec::new();
        for syllable in reading.split_whitespace() {
            let tone = syllable.chars().find(|c| is_tone(*c)).unwrap_or(' ');
            position += syllable.chars().filter(|c| is_bopomofo(*c)).count();
            actual.push((position, tone));
        }
        self.tones
            .iter()
            .filter(|(at, _)| *at <= position)
            .all(|constraint| actual.contains(constraint))
    }
}
/// Public Xiaohe double-Pinyin table, expressed as a syllable transducer. The
/// two-key zero-initial spelling keeps a/o/e syllables unambiguous.
pub fn xiaohe_syllable(source: &str) -> Option<String> {
    let source = source.replace('ü', "v").replace("u:", "v");
    let s = source.as_str();
    if s.is_empty() || !s.is_ascii() {
        return None;
    }
    if matches!(s, "a" | "o" | "e") {
        return Some(s.repeat(2));
    }
    if matches!(s, "ai" | "an" | "ao" | "ei" | "en" | "er" | "ou") {
        return Some(s.into());
    }
    if s == "ang" {
        return Some("ah".into());
    }
    if s == "eng" {
        return Some("eg".into());
    }
    let (initial, finals) = if let Some(tail) = s.strip_prefix("zh") {
        ('v', tail)
    } else if let Some(tail) = s.strip_prefix("ch") {
        ('i', tail)
    } else if let Some(tail) = s.strip_prefix("sh") {
        ('u', tail)
    } else {
        (s.chars().next()?, &s[1..])
    };
    let final_key = match finals {
        "a" => 'a',
        "o" | "uo" => 'o',
        "e" => 'e',
        "i" => 'i',
        "u" => 'u',
        "v" | "ui" => 'v',
        "iu" => 'q',
        "ei" => 'w',
        "uan" => 'r',
        "ue" | "ve" => 't',
        "un" => 'y',
        "ie" => 'p',
        "ong" | "iong" => 's',
        "ai" => 'd',
        "en" => 'f',
        "eng" => 'g',
        "ang" => 'h',
        "an" => 'j',
        "ing" | "uai" => 'k',
        "iang" | "uang" => 'l',
        "ou" => 'z',
        "ia" | "ua" => 'x',
        "ao" => 'c',
        "in" => 'b',
        "iao" => 'n',
        "ian" => 'm',
        _ => return None,
    };
    Some(format!("{initial}{final_key}"))
}
