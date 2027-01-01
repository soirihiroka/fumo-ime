//! The existing shared romaji+kana corpus compiled into immutable trigram counts.
/// Every Japanese layout/locale uses these same exact corpus counts. Decode via
/// the unified bounded model cache instead of opening JapaneseLexicon at Start.
pub fn bundled_key_prediction_model_data() -> (&'static str, &'static [u8]) {
    (
        "japanese",
        ime_data::bytes!("japanese-key-models/japanese.msgpack"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ime_prediction::CharNGramModel;
    use ime_session::Decoder;
    #[test]
    fn compiled_model_has_both_romaji_and_kana_contexts() {
        let (_, bytes) = bundled_key_prediction_model_data();
        let model: CharNGramModel = rmp_serde::from_slice(bytes).unwrap();
        for context in ["", "ni", "に", "ああ"] {
            let probabilities = model.probabilities(context);
            assert!(!probabilities.is_empty());
            assert!((probabilities.iter().map(|p| p.probability).sum::<f32>() - 1.).abs() < 0.0001);
        }
        let probabilities = model.probabilities("");
        assert!(probabilities.iter().any(|p| p.key.to_char() == Some('n')));
        assert!(probabilities.iter().any(|p| p.key.to_char() == Some('に')));
    }
    #[test]
    #[ignore = "Full Japanese corpus integrity audit; parses and romanizes all lexical records"]
    fn compiled_model_equals_live_decoder_training() {
        let live = CharNGramModel::train_weighted(
            3,
            crate::JapaneseEngine::memory().key_training_samples(),
        );
        let (_, bytes) = bundled_key_prediction_model_data();
        let compiled: CharNGramModel = rmp_serde::from_slice(bytes).unwrap();
        assert_eq!(compiled, live);
    }
}
