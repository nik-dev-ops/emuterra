//! A live session: a shell under a pty, its output parsed into a grid, and the
//! grid drawn by the GPU renderer.
//!
//! ## Why this type exists
//!
//! The three halves of a terminal — a process to run (ptyx), a VT parser and
//! grid (termcore), a renderer (termgpu) — each existed and each was tested,
//! and **nothing connected them**. This is the type that connects them, and it
//! is the milestone's name made literal: "ink on the screen" needs a source of
//! ink.
//!
//! ## It is synchronous on purpose
//!
//! [`Session::pump`] reads whatever the pty has right now, parses it, and
//! returns. The blocking, the child-exit and the windowing are all somebody
//! else's problem on purpose, and each of them is testable on its own.
//!
//! ## A child that exits is not an error
//!
//! `pump` returns `0` at EOF. A shell that ran `exit` has finished its job;
//! treating that as an error is how a terminal turns "the program ended" into
//! "the app crashed".

use emuterra_termcore::Terminal;
use emuterra_termgpu::pipeline::{RenderStats, Renderer};

use std::fmt;
use std::io;

/// The read buffer, reused so a frame does not allocate.
const READ_BUF: usize = 16 * 1024;

/// Everything that can stop a session.
#[derive(Debug)]
pub enum SessionError {
    /// The pty refused to start, or a read/write failed.
    Pty(emuterra_ptyx::PtyError),
    /// An I/O error on the pty master (read, write or resize).
    Io(std::io::Error),
    /// A frame could not be drawn.
    Render(wgpu::CreateSurfaceError),
    /// The code that **serves** this session panicked.
    ///
    /// A **fault** and not an end: the program under the shell may be perfectly
    /// alive, and what died is the code that was reading it. The window closes
    /// the tab and says so, because a pane whose reader is gone looks exactly
    /// like a pane that is waiting for a keypress.
    Fault(String),
}

impl fmt::Display for SessionError {
    // Prints a plain-English description of the session failure.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Pty(e) => write!(f, "the pty failed: {e}"),
            SessionError::Io(e) => write!(f, "pty I/O failed: {e}"),
            SessionError::Render(e) => write!(f, "a frame could not be rendered: {e}"),
            SessionError::Fault(reason) => write!(f, "{reason}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<emuterra_ptyx::PtyError> for SessionError {
    fn from(e: emuterra_ptyx::PtyError) -> Self {
        SessionError::Pty(e)
    }
}

impl From<std::io::Error> for SessionError {
    fn from(e: std::io::Error) -> Self {
        SessionError::Io(e)
    }
}

/// What one [`Session::pump`] found.
///
/// This is an **enum, not a number**, and that is the whole point. An earlier
/// version returned `0` for both "the shell has not written anything yet" and
/// "the shell has exited", and then set the end-of-file flag on `0`. A
/// non-blocking master returns `WouldBlock` on the *first* poll — before the
/// shell has produced a single byte — so every session marked itself dead
/// before reading anything and the grid stayed empty, while the pty, the
/// shell and the parser were all perfectly fine. Three outcomes that mean
/// different things get three spellings.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pumped {
    /// Bytes were read; they are waiting to be parsed.
    Data(usize),
    /// The shell has not written anything yet. Not an error, not an end.
    Idle,
    /// The child closed the slave side.
    Eof(String),
}

/// How many reads one frame's pump may make (see [`Session::pump`]).
const PUMP_READS_PER_FRAME: usize = 256;
/// How many bytes one frame's pump may parse before it leaves the rest for the
/// next frame — a flood must not hold the window's frame.
const PUMP_BYTES_PER_FRAME: usize = 1 << 20;

/// A shell under a pty, parsed into a grid.
///
/// The renderer is **not** held here. It used to be, and that was wrong: a
/// `wgpu::TextureView` belongs to the device that created it, so a session that
/// owned its own renderer could be handed a view from the window's device — and
/// the first render would fail with `Cannot get non-existent resource
/// TextureViewId`, an error whose message names neither the cause nor the fix.
/// Whoever owns the device now lends the renderer to [`Session::render`], so the
/// mismatch cannot be constructed at all.
pub struct Session {
    /// Where the bytes come from: a local pty or an SSH channel.
    ///
    /// A [`crate::transport::Transport`] rather than a `Box<dyn Pty>`, because
    /// the window is the same window for a local shell and a remote one and
    /// everything above this line — the grid, the renderer, the key handling —
    /// must not be written twice.
    transport: Box<dyn crate::transport::Transport>,
    /// Whether the SSH channel uses the window's shared connection pool.
    shared_connection: bool,
    terminal: Terminal,
    buf: Vec<u8>,
    /// Whether the child has closed the slave side.
    eof: bool,
    eof_reason: Option<String>,
    /// The **SFTP channel** of this session's own connection, when it has
    /// one.
    ///
    /// ## Why the session carries it
    ///
    /// Because the channel is opened on the session's **own connection** and
    /// the browser must not open a **second** one: a browser that
    /// authenticated again for every channel would ask the person for the
    /// password again for every channel.
    ///
    /// And it is opened on the **connect thread** — the one that is already
    /// waiting for the server — because opening a channel waits for the
    /// driver, and a driver that is not answering must not be waited for on
    /// the event loop.
    ///
    /// `None` for a local shell: there is no remote side to open a channel
    /// on, and the pane says so in words.
    sftp: Option<emuterra_sshcore::ChannelStream>,
    /// `Some(fell_back)` when the remote side is reached over **SCP**
    /// (`sftp.mode`): `fell_back` is `true` when SFTP was asked first and the
    /// server refused the subsystem.
    scp: Option<bool>,
    /// Whether the status strip has already said that SCP is used.
    scp_said: bool,
    /// The **chain** the session went through, in the order the hops are
    /// used: `["k8s-1", "docker-1", "host"]`.
    ///
    /// Empty for a session that is not behind a jump host, and for a local
    /// shell, which has no chain at all.
    ///
    /// It is here because the **status bar** shows it, and the bar is the
    /// window's own: a session that went through two machines and shows one
    /// is a bar that lies about what is in force.
    chain: Vec<String>,
    /// What the design did with the answer this connect parked, one per hop
    /// ([`emuterra_core::password::PasswordSaveReport`]).
    ///
    /// It travels on the session for the same reason [`Self::chain`] does: the fact is
    /// known by the **connect worker**, and the only thing that carries a worker's
    /// answer back to the window is the session it opened. The window drains it with
    /// [`Self::take_password_reports`] when the answer arrives, and the status strip
    /// says it.
    password_reports: Vec<emuterra_core::password::PasswordSaveReport>,
    /// The host's own **configured forwards** — the `LocalForward`,
    /// `RemoteForward` and `DynamicForward` lines of its `ssh_config`, each
    /// with the place it was written.
    ///
    /// ## Why they travel on the session
    ///
    /// Because the forwards are **the session's**: they were read by the
    /// **connect** (the one resolution that knows which lines belong to this
    /// alias) and they live as long as the session does. The window takes
    /// them with [`Self::take_config_forwards`] when the session arrives, and
    /// starts them in the *Tools* tab's tunnel panel.
    config_forwards: Vec<emuterra_sshconf::forwards::ForwardDirective>,
    /// The "prompt visible" watch ([`crate::prompt_watch`]); `None` unless the
    /// window asked for it when it opened this session.
    prompt_watch: Option<crate::prompt_watch::PromptWatch>,
    /// One-time explanation when Windows had to shorten a local shell's cwd.
    spawn_note: Option<String>,
}

impl Session {
    /// Start `/bin/sh` under a pty of the given size.
    ///
    /// The dimensions are clamped to at least one column and row: a zero-sized
    /// grid divides by zero in the renderer, and a minimised window reporting
    /// 0×0 must not be able to take the process down.
    ///
    /// **The explicit, unconfigurable shell — and it exists for the tests.** A
    /// test that asserts on output must not depend on the user's shell
    /// (`tests/common/mod.rs` says the same about `$SHELL`), so this names
    /// `/bin/sh` outright.
    ///
    /// The application does **not** use this. It uses [`Session::spawn`] with
    /// [`configured_shell`], because on Windows there is no `/bin/sh` at all: the
    /// Windows binary started its shell through this method and **exited
    /// immediately, with no window and no message**, which is the worst shape a
    /// failure can take.
    ///
    /// **The shell comes from the environment, not from `/bin/sh`.** The first
    /// version hard-coded `/bin/sh`, and that is a **production defect** rather
    /// than a test artefact: on Windows every local tab failed with `CreateProcessW
    /// "/bin/sh" ... The system cannot find the path specified`, which is the whole
    /// feature not working on the platform half this project ships on. Found by
    /// running the Windows test binaries on a real Windows machine — **68 failing
    /// tests across six suites**, all of them one line in this file.
    ///
    /// For a caller that *has* settings, [`Session::spawn_local_with`] honours
    /// `terminal.default_shell` first. `TerminalApp` does not own settings today,
    /// so `open_local_tab` is that caller for now and the setting is read on the
    /// CLI and example paths; the gap is recorded in the work map.
    pub fn spawn_local(cols: u16, rows: u16) -> Result<Self, SessionError> {
        Self::spawn(shell_from_environment(), cols, rows)
    }

    /// As [`Session::spawn_local`], but `terminal.default_shell` is honoured first.
    ///
    /// This is the path that reads the schema. The person's directories are
    /// used only when `paths` is handed in: without them the shell starts with
    /// no integration scripts, and scrollback spills only to a directory the
    /// settings name.
    pub fn spawn_local_with(
        settings: &emuterra_session::Settings,
        paths: Option<&emuterra_session::Paths>,
        cols: u16,
        rows: u16,
    ) -> Result<Self, SessionError> {
        let (plan, config) = match paths {
            Some(paths) => (
                resolve_local_shell_plan(settings, paths).0,
                config_from_settings(settings, paths),
            ),
            None => {
                let plan = ShellPlan {
                    program: resolve_local_program(settings).0,
                    login_shell: opens_login_shell(settings),
                    ..ShellPlan::default()
                };
                let spill = configured_spill_dir(settings);
                (plan, config_with_spill_dir(settings, spill))
            }
        };
        Self::spawn_with_plan(&plan, cols, rows, config)
    }

    /// Start `shell` under a pty of the given size.
    ///
    /// `cmd.exe` under a ConPTY is interactive with no arguments — that is how
    /// Windows Terminal starts it — so the caller passes the program alone.
    pub fn spawn(shell: std::ffi::OsString, cols: u16, rows: u16) -> Result<Self, SessionError> {
        Self::spawn_with_limits(shell, cols, rows, emuterra_termcore::Limits::default())
    }

    /// As [`Session::spawn`], with the bounds the schema asks for.
    pub fn spawn_with_limits(
        shell: std::ffi::OsString,
        cols: u16,
        rows: u16,
        limits: emuterra_termcore::Limits,
    ) -> Result<Self, SessionError> {
        Self::spawn_with_config(
            shell,
            cols,
            rows,
            emuterra_termcore::TerminalConfig {
                limits,
                ..emuterra_termcore::TerminalConfig::default()
            },
        )
    }

    /// As [`Session::spawn`], with the whole terminal configuration: the bounds,
    /// the palette and what a program may do with that palette.
    pub fn spawn_with_config(
        shell: std::ffi::OsString,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Result<Self, SessionError> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        // The child inherits this process's environment, which already carries a
        // usable `TERM`; there is no env builder on `PtyCommand` and the shell
        // does not need one to answer a command.
        let cmd =
            emuterra_ptyx::PtyCommand::new(shell).size(emuterra_ptyx::PtySize::new(cols, rows));
        Self::spawn_with_command(cmd, cols, rows, config)
    }

    /// Start a shell **the way the launch plan says** — the program, its arguments and
    /// its environment.
    ///
    /// The plan is the answer to "how does the local shell start", and this is
    /// the one place that answer is turned into a process: the shell
    /// integration needs the program **and** its arguments (`--rcfile`,
    /// `--init-command`) **and** its environment (`ZDOTDIR`), and a session
    /// started from the program alone would be a shell that is integrated in
    /// one half of the decision and not in the other.
    pub fn spawn_with_plan(
        plan: &ShellPlan,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Result<Self, SessionError> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        let mut cmd = emuterra_ptyx::PtyCommand::new(plan.program.clone());
        cmd = cmd.args(plan.args.clone());
        for (key, value) in &plan.env {
            cmd = cmd.env(key.clone(), value.clone());
        }
        cmd = cmd.size(emuterra_ptyx::PtySize::new(cols, rows));
        Self::spawn_with_command(cmd, cols, rows, config)
    }

    /// Start the program a [`emuterra_ptyx::PtyCommand`] describes.
    ///
    /// The one place a process is started under a pty: the command carries the
    /// program, its arguments and its environment, and everything below this
    /// line is the same whatever the command says.
    fn spawn_with_command(
        cmd: emuterra_ptyx::PtyCommand,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Result<Self, SessionError> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        #[cfg(windows)]
        let (shell_start_note, cmd) = {
            let requested = std::env::var_os("USERPROFILE")
                .map(std::path::PathBuf::from)
                .or_else(|| std::env::current_dir().ok());
            if let Some(requested) = requested {
                let (selected, fell_back) = emuterra_ptyx::windows_working_directory(&requested)?;
                let note = fell_back.then(|| format!(
                    "the shell started in {}: the folder's path is longer than Windows allows for a working directory",
                    selected.display()
                ));
                (note, cmd.current_dir(selected))
            } else {
                (None, cmd)
            }
        };
        #[cfg(not(windows))]
        let shell_start_note: Option<String> = None;
        // Finder starts a program in `/`, where nobody wants their shell.
        #[cfg(target_os = "macos")]
        let cmd = match (std::env::current_dir(), std::env::var_os("HOME")) {
            (Ok(here), Some(home)) if here == std::path::Path::new("/") => {
                cmd.current_dir(std::path::PathBuf::from(home))
            }
            _ => cmd,
        };
        let mut pair = emuterra_ptyx::spawn(&cmd)?;
        // Non-blocking, or `pump` would wait for the shell instead of letting
        // the render loop run.
        pair.master.set_nonblocking(true)?;
        let mut session = Self::from_pair_with_config(pair, cols, rows, config)?;
        session.spawn_note = shell_start_note;
        Ok(session)
    }

    /// Build a session over an already-opened SSH channel.
    ///
    /// The channel must already have a PTY and a shell requested; this is the
    /// same arrangement [`Session::from_pair`] expects of a pty, so everything
    /// above — the grid, the replies, the resize — behaves identically.
    pub fn from_ssh(
        channel: emuterra_sshcore::sync_session::SyncSession,
        cols: u16,
        rows: u16,
    ) -> Result<Self, SessionError> {
        Self::from_ssh_with_limits(channel, cols, rows, emuterra_termcore::Limits::default())
    }

    /// As [`Session::from_ssh`], with the bounds the schema asks for.
    ///
    /// The bounds are the numbers a person configures
    /// (`terminal.scrollback_lines`, `terminal.max_sequence_len`,
    /// `images.max_decode_bytes`), and they are read by
    /// [`limits_from_settings`].
    pub fn from_ssh_with_limits(
        channel: emuterra_sshcore::sync_session::SyncSession,
        cols: u16,
        rows: u16,
        limits: emuterra_termcore::Limits,
    ) -> Result<Self, SessionError> {
        Self::from_ssh_with_config(
            channel,
            cols,
            rows,
            emuterra_termcore::TerminalConfig {
                limits,
                ..emuterra_termcore::TerminalConfig::default()
            },
        )
    }

    /// As [`Session::from_ssh_with_limits`], with the whole configuration.
    pub fn from_ssh_with_config(
        channel: emuterra_sshcore::sync_session::SyncSession,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Result<Self, SessionError> {
        let shared_connection = channel.has_shared_host_lease();
        let mut session = Self::from_transport_with_config(
            Box::new(crate::transport::SshTransport::new(channel)),
            cols,
            rows,
            config,
        );
        session.shared_connection = shared_connection;
        Ok(session)
    }

    /// Build a session around an already-spawned pty.
    ///
    /// The grid size is passed in rather than read from the child: a
    /// `PtyChild` exposes its pid and its exit status, not its window size, and
    /// the size is a property of the *grid*, which the caller owns.
    pub fn from_pair(
        pair: emuterra_ptyx::PtyPair,
        cols: u16,
        rows: u16,
    ) -> Result<Self, SessionError> {
        Self::from_pair_with_limits(pair, cols, rows, emuterra_termcore::Limits::default())
    }

    /// As [`Session::from_pair`], with the bounds the schema asks for.
    pub fn from_pair_with_limits(
        pair: emuterra_ptyx::PtyPair,
        cols: u16,
        rows: u16,
        limits: emuterra_termcore::Limits,
    ) -> Result<Self, SessionError> {
        Self::from_pair_with_config(
            pair,
            cols,
            rows,
            emuterra_termcore::TerminalConfig {
                limits,
                ..emuterra_termcore::TerminalConfig::default()
            },
        )
    }

    /// As [`Session::from_pair_with_limits`], with the whole configuration.
    pub fn from_pair_with_config(
        pair: emuterra_ptyx::PtyPair,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Result<Self, SessionError> {
        Ok(Self::from_transport_with_config(
            Box::new(crate::transport::PtyTransport::new(pair)),
            cols,
            rows,
            config,
        ))
    }

    /// Build a session over a transport the caller supplies.
    ///
    /// ## Why this exists
    ///
    /// The two transports the product uses — a local pty and an SSH channel —
    /// have their own constructors. This one is for a transport of the caller's
    /// own making, and it exists because [`crate::transport::Transport`] is a
    /// **public** trait: a trait that cannot be implemented outside the crate
    /// cannot be tested against, and a session that cannot be built over one
    /// cannot be tested at all.
    ///
    /// The window's isolation of a **failing** pane is the claim that needs it:
    /// a transport whose `read` panics is a session whose reader fell over, and
    /// the only way to be that is to write one.
    pub fn from_transport(
        transport: Box<dyn crate::transport::Transport>,
        cols: u16,
        rows: u16,
    ) -> Self {
        Self::from_transport_with_config(
            transport,
            cols,
            rows,
            emuterra_termcore::TerminalConfig::default(),
        )
    }

    /// As [`Session::from_transport`], with the bounds the schema asks for.
    pub fn from_transport_with_limits(
        transport: Box<dyn crate::transport::Transport>,
        cols: u16,
        rows: u16,
        limits: emuterra_termcore::Limits,
    ) -> Self {
        Self::from_transport_with_config(
            transport,
            cols,
            rows,
            emuterra_termcore::TerminalConfig {
                limits,
                ..emuterra_termcore::TerminalConfig::default()
            },
        )
    }

    /// As [`Session::from_transport_with_limits`], with the whole configuration.
    pub fn from_transport_with_config(
        transport: Box<dyn crate::transport::Transport>,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Self {
        Self::around(transport, cols, rows, config)
    }

    /// A session with **no program behind it** — the placeholder of a restored
    /// host pane.
    ///
    /// ## Why the placeholder has a session at all
    ///
    /// Because a pane is a rectangle with a grid, and the window's pane
    /// carries one. A pane that is waiting to be connected still has to be
    /// **there** — it takes part in the tree, in the focus cycle and in the
    /// split — and a pane with no session at all would be a second kind of
    /// pane, which is the thing the tree was made to end.
    ///
    /// ## What it is not
    ///
    /// It is **not** a local shell and **not** a connection: nothing is
    /// spawned and nothing is dialled, and the transport says so to every
    /// caller (`WouldBlock` for a read, a broken pipe for a write).
    pub fn placeholder(cols: u16, rows: u16) -> Self {
        Self::around(
            Box::new(crate::transport::NullTransport::new()),
            cols,
            rows,
            emuterra_termcore::TerminalConfig::default(),
        )
    }

    /// A placeholder that **says** `text` once — the pane of a restored host
    /// that is not connected.
    ///
    /// The sentence is **the program's own output**, so it lands in the grid
    /// the way every other word in a pane does: the pane says what it is
    /// without the window needing a second way to draw text over a terminal.
    pub fn placeholder_saying(cols: u16, rows: u16, text: impl Into<String>) -> Self {
        Self::around(
            Box::new(crate::transport::NullTransport::saying(text)),
            cols,
            rows,
            emuterra_termcore::TerminalConfig::default(),
        )
    }

    fn around(
        transport: Box<dyn crate::transport::Transport>,
        cols: u16,
        rows: u16,
        config: emuterra_termcore::TerminalConfig,
    ) -> Self {
        let mut terminal =
            emuterra_termcore::Terminal::with_config(cols.max(1), rows.max(1), config);
        terminal
            .grid_mut()
            .set_host_repaints(transport.host_repaints());
        Self {
            transport,
            terminal,
            buf: vec![0u8; READ_BUF],
            eof: false,
            eof_reason: None,
            shared_connection: false,
            sftp: None,
            scp: None,
            scp_said: false,
            chain: Vec::new(),
            password_reports: Vec::new(),
            config_forwards: Vec::new(),
            prompt_watch: None,
            spawn_note: None,
        }
    }

    /// Puts the session's **SFTP channel** on it.
    ///
    /// The channel is opened on the session's **own connection** — one
    /// authentication for the shell and the browser — and it is opened on the
    /// **connect thread**, because opening a channel waits for the driver.
    pub fn attach_sftp_stream(&mut self, stream: emuterra_sshcore::ChannelStream) {
        self.sftp = Some(stream);
    }

    /// Takes the session's **SFTP channel** — once, for the browser.
    ///
    /// `None` for a local shell, and `None` a second time: the channel is
    /// **one**, and a browser that opened a second one would be a second
    /// answer to "which channel is this browser on".
    pub fn take_sftp_stream(&mut self) -> Option<emuterra_sshcore::ChannelStream> {
        self.sftp.take()
    }

    /// Marks the remote side as **SCP** (`sftp.mode`): no SFTP channel is
    /// attached, the browser and the queue use exec channels instead.
    pub fn attach_scp(&mut self, fell_back: bool) {
        self.scp = Some(fell_back);
    }

    /// Whether the remote side of this session is reached over SCP.
    pub fn is_scp(&self) -> bool {
        self.scp.is_some()
    }

    /// Whether this tab is backed by the window's shared SSH connection pool.
    pub fn uses_shared_connection(&self) -> bool {
        self.shared_connection
    }

    /// `Some(fell_back)` the **first** time it is asked for an SCP session,
    /// `None` after that and for an SFTP session — the status strip says once
    /// that SCP is used.
    pub fn take_scp_note(&mut self) -> Option<bool> {
        match self.scp {
            Some(fell_back) if !self.scp_said => {
                self.scp_said = true;
                Some(fell_back)
            }
            _ => None,
        }
    }

    /// Whether this session has a **remote side** at all.
    pub fn has_remote_side(&self) -> bool {
        self.sftp.is_some() || self.scp.is_some()
    }

    /// The **channel handle** of this session — `None` for a local shell.
    ///
    /// It is the door a **second channel** is opened on: the sync panel's
    /// worker needs a channel of its own (the engine moves the bytes with it),
    /// and a second channel is **not** a second authentication. The handle is
    /// shared because the channel is opened on a **worker thread**, and the
    /// event loop must never wait for a driver.
    pub fn sync_channels(
        &self,
    ) -> Option<std::sync::Arc<emuterra_sshcore::sync_session::SessionChannels>> {
        self.transport.sync_channels()
    }

    /// The link facts of an SSH session (last round trip, negotiated algorithms),
    /// or `None` for a local shell and a serial line.
    pub fn link_stats(&self) -> Option<std::sync::Arc<emuterra_sshcore::sync_session::LinkStats>> {
        self.transport.link_stats()
    }

    /// Starts the "prompt visible" watch on this session (see
    /// [`crate::prompt_watch`]).
    pub fn set_prompt_watch(&mut self, watch: crate::prompt_watch::PromptWatch) {
        self.prompt_watch = Some(watch);
    }

    /// The watch, when one was set.
    pub fn prompt_watch_mut(&mut self) -> Option<&mut crate::prompt_watch::PromptWatch> {
        self.prompt_watch.as_mut()
    }

    /// The chain the session went through — set by the connect, read by the
    /// status bar.
    ///
    /// It is a **setter** and not a constructor argument because the chain is
    /// known by the **connect** (it is what the connect walked) and not by
    /// the session: the session is a channel and a grid, and it has no memory
    /// of the config it came from.
    pub fn set_chain(&mut self, chain: Vec<String>) {
        self.chain = chain;
    }

    /// The chain the session went through.
    pub fn chain(&self) -> &[String] {
        &self.chain
    }

    /// Puts the connect's the design reports on the session — see
    /// [`Session::password_reports`].
    pub fn set_password_reports(
        &mut self,
        reports: Vec<emuterra_core::password::PasswordSaveReport>,
    ) {
        self.password_reports = reports;
    }

    /// Takes the reports **once**: the status strip is not a log, and a sentence that
    /// is read twice is a sentence that is said again on the next keystroke.
    pub fn take_password_reports(&mut self) -> Vec<emuterra_core::password::PasswordSaveReport> {
        std::mem::take(&mut self.password_reports)
    }

    /// Puts the host's own **configured forwards** on the session — see
    /// [`Session::config_forwards`].
    ///
    /// The **connect** is the only place that knows them: it is the one
    /// resolution, and it is the pass that read the `ssh_config`.
    pub fn set_config_forwards(
        &mut self,
        forwards: Vec<emuterra_sshconf::forwards::ForwardDirective>,
    ) {
        self.config_forwards = forwards;
    }

    /// Takes the configured forwards **once** — the window starts them when the
    /// session arrives, and a second reading would start them twice.
    pub fn take_config_forwards(&mut self) -> Vec<emuterra_sshconf::forwards::ForwardDirective> {
        std::mem::take(&mut self.config_forwards)
    }

    /// Takes the one-time local-shell working-directory notice, if any.
    pub fn take_spawn_note(&mut self) -> Option<String> {
        self.spawn_note.take()
    }

    /// The program's exit status, once it has one.
    ///
    /// `None` while it runs, and for an SSH channel, whose shell exits by
    /// closing the channel rather than by reporting a code. This is how "the
    /// program finished" is told from "the transport broke".
    pub fn child_status(
        &mut self,
    ) -> Result<Option<crate::transport::TransportExit>, SessionError> {
        Ok(self.transport.child_status()?)
    }

    /// Send bytes to the shell, exactly as a keyboard would.
    pub fn write_input(&mut self, bytes: &[u8]) -> Result<(), SessionError> {
        self.transport.write(bytes)?;
        Ok(())
    }
    /// Read whatever the shell has said and parse it into the grid.
    ///
    /// Returns the number of bytes parsed, or `0` when there was nothing to
    /// read — which is neither an error nor an exit. Use [`Session::is_eof`] to
    /// ask whether the child has actually finished.
    pub fn pump(&mut self) -> Result<usize, SessionError> {
        self.pump_until(None)
    }

    /// [`Session::pump`] with a **time budget**.
    ///
    /// The reads stop once `deadline` has passed — checked before every read, so one read of at
    /// most the buffer's size is the overshoot — and the rest waits for the next frame. The
    /// byte and read bounds of a frame stay: they limit a **pane**, the deadline limits the
    /// **window**, whose tick has the socket, the keys and the frame to get to. Ten flooded
    /// panes at a megabyte each took seconds of parsing per tick, and the request that was
    /// waiting on the socket waited behind all of it.
    ///
    /// A deadline that has already passed reads **nothing** (the fault is still asked for):
    /// the caller rotates the panes it serves first, so no pane is starved.
    pub fn pump_until(
        &mut self,
        deadline: Option<std::time::Instant>,
    ) -> Result<usize, SessionError> {
        // A fault is asked for **before** the read, because the reader that
        // failed may have nothing left to say: a thread that panics drops its
        // queue's sender, and the read would answer "the end of the stream"
        // for a session that did not end.
        if let Some(reason) = self.transport.fault() {
            return Err(SessionError::Fault(reason));
        }
        if self.eof {
            return Ok(0);
        }
        let mut pumped_count = 0usize;
        // **Drain what is waiting**, up to a bound. An SSH session hands over one
        // packet per read, and a full-screen program's redraw (htop after the
        // window is maximised) is dozens of packets: read one per frame and the
        // screen is drawn half old and half new for dozens of frames. The bound
        // keeps a flood (`yes`) from holding the frame: the rest is read on the
        // next one.
        for _ in 0..PUMP_READS_PER_FRAME {
            if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
            let pumped = self.read_once()?;
            if let Some(reason) = self.transport.fault() {
                return Err(SessionError::Fault(reason));
            }
            match pumped {
                Pumped::Data(n) => {
                    // The parser is incremental: a read can split a multi-byte
                    // character, and `advance` keeps the partial sequence for the
                    // next call rather than writing U+FFFD into the grid.
                    self.terminal.advance(&self.buf[..n]);
                    if let Some(watch) = self.prompt_watch.as_mut() {
                        watch.output(std::time::Instant::now(), &self.buf[..n]);
                    }
                    pumped_count += n;
                    // **Answer what the shell asked.** The parser collects the
                    // replies a terminal owes its host (`DSR`: "where is the
                    // cursor?") and this is where they go back.
                    //
                    // Without this the session is mute, and that is not a cosmetic
                    // gap. `cmd.exe` asks `ESC [ 6 n` while starting and **waits for
                    // the answer** before it runs anything; the Windows ConPTY tests
                    // failed with exactly that symptom — `cmd.exe did not print READY:
                    // "\u{1b}[6n"`, the only thing the child had ever written being
                    // the unanswered question.
                    self.flush_replies()?;
                    if pumped_count >= PUMP_BYTES_PER_FRAME {
                        break;
                    }
                }
                Pumped::Idle => {
                    self.flush_replies()?;
                    break;
                }
                Pumped::Eof(reason) => {
                    self.eof = true;
                    self.eof_reason = Some(reason);
                    break;
                }
            }
        }
        // The **history** is re-laid in pieces, and this is where a frame's
        // worth of it is done. The screen is re-laid at once when the window
        // is resized; the history is a million lines and cannot be.
        //
        // It is done on **every** frame and not only on the frames that carry
        // output: a window that is being resized usually has nothing to say,
        // and a re-lay that waited for output would not start until the shell
        // happened to print something.
        self.terminal.relay_scrollback();
        Ok(pumped_count)
    }

    /// Why the code that **serves** this session panicked, when it did.
    ///
    /// `None` while the session is healthy and after an ordinary end. The
    /// window asks this to tell "the session ended" from "the session ended
    /// because the code that read it fell over" — and the second one is a
    /// defect of this program, which is why it has to be said out loud.
    pub fn fault(&mut self) -> Option<String> {
        self.transport.fault()
    }

    /// Write the parser's pending replies to the shell, in order.
    ///
    /// Called on the **idle** path as well as the data path: a reply can come
    /// from a sequence that arrived in an earlier read, and a shell that asked a
    /// question and has had no answer waits. Treating "nothing to read" as
    /// "nothing to answer" is how that wait becomes a hang.
    fn flush_replies(&mut self) -> Result<(), SessionError> {
        for reply in self.terminal.take_replies() {
            self.transport.write(&reply)?;
        }
        Ok(())
    }

    /// One read from the master, classified.
    ///
    /// `Interrupted` is retried — the trait contract says the caller must — and
    /// `WouldBlock` is "nothing yet", never an end.
    fn read_once(&mut self) -> Result<Pumped, SessionError> {
        loop {
            match self.transport.read(&mut self.buf) {
                Ok(0) => return Ok(Pumped::Eof("The remote channel closed.".to_string())),
                Ok(n) => return Ok(Pumped::Data(n)),
                Err(e) => match e.kind() {
                    std::io::ErrorKind::Interrupted => continue,
                    std::io::ErrorKind::WouldBlock => return Ok(Pumped::Idle),
                    std::io::ErrorKind::BrokenPipe => return Ok(Pumped::Eof(e.to_string())),
                    _ if self.transport.is_remote() => return Ok(Pumped::Eof(e.to_string())),
                    _ => return Err(SessionError::Io(e)),
                },
            }
        }
    }

    /// Draw the current grid into `view` with `renderer`.
    ///
    /// The renderer is **borrowed, not owned**, and that is the correction of a
    /// fault this type shipped with. It used to *take* a renderer at construction
    /// and hold it, which made two devices possible in one program: a
    /// `wgpu::TextureView` belongs to the device that created it, so a view from
    /// the window's device cannot be drawn with a renderer made from another one,
    /// and the failure is
    /// `Cannot get non-existent resource TextureViewId` — an error whose message
    /// names neither the cause nor the fix. Whoever owns the device owns the
    /// renderer and lends it here, so that a wrong pair cannot be constructed.
    ///
    /// A headless caller (a test with an offscreen target) passes its own; the
    /// window passes the one it already holds. Neither has to give it up.
    pub fn render(&self, renderer: &mut Renderer, view: &wgpu::TextureView) -> RenderStats {
        let snapshot = self.terminal.snapshot();
        renderer.render(view, &snapshot)
    }

    /// The parsed terminal, for a status bar or a test.
    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn terminal_mut(&mut self) -> &mut Terminal {
        &mut self.terminal
    }

    /// Resize both the pty and the grid.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), SessionError> {
        self.resize_with_pixels(cols, rows, 0, 0)
    }

    /// Resize both the pane grid and its physical terminal extent.
    pub fn resize_with_pixels(
        &mut self,
        cols: u16,
        rows: u16,
        width_px: u32,
        height_px: u32,
    ) -> Result<(), SessionError> {
        let (cols, rows) = (cols.max(1), rows.max(1));
        self.transport
            .resize_with_pixels(cols, rows, width_px, height_px)?;
        self.terminal.resize(cols, rows);
        Ok(())
    }

    /// Whether the child has closed its side of the pty.
    pub fn is_eof(&self) -> bool {
        self.eof
    }

    /// The status the far program ended with, when it said one.
    pub fn exit_status(&self) -> Option<u32> {
        self.transport.exit_status()
    }

    /// The reason the transport ended, when it can provide one.
    pub fn eof_reason(&self) -> Option<&str> {
        self.eof_reason.as_deref()
    }

    /// Replace a closed SSH connection while retaining this terminal's grid and
    /// scrollback. The new channel is resized before it becomes the live transport.
    pub fn replace_connection(&mut self, mut replacement: Session) -> Result<(), SessionError> {
        let cols = self.terminal.grid().cols();
        let rows = self.terminal.grid().rows();
        replacement.resize(cols, rows)?;
        self.transport = replacement.transport;
        self.terminal
            .grid_mut()
            .set_host_repaints(self.transport.host_repaints());
        self.eof = false;
        self.eof_reason = None;
        self.sftp = replacement.sftp;
        self.scp = replacement.scp;
        self.scp_said = replacement.scp_said;
        self.chain = replacement.chain;
        Ok(())
    }

    /// Whether the bytes come from **another machine**.
    ///
    /// The question is asked of the transport rather than kept as a flag on the
    /// session, because a flag is something a caller can set wrong and a
    /// transport cannot.
    pub fn is_remote(&self) -> bool {
        self.transport.is_remote()
    }

    /// Whether a local shell's foreground PTY has echo disabled.
    pub fn echo_is_off(&self) -> Option<bool> {
        (!self.transport.is_remote())
            .then(|| self.transport.echo_is_off())
            .flatten()
    }

    /// The foreground command in a local terminal, when the platform can identify it.
    pub fn foreground_command_line(&self) -> Option<Vec<String>> {
        (!self.transport.is_remote())
            .then(|| self.transport.foreground_command_line())
            .flatten()
    }

    /// The **serial** facts of this session, when it is a serial one.
    ///
    /// `None` for a local shell and for an SSH channel. The status bar asks
    /// this, and the answer is the **transport's** — a session that is a
    /// serial line because its transport says so, and not because a flag was
    /// set somewhere else.
    pub fn serial_status(&self) -> Option<crate::transport::SerialStatus> {
        self.transport.serial_status()
    }

    /// **Why the session's log stopped**, when it did.
    ///
    /// The question is the **transport's**, for the reason
    /// [`Self::serial_status`] gives: the log belongs to the session that
    /// writes it.
    pub fn serial_log_error(&self) -> Option<String> {
        self.transport.serial_log_error()
    }

    /// **Opens the session's device again** — the person's *Reconnect*.
    ///
    /// The question is the **transport's**, for the reason
    /// [`Self::serial_status`] gives: a session with no device to reopen
    /// refuses, and the refusal says why.
    pub fn reconnect(&mut self) -> io::Result<()> {
        self.transport.reconnect()
    }
}

/// The shell to start, from the settings and then the environment.
///
/// `terminal.default_shell` first; empty means "the environment's", and the
/// environment means `SHELL` on Unix and `%COMSPEC%` on Windows. That is the
/// schema's own wording — "empty = $SHELL / COMSPEC" — so this reads it rather
/// than inventing a second rule.
///
/// The last resort is `cmd.exe` on Windows and `/bin/sh` on Unix, named in one
/// place. A terminal with no shell at all cannot start, and the failure that
/// says *which* program it tried is worth more than a fallback that is never
/// reached.
///
/// ## Why it is a **wrapper** and not a second reading of the key
///
/// Because the key is read in **one** place —
/// [`resolve_local_shell`] — and this is the same answer with the sentence
/// thrown away. Two functions that each read `terminal.default_shell` were two
/// answers to one question, and the one that drifts is the one nobody runs.
/// A caller that wants to say *why* the setting was not honoured asks
/// [`resolve_local_shell`]; a caller that only wants to start something asks
/// this.
pub fn configured_shell(settings: &emuterra_session::Settings) -> std::ffi::OsString {
    resolve_local_shell(settings).0
}

/// The shell a **local** session runs, and what to say when the setting could
/// not be honoured.
///
/// ## Why this is a second function and not `configured_shell`
///
/// `configured_shell` answers "which program", and it answers it for a caller
/// that only wants to start something. This one answers **two** questions —
/// which program, and what to tell the person — because a window that opened a
/// *different* shell than the one that was asked for, without saying so, is a
/// window that is lying about what it is.
///
/// ## The two callers
///
/// `emuterra-gui` and the `shell` example both call this, the way both call
/// `fonts::resolve_faces`. Two callers that each resolved the key their own
/// way were two callers that could disagree about what the key means, and
/// the gallery picture comes from the example.
///
/// The **window** does not use this answer to start its shell: it uses
/// [`resolve_local_shell_plan`], which is this answer **plus** the arguments
/// and the environment of the shell integration. The program is the same
/// program either way — the plan is built from it.
///
/// ## The fallback
///
/// A value that names a program this machine does not have falls back to the
/// environment's shell **and says so**. The sentence names the value that was
/// refused, because "the shell is different today" sends a person looking in
/// the wrong place.
pub fn resolve_local_shell(
    settings: &emuterra_session::Settings,
) -> (std::ffi::OsString, Option<String>) {
    resolve_local_program(settings)
}

/// The program a local session runs, and what to say when the setting could
/// not be honoured.
///
/// **One** function, so that the program and the sentence about it cannot come
/// apart: the sentence names the value that was refused, and the program is
/// the one that was resolved.
// The sentence is **the catalogue's**: it is drawn on the status strip, and a
// person reads it.
fn resolve_local_program(
    settings: &emuterra_session::Settings,
) -> (std::ffi::OsString, Option<String>) {
    let from_settings = settings
        .get("terminal.default_shell")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let Some(shell) = from_settings else {
        return (shell_from_environment(), None);
    };
    if program_exists(shell) {
        return (std::ffi::OsString::from(shell), None);
    }
    (
        shell_from_environment(),
        Some(emuterra_session::tr!(
            "status.default-shell-not-a-program",
            "shell" => shell
        )),
    )
}

/// How a **local** shell is started: the program, the arguments it is started
/// with, and the environment it is given on top of the one this process has.
///
/// ## Why this is a type and not three arguments
///
/// Because the three are **one decision** — "how the local shell starts" — and
/// a caller that could pass a program without the arguments, or the arguments
/// without the environment, could start a shell that is integrated in one half
/// of the decision and not in the other. The window and the `shell` example
/// both take the plan whole.
///
/// ## What the plan is for
///
/// The **shell integration**: the local bash, zsh and fish are started with
/// the integration scripts, so the terminal knows where the prompt is and what
/// the last command was — **without a file of the person being edited**. The
/// scripts are written beside `settings.toml` and the shell is started with
/// them; see [`resolve_local_shell_plan`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShellPlan {
    /// The program to start.
    pub program: std::ffi::OsString,
    /// The arguments it is started with.
    pub args: Vec<std::ffi::OsString>,
    /// The environment it is given, **on top of** the inherited one.
    ///
    /// On top of: a child that got **only** these variables would have no
    /// `PATH` and no `HOME`, which is a shell nobody can use.
    pub env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    /// Shell integration metadata used when creating a per-tab shell override.
    pub integration_dir: Option<std::path::PathBuf>,
    /// Whether integration was enabled for the configured default.
    pub integration_enabled: bool,
    /// Whether the configured shell opens as a login shell.
    pub login_shell: bool,
}

/// One shell offered beside the local tab strip. Labels use
/// catalogue keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalShellChoice {
    /// `None` means the configured default shell.
    pub value: Option<std::ffi::OsString>,
    /// Catalogue key for the visible label.
    pub label_key: Option<&'static str>,
    /// A literal path label for Unix shells listed in `/etc/shells`.
    pub label: Option<String>,
}

/// The available native shell choices, with the configured default first.
pub fn local_shell_choices() -> Vec<LocalShellChoice> {
    let mut choices = vec![LocalShellChoice {
        value: None,
        label_key: Some("local-shell.default"),
        label: None,
    }];
    #[cfg(windows)]
    {
        for (program, key) in [
            ("cmd.exe", "local-shell.cmd"),
            ("powershell.exe", "local-shell.powershell"),
            ("pwsh.exe", "local-shell.pwsh"),
            ("wsl.exe", "local-shell.wsl"),
        ] {
            if windows_shell_present(program) {
                choices.push(LocalShellChoice {
                    value: Some(program.into()),
                    label_key: Some(key),
                    label: None,
                });
            }
        }
    }
    #[cfg(unix)]
    {
        if let Ok(contents) = std::fs::read_to_string("/etc/shells") {
            for line in contents.lines().map(str::trim) {
                if line.is_empty() || line.starts_with('#') || !std::path::Path::new(line).is_file()
                {
                    continue;
                }
                choices.push(LocalShellChoice {
                    value: Some(line.into()),
                    label_key: None,
                    label: Some(line.to_owned()),
                });
            }
        }
    }
    choices
}

/// Build a one-tab plan without changing the configured default plan.
pub fn plan_for_local_shell_choice(
    choice: &LocalShellChoice,
    configured_default: &ShellPlan,
) -> Option<ShellPlan> {
    match &choice.value {
        None => Some(configured_default.clone()),
        Some(program) => {
            #[cfg(windows)]
            if !windows_shell_present(&program.to_string_lossy()) {
                return None;
            }
            #[cfg(unix)]
            if !std::path::Path::new(program).is_file() {
                return None;
            }
            let mut plan = ShellPlan {
                program: program.clone(),
                integration_dir: configured_default.integration_dir.clone(),
                integration_enabled: configured_default.integration_enabled,
                login_shell: configured_default.login_shell,
                ..ShellPlan::default()
            };
            if plan.integration_enabled {
                if let (Some(integration), Some(dir)) =
                    (integration_of(program), plan.integration_dir.clone())
                {
                    let login = plan.login_shell;
                    apply_integration(&mut plan, integration, &dir, login);
                }
            }
            Some(plan)
        }
    }
}

#[cfg(windows)]
fn windows_shell_present(program: &str) -> bool {
    let system_root = std::env::var_os("SystemRoot");
    let system32 = system_root
        .map(std::path::PathBuf::from)
        .map(|root| root.join("System32"));
    let known = match program {
        "cmd.exe" => system32.as_ref().map(|dir| dir.join("cmd.exe")),
        "powershell.exe" => system32
            .as_ref()
            .map(|dir| dir.join("WindowsPowerShell").join("v1.0").join(program)),
        "wsl.exe" => system32.as_ref().map(|dir| dir.join(program)),
        _ => None,
    };
    known.is_some_and(|path| path.is_file())
        || std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

/// The shell a program **is**, by its file name.
///
/// `bash`, `/bin/bash` and `bash.exe` are all bash; `powershell.exe` and
/// `pwsh.exe` are both PowerShell, and `cmd.exe` is `cmd.exe`. A program
/// this program has no integration for — `nu.exe`, say — is started exactly
/// as it was before.
pub fn integration_of(
    program: &std::ffi::OsStr,
) -> Option<emuterra_session::shell_integration::Integration> {
    emuterra_session::shell_integration::Integration::of_program(program)
}

/// Whether the **shell integration** is on.
///
/// The key is `terminal.shell_integration` and its values are `auto` and
/// `off`. A value that is neither is read as the **default** (`auto`): the
/// schema drops an invalid enum value with a warning, and a word the program
/// does not know must not switch a feature off by accident.
pub fn shell_integration_on(settings: &emuterra_session::Settings) -> bool {
    !matches!(
        settings
            .get("terminal.shell_integration")
            .and_then(|v| v.as_str()),
        Some("off")
    )
}

/// The local shell, **with the shell integration** if it is on, and the
/// sentence to show when the shell setting could not be honoured.
///
/// ## The three shells and how each one is integrated
///
/// | Shell | How |
/// |---|---|
/// | bash | `--rcfile <dir>/bash-init.sh` — the file reads the person's own `~/.bashrc` first and the integration last |
/// | zsh | `ZDOTDIR=<dir>` — zsh reads its startup files from there and from nowhere else, and the file zsh reads reads the person's own files first |
/// | fish | `--init-command 'source <dir>/fish.sh'` — fish reads its configuration **before** the init command, so the person's own `config.fish` is read first |
/// | anything else | started exactly as it was |
///
/// The mechanism is the one VS Code uses — its documentation says the integration script "is
/// automatically activate[d] on supported shells launched from VS Code. This is done by **injecting
/// arguments and/or environment variables** when the shell session launches".
///
/// ## The **login** rule
///
/// `terminal.shell_login` says whether the shell reads its profile. bash **ignores `--rcfile` for a
/// login shell** — measured: `bash --rcfile <file> -l -i` read the profile and not the file — so a
/// login bash is started with `bash-login.sh`, which reads the profile the way bash itself would
/// and then the integration. zsh and fish are started with `-l`, and both read their rc file from
/// where the program points them.
///
/// ## What is **not** done
///
/// No file of the person is written, and no file of the person is read except
/// the ones their own shell reads: the integration is a file **beside
/// `settings.toml`** and the shell is started with it.
pub fn resolve_local_shell_plan(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::Paths,
) -> (ShellPlan, Option<String>) {
    let (program, note) = resolve_local_program(settings);
    let mut plan = ShellPlan {
        program: program.clone(),
        integration_dir: Some(paths.shell_integration_dir()),
        integration_enabled: shell_integration_on(settings),
        login_shell: opens_login_shell(settings),
        ..ShellPlan::default()
    };
    if shell_integration_on(settings) {
        if let Some(integration) = integration_of(&program) {
            let login = opens_login_shell(settings);
            apply_integration(
                &mut plan,
                integration,
                &paths.shell_integration_dir(),
                login,
            );
        }
    }
    (plan, note)
}

/// Whether a local shell is a login shell: the setting, and on macOS yes when
/// it is not set. A program started from Finder has a bare `PATH`, and the
/// login files are what fill it there.
fn opens_login_shell(settings: &emuterra_session::Settings) -> bool {
    settings
        .get_bool("terminal.shell_login")
        .unwrap_or_else(|| {
            cfg!(target_os = "macos") || settings.bool_or_default("terminal.shell_login")
        })
}

/// The arguments and the environment the integration adds to the shell.
///
/// **One** function, so that the window and the shell example cannot disagree
/// about what "the shell is integrated" means.
fn apply_integration(
    plan: &mut ShellPlan,
    integration: emuterra_session::shell_integration::Integration,
    dir: &std::path::Path,
    login: bool,
) {
    use emuterra_session::shell_integration::Integration;
    use emuterra_session::shell_integration::Shell;
    use std::ffi::OsString;
    match integration {
        Integration::Posix(Shell::Bash) => {
            // bash reads the file named by `--rcfile` **instead of** the
            // person's own `~/.bashrc` — and it ignores that file entirely when
            // the shell is a login one, which is why the login file is a
            // different file.
            let file = if login {
                emuterra_session::shell_integration::BASH_LOGIN_FILE_NAME
            } else {
                emuterra_session::shell_integration::BASH_INIT_FILE_NAME
            };
            plan.args.push(OsString::from("--rcfile"));
            plan.args.push(dir.join(file).into_os_string());
        }
        Integration::Posix(Shell::Zsh) => {
            if login {
                plan.args.push(OsString::from("-l"));
            }
            // zsh reads its startup files from `ZDOTDIR` and from nowhere else,
            // so the directory is the whole answer.
            plan.env
                .push((OsString::from("ZDOTDIR"), dir.as_os_str().to_os_string()));
        }
        Integration::Posix(Shell::Fish) => {
            if login {
                plan.args.push(OsString::from("-l"));
            }
            // fish reads its configuration **before** the init command
            // (`-C`: "evaluate specified commands after reading the
            // configuration"), so the person's own `config.fish` is read first
            // and the integration wraps the prompt that is left.
            plan.args.push(OsString::from("--init-command"));
            plan.args.push(OsString::from(format!(
                "source {}",
                fish_quote(&dir.join("fish.sh"))
            )));
        }
        Integration::PowerShell => {
            // PowerShell reads its **profiles** before it runs the command it
            // was given, so the person's own profile — and their own `prompt`
            // — are read first, and the script only wraps them.
            //
            // `-NoExit` keeps the shell alive after the command, and
            // `-ExecutionPolicy Bypass` is for **this process only**: the
            // script is the program's own, beside `settings.toml`, and a
            // machine whose policy refuses it would leave the pane without
            // its marks.
            plan.args.push(OsString::from("-NoLogo"));
            plan.args.push(OsString::from("-NoExit"));
            plan.args.push(OsString::from("-ExecutionPolicy"));
            plan.args.push(OsString::from("Bypass"));
            plan.args.push(OsString::from("-Command"));
            plan.args.push(OsString::from(powershell_source_command(
                &dir.join(emuterra_session::shell_integration::POWERSHELL_FILE_NAME),
            )));
        }
        Integration::Cmd => {
            // `cmd.exe` has **no prompt to hook**: it prints the value of the
            // `PROMPT` variable and has no hook that runs before a command.
            // So the marks go into the variable — and the person's own
            // prompt is kept inside them.
            let own = std::env::var("PROMPT").ok();
            plan.env.push((
                OsString::from("PROMPT"),
                OsString::from(emuterra_session::shell_integration::cmd_prompt_with_marks(
                    own.as_deref(),
                )),
            ));
        }
    }
}

/// The PowerShell command that reads the integration script.
///
/// A **single-quoted** path: PowerShell takes everything between the quotes
/// literally, and a quote of its own is escaped by doubling it. The path is
/// a Windows path, with the backslashes a PowerShell string keeps as they
/// are.
fn powershell_source_command(path: &std::path::Path) -> String {
    let text = path.to_string_lossy().replace('\'', "''");
    format!(". '{text}'")
}

/// A path as a **fish** string literal.
///
/// fish's single quotes hold everything but `'` and `\`, and those two are
/// escaped with a backslash. A path with a space in it is the ordinary case
/// (a Windows user's directory), and an unquoted path is a path fish splits
/// into words.
fn fish_quote(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        if c == '\'' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// The bounds a session's terminal is built with, read from the schema.
///
/// ## Why this is a function and not three reads at the call site
///
/// The three numbers are **one decision** — how big this session is allowed
/// to be — and they are read together, in one place, so a session cannot be
/// built with one bound from the schema and two defaults. The window owns no
/// settings, so the caller reads them and hands them over.
///
/// `terminal.scrollback_lines` is `0` for "unlimited", and that is the one
/// value the grid takes as it is; the other two are byte counts and a
/// negative one is clamped to zero rather than wrapped.
pub fn limits_from_settings(settings: &emuterra_session::Settings) -> emuterra_termcore::Limits {
    let bytes = |key: &str| settings.int_or_default(key).max(0) as usize;
    emuterra_termcore::Limits {
        scrollback: settings.int_or_default("terminal.scrollback_lines").max(0) as usize,
        // The scrollback's **shape**: how many of the newest lines stay as
        // plain rows, how many lines one compressed block holds and how many
        // lines stay in memory before the older ones are written to the file.
        // The last one is `terminal.scrollback_spill_lines` — a key that was
        // in the schema and otherwise read by **nothing**.
        scrollback_hot_lines: settings
            .int_or_default("terminal.scrollback_hot_lines")
            .max(0) as usize,
        scrollback_block_lines: settings
            .int_or_default("terminal.scrollback_block_lines")
            .max(0) as usize,
        scrollback_memory_lines: settings
            .int_or_default("terminal.scrollback_spill_lines")
            .max(0) as usize,
        sequence_bytes: bytes("terminal.max_sequence_len"),
        inline_image_bytes: bytes("images.max_decode_bytes"),
        // How many lines may carry `OSC 133` marks at most. `0` means **no
        // marks at all**, and that is a value a person can choose: a program
        // that emits `OSC 133` then costs nothing.
        shell_marks_max: settings.int_or_default("terminal.shell_marks_max").max(0) as usize,
        // The two keys the re-lay of the **history** needs.
        // `terminal.reflow` says whether a width change re-lays the rows or
        // truncates them, and `terminal.reflow_budget_ms` says how much of
        // the re-lay one frame may do.
        reflow: settings.bool_or_default("terminal.reflow"),
        reflow_budget_ms: settings.int_or_default("terminal.reflow_budget_ms").max(0) as u64,
        grapheme_clustering: settings.bool_or_default("terminal.grapheme_clustering"),
    }
}

/// Where the scrollback file goes.
///
/// `terminal.scrollback_spill_dir` names it; **empty** means the state
/// directory (`Paths::scrollback_dir`), which is where a file that outlives a
/// killed session belongs — the next session cleans it up.
pub fn scrollback_spill_dir(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> Option<std::path::PathBuf> {
    configured_spill_dir(settings).or_else(|| Some(paths.scrollback_dir()))
}

/// The directory `terminal.scrollback_spill_dir` names, if it names one.
fn configured_spill_dir(settings: &emuterra_session::Settings) -> Option<std::path::PathBuf> {
    let configured = settings
        .str_or_default("terminal.scrollback_spill_dir")
        .trim();
    (!configured.is_empty()).then(|| std::path::PathBuf::from(configured))
}

/// The whole terminal configuration, read from the schema.
///
/// ## Why the palette is read **here**
///
/// Because `emuterra-termcore` must not depend on `emuterra-session`. The
/// palette is therefore **data** the caller hands over, and this function is
/// where it is read: the sixteen ANSI colours and the three defaults from
/// `terminal.palette`, the three overrides on top of them, and the policy that
/// says what a program may do with the result (`terminal.osc_colors`).
///
/// The palette itself is computed in `emuterra-termgpu::palette::configured` —
/// the one crate that sees both the schema and the engine — and this function
/// only decides **which** palette a session gets.
pub fn config_from_settings(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> emuterra_termcore::TerminalConfig {
    config_with_spill_dir(settings, scrollback_spill_dir(settings, paths))
}

fn config_with_spill_dir(
    settings: &emuterra_session::Settings,
    spill_dir: Option<std::path::PathBuf>,
) -> emuterra_termcore::TerminalConfig {
    emuterra_termcore::TerminalConfig {
        limits: limits_from_settings(settings),
        palette: emuterra_termgpu::palette::configured(settings),
        osc_colors: emuterra_termgpu::palette::osc_colors(settings),
        scrollback_spill_dir: spill_dir,
        // The links a program opens (`OSC 8`) and the directory it says it
        // is in (`OSC 7`). Both are read **here**, for the same reason the
        // palette is: the engine must not depend on the schema, so the
        // values are data the caller hands over.
        hyperlinks: settings.bool_or_default("terminal.hyperlinks"),
        url_detection: settings.bool_or_default("terminal.url_detection"),
        underlines: match settings.str_or_default("terminal.underlines") {
            "none" => emuterra_termcore::UnderlinePolicy::None,
            "all" => emuterra_termcore::UnderlinePolicy::All,
            _ => emuterra_termcore::UnderlinePolicy::Distinct,
        },
        hyperlink_table_max: settings
            .int_or_default("terminal.hyperlink_table_max")
            .max(1) as usize,
        cwd_tracking: settings.bool_or_default("terminal.cwd_tracking"),
        // The cap on an `OSC 52` payload (`terminal.osc52_max_bytes`). It is
        // read **here**, for the same reason the palette is: the engine must
        // not depend on the schema, so the number is data the caller hands
        // over — and the engine is where the **decoding** is, so the engine
        // is where the cap has to be applied.
        osc52_max_bytes: settings.int_or_default("terminal.osc52_max_bytes").max(0) as usize,
        // It is read **here**, for the same reason the palette is: the engine
        // must not depend on the schema, and the engine is where the
        // **decoding** is — so the order has to be handed over as data.
        image_protocols: emuterra_termcore::ImageProtocols::from_names(
            &settings.get_list("images.protocols").unwrap_or_default(),
        ),
        // `0` is "until the program resets the mode", and it is read here
        // for the same reason the palette is: the engine must not depend on
        // the schema.
        sync_output_timeout_ms: settings
            .int_or_default("terminal.sync_output_timeout_ms")
            .max(0) as u64,
    }
}

/// The configuration a window hands its **next** session, re-read after a
/// settings write.
///
/// Everything comes from [`config_from_settings`] except the scrollback file's
/// directory when `terminal.scrollback_spill_dir` is empty: that default is the
/// state directory, which only the caller with the paths knows, so the one the
/// window was started with is kept.
pub fn refreshed_config(
    settings: &emuterra_session::Settings,
    current: &emuterra_termcore::TerminalConfig,
) -> emuterra_termcore::TerminalConfig {
    let configured = settings
        .str_or_default("terminal.scrollback_spill_dir")
        .trim()
        .to_string();
    // Only the spill directory reads the paths, and it is replaced below.
    let paths = emuterra_session::paths::Paths::portable(std::path::Path::new(""));
    let mut config = config_from_settings(settings, &paths);
    config.scrollback_spill_dir = if configured.is_empty() {
        current.scrollback_spill_dir.clone()
    } else {
        Some(std::path::PathBuf::from(configured))
    };
    config
}

/// Whether `program` is something this machine can start.
///
/// ## The two shapes
///
/// A **path** — absolute, or with a separator in it — is taken as it is
/// written: `/usr/bin/fish` is that file or nothing. A **bare name** is looked
/// for on `PATH`, the way a shell would, because `bash` is a program and
/// `./bash` is a file in the working directory.
///
/// ## Why the check is here at all
///
/// Because the alternative is a window that opens the platform's shell and
/// says nothing, when the person asked for a shell this machine does not have.
/// A refusal that says which program it tried is worth more than a fallback
/// that is never reached.
fn program_exists(program: &str) -> bool {
    let path = std::path::Path::new(program);
    if path.is_absolute() || program.contains('/') || program.contains('\\') {
        return path.is_file();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| directory_holds(&dir, program))
}

/// Whether `dir` holds a program called `program`.
///
/// Windows runs `cmd` as `cmd.exe`, and a `PATHEXT` may name more; the three
/// extensions that matter are checked on **both** platforms, because a file
/// called `bash.exe` on a Unix machine is not a thing anybody has and the
/// check costs one `stat`.
fn directory_holds(dir: &std::path::Path, program: &str) -> bool {
    if dir.join(program).is_file() {
        return true;
    }
    [".exe", ".cmd", ".bat"]
        .iter()
        .any(|extension| dir.join(format!("{program}{extension}")).is_file())
}

/// The environment's shell: `%COMSPEC%` on Windows, `$SHELL` on Unix.
///
/// Split out of [`configured_shell`] so a caller with **no** settings still gets
/// the platform's shell. Keeping it in one place matters for the same reason the
/// fallbacks were named in one place: two copies of "which shell is this" is a
/// pair of copies that drift, and the one that drifts is the one nobody runs.
pub fn shell_from_environment() -> std::ffi::OsString {
    use std::ffi::OsString;

    #[cfg(windows)]
    {
        std::env::var_os("COMSPEC")
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| OsString::from("cmd.exe"))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("SHELL")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| OsString::from("/bin/sh"))
    }
}

/// The text a **scrollback proof** is made of.
///
/// ## Why there is a corpus here at all
///
/// It comes from here: a few dozen lines of the kind of thing a terminal
/// prints — a service starting, a package being unpacked, an address, a
/// warning — put together again and again.
///
/// ## Why it is **not** the terminal core's fixture corpus
///
/// Because that corpus lives in `emuterra-termcore`'s **test** directory, and
/// the shipped binary may not read its own test data: the file is not there
/// on the person's machine, and a measurement that depends on a test fixture
/// is a measurement that stops working the day the fixture moves. The lines
/// here are the same **kind** of text and they are in the program.
///
/// ## The shape of the text
///
/// Long enough to fill a row, varied enough that the history does not
/// compress into nothing, and with the **carriage returns** the caller adds
/// (a program's output arrives through a pty, and the pty's `ONLCR` turns
/// every line feed into a carriage return and a line feed).
// developer's own: capture fixture
pub fn scrollback_corpus(from: usize, count: usize) -> String {
    /// The lines the corpus is made of.
    const TEMPLATES: [&str; 12] = [
        "systemd[1]: Started Session 12 of user session of user root.",
        "Unpacking libexpat1:amd64 (2.5.0-3) ...",
        "Setting up libexpat1:amd64 (2.5.0-3) ...",
        "Selecting previously unselected package fonts-dejavu-core.",
        "Preparing to unpack .../fonts-dejavu-core_2.37-6_all.deb ...",
        "192.0.2.14 - - [20/Oct/2026:09:14:03 +0000] \"GET /index.html HTTP/1.1\" 200 612",
        "warning: connection refused (Connection refused)",
        "error: unable to open socket: address already in use",
        "eth0: flags=4163<UP,BROADCAST,RUNNING,MULTICAST>  mtu 1500",
        "    inet 192.0.2.14  netmask 255.255.255.0  broadcast 192.0.2.255",
        "total 4096  drwxr-xr-x 12 root root   4096 Oct 20 09:14 srv",
        "drwxr-xr-x  2 root root   4096 Oct 20 09:14 log",
    ];
    let mut text = String::with_capacity(count * 64);
    for i in 0..count {
        let template = TEMPLATES[(from + i) % TEMPLATES.len()];
        text.push_str(template);
        text.push('\n');
    }
    text
}
