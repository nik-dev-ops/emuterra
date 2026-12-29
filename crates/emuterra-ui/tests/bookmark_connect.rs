//! **The window connects to a bookmark's hostname, and to a `user@host` typed
//! into the Quick connect row**.
//!
//! ## What is claimed here
//!
//! * a **bookmark** whose name differs from its hostname dials the **hostname**
//!   — the sidebar's rows are bookmarks, and a bookmark named `lab` that says
//!   `127.0.0.1` used to dial a host called `lab`;
//! * an **address** written into the Quick connect row (`tester@127.0.0.1:port`)
//!   reaches the host **as that user** — the password is asked for under the
//!   store key of the **real** host, `v1/{user}@{host}:{port}`;
//! * a name that is **none** of the three is **refused with a sentence** on the
//!   status strip, and **nothing is dialled**.
//!
//! ## The instrument is a **real server**
//!
//! The same instrument as `tests/host_key_window.rs` and
//! `emuterra-core/tests/password.rs`: `emuterra_sshcore`'s in-process
//! `russh::server` on the loopback, a real key exchange and a real password
//! authentication. A seam that only recorded a call would prove that the
//! window called something — not that a person would end up at a shell.
//!
//! ## The password comes from the **store**
//!
//! The store is a `MemoryStore` seeded with the key of the **real** host —
//! `v1/tester@127.0.0.1:{port}` — and the password the fixture accepts. So the
//! connect only succeeds if the resolution carried **that** host, **that** user
//! and **that** port: a wrong key is a miss, a miss is a question, and a
//! question nobody answers is a session that never opens. The test's bound is
//! what turns that into a failure instead of a hang.
//!
//! ## Nothing here reads the developer's own files
//!
//! The `known_hosts` file is a **temporary** one and the config names it, so
//! the program never opens `~/.ssh/known_hosts`; the bookmarks are a temporary
//! file too. The address is the loopback.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};
use emuterra_sshcore::test_support::{
    ed25519_key, public_key_line, spawn, ServerOptions, TestServerHandle,
};
use emuterra_termcore::Key;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use winit::keyboard::NamedKey;

/// How long a connect may take to come back.
///
/// Ten seconds, and for the same reason `tests/host_key_window.rs` uses five:
/// the assertion is about a thread being released and not about how fast, and a
/// bound tuned to this machine's idle speed would fail on a loaded runner for a
/// reason that has nothing to do with the name.
const ARRIVAL_BOUND: Duration = Duration::from_secs(10);

/// How long one `tick` waits before asking again.
const POLL: Duration = Duration::from_millis(5);

/// The password the fixture server accepts.
const RIGHT: &str = "the-right-password";

/// The user the fixture authenticates as.
const USER: &str = "tester";

/// The host the fixture listens on — the loopback, which is the only address a
/// test may dial.
const HOST: &str = "127.0.0.1";

/// The name of the bookmark, which is **not** the host it points at.
const BOOKMARK: &str = "lab";

// -- the fixtures -------------------------------------------------------------

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-bmc-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The one spelling a test compares paths in.
///
/// A config is written with `/` on both platforms (`config_value`), while a
/// `PathBuf`'s own spelling on Windows uses `\`, and the error keeps the
/// config's spelling. An assertion that compares the two raw is therefore a
/// Unix-shaped assertion: it passes on Linux and fails on Windows for the same
/// file. `/` on both sides names the same file on both, and the **whole path**
/// is still compared — the directory and the file name, not a suffix.
fn normalised(text: &str) -> String {
    text.replace('\\', "/")
}

/// The paths written into the config, in the spelling both platforms accept.
fn config_value(path: &Path) -> String {
    normalised(&path.to_string_lossy())
}

/// An ephemeral port that is then given up, so two servers can bind **the same**
/// one.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind((HOST, 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous server's socket is still being
/// closed.
fn bind(runtime: &Runtime, port: u16) -> TcpListener {
    runtime.block_on(async {
        for attempt in 0..100u32 {
            match TcpListener::bind((HOST, port)).await {
                Ok(listener) => return listener,
                Err(e) if attempt == 99 => panic!("{HOST}:{port} never became free: {e}"),
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
        unreachable!("the loop returns or panics")
    })
}

/// The fixture: a server on the loopback, a config, a bookmarks file and a
/// store that holds the host's password.
struct Fixture {
    /// Kept alive: the directory owns the files.
    _dir: TempDir,
    /// Kept alive: the runtime owns the server's task.
    _runtime: Runtime,
    port: u16,
    config: PathBuf,
    bookmarks: PathBuf,
    /// Kept alive: the server exists only while the handle does.
    _server: TestServerHandle,
    /// The store the password comes from.
    store: Arc<MemoryStore>,
    /// The **server's own** host key, in `known_hosts`' one-line form: a test that
    /// wants a *known* host writes it into the file, and a test that does not leaves
    /// the file empty and meets the design's TOFU path instead.
    host_key_line: String,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        Self::with_greeting(tag, None)
    }

    /// The same fixture, whose shell **says** `greeting` when it is opened: the
    /// bytes a pane shows are then bytes that crossed a real SSH connection.
    fn with_greeting(tag: &str, greeting: Option<&str>) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let port = a_free_port();
        let host_key = ed25519_key();
        let host_key_line =
            public_key_line(&host_key).expect("the fixture's host key writes as a line");

        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key,
                password: Some(RIGHT.to_string()),
                greeting: greeting.map(str::to_string),
                ..Default::default()
            },
            bind(&runtime, port),
        ));

        // The store holds the password of the **real** host — the loopback, the
        // user and the port of the fixture. A connect that resolved any of the
        // three differently would ask for a key that is not here.
        let store = Arc::new(MemoryStore::new());
        store
            .set(
                &SecretKey::ssh(HOST, port, USER),
                &Secret::new(RIGHT.to_string()),
            )
            .expect("the password is stored");

        // The config names **no** host at all: the catch-all carries the policy
        // and the `known_hosts` file, and every host in these tests is reached
        // through a bookmark or through an address.
        let known_hosts = dir.path("known_hosts");
        std::fs::write(&known_hosts, "").expect("an empty store");
        let config = dir.path("config");
        std::fs::write(
            &config,
            format!(
                "Host *\n  PreferredAuthentications password\n  PubkeyAuthentication no\n  \
                 UserKnownHostsFile {known_hosts}\n  StrictHostKeyChecking no\n",
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");

        let bookmarks = dir.path("bookmarks.toml");
        std::fs::write(&bookmarks, "").expect("an empty bookmarks file");

        Self {
            _dir: dir,
            _runtime: runtime,
            port,
            config,
            bookmarks,
            _server: server,
            store,
            host_key_line,
        }
    }

    /// The fixture whose server answers a **keyboard-interactive** exchange: the
    /// prompts, then the answers that authenticate.
    ///
    /// It is the same instrument as [`Fixture::new`].
    fn new_kbdint(tag: &str, prompts: &[(&str, bool)], expected: &[&str]) -> Self {
        let dir = TempDir::new(tag);
        let runtime = Runtime::new().expect("a runtime");
        let port = a_free_port();
        let host_key = ed25519_key();
        let host_key_line =
            public_key_line(&host_key).expect("the fixture's host key writes as a line");

        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key,
                password: Some(RIGHT.to_string()),
                keyboard_interactive: Some(emuterra_sshcore::test_support::KbdIntScript {
                    exchanges: vec![emuterra_sshcore::test_support::KbdIntScriptExchange {
                        name: "demo-two-factor".to_string(),
                        instruction: "Answer the question".to_string(),
                        prompts: prompts
                            .iter()
                            .map(|(text, echo)| ((*text).to_string(), *echo))
                            .collect(),
                        expected: expected
                            .iter()
                            .map(|answer| (*answer).to_string())
                            .collect(),
                    }],
                }),
                ..Default::default()
            },
            bind(&runtime, port),
        ));

        let store = Arc::new(MemoryStore::new());
        let known_hosts = dir.path("known_hosts");
        std::fs::write(&known_hosts, "").expect("an empty store");
        let config = dir.path("config");
        std::fs::write(
            &config,
            format!(
                "Host *\n  PreferredAuthentications password\n  \
                 PubkeyAuthentication no\n  UserKnownHostsFile {known_hosts}\n  \
                 StrictHostKeyChecking no\n",
                known_hosts = config_value(&known_hosts),
            ),
        )
        .expect("the config is written");
        let bookmarks = dir.path("bookmarks.toml");
        std::fs::write(&bookmarks, "").expect("an empty bookmarks file");

        Self {
            _dir: dir,
            _runtime: runtime,
            port,
            config,
            bookmarks,
            _server: server,
            store,
            host_key_line,
        }
    }

    /// Writes the bookmarks file and hands back its path.
    fn write_bookmarks(&self, content: &str) -> PathBuf {
        std::fs::write(&self.bookmarks, content).expect("the bookmarks are written");
        self.bookmarks.clone()
    }

    /// Rewrites the SSH config after the fixture was built.
    ///
    /// The two defects are about what the **config** says, so a test has to be
    /// able to say something else than the default catch-all: an `IdentityFile`
    /// that does not exist, and a policy that leaves a key as the only method.
    fn write_config(&self, content: &str) {
        std::fs::write(&self.config, content).expect("the config is written");
    }

    /// A file of the fixture's own directory — the `known_hosts` file, or a
    /// path that is deliberately **not** there.
    fn path(&self, name: &str) -> PathBuf {
        self._dir.path(name)
    }

    /// The **one** bookmark these tests use: a name that is not a host name.
    fn a_bookmark(&self) -> PathBuf {
        self.write_bookmarks(&format!(
            "schema = 1\n\
             \n\
             [[bookmark]]\n\
             name = \"{BOOKMARK}\"\n\
             hostname = \"{HOST}\"\n\
             port = {port}\n\
             user = \"{USER}\"\n\
             auth = {{ mode = \"\", remember = false }}\n\
             legacy_algorithms = false\n\
             note = \"\"\n\
             tags = []\n\
             tunnels = []\n",
            port = self.port,
        ))
    }
}

// -- the window ----------------------------------------------------------------

/// A window whose connector is **the product's** — `open_with_known_hosts`, the
/// function `main.rs` hands the window.
///
/// The count is the number of times the connector was **called**, which is what
/// the refusal test asks about: a name that is not a host must not reach the
/// connect at all.
fn a_window(fixture: &Fixture, calls: Arc<AtomicUsize>) -> TerminalApp {
    a_window_writing_to(
        fixture,
        Arc::clone(&fixture.store) as Arc<dyn SecretStore>,
        calls,
    )
}

/// Settings without the offer to save a typed target, which these tests are
/// not about.
fn without_save_offer() -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ssh.offer_save_typed", "false")
        .expect("the key is in the schema");
    settings
}

/// The same window, writing its remembered passwords through **another store**.
///
/// The store is a parameter because the fault this is for is the store's: a vault
/// that is locked, or a keychain the OS will not let this program reach, is a write
/// that fails **after** the person ticked *Remember the password* — and the window's
/// only defence against looking broken is what it says then.
fn a_window_writing_to(
    fixture: &Fixture,
    store: Arc<dyn SecretStore>,
    calls: Arc<AtomicUsize>,
) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&without_save_offer());
    let config = fixture.config.clone();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: Arc::clone(&store),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(900),
        )),
    };
    // The window is told where the files are — the window owns no file of its
    // own, and without the paths it cannot look a bookmark up.
    let app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config.clone(),
        bookmarks: fixture.bookmarks.clone(),
        settings_path: None,
        store,
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    });
    let app = app.with_credential_cache(Arc::clone(&passwords.cache));
    app.on_open_session(move |target, bridge| {
        calls.fetch_add(1, Ordering::SeqCst);
        emuterra_ui::connect::open_with_known_hosts(
            target,
            &config,
            &passwords,
            &bridge,
            emuterra_ui::connect::ConnectSettings::default(),
        )
        .map_err(|e| e.to_string())
        .and_then(|opened| {
            let mut session = Session::from_ssh(opened.session, 80, 24)
                .map_err(|e| format!("the session could not be built: {e}"))?;
            session.set_chain(opened.chain);
            session.set_password_reports(opened.password_reports);
            Ok(session)
        })
    })
}

fn typed(c: char) -> Key {
    Key {
        code: emuterra_termcore::KeyCode::Char(c),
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

/// Types `text` into the quick-connect row and presses `Enter` — the public
/// path into `start_connecting`, which needs no hit map.
fn start_a_connect(app: &mut TerminalApp, text: &str) {
    app.focus_search_box();
    for c in text.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(app.filter_press(named(NamedKey::Enter)), "Enter connects");
}

/// Ticks until `ready` says yes, or fails with the bound and the window's own
/// state.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + ARRIVAL_BOUND;
    loop {
        app.tick();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {ARRIVAL_BOUND:?}; the note is {:?} and the tabs are {:?}",
            app.note(),
            app.tab_titles()
                .iter()
                .map(|t| t.title.clone())
                .collect::<Vec<_>>()
        );
        std::thread::sleep(POLL);
    }
}

/// How many tabs the window has. Tab 0 is the pinned Home tab, so a session
/// adds exactly one.
fn tab_count(app: &TerminalApp) -> usize {
    app.tab_titles().len()
}

// -- the tests -----------------------------------------------------------------

/// A bookmark whose **name** differs from its **hostname** dials the hostname.
///
/// The bookmark is called `lab` and points at the loopback; the config names no
/// host at all. A window that dialled the **name** would try to resolve a host
/// called `lab`, and there is no such host — so the session that opens is the
/// proof that the hostname was used.
#[test]
fn a_bookmark_whose_name_differs_from_its_hostname_connects_to_the_hostname() {
    let fixture = Fixture::new("bookmark");
    fixture.a_bookmark();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = a_window(&fixture, Arc::clone(&calls));

    let tabs_before = tab_count(&app);
    start_a_connect(&mut app, BOOKMARK);

    wait_until(&mut app, "the session did not open", |app| {
        tab_count(app) > tabs_before
    });
    assert_eq!(
        fixture._server.authentications(),
        1,
        "the connect must really authenticate: a session that came up without ever \
         asking the server proves nothing about the host it reached"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "and the connector must have been called exactly once"
    );
    assert_eq!(
        tab_count(&app),
        tabs_before + 1,
        "exactly one session was added, and the Home tab stayed"
    );
}

/// **A key the config names and the disk does not have does not stop the vault's
/// password**.
///
/// The key path came from the host's SSH config, and OpenSSH's rule for a
/// **config** `IdentityFile` is a warning and continue.
///
/// The test is the window's own path — a bookmark typed into Quick connect, the
/// product's connector, a real server on the loopback — and the config names a
/// key that is deliberately not on this machine. The server's own authentication
/// count is the proof that the password was really used.
#[test]
fn a_missing_key_the_config_names_does_not_stop_the_vault_password() {
    let fixture = Fixture::new("missing-key-password");
    let missing = fixture.path("id_ed25519_that_is_not_here");
    assert!(!missing.exists(), "the fixture's key must not exist");
    let missing_text = normalised(&missing.to_string_lossy());
    let known_hosts = fixture.path("known_hosts");
    // The shape: an `IdentityFile` from the config, and a host that
    // takes a password. `PubkeyAuthentication no` is the bookmark's own fact —
    // it was saved with the password and no key.
    fixture.write_config(&format!(
        "Host *\n  IdentityFile {}\n  PreferredAuthentications password\n  \
         PubkeyAuthentication no\n  UserKnownHostsFile {}\n  StrictHostKeyChecking no\n",
        config_value(&missing),
        config_value(&known_hosts),
    ));
    fixture.a_bookmark();

    // The config really names the path — a test whose connect succeeds because
    // the resolution named no key would prove nothing.
    let choice =
        emuterra_ui::connect::target_for(BOOKMARK, &fixture.config, Some(&fixture.bookmarks))
            .expect("the bookmark is a target");
    let resolved = emuterra_ui::connect::resolve_target(&choice.target, &fixture.config);
    assert!(
        resolved
            .identity_files
            .iter()
            .any(|file| normalised(file) == missing_text),
        "the config names the missing key at {missing_text}: {:?}",
        resolved.identity_files
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = a_window(&fixture, Arc::clone(&calls));
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app, BOOKMARK);

    wait_until(&mut app, "the session did not open", |app| {
        tab_count(app) > tabs_before
    });
    assert_eq!(
        fixture._server.authentications(),
        1,
        "the password from the vault authenticated: a missing key the config names \
         must be skipped, not refused"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// **When a key is the only method and it is not there, the sentence names the
/// path**.
///
/// The permissive rule must not turn an actionable failure into a generic one:
/// a host whose config allows only `publickey` and names a path that is not on
/// this machine cannot authenticate at all, and the person has to be told
/// *which file* is missing. Nothing is dialled — the refusal is before the
/// socket — so the server's authentication count stays zero.
#[test]
fn a_missing_key_with_no_other_method_names_the_path() {
    let fixture = Fixture::new("missing-key-only");
    let missing = fixture.path("id_ed25519_that_is_not_here");
    assert!(!missing.exists(), "the fixture's key must not exist");
    let missing_text = normalised(&missing.to_string_lossy());
    let known_hosts = fixture.path("known_hosts");
    fixture.write_config(&format!(
        "Host *\n  IdentityFile {}\n  PreferredAuthentications publickey\n  \
         PubkeyAuthentication yes\n  PasswordAuthentication no\n  \
         KbdInteractiveAuthentication no\n  UserKnownHostsFile {}\n  \
         StrictHostKeyChecking no\n",
        config_value(&missing),
        config_value(&known_hosts),
    ));

    let passwords = emuterra_ui::connect::PasswordSetup {
        store: Arc::clone(&fixture.store) as Arc<dyn SecretStore>,
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
        )),
    };
    let target = emuterra_ui::connect::ConnectTarget {
        name: HOST.to_string(),
        port: Some(fixture.port),
        user: Some(USER.to_string()),
        policy: None,
        command_line: Vec::new(),
    };
    let said = match emuterra_ui::connect::open_with_known_hosts(
        &target,
        &fixture.config,
        &passwords,
        &emuterra_ui::prompt::prompt_channel().0,
        emuterra_ui::connect::ConnectSettings::default(),
    ) {
        Ok(_) => panic!("a key-only host whose only key is missing cannot authenticate"),
        Err(said) => said,
    };
    assert!(
        normalised(&said.to_string()).contains(&missing_text),
        "the refusal names the file {missing_text}: {said:?}"
    );
    assert_eq!(
        fixture._server.authentications(),
        0,
        "nothing was dialled: the refusal is before the socket"
    );
}

/// An address written into the Quick connect row reaches the host **as that
/// user**.
///
/// The password comes from the store under the key of the **real** host —
/// `v1/{user}@{host}:{port}` — so a resolution that carried another user, host
/// or port would ask for a key that is not in the store, and the connect would
/// park on a question nobody answers.
#[test]
fn an_address_reaches_the_host_as_that_user() {
    let fixture = Fixture::new("address");
    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = a_window(&fixture, Arc::clone(&calls));

    let tabs_before = tab_count(&app);
    start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));

    wait_until(&mut app, "the session did not open", |app| {
        tab_count(app) > tabs_before
    });
    assert_eq!(
        fixture._server.authentications(),
        1,
        "the connect must really authenticate — with the password of \
         `v1/{USER}@{HOST}:{port}`, which is the store's only key",
        port = fixture.port
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// A name that is **nothing** is refused with a sentence, and nothing is
/// dialled.
///
/// The refusal is the claim: the status strip says what was not understood, and
/// the connector is never called — a name that is not a host must not reach the
/// connect.
#[test]
fn a_name_that_is_nothing_is_refused_with_a_sentence_and_nothing_is_dialled() {
    let fixture = Fixture::new("refused");
    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = a_window(&fixture, Arc::clone(&calls));

    let tabs_before = tab_count(&app);
    start_a_connect(&mut app, "no-such-host");

    wait_until(
        &mut app,
        "the refusal never reached the status strip",
        |app| !app.note().is_empty(),
    );
    let note = app.note().to_string();
    assert!(
        note.contains("no-such-host"),
        "the status strip must name what was refused: {note:?}"
    );
    assert!(
        note.contains("user@host"),
        "and it must say how a host is written: {note:?}"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "and nothing may be dialled: the connect must not have been attempted"
    );
    assert_eq!(tab_count(&app), tabs_before, "and no session was opened");
    assert!(
        !app.modal_is_open(),
        "and no panel is open: the refusal is on the strip, not in a dialog"
    );
}

/// | Test | The claim |
/// |---|---|
/// | [`a_remembered_password_is_stored_and_the_next_window_is_asked_no_more`] | a checked *Remember* on a host whose key is **known** reaches the store under the resolved triple, and the next window finds it there without asking |
/// | [`the_host_key_just_accepted_warning_is_said_before_the_answer`] | — |
/// | [`a_keyboard_interactive_answer_is_remembered_and_then_offered`] | — |
///
/// The person ticks it, logs in, and is asked again. The third test walks that exact shape and
/// shows it stopping after the warning.
///
/// ## The identity, and nothing personal
///
/// The store key the assertions read is `v1/{user}@{host}:{port}` of the **resolved**
/// triple — the loopback and the fixture's ephemeral port — and the `known_hosts` and
/// bookmarks files are the fixture's own temporary ones. The address is the loopback,
/// the user and the password are words this file makes up, and no real host, `~/.ssh`
/// or OS credential store is touched: the store is a `MemoryStore`.
mod remembering_the_password {
    use super::*;

    /// The the design sentence, taken from the catalogue by its **key** — the same
    /// rule `connect_fixture.rs` follows, so a re-wording cannot silently age this
    /// test.
    fn warning_sentence() -> String {
        emuterra_session::i18n::Translator::for_language("en").t("password-dialog.host-key-warning")
    }

    /// The title of a panel, by its catalogue key, with the arguments it names.
    fn title(key: &str, args: &[(&str, &str)]) -> String {
        emuterra_session::i18n::Translator::for_language("en").t_with(key, args)
    }

    /// The store the window writes through, emptied: nothing is saved, so the person
    /// is asked, and what they type is what the assertions look for.
    fn a_window_with_an_empty_store(fixture: &Fixture) -> TerminalApp {
        fixture
            .store
            .delete(&SecretKey::ssh(HOST, fixture.port, USER))
            .expect("the fixture's seeded password is gone");
        a_window(fixture, Arc::new(AtomicUsize::new(0)))
    }

    /// Types into the open panel and presses `Enter`.
    fn answer_the_panel(app: &mut TerminalApp, text: &str) {
        for character in text.chars() {
            assert!(
                app.modal_press(typed(character)),
                "a character reaches the field"
            );
        }
        assert!(
            app.modal_press(named(NamedKey::Enter)),
            "Enter is the panel's own answer"
        );
    }

    /// The window's rows as one string, so an assertion can ask what the panel says.
    fn panel_text(app: &TerminalApp) -> String {
        app.modal_lines().join("\n")
    }

    /// The window is at its **password** panel for the fixture's host.
    fn wait_for_the_password_panel(app: &mut TerminalApp, what: &str) {
        wait_until(app, what, |app| {
            app.modal_title()
                == emuterra_session::i18n::Translator::for_language("en").t("password-dialog.title")
        });
    }

    /// The remembered password is stored, and the next window asks no more.
    ///
    /// Three windows over **one** store, each with its own session cache — which is
    /// the point: the in-memory cache is not a durable memory (it dies with the
    /// window, and with the tab that pinned it), so the second window only stays
    /// silent if the **store** holds the key.
    #[test]
    fn a_remembered_password_is_stored_and_the_next_window_is_asked_no_more() {
        let fixture = Fixture::new("remember-store");
        seed_known_hosts(&fixture);

        // --- window 1: the store is empty, so the person is asked ----------------
        let mut app = a_window_with_an_empty_store(&fixture);
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_for_the_password_panel(&mut app, "the password panel did not open");
        assert!(
            !panel_text(&app).contains(&warning_sentence()),
            "the host is known, so the panel must not warn about its key: {}",
            panel_text(&app)
        );
        assert!(
            panel_text(&app).contains(&title("password-dialog.remember", &[])),
            "the panel offers to remember the password: {}",
            panel_text(&app)
        );
        answer_the_panel(&mut app, RIGHT);
        wait_until(
            &mut app,
            "the first window did not open the session",
            |app| tab_count(app) > tabs_before,
        );

        // **The write.**
        let key = SecretKey::ssh(HOST, fixture.port, USER);
        let stored = fixture
            .store
            .get(&key)
            .expect("the store reads")
            .expect("the remembered password reached the store");
        assert_eq!(stored.expose(), RIGHT, "the store's entry");

        let mut app = a_window(&fixture, Arc::new(AtomicUsize::new(0)));
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_until(
            &mut app,
            "the second window did not open the session from the store",
            |app| tab_count(app) > tabs_before,
        );
        assert!(
            !app.modal_is_open(),
            "a store hit must not open a panel: {:?}",
            app.modal_lines()
        );
    }

    /// Writes the fixture's own host key into its `known_hosts` file, so a connect
    /// meets a **known** host: no host-key question, no accepted-now key, and the
    /// design's password rule runs on the ordinary path.
    fn seed_known_hosts(fixture: &Fixture) {
        let line = format!(
            "[{host}]:{port} {key}\n",
            host = HOST,
            port = fixture.port,
            key = fixture.host_key_line
        );
        std::fs::write(fixture.path("known_hosts"), line).expect("known_hosts is written");
    }

    /// Fills the *New session* form in for the fixture's host and connects.
    fn connect_from_the_form(app: &mut TerminalApp, fixture: &Fixture, password: &str) {
        app.open_connect_dialog();
        app.refresh_hits((1400, 900));
        let port = fixture.port.to_string();
        for (row, text) in [HOST, &port, USER, password].into_iter().enumerate() {
            if row > 0 {
                assert!(app.press(named(NamedKey::ArrowDown)).is_none());
            }
            for _ in 0..8 {
                assert!(app.press(named(NamedKey::Backspace)).is_none());
            }
            for character in text.chars() {
                assert!(app.press(typed(character)).is_none());
            }
        }
        assert!(app.press(named(NamedKey::Enter)).is_none());
    }

    /// Accepts and saves the key of a host nobody has seen before.
    fn accept_the_host_key(app: &mut TerminalApp) {
        wait_until(app, "the host key was not asked about", |app| {
            app.modal_is_open()
        });
        app.refresh_hits((1400, 900));
        let accept = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, key)| key == emuterra_ui::prompt::TRUST_AND_SAVE)
            .unwrap_or_else(|| panic!("no *Accept and save*: {}", panel_text(app)));
        app.modal_button_press(accept.0);
    }

    /// The password typed into the form signs in to a **new** host, and is saved:
    /// the person confirmed the key, so nothing else is asked, now or next time.
    #[test]
    fn a_password_from_the_form_signs_in_and_is_saved_on_the_first_connect() {
        let fixture = Fixture::new("form-password");
        fixture.write_config(&format!(
            "Host *\n  PreferredAuthentications password\n  PubkeyAuthentication no\n  \
             UserKnownHostsFile {}\n  StrictHostKeyChecking ask\n",
            config_value(&fixture.path("known_hosts")),
        ));
        let mut app = a_window_with_an_empty_store(&fixture);
        let tabs_before = tab_count(&app);
        connect_from_the_form(&mut app, &fixture, RIGHT);
        accept_the_host_key(&mut app);
        wait_until(&mut app, "the form's password did not sign in", |app| {
            tab_count(app) > tabs_before
        });
        let saved = fixture
            .store
            .get(&SecretKey::ssh(HOST, fixture.port, USER))
            .expect("the store reads");
        assert_eq!(saved.expect("the password is saved").expose(), RIGHT);
    }

    /// A wrong password from the form is asked about again, and never saved.
    #[test]
    fn a_wrong_password_from_the_form_is_asked_again_and_not_saved() {
        let fixture = Fixture::new("form-wrong-password");
        seed_known_hosts(&fixture);
        let mut app = a_window_with_an_empty_store(&fixture);
        connect_from_the_form(&mut app, &fixture, "not-the-password");
        wait_for_the_password_panel(&mut app, "a wrong password was not asked about");
        let saved = fixture
            .store
            .get(&SecretKey::ssh(HOST, fixture.port, USER))
            .expect("the store reads");
        assert!(saved.is_none(), "a refused password was saved");
    }

    /// The design's **warning in the dialogue**, on the connect where the key is
    /// accepted.
    ///
    /// The rule is old and was implemented; the sentence was not, and that is what
    /// made a ticked *Remember the password* box look like a broken feature. This test
    /// walks this shape — a `Host *` profile with `StrictHostKeyChecking no` and
    /// a `known_hosts` file that does not know the host yet — and shows the warning
    /// first, the refusal second, and the whole thing **stopping** on the next
    /// connect, when the host is known.
    #[test]
    fn the_host_key_just_accepted_warning_is_said_before_the_answer() {
        let fixture = Fixture::new("remember-tofu");
        // The file is **empty** and the profile says `StrictHostKeyChecking no`: the
        // key is accepted with TOFU, no host-key panel is drawn, and the password
        // panel is the only place a person can be told what will happen.
        std::fs::write(fixture.path("known_hosts"), "").expect("an empty known_hosts");
        let mut app = a_window_with_an_empty_store(&fixture);

        // --- connect 1: the key is new, so the panel says the answer is not kept ---
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_for_the_password_panel(&mut app, "the password panel did not open");
        let said = panel_text(&app);
        assert!(
            said.contains(&warning_sentence()),
            "the panel draws a ticked *Remember* box over a write the password policy has already \
             refused, and says nothing about it: {said}"
        );
        answer_the_panel(&mut app, RIGHT);
        wait_until(
            &mut app,
            "the first (TOFU) connect did not open the session",
            |app| tab_count(app) > tabs_before,
        );
        assert!(
            fixture
                .store
                .get(&SecretKey::ssh(HOST, fixture.port, USER))
                .expect("the store reads")
                .is_none(),
            "a password was stored for a host whose key was confirmed in this session"
        );
        // **The control**: the key really did go into the file, which is what makes
        // the next connect a known host and this refusal a one-connect thing.
        let stored_key = std::fs::read_to_string(fixture.path("known_hosts"))
            .expect("the file the connect wrote");
        assert!(
            !stored_key.trim().is_empty(),
            "the accepted host key was not written to known_hosts, so the next connect \
             would be a second unknown host and this test would prove nothing"
        );

        // --- connect 2: known host, so the box is kept, and the ask stops ---------
        let mut app = a_window(&fixture, Arc::new(AtomicUsize::new(0)));
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_for_the_password_panel(&mut app, "the second connect did not ask a password");
        let said = panel_text(&app);
        assert!(
            !said.contains(&warning_sentence()),
            "the host is known now, and the panel still warns: {said}"
        );
        answer_the_panel(&mut app, RIGHT);
        wait_until(
            &mut app,
            "the second connect did not open the session",
            |app| tab_count(app) > tabs_before,
        );
        assert!(
            fixture
                .store
                .get(&SecretKey::ssh(HOST, fixture.port, USER))
                .expect("the store reads")
                .is_some(),
            "the second connect — a host whose key is known — still stored nothing"
        );

        let mut app = a_window(&fixture, Arc::new(AtomicUsize::new(0)));
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_until(
            &mut app,
            "the third window did not open the session from the store",
            |app| tab_count(app) > tabs_before,
        );
        assert!(
            !app.modal_is_open(),
            "the host that was asked twice now asks nothing at all: {:?}",
            app.modal_lines()
        );
    }

    /// A keyboard-interactive host that is **asked every single time**.
    ///
    /// This walks the exchange twice: the first time the person types the answer and
    /// the panel's *Remember* box is ticked, and the second time the panel opens
    /// **again** (rule 4 is untouched: nothing is auto-answered) with the button that
    /// carries the saved answer, which is what the person presses.
    #[test]
    fn a_keyboard_interactive_answer_is_remembered_and_then_offered() {
        let fixture = Fixture::new_kbdint("remember-kbdint", &[("Password: ", false)], &[RIGHT]);
        fixture.write_config(&format!(
            "Host *\n  PreferredAuthentications keyboard-interactive\n  \
             PubkeyAuthentication no\n  UserKnownHostsFile {known_hosts}\n  \
             StrictHostKeyChecking yes\n",
            known_hosts = config_value(&fixture.path("known_hosts")),
        ));
        seed_known_hosts(&fixture);

        // --- the first exchange: the answer is typed, and kept -------------------
        let mut app = a_window_with_an_empty_store(&fixture);
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_until(
            &mut app,
            "the keyboard-interactive panel did not open",
            |app| app.modal_title() == title("kbdint-dialog.title-for", &[("host", HOST)]),
        );
        let said = panel_text(&app);
        assert!(
            said.contains(&title("password-dialog.remember", &[])),
            "the exchange asks for a password and the panel offers no way to keep it: \
             {said}"
        );
        assert!(
            !said.contains(RIGHT),
            "the panel filled the answer in: {said}"
        );
        answer_the_panel(&mut app, RIGHT);
        wait_until(
            &mut app,
            "the keyboard-interactive connect did not open the session",
            |app| tab_count(app) > tabs_before,
        );
        assert_eq!(
            fixture
                .store
                .get(&SecretKey::ssh(HOST, fixture.port, USER))
                .expect("the store reads")
                .expect("the remembered answer reached the store")
                .expose(),
            RIGHT,
            "the store's entry for the keyboard-interactive host"
        );

        // --- the second exchange: the button, not a typing ----------------------
        let mut app = a_window(&fixture, Arc::new(AtomicUsize::new(0)));
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_until(
            &mut app,
            "the second exchange did not open its panel",
            |app| app.modal_is_open(),
        );
        let saved = app
            .modal_buttons()
            .into_iter()
            .find(|(_, _, label)| label == emuterra_ui::prompt::USE_SAVED)
            .unwrap_or_else(|| {
                panic!(
                    "the panel does not offer the saved password it holds: {:?}",
                    app.modal_lines()
                )
            });
        assert_eq!(
            app.modal_button_press(saved.0).as_deref(),
            Some(emuterra_ui::prompt::USE_SAVED),
            "the button answers with its own key"
        );
        wait_until(
            &mut app,
            "the saved password did not open the second session",
            |app| tab_count(app) > tabs_before,
        );
        assert!(
            !app.modal_is_open(),
            "the panel is closed with the answer: {:?}",
            app.modal_lines()
        );
    }

    /// A store that **refuses the write**, and the sentence the window answers with.
    ///
    /// The report travels from the commit (`PasswordOutcome::connected`) back on the
    /// session, and the strip and a notice say it. This is the end-to-end half of
    /// that: a real connect over a loopback `russh` server, a real panel answered
    /// with a real typed password, and a store that says no.
    #[test]
    fn a_store_that_refuses_the_write_is_said_out_loud_and_not_only_logged() {
        let fixture = Fixture::new("remember-store-fault");
        // The host key is **known**, so the only reason nothing is stored is the
        // store's own refusal — the test is not a second copy of the TOFU one.
        seed_known_hosts(&fixture);
        // The fixture's seeded answer is taken away first: a store that **has** the
        // password is a connect that never asks, and this is about the answer a
        // person types into the panel.
        fixture
            .store
            .delete(&SecretKey::ssh(HOST, fixture.port, USER))
            .expect("the fixture's seeded password is gone");
        let refusing =
            Arc::new(RefusingStore::lock_of(fixture.store.clone())) as Arc<dyn SecretStore>;
        let mut app = a_window_writing_to(&fixture, refusing, Arc::new(AtomicUsize::new(0)));

        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_for_the_password_panel(&mut app, "the password panel did not open");
        // `Always` starts the box ticked, so the person here asked for the write in
        // as many words as the panel has.
        answer_the_panel(&mut app, RIGHT);
        wait_until(
            &mut app,
            "the refused write did not stop the session from opening",
            |app| tab_count(app) > tabs_before,
        );

        // **The strip says it**, in the catalogue's own words and with the store's
        // reason in it — the sentence a person can act on.
        let expected = title(
            "status.password-store-failed",
            &[
                ("target", &format!("{USER}@{HOST}:{}", fixture.port)),
                ("store", REFUSING_STORE_NAME),
                ("reason", &emuterra_secrets::SecretError::Denied.to_string()),
            ],
        );
        assert_eq!(
            app.note(),
            expected,
            "the status strip does not carry the store's refusal"
        );
        assert!(
            app.notices().iter().any(|notice| notice.text == expected),
            "and neither does the notice that outlives the strip: {:?}",
            app.notices()
        );

        assert!(
            fixture
                .store
                .get(&SecretKey::ssh(HOST, fixture.port, USER))
                .expect("the store reads")
                .is_none(),
            "the refused write reached the store anyway"
        );
        assert!(
            !app.note().contains(RIGHT),
            "the sentence about the refusal carries the password"
        );
    }

    /// **The success also answers**, so that "not stored" and "stored" are told apart
    /// by the person and not only by the store.
    ///
    /// The same fixture with the ordinary store, the same two ticks of the same box:
    /// the strip confirms where the answer went, and the second window asks no more
    /// (the round trip `a_remembered_password_is_stored_and_the_next_window_is_asked_no_more`
    /// already proves). Without this the refusal test could be green because every
    /// connect writes a sentence.
    #[test]
    fn a_store_that_took_the_write_says_where_the_password_went() {
        let fixture = Fixture::new("remember-store-ok");
        seed_known_hosts(&fixture);
        let mut app = a_window_with_an_empty_store(&fixture);
        let tabs_before = tab_count(&app);
        start_a_connect(&mut app, &format!("{USER}@{HOST}:{}", fixture.port));
        wait_for_the_password_panel(&mut app, "the password panel did not open");
        answer_the_panel(&mut app, RIGHT);
        wait_until(&mut app, "the session did not open", |app| {
            tab_count(app) > tabs_before
        });
        assert_eq!(
            app.note(),
            title(
                "status.password-stored",
                &[
                    ("target", &format!("{USER}@{HOST}:{}", fixture.port)),
                    ("store", fixture.store.display_name()),
                ]
            ),
            "a write that happened is not confirmed to the person"
        );
        assert!(
            !app.note().contains(RIGHT),
            "the sentence carries the password"
        );
    }

    /// A store that reads the fixture's own and **refuses every write**.
    ///
    /// `Denied` is what the OS keychain answers when the person dismissed its prompt,
    /// and what the vault answers when its file cannot be replaced; the window's half
    /// is the same for every cause, which is why the cause travels as text.
    struct RefusingStore {
        inner: Arc<MemoryStore>,
    }

    /// The store's name as the sentence quotes it — a **name and never a path**,
    /// which is the rule `SecretStore::display_name` carries.
    const REFUSING_STORE_NAME: &str = "the encrypted vault file";

    impl RefusingStore {
        fn lock_of(inner: Arc<MemoryStore>) -> Self {
            Self { inner }
        }
    }

    impl SecretStore for RefusingStore {
        fn get(&self, key: &SecretKey) -> Result<Option<Secret>, emuterra_secrets::SecretError> {
            self.inner.get(key)
        }
        fn set(
            &self,
            _key: &SecretKey,
            _secret: &Secret,
        ) -> Result<(), emuterra_secrets::SecretError> {
            Err(emuterra_secrets::SecretError::Denied)
        }
        fn delete(&self, key: &SecretKey) -> Result<(), emuterra_secrets::SecretError> {
            self.inner.delete(key)
        }
        fn list(&self) -> Result<Vec<SecretKey>, emuterra_secrets::SecretError> {
            self.inner.list()
        }
        fn service(&self) -> &str {
            self.inner.service()
        }
        fn display_name(&self) -> &str {
            REFUSING_STORE_NAME
        }
    }
}

// ── the Windows shapes of a path in a host's own data ───────────────────────

/// **Windows paths in host data**.
///
/// The row asks for **one bookmark per shape**, saved, loaded and **connected**
/// against the loopback fixture, and the connect is the half that bites: a key
/// path that is stored but never reaches the authentication is a bookmark that
/// quietly logs in with something else. So every shape gets a server that
/// accepts **only the key at that path** — no password method at all — and a
/// config that names a **different** key of its own, which is on disk and which
/// the server refuses. The session that opens is therefore the proof that the
/// byte-for-byte path in the host's data is the path the connect read.
///
/// ## The three places the path has to come through
///
/// | The place | What it must not do |
/// |---|---|
/// | `bookmarks.toml` | lose a backslash, a non-ASCII letter, or the `\\localhost\C$` prefix |
/// | `target_for` → the resolution | — |
/// | `expand_one` → the key loader | hand it a spelling of the path that is not the file's own |
#[cfg(windows)]
mod windows_path_shapes {
    use super::*;
    use emuterra_session::bookmarks::Bookmark;
    use emuterra_session::bookmarks::BookmarkStore;
    use emuterra_sshcore::test_support::write_private_key;

    /// The line the fixture server sends once a shell is open — a byte that
    /// crossed the connection, which is what says the authentication happened.
    const GREETING: &str = "the bookmark's own key opened this session";

    /// One path shape of the row.
    struct Shape {
        /// What the shape is, for the failure message.
        label: &'static str,
        /// The tag of the test's own temporary root, so two shapes never share one.
        tag: &'static str,
        /// The identity file's path, built under that root — in the spelling a
        /// person writes, with `\`.
        identity: fn(&Path) -> PathBuf,
    }

    /// `…\acceptance batch 4\keys here\id ed25519` — a space in a folder **and**
    /// in the file name.
    fn a_spaced_path(root: &Path) -> PathBuf {
        root.join("acceptance batch 4")
            .join("keys here")
            .join("id ed25519")
    }

    /// A folder named the way this machine's owner would name it, and a key
    /// file named in Slovak — `…\Prijatelji i komšije\kľúče s medzerou\id_ed25519`.
    fn a_diacritic_path(root: &Path) -> PathBuf {
        root.join("Prijatelji i komšije")
            .join("kľúče s medzerou")
            .join("id_ed25519")
    }

    /// The **same folder**, reached through the machine's own admin share:
    /// `\\localhost\C$\Users\…\acceptance UNC\id ed25519`. Both spellings name
    /// one file; only one of them is what a person pastes out of Explorer's
    /// address bar.
    fn an_unc_path(root: &Path) -> PathBuf {
        unc_of(root).join("acceptance UNC").join("id ed25519")
    }

    /// `C:\a\b` becomes `\\localhost\C$\a\b`. The drive letter comes from the
    /// root the test was given, because the temporary root is where the machine
    /// says it is (`%TEMP%`), and a hard-coded `C$` would be a fixture that only
    /// works on one box.
    fn unc_of(path: &Path) -> PathBuf {
        let text = path.to_string_lossy().to_string();
        let letters: Vec<char> = text.chars().collect();
        assert!(
            letters.len() > 2 && letters[1] == ':' && (letters[2] == '\\' || letters[2] == '/'),
            "the test's root is a drive-absolute path: {text}"
        );
        let drive = letters[0].to_ascii_uppercase();
        let rest: String = letters[3..].iter().collect();
        PathBuf::from(format!("\\\\localhost\\{drive}$\\{rest}"))
    }

    /// A path **longer than `MAX_PATH`**, built out of ordinary folder names so
    /// that nothing but the total length is unusual.
    fn a_path_past_max_path(root: &Path) -> PathBuf {
        let mut deep = root.join("Production servers");
        for part in 0..60u32 {
            deep = deep.join(format!("kljuce-{part:02}"));
            if deep.to_string_lossy().chars().count() > 290 {
                break;
            }
        }
        deep.join("id_ed25519")
    }

    /// The four shapes the row names.
    const SHAPES: &[Shape] = &[
        Shape {
            label: "a space in the folder and in the file name",
            tag: "paths-space",
            identity: a_spaced_path,
        },
        Shape {
            label: "diacritics in the folder names",
            tag: "paths-diacritics",
            identity: a_diacritic_path,
        },
        Shape {
            label: "the machine's own admin share, \\localhost\\C$\\…",
            tag: "paths-unc",
            identity: an_unc_path,
        },
        Shape {
            label: "a path longer than MAX_PATH",
            tag: "paths-long",
            identity: a_path_past_max_path,
        },
    ];

    /// One shape: the key is written at the awkward path, saved into a
    /// bookmark, read back out of the file, and used to open a session.
    #[test]
    fn a_key_path_in_every_windows_shape_is_saved_loaded_and_used_to_connect() {
        for shape in SHAPES {
            let dir = TempDir::new(shape.tag);
            let runtime = Runtime::new().expect("a runtime");
            let port = a_free_port();
            let host_key = ed25519_key();
            let host_key_line = public_key_line(&host_key).expect("the host key writes as a line");
            let client_key = ed25519_key();

            // The key, at the shape's own path.
            let identity = (shape.identity)(&dir.0);
            std::fs::create_dir_all(identity.parent().expect("a parent directory"))
                .unwrap_or_else(|e| panic!("{}: the folders: {e}", identity.display()));
            write_private_key(&identity, &client_key)
                .unwrap_or_else(|e| panic!("{}: the key: {e}", identity.display()));

            // **The decoy**: a key the SSH config names, which **is** on this
            // machine and which the server does **not** accept. A connect that
            // read the config and never looked at the bookmark's own path fails
            // here, and fails for the reason this row is about.
            let decoy = dir.path("decoy_ed25519");
            let decoy_key = ed25519_key();
            write_private_key(&decoy, &decoy_key).expect("the decoy key is written");

            let server = runtime.block_on(spawn(
                ServerOptions {
                    host_key,
                    // **No password method at all**: the key is the only way in.
                    password: None,
                    authorized_keys: vec![client_key.public_key().clone()],
                    greeting: Some(format!("{GREETING}\r\n")),
                    ..Default::default()
                },
                bind(&runtime, port),
            ));

            let known_hosts = dir.path("known_hosts");
            std::fs::write(&known_hosts, format!("[{HOST}]:{port} {host_key_line}\n"))
                .expect("the known-hosts file is written");
            let config = dir.path("config");
            std::fs::write(
                &config,
                format!(
                    "Host *\n  IdentityFile {decoy}\n  PreferredAuthentications publickey\n  \
                     PubkeyAuthentication yes\n  PasswordAuthentication no\n  \
                     KbdInteractiveAuthentication no\n  UserKnownHostsFile {known_hosts}\n  \
                     StrictHostKeyChecking no\n",
                    decoy = config_value(&decoy),
                    known_hosts = config_value(&known_hosts),
                ),
            )
            .expect("the config is written");

            // ---- **save** and **load**: the file holds the path as written ----
            let written = identity.to_string_lossy().to_string();
            let name = format!("lab-{}", shape.tag.trim_start_matches("paths-"));
            let store =
                BookmarkStore::with_settings(dir.path("bookmarks.toml"), dir.path("settings.toml"));
            store
                .upsert(Bookmark {
                    name: name.clone(),
                    hostname: HOST.to_string(),
                    port,
                    user: USER.to_string(),
                    identity_file: Some(written.clone()),
                    ..Default::default()
                })
                .unwrap_or_else(|e| panic!("{}: the bookmark is saved: {e}", shape.label));
            let back = store
                .load()
                .unwrap_or_else(|e| panic!("{}: the file reads back: {e}", shape.label));
            let one = back
                .iter()
                .find(|entry| entry.name == name)
                .expect("the bookmark is in the file it was written to");
            assert_eq!(
                one.identity_file.as_deref(),
                Some(written.as_str()),
                "the path comes back byte for byte — every backslash, every letter \
                 with a mark, and the share prefix: {}",
                shape.label
            );

            let bookmarks = dir.path("bookmarks.toml");

            // Without this line the test below could only say "a session came
            // up".
            let choice = emuterra_ui::connect::target_for(&name, &config, Some(&bookmarks))
                .expect("the bookmark is a target");
            let resolved = emuterra_ui::connect::resolve_target(&choice.target, &config);
            assert_eq!(
                resolved
                    .identity_files
                    .first()
                    .map(|file| normalised(file))
                    .as_deref(),
                Some(normalised(&written).as_str()),
                "{}: the bookmark's key is the first identity the connect is offered — \
                 the config names {} and the resolution says {:?}",
                shape.label,
                config_value(&decoy),
                resolved.identity_files
            );

            let fixture = Fixture {
                _dir: dir,
                _runtime: runtime,
                port,
                config,
                bookmarks,
                _server: server,
                store: Arc::new(MemoryStore::new()),
                host_key_line,
            };

            // ---- **connect**: the window's own doors, over the loopback ----
            let calls = Arc::new(AtomicUsize::new(0));
            let mut app = a_window(&fixture, Arc::clone(&calls));
            let tabs_before = tab_count(&app);
            start_a_connect(&mut app, &name);
            wait_until(
                &mut app,
                &format!("{}: the session did not open", shape.label),
                |app| tab_count(app) > tabs_before,
            );
            let pane = app.active_index().expect("an active pane");
            wait_until(
                &mut app,
                &format!("{}: the greeting never arrived", shape.label),
                |app| app.pane_contains(pane, GREETING),
            );
            assert_eq!(
                fixture._server.authentications(),
                1,
                "{}: exactly one connection authenticated, and it can only have been \
                 with the key at {}",
                shape.label,
                written
            );
            assert_eq!(
                calls.load(Ordering::SeqCst),
                1,
                "and the window dialled one connect"
            );
        }
    }

    /// The two shapes are what the row **names**, and not a resemblance of
    /// them: the long one is past the old bound, and the share one is a share.
    #[test]
    fn the_long_shape_is_past_the_old_bound_and_the_unc_shape_is_a_share() {
        let dir = TempDir::new("paths-bound");
        let text = a_path_past_max_path(&dir.0).to_string_lossy().to_string();
        assert!(
            text.chars().count() > 260,
            "the shape under test is a path **past** `MAX_PATH`, and this one is \
             {} characters: {text}",
            text.chars().count()
        );
        assert!(
            an_unc_path(&dir.0)
                .to_string_lossy()
                .starts_with(r"\\localhost\"),
            "and the UNC shape is a share path and not a drive path in disguise"
        );
    }
}

/// **A session moved to a new window is alive there, and both windows connect
/// afterwards**.
///
/// A real server, a real connect, then the router's own steps (`new_application`,
/// `take_pane`, `adopt_pane`): the session's greeting is on the new window's grid,
/// the new window keeps pumping it, and the **same bookmark** connects from the
/// window the pane left and from the new window — a new window that did not know
/// the bookmark dialled `lab` as a host name.
#[test]
fn a_session_moved_to_a_new_window_is_alive_and_both_windows_still_connect() {
    let fixture = Fixture::with_greeting("move", Some("greeting-from-the-fixture"));
    fixture.a_bookmark();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut owner = a_window(&fixture, Arc::clone(&calls));

    start_a_connect(&mut owner, BOOKMARK);
    wait_until(&mut owner, "the session did not open", |app| {
        tab_count(app) > 1
    });
    wait_until(&mut owner, "the greeting did not arrive", |app| {
        (0..app.pane_count()).any(|i| app.pane_contains(i, "greeting-from-the-fixture"))
    });
    let index = (0..owner.pane_count())
        .find(|i| owner.pane_contains(*i, "greeting-from-the-fixture"))
        .expect("the pane that holds the greeting");

    // The router's *Detach*.
    let mut moved = owner.new_application().expect("a new window");
    let id = owner.pane_id(index).expect("the session's pane");
    let pane = owner.take_pane(id).expect("the pane is taken");
    moved.adopt_pane(pane);
    wait_until(
        &mut moved,
        "the moved pane did not show its session",
        |app| app.pane_contains(0, "greeting-from-the-fixture"),
    );
    assert!(
        moved
            .tab_titles()
            .iter()
            .any(|tab| !tab.home && tab.title == BOOKMARK),
        "the new window shows the session's tab"
    );

    // Both windows connect the same bookmark afterwards.
    let before = calls.load(Ordering::SeqCst);
    start_a_connect(&mut owner, BOOKMARK);
    wait_until(
        &mut owner,
        "the old window's second connect failed",
        |app| app.pane_count() == 2 && app.pane_contains(1, "greeting-from-the-fixture"),
    );
    start_a_connect(&mut moved, BOOKMARK);
    wait_until(&mut moved, "the new window's connect failed", |app| {
        app.pane_count() == 2
    });
    assert_eq!(calls.load(Ordering::SeqCst), before + 2);
    assert_eq!(
        fixture._server.authentications(),
        3,
        "three real authentications: the first session and one connect per window"
    );
}
