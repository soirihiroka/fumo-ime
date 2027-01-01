use crate::{JapaneseLexicon, JapaneseWord, transform_japanese};
use ime_candidates::rank;
use ime_core::{JapaneseMode, Locale};
use ime_dictionary::UserDictionary;
use ime_search::{Edge, Path, search};

#[derive(Clone)]
pub(crate) struct Clause {
    pub choices: Vec<JapaneseWord>,
    // The editor's chosen text is independent of the current ranked alternatives.
    pub selected: JapaneseWord,
}
impl Clause {
    pub fn word(&self) -> &JapaneseWord {
        &self.selected
    }
}

pub(crate) fn candidates(
    lexicon: &JapaneseLexicon,
    user: &UserDictionary,
    locale: &Locale,
    private: bool,
    reading: &str,
) -> Vec<JapaneseWord> {
    let stored = user
        .entries(locale, !private)
        .filter(|e| e.reading == reading)
        .map(|e| JapaneseWord {
            text: e.text.clone(),
            reading: e.reading.clone(),
            left_pos: e.left_pos,
            right_pos: e.right_pos,
            frequency: if e.learned {
                600 + e.use_count.min(399) as i32
            } else {
                500 + e.use_count.min(99) as i32
            },
            annotation: if e.learned { "learned" } else { "user" }.into(),
        });
    let mut out: Vec<_> = stored.chain(lexicon.exact(reading)).collect();
    out.push(JapaneseWord::pseudo(reading.into(), reading.into(), -100));
    for (mode, score) in [
        (JapaneseMode::Katakana, -101),
        (JapaneseMode::HalfKatakana, -102),
    ] {
        let text = transform_japanese(reading, mode);
        if text != reading {
            out.push(JapaneseWord::pseudo(text, reading.into(), score))
        }
    }
    if reading.chars().all(|c| c.is_ascii_digit())
        && let Ok(n) = reading.parse::<u64>()
    {
        out.push(JapaneseWord::pseudo(format_number(n), reading.into(), -103));
        out.push(JapaneseWord::pseudo(
            number_kanji(reading),
            reading.into(),
            -104,
        ));
    }
    rank(
        &mut out,
        usize::MAX,
        |a, b| b.frequency.cmp(&a.frequency),
        |word| word.text.clone(),
    );
    out
}
pub(crate) fn segment(
    lexicon: &JapaneseLexicon,
    user: &UserDictionary,
    locale: &Locale,
    private: bool,
    reading: &str,
) -> Vec<Clause> {
    let paths = reading_paths(lexicon, user, locale, private, reading, 32, false);
    let words = paths
        .into_iter()
        .next()
        .map(|path| path.values)
        .unwrap_or_else(|| {
            reading
                .chars()
                .map(|ch| JapaneseWord::pseudo(ch.to_string(), ch.to_string(), 0))
                .collect()
        });
    words
        .into_iter()
        .map(|word| {
            let choices = candidates(lexicon, user, locale, private, &word.reading);
            Clause {
                choices,
                selected: word,
            }
        })
        .collect()
}
/// Japanese lexical edges use the same bounded segmentation search as Pinyin.
/// Both live prediction and explicit conversion consume these paths.
fn reading_paths(
    lexicon: &JapaneseLexicon,
    user: &UserDictionary,
    locale: &Locale,
    private: bool,
    reading: &str,
    limit: usize,
    predictive: bool,
) -> Vec<Path<JapaneseWord>> {
    let bounds: Vec<_> = reading
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(reading.len()))
        .collect();
    let length = bounds.len() - 1;
    search(
        length,
        limit.max(1),
        |start| {
            let mut edges = Vec::new();
            for end in start + 1..=length.min(start + 20) {
                let key = &reading[bounds[start]..bounds[end]];
                let mut words = candidates(lexicon, user, locale, private, key);
                words.retain(|word| word.frequency >= 0);
                if words.is_empty() && end == start + 1 {
                    words.push(JapaneseWord::pseudo(key.into(), key.into(), 0));
                }
                edges.extend(words.into_iter().map(|word| Edge {
                    end,
                    score: f64::from(word.frequency - 1000),
                    value: word,
                }));
            }
            if predictive && start > 0 {
                let tail = &reading[bounds[start]..];
                edges.extend(
                    lexicon
                        .predict(tail, limit)
                        .into_iter()
                        .filter(|word| word.reading != tail)
                        .map(|word| Edge {
                            end: length,
                            score: f64::from(word.frequency - 1100),
                            value: word,
                        }),
                );
            }
            edges
        },
        |previous: Option<&JapaneseWord>, word| {
            // The inherited POS table does not enumerate every productive compound.
            // Penalize an unfamiliar join instead of making the phrase impossible.
            Some(
                if previous
                    .is_none_or(|previous| lexicon.connects(previous.right_pos, word.left_pos))
                {
                    0.0
                } else {
                    -300.0
                },
            )
        },
    )
}

pub(crate) fn phrase_candidates(
    lexicon: &JapaneseLexicon,
    user: &UserDictionary,
    locale: &Locale,
    private: bool,
    reading: &str,
    limit: usize,
) -> Vec<JapaneseWord> {
    reading_paths(lexicon, user, locale, private, reading, limit, true)
        .into_iter()
        .filter(|path| path.values.len() > 1)
        .map(|path| JapaneseWord {
            text: path.values.iter().map(|word| word.text.as_str()).collect(),
            reading: path
                .values
                .iter()
                .map(|word| word.reading.as_str())
                .collect(),
            left_pos: path.values.first().unwrap().left_pos,
            right_pos: path.values.last().unwrap().right_pos,
            frequency: path.values.iter().map(|word| word.frequency).sum::<i32>()
                / path.values.len() as i32,
            annotation: if path.values.iter().any(|word| word.annotation == "literal") {
                "literal".into()
            } else {
                String::new()
            },
        })
        .collect()
}

fn format_number(value: u64) -> String {
    let chars = value.to_string().chars().rev().collect::<Vec<_>>();
    chars
        .chunks(3)
        .map(|c| c.iter().rev().collect::<String>())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(",")
}
fn number_kanji(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            "〇一二三四五六七八九"
                .chars()
                .nth(c.to_digit(10).unwrap() as usize)
                .unwrap()
        })
        .collect()
}
