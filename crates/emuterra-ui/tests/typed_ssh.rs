use emuterra_ui::typed_ssh_offer::{CapturePlatform, PasswordCapture, NEVER, NOT_NOW, SAVE_OFFER};

#[test]
fn linux_captures_only_during_an_echo_off_ssh_password_prompt() {
    let mut capture = PasswordCapture::new(CapturePlatform::Linux);
    assert!(!capture.observe_prompt("alice@host:~$", Some(false), true));
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"demo-secret\r");
    assert_eq!(capture.login_succeeded().unwrap().expose(), "demo-secret");
}

#[test]
fn a_repeated_prompt_or_authentication_failure_discards_the_password() {
    let mut capture = PasswordCapture::new(CapturePlatform::Linux);
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"first-secret\r");
    assert!(!capture.observe_prompt("alice@host's password:", Some(true), true));
    assert!(!capture.is_capturing());
    assert!(!capture.observe_prompt("Permission denied, please try again.", Some(true), true));
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"second-secret\r");
    capture.authentication_failed();
    assert!(capture.login_succeeded().is_none());
}

#[test]
fn a_stale_password_prompt_does_not_discard_the_submitted_password() {
    let mut capture = PasswordCapture::new(CapturePlatform::Linux);
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"demo-secret\r");
    assert!(!capture.observe_prompt("alice@host's password:", Some(true), true));
    assert!(!capture.is_capturing());
    assert!(!capture.observe_prompt("alice@host:~$", Some(false), true));
    assert_eq!(capture.login_succeeded().unwrap().expose(), "demo-secret");
}

#[test]
fn windows_uses_the_ssh_prompt_text_without_echo_state() {
    let mut capture = PasswordCapture::new(CapturePlatform::Windows);
    assert!(capture.observe_prompt("alice@host's password:", None, true));
    capture.input(b"demo-secret\r");
    assert_eq!(capture.login_succeeded().unwrap().expose(), "demo-secret");
}

#[test]
fn disabling_password_saving_disables_prompt_capture() {
    let mut capture = PasswordCapture::new(CapturePlatform::Windows);
    assert!(!capture.observe_prompt("alice@host's password:", None, false));
    capture.input(b"demo-secret\r");
    assert!(capture.login_succeeded().is_none());
}

#[test]
fn the_offer_is_a_question_popup_with_save_as_the_default_action() {
    let modal = emuterra_ui::typed_ssh_offer::offer_modal("root@192.0.2.10", false);
    assert_eq!(modal.title, "Save root@192.0.2.10 as a session?");
    assert_eq!(
        modal.purpose,
        emuterra_ui::modal::ModalPurpose::TypedSshOffer
    );
    assert!(modal.purpose.is_question());
    assert_eq!(modal.default_button_key().as_deref(), Some(SAVE_OFFER));
    let buttons = modal
        .rows
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => Some(buttons),
            _ => None,
        })
        .expect("the popup has its answer row");
    assert_eq!(
        buttons
            .iter()
            .map(|button| button.key.as_str())
            .collect::<Vec<_>>(),
        [SAVE_OFFER, NOT_NOW, NEVER]
    );
}

#[test]
fn repeated_prompt_observation_keeps_the_buffer_until_submission() {
    let mut capture = PasswordCapture::new(CapturePlatform::Linux);
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"example-");
    assert!(capture.observe_prompt("alice@host's password:", Some(true), true));
    capture.input(b"only\r");
    assert_eq!(capture.login_succeeded().unwrap().expose(), "example-only");
}

#[test]
fn success_detection_uses_the_prompt_row_and_rejects_failures() {
    use emuterra_ui::typed_ssh_offer::remote_shell_prompt;

    assert!(remote_shell_prompt("user@devhost:~$"));
    assert!(remote_shell_prompt("root@127.0.0.1:~#"));
    assert!(!remote_shell_prompt("Enter passphrase for key '/tmp/key':"));
    assert!(!remote_shell_prompt("Permission denied, please try again."));
    assert!(!remote_shell_prompt(""));
}

#[test]
fn the_captured_password_belongs_only_to_the_target_that_typed_it() {
    use emuterra_ui::typed_ssh_offer::CapturedSshPassword;

    let a = emuterra_session::typed_ssh::parse_typed_ssh("ssh root@192.0.2.10")
        .expect("the parser takes the command");
    let captured = CapturedSshPassword::new(emuterra_secrets::Secret::new("demo-answer"), &a);

    // Its own target — and the port the command left unset is the protocol's.
    assert!(captured.belongs_to("root", "192.0.2.10", 22));
    // A host is a name, and case does not change it.
    assert!(captured.belongs_to("root", "192.0.2.10".to_uppercase().as_str(), 22));
    // Another host, another port, another user — all another credential.
    assert!(!captured.belongs_to("root", "192.0.2.11", 22));
    assert!(!captured.belongs_to("root", "192.0.2.10", 2222));
    assert!(!captured.belongs_to("Root", "192.0.2.10", 22));

    // A command that names no user binds to no user: the config's answer is not
    // some named user's password.
    let b = emuterra_session::typed_ssh::parse_typed_ssh("ssh 192.0.2.20").expect("a bare host");
    let bare = CapturedSshPassword::new(emuterra_secrets::Secret::new("demo-answer"), &b);
    assert!(bare.belongs_to("", "192.0.2.20", 22));
    assert!(!bare.belongs_to("root", "192.0.2.20", 22));
}

/// > never present in macro, log, history or any file (scan of the profile
/// > directory after the flow)
///
/// > stored only in the encrypted vault and only after Save
///
/// ## How the flow is driven
///
/// Everything goes through the window's **own doors** — the keyboard's
/// [`emuterra_ui::app::TerminalApp::press`] with [`TerminalApp::apply`], the
/// frame's [`emuterra_ui::app::TerminalApp::tick`], the offer's button with
/// [`emuterra_ui::app::TerminalApp::modal_button_press`], the host form's
/// button — over one pane whose program is a scripted local shell running
/// `ssh` the way the platform behaves:
///
/// * the shell's line discipline **echoes** what the person types, so the typed
///   command is on the screen exactly as a real shell puts it there;
/// * the echo is **off** while `ssh` asks for its password and `ssh` does not
///   echo the answer, so nothing of the answer ever reaches the pane's rows;
///
/// ## The profile is a temporary one and nothing real is in it
///
/// `emuterra_session::Paths::portable` rooted at a `tempdir`, so `settings.toml`,
/// `bookmarks.toml`, `vault.dat`, the macro files and the pane's scrollback
/// spill file all live inside the directory that is scanned at the end. The host
/// is RFC 5737's documentation address `192.0.2.10`, the user is `root`, and the
/// password and the vault's master password are words this file makes up.
///
/// **No host is dialled**: the window is given no connector, so `start_connecting_target` answers
/// "no session bridge" on the status strip before any socket exists.
///
/// ## What "log" means here, honestly
///
/// The window writes no session log for a local pane — the only session-log keys in the schema are
/// `serial.log_enabled` · `serial.log_path` · `serial.log_format`, a serial transport's, and the
/// window does not read them at all. What a window does write is its **own log file**, and the
/// harness gives it one: the window's RSS sampler writes `logs/emuterra.log` inside the profile on
/// its own interval, so "no log holds the answer" is read out of a file the program really wrote.
/// The scan at the end takes **every** file under the profile — that log, `settings.toml`,
/// `bookmarks.toml`, the macro files, `vault.dat` — whatever the flow produced, so the criterion is
/// proved by the tree and not by a list of file names.
mod the_two_criteria {
    use std::collections::VecDeque;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use emuterra_secrets::{
        Ask, Secret, SecretKey, SecretStore, UnlockAnswer, VaultStore, VaultUnlocker,
    };
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::chrome::ChromeConfig;
    use emuterra_ui::transport::{Transport, TransportExit};

    const COLUMNS: u16 = 80;
    const ROWS: u16 = 24;
    const HOST: &str = "192.0.2.10";
    /// The **other** RFC 5737 documentation host: the lifetime test's second
    /// attempt dials it, and nothing typed for the first may answer for it.
    const HOST2: &str = "192.0.2.11";
    const USER: &str = "root";
    /// The synthetic answer the person types at `ssh`. It is not a credential:
    /// the only place it can exist after a run is the encrypted vault, and every
    /// test below says so about the same word.
    const ANSWER: &str = "demo-typed-answer-7f31";
    /// The synthetic master password of the test's own vault.
    const MASTER: &str = "demo-master-4e20";

    /// The shell integration's four marks, in the shape the integration scripts
    /// print them: `A` prompt start, `B` the command's own text starts here, `C`
    /// its output starts here, `D;<exit>` it finished.
    const MARK_PROMPT: &[u8] = b"\x1b]133;A\x1b\\";
    const MARK_TEXT: &[u8] = b"\x1b]133;B\x1b\\";
    const MARK_OUTPUT: &[u8] = b"\x1b]133;C\x1b\\";
    const MARK_EXIT: &[u8] = b"\x1b]133;D;0\x1b\\";

    // ── the scripted local shell that is running an interactive `ssh` ────────

    /// How far the local `ssh` has got.
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    enum Stage {
        /// The person's own shell, with its prompt on the screen.
        #[default]
        Shell,
        /// `ssh` is asking for the password: the PTY's echo is off and nothing is
        /// echoed back.
        Password,
        /// Authenticated: the **remote** shell's prompt is on the screen.
        Remote,
    }

    /// What the scripted program holds: what it has printed and not yet been
    /// read, every byte the window sent it, and the line being typed.
    #[derive(Default)]
    struct Script {
        stage: Stage,
        printed: VecDeque<u8>,
        sent: Vec<u8>,
        line: String,
        /// The `ssh` that is running, as its own command line named it: the
        /// prompt text belongs to **this** attempt, so a second ssh is the
        /// second host's prompt and not the first's.
        remote: Option<(String, String)>,
        /// When set, the **next** `ssh` command authenticates with a key the
        /// agent holds: it asks nothing, and there is nothing to capture.
        key_auth: bool,
    }

    impl Script {
        /// The shell at its prompt, with the integration marks already printed —
        /// the state the person starts in.
        fn at_the_prompt() -> Script {
            let mut script = Script::default();
            script.say_prompt();
            script
        }

        fn say_prompt(&mut self) {
            self.printed.extend(MARK_PROMPT);
            self.printed.extend(b"$ ");
            self.printed.extend(MARK_TEXT);
        }

        /// One byte the person typed, the way a PTY and `ssh` answer it.
        fn receive(&mut self, byte: u8) {
            self.sent.push(byte);
            match self.stage {
                Stage::Shell | Stage::Remote => {
                    // The line discipline echoes.
                    self.printed.push_back(byte);
                    match byte {
                        b'\r' => {
                            self.printed.push_back(b'\n');
                            self.printed.extend(MARK_OUTPUT);
                            let line = std::mem::take(&mut self.line);
                            if let Ok(parsed) = emuterra_session::typed_ssh::parse_typed_ssh(&line)
                            {
                                // The prompt text belongs to **this** attempt, named
                                // by its own command line.
                                self.remote = Some((
                                    parsed.user.unwrap_or_else(|| USER.to_string()),
                                    parsed.host,
                                ));
                                if std::mem::take(&mut self.key_auth) {
                                    // A key the agent holds authenticates on its own:
                                    // `ssh` asks nothing, and there is nothing typed
                                    // for the window to capture.
                                    self.stage = Stage::Remote;
                                    let prompt = self.remote_prompt();
                                    self.printed.extend(prompt.as_bytes());
                                } else {
                                    self.stage = Stage::Password;
                                    self.ask_for_the_password();
                                }
                            } else {
                                self.printed.extend(b"one line of output\r\n");
                                self.printed.extend(MARK_EXIT);
                                if self.stage == Stage::Remote {
                                    // The **remote** shell answers with its own
                                    // prompt: `ssh` is still the command the local
                                    // shell is waiting for.
                                    let prompt = self.remote_prompt();
                                    self.printed.extend(prompt.as_bytes());
                                } else {
                                    self.stage = Stage::Shell;
                                    self.say_prompt();
                                }
                            }
                        }
                        0x08 | 0x7f => {
                            self.line.pop();
                        }
                        0x20..=0x7e => self.line.push(char::from(byte)),
                        _ => {}
                    }
                }
                Stage::Password => {
                    // `ssh` does **not** echo the answer: this is the whole reason
                    // the rows of the pane hold no password, and the reason the
                    // window's capture is gated on the echo being off.
                    match byte {
                        b'\r' | b'\n' => {
                            let answer = std::mem::take(&mut self.line);
                            self.printed.extend(b"\r\n");
                            if answer == ANSWER {
                                self.stage = Stage::Remote;
                                let prompt = self.remote_prompt();
                                self.printed.extend(prompt.as_bytes());
                            } else {
                                self.printed
                                    .extend(b"Permission denied, please try again.\r\n");
                                self.ask_for_the_password();
                            }
                        }
                        0x08 | 0x7f => {
                            self.line.pop();
                        }
                        0x20..=0x7e => self.line.push(char::from(byte)),
                        _ => {}
                    }
                }
            }
        }

        fn ask_for_the_password(&mut self) {
            let (user, host) = self
                .remote
                .clone()
                .unwrap_or_else(|| (USER.to_string(), HOST.to_string()));
            self.printed
                .extend(format!("{user}@{host}'s password:").as_bytes());
        }

        /// The running attempt's remote prompt, in the shape a real shell gives.
        fn remote_prompt(&self) -> String {
            match &self.remote {
                Some((user, host)) => format!("{user}@{host}:~$ "),
                None => format!("{USER}@{HOST}:~$ "),
            }
        }
    }

    /// The pane's program: the scripted shell above, behind the transport the
    /// window reads and writes through.
    struct LocalSsh {
        script: Arc<Mutex<Script>>,
    }

    impl Transport for LocalSsh {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut script = self.script.lock().expect("the script's lock");
            if script.printed.is_empty() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            let n = buf.len().min(script.printed.len());
            for byte in buf.iter_mut().take(n) {
                *byte = script.printed.pop_front().expect("a printed byte");
            }
            Ok(n)
        }

        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let mut script = self.script.lock().expect("the script's lock");
            for byte in bytes {
                script.receive(*byte);
            }
            Ok(bytes.len())
        }

        fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
            Ok(())
        }

        fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
            Ok(None)
        }

        /// The PTY answers this, and it is the platform half:
        /// echo is off only while `ssh` is asking.
        fn echo_is_off(&self) -> Option<bool> {
            Some(self.script.lock().expect("the script's lock").stage == Stage::Password)
        }

        fn fault(&mut self) -> Option<String> {
            None
        }

        /// A local shell: the offer exists precisely because this is the person's
        /// own machine and their own `ssh`.
        fn is_remote(&self) -> bool {
            false
        }
    }

    /// The vault's door, answered the moment it is asked: no panel, no person,
    /// and a synthetic master password.
    struct Assenting;

    impl VaultUnlocker for Assenting {
        fn ask(
            &self,
            path: &Path,
            what: Ask,
            last_error: Option<&str>,
        ) -> Result<UnlockAnswer, String> {
            self.ask_for(path, what, last_error, None)
        }

        fn ask_for(
            &self,
            _path: &Path,
            what: Ask,
            _last_error: Option<&str>,
            _reason: Option<&str>,
        ) -> Result<UnlockAnswer, String> {
            let master = Secret::new(MASTER);
            Ok(UnlockAnswer {
                master: master.clone(),
                repeat: matches!(what, Ask::Create).then(|| Secret::new(MASTER)),
            })
        }
    }

    // ── the window, its temporary profile, and the flow ─────────────────────

    /// One window over one scripted local shell, with everything it writes inside
    /// `profile` — the directories are the portable copy's own, so the scan at the
    /// end of a test is a scan of the profile the flow used.
    struct Flow {
        app: TerminalApp,
        profile: PathBuf,
        paths: emuterra_session::Paths,
        settings: emuterra_session::Settings,
        script: Arc<Mutex<Script>>,
    }

    impl Flow {
        /// A window at its shell's prompt, ready for the person to type.
        fn at_the_prompt(profile: &Path) -> Flow {
            let paths = emuterra_session::Paths::portable(profile);
            let mut settings = emuterra_session::Settings::default();
            // The scrollback's shape, narrowed so the pane's history really does go
            // **to a file** inside the profile: the schema's own floor for the hot
            // lines is 1 000, and a proof about "history … or any file" must not
            // rest on a spill that never happens. The four numbers are the ones
            // `crates/emuterra-ui/tests/terminal_limits.rs` uses for the same
            // reason.
            settings
                .set("terminal.scrollback_spill_lines", "8")
                .expect("the schema takes it");
            let mut config = emuterra_ui::session::config_from_settings(&settings, &paths);
            config.limits.scrollback_hot_lines = 4;
            config.limits.scrollback_block_lines = 4;
            config.limits.scrollback_memory_lines = 8;

            let script = Arc::new(Mutex::new(Script::at_the_prompt()));
            let session = emuterra_ui::session::Session::from_transport_with_config(
                Box::new(LocalSsh {
                    script: script.clone(),
                }),
                COLUMNS,
                ROWS,
                config,
            );
            let store = Arc::new(VaultStore::new(
                paths.vault_file(),
                emuterra_secrets::SERVICE_SSH,
                Arc::new(Assenting),
            ));
            let app = TerminalApp::with_session(
                "local",
                session,
                emuterra_termgpu::RenderMetrics::for_test(),
                emuterra_termgpu::Faces::single(a_font()),
                emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
                0,
                ChromeConfig::from_settings(&settings),
            )
            .with_settings(&settings)
            .with_settings_path(paths.settings_file())
            .with_macro_dir(paths.macros_dir(&settings))
            .with_connect_defaults(emuterra_ui::connect_dialog::Defaults::default())
            // **A real log file inside the profile.** The window's own sampler
            // writes it, so the scan's "no log holds the answer" is a sentence
            // about a file the flow wrote and not about one that stays empty.
            .with_rss_logging(Duration::from_millis(20), Some(a_log(&paths)))
            .with_host_source(emuterra_ui::host_details_dialog::HostSource {
                // The person's own `~/.ssh/config` is never read or written here:
                // the source names a file of this profile that does not exist.
                ssh_config: profile.join("ssh_config"),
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
                profile: profile.to_path_buf(),
                paths,
                settings,
                script,
            }
        }

        /// Every byte the program received — the control that says the person
        /// really did type the answer, and the reason the scan is worth anything.
        fn sent(&self) -> Vec<u8> {
            self.script.lock().expect("the script's lock").sent.clone()
        }

        fn typed(character: char) -> Key {
            Key {
                code: KeyCode::Char(character),
                shift: false,
                ctrl: false,
                alt: false,
            }
        }

        /// One key, through the window's own keyboard door.
        fn press(&mut self, key: Key) {
            if let Some(action) = self.app.press(key) {
                self.app.apply(action);
            }
        }

        /// Types a whole line and presses Enter, as the person does.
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

        /// Types text **without** the Enter: a field being edited, not a
        /// command being run — Enter here would press the panel's default
        /// button before the edit is finished.
        fn type_text(&mut self, text: &str) {
            for character in text.chars() {
                self.press(Self::typed(character));
            }
        }

        /// Runs frames until `ready` — bounded, because a test that waits for ever
        /// turns a failure into a hung suite.
        fn tick_until(&mut self, what: &str, mut ready: impl FnMut(&TerminalApp) -> bool) {
            let bound = Instant::now() + Duration::from_secs(5);
            while Instant::now() < bound {
                if ready(&self.app) {
                    return;
                }
                self.app.tick();
                std::thread::sleep(Duration::from_millis(5));
            }
            panic!("{what}");
        }

        /// Types a command that is not `ssh` and then `ssh root@192.0.2.10`, and
        /// waits until the window has the password prompt on the screen.
        fn type_the_ssh_command(&mut self) {
            self.type_a_line("ls");
            self.tick_until("the shell finished the plain command", |app| {
                let pane = app.active_session().expect("the local pane");
                pane.terminal()
                    .grid()
                    .commands()
                    .iter()
                    .any(|command| command.text == "ls" && command.exit == Some(0))
            });
            self.type_a_line(&format!("ssh {USER}@{HOST}"));
            self.tick_until("ssh is asking for its password", |app| {
                let pane = app.active_session().expect("the local pane");
                let grid = pane.terminal().grid();
                grid.viewport_row_text(grid.cursor().row).trim_end()
                    == format!("{USER}@{HOST}'s password:")
            });
            // **No extra frame, on purpose**. The person types the answer the
            // moment the prompt is on the screen, and a tick here would be a
            // test-only wait that lets the window arm its capture late and hides
            // the race. The keystroke itself has to arm the capture against the
            // grid as it stands — see
            // `crates/emuterra-ui/src/app/keyboard/mod.rs`'s `Action::Write`.
        }

        /// Types the answer at the prompt, and runs frames until the offer stands
        /// on the screen **saying the password was captured**.
        fn type_the_answer_and_wait_for_the_offer(&mut self) {
            self.type_a_line(ANSWER);
            self.tick_until("the offer is on the screen", |app| {
                app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
            });
            let said = self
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
                "the offer says a password was captured, so the flow below is about a \
                 real captured answer and not about nothing: {said}"
            );
        }

        /// The remote shell prints `lines` lines and its prompt again, so the rows
        /// around the password prompt are pushed into the history — and into the
        /// profile's spill file.
        fn remote_output(&mut self, lines: usize) {
            let mut script = self.script.lock().expect("the script's lock");
            for index in 0..lines {
                script
                    .printed
                    .extend(format!("remote output {index}\r\n").as_bytes());
            }
            script
                .printed
                .extend(format!("{USER}@{HOST}:~$ ").as_bytes());
            drop(script);
            for _ in 0..6 {
                self.app.tick();
            }
        }

        /// The person leaves the remote session: the running `ssh` finishes with a
        /// zero status and the **local** shell's prompt comes back, so the attempt
        /// whose prompt took the answer has ended — and an offer that was never
        /// asked of the person can never be asked again.
        fn leave_the_remote_session(&mut self) {
            let mut script = self.script.lock().expect("the script's lock");
            script.stage = Stage::Shell;
            script.remote = None;
            script.printed.extend(MARK_EXIT);
            script.printed.extend(b"\r\n");
            script.say_prompt();
            drop(script);
            for _ in 0..6 {
                self.app.tick();
            }
        }

        /// Types an `ssh` that authenticates **with a key**: the remote prompt
        /// arrives directly, no password prompt is ever shown, and the window's
        /// capture has nothing to refill the slot with.
        fn type_a_key_auth_ssh(&mut self, host: &str) {
            self.script.lock().expect("the script's lock").key_auth = true;
            self.type_a_line(&format!("ssh {USER}@{host}"));
        }

        /// What the open panel's rows say, in one string.
        fn modal_text(&self) -> String {
            self.app
                .modal_rows()
                .iter()
                .map(|row| row.text())
                .collect::<Vec<_>>()
                .join(" / ")
        }

        /// Presses the open panel's button with that key, through the same door a
        /// click uses.
        fn press_button(&mut self, key: &str) {
            let ordinal = self
                .app
                .modal_buttons()
                .into_iter()
                .find(|(_, _, label)| label.as_str() == key)
                .map(|(ordinal, _, _)| ordinal)
                .unwrap_or_else(|| panic!("the panel has no `{key}` button"));
            assert_eq!(
                self.app.modal_button_press(ordinal).as_deref(),
                Some(key),
                "the button answers with its own key"
            );
        }

        /// The frames a person takes to read the question and answer it.
        ///
        /// The real window runs sixty of them a second, and the captured password
        /// has to outlive them: an offer that says *the password was captured* and
        /// then forgets the answer before the press is a promise the window does
        /// not keep, and no test that pressed the button in the same frame as the
        /// offer would ever see it.
        fn the_person_reads_it(&mut self) {
            for _ in 0..30 {
                self.app.tick();
                // The frame's own sampler, run the way the draw path runs it: the
                // profile's log file gets the lines the scan then reads.
                self.app.perf.record_frame(Duration::from_millis(1));
                self.app.log_rss();
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// Runs frames until the vault file exists **and its bytes have stopped
        /// changing**. The window writes it on a worker thread, and that thread's
        /// own order is `prepare` (which creates an empty vault) and then `set`
        /// (which rewrites it through an atomic rename), so the honest wait is for
        /// the write to settle and not for the first byte of a file.
        fn wait_for_the_vault(&mut self) -> bool {
            let bound = Instant::now() + Duration::from_secs(5);
            let mut previous: Option<Vec<u8>> = None;
            while Instant::now() < bound {
                self.app.tick();
                let now = std::fs::read(self.paths.vault_file()).ok();
                if let Some(bytes) = &now {
                    if previous.as_deref() == Some(bytes.as_slice()) {
                        return true;
                    }
                }
                previous = now;
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        }

        /// The macro store of the profile, which is `emt macro …`'s own store
        /// over the same directory.
        fn macros(&self) -> emuterra_session::macros::MacroStore {
            emuterra_session::macros::MacroStore::new(self.paths.macros_dir(&self.settings))
        }

        /// Every file under the profile that holds `needle` in its bytes, and the
        /// files the scan could not read.
        ///
        /// The unreadable ones are **named** rather than skipped: the pane's
        /// history file is held open and locked by the running session — the same
        /// fact `crates/emuterra-ui/tests/terminal_limits.rs` works around — and a
        /// scan that quietly ignored a file would be a scan that could miss the
        /// password in it. A test therefore says which files it could not read, and
        /// reads that history back through the product's own reader instead.
        fn profile_holding(&self, needle: &str) -> (Vec<PathBuf>, Vec<PathBuf>) {
            let mut found = Vec::new();
            let mut unreadable = Vec::new();
            let mut walk = vec![self.profile.clone()];
            while let Some(dir) = walk.pop() {
                let entries = match std::fs::read_dir(&dir) {
                    Ok(entries) => entries,
                    Err(why) => panic!("{} is not readable: {why}", dir.display()),
                };
                for entry in entries {
                    let path = entry.expect("an entry").path();
                    if path.is_dir() {
                        walk.push(path);
                        continue;
                    }
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            if contains(&bytes, needle.as_bytes()) {
                                found.push(path);
                            }
                        }
                        Err(_) => unreadable.push(path),
                    }
                }
            }
            found.sort();
            unreadable.sort();
            (found, unreadable)
        }

        /// The profile's files that hold the answer, with the scan's own honesty
        /// checked: the **only** file the walk may not open is the pane's history
        /// file inside `scrollback/`, which the session holds open and locked, and
        /// every test that uses this reads that history back through the product's
        /// own reader.
        fn profile_leaks(&self) -> Vec<PathBuf> {
            let (leaked, unreadable) = self.profile_holding(ANSWER);
            let spill_dir = self.paths.scrollback_dir();
            assert!(
                unreadable.iter().all(|path| path.starts_with(&spill_dir)),
                "the scan skipped files that are not the pane's history: {:?}",
                unreadable
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect::<Vec<_>>()
            );
            leaked
        }
    }

    /// Whether `haystack` holds `needle`.
    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
    }

    fn a_font() -> fontdue::Font {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
    }

    /// The profile's own log file — `logs/emuterra.log`, the place the program's
    /// own writer puts its lines.
    fn a_log(paths: &emuterra_session::Paths) -> std::fs::File {
        std::fs::create_dir_all(paths.logs_dir()).expect("the profile's log directory");
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(paths.logs_dir().join("emuterra.log"))
            .expect("the profile's log file")
    }

    /// The bytes of every step of a macro, in the file's own text form — the
    /// projection that holds the keys **and** a wait's text, a call's name and a
    /// pause's reason, escaped exactly as the file is written.
    fn macro_text(macro_: &emuterra_session::macros::Macro) -> String {
        emuterra_session::macros::macro_text(macro_)
    }

    // ── criterion 1 ─────────────────────────────────────────────────────────

    /// The person is recording a macro, types `ssh`, answers the password prompt,
    /// lets the session carry on until the rows around the prompt have gone into
    /// the pane's history and into its spill file, and then refuses the offer with
    /// **Never for this host** — the answer that writes a real settings file and
    /// stores nothing. Then the answer is looked for in every place the window can
    /// put bytes: the macro's steps and its file, the pane's live rows, the whole
    /// history as the product reads it back **including the blocks that live in the
    /// profile's history file** (the file itself is held locked by the running
    /// pane, and the walk names it rather than skipping it), the command history
    /// the Commands page lists, the window's own log file, the status strip, and
    /// **every byte of every file of the profile**.
    #[test]
    fn the_captured_password_is_never_present_in_a_macro_log_history_or_file() {
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let mut flow = Flow::at_the_prompt(dir.path());

        assert!(
            flow.app.start_recording("the-day"),
            "the recording starts: {}",
            flow.app.note()
        );

        flow.type_the_ssh_command();
        flow.type_the_answer_and_wait_for_the_offer();
        flow.remote_output(40);
        flow.the_person_reads_it();

        // **The controls.** The person really did send the answer, the recording
        // really did outlive the prompt, the profile really does hold a log file,
        // and the offer really did say the password was captured — without these,
        // a clean scan would prove nothing.
        let sent = flow.sent();
        assert!(
            contains(&sent, ANSWER.as_bytes()),
            "the answer was typed, so the scan has something to find"
        );
        assert!(
            flow.app.is_recording(),
            "the recording was still running when the person answered the offer"
        );
        let log = flow.paths.logs_dir().join("emuterra.log");
        assert!(
            std::fs::metadata(&log).is_ok_and(|meta| meta.len() > 0),
            "the window wrote its own log file, so the scan reads a log and not an \
             empty path: {}",
            log.display()
        );

        // The refusal writes `ssh.typed_ssh_never_hosts` into the profile's
        // `settings.toml` — an ordinary file the flow really does write.
        flow.press_button(emuterra_ui::typed_ssh_offer::NEVER);
        for _ in 0..3 {
            flow.app.tick();
        }
        assert!(
            flow.paths.settings_file().exists(),
            "the never-list was written to the profile's settings file"
        );

        // 1. **the macro** — its steps as the window wrote them, and the file.
        assert!(
            flow.app.stop_recording(),
            "the recording was saved: {}",
            flow.app.note()
        );
        let store = flow.macros();
        let recorded = store.load("the-day").expect("the macro was written");
        let text = macro_text(&recorded);
        assert!(
            !text.contains(ANSWER),
            "the macro holds the answer:\n{text}"
        );
        let macro_file = store.path_for("the-day").expect("a legal name");
        assert!(
            !contains(
                &std::fs::read(&macro_file).expect("the macro file"),
                ANSWER.as_bytes()
            ),
            "the macro file holds the answer"
        );
        // and the typed command **is** in it — the recording works, it is only the
        // answer that stays out of it
        assert!(
            text.contains(&format!("ssh {USER}@{HOST}")),
            "the recording holds what the person typed at the shell: {text}"
        );

        // 2. **the history** — the rows of the live screen, the whole scrollback
        // as the product reads it back, and the file it spills to.
        let pane = flow.app.active_session().expect("the local pane");
        let grid = pane.terminal().grid();
        for row in 0..ROWS {
            let line = grid.row_text(row);
            assert!(!line.contains(ANSWER), "row {row} of the screen: {line}");
        }
        let history = grid.scrollback_text();
        assert!(
            !history.contains(ANSWER),
            "the pane's history holds the answer:\n{history}"
        );
        let spilled = pane
            .terminal()
            .scrollback()
            .spill_path()
            .expect("the history really did go to a file inside the profile")
            .to_path_buf();
        assert!(
            spilled.starts_with(&flow.profile),
            "the history file is the profile's own: {}",
            spilled.display()
        );

        // 3. **the command history** the Commands page lists.
        for command in grid.commands() {
            assert!(
                !command.text.contains(ANSWER),
                "the command history holds the answer: {}",
                command.text
            );
        }

        // 4. **the status strip** and whatever the window says about the recording.
        assert!(!flow.app.note().contains(ANSWER), "{}", flow.app.note());

        // 5. **every file of the profile**, and no vault at all: the person
        // refused, so nothing was stored anywhere. The one file the scan cannot
        // open is the pane's own history file — the session holds it locked — and
        // that history was read back through the product's reader in step 2.
        assert!(
            flow.profile_leaks().is_empty(),
            "the answer reached a file of the profile"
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

    // ── criterion 2 ─────────────────────────────────────────────────────────

    /// Three answers to the same offer, in three separate windows over three
    /// separate temporary profiles:
    ///
    /// * **Not now** — the offer is closed and the answer is dropped: there is no
    ///   vault file at all, and no file of the profile holds the answer;
    /// * **Save**, then *Cancel* on the prefilled host form — the form was closed
    ///   without saving the host, so the answer is dropped with it;
    /// * **Save**, then the host form submitted — the vault holds the answer under
    ///   the host's own key, the vault **file** does not hold it (it is
    ///   ciphertext), and no other file of the profile does either. The vault does
    ///   not exist until that last press: the two earlier scenarios say what
    ///   "only after Save" excludes.
    #[test]
    fn the_captured_password_is_stored_only_in_the_encrypted_vault_and_only_after_save() {
        // --- Not now: nothing is stored anywhere -----------------------------
        {
            let dir = tempfile::tempdir().expect("an isolated temporary profile");
            let mut flow = Flow::at_the_prompt(dir.path());
            flow.type_the_ssh_command();
            flow.type_the_answer_and_wait_for_the_offer();
            assert!(
                !flow.paths.vault_file().exists(),
                "the vault is not opened by the offer, only by a save"
            );
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::typed_ssh_offer::NOT_NOW);
            for _ in 0..3 {
                flow.app.tick();
            }
            assert!(!flow.paths.vault_file().exists(), "*Not now* wrote a vault");
            assert!(
                flow.profile_leaks().is_empty(),
                "*Not now* left the answer in a file of the profile"
            );
        }

        // --- Save, then Cancel the host form: nothing is stored ---------------
        {
            let dir = tempfile::tempdir().expect("an isolated temporary profile");
            let mut flow = Flow::at_the_prompt(dir.path());
            flow.type_the_ssh_command();
            flow.type_the_answer_and_wait_for_the_offer();
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
            assert_eq!(
                flow.app.modal_purpose(),
                Some(emuterra_ui::modal::ModalPurpose::Connect),
                "*Save* opens the host form"
            );
            assert!(
                !flow.paths.vault_file().exists(),
                "the form alone stores nothing — the person has not saved the host"
            );
            flow.press_button(emuterra_ui::connect_dialog::CANCEL);
            for _ in 0..3 {
                flow.app.tick();
            }
            assert!(
                !flow.paths.vault_file().exists(),
                "cancelling the form wrote a vault"
            );
            assert!(
                !flow.paths.bookmarks_file().exists(),
                "cancelling the form wrote a bookmark"
            );
            assert!(
                flow.profile_leaks().is_empty(),
                "the cancelled form left the answer in a file of the profile"
            );
        }

        // --- Save, and the form submitted: the vault, and only the vault -------
        {
            let dir = tempfile::tempdir().expect("an isolated temporary profile");
            let mut flow = Flow::at_the_prompt(dir.path());
            flow.type_the_ssh_command();
            flow.type_the_answer_and_wait_for_the_offer();
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
            flow.the_person_reads_it();
            flow.press_button(emuterra_ui::connect_dialog::CONNECT);

            assert!(
                flow.wait_for_the_vault(),
                "the saved host's password never reached the vault — the window says: {}",
                flow.app.note()
            );
            // No host is dialled: the window has no connector, and that is the
            // honest answer the strip carries.
            assert!(
                flow.app.note().contains("192.0.2.10"),
                "the strip names the host the connect was asked for: {}",
                flow.app.note()
            );

            // The bookmark is there, and it holds no password.
            let bookmarks = emuterra_session::bookmarks::BookmarkStore::with_settings(
                flow.paths.bookmarks_file(),
                flow.paths.settings_file(),
            )
            .load()
            .expect("the bookmark file reads back");
            assert_eq!(
                bookmarks
                    .iter()
                    .map(|bookmark| (bookmark.name.as_str(), bookmark.hostname.as_str()))
                    .collect::<Vec<_>>(),
                vec![(HOST, HOST)],
                "the form saved the host it was prefilled with"
            );

            // The vault holds the answer, under the host's own key.
            //
            // The vault **file** can be on the disk before the **entry** is in
            // it (the vault is created, then the answer is added), so a quiet
            // file is not yet a written answer: under load the two can be more
            // than one poll apart. The read therefore waits for the **entry**,
            // with a fresh reader each time, so it reads what is on the disk.
            let key = SecretKey::ssh(HOST, 22, USER);
            let open = || -> Arc<dyn SecretStore> {
                Arc::new(VaultStore::new(
                    flow.paths.vault_file(),
                    emuterra_secrets::SERVICE_SSH,
                    Arc::new(Assenting),
                ))
            };
            let bound = Instant::now() + Duration::from_secs(10);
            let (reader, stored) = loop {
                let reader = open();
                if reader.prepare_existing().is_ok() {
                    if let Ok(Some(stored)) = reader.get(&key) {
                        break (reader, Some(stored));
                    }
                }
                if Instant::now() >= bound {
                    break (reader, None);
                }
                flow.app.tick();
                std::thread::sleep(Duration::from_millis(20));
            };
            let stored = stored.expect("an entry: the vault never held the host's answer");
            assert_eq!(stored.expose(), ANSWER, "the vault's entry");
            assert_eq!(
                reader.list().expect("the listing"),
                vec![key],
                "the vault holds that one key and nothing else"
            );

            // Every file of the profile — the vault **included** — holds no
            // plaintext: the only place the answer exists is inside the encrypted
            // file, which the lines above read back with the master password.
            assert!(
                flow.profile_leaks().is_empty(),
                "the answer is in plain files of the profile"
            );
        }
    }

    // ── the bound lifetime ──────────────────────────────────────────────────

    /// **The window's own rule**: the captured answer is only ever presented,
    /// and only ever stored, for the target whose prompt took it.
    ///
    /// Two attempts in **one pane**:
    ///
    /// * the first types its answer at `192.0.2.10`'s prompt, and before the
    ///   remote prompt is on the screen **another panel** takes the scene —
    ///   `maybe_offer_typed_ssh` refuses while a modal is open — and then the
    ///   person leaves the remote session and takes the panel down: that offer
    ///   was never asked and can never be asked;
    /// * the second dials `192.0.2.11` and authenticates **with a key**: no
    ///   prompt appears, the capture never refills, and the first attempt's
    ///   answer is what the slot holds when this offer opens.
    ///
    /// The second host's offer must name the second host and say nothing about a
    /// captured password, and saving it must write the **bookmark** and **no
    /// vault at all**: the window does not rename one host's password into
    /// another host's key. Without the binding this window is red — the offer
    /// claims the captured password and the vault comes up holding `192.0.2.11`
    /// with `192.0.2.10`'s answer inside it.
    #[test]
    fn two_attempts_in_one_pane_present_only_the_answer_their_own_prompt_took() {
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let mut flow = Flow::at_the_prompt(dir.path());

        // --- attempt one: the answer is taken while a panel holds the scene ----
        flow.type_the_ssh_command();
        flow.type_a_line(ANSWER);
        assert!(
            flow.app.open_command_palette(),
            "the panel that blocks the offer opens"
        );
        // The person's pause. The remote prompt arrives inside it, the window
        // takes the answer into the slot — and the offer is refused on every
        // frame, because the palette owns the screen.
        flow.the_person_reads_it();
        assert!(flow.app.modal_is_open(), "the panel still holds the screen");
        assert_ne!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer),
            "the blocked attempt's offer never opened"
        );

        // The attempt that produced the answer is over, and its unoffered
        // question is gone with it.
        flow.leave_the_remote_session();

        // The panel comes down. It is neither the offer's panel nor the host
        // form, so nothing the person typed is answered here.
        flow.app.close_modal();
        assert!(!flow.app.modal_is_open(), "the panel closed");

        // --- attempt two: a key authenticates, and no prompt is ever shown ----
        flow.type_a_key_auth_ssh(HOST2);
        flow.tick_until("the second host's offer is on the screen", |app| {
            app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
        });

        // **What the offer offers.** It names the second host, and its rows
        // carry the plain question: the answer typed at the first host's prompt
        // is not this host's captured password, and the popup says so.
        let title = flow.app.modal_title().to_string();
        assert!(
            title.contains(&format!("{USER}@{HOST2}")),
            "the offer names the second host as its subject: {title}"
        );
        let said = flow.modal_text();
        assert!(
            said.contains(
                emuterra_session::tr!("typed-ssh-offer.explanation")
                    .trim_end_matches('?')
                    .trim_end()
            ),
            "the second host's offer carries the plain question: {said}"
        );
        assert!(
            !said.contains(
                emuterra_session::tr!("typed-ssh-offer.password-explanation")
                    .trim_end_matches('?')
                    .trim_end()
            ),
            "the second host's offer claims the first host's captured password: {said}"
        );

        // --- Save the second host: the bookmark, and the vault stays absent ----
        flow.the_person_reads_it();
        flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
        assert_eq!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::Connect),
            "*Save* opens the host form"
        );
        flow.the_person_reads_it();
        flow.press_button(emuterra_ui::connect_dialog::CONNECT);

        // The vault's own settle window passes with no vault: the save spawned
        // no worker at all, because nothing in the slot belongs to this host.
        assert!(
            !flow.wait_for_the_vault(),
            "the first host's password was stored under the second host's key"
        );
        assert!(
            !flow.paths.vault_file().exists(),
            "the second host's save wrote a vault with nothing captured in it"
        );

        // The bookmark **was** saved — the person saved the host, and only the
        // password that is not this host's is refused.
        let bookmarks = emuterra_session::bookmarks::BookmarkStore::with_settings(
            flow.paths.bookmarks_file(),
            flow.paths.settings_file(),
        )
        .load()
        .expect("the bookmark file reads back");
        assert_eq!(
            bookmarks
                .iter()
                .map(|bookmark| (bookmark.name.as_str(), bookmark.hostname.as_str()))
                .collect::<Vec<_>>(),
            vec![(HOST2, HOST2)],
            "the form saved the host it was prefilled with"
        );

        // And the first host's answer reached no file of this profile: it was
        // dropped, and it was never stored anywhere in it.
        assert!(
            flow.profile_leaks().is_empty(),
            "the dropped answer reached a file of the profile"
        );
    }

    /// **The other half of the same rule**: the answer reaches the vault only
    /// under the target it was typed for, and an **edit** of the prefilled form
    /// is a different target. The person answers `192.0.2.10`'s prompt, takes
    /// *Save*, then changes the form's **Host** field to `192.0.2.11` and
    /// submits. The host they named is saved; the first host's password is not
    /// renamed into the second host's key — the vault stays absent.
    ///
    /// The edit goes through the keyboard's own door: `Ctrl+A` selects the
    /// field's text and the typed characters replace the selection, exactly as
    /// in the quick-connect row.
    #[test]
    fn saving_under_an_edited_host_never_carries_the_captured_password() {
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let mut flow = Flow::at_the_prompt(dir.path());

        flow.type_the_ssh_command();
        flow.type_the_answer_and_wait_for_the_offer();
        flow.the_person_reads_it();
        flow.press_button(emuterra_ui::typed_ssh_offer::SAVE_OFFER);
        assert_eq!(
            flow.app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::Connect),
            "*Save* opens the host form"
        );

        // The person edits the Host field: the form opens with the keyboard on
        // its first focusable row, which is the host (`connect_dialog`).
        let select_all = Key {
            code: KeyCode::Char('a'),
            shift: false,
            ctrl: true,
            alt: false,
        };
        flow.press(select_all);
        flow.type_text(HOST2);
        let host_value = flow
            .app
            .modal_rows()
            .iter()
            .find_map(|row| match row {
                emuterra_ui::modal::ModalRow::Input { key, field, .. }
                    if key == emuterra_ui::connect_dialog::HOST =>
                {
                    Some(field.value().to_string())
                }
                _ => None,
            })
            .expect("the form has its host row");
        assert_eq!(host_value, HOST2, "the host field carries the edit");

        flow.press_button(emuterra_ui::connect_dialog::CONNECT);

        // **The proof.** The edited host is saved, and no vault is written:
        // the answer belongs to the host that was on the form when the prompt
        // took it, not to the one the person typed afterwards.
        assert!(
            !flow.wait_for_the_vault(),
            "the captured password followed the edit into another host's key"
        );
        assert!(
            !flow.paths.vault_file().exists(),
            "the edited save wrote a vault with nothing in it to keep"
        );
        let bookmarks = emuterra_session::bookmarks::BookmarkStore::with_settings(
            flow.paths.bookmarks_file(),
            flow.paths.settings_file(),
        )
        .load()
        .expect("the bookmark file reads back");
        assert_eq!(
            bookmarks
                .iter()
                .map(|bookmark| bookmark.hostname.as_str())
                .collect::<Vec<_>>(),
            vec![HOST2],
            "the person's edit is the host that was saved"
        );
        assert!(
            flow.profile_leaks().is_empty(),
            "the refused answer reached a file of the profile"
        );
    }

    /// The window's own tick is what used to notice `ssh.exe`'s prompt, so a person
    /// who typed the second the prompt appeared was answered a frame **later** than
    /// the keystroke: the bytes went to the PTY and to the macro recorder, and the
    /// capture buffered nothing. The offer then said *no password was captured* for a
    /// login that had just typed one — and the ConPTY proof hid it by ticking once
    /// before it answered.
    ///
    /// This is the portable half of that proof (the ConPTY half is
    /// `windows_shell::the_typed_ssh_offer_opens_over_a_real_conpty_and_saves_the_vault`,
    /// which now types without the extra frame): the answer is written as **one**
    /// `Action::Write`, the shape a paste from the context menu takes, straight after
    /// the row is on the grid and before any `tick`.
    #[test]
    fn the_answer_typed_the_moment_the_prompt_is_painted_is_captured() {
        let dir = tempfile::tempdir().expect("an isolated temporary profile");
        let mut flow = Flow::at_the_prompt(dir.path());
        flow.type_the_ssh_command();
        // **No `app.tick()` here.** `type_the_ssh_command` returns as soon as the
        // prompt row is on the grid, which is the frame the person is looking at.
        assert!(
            !flow.app.typed_ssh_capture_armed(),
            "a frame already armed the capture, so this test measures the tick and \
             not the keystroke"
        );
        let mut bytes = ANSWER.as_bytes().to_vec();
        bytes.push(b'\r');
        flow.app.apply(emuterra_ui::app::Action::Write(bytes));
        flow.tick_until("the offer is on the screen", |app| {
            app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer)
        });
        assert!(
            flow.modal_text().contains(
                emuterra_session::tr!("typed-ssh-offer.password-explanation")
                    .trim_end_matches('?')
                    .trim_end()
            ),
            "the offer does not say the password was captured, so the bytes typed at \
             the prompt were never armed against the grid: {}",
            flow.modal_text()
        );
    }
}

// ── the Windows route: the echoed command behind a real login banner ─────────

/// The three routes the window has for finding the typed command line are
/// `crates/emuterra-ui/src/app/modals/hosts.rs` — the `OSC 133` shell marks, the
/// PTY's foreground process, and, behind `cfg!(windows)`, a scan of the pane's
/// own rows. The first two are dead on a stock Windows box (`cmd.exe` and
/// PowerShell print no marks, and `crates/emuterra-ptyx/src/windows.rs` answers
/// neither `foreground_command_line` nor `echo_is_off`), so the whole detection
/// is the row scan. It read **the eight rows above the cursor**, and a real login
/// is longer than eight rows:
///
/// ```text
/// C:\Users\demo> ssh tester@127.0.0.1        ← the row the window must find
/// Warning: Permanently added '127.0.0.1' …   ← ssh.exe's own line
/// tester@127.0.0.1's password:               ← echo off; the answer goes in here
/// *****************************************  ←
/// *   message of the day, a dozen lines     *  ← the banner the host prints
/// *****************************************  ←
/// Last login: Mon Nov  9 10:00:00 2026 …
/// tester@demo:~$                              ← the cursor row
/// ```
///
/// The command row is about seventeen rows above the cursor, so eight never
/// reached it — and with a banner longer than the pane the row is not on the
/// screen any more at all, it is in the scrollback. The symptom is intermittent
/// and host-dependent, exactly the shape of the report: a bare host with no MOTD
/// is found, a host with one is not.
///
/// ## Why these tests are portable
///
/// The scan is a function of a [`emuterra_termcore::Grid`], and a grid is fed by
/// the product's own VT parser from bytes. `cfg!(windows)` gates the **call** to
/// the scan, not the scan, so the rows are the same rows on any platform and this
/// proof does not need a Windows runner. The Windows runtime proof — a real ConPTY
/// pane, a real `ssh.exe` and a real loopback server — is
/// `crates/emuterra-ui/tests/windows_shell.rs`'s
/// `the_typed_ssh_offer_opens_over_a_real_conpty`.
mod the_windows_rows {
    use emuterra_termcore::Terminal;
    use emuterra_ui::typed_ssh_offer::{
        windows_command_from_grid, windows_command_from_grid_since,
    };

    const COLS: u16 = 100;
    const ROWS: u16 = 24;
    const HOST: &str = "127.0.0.1";
    const USER: &str = "tester";
    /// The command as `cmd.exe` echoes it, without its prompt.
    const COMMAND: &str = "ssh tester@127.0.0.1";

    /// A screen that holds `lines`, fed to the parser as one stream.
    ///
    /// The **last** line is left unterminated, so the cursor sits at its end:
    /// that is the row the offer's success gate reads, and a transcript that
    /// ended with `\r\n` would park the cursor on an empty row and the offer
    /// would fail for a reason that has nothing to do with the scan.
    fn a_screen(lines: &[String]) -> Terminal {
        let mut terminal = Terminal::new(COLS, ROWS);
        let mut stream = String::new();
        for line in &lines[..lines.len() - 1] {
            stream.push_str(line);
            stream.push_str("\r\n");
        }
        stream.push_str(lines.last().expect("the cursor's row is the last line"));
        terminal.advance(stream.as_bytes());
        terminal
    }

    /// The login transcript of this shape: `dir` first — a command that is
    /// **not** the one being offered, and the reason the scan must take the newest
    /// match and not the first it meets — then the `ssh`, then `ssh.exe`'s own two
    /// lines, then a banner of `banner` lines, the last-login line and the remote
    /// prompt.
    fn a_login(banner: usize) -> Vec<String> {
        let mut lines = vec![
            "C:\\Users\\demo> dir".to_string(),
            " Volume in drive C has no label.".to_string(),
            " Directory of C:\\Users\\demo".to_string(),
            String::new(),
            format!("C:\\Users\\demo> {COMMAND}"),
        ];
        lines.extend(a_login_after_the_command(banner));
        lines
    }

    /// Everything an `ssh` login prints **after** its echoed command row: the two
    /// `ssh.exe` lines, the banner, the last-login line and the remote prompt.
    ///
    /// It is a function of its own because the bound test needs the same long tail
    /// **without** a command row in it — a tail that carried a second `ssh` would
    /// be found from a distance that has nothing to do with the ceiling.
    fn a_login_after_the_command(banner: usize) -> Vec<String> {
        let mut lines = vec![
            format!("Warning: Permanently added '{HOST}' (ED25519) to the list of known hosts."),
            format!("{USER}@{HOST}'s password:"),
            "* * * * * * * * * * * * * * * * * * * * * * * * * * * * *".to_string(),
        ];
        for index in 0..banner {
            lines.push(format!(
                "  demo banner line {index}: the port is open, the disk is full"
            ));
        }
        lines.push("* * * * * * * * * * * * * * * * * * * * * * * * * * * * *".to_string());
        lines.push("Last login: Mon Nov  9 10:00:00 2026 from 127.0.0.1".to_string());
        lines.push(format!("{USER}@demo:~$ "));
        lines
    }

    /// **The reported bug.** A twelve-line MOTD puts the echoed command about
    /// seventeen rows above the cursor — further than the scan could reach.
    #[test]
    fn the_command_behind_a_login_banner_is_the_one_the_scan_must_reach() {
        let lines = a_login(12);
        let command_row = lines
            .iter()
            .rposition(|line| line.contains(COMMAND))
            .expect("the command is on the screen");
        let screen = a_screen(&lines);
        let distance = usize::from(screen.grid().cursor().row) - command_row;
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(COMMAND),
            "the echoed command is {distance} rows above the cursor and the scan has to \
             reach it; the pane holds {} history rows",
            screen.grid().scrollback_len()
        );
    }

    #[test]
    fn an_incremental_scan_finds_the_command_row_that_just_moved_up() {
        let mut screen = Terminal::new(COLS, ROWS);
        screen.advance(format!("C:\\Users\\demo> {COMMAND}").as_bytes());
        let grid = screen.grid();
        let last_position = grid.scrollback_len() + usize::from(grid.cursor().row);

        screen.advance(b"\r\nWarning: banner\r\nroot@demo's password:");
        assert_eq!(
            windows_command_from_grid_since(screen.grid(), Some(last_position)).as_deref(),
            Some(COMMAND)
        );
    }

    #[test]
    fn an_incremental_scan_rechecks_the_row_before_the_last_cursor_position() {
        let mut screen = Terminal::new(COLS, ROWS);
        screen.advance(b"banner one\r\nbanner two\r\nbanner three\r\nbanner four\r\n");
        screen.advance(format!("C:\\Users\\demo> {COMMAND}\r\n").as_bytes());
        let grid = screen.grid();
        let last_position = grid.scrollback_len() + usize::from(grid.cursor().row);

        screen.advance(b"remote banner\r\nroot@demo:~$");
        assert_eq!(
            windows_command_from_grid_since(screen.grid(), Some(last_position)).as_deref(),
            Some(COMMAND)
        );
    }

    /// **The same bug's second half**: a banner longer than the pane pushes the
    /// command row off the screen entirely, and from there the scan reads the
    /// scrollback — the rows the person scrolled past, not the rows it can see.
    #[test]
    fn a_command_that_scrolled_out_of_the_viewport_is_still_found() {
        let screen = a_screen(&a_login(40));
        // **The control**: the command row really is off the visible screen, or
        // this test would be a second copy of the one above.
        let visible: Vec<String> = (0..ROWS)
            .map(|row| screen.grid().viewport_row_text(row))
            .collect();
        assert!(
            visible.iter().all(|row| !row.contains(COMMAND)),
            "the command is still on the screen, so nothing scrolled away: {visible:?}"
        );
        assert!(
            screen.grid().scrollback_len() > 0,
            "and the pane holds no history at all"
        );
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(COMMAND),
            "the command lives in the scrollback and the scan has to read it there"
        );
    }

    /// **The order, and the negative.** The newest row that parses wins: the
    /// `dir` above the `ssh` is the ordinary shape of a real session, and a scan
    /// that walked forwards would offer the wrong host. A screen with no `ssh` at
    /// all answers **nothing** — a path, a listing and a prompt line do not
    /// become a host.
    #[test]
    fn the_newest_row_that_parses_wins_and_an_empty_screen_parses_to_nothing() {
        let screen = a_screen(&a_login(2));
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(COMMAND),
            "the `dir` row is above the `ssh` row and is not the answer"
        );

        let plain = a_screen(&[
            "C:\\Users\\demo> cd Documents\\git".to_string(),
            "C:\\Users\\demo> dir".to_string(),
            " Volume in drive C has no label.".to_string(),
            "C:\\Users\\demo> ".to_string(),
        ]);
        assert_eq!(
            windows_command_from_grid(plain.grid()),
            None,
            "a pane with no typed ssh must not invent one"
        );
    }

    /// Only a test that calls the grid function with two distinct SSH rows can see
    /// that, and this is it: the pane holds the host that was tried and left, and below
    /// it the host that is up.
    #[test]
    fn two_ssh_rows_in_the_viewport_answer_the_newest_one() {
        let stale = "ssh tester@192.0.2.10";
        let current = "ssh tester@192.0.2.11";
        let screen = a_screen(&[
            format!("C:\\Users\\demo> {stale}"),
            "tester@192.0.2.10's password:".to_string(),
            "Permission denied, please try again.".to_string(),
            "C:\\Users\\demo> exit".to_string(),
            "C:\\Users\\demo> dir".to_string(),
            format!("C:\\Users\\demo> {current}"),
            "Warning: Permanently added '192.0.2.11' (ED25519) to the list of known \
             hosts."
                .to_string(),
            "tester@192.0.2.11's password:".to_string(),
            "Last login: Mon Nov  9 10:00:00 2026 from 127.0.0.1".to_string(),
            "tester@demo:~$ ".to_string(),
        ]);
        // **The control**: both rows are on the visible screen, so this is about the
        // order the viewport is walked in and not about the history walk.
        let visible: Vec<String> = (0..ROWS)
            .map(|row| screen.grid().viewport_row_text(row))
            .collect();
        assert!(
            visible.iter().any(|row| row.contains(stale))
                && visible.iter().any(|row| row.contains(current)),
            "one of the two commands is not in the viewport, so nothing is being \
             proved about its order: {visible:?}"
        );
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(current),
            "the scan took the **stale** ssh: the offer would save the host that was \
             left, under an answer typed for the one that is up"
        );
    }

    /// **The same order, across a local prompt return**: a `ssh` row that has already
    /// scrolled into the history must not outrank the one on the screen.
    ///
    /// The viewport is walked first and the history only behind it, so the pane that
    /// holds the current login answers with the current login however far the earlier
    /// attempt sits back in the scrollback.
    #[test]
    fn a_stale_ssh_in_the_history_loses_to_the_current_one_on_the_screen() {
        let stale = "ssh tester@192.0.0.1";
        let mut lines = vec![format!("C:\\Users\\demo> {stale}")];
        // Enough output that the stale row leaves the viewport for the history.
        for index in 0..(ROWS as usize + 8) {
            lines.push(format!("output line {index}"));
        }
        lines.extend([
            "C:\\Users\\demo> exit".to_string(),
            " Volume in drive C has no label.".to_string(),
            format!("C:\\Users\\demo> ssh tester@{HOST}"),
            format!("{USER}@{HOST}'s password:"),
            format!("{USER}@demo:~$ "),
        ]);
        let screen = a_screen(&lines);
        assert!(
            screen.grid().scrollback_len() > 0,
            "the fixture's own control: nothing scrolled away, so the history is not \
             being compared with the screen"
        );
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(&format!("ssh tester@{HOST}")[..]),
            "the pane offered the host of the attempt that ended"
        );
    }

    /// **The bound, named rather than assumed.** The scan reads at most
    /// [`emuterra_ui::typed_ssh_offer::WINDOWS_COMMAND_SCAN_ROWS`] history rows,
    /// because it runs on every frame; the ceiling is what makes that affordable,
    /// and a command older than the ceiling is honestly not found.
    #[test]
    fn the_scan_reads_no_further_back_than_its_bound() {
        let bound = emuterra_ui::typed_ssh_offer::WINDOWS_COMMAND_SCAN_ROWS;
        // The command row, then more output than the ceiling plus a screen can
        // carry, then a login's tail **with no second command in it**.
        let mut lines = vec![format!("C:\\Users\\demo> {COMMAND}")];
        for index in 0..(bound + ROWS as usize) {
            lines.push(format!("output line {index}"));
        }
        lines.extend(a_login_after_the_command(6));
        let screen = a_screen(&lines);
        let history = screen.grid().scrollback_len();
        assert!(
            history > bound,
            "the fixture's own control: the pane must hold more history than the ceiling \
             for this to be a test about the ceiling, and it holds {history}"
        );
        assert_eq!(
            windows_command_from_grid(screen.grid()),
            None,
            "the ceiling is the scan's cost bound, and a row past it is not read \
             ({history} history rows, the command at its oldest end)"
        );

        // **The control of the ceiling**: a row inside it **is** read, so the
        // assertion above fails because of the bound and not because the walk is
        // dead. Sixty lines short of the ceiling is inside it.
        let mut lines = vec![format!("C:\\Users\\demo> {COMMAND}")];
        for index in 0..(bound - 60) {
            lines.push(format!("output line {index}"));
        }
        lines.extend(a_login_after_the_command(6));
        let screen = a_screen(&lines);
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(COMMAND),
            "a row inside the bound has to be read ({} history rows)",
            screen.grid().scrollback_len()
        );
    }

    /// **A prompt glyph of three bytes is not a panic.** The scan cuts the row
    /// after its prompt character, and `❯` — the glyph the popular PowerShell
    /// themes print — is three bytes in UTF-8. A cut one byte into it is a
    /// `byte index is not a char boundary` panic, on the frame, from bytes a
    /// program wrote.
    #[test]
    fn a_prompt_glyph_of_three_bytes_does_not_cut_the_row_mid_character() {
        // The `❯` row is **above** the cursor: the cursor's own row is the offer's
        // success gate and the scan never reads it.
        let screen = a_screen(&[
            format!("PS C:\\Users\\demo ❯ {COMMAND}"),
            format!("{USER}@demo:~$ "),
        ]);
        assert_eq!(
            windows_command_from_grid(screen.grid()).as_deref(),
            Some(COMMAND),
            "the row is cut after the whole glyph"
        );
        // And a row whose glyph is the last character answers nothing, instead of
        // slicing an empty tail out of a three-byte character.
        let empty = a_screen(&[
            "PS C:\\Users\\demo ❯".to_string(),
            "tester@demo:~$ ".to_string(),
        ]);
        assert_eq!(windows_command_from_grid(empty.grid()), None);
    }
}

/// **The `OSC 133` route's own defect**, found while the Windows rows were being
/// reproduced: `Grid::commands()` is documented **newest first**
/// (`crates/emuterra-termcore/src/grid.rs`), and both call sites in
/// `crates/emuterra-ui/src/app/modals/hosts.rs` reversed the list before taking
/// the first command with no exit mark — so they took the **oldest** unfinished
/// command. With one command in the pane the two are the same command; with an
/// earlier one whose `D` mark never arrived (interrupted, a partially integrated
/// shell, a pane reused after a crash) the text parsed is the stale one, the
/// parse fails, and the offer never opens for the `ssh` that is really running.
mod the_newest_unfinished_command {
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Arc, Mutex};

    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::transport::{Transport, TransportExit};

    /// The shell integration's marks, in the shape the integration prints them.
    const MARK_PROMPT: &[u8] = b"\x1b]133;A\x1b\\";
    const MARK_TEXT: &[u8] = b"\x1b]133;B\x1b\\";
    const MARK_OUTPUT: &[u8] = b"\x1b]133;C\x1b\\";

    /// A pane whose program prints exactly the bytes it was given. The marks are
    /// the subject of the test; an echo model would only add noise to them.
    struct Scripted(Arc<Mutex<VecDeque<u8>>>);

    impl Transport for Scripted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut bytes = self.0.lock().expect("the script's lock");
            if bytes.is_empty() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            let n = buf.len().min(bytes.len());
            for byte in buf.iter_mut().take(n) {
                *byte = bytes.pop_front().expect("a byte was just counted");
            }
            Ok(n)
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

        fn echo_is_off(&self) -> Option<bool> {
            Some(false)
        }

        fn fault(&mut self) -> Option<String> {
            None
        }

        /// The person's own machine: the offer exists because it is.
        fn is_remote(&self) -> bool {
            false
        }
    }

    #[test]
    fn the_offer_takes_the_running_command_and_not_a_stale_one() {
        // `echo one` was interrupted: its `A` and `B` arrived and its `D` never
        // did. The `ssh` after it is the command that is running.
        let mut bytes: Vec<u8> = Vec::new();
        bytes.extend(MARK_PROMPT);
        bytes.extend(b"$ ");
        bytes.extend(MARK_TEXT);
        bytes.extend(b"echo one\r\n");
        bytes.extend(MARK_OUTPUT);
        bytes.extend(b"^C\r\n");
        bytes.extend(MARK_PROMPT);
        bytes.extend(b"$ ");
        bytes.extend(MARK_TEXT);
        bytes.extend(b"ssh tester@127.0.0.1\r\n");
        bytes.extend(MARK_OUTPUT);
        bytes.extend(b"tester@127.0.0.1's password:\r\n");
        bytes.extend(b"Last login: Mon Nov  9 10:00:00 2026\r\n");
        bytes.extend(b"tester@127.0.0.1:~$ ");
        let script = Arc::new(Mutex::new(bytes.into()));

        let settings = emuterra_session::Settings::default();
        let session =
            emuterra_ui::session::Session::from_transport(Box::new(Scripted(script)), 100, 24);
        let font_bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let mut app = TerminalApp::with_session(
            "local",
            session,
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
            ),
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
        )
        .with_settings(&settings);

        // The commands are already in the pane's bytes; the frames only have to
        // read them, which is what the window does sixty times a second.
        for _ in 0..400 {
            app.tick();
            if app.modal_purpose() == Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let pane = app.active_session().expect("the local pane");
        let grid = pane.terminal().grid();
        let seen: Vec<(String, _)> = grid
            .commands()
            .iter()
            .map(|command| (command.text.clone(), command.exit))
            .collect();
        let cursor = grid.viewport_row_text(grid.cursor().row);
        assert_eq!(
            app.modal_purpose(),
            Some(emuterra_ui::modal::ModalPurpose::TypedSshOffer),
            "the running `ssh` is the command the offer is about, not the stale `echo one`. \
             The pane listed {seen:?} and its cursor row was {cursor:?}; the strip says {:?}",
            app.note()
        );
        let title = app.modal_title().to_string();
        assert!(
            title.contains("127.0.0.1"),
            "and the offer names the host of the running command: {title}"
        );
    }
}
