use super::*;

#[test]
fn enter_semantics_follow_the_editor_action_and_custom_label() {
    let mut configuration = config();
    configuration.style.enter_kind = "SEARCH".into();
    let mut scene = Scene::new(configuration.clone(), 411.);
    assert!(scene.key_nodes().iter().any(|n| n.label == "Search"));
    assert!(!scene.key_nodes().iter().any(|n| n.label == "Enter"));
    configuration.style.enter_label = "Find next".into();
    scene.configure(configuration, 411.);
    assert!(scene.key_nodes().iter().any(|n| n.label == "Find next"));
}
#[test]
fn japanese_space_taps_use_native_context_request_without_changing_scrub_identity() {
    for arrangement in [
        Arrangement::Kana12,
        Arrangement::Gojuon,
        Arrangement::Qwerty,
    ] {
        let mut c = config();
        c.request.locale = "ja-JP".parse().unwrap();
        c.request.arrangement = arrangement;
        let mut scene = Scene::new(c, 411.);
        let node = scene
            .key_nodes()
            .into_iter()
            .find(|node| node.label == "Space")
            .unwrap();
        let events = scene.activate(node.id, false);
        let token = events
            .iter()
            .find_map(|event| {
                if let Notification::Swipe(token, _) = event {
                    Some(*token)
                } else {
                    None
                }
            })
            .expect("native contextual request");
        let request = inputs().lock().unwrap().remove(&token).unwrap();
        assert_eq!(request.generation, 10);
        assert!(matches!(
            request.request,
            ime_engine::Request::JapaneseSpace
        ));
        let index = (node.id - 1) as usize;
        let b = scene.geometry[index].bounds;
        let x = (b.left + b.right) / 2.;
        let y = (b.top + b.bottom) / 2.;
        scene.pointer(
            PointerEvent::Down {
                id: 50,
                x,
                y,
                time: 100,
            },
            100,
        );
        let tap = scene.pointer(
            PointerEvent::Up {
                id: 50,
                x,
                y,
                time: 130,
            },
            130,
        );
        let token = tap
            .iter()
            .find_map(|event| {
                if let Notification::Swipe(token, _) = event {
                    Some(*token)
                } else {
                    None
                }
            })
            .expect("physical native contextual request");
        assert!(matches!(
            inputs().lock().unwrap().remove(&token).unwrap().request,
            ime_engine::Request::JapaneseSpace
        ));
        scene.pointer(
            PointerEvent::Down {
                id: 51,
                x,
                y,
                time: 200,
            },
            200,
        );
        let drag = scene.pointer(
            PointerEvent::Move {
                id: 51,
                x: x - 37.,
                y,
                time: 240,
            },
            240,
        );
        assert!(drag.iter().any(|event|matches!(event,Notification::Layout(LayoutAction::MoveTextCursor{delta}) if *delta<0)));
        assert!(
            scene
                .pointer(
                    PointerEvent::Up {
                        id: 51,
                        x: x - 37.,
                        y,
                        time: 260
                    },
                    260
                )
                .iter()
                .all(|event| !matches!(event, Notification::Swipe(..)))
        );
    }
    let mut c = config();
    c.request.locale = "ja-JP".parse().unwrap();
    c.request.editor = ime_core::EditorKind::Password;
    let mut scene = Scene::new(c, 411.);
    let space = scene
        .key_nodes()
        .into_iter()
        .find(|node| node.label == "Space")
        .unwrap();
    assert!(scene.activate(space.id, false).iter().any(|event| matches!(
        event,
        Notification::Layout(LayoutAction::Input(Action::Space))
    )));
}
#[test]
fn shift_changes_artwork_without_cancelling_a_held_letter() {
    let mut scene = Scene::new(config(), 411.);
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.label == "a")
        .unwrap();
    let g = scene.geometry[index].bounds;
    let x = (g.left + g.right) / 2.;
    let y = (g.top + g.bottom) / 2.;
    scene.pointer(
        PointerEvent::Down {
            id: 7,
            x,
            y,
            time: 1,
        },
        1,
    );
    let original = scene.geometry.clone();
    let mut shifted = config();
    shifted.request.uppercase = true;
    let notifications = scene.configure(shifted, 411.);
    assert!(
        notifications
            .iter()
            .all(|n| !matches!(n, Notification::EngineConfiguration(_)))
    );
    assert!(Arc::ptr_eq(&original, &scene.geometry));
    assert!(scene.touch.pressed.contains(&(index as u32)));
    let committed = scene.pointer(
        PointerEvent::Up {
            id: 7,
            x,
            y,
            time: 20,
        },
        20,
    );
    assert!(committed.iter().any(|n|matches!(n,Notification::Layout(LayoutAction::Input(Action::Text{text,..})) if text=="A")));
}
#[test]
fn non_prose_editor_contacts_emit_literal_keys_instead_of_decoder_swipe_tokens() {
    for kind in [
        ime_core::EditorKind::Raw,
        ime_core::EditorKind::Password,
        ime_core::EditorKind::Number,
        ime_core::EditorKind::Phone,
        ime_core::EditorKind::DateTime,
        ime_core::EditorKind::Url,
        ime_core::EditorKind::Email,
    ] {
        let mut c = config();
        c.style.swipe = true;
        c.request.editor = kind;
        assert!(!allows_glide(&c));
        let mut scene = Scene::new(c, 411.);
        let index = scene
            .layout
            .rows
            .iter()
            .flatten()
            .position(|key| matches!(&key.action, LayoutAction::Input(Action::Text { .. })))
            .unwrap();
        let LayoutAction::Input(Action::Text { text: expected, .. }) = &scene
            .layout
            .rows
            .iter()
            .flatten()
            .nth(index)
            .unwrap()
            .action
        else {
            unreachable!()
        };
        let expected = expected.clone();
        let b = scene.geometry[index].bounds;
        let x = (b.left + b.right) / 2.;
        let y = (b.top + b.bottom) / 2.;
        let mut events = scene.pointer(
            PointerEvent::Down {
                id: 1,
                x,
                y,
                time: 1000,
            },
            1000,
        );
        events.extend(scene.pointer(
            PointerEvent::Up {
                id: 1,
                x,
                y,
                time: 1020,
            },
            1020,
        ));
        assert!(events.iter().any(|event|matches!(event,Notification::Layout(LayoutAction::Input(Action::Text{text,..})) if text==&expected)),"{kind:?} must commit its physical key");
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Notification::Swipe(..))),
            "Direct input must never enter the swipe decoder"
        );
    }
}

#[test]
fn host_completions_are_visible_while_typing_without_enabling_private_predictions() {
    let mut scene = Scene::new(config(), 411.);
    scene.base_engine = Arc::new(ime_core::Update {
        composition: ime_core::Composition {
            text: "a".into(),
            cursor: 1,
            ..Default::default()
        },
        ..Default::default()
    });
    Arc::make_mut(&mut scene.content).private_mode = true;
    scene.context_predictions(
        10,
        vec![
            ime_core::Candidate {
                id: "host:91".into(),
                text: "host-choice".into(),
                annotation: "completion".into(),
                ..Default::default()
            },
            ime_core::Candidate {
                text: "private prediction".into(),
                ..Default::default()
            },
        ],
    );
    assert_eq!(scene.engine.candidates.len(), 1);
    assert_eq!(scene.engine.candidates[0].text, "host-choice");
    assert_eq!(scene.engine.composition.text, "a");
}

#[test]
fn touch_popup_and_collapse_invalidate_accessibility_when_visibility_changes() {
    let mut scene = Scene::new(config(), 411.);
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| k.label == "e")
        .unwrap();
    let g = scene.geometry[index].bounds;
    scene.pointer(
        PointerEvent::Down {
            id: 1,
            x: (g.left + g.right) / 2.,
            y: (g.top + g.bottom) / 2.,
            time: 100,
        },
        100,
    );
    let before = scene.semantics_epoch;
    scene.timers(600);
    assert!(scene.touch.popup.is_some());
    assert!(scene.semantics_epoch > before);
    assert!(scene.key_nodes().iter().all(|n| n.id >= 110000));
    let before = scene.semantics_epoch;
    scene.cancel(601);
    assert!(scene.semantics_epoch > before);
    assert!(scene.key_nodes().iter().any(|n| n.id < 110000));
    scene.expanded.value = 1.;
    scene.expanded.target = 0.;
    let before = scene.semantics_epoch;
    for now in (1000..3000).step_by(16) {
        scene.animate(now);
    }
    assert!(scene.expanded.value < 0.01);
    assert!(scene.semantics_epoch > before);
    assert!(!scene.key_nodes().is_empty());
}
#[test]
fn kana_group_geometry_keeps_flick_members_and_adapts_the_shared_edge() {
    let mut configuration = config();
    configuration.request.locale = "ja-JP".parse().unwrap();
    configuration.request.arrangement = Arrangement::Kana12;
    let mut scene = Scene::new(configuration, 411.);
    let before = scene.interaction.geometry();
    let index = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|k| matches!(&k.action,LayoutAction::Input(Action::KanaKey{kana}) if kana=="あ"))
        .unwrap();
    let token = match scene.geometry_request() {
        Notification::EngineConfiguration(token) => token,
        _ => unreachable!(),
    };
    let request = inputs().lock().unwrap().remove(&token).unwrap();
    let ime_engine::Request::Geometry { geometry } = request.request else {
        panic!("geometry")
    };
    for c in "あいうえお".chars() {
        assert!(geometry.keys.iter().any(|k| k.key.to_char() == Some(c)));
    }
    scene.engine_update(
        1,
        Arc::new(ime_core::Update {
            generation: 10,
            next_keys: vec![ime_core::NextKeyProbability {
                key: ime_engine::keys::Key::from_char('い'),
                probability: 0.9,
            }],
            ..Default::default()
        }),
    );
    let after = scene.interaction.geometry();
    assert!(
        after[index].bounds.right > before[index].bounds.right,
        "flick member must expand its physical kana group"
    );
    assert_eq!(after[index].bounds.right, after[index + 1].bounds.left);
}
#[test]
fn ordinary_native_touches_move_hit_edges_after_each_decoded_letter() {
    let mut configuration = config();
    configuration.style.swipe = true;
    configuration.style.hit_borders = true;
    let mut scene = Scene::new(configuration, 411.);
    let mut engine = ime_engine::ImeEngine::new(None).unwrap();
    let ime_engine::Response::Update(initial) = engine
        .request(ime_engine::Request::Start {
            language: ime_core::Language::Latin,
            session: ime_core::Session {
                generation: 10,
                ..Default::default()
            },
        })
        .unwrap()
    else {
        panic!("start update")
    };
    let Notification::EngineConfiguration(token) = scene.geometry_request() else {
        panic!("geometry request")
    };
    engine
        .request(inputs().lock().unwrap().remove(&token).unwrap().request)
        .unwrap();
    scene.engine_update(1, Arc::new(initial));
    let artwork = scene.geometry.clone();
    let mut previous = scene.snapshot().hit_geometry.unwrap();
    let mut expected = String::new();
    for (i, c) in "keyboard".chars().enumerate() {
        expected.push(c);
        let key = scene
            .layout
            .rows
            .iter()
            .flatten()
            .position(|key| key.label == c.to_string())
            .unwrap();
        let b = artwork[key].bounds;
        let x = (b.left + b.right) / 2.;
        let y = (b.top + b.bottom) / 2.;
        let at = 100 + i as u64 * 100;
        scene.pointer(
            PointerEvent::Down {
                id: 1,
                x,
                y,
                time: at,
            },
            at,
        );
        let events = scene.pointer(
            PointerEvent::Up {
                id: 1,
                x,
                y,
                time: at + 20,
            },
            at + 20,
        );
        let token = events
            .iter()
            .find_map(|event| {
                if let Notification::Swipe(token, _) = event {
                    Some(*token)
                } else {
                    None
                }
            })
            .expect("ordinary tap uses native contact transport");
        let request = inputs().lock().unwrap().remove(&token).unwrap().request;
        assert!(matches!(
            request,
            ime_engine::Request::Input {
                action: Action::Swipe { .. }
            }
        ));
        let ime_engine::Response::Update(update) = engine.request(request).unwrap() else {
            panic!("tap update")
        };
        assert_eq!(update.composition.text, expected);
        assert!(scene.engine_update(i as u64 + 2, Arc::new(update)));
        let current = scene.snapshot().hit_geometry.unwrap();
        assert_ne!(
            current, previous,
            "real decoded letter {c} must move the live border overlay"
        );
        assert_eq!(
            *scene.geometry, *artwork,
            "adapt hit areas without moving artwork/anchors"
        );
        // Probe a point between the old and new edge. The real next DOWN
        // must use the new owner, not merely draw a changing debug outline.
        let changed = current
            .windows(2)
            .enumerate()
            .find(|(index, pair)| {
                let old = previous[*index].bounds;
                let new = pair[0].bounds;
                (new.right - old.right).abs() > 0.01 && new.right == pair[1].bounds.left
            })
            .unwrap()
            .0;
        let old = previous[changed].bounds;
        let new = current[changed].bounds;
        let probe_x = (old.right + new.right) / 2.;
        let probe_y = (new.top + new.bottom) / 2.;
        scene.pointer(
            PointerEvent::Down {
                id: 77,
                x: probe_x,
                y: probe_y,
                time: at + 30,
            },
            at + 30,
        );
        let owner = if new.right > old.right {
            changed
        } else {
            changed + 1
        };
        assert!(scene.touch.pressed.contains(&(owner as u32)));
        scene.pointer(PointerEvent::Cancel { id: 77 }, at + 31);
        previous = current;
    }
}
#[test]
fn resizing_reapplies_current_priors_without_changing_artwork_geometry() {
    let mut configuration = config();
    configuration.style.hit_borders = true;
    let mut scene = Scene::new(configuration.clone(), 411.);
    scene.engine_update(
        1,
        Arc::new(ime_core::Update {
            generation: 10,
            next_keys: vec![ime_core::NextKeyProbability {
                key: ime_engine::keys::Key::from_char('e'),
                probability: 0.9,
            }],
            ..Default::default()
        }),
    );
    configuration.style.height_scale = 1.2;
    scene.configure(configuration, 450.);
    let e = scene
        .layout
        .rows
        .iter()
        .flatten()
        .position(|key| key.label == "e")
        .unwrap();
    assert!(
        scene.snapshot().hit_geometry.unwrap()[e].bounds.right > scene.geometry[e].bounds.right
    );
    let base = native_interaction(&scene.config, (*scene.layout).clone(), &scene.frame).geometry();
    assert_eq!(
        *scene.geometry, base,
        "only hit geometry adapts after a rebuild"
    );
}
