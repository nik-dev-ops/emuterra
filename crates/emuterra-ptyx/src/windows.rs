//! Windows ConPTY and Ctrl+C.
//!
//! ## What `portable-pty` gives and what it does not
//!
//! Verified by reading the 0.9.0 source (`src/win/psuedocon.rs`, `src/win/conpty.rs`,
//! `src/win/mod.rs`):
//!
//!  - **Gives**: `CreatePseudoConsole`, `ResizePseudoConsole`,
//!    `ClosePseudoConsole` (in `Drop`), `CreateProcessW` with
//!    `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`, reader/writer over pipes,
//!    `WaitForSingleObject` for the exit.
//!  - **Does not give**: a Job Object. `grep -rn "JobObject" src/` on that crate
//!    finds no hit — no `CreateJobObject`, no `AssignProcessToJobObject`, no
//!    `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
//!
//! That is not a repetition of what `portable-pty` already does; it is the only way to
//! satisfy the plan requirement.
//!
//! ## The asymmetry between `Pty` and `PtyChild`
//!
//! `portable-pty` gives one object per process, so the owner of the child has to
//! be one. `PtyChild` holds it, and `ConPty` keeps `clone_killer()` — enough for
//! `Pty::kill`, but **not** for `Pty::try_wait` (only the owner reads the status).
//! `ConPty::try_wait` therefore returns `Unsupported` with a message that says
//! where the real path is, instead of silently returning "no child". A fake
//! success is worse than a fault: a caller waiting for the exit would call
//! `try_wait` forever.
//!
//! ## Verification state
//!
//! This file **compiles for `x86_64-pc-windows-msvc` and its tests now run on a
//! real Windows machine** — the WSL interop path launches a Windows binary on the
//! same desktop a person uses:
//!
//! ```text
//! cargo xwin build --release --target x86_64-pc-windows-msvc -p emuterra-ptyx --tests
//!   -> Finished `release` profile [optimized] target(s)
//! windows_conpty-<hash>.exe --test-threads=1
//!   -> test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
//! ```
//!
//! It found four real defects, listed in `tests/windows_conpty.rs`: a
//! `set_nonblocking` that returned `Ok(())` while the pipe blocked (so the window
//! would have frozen on Windows whenever the shell was quiet), a Ctrl+C test that hung
//! the binary, `cmd.exe`/`powershell` stalling on an unanswered `CSI 6 n`, and a
//! duplicated test helper.
//!
//! What is still **not** verified: the UTF-16 path. This machine's console emits
//! UTF-8, so [`crate::Utf16Decoder`] was never forced by a real Windows stream.

#[cfg(feature = "conpty")]
use std::io::{self, Read, Write};
#[cfg(feature = "conpty")]
use std::os::windows::io::{AsRawHandle, FromRawHandle as _, OwnedHandle};

#[cfg(feature = "conpty")]
use portable_pty::{
    Child as PortableChild, ChildKiller, CommandBuilder, MasterPty, PtySize as PPtySize,
};

#[cfg(feature = "conpty")]
use windows_sys::Win32::Foundation::{FALSE, HANDLE, TRUE};
#[cfg(feature = "conpty")]
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
#[cfg(feature = "conpty")]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

#[cfg(feature = "conpty")]
use crate::{ExitStatus, Pty, PtyCommand, PtyError, PtyPair, Result};

/// The process-wide lock on the console's "ignore Ctrl+C" attribute.
///
/// The attribute is **one bit for the whole process**, and a child's
/// interruptibility is decided at the moment `CreateProcessW` runs. Two spawns
/// from two threads therefore share one bit: without this lock, a spawn that
/// restores `TRUE` at the end of its window can land inside another spawn's
/// clear-to-create window, and that child is born *ignoring* `Ctrl+C`. This
/// was measured on a real Windows machine: `windows_conpty`'s
/// `a_child_is_not_born_ignoring_ctrl_c` failed when the suite's spawns ran
/// side by side, and the same shape exists in the product, where MultiExec
/// opens several local shells at once.
///
/// Every change of the bit goes through this lock — the library's own windows
/// ([`with_ctrl_c_enabled`]) and callers of
/// [`with_console_ctrl_c_ignored`](crate::with_console_ctrl_c_ignored), which
/// is why that function is public: a test that sets the bit with a raw
/// `SetConsoleCtrlHandler` is a concurrent spawner outside the protocol.
///
/// The lock **nests for the thread that holds it** (the depth is thread-local,
/// the bit is process-wide): [`crate::spawn`] called from inside a
/// `with_console_ctrl_c_ignored` closure takes the inner window without
/// waiting for a lock its own thread already holds. A spin-and-yield is the
/// right mechanism at this size: the critical section is one `CreateProcessW`
/// (milliseconds), the contenders are shell opens, and a poisoned mutex would
/// need a story — a panic inside the window leaves the bit *cleared*, which is
/// the safe direction (an interruptible child), and the next acquirer reads
/// the bit itself rather than trusting a saved value.
#[cfg(feature = "conpty")]
mod ctrl_c_lock {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, Ordering};

    static BUSY: AtomicBool = AtomicBool::new(false);

    thread_local! {
        /// The acquisitions of [`BUSY`] by **this** thread.
        static HELD: Cell<u32> = const { Cell::new(0) };
    }

    /// The guard: released when the last acquisition on this thread drops.
    pub struct Guard;

    impl Guard {
        pub fn acquire() -> Self {
            let depth = HELD.with(|c| {
                let d = c.get();
                c.set(d + 1);
                d
            });
            if depth == 0 {
                while BUSY.swap(true, Ordering::Acquire) {
                    std::thread::yield_now();
                }
            }
            Guard
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            let depth = HELD.with(|c| {
                let d = c.get() - 1;
                c.set(d);
                d
            });
            if depth == 0 {
                BUSY.store(false, Ordering::Release);
            }
        }
    }
}

/// `portable-pty` returns `anyhow::Error`; we do not add `anyhow` as a dependency
/// just to wrap one error, we take the message.
#[cfg(feature = "conpty")]
fn to_io<E: std::fmt::Display>(e: E) -> io::Error {
    io::Error::other(e.to_string())
}

/// Job Object that kills all of its processes when its handle is closed.
///
/// It carries `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: the `bash` that started `ssh`
/// must not survive the shutdown of the terminal. Without this `ssh` would be left
/// without a parent and without a terminal, and the user would find it as a
/// "stray" process after closing the window.
#[cfg(feature = "conpty")]
struct KillOnCloseJob {
    /// An `OwnedHandle`, **not** a raw `HANDLE`.
    ///
    /// This looks like a detail and is not. A raw pointer is neither `Send` nor
    /// `Sync`, so a `KillOnCloseJob` holding one makes `WindowsChild` — and
    /// therefore `PtyPair`, and therefore anything holding a session — not
    /// `Send`. `emuterra-ui` grew a `Transport: Send` bound (the window's session
    /// lives on the event-loop thread and may be moved to a worker), and the
    /// Windows build stopped compiling while Linux, whose `Child` is `Send`, kept
    /// building perfectly.
    ///
    /// That is the second time today a Linux-only build hid a Windows-only break,
    /// so the lesson is the project's standing one: **a scoped check is not a
    /// check, and "it compiles here" says nothing about the other target.**
    /// `OwnedHandle` is `Send + Sync` by construction and closes on drop, which is
    /// exactly the behaviour wanted here.
    handle: OwnedHandle,
}

#[cfg(feature = "conpty")]
impl KillOnCloseJob {
    /// Creates a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    fn new() -> Result<Self> {
        // SAFETY: the name is a null pointer (we want an unnamed object);
        // `SECURITY_ATTRIBUTES` is null, so the handle is not inheritable and
        // nobody else can accidentally close it.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(PtyError::Io(io::Error::last_os_error()));
        }
        // SAFETY: `handle` was just returned by `CreateJobObjectW` and is not
        // null (checked above), so it is a valid, exclusively owned handle. From
        // here it is closed exactly once, by `Drop`.
        let job = KillOnCloseJob {
            handle: unsafe { OwnedHandle::from_raw_handle(handle) },
        };

        // The struct must be zeroed before filling: `SetInformationJobObject`
        // reads all `cbJobObjectInformationLength` bytes, so an unfilled field
        // would be unpredictable. `Default` gives zeros.
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        // SAFETY: `info` is a correctly filled struct of the correct size;
        // `handle` is a handle from `CreateJobObjectW`; `cb` is the exact size of
        // the struct. The kernel only reads from our buffer and does not retain
        // it.
        let ok = unsafe {
            SetInformationJobObject(
                job.handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::addr_of!(info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            // `job` is dropped here and closes the handle in its `Drop` — no
            // handle leak on the error path.
            return Err(PtyError::Io(io::Error::last_os_error()));
        }
        Ok(job)
    }

    /// Puts the process in the Job Object.
    ///
    /// It must be called **after** `CreateProcessW` and before the child does
    /// anything significant: the process starts to live before we assign it to the
    /// Job, so there is a small window in which the child can detach. That is a
    /// limitation of this API, not our choice — `CREATE_SUSPENDED` would remove
    /// the window, but `portable-pty` does not expose `ResumeThread`.
    fn assign(&self, process: HANDLE) -> Result<()> {
        // SAFETY: `self.handle` is a Job Object handle; `process` is a process
        // handle from `CreateProcessW`. The call only changes object membership.
        let ok = unsafe { AssignProcessToJobObject(self.handle.as_raw_handle(), process) };
        if ok == 0 {
            return Err(PtyError::Io(io::Error::last_os_error()));
        }
        Ok(())
    }
}

// There is deliberately **no `Drop` implementation**.
//
// Closing the handle is what kills the members of the Job Object — that is the
// whole point of `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` — so the handle must be
// closed exactly once, when this value goes away. `OwnedHandle` does precisely
// that, and it did not when this type held a raw `HANDLE`: the `Drop` here was
// the only thing closing it.
//
// Leaving both in place would close the handle twice, and the second
// `CloseHandle` could land on a *different* handle that the system handed out in
// the meantime — closing someone else's Job Object, and killing their processes.
// That is not a theoretical hazard on Windows; it is the classic handle-reuse
// bug, and it is why this `impl` is gone rather than merely redundant.

/// Master side of the ConPTY console.
#[cfg(feature = "conpty")]
pub struct ConPty {
    /// `None` only inside [`ConPty::drop`], which `take`s the value so that it
    /// can be handed to the thread that closes the console. An `Option` here
    /// rather than a stand-in `MasterPty`: the value has to **move** out of
    /// `&mut self`, and a fake implementation of a foreign trait that exists only
    /// to be dropped is code a reader has to disprove.
    master: Option<Box<dyn MasterPty>>,
    /// What the reader thread has delivered so far. See [`reader_thread`].
    incoming: std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    /// Bytes taken off `incoming` but not yet handed to a caller, because the
    /// caller's buffer was smaller than the chunk.
    pending: Vec<u8>,
    /// The **evented** wake-up: the reader thread counts what it produced, so
    /// a reader can wait for output instead of polling for it.
    waiter: crate::OutputWaiter,
    writer: Box<dyn Write + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: u32,
    /// Why the reader thread **panicked**, when it did.
    ///
    /// Shared with the thread, because the thread is the only side that can
    /// know. `None` while the reader is alive and after an ordinary end.
    fault: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

/// The close order is the whole point of this `impl`, so it is written out.
///
/// ## What was wrong
///
/// Run 39176284018, `test-windows`: the job **hung for 46 minutes** and was
/// cancelled. The last line its log ever printed was the first test of
/// `crates/emuterra-ui/tests/chrome_actions.rs`,
/// `a_button_that_is_not_built_says_which_one_and_why`, which builds a
/// `TerminalApp` in a five-iteration loop and drops it. Each of those holds a
/// real `cmd.exe` under ConPTY.
///
/// Dropping `master` is `portable_pty`'s `PsuedoCon::drop`, whose whole body is
/// one call:
///
/// ```text
/// portable-pty-0.9.0/src/win/psuedocon.rs
///   impl Drop for PsuedoCon { fn drop(&mut self) { (CONPTY.ClosePseudoConsole)(self.con); } }
/// ```
///
/// **`ClosePseudoConsole` can block**, and Rust drops fields in declaration
/// order, so that call ran on whichever thread dropped the session — the render
/// loop, or a test's thread — with the client (`cmd.exe`) still alive, because
/// `killer` is declared last and is dropped last. portable-pty cannot order this
/// itself; the reader is not its thread.
///
/// **It is a product defect, not a test artefact.** Closing a tab in the real
/// application drops a `Session`, which drops a `Pty`, which runs this code. A
/// window that cannot be closed is not a slow window.
///
/// ## What the first attempt got wrong, measured
///
/// The obvious fix is to reproduce the documented close order strictly: close the
/// input, kill the client, **wait for the reader thread to reach EOF**, and only
/// then close the console. That was built and **measured on real Windows**, and
/// it was wrong:
///
/// ```text
/// windows_conpty.exe --test-threads=1, 13 tests, one real Windows machine
///   HEAD, no wait     1.09 .. 1.14 s   (5 runs)
///   with the wait    76.2  .. 78.2  s  (3 runs)
///   detached close    1.10 .. 1.22  s  (6 of 8 runs; 3.11 s in the other 2)
/// ```
///
/// **Seven** of the thirteen tests then took exactly `READER_EXIT_TIMEOUT`
/// (5.0 s) and the new bounded test took 40 s for its eight rounds — five seconds
/// each. Killing the client does **not** produce EOF on the output pipe: EOF is
/// what `ClosePseudoConsole` itself produces. So waiting for it first means
/// waiting for the very call the wait was meant to protect, and every close would
/// cost five seconds. A tab that takes five seconds to close trades one defect for
/// another.
///
/// The 3.11 s runs above are attributed, not waved at: `3.11 = 1.11 + 2.00`, and
/// `ctrl_c_kills_only_the_child` on its own measures 0.09–0.11 s in six of eight
/// runs and 2.10–2.12 s in the other two — its own documented two-second
/// second-press retry (`PRESS_AGAIN_AFTER`), which `HEAD` shows too.
///
/// ## What is here instead
///
/// Nothing here waits. The two things that make `ClosePseudoConsole` finish — no
/// client still producing, and a live reader draining the pipe — are both
/// established first, and then the console is closed **on its own thread**. A
/// Win32 call with no timeout cannot be made interruptible, so the way to keep it
/// off the caller's thread is to not be on it.
///
/// The reader thread is untouched and still draining the output pipe (see
/// [`reader_thread`]); it ends when the console closes. So the usual case costs a
/// microsecond of thread startup, and the blocked case costs one parked thread
/// and one forgotten `HPCON` for one abandoned session. A leak is recoverable; a
/// frozen window is not.
#[cfg(feature = "conpty")]
impl Drop for ConPty {
    fn drop(&mut self) {
        // 1. The input pipe. Closing the write end is conhost's "the client has
        //    stopped talking" signal, and it is what lets the console shut down
        //    even if a descendant of the client still holds stdin.
        drop(std::mem::replace(
            &mut self.writer,
            Box::new(std::io::sink()),
        ));

        // 2. The client, before anything else is closed. `TerminateProcess` plus
        //    the Job Object's `KILL_ON_JOB_CLOSE` takes the tree down, and that
        //    is what stops conhost being asked to flush output nobody will ever
        //    read. A failure here is not fatal — the alternative is closing the
        //    console while a child is still writing into it.
        let _ = self.killer.kill();

        // 3. The console, on a thread that is not the caller's. Detached on
        //    purpose: `JoinHandle::join` has no timeout, so joining would put the
        //    block straight back on the caller's thread, which is the defect.
        //
        //    The reader thread is untouched and still draining the output pipe
        //    (see [`reader_thread`]), which is one of the two conditions that let
        //    `ClosePseudoConsole` return; if this thread is still parked on some
        //    later run, the cost is a leaked `HPCON` and two pipes for one
        //    abandoned session.
        if let Some(master) = self.master.take() {
            std::thread::spawn(move || drop(master));
        }
    }
}

#[cfg(feature = "conpty")]
impl Pty for ConPty {
    /// ConPTY returns the output as **UTF-8 bytes**, not UTF-16. UTF-16 and split
    /// surrogates are the subject of [`crate::Utf16Decoder`], which has tests on
    /// Linux precisely because the Windows path cannot be executed here.
    ///
    /// Non-blocking: `WouldBlock` means "nothing has arrived yet", which is what
    /// the render loop needs in order to keep drawing while the shell is quiet.
    /// That contract used to be broken here — this called the blocking pipe
    /// directly — and it is the reason a bounded read could still hang.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use std::sync::mpsc::TryRecvError;
        if self.pending.is_empty() {
            match self.incoming.try_recv() {
                Ok(Ok(chunk)) => self.pending = chunk,
                Ok(Err(e)) => return Err(e),
                // Nothing yet: not an error, and not an end. The distinction is
                // the whole point — a shell that has not spoken is still alive.
                Err(TryRecvError::Empty) => {
                    // Nothing is waiting: the consumer has taken everything
                    // that was produced, so a waiter may sleep until the next
                    // chunk arrives.
                    self.waiter.mark_consumed();
                    return Err(io::Error::new(io::ErrorKind::WouldBlock, ""));
                }
                // The thread finished, which means EOF on the pipe.
                Err(TryRecvError::Disconnected) => return Ok(0),
            }
        }
        if buf.is_empty() {
            return Ok(0);
        }
        let n = self.pending.len().min(buf.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }

    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    /// The **evented** wait: the reader thread of this file knows when the
    /// console wrote something, so a reader can wait for it instead of
    /// polling.
    fn output_waiter(&mut self) -> Option<crate::OutputWaiter> {
        Some(self.waiter.clone())
    }

    /// Why the reader thread **panicked**, when it did.
    ///
    /// The read path answers `Ok(0)` after a panic — the sender is dropped and
    /// that reads as the end of the stream — so the reason has to be asked for
    /// separately, and it is: "the program finished" and "the thread that read
    /// it fell over" are different facts and the window says which one happened.
    fn fault(&self) -> Option<String> {
        self.fault.lock().ok().and_then(|slot| slot.clone())
    }

    fn resize(&mut self, cols: u16, rows: u16, px: Option<(u16, u16)>) -> io::Result<()> {
        // `None` only during `drop`, and `resize` cannot run then: `Drop` takes
        // the value itself. So this `expect` is unreachable rather than defensive.
        self.master
            .as_ref()
            .expect("drop takes the master itself, so it cannot be None here")
            .resize(PPtySize {
                rows,
                cols,
                // `ResizePseudoConsole` only takes a `COORD`, so there is no
                // physical size here; the value is not lost because `termgpu`
                // computes the font scaling from the columns and rows.
                pixel_width: px.map_or(0, |p| p.0),
                pixel_height: px.map_or(0, |p| p.1),
            })
            .map_err(to_io)
    }

    /// Emulated signals.
    ///
    /// That is why `SIGINT` here is the **same path** as Ctrl+C, unlike on Unix
    /// where there are two (`0x03` and `kill(-pgid, …)`).
    fn signal(&mut self, sig: i32) -> io::Result<()> {
        match sig {
            crate::SIGINT => self.write(&[0x03]).map(|_| ()),
            // `CTRL_BREAK_EVENT` is the counterpart of `SIGQUIT` and passes
            // through the same input stream as 0x1C.
            crate::SIGQUIT => self.write(&[0x1C]).map(|_| ()),
            _ => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                format!(
                    "signal {} has no ConPTY equivalent",
                    crate::signal_name(sig)
                ),
            )),
        }
    }

    /// A no-op on ConPTY, and now honestly so.
    ///
    /// This used to carry a claim that was false: "the pipe handles here are
    /// already non-blocking at the API level — a `ReadFile` on a ConPTY pipe with
    /// nothing to read completes with `ERROR_NO_DATA` rather than waiting". A
    /// ConPTY pipe has no such mode; `ReadFile` waits. That was disproved by
    /// running the Windows test binary on real Windows, where a read with a
    /// 15-second deadline in the caller still hung indefinitely.
    ///
    /// The non-blocking contract is now provided by [`reader_thread`], so there is
    /// genuinely no flag left to set here. The method stays because the trait is
    /// the same on both platforms and a caller must not have to `#[cfg]` its way
    /// around it.
    fn set_nonblocking(&mut self, _on: bool) -> io::Result<()> {
        Ok(())
    }

    fn child_id(&self) -> u32 {
        self.pid
    }

    /// Not available: the child's status is read by the owner of the child.
    ///
    /// See the block "The asymmetry between `Pty` and `PtyChild`" at the top of
    /// the file. It deliberately returns a fault with an instruction, not
    /// `Ok(None)`: `Ok(None)` would mean "still running" and the caller would call
    /// it forever.
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "use PtyChild::try_wait on Windows; Pty::try_wait is not wired here",
        ))
    }

    fn kill(&mut self) -> io::Result<()> {
        self.killer.kill()
    }
}

/// Child side on Windows.
///
/// The fields drop in reverse order: `_job` (declared last, dropped first) after
/// `child`. That is the **desired** order — while the Job Object lives, the child
/// lives; when its handle drops, Windows kills all members of the group,
/// including the children the child started (such as `ssh`).
#[cfg(feature = "conpty")]
pub struct WindowsChild {
    child: Box<dyn PortableChild + Send + Sync>,
    /// Not read, but it keeps the Job Object alive. The warning is suppressed
    /// deliberately and the reason is written here — the field exists **because**
    /// it exists.
    #[allow(
        dead_code,
        reason = "the field exists to keep the Job Object alive, and dropping it kills the group"
    )]
    _job: KillOnCloseJob,
}

#[cfg(feature = "conpty")]
impl WindowsChild {
    pub fn pid(&self) -> u32 {
        self.child.process_id().unwrap_or(0)
    }

    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        Ok(self.child.try_wait().map_err(to_io)?.map(|s| ExitStatus {
            // A Windows exit code is a `u32`; our `code` is `Option<i32>` because
            // Unix expresses codes as such. `as i32` is safe for the codes that
            // `cmd.exe` and `powershell` return.
            code: Some(s.exit_code() as i32),
            // `portable-pty` on Windows does not fill in the signal name:
            // `TerminateProcess` gives no `WTERMSIG`. It stays `None`.
            signal: None,
        }))
    }

    pub fn wait(&mut self) -> Result<ExitStatus> {
        // `portable_pty::ExitStatus` and our `ExitStatus` are **different types**
        // with a similar name; the conversion is explicit and deliberate instead
        // of `Ok(..?..)`, which was silently wrong here before it was renamed.
        let s = self.child.wait().map_err(to_io)?;
        Ok(ExitStatus {
            code: Some(s.exit_code() as i32),
            signal: None,
        })
    }

    /// Graceful shutdown: `TerminateProcess` is what `portable-pty` offers and
    /// what `ChildKiller::kill` does on Windows. It exists as a named method so
    /// that `Pty::kill` and this do not get mixed up by the reader.
    pub fn kill(&mut self) -> io::Result<()> {
        self.child.kill()
    }
}

/// The `PATH` the child is started with.
///
/// The caller's own `PATH` wins — a caller that sets it means it — and
/// otherwise this process's `PATH` is used, which is the `PATH` of the user's
/// session. `None` when there is none to give.
#[cfg(feature = "conpty")]
fn effective_path(cmd: &PtyCommand) -> Option<std::ffi::OsString> {
    for (key, value) in cmd.env.iter().rev() {
        if key.to_str().is_some_and(|k| k.eq_ignore_ascii_case("PATH")) {
            return Some(value.clone());
        }
    }
    std::env::var_os("PATH")
}

/// The `PATHEXT` Windows uses when the machine has none.
///
/// The value is a Windows platform constant rather than a product default, so
/// it lives here rather than in `emuterra-session`'s defaults.
#[cfg(feature = "conpty")]
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// The `PATHEXT` the child is started with, and the one the program name is
/// resolved against.
///
/// Same rule as the `PATH`: the caller's own `PATHEXT` wins, otherwise this
/// process's, otherwise the Windows default. `PATHEXT` is the list of
/// extensions a bare name may carry — `.COM;.EXE;.BAT;.CMD` — and a program
/// that is only on the machine under one of those extensions is invisible to a
/// search that does not know it.
#[cfg(feature = "conpty")]
fn effective_pathext(cmd: &PtyCommand) -> std::ffi::OsString {
    for (key, value) in cmd.env.iter().rev() {
        if key
            .to_str()
            .is_some_and(|k| k.eq_ignore_ascii_case("PATHEXT"))
        {
            return value.clone();
        }
    }
    std::env::var_os("PATHEXT").unwrap_or_else(|| std::ffi::OsString::from(DEFAULT_PATHEXT))
}

/// The extensions a bare program name may carry, without the leading dot.
///
/// The list is taken from `PATHEXT` and split the way Windows splits it: on
/// `;`. A leading dot is dropped, because the extension is **appended** to the
/// name here — `with_extension` would *replace* an extension the user typed
/// (`tool.v2` would become `tool.exe`), which is not what a shell does.
#[cfg(feature = "conpty")]
fn pathext_extensions(pathext: &std::ffi::OsStr) -> Vec<String> {
    std::env::split_paths(pathext)
        .filter_map(|ext| ext.to_str().map(|s| s.trim_start_matches('.').to_string()))
        .filter(|ext| !ext.is_empty())
        .collect()
}

/// Resolves a program name to the file that will actually be run.
///
/// This is the Windows search order, and it is done **here** rather than left
/// to `portable-pty` for one measured reason: `portable-pty` resolves against
/// the `PATH` and `PATHEXT` **it** was given, and when it is given no
/// `PATHEXT` it falls back to a hardcoded `.EXE` — so a `pwsh` that the user's
/// `PATH` holds as `pwsh.exe` is found, and anything that is not an `.exe` is
/// not. Its own `PATH` handling is a second reason: the child's environment
/// comes from the **registry**, whose `PATH` is the machine's `PATH` and not
/// the one the user's session built, so a shell installed per user was
/// invisible to it. The `PATH` the child is started with is written out
/// explicitly for that reason already (see [`spawn`]); the **resolution** has
/// to use the same `PATH`, or the program the user names and the program that
/// is looked for are two different things.
///
/// The order is the one `CreateProcessW` uses for a name without a path:
///
///  1. the current directory,
///  2. every directory of `PATH`, in order,
///  3. the system directory (`%SystemRoot%\System32`).
///
/// A name that **carries a path** (`C:\…\pwsh.exe`, `.\tool.exe`) is used as
/// it is — a shell does not search `PATH` for it — and is returned unchanged.
///
/// `None` when nothing matches, which is a fact the caller has to be told:
/// "the program is not on this machine" and "the program failed to start" are
/// different problems.
#[cfg(feature = "conpty")]
pub fn resolve_program(
    program: &std::ffi::OsStr,
    path: Option<&std::ffi::OsStr>,
    pathext: Option<&std::ffi::OsStr>,
) -> Option<std::path::PathBuf> {
    let named = std::path::Path::new(program);
    // A name that carries a path is not searched for. `components().count() > 1`
    // is what tells `dir\tool.exe` and `C:tool.exe` from a bare `tool`.
    if named.is_absolute() || named.components().count() > 1 {
        return Some(named.to_path_buf());
    }

    let extensions = pathext_extensions(pathext.unwrap_or(std::ffi::OsStr::new(DEFAULT_PATHEXT)));
    // A name that already carries an extension is taken as it is: `tool.v2` is
    // `tool.v2`, not `tool.v2.exe`.
    let has_extension = named.extension().is_some();

    let mut directories: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        directories.push(cwd);
    }
    if let Some(path) = path {
        directories.extend(std::env::split_paths(path));
    }
    // The system directory: `CreateProcessW` finds `cmd.exe` there even when the
    // `PATH` does not mention it, and a shell that cannot start `cmd` is not a
    // shell.
    if let Some(root) = std::env::var_os("SystemRoot") {
        directories.push(std::path::PathBuf::from(root).join("System32"));
    }

    for directory in directories {
        let candidate = directory.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
        if has_extension {
            continue;
        }
        for extension in &extensions {
            let mut name = program.to_os_string();
            name.push(".");
            name.push(extension);
            let candidate = directory.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Creates the child with the "ignore Ctrl+C" attribute **cleared**.
///
/// ## What the attribute is
///
/// `SetConsoleCtrlHandler(NULL, TRUE)` marks a process as *ignoring* `Ctrl+C`:
/// the console no longer terminates it, and it delivers no `CTRL_C_EVENT` to
/// it. The attribute belongs to the process and it is **inherited by the
/// children it creates**.
///
/// ## Why the child must not inherit it
///
/// A child that was born *ignoring* `Ctrl+C` is not attached to that event:
/// the console raises it, the child does nothing, and the interrupt is
/// silently lost.
///
/// That is not a theory. It was measured on a real Windows machine, with a
/// program that does nothing but reproduce the case:
///
/// ```text
/// the parent ignores Ctrl+C      -> the child survives the ETX, forever
/// the parent does not ignore it   -> the child exits with 0xC000013A
/// ```
///
/// The parent in that measurement was this repository's own test binary,
/// launched from a shell that ignores `Ctrl+C` — which is what a launcher, a
/// batch context or an interrupted shell leaves behind. Every local shell
/// started from such a program was then impossible to interrupt, and the
/// symptom looked exactly like "the `Ctrl+C` implementation is broken".
///
/// ## Why the attribute is restored
///
/// The parent's own behaviour is not this function's business. The attribute
/// is cleared only for the moment the child is created, and put back
/// afterwards, so the parent keeps whatever it had.
///
/// ## Why the window is locked
///
/// The whole clear-create-restore sequence holds [`ctrl_c_lock::Guard`]: the
/// bit is process-wide, and another thread's restore landing inside this
/// window's clear-to-create gap would hand this child the very bit this
/// function exists to keep away from it.
#[cfg(feature = "conpty")]
fn with_ctrl_c_enabled<T>(create: impl FnOnce() -> T) -> T {
    let _ctrl_c = ctrl_c_lock::Guard::acquire();
    // SAFETY: `SetConsoleCtrlHandler` with a `NULL` handler and `Add = FALSE`
    // clears the "ignore Ctrl+C" attribute and reports whether it was set. It
    // installs no handler and removes none — the `NULL` handler *is* the
    // attribute.
    let was_ignoring = unsafe { SetConsoleCtrlHandler(None, FALSE) } != 0;
    let out = create();
    if was_ignoring {
        // SAFETY: as above; this restores the attribute the process had.
        unsafe { SetConsoleCtrlHandler(None, TRUE) };
    }
    out
}

/// Runs `create` while **this process** is marked as ignoring `Ctrl+C`, and
/// puts the attribute back afterwards.
///
/// It is the public half of the rule in [`ctrl_c_lock`]: a process *born*
/// ignoring `Ctrl+C`. A raw `SetConsoleCtrlHandler(None, TRUE)` outside the
/// lock is a concurrent spawner that the library cannot order against its own
/// clear-to-create windows, and that race is what made
/// `a_child_is_not_born_ignoring_ctrl_c` fail under the parallel suite.
///
/// The nesting is intended: [`spawn`] called from inside `create` takes its own
/// clear-create-restore window within this one, so the child is created with
/// the bit **cleared** even though the process is otherwise marked as ignoring
/// — which is the whole product rule, observable in one call.
#[cfg(feature = "conpty")]
pub fn with_console_ctrl_c_ignored<T>(create: impl FnOnce() -> T) -> T {
    let _ctrl_c = ctrl_c_lock::Guard::acquire();
    // SAFETY: as in [`with_ctrl_c_enabled`]; the `NULL` handler *is* the
    // attribute. Read-and-clear first so the previous state is known, then set
    // the attribute this function promises for the length of `create`.
    let was_ignoring = unsafe { SetConsoleCtrlHandler(None, FALSE) } != 0;
    // SAFETY: as above; this *sets* the attribute, which is the point.
    unsafe { SetConsoleCtrlHandler(None, TRUE) };
    let out = create();
    if !was_ignoring {
        // SAFETY: as above; this takes the attribute back off, so the process
        // ends where it started.
        unsafe { SetConsoleCtrlHandler(None, FALSE) };
    }
    out
}

/// Windows limits `CreateProcessW`'s working directory to 259 UTF-16 units.
#[cfg(feature = "conpty")]
pub fn windows_working_directory(path: &std::path::Path) -> io::Result<(std::path::PathBuf, bool)> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    const MAX_CWD_UNITS: usize = 259;
    let units = |p: &std::path::Path| p.as_os_str().encode_wide().count();
    if units(path) <= MAX_CWD_UNITS {
        return Ok((path.to_path_buf(), false));
    }

    let mut input: Vec<u16> = path.as_os_str().encode_wide().collect();
    input.push(0);
    let mut short = vec![0u16; 32768];
    // SAFETY: input is NUL-terminated UTF-16 and short is a writable buffer
    // whose capacity is passed exactly; the API does not retain either pointer.
    let written = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(
            input.as_ptr(),
            short.as_mut_ptr(),
            short.len() as u32,
        )
    } as usize;
    if written > 0 && written < short.len() {
        short.truncate(written);
        let candidate = std::path::PathBuf::from(std::ffi::OsString::from_wide(&short));
        if units(&candidate) <= MAX_CWD_UNITS && candidate.is_dir() {
            return Ok((candidate, false));
        }
    }

    let mut parent = path;
    while let Some(candidate) = parent.parent() {
        parent = candidate;
        if units(parent) <= MAX_CWD_UNITS && parent.is_dir() {
            return Ok((parent.to_path_buf(), true));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no existing working directory fits the Windows limit",
    ))
}

/// Creates a ConPTY, starts `cmd` and binds it to a Job Object.
///
/// Functionally equivalent to the Unix `spawn`: on return the console is alive and
/// Ctrl+C reaches the child through `signal(SIGINT)`.
#[cfg(all(test, feature = "conpty"))]
mod working_directory_tests {
    use super::windows_working_directory;
    use std::os::windows::ffi::OsStrExt;

    #[test]
    fn overlong_working_directory_uses_short_path_or_nearest_existing_parent() {
        let root = tempfile::tempdir().expect("temporary directory");
        let requested = root
            .path()
            .join("Serbian čćž š — Српски Ђжћч 😀 with spaces")
            .join("long nested directory ".repeat(10));
        let (selected, fell_back) = windows_working_directory(&requested).expect("safe cwd");
        assert!(selected.is_dir());
        assert!(selected.as_os_str().encode_wide().count() <= 259);
        if fell_back {
            assert!(requested.starts_with(&selected));
        } else {
            assert_ne!(selected, requested);
        }
    }
}

#[cfg(feature = "conpty")]
pub fn spawn(cmd: &PtyCommand) -> Result<PtyPair> {
    // The program is resolved **before** it is handed to `portable-pty`, so
    // that a bare name (`pwsh`) is found the way a terminal finds it. See
    // [`resolve_program`] for why `portable-pty` cannot be relied on for this.
    //
    // The resolution uses the same `PATH` and `PATHEXT` the child is **started
    // with**, so the program the user names and the program that is looked for
    // are the same thing. A name that resolves to nothing is passed on
    // unchanged, so that `portable-pty` reports the failure in its own words
    // rather than this crate inventing one.
    let path = effective_path(cmd);
    let pathext = effective_pathext(cmd);
    let resolved = resolve_program(
        cmd.program.as_os_str(),
        path.as_deref(),
        Some(pathext.as_os_str()),
    );
    let exe = resolved
        .as_deref()
        .unwrap_or_else(|| std::path::Path::new(cmd.program.as_os_str()))
        .to_str()
        .ok_or(PtyError::Unsupported("non-UTF-8 program path"))?;
    // `CommandBuilder::new` (not `from_exe`, which does not exist in 0.9.0) and
    // `arg(&mut self, ..)` which returns `()` — signatures verified in the source.
    let mut builder = CommandBuilder::new(exe);
    if let Some(current_dir) = &cmd.current_dir {
        builder.cwd(current_dir);
    }
    for a in &cmd.args {
        builder.arg(a.as_os_str());
    }
    // The environment the child is started with: **inherited**, plus the
    // variables the caller asked for. `CommandBuilder::env` adds to the
    // inherited environment, which is what a shell needs: a child with only
    // the added variables has no `PATH`.
    for (key, value) in &cmd.env {
        builder.env(key, value);
    }
    // The `PATH` the child gets, spelled out.
    //
    // `portable-pty` builds the child's environment from the **registry**
    // (`HKLM\...\Session Manager\Environment` and `HKCU\Environment`) and lets
    // those values **overwrite** the ones this process inherited. The registry's
    // `PATH` is the machine's `PATH`, and it does not contain what the user's
    // own session added to it — a shell installed by a version manager, a tool
    // from a per-user install, a `PATH` entry this process was started with.
    //
    // Two things break because of that, and both were measured on a real Windows
    // machine:
    //
    //  1. **The program cannot be found.** `portable-pty` resolves the program
    //     against that same `PATH` before `CreateProcessW`, so a `pwsh` that
    //     `where.exe` finds is passed to `CreateProcessW` unresolved and the
    //     spawn fails with `ERROR_FILE_NOT_FOUND` — the child that the user
    //     can start in any other terminal cannot be started here.
    //  2. **The shell has the wrong `PATH`.** Everything the user's session
    //     added is invisible to it, so the local shell cannot run the user's
    //     own tools.
    //
    // The user's `PATH` is this process's `PATH`; it is the one Explorer built
    // and the one every other program on the machine uses. It is written into
    // the child explicitly, and a `PATH` the **caller** asked for wins over it.
    if let Some(path) = effective_path(cmd) {
        builder.env("PATH", path);
    }

    let system = portable_pty::native_pty_system();
    let pair = system
        .openpty(PPtySize {
            rows: cmd.size.rows,
            cols: cmd.size.cols,
            pixel_width: cmd.size.px.map_or(0, |p| p.0),
            pixel_height: cmd.size.px.map_or(0, |p| p.1),
        })
        .map_err(to_io)?;

    let child = with_ctrl_c_enabled(|| pair.slave.spawn_command(builder)).map_err(to_io)?;

    // The Job Object is created **after** the spawn because it needs a process
    // handle. It cannot be done before: `portable-pty` does not expose
    // `CREATE_SUSPENDED`/`ResumeThread`.
    let job = KillOnCloseJob::new()?;
    let pid = child.process_id().unwrap_or(0);
    let handle = child.as_raw_handle().ok_or(PtyError::Unsupported(
        "child did not expose a process handle",
    ))?;
    job.assign(handle as HANDLE)?;

    let killer = child.clone_killer();
    let reader = pair.master.try_clone_reader().map_err(to_io)?;
    let writer = pair.master.take_writer().map_err(to_io)?;
    let waiter = crate::OutputWaiter::new(true);
    let (incoming, pending, fault) = reader_thread(reader, waiter.clone());

    Ok(PtyPair {
        master: Box::new(ConPty {
            master: Some(pair.master),
            incoming,
            pending,
            waiter,
            writer,
            killer,
            pid,
            fault,
        }),
        child: WindowsChild { child, _job: job },
    })
}

/// The size of one read on the reader thread. A buffer, not a budget: a larger
/// one only trades latency for memory.
#[cfg(feature = "conpty")]
const READER_BUF: usize = 16 * 1024;

/// How many reads may be queued before the reader thread waits for the
/// application to catch up.
///
/// Bounded on purpose. A terminal that is falling behind should be losing data
/// in the middle of a flood, not all of it.
#[cfg(feature = "conpty")]
const READER_QUEUE: usize = 16;

/// Move the blocking read onto its own thread and hand back a channel.
///
/// ## Why, and why not `PeekNamedPipe`
///
/// [`Pty::read`] has to be non-blocking: `emuterra-ui`'s `Session::pump` polls it
/// from the render loop and relies on `WouldBlock` meaning "the shell has not
/// written yet". A ConPTY pipe **does block**. An earlier version of this file
/// documented the opposite — "`ReadFile` … completes with `ERROR_NO_DATA` rather
/// than waiting" — and that claim was false; it was disproved by running the
/// Windows test binary on real Windows, where the first Ctrl+C test hung inside a
/// bounded read.
///
/// The textbook fix is `PeekNamedPipe` on the handle, and it is not reachable
/// here: `portable-pty`'s `try_clone_reader` returns `Box<dyn Read + Send>`, so
/// the concrete `FileDescriptor` — and its `AsRawHandle` — cannot be reached
/// without `unsafe`-casting a trait object. A thread meets the same contract
/// with no `unsafe` and no new dependency, which for this crate is the better
/// trade; the cost is one parked thread per session.
///
/// What the reader thread hands back.
///
/// The queue of chunks, the bytes already taken out of it, and the slot a
/// panic's reason goes into. A **type** and not a spelled-out tuple, because the
/// spelling is long enough that clippy's `type_complexity` lint refuses it —
/// and that lint is right: a three-part tuple is three things and a name says
/// which is which.
#[cfg(feature = "conpty")]
type ReaderThread = (
    std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    Vec<u8>,
    std::sync::Arc<std::sync::Mutex<Option<String>>>,
);

/// The thread ends when the pipe reaches EOF (the child exits, or the ConPTY is
/// closed), which drops the sender; [`ConPty::read`] reads that as `Ok(0)`.
///
/// ## The `catch_unwind` at the top of the thread
///
/// A panic in the thread that reads the console used to end the session
/// **silently**: the sender was dropped, the reader saw the end of the stream,
/// and the window showed a session that was dead and healthy at the same time.
/// Caught here, the reason is written into the shared slot and the window can
/// say what happened — and the window closes that tab rather than leaving a
/// dead pane that looks alive.
#[cfg(feature = "conpty")]
fn reader_thread(reader: Box<dyn Read + Send>, waiter: crate::OutputWaiter) -> ReaderThread {
    let (tx, rx) = std::sync::mpsc::sync_channel(READER_QUEUE);
    let fault = std::sync::Arc::new(std::sync::Mutex::new(None));
    let thread_fault = std::sync::Arc::clone(&fault);
    std::thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut reader = reader;
            let mut buf = vec![0u8; READER_BUF];
            loop {
                match reader.read(&mut buf) {
                    // EOF: `tx` drops on the way out, which is how the application
                    // learns the child has finished.
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(Ok(buf[..n].to_vec())).is_err() {
                            break; // the application is gone; nothing left to feed
                        }
                        // The chunk is queued: a reader that is waiting for
                        // output is woken by this, not by a poll.
                        waiter.signal_output();
                    }
                    // The trait contract: `Interrupted` is the caller's job.
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        }));
        if let Err(payload) = outcome {
            let words = payload
                .downcast_ref::<&'static str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str));
            let reason = match words {
                Some(words) => format!("the console reader panicked: {words}"),
                None => "the console reader panicked".to_string(),
            };
            if let Ok(mut slot) = thread_fault.lock() {
                *slot = Some(reason);
            }
        }
        // The pipe is done: a reader that is waiting for output is woken, so
        // it can see the end instead of waiting out its timeout.
        waiter.notify();
    });
    (rx, Vec::new(), fault)
}

pub(crate) mod terminal {
    // ── The terminal's raw mode, its size and its changes ─────
    //
    // The platform half of `crate::terminal`'s three guards. It is here and not in
    // `terminal.rs` for the reason every other platform call in this crate is
    // here: `emuterra-cli` sets `unsafe_code = "forbid"`, and this crate is the
    // one that holds the `unsafe`.

    /// The console's own mode, saved while raw mode is on.
    ///
    /// `None` means "raw mode is not on" — the same flag and the same value, for
    /// the same reason as on Unix: a second `RawMode::enter` must refuse rather
    /// than save the *raw* mode and restore it later.
    static SAVED: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);

    /// The standard input's handle, or an error.
    fn standard_input() -> std::io::Result<windows_sys::Win32::Foundation::HANDLE> {
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE};
        // SAFETY: `GetStdHandle` takes a constant and returns a handle; the
        // handle is used with the console functions below and checked for null
        // before it is.
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        Ok(handle)
    }

    /// Puts the standard input into raw mode.
    pub fn enter_raw() -> std::io::Result<()> {
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, SetConsoleMode, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT,
            ENABLE_PROCESSED_INPUT, ENABLE_VIRTUAL_TERMINAL_INPUT,
        };

        let handle = standard_input()?;
        let mut mode: u32 = 0;
        // SAFETY: `GetConsoleMode` writes the mode into the pointer it is given,
        // and the pointer is a live, correctly aligned `u32` on the stack. The
        // handle is the one `GetStdHandle` returned and checked.
        if unsafe { GetConsoleMode(handle, &mut mode) } == 0 {
            // Not a console: a pipe has no raw mode.
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "the standard input is not a terminal",
            ));
        }

        let mut slot = SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_some() {
            return Err(std::io::Error::other(
                "raw mode is already active on this terminal",
            ));
        }

        // The flags of a console in raw mode: no echo, no line input (the
        // console does not wait for a newline and does not edit the line), no
        // processed input (`Ctrl+C` is a byte and not a `Ctrl+C` event), and
        // the virtual-terminal input so that the arrow keys arrive as the
        // escape sequences a remote program expects.
        let raw = (mode & !(ENABLE_ECHO_INPUT | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT))
            | ENABLE_VIRTUAL_TERMINAL_INPUT;
        // SAFETY: `SetConsoleMode` takes the handle and the mode by value, and
        // the mode is the one `GetConsoleMode` returned with the three bits
        // cleared.
        if unsafe { SetConsoleMode(handle, raw) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        *slot = Some(mode);
        Ok(())
    }

    /// Puts the console's own mode back.
    ///
    /// Safe to call when raw mode is not on: it does nothing then, which is what
    /// the panic hook needs — it cannot know whether the guard is still alive.
    pub fn restore() {
        use windows_sys::Win32::System::Console::SetConsoleMode;
        let mut slot = SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(saved) = slot.take() {
            if let Ok(handle) = standard_input() {
                // SAFETY: the handle is the console's own and the mode is the
                // one that was saved.
                unsafe {
                    SetConsoleMode(handle, saved);
                }
            }
        }
    }

    /// Whether raw mode is on right now.
    pub fn is_raw() -> bool {
        SAVED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    /// The size of the console on a handle, in `(cols, rows)`.
    fn size_of(handle: windows_sys::Win32::Foundation::HANDLE) -> Option<(u16, u16)> {
        use windows_sys::Win32::System::Console::{
            GetConsoleScreenBufferInfo, CONSOLE_SCREEN_BUFFER_INFO,
        };

        let mut info: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
        // SAFETY: `GetConsoleScreenBufferInfo` writes the structure into the
        // pointer it is given, and the pointer is a live, correctly aligned
        // `CONSOLE_SCREEN_BUFFER_INFO` on the stack. The return value is
        // checked.
        if unsafe { GetConsoleScreenBufferInfo(handle, &mut info) } == 0 {
            return None;
        }
        // The **window** rectangle and not the buffer: the buffer is often
        // larger than the window, and the size a person sees is the window's.
        let width = i32::from(info.srWindow.Right) - i32::from(info.srWindow.Left) + 1;
        let height = i32::from(info.srWindow.Bottom) - i32::from(info.srWindow.Top) + 1;
        if width <= 0 || height <= 0 {
            return None;
        }
        Some((width as u16, height as u16))
    }

    /// The console's size in `(cols, rows)`.
    pub fn terminal_size() -> Option<(u16, u16)> {
        use windows_sys::Win32::System::Console::{
            GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        };
        // Input first: the terminal a session is typed into is the one on
        // the standard input, and the raw-mode guard works on it too.
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            // SAFETY: `GetStdHandle` takes a constant and returns a handle; the
            // handle is null-checked before it is used.
            let handle = unsafe { GetStdHandle(which) };
            if handle.is_null() {
                continue;
            }
            if let Some(size) = size_of(handle) {
                return Some(size);
            }
        }
        None
    }

    /// Watches the console for a change of size, by polling.
    pub struct ResizeWatch {
        poll: std::time::Duration,
        last_check: std::time::Instant,
    }

    impl ResizeWatch {
        /// Starts the poll.
        pub fn new(poll: std::time::Duration) -> std::io::Result<ResizeWatch> {
            Ok(ResizeWatch {
                poll,
                last_check: std::time::Instant::now(),
            })
        }

        /// Whether the console has changed since the last check.
        ///
        /// The answer is "not yet" until the interval has passed — the poll is
        /// the mechanism, and a check that ignored the interval would be a
        /// busy-loop.
        pub fn woken(&mut self) -> bool {
            if self.last_check.elapsed() < self.poll {
                return false;
            }
            self.last_check = std::time::Instant::now();
            true
        }
    }
}
