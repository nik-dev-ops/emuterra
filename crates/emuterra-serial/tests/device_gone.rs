//! A serial device that goes away, and one that is only quiet.
//!
//! ## What is being claimed
//!
//! 1. `a_device_that_went_away_is_known_within_a_second` — a device that dies
//!    under the window is **known**: the session says it is disconnected, and
//!    it says it **fast** — the person must not be left with a green dot and
//!    a dead port.
//! 2. `a_quiet_device_is_not_a_gone_device` — and the other way round: a
//!    device that is merely **quiet** is not gone, and the session does not
//!    spin on it.
//!
//! ## The fixture
//!
//! A **pty pair** of this machine's own: the master is the far end of the
//! line, the slave is the device the session opens. Nothing is dialled and no
//! device of anybody's is touched — the pair is created, used and closed
//! inside the test.
//!
//! ## Why the fixture is a pty
//!
//! Because it is the one device whose **hangup** the kernel reports the way
//! a real device's does: the master closes, the slave's read answers with the
//! end of the stream and the port's `poll` says `POLLHUP`. A pty is what
//! was used to measure the behaviour.

#![cfg(unix)]
// The **pty pair** is the only way to have a device whose hangup the kernel
// reports the way a real device's does, and making one is three `libc` calls.
// Every block below carries a `// SAFETY:` line that says why it is sound.
//
// The crate's own rule is `deny` (not `forbid`) for the same reason the
// platform half of the port allows it: the rule is about the **library**,
// and a test that has to make a device has to call the kernel.
#![allow(unsafe_code)]

use std::time::{Duration, Instant};

use emuterra_serial::unix::UnixPort;
use emuterra_serial::{LineSettings, PortError, SerialSession, SessionError, SessionSettings};

/// How long the person may wait to be told.
const A_SECOND: Duration = Duration::from_secs(1);

/// A pty pair: the master is the far end, the slave is the device.
struct Pair {
    /// The far end of the line — the thing that goes away.
    master: libc::c_int,
    /// The path the device is opened by.
    path: String,
}

impl Pair {
    /// Opens a pty pair of this machine's own.
    fn open() -> Pair {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        // SAFETY: both pointers are live and the call writes the two
        // descriptors into them.
        let rc = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 0, "the pty pair opens");
        let path = Self::path_of(slave);
        // SAFETY: `slave` is an open descriptor of this process.
        unsafe { libc::close(slave) };
        Pair { master, path }
    }

    /// **The path the device is opened by.**
    ///
    /// `/proc/self/fd` is read **first**, because the `TIOCGPTN` ioctl that
    /// `ptsname` uses is refused on some kernels (WSL2 among them) while the
    /// pty itself works — and the path is what the device is opened by. The
    /// `ptsname` call is the fallback for the systems that have no `/proc`.
    fn path_of(slave: libc::c_int) -> String {
        if let Ok(link) = std::fs::read_link(format!("/proc/self/fd/{slave}")) {
            let text = link.to_string_lossy().into_owned();
            if text.starts_with("/dev/pts/") {
                return text;
            }
        }
        // SAFETY: `slave` is an open descriptor of this process.
        let name = unsafe { libc::ptsname(slave) };
        assert!(!name.is_null(), "the pty has a name");
        // SAFETY: `name` is a NUL-terminated string the kernel owns.
        unsafe { std::ffi::CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    }

    /// **The far end goes away** — the device is unplugged.
    fn kill_the_far_end(&mut self) {
        // SAFETY: the descriptor is open and this process owns it.
        unsafe { libc::close(self.master) };
        self.master = -1;
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        if self.master >= 0 {
            // SAFETY: the descriptor is open and this process owns it.
            unsafe { libc::close(self.master) };
        }
    }
}

/// The line the tests open the device with.
fn line() -> LineSettings {
    LineSettings::from_settings(&emuterra_session::Settings::default())
}

/// The session's rules, with the **auto-reconnect off**.
///
/// Off on purpose: the test is about what the session knows, and a session
/// that reopened the port by itself would hide the very fact under test.
fn rules() -> SessionSettings {
    SessionSettings {
        auto_reconnect: false,
        ..SessionSettings::from_settings(&emuterra_session::Settings::default())
    }
}

/// A session over the device of `pair`.
fn a_session(
    pair: &Pair,
) -> SerialSession<UnixPort, impl FnMut(&str, &LineSettings) -> Result<UnixPort, PortError>> {
    let port = UnixPort::open(&pair.path, &line()).expect("the device opens");
    SerialSession::new(port, rules(), |name, _line| {
        Err(PortError::Open {
            name: name.to_string(),
            reason: "the device is not there any more".to_string(),
        })
    })
}

/// **A device that went away is known within a second.**
#[test]
fn a_device_that_went_away_is_known_within_a_second() {
    let mut pair = Pair::open();
    let mut session = a_session(&pair);
    assert!(session.is_connected(), "the device is there to begin with");

    // The far end goes away while the session holds the device.
    pair.kill_the_far_end();

    // The session must learn it — and it must learn it **fast**: a person who
    // unplugged a cable is not helped by a green dot.
    let started = Instant::now();
    let mut buf = [0u8; 64];
    let mut learned = false;
    while started.elapsed() < A_SECOND {
        match session.read(&mut buf) {
            Err(SessionError::Io(_)) | Err(SessionError::Disconnected) => {
                learned = true;
                break;
            }
            Ok(_) | Err(SessionError::Busy) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(
        learned,
        "the session did not learn that the device was gone within {:?}",
        A_SECOND
    );
    assert!(
        !session.is_connected(),
        "the session is not connected any more"
    );
    assert!(
        session.last_error().is_some(),
        "the reason is kept: a person has to be told what the program saw"
    );
}

/// **A quiet device is not a gone device.**
///
/// The other half of the claim: the fix must not turn a **silent** line into
/// a dead one — and the session must not spin on it.
#[test]
fn a_quiet_device_is_not_a_gone_device() {
    let pair = Pair::open();
    let mut session = a_session(&pair);
    let mut buf = [0u8; 64];

    // The far end is **there** and says nothing: the read is "nothing yet"
    // and the session stays connected.
    for _ in 0..10 {
        assert_eq!(
            session.read(&mut buf).expect("nothing yet"),
            0,
            "a quiet device says nothing"
        );
    }
    assert!(
        session.is_connected(),
        "a quiet device is not a gone device"
    );
    assert!(
        session.last_error().is_none(),
        "and there is no reason to give"
    );
}
