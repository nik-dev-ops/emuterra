//! The **Unix port**, as tests.
//!
//! The device the tests talk to is a **pty** (`openpty`): a pair of
//! descriptors where one end is the "device" and the other is "the program
//! on the other side". It is the only character device a test can rely on
//! being there, and it exercises the same `termios` path a real serial port
//! does — the settings, the raw mode, the exclusive open and the bytes in
//! both directions.
//!
//! Every test names the claim it proves:
//!
//! * `a_pty_carries_the_bytes_both_ways` — the port **reads** what the
//!   other end writes and **writes** what the other end reads;
//! * `the_line_settings_are_read_back_from_the_device` — the settings are
//!   read back from the **device**, and the device is the authority;
//! * `an_unsupported_speed_is_refused_with_the_value` — a speed with no
//!   `B*` constant is refused **with the value**;
//! * `a_second_open_of_the_same_port_is_refused` — the port is **exclusive**.

// The test half needs `libc`'s `openpty` and its `read`/`write` — the crate
// denies `unsafe_code` everywhere else, and **this file** is where the test
// calls the platform. Every block carries a `// SAFETY:` line.
#![allow(unsafe_code)]
// The whole file is **Unix**: the port under test is the Unix port, and
// `libc` is this crate's Unix dependency. On Windows the file is empty, and
// the Windows half has its own test file.
#![cfg(unix)]

use std::ffi::CStr;
use std::io::{Read, Write};
use std::os::raw::{c_char, c_int};
use std::os::unix::io::RawFd;

use emuterra_serial::{LineSettings, Parity, SerialPort, UnixPort};

/// A pty pair: the "other end" and the **path of the device**.
///
/// The device is opened by its path (not by the descriptor `openpty` hands
/// back), because that is what a real port is opened by — and because the
/// exclusive open can only be proved on a path.
fn open_pty() -> (RawFd, String) {
    let mut master: c_int = -1;
    let mut slave: c_int = -1;
    let mut name = [0 as c_char; 256];

    // SAFETY: `master`, `slave` and `name` are valid out-parameters of
    // `openpty`, the name buffer is large enough for the path the kernel
    // writes into it, and the two termios pointers are null — the kernel
    // then supplies its own defaults.
    let rc = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            name.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(rc, 0, "openpty failed");

    // SAFETY: `openpty` wrote a NUL-terminated path into `name` on success.
    let path = unsafe { CStr::from_ptr(name.as_ptr()) }
        .to_string_lossy()
        .into_owned();

    // The slave descriptor `openpty` opened is closed: the port under test
    // opens the device **by its path**, exactly as a real port is opened,
    // and the kernel refuses a second open once the port is exclusive.
    // SAFETY: `slave` is an open descriptor from `openpty`.
    unsafe { libc::close(slave) };

    (master, path)
}

/// The line the tests ask for: 9600 baud, 8 data bits, no parity, one stop
/// bit, no handshake.
fn line() -> LineSettings {
    LineSettings {
        baud: 9600,
        parity: Parity::None,
        data_bits: 8,
        stop_bits: 1,
        flow: emuterra_serial::FlowControl::None,
    }
}

/// Reads exactly `count` bytes from a raw descriptor.
fn read_exact(fd: RawFd, count: usize) -> Vec<u8> {
    let mut buf = vec![0u8; count];
    let mut read = 0;
    while read < count {
        // SAFETY: `buf` is a valid buffer of the length the call is given
        // and `fd` is an open descriptor.
        let n = unsafe { libc::read(fd, buf[read..].as_mut_ptr().cast(), count - read) };
        assert!(n > 0, "read returned {n} on descriptor {fd}");
        read += n as usize;
    }
    buf
}

/// Writes the whole buffer to a raw descriptor.
fn write_all(fd: RawFd, bytes: &[u8]) {
    let mut written = 0;
    while written < bytes.len() {
        // SAFETY: `bytes` is a valid buffer of the length the call is given
        // and `fd` is an open descriptor.
        let n = unsafe { libc::write(fd, bytes[written..].as_ptr().cast(), bytes.len() - written) };
        assert!(n > 0, "write returned {n} on descriptor {fd}");
        written += n as usize;
    }
}

/// The bytes go **both ways**: what the other end writes, the port reads,
/// and what the port writes, the other end reads.
#[test]
fn a_pty_carries_the_bytes_both_ways() {
    let (master, path) = open_pty();
    let mut port = UnixPort::open(&path, &line()).expect("the pty opens");

    // The other end writes; the port reads.
    write_all(master, b"ping");
    let mut buf = [0u8; 4];
    port.read_exact(&mut buf).expect("the port reads");
    assert_eq!(&buf, b"ping", "the port read what the other end wrote");

    // The port writes; the other end reads.
    port.write_all(b"pong").expect("the port writes");
    assert_eq!(
        read_exact(master, 4),
        b"pong".to_vec(),
        "the other end read what the port wrote"
    );
}

/// The line settings are read back from the **device**, and the device is
/// the authority.
///
/// The port is opened with a line the pty keeps (the speed, the stop bits
/// and the handshake; a pty has no data bits and no parity of its own — it
/// forces eight bits and no parity, which is what the test asks for), and
/// the settings that come back are the ones the **device** holds.
#[test]
fn the_line_settings_are_read_back_from_the_device() {
    let (_master, path) = open_pty();
    let wanted = LineSettings {
        baud: 115200,
        parity: Parity::None,
        data_bits: 8,
        stop_bits: 2,
        flow: emuterra_serial::FlowControl::RtsCts,
    };
    let port = UnixPort::open(&path, &wanted).expect("the pty opens");

    let read_back = port.device_settings();
    assert_eq!(read_back.baud, 115200, "the device holds the speed");
    assert_eq!(read_back.stop_bits, 2, "the device holds the stop bits");
    assert_eq!(
        read_back.flow,
        emuterra_serial::FlowControl::RtsCts,
        "the device holds the handshake"
    );
    assert_eq!(read_back.data_bits, 8, "the device holds the data bits");
    assert_eq!(
        read_back.parity,
        Parity::None,
        "the device holds the parity"
    );

    // The **trait** answers the same thing the device holds — the settings
    // are not remembered, they are read.
    assert_eq!(port.settings(), read_back);
    assert_eq!(port.name(), path);
}

/// A speed with no `B*` constant is refused **with the value**.
///
/// 12345 baud is not a speed any platform has a constant for, and a port
/// set to 12345 baud is a port that does not do what it says — so the
/// refusal names the number.
#[test]
fn an_unsupported_speed_is_refused_with_the_value() {
    let (_master, path) = open_pty();
    let asked = LineSettings {
        baud: 12345,
        ..line()
    };
    let err = UnixPort::open(&path, &asked).expect_err("the speed is refused");
    let message = err.to_string();
    assert!(
        message.contains("12345"),
        "the refusal names the value: {message}"
    );
}

/// The port is **exclusive**: a second open of the same device is refused.
#[test]
fn a_second_open_of_the_same_port_is_refused() {
    let (_master, path) = open_pty();
    let _first = UnixPort::open(&path, &line()).expect("the first open succeeds");

    let err = UnixPort::open(&path, &line()).expect_err("the second open is refused");
    match err {
        emuterra_serial::PortError::Open { name, .. } => {
            assert_eq!(name, path, "the refusal names the device")
        }
        other => panic!("the second open is refused as an open failure: {other}"),
    }
}
