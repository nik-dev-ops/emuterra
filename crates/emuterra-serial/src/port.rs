//! The **trait** both platform halves implement, and the **error** they answer
//! with.
//!
//! The serial console is a session like any other, and a session needs a
//! stream it can read and write. The two halves of this crate —
//! [`crate::unix`] and [`crate::windows`] — are two implementations of **one**
//! trait, so the session model can be written once and tested
//! against a fake.
//!
//! # The rules of the trait
//!
//! 1. **`settings()` is the line in force**, and it is the line the port was
//!    opened with — a port is opened *with* its settings, never with a
//!    default and a later fix.
//! 2. **`set_settings()` re-applies the line**, and a speed the platform
//!    cannot express is **refused with the value** (a port set to 12345 baud
//!    is a port that does not do what it says).
//! 3. **Reading and writing are the platform's own**: a Unix port polls
//!    before it reads, a Windows port waits for the overlapped operation.

use std::io::{Read, Write};

use crate::settings::LineSettings;

/// A **serial port**: a byte stream with a line in force on it.
///
/// The trait is deliberately small — a stream and a line — because the
/// session model is what needs the rest, and a trait that
/// carries the session's state is a trait two platforms cannot share.
pub trait SerialPort: Read + Write {
    /// The **line settings in force** on this port.
    ///
    /// A port opened with [`LineSettings`] answers those settings; a port
    /// whose settings were re-applied answers the new ones.
    fn settings(&self) -> LineSettings;

    /// The **path or device name** the port was opened by.
    ///
    /// It is what a person recognises: `/dev/ttyUSB0` on Unix, `COM3` on
    /// Windows.
    fn name(&self) -> &str;

    /// **Re-applies the line settings** to the open port.
    ///
    /// A speed the platform cannot express is refused with **the value**
    /// ([`PortError::UnsupportedSpeed`]) and the port is left as it was.
    fn set_settings(&mut self, settings: &LineSettings) -> Result<(), PortError>;

    /// **Reads what is there now**, without waiting for the device.
    ///
    /// The answer is the number of bytes that were there — **`0` when there
    /// were none** — and the port is **never** left waiting: a caller that
    /// has two things to watch (the device and the person at the keyboard)
    /// cannot use a read that blocks, because the read would be the one
    /// thing that never comes back.
    ///
    /// A serial line has **no end**: the bytes stop when the device stops
    /// sending, not when the port says so, so `0` means "nothing right now"
    /// and not "the other end is gone".
    ///
    /// The **default** implementation is the blocking [`Read::read`] — the
    /// honest answer for a port that cannot say "now" — and both platform
    /// ports replace it with a read that returns at once.
    fn try_read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.read(buf)
    }
}

/// What can go wrong on a port.
///
/// The variants are the **kinds** of fault, not sentences: a program must be
/// able to tell "the device was not there" from "the line cannot be that" by
/// the variant alone, because the exit code of the shell's `emt serial`
/// comes from the kind.
#[derive(Debug)]
pub enum PortError {
    /// The device could not be opened.
    Open {
        /// The path or device name that was tried.
        name: String,
        /// The system's own reason, verbatim.
        reason: String,
    },
    /// The line settings could not be applied.
    Configure {
        /// What was being applied.
        what: String,
        /// The system's own reason, verbatim.
        reason: String,
    },
    /// The **speed** has no constant on this platform.
    ///
    /// The **value** is in the error, because a person who typed 12345 must
    /// be told 12345 and not "an invalid speed".
    UnsupportedSpeed {
        /// The speed that was asked for, in bits per second.
        baud: u32,
    },
}

impl std::fmt::Display for PortError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PortError::Open { name, reason } => {
                write!(f, "cannot open {name}: {reason}")
            }
            PortError::Configure { what, reason } => {
                write!(f, "cannot configure {what}: {reason}")
            }
            PortError::UnsupportedSpeed { baud } => {
                write!(f, "the speed {baud} baud is not one this platform can set")
            }
        }
    }
}

impl std::error::Error for PortError {}

impl From<PortError> for std::io::Error {
    fn from(err: PortError) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, err.to_string())
    }
}
