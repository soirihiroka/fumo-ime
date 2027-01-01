use ime_core::{Action, Operation, Session};
use ime_latin::LatinEngine;
use ime_session::Engine;

#[test]
fn bundled_languages_offer_real_vocabulary_and_correct_their_own_typos() {
    for (locale, word, prefix, typo) in [
        ("es-ES", "hola", "hol", "hols"),
        ("fr-FR", "bonjour", "bonjou", "bonjoue"),
        ("de-DE", "hallo", "hall", "hallp"),
        ("it-IT", "ciao", "cia", "ciap"),
        ("pt-BR", "obrigado", "obrigad", "obrigsdo"),
        ("ru-RU", "привет", "прив", "привкт"),
    ] {
        let locale = locale.parse().unwrap();
        let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
        engine.start(Session {
            locale: locale.clone(),
            ..Default::default()
        });
        assert!(
            engine.spellcheck(word, 8).valid,
            "{locale}: dictionary must contain {word}"
        );
        let update = engine.process(Action::text(prefix));
        assert!(
            update.candidates.iter().any(|c| c.text == word),
            "{locale}: missing completion {word}: {:?}",
            update.candidates
        );
        let correction = engine.spellcheck(typo, 16);
        assert!(
            !correction.valid,
            "{locale}: typo {typo} unexpectedly valid"
        );
        assert!(
            correction.suggestions.iter().any(|s| s == word),
            "{locale}: missing correction {typo}->{word}: {:?}",
            correction.suggestions
        );
    }
}
#[test]
fn spanish_enye_and_accents_remain_composing_selectable_and_committable() {
    let mut engine = LatinEngine::for_locale(&"es-ES".parse().unwrap(), None).unwrap();
    engine.start(Session {
        locale: "es-ES".parse().unwrap(),
        ..Default::default()
    });
    let update = engine.process(Action::text("niño"));
    assert_eq!(update.composition.text, "niño");
    assert!(engine.spellcheck("niño", 8).valid);
    let selected = update
        .candidates
        .iter()
        .find(|c| c.text == "niño")
        .unwrap()
        .id
        .clone();
    let committed = engine.process(Action::SelectCandidate { id: selected });
    assert!(
        committed
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text.starts_with("niño")))
    );
    engine.start(Session {
        locale: "es-ES".parse().unwrap(),
        ..Default::default()
    });
    let update = engine.process(Action::text("información"));
    assert_eq!(update.composition.cursor, "información".len());
    assert!(engine.spellcheck("información", 8).valid);
    let update = engine.process(Action::Space);
    assert!(
        update
            .operations
            .iter()
            .any(|op| matches!(op,Operation::Commit{text} if text=="información"))
    );
}
#[test]
fn switching_locales_replaces_vocabulary_and_preserves_private_mode() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.start(Session {
        locale: "es-ES".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    assert!(engine.spellcheck("español", 8).valid);
    let spanish = engine.process(Action::text("españ"));
    assert!(spanish.candidates.iter().any(|c| c.text == "español"));
    engine.start(Session {
        locale: "de-DE".parse().unwrap(),
        private_mode: true,
        ..Default::default()
    });
    assert!(engine.spellcheck("deutsch", 8).valid);
    assert_eq!(
        engine.process(Action::text("Straße")).composition.text,
        "Straße"
    );
}

#[test]
fn expanded_offline_languages_complete_and_correct_real_words() {
    for (locale, word, prefix, typo) in [
        ("cs-CZ", "ahoj", "aho", "ahojx"),
        ("da-DK", "verden", "verde", "verdeq"),
        ("el-GR", "καλημέρα", "καλημέρ", "καλημέρσ"),
        ("fi-FI", "kiitos", "kiito", "kiitox"),
        ("hr-HR", "hvala", "hval", "hvalq"),
        ("lt-LT", "labas", "laba", "labax"),
        ("lv-LV", "paldies", "paldie", "paldiex"),
        ("nb-NO", "verden", "verde", "verdeq"),
        ("nl-NL", "bedankt", "bedank", "bedanlt"),
        ("pl-PL", "dziękuję", "dziękuj", "dziękujx"),
        ("pt-PT", "obrigado", "obrigad", "obrigadx"),
        ("ro-RO", "mulțumesc", "mulțumes", "mulțumesx"),
        ("sl-SI", "hvala", "hval", "hvalq"),
        ("sr-RS", "хвала", "хвал", "хвалђ"),
        ("sv-SE", "tack", "tac", "tacx"),
        ("tr-TR", "merhaba", "merhab", "merhabx"),
    ] {
        let locale = locale.parse().unwrap();
        let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
        engine.start(Session {
            locale: locale.clone(),
            ..Default::default()
        });
        assert!(
            engine.spellcheck(word, 8).valid,
            "{locale}: missing dictionary word {word}"
        );
        let update = engine.process(Action::text(prefix));
        assert!(
            update.candidates.iter().any(|c| c.text == word),
            "{locale}: missing completion {prefix}->{word}: {:?}",
            update.candidates
        );
        let correction = engine.spellcheck(typo, 16);
        assert!(
            !correction.valid,
            "{locale}: typo {typo} unexpectedly valid"
        );
        assert!(
            correction.suggestions.iter().any(|s| s == word),
            "{locale}: missing correction {typo}->{word}: {:?}",
            correction.suggestions
        );
        println!("{locale}: exact {word}; completion {prefix}; correction {typo} verified");
    }
}
#[test]
fn turkish_dotted_and_dotless_i_preserve_locale_case() {
    let locale = "tr-TR".parse().unwrap();
    let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
    engine.start(Session {
        locale,
        ..Default::default()
    });
    assert!(engine.spellcheck("İÇİN", 8).valid);
    assert!(engine.spellcheck("IŞIK", 8).valid);
    assert!(engine.spellcheck("İSTANBUL", 8).valid);
    assert!(engine.spellcheck("IĞDIR", 8).valid);
    assert!(engine.spellcheck("ığdır", 8).valid);
    assert!(
        engine
            .spellcheck("İÇİX", 16)
            .suggestions
            .iter()
            .any(|s| s == "İÇİN")
    );
}

#[test]
fn greek_uppercase_sigma_and_final_sigma_share_lexical_identity() {
    let locale = "el-GR".parse().unwrap();
    let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
    engine.start(Session {
        locale,
        ..Default::default()
    });
    assert!(engine.spellcheck("κόσμος", 8).valid);
    assert!(engine.spellcheck("ΚΌΣΜΟΣ", 8).valid);
    let update = engine.process(Action::text("ΚΌΣΜΟ"));
    assert!(update.candidates.iter().any(|c| c.text == "ΚΌΣΜΟΣ"));
}
