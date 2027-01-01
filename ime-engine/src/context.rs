//! Optional next-token hints. Keep the recurrent model off the keystroke worker.
mod runtime;
use ime_core::Language;
use std::{io::Read, path::Path};
use unicode_categories::UnicodeCategories;

struct Vocabulary {
    tokens: Vec<Vec<u8>>,
    by_first_byte: [Vec<u32>; 256],
    words: Vec<(usize, String)>,
}

impl Vocabulary {
    fn parse(mut bytes: &[u8]) -> Option<Self> {
        fn integer(bytes: &mut &[u8]) -> Option<usize> {
            let mut value = [0; 4];
            bytes.read_exact(&mut value).ok()?;
            Some(u32::from_le_bytes(value) as usize)
        }

        bytes = bytes.strip_prefix(b"RWKVTOK1")?;
        let count = integer(&mut bytes)?;
        if !(1..=65536).contains(&count) {
            return None;
        }
        let mut tokens = vec![Vec::new(); 65536];
        let mut by_first_byte = std::array::from_fn(|_| Vec::new());
        for _ in 0..count {
            let id = integer(&mut bytes)?;
            let size = integer(&mut bytes)?;
            if !(1..=4096).contains(&size) || !tokens.get(id)?.is_empty() {
                return None;
            }
            let (token, tail) = bytes.split_at_checked(size)?;
            tokens[id] = token.to_vec();
            by_first_byte[token[0] as usize].push(id as u32);
            bytes = tail;
        }
        if !bytes.is_empty() {
            return None;
        }
        for ids in &mut by_first_byte {
            ids.sort_by_key(|&id| std::cmp::Reverse(tokens[id as usize].len()));
        }
        let words = tokens
            .iter()
            .enumerate()
            .filter_map(|(id, token)| {
                let word = std::str::from_utf8(token).ok()?.trim();
                // Match the original UTF-16 character eligibility rules.
                (!word.is_empty()
                    && word.encode_utf16().count() <= 32
                    && word.chars().all(|c| {
                        c.len_utf16() == 1
                            && (c.is_letter() || c.is_number_decimal_digit() || "'-’".contains(c))
                    }))
                .then(|| (id, word.to_owned()))
            })
            .collect();
        Some(Self {
            tokens,
            by_first_byte,
            words,
        })
    }

    fn encode(&self, text: &str) -> Option<Vec<u32>> {
        let mut bytes = text.as_bytes();
        let mut result = Vec::new();
        while let Some(&first) = bytes.first() {
            let &id = self.by_first_byte[first as usize]
                .iter()
                .find(|&&id| bytes.starts_with(&self.tokens[id as usize]))?;
            bytes = &bytes[self.tokens[id as usize].len()..];
            result.push(id);
        }
        Some(result)
    }

    fn rank(&self, logits: &[f32], language: Language, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let limit = limit.min(8);
        let mut best: Vec<(&str, f32)> = Vec::with_capacity(limit + 1);
        for &(id, ref word) in &self.words {
            let score = logits[id];
            if !score.is_finite()
                || (best.len() == limit && best.last().is_some_and(|&(_, s)| score <= s))
            {
                continue;
            }
            let eligible = match language {
                Language::Latin => word.is_ascii(),
                Language::Japanese => {
                    word.contains(|c| matches!(c, '\u{3040}'..='\u{30ff}' | '一'..='\u{9fff}'))
                }
                Language::Chinese => word.contains(|c| matches!(c, '一'..='\u{9fff}')),
                Language::Korean => word.contains(|c| matches!(c, '가'..='힣' | 'ㄱ'..='ㅣ')),
            };
            if !eligible {
                continue;
            }
            if let Some(i) = best.iter().position(|&(text, _)| text == word) {
                if best[i].1 >= score {
                    continue;
                }
                best.remove(i);
            }
            let index = best.partition_point(|&(_, old)| old >= score);
            best.insert(index, (word, score));
            best.truncate(limit);
        }
        best.into_iter().map(|(word, _)| word.to_owned()).collect()
    }
}

pub struct Predictor {
    vocabulary: Vocabulary,
    model: runtime::Model,
    previous: Vec<u32>,
}

impl Predictor {
    pub fn open(weights: &Path, tokenizer: &Path) -> Result<Self, &'static str> {
        let bytes = std::fs::read(tokenizer).map_err(|_| "Cannot read prediction vocabulary")?;
        let vocabulary = Vocabulary::parse(&bytes).ok_or("Invalid prediction vocabulary")?;
        Ok(Self {
            vocabulary,
            model: runtime::Model::open(weights)?,
            previous: Vec::new(),
        })
    }

    pub fn suggest(
        &mut self,
        text: &str,
        language: Language,
        limit: usize,
        mut current: impl FnMut() -> bool,
    ) -> Result<Vec<String>, &'static str> {
        let input = self
            .vocabulary
            .encode(text)
            .ok_or("Missing tokenizer byte fallback")?;
        if input.is_empty() {
            return Ok(Vec::new());
        }
        let start = if input.starts_with(&self.previous) {
            self.previous.len()
        } else {
            0
        };
        // Until every step succeeds, the next request must start from scratch.
        self.previous.clear();
        for (index, &id) in input.iter().enumerate().skip(start) {
            if !current() {
                return Err("Prediction superseded");
            }
            if !self.model.step(id, index == 0, index + 1 == input.len()) {
                return Err("Local prediction inference failed");
            }
        }
        if !current() {
            return Err("Prediction superseded");
        }
        self.previous = input;
        Ok(self.vocabulary.rank(self.model.logits(), language, limit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(entries: &[(u32, &[u8])]) -> Vec<u8> {
        let mut result = b"RWKVTOK1".to_vec();
        result.extend((entries.len() as u32).to_le_bytes());
        for &(id, token) in entries {
            result.extend(id.to_le_bytes());
            result.extend((token.len() as u32).to_le_bytes());
            result.extend(token);
        }
        result
    }

    #[test]
    fn longest_match_and_malformed_vocabularies() {
        let bytes = fixture(&[(1, b"a"), (2, b"aa"), (3, b"b")]);
        let vocab = Vocabulary::parse(&bytes).unwrap();
        assert_eq!(vocab.encode("aaab"), Some(vec![2, 1, 3]));
        assert_eq!(vocab.encode("c"), None);
        assert!(Vocabulary::parse(&bytes[..bytes.len() - 1]).is_none());
        assert!(Vocabulary::parse(&fixture(&[(1, b"a"), (1, b"b")])).is_none());
        assert!(Vocabulary::parse(&fixture(&[(65536, b"a")])).is_none());
        assert!(Vocabulary::parse(&fixture(&[(0, b"")])).is_none());
    }

    #[test]
    fn stable_unique_hints_use_highest_finite_score() {
        let vocab = Vocabulary::parse(&fixture(&[
            (0, b" hello"),
            (1, b"world"),
            (2, b"hello"),
            (3, b"tie"),
            (4, b"skip"),
            (5, "日".as_bytes()),
            (6, "かな".as_bytes()),
            (7, "한".as_bytes()),
        ]))
        .unwrap();
        let scores = [1., 2., 3., 2., f32::NAN, 5., 6., 7.];
        assert_eq!(
            vocab.rank(&scores, Language::Latin, 3),
            ["hello", "world", "tie"]
        );
        assert!(vocab.rank(&scores, Language::Latin, 0).is_empty());
        assert_eq!(vocab.rank(&scores, Language::Japanese, 3), ["かな", "日"]);
        assert_eq!(vocab.rank(&scores, Language::Chinese, 3), ["日"]);
        assert_eq!(vocab.rank(&scores, Language::Korean, 3), ["한"]);
    }

    #[test]
    #[ignore = "requires the optional model and host librwkv.so"]
    fn local_model_reuses_prefix_and_recovers_after_cancellation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../models/prediction");
        let mut predictor = Predictor::open(
            &root.join("rwkv7-g1d-0.1b-q5_1.bin"),
            &root.join("tokenizer.bin"),
        )
        .unwrap();
        for (language, text) in [
            (Language::Latin, "I would like to"),
            (Language::Japanese, "今日はとてもいい"),
            (Language::Chinese, "今天天气很好，我们"),
        ] {
            let expected = predictor.suggest(text, language, 3, || true).unwrap();
            assert_eq!(expected.len(), 3);
            assert_eq!(
                predictor.suggest(text, language, 3, || true).unwrap(),
                expected
            );
            let mut calls = 0;
            assert_eq!(
                predictor.suggest(
                    "A completely different sentence with enough tokens",
                    language,
                    3,
                    || {
                        calls += 1;
                        calls < 3
                    }
                ),
                Err("Prediction superseded")
            );
            assert_eq!(
                predictor.suggest(text, language, 3, || true).unwrap(),
                expected
            );
            if language == Language::Latin {
                assert!(
                    expected
                        .iter()
                        .any(|hint| matches!(hint.as_str(), "know" | "be" | "see"))
                );
                predictor.suggest("I would", language, 3, || true).unwrap();
                assert_eq!(
                    predictor.suggest(text, language, 3, || true).unwrap(),
                    expected
                );
            }
        }
    }
}
