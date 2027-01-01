use std::sync::OnceLock;
#[cfg(any(not(feature = "source-data"), test))]
mod packed;
#[cfg(any(test, feature = "source-data"))]
mod source;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JapaneseWord {
    pub text: String,
    pub reading: String,
    pub left_pos: u16,
    pub right_pos: u16,
    pub frequency: i32,
    pub annotation: String,
}
impl JapaneseWord {
    pub(crate) fn pseudo(text: String, reading: String, frequency: i32) -> Self {
        Self {
            text,
            reading,
            left_pos: 0,
            right_pos: 0,
            frequency,
            annotation: "literal".into(),
        }
    }
}

#[derive(Debug)]
enum Storage {
    #[cfg(any(not(feature = "source-data"), test))]
    Packed(packed::PackedLexicon),
    #[cfg(any(test, feature = "source-data"))]
    Source(source::SourceLexicon),
}
/// Bundled lookup borrows compiler-produced records and FSTs. The source-data
/// implementation is present only in offline generators and integrity tests.
#[derive(Debug)]
pub struct JapaneseLexicon {
    storage: Storage,
}
enum ExactWords<'a> {
    #[cfg(any(not(feature = "source-data"), test))]
    Packed {
        lexicon: &'a packed::PackedLexicon,
        ids: packed::Ids<'a>,
    },
    #[cfg(any(test, feature = "source-data"))]
    Source(
        std::vec::IntoIter<JapaneseWord>,
        std::marker::PhantomData<&'a ()>,
    ),
}
impl Iterator for ExactWords<'_> {
    type Item = JapaneseWord;
    fn next(&mut self) -> Option<JapaneseWord> {
        match self {
            #[cfg(any(not(feature = "source-data"), test))]
            Self::Packed { lexicon, ids } => ids.next().map(|id| lexicon.word(id).owned("")),
            #[cfg(any(test, feature = "source-data"))]
            Self::Source(words, _) => words.next(),
        }
    }
}
impl JapaneseLexicon {
    pub fn bundled() -> &'static Self {
        static VALUE: OnceLock<JapaneseLexicon> = OnceLock::new();
        VALUE.get_or_init(|| Self {
            storage: {
                #[cfg(feature = "source-data")]
                {
                    Storage::Source(source::SourceLexicon::bundled())
                }
                #[cfg(not(feature = "source-data"))]
                {
                    Storage::Packed(packed::PackedLexicon::new(ime_data::bytes!(
                        "japanese-lexicon/lexicon.bin"
                    )))
                }
            },
        })
    }
    pub fn len(&self) -> usize {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.len(),
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.len(),
        }
    }
    pub fn is_empty(&self) -> bool {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.len() == 0,
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.is_empty(),
        }
    }
    pub fn key_training_samples(&self) -> Vec<(String, u32)> {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.samples(),
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.key_training_samples(),
        }
    }
    pub fn exact(&self, reading: &str) -> impl Iterator<Item = JapaneseWord> + '_ {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => ExactWords::Packed {
                lexicon,
                ids: lexicon.exact(reading),
            },
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => ExactWords::Source(
                lexicon
                    .exact(reading)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter(),
                std::marker::PhantomData,
            ),
        }
    }
    pub fn predict(&self, prefix: &str, limit: usize) -> Vec<JapaneseWord> {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.predict(prefix, limit),
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.predict(prefix, limit),
        }
    }
    pub fn fuzzy(&self, reading: &str, kana: bool, limit: usize) -> Vec<JapaneseWord> {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.fuzzy(reading, kana, limit),
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.fuzzy(reading, kana, limit),
        }
    }
    pub fn connects(&self, right: u16, left: u16) -> bool {
        match &self.storage {
            #[cfg(any(not(feature = "source-data"), test))]
            Storage::Packed(lexicon) => lexicon.connects(right, left),
            #[cfg(any(test, feature = "source-data"))]
            Storage::Source(lexicon) => lexicon.connects(right, left),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn packed() -> JapaneseLexicon {
        JapaneseLexicon {
            storage: Storage::Packed(packed::PackedLexicon::new(ime_data::bytes!(
                "japanese-lexicon/lexicon.bin"
            ))),
        }
    }
    #[test]
    fn complete_dictionary() {
        let l = packed();
        assert!(l.len() > 50000);
        assert!(l.exact("にほん").any(|w| w.text == "日本"));
        let Storage::Packed(p) = &l.storage else {
            unreachable!()
        };
        assert!(p.connection_count() > 8000);
    }
    #[test]
    fn packed_prefix_exact_fuzzy_and_connections_match_authoritative_source() {
        let packed = packed();
        let source = source::SourceLexicon::bundled();
        assert_eq!(packed.len(), source.len());
        for reading in [
            "",
            "あ",
            "に",
            "にほん",
            "かん",
            "とうきょう",
            "がっこう",
            "きょう",
            "わたし",
            "ありがとうございます",
        ] {
            assert_eq!(
                packed.exact(reading).collect::<Vec<_>>(),
                source.exact(reading).cloned().collect::<Vec<_>>(),
                "exact {reading}"
            );
            for limit in [0, 1, 6, 48, 64, 80] {
                assert_eq!(
                    packed.predict(reading, limit),
                    source.predict(reading, limit),
                    "prefix {reading}/{limit}"
                );
            }
        }
        for reading in [
            "にほん",
            "にほむ",
            "とうきょう",
            "かっこう",
            "nihkn",
            "nihon",
            "こんいちは",
        ] {
            for kana in [false, true] {
                assert_eq!(
                    packed.fuzzy(reading, kana, 48),
                    source.fuzzy(reading, kana, 48),
                    "fuzzy {reading}/{kana}"
                );
            }
        }
        for &(right, left) in &source.connections {
            assert!(packed.connects(right, left));
        }
        let Storage::Packed(p) = &packed.storage else {
            unreachable!()
        };
        assert_eq!(p.connection_count(), source.connections.len());
        for right in 0..512 {
            for left in [0, 1, 32, 128, 255, 511, 1023] {
                assert_eq!(packed.connects(right, left), source.connects(right, left));
            }
        }
    }
    #[test]
    fn every_word_and_training_sample_matches_source() {
        let packed = packed();
        let source = source::SourceLexicon::bundled();
        let Storage::Packed(p) = &packed.storage else {
            unreachable!()
        };
        for (id, word) in source.words.iter().enumerate() {
            assert_eq!(&p.word(id).owned(""), word, "record {id}");
        }
        let source = JapaneseLexicon {
            storage: Storage::Source(source),
        };
        assert_eq!(packed.key_training_samples(), source.key_training_samples());
    }
}
