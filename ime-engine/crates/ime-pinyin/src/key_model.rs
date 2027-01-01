//! Compiled trigram counts avoid opening the conversion lexicon or training on
//! first profile activation. Q9 user tables deliberately remain dynamic.
use crate::ChineseInputMethod;
use ime_core::Locale;
use ime_prediction::CharNGramModel;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, OnceLock},
};

type CachedModels = VecDeque<(&'static str, Arc<CharNGramModel>)>;

pub(crate) fn traditional(locale: &Locale) -> bool {
    locale
        .id
        .script
        .as_ref()
        .is_some_and(|s| s.as_str() == "Hant")
        || locale
            .id
            .region
            .as_ref()
            .is_some_and(|r| matches!(r.as_str(), "TW" | "HK" | "MO"))
}
fn asset(method: ChineseInputMethod, locale: &Locale) -> Option<(&'static str, &'static [u8])> {
    let hant = traditional(locale);
    Some(match method {
        ChineseInputMethod::Pinyin if hant => (
            "pinyin-hant",
            ime_data::bytes!("chinese-key-models/pinyin-hant.msgpack"),
        ),
        ChineseInputMethod::Pinyin => (
            "pinyin-hans",
            ime_data::bytes!("chinese-key-models/pinyin-hans.msgpack"),
        ),
        ChineseInputMethod::Pinyin9 if hant => (
            "pinyin9-hant",
            ime_data::bytes!("chinese-key-models/pinyin9-hant.msgpack"),
        ),
        ChineseInputMethod::Pinyin9 => (
            "pinyin9-hans",
            ime_data::bytes!("chinese-key-models/pinyin9-hans.msgpack"),
        ),
        ChineseInputMethod::Shuangpin if hant => (
            "shuangpin-hant",
            ime_data::bytes!("chinese-key-models/shuangpin-hant.msgpack"),
        ),
        ChineseInputMethod::Shuangpin => (
            "shuangpin-hans",
            ime_data::bytes!("chinese-key-models/shuangpin-hans.msgpack"),
        ),
        ChineseInputMethod::Zhuyin => (
            "zhuyin",
            ime_data::bytes!("chinese-key-models/zhuyin.msgpack"),
        ),
        ChineseInputMethod::Zhuyin9 => (
            "zhuyin9",
            ime_data::bytes!("chinese-key-models/zhuyin9.msgpack"),
        ),
        ChineseInputMethod::Cangjie => (
            "cangjie",
            ime_data::bytes!("chinese-key-models/cangjie.msgpack"),
        ),
        ChineseInputMethod::Quick => (
            "quick",
            ime_data::bytes!("chinese-key-models/quick.msgpack"),
        ),
        ChineseInputMethod::Wubi => ("wubi", ime_data::bytes!("chinese-key-models/wubi.msgpack")),
        ChineseInputMethod::Stroke => (
            "stroke",
            ime_data::bytes!("chinese-key-models/stroke.msgpack"),
        ),
        ChineseInputMethod::Q9 => return None,
    })
}
/// Immutable character trigram for the bundled method/script; None means a
/// user-provided Q9 table must supply training samples. Retains at most two
/// decoded models process-wide, independent of user dictionary/cache entries.
pub fn bundled_key_prediction_model(
    method: ChineseInputMethod,
    locale: &Locale,
) -> Option<Arc<CharNGramModel>> {
    let (id, bytes) = asset(method, locale)?;
    if bytes.is_empty() {
        return None;
    }
    static MODELS: OnceLock<Mutex<CachedModels>> = OnceLock::new();
    let mut models = MODELS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(index) = models.iter().position(|(key, _)| *key == id) {
        let entry = models.remove(index).unwrap();
        let result = entry.1.clone();
        models.push_back(entry);
        return Some(result);
    }
    let model: Arc<CharNGramModel> =
        Arc::new(rmp_serde::from_slice(bytes).expect("validated compiled Chinese key model"));
    models.push_back((id, model.clone()));
    while models.len() > 2 {
        models.pop_front();
    }
    Some(model)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PinyinEngine;
    use ime_core::Session;
    use ime_session::{Decoder, Engine};
    #[test]
    fn compiled_models_equal_live_training_for_all_bundled_methods_and_scripts() {
        for (method, locale) in [
            (ChineseInputMethod::Pinyin, "zh-CN"),
            (ChineseInputMethod::Pinyin, "zh-TW"),
            (ChineseInputMethod::Pinyin9, "zh-CN"),
            (ChineseInputMethod::Pinyin9, "zh-HK"),
            (ChineseInputMethod::Shuangpin, "zh-CN"),
            (ChineseInputMethod::Shuangpin, "zh-Hant"),
            (ChineseInputMethod::Zhuyin, "zh-TW"),
            (ChineseInputMethod::Zhuyin9, "zh-TW"),
            (ChineseInputMethod::Cangjie, "zh-HK"),
            (ChineseInputMethod::Quick, "zh-HK"),
            (ChineseInputMethod::Wubi, "zh-CN"),
            (ChineseInputMethod::Stroke, "zh-CN"),
        ] {
            let locale: Locale = locale.parse().unwrap();
            let mut engine = PinyinEngine::default();
            engine.set_input_method(method).unwrap();
            engine.start(Session {
                locale: locale.clone(),
                ..Session::default()
            });
            let compiled = bundled_key_prediction_model(method, &locale).unwrap();
            assert!(
                engine.dictionary.get().is_none(),
                "Compiled model must not initialize its decoder lexicon"
            );
            let live = CharNGramModel::train_weighted(3, engine.key_training_samples());
            assert_eq!(*compiled, live, "{method:?} {locale}");
        }
        assert!(
            bundled_key_prediction_model(ChineseInputMethod::Q9, &"zh-CN".parse().unwrap())
                .is_none()
        );
    }
}
