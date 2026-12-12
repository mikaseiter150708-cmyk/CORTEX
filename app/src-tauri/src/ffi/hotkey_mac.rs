//! The system-wide shortcut of the launcher (02 §9, `⌥Space`) through Carbon's hot-key API — the
//! one macOS offers for a global shortcut without the accessibility permission. Every unsafe call
//! of the shell lives under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "RegisterEventHotKey and InstallEventHandler are C functions of Carbon"
)]

use std::ffi::c_void;
use std::sync::OnceLock;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: u32,
        list: *const EventTypeSpec,
        user: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
}

/// `'keyb'`
const KEYBOARD: u32 = 0x6B65_7962;
/// `kEventHotKeyPressed`
const PRESSED: u32 = 5;
/// `optionKey`
pub const OPTION: u32 = 1 << 11;
/// `kVK_Space`
pub const SPACE: u32 = 49;

static ON_PRESS: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

extern "C" fn pressed(_call: *mut c_void, _event: *mut c_void, _user: *mut c_void) -> i32 {
    if let Some(f) = ON_PRESS.get() {
        f();
    }
    0
}

/// Register `modifiers + key` for this app; `on_press` runs on the main thread at each press. Call
/// once, on the main thread. `Err` with Carbon's status when the shortcut is taken.
pub fn register(
    key: u32,
    modifiers: u32,
    on_press: Box<dyn Fn() + Send + Sync>,
) -> Result<(), i32> {
    if ON_PRESS.set(on_press).is_err() {
        return Err(-1);
    }
    let spec = EventTypeSpec {
        event_class: KEYBOARD,
        event_kind: PRESSED,
    };
    let mut handler: *mut c_void = std::ptr::null_mut();
    let mut hot: *mut c_void = std::ptr::null_mut();
    // SAFETY: the application target, a static callback, one event type, out pointers we own
    let rc = unsafe {
        InstallEventHandler(
            GetApplicationEventTarget(),
            pressed,
            1,
            &raw const spec,
            std::ptr::null_mut(),
            &raw mut handler,
        )
    };
    if rc != 0 {
        return Err(rc);
    }
    // SAFETY: a key code, a modifier mask, our id ('cxlh', 1), the application target
    let rc = unsafe {
        RegisterEventHotKey(
            key,
            modifiers,
            EventHotKeyId {
                signature: 0x6378_6C68,
                id: 1,
            },
            GetApplicationEventTarget(),
            0,
            &raw mut hot,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(rc)
    }
}
