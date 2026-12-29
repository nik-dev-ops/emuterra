//! One transport for two very different things: a local pty and an SSH channel.
//!
//! ## Why a trait at all
//!
//! `Session` used to hold a `Box<dyn Pty>`, which is right for a local shell and
//! useless for a remote one — `emuterra-sshcore`'s channel is async and speaks in
//! `ChannelEvent`. Two ways out existed: a second session type, or a transport
//! both can be behind. The second was chosen, because everything above this line
//! (the grid, the renderer, the key handling, the window) is identical for a
//! local shell and a remote one, and a duplicate `Session` would duplicate all
//! of it.
//!
//! ## The contract, in full
//!
//! Three operations and one question:
//!
//! * [`Transport::read`] **never blocks.** `WouldBlock` means "nothing yet"; it
//!   is not an end and never an error the caller should surface. `Ok(0)` is the
//!   end.
//! * [`Transport::write`] reports what it queued.
//! * [`Transport::resize`] is the window size in cells, because both sides take
//!   cells and neither takes pixels.
//! * [`Transport::child_status`] separates "the program ended" from "the
//!   transport broke". `Ok(None)` means still running.
//!
//! ## `io::Result` is the error type, deliberately
//!
//! Both implementations are byte pipes that already speak `std::io::Error`, and
//! the distinctions that matter — `WouldBlock`, `Interrupted`, `BrokenPipe` — are
//! `io`'s. A new error enum would translate between them and lose nothing worth
//! keeping while adding a conversion at every call site.

use std::io;
use std::sync::Arc;

/// How a program's exit is reported, without either side's own type.
///
/// `ptyx::ExitStatus` and an SSH channel's disappearance are different facts; this
/// is the smallest thing both can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportExit {
    /// The exit code, when there is one. `None` for a channel that closed.
    pub code: Option<i32>,
    /// The signal that ended it, when it was a signal (Unix).
    pub signal: Option<i32>,
}

/// What the status bar says about a **serial** session.
///
/// The four facts a person needs about a device: which one it is, the line it
/// is opened with, whether it is open, and — when it is not — what the
/// program saw. The last one is the port's own reason, kept by the session
/// model, because "the device is gone" without the reason is a sentence a
/// person cannot act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialStatus {
    /// The device — the path it is opened by (`/dev/ttyUSB0`, `COM3`).
    pub port: String,
    /// The line in force, as a person reads it (`115200 8N1`).
    pub line: String,
    /// Whether the port is open.
    pub connected: bool,
    /// Why it is not, when it is not.
    pub reason: Option<String>,
    /// The bytes that are **waiting for the device**.
    ///
    /// A device that is not taking output is not a broken device: the bytes
    /// are safe and they are late, and the status strip says so.
    pub backlog: usize,
}

/// Where a session's bytes come from and go to.
pub trait Transport: Send {
    /// Take what the program has said. `WouldBlock` = nothing yet; `Ok(0)` = the
    /// end.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize>;

    /// Send bytes as a keyboard would.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize>;

    /// The window changed size, in cells.
    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()>;

    /// The terminal grid or its pixel extent changed.
    fn resize_with_pixels(
        &mut self,
        cols: u16,
        rows: u16,
        _width_px: u32,
        _height_px: u32,
    ) -> io::Result<()> {
        self.resize(cols, rows)
    }

    /// The program's exit, or `Ok(None)` while it runs.
    fn child_status(&mut self) -> io::Result<Option<TransportExit>>;

    /// The status the far program **ended with**, when it said one. A lost
    /// link says none.
    fn exit_status(&self) -> Option<u32> {
        None
    }

    /// Whether a local PTY currently has echo disabled. Remote and serial
    /// transports cannot answer this safely.
    fn echo_is_off(&self) -> Option<bool> {
        None
    }

    fn foreground_command_line(&self) -> Option<Vec<String>> {
        None
    }

    /// Why the code that **serves** this transport panicked, when it did.
    ///
    /// `None` while the transport is alive and after an ordinary end. A **fault**
    /// is not an end: the bytes stop, but the reason is a defect of this
    /// program rather than a finished program, and a person has to be told
    /// which one it was.
    ///
    /// It is a **separate question** from [`Transport::read`] on purpose. A
    /// thread that panics drops its queue's sender, and the reader sees the end
    /// of the stream — so without this the two would be the same event and a
    /// dead session would look like a finished one.
    fn fault(&mut self) -> Option<String>;

    /// Whether the bytes come from **another machine**.
    ///
    /// The rule is about a *server*, so a local `imgcat` must not be
    /// treated as a remote host — which is why this is a question about the
    /// transport and not a setting the caller passes in and can get wrong.
    fn is_remote(&self) -> bool;

    /// Whether the host draws the screen again after a resize, from a buffer
    /// that holds only the screen (the Windows console).
    fn host_repaints(&self) -> bool {
        false
    }

    /// **Opens the session's device again** — the person's *Reconnect*.
    ///
    /// ## Why it is a question of the **transport**
    ///
    /// Because the transport is what knows **which** device to open and **with
    /// which line**: a serial session's port is reopened by the session that
    /// holds it, and a window that opened the device by itself would be a
    /// second answer to "what shall be opened".
    ///
    /// The default is a **refusal**: a session with no device to reopen — a
    /// local shell, an SSH channel — cannot be reopened, and saying so is
    /// better than pretending.
    fn reconnect(&mut self) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this session has no device to open again",
        ))
    }

    /// The **serial** facts of this transport, when it is a serial one.
    ///
    /// `None` for every transport that is not a serial line — a local shell
    /// and an SSH channel have no port, no baud and no disconnection.
    ///
    /// It is a question of the **transport** and not a flag the caller sets,
    /// for the reason `is_remote` gives: a caller that could answer it wrong
    /// would put a device's status on the bar of a shell.
    fn serial_status(&self) -> Option<SerialStatus> {
        None
    }

    /// **Why the session's log stopped**, when it did.
    ///
    /// `None` for every transport that writes no log. A log that stopped
    /// without saying so is a log a person trusts when they should not, and
    /// the window says it on the strip.
    fn serial_log_error(&self) -> Option<String> {
        None
    }

    /// The **channel handle** of this transport — `None` for a local shell.
    ///
    /// ## Why the window asks for it
    ///
    /// Because the **browser** may open a second channel on the session's own
    /// connection: the sync panel needs a channel of its own (the engine moves
    /// the bytes with it), and a second **channel** is not a second
    /// authentication. The handle is shared because the channel is opened on a
    /// **worker thread**, and the event loop must never wait for a driver.
    fn sync_channels(&self) -> Option<Arc<emuterra_sshcore::sync_session::SessionChannels>> {
        None
    }

    /// What the SSH driver knows about the link — the last timed round trip and the
    /// negotiated algorithms — for the status strip.
    ///
    /// `None` for every transport that is not an SSH channel: a local shell and a
    /// serial line have no round trip to time, so the strip draws no latency for them.
    fn link_stats(&self) -> Option<Arc<emuterra_sshcore::sync_session::LinkStats>> {
        None
    }
}

/// A local shell under a pty.
///
/// ## It holds the `PtyPair` **whole**, and why that changed
///
/// It used to destructure the pair and keep `master` and `child` as separate fields,
/// because on Windows `PtyChild` owns the Job Object with `KILL_ON_JOB_CLOSE` and
/// dropping the child kills the shell — a defect that was measured, the Windows binary
/// starting `cmd.exe` and killing it in the same breath.
///
/// Destructuring is now **impossible**, because `PtyPair` has a `Drop` (it signals the
/// child's process group and reaps it) and Rust will not move fields out of a type that
/// has one. Holding the pair whole is the better shape for the same reason the original
/// comment gave: the child's lifetime is the pair's lifetime, by construction rather than
/// by remembering not to drop a field.
///
/// And it is not only the Windows case any more: without the pair's `Drop`, closing a
/// **tab** left the shell running with its pty, and every test that opened a shell leaked
/// one — which is what exhausted `/dev/pts` and made an unrelated test in another crate
/// fail with `No space left on device`.
pub struct PtyTransport {
    pair: emuterra_ptyx::PtyPair,
}

impl PtyTransport {
    /// Take over a spawned pty, master and child together.
    pub fn new(pair: emuterra_ptyx::PtyPair) -> Self {
        Self { pair }
    }
}

impl Transport for PtyTransport {
    fn host_repaints(&self) -> bool {
        // A local pty on Windows is a ConPTY.
        cfg!(windows)
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.pair.master.read(buf)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.pair.master.write(bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        self.pair.master.resize(cols, rows, None)
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        // `PtyChild::try_wait` reports `PtyError`, not `io::Error`: the "not
        // available on this platform" case is a real answer and must not be
        // flattened into an I/O fault. `io::ErrorKind::Unsupported` keeps it
        // distinguishable from a genuine failure.
        Ok(self
            .pair
            .child
            .try_wait()
            .map_err(|e| io::Error::new(io::ErrorKind::Unsupported, e.to_string()))?
            .map(|s| TransportExit {
                code: s.code,
                signal: s.signal,
            }))
    }

    fn echo_is_off(&self) -> Option<bool> {
        self.pair.master.echo_is_off()
    }

    fn foreground_command_line(&self) -> Option<Vec<String>> {
        self.pair.master.foreground_command_line()
    }

    /// The pty's own reader thread, on Windows; nothing on Unix.
    ///
    /// On Unix the master is read by the render loop, so there is no thread to
    /// panic and the answer is always `None`. On Windows the ConPTY pipe
    /// **blocks**, so the read is on a thread of its own — and that thread's
    /// panic is a fact about this program, not about the program under the
    /// pty.
    fn fault(&mut self) -> Option<String> {
        self.pair.master.fault()
    }

    /// A pty is a child on this machine. Always false, and written out rather
    /// than defaulted: a trait method with a default would let a new transport
    /// forget the question, and the wrong default here is "local" — a server's
    /// images would be drawn on a terminal whose owner had turned `remote_enabled`
    /// off.
    fn is_remote(&self) -> bool {
        false
    }
}

/// A remote shell over one SSH channel.
pub struct SshTransport {
    /// The session — the shell's own bytes.
    session: emuterra_sshcore::sync_session::SyncSession,
    /// The **channel handle** — the door a second channel is opened through.
    channels: Arc<emuterra_sshcore::sync_session::SessionChannels>,
}

impl SshTransport {
    /// Take over an opened channel (PTY and shell already requested).
    pub fn new(session: emuterra_sshcore::sync_session::SyncSession) -> Self {
        let channels = Arc::new(emuterra_sshcore::sync_session::SessionChannels::of(
            &session,
        ));
        Self { session, channels }
    }
}

impl Transport for SshTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.session.read(buf)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.session.write(bytes)
    }

    fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        // `WindowSize` takes `u32`; `u16 -> u32` is lossless, so the widening is
        // a cast and not a conversion that could quietly truncate.
        self.session
            .resize(emuterra_sshcore::WindowSize::new(cols.into(), rows.into()))
    }

    fn resize_with_pixels(
        &mut self,
        cols: u16,
        rows: u16,
        width_px: u32,
        height_px: u32,
    ) -> io::Result<()> {
        self.session.resize(
            emuterra_sshcore::WindowSize::new(cols.into(), rows.into())
                .with_pixels(width_px, height_px),
        )
    }

    /// A channel has no exit status.
    ///
    /// `Ok(None)` is the honest answer and not a stub: the remote's shell exits
    /// by closing the channel, which reaches the caller as `read` → `Ok(0)`, and
    /// inventing an exit code for it would be a second, worse source of truth.
    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    /// The driver's thread, when it **panicked**.
    ///
    /// The channel closing and the driver falling over used to be the same
    /// event — a panic drops the queue's sender, and the reader sees the end of
    /// the stream — so a session that was dead looked like a session that had
    /// finished. The driver catches its own panic and reports it here.
    fn fault(&mut self) -> Option<String> {
        self.session.fault().map(str::to_string)
    }

    fn exit_status(&self) -> Option<u32> {
        self.session.exit_status()
    }

    /// An SSH channel is another machine by definition.
    fn is_remote(&self) -> bool {
        true
    }

    /// The session behind this transport — the one a second channel may be
    /// opened on.
    fn sync_channels(&self) -> Option<Arc<emuterra_sshcore::sync_session::SessionChannels>> {
        Some(Arc::clone(&self.channels))
    }

    fn link_stats(&self) -> Option<Arc<emuterra_sshcore::sync_session::LinkStats>> {
        Some(self.session.link())
    }
}

/// How many output chunks a transport has dropped for being unable to keep up.
///
/// Only the SSH side has such a queue; a local pty blocks instead. `None` means
/// "this transport cannot drop output", which is a different answer from `0`.
pub trait DropReporting {
    fn dropped_chunks(&self) -> Option<u64>;
}

impl DropReporting for PtyTransport {
    fn dropped_chunks(&self) -> Option<u64> {
        None
    }
}

impl DropReporting for SshTransport {
    fn dropped_chunks(&self) -> Option<u64> {
        Some(self.session.dropped_chunks())
    }
}

/// A transport with **no program behind it** — the placeholder of a restored host
/// pane.
///
/// ## Why a pane needs one
///
/// A pane that is waiting to be connected still has to **exist**: it is a
/// rectangle in the tree, it has a title, and it takes part in the focus
/// cycle and in the split. The window's pane carries a [`crate::session::Session`],
/// and a session carries a transport — so a pane that is not connected needs a
/// transport that says nothing.
///
/// ## What it does
///
/// * **Reads nothing** — `WouldBlock`, the answer for "nothing yet", which is
///   what a pane with no program behind it says for ever.
/// * **Writes nothing** and says so: a key pressed in a placeholder pane must
///   not go anywhere, and the error is the honest one.
/// * **Is not remote** — the placeholder is not a host yet, and a window that
///   drew it as a host's picture would be showing a connection that is not
///   there.
pub struct NullTransport {
    /// The sentence the placeholder shows, and whether it has been said.
    said: Option<String>,
}

impl NullTransport {
    /// A placeholder that says nothing.
    pub fn new() -> NullTransport {
        NullTransport { said: None }
    }

    /// A placeholder that says `text` **once**, and then nothing for ever.
    pub fn saying(text: impl Into<String>) -> NullTransport {
        NullTransport {
            said: Some(text.into()),
        }
    }
}

impl Default for NullTransport {
    fn default() -> NullTransport {
        NullTransport::new()
    }
}

impl Transport for NullTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(text) = self.said.as_mut() else {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        };
        if text.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let bytes = text.as_bytes();
        let n = bytes.len().min(buf.len());
        buf[..n].copy_from_slice(&bytes[..n]);
        text.drain(..n);
        Ok(n)
    }

    // Writes always fail: the pane has no connection.
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "this pane is not connected",
        ))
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
