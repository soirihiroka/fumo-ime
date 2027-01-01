//! Standard Korean two-set (Dubeolsik) rows. Actions carry jamo directly to the
//! Rust Hangul transducer; top-row numeric hints share their long-press actions.
use crate::{Alternative, LayoutAction, LayoutKey};
use ime_core::Action;
fn jamo(code: char, shift: bool) -> char {
    match (code.to_ascii_lowercase(), shift) {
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
        _ => code,
    }
}
pub fn rows(uppercase: bool, mut standard: Vec<Vec<LayoutKey>>) -> Vec<Vec<LayoutKey>> {
    for key in standard.iter_mut().flatten() {
        let LayoutAction::Input(Action::Text { text, .. }) = &key.action else {
            continue;
        };
        let mut chars = text.chars();
        let Some(code) = chars.next() else {
            continue;
        };
        if chars.next().is_some() || !code.is_ascii_alphabetic() {
            continue;
        }
        let code = code.to_ascii_lowercase();
        let letter = jamo(code, uppercase);
        key.label = letter.to_string();
        key.description = letter.to_string();
        key.hint.clear();
        key.action = LayoutAction::Input(Action::text(letter.to_string()));
        key.alternatives.clear();
        let shifted = jamo(code, true);
        if !uppercase && shifted != letter {
            key.alternatives.push(Alternative {
                label: shifted.to_string(),
                action: LayoutAction::Input(Action::text(shifted.to_string())),
            });
        }
        if let Some(index) = "qwertyuiop".chars().position(|letter| letter == code) {
            let number = char::from_digit(((index + 1) % 10) as u32, 10)
                .unwrap()
                .to_string();
            key.hint = number.clone();
            // The visible hint is the default long-press choice; tense jamo
            // remain additional choices rather than replacing that hint.
            key.alternatives.insert(
                0,
                Alternative {
                    label: number.clone(),
                    action: LayoutAction::Input(Action::text(number)),
                },
            );
        }
    }
    standard
}
