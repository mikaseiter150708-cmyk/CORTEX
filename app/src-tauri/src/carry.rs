//! Carry over (spec 25 §5): the window's "Copy". The text the preview sheet shows goes onto the
//! pasteboard as plain text together with the marker type `org.nspasteboard.ConcealedType`, so
//! clipboard managers that honour the convention of nspasteboard.org do not keep it. The page never
//! writes the clipboard itself (a browser clipboard cannot be concealed). Whether copying is allowed
//! is the service's setting `carry.allow_copy`; the page asks it before it calls this.

#[cfg(target_os = "macos")]
#[path = "ffi/pasteboard_mac.rs"]
mod mac;

/// The plain text type (`NSPasteboardTypeString`).
#[cfg(target_os = "macos")]
pub const TYPE_TEXT: &str = "public.utf8-plain-text";
/// The marker of nspasteboard.org: content a clipboard manager must not store.
#[cfg(target_os = "macos")]
pub const TYPE_CONCEALED: &str = "org.nspasteboard.ConcealedType";

/// `carry_copy`: put the block on the general pasteboard, concealed. `true` when it is there.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)] // the shape Tauri hands arguments to a command
pub fn carry_copy(text: String) -> Result<bool, String> {
    if text.is_empty() || text.len() > 256 * 1024 {
        return Err("nothing to copy".into());
    }
    #[cfg(target_os = "macos")]
    {
        mac::write(None, &text, &[TYPE_TEXT, TYPE_CONCEALED])?;
        Ok(true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("the pasteboard is a macOS feature".into())
    }
}
