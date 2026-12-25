//! The **chain** on the status bar.
//!
//! ## What is proved here
//!
//! * a session that went through a jump host shows the chain on the bar:
//!   `k8s-1 → docker-1 → host`;
//! * a session that did not shows its own name, and the chain does not
//!   replace it;
//! * the chain is the one that is **in force** — the session carries it, and
//!   the bar reads it from the session and not from a second source.
//!
//! ## What is **not** here
//!
//! **Clicking a hop** is not built, and this file does not pretend it is:
//! the bar shows the text and nothing else. A control that cannot be
//! operated is a control nobody can reach.

use emuterra_ui::chrome::bottom_bar_texts;

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// An application over a session with the given chain.
fn an_app_with_chain(chain: Vec<String>) -> emuterra_ui::TerminalApp {
    let s = settings();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    session.set_chain(chain);
    emuterra_ui::TerminalApp::with_session(
        "host",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
}

/// The bar shows the chain: the hops and the host, in the order they are
/// used.
#[test]
fn the_bar_shows_the_chain_of_the_session() {
    let app = an_app_with_chain(vec![
        "k8s-1".to_string(),
        "docker-1".to_string(),
        "host".to_string(),
    ]);
    let strip = app.status_strip("12:00");
    let (left, _right) = bottom_bar_texts(&strip);
    assert!(
        left.starts_with("k8s-1 → docker-1 → host"),
        "the bar must show the chain: {left:?}"
    );
}

/// A session **without** a chain shows its own name — the chain does not
/// replace it and does not add an arrow to nothing.
#[test]
fn a_session_without_a_chain_shows_its_own_name() {
    let app = an_app_with_chain(Vec::new());
    let strip = app.status_strip("12:00");
    let (left, _right) = bottom_bar_texts(&strip);
    assert_eq!(
        left, "host",
        "the endpoint is the tab's own title: {left:?}"
    );
    assert!(
        !left.contains('→'),
        "a session that is not behind a jump host has no chain: {left:?}"
    );
}

/// A chain of **one** is not a chain: the host alone is shown, and the bar
/// does not print an arrow to nowhere.
#[test]
fn a_chain_of_one_shows_the_host_alone() {
    let app = an_app_with_chain(vec!["host".to_string()]);
    let strip = app.status_strip("12:00");
    let (left, _right) = bottom_bar_texts(&strip);
    assert_eq!(left, "host", "{left:?}");
}

/// The chain is the session's own: the bar reads it from the session, and a
/// session that has none says so.
#[test]
fn the_chain_is_the_sessions_own() {
    let mut session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    assert!(
        session.chain().is_empty(),
        "a session that has not been told a chain has none"
    );
    session.set_chain(vec!["bastion".to_string(), "web".to_string()]);
    assert_eq!(session.chain(), ["bastion", "web"]);
}
