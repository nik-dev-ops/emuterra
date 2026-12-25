//! **The terminal's echo, off while a secret is read** — measured on a real
//! terminal, not on a pipe.
//!
//! ## What is under test
//!
//! | Test | Claim |
//! |---|---|
//! | [`the_echo_is_off_while_the_guard_is_alive_and_on_again_after_it`] | the guard turns the echo **off** on a real terminal, and puts it back when it is dropped |
//! | [`a_pipe_has_no_echo_to_turn_off_and_the_guard_says_so`] | a **pipe** is not a terminal: the guard reports that it changed nothing rather than pretending |
//!
//! ## Why a pty and not a pipe
//!
//! A pipe has no echo at all, so a test over a pipe can only prove the
//! *refusal* — it can never show that the echo was turned off, which is the
//! whole point of the guard. The test therefore opens a **pty**, puts its
//! slave on the standard input (`dup2` onto file descriptor 0) and reads the
//! terminal's own settings back with `tcgetattr`.
//!
//! That is why this file has **its own binary** and takes the standard input
//! **in turn**: the standard input of the process is changed, and a test that
//! ran beside another one would hand that other one a terminal it did not ask
//! for.

#![cfg(unix)]

use std::ffi::CStr;
use std::os::fd::RawFd;
use std::sync::Mutex;

/// The standard input is **one** resource: the two tests take it in turn.
static STDIN: Mutex<()> = Mutex::new(());

/// The terminal's own settings, read from the standard input.
fn settings() -> libc::termios {
    let mut termios: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: `tcgetattr` writes a `termios` into the pointer it is given;
    // the pointer is a live, correctly aligned `libc::termios` on the stack.
    let rc = unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut termios) };
    assert_eq!(rc, 0, "the standard input is not a terminal");
    termios
}

/// Whether the echo bit is set in the terminal's own settings.
fn echo_is_on() -> bool {
    settings().c_lflag & libc::ECHO != 0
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

/// Puts the slave on the standard input and returns the **saved** standard
/// input, so the caller can put it back.
fn make_stdin_a_terminal(slave: RawFd) -> RawFd {
    // SAFETY: `dup` duplicates the standard input into a new fdesc; the
    // result is checked and closed by the caller.
    let saved = unsafe { libc::dup(libc::STDIN_FILENO) };
    assert!(saved >= 0, "the standard input could not be saved");
    // SAFETY: `dup2` closes the standard input and makes the slave the new
    // one. The slave is a live fdesc, and the saved copy is what puts the
    // old standard input back.
    assert_eq!(
        unsafe { libc::dup2(slave, libc::STDIN_FILENO) },
        libc::STDIN_FILENO,
        "the slave could not become the standard input"
    );
    saved
}

#[test]
fn the_echo_is_off_while_the_guard_is_alive_and_on_again_after_it() {
    let _turn = STDIN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let (master, slave) = open_pty();
    let saved = make_stdin_a_terminal(slave);

    assert!(echo_is_on(), "a pty starts with the echo on");

    let guard = emuterra_ptyx::terminal::EchoOff::new().expect("the echo is turned off");
    assert!(guard.changed(), "the guard says it turned the echo off");
    assert!(
        !echo_is_on(),
        "the terminal's own settings still have the echo on"
    );

    drop(guard);
    assert!(
        echo_is_on(),
        "the echo was not put back: a terminal with no echo is a terminal nobody \
         can type in"
    );

    // SAFETY: the saved descriptor is a live copy of the old standard input,
    // and it is closed right after it is put back.
    unsafe {
        assert_eq!(
            libc::dup2(saved, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved);
        libc::close(slave);
        libc::close(master);
    }
}

#[test]
fn a_pipe_has_no_echo_to_turn_off_and_the_guard_says_so() {
    let _turn = STDIN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // A **pipe** on the standard input: there is no echo to turn off, so the
    // guard fails and says so instead of pretending — a program that cannot
    // turn the echo off has to say so rather than read a secret in the clear
    // without saying anything.
    // SAFETY: `pipe` writes two file descriptors into the array it is given;
    // the array is a live, correctly aligned `[RawFd; 2]` on the stack.
    let mut ends = [0 as RawFd; 2];
    assert_eq!(
        unsafe { libc::pipe(ends.as_mut_ptr()) },
        0,
        "the pipe could not be made"
    );
    let (read_end, write_end) = (ends[0], ends[1]);
    // SAFETY: the standard input is saved and put back at the end of the
    // test; the read end is a live fdesc.
    let saved = unsafe { libc::dup(libc::STDIN_FILENO) };
    assert!(saved >= 0, "the standard input could not be saved");
    // SAFETY: `dup2` makes the pipe's read end the standard input; the saved
    // copy puts the old one back.
    assert_eq!(
        unsafe { libc::dup2(read_end, libc::STDIN_FILENO) },
        libc::STDIN_FILENO,
        "the pipe could not become the standard input"
    );

    let result = emuterra_ptyx::terminal::EchoOff::new();

    // SAFETY: the saved descriptor is a live copy of the old standard input.
    unsafe {
        assert_eq!(
            libc::dup2(saved, libc::STDIN_FILENO),
            libc::STDIN_FILENO,
            "the standard input could not be put back"
        );
        libc::close(saved);
        libc::close(read_end);
        libc::close(write_end);
    }

    match result {
        Ok(guard) => assert!(
            !guard.changed(),
            "a pipe has no echo to turn off, and the guard said it did"
        ),
        Err(error) => {
            // The honest answer: the call fails and the caller is left alone.
            assert!(
                error.raw_os_error().is_some(),
                "the failure has to name the operating system: {error}"
            );
        }
    }
}
