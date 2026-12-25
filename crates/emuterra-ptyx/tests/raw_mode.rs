//! **Raw mode, the terminal's size and the changes of that size** — measured on
//! a real terminal, not on a pipe.
//!
//! ## What is under test
//!
//! | Test | Claim |
//! |---|---|
//! | [`raw_mode_is_restored_on_drop_and_on_panic`] | the terminal's own settings come back **twice**: when the guard is dropped, and when a panic unwinds through it |
//! | [`a_pipe_has_no_raw_mode_and_says_so`] | a **pipe** is not a terminal: the guard refuses and says why |
//! | [`the_size_is_the_ptys_size`] | the size that is reported is the **pty's** size, in `(cols, rows)` |
//! | [`a_pipe_has_no_size`] | a pipe has no size, and the answer is `None` rather than a guess |
//! | [`a_resize_of_the_pty_is_seen_by_the_watch`] | a resize of the pty is seen by the watch, within a bounded wait |
//! | [`the_resize_poll_default_is_the_schema_s_default`] | the crate's own constant and the **schema's** `cli.resize_poll_ms` are the same number |
//!
//! ## Why a pty and not a pipe
//!
//! A pipe has no echo, no line discipline and no size, so a test over a pipe
//! can only prove the *refusal*. The claims above are about a **terminal**,
//! and the test therefore opens a **pty**, puts its slave on the standard
//! input (and on the standard output, for the size) and reads the terminal's
//! own settings back with `tcgetattr`.
//!
//! That is why this file has **its own binary** and takes the standard
//! descriptors **in turn**: the descriptors of the process are changed, and a
//! test that ran beside another one would hand that other one a terminal it
//! did not ask for.
//!
//! ## The panic, and why it is raised in a thread
//!
//! The panic hook that restores the terminal is a **process-wide** hook, so a
//! panic in **any** thread runs it. The test raises the panic in a worker
//! thread on purpose: that is the case the hook exists for — a worker that
//! fell over while the terminal was raw — and it is also the case a caller
//! cannot handle with a `Drop`.

#![cfg(unix)]

use std::ffi::CStr;
use std::os::fd::RawFd;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use emuterra_ptyx::terminal::{terminal_size, terminal_size_at, RawMode, ResizeWatch};

/// The standard descriptors are **one** resource: the tests take them in turn.
static TERMINAL: Mutex<()> = Mutex::new(());

/// The terminal's own settings, read from the standard input.
fn settings() -> libc::termios {
    let mut termios: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: `tcgetattr` writes a `termios` into the pointer it is given;
    // the pointer is a live, correctly aligned `libc::termios` on the stack.
    let rc = unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut termios) };
    assert_eq!(rc, 0, "the standard input is not a terminal");
    termios
}

/// Whether two sets of the terminal's own settings are the same.
///
/// The comparison is over the **flags and the control characters**, not over
/// the whole structure: `tcgetattr` fills every byte, but the bytes that
/// matter for a terminal's behaviour are these ones, and a comparison over
/// the whole structure would also compare padding.
fn same_settings(left: &libc::termios, right: &libc::termios) -> bool {
    left.c_iflag == right.c_iflag
        && left.c_oflag == right.c_oflag
        && left.c_lflag == right.c_lflag
        && left.c_cflag == right.c_cflag
        && left.c_cc == right.c_cc
}

/// Opens a pty and returns its master and slave.
fn open_pty() -> (RawFd, RawFd) {
    // SAFETY: `posix_openpt` has no arguments besides the flags; no pointers.
    let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    assert!(master >= 0, "posix_openpt failed");
    // SAFETY: `master` is a valid fdesc; both calls only configure it.
    assert_eq!(unsafe { libc::grantpt(master) }, 0, "grantpt failed");
    assert_eq!(unsafe { libc::unlockpt(master) }, 0, "unlockpt failed");

    // SAFETY: `ptsname` returns a pointer to a static buffer inside libc
    // that holds the slave's path. The buffer is copied out at once, in this
    // thread, and nothing else runs in between.
    #[allow(deprecated, reason = "the `_r` form does not exist on every unix")]
    let name = unsafe {
        let raw = libc::ptsname(master);
        assert!(!raw.is_null(), "ptsname returned nothing");
        CStr::from_ptr(raw).to_string_lossy().into_owned()
    };
    // SAFETY: the name is the slave's path, and the flags ask for a terminal
    // without making it the controlling one.
    let slave = unsafe {
        libc::open(
            name.as_ptr().cast::<libc::c_char>(),
            libc::O_RDWR | libc::O_NOCTTY,
        )
    };
    assert!(slave >= 0, "the slave could not be opened");
    (master, slave)
}

/// Puts the slave on a standard descriptor and returns the **saved** one, so
/// the caller can put it back.
fn make_a_terminal(which: RawFd, slave: RawFd) -> RawFd {
    // SAFETY: `dup` duplicates the descriptor into a new fdesc; the result
    // is checked and closed by the caller.
    let saved = unsafe { libc::dup(which) };
    assert!(saved >= 0, "the descriptor could not be saved");
    // SAFETY: `dup2` closes the descriptor and makes the slave the new one.
    // The slave is a live fdesc, and the saved copy is what puts the old one
    // back.
    assert_eq!(
        unsafe { libc::dup2(slave, which) },
        which,
        "the slave could not become the standard descriptor"
    );
    saved
}

/// Sets the size of a pty, in `(cols, rows)`.
fn set_size(slave: RawFd, cols: u16, rows: u16) {
    let size = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: `ioctl` reads the `winsize` it is given for `TIOCSWINSZ`, and
    // the pointer is a live, correctly aligned `libc::winsize` on the stack.
    let rc = unsafe { libc::ioctl(slave, libc::TIOCSWINSZ, &size) };
    assert_eq!(rc, 0, "the pty's size could not be set");
}

/// A pipe, and the two ends of it.
fn make_pipe() -> (RawFd, RawFd) {
    // SAFETY: `pipe` writes two file descriptors into the array it is given;
    // the array is a live, correctly aligned `[RawFd; 2]` on the stack.
    let mut ends = [0 as RawFd; 2];
    assert_eq!(
        unsafe { libc::pipe(ends.as_mut_ptr()) },
        0,
        "the pipe could not be made"
    );
    (ends[0], ends[1])
}

#[test]
fn raw_mode_is_restored_on_drop_and_on_panic() {
    let _turn = TERMINAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (master, slave) = open_pty();
    let saved_stdin = make_a_terminal(libc::STDIN_FILENO, slave);

    // The terminal's own settings, before anything is done to them.
    let before = settings();
    assert_ne!(
        before.c_lflag & libc::ECHO,
        0,
        "a pty starts with the echo on, and this one does not"
    );

    // The panic's own message is silenced: the test raises a panic on
    // purpose, and the report of it would be noise in the test's output.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));

    {
        let guard = RawMode::enter().expect("raw mode is entered");
        assert!(guard.is_active(), "the guard does not say it is on");

        let raw = settings();
        assert_eq!(
            raw.c_lflag & libc::ECHO,
            0,
            "the echo is still on in raw mode"
        );
        assert_eq!(
            raw.c_lflag & libc::ICANON,
            0,
            "the line discipline is still on in raw mode"
        );
        assert_eq!(
            raw.c_lflag & libc::ISIG,
            0,
            "Ctrl+C is still a signal in raw mode, and the program cannot have it"
        );
    }

    assert!(
        same_settings(&settings(), &before),
        "the terminal's own settings were not put back when the guard was dropped"
    );

    // The panic hook: the restore happens **while the guard is still
    // alive**, so a process that is taken down in that window still leaves a
    // terminal a person can type in.
    {
        let guard = RawMode::enter().expect("raw mode is entered");
        assert!(guard.is_active());
        let worker = std::thread::spawn(|| {
            panic!("the worker fell over");
        });
        assert!(
            worker.join().is_err(),
            "the thread did not panic, and the hook was never asked to restore"
        );
        assert!(
            same_settings(&settings(), &before),
            "the panic hook did not put the terminal's own settings back"
        );
        assert!(
            !guard.is_active(),
            "the guard still says it is on after the terminal was restored"
        );
    }

    assert!(
        same_settings(&settings(), &before),
        "the terminal's own settings were not put back at the end"
    );

    // A panic that unwinds **through** the guard: the guard's `Drop` runs
    // while the thread is panicking, and `std::panic::set_hook` panics when
    // it is called from a panicking thread — a panic in a destructor during
    // the cleanup of another panic aborts the process. A guard that aborted
    // the process here would turn every panic of a headless session into an
    // abort, and the panic hook that exists for the very same case would
    // never get to run.
    {
        let result = std::panic::catch_unwind(|| {
            let _guard = RawMode::enter().expect("raw mode is entered");
            panic!("the caller fell over");
        });
        assert!(result.is_err(), "the panic was not caught");
    }
    assert!(
        same_settings(&settings(), &before),
        "the terminal's own settings were not put back after a panic unwound \
         through the guard"
    );

    // The quiet hook is replaced by the default one again.
    std::panic::set_hook(default_hook);
    // SAFETY: the saved descriptor is a live copy of the old standard input,
    // and it is closed right after it is put back.
    unsafe {
        assert_eq!(
            libc::dup2(saved_stdin, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved_stdin);
        libc::close(slave);
        libc::close(master);
    }
}

#[test]
fn a_pipe_has_no_raw_mode_and_says_so() {
    let _turn = TERMINAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // A **pipe** on the standard input: there is no terminal, so there is
    // no raw mode. The guard refuses and says why — a program that cannot
    // put a terminal into raw mode has to say so rather than read a person's
    // typing in the clear without saying anything.
    let (read_end, write_end) = make_pipe();
    let saved_stdin = make_a_terminal(libc::STDIN_FILENO, read_end);

    let result = RawMode::enter();
    let message = match result {
        Ok(_) => panic!("a pipe was accepted as a terminal"),
        Err(error) => error.to_string(),
    };

    // SAFETY: the saved descriptor is a live copy of the old standard input.
    unsafe {
        assert_eq!(
            libc::dup2(saved_stdin, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved_stdin);
        libc::close(read_end);
        libc::close(write_end);
    }

    assert!(
        message.contains("not a terminal"),
        "the refusal does not say why: {message}"
    );
}

#[test]
fn the_size_is_the_ptys_size() {
    let _turn = TERMINAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (master, slave) = open_pty();
    set_size(slave, 100, 40);

    // The size of **this** terminal, asked by descriptor: no descriptor of
    // the process is taken away, so the test harness keeps its own output.
    assert_eq!(
        terminal_size_at(slave),
        Some((100, 40)),
        "the size is not the pty's size, or the order of the two is not (cols, rows)"
    );

    // And the same through the product's own call, which asks the standard
    // descriptors in turn — the standard **input** is the pty here.
    let saved_stdin = make_a_terminal(libc::STDIN_FILENO, slave);
    assert_eq!(
        terminal_size(),
        Some((100, 40)),
        "the size is not the pty's size, or the order of the two is not (cols, rows)"
    );

    // SAFETY: the saved descriptor is a live copy of the old standard input,
    // and it is closed right after it is put back.
    unsafe {
        assert_eq!(
            libc::dup2(saved_stdin, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved_stdin);
        libc::close(slave);
        libc::close(master);
    }
}

#[test]
fn a_pipe_has_no_size() {
    let _turn = TERMINAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // A pipe is not a terminal, and there is no size to report: the answer
    // is `None` rather than a guess.
    let (read_end, write_end) = make_pipe();
    assert_eq!(
        terminal_size_at(read_end),
        None,
        "a pipe was given a size, and there is no such thing"
    );

    // SAFETY: both ends are live descriptors of the pipe this test made, and
    // each is closed exactly once.
    unsafe {
        libc::close(read_end);
        libc::close(write_end);
    }
}

#[test]
fn a_resize_of_the_pty_is_seen_by_the_watch() {
    let _turn = TERMINAL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (master, slave) = open_pty();
    set_size(slave, 80, 24);
    let saved_stdin = make_a_terminal(libc::STDIN_FILENO, slave);

    let mut watch = ResizeWatch::new().expect("the watch is started");
    assert_eq!(
        watch.size(),
        Some((80, 24)),
        "the watch did not start with the terminal's size"
    );

    set_size(slave, 100, 40);

    // The kernel raises `SIGWINCH` for the terminal's **foreground process
    // group**; this test process is not in the pty's session, so the
    // notification is raised by hand. What is under test is the watch's
    // mechanism — the signal, the self-pipe and the re-read of the size —
    // and not the kernel's choice of a recipient.
    // SAFETY: `kill` with the process's own pid and a signal it has a
    // handler for; the return value is checked.
    let rc = unsafe { libc::kill(libc::getpid(), libc::SIGWINCH) };
    assert_eq!(rc, 0, "the signal could not be raised");

    // The wait is bounded: a watch that never sees the change would hang
    // the suite otherwise.
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = None;
    while Instant::now() < deadline {
        if let Some(size) = watch.changed() {
            seen = Some(size);
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        seen,
        Some((100, 40)),
        "the watch did not see the resize of the pty"
    );

    // SAFETY: the saved descriptor is a live copy of the old standard input,
    // and it is closed right after it is put back.
    unsafe {
        assert_eq!(
            libc::dup2(saved_stdin, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved_stdin);
        libc::close(slave);
        libc::close(master);
    }
}

#[test]
fn the_resize_poll_default_is_the_schema_s_default() {
    // The crate's own constant and the **schema's** `cli.resize_poll_ms` are
    // two written-out copies of one number, and a written-out copy is the
    // thing that rots. The schema's file is read here — the real file, not a
    // copy of it — the way
    // `crates/emuterra-termcore/tests/scrollback_defaults.rs` reads the
    // scrollback's numbers.
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../emuterra-session/src/defaults");
    let source = read_session_defaults(&path).expect("the schema's directory is read");
    let needle = "\"cli.resize_poll_ms\"";
    let start = source
        .find(needle)
        .expect("the schema has no cli.resize_poll_ms");
    let after = source[start + needle.len()..].trim_start();
    let after = after
        .strip_prefix(',')
        .expect("the key is followed by its default")
        .trim_start();
    let after = after.strip_prefix('"').expect("the default is a string");
    let end = after.find('"').expect("the default is closed");
    assert_eq!(
        &after[..end],
        "250",
        "the schema's default for cli.resize_poll_ms is not the crate's constant"
    );
    assert_eq!(
        emuterra_ptyx::terminal::DEFAULT_RESIZE_POLL_MS,
        250,
        "the crate's constant is not the schema's default"
    );
}

/// The session crate's settings table: `defaults/` is split into `mod.rs` and
/// its parts, so the source is every file of that directory, in
/// name order, read as one text.
fn read_session_defaults(dir: &std::path::Path) -> std::io::Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .collect();
    files.sort();
    let mut text = String::new();
    for f in files {
        text.push_str(&std::fs::read_to_string(f)?);
        text.push('\n');
    }
    Ok(text)
}
