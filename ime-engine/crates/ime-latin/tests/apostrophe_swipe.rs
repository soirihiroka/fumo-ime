use ime_core::{Action, Session, SwipePoint, SwipeStroke};
use ime_key::Key;
use ime_latin::{KeyGeometry, KeyboardGeometry, LatinEngine};
use ime_session::Engine;

fn geometry() -> KeyboardGeometry {
    let mut geometry = KeyboardGeometry::qwerty();
    geometry.keys.push(KeyGeometry {
        key: Key::from_char('\''),
        x: 9.5,
        y: 1.,
        width: 0.5,
        height: 1.,
    });
    geometry
}

fn stroke(id: u64, text: &str, start: u64, sliding: bool) -> SwipeStroke {
    let geometry = geometry();
    SwipeStroke {
        id,
        text: text.chars().next().unwrap().to_string(),
        sliding,
        finished: true,
        points: text
            .chars()
            .enumerate()
            .map(|(i, letter)| {
                let key = geometry
                    .keys
                    .iter()
                    .find(|k| k.key.to_char() == Some(letter))
                    .unwrap();
                SwipePoint {
                    x: key.x + key.width / 2.,
                    y: key.y + key.height / 2.,
                    time: start + i as u64 * 100,
                }
            })
            .collect(),
    }
}

#[test]
fn single_finger_can_visit_apostrophe_or_leave_it_implicit() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.update_geometry(geometry());
    for word in [
        "can't", "don't", "isn't", "it's", "you're", "we're", "let's",
    ] {
        engine.start(Session::default());
        let explicit = engine.process(Action::Swipe {
            strokes: vec![stroke(1, word, 100, true)],
        });
        assert_eq!(
            explicit.composition.text, word,
            "explicit {word}: {:?}",
            explicit.candidates
        );
        engine.start(Session::default());
        let implicit = engine.process(Action::Swipe {
            strokes: vec![stroke(1, &word.replace('\'', ""), 100, true)],
        });
        assert!(
            implicit.composition.text == word || implicit.candidates.iter().any(|c| c.text == word),
            "implicit {word}: {:?}",
            implicit.candidates
        );
    }
}

#[test]
fn second_finger_can_tap_apostrophe_into_the_same_swiped_word() {
    let mut engine = LatinEngine::bundled(None).unwrap();
    engine.update_geometry(geometry());
    engine.start(Session::default());
    let update = engine.process(Action::Swipe {
        strokes: vec![stroke(1, "cant", 100, true), stroke(2, "'", 350, false)],
    });
    assert_eq!(update.composition.text, "can't", "{:?}", update.candidates);
}
