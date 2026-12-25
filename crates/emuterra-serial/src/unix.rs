//! The **Unix half** of the serial port — `termios` over `libc`.
//!
//! The port is opened the way a terminal program opens one: `O_RDWR |
//! O_NOCTTY | O_NONBLOCK`, an **exclusive** `TIOCEXCL` (so a second open of
//! the same device is refused by the kernel and not by a lock file of ours),
//! and the line settings applied to the device's own `termios`.
//!
//! # The three rules of this module
//!
//! 1. **A speed the platform cannot name is refused with the value.**
//!    The supported speeds are the ones with a `B*` constant on this
//!    platform, and a speed that is not among them — 12345 baud — is
//!    refused with **12345** in the message. A port that quietly rounds a
//!    speed to the nearest one it knows is a port that does not do what it
//!    says.
//! 2. **The settings are read back from the device**, not remembered: the
//!    `termios` the kernel holds is the answer, and a program on the other
//!    end may have changed it.
//! 3. **Every `unsafe` block carries a `// SAFETY:` line** that says why it
//!    is sound.
//!
//! # The speed, and the two spellings of it
//!
//! A `speed_t` is spelled **two** ways in the wild, and the difference is
//! not cosmetic:
//!
//! * the **kernel's index** — a small number that means "the speed in the
//!   kernel's baud table" (`13` means 9600 on Linux) — which is what the
//!   `B*` constants of `libc` hold on Linux;
//! * the **baud number itself** — `9600` — which is what the BSDs and
//!   recent glibc use.
//!
//! The crate therefore offers **both** spellings and lets the **read-back**
//! decide which one this platform answers with, so the crate is right on
//! either. The `B*` constants it uses are the platform's own — never a
//! number of its own.

#![allow(unsafe_code)]

use std::ffi::CString;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use crate::port::{PortError, SerialPort};
use crate::settings::{FlowControl, LineSettings, Parity};

/// A **serial port** on a Unix machine.
///
/// The port owns the file descriptor and closes it when it is dropped.
pub struct UnixPort {
    /// The device's descriptor — the port itself.
    fd: OwnedFd,
    /// The path the port was opened by: `/dev/ttyUSB0`.
    path: String,
    /// The settings the port was last configured with.
    ///
    /// The **device** is the authority (see [`UnixPort::device_settings`]);
    /// this is what the caller asked for.
    settings: LineSettings,
}

impl UnixPort {
    /// **Opens a port** and applies the line settings to it.
    ///
    /// The path is the device's own path (`/dev/ttyUSB0`); the settings are
    /// the line the person asked for. A speed the platform cannot name is
    /// refused **before** the device is touched — the port is not opened,
    /// so nothing is left half-configured.
    ///
    /// # Errors
    ///
    /// * [`PortError::UnsupportedSpeed`] — the speed has no `B*` constant on
    ///   this platform; the **value** is in the error.
    /// * [`PortError::Open`] — the device could not be opened, or the
    ///   exclusivity could not be taken; the system's own reason is in the
    ///   error.
    /// * [`PortError::Configure`] — the device was opened but the line could
    ///   not be applied.
    pub fn open(path: &str, settings: &LineSettings) -> Result<UnixPort, PortError> {
        // The speed is checked **first**: a refused speed must not leave a
        // device open behind it.
        let code = speed_code(settings.baud).ok_or(PortError::UnsupportedSpeed {
            baud: settings.baud,
        })?;

        let c_path = CString::new(path).map_err(|_| PortError::Open {
            name: path.to_string(),
            reason: "the path holds a zero byte".to_string(),
        })?;

        // SAFETY: `c_path` is a valid NUL-terminated C string that outlives
        // the call, and the flags are the ordinary ones for a character
        // device: no controlling terminal, no blocking, and the descriptor
        // is not inherited by a child.
        let raw = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            return Err(PortError::Open {
                name: path.to_string(),
                reason: last_error(),
            });
        }
        // SAFETY: `raw` is a fresh descriptor from `open(2)`, and `OwnedFd`
        // takes the ownership of it and closes it on drop.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };

        // The **exclusive** open: the kernel refuses a second open of the
        // same device from here on. Two programs sharing one serial line is
        // never what a person means.
        if set_exclusive(fd.as_raw_fd()) < 0 {
            return Err(PortError::Open {
                name: path.to_string(),
                reason: last_error(),
            });
        }

        let mut port = UnixPort {
            fd,
            path: path.to_string(),
            settings: *settings,
        };
        port.apply(settings, code)?;
        Ok(port)
    }

    /// **The line the device is actually in.**
    ///
    /// This is read back from the device's own `termios` — the device is
    /// the authority, and a program on the other end may have changed it
    /// since the port was opened.
    pub fn device_settings(&self) -> LineSettings {
        let tio = self.termios();
        LineSettings {
            baud: speed_of(&tio).unwrap_or(self.settings.baud),
            parity: parity_of(&tio),
            data_bits: data_bits_of(&tio),
            stop_bits: stop_bits_of(&tio),
            flow: flow_of(&tio),
        }
    }

    /// The device's `termios`, as the kernel holds it.
    fn termios(&self) -> libc::termios {
        let mut tio = unsafe { std::mem::zeroed() };
        // SAFETY: `tio` is a zeroed `termios` of the right size and the
        // descriptor is open; `tcgetattr` fills the structure in.
        let rc = unsafe { libc::tcgetattr(self.fd.as_raw_fd(), &mut tio) };
        if rc < 0 {
            return tio;
        }
        tio
    }

    /// Applies the line settings to the device.
    fn apply(&mut self, settings: &LineSettings, code: libc::speed_t) -> Result<(), PortError> {
        let mut tio = self.termios();

        // Raw mode: no echo, no canonical line editing, no signal
        // generation, no output translation. A serial line carries bytes,
        // not lines.
        tio.c_iflag &= !(libc::IGNBRK
            | libc::BRKINT
            | libc::PARMRK
            | libc::ISTRIP
            | libc::INLCR
            | libc::IGNCR
            | libc::ICRNL
            | libc::IXON);
        tio.c_oflag &= !libc::OPOST;
        tio.c_lflag &= !(libc::ECHO | libc::ECHONL | libc::ICANON | libc::ISIG | libc::IEXTEN);

        // The data bits, the parity and the stop bits.
        tio.c_cflag &= !(libc::CSIZE | libc::PARENB | libc::PARODD);
        tio.c_cflag |= match settings.data_bits {
            5 => libc::CS5,
            6 => libc::CS6,
            7 => libc::CS7,
            _ => libc::CS8,
        };
        tio.c_cflag |= libc::CREAD | libc::CLOCAL;
        match settings.parity {
            Parity::None => {}
            Parity::Even => {
                tio.c_cflag |= libc::PARENB;
            }
            Parity::Odd => {
                tio.c_cflag |= libc::PARENB | libc::PARODD;
            }
        }
        if settings.stop_bits >= 2 {
            tio.c_cflag |= libc::CSTOPB;
        } else {
            tio.c_cflag &= !libc::CSTOPB;
        }

        // The handshake.
        match settings.flow {
            FlowControl::None => {
                tio.c_cflag &= !crtscts();
                tio.c_iflag &= !(libc::IXON | libc::IXOFF);
            }
            FlowControl::RtsCts => {
                tio.c_cflag |= crtscts();
                tio.c_iflag &= !(libc::IXON | libc::IXOFF);
            }
            FlowControl::XonXoff => {
                tio.c_cflag &= !crtscts();
                tio.c_iflag |= libc::IXON | libc::IXOFF;
            }
        }

        // The speed. Both spellings are offered and the read-back decides.
        if !set_speed(&mut tio, settings.baud, code) {
            return Err(PortError::UnsupportedSpeed {
                baud: settings.baud,
            });
        }

        // A read returns as soon as a byte is there, and a write never
        // waits for the buffer to drain.
        tio.c_cc[libc::VMIN] = 1;
        tio.c_cc[libc::VTIME] = 0;

        // SAFETY: `tio` is a `termios` this module built, and the
        // descriptor is open; `TCSANOW` applies it at once.
        let rc = unsafe { libc::tcsetattr(self.fd.as_raw_fd(), libc::TCSANOW, &tio) };
        if rc < 0 {
            return Err(PortError::Configure {
                what: format!("the line settings of {}", self.path),
                reason: last_error(),
            });
        }
        self.settings = *settings;
        Ok(())
    }
}

impl SerialPort for UnixPort {
    /// The line the device is in — read back from the device.
    fn settings(&self) -> LineSettings {
        self.device_settings()
    }

    /// The path the port was opened by.
    fn name(&self) -> &str {
        &self.path
    }

    /// Re-applies the line settings to the open port.
    ///
    /// A speed the platform cannot name is refused **with the value**, and
    /// the port keeps the line it had.
    fn set_settings(&mut self, settings: &LineSettings) -> Result<(), PortError> {
        let code = speed_code(settings.baud).ok_or(PortError::UnsupportedSpeed {
            baud: settings.baud,
        })?;
        self.apply(settings, code)
    }

    /// **Reads what is there now** — the descriptor was opened with
    /// `O_NONBLOCK`, so the read itself never waits; the wait is the
    /// [`UnixPort::read`]'s `poll`, and this one has none.
    ///
    /// ## The device that went away
    ///
    /// "Nothing right now" is `Ok(0)`: a serial line has no end, so a `0`
    /// is not the other end saying goodbye.
    ///
    /// **Except** when the device really is gone, and the two are told apart
    /// by the **kernel** and not by us:
    ///
    /// * a read that answers **no bytes** is the **end of the stream** — the
    ///   master of a pty pair, or the far end of a line, is closed — and it
    ///   is an **error** here, because a person has to be told;
    /// * a read that answers `EAGAIN` is "nothing right now" — and the
    ///   kernel may not have noticed the hangup yet, so the port is asked
    ///   about it (`POLLHUP`) before it is believed to be quiet.
    ///
    /// Without this the session could only learn that its device was gone
    /// from a **write**, and a device that died while nobody typed was shown
    /// as connected for as long as the person did not type (QA5C).
    fn try_read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            // SAFETY: `buf` is a valid buffer of the length it is given, and
            // the descriptor is open.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                if n == 0 {
                    // **No bytes** is the end of the stream: the other end is
                    // gone. A serial line has no end of its own, so this is
                    // the device hanging up.
                    return Err(hung_up_error());
                }
                return Ok(n as usize);
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            if err.kind() == std::io::ErrorKind::WouldBlock {
                // The kernel has not noticed the hangup yet — the master of a
                // pty pair closed a moment ago — so the port is asked about
                // it before it is believed to be quiet.
                if hung_up(self.fd.as_raw_fd())? {
                    return Err(hung_up_error());
                }
                return Ok(0);
            }
            return Err(err);
        }
    }
}

/// The error a **hung up** device answers with.
///
/// `BrokenPipe` and not a new kind: the device is gone, and a broken pipe is
/// the word for "the other end is not there any more".
fn hung_up_error() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::BrokenPipe,
        "the device hung up: it is not there any more",
    )
}

/// **Whether the device hung up** — the kernel's own answer.
///
/// The `poll` does not wait: the timeout is zero, so this is a question and
/// not a wait. `POLLHUP` is the hangup and `POLLNVAL` is a descriptor that is
/// not open any more; `POLLERR` is **not** one of them — a serial line
/// reports it for a parity or framing error, and the device is still there.
fn hung_up(fd: RawFd) -> std::io::Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` is a live `pollfd` for the open descriptor, and the call
    // writes only into it.
    let rc = unsafe { libc::poll(&mut pfd, 1, 0) };
    if rc < 0 {
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::Interrupted {
            return Ok(false);
        }
        return Err(err);
    }
    Ok(pfd.revents & (libc::POLLHUP | libc::POLLNVAL) != 0)
}

impl Read for UnixPort {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        wait_for(self.fd.as_raw_fd(), libc::POLLIN)?;
        loop {
            // SAFETY: `buf` is a valid buffer of the length the call is
            // given, and the descriptor is open.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                return Ok(n as usize);
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
    }
}

impl Write for UnixPort {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        wait_for(self.fd.as_raw_fd(), libc::POLLOUT)?;
        loop {
            // SAFETY: `buf` is a valid buffer of the length the call is
            // given, and the descriptor is open.
            let n = unsafe { libc::write(self.fd.as_raw_fd(), buf.as_ptr().cast(), buf.len()) };
            if n >= 0 {
                return Ok(n as usize);
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::fmt::Debug for UnixPort {
    /// The path and the line — the two facts a person needs about a port.
    ///
    /// The descriptor is **not** printed: a number in a log says nothing
    /// about which device this was.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnixPort")
            .field("path", &self.path)
            .field("settings", &self.settings)
            .finish()
    }
}

impl AsRawFd for UnixPort {
    fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }
}

/// Waits until the descriptor is ready for the given events.
///
/// The descriptor is non-blocking, so the wait is what makes a read a read
/// and not a busy loop.
fn wait_for(fd: RawFd, events: libc::c_short) -> std::io::Result<()> {
    let mut pfd = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    loop {
        // SAFETY: `pfd` is a single `pollfd` and `fd` is open; `poll`
        // fills in `revents` and returns the number of ready descriptors.
        let rc = unsafe { libc::poll(&mut pfd, 1, -1) };
        if rc >= 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        return Err(err);
    }
}

/// The `CRTSCTS` flag — the hardware handshake.
///
/// `libc` names it on Linux, on the BSDs and on Darwin; the platforms whose
/// `libc` does not name it get the value written out, with the source
/// named.
#[cfg(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
fn crtscts() -> libc::tcflag_t {
    libc::CRTSCTS
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
)))]
fn crtscts() -> libc::tcflag_t {
    // The hardware handshake bit of `c_cflag` on the platforms whose `libc`
    // has no constant for it. The value is the one the BSDs and Linux use.
    0x0000_8000
}

/// Makes the device **exclusive**: the kernel refuses a second open of it.
///
/// The request number is the platform's own `TIOCEXCL`; Darwin has it in
/// `<sys/ttycom.h>` but not in `libc`, so the number is written out there.
fn set_exclusive(fd: RawFd) -> libc::c_int {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: `fd` is an open descriptor and `TIOCEXCL` takes no
        // argument; the request number is the platform's own constant and
        // has the type the platform's `ioctl` expects.
        unsafe { libc::ioctl(fd, libc::TIOCEXCL) }
    }
    #[cfg(any(
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    ))]
    {
        // SAFETY: as above — `TIOCEXCL` is the BSD's own constant and takes
        // no argument.
        unsafe { libc::ioctl(fd, libc::TIOCEXCL) }
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        // Darwin's `TIOCEXCL` is `_IO('t', 13)` — `IOC_VOID` with the group
        // `'t'` and the number 13 — which is `0x2000740d`. The value is
        // from Darwin's `<sys/ttycom.h>`; `libc` has no constant for it.
        const TIOC_EXCL: libc::c_ulong = 0x2000_740d;
        // SAFETY: `fd` is an open descriptor and the request takes no
        // argument.
        unsafe { libc::ioctl(fd, TIOC_EXCL) }
    }
}

/// The **speeds** this platform has a `B*` constant for.
///
/// The list is the platform's own: the POSIX rates every Unix has, and
/// Linux's own higher rates. A speed that is not in the list has no
/// constant here and is **refused with its value**.
const SUPPORTED_BAUDS: &[u32] = &[
    50,
    75,
    110,
    134,
    150,
    200,
    300,
    600,
    1200,
    1800,
    2400,
    4800,
    9600,
    19200,
    38400,
    57600,
    115200,
    230400,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    460800,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    500000,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    576000,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    921600,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    1000000,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    1152000,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    1500000,
    #[cfg(any(target_os = "linux", target_os = "android"))]
    2000000,
];

/// The **platform's spelling** of a speed, when this platform has one.
///
/// The table is the platform's own `B*` constants — the crate names them
/// and never writes a number of its own. A speed that is not in the table
/// has no constant here and is refused.
fn speed_code(baud: u32) -> Option<libc::speed_t> {
    Some(match baud {
        50 => libc::B50,
        75 => libc::B75,
        110 => libc::B110,
        134 => libc::B134,
        150 => libc::B150,
        200 => libc::B200,
        300 => libc::B300,
        600 => libc::B600,
        1200 => libc::B1200,
        1800 => libc::B1800,
        2400 => libc::B2400,
        4800 => libc::B4800,
        9600 => libc::B9600,
        19200 => libc::B19200,
        38400 => libc::B38400,
        57600 => libc::B57600,
        115200 => libc::B115200,
        230400 => libc::B230400,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        460800 => libc::B460800,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        500000 => libc::B500000,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        576000 => libc::B576000,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        921600 => libc::B921600,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        1000000 => libc::B1000000,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        1152000 => libc::B1152000,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        1500000 => libc::B1500000,
        #[cfg(any(target_os = "linux", target_os = "android"))]
        2000000 => libc::B2000000,
        _ => return None,
    })
}

/// The baud number a raw `speed_t` spells, in either spelling.
///
/// The platform answers with the **baud number** (the BSDs, recent glibc) or
/// with the **kernel's index** (Linux's `B*` constants), and the two are
/// told apart by the table: a number that is a baud rate is a baud rate,
/// and anything else is looked up as the platform's own constant.
fn baud_of_raw(raw: u32) -> Option<u32> {
    if SUPPORTED_BAUDS.contains(&raw) {
        return Some(raw);
    }
    for baud in SUPPORTED_BAUDS {
        if speed_code(*baud) == Some(raw as libc::speed_t) {
            return Some(*baud);
        }
    }
    None
}

/// The speed the device is in.
fn speed_of(tio: &libc::termios) -> Option<u32> {
    // SAFETY: `tio` is a valid `termios` and `cfgetospeed` only reads it.
    let raw = unsafe { libc::cfgetospeed(tio) } as u32;
    baud_of_raw(raw)
}

/// Sets the speed, in whichever spelling this platform answers with.
///
/// Both spellings are offered and the **read-back decides**: the number
/// the platform gives back is the number that means "this speed" here. A
/// candidate is accepted only when the platform hands it **back unchanged**,
/// so a platform that stores a value it does not understand is not taken
/// for a platform that understood it.
fn set_speed(tio: &mut libc::termios, baud: u32, code: libc::speed_t) -> bool {
    // The baud number itself, and the platform's own `B*` constant.
    for candidate in [baud as libc::speed_t, code] {
        // SAFETY: `tio` is a valid `termios` and the candidate is a
        // `speed_t`; `cfsetospeed` only writes the structure.
        if unsafe { libc::cfsetospeed(tio, candidate) } < 0 {
            continue;
        }
        // SAFETY: as above, for the input speed.
        if unsafe { libc::cfsetispeed(tio, candidate) } < 0 {
            continue;
        }
        // SAFETY: `tio` is a valid `termios`; `cfgetospeed` only reads it.
        let back = unsafe { libc::cfgetospeed(tio) } as u32;
        if back == candidate {
            return true;
        }
    }
    false
}

/// The parity the device is in.
fn parity_of(tio: &libc::termios) -> Parity {
    if tio.c_cflag & libc::PARENB == 0 {
        Parity::None
    } else if tio.c_cflag & libc::PARODD != 0 {
        Parity::Odd
    } else {
        Parity::Even
    }
}

/// The number of data bits the device is in.
fn data_bits_of(tio: &libc::termios) -> u8 {
    match tio.c_cflag & libc::CSIZE {
        libc::CS5 => 5,
        libc::CS6 => 6,
        libc::CS7 => 7,
        _ => 8,
    }
}

/// The number of stop bits the device is in.
fn stop_bits_of(tio: &libc::termios) -> u8 {
    if tio.c_cflag & libc::CSTOPB != 0 {
        2
    } else {
        1
    }
}

/// The handshake the device is in.
fn flow_of(tio: &libc::termios) -> FlowControl {
    if tio.c_cflag & crtscts() != 0 {
        return FlowControl::RtsCts;
    }
    if tio.c_iflag & (libc::IXON | libc::IXOFF) != 0 {
        return FlowControl::XonXoff;
    }
    FlowControl::None
}

/// The system's own reason for the last failure, verbatim.
fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}
