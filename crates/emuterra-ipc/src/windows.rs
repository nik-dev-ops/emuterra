//! The Windows half of the transport: a named pipe whose name carries the
//! user's SID, created for that SID and nobody else, with the client's SID
//! compared on every connection.
//!
//! # The four rules this module keeps
//!
//! 1. **The pipe's name carries the SID** — `\\.\pipe\emuterra-<SID>`. A pipe
//!    is a flat, machine-wide namespace: a name that does not carry the SID
//!    can be opened from another user's session, and the name is the only
//!    thing that is checked before the connection is made.
//! 2. **The pipe's security descriptor grants that SID and nobody else.** The
//!    descriptor is built from an SDDL string that names the SID explicitly,
//!    so the pipe is not reachable by another account even by name.
//! 3. **Remote clients are refused** — `PIPE_REJECT_REMOTE_CLIENTS`. A pipe
//!    that a machine on the network may open is a pipe that another machine
//!    may open.
//! 4. **The client's SID is compared with ours** — through
//!    `GetNamedPipeClientProcessId` and the client's process token. The
//!    descriptor is the first gate; this is the second, and it is the one that
//!    names the peer in the refusal.
//!
//! The `windows-sys` features this module uses are listed in the crate's
//! `Cargo.toml`.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_NO_DATA,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, SYNCHRONIZE,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    PeekNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::endpoint::Endpoint;

/// Connects to the endpoint, waiting for it to be free.
pub fn connect(endpoint: &Endpoint, timeout: Duration) -> io::Result<Stream> {
    match endpoint {
        Endpoint::Pipe(name) => Stream::connect(name, timeout),
        Endpoint::Unix(path) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is a socket path, and this is a Windows build",
                path.display()
            ),
        )),
    }
}

/// Whether a process is still running.
pub fn process_is_alive(pid: u32) -> bool {
    process_is_alive_impl(pid)
}

/// How long the reader waits between two peeks at the pipe.
///
/// A **poll** and not a wait: `PeekNamedPipe` answers immediately with the
/// number of bytes that are waiting, so the reader asks, sleeps a moment and
/// asks again until the deadline. The interval is short enough that a
/// keystroke's worth of latency is not noticeable and long enough that a
/// waiting reader does not spin.
const PEEK_INTERVAL: Duration = Duration::from_millis(2);

/// A listening named pipe.
#[derive(Debug)]
pub struct Listener {
    name: String,
    /// The instance that is waiting for a client.
    pending: HANDLE,
}

// SAFETY: the handle is owned **exclusively** by this value — there is no
// other way to reach it — and it is used by one thread at a time. Moving the
// value to another thread moves the ownership with it, and a pipe handle is
// usable from any thread of the process.
unsafe impl Send for Listener {}

impl Listener {
    /// Creates the first instance of the pipe.
    ///
    /// The security descriptor grants the current user's SID and nobody else;
    /// the name carries the same SID. Both come from the operating system and
    /// neither is written out by hand.
    pub fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        let name = match endpoint {
            Endpoint::Pipe(name) => name,
            Endpoint::Unix(path) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "{} is a socket path, and this is a Windows build",
                        path.display()
                    ),
                ));
            }
        };
        // The FIRST instance is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`: if
        // another process already owns the name (a squatter with a permissive
        // descriptor), creation fails instead of joining it.
        Ok(Listener {
            name: name.clone(),
            pending: Self::create_instance(name, true)?,
        })
    }

    /// Creates one instance of the pipe.
    fn create_instance(name: &str, first: bool) -> io::Result<HANDLE> {
        let wide = wide(name);
        let descriptor = SecurityDescriptor::for_current_user()?;
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                if first {
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE
                } else {
                    PIPE_ACCESS_DUPLEX
                },
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                64 * 1024,
                64 * 1024,
                0,
                descriptor.attributes(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }

    /// The pipe's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Waits for the next client.
    ///
    /// The instance that was waiting becomes the client's pipe and a **new**
    /// instance is created for the next client — a pipe has a fixed number of
    /// instances and the server keeps one pending at all times.
    pub fn accept(&mut self) -> io::Result<Stream> {
        let connected = self.pending;
        // SAFETY: `connected` is a pipe instance this listener owns, and
        // `ConnectNamedPipe` blocks until a client arrives. The overlap
        // pointer is null, which is the synchronous form.
        let result = unsafe { ConnectNamedPipe(connected, std::ptr::null_mut()) };
        if result == 0 {
            let error = io::Error::last_os_error();
            // A client that connected between the creation of the instance and
            // this call is already connected — that is not a failure.
            if error.raw_os_error() != Some(ERROR_PIPE_CONNECTED as i32) {
                // SAFETY: `connected` is a handle this listener owns.
                unsafe { CloseHandle(connected) };
                return Err(error);
            }
        }
        let next = Self::create_instance(&self.name, false)?;
        self.pending = next;
        Ok(Stream {
            handle: connected,
            deadline: None,
        })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.pending != INVALID_HANDLE_VALUE {
            // SAFETY: the handle is one this listener created and has not
            // handed to a client.
            unsafe { CloseHandle(self.pending) };
        }
    }
}

/// A connected pipe.
#[derive(Debug)]
pub struct Stream {
    handle: HANDLE,
    /// When the read must give up, if a deadline was set.
    deadline: Option<Instant>,
}

// SAFETY: as for `Listener` — the handle is owned exclusively by this value
// and is used by one thread at a time.
unsafe impl Send for Stream {}

impl Stream {
    /// Connects to a pipe, waiting for it to be free.
    ///
    /// `ERROR_PIPE_BUSY` means every instance of the pipe is taken; the
    /// client waits for one with `WaitNamedPipeW` and tries again.
    pub fn connect(name: &str, timeout: Duration) -> io::Result<Self> {
        let wide = wide(name);
        let deadline = Instant::now() + timeout;
        loop {
            // SAFETY: `wide` is a NUL-terminated wide string that outlives the
            // call, and every other argument is a plain value.
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    // The server may learn who we are but may not act as us
                    // (SQOS identification), so a squatting server cannot
                    // impersonate the user.
                    FILE_ATTRIBUTE_NORMAL | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                let stream = Stream {
                    handle,
                    deadline: Some(deadline),
                };
                // Authenticate the SERVER before a byte is sent: its process
                // must belong to our own SID; otherwise the stream is dropped
                // (the handle closed) and nothing was written.
                stream.verify_server_is_us()?;
                return Ok(stream);
            }
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(code) if code == ERROR_PIPE_BUSY as i32 => {
                    if Instant::now() >= deadline {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("the pipe {name} was busy for {} ms", timeout.as_millis()),
                        ));
                    }
                    // SAFETY: `wide` is a NUL-terminated wide string that
                    // outlives the call, and the timeout is a plain value.
                    let waited = unsafe { WaitNamedPipeW(wide.as_ptr(), 50) };
                    let _ = waited;
                }
                Some(code) if code == ERROR_FILE_NOT_FOUND as i32 => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("there is no pipe at {name}"),
                    ));
                }
                _ => return Err(error),
            }
        }
    }

    /// The client's identity — its **SID**, as a string.
    pub fn peer_id(&self) -> io::Result<String> {
        let mut process_id: u32 = 0;
        // SAFETY: `self.handle` is a pipe instance this stream owns, and the
        // out-parameter is a live local.
        let ok = unsafe { GetNamedPipeClientProcessId(self.handle, &mut process_id) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if process_id == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the pipe's client is not a process of this machine",
            ));
        }
        sid_of_process(process_id)
    }

    /// Fails unless the pipe's server process runs as the current user.
    fn verify_server_is_us(&self) -> io::Result<()> {
        let mut process_id: u32 = 0;
        // SAFETY: `self.handle` is a pipe handle this stream owns and the
        // out-parameter is a live local.
        let ok = unsafe { GetNamedPipeServerProcessId(self.handle, &mut process_id) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let server = sid_of_process(process_id)?;
        if server != own_id() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the pipe's server does not run as the current user, so nothing was sent",
            ));
        }
        Ok(())
    }

    /// Sets the read deadline.
    pub fn set_timeouts(&mut self, timeout: Duration) -> io::Result<()> {
        self.deadline = Some(Instant::now() + timeout);
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if self.handle != INVALID_HANDLE_VALUE {
            // SAFETY: the handle is one this stream owns.
            unsafe { CloseHandle(self.handle) };
        }
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            let mut available: u32 = 0;
            // SAFETY: `self.handle` is a pipe instance this stream owns, and
            // the out-parameters are live locals. A null buffer asks only how
            // many bytes are waiting.
            let ok = unsafe {
                PeekNamedPipe(
                    self.handle,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                let error = io::Error::last_os_error();
                // A closed pipe is the end of the stream, not a failure of it.
                if matches!(
                    error.raw_os_error(),
                    Some(code) if code == ERROR_BROKEN_PIPE as i32 || code == ERROR_NO_DATA as i32
                ) {
                    return Ok(0);
                }
                return Err(error);
            }
            if available > 0 {
                let wanted = available.min(buf.len() as u32);
                let mut read: u32 = 0;
                // SAFETY: `buf` is a live slice of at least `wanted` bytes and
                // the count is written into a live local.
                let ok = unsafe {
                    ReadFile(
                        self.handle,
                        buf.as_mut_ptr(),
                        wanted,
                        &mut read,
                        std::ptr::null_mut(),
                    )
                };
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                return Ok(read as usize);
            }
            if let Some(deadline) = self.deadline {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "the pipe did not deliver anything before the deadline",
                    ));
                }
            }
            std::thread::sleep(PEEK_INTERVAL);
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut written: u32 = 0;
        // SAFETY: `buf` is a live slice of `buf.len()` bytes and the count is
        // written into a live local.
        let ok = unsafe {
            WriteFile(
                self.handle,
                buf.as_ptr(),
                buf.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(written as usize)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// This process's own identity — its **SID**, as a string.
pub fn own_id() -> String {
    user_sid().unwrap_or_else(|| "unknown-user".to_string())
}

/// The current user's SID, as a string (`S-1-5-21-…`).
pub fn user_sid() -> Option<String> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle that must not be
    // closed, and the token is closed by `CloseHandle` below.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let sid = sid_of_token(token);
        CloseHandle(token);
        sid
    }
}

/// The SID of the user the token belongs to.
fn sid_of_token(token: HANDLE) -> Option<String> {
    let mut length: u32 = 0;
    // SAFETY: the first call asks how many bytes the answer needs and passes
    // no buffer, which is the documented way to size the second call.
    unsafe {
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut length);
        if length == 0 {
            return None;
        }
        // The buffer is a `Vec<u64>` and not a `Vec<u8>`: a `TOKEN_USER` holds
        // a pointer, and a byte buffer would not be aligned for it.
        let words = (length as usize).div_ceil(8);
        let mut buffer = vec![0u64; words];
        let size = (words * 8) as u32;
        if GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut length,
        ) == 0
        {
            return None;
        }
        // The buffer now holds a `TOKEN_USER`, whose first field is the SID
        // and the attributes it carries.
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        sid_to_string(user.User.Sid)
    }
}

/// The SID of the user a process runs as.
fn sid_of_process(process_id: u32) -> io::Result<String> {
    // SAFETY: the process is opened for a query and closed below. A process
    // that has already exited cannot be opened, and that is an error the
    // caller is told about.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut token: HANDLE = std::ptr::null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        CloseHandle(process);
        if opened == 0 {
            return Err(io::Error::last_os_error());
        }
        let sid = sid_of_token(token);
        CloseHandle(token);
        sid.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the pipe's client's token does not name a user",
            )
        })
    }
}

/// Whether a process is still running.
fn process_is_alive_impl(pid: u32) -> bool {
    // SAFETY: the process is opened for a wait and closed below.
    unsafe {
        let process = OpenProcess(SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return false;
        }
        let waited = WaitForSingleObject(process, 0);
        CloseHandle(process);
        // **`WAIT_TIMEOUT` means the process is still running.** A
        // `WaitForSingleObject` with a zero timeout returns `WAIT_TIMEOUT`
        // while the object has not signalled — and a process signals when it
        // **exits** — and `WAIT_OBJECT_0` once it has exited. An earlier
        // version of this function answered the other way round, so every
        // **live** holder was "not alive" and its lock was taken over from
        // under it, on Windows, by the next start of the program. It was found
        // by `ci/win-test.sh` through `a_lock_whose_holder_lives_is_refused`
        // and `a_lock_whose_holder_is_this_process_is_refused`.
        waited == windows_sys::Win32::Foundation::WAIT_TIMEOUT
    }
}

/// A SID as the string the operating system writes (`S-1-5-21-…`).
fn sid_to_string(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    let mut text: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: `sid` is a live SID and the out-parameter receives the string
    // the call allocates. The string is freed below.
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut text) };
    if ok == 0 || text.is_null() {
        return None;
    }
    let mut length = 0usize;
    // SAFETY: `text` is a NUL-terminated wide string the call above
    // allocated.
    unsafe {
        while *text.add(length) != 0 {
            length += 1;
        }
        let slice = std::slice::from_raw_parts(text, length);
        let owned = String::from_utf16_lossy(slice);
        LocalFree(text.cast());
        Some(owned)
    }
}

/// The security descriptor that grants the current user's SID and nobody
/// else.
struct SecurityDescriptor {
    descriptor: *mut std::ffi::c_void,
    attributes: SECURITY_ATTRIBUTES,
}

impl SecurityDescriptor {
    /// Builds the descriptor from an SDDL string that names the SID.
    fn for_current_user() -> io::Result<Self> {
        let sid = user_sid().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the current user's SID could not be read, so the pipe cannot be created",
            )
        })?;
        Self::for_sid(&sid)
    }

    /// Builds the descriptor for one SID.
    fn for_sid(sid: &str) -> io::Result<Self> {
        // `D:` is the DACL, `P:` protects it from inheritance, `A;;GA` allows
        // everything to the SID that follows.
        let sddl = format!("D:P(A;;GA;;;{sid})");
        let wide = wide(&sddl);
        let mut descriptor: windows_sys::Win32::Security::PSECURITY_DESCRIPTOR =
            std::ptr::null_mut();
        // SAFETY: `wide` is a NUL-terminated wide string that outlives the
        // call, and the out-parameter receives the descriptor the call
        // allocates. The descriptor is freed by `LocalFree` in `Drop`.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        Ok(SecurityDescriptor {
            descriptor,
            attributes,
        })
    }

    /// The attributes the pipe is created with.
    fn attributes(&self) -> &SECURITY_ATTRIBUTES {
        &self.attributes
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: the descriptor was allocated by
            // `ConvertStringSecurityDescriptorToSecurityDescriptorW` and is
            // freed exactly once, here.
            unsafe { LocalFree(self.descriptor.cast()) };
        }
    }
}

/// A string as a NUL-terminated wide string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_user_has_a_sid() {
        let sid = user_sid().expect("the current user's SID is readable");
        assert!(sid.starts_with("S-1-"), "{sid}");
    }

    /// A second listener cannot join an existing pipe name, and the
    /// client authenticates the server before it sends anything.
    #[test]
    fn the_first_instance_cannot_be_squatted_and_the_server_is_verified() {
        let name = format!(r"\\.\pipe\emuterra-test-first-{}", std::process::id());
        let endpoint = Endpoint::Pipe(name.clone());
        let first = Listener::bind(&endpoint).expect("the first instance is created");
        assert!(
            Listener::bind(&endpoint).is_err(),
            "a second creator of the same name must be refused"
        );
        // The server of this pipe is this very process, so the client passes.
        let client = Stream::connect(&name, Duration::from_secs(2)).expect("connects");
        client.verify_server_is_us().expect("the server is us");
        drop(client);
        drop(first);
    }

    #[test]
    fn a_wide_string_is_nul_terminated() {
        let text = wide("abc");
        assert_eq!(text, vec![b'a' as u16, b'b' as u16, b'c' as u16, 0]);
    }
}
