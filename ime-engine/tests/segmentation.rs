//! Continuous input must find compounds without a whole-phrase dictionary entry.
use ime_core::{Action, Language, Session};
use ime_engine::{ImeEngine, Request, Response};

fn suggestions(language: Language, locale: &str, keys: &str) -> Vec<String> {
    let mut engine = ImeEngine::new(None).unwrap();
    engine
        .request(Request::Start {
            language,
            session: Session {
                locale: locale.parse().unwrap(),
                ..Session::default()
            },
        })
        .unwrap();
    let mut result = Vec::new();
    for key in keys.chars() {
        let Response::Update(update) = engine
            .request(Request::Input {
                action: Action::text(key.to_string()),
            })
            .unwrap()
        else {
            panic!("expected input update")
        };
        result = update
            .candidates
            .into_iter()
            .map(|candidate| candidate.text)
            .collect();
    }
    result
}

#[test]
fn japanese_continuous_reading_suggests_combined_words_before_space() {
    for (keys, expected) in [("imifumei", "意味不明"), ("nihongonyuuryoku", "日本語入力")]
    {
        let result = suggestions(Language::Japanese, "ja-JP", keys);
        assert!(
            result.iter().any(|text| text == expected),
            "{keys}: {result:?}"
        );
    }
}

#[test]
fn chinese_continuous_reading_suggests_combined_words_before_space() {
    let result = suggestions(Language::Chinese, "zh-CN", "zhongwenshurufa");
    assert!(result.iter().any(|text| text == "中文输入法"), "{result:?}");
}
