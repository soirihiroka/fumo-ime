use crate::prediction::KeyPrediction;
use ime_core::{Action, EditorKind, EngineSettings, Language, Locale, Session, Update};
use ime_dictionary::{UserEntry, UserWord};
use ime_emoji::{Category, Emoji, EmojiCatalog};
use ime_japanese::JapaneseEngine;
use ime_key::{ControlKey, Key};
use ime_korean::KoreanEngine;
use ime_latin::{KeyboardGeometry, LatinEngine, SpellcheckResult};
use ime_pinyin::PinyinEngine;
use ime_session::Engine;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Storage(#[from] std::io::Error),
    #[error("{0}")]
    Dictionary(#[from] ime_latin::DictionaryError),
    #[error("CJK vocabulary requests require Japanese, Chinese or Korean")]
    InvalidDictionaryLanguage,
    #[error("{0:?} is a host layout control, not an input-engine action")]
    LayoutControl(ControlKey),
    #[error("The selected text is not a Unicode emoji")]
    InvalidEmoji,
    #[error("Unknown text face")]
    InvalidKaomoji,
    #[error("{0}")]
    InputScheme(String),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Request {
    Press {
        key: Key,
        #[serde(default)]
        uppercase: bool,
        #[serde(default = "unknown_coordinate")]
        x: i32,
        #[serde(default = "unknown_coordinate")]
        y: i32,
    },
    Start {
        language: Language,
        session: Session,
    },
    SwitchLanguage {
        language: Language,
        session: Session,
    },
    Input {
        action: Action,
    },
    /// Japanese keyboard/hardware space: convert preedit, otherwise insert space.
    /// Explicit Input(Action::Space) keeps its existing literal API semantics.
    JapaneseSpace,
    InputScheme {
        language: Language,
        scheme: String,
    },
    ImportChineseCodeTable {
        scheme: String,
        source: String,
    },
    ResetSuggestion {
        id: String,
    },
    SelectionChanged {
        before: String,
        after: String,
    },
    Finish,
    Emoji {
        category: Category,
        query: String,
    },
    InsertKaomoji {
        text: String,
    },
    InsertEmoji {
        text: String,
    },
    Configure {
        settings: EngineSettings,
    },
    Geometry {
        geometry: KeyboardGeometry,
    },
    LatinWords {
        locale: Locale,
    },
    AddLatinWord {
        locale: Locale,
        word: String,
        frequency: u8,
        shortcut: Option<String>,
    },
    RemoveLatinWord {
        locale: Locale,
        word: String,
    },
    CjkWords {
        language: Language,
        locale: Locale,
    },
    AddCjkWord {
        language: Language,
        entry: UserEntry,
    },
    RemoveCjkWord {
        language: Language,
        locale: Locale,
        reading: String,
        text: String,
    },
    ClearLearning {
        language: Language,
        locale: Locale,
    },
    Contacts {
        names: Vec<String>,
    },
    ClearContacts,
    ExternalVocabulary {
        language: Language,
        locale: Locale,
        words: Vec<UserWord>,
    },
    Spellcheck {
        locale: Locale,
        word: String,
        limit: usize,
    },
    Flush,
}

fn unknown_coordinate() -> i32 {
    -1
}

// Layout state (shift/caps and symbol pages) belongs to the host. Every physical
// input key enters the same action pipeline, regardless of the active language.
fn key_action(key: Key, uppercase: bool, x: i32, y: i32) -> Result<Action, Error> {
    Ok(match key {
        Key::Control(control) => match control {
            ControlKey::Space => Action::Space,
            ControlKey::Enter => Action::Enter,
            ControlKey::Delete | ControlKey::Backspace => Action::Delete,
            ControlKey::ArrowLeft => Action::MoveCursor { delta: -1 },
            ControlKey::ArrowRight => Action::MoveCursor { delta: 1 },
            ControlKey::Convert => Action::Convert,
            ControlKey::Cancel | ControlKey::Escape => Action::Cancel,
            ControlKey::Tab => Action::Text {
                text: "\t".into(),
                x,
                y,
            },
            other => return Err(Error::LayoutControl(other)),
        },
        key => {
            let character = key.to_char().expect("character key");
            let text = if uppercase {
                character.to_uppercase().collect()
            } else {
                character.to_string()
            };
            Action::Text { text, x, y }
        }
    })
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[cfg_attr(feature = "bindings", derive(uniffi::Enum))]
pub enum Response {
    ImportedCodeTable { entries: u64 },
    Update(Update),
    LatinWords(Vec<UserWord>),
    CjkWords(Vec<UserEntry>),
    Spellcheck(SpellcheckResult),
    Emoji(Vec<Emoji>),
    Done,
}

/// One portable input engine; language modules share its event/result contract.
pub struct ImeEngine {
    latin: LatinEngine,
    basic: LatinEngine,
    data_ready: bool,
    basic_taps: crate::basic_taps::BasicTaps,
    japanese: JapaneseEngine,
    pinyin: PinyinEngine,
    korean: KoreanEngine,
    language: Language,
    prediction: KeyPrediction,
    emoji: EmojiCatalog,
}

impl ImeEngine {
    pub fn new(storage: Option<PathBuf>) -> Result<Self, Error> {
        Ok(Self {
            latin: LatinEngine::unloaded(storage.clone()),
            basic: LatinEngine::basic(),
            data_ready: false,
            basic_taps: Default::default(),
            japanese: match &storage {
                Some(path) => JapaneseEngine::open(path.join("japanese.msgpack"))?,
                None => JapaneseEngine::default(),
            },
            pinyin: match &storage {
                Some(path) => PinyinEngine::open(path.join("pinyin.msgpack"))?,
                None => PinyinEngine::default(),
            },
            korean: match &storage {
                Some(path) => KoreanEngine::open(path.join("korean.msgpack"))?,
                None => KoreanEngine::default(),
            },
            language: Language::Latin,
            prediction: KeyPrediction::default(),
            emoji: EmojiCatalog::new(storage.map(|path| path.join("emoji.msgpack")))?,
        })
    }

    fn active_parts(&mut self) -> (&mut dyn Engine, &mut KeyPrediction) {
        let decoder: &mut dyn Engine = match self.language {
            Language::Latin if !self.data_ready => &mut self.basic,
            Language::Latin => &mut self.latin,
            Language::Japanese => &mut self.japanese,
            Language::Chinese => &mut self.pinyin,
            Language::Korean => &mut self.korean,
        };
        (decoder, &mut self.prediction)
    }

    fn active(&mut self) -> &mut dyn Engine {
        self.active_parts().0
    }

    fn start(&mut self, language: Language, session: Session) -> Update {
        self.basic_taps.clear();
        // Address layouts expose Latin keys even for CJK keyboards. Their
        // literal spelling must not pass through kana/Pinyin conversion.
        let language = if matches!(session.kind, EditorKind::Url | EditorKind::Email) {
            Language::Latin
        } else {
            language
        };
        self.language = language;
        self.data_ready = ime_data::language_ready_for(language, &session.locale);
        if !self.data_ready {
            self.prediction.suspend();
            return self.active().start(session);
        }
        let (decoder, prediction) = self.active_parts();
        let update = decoder.start(session);
        prediction.start(language, decoder.session(), || {
            decoder.key_training_samples()
        });
        update
    }

    fn process(&mut self, action: Action) -> Update {
        if !self.data_ready {
            let actions = self.basic_taps.actions(action);
            return self.process_basic_actions(actions);
        }
        // The layout owns touch selection. Reinterpreting rounded coordinates here
        // can cross its borders, especially for keys with different sizes.
        let (decoder, prediction) = self.active_parts();
        if matches!(
            action,
            Action::Swipe { .. } | Action::CancelSwipe { .. } | Action::Delete
        ) {
            let update = decoder.process(action);
            let (before, after) = decoder.key_context();
            prediction.sync_context(&before, &after);
            update
        } else {
            let update = decoder.process(action.clone());
            prediction.observe(&action, &update);
            update
        }
    }

    fn process_basic_actions(&mut self, actions: Vec<Action>) -> Update {
        let mut operations = Vec::new();
        let mut latest = None;
        for action in actions {
            let mut update = self.active().process(action);
            operations.append(&mut update.operations);
            latest = Some(update);
        }
        let mut update = latest.unwrap_or_else(|| ime_session::update(self.active(), Vec::new()));
        update.operations = operations;
        update
    }
    fn finish(&mut self) -> Update {
        let mut operations = if self.data_ready {
            Vec::new()
        } else {
            let actions = self.basic_taps.finish();
            self.process_basic_actions(actions).operations
        };
        self.prediction.reset_context();
        let mut update = self.active().finish();
        operations.append(&mut update.operations);
        update.operations = operations;
        update
    }

    pub fn flush(&mut self) -> Result<(), Error> {
        self.latin.flush()?;
        self.japanese.flush()?;
        self.pinyin.flush()?;
        self.korean.flush()?;
        Ok(())
    }

    pub fn data_ready(&self) -> bool {
        self.data_ready
    }

    fn dictionary(&mut self, language: Language) -> &mut ime_dictionary::UserDictionary {
        match language {
            Language::Latin => self.latin.user_dictionary(),
            Language::Chinese => self.pinyin.user_dictionary(),
            Language::Korean => self.korean.user_dictionary(),
            Language::Japanese => self.japanese.user_dictionary(),
        }
    }

    fn cjk_dictionary(
        &mut self,
        language: Language,
    ) -> Result<&mut ime_dictionary::UserDictionary, Error> {
        if language == Language::Latin {
            return Err(Error::InvalidDictionaryLanguage);
        }
        Ok(self.dictionary(language))
    }

    fn reset_suggestion(&mut self, id: &str) {
        let engine = self.active();
        if !engine.session().allows_personalization(true) {
            return;
        }
        let Some(candidate) = engine.candidate(id) else {
            return;
        };
        let text = candidate.text.clone();
        let locale = engine.session().locale.clone();
        self.dictionary(self.language).reset_word(&locale, &text);
        match self.language {
            Language::Latin => self.latin.reset_swipe_learning(&locale, Some(&text)),
            Language::Japanese => self.japanese.reset_swipe_candidate(id),
            Language::Chinese => self.pinyin.reset_swipe_candidate(id),
            Language::Korean => self.korean.reset_swipe_candidate(id),
        }
    }

    fn set_input_scheme(&mut self, language: Language, scheme: &str) -> Result<Response, Error> {
        let response = match language {
            Language::Japanese => {
                if !matches!(
                    scheme,
                    "qwerty" | "dvorak" | "gojuon" | "kana12" | "godan" | "kanajis" | "kana_jis"
                ) {
                    return Err(Error::InputScheme(format!(
                        "Unsupported Japanese layout: {scheme}"
                    )));
                }
                let update = self.japanese.finish();
                self.japanese.set_input_scheme(scheme);
                Response::Update(update)
            }
            Language::Chinese => {
                let method = ime_pinyin::ChineseInputMethod::from_id(scheme).ok_or_else(|| {
                    Error::InputScheme(format!("Unsupported Chinese layout: {scheme}"))
                })?;
                let operations = self
                    .pinyin
                    .set_input_method(method)
                    .map_err(Error::InputScheme)?;
                Response::Update(ime_session::update(&mut self.pinyin, operations))
            }
            // Android uses QWERTY for ASCII-only fields. The session controls composition.
            Language::Korean if !matches!(scheme, "dubeolsik" | "qwerty") => {
                return Err(Error::InputScheme(format!(
                    "Unsupported Korean layout: {scheme}"
                )));
            }
            Language::Korean | Language::Latin => Response::Done,
        };
        self.prediction.set_scheme(scheme);
        Ok(response)
    }

    fn commit_expression(&mut self, text: String) -> Update {
        let mut operations = self.finish().operations;
        // The host acknowledges our own commits without sending a new
        // selection. Keep the decoder at the same caret as the editor.
        let (decoder, prediction) = self.active_parts();
        let (before, after) = decoder.surrounding_text();
        let before = format!("{before}{text}");
        let after = after.to_owned();
        let mut update = decoder.selection_changed(&before, &after);
        let (prefix, suffix) = decoder.key_context();
        prediction.sync_context(&prefix, &suffix);
        operations.push(ime_core::Operation::Commit { text });
        update.operations = operations;
        update
    }

    pub fn request(&mut self, request: Request) -> Result<Response, Error> {
        self.latin.user_dictionary().refresh()?;
        self.japanese.user_dictionary().refresh()?;
        self.pinyin.user_dictionary().refresh()?;
        self.korean.user_dictionary().refresh()?;
        let mut response = match request {
            Request::ImportChineseCodeTable { scheme, source } => {
                if scheme != "q9" {
                    return Err(Error::InputScheme(format!(
                        "Unsupported code table: {scheme}"
                    )));
                }
                let entries = self
                    .pinyin
                    .import_q9_table(&source)
                    .map_err(Error::InputScheme)?;
                Response::ImportedCodeTable {
                    entries: entries as u64,
                }
            }
            Request::InputScheme { language, scheme } => {
                self.set_input_scheme(language, &scheme)?
            }
            Request::Press {
                key,
                uppercase,
                x,
                y,
            } => Response::Update(self.process(key_action(key, uppercase, x, y)?)),
            Request::Start { language, session } => Response::Update(self.start(language, session)),
            Request::SwitchLanguage { language, session } => {
                let mut operations = self.finish().operations;
                let mut update = self.start(language, session);
                operations.append(&mut update.operations);
                update.operations = operations;
                Response::Update(update)
            }
            Request::Input { action } => Response::Update(self.process(action)),
            Request::JapaneseSpace => {
                let mut operations = if self.data_ready {
                    Vec::new()
                } else {
                    let actions = self.basic_taps.flush();
                    self.process_basic_actions(actions).operations
                };
                let action = if self.language == Language::Japanese {
                    self.japanese.contextual_space_action()
                } else {
                    Action::Space
                };
                let mut update = self.process(action);
                operations.append(&mut update.operations);
                update.operations = operations;
                Response::Update(update)
            }
            Request::ResetSuggestion { id } => {
                self.reset_suggestion(&id);
                Response::Update(ime_session::update(self.active(), Vec::new()))
            }
            Request::SelectionChanged { before, after } => {
                // A late lift from the old caret must not type at the new one.
                self.basic_taps.cancel_pending();
                let update = self.active().selection_changed(&before, &after);
                let (before, after) = self.active().key_context();
                self.prediction.sync_context(&before, &after);
                Response::Update(update)
            }
            Request::Finish => Response::Update(self.finish()),
            Request::Emoji { category, query } => {
                let personalized = self.active().personalizes();
                Response::Emoji(self.emoji.query(category, &query, personalized)?)
            }
            Request::InsertEmoji { text } => {
                let personalized = self.active().personalizes();
                if !self.emoji.select(&text, personalized)? {
                    return Err(Error::InvalidEmoji);
                }
                Response::Update(self.commit_expression(text))
            }
            Request::InsertKaomoji { text } => {
                if !ime_emoji::faces::contains(&text) {
                    return Err(Error::InvalidKaomoji);
                }
                Response::Update(self.commit_expression(text))
            }
            Request::Configure { settings } => {
                self.prediction.enabled = settings.adaptive_keys;
                for engine in [
                    &mut self.latin as &mut dyn Engine,
                    &mut self.basic,
                    &mut self.japanese,
                    &mut self.pinyin,
                    &mut self.korean,
                ] {
                    *engine.settings_mut() = settings.clone();
                }
                Response::Update(self.active().configure(settings))
            }
            Request::Geometry { geometry } => {
                self.prediction.geometry(geometry.clone());
                self.latin.update_geometry(geometry.clone());
                self.basic.update_geometry(geometry.clone());
                self.japanese.update_geometry(geometry.clone());
                self.pinyin.update_geometry(geometry.clone());
                self.korean.update_geometry(geometry);
                Response::Done
            }
            Request::LatinWords { locale } => {
                Response::LatinWords(self.latin.user_dictionary().words(&locale))
            }
            Request::AddLatinWord {
                locale,
                word,
                frequency,
                shortcut,
            } => {
                self.latin
                    .user_dictionary()
                    .add_word(&locale, word, frequency, shortcut);
                Response::Done
            }
            Request::RemoveLatinWord { locale, word } => {
                self.latin.user_dictionary().remove_word(&locale, &word);
                Response::Done
            }
            Request::CjkWords { language, locale } => Response::CjkWords(
                self.cjk_dictionary(language)?
                    .entries(&locale, true)
                    .cloned()
                    .collect(),
            ),
            Request::AddCjkWord { language, entry } => {
                self.cjk_dictionary(language)?.add(entry);
                Response::Done
            }
            Request::RemoveCjkWord {
                language,
                locale,
                reading,
                text,
            } => {
                self.cjk_dictionary(language)?
                    .remove(&locale, &reading, &text);
                Response::Done
            }
            Request::ClearLearning { language, locale } => {
                self.dictionary(language).clear_learning(&locale);
                match language {
                    Language::Latin => self.latin.reset_swipe_learning(&locale, None),
                    Language::Japanese => self.japanese.reset_swipe_learning(&locale),
                    Language::Chinese => self.pinyin.reset_swipe_learning(&locale),
                    Language::Korean => self.korean.reset_swipe_learning(&locale),
                }
                Response::Done
            }
            Request::Contacts { names } => {
                self.latin.import_contacts(names);
                Response::Done
            }
            Request::ClearContacts => {
                self.latin.clear_contacts();
                Response::Done
            }
            Request::ExternalVocabulary {
                language,
                locale,
                words,
            } => {
                self.dictionary(language).replace_external(&locale, words);
                Response::Done
            }
            Request::Spellcheck {
                locale,
                word,
                limit,
            } => Response::Spellcheck(self.latin.spellcheck_for_locale(&locale, &word, limit)?),
            Request::Flush => Response::Done,
        };
        if let Response::Update(update) = &mut response {
            update.next_keys = self.prediction.probabilities();
        }
        self.flush()?;
        Ok(response)
    }
}
