//! A panic in a session's reader closes **that** tab.
//!
//! ## What this file is for
//!
//! A window can hold several sessions, and one of them can fall over. The
//! defect this file is about is the window dying with it: a panic in the code
//! that reads a session took the **process** with it, so a single bad session
//! closed every tab in the window and the program with it.
//!
//! The rule is now: **a pane that fails is that pane's problem and nobody
//! else's.** Its tab closes, the reason goes on the status strip, and the
//! window and the other tabs carry on.
//!
//! ## The injection
//!
//! The panic is **injected**, through a transport of the test's own making —
//! and that is the point: a transport whose `read` panics *is* a session whose
//! reader fell over, and it is the only way to be that. The injection is in
//! this file, behind the ordinary `Transport` trait, so it is in no product's
//! closure and no production switch was added for it.
//!
//! ## The noise
//!
//! A caught panic still prints the default hook's message on stderr. That is
//! not a failure — the test's own assertions are below it — and it is left
//! alone on purpose: a panic hook that is silenced for the whole process is a
//! panic hook that is silenced for the whole process.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_ui::app::TerminalApp;
use emuterra_ui::transport::{Transport, TransportExit};

/// The words the injected panic carries.
///
/// A **marker** of its own, so the assertion cannot pass on a word that was
/// already there.
const PANIC_WORDS: &str = "the reader fell over";

/// A transport whose **read panics** — a session whose reader fell over.
struct PanickingReader {
    /// Whether the read has already panicked.
    ///
    /// A flag and not a bare `panic!`, because a transport that panics on
    /// **every** read would panic again on the next frame, and a test that
    /// asserted "the tab is closed" would be asserting about a window that is
    /// still panicking. One panic is the fault this file is about.
    panicked: bool,
}

impl Transport for PanickingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        if !self.panicked {
            self.panicked = true;
            panic!("{PANIC_WORDS}");
        }
        // After the panic the session is over; the window closes it and never
        // reads it again.
        Ok(0)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A transport that **works**: it says nothing and remembers what it was told.
///
/// "Nothing to say" is `WouldBlock`, which is what a shell that has not written
/// yet looks like — and it is the honest answer for a transport with nothing
/// behind it.
struct LiveReader {
    /// Every byte that was written to it.
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for LiveReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::WouldBlock, ""))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// A transport that **reports a fault** — the shape a background thread's
/// panic takes when it is caught where it happened.
struct FaultingReader {
    reason: Option<String>,
}

impl Transport for FaultingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        self.reason.clone()
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A window with no panes, ready to be given some.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

/// A session over a transport the test made.
fn a_session(transport: Box<dyn Transport>) -> emuterra_ui::session::Session {
    emuterra_ui::session::Session::from_transport(transport, 80, 24)
}

/// A panic in a session's reader closes **that** tab, and the window lives.
///
/// The claims, in the order they are checked:
///
/// 1. the pane whose reader panicked is **gone**;
/// 2. the status strip **names the panic** and its words;
/// 3. the other pane is **still there**;
/// 4. the other pane **still accepts input**;
/// 5. the window is still answering frames.
#[test]
fn a_panicking_reader_closes_its_own_tab_and_the_window_survives() {
    let written = Arc::new(Mutex::new(Vec::new()));
    let mut app = an_app();
    // The panicking pane first, so the live one is the pane the window shows
    // afterwards: a person is looking at the survivor.
    app.add_pane(
        a_session(Box::new(PanickingReader { panicked: false })),
        "Broken".to_string(),
    );
    app.add_pane(
        a_session(Box::new(LiveReader {
            written: Arc::clone(&written),
        })),
        "Live".to_string(),
    );
    assert_eq!(
        app.pane_count(),
        2,
        "the window holds both panes to begin with"
    );

    // The frame in which the reader falls over.
    app.tick();

    assert_eq!(
        app.pane_count(),
        1,
        "the pane whose reader panicked is gone, and the other one is not"
    );
    let note = app.note();
    assert!(
        note.starts_with("Session ended:"),
        "the status strip says the session ended: {note:?}"
    );
    assert!(
        note.contains("it panicked"),
        "the status strip names that it was a panic: {note:?}"
    );
    assert!(
        note.contains(PANIC_WORDS),
        "the status strip carries the panic's own words: {note:?}"
    );

    // The survivor takes input.
    app.write_to_pane(0, b"still here\r");
    assert_eq!(
        written.lock().expect("the lock").as_slice(),
        b"still here\r",
        "the pane that did not fall over still accepts input"
    );

    // And the window is still answering frames.
    app.tick();
    assert_eq!(app.pane_count(), 1, "the window is still there");
}

/// A transport that **reports** a fault ends its pane the same way.
///
/// The same path, from the other side: a background thread's panic is caught
/// where it happened and reported as a fault, and the window cannot tell — nor
/// should it — which of the two produced it.
#[test]
fn a_reported_fault_ends_its_own_pane_the_same_way() {
    let mut app = an_app();
    app.add_pane(
        a_session(Box::new(FaultingReader {
            reason: Some("it panicked: the driver fell over".to_string()),
        })),
        "Broken".to_string(),
    );
    app.add_pane(
        a_session(Box::new(LiveReader {
            written: Arc::new(Mutex::new(Vec::new())),
        })),
        "Live".to_string(),
    );

    app.tick();

    assert_eq!(app.pane_count(), 1, "the faulty pane is gone");
    let note = app.note();
    assert!(
        note.contains("Session ended:") && note.contains("the driver fell over"),
        "the status strip carries the fault the transport reported: {note:?}"
    );
}

/// A session that ends **normally** keeps its tab.
///
/// The other half of the rule, and it matters: the output on the screen is
/// still worth reading, and a tab that closes itself when the program it runs
/// finishes takes that away. A **fault** is not an ordinary end, and only a
/// fault closes a tab.
#[test]
fn a_session_that_ends_normally_keeps_its_tab() {
    let mut app = an_app();
    app.add_pane(
        a_session(Box::new(LiveReader {
            written: Arc::new(Mutex::new(Vec::new())),
        })),
        "Live".to_string(),
    );

    app.tick();

    assert_eq!(
        app.pane_count(),
        1,
        "a session that is simply quiet keeps its tab"
    );
    assert!(
        !app.note().contains("session ended"),
        "and nothing is said about an end that did not happen: {:?}",
        app.note()
    );
}
