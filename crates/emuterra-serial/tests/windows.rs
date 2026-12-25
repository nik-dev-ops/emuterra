//! The **Windows half**, as tests.
//!
//! The one test here needs **two `COM` ports wired to each other** — a
//! loopback pair, which is a piece of hardware a test machine either has or
//! does not. So the test runs **only** when `EMUTERRA_TEST_SERIAL_PAIR`
//! names the pair (`COM10:COM11`), and **without it the test prints why it
//! skipped**: a skipped test that says nothing is a green lie.

/// The **one** lock the tests that use the pair take.
///
/// A `COM` port is opened **exclusively** — two programs on one serial line
/// is never what a person means — so two tests that opened the pair at the
/// same time would refuse each other. The lock is what makes the pair
/// usable by more than one test.
#[cfg(windows)]
static PAIR: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// **Takes the pair's lock**, and does not mind a poisoned one.
///
/// A test that failed leaves the lock poisoned, and the next test that wants
/// the pair must still be able to have it — the failure is the failed test's
/// own news, not the next one's.
#[cfg(windows)]
fn lock_pair() -> std::sync::MutexGuard<'static, ()> {
    PAIR.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// **Reads exactly `buf.len()` bytes, waiting for them.**
///
/// The port's read is a **poll**: it answers at once with the bytes that are
/// there, or with none. The bytes the peer wrote arrive a moment later, so
/// the read is asked again until the buffer is full — the wait is bounded,
/// and a byte that never arrives is a failure the test reports.
#[cfg(windows)]
fn read_exact_within(
    port: &mut emuterra_serial::WindowsPort,
    buf: &mut [u8],
    timeout: std::time::Duration,
) -> std::io::Result<()> {
    use std::io::Read;
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + timeout;
    let mut taken = 0usize;
    while taken < buf.len() {
        let read = port.read(&mut buf[taken..])?;
        if read == 0 {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the peer did not send the bytes",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        taken += read;
    }
    Ok(())
}

/// **Opens a port, waiting for the handle to be free.**
///
/// A `COM` port is opened exclusively, and the port's writer thread holds the
/// handle until it leaves the device — so the port of the run before this one
/// is free a moment later, not at once. The wait is what makes two runs in a
/// row both work.
#[cfg(windows)]
fn open_with_retry(
    name: &str,
    line: &emuterra_serial::LineSettings,
) -> emuterra_serial::WindowsPort {
    use std::time::{Duration, Instant};

    use emuterra_serial::WindowsPort;

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match WindowsPort::open(name, line) {
            Ok(port) => return port,
            Err(err) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
                let _ = err;
            }
            Err(err) => panic!("the port {name} did not open: {err}"),
        }
    }
}

/// **Waits until the pair is free** — the ports of the last test are closed.
#[cfg(windows)]
fn wait_for_the_pair(left: &str, right: &str, line: &emuterra_serial::LineSettings) {
    use std::time::Duration;

    let first = open_with_retry(left, line);
    let second = open_with_retry(right, line);
    drop(first);
    drop(second);
    // The two ports that were just opened have writer threads of their own,
    // and a writer holds the handle until it leaves the device — a moment
    // after the port is dropped. The short wait is what makes the pair free
    // for the next test.
    std::thread::sleep(Duration::from_millis(100));
}

/// The pair the test uses, from the environment: `COM10:COM11`.
///
/// **Both separators are accepted** — `:` and `,` — because the two ways the
/// pair is written down in the tree (`COM10:COM11` in the docs and
/// `COM10,COM11` in the acceptance record) are the same pair, and a test
/// that read only one of them would skip a pair that is right there.
#[cfg(windows)]
fn pair_from_env() -> Option<(String, String)> {
    let raw = std::env::var("EMUTERRA_TEST_SERIAL_PAIR").ok()?;
    let (left, right) = raw.split_once(':').or_else(|| raw.split_once(','))?;
    let (left, right) = (left.trim(), right.trim());
    if left.is_empty() || right.is_empty() {
        return None;
    }
    Some((left.to_string(), right.to_string()))
}

/// Two `COM` ports wired to each other carry the bytes **both ways**.
#[test]
fn a_loopback_pair_carries_the_bytes_both_ways() {
    #[cfg(not(windows))]
    {
        eprintln!("skipped: the loopback pair test needs two COM ports, and this is not Windows");
    }

    #[cfg(windows)]
    {
        use std::io::Write;

        use emuterra_serial::LineSettings;

        let Some((left, right)) = pair_from_env() else {
            eprintln!(
                "skipped: set EMUTERRA_TEST_SERIAL_PAIR=COM10:COM11 (or COM10,COM11) to a \
                 pair of COM ports wired to each other, and this test will carry the bytes \
                 both ways"
            );
            return;
        };

        let line = LineSettings {
            baud: 115200,
            parity: emuterra_serial::Parity::None,
            data_bits: 8,
            stop_bits: 1,
            flow: emuterra_serial::FlowControl::None,
        };

        let _pair = lock_pair();
        let mut first = open_with_retry(&left, &line);
        let mut second = open_with_retry(&right, &line);

        // The first port writes; the second reads.
        first.write_all(b"ping").expect("the first port writes");
        // The **flush** is what the product asks for before it closes a port:
        // the bytes are handed to the port's queue, and the flush waits until
        // they are **on the device** — a byte that is only in a queue is a
        // byte the device never got.
        first
            .flush()
            .expect("the first port's bytes reach the device");
        let mut buf = [0u8; 4];
        read_exact_within(&mut second, &mut buf, std::time::Duration::from_secs(5))
            .expect("the second port reads");
        assert_eq!(&buf, b"ping", "the second port read what the first wrote");

        // The second port writes; the first reads.
        second.write_all(b"pong").expect("the second port writes");
        second
            .flush()
            .expect("the second port's bytes reach the device");
        read_exact_within(&mut first, &mut buf, std::time::Duration::from_secs(5))
            .expect("the first port reads");
        assert_eq!(&buf, b"pong", "the first port read what the second wrote");

        // The ports are closed here; the writer threads leave the device a
        // moment later, and the next test that wants the pair waits for it.
        drop(first);
        drop(second);
        wait_for_the_pair(&left, &right, &line);
    }
}

// ── The port list of a real Windows machine ──────────────────────

/// The `COM` names the operating system's own reader answers for
/// `HARDWARE\DEVICEMAP\SERIALCOMM`, in the order `reg query` prints them.
///
/// `reg.exe` is the oracle **because it is not this crate**: the product's
/// reader and a test's copy of the same `RegEnumValueW` loop would agree about
/// a wrong answer, and the answer this test is about is exactly that loop's.
#[cfg(windows)]
fn serialcomm_from_the_system() -> Vec<String> {
    let query = |key: &str| {
        std::process::Command::new("reg")
            .args(["query", key])
            .output()
            .expect("reg.exe is part of Windows")
    };
    // The parent is read first, and for one reason: to tell a machine with
    // **no** serial ports apart from a `reg.exe` that did not run at all. The
    // failure text is the operating system's own and is localized, so it is
    // never the thing the test keys on.
    assert!(
        query(r"HKLM\HARDWARE\DEVICEMAP").status.success(),
        "`reg query` cannot read the machine's own device map"
    );
    let out = query(r"HKLM\HARDWARE\DEVICEMAP\SERIALCOMM");
    // A machine with no serial ports has no such key. That is an empty list,
    // not a failure.
    if !out.status.success() {
        return Vec::new();
    }
    let mut names = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        // `    \Device\BthModem1    REG_SZ    COM4` — the port's name is the
        // **data**, and the device it belongs to is the value's name.
        let mut parts = line.split_whitespace();
        let (Some(device), Some(kind), Some(port)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if kind == "REG_SZ" && port.starts_with("COM") && device.starts_with("\\Device\\") {
            names.push(port.to_string());
        }
    }
    names.sort();
    names
}

/// **The port list is the machine's own list**.
///
/// `emt serial ls`, the *Serial* section's port rows and the profile
/// dialog's picker all come from `registry_ports`, which reads
/// `HARDWARE\DEVICEMAP\SERIALCOMM`. The key holds one value per port, and
/// Windows spells it the other way round from what the first reader assumed:
/// the value's **name** is the device (`\Device\BthModem1`) and its **data**
/// is the port (`COM4`).
///
/// The test therefore asks one question and it asks it of the operating
/// system: does the list the product gives a person name exactly the ports
/// this machine names? On a machine with no serial ports at all the two empty
/// lists agree, and the test says which case it measured.
#[test]
fn the_port_list_is_the_ports_this_machine_names() {
    #[cfg(not(windows))]
    {
        eprintln!("skipped: the registry's SERIALCOMM key is a Windows thing");
    }

    #[cfg(windows)]
    {
        let expected = serialcomm_from_the_system();
        let ports = emuterra_serial::windows::registry_ports();
        let got: Vec<String> = ports.iter().map(|port| port.name.clone()).collect();
        assert_eq!(
            got, expected,
            "the product's port list and the system's own list of \
             HKLM\\HARDWARE\\DEVICEMAP\\SERIALCOMM are one list"
        );
        // The **path** is what the port is opened by, and the rule is the
        // device prefix: `\\.\COM3`, always, so that `COM10` is a device name
        // and not a file in the working directory.
        for port in &ports {
            assert_eq!(
                port.path,
                format!(r"\\.\{}", port.name),
                "the port is opened by its device path, not by its name"
            );
        }
        eprintln!(
            "the machine names {} serial port(s): {:?}",
            ports.len(),
            got
        );
    }
}

/// **A write to a device that does not read must not hold the caller.**
///
/// The finding is the Windows one: the port's write timeout was zero — which
/// the `COMMTIMEOUTS` contract says is *no timeout at all* — so a device that
/// stopped taking output held the **window's frame loop** for as long as it
/// liked, and the window froze: no redraw, no tab switch, no disconnect.
///
/// The proof is the **pair**: the port writes a megabyte, the peer never
/// reads it, and the write must **come back**. Before the fix the call did
/// not come back at all — the thread that asked was the thread that waited.
#[test]
fn a_write_to_a_device_that_does_not_read_does_not_hold_the_caller() {
    #[cfg(not(windows))]
    {
        eprintln!("skipped: the loopback pair test needs two COM ports, and this is not Windows");
    }

    #[cfg(windows)]
    {
        use std::io::Write;
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        use emuterra_serial::LineSettings;

        let Some((left, right)) = pair_from_env() else {
            eprintln!(
                "skipped: set EMUTERRA_TEST_SERIAL_PAIR=COM10:COM11 (or COM10,COM11) to a \
                 pair of COM ports wired to each other, and this test will hold the \
                 write to a device that does not read"
            );
            return;
        };

        let line = LineSettings {
            baud: 115_200,
            parity: emuterra_serial::Parity::None,
            data_bits: 8,
            stop_bits: 1,
            flow: emuterra_serial::FlowControl::None,
        };

        // The peer is opened and **never read from**: it is the device that
        // stopped taking output.
        let _pair = lock_pair();
        let peer = open_with_retry(&right, &line);
        let mut port = open_with_retry(&left, &line);

        let payload = vec![b'x'; 1024 * 1024];
        let (tx, rx) = mpsc::channel();
        let writer = std::thread::spawn(move || {
            let result = port.write_all(&payload);
            let _ = tx.send(result);
        });

        let start = Instant::now();
        let returned = rx.recv_timeout(Duration::from_secs(5));
        let elapsed = start.elapsed();

        assert!(
            returned.is_ok(),
            "the write to a device that does not read held the caller for more than \
             five seconds — the window's frame loop would have been held with it"
        );
        assert!(
            elapsed < Duration::from_secs(5),
            "the write took {elapsed:?} — the caller was held by the device"
        );
        // The bytes may be **refused** (the device is not taking output) —
        // what must not happen is the caller waiting for the device.
        if let Ok(Err(err)) = returned {
            assert!(
                err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::Other,
                "the write failed for a reason a person cannot act on: {err}"
            );
        }

        // The port is closed while the worker may still be inside the
        // device: the worker holds the handle, so the device is not closed
        // under it.
        drop(writer);

        // The worker leaves when its write ends, and the port's own write
        // timeout bounds that wait — so the handle comes back, and the next
        // test that wants the pair can have it.
        drop(peer);
        wait_for_the_pair(&left, &right, &line);
    }
}
