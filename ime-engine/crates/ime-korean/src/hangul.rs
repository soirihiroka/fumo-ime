//! Modern Hangul composition from Unicode's algorithmic L/V/T syllable mapping.
//! Dubeolsik is a physical-key transducer, independent of any Latin vocabulary.
const LEADS: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];
const VOWELS: [char; 21] = [
    'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ', 'ㅞ',
    'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
];
const TAILS: [char; 28] = [
    '\0', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ', 'ㅀ',
    'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
];
fn index<const N: usize>(a: &[char; N], c: char) -> Option<u8> {
    a.iter().position(|x| *x == c).map(|i| i as u8)
}
fn compatibility(c: char) -> char {
    match c as u32 {
        0x1100..=0x1112 => LEADS[(c as u32 - 0x1100) as usize],
        0x1161..=0x1175 => VOWELS[(c as u32 - 0x1161) as usize],
        0x11a8..=0x11c2 => TAILS[(c as u32 - 0x11a7) as usize],
        _ => c,
    }
}
fn compound_vowel(a: u8, b: u8) -> Option<u8> {
    Some(match (a, b) {
        (8, 0) => 9,
        (8, 1) | (9, 20) => 10,
        (8, 20) => 11,
        (13, 4) => 14,
        (13, 5) | (14, 20) => 15,
        (13, 20) => 16,
        (18, 20) => 19,
        _ => return None,
    })
}
fn compound_tail(a: u8, b: u8) -> Option<u8> {
    Some(match (a, b) {
        (1, 19) => 3,
        (4, 22) => 5,
        (4, 27) => 6,
        (8, 1) => 9,
        (8, 16) => 10,
        (8, 17) => 11,
        (8, 19) => 12,
        (8, 25) => 13,
        (8, 26) => 14,
        (8, 27) => 15,
        (17, 19) => 18,
        _ => return None,
    })
}
fn split_tail(t: u8) -> (u8, char) {
    match t {
        3 => (1, 'ㅅ'),
        5 => (4, 'ㅈ'),
        6 => (4, 'ㅎ'),
        9 => (8, 'ㄱ'),
        10 => (8, 'ㅁ'),
        11 => (8, 'ㅂ'),
        12 => (8, 'ㅅ'),
        13 => (8, 'ㅌ'),
        14 => (8, 'ㅍ'),
        15 => (8, 'ㅎ'),
        18 => (17, 'ㅅ'),
        _ => (0, TAILS[t as usize]),
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unit {
    Jamo(char),
    Syllable { l: u8, v: u8, t: u8 },
}
impl Unit {
    fn character(self) -> char {
        match self {
            Self::Jamo(c) => c,
            Self::Syllable { l, v, t } => {
                char::from_u32(0xac00 + (l as u32 * 21 + v as u32) * 28 + t as u32).unwrap()
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
struct Undo {
    len: usize,
    last: Option<Unit>,
}
/// Each edit changes at most the final syllable and appends one new unit. Undo
/// retains only that previous tail, rather than copying the whole word per key.
#[derive(Clone, Debug, Default)]
pub struct HangulComposer {
    units: Vec<Unit>,
    undo: Vec<Undo>,
    keys: Vec<char>,
}
impl HangulComposer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }
    pub fn text(&self) -> String {
        self.units.iter().map(|u| u.character()).collect()
    }
    pub fn reading(&self) -> String {
        self.keys.iter().collect()
    }
    pub fn reset(&mut self) {
        self.units.clear();
        self.undo.clear();
        self.keys.clear();
    }
    pub fn commit(&mut self) -> String {
        let text = self.text();
        self.reset();
        text
    }
    pub fn feed_physical_code(&mut self, code: char, shift: bool) -> bool {
        let Some(jamo) = physical_jamo(code, shift) else {
            return false;
        };
        self.feed_jamo(jamo)
    }
    pub fn feed_jamo(&mut self, c: char) -> bool {
        let c = compatibility(c);
        let lead = index(&LEADS, c);
        let vowel = index(&VOWELS, c);
        let tail = index(&TAILS, c).filter(|t| *t != 0);
        if lead.is_none() && vowel.is_none() && tail.is_none() {
            return false;
        }
        self.undo.push(Undo {
            len: self.units.len(),
            last: self.units.last().copied(),
        });
        self.keys.push(c);
        let last = self.units.last().copied();
        if let Some(v) = vowel {
            match last {
                Some(Unit::Jamo(previous)) if index(&LEADS, previous).is_some() => {
                    *self.units.last_mut().unwrap() = Unit::Syllable {
                        l: index(&LEADS, previous).unwrap(),
                        v,
                        t: 0,
                    };
                }
                Some(Unit::Jamo(previous))
                    if index(&VOWELS, previous)
                        .and_then(|old| compound_vowel(old, v))
                        .is_some() =>
                {
                    let combined = compound_vowel(index(&VOWELS, previous).unwrap(), v).unwrap();
                    *self.units.last_mut().unwrap() = Unit::Jamo(VOWELS[combined as usize]);
                }
                Some(Unit::Syllable { l, v: old, t: 0 }) if compound_vowel(old, v).is_some() => {
                    *self.units.last_mut().unwrap() = Unit::Syllable {
                        l,
                        v: compound_vowel(old, v).unwrap(),
                        t: 0,
                    };
                }
                Some(Unit::Syllable { l, v: old, t }) if t > 0 => {
                    let (remaining, moved) = split_tail(t);
                    *self.units.last_mut().unwrap() = Unit::Syllable {
                        l,
                        v: old,
                        t: remaining,
                    };
                    self.units.push(Unit::Syllable {
                        l: index(&LEADS, moved).unwrap(),
                        v,
                        t: 0,
                    });
                }
                _ => self.units.push(Unit::Jamo(c)),
            }
        } else {
            match (last, tail) {
                (Some(Unit::Syllable { l, v, t: 0 }), Some(t)) => {
                    *self.units.last_mut().unwrap() = Unit::Syllable { l, v, t }
                }
                (Some(Unit::Syllable { l, v, t: old }), Some(t))
                    if compound_tail(old, t).is_some() =>
                {
                    *self.units.last_mut().unwrap() = Unit::Syllable {
                        l,
                        v,
                        t: compound_tail(old, t).unwrap(),
                    };
                }
                _ => self.units.push(Unit::Jamo(c)),
            }
        }
        true
    }
    /// Delete the last physical jamo operation, including undoing a split across
    /// two syllables. A shifted tense jamo is one operation, as on Dubeolsik.
    pub fn backspace(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.keys.pop();
        self.units.truncate(before.len.saturating_sub(1));
        if let Some(last) = before.last {
            self.units.push(last);
        }
        true
    }
}
pub fn physical_jamo(code: char, shift: bool) -> Option<char> {
    let shifted = shift || code.is_ascii_uppercase();
    Some(match (code.to_ascii_lowercase(), shifted) {
        ('q', true) => 'ㅃ',
        ('w', true) => 'ㅉ',
        ('e', true) => 'ㄸ',
        ('r', true) => 'ㄲ',
        ('t', true) => 'ㅆ',
        ('o', true) => 'ㅒ',
        ('p', true) => 'ㅖ',
        ('q', _) => 'ㅂ',
        ('w', _) => 'ㅈ',
        ('e', _) => 'ㄷ',
        ('r', _) => 'ㄱ',
        ('t', _) => 'ㅅ',
        ('y', _) => 'ㅛ',
        ('u', _) => 'ㅕ',
        ('i', _) => 'ㅑ',
        ('o', _) => 'ㅐ',
        ('p', _) => 'ㅔ',
        ('a', _) => 'ㅁ',
        ('s', _) => 'ㄴ',
        ('d', _) => 'ㅇ',
        ('f', _) => 'ㄹ',
        ('g', _) => 'ㅎ',
        ('h', _) => 'ㅗ',
        ('j', _) => 'ㅓ',
        ('k', _) => 'ㅏ',
        ('l', _) => 'ㅣ',
        ('z', _) => 'ㅋ',
        ('x', _) => 'ㅌ',
        ('c', _) => 'ㅊ',
        ('v', _) => 'ㅍ',
        ('b', _) => 'ㅠ',
        ('n', _) => 'ㅜ',
        ('m', _) => 'ㅡ',
        _ => return None,
    })
}
/// Compose physical Dubeolsik codes, preserving unknown separators literally.
pub fn compose_codes(codes: &str) -> String {
    let mut composer = HangulComposer::new();
    let mut output = String::new();
    for c in codes.chars() {
        if !composer.feed_jamo(c) && !composer.feed_physical_code(c, false) {
            output.push_str(&composer.commit());
            output.push(c);
        }
    }
    output.push_str(&composer.commit());
    output
}
fn jamo_codes(c: char) -> Option<&'static str> {
    Some(match compatibility(c) {
        'ㄱ' => "r",
        'ㄲ' => "R",
        'ㄳ' => "rt",
        'ㄴ' => "s",
        'ㄵ' => "sw",
        'ㄶ' => "sg",
        'ㄷ' => "e",
        'ㄸ' => "E",
        'ㄹ' => "f",
        'ㄺ' => "fr",
        'ㄻ' => "fa",
        'ㄼ' => "fq",
        'ㄽ' => "ft",
        'ㄾ' => "fx",
        'ㄿ' => "fv",
        'ㅀ' => "fg",
        'ㅁ' => "a",
        'ㅂ' => "q",
        'ㅃ' => "Q",
        'ㅄ' => "qt",
        'ㅅ' => "t",
        'ㅆ' => "T",
        'ㅇ' => "d",
        'ㅈ' => "w",
        'ㅉ' => "W",
        'ㅊ' => "c",
        'ㅋ' => "z",
        'ㅌ' => "x",
        'ㅍ' => "v",
        'ㅎ' => "g",
        'ㅏ' => "k",
        'ㅐ' => "o",
        'ㅑ' => "i",
        'ㅒ' => "O",
        'ㅓ' => "j",
        'ㅔ' => "p",
        'ㅕ' => "u",
        'ㅖ' => "P",
        'ㅗ' => "h",
        'ㅘ' => "hk",
        'ㅙ' => "ho",
        'ㅚ' => "hl",
        'ㅛ' => "y",
        'ㅜ' => "n",
        'ㅝ' => "nj",
        'ㅞ' => "np",
        'ㅟ' => "nl",
        'ㅠ' => "b",
        'ㅡ' => "m",
        'ㅢ' => "ml",
        'ㅣ' => "l",
        _ => return None,
    })
}
pub fn decompose_to_codes(text: &str) -> String {
    let mut result = String::new();
    for c in text.chars() {
        if ('가'..='힣').contains(&c) {
            let index = c as u32 - 0xac00;
            let l = (index / (21 * 28)) as usize;
            let v = (index / 28 % 21) as usize;
            let t = (index % 28) as usize;
            result.push_str(jamo_codes(LEADS[l]).unwrap());
            result.push_str(jamo_codes(VOWELS[v]).unwrap());
            if t > 0 {
                result.push_str(jamo_codes(TAILS[t]).unwrap());
            }
        } else if let Some(codes) = jamo_codes(c) {
            result.push_str(codes);
        } else {
            result.push(c);
        }
    }
    result
}
pub fn decompose_to_jamo_keys(text: &str) -> String {
    decompose_to_codes(text)
        .chars()
        .map(|c| physical_jamo(c, false).unwrap_or(c))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jamo_and_physical_code_paths_retain_repeated_payloads() {
        assert_eq!(compose_codes("ㅎㅏㄴㄱㅡㄹ"), "한글");
        assert_eq!(compose_codes("ㅎㅏㄱㄱㅛ"), "학교");
        assert_eq!(compose_codes("ㅎㅏㄱㅛ"), "하교");
    }
    #[test]
    fn words_and_shifted_tense_keys() {
        for (codes, text) in [
            ("gksrmf", "한글"),
            ("dkssudgktpdy", "안녕하세요"),
            ("gkrry", "학교"),
            ("RkRk", "까까"),
            ("rkTk", "가싸"),
            ("rhk", "과"),
            ("rnp", "궤"),
            ("rhl", "괴"),
            ("rml", "긔"),
        ] {
            assert_eq!(compose_codes(codes), text, "{codes}");
        }
    }
    #[test]
    fn cluster_final_resyllabifies_and_backspace_restores_previous_shape() {
        let mut c = HangulComposer::new();
        for x in "rkqtk".chars() {
            c.feed_physical_code(x, false);
        }
        assert_eq!(c.text(), "갑사");
        assert!(c.backspace());
        assert_eq!(c.text(), "값");
        assert!(c.backspace());
        assert_eq!(c.text(), "갑");
        assert!(c.backspace());
        assert_eq!(c.text(), "가");
        assert!(c.backspace());
        assert_eq!(c.text(), "ㄱ");
        assert!(c.backspace());
        assert_eq!(c.text(), "");
        assert!(!c.backspace());
    }
    #[test]
    fn compound_vowel_undo_is_per_key() {
        let mut c = HangulComposer::new();
        for x in "rhkl".chars() {
            c.feed_physical_code(x, false);
        }
        assert_eq!(c.text(), "괘");
        c.backspace();
        assert_eq!(c.text(), "과");
        c.backspace();
        assert_eq!(c.text(), "고");
        c.backspace();
        assert_eq!(c.text(), "ㄱ");
    }
    #[test]
    fn all_modern_syllables_round_trip_through_real_physical_codes() {
        for cp in 0xac00..=0xd7a3 {
            let syllable = char::from_u32(cp).unwrap().to_string();
            assert_eq!(compose_codes(&decompose_to_codes(&syllable)), syllable);
        }
    }
    #[test]
    fn compatibility_and_conjoining_jamo_are_supported_without_implicit_ieung() {
        let mut c = HangulComposer::new();
        assert!(c.feed_jamo('ᄀ'));
        assert!(c.feed_jamo('ᅡ'));
        assert!(c.feed_jamo('ᆨ'));
        assert_eq!(c.text(), "각");
        c.reset();
        c.feed_jamo('ㅏ');
        assert_eq!(c.text(), "ㅏ");
    }
}
