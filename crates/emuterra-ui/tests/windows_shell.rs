//! The application on Windows: does the window's session actually get a shell?
//!
//! # Why this file exists
//!
//! The window was shown on a real Windows desktop and drew a cursor and nothing
//! else. That is not something `xdotool` can investigate — a native `.exe` is not
//! in WSLg's X window list — so the question "does `Session` work on Windows?" is
//! answered here instead, headlessly, on Windows.
//!
//! It is worth having as a test rather than as a one-off probe: the shell
//! resolution and the DSR reply are both platform-dependent, and both have
//! already been wrong on Windows (the shell was `/bin/sh`, which does not exist
//! there, and nothing answered `CSI 6 n`, which is what `cmd.exe` waits for).

#![cfg(windows)]

use std::time::{Duration, Instant};

fn grid_text(s: &emuterra_ui::session::Session) -> String {
    let g = s.terminal().grid();
    let mut out = String::new();
    for r in 0..g.rows() {
        out.push_str(&g.row_text(r));
        out.push('\n');
    }
    out
}

fn pump_for(s: &mut emuterra_ui::session::Session, secs: u64) -> String {
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut text = String::new();
    while Instant::now() < deadline {
        let _ = s.pump();
        text = grid_text(s);
        std::thread::sleep(Duration::from_millis(20));
    }
    text
}

#[test]
fn the_configured_shell_exists_on_this_machine() {
    // `configured_shell` reads `terminal.default_shell`, then `%COMSPEC%`. A
    // Windows binary that asked for `/bin/sh` exited with no window and no
    // message, so the first thing to check is that we name something real.
    let settings = emuterra_session::Settings::default();
    let shell = emuterra_ui::session::configured_shell(&settings);
    let name = shell.to_string_lossy().to_lowercase();
    assert!(
        !name.is_empty(),
        "configured_shell returned nothing at all on Windows"
    );
    assert!(
        name.contains("cmd") || name.contains("powershell") || name.contains("pwsh"),
        "configured_shell named {name:?}, which is not a shell this test can drive"
    );
}

#[test]
fn the_shell_writes_its_prompt_and_stops_waiting() {
    let settings = emuterra_session::Settings::default();
    let shell = emuterra_ui::session::configured_shell(&settings);
    let mut s = emuterra_ui::session::Session::spawn(shell, 80, 24).expect("the shell starts");

    // `cmd.exe` prints its banner and prompt without being asked. Wait on that
    // output before treating the shell as ready to accept a command.
    let mut text = String::new();
    crate::shell_ready::wait_for_shell_ready("the Windows local shell", || {
        let _ = s.pump();
        text = grid_text(&s);
        !text.trim().is_empty()
    });
    assert!(
        !text.trim().is_empty(),
        "the Windows shell's first output was empty"
    );
}

#[test]
fn a_command_run_in_the_windows_shell_reaches_the_grid() {
    let settings = emuterra_session::Settings::default();
    let shell = emuterra_ui::session::configured_shell(&settings);
    let mut s = emuterra_ui::session::Session::spawn(shell, 80, 24).expect("the shell starts");
    crate::shell_ready::wait_for_shell_ready("the Windows local shell", || {
        let _ = s.pump();
        !grid_text(&s).trim().is_empty()
    });

    s.write_input(b"echo EMUTERRA-WINDOWS-OK\r")
        .expect("the command is written");
    let text = pump_for(&mut s, 10);

    assert!(
        text.contains("EMUTERRA-WINDOWS-OK"),
        "the command never ran; the grid is:\n{text}"
    );
}

// Unicode/CJK typed at a real console ─────────────────

/// A CJK string **and** a combining sequence typed
/// at a real ConPTY console, read back from the **grid**, and the shell's exit
/// status read back afterwards — once per shipped shell that is on this
/// machine (`cmd.exe`, PowerShell 5.1, and `pwsh` where it is installed).
///
/// What is real: the pane is `Session::spawn` over `emuterra-ptyx`'s
/// pseudoconsole; the bytes go in through `write_input`, the same door the
/// window's keystrokes use; the claim is read from the terminal grid, not from
/// the raw stream; and the exit code is the child's own, through
/// `child_status`. The IME half of the row is 7-6 (an owner gate: this machine
/// has no CJK IME to drive).
///
/// The strings are the test's own: `你好世界` (four wide cells) and `cafe` +
/// U+0301 (a combining acute accent — one grapheme, two code points). Nothing
/// here reads a personal file or dialls anything.
#[test]
fn cjk_and_combining_text_typed_at_a_real_console_reaches_the_grid_and_the_exit_status_reads_back()
{
    let mut shells: Vec<std::ffi::OsString> = vec!["cmd.exe".into(), "powershell.exe".into()];
    if let Some(pwsh) = find_on_path("pwsh") {
        shells.push(pwsh.into_os_string());
    } else {
        println!("[skipped] pwsh is not on this machine; its leg did not run");
    }

    for shell in shells {
        let name = shell.to_string_lossy().to_string();
        println!("[scenario] {name}: CJK + combining + exit status");
        let mut s = emuterra_ui::session::Session::spawn(shell, 100, 24)
            .unwrap_or_else(|e| panic!("{name} did not start: {e}"));
        crate::shell_ready::wait_for_shell_ready(&name, || {
            let _ = s.pump();
            !grid_text(&s).trim().is_empty()
        });

        // The CJK string, typed as UTF-8 the way the window's paste/IME path
        // delivers it, then the combining sequence.
        s.write_input("echo 你好世界\r".as_bytes())
            .expect("the CJK command is written");
        let text = pump_until_text(&mut s, "你好世界", Duration::from_secs(20));
        assert!(
            text.contains("你好世界"),
            "{name}: the CJK string never reached the grid; grid:\n{text}"
        );

        s.write_input("echo cafe\u{301}\r".as_bytes())
            .expect("the combining command is written");
        let text = pump_until_text(&mut s, "cafe\u{301}", Duration::from_secs(20));
        assert!(
            text.contains("cafe\u{301}"),
            "{name}: the combining sequence never reached the grid; grid:\n{text}"
        );

        // The exit status, read back from the child itself.
        s.write_input(b"exit 7\r")
            .expect("the exit command is written");
        let deadline = Instant::now() + Duration::from_secs(20);
        let status = loop {
            let _ = s.pump();
            if let Some(exit) = s.child_status().expect("child_status answers") {
                break exit;
            }
            assert!(
                Instant::now() < deadline,
                "{name}: the shell never reported an exit status"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(
            status.code,
            Some(7),
            "{name}: the exit status read back wrong: {status:?}"
        );
        println!("[scenario] {name}: grid held both strings; exit status 7 read back");
    }
}

/// Pump until the grid holds the needle, or the deadline passes; returns the
/// last grid text either way so a failure can show what was there.
fn pump_until_text(
    s: &mut emuterra_ui::session::Session,
    needle: &str,
    within: Duration,
) -> String {
    let deadline = Instant::now() + within;
    let mut text = String::new();
    while Instant::now() < deadline {
        let _ = s.pump();
        text = grid_text(s);
        if text.contains(needle) {
            return text;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    text
}

/// The absolute path of a program as the shell would find it (`where.exe`,
/// the same resolution `emuterra-ptyx` uses for a bare name).
fn find_on_path(program: &str) -> Option<std::path::PathBuf> {
    let out = std::process::Command::new("where.exe")
        .arg(program)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(std::path::PathBuf::from)
        .find(|p| p.is_file())
}

/// **The row that has been open since the feature landed**:
///
/// > a real Windows GUI flow through ConPTY
///
/// Every proof before this one reached the offer over a **scripted** transport behind
/// `emuterra_ui::transport::Transport` — the `OSC 133` marks a real `cmd.exe` never prints
/// — and the Windows row scan had only hand-built `Vec<String>` unit tests.
///
/// ## What is real here
///
/// * the **pane**: `Session::spawn_local` on Windows is a ConPTY child —
///   `emuterra-ptyx`'s pseudoconsole, the shell `%COMSPEC%` names, with the
///   window's own reader pumping its bytes into the grid on every `tick`;
/// * the **program**: the machine's own `ssh.exe` (the OpenSSH client feature),
///   typing a real command at a real prompt, reading its password with the
///   console echo genuinely off;
/// * the **server**: `emuterra-sshcore`'s in-process `russh` fixture on the
///   loopback — a real key exchange and a real password authentication. Its
///   post-shell banner is **thirty lines**, which is what pushes the echoed
///   command off the visible screen and into the pane's history;
/// * the **doors**: every keystroke goes through
///   [`emuterra_ui::app::TerminalApp::press`] and [`emuterra_ui::app::TerminalApp::apply`],
///   every frame through [`emuterra_ui::app::TerminalApp::tick`], both answers
///   through [`emuterra_ui::app::TerminalApp::modal_button_press`].
///
/// ## Nothing personal, and nothing remote
///
/// The address is the loopback and the port is ephemeral; the user, the password
/// and the vault's master password are words this file makes up. `ssh.exe` is
/// told by `-F` to read **this** temporary config and not `~/.ssh/config`, and
/// the config's `UserKnownHostsFile` is a file of the test's own, so no personal
/// SSH file is read or written and no host beyond the loopback is dialled. The
/// window is given **no** connector: the form's *Connect* note is the honest
/// "no session bridge", and only the bookmark and the vault are written.
///
/// ## The one thing the machine has to have
///
/// The OpenSSH client is a Windows feature on demand. Where `ssh.exe` is not on
/// `PATH`, the test says so on the output and returns: the runtime criterion then
/// stays open on that machine, which is what it means for a runtime proof to be
/// unavailable, and `crates/emuterra-ui/tests/typed_ssh.rs`'s portable grid tests
/// still hold the detection rule itself.
mod the_typed_ssh_offer_over_a_real_conpty {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use emuterra_secrets::{
        Ask, Secret, SecretKey, SecretStore, UnlockAnswer, VaultStore, VaultUnlocker,
    };
    use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions};
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::session::Session;
    use tokio::net::TcpListener;
    use tokio::runtime::Runtime;

    /// Wide enough for the whole `ssh -F <path> -p <port> user@127.0.0.1` command
    /// to sit on **one** row: a wrapped command line is two rows, and neither
    /// parses (`typed_ssh_offer`'s scan reads a row at a time).
    const COLS: u16 = 200;
    const ROWS: u16 = 24;
    const HOST: &str = "127.0.0.1";
    const USER: &str = "tester";
    /// The synthetic answer the person types at `ssh.exe`. It is not a
    /// credential: the only place it may exist after the run is the encrypted
    /// vault, and the assertions below read it back from there.
    const PASSWORD: &str = "demo-conpty-answer-7f31";
    /// The synthetic master password of the test's own vault.
    const MASTER: &str = "demo-master-4e20";
    /// The banner's lines. Thirty of them, plus `ssh.exe`'s own two, is past the
    /// eight rows the scan used to read and past the twenty-four rows the pane
    /// shows — which is the report's shape, not a worst case invented for a test.
    const BANNER_LINES: usize = 30;

    /// How long the whole flow may take. A real process, a real handshake and a
    /// real console: the bound is generous, and a bound that is too tight turns a
    /// slow runner into a false report about the product.
    const BOUND: Duration = Duration::from_secs(60);

    /// Whether this machine has the OpenSSH client at all.
    fn a_system_ssh() -> bool {
        let Some(path) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&path).any(|dir| dir.join("ssh.exe").is_file())
    }

    /// The fixture's banner: what the server sends when the shell is requested.
    ///
    /// It **ends with the remote prompt and no newline**, so the cursor parks on
    /// the prompt row — the row the offer's success gate reads. A banner that
    /// ended with a newline would leave the cursor on an empty row and the offer
    /// would be refused for a reason that has nothing to do with the scan.
    fn banner() -> String {
        let mut text = String::from("\r\n*** demo fixture *** message of the day\r\n");
        for index in 0..BANNER_LINES {
            text.push_str(&format!(
                "  banner line {index}: services, ports, the disk and a legal notice\r\n"
            ));
        }
        text.push_str("Last login: Mon Nov  9 10:00:00 2026 from 127.0.0.1\r\n");
        text.push_str(&format!("{USER}@{HOST}:~$ "));
        text
    }

    /// The `ssh_config` the typed command names with `-F`, in the spelling
    /// `ssh.exe` accepts.
    fn write_ssh_config(dir: &Path, known_hosts: &Path) -> PathBuf {
        let file = dir.join("ssh_config");
        let text = format!(
            "Host *\n  StrictHostKeyChecking no\n  UserKnownHostsFile {}\n  \
             GlobalKnownHostsFile {}\n  PubkeyAuthentication no\n  \
             PreferredAuthentications password\n  HashKnownHosts no\n",
            known_hosts.display(),
            known_hosts.display()
        );
        std::fs::write(&file, text).expect("the config is written");
        std::fs::write(known_hosts, "").expect("the known_hosts file is created");
        file
    }

    /// The vault's door, answered the moment it is asked: no panel, no person,
    /// and a synthetic master password.
    struct Assenting;

    impl VaultUnlocker for Assenting {
        fn ask(
            &self,
            _path: &Path,
            what: Ask,
            _last_error: Option<&str>,
        ) -> Result<UnlockAnswer, String> {
            let master = Secret::new(MASTER);
            Ok(UnlockAnswer {
                master: master.clone(),
                repeat: matches!(what, Ask::Create).then_some(master),
            })
        }
    }

    /// One window over one **real ConPTY pane**, with everything it writes inside
    /// `profile`.
    struct Flow {
        app: TerminalApp,
        paths: emuterra_session::Paths,
        /// Held for the test: the server and its runtime die with it.
        _runtime: Runtime,
        _server: emuterra_sshcore::test_support::TestServerHandle,
        /// The command line the person types, `-F <config>` and all.
        command: String,
    }

    impl Flow {
        fn start(profile: &Path) -> Flow {
            let runtime = Runtime::new().expect("a runtime");
            let listener = runtime
                .block_on(TcpListener::bind((HOST, 0)))
                .expect("a loopback listener");
            let port = listener.local_addr().expect("the address").port();
            let server = runtime.block_on(spawn(
                ServerOptions {
                    host_key: ed25519_key(),
                    password: Some(PASSWORD.to_string()),
                    greeting: Some(banner()),
                    ..Default::default()
                },
                listener,
            ));

            let paths = emuterra_session::Paths::portable(profile);
            let config = write_ssh_config(profile, &profile.join("known_hosts"));
            let command = format!("ssh -F {} -p {port} {USER}@{HOST}", config.display());

            // The settings are the **profile's own file**, so a **restart** — a
            // second window over the same profile — reads what the first
            // window wrote. The file is not there on the first window, and
            // `Settings::load` answers the defaults for that, exactly as it
            // does for a person who never changed anything.
            let settings =
                emuterra_session::Settings::load(&paths.settings_file()).unwrap_or_default();
            let font_bytes = std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/mono-test.ttf"
            ))
            .expect("the bundled font");
            let store = Arc::new(VaultStore::new(
                paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Assenting),
            ));
            let app = TerminalApp::with_session(
                "local",
                Session::spawn_local(COLS, ROWS).expect("the ConPTY shell starts"),
                emuterra_termgpu::RenderMetrics::from_settings(&settings),
                emuterra_termgpu::Faces::single(
                    emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
                ),
                emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
            )
            .with_settings(&settings)
            .with_settings_path(paths.settings_file())
            .with_connect_defaults(emuterra_ui::connect_dialog::Defaults::default())
            .with_host_source(emuterra_ui::host_details_dialog::HostSource {
                // **This** file, named by the typed command's own `-F`. The
                // developer's `~/.ssh/config` is never read.
                ssh_config: config,
                bookmarks: paths.bookmarks_file(),
                settings_path: Some(paths.settings_file()),
                store,
                agent: None,
                reveal_s: 5,
                clipboard_clear_s: 5,
                clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
            });
            Flow {
                app,
                paths,
                _runtime: runtime,
                _server: server,
                command,
            }
        }

        /// The shell's own prompt first, then the typed command, then the answer
        /// — the whole way to the **password prompt**.
        ///
        /// A keystroke written before `cmd.exe` has drawn anything is a
        /// keystroke written to a process that is not there, so the shell is
        /// waited for first.
        fn log_in_and_wait_for_the_password(&mut self) {
            crate::shell_ready::wait_for_shell_ready("the real ConPTY shell", || {
                self.app.tick();
                !self.screen().trim().is_empty()
            });
            self.type_a_line(&self.command.clone());
            self.tick_until("ssh.exe never asked for its password", |app| {
                app.active_session().is_some_and(|session| {
                    let grid = session.terminal().grid();
                    grid.viewport_row_text(grid.cursor().row)
                        .to_ascii_lowercase()
                        .contains("password:")
                })
            });
        }

        /// The whole way to the **offer**: the password prompt, the answer, and
        /// the panel the offer is.
        fn log_in_and_wait_for_the_offer(&mut self) {
            self.log_in_and_wait_for_the_password();
            self.type_a_line(PASSWORD);
            self.tick_until("the save offer did not open", |app| {
                app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
            });
        }

        fn typed(character: char) -> Key {
            Key {
                code: KeyCode::Char(character),
                shift: false,
                ctrl: false,
                alt: false,
            }
        }

        /// Runs frames until `ready` — bounded, and the panic carries the pane's
        /// own screen, because "the offer never opened" without the rows is a
        /// symptom and not a diagnosis.
        fn tick_until(&mut self, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
            let bound = Instant::now() + BOUND;
            while Instant::now() < bound {
                if ready(&self.app) {
                    return;
                }
                self.app.tick();
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!(
                "{what} within {BOUND:?}; the strip says {:?} and the pane holds:\n{}",
                self.app.note(),
                self.screen()
            );
        }

        /// The visible rows of the active pane, newest last.
        fn screen(&self) -> String {
            let Some(session) = self.app.active_session() else {
                return String::from("（no pane）");
            };
            let grid = session.terminal().grid();
            (0..grid.rows())
                .map(|row| grid.viewport_row_text(row))
                .collect::<Vec<_>>()
                .join("\n")
        }

        /// The cursor's own row — the row the offer's success gate reads.
        fn cursor_row(&self) -> String {
            let session = self.app.active_session().expect("the local pane");
            let grid = session.terminal().grid();
            grid.viewport_row_text(grid.cursor().row)
        }

        /// Types one line through the window's keyboard door.
        fn type_a_line(&mut self, text: &str) {
            for character in text.chars() {
                self.press(Self::typed(character));
            }
            self.press(Key {
                code: KeyCode::Enter,
                shift: false,
                ctrl: false,
                alt: false,
            });
        }

        fn press(&mut self, key: Key) {
            if let Some(action) = self.app.press(key) {
                self.app.apply(action);
            }
        }

        /// Presses the open panel's button whose label is the given key.
        fn press_button(&mut self, key: &str) {
            let ordinal = self
                .app
                .modal_buttons()
                .into_iter()
                .find(|(_, _, label)| label.as_str() == key)
                .unwrap_or_else(|| panic!("the panel has no `{key}` button"))
                .0;
            assert_eq!(
                self.app.modal_button_press(ordinal).as_deref(),
                Some(key),
                "the button answers with its own key"
            );
        }

        /// The value the open form holds under that field key.
        fn field(&self, key: &str) -> String {
            self.app
                .modal_rows()
                .iter()
                .find_map(|row| match row {
                    emuterra_ui::modal::ModalRow::Input { key: k, field, .. } if k == key => {
                        Some(field.value().to_string())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("the form has no `{key}` field"))
        }

        /// The frames a person takes to read a question before answering it. The
        /// captured answer has to outlive them, and on a real machine the reading
        /// is what the offer is actually waiting for.
        fn the_person_reads_it(&mut self) {
            for _ in 0..30 {
                self.app.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// Waits until the **vault holds the answer** under the host's own key.
        ///
        /// The window writes the vault on a worker thread, and that thread's
        /// own order is `prepare` then `set`: the **file appears** — an empty
        /// vault, ready for the key — **before** the entry is in it. Waiting
        /// for the file's bytes to stop changing is therefore not the same
        /// thing as waiting for the entry: on a loaded machine the prepared
        /// vault was stable for a moment, the wait returned, and the test read
        /// a vault with **no entry in it** (`an entry` was missing). The wait
        /// is the **condition** — the answer is in the vault, under the key
        /// the typed command named — and the bound is a hang guard.
        fn wait_for_the_vault(&mut self) -> bool {
            let bound = Instant::now() + BOUND;
            let key = SecretKey::ssh(HOST, port_of(&self.command), USER);
            let mut previous: Option<Vec<u8>> = None;
            let mut retry_at = Instant::now();
            while Instant::now() < bound {
                self.app.tick();
                let bytes = std::fs::read(self.paths.vault_file()).ok();
                let changed = bytes.as_deref() != previous.as_deref();
                previous = bytes;
                // The vault's own **key derivation** is deliberately slow, so
                // the file is opened when it has **changed** — and, if the
                // last attempt did not find the entry, once a second more.
                if changed || Instant::now() >= retry_at {
                    retry_at = Instant::now() + Duration::from_secs(1);
                    if let Some(found) = self.vault_holds(&key) {
                        return found == PASSWORD;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        }

        /// What the vault holds under `key` — `None` while the vault cannot be
        /// opened **yet** (the worker thread is still writing it), and the
        /// value otherwise.
        fn vault_holds(&self, key: &SecretKey) -> Option<String> {
            let reader: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
                self.paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Assenting),
            ));
            reader.prepare_existing().ok()?;
            reader
                .get(key)
                .ok()
                .flatten()
                .map(|secret| secret.expose().to_string())
        }
    }

    #[test]
    fn the_typed_ssh_offer_opens_over_a_real_conpty_and_saves_the_vault() {
        if !a_system_ssh() {
            eprintln!(
                "SKIP: this machine has no ssh.exe on PATH, so the Windows runtime \
                 criterion is not measured here"
            );
            return;
        }
        let started = Instant::now();
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let mut flow = Flow::start(dir.path());

        // The shell's own prompt first: a keystroke written before `cmd.exe` has
        // drawn anything is a keystroke written to a process that is not there.
        crate::shell_ready::wait_for_shell_ready("the real ConPTY shell", || {
            flow.app.tick();
            !flow.screen().trim().is_empty()
        });

        // The person types the command. It is a real `ssh.exe`, dialling the
        // fixture on the loopback.
        flow.type_a_line(&flow.command.clone());

        // `ssh.exe` asks for the password. The row it prints is the row the
        // capture watches, and the answer typed next is the answer it buffers.
        flow.tick_until("ssh.exe never asked for its password", |app| {
            app.active_session().is_some_and(|session| {
                let grid = session.terminal().grid();
                grid.viewport_row_text(grid.cursor().row)
                    .to_ascii_lowercase()
                    .contains("password:")
            })
        });
        // **No extra frame, on purpose**. The frame that *read* the prompt row is
        // the frame whose own pump put it there, and the window used to start
        // capturing at the start of the **next** one — so a keystroke in the gap
        // was a byte the capture never saw. The keystroke itself arms the capture
        // against the grid as it stands now (`app/keyboard/mod.rs`'s
        // `Action::Write`), which is what this run measures: `ssh.exe` asks, and
        // the answer is typed straight away.
        flow.type_a_line(PASSWORD);

        // **The offer.** It opens because the login *succeeded*: the banner's
        // thirty lines have to be on the screen and the cursor has to sit on the
        // remote prompt, with the echoed command eighteen-plus rows above it and
        // — at this pane size — off the viewport entirely.
        flow.tick_until("the save offer did not open", |app| {
            app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
        });
        let title = flow.app.modal_title().to_string();
        assert!(
            title.contains(&format!("{USER}@{HOST}")),
            "the offer names the host that was typed: {title}"
        );
        // **The two controls of the report.** The offer opened *because the login
        // succeeded* — the cursor's own row is the remote prompt — and the echoed
        // command is no longer on the visible screen at all: it is in the pane's
        // history, which is the shape a host with a banner prints.
        assert!(
            emuterra_ui::typed_ssh_offer::remote_shell_prompt(&flow.cursor_row()),
            "the cursor's row is the remote prompt the offer is gated on: {:?}",
            flow.cursor_row()
        );
        assert!(
            flow.cursor_row().contains(&format!("{USER}@{HOST}")),
            "and it is the banner's own prompt line — the row only exists once the \
             fixture authenticated: {:?}",
            flow.cursor_row()
        );
        assert!(
            !flow.screen().contains("ssh -F"),
            "the typed command is still on the screen, so this run did not reproduce \
             the banner that pushes it away:\n{}",
            flow.screen()
        );
        let said = flow
            .app
            .modal_rows()
            .iter()
            .map(|row| row.text())
            .collect::<Vec<_>>()
            .join(" / ");
        assert!(
            said.contains(
                emuterra_session::tr!("typed-ssh-offer.password-explanation")
                    .trim_end_matches('?')
                    .trim_end()
            ),
            "the offer says the password was captured — the answer typed at a real \
             echo-off prompt, over a real ConPTY: {said}"
        );
        // **The privacy of the screen.** `ssh.exe` read the answer with the
        // console echo off, so no row of the pane holds it. This is the half the
        // scripted tests cannot claim: it is the platform's own echo.
        let screen = flow.screen();
        let history = flow
            .app
            .active_session()
            .expect("the local pane")
            .terminal()
            .grid()
            .scrollback_text();
        assert!(
            !screen.contains(PASSWORD) && !history.contains(PASSWORD),
            "the answer reached the pane's rows"
        );

        // **Save**: the host form, prefilled from the command the person typed.
        flow.the_person_reads_it();
        assert_eq!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer),
            "the offer is still on the screen while the person reads it: {}",
            flow.app.note()
        );
        flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
        assert_eq!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::Connect),
            "*Save* opens the host form"
        );
        assert_eq!(flow.field(emuterra_ui::connect_dialog::HOST), HOST);
        assert_eq!(flow.field(emuterra_ui::connect_dialog::USER), USER);
        // The port the form carries is the port the **parser** read out of the
        // typed command — the same number the offer was built from.
        assert_eq!(
            flow.field(emuterra_ui::connect_dialog::PORT),
            port_of(&flow.command).to_string(),
            "the form carries the port that was typed"
        );
        assert!(
            !flow.paths.vault_file().exists(),
            "the form alone stores nothing — the person has not saved the host"
        );

        // **Connect** on the form: the bookmark, and the vault. No host is dialled
        // a second time by the window: it has no connector, and that is the note
        // the strip carries.
        flow.the_person_reads_it();
        flow.press_button(emuterra_ui::connect_dialog::CONNECT);
        assert!(
            flow.wait_for_the_vault(),
            "the saved host's password never reached the vault — the window says: {}",
            flow.app.note()
        );

        // The vault holds the answer under the host's own key, and the file holds
        // only ciphertext.
        let reader: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
            flow.paths.vault_file(),
            emuterra_secrets::SERVICE_SSH,
            Arc::new(Assenting),
        ));
        reader
            .prepare_existing()
            .expect("the vault the window wrote opens with the master password");
        let key = SecretKey::ssh(HOST, port_of(&flow.command), USER);
        assert_eq!(
            reader
                .get(&key)
                .expect("the vault reads")
                .expect("an entry")
                .expose(),
            PASSWORD,
            "the vault's entry for {key:?}"
        );

        // **The control**: the answer really did open a session — a real
        // authentication crossed a real socket, and the banner that pushed the
        // command out of the viewport came from the server.
        assert!(
            flow._server.authentications() >= 1,
            "the fixture was never authenticated, so the login this offer is about never happened"
        );
        assert!(
            flow.paths.bookmarks_file().exists(),
            "and the host was saved as a bookmark"
        );
        // **No plain copy anywhere in the profile.** The vault is ciphertext, so
        // the scan finding nothing is the claim; the lines above read the answer
        // back out of that same file through the product's own store, which is
        // what makes "it is in the vault" a fact and not an assumption.
        let leaked = holds_password(dir.path(), PASSWORD);
        assert!(
            leaked.is_empty(),
            "the answer reached a plain file of the profile: {:?}",
            leaked
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
        );
        eprintln!(
            "the real ConPTY typed-SSH flow ran in {:.1}s on {}x{}",
            started.elapsed().as_secs_f32(),
            COLS,
            ROWS
        );
    }

    /// **The offer's other two answers — *Not now* and *Never* — and the memory
    /// of them across a restart.**
    ///
    /// The row asks for the two answers the *Save* answer does not cover:
    ///
    /// * **Not now** — the offer is closed, the answer is dropped and nothing is
    ///   stored; the refusal is **not** remembered, so after a **restart** the
    ///   same command is offered **again**;
    /// * **Never** — the offer is closed, the host is written into
    ///   `ssh.typed_ssh_never_hosts`, and after a **restart** — a second window
    ///   over the same profile — the same command is **not** offered again.
    ///
    /// The flow is the one above, over a **real ConPTY pane**, a **real**
    /// `ssh.exe` and a **real** authentication; only the answers differ. Every
    /// window reads the profile's **own** settings file, so the restart reads
    /// what the first window wrote — the way a real restart does.
    #[test]
    fn the_offer_answers_not_now_and_never_and_the_never_survives_a_restart() {
        if !a_system_ssh() {
            eprintln!(
                "SKIP: this machine has no ssh.exe on PATH, so the typed-SSH offer's \
                 *Not now* and *Never* answers are not measured here"
            );
            return;
        }
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let profile = dir.path();

        // --- *Not now*: the answer is dropped, and nothing is stored ----------
        {
            let mut flow = Flow::start(profile);
            flow.log_in_and_wait_for_the_offer();
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::typed_ssh_offer::NOT_NOW);
            for _ in 0..5 {
                flow.app.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!flow.paths.vault_file().exists(), "*Not now* wrote a vault");
            assert!(
                !flow.paths.bookmarks_file().exists(),
                "*Not now* wrote a bookmark"
            );
            assert!(
                holds_password(profile, PASSWORD).is_empty(),
                "*Not now* left the answer in a file of the profile"
            );
            let settings = flow.paths.settings_file();
            let written = std::fs::read_to_string(&settings).unwrap_or_default();
            assert!(
                !written.contains("typed_ssh_never_hosts"),
                "*Not now* wrote the never-list:\n{written}"
            );
        }

        // --- the restart: the same command is offered **again** --------------
        {
            let mut flow = Flow::start(profile);
            flow.log_in_and_wait_for_the_offer();
        }

        // --- *Never*: the host is remembered, and the memory is a file -------
        {
            let mut flow = Flow::start(profile);
            flow.log_in_and_wait_for_the_offer();
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::typed_ssh_offer::NEVER);
            for _ in 0..5 {
                flow.app.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
            // **The refusal is written to the profile's own settings file**, and
            // it names the host the person typed.
            let settings = flow.paths.settings_file();
            assert!(
                settings.exists(),
                "the never-list was not written to the profile's settings file"
            );
            let text = std::fs::read_to_string(&settings).expect("the settings file reads");
            assert!(
                text.contains("typed_ssh_never_hosts"),
                "the settings file carries the never-list:\n{text}"
            );
            assert!(
                text.contains(HOST),
                "and the never-list names the host the person typed:\n{text}"
            );
            assert!(
                !flow.paths.vault_file().exists(),
                "a refused offer writes no vault"
            );
            assert!(
                !flow.paths.bookmarks_file().exists(),
                "a refused offer writes no bookmark"
            );
        }

        // --- the restart: the same command is not offered again --------------
        {
            // **A second window over the same profile** — the restart. The
            // settings are the profile's own file, so the never-list the first
            // window wrote is what this window reads.
            let mut flow = Flow::start(profile);
            flow.log_in_and_wait_for_the_password();
            flow.type_a_line(PASSWORD);
            // The offer must **not** open: the host is on the never-list.
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                flow.app.tick();
                if flow.app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
                {
                    panic!(
                        "the offer opened after the restart, so the never-list was not read:\n{}",
                        flow.screen()
                    );
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    /// The port the typed command named — the same number the parser read, so a
    /// form that carried another one cannot pass.
    fn port_of(command: &str) -> u16 {
        let parsed =
            emuterra_session::typed_ssh::parse_typed_ssh(command).expect("the command parses");
        parsed.port.expect("the command names the port")
    }

    /// Every file under `profile` whose bytes hold `needle`.
    fn holds_password(profile: &Path, needle: &str) -> Vec<PathBuf> {
        let want = needle.as_bytes();
        let mut found = Vec::new();
        let mut walk = vec![profile.to_path_buf()];
        while let Some(dir) = walk.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk.push(path);
                    continue;
                }
                if let Ok(bytes) = std::fs::read(&path) {
                    if bytes.windows(want.len()).any(|w| w == want) {
                        found.push(path);
                    }
                }
            }
        }
        found.sort();
        found
    }

    // ── A jump host typed at the console, prefilled, and connected ──

    /// The two-hop chain the row names: a **jump host** and a **target**, both
    /// the fixture's own servers on the loopback, and the line a person types to
    /// reach the second **through** the first.
    struct Chain {
        /// Held: the runtime owns both servers' tasks.
        _runtime: Runtime,
        jump: emuterra_sshcore::test_support::TestServerHandle,
        target: emuterra_sshcore::test_support::TestServerHandle,
        jump_port: u16,
        target_port: u16,
        /// The config the typed command names with `-F` — and the one the window
        /// reads, which is what a person's `-F` means: one file, both doors.
        config: PathBuf,
        /// The hop as `-J` spells it.
        jump_text: String,
        /// The whole line the person types.
        command: String,
    }

    impl Chain {
        fn start(profile: &Path) -> Chain {
            let runtime = Runtime::new().expect("a runtime");
            let jump_listener = runtime
                .block_on(TcpListener::bind((HOST, 0)))
                .expect("the jump host's listener");
            let jump_port = jump_listener.local_addr().expect("the address").port();
            let target_listener = runtime
                .block_on(TcpListener::bind((HOST, 0)))
                .expect("the target's listener");
            let target_port = target_listener.local_addr().expect("the address").port();

            // The jump host says nothing when a shell is asked for: its work is
            // the forwarding. The target prints the banner the offer's success
            // gate reads, so the offer opens because the **second** hop answered.
            let jump = runtime.block_on(spawn(
                ServerOptions {
                    host_key: ed25519_key(),
                    password: Some(PASSWORD.to_string()),
                    ..Default::default()
                },
                jump_listener,
            ));
            let target = runtime.block_on(spawn(
                ServerOptions {
                    host_key: ed25519_key(),
                    password: Some(PASSWORD.to_string()),
                    greeting: Some(banner()),
                    ..Default::default()
                },
                target_listener,
            ));

            // **The chain's own configuration.** The hop is an **alias** of the
            // file — `ssh -J jump`, the shape a person who wrote a jump host
            // down once uses — because a hop spelled as a bare address is not
            // resolved through the file at all: `resolve_hop` falls back to
            // `ResolvedHost::literal`, which carries the defaults of an empty
            // config and so ignores the `Host *` block the person wrote.
            let known_hosts = profile.join("known_hosts");
            let known_text = known_hosts.to_string_lossy().replace('\\', "/");
            let config = profile.join("ssh_config");
            let text = format!(
                "# A two-hop chain on the loopback. 127.0.0.1 only.\n\
                 Host jump\n\
                 \x20   HostName {HOST}\n\
                 \x20   Port {jump_port}\n\
                 \x20   User {USER}\n\
                 \x20   StrictHostKeyChecking no\n\
                 \x20   UserKnownHostsFile {known_text}\n\
                 \x20   GlobalKnownHostsFile {known_text}\n\
                 \x20   PubkeyAuthentication no\n\
                 \x20   PreferredAuthentications password\n\
                 \x20   HashKnownHosts no\n\
                 Host *\n\
                 \x20   StrictHostKeyChecking no\n\
                 \x20   UserKnownHostsFile {known_text}\n\
                 \x20   GlobalKnownHostsFile {known_text}\n\
                 \x20   PubkeyAuthentication no\n\
                 \x20   PreferredAuthentications password\n\
                 \x20   HashKnownHosts no\n"
            );
            std::fs::write(&config, text).expect("the chain's config is written");
            std::fs::write(&known_hosts, "").expect("the known_hosts file is created");
            let config_text = config.to_string_lossy().replace('\\', "/");
            let jump_text = "jump".to_string();
            let command =
                format!("ssh -F {config_text} -J {jump_text} -p {target_port} {USER}@{HOST}");
            Chain {
                _runtime: runtime,
                jump,
                target,
                jump_port,
                target_port,
                config,
                jump_text,
                command,
            }
        }
    }

    /// The window over a real ConPTY pane with **the product's own connector**
    /// installed — `open_with_known_hosts_size`, the function `main.rs` hands
    /// `on_open_session_with_size`. That is the difference from the flow above:
    /// there *Connect* had no connector to dial with and said so on the strip;
    /// here the form's *Connect* is a **second connection**, made by the window,
    /// through the chain — which is what the row asks for.
    struct ChainFlow {
        app: TerminalApp,
        paths: emuterra_session::Paths,
        /// How many sessions the connector was asked to open.
        opens: Arc<std::sync::atomic::AtomicUsize>,
        /// The targets it was asked to open, in order.
        dialed: Arc<std::sync::Mutex<Vec<emuterra_ui::connect::ConnectTarget>>>,
    }

    impl ChainFlow {
        fn start(profile: &Path, chain: &Chain) -> ChainFlow {
            let paths = emuterra_session::Paths::portable(profile);
            let settings =
                emuterra_session::Settings::load(&paths.settings_file()).unwrap_or_default();
            let font_bytes = std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/mono-test.ttf"
            ))
            .expect("the bundled font");
            let store = Arc::new(VaultStore::new(
                paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Assenting),
            ));
            let opens = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let dialed = Arc::new(std::sync::Mutex::new(Vec::new()));
            let app = TerminalApp::with_session(
                "local",
                Session::spawn_local(COLS, ROWS).expect("the ConPTY shell starts"),
                emuterra_termgpu::RenderMetrics::from_settings(&settings),
                emuterra_termgpu::Faces::single(
                    emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
                ),
                emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
            )
            .with_settings(&settings)
            .with_settings_path(paths.settings_file())
            .with_connect_defaults(emuterra_ui::connect_dialog::Defaults::default())
            .with_host_source(emuterra_ui::host_details_dialog::HostSource {
                ssh_config: chain.config.clone(),
                bookmarks: paths.bookmarks_file(),
                settings_path: Some(paths.settings_file()),
                store: Arc::clone(&store) as Arc<dyn SecretStore>,
                agent: None,
                reveal_s: 5,
                clipboard_clear_s: 5,
                clock: Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
            });
            // **A window with a size.** The session pane is built from the size the
            // pane asks the target for, and an unsized window asks for a terminal
            // of no rows: the bytes arrive, the tab appears, and nothing is ever
            // drawn — which is why `connect_fixture.rs` sizes its window too.
            let mut app = app;
            app.set_window_size((816, 639));

            let config = chain.config.clone();
            let bookmarks = paths.bookmarks_file();
            let passwords = emuterra_ui::connect::PasswordSetup {
                store: Arc::clone(&store) as Arc<dyn SecretStore>,
                policy: emuterra_core::password::PasswordPolicy::Always,
                cache: Arc::new(emuterra_core::password::SessionCache::new(
                    Duration::from_secs(900),
                )),
            };
            let counted = Arc::clone(&opens);
            let recorded = Arc::clone(&dialed);
            let app = app.on_open_session_with_size(move |target, bridge, size| {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                recorded
                    .lock()
                    .expect("the mutex is not poisoned")
                    .push(target.clone());
                emuterra_ui::connect::open_with_known_hosts_size(
                    target,
                    &config,
                    &passwords,
                    &bridge,
                    emuterra_ui::connect::ConnectSettings {
                        bookmarks: Some(bookmarks.clone()),
                        ..Default::default()
                    },
                    size,
                )
                .map_err(|e| e.to_string())
                .and_then(|opened| {
                    let mut session =
                        Session::from_ssh(opened.session, size.cols as u16, size.rows as u16)
                            .map_err(|e| format!("the session could not be built: {e}"))?;
                    session.set_chain(opened.chain);
                    Ok(session)
                })
            });
            ChainFlow {
                app,
                paths,
                opens,
                dialed,
            }
        }

        /// The visible rows of the active pane.
        fn screen(&self) -> String {
            let Some(session) = self.app.active_session() else {
                return String::from("（no pane）");
            };
            let grid = session.terminal().grid();
            (0..grid.rows())
                .map(|row| grid.viewport_row_text(row))
                .collect::<Vec<_>>()
                .join("\n")
        }

        fn cursor_row(&self) -> String {
            let session = self.app.active_session().expect("the local pane");
            let grid = session.terminal().grid();
            grid.viewport_row_text(grid.cursor().row)
        }

        /// Whether the row the cursor sits on is a password prompt.
        fn prompt_is_on_the_cursor(&self) -> bool {
            self.cursor_row().to_ascii_lowercase().contains("password:")
        }

        fn tick_until(&mut self, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
            let bound = Instant::now() + BOUND;
            while Instant::now() < bound {
                if ready(&self.app) {
                    return;
                }
                self.app.tick();
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!(
                "{what} within {BOUND:?}; the strip says {:?} and the pane holds:\n{}",
                self.app.note(),
                self.screen()
            );
        }

        /// Types the answer at **every** `password:` prompt the console prints,
        /// and counts them. Two is the chain: the jump host first, the target
        /// second — and the count is part of what this test claims, because the
        /// offer's captured answer is the one the **target's** prompt took.
        ///
        /// A prompt is answered once per row: `ssh.exe` prints the next prompt on
        /// the next row, so a row that was answered is never answered twice, and a
        /// second answer cannot be typed into a shell that is already open.
        fn answer_the_prompts(&mut self) -> usize {
            let bound = Instant::now() + BOUND;
            let mut asked = 0usize;
            let mut answered: Vec<u16> = Vec::new();
            while Instant::now() < bound {
                self.app.tick();
                if self.app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
                {
                    break;
                }
                if self.prompt_is_on_the_cursor() {
                    let row = self
                        .app
                        .active_session()
                        .expect("the local pane")
                        .terminal()
                        .grid()
                        .cursor()
                        .row;
                    if !answered.contains(&row) {
                        answered.push(row);
                        self.type_a_line(PASSWORD);
                        asked += 1;
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            asked
        }

        fn press(&mut self, key: Key) {
            if let Some(action) = self.app.press(key) {
                self.app.apply(action);
            }
        }

        fn type_a_line(&mut self, text: &str) {
            for character in text.chars() {
                self.press(Self::typed(character));
            }
            self.press(Key {
                code: KeyCode::Enter,
                shift: false,
                ctrl: false,
                alt: false,
            });
        }

        fn typed(character: char) -> Key {
            Key {
                code: KeyCode::Char(character),
                shift: false,
                ctrl: false,
                alt: false,
            }
        }

        fn press_button(&mut self, key: &str) {
            let ordinal = self
                .app
                .modal_buttons()
                .into_iter()
                .find(|(_, _, label)| label.as_str() == key)
                .unwrap_or_else(|| panic!("the panel has no `{key}` button"))
                .0;
            assert_eq!(
                self.app.modal_button_press(ordinal).as_deref(),
                Some(key),
                "the button answers with its own key"
            );
        }

        fn field(&self, key: &str) -> String {
            self.app
                .modal_rows()
                .iter()
                .find_map(|row| match row {
                    emuterra_ui::modal::ModalRow::Input { key: k, field, .. } if k == key => {
                        Some(field.value().to_string())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("the form has no `{key}` field"))
        }

        fn the_person_reads_it(&mut self) {
            for _ in 0..30 {
                self.app.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// Answers the window's **password panel** — the target's question on the
        /// connect the form started. The captured answer is written to the vault
        /// on a worker thread while the connect is already running, so a person
        /// meets this panel; the keystrokes go in through the panel's own door,
        /// the same `modal_press` path `bookmark_connect.rs` uses.
        fn answer_the_password_panel(&mut self) {
            let named = |n: winit::keyboard::NamedKey| {
                emuterra_ui::app::key_from(
                    winit::keyboard::Key::Named(n),
                    winit::keyboard::ModifiersState::empty(),
                )
            };
            for character in PASSWORD.chars() {
                assert!(
                    self.app.modal_press(Self::typed(character)),
                    "a character reaches the field"
                );
            }
            assert!(
                self.app
                    .modal_press(named(winit::keyboard::NamedKey::Enter)),
                "Enter is the panel's own answer"
            );
        }
    }

    /// Whether the **session** pane — the one opened for a host, and not the
    /// local shell the person typed the command in — holds `text`. Both panes
    /// carry the same banner, so asking every pane would be a weaker question
    /// than the one the row asks: this is the window's own session.
    fn session_pane_holds(app: &TerminalApp, text: &str) -> bool {
        app.pane_host_names()
            .iter()
            .enumerate()
            .filter(|(_, host)| host.is_some())
            .any(|(pane, _)| app.pane_contains(pane, text))
    }

    /// Every pane's screen, labelled by its index and the host it was opened
    /// for — the diagnosis the row's own failure needs, because "the greeting
    /// never arrived" without the rows is a symptom.
    fn pane_screens(app: &TerminalApp) -> String {
        let hosts = app.pane_host_names();
        (0..app.pane_count())
            .map(|pane| {
                let screen = app
                    .pane_snapshot(pane)
                    .map(|snapshot| {
                        snapshot
                            .lines
                            .iter()
                            .map(|line| {
                                line.cells
                                    .iter()
                                    .map(|cell| cell.text.as_str())
                                    .collect::<String>()
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                format!(
                    "--- pane {pane} for {:?}:\n{}",
                    hosts.get(pane).and_then(|h| h.clone()),
                    screen
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// **A jump host from the window**.
    ///
    /// The row's own words are the two halves: the typed-SSH `-J` **prefill**, and
    /// the **Connect that follows**. Both are run here over a **real ConPTY pane**
    /// and a **real `ssh.exe`**, against a **two-hop chain** of the fixture's own
    /// servers on the loopback:
    ///
    /// 1. the person types `ssh -F <config> -J tester@127.0.0.1:<hop> -p <target>
    ///    tester@127.0.0.1`, and `ssh.exe` asks **twice** — the hop's answer, then
    ///    the target's. The number of prompts is itself a claim: a client that
    ///    dialled the target directly would have been asked once.
    /// 2. the **offer** opens, because the login succeeded and the target's banner
    ///    pushed the typed command out of the viewport;
    /// 3. *Save* opens the host form, and the form's **jump host** field carries
    ///    exactly the `-J` the person typed, while its **port** field carries the
    ///    **target's** port and not the hop's;
    /// 4. *Save* stores the host and dials nothing; opening it is the window's
    ///    **own** second connection: the product's connector is installed, the
    ///    chain is dialled from inside the window, the hop is asked to forward to the target's port, and the **target
    ///    authenticates** — counted as a delta, so the number cannot be `ssh.exe`'s
    ///    login; and the target's banner arrives in the window's own pane.
    #[test]
    fn a_typed_jump_host_is_saved_with_the_form_and_the_saved_host_authenticates_the_second_hop() {
        if !a_system_ssh() {
            eprintln!(
                "SKIP: this machine has no ssh.exe on PATH, so the typed chain cannot be run here"
            );
            return;
        }
        let started = Instant::now();
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let chain = Chain::start(dir.path());
        let mut flow = ChainFlow::start(dir.path(), &chain);

        crate::shell_ready::wait_for_shell_ready("the real ConPTY shell", || {
            flow.app.tick();
            !flow.screen().trim().is_empty()
        });
        let command = chain.command.clone();
        flow.type_a_line(&command);

        let asked = flow.answer_the_prompts();
        assert!(
            asked >= 2,
            "the chain asks twice — the hop's answer and the target's — and this console \
             asked {asked}:\n{}",
            flow.screen()
        );
        flow.tick_until("the save offer did not open", |app| {
            app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
        });
        assert!(
            flow.cursor_row().contains(&format!("{USER}@{HOST}")),
            "the cursor's row is the **target's** prompt — the row only exists once the \
             second hop authenticated: {:?}",
            flow.cursor_row()
        );

        // **The offer carries the captured answer of the second hop**, which is
        // what the form writes to the vault when it is submitted — and what the
        // window's own connect then reads back instead of asking.
        let said = flow
            .app
            .modal_rows()
            .iter()
            .map(|row| row.text())
            .collect::<Vec<_>>()
            .join(" / ");
        assert!(
            said.contains(
                emuterra_session::tr!("typed-ssh-offer.password-explanation")
                    .trim_end_matches('?')
                    .trim_end()
            ),
            "the offer says the password was captured through the chain: {said}"
        );

        // **The prefill.** *Save* opens the host form, and the form carries the
        // hop the person typed — not a name, not the target, and not the hop's
        // port in the port field.
        flow.the_person_reads_it();
        flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
        assert_eq!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::Connect),
            "*Save* opens the host form"
        );
        assert_eq!(
            flow.field(emuterra_ui::connect_dialog::PROXY_JUMP),
            chain.jump_text,
            "the form prefills the jump host the typed command named"
        );
        assert_eq!(
            flow.field(emuterra_ui::connect_dialog::PORT),
            chain.target_port.to_string(),
            "and the port it carries is the **target's**, not the hop's"
        );

        // **The Connect that follows.** The hop's own answer is already in the
        // person's vault — a jump host is not new to someone who types `-J` — and
        // the target's answer is the one the offer just captured, which the form
        // writes when it is submitted. Nothing here is a test double: both are the
        // profile's **own encrypted vault file**.
        let writer: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
            flow.paths.vault_file(),
            emuterra_secrets::SERVICE_SSH,
            Arc::new(Assenting),
        ));
        // **The profile's own vault**, opened the way the product opens it: the
        // master password is answered by `Assenting`, the fixture that stands in
        // for the unlock panel (the module below types a real
        // master password instead).
        writer.prepare().expect("the profile's vault opens");
        writer
            .set(
                &SecretKey::ssh(HOST, chain.jump_port, USER),
                &Secret::new(PASSWORD),
            )
            .expect("the hop's answer is in the profile's vault");

        let hop_authentications = chain.jump.authentications();
        let hop_connections = chain.jump.connections();
        let hop_forwards = chain.jump.direct_tcpip_requests().len();
        let target_authentications = chain.target.authentications();

        // **What the window's own resolution says about trust.** The chain is
        // dialled through the same file the typed command named with `-F`, and
        // the answer is the config's own — the panel this test must not meet is
        // the unknown-host-key one.
        let probe = emuterra_ui::connect::ConnectTarget {
            name: HOST.to_string(),
            port: Some(chain.target_port),
            user: Some(USER.to_string()),
            policy: None,
            command_line: vec![("ProxyJump".to_string(), chain.jump_text.clone())],
        };
        let (resolved, _parsed, _opts) =
            emuterra_ui::connect::resolve_target_with_config(&probe, &chain.config);
        assert_eq!(
            resolved.strict_host_key_checking,
            emuterra_sshconf::StrictMode::No,
            "the file the typed command named is the file the window trusts by: {:?}",
            resolved.known_hosts_files
        );

        flow.the_person_reads_it();
        // The form's **Save**: the shell's session is already there, so the
        // host is stored and nothing is dialled.
        flow.press_button(emuterra_ui::connect_dialog::CONNECT);
        for _ in 0..5 {
            flow.app.tick();
        }
        assert_eq!(
            flow.opens.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "saving the host dialled it"
        );
        flow.app
            .open_host_by_name(HOST)
            .expect("the saved host opens");

        let opens = Arc::clone(&flow.opens);
        flow.tick_until("opening the saved host made no connection", move |_app| {
            opens.load(std::sync::atomic::Ordering::SeqCst) > 0
        });
        let tabs_before = flow.app.tab_titles().len();
        let mut asked_the_person = 0usize;
        let mut what_it_asked = Vec::new();
        let target_shells_before = chain.target.shell_requests();
        let target_pty_before = chain.target.pty_requests().len();
        // **What the window's own connect did.** The wait is on the two facts
        // that matter — the target authenticated one more time, and the window
        // gained a tab — and the failure names the panel it met, because a
        // connect that parks on a question the vault should have answered is a
        // different fact from a slow frame.
        let bound = Instant::now() + BOUND;
        loop {
            flow.app.tick();
            if flow.app.modal_is_open() {
                what_it_asked.push(
                    flow.app
                        .modal_rows()
                        .iter()
                        .map(|row| row.text())
                        .collect::<Vec<_>>()
                        .join(" / "),
                );
                flow.answer_the_password_panel();
                asked_the_person += 1;
            }
            if chain.target.authentications() > target_authentications
                && flow.app.tab_titles().len() > tabs_before
            {
                break;
            }
            assert!(
                !flow.app.modal_is_open(),
                "the window's own connect asked a question the vault should have \
                 answered: {} — {}",
                flow.app.modal_title(),
                flow.app
                    .modal_rows()
                    .iter()
                    .map(|row| row.text())
                    .collect::<Vec<_>>()
                    .join(" / ")
            );
            assert!(
                Instant::now() < bound,
                "the window's own connect never authenticated the target within {BOUND:?}; \
                 the strip says {:?} and the tabs are {:?}",
                flow.app.note(),
                flow.app
                    .tab_titles()
                    .iter()
                    .map(|t| t.title.clone())
                    .collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        // **Which question the person answered.** The hop's answer came out of the
        // vault — the window never asked for it — and the only question this
        // connect could ask is the **target's**, because the captured answer is
        // written to the vault on a worker thread while the connect is already
        // running. Zero or one question, and never the hop's port.
        assert!(
            asked_the_person <= 1,
            "the connect asked the person {} times: {what_it_asked:?}",
            asked_the_person
        );
        for said in &what_it_asked {
            assert!(
                said.contains(&format!("{USER}@{HOST}:{}", chain.target_port))
                    && !said.contains(&format!(":{}", chain.jump_port)),
                "the only question is the target's own — the hop was answered from the vault: {said}"
            );
        }

        // **The bytes that crossed it.** The banner's last line is what a 24-row
        // pane still shows: the greeting arrived in the window's own session.
        // The counts above are what tie it to the second hop; this says the
        // session is not an empty tab. Every pane is asked, because which tab
        // the window is *showing* is a different fact from which session it
        // opened.
        let bound = Instant::now() + BOUND;
        loop {
            flow.app.tick();
            if session_pane_holds(&flow.app, "Last login: Mon Nov  9") {
                break;
            }
            assert!(
                Instant::now() < bound,
                "the target's banner never reached the window's own session pane; the strip says {:?}, the target saw {} pty requests and {} shells, and\n{}",
                flow.app.note(),
                chain.target.pty_requests().len() - target_pty_before,
                chain.target.shell_requests() - target_shells_before,
                pane_screens(&flow.app)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            session_pane_holds(&flow.app, "tester@127.0.0.1:~$"),
            "and the pane that holds it ends on the target's prompt"
        );

        // **The second hop authenticated**, as a delta over what `ssh.exe` had
        // already done to the chain by the time the offer opened.
        assert_eq!(
            chain.target.authentications(),
            target_authentications + 1,
            "the window's own connect authenticated the target once more"
        );
        assert!(
            chain.jump.authentications() > hop_authentications,
            "and it authenticated the **hop** on its way: {} before, {} after",
            hop_authentications,
            chain.jump.authentications()
        );
        let forwards = chain.jump.direct_tcpip_requests();
        assert_eq!(
            forwards.len(),
            hop_forwards + 1,
            "the hop was asked to forward to the target exactly once more"
        );
        assert_eq!(
            forwards.last().expect("the new forwarding").port,
            chain.target_port as u32,
            "and to the **target's** port"
        );
        assert!(
            chain.jump.connections() > hop_connections,
            "the hop carried a new connection of its own"
        );

        // **What the window asked for**, out of its own connector: the jump host
        // directive is the typed one, and the host is the target.
        let dialed = flow
            .dialed
            .lock()
            .expect("the mutex is not poisoned")
            .clone();
        assert_eq!(dialed.len(), 1, "one session was dialled by the form");
        let target = &dialed[0];
        assert!(
            target
                .command_line
                .iter()
                .any(|(key, value)| key == "ProxyJump" && *value == chain.jump_text),
            "the connect carries the hop the person typed: {:?}",
            target.command_line
        );

        // **The chain is on the bar**, which is the person's own sign that the tab
        // is not a direct session: the hop's alias, the arrow, the host.
        let strip = flow.app.status_strip("12:00");
        let (left, _right) = emuterra_ui::chrome::bottom_bar_texts(&strip);
        assert!(
            left.contains("jump") && left.contains(HOST),
            "the bar names the hop it went through: {left:?}"
        );

        eprintln!(
            "the real ConPTY two-hop flow ran in {:.1}s: {asked} prompts, the hop on {}, the target on {}",
            started.elapsed().as_secs_f32(),
            chain.jump_port,
            chain.target_port
        );
    }
}

// ── A real master password typed into the vault's unlock panel ──────

/// *A real unlock is typed,
/// and a saved host reconnects without asking again*.
///
/// ## What is asked for
///
/// The map's own reason for leaving the row open is exact: **"the ConPTY test
/// answers the vault with a fixture"**. The row above this one
/// (`the_typed_ssh_offer_opens_over_a_real_conpty_and_saves_the_vault`) does
/// reach a real `VaultStore` over a real file, but through the `Assenting`
/// unlocker — a `VaultUnlocker` that hands the master password over the moment
/// it is asked, without ever drawing the panel. So nothing on this machine had
/// ever put the master password **into the panel a person sees** and read it
/// back out through the same door.
///
/// What `crates/emuterra-ui/tests/vault_unlock.rs` proves, it proves with a
/// scripted unlocker too; `tests/vault_on_demand.rs` proves *when* the question
/// is asked. Neither one runs the window's own answer path.
///
/// ## What is real here
///
/// * the **panel**: `crate::vault_dialog::vault_dialog` — the masked *Master
///   password* field is filled with keystrokes through
///   [`emuterra_ui::app::TerminalApp::modal_press`] and the answer comes back
///   through the panel's own *Unlock* button
///   ([`emuterra_ui::app::TerminalApp::modal_button_press`]) or through
///   `Enter` in the field — both of them the window's doors, both of them
///   reaching the worker through the window's own prompt bridge
///   ([`emuterra_ui::prompt::prompt_channel`],
///   [`emuterra_ui::connect::BridgeUnlocker`]);
/// * the **store**: the one `secrets.backend = "vault"` selects
///   (`emuterra_core::password::selected_store`, the same call `main.rs`
///   makes), over the profile's own `vault.dat` — a real file, a real key
///   derivation, real ciphertext;
/// * the **question's moment**: the connect worker's [`LazyVaultStore`], which
///   asks for the master password **when it needs the saved secret** and says
///   why — the reason and the path are asserted in the panel's rows;
/// * the **pane**: a real ConPTY child (`Session::spawn_local` on Windows), so
///   the run is the `conpty` kind the row asks for, and the session that opens
///   is a real authentication against the loopback fixture;
/// * the **tree**: the connect is started by selecting the host's row and
///   pressing `Enter` ([`emuterra_ui::app::TerminalApp::tree_press`]) — the
///   tree's own keyboard door, the one that calls `start_connecting`.
///
/// ## The restart
///
/// The second **window over the same profile directory**, with its own store,
/// its own prompt channel and its own session cache — which is what a real
/// restart is to the vault: the master password lives in the memory of the
/// process that unlocked it, so the new window is locked again and the unlock is
/// typed again. The half that does **not** happen twice is what the row claims:
/// the person is never asked for the **host's** password, because the vault
/// answers it.
///
/// ## Nothing personal, and nothing remote
///
/// The address is the loopback and the port is ephemeral; the user, the host
/// password and the master password are words this file makes up. The vault,
/// the bookmark, the settings and the `ssh_config` are all in the test's own
/// temporary profile, so no personal SSH or credential file is read or written
/// and no host beyond the loopback is dialled.
mod a_master_password_typed_into_the_unlock_panel {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use emuterra_secrets::{
        Ask, Secret, SecretKey, SecretStore, UnlockAnswer, VaultStore, VaultUnlocker,
    };
    use emuterra_sshcore::test_support::{ed25519_key, spawn, ServerOptions, TestServerHandle};
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::chrome::{RowKind, TreeRow};
    use emuterra_ui::connect::BridgeUnlocker;
    use emuterra_ui::modal::ModalPurpose;
    use emuterra_ui::prompt::{prompt_channel, MASTER_VALUE, UNLOCK};
    use emuterra_ui::session::Session;
    use tokio::net::TcpListener;
    use tokio::runtime::Runtime;
    use winit::keyboard::NamedKey;

    const HOST: &str = "127.0.0.1";
    const USER: &str = "tester";
    /// The bookmark's name — the row of the tree, and the name the tree's
    /// `Enter` hands to `start_connecting`.
    const BOOKMARK: &str = "vault-demo";
    /// The host password the fixture accepts, and the only thing the vault holds.
    const PASSWORD: &str = "demo-host-password-9c17";
    /// The vault's master password. It is **typed into the panel**, and the
    /// assertions read it back out of the file it unlocked.
    const MASTER: &str = "demo-master-4e20";

    const COLS: u16 = 120;
    const ROWS: u16 = 30;
    /// A real key exchange, a real authentication and a deliberately slow key
    /// derivation: the bound is a hang guard, not a measurement.
    const BOUND: Duration = Duration::from_secs(90);

    /// A catalogue value in the language the assertions read.
    fn en(key: &str) -> String {
        emuterra_session::i18n::Translator::for_language("en").t(key)
    }

    /// A key with no modifier, built the way the event loop builds one.
    fn typed(character: char) -> Key {
        Key {
            code: KeyCode::Char(character),
            shift: false,
            ctrl: false,
            alt: false,
        }
    }

    fn named(n: NamedKey) -> Key {
        emuterra_ui::app::key_from(
            winit::keyboard::Key::Named(n),
            winit::keyboard::ModifiersState::empty(),
        )
    }

    /// The unlocker the **fixture's own** steps use: seeding the vault, and
    /// reading it back to check what the typed master password unlocked. It is
    /// never the window's — the window's store asks the person.
    struct Seeding;

    impl VaultUnlocker for Seeding {
        fn ask(
            &self,
            _path: &Path,
            what: Ask,
            _last_error: Option<&str>,
        ) -> Result<UnlockAnswer, String> {
            let master = Secret::new(MASTER);
            Ok(UnlockAnswer {
                master: master.clone(),
                repeat: matches!(what, Ask::Create).then_some(master),
            })
        }
    }

    /// One loopback SSH fixture, one profile directory, one vault that holds the
    /// saved host password.
    struct Fixture {
        /// Held: the directory owns every file of the profile.
        _dir: tempfile::TempDir,
        /// Held: the runtime owns the server's task.
        _runtime: Runtime,
        /// Held: the server exists while the handle does, and counts the
        /// authentications that crossed it.
        server: TestServerHandle,
        port: u16,
        paths: emuterra_session::Paths,
        /// The `ssh_config` the connect resolves the bookmark through — the
        /// profile's own, never a personal file.
        config: PathBuf,
    }

    impl Fixture {
        /// The fixture, the profile's files, and the vault **created with the
        /// master password** and holding the host's password.
        ///
        /// Creating the vault is the fixture's work: the row is about the
        /// **unlock** being typed into the panel, and the state a person is in
        /// when they get there is a vault that already exists and is locked.
        fn new() -> Self {
            let dir = tempfile::tempdir().expect("an isolated temporary profile");
            let profile = dir.path();
            let paths = emuterra_session::Paths::portable(profile);
            std::fs::create_dir_all(
                paths
                    .settings_file()
                    .parent()
                    .expect("a configuration directory"),
            )
            .expect("the profile's configuration directory is made");

            let runtime = Runtime::new().expect("a runtime");
            let listener = runtime
                .block_on(TcpListener::bind((HOST, 0)))
                .expect("a loopback listener");
            let port = listener.local_addr().expect("the address").port();
            let server = runtime.block_on(spawn(
                ServerOptions {
                    host_key: ed25519_key(),
                    password: Some(PASSWORD.to_string()),
                    ..Default::default()
                },
                listener,
            ));

            // **The vault is the store the profile names** — the choice the
            // window makes through `selected_store`, forced here so that a
            // machine with a system keychain runs this proof on the vault and
            // not on something else.
            std::fs::write(paths.settings_file(), "secrets.backend = \"vault\"\n")
                .expect("the settings name the vault");

            // The config the bookmark is dialled through: the loopback, the
            // password as the only method, and a `known_hosts` of the test's
            // own so no personal SSH file is read.
            let known_hosts = profile.join("known_hosts");
            std::fs::write(&known_hosts, "").expect("the known_hosts file is made");
            let config = profile.join("ssh_config");
            std::fs::write(
                &config,
                format!(
                    "Host *\n  StrictHostKeyChecking no\n  PubkeyAuthentication no\n  \
                     PreferredAuthentications password\n  HashKnownHosts no\n  \
                     UserKnownHostsFile {}\n  GlobalKnownHostsFile {}\n",
                    known_hosts.display(),
                    known_hosts.display()
                ),
            )
            .expect("the config is written");

            // The bookmark — the row of the tree. Name, hostname, port and user
            // are what `start_connecting` resolves, and the vault's key is
            // derived from the **resolved** triple.
            std::fs::write(
                paths.bookmarks_file(),
                format!(
                    "schema = 1\n\n\
                     [[bookmark]]\n\
                     name = \"{BOOKMARK}\"\n\
                     hostname = \"{HOST}\"\n\
                     port = {port}\n\
                     user = \"{USER}\"\n\
                     auth = {{ mode = \"\", remember = false }}\n\
                     legacy_algorithms = false\n\
                     note = \"\"\n\
                     tags = []\n\
                     tunnels = []\n"
                ),
            )
            .expect("the bookmark is written");

            // The vault, with the host's password in it.
            let seed: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
                paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Seeding),
            ));
            seed.prepare()
                .expect("the vault is created with the fixture's master password");
            seed.set(&SecretKey::ssh(HOST, port, USER), &Secret::new(PASSWORD))
                .expect("the host's password is in the vault");

            Self {
                _dir: dir,
                _runtime: runtime,
                server,
                port,
                paths,
                config,
            }
        }

        /// A **window** over this profile: a real ConPTY pane, the product's own
        /// connector, the store `secrets.backend` names, and the prompt channel
        /// the unlock panel is asked and answered over.
        ///
        /// Every call makes a new one — which is the restart: a new store, a new
        /// channel, a new session cache, over the same files.
        fn window(&self) -> Window {
            let settings = emuterra_session::Settings::load(&self.paths.settings_file())
                .expect("the profile's settings read");
            assert_eq!(
                settings.str_or_default("secrets.backend"),
                "vault",
                "the profile must name the vault, or the run would be about a keychain"
            );

            // One channel, two ends: the store asks over the bridge, the window
            // draws the panel and answers over the inbox (`main.rs`'s own wiring,
            // for `main.rs`'s own reason).
            let (bridge, inbox) = prompt_channel();
            let unlocker = Arc::new(BridgeUnlocker::new(bridge.clone()));
            let selected = emuterra_core::password::selected_store(
                &settings,
                &self.paths.vault_file(),
                unlocker,
            );
            assert_eq!(
                selected.backend,
                emuterra_secrets::backend::Backend::Vault,
                "the store the profile chose is the vault"
            );
            let store = Arc::clone(&selected.store);
            let passwords = emuterra_ui::connect::PasswordSetup {
                store: Arc::clone(&selected.store),
                policy: emuterra_core::password::PasswordPolicy::Always,
                cache: Arc::new(emuterra_core::password::SessionCache::new(
                    Duration::from_secs(900),
                )),
            };

            let font_bytes = std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/mono-test.ttf"
            ))
            .expect("the bundled font");
            let row = TreeRow {
                depth: 0,
                label: BOOKMARK.to_string(),
                kind: RowKind::Session,
                connected: false,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            };
            let config = self.config.clone();
            let app = TerminalApp::with_session(
                "local",
                Session::spawn_local(COLS, ROWS).expect("the ConPTY shell starts"),
                emuterra_termgpu::RenderMetrics::from_settings(&settings),
                emuterra_termgpu::Faces::single(
                    emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
                ),
                emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
            )
            .with_settings(&settings)
            .with_settings_path(self.paths.settings_file())
            .with_connect_defaults(emuterra_ui::connect_dialog::Defaults::default())
            .with_prompt_channel((bridge, inbox))
            .with_tree(vec![row], BOOKMARK)
            .with_host_source(emuterra_ui::host_details_dialog::HostSource {
                ssh_config: config.clone(),
                bookmarks: self.paths.bookmarks_file(),
                settings_path: Some(self.paths.settings_file()),
                store,
                agent: None,
                reveal_s: 30,
                clipboard_clear_s: 60,
                clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
            })
            // **The product's own connector** — the function `main.rs` hands the
            // window, with the profile's config and the profile's store.
            .on_open_session(move |target, bridge| {
                let opened = emuterra_ui::connect::open_with_known_hosts(
                    target,
                    &config,
                    &passwords,
                    &bridge,
                    emuterra_ui::connect::ConnectSettings::default(),
                )
                .map_err(|e| e.to_string())?;
                let mut session = Session::from_ssh(opened.session, COLS, ROWS)
                    .map_err(|e| format!("the session could not be built: {e}"))?;
                session.set_chain(opened.chain);
                session.set_password_reports(opened.password_reports);
                Ok(session)
            });
            Window {
                app,
                asked: Vec::new(),
                seen: None,
            }
        }

        /// The vault file's own answer: **the master password that was typed is
        /// the master password the file was made with**, and the host's password
        /// is the one the connect used.
        fn vault_opens_with_the_typed_master(&self) -> bool {
            let reader: Arc<dyn SecretStore> = Arc::new(VaultStore::new(
                self.paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Seeding),
            ));
            reader.prepare_existing().is_ok()
                && reader
                    .get(&SecretKey::ssh(HOST, self.port, USER))
                    .ok()
                    .flatten()
                    .is_some_and(|secret| secret.expose() == PASSWORD)
        }
    }

    /// A window, and the **record of what it asked its person**. The record is
    /// the row's other half: "reconnects without asking" is only a claim if the
    /// run can say what was asked.
    struct Window {
        app: TerminalApp,
        /// Every panel the window opened, in the order it opened them, by title.
        asked: Vec<String>,
        /// The id of the question the panel on the previous frame was asking.
        seen: Option<u64>,
    }

    impl Window {
        /// Runs frames until `ready` says yes, recording every question the
        /// window asked on the way. The panic carries that record and the pane's
        /// rows, because "the panel never opened" without them is a symptom.
        fn until(&mut self, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
            let bound = Instant::now() + BOUND;
            loop {
                self.record();
                if ready(&self.app) {
                    return;
                }
                assert!(
                    Instant::now() < bound,
                    "{what} within {BOUND:?}; the strip says {:?}, the person was asked \
                     {:#?}, and the pane holds:\n{}",
                    self.app.note(),
                    self.asked,
                    self.screen()
                );
                self.app.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        /// A question that was not on the screen on the previous frame is a
        /// question the person was **asked**.
        fn record(&mut self) {
            let id = match self.app.modal_purpose() {
                Some(ModalPurpose::Prompt(id)) => Some(id),
                _ => None,
            };
            if id.is_some() && id != self.seen {
                self.asked.push(self.app.modal_title().to_string());
            }
            self.seen = id;
        }

        /// The visible rows of the active pane, newest last.
        fn screen(&self) -> String {
            let Some(session) = self.app.active_session() else {
                return String::from("（no pane）");
            };
            let grid = session.terminal().grid();
            (0..grid.rows())
                .map(|row| grid.viewport_row_text(row))
                .collect::<Vec<_>>()
                .join("\n")
        }

        /// How many tabs the window has — the session arrived when it grows.
        fn tabs(&self) -> usize {
            self.app.tab_titles().len()
        }

        /// **The tree's own door**: the host's row is selected and `Enter`
        /// opens it — the key that reaches `start_connecting`.
        fn open_from_the_tree(&mut self) {
            let row = self
                .app
                .tree()
                .iter()
                .position(|r| r.label == BOOKMARK)
                .expect("the bookmark is a row of the tree");
            self.app.select_row(row);
            assert!(
                self.app.tree_press(named(NamedKey::Enter)),
                "`Enter` with a row selected belongs to the tree"
            );
        }

        /// The window is at the vault's **master password** panel, and the panel
        /// says why it is asking and which file the answer unlocks.
        fn wait_for_the_unlock_panel(&mut self) -> String {
            let title = en("vault-dialog.title");
            self.until("the unlock panel did not open", |app| {
                app.modal_title() == title
            });
            let lines = self.app.modal_lines().join("\n");
            assert!(
                lines.contains(&en("vault-dialog.locked")),
                "the panel says the vault is locked: {lines}"
            );
            assert!(
                lines.contains("vault.dat"),
                "the panel names the file the master password unlocks: {lines}"
            );
            assert!(
                lines.contains("read the saved password for"),
                "the panel says **why** it is asking: {lines}"
            );
            assert!(
                lines.contains(&format!("{USER}@{HOST}")),
                "and for whom: {lines}"
            );
            assert!(
                !lines.contains(&en("vault-dialog.label-repeat")),
                "a vault that **exists** is not created again, so there is no repeat \
                 field to type twice: {lines}"
            );
            lines
        }

        /// The panel's master field, as the window holds it: the value, whether
        /// it is masked, and what a person would see.
        fn master_field(&self) -> (String, bool, String) {
            self.app
                .modal_rows()
                .iter()
                .find_map(|row| match row {
                    emuterra_ui::modal::ModalRow::Input { key, field, .. }
                        if key == MASTER_VALUE =>
                    {
                        Some((
                            field.value().to_string(),
                            field.is_masked(),
                            field.display(),
                        ))
                    }
                    _ => None,
                })
                .expect("the panel has the master password field")
        }

        /// Types the master password into the open panel's own field, one
        /// keystroke at a time, through the window's keyboard door.
        fn type_the_master_into_the_panel(&mut self) {
            for character in MASTER.chars() {
                assert!(
                    self.app.modal_press(typed(character)),
                    "a character reaches the panel's field"
                );
            }
            self.record();
            let (value, masked, shown) = self.master_field();
            assert_eq!(value, MASTER, "the panel holds what was typed into it");
            assert!(masked, "the master password field is a masked one");
            assert!(
                !shown.contains(MASTER),
                "and the field does not show it: {shown:?}"
            );
        }

        /// Presses the open panel's button with the given key.
        fn press_button(&mut self, key: &str) {
            let ordinal = self
                .app
                .modal_buttons()
                .into_iter()
                .find(|(_, _, label)| label.as_str() == key)
                .unwrap_or_else(|| panic!("the panel has no `{key}` button"))
                .0;
            assert_eq!(
                self.app.modal_button_press(ordinal).as_deref(),
                Some(key),
                "the button answers with its own key"
            );
        }

        /// The panel's own *Unlock* button — the pointer's answer.
        fn press_the_unlock_button(&mut self) {
            self.press_button(UNLOCK);
        }

        /// `Enter` in the field — the keyboard's answer to the same question.
        fn press_enter_in_the_field(&mut self) {
            assert!(
                self.app.modal_press(named(NamedKey::Enter)),
                "`Enter` in the field is the panel's own answer"
            );
        }

        /// The session arrived.
        fn wait_for_the_session(&mut self, tabs: usize) {
            self.until("the session did not open", move |app| {
                app.tab_titles().len() > tabs
            });
        }

        /// The person was **never** asked for the host's password.
        fn assert_never_asked_for_a_password(&self) {
            let password_title = en("password-dialog.title");
            assert!(
                !self.asked.contains(&password_title),
                "the person was asked for the host's password, so the vault did not \
                 answer it: {:#?}",
                self.asked
            );
        }
    }

    /// **The row's own claim**: the master password is typed into the unlock
    /// panel, the vault opens with it, the saved host connects with **no**
    /// password question — and the reconnect that follows asks **nothing at all**.
    #[test]
    fn a_typed_master_password_unlocks_the_vault_and_the_reconnect_asks_nothing() {
        let fixture = Fixture::new();
        let mut window = fixture.window();

        // The tree's `Enter`, on a store that is **locked**: the connect needs
        // the saved password, so the vault panel opens — on the connect worker,
        // through the window's own bridge.
        let tabs = window.tabs();
        window.open_from_the_tree();
        window.wait_for_the_unlock_panel();

        // Typed into the panel's own masked field, and answered by the panel's
        // own *Unlock* button.
        window.type_the_master_into_the_panel();
        window.press_the_unlock_button();

        window.wait_for_the_session(tabs);
        assert!(
            !window.app.modal_is_open(),
            "the panel is gone once it has been answered: {:?}",
            window.app.modal_lines()
        );
        assert_eq!(
            window.asked,
            vec![en("vault-dialog.title")],
            "the window asked exactly one question — the master password — and the \
             host's password came out of the vault it unlocked"
        );
        window.assert_never_asked_for_a_password();
        assert_eq!(
            window.app.pending_prompt_count(),
            0,
            "no worker is left waiting for an answer"
        );
        assert!(
            fixture.server.authentications() >= 1,
            "the session must really have authenticated: a pane that came up without \
             crossing the socket proves nothing about the password it read"
        );
        // The master password that was typed is the master password the file was
        // made with — the panel's answer opened the real vault, and the host's
        // password came out of it.
        assert!(
            fixture.vault_opens_with_the_typed_master(),
            "the vault does not open with the master password that was typed"
        );

        // **The reconnect**: the same window, the store it already unlocked.
        // Nothing is asked — not the master, not the password.
        let asked = window.asked.len();
        let tabs = window.tabs();
        window.open_from_the_tree();
        window.wait_for_the_session(tabs);
        assert_eq!(
            window.asked.len(),
            asked,
            "the reconnect asked something: {:#?}",
            &window.asked[asked..]
        );
        window.assert_never_asked_for_a_password();
        assert!(!window.app.modal_is_open(), "and no panel is on the screen");

        // **The privacy of the profile.** The typed master and the host's
        // password are in the vault as ciphertext and nowhere else: the scan
        // finding nothing is the claim, and the lines above read both back out
        // of that same file, which is what makes it a fact.
        let leaked = holds_plain(&profile_of(&fixture));
        assert!(
            leaked.is_empty(),
            "a secret reached a plain file of the profile: {:?}",
            leaked
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
        );
    }

    /// **The restart half of the row**: a second window over the same profile —
    /// a new store, a new channel, a new cache — asks the master password again,
    /// answers it through `Enter` in the field rather than the button, and never
    /// asks for the host's password.
    #[test]
    fn the_restart_types_the_unlock_again_and_still_never_asks_for_the_password() {
        let fixture = Fixture::new();

        // --- window 1: the unlock is typed, the session opens ----------------
        {
            let mut window = fixture.window();
            let tabs = window.tabs();
            window.open_from_the_tree();
            window.wait_for_the_unlock_panel();
            window.type_the_master_into_the_panel();
            window.press_the_unlock_button();
            window.wait_for_the_session(tabs);
            window.assert_never_asked_for_a_password();
        }

        // --- the restart: a **new window** over the same profile --------------
        let mut window = fixture.window();
        let tabs = window.tabs();
        window.open_from_the_tree();
        // The unlock panel again: the master password is not carried across a
        // restart, and a test that skipped it would not be a restart.
        window.wait_for_the_unlock_panel();
        // Typed again — and answered with `Enter` in the field, the panel's other
        // answer, so that both of its doors are covered on the real store.
        window.type_the_master_into_the_panel();
        window.press_enter_in_the_field();
        window.wait_for_the_session(tabs);
        window.assert_never_asked_for_a_password();
        assert_eq!(
            window.asked,
            vec![en("vault-dialog.title")],
            "the restarted window asked exactly one question: the master password"
        );
        assert!(
            fixture.server.authentications() >= 2,
            "both windows must really have authenticated against the fixture"
        );
        assert!(
            fixture.vault_opens_with_the_typed_master(),
            "the vault still opens with the master password that was typed"
        );
    }

    /// Every file of the profile whose bytes hold either secret in plain text.
    fn holds_plain(profile: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut walk = vec![profile.to_path_buf()];
        while let Some(dir) = walk.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk.push(path);
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                for secret in [PASSWORD.as_bytes(), MASTER.as_bytes()] {
                    if bytes.windows(secret.len()).any(|w| w == secret) {
                        found.push(path);
                        break;
                    }
                }
            }
        }
        found.sort();
        found
    }

    /// The profile directory of a fixture — the directory whose files must not
    /// hold a secret in plain text.
    fn profile_of(fixture: &Fixture) -> PathBuf {
        fixture
            .paths
            .settings_file()
            .parent()
            .and_then(|p| p.parent())
            .expect("the profile directory")
            .to_path_buf()
    }
}
