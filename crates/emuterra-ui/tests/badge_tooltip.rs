//! The **badge tooltip** — a picture of a fact, and the fact is what the
//! tooltip says.
//!
//! ## What is asked here
//!
//! Two things, and they are kept apart on purpose:
//!
//! * **the delay** — a pure state machine over an **explicit clock**
//!   (`emuterra_ui::badge_tooltip`), so every rule is a test with no sleep in
//!   it: the tooltip waits, leaving clears it, and moving to another badge
//!   restarts it.
//! * **the window** — the badge under the pointer names itself, and the
//!   sidebar edge's own tooltip is still there afterwards.

use std::time::{Duration, Instant};

use emuterra_session::hosts::Badge;
use emuterra_ui::badge_tooltip::BadgeTooltip;
use emuterra_ui::chrome::{Hit, RowKind, TreeRow};

/// The delay every rule below is measured against, in milliseconds.
const DELAY: u64 = 500;

// ── the delay (the pure half) ─────────────────────────────────────────────────

/// The tooltip **waits** for the delay — it does not appear on arrival.
#[test]
fn a_badge_tooltip_waits_for_its_delay() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    assert_eq!(tip.hovered(), Some((0, 0)), "the pointer is on the badge");
    assert!(
        !tip.due(now + Duration::from_millis(DELAY - 1), DELAY),
        "one millisecond short of the delay is not yet due"
    );
    assert!(
        tip.due(now + Duration::from_millis(DELAY), DELAY),
        "and at the delay it is"
    );
}

/// Leaving the badge clears the tooltip — there is nothing left to say.
#[test]
fn leaving_a_badge_clears_the_tooltip() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    tip.moved(None, now + Duration::from_millis(10));
    assert_eq!(tip.hovered(), None, "the pointer is over no badge");
    assert!(
        !tip.due(now + Duration::from_millis(DELAY * 10), DELAY),
        "a badge that was left says nothing"
    );
    assert_eq!(
        tip.until_due(now + Duration::from_millis(10), DELAY),
        None,
        "and there is nothing to wait for"
    );
}

/// Moving to **another** badge restarts the delay — the sentence about to
/// appear is about that other badge.
#[test]
fn moving_to_another_badge_restarts_the_delay() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    let second = now + Duration::from_millis(400);
    tip.moved(Some((0, 1)), second);
    assert_eq!(
        tip.hovered(),
        Some((0, 1)),
        "the pointer is on the second badge"
    );
    assert!(
        !tip.due(now + Duration::from_millis(DELAY), DELAY),
        "the first badge's delay does not carry over to the second"
    );
    assert!(
        tip.due(second + Duration::from_millis(DELAY), DELAY),
        "and the second badge has a delay of its own"
    );
}

/// Sliding **inside** one badge does not restart it — the delay is about the
/// badge, not about the last pixel the pointer was on.
#[test]
fn sliding_inside_one_badge_does_not_restart_the_delay() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    tip.moved(Some((0, 0)), now + Duration::from_millis(400));
    assert!(
        tip.due(now + Duration::from_millis(DELAY), DELAY),
        "the delay is the badge's and it did not start again"
    );
}

/// The window asks for **one** frame per hover — a pointer resting on a badge
/// does not repaint the window for ever.
#[test]
fn the_tooltip_is_asked_for_once_per_hover() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    assert!(
        !tip.take_due(now + Duration::from_millis(DELAY - 1), DELAY),
        "not due yet"
    );
    assert!(
        tip.take_due(now + Duration::from_millis(DELAY), DELAY),
        "due now, so the frame is asked for"
    );
    assert!(
        !tip.take_due(now + Duration::from_millis(DELAY * 2), DELAY),
        "and only once per hover"
    );
    assert_eq!(
        tip.until_due(now + Duration::from_millis(DELAY * 2), DELAY),
        None,
        "and there is nothing left to wait for"
    );
}

/// The delay is the **setting's** — the same number the sidebar edge's tooltip
/// waits for, and not a constant of this module.
#[test]
fn the_delay_is_the_settings_delay() {
    let now = Instant::now();
    let mut tip = BadgeTooltip::new();
    tip.moved(Some((0, 0)), now);
    assert!(tip.due(now, 0), "a delay of zero is due at once");
    assert!(
        !tip.due(now, DELAY),
        "and the same moment is not due with the shipped delay"
    );
}

// ── the window (the product's half) ───────────────────────────────────────────

const SIZE: (u32, u32) = (800, 600);

/// A row with the given badges.
fn a_row_with(badges: Vec<Badge>) -> TreeRow {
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

/// An application with one row of badges, and **no** tooltip delay.
fn an_app_with_badges() -> emuterra_ui::TerminalApp {
    let settings = emuterra_session::Settings::default();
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
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_tree(
        vec![a_row_with(vec![Badge::SavedPassword, Badge::ProxyJump])],
        "hosts".to_string(),
    )
    // A delay of **zero** — the delay's own rules are the pure module's tests
    // above, and this half is about the window.
    .with_tooltip_delay_ms(0)
}

/// Where a badge is, from the application's **own** hit map.
fn badge_at(app: &mut emuterra_ui::TerminalApp, index: usize) -> (f32, f32) {
    let map = app.refresh_hits(SIZE);
    let spot = map.tree_badges.get(index).expect("the row has two badges");
    (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    )
}

/// The badge under the pointer **names itself**.
#[test]
fn the_badge_under_the_pointer_names_itself() {
    let mut app = an_app_with_badges();
    let (x, y) = badge_at(&mut app, 0);
    app.on_pointer_moved(x, y);
    let tip = app.tooltip().expect("the badge has a tooltip");
    assert_eq!(
        tip.text,
        Badge::SavedPassword.meaning(),
        "the tooltip says what the badge means"
    );
}

/// Another badge says **its** own sentence.
#[test]
fn another_badge_names_itself() {
    let mut app = an_app_with_badges();
    let (x, y) = badge_at(&mut app, 1);
    app.on_pointer_moved(x, y);
    let tip = app.tooltip().expect("the badge has a tooltip");
    assert_eq!(
        tip.text,
        Badge::ProxyJump.meaning(),
        "the second badge says the second sentence"
    );
}

/// Leaving the badge takes the tooltip away — a stale tooltip would be a
/// sentence about a badge the pointer is not on.
#[test]
fn leaving_the_badge_removes_the_tooltip() {
    let mut app = an_app_with_badges();
    let (x, y) = badge_at(&mut app, 0);
    app.on_pointer_moved(x, y);
    assert!(app.tooltip().is_some(), "the badge has a tooltip");
    // Away from every badge — the left edge of the window, over the sidebar's
    // own band.
    app.on_pointer_moved(2.0, 2.0);
    assert!(
        app.tooltip().is_none(),
        "and the tooltip is gone with the pointer"
    );
}

/// The sidebar **edge's** tooltip is still there — the badge's half did not
/// take the edge's away.
#[test]
fn the_sidebar_edge_tooltip_is_still_there() {
    let mut app = an_app_with_badges();
    let map = app.refresh_hits(SIZE);
    let splitter = map.splitter.expect("the window has a sidebar");
    let x = splitter.band.x + splitter.band.w * 0.5;
    let y = splitter.band.y + splitter.band.h * 0.5;
    app.on_pointer_moved(x, y);
    let tip = app.tooltip().expect("the edge has a tooltip");
    assert_eq!(
        tip.text,
        emuterra_ui::menu_bar::sidebar_edge_tooltip(),
        "the edge still says what it always said"
    );
    assert_eq!(
        map.hit_test(x, y),
        Hit::Splitter,
        "and the pointer is on the edge and not on a badge"
    );
}

/// The config-problem badge's tooltip names the problems of the
/// host's block, with their lines.
#[test]
fn the_config_problem_badge_names_the_problems_of_its_block() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host fine-1\n  HostName 192.0.2.30\nHost web-1\n  HostName 192.0.2.31\n  Frobnicate yes\n",
    )
    .expect("the config");
    let mut app = an_app_with_badges()
        .with_tree(
            vec![a_row_with(vec![Badge::ConfigProblem])],
            "hosts".to_string(),
        )
        .with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: config,
            bookmarks: dir.path().join("bookmarks.toml"),
            settings_path: Some(dir.path().join("settings.toml")),
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 30,
            clipboard_clear_s: 30,
            clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
        });
    let (x, y) = badge_at(&mut app, 0);
    app.on_pointer_moved(x, y);
    let tip = app.tooltip().expect("the badge has a tooltip");
    assert!(
        tip.text.starts_with(&Badge::ConfigProblem.meaning()),
        "{}",
        tip.text
    );
    assert!(
        tip.text.contains("line 5") && tip.text.contains("Frobnicate"),
        "the problem and its line are in the tooltip: {}",
        tip.text
    );
}
