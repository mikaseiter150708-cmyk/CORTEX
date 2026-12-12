//! The service's end of the local link (07 §1.4, spec 23): a Unix socket of mode 600 on the Mac; on
//! Windows a named pipe (D-104) that only the current user can open (an access list with the user's
//! SID alone, remote clients refused, the first instance claimed by the service). For each
//! connection the pipe gives the client's process id, and the service checks that the process runs
//! as the same user — the counterpart of the socket's peer uid.

use std::path::Path;

/// The listener of the local link.
#[cfg(unix)]
pub type Listener = tokio::net::UnixListener;

/// Bind the local link at `sock` (a stale socket file is removed first; the new one gets mode 600).
#[cfg(unix)]
pub fn bind(sock: &Path) -> std::io::Result<Listener> {
    let _ = std::fs::remove_file(sock);
    let l = tokio::net::UnixListener::bind(sock)?;
    let _ = cortex_sys::rights::private_file(sock);
    Ok(l)
}

#[cfg(windows)]
#[path = "ffi/pipe_server.rs"]
mod pipe;

/// The listener of the local link: the pipe `cortex_sys::link::pipe_name(sock)`, with the next
/// instance always waiting for a client.
#[cfg(windows)]
pub struct Listener {
    name: String,
    sec: cortex_sys::win::PipeSecurity,
    next: tokio::net::windows::named_pipe::NamedPipeServer,
}

/// What the pipe says about a client: its process id, and whether that process runs as the user
/// of the service.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, Default)]
pub struct PipePeer {
    /// Client process id.
    pub pid: Option<u32>,
    /// The client runs as the same Windows user.
    pub same_user: bool,
}

/// Bind the local link for `sock`: create the first instance of its pipe. Fails if any process
/// has a pipe of that name already (another service of this record, or a squatter).
#[cfg(windows)]
pub fn bind(sock: &Path) -> std::io::Result<Listener> {
    let name = cortex_sys::link::pipe_name(sock);
    let mut sec = cortex_sys::win::PipeSecurity::new()?;
    let next = pipe::create(&name, &mut sec, true)?;
    Ok(Listener { name, sec, next })
}

#[cfg(windows)]
impl Listener {
    async fn fresh(&mut self) -> tokio::net::windows::named_pipe::NamedPipeServer {
        loop {
            match pipe::create(&self.name, &mut self.sec, false) {
                Ok(p) => return p,
                Err(e) => {
                    tracing::warn!(event = "daemon.pipe_create", error = %e);
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        }
    }
}

#[cfg(windows)]
impl axum::serve::Listener for Listener {
    type Io = tokio::net::windows::named_pipe::NamedPipeServer;
    type Addr = PipePeer;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        use std::os::windows::io::AsRawHandle as _;
        loop {
            if let Err(e) = self.next.connect().await {
                tracing::warn!(event = "daemon.pipe_accept", error = %e);
                self.next = self.fresh().await;
                continue;
            }
            let fresh = self.fresh().await;
            let conn = std::mem::replace(&mut self.next, fresh);
            let pid = cortex_sys::win::pipe_client_pid(conn.as_raw_handle());
            let me = cortex_sys::win::current_user();
            let same_user = me.is_some() && pid.and_then(cortex_sys::win::process_user) == me;
            return (conn, PipePeer { pid, same_user });
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(PipePeer::default())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::io::{Read as _, Write as _};

    /// The pipe answers the same user, gives the client's pid, and a second service for the same
    /// record cannot claim the name.
    #[tokio::test]
    async fn pipe_gives_pid_and_same_user_and_refuses_a_second_server() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("cortexd.sock");
        let mut l = super::bind(&sock).unwrap();
        assert!(super::bind(&sock).is_err(), "the first instance is ours");
        let s2 = sock.clone();
        let client = std::thread::spawn(move || {
            let mut c = cortex_sys::link::connect(&s2).unwrap();
            c.write_all(b"ping").unwrap();
            let mut b = [0u8; 4];
            c.read_exact(&mut b).unwrap();
            b
        });
        let (mut io, peer) = axum::serve::Listener::accept(&mut l).await;
        assert_eq!(peer.pid, Some(std::process::id()));
        assert!(peer.same_user);
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut b = [0u8; 4];
        io.read_exact(&mut b).await.unwrap();
        assert_eq!(&b, b"ping");
        io.write_all(b"pong").await.unwrap();
        assert_eq!(&client.join().unwrap(), b"pong");
    }

    /// A read with a time limit ends with `TimedOut` when the service does not answer.
    #[tokio::test]
    async fn client_read_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let sock = dir.path().join("cortexd.sock");
        let mut l = super::bind(&sock).unwrap();
        let s2 = sock.clone();
        let client = std::thread::spawn(move || {
            let mut c = cortex_sys::link::connect(&s2).unwrap();
            c.set_read_timeout(Some(std::time::Duration::from_millis(200)))
                .unwrap();
            let mut b = [0u8; 1];
            c.read(&mut b).map_err(|e| e.kind())
        });
        let (_io, _peer) = axum::serve::Listener::accept(&mut l).await;
        assert_eq!(client.join().unwrap(), Err(std::io::ErrorKind::TimedOut));
    }
}
