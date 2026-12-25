//! `emuterra-ptyx` — pseudo-terminal, one API, two implementations.
//!
//! **On Unix we do not use `portable-pty`**, because it does not expose `tcsetpgrp`
//! and does not create a process group — and `tcsetpgrp` is the condition for Ctrl+C
//! to work as job control instead of killing the application.
//!
//! This file is the API and the shared parts. Implementations:
//!  - [`unix`] — `posix_openpt` + `fork` with `pre_exec`, `tcsetpgrp`, `kill(-pgid,
//!    …)`, `PR_SET_CHILD_SUBREAPER`
//!  - [`windows`] — ConPTY via `portable-pty` + a Job Object that `portable-pty` does
//!    **not** create on its own

use std::ffi::OsString;
use std::io;
#[cfg(all(windows, feature = "conpty"))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};

#[cfg(unix)]
mod unix;
// The Windows file is **always** compiled: the terminal's guards (the raw
// mode, the size, the echo) live in it, and they are needed by every
// consumer. The pseudoconsole half inside it is behind the `conpty` feature,
// so the file compiles without `portable-pty` at all.
#[cfg(windows)]
mod windows;

/// The terminal's echo — turned off while a secret is read — and the
/// terminal's **raw mode**, its **size** and the **changes** of that size.
pub mod terminal;

pub use terminal::{terminal_size, RawMode, ResizeWatch};

#[cfg(unix)]
pub use unix::{reap_pid, UnixPty};
/// Runs `create` while this process is marked as ignoring `Ctrl+C`, under the
/// process-wide lock every spawn takes. Windows only, and only meaningful with
/// the `conpty` feature — the attribute it manipulates is the Windows console's.
#[cfg(all(windows, feature = "conpty"))]
pub use windows::with_console_ctrl_c_ignored;
#[cfg(all(windows, feature = "conpty"))]
pub use windows::{ConPty, WindowsChild};

/// Selects a Windows-safe working directory for a child process.
#[cfg(all(windows, feature = "conpty"))]
pub fn windows_working_directory(path: &Path) -> io::Result<(PathBuf, bool)> {
    windows::windows_working_directory(path)
}

/// Subsystem error. The messages are in English because the user reads
/// them.
#[derive(Debug)]
pub enum PtyError {
    /// The operation is not implemented in this build configuration.
    Unsupported(&'static str),
    /// Invalid UTF-16 from the console output (unpaired high surrogate).
    Utf16(&'static str),
    /// I/O out of the `std::io::Error` family, with context where possible.
    Io(io::Error),
}

impl std::fmt::Display for PtyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PtyError::Unsupported(what) => write!(f, "not supported: {what}"),
            PtyError::Utf16(what) => write!(f, "invalid UTF-16 from console: {what}"),
            PtyError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PtyError {}

impl From<io::Error> for PtyError {
    fn from(e: io::Error) -> Self {
        PtyError::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, PtyError>;

/// POSIX signal numbers. On Unix these are the values `kill` expects; on
/// Windows `signal()` emulates a subset (SIGHUP, SIGINT, SIGQUIT, SIGTERM,
/// SIGKILL) and returns an error for the rest instead of silently ignoring the
/// call.
///
/// These values are **given by the POSIX standard**, not an arbitrary project
/// choice, so they are exempt from the "nothing is hardcoded" rule.
pub const SIGHUP: i32 = 1;
pub const SIGINT: i32 = 2;
pub const SIGQUIT: i32 = 3;
pub const SIGKILL: i32 = 9;
pub const SIGTERM: i32 = 15;
pub const SIGWINCH: i32 = 28;

/// Signal name for messages and logs. Never the single source of truth in
/// `PtyError`'s `Display`, but it helps a human read the error.
/// How many descriptors or handles **this process** currently holds.
///
/// It lives here rather than in the test that needs it because it needs `unsafe`,
/// and `emuterra-ptyx` is the crate that already holds the platform calls. A test
/// in `emuterra-cli` cannot make this call at all — that crate sets `unsafe_code =
/// "forbid"`, which cannot be overridden, only `deny` can.
///
/// `None` on a platform with neither, and the caller **skips with a reason**:
/// returning `0` there would be a passing lie.
#[cfg(target_os = "linux")]
pub fn descriptor_count() -> Option<u64> {
    let n = std::fs::read_dir("/proc/self/fd").ok()?.count();
    Some(n as u64)
}

#[cfg(windows)]
pub fn descriptor_count() -> Option<u64> {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
    // SAFETY: `GetCurrentProcess` returns the pseudo-handle `-1`, which is valid in
    // every process for the whole of its lifetime, and `count` is a live `&mut u32`
    // for the duration of the call and not touched afterwards. Both are the
    // documented contract of the two functions; nothing else is assumed and no
    // pointer derived from them escapes this block.
    unsafe {
        let mut count: u32 = 0;
        if GetProcessHandleCount(GetCurrentProcess(), &mut count) == 0 {
            return None;
        }
        Some(count as u64)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn descriptor_count() -> Option<u64> {
    None
}

/// The process's own **working set**, in bytes — the resident memory a budget
/// budget reads (the transfer memory ceiling).
///
/// The platform's own reader, not an estimate: on Windows `GetProcessMemoryInfo`
/// (`WorkingSetSize`), on Linux the resident pages of `/proc/self/statm`. It
/// lives here for the same reason as [`descriptor_count`]: the crates that
/// measure budgets forbid `unsafe`, and this one already carries the Windows
/// process APIs.
#[cfg(target_os = "linux")]
pub fn working_set_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[cfg(windows)]
pub fn working_set_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: `GetCurrentProcess` returns the pseudo-handle `-1`, valid in every
    // process for its whole lifetime, and `counters` is a live, correctly sized
    // `&mut PROCESS_MEMORY_COUNTERS` for the duration of the call and not touched
    // afterwards — the documented contract of `GetProcessMemoryInfo`. No pointer
    // derived from them escapes this block.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) == 0 {
            return None;
        }
        Some(counters.WorkingSetSize as u64)
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn working_set_bytes() -> Option<u64> {
    None
}

/// The process's own **private** bytes — the memory it has committed for
/// itself, which is the number a leak shows up in.
///
/// The working set is what the *system* thinks the process is using, and it
/// does not shrink when the process gives memory back, so it cannot answer
/// "did the closed session give its memory back". The private bytes do: on
/// Windows they are the `PrivateUsage` counter of the process (the same
/// number the task manager's "Memory (private)" column shows), on Linux the
/// resident pages of `/proc/self/statm`.
///
/// It lives here for the same reason as [`working_set_bytes`]: the crates
/// that measure budgets forbid `unsafe`, and this one already holds the
/// Windows process APIs.
#[cfg(windows)]
pub fn private_bytes() -> Option<u64> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: `GetCurrentProcess` returns the pseudo-handle `-1`, valid in
    // every process for its whole lifetime, and `counters` is a live, correctly
    // sized `&mut PROCESS_MEMORY_COUNTERS_EX` for the duration of the call
    // and not touched afterwards. `GetProcessMemoryInfo` is documented to
    // accept the `_EX` structure (its first member is the size of the
    // structure, and the two layouts agree on every member up to
    // `PrivateUsage`), and the cast only gives the call the pointer type its
    // signature names. No pointer derived from them escapes this block.
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        );
        if ok == 0 {
            return None;
        }
        Some(counters.PrivateUsage as u64)
    }
}

#[cfg(target_os = "linux")]
pub fn private_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: u64 = text.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn private_bytes() -> Option<u64> {
    None
}

/// Make a closed stdout pipe end the process quietly, like coreutils do.
///
/// Rust starts every program with `SIGPIPE` ignored, so `emt hosts | head -1`
/// turned the closed pipe into a `println!` panic and a crash report. On Unix the
/// default action is restored (the shell sees 141 and nothing is printed); on
/// Windows there is no signal and the caller's panic hook handles the message.
/// It lives here because the command-line crate forbids `unsafe`.
#[cfg(unix)]
pub fn restore_default_sigpipe() {
    // SAFETY: `signal` with `SIG_DFL` only resets the disposition of one signal and
    // is called once at the start of `main`, before any thread exists.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

#[cfg(not(unix))]
pub fn restore_default_sigpipe() {}

/// A **tee** on one of the process's own standard descriptors (1 or 2): what is
/// written to it still reaches where it went, **and** is kept, so the caller can
/// look at it when the work is done.
///
/// It exists for the command line's `--json` failure contract: the commands
/// print their faults with `eprintln!`, and `main` is the one place that turns
/// a failure into the JSON object — it needs the text the command wrote and
/// whether anything was written to stdout. On Unix it is `dup2` on the
/// descriptor (`libc` is here, the command-line crate forbids `unsafe`), on
/// Windows `SetStdHandle` on the standard handle; on other platforms
/// [`FdTee::start`] answers `None` and the caller keeps the plain text.
#[cfg(unix)]
pub struct FdTee {
    fd: i32,
    saved: i32,
    reader: Option<std::thread::JoinHandle<Vec<u8>>>,
}

#[cfg(unix)]
impl FdTee {
    /// Starts the tee on `fd`. `None` when a descriptor cannot be made.
    pub fn start(fd: i32) -> Option<FdTee> {
        use std::io::{Read, Write};
        use std::os::fd::FromRawFd;
        let mut ends = [0i32; 2];
        // SAFETY: `ends` is a two-element array, which is what `pipe` fills.
        if unsafe { libc::pipe(ends.as_mut_ptr()) } != 0 {
            return None;
        }
        // SAFETY: `dup` copies a descriptor this process owns; the copy is closed
        // in `finish` (or below, when the setup fails).
        let saved = unsafe { libc::dup(fd) };
        if saved < 0 {
            // SAFETY: both ends were just made by `pipe` and are owned here.
            unsafe {
                libc::close(ends[0]);
                libc::close(ends[1]);
            }
            return None;
        }
        // SAFETY: `saved` is the copy made above, owned by this `File` from now
        // on (the thread writes to it; `finish` restores `fd` from its own dup).
        let target_fd = unsafe { libc::dup(saved) };
        if target_fd < 0 {
            // SAFETY: the three descriptors were made above and are owned here.
            unsafe {
                libc::close(ends[0]);
                libc::close(ends[1]);
                libc::close(saved);
            }
            return None;
        }
        // SAFETY: `ends[0]` and `target_fd` are descriptors made above, each owned
        // by exactly one `File` from here on.
        let (mut read_end, mut target) = unsafe {
            (
                std::fs::File::from_raw_fd(ends[0]),
                std::fs::File::from_raw_fd(target_fd),
            )
        };
        // SAFETY: `ends[1]` is the write end made above; `dup2` makes `fd` an alias
        // of it, and the original is closed because `fd` now holds the only copy.
        unsafe {
            if libc::dup2(ends[1], fd) < 0 {
                libc::close(ends[1]);
                libc::close(saved);
                return None;
            }
            libc::close(ends[1]);
        }
        let reader = std::thread::Builder::new()
            .name("fd-tee".into())
            .spawn(move || {
                let mut kept = Vec::new();
                let mut buffer = [0u8; 8192];
                while let Ok(n) = read_end.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    kept.extend_from_slice(&buffer[..n]);
                    // A closed far end must not end the tee: keep reading.
                    let _ = target.write_all(&buffer[..n]);
                    let _ = target.flush();
                }
                kept
            })
            .ok()?;
        Some(FdTee {
            fd,
            saved,
            reader: Some(reader),
        })
    }

    /// Ends the tee: `fd` is what it was, and the bytes that were written to it
    /// come back.
    pub fn finish(mut self) -> Vec<u8> {
        // SAFETY: `saved` is the copy made in `start`; `dup2` puts it back on `fd`,
        // which closes the pipe's write end and lets the reader see the end.
        unsafe {
            libc::dup2(self.saved, self.fd);
            libc::close(self.saved);
        }
        self.reader
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    }
}

/// The Windows half of the tee: the process's **standard handle** is replaced
/// (`SetStdHandle`) by the write end of a pipe, and a thread copies the pipe to
/// the original handle while keeping the bytes. The standard library asks
/// `GetStdHandle` on every write, so `println!` and `eprintln!` land in the pipe.
/// A console handle is written with `WriteConsoleW` (the text is UTF-8 and the
/// console is not), any other handle with `WriteFile`.
#[cfg(windows)]
pub struct FdTee {
    which: u32,
    saved: usize,
    write_end: Option<std::os::windows::io::OwnedHandle>,
    reader: Option<std::thread::JoinHandle<Vec<u8>>>,
}

#[cfg(windows)]
fn write_to_original(handle: usize, console: bool, bytes: &[u8], pending: &mut Vec<u8>) {
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::Console::WriteConsoleW;
    if !console {
        let mut offset = 0usize;
        while offset < bytes.len() {
            let mut written = 0u32;
            let chunk = (bytes.len() - offset).min(1 << 20) as u32;
            // SAFETY: `handle` is the process's own standard handle, kept open
            // for the length of the tee; the buffer outlives the call.
            let ok = unsafe {
                WriteFile(
                    handle as *mut core::ffi::c_void,
                    bytes[offset..].as_ptr(),
                    chunk,
                    &mut written,
                    core::ptr::null_mut(),
                )
            };
            if ok == 0 || written == 0 {
                return;
            }
            offset += written as usize;
        }
        return;
    }
    pending.extend_from_slice(bytes);
    let valid = match std::str::from_utf8(pending) {
        Ok(text) => text.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => pending.len(),
    };
    let text = String::from_utf8_lossy(&pending[..valid]).into_owned();
    pending.drain(..valid);
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut offset = 0usize;
    while offset < wide.len() {
        let mut written = 0u32;
        let chunk = (wide.len() - offset).min(1 << 14) as u32;
        // SAFETY: as above; `wide` outlives the call.
        let ok = unsafe {
            WriteConsoleW(
                handle as *mut core::ffi::c_void,
                wide[offset..].as_ptr().cast(),
                chunk,
                &mut written,
                core::ptr::null(),
            )
        };
        if ok == 0 || written == 0 {
            return;
        }
        offset += written as usize;
    }
}

#[cfg(windows)]
impl FdTee {
    /// Starts the tee on `fd` (1 is stdout, 2 is stderr). `None` when the
    /// process has no such handle (a GUI process) or a pipe cannot be made.
    pub fn start(fd: i32) -> Option<FdTee> {
        use std::io::Read;
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        };
        use windows_sys::Win32::System::Pipes::CreatePipe;
        let which = match fd {
            1 => STD_OUTPUT_HANDLE,
            2 => STD_ERROR_HANDLE,
            _ => return None,
        };
        // SAFETY: `GetStdHandle` only reads the process's standard handle.
        let saved = unsafe { GetStdHandle(which) };
        if saved.is_null() || saved == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut console_mode = 0u32;
        // SAFETY: `saved` is a handle the process owns; the call fills a `u32`.
        let console = unsafe { GetConsoleMode(saved, &mut console_mode) } != 0;
        let mut read_raw: *mut core::ffi::c_void = core::ptr::null_mut();
        let mut write_raw: *mut core::ffi::c_void = core::ptr::null_mut();
        // SAFETY: both out-parameters are valid pointers to a handle.
        if unsafe { CreatePipe(&mut read_raw, &mut write_raw, core::ptr::null(), 0) } == 0 {
            return None;
        }
        // SAFETY: `CreatePipe` returned two handles, each owned by exactly one
        // value from here on.
        let (read_end, write_end) = unsafe {
            (
                OwnedHandle::from_raw_handle(read_raw),
                OwnedHandle::from_raw_handle(write_raw),
            )
        };
        let raw_write = std::os::windows::io::AsRawHandle::as_raw_handle(&write_end);
        // SAFETY: `raw_write` is open for as long as `write_end` lives, and
        // `finish` puts `saved` back before it is closed.
        if unsafe { SetStdHandle(which, raw_write) } == 0 {
            return None;
        }
        let original = saved as usize;
        let reader = std::thread::Builder::new()
            .name("fd-tee".into())
            .spawn(move || {
                let mut file = std::fs::File::from(read_end);
                let mut kept = Vec::new();
                let mut pending = Vec::new();
                let mut buffer = [0u8; 8192];
                while let Ok(n) = file.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    kept.extend_from_slice(&buffer[..n]);
                    write_to_original(original, console, &buffer[..n], &mut pending);
                }
                kept
            })
            .ok()?;
        Some(FdTee {
            which,
            saved: original,
            write_end: Some(write_end),
            reader: Some(reader),
        })
    }

    /// Ends the tee: the handle is what it was, and the bytes that were written
    /// to it come back.
    pub fn finish(mut self) -> Vec<u8> {
        use windows_sys::Win32::System::Console::SetStdHandle;
        // SAFETY: `saved` is the handle `start` read; it is still open (the tee
        // never closed it).
        unsafe {
            SetStdHandle(self.which, self.saved as *mut core::ffi::c_void);
        }
        // Closing the last write end lets the reader see the end of the pipe.
        drop(self.write_end.take());
        self.reader
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    }
}

/// No tee on this platform: the caller keeps the plain text.
#[cfg(not(any(unix, windows)))]
pub struct FdTee;

#[cfg(not(any(unix, windows)))]
impl FdTee {
    pub fn start(_fd: i32) -> Option<FdTee> {
        None
    }

    pub fn finish(self) -> Vec<u8> {
        Vec::new()
    }
}

pub fn signal_name(sig: i32) -> &'static str {
    match sig {
        SIGHUP => "SIGHUP",
        SIGINT => "SIGINT",
        SIGQUIT => "SIGQUIT",
        SIGKILL => "SIGKILL",
        SIGTERM => "SIGTERM",
        SIGWINCH => "SIGWINCH",
        _ => "signal",
    }
}

/// Process exit status.
///
/// `code` and `signal` are mutually exclusive: a process either has an exit code
/// or was killed by a signal, never both. A signal-killed process has
/// `code == None` and `signal == Some(n)` — that is the distinction
/// `ExitStatus::success` has to see, because people read "code 130" (128+2) as
/// success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    pub code: Option<i32>,
    pub signal: Option<i32>,
}

impl ExitStatus {
    pub fn success(&self) -> bool {
        self.code == Some(0) && self.signal.is_none()
    }
}

/// Terminal dimensions. `px` is the physical size of the terminal; `None` means
/// "unknown" and `ioctl` gets zero in both fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    pub rows: u16,
    pub cols: u16,
    pub px: Option<(u16, u16)>,
}

impl PtySize {
    /// **The argument order is `(cols, rows)`**, not `(rows, cols)`. A mistake
    /// here stays invisible until the first resize, hence the separate test.
    pub fn new(cols: u16, rows: u16) -> Self {
        PtySize {
            rows,
            cols,
            px: None,
        }
    }

    pub fn with_pixels(mut self, w: u16, h: u16) -> Self {
        self.px = Some((w, h));
        self
    }
}

impl Default for PtySize {
    fn default() -> Self {
        PtySize::new(80, 24)
    }
}

/// A handle that waits for a pty's **output** without holding the pty's lock.
///
/// ## Why this exists
///
/// A reader that polls a pty pays the poll interval on every byte: a
/// reader that slept 16 ms between looks made a keystroke wait for that sleep
/// before it was written into the console, and the console's echo waited for
/// the next look before it was painted.
///
/// A waiter removes the poll from the **fast** path: the thread that reads the
/// console's pipe blocks until there is something to read, and is woken by the
/// pipe itself. What is left of the timeout is a **safety net** — the bound on
/// how long a reader waits before it looks again — not the interval it sleeps
/// through.
///
/// ## Why it is a separate handle and not a method on the pty
///
/// Because the reader must not hold the pty's lock while it waits. The lock
/// is what the writer (a keystroke) and the resizer take; a reader that held
/// it across a wait would make every keystroke wait for that wait. The
/// handle is clonable and owns no borrow of the pty, so the reader can wait
/// with the lock released and take it only for the read itself.
///
/// ## The two flavours
///
/// * **Counting** (Windows, ConPTY): the crate's own reader thread reads the
///   console's pipe, so the crate knows when bytes arrived. The waiter counts
///   what was produced and what the consumer took, and returns as soon as
///   there is a difference.
/// * **Waking only** (Unix): the master is read by the caller, so the crate
///   cannot know when bytes arrived without looking. The waiter then only
///   carries the **wake-up** — a closed tab, an input that arrived — and the
///   caller looks when it is woken.
#[derive(Clone)]
pub struct OutputWaiter {
    inner: Arc<WaiterInner>,
}

struct WaiterInner {
    state: Mutex<WaiterState>,
    wake: Condvar,
}

struct WaiterState {
    /// The chunks the pty has produced (the counting flavour only).
    produced: u64,
    /// The chunks the consumer has taken.
    consumed: u64,
    /// Whether this waiter knows about output at all.
    counts: bool,
}

impl OutputWaiter {
    /// A waiter of the given flavour. `counts` says whether the crate knows
    /// when output arrived.
    pub(crate) fn new(counts: bool) -> OutputWaiter {
        OutputWaiter {
            inner: Arc::new(WaiterInner {
                state: Mutex::new(WaiterState {
                    produced: 0,
                    consumed: 0,
                    counts,
                }),
                wake: Condvar::new(),
            }),
        }
    }

    /// Waits until output may be available, or the timeout passes.
    ///
    /// `true` means "look now"; `false` means "nothing yet, or the wait was
    /// woken by something else" (a closed tab, for instance).
    pub fn wait(&self, timeout: std::time::Duration) -> bool {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state.counts && state.produced > state.consumed {
            return true;
        }
        let (state, _) = self
            .inner
            .wake
            .wait_timeout(state, timeout)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.counts && state.produced > state.consumed
    }

    /// Wakes a reader that is waiting.
    ///
    /// The reader looks again and finds whatever the waker wanted it to see:
    /// a closed tab, or an input that has to be written at once.
    pub fn notify(&self) {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.inner.wake.notify_all();
        drop(state);
    }

    /// The pty produced a chunk.
    ///
    /// **Windows only.** The Unix path reads the master itself and cannot say
    /// when bytes arrived, so its waiter carries the wake-up only (`counts` is
    /// false) and these two counters stay unread there.
    #[cfg(windows)]
    pub(crate) fn signal_output(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.produced += 1;
        self.inner.wake.notify_all();
    }

    /// The consumer has taken everything that was produced.
    #[cfg(windows)]
    pub(crate) fn mark_consumed(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.consumed = state.produced;
    }
}

/// Uniform interface. Same semantics on both platforms.
#[cfg(any(unix, feature = "conpty"))]
pub trait Pty: Send {
    /// Reads from the child. `Ok(0)` means EOF: the child has closed every copy
    /// of the slave side. On Windows, `Ok(0)` means "ConPTY has closed the
    /// write end of the pipe".
    ///
    /// The implementation returns `Err` with `ErrorKind::Interrupted` when a
    /// signal interrupts `read`; the caller **must** retry the call.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;

    /// Writes to the child.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize>;

    /// Changes the dimensions. The dimensions apply immediately and raise
    /// `SIGWINCH` in the child's process group.
    fn resize(&mut self, cols: u16, rows: u16, px: Option<(u16, u16)>) -> io::Result<()>;

    /// Sends a signal. On Unix to the child's **entire process group** (negative
    /// pgid), not just the leader — the shell and its children all get the
    /// signal together, which is the only behaviour `ssh` inside a terminal
    /// expects.
    fn signal(&mut self, sig: i32) -> io::Result<()>;

    /// A handle that waits for this pty's output **without holding the pty's
    /// lock** — see [`OutputWaiter`].
    ///
    /// `None` when the implementation has no event to wait on; the caller then
    /// falls back to its own poll.
    fn output_waiter(&mut self) -> Option<OutputWaiter> {
        None
    }

    /// Puts the master in non-blocking mode, so [`Pty::read`] returns
    /// `ErrorKind::WouldBlock` instead of waiting for the child to say
    /// something.
    ///
    /// A caller that wants the blocking behaviour simply does not call this.
    fn set_nonblocking(&mut self, on: bool) -> io::Result<()>;

    /// Child pid. On Unix that is also the pgid.
    fn child_id(&self) -> u32;

    /// Non-blocking exit status. `Ok(None)` means "still running".
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>>;

    /// Immediate kill (`SIGKILL` on Unix). For a graceful shutdown use
    /// `signal(SIGHUP)` and then `signal(SIGTERM)`.
    fn kill(&mut self) -> io::Result<()>;

    /// Whether the foreground terminal has echo disabled, when the platform
    /// can report it. Linux uses this to recognize hidden password input.
    fn echo_is_off(&self) -> Option<bool> {
        None
    }

    /// The foreground local process command line, when the platform can identify it.
    fn foreground_command_line(&self) -> Option<Vec<String>> {
        None
    }

    /// Why the thread that reads this pty **panicked**, when it did.
    ///
    /// `None` while the pty is alive and after an ordinary end. It is the one
    /// fact that separates "the program finished" from "the code that read it
    /// fell over", and the window has to be able to say which one happened.
    ///
    /// A **default**, because most pty implementations have no reader thread of
    /// their own: on Unix the master is read by the render loop, so there is no
    /// thread to panic.
    fn fault(&self) -> Option<String> {
        None
    }

    /// Master fdesc on Unix. It exists because job control is unverifiable from
    /// outside without it: `tcgetpgrp` is the only way to see whether
    /// `tcsetpgrp` actually ran.
    #[cfg(unix)]
    fn master_fd(&self) -> Option<std::os::fd::RawFd>;
}

/// Description of the process started under a pty.
#[derive(Debug, Clone, Default)]
pub struct PtyCommand {
    pub program: OsString,
    pub args: Vec<OsString>,
    /// The **environment** the child is started with, **on top of** the one
    /// this process has.
    ///
    /// The shell integration needs `ZDOTDIR` (zsh reads its startup files from
    /// there and from nowhere else), and a shell that is started without the
    /// ability to say "read *this* directory first" cannot be integrated. The
    /// child's environment is **inherited** and these variables are **added
    /// to** it — a child that got only these variables would have no `PATH`
    /// and no `HOME`, which is a shell nobody can use.
    ///
    /// The order is the order they are added in, and a variable named twice
    /// keeps its **last** value, the way a shell's own environment does.
    pub env: Vec<(OsString, OsString)>,
    /// Requested child working directory, when the caller needs to pin it.
    pub current_dir: Option<PathBuf>,
    pub size: PtySize,
}

impl PtyCommand {
    pub fn new(program: impl Into<OsString>) -> Self {
        PtyCommand {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            current_dir: None,
            size: PtySize::default(),
        }
    }

    pub fn arg(mut self, a: impl Into<OsString>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, it: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        self.args.extend(it.into_iter().map(Into::into));
        self
    }

    /// One environment variable the child is started with.
    ///
    /// The value is **added to** the inherited environment and not a
    /// replacement of it: a child with only this one variable has no `PATH`.
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    pub fn current_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.current_dir = Some(path.into());
        self
    }

    pub fn size(mut self, size: PtySize) -> Self {
        self.size = size;
        self
    }
}

/// Child side — the process under the pty.
#[cfg(unix)]
pub type PtyChild = unix::Child;
#[cfg(all(windows, feature = "conpty"))]
pub type PtyChild = windows::WindowsChild;

/// Result of `spawn`: the master side and the child side.
#[cfg(any(unix, feature = "conpty"))]
pub struct PtyPair {
    pub master: Box<dyn Pty>,
    pub child: PtyChild,
}

#[cfg(any(unix, feature = "conpty"))]
impl Drop for PtyPair {
    /// Ends the child's **process group** and reaps it.
    ///
    /// ## Why this exists, and what it was costing
    ///
    /// There was no `Drop` at all, so every `PtyPair` that went out of scope left its
    /// child running. That is not only untidy:
    ///
    /// * **In the application**, closing a tab left the shell alive. Every session the
    ///   user opened, and every session they had closed by the time they quit, was still
    ///   running with its pty.
    /// * **In the test suite**, every test that opened a shell leaked one, and the
    ///   `emuterra-ui` test binaries then **hung at exit** rather than finishing — the
    ///   harness waits for the process to exit, and a shell left behind keeps the
    ///   process group alive. Measured on this machine: six of this project's own test
    ///   binaries were still running hours later, one of them for **a day and three
    ///   hours**, each holding four `sh` children.
    /// * Those leaked processes are what exhausted `/dev/pts`, at which point
    ///   `parallel_ptys_do_not_leak_fdescs` began failing with `No space left on
    ///   device` — a test about leaks failing because of leaks, in a different crate.
    ///
    /// ## The order
    ///
    /// `SIGHUP` first, so a shell gets to run its exit hooks; then `SIGKILL` for
    /// anything that ignored it; then reap, because a killed child that is not waited
    /// for is a **zombie** and a zombie's pty fdesc stays open.
    ///
    /// Both signals go to the **process group**, not to the child alone: a shell's
    /// background jobs are in the same group, and killing only the shell leaves them
    /// running — the same defect one level down.
    ///
    /// ## Errors are ignored, deliberately
    ///
    /// `Drop` cannot report anything, and every failure here is a process that is
    /// already gone: `ESRCH` from a signal to a dead pid, `ECHILD` from reaping one
    /// that was already reaped. A caller that needs to know whether the child exited
    /// cleanly waits for it **before** dropping the pair; dropping afterwards finds
    /// nothing left to do.
    fn drop(&mut self) {
        // Both are plain calls through the `Pty` trait, whose implementations carry
        // their own `unsafe` and error handling. The results are discarded because
        // `Drop` has nowhere to put them.
        let _ = self.master.signal(SIGHUP);
        let _ = self.master.kill();
        // Reap whatever is left, so the child does not linger as a zombie.
        for _ in 0..50 {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(1)),
                Err(_) => return,
            }
        }
    }
}

/// Creates a pty, starts `cmd` under it and establishes job control.
///
/// On Unix that means: `tcsetpgrp` has already run before returning, so a
/// `0x03` sent to the master right after this function is delivered to the child
/// as `SIGINT`, and the parent does not get it.
#[cfg(unix)]
pub use unix::spawn;

#[cfg(all(windows, feature = "conpty"))]
pub use windows::spawn;

/// UTF-16 → UTF-8 conversion that survives the `read()` boundary.
///
/// ConPTY can return UTF-16, and `read` does **not** guarantee that it ends on a
/// character boundary. If `read` returns only a high surrogate, the conversion
/// must keep it for the next call; if it drops it and writes `U+FFFD`, emoji
/// break apart at every line wrap, and at high throughput that is a frequent and
/// hard-to-spot defect.
#[derive(Debug, Default)]
pub struct Utf16Decoder {
    /// High surrogate without its pair, from the end of the previous `decode`.
    pending: Option<u16>,
}

impl Utf16Decoder {
    pub fn new() -> Self {
        Utf16Decoder { pending: None }
    }

    /// Decodes a slice of UTF-16 units. Returns **only** what is safely
    /// complete; an unfinished pair stays in `self` for the next call.
    ///
    /// An unpaired high surrogate at the end of a *particular* `units` slice is
    /// not an error — that is the normal `read()` split case and it is held ready
    /// for the next call. Only `finish()` is an error, when there is no
    /// continuation left.
    pub fn decode(&mut self, units: &[u16]) -> Result<String> {
        let mut out = String::with_capacity(units.len());
        let mut i = 0usize;

        // An empty chunk is harmless: `read()` on a pty returns 0 bytes when
        // there is nothing new, and that does **not** mean the stream ended.
        // Without this guard an empty call would swallow the held pair and
        // report an error on a perfectly valid stream.
        if units.is_empty() {
            return Ok(out);
        }

        // First complete the pair held from the end of the previous `read()`.
        // Without this the decoder holds `pending` forever and every following
        // chunk starts with a "lone low surrogate" — an error that is also
        // reported on a perfectly valid UTF-16 stream, whenever a character
        // happens to be split across two `read()` calls.
        if let Some(hi) = self.pending.take() {
            match units.first().copied() {
                Some(lo) if is_low_surrogate(lo) => {
                    push_pair(&mut out, hi, lo);
                    i = 1;
                }
                _ => {
                    return Err(PtyError::Utf16(
                        "high surrogate was not followed by a low surrogate",
                    ))
                }
            }
        }

        while i < units.len() {
            let u = units[i];
            if is_high_surrogate(u) {
                let next = units.get(i + 1).copied();
                match next {
                    Some(low) if is_low_surrogate(low) => {
                        push_pair(&mut out, u, low);
                        i += 2;
                    }
                    // Lone low surrogate: invalid UTF-16. We do not silently
                    // convert it to `U+FFFD` — concealment licenses the loss of
                    // bytes that nobody can recover afterwards.
                    Some(_) => {
                        return Err(PtyError::Utf16(
                            "lone low surrogate without a preceding high surrogate",
                        ))
                    }
                    // The pair is split by a `read()` call: hold it and wait.
                    None => {
                        self.pending = Some(u);
                        i += 1;
                    }
                }
            } else if is_low_surrogate(u) {
                return Err(PtyError::Utf16(
                    "lone low surrogate without a preceding high surrogate",
                ));
            } else {
                // `u` is a BMP character; `char::from_u32` is `Some` because
                // everything outside the BMP was already handled as a pair above.
                match char::from_u32(u as u32) {
                    Some(c) => out.push(c),
                    None => {
                        return Err(PtyError::Utf16("invalid UTF-16 code unit"));
                    }
                }
                i += 1;
            }
        }
        Ok(out)
    }

    /// Ends the stream. Called when the console EOF is known; an unpaired high
    /// surrogate at that point is missing data, not an "edge case".
    pub fn finish(&mut self) -> Result<()> {
        match self.pending.take() {
            Some(_) => Err(PtyError::Utf16(
                "stream ended with an unpaired high surrogate",
            )),
            None => Ok(()),
        }
    }

    /// Whether an in-flight `decode` call is waiting for a continuation.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }
}

fn is_high_surrogate(u: u16) -> bool {
    (0xD800..=0xDBFF).contains(&u)
}

fn is_low_surrogate(u: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&u)
}

/// Combines the pair into one `char` and pushes it to the output.
///
/// `cp = 0x10000 + ((hi - 0xD800) * 0x400) + (lo - 0xDC00)`.
///
/// An earlier version had `((hi - 0xD800) << 10) & 0x3FF`, which is a **mask of
/// the wrong width**: `& 0x3FF` keeps only 10 bits and after the shift
/// truncates the entire contribution of the high surrogate. For `🦀` (U+1F980)
/// that yielded U+10180 instead of U+1F980 — a character that looks like
/// "something", passes through `String` without panicking and only breaks apart
/// at render time. The test
/// `high_surrogate_at_end_of_chunk_a_is_kept_for_the_next_call` caught that with
/// a direct `assert_eq!`; the bug survived because the product was a valid
/// `char`, just the wrong one.
fn push_pair(out: &mut String, hi: u16, lo: u16) {
    let cp = 0x1_0000u32 + (((hi as u32) - 0xD800) << 10) + ((lo as u32) - 0xDC00);
    debug_assert!(
        (0x1_0000..=0x10_FFFF).contains(&cp),
        "a surrogate pair yields a code point outside the Unicode range: {cp:#x}"
    );
    // `cp` is by construction in `0x10000..=0x10FFFF` — a full value outside the
    // BMP, where there are no surrogate values, so `expect` cannot panic.
    out.push(char::from_u32(cp).expect("a complete surrogate pair yields a valid scalar"));
}
