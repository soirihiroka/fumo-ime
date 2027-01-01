use pinyin::ToPinyinMulti;

fn normalized(value: &str) -> String {
    value
        .to_ascii_lowercase()
        .replace("u:", "v")
        .replace('ü', "v")
        .replace([' ', '\''], "")
}

/// Use the decoder's chosen syllables to disambiguate polyphones. Never attach
/// the entire typed query to a candidate that consumes only part of that query.
pub(super) fn display_reading(text: &str, reading: &str) -> String {
    let canonical = normalized(reading);
    let mut remaining = canonical.as_str();
    let mut syllables = vec![];
    for character in text.chars() {
        let Some(pronunciations) = character.to_pinyin_multi() else {
            return reading.replace('v', "ü");
        };
        let selected = pronunciations
            .into_iter()
            .find(|p| remaining.starts_with(&normalized(p.plain())));
        let Some(pinyin) = selected else {
            return reading.replace('v', "ü");
        };
        remaining = &remaining[normalized(pinyin.plain()).len()..];
        syllables.push(pinyin.with_tone());
    }
    if remaining.is_empty() {
        syllables.join(" ")
    } else {
        reading.replace('v', "ü")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tones_follow_the_selected_reading_instead_of_a_characters_default() {
        assert_eq!(display_reading("你好", "ni hao"), "nǐ hǎo");
        assert_eq!(display_reading("重庆", "chong qing"), "chóng qìng");
        assert_eq!(display_reading("银行", "yin hang"), "yín háng");
        assert_eq!(display_reading("女", "nv"), "nǚ");
        assert_eq!(display_reading("你好", "nihao"), "nǐ hǎo");
    }
}
