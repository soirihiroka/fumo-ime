use ime_core::Language;
use unicode_script::{Script, UnicodeScript};

fn japanese(character: char) -> bool {
    matches!(
        character.script(),
        Script::Han | Script::Hiragana | Script::Katakana
    ) || "々ー、。！？「」『』（）・…".contains(character)
}

/// Some recognizers separate Japanese tokens with spaces. Remove only gaps
/// bounded by Japanese text; Latin word boundaries and line breaks are retained.
pub(crate) fn normalize(text: &str, language: Language) -> String {
    let text = text.trim();
    if language != Language::Japanese {
        return text.into();
    }
    let mut output = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    let mut previous = None;
    while let Some(character) = characters.next() {
        if character.is_whitespace() {
            let mut gap = String::from(character);
            while characters.peek().is_some_and(|next| next.is_whitespace()) {
                gap.push(characters.next().unwrap());
            }
            if gap.contains(['\n', '\r'])
                || !previous.is_some_and(japanese)
                || !characters.peek().copied().is_some_and(japanese)
            {
                output.push_str(&gap);
            }
        } else {
            output.push(character);
            previous = Some(character);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_japanese_token_gaps_in_partial_and_complete_sentences() {
        for (input, expected) in [
            ("私 は 日本 語", "私は日本語"),
            ("今日 は 晴れ です 。", "今日は晴れです。"),
            ("「 こんにちは 」 ！", "「こんにちは」！"),
            ("コ ー ヒ ー と 時 々", "コーヒーと時々"),
            ("日\u{3000}本\t語", "日本語"),
        ] {
            assert_eq!(normalize(input, Language::Japanese), expected);
        }
    }

    #[test]
    fn retains_latin_words_numbers_and_explicit_lines() {
        for text in [
            "OpenAI API",
            "version 2.0",
            "1 2 3",
            "日本\n語",
            "日本\r\n語",
            "日本 😀 語",
        ] {
            assert_eq!(normalize(text, Language::Japanese), text);
        }
        assert_eq!(
            normalize(" 私 は OpenAI API を 使う 。 ", Language::Japanese),
            "私は OpenAI API を使う。"
        );
        assert_eq!(normalize("  hello world  ", Language::Latin), "hello world");
        assert_eq!(normalize("你 好", Language::Chinese), "你 好");
    }
}
