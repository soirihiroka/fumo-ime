//! EGL objects are created, used and destroyed only on the native frame thread.
use skia_safe::{
    ColorType, Surface,
    gpu::{
        self, SurfaceOrigin,
        gl::{FramebufferInfo, Interface},
    },
};
use std::{
    collections::VecDeque,
    ffi::{CStr, CString, c_char, c_void},
    ptr,
    sync::{Mutex, OnceLock},
};

type Display = *mut c_void;
type Context = *mut c_void;
type EglSurface = *mut c_void;
type Config = *mut c_void;
#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native: *mut c_void) -> Display;
    fn eglInitialize(display: Display, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        display: Display,
        attributes: *const i32,
        configs: *mut Config,
        count: i32,
        found: *mut i32,
    ) -> u32;
    fn eglCreateContext(
        display: Display,
        config: Config,
        shared: Context,
        attributes: *const i32,
    ) -> Context;
    fn eglCreateWindowSurface(
        display: Display,
        config: Config,
        window: *mut ndk_sys::ANativeWindow,
        attributes: *const i32,
    ) -> EglSurface;
    fn eglMakeCurrent(
        display: Display,
        draw: EglSurface,
        read: EglSurface,
        context: Context,
    ) -> u32;
    fn eglSwapBuffers(display: Display, surface: EglSurface) -> u32;
    fn eglSwapInterval(display: Display, interval: i32) -> u32;
    fn eglQuerySurface(
        display: Display,
        surface: EglSurface,
        attribute: i32,
        value: *mut i32,
    ) -> u32;
    fn eglQueryString(display: Display, name: i32) -> *const c_char;
    fn eglSurfaceAttrib(display: Display, surface: EglSurface, attribute: i32, value: i32) -> u32;
    fn eglDestroyContext(display: Display, context: Context) -> u32;
    fn eglDestroySurface(display: Display, surface: EglSurface) -> u32;
    fn eglGetError() -> i32;
    fn eglGetProcAddress(name: *const c_char) -> *const c_void;
}
#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const c_char, message: *const c_char) -> i32;
}
unsafe extern "C" {
    fn __system_property_get(name: *const c_char, value: *mut c_char) -> i32;
}

pub struct NativeWindow(pub *mut ndk_sys::ANativeWindow);
// Acquired ANativeWindow reference may be transferred between threads. Only the
// frame thread touches it after transfer; Drop releases that exact reference.
unsafe impl Send for NativeWindow {}
impl Drop for NativeWindow {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ndk_sys::ANativeWindow_release(self.0) }
        }
    }
}

/// EGL_DEFAULT_DISPLAY is process-global, including Android HWUI and other
/// keyboard/preview/editor surfaces. Retain our initialization for the process
/// lifetime: per-window eglTerminate can invalidate a peer's current context.
/// Opaque display handles are stored as addresses, never dereferenced in Rust.
fn process_display() -> Result<Display, String> {
    static DISPLAY: OnceLock<usize> = OnceLock::new();
    static INITIALIZE: Mutex<()> = Mutex::new(());
    if let Some(display) = DISPLAY.get() {
        return Ok(*display as Display);
    }
    let _initialize = INITIALIZE.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(display) = DISPLAY.get() {
        return Ok(*display as Display);
    }
    let display = unsafe { eglGetDisplay(ptr::null_mut()) };
    if display.is_null() || unsafe { eglInitialize(display, ptr::null_mut(), ptr::null_mut()) } == 0
    {
        return Err(format!("EGL initialize failed: {:x}", unsafe {
            eglGetError()
        }));
    }
    // The mutex serializes successful initialization; errors remain retryable.
    let _ = DISPLAY.set(display as usize);
    Ok(display)
}

/// Per-window guard installed before any fallible EGL/Skia setup. Locals
/// created afterwards unwind first, with this context still current.
struct EglObjects {
    display: Display,
    context: Context,
    surface: EglSurface,
    current: bool,
}
impl Drop for EglObjects {
    fn drop(&mut self) {
        unsafe {
            if self.current {
                eglMakeCurrent(
                    self.display,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                );
            }
            if !self.surface.is_null() {
                eglDestroySurface(self.display, self.surface);
            }
            if !self.context.is_null() {
                eglDestroyContext(self.display, self.context);
            }
        }
    }
}

pub struct Gpu {
    surface: Option<Surface>,
    context: Option<gpu::DirectContext>,
    egl: EglObjects,
    pub width: i32,
    pub height: i32,
    config: Config,
    timestamps: Option<FrameTimestamps>,
    // EGL surface must be destroyed before its acquired native-window reference.
    _window: NativeWindow,
}
impl Gpu {
    pub fn new(window: NativeWindow) -> Result<Self, String> {
        let _startup = super::TraceSection::new(c"FumoGpuCreate");
        unsafe {
            if window.0.is_null() {
                return Err("IME native window is null".into());
            }
            let initial_width = ndk_sys::ANativeWindow_getWidth(window.0);
            let initial_height = ndk_sys::ANativeWindow_getHeight(window.0);
            if initial_width <= 0 || initial_height <= 0 {
                return Err(format!(
                    "IME native window has invalid size {initial_width}x{initial_height}"
                ));
            }
            let display = {
                let _display = super::TraceSection::new(c"FumoEglDisplay");
                process_display()?
            };
            let mut egl = EglObjects {
                display,
                context: ptr::null_mut(),
                surface: ptr::null_mut(),
                current: false,
            };
            // Android transparent IME margin requires an alpha channel. No MSAA
            // resolve or CPU bitmap upload is needed for Skia's analytic AA.
            let attributes = [
                0x3033, 4, 0x3040, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3026, 8, 0x3038,
            ];
            let mut config = ptr::null_mut();
            let mut found = 0;
            if eglChooseConfig(display, attributes.as_ptr(), &mut config, 1, &mut found) == 0
                || found == 0
                || config.is_null()
            {
                return Err("No RGBA8 GLES EGL configuration".into());
            }
            let context_trace = super::TraceSection::new(c"FumoEglContext");
            egl.context = eglCreateContext(
                display,
                config,
                ptr::null_mut(),
                [0x3098, 3, 0x3038].as_ptr(),
            );
            if egl.context.is_null() {
                egl.context = eglCreateContext(
                    display,
                    config,
                    ptr::null_mut(),
                    [0x3098, 2, 0x3038].as_ptr(),
                );
            }
            if egl.context.is_null() {
                return Err(format!("GLES context creation failed: {:x}", eglGetError()));
            }
            drop(context_trace);
            let window_trace = super::TraceSection::new(c"FumoEglWindow");
            egl.surface = eglCreateWindowSurface(display, config, window.0, [0x3038].as_ptr());
            if egl.surface.is_null()
                || eglMakeCurrent(display, egl.surface, egl.surface, egl.context) == 0
            {
                return Err(format!(
                    "IME EGL surface creation failed: {:x}",
                    eglGetError()
                ));
            }
            egl.current = true;
            eglSwapInterval(display, 1);
            let (mut width, mut height) = (0, 0);
            if eglQuerySurface(display, egl.surface, 0x3057, &mut width) == 0
                || eglQuerySurface(display, egl.surface, 0x3056, &mut height) == 0
            {
                return Err(format!(
                    "IME EGL surface size unavailable: {:x}",
                    eglGetError()
                ));
            }
            if width <= 0 || height <= 0 {
                return Err(format!("IME EGL surface has invalid size {width}x{height}"));
            }
            drop(window_trace);
            let skia_trace = super::TraceSection::new(c"FumoSkiaContext");
            let interface = Interface::new_load_with(|name| {
                let Ok(name) = CString::new(name) else {
                    return ptr::null();
                };
                let address = eglGetProcAddress(name.as_ptr());
                if address.is_null() {
                    libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) as *const c_void
                } else {
                    address
                }
            })
            .ok_or("Skia GLES interface unavailable")?;
            let mut direct = gpu::direct_contexts::make_gl(interface, None)
                .ok_or("Skia GLES context unavailable")?;
            let target = gpu::backend_render_targets::make_gl(
                (width, height),
                0,
                8,
                FramebufferInfo {
                    fboid: 0,
                    format: gpu::gl::Format::RGBA8.into(),
                    ..Default::default()
                },
            );
            let surface = gpu::surfaces::wrap_backend_render_target(
                &mut direct,
                &target,
                SurfaceOrigin::BottomLeft,
                ColorType::RGBA8888,
                None,
                None,
            )
            .ok_or("Skia window target unavailable")?;
            drop(skia_trace);
            let timestamps = FrameTimestamps::new(display, egl.surface);
            Ok(Self {
                surface: Some(surface),
                context: Some(direct),
                egl,
                width,
                height,
                config,
                timestamps,
                _window: window,
            })
        }
    }
    pub fn canvas(&mut self) -> &skia_safe::Canvas {
        self.surface.as_mut().unwrap().canvas()
    }
    /// SurfaceHolder sends create+change and subsequent size changes for one
    /// buffer queue. Keep its GL/Skia context and glyph/shader caches alive.
    /// Like Android's renderer, resize recreates the window target, not GL.
    pub fn reuse_window(&mut self, window: &NativeWindow) -> Result<bool, String> {
        if self._window.0 != window.0 {
            return Ok(false);
        }
        unsafe {
            let requested = (
                ndk_sys::ANativeWindow_getWidth(window.0),
                ndk_sys::ANativeWindow_getHeight(window.0),
            );
            if requested == (self.width, self.height) {
                return Ok(true);
            }
            if requested.0 <= 0 || requested.1 <= 0 {
                return Err("Invalid resized native surface".into());
            }
            self.context.as_mut().unwrap().flush_and_submit();
            self.surface.take();
            if let Some(mut timestamps) = self.timestamps.take() {
                timestamps.finish(self.egl.display, self.egl.surface);
            }
            if eglMakeCurrent(
                self.egl.display,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
            {
                return Err(format!(
                    "Unbinding resized EGL surface failed: {:x}",
                    eglGetError()
                ));
            }
            self.egl.current = false;
            if eglDestroySurface(self.egl.display, self.egl.surface) == 0 {
                return Err(format!(
                    "Destroying resized EGL target failed: {:x}",
                    eglGetError()
                ));
            }
            self.egl.surface = ptr::null_mut();
            self.egl.surface =
                eglCreateWindowSurface(self.egl.display, self.config, window.0, [0x3038].as_ptr());
            if self.egl.surface.is_null()
                || eglMakeCurrent(
                    self.egl.display,
                    self.egl.surface,
                    self.egl.surface,
                    self.egl.context,
                ) == 0
            {
                return Err(format!(
                    "Resized EGL surface unavailable: {:x}",
                    eglGetError()
                ));
            }
            self.egl.current = true;
            eglSwapInterval(self.egl.display, 1);
            let (mut width, mut height) = (0, 0);
            if eglQuerySurface(self.egl.display, self.egl.surface, 0x3057, &mut width) == 0
                || eglQuerySurface(self.egl.display, self.egl.surface, 0x3056, &mut height) == 0
                || width <= 0
                || height <= 0
            {
                return Err("Resized EGL target has no valid dimensions".into());
            }
            let direct = self.context.as_mut().unwrap();
            direct.reset(None);
            let target = gpu::backend_render_targets::make_gl(
                (width, height),
                0,
                8,
                FramebufferInfo {
                    fboid: 0,
                    format: gpu::gl::Format::RGBA8.into(),
                    ..Default::default()
                },
            );
            self.surface = Some(
                gpu::surfaces::wrap_backend_render_target(
                    direct,
                    &target,
                    SurfaceOrigin::BottomLeft,
                    ColorType::RGBA8888,
                    None,
                    None,
                )
                .ok_or("Resized Skia target unavailable")?,
            );
            self.width = width;
            self.height = height;
            self.timestamps = FrameTimestamps::new(self.egl.display, self.egl.surface);
            Ok(true)
        }
    }
    pub fn present(&mut self, expected: i64, identity: PresentationIdentity) -> Result<(), String> {
        unsafe {
            ndk_sys::ATrace_beginSection(c"FumoSkiaSubmit".as_ptr());
        }
        self.context.as_mut().unwrap().flush_and_submit();
        unsafe {
            ndk_sys::ATrace_endSection();
        }
        // A swap can succeed after Skia has abandoned its GPU context, leaving
        // a permanently blank stream. Treat context loss/OOM as a renderer
        // failure so the platform rebuilds it instead of accepting blank frames.
        let context = self.context.as_mut().unwrap();
        if context.is_device_lost() {
            return Err("Skia GPU device/context lost".into());
        }
        if context.oomed() {
            return Err("Skia GPU allocation failed".into());
        }
        unsafe {
            // Like AOSP HWUI's GLES pipeline, queue this completed UI buffer
            // immediately. A future video-style presentation timestamp adds
            // queue latency to interactive UI; Choreographer already paces us.
            // Read the next ID before this exact swap, not after it. A successful
            // swap is submission only; presentation evidence is collected later.
            let frame = self.timestamps.as_mut().and_then(|timestamps| {
                timestamps.next(self.egl.display, self.egl.surface, expected, identity)
            });
            ndk_sys::ATrace_beginSection(c"FumoEglSwap".as_ptr());
            let result = eglSwapBuffers(self.egl.display, self.egl.surface);
            ndk_sys::ATrace_endSection();
            if result == 0 {
                return Err(format!("EGL swap failed: {:x}", eglGetError()));
            }
            if let Some(timestamps) = self.timestamps.as_mut() {
                timestamps.swapped(self.egl.display, self.egl.surface, frame);
            }
        }
        Ok(())
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some(timestamps) = self.timestamps.as_mut() {
            timestamps.finish(self.egl.display, self.egl.surface);
        }
        // Skia GPU objects must be released before EglObjects unbinds GL. The
        // declaration order then destroys EGL before releasing ANativeWindow.
        self.surface.take();
        if !self.egl.current {
            if let Some(context) = self.context.as_mut() {
                context.abandon();
            }
        }
        self.context.take();
    }
}

// Public Khronos extension, checked per display and per timestamp:
// https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_get_frame_timestamps.txt
// Opt in before surface attachment with `setprop debug.fumo.egl_timestamps log`.
// Values `1`/`trace` collect counters; `log` also dumps the bounded sample ring
// on detach. Disabled mode performs no per-frame property queries or logging.
const EGL_TIMESTAMPS: i32 = 0x3430;
const DISPLAY_PRESENT_TIME: i32 = 0x343A;
const RENDERING_COMPLETE_TIME: i32 = 0x3435;
const COMPOSITION_LATCH_TIME: i32 = 0x3436;
const TIMESTAMP_PENDING: i64 = -2;
const TIMESTAMP_INVALID: i64 = -1;
const MAX_PENDING: usize = 64;
const MAX_SAMPLES: usize = 4096;
const POLL_BUDGET: usize = 8;
type NextFrameId = unsafe extern "C" fn(Display, EglSurface, *mut u64) -> u32;
type GetTimestamps =
    unsafe extern "C" fn(Display, EglSurface, u64, i32, *const i32, *mut i64) -> u32;
type TimestampSupported = unsafe extern "C" fn(Display, EglSurface, i32) -> u32;

#[derive(Clone, Copy)]
pub(super) struct PresentationIdentity {
    pub profile_hash: u32,
    pub layout_instance: u64,
    pub keyboard: bool,
}
#[derive(Clone, Copy)]
struct PendingFrame {
    id: u64,
    expected: i64,
    submitted: i64,
    identity: PresentationIdentity,
    surface_id: u64,
}
#[derive(Clone, Copy)]
struct PresentedFrame {
    frame: PendingFrame,
    present: i64,
    rendering: i64,
    latch: i64,
}
struct FrameTimestamps {
    source_id: u64,
    next_id: NextFrameId,
    get: GetTimestamps,
    names: [i32; 3],
    count: usize,
    pending: VecDeque<PendingFrame>,
    samples: VecDeque<PresentedFrame>,
    dump: bool,
    submitted: u64,
    presented: u64,
    invalid: u64,
    query_errors: u64,
    pending_evicted: u64,
    samples_evicted: u64,
    last_present: Option<i64>,
}
impl FrameTimestamps {
    fn new(display: Display, surface: EglSurface) -> Option<Self> {
        let mut property = [0 as c_char; 92];
        let length = unsafe {
            __system_property_get(c"debug.fumo.egl_timestamps".as_ptr(), property.as_mut_ptr())
        };
        if length <= 0 {
            return None;
        }
        let mode = unsafe { CStr::from_ptr(property.as_ptr()) }.to_bytes();
        if !matches!(mode, b"1" | b"trace" | b"log") {
            return None;
        }
        unsafe {
            let extensions = eglQueryString(display, 0x3055);
            if extensions.is_null()
                || !CStr::from_ptr(extensions)
                    .to_bytes()
                    .split(|c| *c == b' ')
                    .any(|extension| extension == b"EGL_ANDROID_get_frame_timestamps")
            {
                frame_log("unavailable: EGL_ANDROID_get_frame_timestamps not advertised");
                return None;
            }
            let next = eglGetProcAddress(c"eglGetNextFrameIdANDROID".as_ptr());
            let get = eglGetProcAddress(c"eglGetFrameTimestampsANDROID".as_ptr());
            let supported = eglGetProcAddress(c"eglGetFrameTimestampSupportedANDROID".as_ptr());
            if next.is_null() || get.is_null() || supported.is_null() {
                frame_log("unavailable: EGL frame timestamp entry points missing");
                return None;
            }
            let supported: TimestampSupported = std::mem::transmute(supported);
            if supported(display, surface, DISPLAY_PRESENT_TIME) == 0 {
                frame_log("unavailable: display-present timestamps unsupported");
                return None;
            }
            let mut names = [DISPLAY_PRESENT_TIME, 0, 0];
            let mut count = 1;
            for name in [RENDERING_COMPLETE_TIME, COMPOSITION_LATCH_TIME] {
                if supported(display, surface, name) != 0 {
                    names[count] = name;
                    count += 1;
                }
            }
            if eglSurfaceAttrib(display, surface, EGL_TIMESTAMPS, 1) == 0 {
                frame_log(&format!(
                    "unavailable: enabling EGL timestamps failed {:x}",
                    eglGetError()
                ));
                return None;
            }
            frame_log(&format!(
                "enabled surface={surface:p} mode={} timestamps={count}",
                String::from_utf8_lossy(mode)
            ));
            static NEXT_SOURCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            Some(Self {
                source_id: NEXT_SOURCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                next_id: std::mem::transmute(next),
                get: std::mem::transmute(get),
                names,
                count,
                pending: VecDeque::with_capacity(MAX_PENDING),
                samples: VecDeque::with_capacity(if mode == b"log" { MAX_SAMPLES } else { 0 }),
                dump: mode == b"log",
                submitted: 0,
                presented: 0,
                invalid: 0,
                query_errors: 0,
                pending_evicted: 0,
                samples_evicted: 0,
                last_present: None,
            })
        }
    }
    fn next(
        &mut self,
        display: Display,
        surface: EglSurface,
        expected: i64,
        identity: PresentationIdentity,
    ) -> Option<PendingFrame> {
        let mut id = 0;
        if unsafe { (self.next_id)(display, surface, &mut id) } == 0 {
            self.query_errors += 1;
            return None;
        }
        Some(PendingFrame {
            id,
            expected,
            submitted: monotonic_ns(),
            identity,
            surface_id: self.source_id,
        })
    }
    fn swapped(&mut self, display: Display, surface: EglSurface, frame: Option<PendingFrame>) {
        self.submitted += 1;
        if let Some(frame) = frame {
            if self.pending.len() == MAX_PENDING {
                self.pending.pop_front();
                self.pending_evicted += 1;
            }
            self.pending.push_back(frame);
        }
        self.poll(display, surface, POLL_BUDGET);
        if unsafe { ndk_sys::ATrace_isEnabled() } {
            unsafe {
                ndk_sys::ATrace_setCounter(
                    c"FumoEglPendingFrames".as_ptr(),
                    self.pending.len() as i64,
                );
            }
        }
    }
    fn poll(&mut self, display: Display, surface: EglSurface, budget: usize) {
        for _ in 0..budget.min(self.pending.len()) {
            let Some(frame) = self.pending.pop_front() else {
                break;
            };
            let mut values = [TIMESTAMP_INVALID; 3];
            if unsafe {
                (self.get)(
                    display,
                    surface,
                    frame.id,
                    self.count as i32,
                    self.names.as_ptr(),
                    values.as_mut_ptr(),
                )
            } == 0
            {
                self.query_errors += 1;
                let error = unsafe { eglGetError() };
                if self.query_errors <= 8 {
                    frame_log(&format!("query-error id={} error={error:x}", frame.id));
                }
                continue;
            }
            if values[0] == TIMESTAMP_PENDING {
                // An unresolved/discarded frame must not hide subsequent
                // timestamps. Poll a bounded set of distinct IDs each swap.
                self.pending.push_back(frame);
                continue;
            }
            if values[0] <= 0 {
                self.invalid += 1;
                continue;
            }
            let sample = PresentedFrame {
                frame,
                present: values[0],
                rendering: self.value(RENDERING_COMPLETE_TIME, &values),
                latch: self.value(COMPOSITION_LATCH_TIME, &values),
            };
            self.presented += 1;
            if unsafe { ndk_sys::ATrace_isEnabled() } {
                // ATrace counters are process-wide. Keep one resolved buffer's
                // identity/timestamps contiguous across concurrent preview and
                // keyboard render threads so the collector can pair them.
                static COUNTERS: Mutex<()> = Mutex::new(());
                let _counters = COUNTERS.lock().unwrap_or_else(|error| error.into_inner());
                unsafe {
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglFrameId".as_ptr(),
                        frame.id.min(i64::MAX as u64) as i64,
                    );
                    ndk_sys::ATrace_setCounter(c"FumoEglPresentNs".as_ptr(), sample.present);
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglProfileHash".as_ptr(),
                        frame.identity.profile_hash as i64,
                    );
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglLayoutInstance".as_ptr(),
                        frame.identity.layout_instance as i64,
                    );
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglKeyboard".as_ptr(),
                        i64::from(frame.identity.keyboard),
                    );
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglSurfaceId".as_ptr(),
                        frame.surface_id as i64,
                    );
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglSubmitToPresentNs".as_ptr(),
                        sample.present.saturating_sub(frame.submitted),
                    );
                    ndk_sys::ATrace_setCounter(
                        c"FumoEglExpectedToPresentNs".as_ptr(),
                        sample.present.saturating_sub(frame.expected),
                    );
                    if let Some(previous) = self.last_present {
                        ndk_sys::ATrace_setCounter(
                            c"FumoEglPresentDeltaNs".as_ptr(),
                            sample.present.saturating_sub(previous),
                        );
                    }
                }
            }
            self.last_present = Some(sample.present);
            if self.dump {
                if self.samples.len() == MAX_SAMPLES {
                    self.samples.pop_front();
                    self.samples_evicted += 1;
                }
                self.samples.push_back(sample);
            }
        }
    }
    fn value(&self, name: i32, values: &[i64; 3]) -> i64 {
        self.names[..self.count]
            .iter()
            .position(|value| *value == name)
            .map_or(TIMESTAMP_INVALID, |index| values[index])
    }
    fn finish(&mut self, display: Display, surface: EglSurface) {
        // Nonblocking final collection. There is no glFinish, fence wait, sleep,
        // extra swap or modified presentation deadline in the evidence path.
        self.poll(display, surface, MAX_PENDING);
        // The same ANativeWindow can outlive this EGL surface. Do not leave its
        // optional timestamp tracking enabled after the evidence session ends.
        unsafe {
            eglSurfaceAttrib(display, surface, EGL_TIMESTAMPS, 0);
        }
        frame_log(&format!(
            "summary surface={surface:p} submitted={} presented={} invalid={} query_errors={} pending_evicted={} samples_evicted={} pending={}",
            self.submitted,
            self.presented,
            self.invalid,
            self.query_errors,
            self.pending_evicted,
            self.samples_evicted,
            self.pending.len()
        ));
        if self.dump {
            for sample in &self.samples {
                frame_log(&format!(
                    "frame surface={surface:p} id={} expected_ns={} submitted_ns={} present_ns={} rendering_ns={} latch_ns={}",
                    sample.frame.id,
                    sample.frame.expected,
                    sample.frame.submitted,
                    sample.present,
                    sample.rendering,
                    sample.latch
                ));
            }
        }
    }
}
fn monotonic_ns() -> i64 {
    unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        if libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) != 0 {
            return 0;
        }
        (time.tv_sec as i64)
            .saturating_mul(1_000_000_000)
            .saturating_add(time.tv_nsec as i64)
    }
}
fn frame_log(message: &str) {
    if let Ok(message) = CString::new(message) {
        unsafe {
            __android_log_write(4, c"FumoEglFrames".as_ptr(), message.as_ptr());
        }
    }
}
