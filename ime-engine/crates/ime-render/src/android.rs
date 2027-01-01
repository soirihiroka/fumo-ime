//! Android supplies surfaces/events; scene, frame clock and painting stay Rust.
mod draw;
mod egl;
mod frame_loop;
mod jni;
use crate::{
    scene::{Notification, Scene},
    *,
};
use egl::NativeWindow;
use std::{
    collections::{HashMap, VecDeque},
    ffi::c_void,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

static NEXT_SURFACE: AtomicU64 = AtomicU64::new(1);
static SURFACES: OnceLock<Mutex<HashMap<u64, Weak<Shared>>>> = OnceLock::new();
fn registry() -> &'static Mutex<HashMap<u64, Weak<Shared>>> {
    SURFACES.get_or_init(Mutex::default)
}
fn shared(token: u64) -> Option<Arc<Shared>> {
    registry()
        .lock()
        .unwrap()
        .get(&token)?
        .upgrade()
        .filter(|s| !s.closed.load(Ordering::Acquire) && !s.failed.load(Ordering::Acquire))
}
fn uptime() -> u64 {
    unsafe {
        let mut time = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time);
        time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000
    }
}

// Startup work precedes the first frame; scoped traces also close on errors.
struct TraceSection;
impl TraceSection {
    fn new(name: &std::ffi::CStr) -> Self {
        unsafe {
            ndk_sys::ATrace_beginSection(name.as_ptr());
        }
        Self
    }
}
impl Drop for TraceSection {
    fn drop(&mut self) {
        unsafe {
            ndk_sys::ATrace_endSection();
        }
    }
}

enum Command {
    Attach(NativeWindow),
    Detach(std::sync::mpsc::SyncSender<()>),
    Pause,
    Resume,
    Redraw,
    RequestRedraw(u64),
    Close,
}
struct Shared {
    scene: Mutex<Scene>,
    commands: Mutex<VecDeque<Command>>,
    notifications: Mutex<VecDeque<Notification>>,
    listener: Box<dyn SurfaceListener>,
    delivery: Mutex<()>,
    wake: OwnedFd,
    closed: AtomicBool,
    failed: AtomicBool,
}
impl Shared {
    fn fail(&self, reason: impl Into<String>) {
        if !self.failed.swap(true, Ordering::AcqRel) {
            self.listener.surface_error(reason.into());
            self.signal();
        }
    }
    // A failed visual scene must never poison a successful editor transaction,
    // unwind through JNI, or be reused after a partial mutation. The platform
    // replaces the entire surface; callers receive their ordinary empty result.
    fn with_scene<T>(&self, operation: impl FnOnce(&mut Scene) -> T) -> Option<T> {
        if self.failed.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire) {
            return None;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.scene.lock().map(|mut scene| operation(&mut scene))
        }));
        match result {
            Ok(Ok(value)) => Some(value),
            _ => {
                self.fail("Native scene failed; replacing renderer");
                None
            }
        }
    }
    fn signal(&self) {
        let value = 1u64;
        unsafe {
            libc::write(
                self.wake.as_raw_fd(),
                &value as *const _ as *const c_void,
                8,
            );
        }
    }
    fn command(&self, command: Command) {
        self.commands.lock().unwrap().push_back(command);
        self.signal();
    }
    fn notify(&self, notices: Vec<Notification>) {
        self.notifications.lock().unwrap().extend(notices);
        self.signal();
    }
    fn deliver(&self) {
        // Serialize platform callback ordering without making input wait for GPU
        // submission. Callbacks only enqueue work on Android's async main handler.
        let _delivery = self.delivery.lock().unwrap();
        let notices = std::mem::take(&mut *self.notifications.lock().unwrap());
        for notice in notices {
            if !self.closed.load(Ordering::Acquire) {
                notice.deliver(self.listener.as_ref());
            }
        }
    }
}

#[derive(uniffi::Object)]
pub struct KeyboardSurface {
    id: u64,
    shared: Arc<Shared>,
    engine: Mutex<Option<Arc<ime_engine::SharedInputEngine>>>,
    observer: Mutex<Arc<EngineSink>>,
    document_observer: Arc<DocumentSink>,
}
struct EngineSink {
    shared: Weak<Shared>,
}
struct DocumentSink {
    shared: Weak<Shared>,
}
impl DocumentObserver for DocumentSink {
    fn changed(&self, _selection: DocumentSelection) {
        if let Some(shared) = self.shared.upgrade() {
            if !shared.closed.load(Ordering::Acquire) {
                shared.command(Command::Redraw);
            }
        }
    }
}
impl ime_engine::EngineObserver for EngineSink {
    fn update(&self, revision: u64, update: Arc<ime_core::Update>) {
        if let Some(shared) = self.shared.upgrade() {
            if shared
                .with_scene(|scene| scene.engine_update(revision, update))
                .unwrap_or(false)
            {
                shared.command(Command::Redraw);
            }
        }
    }
    fn failed(&self, reason: &str) {
        if let Some(shared) = self.shared.upgrade() {
            shared.fail(reason);
        }
    }
}
#[uniffi::export]
impl KeyboardSurface {
    #[uniffi::constructor]
    pub fn new(
        configuration: SurfaceConfiguration,
        width: f32,
        listener: Box<dyn SurfaceListener>,
        engine: Option<Arc<ime_engine::SharedInputEngine>>,
        picker: Arc<EmojiPicker>,
    ) -> Result<Arc<Self>, SurfaceError> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if fd < 0 {
            return Err(SurfaceError::Rendering {
                reason: "Native frame eventfd unavailable".into(),
            });
        }
        // Own the descriptor before scene construction or observer attachment
        // can unwind. A failed cold start must not leak its wake descriptor.
        let wake = unsafe { OwnedFd::from_raw_fd(fd) };
        unsafe {
            ndk_sys::ATrace_beginSection(c"FumoNativeSceneNew".as_ptr());
        }
        let mut scene = Scene::new(configuration, width);
        scene.emoji_picker = picker;
        if let Some(engine) = &engine {
            scene.emoji_picker.attach(engine.clone());
        }
        unsafe {
            ndk_sys::ATrace_endSection();
        }
        let shared = Arc::new(Shared {
            scene: Mutex::new(scene),
            commands: Mutex::default(),
            notifications: Mutex::default(),
            listener,
            delivery: Mutex::new(()),
            wake,
            closed: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let id = NEXT_SURFACE.fetch_add(1, Ordering::Relaxed);
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("FumoSkia".into())
            .spawn(move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    frame_loop::run(worker.clone())
                }))
                .is_err()
                {
                    worker.fail("Native frame thread failed");
                }
            })
            .map_err(|error| SurfaceError::Rendering {
                reason: error.to_string(),
            })?;
        // Failed thread creation must not leave an unreachable registry entry.
        registry()
            .lock()
            .unwrap()
            .insert(id, Arc::downgrade(&shared));
        let observer = Arc::new(EngineSink {
            shared: Arc::downgrade(&shared),
        });
        if let Some(engine) = &engine {
            unsafe {
                ndk_sys::ATrace_beginSection(c"FumoNativeObserve".as_ptr());
            }
            engine.observe(observer.clone());
            unsafe {
                ndk_sys::ATrace_endSection();
                ndk_sys::ATrace_beginSection(c"FumoNativeGeometry".as_ptr());
            }
            if let Some(geometry) = shared.with_scene(|s| s.geometry_request()) {
                shared.notify(vec![geometry]);
            }
            unsafe {
                ndk_sys::ATrace_endSection();
            }
        }
        let document_observer = Arc::new(DocumentSink {
            shared: Arc::downgrade(&shared),
        });
        Ok(Arc::new(Self {
            id,
            shared,
            engine: Mutex::new(engine),
            observer: Mutex::new(observer),
            document_observer,
        }))
    }
    pub fn native_token(&self) -> u64 {
        self.id
    }
    /// Explicit platform context invalidation follows the same recovery path
    /// as EGL/Skia device loss. Input transactions belong to the shared engine,
    /// so replacing this surface must not reset or replay editor operations.
    pub fn invalidate_graphics_context(&self) {
        self.shared.fail("Native graphics context invalidated");
    }
    pub fn back_modal_active(&self) -> bool {
        self.shared
            .with_scene(|s| (s.modal() && !s.quick_language) || s.content.panel == Panel::Emoji)
            .unwrap_or(false)
    }
    pub fn modal_back_progress(&self, progress: f32) {
        self.shared.with_scene(|s| {
            if s.modal() && !s.quick_language {
                let p = if progress.is_finite() {
                    progress.clamp(0., 1.)
                } else {
                    0.
                };
                s.ui_ripples.clear();
                s.back_progress.value = p;
                s.back_progress.target = p;
                s.back_progress.velocity = 0.;
            }
        });
        self.shared.command(Command::Redraw);
    }
    pub fn cancel_modal_back(&self) {
        self.shared.with_scene(|s| s.back_progress.target = 0.);
        self.shared.command(Command::Redraw);
    }
    pub fn modal_active(&self) -> bool {
        self.shared.with_scene(|s| s.modal()).unwrap_or(false)
    }
    pub fn overlay_inset(&self) -> u32 {
        self.shared
            .with_scene(|s| s.overlay_inset().ceil() as u32)
            .unwrap_or(0)
    }
    pub fn dismiss_modal(&self) -> bool {
        let notices = self
            .shared
            .with_scene(|s| {
                if s.modal() {
                    Some(s.command(UiCommand::ClosePopup))
                } else if s.emoji_searching() {
                    Some(s.command(UiCommand::BrowseEmoji))
                } else if s.content.panel == Panel::Emoji {
                    Some(s.command(UiCommand::ShowKeys))
                } else {
                    None
                }
            })
            .flatten();
        let Some(notices) = notices else {
            return false;
        };
        self.shared.notify(notices);
        self.shared.deliver();
        self.shared.command(Command::Redraw);
        true
    }
    /// Give native document controls first refusal for hardware input too.
    pub fn local_input(&self, action: ime_core::Action) -> bool {
        let handled = self
            .shared
            .with_scene(|s| s.local_input(action))
            .unwrap_or(false);
        if handled {
            self.shared.command(Command::Redraw);
        }
        handled
    }
    pub fn request_redraw(&self, generation: u64) {
        self.shared.command(Command::RequestRedraw(generation));
    }
    pub fn attach_document(&self, document: Arc<Document>) {
        document.observe(self.document_observer.clone());
        self.shared.with_scene(|s| {
            s.document = Some(document);
            s.document_blink = uptime();
            s.semantics_epoch += 1;
        });
        self.shared.command(Command::Redraw);
    }
    pub fn attach_engine(&self, engine: Arc<ime_engine::SharedInputEngine>) {
        let mut current = self.engine.lock().unwrap();
        if current
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &engine))
        {
            return;
        }
        let observer = Arc::new(EngineSink {
            shared: Arc::downgrade(&self.shared),
        });
        *self.observer.lock().unwrap() = observer.clone();
        self.shared.with_scene(|s| {
            s.emoji_picker.attach(engine.clone());
            s.semantics_epoch += 1;
        });
        engine.observe(observer);
        *current = Some(engine);
        drop(current);
        if let Some(notice) = self.shared.with_scene(|s| s.geometry_request()) {
            self.shared.notify(vec![notice]);
        }
        self.shared.command(Command::Redraw);
    }
    pub fn configure(&self, configuration: SurfaceConfiguration, width: f32) -> u32 {
        let Some((notices, height)) = self.shared.with_scene(|s| {
            let n = s.configure(configuration, width);
            (n, s.frame.height.ceil() as u32)
        }) else {
            return 0;
        };
        if let Some(engine) = &*self.engine.lock().unwrap() {
            engine.replay(self.observer.lock().unwrap().as_ref());
        }
        self.shared.notify(notices);
        self.shared.command(Command::Redraw);
        height
    }
    pub fn geometry_configuration(&self, editor_generation: i64) -> Option<u64> {
        self.shared
            .with_scene(|s| {
                if s.config.editor_generation != editor_generation {
                    return None;
                }
                match s.geometry_request() {
                    Notification::EngineConfiguration(token) => Some(token),
                    _ => None,
                }
            })
            .flatten()
    }
    pub fn update(&self, content: SurfaceContent) {
        self.shared.with_scene(|s| s.content(content));
        self.shared.command(Command::Redraw);
    }
    pub fn context_predictions(&self, generation: i64, candidates: Vec<ime_core::Candidate>) {
        self.shared
            .with_scene(|s| s.context_predictions(generation, candidates));
        self.shared.command(Command::Redraw);
    }
    pub fn buffer_height(&self) -> u32 {
        self.shared.with_scene(|s| s.buffer_height()).unwrap_or(0)
    }
    pub fn desired_height(&self) -> u32 {
        self.shared
            .with_scene(|s| s.frame.height.ceil() as u32)
            .unwrap_or(0)
    }
    pub fn inline_slot_top(&self) -> u32 {
        self.shared
            .with_scene(|s| s.frame.inline_top.round() as u32)
            .unwrap_or(0)
    }
    pub fn pause(&self) {
        if let Some(notices) = self.shared.with_scene(|s| s.cancel(uptime())) {
            self.shared.notify(notices);
        }
        self.shared.command(Command::Pause);
    }
    pub fn resume(&self) {
        self.shared.command(Command::Resume);
    }
    pub fn show_language_picker(&self) {
        if let Some(notices) = self.shared.with_scene(|s| s.command(UiCommand::Languages)) {
            self.shared.notify(notices);
        }
        self.shared.command(Command::Redraw);
    }
    pub fn accessibility_action(&self, id: u32, action: u32) -> bool {
        let notices = self
            .shared
            .with_scene(|s| {
                Some(match action {
                    262144 if id == u32::MAX && !s.engine.candidates.is_empty() => {
                        s.command(UiCommand::ExpandCandidates)
                    }
                    524288 if id == u32::MAX => s.command(UiCommand::CollapseCandidates),
                    16 | 32 => s.activate(id, action == 32),
                    4096 | 8192 if s.scroll_control(id, action == 4096) => {
                        vec![Notification::Dirty]
                    }
                    _ => return None,
                })
            })
            .flatten();
        let Some(notices) = notices else {
            return false;
        };
        self.shared.notify(notices);
        self.shared.command(Command::Redraw);
        true
    }
    pub fn shutdown(&self) {
        if !self.shared.closed.swap(true, Ordering::AcqRel) {
            // Fence only callback posting, never GPU submission. After this
            // barrier every already-produced editor token is on Android's
            // queue, so it can safely retain this scene until work is consumed.
            {
                let _delivery = self.shared.delivery.lock().unwrap();
            }
            registry().lock().unwrap().remove(&self.id);
            self.shared.command(Command::Close);
        }
    }
    pub fn semantic_version(&self) -> u64 {
        self.shared
            .with_scene(|s| s.semantic_version())
            .unwrap_or(0)
    }
    pub fn semantic_snapshot(&self) -> SemanticSnapshot {
        self.shared
            .with_scene(|s| s.semantic_snapshot())
            .unwrap_or(SemanticSnapshot {
                nodes: Vec::new(),
                height: 0,
                version: 0,
            })
    }
    pub fn semantics(&self) -> Vec<SemanticNode> {
        self.semantic_snapshot().nodes
    }
}
impl Drop for KeyboardSurface {
    fn drop(&mut self) {
        self.shutdown();
    }
}
