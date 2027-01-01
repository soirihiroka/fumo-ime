//! Stable engine ownership shared by the Android bridge and Rust surface DSO.
//! A surface action can be processed without round-tripping its trace via Kotlin.
use crate::{ImeEngine, Request, Response};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
};

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum SharedEngineError {
    #[error("{reason}")]
    Engine { reason: String },
    #[error("Input engine failed during a previous call")]
    Poisoned,
}

#[derive(uniffi::Object)]
pub struct SharedInputEngine {
    engine: Mutex<(Box<dyn EngineBackend>, u64)>,
    observers: Mutex<Vec<Weak<dyn EngineObserver>>>,
    latest: Mutex<Option<(u64, Arc<ime_core::Update>)>>,
}
// Dispatch through the owning shared library so the renderer does not
// link a second copy of the decoder and language assets.
trait EngineBackend: Send {
    fn request(&mut self, request: Request) -> Result<Response, crate::Error>;
}
impl EngineBackend for ImeEngine {
    fn request(&mut self, request: Request) -> Result<Response, crate::Error> {
        ImeEngine::request(self, request)
    }
}

pub trait EngineObserver: Send + Sync {
    fn update(&self, revision: u64, update: Arc<ime_core::Update>);
    /// Presentation failure only: the input request has already succeeded.
    /// Implementations can retire/recreate their surface without retrying edits.
    fn failed(&self, _reason: &str) {}
}

fn observer_diagnostic(reason: &str) {
    #[cfg(target_os = "android")]
    {
        #[link(name = "log")]
        unsafe extern "C" {
            fn __android_log_write(
                priority: i32,
                tag: *const std::ffi::c_char,
                text: *const std::ffi::c_char,
            ) -> i32;
        }
        if let Ok(message) = std::ffi::CString::new(reason) {
            unsafe {
                __android_log_write(6, c"FumoEngineObserver".as_ptr(), message.as_ptr());
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        use std::io::Write;
        let _ = writeln!(std::io::stderr().lock(), "FumoEngineObserver: {reason}");
    }
}

impl From<crate::Error> for SharedEngineError {
    fn from(error: crate::Error) -> Self {
        Self::Engine {
            reason: error.to_string(),
        }
    }
}

impl SharedInputEngine {
    pub fn new(storage_path: Option<String>) -> Result<Self, SharedEngineError> {
        let engine = ImeEngine::new(storage_path.map(PathBuf::from))?;
        Ok(Self {
            engine: Mutex::new((Box::new(engine), 0)),
            observers: Mutex::new(Vec::new()),
            latest: Mutex::new(None),
        })
    }
    pub fn request(&self, request: Request) -> Result<Response, SharedEngineError> {
        Ok(match self.run(request)? {
            EngineResponse::Update(update) => Response::Update((*update).clone()),
            EngineResponse::Other(response) => response,
        })
    }
    pub fn editor_request(
        &self,
        request: Request,
    ) -> Result<ime_core::EditorUpdate, SharedEngineError> {
        match self.run(request)? {
            EngineResponse::Update(update) => Ok(ime_core::EditorUpdate {
                generation: update.generation,
                composition: update.composition.clone(),
                operations: update.operations.clone(),
            }),
            _ => Err(SharedEngineError::Engine {
                reason: "Expected an editor update".into(),
            }),
        }
    }
}

enum EngineResponse {
    Update(Arc<ime_core::Update>),
    Other(Response),
}

impl SharedInputEngine {
    fn run(&self, request: Request) -> Result<EngineResponse, SharedEngineError> {
        let (revision, response) = {
            let mut engine = self
                .engine
                .lock()
                .map_err(|_| SharedEngineError::Poisoned)?;
            let response = engine.0.request(request)?;
            engine.1 += 1;
            (engine.1, response)
        };
        // Never call a surface while holding the engine lock. Revisions protect
        // against concurrent platform requests delivering an older observation.
        if let Response::Update(update) = response {
            let update = Arc::new(update);
            {
                let mut latest = self.latest.lock().unwrap();
                if latest.as_ref().is_none_or(|(old, _)| revision > *old) {
                    *latest = Some((revision, update.clone()));
                }
            }
            let observers: Vec<_> = {
                let mut observers = self.observers.lock().unwrap();
                observers.retain(|observer| observer.strong_count() > 0);
                observers.iter().filter_map(Weak::upgrade).collect()
            };
            for observer in observers {
                self.notify_observer(observer.as_ref(), revision, update.clone());
            }
            Ok(EngineResponse::Update(update))
        } else {
            Ok(EngineResponse::Other(response))
        }
    }

    pub fn observe(&self, observer: Arc<dyn EngineObserver>) {
        self.observers
            .lock()
            .unwrap()
            .push(Arc::downgrade(&observer));
        self.replay(observer.as_ref());
    }
    pub fn replay(&self, observer: &dyn EngineObserver) {
        let latest = self.latest.lock().unwrap().clone();
        if let Some((revision, update)) = latest {
            self.notify_observer(observer, revision, update);
        }
    }

    fn notify_observer(
        &self,
        observer: &dyn EngineObserver,
        revision: u64,
        update: Arc<ime_core::Update>,
    ) {
        // No engine/latest/observer-list lock is held across either callback.
        // A failed presentation must never discard already produced editor
        // operations or poison the healthy engine that produced them.
        if catch_unwind(AssertUnwindSafe(|| observer.update(revision, update))).is_ok() {
            return;
        }
        let identity = observer as *const dyn EngineObserver;
        self.observers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain(|registered| {
                registered.strong_count() > 0 && !std::ptr::addr_eq(registered.as_ptr(), identity)
            });
        const REASON: &str = "Input presentation observer panicked and was retired; editor operations were preserved";
        observer_diagnostic(REASON);
        if catch_unwind(AssertUnwindSafe(|| observer.failed(REASON))).is_err() {
            observer_diagnostic(
                "Input presentation observer failure callback panicked; observer remains retired",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ime_core::{Action, Language, Operation, Session, Update};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Healthy {
        updates: Mutex<Vec<(u64, Vec<Operation>)>>,
    }
    impl EngineObserver for Healthy {
        fn update(&self, revision: u64, update: Arc<Update>) {
            self.updates
                .lock()
                .unwrap()
                .push((revision, update.operations.clone()));
        }
    }
    struct Broken {
        updates: AtomicUsize,
        failures: AtomicUsize,
        only_commit: bool,
        fail_report: bool,
    }
    impl Broken {
        fn new(only_commit: bool, fail_report: bool) -> Self {
            Self {
                updates: AtomicUsize::new(0),
                failures: AtomicUsize::new(0),
                only_commit,
                fail_report,
            }
        }
    }
    impl EngineObserver for Broken {
        fn update(&self, _: u64, update: Arc<Update>) {
            self.updates.fetch_add(1, Ordering::SeqCst);
            if !self.only_commit
                || update
                    .operations
                    .iter()
                    .any(|operation| matches!(operation, Operation::Commit { .. }))
            {
                panic!("injected presentation failure");
            }
        }
        fn failed(&self, reason: &str) {
            assert!(reason.contains("editor operations were preserved"));
            self.failures.fetch_add(1, Ordering::SeqCst);
            assert!(!self.fail_report, "injected failure-report panic");
        }
    }
    fn start(engine: &SharedInputEngine) {
        engine
            .editor_request(Request::Start {
                language: Language::Latin,
                session: Session::default(),
            })
            .unwrap();
    }
    fn type_text(engine: &SharedInputEngine, text: &str) {
        engine
            .editor_request(Request::Input {
                action: Action::text(text),
            })
            .unwrap();
    }

    #[test]
    fn presentation_panic_preserves_exact_editor_commit_and_future_requests() {
        for broken_report in [false, true] {
            let engine = SharedInputEngine::new(None).unwrap();
            let bad = Arc::new(Broken::new(true, broken_report));
            let good = Arc::new(Healthy::default());
            engine.observe(bad.clone());
            engine.observe(good.clone());
            start(&engine);
            type_text(&engine, "hello");
            let committed = engine.editor_request(Request::Finish).unwrap();
            assert_eq!(committed.operations.iter().filter(|operation|
                matches!(operation, Operation::Commit { text } if text == "hello")).count(), 1);
            assert_eq!(
                good.updates.lock().unwrap().last().unwrap().1,
                committed.operations
            );
            let bad_calls = bad.updates.load(Ordering::SeqCst);
            assert_eq!(bad.failures.load(Ordering::SeqCst), 1);
            start(&engine);
            type_text(&engine, "again");
            let next = engine.editor_request(Request::Finish).unwrap();
            assert_eq!(next.operations.iter().filter(|operation|
                matches!(operation, Operation::Commit { text } if text == "again")).count(), 1);
            assert_eq!(bad.updates.load(Ordering::SeqCst), bad_calls); // Retired, not merely ignored once.
            let updates = good.updates.lock().unwrap();
            assert_eq!(updates.len(), 6);
            assert!(updates.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
    }

    #[test]
    fn registration_replay_failure_is_retired_without_poisoning_others() {
        let engine = SharedInputEngine::new(None).unwrap();
        start(&engine);
        type_text(&engine, "hello");
        let bad = Arc::new(Broken::new(false, false));
        engine.observe(bad.clone()); // Cached-state replay fails inside observe().
        assert_eq!(bad.failures.load(Ordering::SeqCst), 1);
        let good = Arc::new(Healthy::default());
        engine.observe(good.clone());
        assert_eq!(good.updates.lock().unwrap().len(), 1);
        let committed = engine.editor_request(Request::Finish).unwrap();
        assert_eq!(
            committed
                .operations
                .iter()
                .filter(
                    |operation| matches!(operation, Operation::Commit { text } if text == "hello")
                )
                .count(),
            1
        );
        assert_eq!(bad.updates.load(Ordering::SeqCst), 1);
        assert_eq!(good.updates.lock().unwrap().len(), 2);
        // Explicit replay is also contained, including its failure-report hook.
        let replay = Broken::new(false, true);
        engine.replay(&replay);
        assert_eq!(replay.failures.load(Ordering::SeqCst), 1);
        type_text(&engine, "still works");
    }
}
