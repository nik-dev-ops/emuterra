//! Unix pty: `posix_openpt` + `fork` with `pre_exec`, process group, resize,
//! signals.
//!
//! Its `process_group_leader()` is only `tcgetpgrp`, and its `spawn_command` is
//! synchronous.

use std::ffi::CString;
use std::io;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Once;

use crate::{ExitStatus, Pty, PtyCommand, PtyError, PtyPair, Result};

/// Buffer size for the slave name. Linux `/dev/pts` names are short; 256
/// leaves a wide margin (`PATH_MAX` is 4096 on most systems). It is the length
/// `ptsname_r` is given on glibc, and the length a name is measured against
/// before `ptsname`'s static buffer is copied out elsewhere.
const PTY_NAME_MAX: usize = 256;

/// `PR_SET_CHILD_SUBREAPER` is set **once** per process, before the first
/// `fork`. Setting it again is pointless but harmless; `Once` is there so the
/// syscall is not repeated in every `spawn`.
static SUBREAPER: Once = Once::new();

/// Makes this process become a "grandparent" for orphan processes: when a shell's
/// child dies and its own children survive, they get reparented **to us** instead
/// of to init. Without that, init picks them up and we never see their exit, and
/// our `try_wait` cannot return it.
///
/// On non-Linux Unix systems `prctl` does not exist and there is nothing to set:
/// orphans go to init, and a pty works without it.
#[cfg(target_os = "linux")]
fn ensure_subreaper() -> Result<()> {
    let mut failure: Option<io::Error> = None;
    SUBREAPER.call_once(|| {
        // SAFETY: `prctl` is a variadic syscall; `PR_SET_CHILD_SUBREAPER` and
        // the value `1` are a valid combination, and the remaining three
        // arguments are untouched for that code (the kernel ignores them).
        let rc = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
        if rc == -1 {
            failure = Some(io::Error::last_os_error());
        }
    });
    match failure {
        Some(e) => Err(PtyError::Io(e)),
        None => Ok(()),
    }
}

#[cfg(not(target_os = "linux"))]
fn ensure_subreaper() -> Result<()> {
    // Orphaned grandchildren are reaped by init or launchd here; the shell itself
    // is our direct child, so `waitpid` on it works without a subreaper.
    let _ = &SUBREAPER;
    Ok(())
}

/// Master side of the pty.
pub struct UnixPty {
    fd: RawFd,
    /// The child's process group. It equals the child's pid because `setsid` in
    /// the child creates a new session whose leader is the child itself, so the
    /// pgid is also the pid.
    pgid: libc::pid_t,
    /// The **wake-up** half of the evented wait: on Unix the master is read by
    /// the caller, so the crate cannot know when bytes arrived — but it can
    /// still wake a reader that is waiting (a closed tab, an input).
    waiter: crate::OutputWaiter,
}

impl UnixPty {
    fn new(fd: RawFd, pgid: libc::pid_t) -> Self {
        UnixPty {
            fd,
            pgid,
            waiter: crate::OutputWaiter::new(false),
        }
    }

    /// Closes the master fd. Deliberately **does not** send a signal to the
    /// child: closing the pty is not the same as killing the process, and a
    /// `Drop` that kills children is a source of bugs that are hard to find. For
    /// that there is `Pty::kill`.
    fn close_fd(&mut self) {
        if self.fd >= 0 {
            // SAFETY: `self.fd` is a valid fdesc owned by this type; we close it
            // exactly once and set it to -1 so that another `Drop` would not
            // close something else that got the same number.
            unsafe {
                libc::close(self.fd);
            }
            self.fd = -1;
        }
    }
}

impl Drop for UnixPty {
    fn drop(&mut self) {
        self.close_fd();
    }
}

impl Pty for UnixPty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // SAFETY: `self.fd` is an open fdesc owned by this type; `buf` is a
        // valid dereferenceable array of `buf.len()` bytes; `read` does not
        // retain the pointer after returning.
        let n = unsafe { libc::read(self.fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if n == 0 {
            return Ok(0);
        }
        if n < 0 {
            let e = io::Error::last_os_error();
            // `EIO` is Linux's "EOF" for the master side of a pty: the kernel
            // returns it when the last copy of the slave side closes the fdesc.
            // On BSD, 0 is returned in the same case.
            if e.raw_os_error() == Some(libc::EIO) {
                return Ok(0);
            }
            return Err(e);
        }
        Ok(n as usize)
    }

    /// The **wake-up** half of the evented wait. On Unix the master is read by
    /// the caller, so the crate cannot say when bytes arrived; the waiter
    /// carries the wake-up only, and the caller looks when it is woken.
    fn output_waiter(&mut self) -> Option<crate::OutputWaiter> {
        Some(self.waiter.clone())
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        // SAFETY: see `read` — `self.fd` is a live fdesc, `buf` is a valid array
        // that stays alive for the whole call.
        let n = unsafe { libc::write(self.fd, buf.as_ptr() as *const libc::c_void, buf.len()) };
        if n < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }

    fn resize(&mut self, cols: u16, rows: u16, px: Option<(u16, u16)>) -> io::Result<()> {
        let ws = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: px.map_or(0, |p| p.0),
            ws_ypixel: px.map_or(0, |p| p.1),
        };
        // SAFETY: `ws` is a correctly filled `winsize` struct (all four `u16`
        // fields); `TIOCSWINSZ` is defined for the master fdesc of a pty and
        // the kernel copies the struct before the call.
        let rc = unsafe { libc::ioctl(self.fd, libc::TIOCSWINSZ, &ws) };
        if rc == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn signal(&mut self, sig: i32) -> io::Result<()> {
        // Negative pgid: the signal goes to the **entire group**, not just the
        // leader. A shell that started `ssh` has to get the signal just like
        // `ssh` does, otherwise it stays without control.
        // SAFETY: `kill` is a safe call; `-self.pgid` is a valid process group
        // address that we created ourselves in `pre_exec`.
        let rc = unsafe { libc::kill(-self.pgid, sig) };
        if rc == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn set_nonblocking(&mut self, on: bool) -> io::Result<()> {
        // SAFETY: `fcntl` on an fd we own; `F_GETFL`/`F_SETFL` change the open
        // file description's flags, and the only flag touched is O_NONBLOCK, so
        // no other state of the fd is disturbed.
        unsafe {
            let flags = libc::fcntl(self.fd, libc::F_GETFL);
            if flags == -1 {
                return Err(io::Error::last_os_error());
            }
            let new_flags = if on {
                flags | libc::O_NONBLOCK
            } else {
                flags & !libc::O_NONBLOCK
            };
            if libc::fcntl(self.fd, libc::F_SETFL, new_flags) == -1 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn child_id(&self) -> u32 {
        self.pgid as u32
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        crate::unix::reap_pid(self.pgid as u32).map_err(to_io)
    }

    fn kill(&mut self) -> io::Result<()> {
        self.signal(crate::SIGKILL)
    }

    fn echo_is_off(&self) -> Option<bool> {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            let fd = self.master_fd()?;
            // SAFETY: `termios` is a plain C struct and zero is a valid
            // initial value; `tcgetattr` fills it for the live descriptor we
            // own. No pointer escapes this call.
            let mut settings = unsafe { std::mem::zeroed::<libc::termios>() };
            // SAFETY: `fd` is the open PTY master owned by `self`; `settings`
            // points to writable storage of exactly the required C type.
            if unsafe { libc::tcgetattr(fd, &mut settings) } == -1 {
                return None;
            }
            Some(settings.c_lflag & libc::ECHO == 0)
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            None
        }
    }

    fn foreground_command_line(&self) -> Option<Vec<String>> {
        // The foreground process-group leader is the direct child for the usual
        // interactive ssh invocation. Only the process's own arguments are read;
        // no SSH configuration or profile files are consulted.
        // SAFETY: `tcgetpgrp` reads the foreground group from this live PTY fd; it
        // takes no pointers and does not transfer ownership or mutate memory.
        let pid = unsafe { libc::tcgetpgrp(self.fd) };
        if pid <= 0 {
            return None;
        }
        let args = command_line_of(pid)?;
        (!args.is_empty()).then_some(args)
    }

    fn master_fd(&self) -> Option<RawFd> {
        if self.fd >= 0 {
            Some(self.fd)
        } else {
            None
        }
    }
}

/// The arguments the process `pid` was started with.
#[cfg(not(target_os = "macos"))]
fn command_line_of(pid: libc::pid_t) -> Option<Vec<String>> {
    let bytes = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    Some(
        bytes
            .split(|byte| *byte == 0)
            .filter(|part| !part.is_empty())
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect(),
    )
}

/// The arguments the process `pid` was started with. macOS has no `/proc`; the
/// kernel answers `KERN_PROCARGS2` instead.
#[cfg(target_os = "macos")]
fn command_line_of(pid: libc::pid_t) -> Option<Vec<String>> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut size: libc::size_t = 0;
    // SAFETY: `name` holds the three integers this request takes, a null
    // buffer asks only for the size, and `size` is a live out-parameter.
    let asked = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            std::ptr::null_mut(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if asked != 0 || size == 0 {
        return None;
    }
    let mut bytes = vec![0u8; size];
    // SAFETY: as above, and `bytes` is writable for the `size` bytes the call
    // is told about; the kernel writes back how many it filled.
    let read = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            3,
            bytes.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    bytes.truncate(size);
    parse_procargs(&bytes)
}

/// Reads a `KERN_PROCARGS2` answer: the argument count, the program's path,
/// padding, the arguments and then the **environment**, which is never read.
#[cfg(any(target_os = "macos", test))]
fn parse_procargs(bytes: &[u8]) -> Option<Vec<String>> {
    let (count, rest) = bytes.split_first_chunk::<4>()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let path_end = rest.iter().position(|byte| *byte == 0)?;
    let after = &rest[path_end..];
    let start = after.iter().position(|byte| *byte != 0)?;
    Some(
        after[start..]
            .split(|byte| *byte == 0)
            .take(count)
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect(),
    )
}

/// Child side — the process under the pty.
///
/// Deliberately **does not** hold a `std::process::Child`: we call `waitpid`
/// directly. `Child` has its own `wait()` that would pick up the status our
/// `reap_pid` has to return, and two owners of the same status is a double
/// reap — exactly the shape of the bug that makes a process "refuse to die" in
/// UI tests.
pub struct Child {
    pid: u32,
}

impl Child {
    pub(crate) fn from_pid(pid: libc::pid_t) -> Self {
        Child { pid: pid as u32 }
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Non-blocking status. `Ok(None)` means "still running".
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        crate::unix::reap_pid(self.pid)
    }

    /// Blocks until the child exits.
    pub fn wait(&mut self) -> Result<ExitStatus> {
        loop {
            if let Some(s) = self.try_wait()? {
                return Ok(s);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
}

/// `PtyError` → `io::Error` for `Pty::try_wait`, which per the design returns
/// `io::Result`. `Io` is propagated without a wrapper so that `ErrorKind` stays
/// accurate; everything else goes through the message.
fn to_io(e: PtyError) -> io::Error {
    match e {
        PtyError::Io(e) => e,
        other => io::Error::other(other.to_string()),
    }
}

/// Error carrying the name of the step that returned it.
///
/// Without this, `spawn` returns only "Inappropriate ioctl for device" and it is
/// impossible to learn which of the three `ioctl`s in `spawn` failed — and that
/// happened exactly once while developing this file. A step name is cheap and
/// self-describing.
fn step(context: &'static str, e: io::Error) -> PtyError {
    PtyError::Io(io::Error::new(e.kind(), format!("ptyx: {context}: {e}")))
}

/// `waitpid(pid, WNOHANG)` for an arbitrary pid.
///
/// A separate function, not just for our child: as a subreaper we also pick up
/// orphan grandchildren that the shell "left us". The tests use it to prove that
/// the subreaper is enabled — without it `waitpid` returns `ECHILD` instead of
/// the status.
pub fn reap_pid(pid: u32) -> Result<Option<ExitStatus>> {
    let mut status: libc::c_int = 0;
    // SAFETY: `status` is a correctly zeroed `c_int`; the pid comes from our
    // own process. `WNOHANG` without `WUNTRACED` means stopped processes are not
    // returned, so there is no confusion with a real exit status.
    let rc = unsafe { libc::waitpid(pid as libc::pid_t, &mut status, libc::WNOHANG) };
    if rc == 0 {
        return Ok(None); // still running
    }
    if rc < 0 {
        let e = io::Error::last_os_error();
        // `ECHILD` means there is no such child: it was either already reaped, or
        // it never existed. For `reap_pid` that is not an error but "I have
        // nothing to return".
        //
        // The comparison is by `raw_os_error`, **not** by `ErrorKind`: on Linux
        // `ECHILD` (10) maps to `ErrorKind::Uncategorized`, not to `NotFound`,
        // so an earlier version of this function threw the error as an exception
        // instead of returning `None`.
        if e.raw_os_error() == Some(libc::ECHILD) {
            return Ok(None);
        }
        return Err(PtyError::Io(e));
    }
    Ok(Some(decode_status(status)))
}

/// `waitpid` → our `ExitStatus`. Code and signal do **not** overlap: `code` is
/// `Some` only if the process exited normally, `signal` only if it was killed.
fn decode_status(status: libc::c_int) -> ExitStatus {
    // `WIFEXITED`/`WEXITSTATUS`/`WIFSIGNALED`/`WTERMSIG` are pure constants and
    // bit manipulation over `status` — none of them touches a pointer, so an
    // `unsafe` block here would have nothing to justify.
    if libc::WIFEXITED(status) {
        ExitStatus {
            code: Some(libc::WEXITSTATUS(status)),
            signal: None,
        }
    } else if libc::WIFSIGNALED(status) {
        ExitStatus {
            code: None,
            signal: Some(libc::WTERMSIG(status)),
        }
    } else {
        ExitStatus {
            code: None,
            signal: None,
        }
    }
}

/// Opens the master via `posix_openpt` + `grantpt`/`unlockpt` and returns
/// `(master, slave_name_a)`.
fn open_master() -> Result<(RawFd, CString)> {
    // SAFETY: `posix_openpt` has no arguments besides the flags; no pointers.
    let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master < 0 {
        return Err(step("posix_openpt", io::Error::last_os_error()));
    }

    // SAFETY: master is a valid fdesc; both functions only configure it.
    if unsafe { libc::grantpt(master) } == -1 {
        let e = io::Error::last_os_error();
        // SAFETY: master is ours and we have not yet given it to anyone else.
        unsafe { libc::close(master) };
        return Err(PtyError::Io(e));
    }
    // SAFETY: see grantpt.
    if unsafe { libc::unlockpt(master) } == -1 {
        let e = io::Error::last_os_error();
        // SAFETY: see grantpt.
        unsafe { libc::close(master) };
        return Err(PtyError::Io(e));
    }

    let name = match pts_name(master) {
        Ok(name) => name,
        Err(e) => {
            // SAFETY: master is ours.
            unsafe { libc::close(master) };
            return Err(PtyError::Io(e));
        }
    };
    Ok((master, name))
}

/// The slave's path for a master fdesc.
///
/// **Two implementations, because the two families do not have the same
/// function.** glibc has `ptsname_r(fd, buf, len)`, which writes into the
/// caller's buffer and is therefore reentrant; macOS and the other BSDs do
/// **not** have it — `libc 0.2.190` declares `ptsname` for every Unix
/// (`src/unix/mod.rs:2185`) but `ptsname_r` only under `linux_like`,
/// `freebsdlike`, `netbsdlike`, `nto`, `hurd`, `cygwin` and `illumos`, and
/// **nothing under `bsd/apple`**. That is not a gap in the crate: macOS's
/// `ptsname` returns a pointer into a **static buffer inside libc**, which is
/// why it has no `_r` form.
///
/// So the BSD path calls `ptsname` and **copies out under a mutex**. The mutex
/// is not optional: `open_master` is called from more than one session at a
/// time, and two threads sharing libc's static buffer is a `CString` built
/// from a name another thread is halfway through overwriting. The copy is
/// bounded by `PTY_NAME_MAX` and a name longer than that is treated as an
/// error rather than truncated, because a truncated path is a wrong path.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn pts_name(master: RawFd) -> io::Result<CString> {
    let mut buf = [0 as libc::c_char; PTY_NAME_MAX];
    // SAFETY: `buf` is a zeroed array of `PTY_NAME_MAX` bytes; `ptsname_r`
    // writes the name and returns 0 or a count. The kernel cannot write more
    // than `buflen`, otherwise it would return -1.
    if unsafe { libc::ptsname_r(master, buf.as_mut_ptr(), buf.len()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `ptsname_r` returned 0, so `buf` holds a NUL-terminated string
    // that is at most `PTY_NAME_MAX` bytes long.
    Ok(unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn pts_name(master: RawFd) -> io::Result<CString> {
    /// `ptsname` returns a pointer into libc's own static buffer, so two
    /// threads calling it at once get each other's answer. One lock around
    /// the call **and** the copy is the only thing that makes it correct.
    static PTSNAME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    let _guard = PTSNAME_LOCK
        .lock()
        .map_err(|_| io::Error::other("the ptsname lock is poisoned"))?;
    // SAFETY: `master` is a valid fdesc. `ptsname` writes into libc's static
    // buffer and returns a pointer to it or null; it cannot write past
    // `PTY_NAME_MAX` for a pty the kernel created.
    let ptr = unsafe { libc::ptsname(master) };
    if ptr.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `ptsname` returned non-null, so this points at a NUL-terminated
    // string owned by libc that stays valid until the next `ptsname` call —
    // which is why the copy below happens while the lock is still held.
    let bytes = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_bytes();
    if bytes.len() >= PTY_NAME_MAX {
        return Err(io::Error::other(format!(
            "the pty name is {} bytes, over the {PTY_NAME_MAX} this buffer allows",
            bytes.len()
        )));
    }
    CString::new(bytes).map_err(|_| io::Error::other("the pty name has a NUL in it"))
}

/// Opens the slave side.
fn open_slave(name: &CString) -> Result<RawFd> {
    // SAFETY: `name` is a zeroed `CString` that stays alive across the call;
    // `O_NOCTTY` prevents this process (the parent) from acquiring the
    // controlling terminal.
    let slave = unsafe { libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if slave < 0 {
        return Err(PtyError::Io(io::Error::last_os_error()));
    }
    Ok(slave)
}

fn dup_fd(fd: RawFd) -> Result<RawFd> {
    // SAFETY: `fd` is open; `dup` does not change the semantics of the original.
    let n = unsafe { libc::dup(fd) };
    if n < 0 {
        return Err(PtyError::Io(io::Error::last_os_error()));
    }
    Ok(n)
}

/// `pipe` with `FD_CLOEXEC` on both ends.
///
/// `O_CLOEXEC` is crucial: when the child successfully does `exec`, the kernel
/// automatically closes the write end, so the parent's `read` returns 0 ("the
/// child has exec'd"). If `exec` fails, the end stays open and `std` in the
/// `pre_exec`-failure path writes `errno` to its own channel — our channel then
/// only sees EOF after the child exits, and `spawn` returns an error anyway.
///
/// `pipe2(O_CLOEXEC)` works only on Linux, while `pipe` + `fcntl(F_SETFD)` works
/// everywhere `fcntl` exists — that is why this one was chosen.
fn cloexec_pipe() -> Result<(RawFd, RawFd)> {
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: `fds` is an array of two `c_int`; `pipe` writes exactly two fdescs.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } == -1 {
        return Err(PtyError::Io(io::Error::last_os_error()));
    }
    for fd in fds {
        // SAFETY: both fdescs were just obtained from `pipe` and have not been
        // given to anyone yet; `fcntl(F_GETFD)` does not change any state.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags == -1 {
            let e = io::Error::last_os_error();
            // SAFETY: we are closing two fdescs we just obtained ourselves.
            unsafe {
                libc::close(fds[0]);
                libc::close(fds[1]);
            }
            return Err(PtyError::Io(e));
        }
        // SAFETY: `flags` is the value just read from the same fdesc.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } == -1 {
            let e = io::Error::last_os_error();
            // SAFETY: see above.
            unsafe {
                libc::close(fds[0]);
                libc::close(fds[1]);
            }
            return Err(PtyError::Io(e));
        }
    }
    Ok((fds[0], fds[1]))
}

/// Waits for "the child has exec'd" via a CLOEXEC pipe.
fn wait_exec(read_fd: RawFd) -> Result<()> {
    let mut byte = [0u8; 1];
    loop {
        // SAFETY: `byte` is a one-byte array; `read_fd` is open.
        let n = unsafe { libc::read(read_fd, byte.as_mut_ptr() as *mut libc::c_void, 1) };
        if n == 0 {
            // EOF: all write ends are closed ⇒ the child has exec'd.
            return Ok(());
        }
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(PtyError::Io(e));
        }
        // `n > 0`: `std` told us the exec failed; `spawn` already returns an
        // error through its own channel, and this signal only tells us to stop
        // waiting.
        return Ok(());
    }
}

/// `pre_exec`: everything that runs **between `fork` and `exec`**.
///
/// Rule from the plan: only async-signal-safe things are allowed here.
/// Concretely that means: no allocation, no `format!`, no locks, no `println!`.
/// Only syscalls and checking their return values.
///
///  1. `setsid` — new session, detachment from the parent's controlling terminal.
///     **This also sets the process group to the child's pid**: `setsid` makes
///     the child the session leader, and the session leader is by definition the
///     group leader.
///  2. `TIOCSCTTY` on fdesc 0 — taking over the controlling terminal; it must
///     come after `setsid`, otherwise the kernel refuses (`EPERM`) because the
///     process is already a session leader in another session
///  3. a `getpgid(0) == getpid()` check — the invariant that `kill(-pgid, …)`
///     and `tcsetpgrp` really need (see the plan correction in the body of the
///     function for why `setpgid(0,0)` does not go here)
///
/// `dup2` of the slave fdesc onto 0/1/2 **does not go in this code**:
/// `std::process::Command` does that before it calls `pre_exec`, which is
/// exactly why the plan can say `ioctl(0, TIOCSCTTY)` before `dup2`. Verified by
/// reading `portable-pty` 0.9.0 `src/unix.rs:266-274`, which calls
/// `ioctl(0, TIOCSCTTY)` the same way and works.
fn child_setup(master: RawFd) -> std::io::Result<()> {
    // Inherited signal dispositions must go to `SIG_DFL`. Without this the child
    // would inherit that the parent "ignores" `SIGINT` (a common case when the
    // application is started from a shell job in the background) and Ctrl+C would
    // never work.
    //
    // SAFETY: `signal` is async-signal-safe; `SIG_DFL` is the constant zero. We
    // call it from the child between `fork` and `exec`, where only
    // async-signal-safe functions are allowed.
    unsafe {
        for signo in [
            libc::SIGCHLD,
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGALRM,
            libc::SIGPIPE,
        ] {
            libc::signal(signo, libc::SIG_DFL);
        }

        // Unlock all signals. If we call `spawn` from a thread that blocks
        // signals (a tokio worker under `catch_unwind`, for example), the
        // inherited mask would stay in the child too, and `Ctrl+C` would never
        // get anywhere.
        // `sigemptyset` is the portable (and async-signal-safe) way to make an
        // empty set; an all-zero `sigset_t` is only that by accident of one libc.
        let mut empty = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        libc::sigemptyset(empty.as_mut_ptr());
        let empty = empty.assume_init();
        libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut());

        // 1. new session
        if libc::setsid() == -1 {
            return Err(io::Error::last_os_error());
        }

        // 2. controlling terminal on fdesc 0 (already the slave, see the doc block)
        if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
            return Err(io::Error::last_os_error());
        }

        // 3. process group.
        //
        // POSIX says `setpgid` returns `EPERM` for a process that is already a
        // session leader, and after `setsid` the child is exactly a session
        // leader. Verified by experiment:
        //
        //     setsid            -> 0
        //     ioctl(TIOCSCTTY)  -> 0
        //     setpgid(0,0)      -> -1  errno=EPERM ("Operation not permitted")
        //     getpid=676119 getpgid(0)=676119 getsid(0)=676119
        //
        // `setsid()` has already set the group to the child's pid — `getpgid(0)`
        // is equal to `getpid()`. So here we **do not** repeat `setpgid` but check
        // the invariant that `kill(-pgid, …)` and `tcsetpgrp` actually need, and
        // fail if someone in the future changes the order.
        let pid = libc::getpid();
        if libc::getpgid(0) != pid {
            // If the group is not our pid after all (e.g. if someone skipped
            // `setsid`), `setpgid` is the only way to establish it.
            if libc::setpgid(0, 0) == -1 || libc::getpgid(0) != pid {
                return Err(io::Error::last_os_error());
            }
        }

        // The master must be closed in the child. If it stays open, nowhere in
        // the system is there a last copy of the slave side any more and `read`
        // from the master never returns EOF — not even when the child dies.
        libc::close(master);
    }
    Ok(())
}

/// Puts the child's process group in the foreground on the pty terminal.
///
/// It looks at the **property** ("the foreground group is the child's group"), not
/// at a specific syscall, because on Linux `tcsetpgrp(master)` does not exist —
/// see the proof in `spawn`. The order of the checks is therefore:
///
///  1. `tcgetpgrp(master)` — if it already returns `pid`, `TIOCSCTTY` has done
///     the job and the call is unnecessary (the Linux path).
///  2. A short wait and a re-check. `TIOCSCTTY` runs in the child **before**
///     `exec`, and we synchronise on the `exec`, so the group is already
///     established — but the kernel's terminal book is updated a few microseconds
///     later and `tcgetpgrp` returns 0 in that window.
///  3. `tcsetpgrp(slave, pid)` — only if (1) and (2) do not give our group.
///  4. If the child has already exited, there is nothing to control and `spawn`
///     has to succeed: `bash -c 'exit 0'` exits before the parent even gets to
///     check. Without this guard `spawn` fails for a pty that is already dead,
///     which is what happened in one of two parallel runs in the test
///     `eof_when_the_child_is_closed`.
///  5. Otherwise an error — a terminal without a foreground group does not
///     support Ctrl+C, so it is better to fail than to silently work without
///     job control.
///
/// `slave` must still be open; after this the caller closes it so that EOF works.
fn establish_job_control(master: RawFd, slave: RawFd, pid: libc::pid_t) -> Result<()> {
    const ATTEMPTS: u32 = 100;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(5);

    for _ in 0..ATTEMPTS {
        // SAFETY: `master` is the open master fdesc of the pty; `tcgetpgrp` only
        // reads the terminal state and does not retain a pointer.
        if unsafe { libc::tcgetpgrp(master) } == pid {
            return Ok(());
        }
        // The child finished before it even set the group: the pty has no live
        // owner and there is nothing to control.
        if child_terminated(pid) {
            return Ok(());
        }
        std::thread::sleep(PAUSE);
    }

    // SAFETY: `slave` is the open slave fdesc of the same pty pair; `pid` is the
    // child's process group which we established; `tcsetpgrp` does not retain
    // pointers.
    if unsafe { libc::tcsetpgrp(slave, pid) } == -1 {
        // The child may have finished between the check and this call.
        if child_terminated(pid) {
            return Ok(());
        }
        return Err(step("job control (tcsetpgrp)", io::Error::last_os_error()));
    }

    // Double check: `tcsetpgrp` returned 0, but that does not have to mean the
    // group really changed (on some kernels a request that cannot be fulfilled is
    // ignored). Our own check is cheap and removes the doubt.
    // SAFETY: see above.
    let fg = unsafe { libc::tcgetpgrp(master) };
    if fg != pid && !child_terminated(pid) {
        return Err(PtyError::Io(io::Error::other(format!(
            "job control: foreground process group is {fg}, expected child group {pid}"
        ))));
    }
    Ok(())
}

/// Whether the child has already finished (a live process, or a zombie waiting to
/// be reaped).
///
/// `kill(pid, 0)` does **not** answer this question: it succeeds for a zombie
/// too, because a zombie has a pid and still exists as an entry in the process
/// table. An earlier version of this check therefore never recognised a child
/// that had exited before the foreground group was established, and `spawn` failed
/// with `tcsetpgrp: ENOTTY` for `bash -c 'exit 0'`. Verified: that test failed in
/// roughly half of the runs before the fix.
///
/// `waitid` with `WNOWAIT` is the right tool: "has the child finished" without
/// **reaping** the status. Without `WNOWAIT`, `waitid` would destroy the status
/// that `PtyChild::wait` has to return to the caller — a double reap again, just
/// through a different syscall.
fn child_terminated(pid: libc::pid_t) -> bool {
    // SAFETY: `info` is a zeroed `siginfo_t`; `waitid` writes only the correctly
    // sized struct we gave it. `WNOWAIT` guarantees the status stays readable for
    // our later `waitpid`.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let rc = libc::waitid(
            libc::P_PID,
            pid as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        rc == 0 && info.si_pid() != 0
    }
}

/// Creates a pty and starts `cmd` under it, with job control enabled.
pub fn spawn(cmd: &PtyCommand) -> Result<PtyPair> {
    ensure_subreaper()?;

    let (master, slave_name) = open_master()?;
    let slave = match open_slave(&slave_name) {
        Ok(s) => s,
        Err(e) => {
            // SAFETY: master is ours and has not been given to anyone.
            unsafe { libc::close(master) };
            return Err(e);
        }
    };

    // The dimensions must be set **before** `fork`. If they are set afterwards,
    // the child first runs with zero dimensions (`stty size` → `0 0`), and
    // `bash` only caches `SIGWINCH` after the first prompt.
    let ws = libc::winsize {
        ws_row: cmd.size.rows,
        ws_col: cmd.size.cols,
        ws_xpixel: cmd.size.px.map_or(0, |p| p.0),
        ws_ypixel: cmd.size.px.map_or(0, |p| p.1),
    };
    // SAFETY: `ws` is correctly filled; `master` is the pty master.
    if unsafe { libc::ioctl(master, libc::TIOCSWINSZ, &ws) } == -1 {
        let e = step("TIOCSWINSZ before spawn", io::Error::last_os_error());
        // SAFETY: master and slave are ours.
        unsafe {
            libc::close(master);
            libc::close(slave);
        }
        return Err(e);
    }

    let (exec_read, exec_write) = match cloexec_pipe() {
        Ok(p) => p,
        Err(e) => {
            // SAFETY: master and slave are ours.
            unsafe {
                libc::close(master);
                libc::close(slave);
            }
            return Err(e);
        }
    };

    // `Stdio::from_raw_fd` **takes ownership** and closes the fd when dropped.
    // Therefore each of the three copies must be a separate `dup`, otherwise the
    // same fdesc would be closed three times. This was verified by experiment
    // before writing the code: with the same fd for all three streams the exit
    // is "IO Safety violation: owned file descriptor already closed".
    let sin = match dup_fd(slave) {
        Ok(f) => f,
        Err(e) => return Err(close_all(e, [master, slave, exec_read, exec_write])),
    };
    let sout = match dup_fd(slave) {
        Ok(f) => f,
        Err(e) => return Err(close_all(e, [master, slave, exec_read, exec_write, sin])),
    };
    let serr = match dup_fd(slave) {
        Ok(f) => f,
        Err(e) => {
            return Err(close_all(
                e,
                [master, slave, exec_read, exec_write, sin, sout],
            ))
        }
    };
    // The parent **does not close** slave here. It holds it until job control is
    // established, because `tcsetpgrp` on the slave fdesc has to happen before
    // the last parent copy of the slave side disappears (see
    // `establish_job_control`). It is closed immediately after that.
    //

    // `Stdio::from_raw_fd` is `unsafe` by the standard: it takes ownership of the
    // fdesc and closes it in `Drop`. The invariant we introduce here is that each
    // of the three fdescs comes from a separate `dup` call, that none of them is
    // shared, and that none of them was used earlier — all three are fresh copies
    // of the slave side we just opened.
    let mut command = Command::new(&cmd.program);
    if let Some(current_dir) = &cmd.current_dir {
        command.current_dir(current_dir);
    }
    // The environment the child is started with: **inherited**, plus the
    // variables the caller asked for. `Command::envs` **adds** to the
    // inherited environment, which is what a shell needs: a child with only
    // the added variables has no `PATH`.
    command.envs(cmd.env.iter().map(|(k, v)| (k, v)));
    // SAFETY: see the block above — three independent `dup` copies, each taken
    // exactly once.
    unsafe {
        command
            .args(&cmd.args)
            .stdin(Stdio::from_raw_fd(sin))
            .stdout(Stdio::from_raw_fd(sout))
            .stderr(Stdio::from_raw_fd(serr));
    }

    // SAFETY: `pre_exec` is `unsafe` by the standard because it runs in the child
    // between `fork` and `exec`, where only async-signal-safe functions are
    // allowed. The invariant we introduce here is that `child_setup` touches
    // nothing that is not plain: no allocation, no locks, no formatting, no
    // exceptions — only syscalls and checks of their return values.
    let spawn_result = unsafe { command.pre_exec(move || child_setup(master)) }.spawn();

    let child = match spawn_result {
        Ok(c) => c,
        Err(e) => return Err(close_all(PtyError::Io(e), [master, exec_read, exec_write])),
    };
    // We need the pid for `setpgid`, `tcsetpgrp` and every `kill(-pgid, …)`.
    // `std::process::Child::id()` gives it on Unix; after that we drop `Child`
    // because we call `waitpid` ourselves. Its `Drop` does not start a `wait`,
    // but its `wait()` would pick up the status our `reap_pid` has to return —
    // two owners of the same status is exactly the double reap.
    let pid = child.id() as libc::pid_t;
    drop(child);

    // The parent also sets `setpgid`. Which of the two calls (this one or the
    // child's) runs first does not matter: both are idempotent and valid until
    // `exec`, after which `setpgid` from the parent returns `EACCES` — which
    // here is a legitimate "the group is already established" situation.
    // SAFETY: pid is the child's; `setpgid` on an already established group is
    // idempotent or returns `EACCES`, neither is fatal.
    unsafe { libc::setpgid(pid, pid) };

    // Synchronising on "the child has exec'd". Without this the `tcsetpgrp` below
    // could happen before `setsid` in the child runs at all, and `tcgetpgrp`
    // would return 0.
    //
    // The order matters: **the parent must close its `exec_write` BEFORE
    // `wait_exec`.** The child inherited its own copy through `fork`, and when it
    // runs `exec` the kernel closes it because of `CLOEXEC`. If the parent keeps
    // the write end open, `read` never sees EOF and `wait_exec` waits forever.
    //
    // (This is exactly what happened in an earlier version of this function: all
    // 12 tests hung for over 60 s. The symptom was completely silent — not a
    // single message — and that is why this comment is here instead of one
    // word.)
    // SAFETY: `exec_write` is ours; the child has had its own copy since before
    // `fork` and from here on we touch no copy at all.
    unsafe { libc::close(exec_write) };
    let sync = wait_exec(exec_read);
    // SAFETY: `exec_read` is ours and is no longer used.
    unsafe { libc::close(exec_read) };
    if let Err(e) = sync {
        // SAFETY: master is ours.
        unsafe { libc::close(master) };
        return Err(e);
    }

    // Job control: the child's process group must be in the foreground on this
    // terminal, because the kernel generates `SIGINT` (from `0x03`) and `SIGWINCH`
    // (from `TIOCSWINSZ`) **exclusively** to the foreground group.
    //
    // The obvious call is `tcsetpgrp(master_fd, child_pgid)`. On Linux that **cannot work**:
    // the kernel returns `-ENOTTY` in `tiocspgrp()` when `tty->driver->subtype ==
    // PTY_TYPE_MASTER`. Verified:
    //
    //     tcsetpgrp(MASTER fd=3) -> -1 errno=25 (ENOTTY)
    //     tcsetpgrp(SLAVE  fd=4) -> -1 errno=25 (ENOTTY)
    //
    // Nothing else needs to be called: `TIOCSCTTY` in the child **already** puts
    // the foreground group at the new session leader's group. The same probe gave
    // `tcgetpgrp(master) = <child pid>` without a single `tcsetpgrp` call, and
    // `0x03` reached the child (`GOT_INT`, exit 42) while the parent survived.
    //
    // Therefore this code:
    //  1. ** checks whether the group is already in the foreground** (`tcgetpgrp`),
    //     and if so does nothing — that is the Linux path and it covers Ctrl+C and
    //     resize;
    //  2. if it is **not**, attempts `tcsetpgrp` on the slave fdesc, which is the only
    //     one on which the call is possible on platforms where `TIOCSCTTY` does not
    //     establish a foreground group;
    //  3. If that does not work either, returns an error instead of silently
    //     continuing with a terminal without job control.
    if let Err(e) = establish_job_control(master, slave, pid) {
        // SAFETY: all three fdescs are ours and have not been given to anyone else.
        unsafe {
            libc::close(master);
            libc::close(slave);
        }
        return Err(e);
    }

    // After job control is established the parent no longer holds the slave side.
    // This matters for EOF: as long as the parent holds one copy of the slave
    // fdesc, `read` from the master never returns 0, not even when the child dies.
    // SAFETY: `slave` is ours; the other three copies (`sin/sout/serr`) live in
    // the child.
    unsafe { libc::close(slave) };

    Ok(PtyPair {
        master: Box::new(UnixPty::new(master, pid)),
        child: Child::from_pid(pid),
    })
}

/// Closes an array of fdescs on the `Err` path; deliberately returns the same
/// error.
fn close_all<const N: usize>(err: PtyError, fds: [RawFd; N]) -> PtyError {
    for fd in fds {
        if fd >= 0 {
            // SAFETY: all fdescs in the array were just obtained in `spawn` and
            // have not been given to anyone; each is closed exactly once.
            unsafe { libc::close(fd) };
        }
    }
    err
}

pub(crate) mod terminal {
    use std::io;
    use std::os::fd::RawFd;

    // ── The terminal's raw mode, its size and its changes ─────
    //
    // The platform half of `crate::terminal`'s three guards. It is here and not in
    // `terminal.rs` for the reason every other platform call in this crate is
    // here: `emuterra-cli` sets `unsafe_code = "forbid"`, and this crate is the
    // one that holds the `unsafe`.

    /// The terminal's own settings, saved while raw mode is on.
    ///
    /// `None` means "raw mode is not on". It is the flag as well as the value:
    /// a second `RawMode::enter` refuses instead of saving the *raw* settings
    /// and restoring them later — which would leave the terminal raw for good.
    static SAVED: std::sync::Mutex<Option<libc::termios>> = std::sync::Mutex::new(None);

    /// The write end of the self-pipe, for the `SIGWINCH` handler.
    ///
    /// `-1` means "no watch". The handler reads it with a relaxed ordering: it
    /// is a descriptor number, and the handler only needs *a* descriptor that is
    /// open, not a happens-before edge.
    static WINCH_WRITE_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    /// Whether a watch is running. One at a time: the handler writes to **one**
    /// pipe, so two watches would fight over it.
    static WATCH_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// The terminal's own settings, read from a descriptor.
    fn read_settings(fd: RawFd) -> io::Result<libc::termios> {
        let mut termios: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `tcgetattr` writes a `termios` into the pointer it is given,
        // and the pointer is a live, correctly aligned `libc::termios` on the
        // stack. The call reports a failure through its return value, which is
        // checked.
        let rc = unsafe { libc::tcgetattr(fd, &mut termios) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(termios)
    }

    /// Writes the terminal's own settings to a descriptor.
    fn write_settings(fd: RawFd, termios: &libc::termios) -> io::Result<()> {
        // SAFETY: `tcsetattr` reads the `termios` it is given, and the pointer
        // is a live `libc::termios` — either on the stack or inside the guard
        // that owns it. `TCSANOW` applies the change at once.
        let rc = unsafe { libc::tcsetattr(fd, libc::TCSANOW, termios) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// The flags of `cfmakeraw`, written out.
    ///
    /// `libc::cfmakeraw` is not available on every Unix this crate builds for
    /// (it is a BSD/glibc extension), so the flags it sets are set here — the
    /// same ones, in the same meaning:
    ///
    /// * **input**: no `IGNBRK`, `BRKINT`, `PARMRK`, `ISTRIP`, `INLCR`,
    ///   `IGNCR`, `ICRNL` and no `IXON` — the bytes arrive as they were typed;
    /// * **output**: no `OPOST` — no output post-processing;
    /// * **local**: no `ECHO`, no `ECHONL`, no `ICANON` (no line editing, no
    ///   waiting for a newline), no `ISIG` (**`Ctrl+C` is a byte, not a
    ///   signal**) and no `IEXTEN`;
    /// * **control**: eight bits, no parity;
    /// * **timing**: `VMIN = 1`, `VTIME = 0` — a read returns as soon as one
    ///   byte is there.
    fn make_raw(termios: &mut libc::termios) {
        termios.c_iflag &= !(libc::IGNBRK
            | libc::BRKINT
            | libc::PARMRK
            | libc::ISTRIP
            | libc::INLCR
            | libc::IGNCR
            | libc::ICRNL
            | libc::IXON);
        termios.c_oflag &= !libc::OPOST;
        termios.c_lflag &= !(libc::ECHO | libc::ECHONL | libc::ICANON | libc::ISIG | libc::IEXTEN);
        termios.c_cflag &= !(libc::CSIZE | libc::PARENB);
        termios.c_cflag |= libc::CS8;
        termios.c_cc[libc::VMIN] = 1;
        termios.c_cc[libc::VTIME] = 0;
    }

    /// Puts the standard input into raw mode.
    pub fn enter_raw() -> io::Result<()> {
        let fd = libc::STDIN_FILENO;
        let saved = read_settings(fd).map_err(|error| {
            // The honest refusal: a pipe is not a terminal, and a program that
            // cannot put a terminal into raw mode has to say so.
            io::Error::new(
                error.kind(),
                format!("the standard input is not a terminal: {error}"),
            )
        })?;

        let mut slot = SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() {
            return Err(io::Error::other(
                "raw mode is already active on this terminal",
            ));
        }

        let mut raw = saved;
        make_raw(&mut raw);
        write_settings(fd, &raw)?;
        *slot = Some(saved);
        Ok(())
    }

    /// Puts the terminal's own settings back.
    ///
    /// It is safe to call it when raw mode is not on: it does nothing then. The
    /// panic hook relies on that — it cannot know whether the guard is still
    /// alive.
    pub fn restore() {
        let mut slot = SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(saved) = slot.take() {
            let _ = write_settings(libc::STDIN_FILENO, &saved);
        }
    }

    /// Whether raw mode is on right now.
    pub fn is_raw() -> bool {
        SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// The size of the terminal on a descriptor, in `(cols, rows)`.
    fn size_of(fd: RawFd) -> Option<(u16, u16)> {
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        // SAFETY: `ioctl` writes a `winsize` into the pointer it is given for
        // `TIOCGWINSZ`, and the pointer is a live, correctly aligned
        // `libc::winsize` on the stack. The call reports a failure through its
        // return value, which is checked.
        let rc = unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) };
        if rc != 0 {
            return None;
        }
        if size.ws_col == 0 || size.ws_row == 0 {
            return None;
        }
        Some((size.ws_col, size.ws_row))
    }

    /// The terminal's size in `(cols, rows)`.
    pub fn terminal_size() -> Option<(u16, u16)> {
        // Input first: the terminal a session is typed into is the one on
        // the standard input, and the raw-mode guard works on it too. Then
        // output and error, because a session whose input is redirected
        // still has the terminal on its output.
        for fd in [libc::STDIN_FILENO, libc::STDOUT_FILENO, libc::STDERR_FILENO] {
            if let Some(size) = size_of(fd) {
                return Some(size);
            }
        }
        None
    }

    /// The terminal's size on one descriptor, in `(cols, rows)`.
    pub fn terminal_size_at(fd: RawFd) -> Option<(u16, u16)> {
        size_of(fd)
    }

    /// The `SIGWINCH` handler.
    ///
    /// It may do exactly one thing: write a byte to the self-pipe. `write` is
    /// async-signal-safe, and nothing else in this function is.
    extern "C" fn on_winch(_signal: libc::c_int) {
        use std::sync::atomic::Ordering;
        let fd = WINCH_WRITE_FD.load(Ordering::Relaxed);
        if fd < 0 {
            return;
        }
        let byte = [1u8];
        // SAFETY: `write` is async-signal-safe, the descriptor is the write end
        // of the watch's own pipe (it is open for as long as the static holds
        // it), and the buffer is a live one-byte array on the stack. The result
        // is deliberately ignored: there is nothing a signal handler may do
        // about a failed write.
        let _ = unsafe { libc::write(fd, byte.as_ptr().cast::<libc::c_void>(), byte.len()) };
    }

    /// Watches the terminal for a change of size, through `SIGWINCH`.
    pub struct ResizeWatch {
        read_fd: RawFd,
        write_fd: RawFd,
        previous: libc::sigaction,
    }

    impl ResizeWatch {
        /// Installs the handler and makes the self-pipe.
        ///
        /// The `_poll` interval is **not used** on Unix: `SIGWINCH` is
        /// immediate, and a poll would only add a second answer to the same
        /// question. It is accepted so that one call serves both platforms.
        pub fn new(_poll: std::time::Duration) -> io::Result<ResizeWatch> {
            use std::sync::atomic::Ordering;

            if WATCH_ACTIVE.swap(true, Ordering::SeqCst) {
                return Err(io::Error::other(
                    "a resize watch is already running in this process",
                ));
            }

            // The self-pipe. `pipe` and not `pipe2`: `pipe2` is a Linux
            // extension and this crate builds for more than Linux.
            let mut ends = [0 as RawFd; 2];
            // SAFETY: `pipe` writes two file descriptors into the array it is
            // given; the array is a live, correctly aligned `[RawFd; 2]` on the
            // stack, and the return value is checked.
            let rc = unsafe { libc::pipe(ends.as_mut_ptr()) };
            if rc != 0 {
                WATCH_ACTIVE.store(false, Ordering::SeqCst);
                return Err(io::Error::last_os_error());
            }
            let (read_fd, write_fd) = (ends[0], ends[1]);

            // Both ends are non-blocking: the reader must never wait, and the
            // writer must never block a signal handler.
            for fd in [read_fd, write_fd] {
                // SAFETY: `fd` is one of the two descriptors `pipe` just
                // returned and it is open. `F_GETFL` only reads the flags.
                let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
                if flags == -1 {
                    unsafe { libc::close(read_fd) };
                    unsafe { libc::close(write_fd) };
                    WATCH_ACTIVE.store(false, Ordering::SeqCst);
                    return Err(io::Error::last_os_error());
                }
                // SAFETY: the flags were read from this same descriptor, and
                // `O_NONBLOCK` is a valid addition to the flags `pipe` set.
                if unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1 {
                    unsafe { libc::close(read_fd) };
                    unsafe { libc::close(write_fd) };
                    WATCH_ACTIVE.store(false, Ordering::SeqCst);
                    return Err(io::Error::last_os_error());
                }
            }

            // The descriptor is published **before** the handler is installed:
            // a signal that arrives between the two would otherwise find no
            // pipe to write to, and the change would be lost.
            WINCH_WRITE_FD.store(write_fd, Ordering::SeqCst);

            let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
            action.sa_sigaction = on_winch as *const () as usize;
            action.sa_flags = libc::SA_RESTART;
            // SAFETY: `sigemptyset` initialises the mask the `sigaction` it is
            // given, and the pointer is the live mask inside `action`.
            unsafe { libc::sigemptyset(&mut action.sa_mask) };

            let mut previous: libc::sigaction = unsafe { std::mem::zeroed() };
            // SAFETY: both `sigaction` structures are live and correctly
            // aligned; `previous` is filled with the handler that was installed
            // before this one, and the return value is checked.
            let rc = unsafe {
                libc::sigaction(
                    libc::SIGWINCH,
                    &action,
                    &mut previous as *mut libc::sigaction,
                )
            };
            if rc != 0 {
                WINCH_WRITE_FD.store(-1, Ordering::SeqCst);
                unsafe { libc::close(read_fd) };
                unsafe { libc::close(write_fd) };
                WATCH_ACTIVE.store(false, Ordering::SeqCst);
                return Err(io::Error::last_os_error());
            }

            Ok(ResizeWatch {
                read_fd,
                write_fd,
                previous,
            })
        }

        /// Whether the terminal has changed since the last call.
        ///
        /// The pipe is drained: a signal that arrived while the caller was busy
        /// is one byte, and one byte is one change however many signals came.
        pub fn woken(&mut self) -> bool {
            let mut buffer = [0u8; 64];
            let mut woken = false;
            loop {
                // SAFETY: `read` is given the read end of the watch's own pipe
                // and a live buffer of the length it is told about. The end is
                // non-blocking, so the call returns at once.
                let n = unsafe {
                    libc::read(
                        self.read_fd,
                        buffer.as_mut_ptr().cast::<libc::c_void>(),
                        buffer.len(),
                    )
                };
                if n > 0 {
                    woken = true;
                    continue;
                }
                if n == 0 {
                    // The write end is gone — the watch is being dropped. There
                    // is nothing left to read.
                    break;
                }
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                // `EAGAIN`: the pipe is empty. Nothing has happened.
                break;
            }
            woken
        }
    }

    impl Drop for ResizeWatch {
        fn drop(&mut self) {
            use std::sync::atomic::Ordering;
            // The descriptor is withdrawn **first**: a signal that arrives now
            // must not write into a pipe that is about to be closed.
            WINCH_WRITE_FD.store(-1, Ordering::SeqCst);
            // SAFETY: the handler that was installed is put back, and the two
            // descriptors of the watch's own pipe are closed exactly once.
            unsafe {
                libc::sigaction(libc::SIGWINCH, &self.previous, std::ptr::null_mut());
                libc::close(self.read_fd);
                libc::close(self.write_fd);
            }
            WATCH_ACTIVE.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod procargs_tests {
    use super::parse_procargs;

    #[test]
    fn the_arguments_are_read_and_the_environment_is_not() {
        let mut answer = 3i32.to_ne_bytes().to_vec();
        answer.extend_from_slice(b"/usr/bin/ssh\0\0\0\0ssh\0-p2222\0deploy@web-1\0TOKEN=x\0");
        assert_eq!(
            parse_procargs(&answer),
            Some(vec![
                "ssh".to_string(),
                "-p2222".to_string(),
                "deploy@web-1".to_string()
            ])
        );
    }

    #[test]
    fn a_short_answer_is_no_answer() {
        assert_eq!(parse_procargs(&[1, 0]), None);
        assert_eq!(parse_procargs(&1i32.to_ne_bytes()), None);
    }
}
