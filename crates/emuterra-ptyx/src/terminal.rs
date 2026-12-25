//! The terminal's **echo**, its **raw mode**, its **size** and its **changes**.
//!
//! ## Why it is here and not in the CLI
//!
//! Because this crate **holds the platform code**: `emuterra-cli` sets
//! `unsafe_code = "forbid"` — which cannot be overridden, only `deny` can —
//! and the terminal's echo is `termios` on Unix and `SetConsoleMode` on
//! Windows. The CLI's own manifest says the same about the handle count: the
//! platform code lives here and the caller calls it.
//!
//! ## What it is and what it is not
//!
//! It is a **guard**: the echo is off while the guard is alive and on again
//! when it is dropped. A function that turned the echo off and hoped the
//! caller turned it back on would leave a terminal with no echo after a
//! panic, and a terminal with no echo is a terminal nobody can type in.
//!
//! The same is true of **raw mode** (`RawMode`): a headless session that leaves the terminal in raw
//! mode after it ends gives the person a shell they cannot type in, so the guard is restored **on
//! drop** *and* **by a panic hook** while it lives.
//!
//! ## The three things a headless session needs from a terminal
//!
//! | what | why | Unix | Windows |
//! |---|---|---|---|
//! | **raw mode** | the program gets the bytes the person typed, with no line editing and no echo | `cfmakeraw` by hand | `SetConsoleMode` |
//! | **the size** | the remote's pty has to be told how big it is | `TIOCGWINSZ` | `GetConsoleScreenBufferInfo` |
//! | **the changes** | a person drags the window and the remote must follow | `SIGWINCH` through a self-pipe | a poll, because Windows has no signal |
//!
//! ## The order of `(cols, rows)`
//!
//! `terminal_size` answers **`(cols, rows)`** — the columns first — because
//! that is the order every other API in this repository uses (`PtySize::new`
//! takes `(cols, rows)`, and `Pty::resize` takes `(cols, rows)`). A function
//! that answered `(rows, cols)` would be wrong in a way that stays invisible
//! until the first resize, and the first resize is exactly when it matters.

use std::io;
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
use crate::unix::terminal as plat;
#[cfg(windows)]
use crate::windows::terminal as plat;

/// The terminal's echo, off until the guard is dropped.
pub struct EchoOff {
    #[cfg(unix)]
    saved: libc::termios,
    #[cfg(unix)]
    /// The descriptor the echo was turned off **on**, so that the guard puts
    /// the settings back on the terminal it changed and not on another one.
    fd: std::os::fd::RawFd,
    #[cfg(windows)]
    saved: u32,
    #[cfg(windows)]
    /// The console handle the echo was turned off on (a `HANDLE`), kept as a
    /// number so that the guard stays `Send`.
    handle: isize,
    /// Whether the echo was really turned off. Every guard that **exists**
    /// turned it off on the terminal it changed — what is not a terminal is
    /// refused with an error before there is a guard — and this is the flag
    /// the `Drop` puts the settings back on.
    changed: bool,
}

impl EchoOff {
    /// Turns the echo off on the process's standard input, **or refuses**.
    ///
    /// A **pipe** is not a terminal and has no echo: the call **fails** with
    /// the operating system's own error (`tcgetattr` answers `ENOTTY`,
    /// `GetConsoleMode` fails), as [`EchoOff::on`] and [`EchoOff::on_handle`]
    /// do for their descriptors and handles — the only successful guard has
    /// `changed == true`. That is the honest answer, and the caller **owns**
    /// it: a program that cannot turn the echo off says so and does not read
    /// the secret in the clear anyway.
    pub fn new() -> io::Result<Self> {
        imp::turn_off()
    }

    /// Turns the echo off on a terminal that is **not the standard input**.
    ///
    /// `askpass` is the reason this exists: OpenSSH runs the askpass program
    /// with `/dev/null` on standard input, and the secret is typed at the
    /// **controlling terminal**, which the program opens itself. Turning the
    /// echo off on the standard input would then turn it off on a pipe —
    /// where there is nothing to turn off — and the secret would be echoed by
    /// the terminal the person is actually typing at.
    ///
    /// On Unix the argument is a descriptor; on Windows it is a console
    /// handle (`CONIN$`). A descriptor that is not a terminal is refused with
    /// its own error, the same way [`EchoOff::new`] refuses a pipe.
    #[cfg(unix)]
    pub fn on(fd: std::os::fd::RawFd) -> io::Result<Self> {
        imp::turn_off_on(fd)
    }

    /// Turns the echo off on a console handle that is **not the standard
    /// input** — the Windows half of [`EchoOff::on`](Self::on).
    #[cfg(windows)]
    pub fn on_handle(handle: std::os::windows::io::RawHandle) -> io::Result<Self> {
        imp::turn_off_on(handle as windows_sys::Win32::Foundation::HANDLE)
    }

    /// Whether the echo was really turned off.
    pub fn changed(&self) -> bool {
        self.changed
    }
}

impl Drop for EchoOff {
    fn drop(&mut self) {
        if self.changed {
            let _ = imp::restore(self);
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::io;

    /// The terminal's own settings, read from a descriptor.
    fn read_from(fd: libc::c_int) -> io::Result<libc::termios> {
        let mut termios: libc::termios = unsafe { std::mem::zeroed() };
        // SAFETY: `tcgetattr` writes a `termios` into the pointer it is given,
        // and the pointer is a live, correctly aligned `libc::termios` on the
        // stack. The call reports a failure through its return value, which
        // is checked.
        let rc = unsafe { libc::tcgetattr(fd, &mut termios) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(termios)
    }

    pub fn turn_off() -> io::Result<super::EchoOff> {
        turn_off_on(libc::STDIN_FILENO)
    }

    /// The echo off on one descriptor, which is the caller's terminal.
    pub fn turn_off_on(fd: libc::c_int) -> io::Result<super::EchoOff> {
        let saved = read_from(fd)?;
        let mut off = saved;
        off.c_lflag &= !libc::ECHO;
        // SAFETY: `tcsetattr` reads the `termios` it is given, and the
        // pointer is a live, correctly aligned `libc::termios` on the stack.
        // `TCSANOW` applies the change at once, which is what a secret
        // prompt wants.
        let rc = unsafe { libc::tcsetattr(fd, libc::TCSANOW, &off) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(super::EchoOff {
            saved,
            fd,
            changed: true,
        })
    }

    pub fn restore(guard: &super::EchoOff) -> io::Result<()> {
        // SAFETY: `tcsetattr` reads the `termios` it is given, and the
        // pointer is the one the guard saved — a live `libc::termios` inside
        // the guard. The descriptor is the one the guard changed.
        let rc = unsafe { libc::tcsetattr(guard.fd, libc::TCSANOW, &guard.saved) };
        if rc != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use std::io;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_ECHO_INPUT, STD_INPUT_HANDLE,
    };

    /// The standard input's handle, or an error.
    ///
    /// The handle is the **console's**, and a process whose standard input is
    /// a pipe has none: `GetConsoleMode` then fails, and the guard says so
    /// instead of pretending the echo was turned off.
    fn standard_input() -> io::Result<HANDLE> {
        // SAFETY: `GetStdHandle` takes a constant and returns a handle; the
        // handle is used with the console functions below and checked for
        // null before it is.
        let handle = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(handle)
    }

    pub fn turn_off() -> io::Result<super::EchoOff> {
        turn_off_on(standard_input()?)
    }

    /// The echo off on one console handle, which is the caller's terminal.
    pub fn turn_off_on(handle: HANDLE) -> io::Result<super::EchoOff> {
        if handle.is_null() {
            return Err(io::Error::other("the console handle is null"));
        }
        let mut mode: u32 = 0;
        // SAFETY: `GetConsoleMode` writes the mode into the pointer it is
        // given, and the pointer is a live, correctly aligned `u32` on the
        // stack. The handle is the one the caller opened, or the one
        // `GetStdHandle` returned and checked.
        let rc = unsafe { GetConsoleMode(handle, &mut mode) };
        if rc == 0 {
            // Not a console: a pipe has no echo to turn off.
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `SetConsoleMode` takes the handle and the mode by value;
        // the mode is the one `GetConsoleMode` returned with the echo bit
        // cleared.
        let rc = unsafe { SetConsoleMode(handle, mode & !ENABLE_ECHO_INPUT) };
        if rc == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(super::EchoOff {
            saved: mode,
            handle: handle as isize,
            changed: true,
        })
    }

    pub fn restore(guard: &super::EchoOff) -> io::Result<()> {
        let handle = guard.handle as HANDLE;
        if handle.is_null() {
            return Err(io::Error::other("the console handle is null"));
        }
        // SAFETY: `SetConsoleMode` takes the handle and the mode by value,
        // and the mode is the one the guard saved.
        let rc = unsafe { SetConsoleMode(handle, guard.saved) };
        if rc == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// The process-wide panic hook, as a shareable value.
///
/// `std::panic::take_hook` hands the hook over as a `Box`, and a `Box` cannot
/// be put into **two** places — the guard needs it back when it is dropped,
/// and the hook we install needs to call it. An `Arc` is the one value that
/// can be in both.
type Hook = Arc<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync + 'static>;

/// The terminal in **raw mode** — no echo, no line editing, no signal
/// characters — and back to its own settings when the guard is dropped.
///
/// ## What raw mode means, exactly
///
/// The terminal stops doing what a terminal does: the bytes the person types
/// arrive **as they are typed**, without the line discipline echoing them,
/// without `ICANON` waiting for a newline, and without `ISIG` turning `Ctrl+C`
/// into a signal. That last one is the reason a headless session wants raw
/// mode: the **program** decides what `Ctrl+C` means (OpenSSH's client sends
/// it to the remote), and the terminal must not take it away first.
///
/// This is `cfmakeraw`'s behaviour, written out by hand — the same flags
/// `cfmakeraw` sets, in the same order — because `libc::cfmakeraw` is not
/// available on every Unix this crate builds for.
///
/// ## The restore happens **twice**, on purpose
///
/// | when | how |
/// |---|---|
/// | the guard is dropped | `Drop` puts the terminal's own settings back |
/// | a panic unwinds | a **panic hook** puts them back, while the guard is still alive |
///
/// The second one is not belt-and-braces: a panic that unwinds through the
/// guard's scope **does** run its `Drop`, so the hook is not needed for
/// that. It is needed for the case where the process is **taken down**
/// while the guard is alive — a panic in a thread that aborts the process, a
/// `panic = "abort"` build, a `std::process::exit` from a signal handler.
/// In those cases the `Drop` never runs, and a terminal left in raw mode is a
/// terminal the person cannot type in.
///
/// The hook is **chained**, not replaced: the previous hook is called after
/// the terminal is restored, so the program's own panic reporting still
/// happens.
pub struct RawMode {
    /// The hook that was installed before this one, put back on drop.
    previous_hook: Option<Hook>,
}

impl RawMode {
    /// Puts the standard input into raw mode.
    ///
    /// A **pipe is not a terminal**: the call fails with a message that says
    /// so, and nothing is changed. Pretending would be worse than the
    /// refusal — a program that thinks it is raw when it is not reads a
    /// person's typing in the clear.
    pub fn enter() -> io::Result<RawMode> {
        plat::enter_raw()?;

        let previous: Hook = Arc::from(std::panic::take_hook());
        let chained = previous.clone();
        std::panic::set_hook(Box::new(move |info| {
            // The terminal first: the panic message is printed by the
            // previous hook, and a person reading it in a raw terminal
            // cannot type a reply.
            plat::restore();
            chained(info);
        }));

        Ok(RawMode {
            previous_hook: Some(previous),
        })
    }

    /// Whether the terminal is in raw mode right now.
    ///
    /// It is `false` after a panic has already restored the terminal (the
    /// hook restores it and the guard's own restore then finds nothing to
    /// do), and it is the honest answer in that case: the terminal is **not**
    /// raw any more.
    pub fn is_active(&self) -> bool {
        plat::is_raw()
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        plat::restore();
        // The hook is put back **only when this thread is not panicking**.
        //
        // `std::panic::set_hook` **panics when it is called from a panicking
        // thread** — the standard library says so, and it is true: a panic
        // inside a destructor during the cleanup of another panic aborts the
        // process ("thread caused non-unwinding panic. aborting."). A guard
        // that is dropped *while a panic unwinds through it* is the ordinary
        // case, not the rare one, so calling `set_hook` there would turn every
        // panic of a headless session into an abort.
        //
        // The hook that is left behind chains the previous one, so the
        // program's own panic reporting still happens; it only also restores
        // the terminal, which after the guard is gone is a no-op.
        if std::thread::panicking() {
            return;
        }
        if let Some(hook) = self.previous_hook.take() {
            std::panic::set_hook(Box::new(move |info| hook(info)));
        }
    }
}

/// The terminal's size in **`(cols, rows)`**, or `None` when it is unknown.
///
/// `None` is the honest answer for a **pipe** and for a program whose
/// standard output is a file: there is no terminal, and there is no size.
/// The three standard descriptors are asked in turn (**input**, output,
/// error), because the terminal a session is typed into is the one on the
/// standard **input**, and a session whose input is redirected still has a
/// terminal on its output.
pub fn terminal_size() -> Option<(u16, u16)> {
    plat::terminal_size()
}

/// The terminal's size on **one descriptor**, in `(cols, rows)`.
///
/// Unix only: the descriptor is a `RawFd`, and the Windows half's answer
/// needs a console **handle**, which is a different type. The product's own
/// call is [`terminal_size`], which asks the three standard descriptors; this
/// one is for a caller that knows which terminal it is asking about — and it
/// is what lets a test ask about a terminal **without** taking the
/// process's own descriptors away from the test harness.
#[cfg(unix)]
pub fn terminal_size_at(fd: std::os::fd::RawFd) -> Option<(u16, u16)> {
    plat::terminal_size_at(fd)
}

/// The **Windows** poll interval, in milliseconds — the schema's
/// `cli.resize_poll_ms`.
///
/// On Unix the interval is **not used** (`SIGWINCH` is immediate), but the
/// constant is here so that one call site serves both platforms. It is a
/// written-out copy of the schema's default, and the two are **checked
/// against each other** by `crates/emuterra-ptyx/tests/raw_mode.rs` — the
/// same arrangement as the scrollback's numbers in
/// `crates/emuterra-termcore/tests/scrollback_defaults.rs`.
pub const DEFAULT_RESIZE_POLL_MS: u64 = 250;

/// Watches the terminal for a **change of size**.
///
/// ## The two mechanisms
///
/// | platform | how a change is noticed |
/// |---|---|
/// | Unix | `SIGWINCH` through a **self-pipe**: the handler writes one byte and the reader wakes up |
/// | Windows | a **poll** every `poll` — Windows has no signal for this |
///
/// The self-pipe is the standard way to get out of a signal handler: only
/// async-signal-safe calls are allowed in one, and `write` is the one that is
/// always allowed. The byte is read by `changed`, which then asks the
/// terminal for its new size.
///
/// ## Why Windows polls, and what the console's resize event really is
///
/// The Windows console does have a resize event: it posts a
/// `WINDOW_BUFFER_SIZE_EVENT` input record. But a program learns about it by
/// **reading the console's input** with `ReadConsoleInput` — and reading the
/// input **consumes** it. There is no "peek at the resize" call. So a program
/// that wants the resize event must take the person's keystrokes out of the
/// queue to get it, which is exactly what a terminal emulator must not do:
/// the keystrokes belong to the session.
///
/// Therefore the Windows half **polls**, and the cost of the wrong answer is
/// a poll every `cli.resize_poll_ms` milliseconds instead of an immediate
/// wake-up.
pub struct ResizeWatch {
    inner: plat::ResizeWatch,
    last: Option<(u16, u16)>,
}

impl ResizeWatch {
    /// Starts watching, with the platform's own default interval.
    ///
    /// The default is the **Windows** poll interval; on Unix the interval is
    /// not used at all, because `SIGWINCH` is immediate. The value lives in
    /// the schema (`cli.resize_poll_ms`) and this crate's own constant is
    /// **checked against it** by
    /// `crates/emuterra-ptyx/tests/raw_mode.rs` — a written-out copy of a
    /// default is the thing that rots.
    pub fn new() -> io::Result<ResizeWatch> {
        ResizeWatch::with_poll(Duration::from_millis(DEFAULT_RESIZE_POLL_MS))
    }

    /// Starts watching, with an explicit interval.
    ///
    /// The interval is the **Windows** poll interval; on Unix it is ignored
    /// (the signal is immediate), and it is kept so that one call serves both
    /// platforms.
    pub fn with_poll(poll: Duration) -> io::Result<ResizeWatch> {
        let inner = plat::ResizeWatch::new(poll)?;
        let last = terminal_size();
        Ok(ResizeWatch { inner, last })
    }

    /// The size as it was last seen.
    pub fn size(&self) -> Option<(u16, u16)> {
        self.last
    }

    /// The new size, when it has changed since the last call.
    ///
    /// `None` means **no change** — not "unknown": a watch that could not
    /// read the size answers `None` as well, because the caller's question
    /// is "did the size change?", and "no" is the answer that keeps the
    /// caller from sending a resize it does not have to send.
    pub fn changed(&mut self) -> Option<(u16, u16)> {
        if !self.inner.woken() {
            return None;
        }
        match terminal_size() {
            Some(size) if Some(size) != self.last => {
                self.last = Some(size);
                Some(size)
            }
            _ => None,
        }
    }
}
