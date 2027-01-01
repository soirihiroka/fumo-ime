//! Replay genuine held-out gesture traces, without ground-truth hints.
//!
//! cargo run --release -p ime-latin --example evaluate_real_swipes --
//!   DATASET.jsonl FUTO_LAYOUT.json OUTPUT.jsonl [EXPORT_LEXICON.tsv]
//! Inputs/outputs belong in ignored research directories, never shipped assets.
use ime_core::{Action, EngineSettings, Session, SwipePoint, SwipeStroke};
use ime_latin::{KeyGeometry, KeyboardGeometry, LatinDictionary, LatinEngine};
use ime_session::Engine;
use serde_json::{Value, json};
use std::{
    io::{BufRead, Write},
    path::Path,
    time::Instant,
};
fn canonical(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.to_lowercase()
        .nfc()
        .collect::<String>()
        .trim_matches(|c| ".,!?:;()[]{}\"“”".contains(c))
        .to_owned()
}
fn number(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(f64::NAN)
}
fn invalid(row: &Value, unicode: bool) -> Option<&'static str> {
    let word = row["word"].as_str().unwrap_or("");
    let letters = word
        .to_lowercase()
        .chars()
        .filter(|c| {
            if unicode {
                c.is_alphabetic()
            } else {
                c.is_ascii_lowercase()
            }
        })
        .count();
    if number(row, "distance") > 1000. {
        return Some("skip-sentinel");
    }
    if !(2..=30).contains(&letters) {
        return Some("non-glide-word-length");
    }
    let Some(points) = row["data"].as_array() else {
        return Some("insufficient-points");
    };
    if points.len() < 4 {
        return Some("insufficient-points");
    }
    if points.iter().any(|p| {
        [number(p, "t"), number(p, "x"), number(p, "y")]
            .iter()
            .any(|x| !x.is_finite())
    }) {
        return Some("nonfinite");
    }
    if points.iter().any(|p| {
        number(p, "x") < -0.5
            || number(p, "x") > 1.5
            || number(p, "y") < -0.5
            || number(p, "y") > 1.5
    }) {
        return Some("out-of-bounds");
    }
    let duration = number(points.last().unwrap(), "t") - number(points.first().unwrap(), "t");
    if duration <= 0. || duration > 20000. {
        return Some("duration");
    }
    None
}
fn geometry(layout: &Value, width: f32, height: f32) -> KeyboardGeometry {
    KeyboardGeometry {
        keys: layout["keys"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|k| {
                let mut chars = k["letter"].as_str()?.chars();
                let c = chars.next()?;
                if chars.next().is_some() || !c.is_alphabetic() && c != '\'' {
                    return None;
                }
                Some(KeyGeometry {
                    key: ime_key::Key::from_char(c),
                    x: ((number(k, "cx") - number(k, "rx")) as f32) * width,
                    y: ((number(k, "cy") - number(k, "ry")) as f32) * height,
                    width: 2. * number(k, "rx") as f32 * width,
                    height: 2. * number(k, "ry") as f32 * height,
                })
            })
            .collect(),
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        return Err("expected DATASET LAYOUT OUTPUT [EXPORT_LEXICON]".into());
    }
    let layout: Value = serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let tag = args
        .windows(2)
        .find(|pair| pair[0] == "--locale")
        .map_or("en-US", |pair| pair[1].as_str());
    let locale: ime_core::Locale = tag.parse()?;
    let bytes = args
        .windows(2)
        .find(|pair| pair[0] == "--dictionary")
        .map(|pair| std::fs::read(&pair[1]))
        .transpose()?;
    let dictionary = LatinDictionary::from_static_compiled(if let Some(bytes) = bytes {
        Box::leak(bytes.into_boxed_slice())
    } else {
        include_bytes!("../../../data/latin-dictionaries/en.bin")
    });
    let entries = dictionary.entries();
    let vocabulary: std::collections::HashSet<_> = entries
        .iter()
        .filter(|e| !e.not_a_word)
        .map(|e| canonical(&e.word))
        .collect();
    if let Some(path) = args.get(3).filter(|p| !p.starts_with("--")) {
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut sorted: Vec<_> = entries.iter().filter(|e| !e.not_a_word).collect();
        sorted.sort_by(|a, b| a.word.cmp(&b.word));
        for e in sorted {
            writeln!(file, "{}\t{}", e.word, e.frequency)?;
        }
    }
    let mut engine = LatinEngine::for_locale(&locale, None)?;
    let history = args
        .windows(2)
        .find(|pair| pair[0] == "--history")
        .map(|pair| pair[1].as_str());
    let personalized = history.is_some() || args.iter().any(|arg| arg == "--empty-personalization");
    if let Some(history) = history {
        for line in std::io::BufReader::new(std::fs::File::open(history)?)
            .lines()
            .take(400)
        {
            let row: Value = serde_json::from_str(&line?)?;
            let word = canonical(row["word"].as_str().unwrap_or(""));
            if (2..=30).contains(&word.chars().count())
                && word
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, '\'' | '’'))
            {
                engine.user_dictionary().learn_word(&locale, "", &word);
            }
        }
    }
    engine.configure(EngineSettings {
        candidate_count: 10,
        personalized_suggestions: personalized,
        auto_correction: false,
        block_potentially_offensive: false,
        lowercase_suggestions: true,
        ..Default::default()
    });
    let mut output = std::io::BufWriter::new(std::fs::File::create(Path::new(&args[2]))?);
    let file = std::io::BufReader::new(std::fs::File::open(&args[0])?);
    for (index, line) in file.lines().enumerate() {
        let row: Value = serde_json::from_str(&line?)?;
        let target = canonical(row["word"].as_str().unwrap_or(""));
        let reason = invalid(&row, locale.id.language.as_str() != "en");
        let mut candidates = Vec::new();
        let mut elapsed = 0.;
        let mut compacted = false;
        let mut seed = String::new();
        if reason.is_none() {
            let width = 1000.;
            let height =
                width * number(&row, "canvas_height") as f32 / number(&row, "canvas_width") as f32;
            let per_row = if row["key_geometry"].is_array() {
                Some(json!({"keys":row["key_geometry"]}))
            } else {
                None
            };
            let geometry = geometry(per_row.as_ref().unwrap_or(&layout), width, height);
            let source = row["data"].as_array().unwrap();
            let mut sorted = source.iter().collect::<Vec<_>>();
            sorted.sort_by(|a, b| number(a, "t").total_cmp(&number(b, "t")));
            let origin = number(sorted[0], "t");
            let mut points = Vec::new();
            for p in sorted {
                if points.len() == 256 {
                    points = points.into_iter().step_by(2).collect();
                    compacted = true;
                }
                points.push(SwipePoint {
                    x: number(p, "x") as f32 * width,
                    y: number(p, "y") as f32 * height,
                    time: (number(p, "t") - origin).max(0.).round() as u64,
                });
            }
            let first = points[0];
            let key = geometry
                .keys
                .iter()
                .min_by(|a, b| {
                    let dist = |k: &KeyGeometry| {
                        (k.x + k.width / 2. - first.x).powi(2)
                            + (k.y + k.height / 2. - first.y).powi(2)
                    };
                    dist(a).total_cmp(&dist(b))
                })
                .unwrap();
            seed.push(key.key.to_char().unwrap());
            engine.update_geometry(geometry);
            engine.start(Session {
                locale: locale.clone(),
                private_mode: !personalized,
                ..Default::default()
            });
            let began = Instant::now();
            let update = engine.process(Action::Swipe {
                strokes: vec![SwipeStroke {
                    id: index as u64 + 1,
                    text: seed.clone(),
                    points,
                    sliding: true,
                    finished: true,
                }],
            });
            elapsed = began.elapsed().as_secs_f64() * 1000.;
            candidates = update
                .candidates
                .into_iter()
                .map(|c| canonical(&c.text))
                .collect();
        }
        serde_json::to_writer(
            &mut output,
            &json!({"index":index,"id":row["id"],"session":row["session"],"target":target,"raw_target":row["word"],"valid":reason.is_none(),"invalid_reason":reason,"in_lexicon":vocabulary.contains(&target),"candidates":candidates,"latency_ms":elapsed,"compacted":compacted,"observed_start_key":seed}),
        )?;
        writeln!(output)?;
        if index % 250 == 0 {
            eprintln!("replayed {index} traces");
        }
    }
    output.flush()?;
    Ok(())
}
