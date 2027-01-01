use super::egl::Gpu;
use super::*;
use ndk_sys as ndk;
use std::ptr;
#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(
        priority: i32,
        tag: *const libc::c_char,
        text: *const libc::c_char,
    ) -> i32;
}
fn lifecycle(message: &str) {
    if let Ok(message) = std::ffi::CString::new(message) {
        unsafe {
            __android_log_write(4, c"FumoSurface".as_ptr(), message.as_ptr());
        }
    }
}

struct FrameLoop {
    shared: Arc<Shared>,
    gpu: Option<Gpu>,
    painter: draw::Painter,
    choreographer: *mut ndk::AChoreographer,
    scheduled: bool,
    paused: bool,
    stop: bool,
    active: bool,
    dirty: bool,
    last_semantics: u64,
    pending_redraw: Vec<u64>,
    first_frame: bool,
}
pub(super) fn run(shared: Arc<Shared>) {
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, -4);
        let looper = ndk::ALooper_prepare(ndk::ALOOPER_PREPARE_ALLOW_NON_CALLBACKS as i32);
        if looper.is_null() {
            shared.fail("Native frame looper unavailable");
            return;
        }
        if ndk::ALooper_addFd(
            looper,
            shared.wake.as_raw_fd(),
            1,
            ndk::ALOOPER_EVENT_INPUT as i32,
            None,
            ptr::null_mut(),
        ) != 1
        {
            shared.fail("Native frame wake registration failed");
            return;
        }
        // Registration is retired on setup failure and unwinding too.
        struct Registration(*mut ndk::ALooper, i32);
        impl Drop for Registration {
            fn drop(&mut self) {
                unsafe {
                    ndk::ALooper_removeFd(self.0, self.1);
                }
            }
        }
        let _registration = Registration(looper, shared.wake.as_raw_fd());
        let choreographer = ndk::AChoreographer_getInstance();
        if choreographer.is_null() {
            shared.fail("Native frame choreographer unavailable");
            return;
        }
        let painter = draw::Painter::new(Arc::downgrade(&shared));
        let mut state = Box::new(FrameLoop {
            shared,
            gpu: None,
            painter,
            choreographer,
            scheduled: false,
            paused: false,
            stop: false,
            active: false,
            dirty: false,
            last_semantics: 0,
            pending_redraw: Vec::new(),
            first_frame: false,
        });
        while !state.stop {
            if state.shared.failed.load(Ordering::Acquire) && !state.scheduled {
                break;
            }
            let now = uptime();
            let wake_at = state.shared.with_scene(|s| s.next_wake()).flatten();
            let timeout = if state.paused {
                -1
            } else {
                wake_at.map_or(-1, |wake| {
                    wake.saturating_sub(now).min(i32::MAX as u64) as i32
                })
            };
            ndk::ALooper_pollOnce(timeout, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            let mut value = 0u64;
            while libc::read(
                state.shared.wake.as_raw_fd(),
                &mut value as *mut _ as *mut c_void,
                8,
            ) > 0
            {}
            state.commands();
            if !state.paused && !state.stop {
                let notices = state
                    .shared
                    .with_scene(|s| s.timers(uptime()))
                    .unwrap_or_default();
                if !notices.is_empty() {
                    state.shared.notify(notices);
                    state.dirty = true;
                }
            }
            state.shared.deliver();
            state.schedule();
        }
        state.gpu.take();
    }
}
impl FrameLoop {
    fn commands(&mut self) {
        let commands = std::mem::take(&mut *self.shared.commands.lock().unwrap());
        for command in commands {
            match command {
                Command::Attach(window) => {
                    if let Some(gpu) = self.gpu.as_mut() {
                        match gpu.reuse_window(&window) {
                            Ok(true) => {
                                lifecycle(&format!(
                                    "Retained context {}x{}",
                                    gpu.width, gpu.height
                                ));
                                self.dirty = true;
                                self.first_frame = true;
                                continue;
                            }
                            Ok(false) => {}
                            Err(reason) => lifecycle(&reason),
                        }
                    }
                    self.gpu.take();
                    match Gpu::new(window) {
                        Ok(gpu) => {
                            lifecycle(&format!(
                                "Attached {}x{} paused={}",
                                gpu.width, gpu.height, self.paused
                            ));
                            self.gpu = Some(gpu);
                            self.dirty = true;
                            self.first_frame = true;
                        }
                        Err(reason) => {
                            lifecycle(&reason);
                            self.shared.fail(reason);
                        }
                    }
                }
                Command::Detach(done) => {
                    lifecycle("Detached");
                    self.gpu.take();
                    self.pending_redraw.clear();
                    let _ = done.send(());
                }
                Command::Pause => {
                    lifecycle("Paused");
                    self.paused = true;
                }
                Command::Resume => {
                    lifecycle("Resumed");
                    self.paused = false;
                    self.dirty = true;
                }
                Command::RequestRedraw(generation) => {
                    self.pending_redraw.push(generation);
                    self.dirty = true;
                }
                Command::Redraw => self.dirty = true,
                Command::Close => {
                    self.stop = true;
                    self.gpu.take();
                }
            }
        }
    }
    fn schedule(&mut self) {
        if !self.scheduled
            && (!self.paused || !self.pending_redraw.is_empty())
            && !self.stop
            && !self.shared.failed.load(Ordering::Acquire)
            && self.gpu.is_some()
            && (self.dirty || self.active)
        {
            self.scheduled = true;
            unsafe {
                ndk::AChoreographer_postVsyncCallback(
                    self.choreographer,
                    Some(frame),
                    self as *mut Self as *mut c_void,
                );
            }
        }
    }
    fn frame(&mut self, time: i64, expected: i64, _deadline: i64) {
        self.scheduled = false;
        if (self.paused && self.pending_redraw.is_empty())
            || self.stop
            || self.shared.closed.load(Ordering::Acquire)
            || self.shared.failed.load(Ordering::Acquire)
        {
            return;
        }
        let Some((active, snapshot)) = self.shared.with_scene(|scene| {
            (
                scene.animate((time / 1_000_000).max(0) as u64),
                scene.snapshot(),
            )
        }) else {
            self.stop = true;
            return;
        };
        self.active = active;
        if let Some(gpu) = self.gpu.as_mut() {
            unsafe {
                ndk::ATrace_beginSection(c"FumoRustFrame".as_ptr());
            }
            unsafe {
                ndk::ATrace_beginSection(c"FumoPaint".as_ptr());
            }
            // Android resizes the SurfaceView asynchronously after native modal
            // geometry changes. Keep pixels anchored to the keyboard's bottom
            // throughout that transition, matching raw touch and accessibility.
            let offset = if snapshot.config.style.mode == crate::SurfaceMode::Keyboard {
                gpu.height as f32 - snapshot.frame.height
            } else {
                0.
            };
            let canvas = gpu.canvas();
            canvas.save();
            canvas.translate((0., offset));
            let outcome = self
                .painter
                .draw(canvas, &snapshot, time as u64 / 1_000_000);
            canvas.restore();
            unsafe {
                ndk::ATrace_endSection();
            }
            self.active |= outcome.animating;
            // Validate and publish the pixels' controls in one scene transaction.
            // Content can change while the immutable snapshot is being painted.
            let semantics = self
                .shared
                .with_scene(|scene| {
                    if !scene.matches_snapshot(&snapshot) {
                        return None;
                    }
                    scene.install_controls(outcome.controls, outcome.nodes);
                    scene.candidate_limit = outcome.candidate_limit;
                    scene.panel_limit = outcome.panel_limit;
                    if let Some(map) = outcome.document_hit {
                        scene.panel_scroll = map.scroll;
                        scene.document_hit = map;
                    }
                    Some(scene.semantic_version())
                })
                .flatten();
            let Some(semantics) = semantics else {
                unsafe {
                    ndk::ATrace_endSection();
                }
                self.dirty = true;
                self.active = true;
                self.schedule();
                return;
            };
            if semantics != self.last_semantics {
                self.last_semantics = semantics;
                self.shared.listener.semantics_changed();
            }
            // The identity belongs to this exact buffer, including when its
            // presentation timestamp resolves several swaps later. FNV-1a32
            // stays exactly representable in Perfetto's numeric counters.
            let profile_hash = snapshot
                .config
                .active_language_id
                .bytes()
                .fold(2166136261u32, |hash, byte| {
                    (hash ^ byte as u32).wrapping_mul(16777619)
                });
            let result = gpu.present(
                expected,
                super::egl::PresentationIdentity {
                    profile_hash,
                    layout_instance: snapshot.layout_instance,
                    keyboard: snapshot.config.style.mode == crate::SurfaceMode::Keyboard,
                },
            );
            unsafe {
                ndk::ATrace_endSection();
            }
            if let Err(reason) = result {
                lifecycle(&reason);
                self.gpu.take();
                self.shared.fail(reason);
            } else {
                if self.first_frame {
                    lifecycle("First buffer presented");
                    self.first_frame = false;
                }
                for generation in std::mem::take(&mut self.pending_redraw) {
                    self.shared.listener.frame_ready(generation);
                }
            }
        }
        self.dirty = false;
        self.schedule();
    }
}
unsafe extern "C" fn frame(data: *const ndk::AChoreographerFrameCallbackData, state: *mut c_void) {
    unsafe {
        let index = ndk::AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex(data);
        let time = ndk::AChoreographerFrameCallbackData_getFrameTimeNanos(data);
        let expected =
            ndk::AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos(
                data, index,
            );
        let deadline =
            ndk::AChoreographerFrameCallbackData_getFrameTimelineDeadlineNanos(data, index);
        let state = &mut *(state as *mut FrameLoop);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            state.frame(time, expected, deadline)
        }))
        .is_err()
        {
            state.stop = true;
            state.shared.fail("Native drawing failed");
        }
    }
}
