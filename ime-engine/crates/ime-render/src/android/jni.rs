//! The only handwritten JNI: transfer Android Surface/MotionEvent ownership.
//! No drawing commands, geometry, previews or trace vectors cross this boundary.
use super::*;
use ::jni::{
    JNIEnv,
    objects::{JClass, JObject},
    sys::{jboolean, jlong},
};
use ndk_sys as ndk;

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_furrysoftwarefoundation_fumokeyboard_bridge_RustKeyboardView_nativeAttach(
    env: JNIEnv,
    _class: JClass,
    token: jlong,
    surface: JObject,
) -> jboolean {
    if let Some(shared) = shared(token as u64) {
        let window =
            unsafe { ndk::ANativeWindow_fromSurface(env.get_native_interface(), surface.as_raw()) };
        if !window.is_null() {
            shared.command(Command::Attach(NativeWindow(window)));
            return 1;
        }
    }
    0
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_furrysoftwarefoundation_fumokeyboard_bridge_RustKeyboardView_nativeDetach(
    _env: JNIEnv,
    _class: JClass,
    token: jlong,
) {
    if let Some(shared) = shared(token as u64) {
        let (done, wait) = std::sync::mpsc::sync_channel(1);
        shared.command(Command::Detach(done));
        let _ = wait.recv_timeout(std::time::Duration::from_millis(500));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_furrysoftwarefoundation_fumokeyboard_bridge_RustKeyboardView_nativeTouch(
    env: JNIEnv,
    _class: JClass,
    token: jlong,
    event: JObject,
) -> jboolean {
    let Some(shared) = shared(token as u64) else {
        return 0;
    };
    if shared.closed.load(Ordering::Acquire) {
        return 0;
    }
    unsafe {
        let input = ndk::AMotionEvent_fromJava(env.get_native_interface(), event.as_raw());
        if input.is_null() {
            return 0;
        }
        let notices = shared.with_scene(|scene| {
            let action = ndk::AMotionEvent_getAction(input);
            let masked = action & 0xff;
            let now = uptime();
            let mut notices = Vec::new();
            let mut send = |id: i64, x: f32, y: f32, raw_y: f32, time: u64, kind: i32| {
                // A contact survives growth of the bottom-anchored modal viewport.
                // Raw display coordinates remain stable while SurfaceView's local
                // origin changes during its asynchronous window resize.
                let y = scene.project_pointer_y(y, raw_y);
                let event = match kind {
                    0 => ime_layout::PointerEvent::Down { id, x, y, time },
                    1 => ime_layout::PointerEvent::Up { id, x, y, time },
                    _ => ime_layout::PointerEvent::Move { id, x, y, time },
                };
                notices.extend(scene.screen_pointer(event, now));
            };
            match masked {
                0 | 1 | 5 | 6 => {
                    let index = ((action >> 8) & 0xff) as usize;
                    send(
                        ndk::AMotionEvent_getPointerId(input, index) as i64,
                        ndk::AMotionEvent_getX(input, index),
                        ndk::AMotionEvent_getY(input, index),
                        ndk::AMotionEvent_getRawY(input, index),
                        (ndk::AMotionEvent_getEventTime(input) / 1_000_000).max(0) as u64,
                        if masked == 0 || masked == 5 { 0 } else { 1 },
                    );
                }
                2 => {
                    let count = ndk::AMotionEvent_getPointerCount(input);
                    for history in 0..ndk::AMotionEvent_getHistorySize(input) {
                        let time = (ndk::AMotionEvent_getHistoricalEventTime(input, history)
                            / 1_000_000)
                            .max(0) as u64;
                        for index in 0..count {
                            send(
                                ndk::AMotionEvent_getPointerId(input, index) as i64,
                                ndk::AMotionEvent_getHistoricalX(input, index, history),
                                ndk::AMotionEvent_getHistoricalY(input, index, history),
                                ndk::AMotionEvent_getHistoricalRawY(input, index, history),
                                time,
                                2,
                            );
                        }
                    }
                    for index in 0..count {
                        send(
                            ndk::AMotionEvent_getPointerId(input, index) as i64,
                            ndk::AMotionEvent_getX(input, index),
                            ndk::AMotionEvent_getY(input, index),
                            ndk::AMotionEvent_getRawY(input, index),
                            (ndk::AMotionEvent_getEventTime(input) / 1_000_000).max(0) as u64,
                            2,
                        );
                    }
                }
                3 => notices.extend(scene.cancel_pointers(now)),
                _ => {}
            }
            notices
        });
        ndk::AInputEvent_release(input);
        let Some(notices) = notices else {
            return 0;
        };
        // Editor actions must not wait behind this frame thread's EGL swap.
        // Scene ownership has ended before any platform callback is invoked.
        shared.notify(notices);
        shared.deliver();
        shared.command(Command::Redraw);
    }
    1
}
