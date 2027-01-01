//! Borrowed, generated offline prediction tables. No dictionary decoding or trie
//! rebuilding on keystrokes; syllable/jamo prefixes resolve to ranked word IDs.
use std::sync::OnceLock;
fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}
#[derive(Clone, Copy, Debug)]
pub struct Word {
    pub text: &'static str,
    pub weight: u32,
    pub offensive: bool,
}
pub struct KoreanLexicon {
    words: &'static [u8],
    completions: &'static [u8],
    prefixes: fst::Map<&'static [u8]>,
    count: usize,
    records: usize,
}
impl KoreanLexicon {
    pub fn bundled() -> &'static Self {
        static LEXICON: OnceLock<KoreanLexicon> = OnceLock::new();
        LEXICON.get_or_init(|| {
            let words = ime_data::bytes!("korean-lexicon/words.bin");
            let prefixes = ime_data::bytes!("korean-lexicon/prefix.fst");
            assert_eq!(&words[..8], b"FUMOKO01");
            let count = u32_at(words, 8) as usize;
            Self {
                words,
                completions: ime_data::bytes!("korean-lexicon/completions.bin"),
                prefixes: fst::Map::new(prefixes).expect("compiled Korean prefix FST"),
                count,
                records: 12 + (count + 1) * 4,
            }
        })
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn entry(&self, id: usize) -> Word {
        let from = self.records + u32_at(self.words, 12 + id * 4) as usize;
        let end = self.records + u32_at(self.words, 16 + id * 4) as usize;
        Word {
            text: std::str::from_utf8(&self.words[from + 5..end]).expect("compiled Korean UTF8"),
            weight: u32_at(self.words, from),
            offensive: self.words[from + 4] != 0,
        }
    }
    pub fn entries(&self) -> impl Iterator<Item = Word> + '_ {
        (0..self.count).map(|id| self.entry(id))
    }
    pub fn complete(&self, jamo: &str, limit: usize, block_offensive: bool) -> Vec<Word> {
        let Some(at) = self.prefixes.get(jamo).map(|at| at as usize) else {
            return Vec::new();
        };
        let count = u32_at(self.completions, at) as usize;
        (0..count)
            .map(|i| self.entry(u32_at(self.completions, at + 4 + i * 4) as usize))
            .filter(|word| !block_offensive || !word.offensive)
            .take(limit)
            .collect()
    }
}
pub fn bundled_key_prediction_model_data() -> (&'static str, &'static [u8]) {
    (
        "ko-dubeolsik",
        ime_data::bytes!("korean-lexicon/key-model.bin"),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_dictionary_is_large_and_partial_jamo_prefixes_complete_native_words() {
        let l = KoreanLexicon::bundled();
        assert!(l.len() > 60_000);
        let prefix = crate::decompose_to_jamo_keys("한국");
        let words = l.complete(&prefix, 32, true);
        assert!(words.iter().any(|w| w.text.starts_with("한국")));
        let lead = l.complete("ㅎ", 8, true);
        assert!(!lead.is_empty());
        assert!(
            lead.iter()
                .all(|w| crate::decompose_to_jamo_keys(w.text).starts_with('ㅎ'))
        );
    }
}
