//! Fresh-process selected-locale construction, first input and glide audit.
use ime_core::{Action, EngineSettings, Locale, Session, SwipePoint, SwipeStroke};
use ime_latin::{KeyboardGeometry, LatinEngine};
use ime_session::Engine;
use std::time::Instant;
fn physical_geometry(locale: &Locale) -> KeyboardGeometry {
    use ime_layout::{Arrangement, LayoutAction, LayoutRequest, Page};
    let arrangement = match locale.id.language.as_str() {
        "de" => Arrangement::Qwertz,
        "fr" => Arrangement::Azerty,
        "ru" | "sr" => Arrangement::Cyrillic,
        _ => Arrangement::Qwerty,
    };
    let layout = ime_layout::resolve_layout(LayoutRequest {
        locale: locale.clone(),
        arrangement,
        page: Page::Letters,
        uppercase: false,
        editor: ime_core::EditorKind::Text,
    });
    let keys: Vec<_> = layout.rows.iter().flatten().collect();
    KeyboardGeometry {
        keys: ime_layout::geometry(layout.clone(), 411., 56., false)
            .into_iter()
            .filter_map(|key| {
                let LayoutAction::Input(Action::Text { text, .. }) =
                    &keys[key.index as usize].action
                else {
                    return None;
                };
                let mut chars = text.chars();
                let c = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                Some(ime_latin::KeyGeometry {
                    key: ime_key::Key::from_char(c),
                    x: key.bounds.left,
                    y: key.bounds.top,
                    width: key.bounds.right - key.bounds.left,
                    height: key.bounds.bottom - key.bounds.top,
                })
            })
            .collect(),
    }
}
fn folded(c: char) -> char {
    use unicode_normalization::UnicodeNormalization;
    if c == '’' {
        return '\'';
    }
    c.to_lowercase()
        .next()
        .unwrap_or(c)
        .to_string()
        .nfd()
        .next()
        .unwrap_or(c)
}
fn physical_key(c: char, geometry: &KeyboardGeometry) -> Option<&ime_latin::KeyGeometry> {
    geometry
        .keys
        .iter()
        .find(|key| key.key.to_char() == Some(c))
        .or_else(|| {
            geometry
                .keys
                .iter()
                .find(|key| key.key.to_char().map(folded) == Some(folded(c)))
        })
}
fn input(c: char, positioned: bool, geometry: &KeyboardGeometry) -> Action {
    if positioned && let Some(key) = physical_key(c, geometry) {
        return Action::Text {
            text: c.to_string(),
            x: (key.x + key.width / 2.).round() as i32,
            y: (key.y + key.height / 2.).round() as i32,
        };
    }
    Action::text(c.to_string())
}
fn interpolate_points(points: &[SwipePoint], count: usize) -> Vec<SwipePoint> {
    assert!(
        (2..=257).contains(&count),
        "--samples must be between2 and257"
    );
    assert!(!points.is_empty());
    let first = points.first().unwrap();
    let last = points.last().unwrap();
    (0..count)
        .map(|i| {
            if i == 0 {
                return *first;
            }
            if i + 1 == count {
                return *last;
            }
            let position = (points.len() - 1) as f32 * i as f32 / (count - 1) as f32;
            let left = position.floor() as usize;
            let right = (left + 1).min(points.len() - 1);
            let t = position - left as f32;
            SwipePoint {
                x: points[left].x + (points[right].x - points[left].x) * t,
                y: points[left].y + (points[right].y - points[left].y) * t,
                time: first.time
                    + ((last.time - first.time) as u128 * i as u128 / (count - 1) as u128) as u64,
            }
        })
        .collect()
}
pub fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let tag = args.first().cloned().unwrap_or("en-US".into());
    let incremental = args.iter().any(|arg| arg == "--incremental");
    let positioned = args.iter().any(|arg| arg == "--positioned");
    let samples = args.iter().position(|arg| arg == "--samples").map(|at| {
        args.get(at + 1)
            .expect("--samples requires a count")
            .parse::<usize>()
            .expect("invalid sample count")
    });
    let locale: Locale = tag.parse().unwrap();
    let default_word = match locale.id.language.as_str() {
        "de" => "hallo",
        "es" => "hola",
        "fr" => "bonjour",
        "it" => "ciao",
        "pt" => "obrigado",
        "ru" => "привет",
        "cs" => "ahoj",
        "da" | "nb" | "no" => "verden",
        "el" => "καλημέρα",
        "fi" => "kiitos",
        "hr" | "sl" => "hvala",
        "lt" => "labas",
        "lv" => "paldies",
        "nl" => "bedankt",
        "pl" => "dziękuję",
        "ro" => "mulțumesc",
        "sr" => "хвала",
        "sv" => "tack",
        "tr" => "merhaba",
        _ => "keyboard",
    };
    let word = args
        .get(1)
        .filter(|arg| !arg.starts_with("--"))
        .map_or(default_word, String::as_str);
    let began = Instant::now();
    let _ = ime_emoji::expression_suggestions("warmup", 1);
    let common = began.elapsed();
    let began = Instant::now();
    let mut engine = LatinEngine::for_locale(&locale, None).unwrap();
    let construct = began.elapsed();
    let geometry = physical_geometry(&locale);
    engine.update_geometry(geometry.clone());
    let began = Instant::now();
    let (_, data) = ime_latin::bundled_key_prediction_model_data(&locale);
    let model: ime_prediction::CharNGramModel = rmp_serde::from_slice(data).unwrap();
    assert!(!model.probabilities("").is_empty());
    let prior = began.elapsed();
    engine.configure(EngineSettings {
        candidate_count: 48,
        personalized_suggestions: false,
        auto_correction: false,
        ..Default::default()
    });
    let session = Session {
        locale: locale.clone(),
        private_mode: true,
        ..Default::default()
    };
    let began = Instant::now();
    engine.start(session.clone());
    let start = began.elapsed();
    let first = word.chars().next().unwrap();
    let began = Instant::now();
    let update = engine.process(input(first, positioned, &geometry));
    let first_key = began.elapsed();
    assert_eq!(update.composition.text, first.to_string());
    let began = Instant::now();
    let mut incremental_us = vec![first_key.as_micros()];
    if incremental {
        for c in word.chars().skip(1) {
            let key_began = Instant::now();
            engine.process(input(c, positioned, &geometry));
            incremental_us.push(key_began.elapsed().as_micros());
        }
    } else {
        engine.process(Action::text(word.strip_prefix(first).unwrap()));
    }
    let remaining = began.elapsed();
    if word == default_word {
        assert!(engine.spellcheck(word, 8).valid, "missing{tag}/{word}");
    }
    let began = Instant::now();
    engine.process(Action::Space);
    let commit = began.elapsed();
    let mut glide_us = 0;
    if word.chars().all(|c| {
        geometry
            .keys
            .iter()
            .any(|key| key.key.to_char().map(folded) == Some(folded(c)))
    }) && !args.iter().any(|arg| arg == "--typing-only")
    {
        engine.start(session);
        engine.update_geometry(geometry.clone());
        let points: Vec<_> = word
            .chars()
            .enumerate()
            .map(|(i, c)| {
                let key = physical_key(c, &geometry).unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: 100 + i as u64 * 90,
                }
            })
            .collect();
        let points = samples.map_or_else(
            || points.clone(),
            |count| interpolate_points(&points, count),
        );
        println!(
            "Latin trace {tag}/{word}: samples={} first_time={} last_time={}",
            points.len(),
            points.first().unwrap().time,
            points.last().unwrap().time
        );
        let began = Instant::now();
        let update = engine.process(Action::Swipe {
            strokes: vec![SwipeStroke {
                id: 1,
                points,
                text: first.to_string(),
                sliding: true,
                finished: true,
            }],
        });
        glide_us = began.elapsed().as_micros();
        println!(
            "Latin glide {tag}/{word}: composition={:?} candidates={:?}",
            update.composition.text,
            update
                .candidates
                .iter()
                .map(|candidate| candidate.text.as_str())
                .collect::<Vec<_>>()
        );
    }
    if incremental {
        println!("Latin incremental {tag}/{word}: {incremental_us:?}");
    }
    println!(
        "Latin cold {tag}: common_us={} construct_us={} prior_us={} start_us={} first_key_us={} remaining_us={} commit_us={} first_glide_us={}",
        common.as_micros(),
        construct.as_micros(),
        prior.as_micros(),
        start.as_micros(),
        first_key.as_micros(),
        remaining.as_micros(),
        commit.as_micros(),
        glide_us
    );
}
