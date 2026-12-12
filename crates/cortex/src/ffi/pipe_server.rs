//! The server end of the local link on Windows (D-104): a named pipe created with an access list
//! that lets only the current user open it (`cortex_sys::win::PipeSecurity`), remote clients
//! refused, and the first instance claimed by this process (no other process of any user can have
//! put a pipe of that name before us). Tokio's call that takes the access list is unsafe, so it
//! lives here under `src/ffi/` (spec 01 §4.3).
#![allow(
    unsafe_code,
    reason = "tokio's named pipe creation with a security descriptor is an unsafe call"
)]

use std::io;
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// Create one instance of the pipe `name`. `first`: fail if any instance exists already.
pub fn create(
    name: &str,
    sec: &mut cortex_sys::win::PipeSecurity,
    first: bool,
) -> io::Result<NamedPipeServer> {
    let mut o = ServerOptions::new();
    o.reject_remote_clients(true).first_pipe_instance(first);
    // SAFETY: `sec` holds a valid SECURITY_ATTRIBUTES with its descriptor for the whole call.
    unsafe { o.create_with_security_attributes_raw(name, sec.as_ptr()) }
}
