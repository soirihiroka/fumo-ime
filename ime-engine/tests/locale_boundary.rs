use icu_locale_core::{locale, subtags::language};
use ime_engine::types::Session;

#[test]
fn locale_is_parsed_and_normalized_at_the_wire_boundary() {
    let bytes = rmp_serde::to_vec_named(&std::collections::BTreeMap::from([(
        "locale",
        "zH-hAns-cn",
    )]))
    .unwrap();
    let session: Session = rmp_serde::from_slice(&bytes).unwrap();
    assert_eq!(session.locale, locale!("zh-Hans-CN"));
    assert_eq!(session.locale.id.language, language!("zh"));
    let locale: String =
        rmp_serde::from_slice(&rmp_serde::to_vec(&session.locale).unwrap()).unwrap();
    assert_eq!(locale, "zh-Hans-CN");
}

#[test]
fn invalid_locale_cannot_enter_an_engine_session() {
    for locale in ["not a locale", "en_US"] {
        let bytes =
            rmp_serde::to_vec_named(&std::collections::BTreeMap::from([("locale", locale)]))
                .unwrap();
        assert!(rmp_serde::from_slice::<Session>(&bytes).is_err());
    }
}
