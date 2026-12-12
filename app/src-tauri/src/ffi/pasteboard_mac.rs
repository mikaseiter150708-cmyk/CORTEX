//! The pasteboard of macOS for [`super`] (`carry.rs`): `NSPasteboard` is an Objective-C class whose
//! messages are unsafe by signature. Every unsafe call of the shell lives under `src/ffi/` (spec 01
//! §4.3).
#![allow(
    unsafe_code,
    reason = "NSPasteboard is an Objective-C class: its messages are unsafe by signature"
)]

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::NSString;

fn board(name: Option<&str>) -> Result<Retained<AnyObject>, String> {
    let cls = AnyClass::get(c"NSPasteboard").ok_or("NSPasteboard is missing")?;
    let pb: Option<Retained<AnyObject>> = match name {
        // SAFETY: class methods without arguments that return an autoreleased pasteboard
        None => unsafe { msg_send![cls, generalPasteboard] },
        Some(n) => {
            let n = NSString::from_str(n);
            // SAFETY: one NSString argument, a pasteboard back
            unsafe { msg_send![cls, pasteboardWithName: &*n] }
        }
    };
    pb.ok_or_else(|| "no pasteboard".to_string())
}

/// Clear the pasteboard and put `text` on it under each of `types`.
pub fn write(name: Option<&str>, text: &str, types: &[&str]) -> Result<(), String> {
    let pb = board(name)?;
    // SAFETY: `clearContents` takes nothing and returns the change count
    let _: isize = unsafe { msg_send![&*pb, clearContents] };
    let body = NSString::from_str(text);
    for ty in types {
        let t = NSString::from_str(ty);
        // SAFETY: two NSString arguments, a BOOL back
        let ok: Bool = unsafe { msg_send![&*pb, setString: &*body, forType: &*t] };
        if !ok.as_bool() {
            return Err(format!("the pasteboard refused {ty}"));
        }
    }
    Ok(())
}
