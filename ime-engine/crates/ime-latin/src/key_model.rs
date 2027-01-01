//! Precompiled exact decoder corpus counts. No dictionary is decoded here.
use ime_core::Locale;

/// Canonical dictionary identity and MessagePack CharNGramModel bytes. Layout
/// and region aliases share one immutable model; Portuguese variants remain
/// separate. The unified ImeEngine uses bundled dictionaries exclusively;
/// custom Latin/phonetic decoders retain their live key_training_samples API.
pub fn bundled_key_prediction_model_data(locale: &Locale) -> (&'static str, &'static [u8]) {
    match locale.id.language.as_str() {
        "he" => ("latin-he", ime_data::bytes!("latin-key-models/he.msgpack")),
        "ar" => ("latin-ar", ime_data::bytes!("latin-key-models/ar.msgpack")),
        "hi" => ("latin-hi", ime_data::bytes!("latin-key-models/hi.msgpack")),
        "de" => ("latin-de", ime_data::bytes!("latin-key-models/de.msgpack")),
        "es" => ("latin-es", ime_data::bytes!("latin-key-models/es.msgpack")),
        "fr" => ("latin-fr", ime_data::bytes!("latin-key-models/fr.msgpack")),
        "it" => ("latin-it", ime_data::bytes!("latin-key-models/it.msgpack")),
        "ru" => ("latin-ru", ime_data::bytes!("latin-key-models/ru.msgpack")),
        "cs" => ("latin-cs", ime_data::bytes!("latin-key-models/cs.msgpack")),
        "da" => ("latin-da", ime_data::bytes!("latin-key-models/da.msgpack")),
        "el" => ("latin-el", ime_data::bytes!("latin-key-models/el.msgpack")),
        "fi" => ("latin-fi", ime_data::bytes!("latin-key-models/fi.msgpack")),
        "hr" => ("latin-hr", ime_data::bytes!("latin-key-models/hr.msgpack")),
        "lt" => ("latin-lt", ime_data::bytes!("latin-key-models/lt.msgpack")),
        "lv" => ("latin-lv", ime_data::bytes!("latin-key-models/lv.msgpack")),
        "nb" => ("latin-nb", ime_data::bytes!("latin-key-models/nb.msgpack")),
        "nl" => ("latin-nl", ime_data::bytes!("latin-key-models/nl.msgpack")),
        "pl" => ("latin-pl", ime_data::bytes!("latin-key-models/pl.msgpack")),
        "pt" if locale
            .id
            .region
            .is_some_and(|region| region.as_str() == "PT") =>
        {
            (
                "latin-pt-pt",
                ime_data::bytes!("latin-key-models/pt-pt.msgpack"),
            )
        }
        "ro" => ("latin-ro", ime_data::bytes!("latin-key-models/ro.msgpack")),
        "sl" => ("latin-sl", ime_data::bytes!("latin-key-models/sl.msgpack")),
        "sr" => ("latin-sr", ime_data::bytes!("latin-key-models/sr.msgpack")),
        "sv" => ("latin-sv", ime_data::bytes!("latin-key-models/sv.msgpack")),
        "tr" => ("latin-tr", ime_data::bytes!("latin-key-models/tr.msgpack")),
        "pt" => (
            "latin-pt-br",
            ime_data::bytes!("latin-key-models/pt-br.msgpack"),
        ),
        "no" => ("latin-nb", ime_data::bytes!("latin-key-models/nb.msgpack")),
        _ => ("latin-en", ime_data::bytes!("latin-key-models/en.msgpack")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LatinDictionary, LatinEngine};
    use ime_core::Session;
    use ime_prediction::CharNGramModel;
    use ime_session::{Decoder, Engine};
    use std::sync::Arc;
    const LOCALES: [&str; 26] = [
        "en-US", "de-DE", "es-ES", "fr-FR", "it-IT", "pt-BR", "ru-RU", "cs-CZ", "da-DK", "el-GR",
        "fi-FI", "hr-HR", "lt-LT", "lv-LV", "nb-NO", "nl-NL", "pl-PL", "pt-PT", "ro-RO", "sl-SI",
        "sr-RS", "sv-SE", "tr-TR", "he-IL", "ar-SA", "hi-IN",
    ];
    #[test]
    fn every_compiled_locale_loads_normalized_contextual_predictions() {
        for locale in LOCALES {
            let (_, bytes) = bundled_key_prediction_model_data(&locale.parse().unwrap());
            let model: CharNGramModel = rmp_serde::from_slice(bytes).unwrap();
            for context in ["", "th", "пр", "κά", "ış"] {
                let probabilities = model.probabilities(context);
                assert!(!probabilities.is_empty(), "{locale}");
                assert!(
                    (probabilities.iter().map(|p| p.probability).sum::<f32>() - 1.).abs() < 0.0001,
                    "{locale}"
                );
            }
        }
    }
    #[test]
    fn dictionary_aliases_share_model_identity_and_portuguese_regions_stay_distinct() {
        for (a, b) in [
            ("en-GB", "en-US"),
            ("es-MX", "es-ES"),
            ("no-NO", "nb-NO"),
            ("pt-AO", "pt-BR"),
            ("und", "en-US"),
        ] {
            assert_eq!(
                bundled_key_prediction_model_data(&a.parse().unwrap()).0,
                bundled_key_prediction_model_data(&b.parse().unwrap()).0
            );
        }
        assert_ne!(
            bundled_key_prediction_model_data(&"pt-BR".parse().unwrap()).0,
            bundled_key_prediction_model_data(&"pt-PT".parse().unwrap()).0
        );
    }
    #[test]
    fn custom_phonetic_dictionary_keeps_its_own_live_training_samples() {
        let dictionary = Arc::new(LatinDictionary::from_words([("zzxyq".into(), 100)]));
        let engine =
            LatinEngine::with_dictionary(dictionary, &"en-US".parse().unwrap(), None, true);
        assert_eq!(engine.key_training_samples(), vec![("zzxyq".into(), 255)]);
    }
    #[test]
    fn turkish_corpus_samples_keep_dotless_and_dotted_proper_names() {
        let mut bytes = b"FUMOLX02".to_vec();
        bytes.extend(2_u32.to_be_bytes());
        for word in ["Iğdır", "İstanbul"] {
            bytes.extend((word.len() as u16).to_be_bytes());
            bytes.extend([100, 0]);
            bytes.extend(word.as_bytes());
            bytes.extend(0_u16.to_be_bytes());
        }
        let dictionary =
            Arc::new(LatinDictionary::from_compact_for_language(&bytes, "tr").unwrap());
        let engine =
            LatinEngine::with_dictionary(dictionary, &"tr-TR".parse().unwrap(), None, true);
        assert_eq!(
            engine.key_training_samples(),
            vec![("ığdır".into(), 100), ("istanbul".into(), 100)]
        );
    }
    #[test]
    #[ignore = "Turkish full corpus audit after case normalization changes"]
    fn compiled_turkish_model_matches_locale_aware_training() {
        let locale: Locale = "tr-TR".parse().unwrap();
        let engine = LatinEngine::for_locale(&locale, None).unwrap();
        let live = CharNGramModel::train_weighted(3, engine.key_training_samples());
        let (_, bytes) = bundled_key_prediction_model_data(&locale);
        let compiled: CharNGramModel = rmp_serde::from_slice(bytes).unwrap();
        assert_eq!(compiled, live);
    }
    #[test]
    #[ignore = "Full corpus integrity audit: reopens and trains every bundled dictionary"]
    fn compiled_models_equal_live_training_for_all_bundled_locales() {
        for locale in LOCALES {
            let locale: Locale = locale.parse().unwrap();
            let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
            engine.start(Session {
                locale: locale.clone(),
                ..Default::default()
            });
            let live = CharNGramModel::train_weighted(3, engine.key_training_samples());
            let (_, bytes) = bundled_key_prediction_model_data(&locale);
            let compiled: CharNGramModel = rmp_serde::from_slice(bytes).unwrap();
            assert_eq!(compiled, live, "{locale}");
            println!("{locale}: all compiled counts exactly match decoder training");
        }
    }
}
