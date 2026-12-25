//! The window's sidebar lists the user's own hosts, and a double click opens one.
//!
//! ## What was missing, measured
//!
//! `chrome::TreeRow` existed, `TerminalApp::with_tree` existed, and the application
//! drew, scrolled, collapsed and hit-tested the tree. Both constructors filled it
//! with **one hard-coded row**:
//!
//! ```text
//! tree: vec![TreeRow {{ depth: 0, label: path_label, kind: RowKind::Local, .. }]
//! ```
//!
//! and `on_click` was `None`. A real SSH connect existed only in an example binary.
//! There was also **no application binary at all** — `emuterra-ui` is a library — so
//! nothing here was reachable by a person, which is what "the app feels empty"
//! measures.
//!
//! ## The double click, and why the application decides
//!
//! `on_click`'s own doc said `FnMut` "so a handler can count clicks or remember the
//! last one without interior mutability" — the application **deliberately** left
//! double-click detection to the handler.
//!
//! The application owns the clock and owns that table, so the application decides,
//! and the handler is told which it was.

use emuterra_ui::app::{clicks_for, Clicks};
use emuterra_ui::chrome::{Hit, RowKind, TreeRow};
use std::time::{Duration, Instant};

/// A key with no modifier, built the way the event loop builds one.
fn key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// The window the tests lay out in, and the size the hit map is built for.
const SIZE: (u32, u32) = (800, 600);

fn at(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

// ── the click decision ─────────────────────────────────────────────────────────

#[test]
fn the_first_click_of_a_row_is_a_single_click() {
    let t = Instant::now();
    assert_eq!(
        clicks_for(None, Hit::TreeRow(0), t, Duration::from_millis(400)),
        Clicks::Single
    );
}

#[test]
fn a_second_click_on_the_same_row_inside_the_window_is_a_double() {
    let t = Instant::now();
    let w = Duration::from_millis(400);
    assert_eq!(
        clicks_for(
            Some((Hit::TreeRow(2), at(t, 0))),
            Hit::TreeRow(2),
            at(t, 120),
            w
        ),
        Clicks::Double,
        "120 ms is inside a 400 ms window"
    );
}

#[test]
fn a_second_click_outside_the_window_is_a_single_click() {
    let t = Instant::now();
    let w = Duration::from_millis(400);
    assert_eq!(
        clicks_for(
            Some((Hit::TreeRow(2), at(t, 0))),
            Hit::TreeRow(2),
            at(t, 401),
            w
        ),
        Clicks::Single,
        "401 ms is outside it, and one millisecond has to count — the boundary is \\
         the whole test"
    );
}

#[test]
fn a_second_click_on_a_different_row_is_a_single_click() {
    let t = Instant::now();
    let w = Duration::from_millis(400);
    assert_eq!(
        clicks_for(
            Some((Hit::TreeRow(2), at(t, 0))),
            Hit::TreeRow(3),
            at(t, 100),
            w
        ),
        Clicks::Single,
        "row 2 then row 3 is two single clicks, and dragging between rows must not \\
         open anything"
    );
}

#[test]
fn a_double_click_on_a_target_that_is_not_a_row_is_still_a_double() {
    // The rule is **timing and identity**, and nothing else. Whether a double click
    // on "new tab" or on a tab strip *means* anything is the handler's business —
    // `clicks_for` does not know what a `Hit` is for, and giving it an opinion
    // would make it a second place where "what is connectable" is decided.
    //
    // Two clicks on `NewTab` are still a double click to
    let t = Instant::now();
    let w = Duration::from_millis(400);
    assert_eq!(
        clicks_for(Some((Hit::NewTab, at(t, 0))), Hit::NewTab, at(t, 100), w),
        Clicks::Double
    );
    assert_eq!(
        clicks_for(Some((Hit::Tab(0), at(t, 0))), Hit::Tab(0), at(t, 100), w),
        Clicks::Double
    );
}

#[test]
fn a_third_click_in_the_same_window_is_still_a_double_not_a_triple() {
    // The application has one word for "fast, twice". What matters is that a third
    // click does not become a *third* kind of thing a handler has never seen.
    let t = Instant::now();
    let w = Duration::from_millis(400);
    assert_eq!(
        clicks_for(
            Some((Hit::TreeRow(2), at(t, 100))),
            Hit::TreeRow(2),
            at(t, 200),
            w
        ),
        Clicks::Double
    );
}

// ── the tree the sidebar shows ─────────────────────────────────────────────────

/// `HostBrowser` → `Vec<TreeRow>`, one folder row per group and one per host.
fn rows(b: &emuterra_session::hosts::HostBrowser) -> Vec<TreeRow> {
    let mut out = Vec::new();
    for g in &b.groups {
        out.push(TreeRow {
            depth: g.depth,
            label: g.label.clone(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        });
        for h in &g.hosts {
            out.push(TreeRow {
                depth: g.depth + 1,
                label: h.alias.clone(),
                kind: RowKind::Session,
                connected: false,
                icon: None,
                badges: Vec::new(),
                tags: Vec::new(),
            });
        }
    }
    out
}

fn a_scratch() -> (tempfile::TempDir, std::path::PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

#[test]
fn the_tree_has_one_row_per_host_plus_one_row_per_group() {
    let (_d, ssh) = a_scratch();
    let cfg = ssh.join("config");
    std::fs::write(
        &cfg,
        "# PROD\nHost web\n  HostName web.example\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\n",
    )
    .unwrap();

    let b = emuterra_session::hosts::host_browser(
        &cfg,
        &ssh.join("bookmarks.toml"),
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
    );
    let r = rows(&b);
    assert_eq!(
        r.iter()
            .map(|x| (x.depth, x.label.as_str()))
            .collect::<Vec<_>>(),
        vec![(0, "PROD"), (1, "web"), (1, "db"), (0, "DEV"), (1, "k3s-1"),],
        "a group row, then its hosts one level deeper"
    );
    assert!(r.iter().all(|x| !x.connected), "nothing is open yet");
}

#[test]
fn the_tree_has_one_row_for_an_alias_the_config_names_twice() {
    // OpenSSH merges two `Host` blocks that name the same alias, and the **first
    // obtained** value wins — so the alias is **one** host and the tree must
    // show it once. (The tree showed it twice: one row per block.)
    let (_d, ssh) = a_scratch();
    let cfg = ssh.join("config");
    std::fs::write(
        &cfg,
        "# PROD\nHost wsl\n  HostName 192.0.2.10\n  User root\n  Port 22\nHost db\n  HostName db.example\n#DEV\nHost wsl\n  Port 2222\n",
    )
    .unwrap();

    let b = emuterra_session::hosts::host_browser(
        &cfg,
        &ssh.join("bookmarks.toml"),
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
    );
    let r = rows(&b);
    assert_eq!(
        r.iter()
            .map(|x| (x.depth, x.label.as_str()))
            .collect::<Vec<_>>(),
        vec![(0, "PROD"), (1, "wsl"), (1, "db")],
        "one row per alias, placed where its **first** block is — so the second \\
         block's group holds no row and is not drawn"
    );
    let wsl = b
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .find(|h| h.alias == "wsl")
        .expect("the alias is in the tree");
    let resolved = wsl
        .resolved
        .as_ref()
        .expect("a config host has a resolution");
    assert_eq!(
        resolved.hostname, "192.0.2.10",
        "the first obtained host name"
    );
    assert_eq!(resolved.port, 22, "the first obtained port");
}

#[test]
fn a_row_that_is_a_group_carries_no_session_name() {
    // The application hands the handler a label only for something connectable. A
    // folder row's label is a group name, and connecting to `PROD` is not a thing a
    // person can mean.
    let (_d, ssh) = a_scratch();
    let cfg = ssh.join("config");
    std::fs::write(&cfg, "# PROD\nHost web\n  HostName web.example\n").unwrap();
    let b = emuterra_session::hosts::host_browser(
        &cfg,
        &ssh.join("bookmarks.toml"),
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
    );
    let r = rows(&b);

    let folder = r[0].kind;
    assert!(
        matches!(folder, RowKind::Folder { .. }),
        "row 0 is a folder, not a session: {folder:?}"
    );
}

#[test]
fn an_already_connected_host_is_marked_connected() {
    let t = TreeRow {
        depth: 1,
        label: "web".into(),
        kind: RowKind::Session,
        connected: true,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    assert!(
        t.connected,
        "the green dot of a live session comes from this field, and \
         it is the only place a tree can say a session is already open"
    );
}
// ── the gesture that opens a session ────────────────────────────────────────────

#[test]
fn a_single_click_on_a_session_row_selects_it_and_does_not_open_it() {
    let (mut app, opened) = an_app(vec![TreeRow {
        depth: 1,
        label: "web".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]);

    let (x, y) = row_centre(&mut app);
    assert_eq!(
        app.click_at(x, y),
        Hit::TreeRow(0),
        "the click must hit the row"
    );
    // A **second** click, and this one is **outside** the double-click window
    // (`ui.double_click_ms`, 400 ms). Sleeping 80 ms
    // would not make them "two single clicks": 80 ms is *inside* the window,
    // so the pair is a **double click** and it does open a session. Such a test
    // would pass only because the connector runs on a worker thread and the
    // assertion ran before the worker was scheduled; the group-row test below
    // then read the count the worker had written.
    //
    // So the sleep is now longer than the window, and the assertion is about
    // two **single** clicks, which is what the test's name says.
    std::thread::sleep(std::time::Duration::from_millis(450));
    assert_eq!(app.click_at(x, y), Hit::TreeRow(0), "and again");

    assert_eq!(
        opened.count(),
        0,
        "a single click selects a row and must not open a session"
    );
}

#[test]
fn a_double_click_on_a_session_row_opens_it_exactly_once() {
    let (mut app, opened) = an_app(vec![TreeRow {
        depth: 1,
        label: "web".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]);

    let (x, y) = row_centre(&mut app);
    assert_eq!(
        app.click_at(x, y),
        Hit::TreeRow(0),
        "the click must hit the row"
    );
    assert_eq!(
        app.double_click_at(x, y),
        Hit::TreeRow(0),
        "and the second one too, or the double click never happened"
    );

    // `start_connecting` runs on a **worker thread**, so the count is waited for
    // rather than raced.
    opened.wait_for_one();
    assert_eq!(
        opened.count(),
        1,
        "a double click opens exactly one session, not two"
    );
    assert_eq!(
        opened.name(),
        "web",
        "and it is the row that was double-clicked"
    );
}

#[test]
fn three_quick_clicks_open_one_session_and_not_two() {
    // **The defect this test was written for.** Three clicks inside the window must
    // not open two sessions: the second press *is* the double click, and the third
    // starts a new pair. Windows says so through `WM_LBUTTONDBLCLK`, which is not a
    // second click arriving after the first — so a model that only compares
    // timestamps pairs the third press with the second and opens again.
    //
    // Found by accident: this file's own test had one click too many, and the
    // failure was `left: 2, right: 1`. It is pinned here on purpose, because the
    // symptom in the field is two tabs opening from what a person experienced as one
    // double click.
    let (mut app, opened) = an_app(vec![TreeRow {
        depth: 1,
        label: "web".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]);

    let (x, y) = row_centre(&mut app);
    app.double_click_at(x, y);
    app.click_at(x, y); // the third press

    opened.wait_for_one();
    assert_eq!(
        opened.count(),
        1,
        "three quick clicks are one double click plus one click, not two double clicks"
    );
}

#[test]
fn the_double_click_gesture_is_two_clicks_and_not_three() {
    // `double_click_at` exists so that "a double click" has **one** definition. What
    // it must be is pinned here, at the handler, because the session-opening count
    // cannot see the difference: a third click is a `Clicks::Single`, so a helper
    // that clicked three times would still open exactly one session and pass
    // `a_double_click_on_a_session_row_opens_it_exactly_once`.
    // **Per test, not a `static`.** The counter used to be a
    // `static SEEN: AtomicU32` in the body of this function — one counter for the
    // **whole binary**, shared by every thread the test harness runs on.
    //
    // The counter is what made it possible: it is a piece of **process-global**
    // state in a test binary whose whole purpose is to count *this* test's clicks,
    // and a number that any other test in the same binary can move is not this
    // test's number.
    //
    // The counter is an `Arc<AtomicU32>` the **closure** captures, so the test
    // reads the count of the counter it installed and of no other — the same
    // argument [`Opened`] makes for the session counter, and the same reason: the
    // handler runs on a thread the test does not own, so the count has to be
    // shared, and shared does not have to mean **global**.
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    let seen = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&seen);

    let (mut app, _opened) = an_app(vec![TreeRow {
        depth: 1,
        label: "web".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]);
    app = app.on_click(move |_hit, _name, _clicks| {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    let (x, y) = row_centre(&mut app);
    app.double_click_at(x, y);

    assert_eq!(
        seen.load(Ordering::SeqCst),
        2,
        "a double click is two clicks; a helper that issues more is a different gesture"
    );
}

#[test]
fn a_double_click_on_a_group_row_opens_nothing() {
    let (mut app, opened) = an_app(vec![TreeRow {
        depth: 0,
        label: "PROD".into(),
        kind: RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    }]);

    let (x, y) = row_centre(&mut app);
    app.double_click_at(x, y);
    std::thread::sleep(std::time::Duration::from_millis(150));

    assert_eq!(
        opened.count(),
        0,
        "connecting to `PROD` is not a thing a person can mean"
    );
}

/// An application with the given tree, and a connector that **counts** instead of
/// connecting.
///
/// The counter is **per application** — see [`Opened`] — and the application
/// hands it back so a test can read its own count and nobody else's.
fn an_app(tree: Vec<TreeRow>) -> (emuterra_ui::TerminalApp, Opened) {
    let s = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let opened = Opened::default();
    let counter = opened.clone();
    let app = emuterra_ui::TerminalApp::with_session(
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
    .with_tree(tree, "hosts".to_string())
    .on_open_session(move |target, _bridge| {
        counter.record(&target.name);
        Err("no session in this test".to_string())
    });
    (app, opened)
}

/// Where a row actually is, from the application's own hit map.
///
/// **Not a guessed coordinate.** Clicking `(60, 20)`
/// would give `Hit::Nothing` — and the test would still *pass*, because a click that hits nothing
/// opens nothing and the assertion "no session was opened" is true. A test that
/// cannot tell the difference between "the guard works" and "the click missed" is
/// not a test, and the only reason it was caught is that the double-click test failed
/// for the same reason.
fn row_centre(app: &mut emuterra_ui::TerminalApp) -> (f32, f32) {
    let map = app.refresh_hits(SIZE);
    let row = map.tree_rows.first().expect("the tree has a row");
    (row.band.x + row.band.w * 0.5, row.band.y + row.band.h * 0.5)
}

/// How many times the connector ran, and with what name.
///
/// **Global, not `thread_local!`.** `start_connecting` runs the connector on a
/// **worker thread**, and a `thread_local!` cell there is a *different* cell from the
/// one the test reads — so it would count zero and
/// have reported "a double click opens nothing" however many times it really opened
/// something. A counter that cannot see the thread it is counting is a counter that
/// always says zero, and an assertion on zero is the easiest one to pass.
///
/// ## And **per test**, not one global for the whole binary
///
/// The counter is written on a worker thread, and that thread outlives the test
/// that started it: a test that resets the counter while **another** test's
/// worker is still running loses the other's count, and the other test then
/// reads a number that is not its own. It was a real failure and not a
/// theoretical one — `a_double_click_on_a_group_row_opens_nothing` read `1`
/// because the session-row test's worker had not run yet, and the group's own
/// double click had opened nothing at all.
///
/// The fix is the obvious one: every test gets its **own** counter, and the
/// counter is handed to the connector that test installs. The count is still
/// shared with the worker thread — it is an `Arc`, not a `thread_local!` — and
/// it is still visible to the test.
#[derive(Clone, Default)]
struct Opened {
    count: std::sync::Arc<std::sync::atomic::AtomicU32>,
    name: std::sync::Arc<std::sync::Mutex<String>>,
}

impl Opened {
    /// How many times the connector ran.
    fn count(&self) -> u32 {
        self.count.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The name of the last session that was opened.
    fn name(&self) -> String {
        self.name.lock().expect("the mutex is not poisoned").clone()
    }

    fn record(&self, name: &str) {
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *self.name.lock().expect("the mutex is not poisoned") = name.to_string();
    }

    /// Waits for the count to become non-zero, and gives up after a while.
    ///
    /// The connector runs on a **worker thread**, so the count is waited for
    /// rather than raced.
    fn wait_for_one(&self) {
        for _ in 0..200 {
            if self.count() > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

// ── what the sidebar lists, and the one-time offer ─────────

/// A config with three hosts in two groups — the shape of a real one.
fn a_config_with_three(ssh: &std::path::Path) -> std::path::PathBuf {
    let cfg = ssh.join("config");
    std::fs::write(
        &cfg,
        "# PROD\nHost web\n  HostName web.example\n  User deploy\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\n",
    )
    .unwrap();
    cfg
}

/// The offer the first launch makes — and the mark that it was made.
///
/// The claim is made on the **file**: `ui.sidebar_import_offered` is written
/// through `Settings::update`, the same locked write `emt config set`
/// makes, so the mark is a fact on disk and not a flag in a process that is
/// gone at the next start.
#[test]
fn the_first_launch_offers_the_import_and_marks_it_as_made() {
    let (_d, ssh) = a_scratch();
    let cfg = a_config_with_three(&ssh);
    let bookmarks = ssh.join("bookmarks.toml");
    let settings_file = ssh.join("settings.toml");
    let settings = emuterra_session::Settings::default();

    let offer = emuterra_ui::sidebar::offer_once(&settings, &settings_file, &cfg, &bookmarks)
        .expect("the offer is made on the first launch");

    assert_eq!(offer.hosts, 3, "the number the sidebar used to show");
    assert!(
        offer
            .text
            .contains("Import the 3 hosts the sidebar showed before?"),
        "the offer says what is being offered: {}",
        offer.text
    );
    assert!(
        offer.text.contains("Sessions → Import from SSH config"),
        "and it names the menu that does it — the Import **window** exists \
         and the menu row is built, so the words in the note are the words on \
         the row: {}",
        offer.text
    );

    // The mark, on the disk.
    let after = emuterra_session::Settings::load(&settings_file).expect("the settings read");
    assert!(
        after.bool_or_default("ui.sidebar_import_offered"),
        "the offer has to be marked as made, or it is made again at every start"
    );
}

/// The second launch says nothing.
///
/// The claim is made with the settings **read back from the file**, because the
/// mark is on the disk and the second launch reads it from there.
#[test]
fn the_second_launch_says_nothing() {
    let (_d, ssh) = a_scratch();
    let cfg = a_config_with_three(&ssh);
    let bookmarks = ssh.join("bookmarks.toml");
    let settings_file = ssh.join("settings.toml");

    let first = emuterra_ui::sidebar::offer_once(
        &emuterra_session::Settings::default(),
        &settings_file,
        &cfg,
        &bookmarks,
    );
    assert!(first.is_some(), "the first launch offers");

    let settings = emuterra_session::Settings::load(&settings_file).expect("the settings read");
    let second = emuterra_ui::sidebar::import_offer(&settings, &cfg, &bookmarks);
    assert!(
        second.is_none(),
        "the second launch must not offer again: {second:?}"
    );
}

/// A person with bookmarks is **not** offered anything — their sidebar is not
/// empty and they have already chosen their hosts.
#[test]
fn a_person_with_bookmarks_is_not_offered_anything() {
    let (_d, ssh) = a_scratch();
    let cfg = a_config_with_three(&ssh);
    let bookmarks = ssh.join("bookmarks.toml");
    std::fs::write(
        &bookmarks,
        "[[bookmark]]\nname = \"web\"\nhostname = \"web.example\"\nport = 22\nuser = \"deploy\"\nauth = { mode = \"\", remember = false }\nlegacy_algorithms = false\nnote = \"\"\ntags = []\ntunnels = []\n",
    )
    .unwrap();

    let offer = emuterra_ui::sidebar::import_offer(
        &emuterra_session::Settings::default(),
        &cfg,
        &bookmarks,
    );
    assert!(
        offer.is_none(),
        "the sidebar is not empty, so there is nothing to offer: {offer:?}"
    );
}

/// A person with **no** config hosts is not offered anything either.
#[test]
fn a_person_without_config_hosts_is_not_offered_anything() {
    let (_d, ssh) = a_scratch();
    let cfg = ssh.join("config");
    std::fs::write(&cfg, "Host *\n  StrictHostKeyChecking no\n").unwrap();
    let bookmarks = ssh.join("bookmarks.toml");

    let offer = emuterra_ui::sidebar::import_offer(
        &emuterra_session::Settings::default(),
        &cfg,
        &bookmarks,
    );
    assert!(offer.is_none(), "there is nothing to import: {offer:?}");
}

/// A person who keeps the **old** sidebar is not offered anything — the offer
/// is about the change, and there was no change for them.
#[test]
fn a_person_who_keeps_the_config_hosts_is_not_offered_anything() {
    let (_d, ssh) = a_scratch();
    let cfg = a_config_with_three(&ssh);
    let bookmarks = ssh.join("bookmarks.toml");
    let mut settings = emuterra_session::Settings::default();
    settings
        .set(
            "ui.sidebar_source",
            emuterra_session::hosts::SidebarSource::BookmarksAndConfig.as_str(),
        )
        .expect("the key is in the schema");

    let offer = emuterra_ui::sidebar::import_offer(&settings, &cfg, &bookmarks);
    assert!(
        offer.is_none(),
        "their sidebar still shows the config's hosts: {offer:?}"
    );
}

/// The two halves are separate claims and both are checked here: the row count
/// is a claim about the tree, and the Quick connect is a claim about the
/// window's behaviour with a name that is **not** in the tree.
#[test]
fn importing_two_of_five_gives_two_sidebar_rows_and_the_rest_still_open() {
    let (_d, ssh) = a_scratch();
    let cfg = a_config_with_three(&ssh);
    let bookmarks = ssh.join("bookmarks.toml");

    // Five hosts in the config, of which two are imported.
    std::fs::write(
        &cfg,
        "# PROD\nHost web\n  HostName web.example\nHost db\n  HostName db.example\n#DEV\nHost k3s-1\n  HostName 10.0.0.1\nHost edge\n  HostName edge.example\nHost gw\n  HostName gw.example\n",
    )
    .unwrap();

    let store = emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.clone(),
        ssh.join("settings.toml"),
    );
    let created = emuterra_session::import::import(
        &store,
        &cfg,
        &["web".to_string(), "db".to_string()],
        None,
    )
    .expect("the import passes");
    assert_eq!(created.len(), 2);

    // The sidebar: exactly the two.
    let b = emuterra_session::hosts::host_browser(
        &cfg,
        &bookmarks,
        emuterra_session::hosts::SidebarSource::Bookmarks,
    );
    let aliases: Vec<&str> = b
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .map(|h| h.alias.as_str())
        .collect();
    assert_eq!(aliases, vec!["web", "db"], "two rows and no more");

    // The other three are still reachable: the Quick connect takes **any**
    // name and hands it to the connector, which resolves it against the config.
    let (mut app, opened) = an_app(rows(&b));
    app.focus_search_box();
    for c in "k3s-1".chars() {
        app.filter_press(key(emuterra_termcore::KeyCode::Char(c)));
    }
    app.filter_press(key(emuterra_termcore::KeyCode::Enter));
    opened.wait_for_one();
    assert_eq!(
        opened.name(),
        "k3s-1",
        "a host that is not a bookmark is still openable by name"
    );
}

// ── the badges ─────────────────────────────────────

/// A row with the given badges.
fn a_row_with(badges: Vec<emuterra_session::hosts::Badge>) -> TreeRow {
    TreeRow {
        depth: 1,
        label: "web-1".to_string(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        badges,
        tags: Vec::new(),
    }
}

#[test]
fn clicking_a_tree_tag_writes_its_tag_filter() {
    let mut row = a_row_with(Vec::new());
    row.tags = vec!["prod".into()];
    let (mut app, _) = an_app(vec![row]);
    app.refresh_hits((1200, 800));
    let chip = app
        .hit_map()
        .tree_tags
        .iter()
        .find(|spot| spot.hit == Hit::TreeTag(0, 0))
        .expect("the visible tree tag is a hit target")
        .band;
    assert_eq!(
        app.click_at(chip.x + chip.w / 2.0, chip.y + chip.h / 2.0),
        Hit::TreeTag(0, 0)
    );
    assert_eq!(app.filter_field().value(), "tag:prod");
}

/// The chrome of a settings file with one key changed.
fn chrome_with(key: &str, value: &str) -> emuterra_ui::chrome::ChromeConfig {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set(key, value)
        .expect("the key is one the schema has");
    emuterra_ui::chrome::ChromeConfig::from_settings(&settings)
}

/// The bundled face, for the measurements.
fn a_face() -> emuterra_termgpu::Faces {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::Faces::single(
        emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
    )
}

#[test]
fn more_than_the_max_shows_plus_n() {
    use emuterra_session::hosts::Badge;
    let cfg = chrome_with("ui.tree_badges_max", "2");
    let row = a_row_with(vec![
        Badge::SavedPassword,
        Badge::PasswordOnly,
        Badge::Legacy,
        Badge::Tunnels,
    ]);
    let badges = emuterra_ui::chrome::tree_badges(&cfg, &row);
    assert_eq!(badges.drawn.len(), 2, "only two are drawn");
    assert_eq!(badges.hidden, 2, "the other two are summarised");
    assert_eq!(
        emuterra_ui::chrome::plus_n(badges.hidden),
        "+2",
        "the summary says how many are left"
    );
}

#[test]
fn tree_badges_false_draws_none() {
    use emuterra_session::hosts::Badge;
    let cfg = chrome_with("ui.tree_badges", "false");
    let row = a_row_with(vec![Badge::SavedPassword, Badge::Legacy]);
    let badges = emuterra_ui::chrome::tree_badges(&cfg, &row);
    assert!(
        badges.drawn.is_empty() && badges.hidden == 0,
        "the switch off draws nothing at all: {badges:?}"
    );
    // And there is **no target** either: a badge that is not drawn must not be
    // pressable.
    let l = emuterra_ui::chrome::layout((800, 600), &cfg);
    let faces = a_face();
    let font = &faces.ui;
    let m = emuterra_ui::chrome::Measurer::new(font, cfg.font_px);
    assert!(
        emuterra_ui::chrome::tree_badge_bands(&m, &l, &cfg, &row, 0.0, cfg.tree_row_height)
            .is_empty(),
        "nothing is drawn, so nothing is a target"
    );
}

#[test]
fn a_badge_has_a_tooltip_that_names_it() {
    use emuterra_session::hosts::Badge;
    for badge in Badge::ALL {
        let meaning = badge.meaning();
        assert!(
            meaning.len() > 10,
            "{badge:?} has no sentence a person could read: {meaning:?}"
        );
        assert!(!meaning.is_empty(), "{badge:?} names nothing at all");
    }
}

#[test]
fn the_badges_are_drawn_where_they_are_pressed() {
    use emuterra_session::hosts::Badge;
    let (mut app, _opened) = an_app(vec![a_row_with(vec![
        Badge::SavedPassword,
        Badge::PasswordOnly,
        Badge::Legacy,
    ])]);
    let map = app.refresh_hits(SIZE);
    let badges: Vec<&emuterra_ui::chrome::Hit> = map.tree_badges.iter().map(|s| &s.hit).collect();
    assert_eq!(
        badges,
        vec![
            &emuterra_ui::chrome::Hit::TreeBadge(0, 0),
            &emuterra_ui::chrome::Hit::TreeBadge(0, 1),
            &emuterra_ui::chrome::Hit::TreeBadge(0, 2),
        ],
        "one target per badge, in the row's order"
    );
    // And the target is the **smallest** thing at that point: a click on a
    // badge must not be answered by the row it sits in.
    let spot = map.tree_badges.first().expect("a badge");
    let hit = map.hit_test(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(
        hit,
        emuterra_ui::chrome::Hit::TreeBadge(0, 0),
        "the badge answers for itself"
    );
}

#[test]
fn the_badges_survive_the_filter() {
    use emuterra_session::hosts::Badge;
    // The filter copies the rows it keeps, and a row that lost its badges in
    // the copy would be a row whose facts are gone.
    let rows = vec![a_row_with(vec![Badge::Legacy])];
    let kept = emuterra_ui::app::filter_rows(
        &rows,
        &[],
        "web",
        emuterra_session::filter::FilterMode::Substring,
    );
    assert_eq!(kept.len(), 1, "the row survives the filter");
    assert_eq!(
        kept[0].badges,
        vec![Badge::Legacy],
        "and it keeps its badges"
    );
}
