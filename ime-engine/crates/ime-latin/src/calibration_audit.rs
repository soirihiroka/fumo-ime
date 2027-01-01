//! Reproducible, opt-in real-data ranking audit; never part of production code.
use crate::{KeyGeometry, KeyboardGeometry, LatinEngine, neural};
use ime_core::{Action, EngineSettings, Session, SwipePoint, SwipeStroke};
use ime_session::Engine;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{BufRead, Write},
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
    v[key].as_f64().unwrap()
}
fn rows(path: &str) -> Vec<Value> {
    std::io::BufReader::new(std::fs::File::open(path).unwrap())
        .lines()
        .map(|l| serde_json::from_str(&l.unwrap()).unwrap())
        .collect()
}
#[test]
#[ignore = "requires frozen real trace files and pinned CPU ORT; see FUMO_CALIBRATION_* environment"]
fn heldout_zero_prior_and_training_only_history() {
    let input = rows(&std::env::var("FUMO_CALIBRATION_INPUT").unwrap());
    let baseline = rows(&std::env::var("FUMO_CALIBRATION_BASELINE").unwrap());
    let development = rows(&std::env::var("FUMO_CALIBRATION_DEVELOPMENT").unwrap());
    let layout: Value = serde_json::from_slice(
        &std::fs::read(std::env::var("FUMO_CALIBRATION_LAYOUT").unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(input.len(), baseline.len());
    let test_sessions: HashSet<_> = input.iter().filter_map(|r| r["session"].as_str()).collect();
    assert!(
        development
            .iter()
            .filter_map(|r| r["session"].as_str())
            .all(|s| !test_sessions.contains(s)),
        "participant/session leakage"
    );
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.configure(EngineSettings {
        candidate_count: 10,
        block_potentially_offensive: false,
        personalized_suggestions: true,
        lowercase_suggestions: true,
        ..Default::default()
    });
    let locale = Session::default().locale;
    // Real development text only, not held-out labels. Fixed before evaluation.
    let mut trained = 0;
    for row in development.iter().take(400) {
        let word = canonical(row["word"].as_str().unwrap());
        if word.chars().count() >= 2
            && word.chars().count() <= 30
            && word
                .chars()
                .all(|c| c.is_alphabetic() || matches!(c, '\'' | '’'))
        {
            engine.user_dictionary().learn_word(&locale, "", &word);
            trained += 1;
        }
    }
    let mut empty_engine = LatinEngine::bundled(None).unwrap();
    empty_engine.configure(EngineSettings {
        candidate_count: 10,
        block_potentially_offensive: false,
        personalized_suggestions: true,
        lowercase_suggestions: true,
        ..Default::default()
    });
    let mut output = std::io::BufWriter::new(
        std::fs::File::create(std::env::var("FUMO_CALIBRATION_OUTPUT").unwrap()).unwrap(),
    );
    let dictionary =
        crate::packed::PackedDictionary::new(ime_data::bytes!("latin-dictionaries/en.bin"));
    let mut valid = 0;
    let mut changed = 0;
    for (index, (row, old)) in input.iter().zip(&baseline).enumerate() {
        if old["valid"] != true {
            continue;
        }
        let target = canonical(row["word"].as_str().unwrap());
        let width = 1000_f32;
        let height =
            width * number(row, "canvas_height") as f32 / number(row, "canvas_width") as f32;
        let geometry = KeyboardGeometry {
            keys: layout["keys"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|k| {
                    let c = k["letter"].as_str()?.chars().next()?;
                    if !c.is_alphabetic() {
                        return None;
                    }
                    Some(KeyGeometry {
                        key: ime_key::Key::from_char(c),
                        x: (number(k, "cx") - number(k, "rx")) as f32 * width,
                        y: (number(k, "cy") - number(k, "ry")) as f32 * height,
                        width: 2. * number(k, "rx") as f32 * width,
                        height: 2. * number(k, "ry") as f32 * height,
                    })
                })
                .collect(),
        };
        let mut points = row["data"].as_array().unwrap().iter().collect::<Vec<_>>();
        points.sort_by(|a, b| number(a, "t").total_cmp(&number(b, "t")));
        let origin = number(points[0], "t");
        let mut observed = Vec::new();
        for p in points {
            if observed.len() == 256 {
                observed = observed.into_iter().step_by(2).collect();
            }
            observed.push(SwipePoint {
                x: number(p, "x") as f32 * width,
                y: number(p, "y") as f32 * height,
                time: (number(p, "t") - origin).max(0.).round() as u64,
            });
        }
        let first = observed[0];
        let nearest = geometry
            .keys
            .iter()
            .min_by(|a, b| {
                let distance = |k: &KeyGeometry| {
                    (k.x + k.width / 2. - first.x).powi(2) + (k.y + k.height / 2. - first.y).powi(2)
                };
                distance(a).total_cmp(&distance(b))
            })
            .unwrap();
        let stroke = SwipeStroke {
            id: index as u64 + 1,
            text: nearest.key.to_char().unwrap().to_string(),
            points: observed,
            sliding: true,
            finished: true,
        };
        let result = neural::decode(&stroke, &geometry, &dictionary, false, 10, &locale)
            .expect("actual NN inference");
        let raw = result
            .ranked
            .iter()
            .map(|(id, _)| canonical(dictionary.entry(*id).word))
            .collect::<Vec<_>>();
        let mut full = result
            .ranked
            .iter()
            .map(|(id, _)| {
                let e = dictionary.entry(*id);
                (
                    canonical(e.word),
                    result.evidence.score(e.word, e.frequency).unwrap(),
                )
            })
            .collect::<Vec<_>>();
        full.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        let full = full.into_iter().map(|(word, _)| word).collect::<Vec<_>>();
        engine.update_geometry(geometry.clone());
        engine.start(Session {
            private_mode: true,
            ..Default::default()
        });
        let empty = engine
            .process(Action::Swipe {
                strokes: vec![stroke.clone()],
            })
            .candidates
            .into_iter()
            .map(|c| canonical(&c.text))
            .collect::<Vec<_>>();
        empty_engine.update_geometry(geometry);
        empty_engine.start(Session::default());
        let empty_on = empty_engine
            .process(Action::Swipe {
                strokes: vec![stroke.clone()],
            })
            .candidates
            .into_iter()
            .map(|c| canonical(&c.text))
            .collect::<Vec<_>>();
        assert_eq!(
            empty, empty_on,
            "empty history must preserve all displayed candidates at {index}"
        );
        engine.start(Session::default());
        let history = engine
            .process(Action::Swipe {
                strokes: vec![stroke],
            })
            .candidates
            .into_iter()
            .map(|c| canonical(&c.text))
            .collect::<Vec<_>>();
        valid += 1;
        changed += usize::from(raw != full);
        serde_json::to_writer(&mut output,&json!({"index":index,"id":row["id"],"target":target,"raw_beam":raw,"full_ctc_zero_prior":full,"private_displayed":empty,"empty_on_displayed":empty_on,"training_only_history":history})).unwrap();
        writeln!(output).unwrap();
    }
    output.flush().unwrap();
    eprintln!("CTC_CALIBRATION valid={valid} changed_orders={changed} training_tokens={trained}");
    assert_eq!(valid, 1892);
}
