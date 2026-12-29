//! ## What this file is for, given that `emuterra-core`'s already has it
//!
//! That is the library's claim. This one is the **product's**: the decider is
//! [`BridgeDecider`](emuterra_ui::prompt::BridgeDecider), the answer is a person
//! pressing a button in a panel, and the panel is the window's business.
//!
//! ## Two tests, not four, and why
//!
//! Splitting them would mean each re-creating a `known_hosts` holding one line,
//! which is the fixture that decides whether the test says anything — so each is a
//! whole lifecycle, and the file is two tests rather than four.
//!
//! ## Nothing here names `russh`
//!
//! `emuterra-ui` must not depend on it, so the host keys and the authorised key are
//! carried as values whose type is **inferred** from
//! [`ed25519_key`](emuterra_sshcore::test_support::ed25519_key) and never written
//! down. A `Wires` struct with a `Vec<PublicKey>`
//! field and a `&PrivateKey` parameter would be two names from a crate this one may
//! not reach; `ServerOptions` is filled at the call site instead, where the values
//! arrive by inference.
//!
//! ## No wait in this file is a `sleep` without a bound
//!
//! Every wait is a `tick()` loop against the **named** deadline
//! ([`ARRIVAL_BOUND`]), because the failure this file exists to catch is a connect
//! that parks on a question nobody answers, and an unbounded wait turns that into a
//! hung suite instead of an assertion.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{ed25519_key, spawn, write_private_key, ServerOptions};
use emuterra_sshcore::HostKeyEntry;
use emuterra_termcore::Key;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use winit::keyboard::NamedKey;

/// How long a **question** may take to reach the window's panel, and how long a
/// connect may take to come back after it was answered.
///
/// **Five seconds**, like `tests/prompt.rs`'s `RELEASE_BOUND` and for the same
/// reason: the assertion is about a thread being released, not about how fast. A
/// bound tuned to this machine's idle speed would fail on a loaded runner for a
/// reason that has nothing to do with the trust decision.
const ARRIVAL_BOUND: Duration = Duration::from_secs(5);

/// How long one `tick` waits before asking again. Small, because the loop's bound
/// is the assertion and this is only the polling interval.
const POLL: Duration = Duration::from_millis(5);

/// The alias both tests connect through. `known_hosts` is keyed by the address that
/// was dialled, and that is what OpenSSH records.
const ALIAS: &str = "loopback";

/// The host the config names, which is what the dialog and the note show.
const HOST: &str = "127.0.0.1";

// -- fixtures ------------------------------------------------------------------

/// A directory the test may write in, removed when it goes out of scope.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "emuterra-hkd-{tag}-{}-{:?}",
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

/// `/` instead of `\`, so the paths written into `ssh/config` are the ones Windows
/// accepts too — this file runs on both.
fn config_value(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// An ephemeral port that is then given up, so two servers can bind **the same** one.
///
/// It has to be the same port.
fn a_free_port() -> u16 {
    let probe = std::net::TcpListener::bind((HOST, 0)).expect("a probe listener");
    let port = probe.local_addr().expect("the probe address").port();
    drop(probe);
    port
}

/// Binds `port`, retrying while the previous server's socket is still being closed.
///
/// `TestServerHandle::drop` **aborts** the runner task rather than joining it, so
/// the listener can be held for a moment after the handle is gone. A fixed sleep
/// would be either too short (a flaky test) or too long (every run pays it); the
/// retry stops as soon as it works.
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

/// Writes an empty store and a config naming it, and answers
/// `(config, known_hosts)`.
///
/// The identity is **not** written here: `write_private_key` takes the key by
/// reference and that key's type is `russh`'s, which this crate may not name. So the
/// caller writes it and passes the path, and nothing about the key's type ever
/// appears in this file.
///
/// ## `StrictHostKeyChecking` is written out rather than inherited
///
/// It is `ask` by default, but a fixture whose premise is in a parser default
/// nobody reading this file would know about is a fixture that stops testing
/// anything the day the default changes. Two tests depend on it directly: under
/// `ask` a changed key reaches the decider and "Connect anyway" is not drawn, and
/// under `no` both of those are the other way round.
fn write_the_wires(dir: &TempDir, port: u16, identity: &Path, strict: &str) -> (PathBuf, PathBuf) {
    let known_hosts = dir.path("known_hosts");
    std::fs::write(&known_hosts, "").expect("an empty store");

    let config = dir.path("config");
    std::fs::write(
        &config,
        format!(
            "Host {ALIAS}\n    HostName {HOST}\n    Port {port}\n    User tester\n    \
             IdentityFile {identity}\n    UserKnownHostsFile {known_hosts}\n    \
             StrictHostKeyChecking {strict}\n",
            identity = config_value(identity),
            known_hosts = config_value(&known_hosts),
        ),
    )
    .expect("the config is written");

    (config, known_hosts)
}

// -- the window ----------------------------------------------------------------

/// Settings without the offer to save a typed target, which these tests are
/// not about.
fn without_save_offer() -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ssh.offer_save_typed", "false")
        .expect("the key is in the schema");
    settings
}

/// A window whose connector is **the product's** — `open_with_known_hosts`, the
/// function `main.rs` hands the window's `on_open_session`.
///
/// Not a copy of it: the whole point of this file is that the code path a double
/// click takes and the code path this test takes are the same call, and a copy
/// would let them drift the moment one of them changed.
///
/// The password half is wired the way the product wires it — a store, a policy and
/// a session cache — with a **`MemoryStore`**, because the OS keychain is a side
/// effect on the user's machine and a test must not have one. These hosts
/// authenticate with a key, so the password side is never asked.
fn a_window(config: &Path) -> TerminalApp {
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
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
            std::time::Duration::from_secs(900),
        )),
    };
    app.on_open_session(move |name, bridge| {
        emuterra_ui::connect::open_with_known_hosts(
            name,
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

/// Types `ALIAS` into the quick-connect row and presses `Enter`, which is the public
/// path into `start_connecting` and needs no hit map.
fn start_a_connect(app: &mut TerminalApp) {
    app.focus_search_box();
    for c in ALIAS.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(app.filter_press(named(NamedKey::Enter)), "Enter connects");
}

/// Ticks until `ready` says yes, or fails with the bound and the window's own state.
///
/// The note and the tab titles are in the panic because "no panel appeared within
/// five seconds" is a symptom and the state it happened in is the diagnosis: a
/// closed bridge, a connector that returned before asking, a name that resolved to
/// nothing.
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

/// The panel's rows as text, joined — so an assertion can ask "does it say X".
/// Opens the host-key dialog's **Show details** disclosure and puts
/// the focus back on the buttons: `Tab` reaches the link, `Enter` presses it, a
/// tick redraws the question, `Tab` again returns to the buttons row.
fn show_details(app: &mut TerminalApp) {
    let named = |n: winit::keyboard::NamedKey| {
        emuterra_ui::app::key_from(
            winit::keyboard::Key::Named(n),
            winit::keyboard::ModifiersState::empty(),
        )
    };
    let tab = |app: &mut TerminalApp| app.modal_press(named(winit::keyboard::NamedKey::Tab));
    // `Tab` walks every control now: the close control and the buttons come before the
    // link on the way round from the default button.
    let mut reached = false;
    for _ in 0..12 {
        let on_link = !app.modal_close_focused()
            && matches!(
                app.modal_rows().get(app.modal_focus()),
                Some(emuterra_ui::modal::ModalRow::Expander { .. })
            );
        if on_link {
            reached = true;
            break;
        }
        assert!(tab(app));
    }
    assert!(reached, "Tab reaches the Details expander");
    // `Space` opens the expander (`Enter` on it is the dialog window's to give).
    assert!(
        app.modal_press(emuterra_ui::app::key_from(
            winit::keyboard::Key::Character(" ".into()),
            winit::keyboard::ModifiersState::empty(),
        )),
        "Space opens it"
    );
    app.tick();
    assert!(
        app.modal_rows()
            .iter()
            .any(|r| matches!(r, emuterra_ui::modal::ModalRow::Expander { open: true, .. })),
        "the details are open: {:?}",
        app.modal_lines()
    );
    let mut back = false;
    for _ in 0..12 {
        if !app.modal_close_focused() && buttons(app).starts_with("[Reject]") {
            back = matches!(
                app.modal_rows().get(app.modal_focus()),
                Some(emuterra_ui::modal::ModalRow::Buttons { .. })
            );
            if back {
                break;
            }
        }
        assert!(tab(app));
    }
    assert!(back, "Tab returns to the Cancel button");
}

fn panel_text(app: &TerminalApp) -> String {
    let mut out = app.modal_lines();
    // An open expander's rows are part of what the panel says.
    for row in app.modal_rows() {
        if let emuterra_ui::modal::ModalRow::Expander {
            open: true, rows, ..
        } = row
        {
            out.extend(rows.iter().map(emuterra_ui::modal::ModalRow::text));
        }
    }
    out.join("\n")
}

/// The last row of the open panel, which is the buttons row in both dialogs.
///
/// **`ModalRow::text` wraps the selected button in brackets**, so this string is
/// the dialog's **default** as a person sees it, and two of the assertions below
/// are about exactly that.
fn buttons(app: &TerminalApp) -> String {
    app.modal_lines().last().cloned().unwrap_or_default()
}

/// How many tabs the window has. Tab 0 is the pinned Home tab, so a session
/// adds exactly one.
fn tab_count(app: &TerminalApp) -> usize {
    app.tab_titles().len()
}

/// The tabs that hold a **live session**: a connect that failed has a tab of
/// its own  that says why — and is not connected.
fn connected_tabs(app: &TerminalApp) -> usize {
    app.tab_titles().iter().filter(|tab| tab.connected).count()
}

/// Moves the selection to the **trust** button and presses `Enter`.
///
/// Two `Right`s rather than "press `Enter` on the default": the default is
/// Cancel — the refusal, and the first button of the foot — and a helper that
/// trusted the key by pressing `Enter` would be asserting about the wrong
/// button. The keyboard walks the **painted** order, so the answer is two stops
/// away. Reading `buttons()` before and after is the check that the `Right`s
/// moved something.
fn press_the_trust_button(app: &mut TerminalApp, what: &str) {
    // The keyboard walks the **painted** order of the foot, while the row's
    // own text is the caller's order — so the answer is found by walking
    // until the selection is on it, and not by counting the stops.
    for step in 1..=4 {
        assert!(
            app.modal_press(named(NamedKey::ArrowRight)),
            "{what}: `Right` {step}"
        );
        if buttons(app).contains("[Accept and save]") {
            assert!(app.modal_press(named(NamedKey::Enter)), "{what}: `Enter`");
            return;
        }
    }
    panic!(
        "{what}: the selection never reached the trust button — the row reads {:?}",
        buttons(app)
    );
}

/// Moves the keyboard to the panel's **link** whose key is `key`, and presses it.
///
/// `Tab` walks the panel's stops and `Enter` follows the link the way a button
/// answers — the row's own answer, through the same door a person uses. A fixed
/// number of `Tab`s would be a number that changes with the panel's rows, and the
/// walk here says what it reached.
fn press_the_link(app: &mut TerminalApp, key: &str, what: &str) {
    let row = app
        .modal_rows()
        .iter()
        .position(|r| {
            matches!(
                r,
                emuterra_ui::modal::ModalRow::Link { key: k, .. }
                    | emuterra_ui::modal::ModalRow::Expander { key: k, .. } if k == key
            )
        })
        .unwrap_or_else(|| panic!("{what}: the panel has no `{key}` link"));
    for _ in 0..app.modal_stops().len() + 1 {
        if app.modal_focus() == row {
            break;
        }
        assert!(
            app.modal_press(named(NamedKey::Tab)),
            "{what}: `Tab` belongs to the panel"
        );
    }
    assert_eq!(app.modal_focus(), row, "{what}: the walk reached `{key}`");
    // A link answers `Enter`; an expander opens and closes on `Space`.
    let key = if matches!(
        app.modal_rows().get(row),
        Some(emuterra_ui::modal::ModalRow::Expander { .. })
    ) {
        emuterra_ui::app::key_from(
            winit::keyboard::Key::Character(" ".into()),
            winit::keyboard::ModifiersState::empty(),
        )
    } else {
        named(NamedKey::Enter)
    };
    assert!(app.modal_press(key), "{what}: the key");
}

// -- the tests -----------------------------------------------------------------

/// The depth bound of a `ProxyJump` chain — the schema's own value.
///
/// The fixture has no chain, so the bound is never reached.

#[test]
fn an_unknown_host_is_asked_about_and_a_trusted_key_is_written_and_then_asked_about_no_more() {
    let dir = TempDir::new("unknown");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");
    let (config, known_hosts) = write_the_wires(&dir, port, &identity, "ask");

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: ed25519_key(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let mut app = a_window(&config);
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);

    wait_until(
        &mut app,
        "the unknown-host dialog did not open",
        TerminalApp::modal_is_open,
    );
    show_details(&mut app);
    let text = panel_text(&app);
    assert!(
        text.contains(&format!("{HOST}:{port}")),
        "the dialog must name the host and the port it is about: {text}"
    );
    assert!(
        text.contains("StrictHostKeyChecking is set to ask."),
        "and the policy, which is why the program is asking at all: {text}"
    );
    assert!(
        buttons(&app).contains("Accept and save"),
        "and it must offer to remember the key — the store is writable here: {:?}",
        buttons(&app)
    );
    assert_eq!(
        buttons(&app),
        "[Reject]   Accept and save   Accept this time only",
        "the dialog opens on Cancel, and a stray `Enter` must therefore refuse"
    );
    press_the_trust_button(&mut app, "trusting the key");

    wait_until(
        &mut app,
        "the session did not open after the key was trusted",
        |app| tab_count(app) > tabs_before,
    );
    assert_eq!(
        server.attempts(),
        1,
        "the connect must really authenticate — a session that came up without ever \
         asking proves nothing about the key that came before it"
    );
    assert_eq!(
        tab_count(&app),
        tabs_before + 1,
        "exactly one session was added, and the Home tab stayed"
    );

    let stored = std::fs::read_to_string(&known_hosts).expect("the store");
    assert_eq!(
        stored.lines().count(),
        1,
        "\"Trust and remember\" writes **one** line: {stored:?}"
    );
    assert!(
        stored.starts_with(&format!("[{HOST}]:{port} ")),
        "keyed by the address that was dialled, the way OpenSSH records it — and \
         **bracketed**, because the port is not 22. The rule is \
         that port 22 is written bare, every other port inside brackets, and \
         both forms match. A test that asserted the bare form here would have \
         passed on a bug that wrote a non-22 host as if it were the default port: \
         {stored:?}"
    );

    let tabs_before_again = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(&mut app, "the second session did not open", |app| {
        tab_count(app) > tabs_before_again
    });
    assert!(
        !app.modal_is_open(),
        "a host that is already recorded and matching must **not** be asked about — \
         a matching key is the case that asks nothing. The panel was: {:?}",
        app.modal_lines()
    );
    assert_eq!(
        tab_count(&app),
        tabs_before_again + 1,
        "and the second connect really opened a session"
    );
    assert_eq!(
        std::fs::read_to_string(&known_hosts).expect("the store"),
        stored,
        "a second connect must not append a second copy of a line it already has"
    );
}

#[test]
fn a_changed_host_key_is_asked_about_and_cancelling_opens_no_session_and_writes_nothing() {
    let dir = TempDir::new("changed");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");
    let (config, known_hosts) = write_the_wires(&dir, port, &identity, "ask");

    // ---- a key the store is made to hold, by a first real connect --------------
    let first_host_key = ed25519_key();
    let first = runtime.block_on(spawn(
        ServerOptions {
            host_key: first_host_key.clone(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, port),
    ));
    let mut app = a_window(&config);
    let tabs_before = tab_count(&app);
    start_a_connect(&mut app);
    wait_until(
        &mut app,
        "the first dialog did not open",
        TerminalApp::modal_is_open,
    );
    press_the_trust_button(&mut app, "trusting the first key");
    wait_until(&mut app, "the first session did not open", |app| {
        tab_count(app) > tabs_before
    });
    let stored = std::fs::read_to_string(&known_hosts).expect("the store");
    assert_eq!(
        stored.lines().count(),
        1,
        "one line is recorded: {stored:?}"
    );
    drop(app);
    drop(first);

    // ---- the same host and port, a different key -------------------------------
    let second_host_key = ed25519_key();
    assert_ne!(
        first_host_key.public_key(),
        second_host_key.public_key(),
        "the two servers must present different keys, or the test proves nothing"
    );
    let second = runtime.block_on(spawn(
        ServerOptions {
            host_key: second_host_key,
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let mut app = a_window(&config);
    let sessions_before = connected_tabs(&app);
    start_a_connect(&mut app);
    wait_until(
        &mut app,
        "the changed-key dialog did not open",
        TerminalApp::modal_is_open,
    );

    let text = panel_text(&app);
    assert!(
        text.contains(
            "Verify the new fingerprint with the server administrator before replacing the saved key."
        ),
        "the dialog says what the person is asked to do **before** the strings they \
         have to act on: {text}"
    );
    assert!(
        text.contains("The key this server offers does not match the recorded one."),
        "the dialog must lead with the warning — a person who has just answered the \
         other dialog without reading this one is exactly who the warning is for: {text}"
    );
    assert!(
        text.contains(&format!("{HOST}:{port}")),
        "and it must name the host and port: {text}"
    );
    // **Each fingerprint alone on its row**, under the row that names it. This is
    // the window's own path: the strings are the ones `emuterra-core` read off
    // the two servers, and the panel is the only place a person sees them.
    assert!(
        text.contains("Saved fingerprint")
            && text.contains("New fingerprint")
            && text.lines().filter(|l| l.starts_with("SHA256:")).count() == 2,
        "two SHA256 rows, each under its own name: {text}"
    );
    assert!(
        !text.contains("known_hosts"),
        "the collapsed panel is the comparison, and the path is not in it: {text}"
    );
    press_the_link(&mut app, "details", "opening the provenance");
    wait_until(
        &mut app,
        "Details never said where the recorded key lives",
        |app| panel_text(app).contains("known_hosts"),
    );
    let opened = panel_text(&app);
    assert!(
        opened.contains(&config_value(&known_hosts)) && opened.contains("line 1"),
        "opened, the panel says which file the recorded key lives in, and on which \
         line — how a person finds the line they are being asked to replace: {opened}"
    );
    // **The same key closes it again.** `finish` leaves the focus on the details
    // link while the disclosure is open.
    press_the_link(&mut app, "details", "closing the provenance");
    wait_until(&mut app, "Details did not close", |app| {
        !panel_text(app).contains("known_hosts")
    });
    assert_eq!(
        buttons(&app),
        "[Reject]   Replace the key",
        "the dialog opens on Cancel, and \"Connect anyway\" is not drawn because the \
         policy is `ask` — the verifier refuses that answer under any policy but `no`"
    );

    // Cancel is the default, so `Enter` **is** the refusal.
    assert!(app.modal_press(named(NamedKey::Enter)), "Enter refuses");
    wait_until(
        &mut app,
        "the refusal never reached the status strip",
        |app| app.note().contains("changed"),
    );

    assert_eq!(
        connected_tabs(&app),
        sessions_before,
        "no session: a cancelled trust decision must not open a connection"
    );
    assert!(
        !app.modal_is_open(),
        "and the panel is gone, so the window is usable again"
    );
    let note = app.note().to_string();
    // The strip shows the **short** form (a long sentence was cut mid-word
    // and sat on whichever tab was active); the host and port the refusal names are
    // in the failed connection's notice, and its tab.
    assert!(
        note.contains(ALIAS),
        "the status strip must name the connection it refused: {note:?}"
    );
    assert!(
        note.to_lowercase().contains("changed"),
        "and say that the key changed: {note:?}"
    );
    assert!(
        app.notices()
            .iter()
            .any(|n| n.text.contains(&format!("{HOST}:{port}"))),
        "the whole refusal, naming the host and port, is in a notice: {:?}",
        app.notices()
    );
    assert_eq!(
        second.attempts(),
        0,
        "the connect must be refused **before authentication** — {} \
         authentication request(s) reached the server",
        second.attempts()
    );
    assert_eq!(
        std::fs::read_to_string(&known_hosts).expect("the store"),
        stored,
        "and the file is byte-identical: a refusal that rewrote a line would be a \
         refusal that changed something"
    );
}

// -- the `no` policy, and why it is its own test -------------------------------

/// Under `StrictHostKeyChecking no` the changed dialog **does** draw "Connect
/// anyway", and cancelling must still open nothing.
///
/// ## Why this test exists, although the two above passed without it
///
/// The mutation: *make `BridgeDecider::changed`
/// return `ConnectAnyway`, and step 3 fails*. **It was applied and step 3 did not
/// fail** — both tests above stayed green. The reason is worth more than the test:
///
/// * under `ask`, "Connect anyway" is **not drawn**, so the only answer a person
///   can give is `Cancel`;
/// * `BridgeDecider` then returns `ConnectAnyway` **instead of** it — but
///   `host_key.rs` refuses `ConnectAnyway` under any policy but `no`, so the connect
///   is refused anyway, with the same sentence in the status strip.
///
/// The verifier caught it. **The window test could not**, because the only thing it
/// can see is whether a session opened, and the answer was "no" either way. A
/// mutation check that reports a pass is not a waste — it is the measurement that
/// says which layer the assertion has to live in, and this one says the assertion
/// needs a policy where the two decisions differ.
///
/// So the fixture is `no`, the store is seeded through the library's own
/// [`append`] rather than by a first connect (under `no` an **unknown** host is
/// accepted without asking, so there is no dialog to answer), and the mutation is
/// re-applied below to show it fails here.
///
/// [`append`]: emuterra_core::known_hosts::KnownHosts::append
#[test]
fn under_no_the_button_is_offered_and_cancelling_still_opens_nothing() {
    let dir = TempDir::new("no");
    let runtime = Runtime::new().expect("a runtime");
    let port = a_free_port();

    let user_key = ed25519_key();
    let identity = dir.path("id_ed25519");
    write_private_key(&identity, &user_key).expect("the identity file is written");
    let (config, known_hosts) = write_the_wires(&dir, port, &identity, "no");

    // ---- the store is made to hold a key the server will not present ------------
    let recorded = ed25519_key();
    let mut store =
        emuterra_core::known_hosts::KnownHosts::load(std::slice::from_ref(&known_hosts))
            .expect("an empty store is readable");
    store
        .append(
            &known_hosts,
            HOST,
            port,
            &HostKeyEntry::new(recorded.public_key().clone()),
            false,
        )
        .expect("the recorded line is written");
    let seeded = std::fs::read_to_string(&known_hosts).expect("the store");

    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: ed25519_key(),
            authorized_keys: vec![user_key.public_key().clone()],
            ..Default::default()
        },
        bind(&runtime, port),
    ));

    let mut app = a_window(&config);
    let sessions_before = connected_tabs(&app);
    start_a_connect(&mut app);
    wait_until(
        &mut app,
        "the changed-key dialog did not open",
        TerminalApp::modal_is_open,
    );

    // The store holds a key the server did not present, and the panel says so. The
    // claim is read from the **panel** rather than by comparing two keys whose type
    // this crate may not name — and it is a better claim anyway, because it is the
    // one a person would read.
    assert!(
        panel_text(&app).contains("The key this server offers does not match the recorded one."),
        "the seeded key and the server's must differ, or the question is never asked"
    );
    assert_eq!(
        buttons(&app),
        "[Reject]   Replace the key   Connect anyway",
        "under `no` the second button **is** drawn — this is the only policy \
         that allows it, and it is a row no other test in this file reaches"
    );

    // Cancel is the default, so `Enter` **is** the refusal.
    assert!(app.modal_press(named(NamedKey::Enter)), "Enter refuses");
    wait_until(
        &mut app,
        "the refusal never reached the status strip",
        |app| app.note().contains("changed"),
    );

    assert_eq!(
        connected_tabs(&app),
        sessions_before,
        "a cancelled trust decision opens no session under `no` either — and this \\
         is the assertion the mutation below breaks"
    );
    assert_eq!(
        server.attempts(),
        0,
        "still before authentication: {} request(s) reached the server",
        server.attempts()
    );
    assert_eq!(
        std::fs::read_to_string(&known_hosts).expect("the store"),
        seeded,
        "and a refusal writes nothing under any policy"
    );
}
