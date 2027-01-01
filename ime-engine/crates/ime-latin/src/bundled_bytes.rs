//! Stable corpus payloads have their own incremental codegen unit.
#[cfg(feature = "source-data")]
#[inline(never)]
pub(crate) fn source(locale: &ime_core::Locale) -> &'static [u8] {
    match locale.id.language.as_str() {
        "he" => include_bytes!("../../../data/latin/extra_he.dict"),
        "ar" => include_bytes!("../../../data/latin/extra_ar.dict"),
        "hi" => include_bytes!("../../../data/latin/extra_hi.dict"),
        "cs" => include_bytes!("../../../data/latin/extra_cs.dict"),
        "da" => include_bytes!("../../../data/latin/extra_da.dict"),
        "el" => include_bytes!("../../../data/latin/extra_el.dict"),
        "fi" => include_bytes!("../../../data/latin/extra_fi.dict"),
        "hr" => include_bytes!("../../../data/latin/extra_hr.dict"),
        "lt" => include_bytes!("../../../data/latin/extra_lt.dict"),
        "lv" => include_bytes!("../../../data/latin/extra_lv.dict"),
        "nb" => include_bytes!("../../../data/latin/extra_nb.dict"),
        "nl" => include_bytes!("../../../data/latin/extra_nl.dict"),
        "pl" => include_bytes!("../../../data/latin/extra_pl.dict"),
        "ro" => include_bytes!("../../../data/latin/extra_ro.dict"),
        "sl" => include_bytes!("../../../data/latin/extra_sl.dict"),
        "sr" => include_bytes!("../../../data/latin/extra_sr.dict"),
        "sv" => include_bytes!("../../../data/latin/extra_sv.dict"),
        "tr" => include_bytes!("../../../data/latin/extra_tr.dict"),
        "no" => include_bytes!("../../../data/latin/extra_nb.dict"),
        "de" => include_bytes!("../../../data/latin/main_de.dict"),
        "es" => include_bytes!("../../../data/latin/main_es.dict"),
        "fr" => include_bytes!("../../../data/latin/main_fr.dict"),
        "it" => include_bytes!("../../../data/latin/main_it.dict"),
        "pt" if locale.id.region.is_some_and(|r| r.as_str() == "PT") => {
            include_bytes!("../../../data/latin/extra_pt_pt.dict")
        }
        "pt" => include_bytes!("../../../data/latin/main_pt_br.dict"),
        "ru" => include_bytes!("../../../data/latin/main_ru.dict"),
        _ => include_bytes!("../../../data/latin/main_en.dict"),
    }
}
#[cfg(any(test, not(feature = "source-data")))]
#[inline(never)]
pub(crate) fn packed(locale: &ime_core::Locale) -> &'static [u8] {
    match locale.id.language.as_str() {
        "he" => ime_data::bytes!("latin-dictionaries/he.bin"),
        "ar" => ime_data::bytes!("latin-dictionaries/ar.bin"),
        "hi" => ime_data::bytes!("latin-dictionaries/hi.bin"),
        "de" => ime_data::bytes!("latin-dictionaries/de.bin"),
        "es" => ime_data::bytes!("latin-dictionaries/es.bin"),
        "fr" => ime_data::bytes!("latin-dictionaries/fr.bin"),
        "it" => ime_data::bytes!("latin-dictionaries/it.bin"),
        "ru" => ime_data::bytes!("latin-dictionaries/ru.bin"),
        "cs" => ime_data::bytes!("latin-dictionaries/cs.bin"),
        "da" => ime_data::bytes!("latin-dictionaries/da.bin"),
        "el" => ime_data::bytes!("latin-dictionaries/el.bin"),
        "fi" => ime_data::bytes!("latin-dictionaries/fi.bin"),
        "hr" => ime_data::bytes!("latin-dictionaries/hr.bin"),
        "lt" => ime_data::bytes!("latin-dictionaries/lt.bin"),
        "lv" => ime_data::bytes!("latin-dictionaries/lv.bin"),
        "nb" => ime_data::bytes!("latin-dictionaries/nb.bin"),
        "nl" => ime_data::bytes!("latin-dictionaries/nl.bin"),
        "pl" => ime_data::bytes!("latin-dictionaries/pl.bin"),
        "pt" if locale.id.region.is_some_and(|r| r.as_str() == "PT") => {
            ime_data::bytes!("latin-dictionaries/pt-PT.bin")
        }
        "ro" => ime_data::bytes!("latin-dictionaries/ro.bin"),
        "sl" => ime_data::bytes!("latin-dictionaries/sl.bin"),
        "sr" => ime_data::bytes!("latin-dictionaries/sr.bin"),
        "sv" => ime_data::bytes!("latin-dictionaries/sv.bin"),
        "tr" => ime_data::bytes!("latin-dictionaries/tr.bin"),
        "pt" => ime_data::bytes!("latin-dictionaries/pt.bin"),
        "no" => ime_data::bytes!("latin-dictionaries/nb.bin"),
        _ => ime_data::bytes!("latin-dictionaries/en.bin"),
    }
}
