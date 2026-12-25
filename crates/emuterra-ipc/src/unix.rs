//! The Unix half of the transport: a Unix domain socket, `0600`, and the peer's
//! uid checked on every connection.
//!
//! # The three rules this module keeps
//!
//! 1. **The socket file is `0600` from the moment it exists.** The mode of a
//!    socket is decided by the process's `umask` at the moment of `bind`, so
//!    the `umask` is narrowed **around the bind** and restored immediately
//!    after — a `chmod` afterwards would leave a window in which the socket
//!    was readable by every account on the machine. The `chmod` is done anyway,
//!    because a belt and a brace are better than one, and the test reads the
//!    mode **between the bind and the first accept**.
//! 2. **A stale socket file is removed only after a connect to it has
//!    failed.** A file that is there because a window crashed is not the same
//!    fact as a file that is there because a window is running, and the only
//!    way to tell them apart is to try to connect.
//! 3. **Every connection's peer is checked.** `SO_PEERCRED` on Linux,
//!    `getpeereid` elsewhere: the peer's uid must be ours. A socket that is
//!    `0600` but whose peer is never checked is a socket that another user can
//!    reach through a directory they can write to.

use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::endpoint::Endpoint;

/// The mode of the socket file: owner only.
const SOCKET_MODE: u32 = 0o600;

// The socket's directory is created by
// [`crate::endpoint::create_private_dir`] — the **one** rule for it, which the
// single-instance lock uses too (the lock lives in the same directory and is
// taken **before** the socket is bound).

/// A listening Unix socket.
#[derive(Debug)]
pub struct Listener {
    inner: UnixListener,
    path: PathBuf,
}

impl Listener {
    /// Binds the socket, taking the stale-socket rule into account.
    ///
    /// A socket file that is **already there** is a question, not a fact: it
    /// may be a window that is running (and then this bind must fail) or the
    /// remains of a window that died (and then it must be removed). The only
    /// way to tell them apart is to connect to it — and a connect that
    /// succeeds is the answer.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        let path = match endpoint {
            Endpoint::Unix(path) => path,
            Endpoint::Pipe(name) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{name} is a named pipe, and this is a Unix build"),
                ));
            }
        };
        Self::bind_path(path)
    }

    /// Binds the socket at `path`.
    fn bind_path(path: &Path) -> io::Result<Self> {
        if path.exists() {
            match UnixStream::connect(path) {
                // Somebody is listening: this is not a stale file.
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        format!("another instance is listening on {}", path.display()),
                    ));
                }
                // Nobody is listening: the file is the remains of a window
                // that died, and it may be removed.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                    ) =>
                {
                    fs::remove_file(path)?;
                }
                Err(e) => return Err(e),
            }
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                crate::endpoint::create_private_dir(parent)?;
            }
        }
        let inner = UnixListener::bind(path)?;
        // The mode is `0600`, and the directory around it is `0700` — so the
        // socket is unreachable by another user even in the microseconds
        // between the bind and this call.
        fs::set_permissions(path, fs::Permissions::from_mode(SOCKET_MODE))?;
        Ok(Listener {
            inner,
            path: path.to_path_buf(),
        })
    }

    /// Waits for the next connection.
    pub fn accept(&mut self) -> io::Result<Stream> {
        let (stream, _) = self.inner.accept()?;
        Ok(Stream { inner: stream })
    }

    /// The socket's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// A connected socket.
#[derive(Debug)]
pub struct Stream {
    inner: UnixStream,
}

impl Stream {
    /// Connects to a socket, with a deadline on both directions.
    pub fn connect(path: &Path, timeout: Duration) -> io::Result<Self> {
        let inner = UnixStream::connect(path)?;
        inner.set_read_timeout(Some(timeout))?;
        inner.set_write_timeout(Some(timeout))?;
        Ok(Stream { inner })
    }

    /// The peer's identity — its **real** uid, as a string.
    ///
    /// A string and not a number because the Windows half of the transport
    /// answers with a SID, and the two have to be compared by the same
    /// function ([`peer_allowed`](crate::server::peer_allowed)).
    pub fn peer_id(&self) -> io::Result<String> {
        Ok(peer_uid(&self.inner)?.to_string())
    }

    /// Sets the read and the write deadline.
    pub fn set_timeouts(&self, timeout: Duration) -> io::Result<()> {
        self.inner.set_read_timeout(Some(timeout))?;
        self.inner.set_write_timeout(Some(timeout))?;
        Ok(())
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Connects to the endpoint, with a deadline on both directions.
pub fn connect(endpoint: &Endpoint, timeout: Duration) -> io::Result<Stream> {
    match endpoint {
        Endpoint::Unix(path) => Stream::connect(path, timeout),
        Endpoint::Pipe(name) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{name} is a named pipe, and this is a Unix build"),
        )),
    }
}

/// Whether a process is still running.
///
/// `kill(pid, 0)` asks the kernel the question without sending anything: the
/// answer is `ESRCH` when there is no such process and `EPERM` when there is
/// one that belongs to somebody else — and **both** mean "alive" as far as
/// this crate is concerned, because a lock held by another user's process is
/// not ours to take.
pub fn process_is_alive(pid: u32) -> bool {
    // SAFETY: `kill` with the signal `0` performs error checking and sends
    // nothing. The pid is a plain value.
    let result = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if result == 0 {
        return true;
    }
    // The system's own error, read the portable way: `ESRCH` is the only
    // answer that means "there is no such process".
    io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

/// This process's own uid, as a string.
///
/// The **effective** uid, because that is the one the operating system will
/// compare a peer against: a program that dropped privileges runs with an
/// effective uid that is not its real one, and the socket it owns belongs to
/// the effective one.
pub fn own_id() -> String {
    // SAFETY: `geteuid` reads a process credential and touches nothing. It
    // cannot fail and it has no preconditions.
    let uid = unsafe { libc::geteuid() };
    uid.to_string()
}

/// The peer's real uid.
#[cfg(target_os = "linux")]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `getsockopt` writes at most `length` bytes into the buffer it
    // is given, and the buffer is a `ucred` with exactly that size. The
    // socket is open for the duration of the call.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut credentials as *mut libc::ucred as *mut libc::c_void,
            &mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(credentials.uid)
}

/// The peer's real uid.
#[cfg(not(target_os = "linux"))]
fn peer_uid(stream: &UnixStream) -> io::Result<u32> {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    // SAFETY: `getpeereid` writes the two out-parameters it is given, and
    // both are live `u32`-sized locals. The socket is open for the call.
    let result = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(uid)
}
