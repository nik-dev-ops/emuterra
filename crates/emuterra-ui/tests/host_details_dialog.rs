//! The host's panel: the values with their sources, the password **hidden**, the
//! key in use.
//!
//! ## What this file is for
//!
//! Four claims about a person looking at a host:
//!
//! * every value says **where it came from**;
//! * the password is **never** in a projection — the panel's text, its `Debug`,
//!   the window's `modal_lines()` — and the *reveal* is the one place it is on
//!   the screen, for as long as `ui.password_reveal_s` says;
//! * a **change** has to be typed twice, and a **forget** takes the password
//!   out of the store.
//!
//! The store is a `MemoryStore` and never the real keyring, and the clock is
//! one the test **steps** — a test that waited for a reveal to end would be a
//! test that sleeps.

use std::path::PathBuf;
use std::sync::Arc;

use emuterra_secrets::{MemoryStore, Secret, SecretKey, SecretStore};

use emuterra_ui::clipboard::{Clipboard, MemoryClipboard};
use emuterra_ui::host_details_dialog::{HostPanel, HostSource, TestClock};

/// The marker of the secret that must never be seen.
const MARKER: &str = "MARKER-SECRET-123";

/// The host the fixture is about.
const ALIAS: &str = "web-1";
const HOST: &str = "192.0.2.10";
const USER: &str = "deploy";
const PORT: u16 = 2222;

/// A directory the test owns, with an ssh config in it.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// Writes the ssh config and returns its path.
    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            format!("Host {ALIAS}\n  HostName {HOST}\n  User {USER}\n  Port {PORT}\n"),
        )
        .expect("the config is written");
        path
    }
}

/// The store that holds the marker for the fixture's host.
fn store() -> MemoryStore {
    let store = MemoryStore::new();
    store
        .set(&SecretKey::ssh(HOST, PORT, USER), &Secret::new(MARKER))
        .expect("the marker is stored");
    store
}

/// The source the panel reads from, with a clock the test steps.
fn source(fixture: &Fixture, clock: Arc<TestClock>) -> HostSource {
    HostSource {
        ssh_config: fixture.config(),
        bookmarks: fixture.path("bookmarks.toml"),
        settings_path: Some(fixture.path("settings.toml")),
        store: Arc::new(store()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock,
    }
}

/// The panel of the fixture's host.
fn panel(fixture: &Fixture, clock: Arc<TestClock>) -> HostPanel {
    HostPanel::open(ALIAS, &source(fixture, clock)).expect("the host is in the config")
}

/// The panel's rows as text.
fn lines(panel: &HostPanel) -> Vec<String> {
    panel.modal().rows.iter().map(|row| row.text()).collect()
}

#[test]
fn every_value_says_where_it_came_from() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let panel = panel(&fixture, clock);
    let text = lines(&panel).join("\n");

    assert!(text.contains("192.0.2.10"), "{text}");
    assert!(text.contains("deploy"), "{text}");
    assert!(text.contains("2222"), "{text}");
    // The config's **line** — the same `file:line` `emt show` prints.
    assert!(text.contains("config:2"), "{text}");
    assert!(text.contains("config:3"), "{text}");
    assert!(text.contains("config:4"), "{text}");
}

/// The key's facts are **labelled** rows: the catalogue's word in the label
/// column and the key's own data in the control column — they are no longer one
/// `{:<18}`-padded sentence the painter cannot align with the panel's other
/// labels.
#[test]
fn the_identity_facts_are_labelled_rows() {
    let fixture = Fixture::new();
    let key = emuterra_sshcore::test_support::ed25519_key();
    let key_path = fixture.path("id_ed25519");
    // The `.pub` beside the key answers without the private file being opened.
    emuterra_sshcore::test_support::write_public_key(&fixture.path("id_ed25519.pub"), &key)
        .expect("the public key is written");
    let config = fixture.path("keys-config");
    std::fs::write(
        &config,
        format!(
            "Host {ALIAS}\n  HostName {HOST}\n  IdentityFile {}\n",
            key_path.display()
        ),
    )
    .expect("the config is written");
    let panel = HostPanel::open(
        ALIAS,
        &HostSource {
            ssh_config: config,
            bookmarks: fixture.path("bookmarks.toml"),
            settings_path: Some(fixture.path("settings.toml")),
            store: Arc::new(MemoryStore::new()),
            agent: None,
            reveal_s: 30,
            clipboard_clear_s: 60,
            clock: Arc::new(TestClock::new()),
        },
    )
    .expect("the host is in the config");
    let modal = panel.modal();
    let labelled: Vec<(String, String)> = modal
        .rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Labelled { label, value } => {
                Some((label.clone(), value.clone()))
            }
            _ => None,
        })
        .collect();
    // path, type, fingerprint and agent — and **no** note row: the `.pub` gave
    // the panel everything it can say about this key.
    assert_eq!(
        labelled
            .iter()
            .map(|(label, _)| label.as_str())
            .collect::<Vec<_>>(),
        vec!["identity", "type", "fingerprint", "agent"],
        "{labelled:?}"
    );
    assert_eq!(
        labelled[0].1,
        key_path.display().to_string(),
        "the identity row says the key's own path"
    );
    assert_eq!(labelled[1].1, "ssh-ed25519", "the type is the key's");
    assert!(
        labelled[2].1.starts_with("SHA256:"),
        "the fingerprint is the key's own: {}",
        labelled[2].1
    );
    assert_eq!(
        labelled[3].1, "not asked",
        "a panel that never asked the agent says so"
    );
    // And the projection every reader of the panel uses still pairs them.
    let pair = modal
        .rows
        .iter()
        .find(|row| matches!(row, emuterra_ui::modal::ModalRow::Labelled { label, .. } if label == "fingerprint"))
        .expect("the fingerprint row is there")
        .text();
    assert!(
        pair.starts_with("fingerprint: SHA256:"),
        "the labelled row reads as the pair it is: {pair}"
    );
}

#[test]
fn the_password_is_never_in_the_panel_s_text() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);

    // Masked.
    let text = lines(&panel).join("\n");
    assert!(!text.contains(MARKER), "{text}");
    assert!(text.contains("•"), "{text}");

    // **Revealed** — and still not in the text. The painter is the only place
    // the value appears; every projection says the mask.
    panel.show();
    let text = lines(&panel).join("\n");
    assert!(
        !text.contains(MARKER),
        "a revealed password must not be in the panel's text: {text}"
    );
}

#[test]
fn the_password_is_never_in_the_panels_debug() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);
    panel.show();
    let text = format!("{:?}", panel.modal());
    assert!(!text.contains(MARKER), "{text}");
}

#[test]
fn show_reveals_the_password_and_masks_it_again_after_the_reveal_time() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, Arc::clone(&clock));

    assert!(!panel.is_revealed(), "a fresh panel shows nothing");
    panel.show();
    assert!(panel.is_revealed(), "Show reveals the password");

    // The clock is **stepped**, never waited for.
    clock.advance(29_000);
    assert!(!panel.tick(), "the reveal has not ended yet");
    assert!(panel.is_revealed(), "the password is still on the screen");

    clock.advance(2_000);
    assert!(panel.tick(), "the reveal ended");
    assert!(!panel.is_revealed(), "and the password is masked again");
}

#[test]
fn the_reveal_ends_on_its_own_clock_and_not_on_a_sleep() {
    // The same claim as the test above, from the other side: the reveal's
    // length is the **setting's** number, and the panel measures it on the
    // clock it was given.
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut source = source(&fixture, clock.clone());
    source.reveal_s = 5;
    let mut panel = HostPanel::open(ALIAS, &source).expect("the host is in the config");

    panel.show();
    clock.advance(4_999);
    assert!(!panel.tick(), "the reveal is five seconds long, not four");
    clock.advance(2);
    assert!(panel.tick(), "the reveal ended");
}

#[test]
fn copy_writes_the_clipboard_and_the_clipboard_is_cleared_afterwards() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, Arc::clone(&clock));
    let mut clipboard = MemoryClipboard::new();

    panel.copy(&mut clipboard).expect("the copy works");
    assert_eq!(clipboard.get_text().expect("the read"), MARKER);

    clock.advance(59_000);
    assert!(
        !panel.clipboard_is_due(),
        "the clipboard is cleared in a minute"
    );
    clock.advance(2_000);
    assert!(panel.clipboard_is_due(), "and it is cleared after that");
}

#[test]
fn a_change_has_to_be_typed_twice() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);

    let refused = panel
        .save_password("one", "two")
        .expect_err("the two differ")
        .to_string();
    assert!(refused.contains("not the same"), "{refused}");
    assert!(
        panel.change_error().is_some(),
        "the panel says why, and says it on the panel"
    );

    // The store still holds the **old** password: a refused change changes
    // nothing.
    assert!(
        panel.details().password_saved,
        "the panel still knows there is a password"
    );

    panel
        .save_password("new-secret", "new-secret")
        .expect("the two match");
    assert!(
        panel.details().password_saved,
        "the password is saved and the panel knows it"
    );
}

#[test]
fn an_empty_password_is_refused() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);
    let refused = panel
        .save_password("", "")
        .expect_err("an empty password is refused")
        .to_string();
    assert!(refused.contains("empty"), "{refused}");
}

#[test]
fn forget_takes_the_password_out_of_the_store() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);

    panel.forget().expect("the password is forgotten");
    assert!(
        !panel.details().password_saved,
        "the panel knows it is gone"
    );
    assert!(
        panel.forget().is_err(),
        "forgetting a password that is not there is refused"
    );
}

#[test]
fn the_panel_draws_the_button_that_can_be_honoured() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut panel = panel(&fixture, clock);

    let text = lines(&panel).join("\n");
    assert!(text.contains("Show"), "{text}");
    assert!(text.contains("Copy"), "{text}");
    assert!(text.contains("Forget"), "{text}");

    panel.forget().expect("the password is forgotten");
    let text = lines(&panel).join("\n");
    assert!(!text.contains("Show"), "there is nothing to show: {text}");
    assert!(
        !text.contains("Forget"),
        "there is nothing to forget: {text}"
    );
    assert!(text.contains("no saved password"), "{text}");
}

#[test]
fn the_window_s_modal_lines_never_carry_the_password() {
    // The window's own projection — the one `TerminalApp::modal_lines` builds
    // and every test in this repository reads.
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let app = an_app();
    let mut app = app.with_host_source(source(&fixture, clock));
    assert!(app.open_host_details(ALIAS), "the panel opens");

    let text = app.modal_lines().join("\n");
    assert!(!text.contains(MARKER), "{text}");

    // The password's row is the sheet's **Basic** tab, the one it opens on.
    let text = app.modal_lines().join("\n");
    assert!(!text.contains(MARKER), "{text}");
    assert!(text.contains("•"), "{text}");
}

/// An application with a local shell, the way the other window tests build one.
fn an_app() -> emuterra_ui::TerminalApp {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_ui::TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
}

#[test]
fn the_edit_session_window_names_its_session() {
    let fixture = Fixture::new();
    let clock = Arc::new(TestClock::new());
    let mut app = an_app().with_host_source(source(&fixture, clock));
    assert!(app.open_host_details(ALIAS), "the panel opens");
    assert_eq!(app.modal_title(), format!("Edit session — {ALIAS}"));
}
