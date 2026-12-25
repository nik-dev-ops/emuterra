//! The **notice** — a fact with a lifetime.
//!
//! ## What is under test
//!
//! The **model**, and the rules the notice cannot break:
//!
//! * a notice **ends by itself** — the test moves the **clock** (the window's
//!   own `Clock` abstraction), it does not sleep;
//! * a notice **can be dismissed** — the person's own way out, at once;
//! * the **newest notice is on top**, and the stack holds them in order;
//! * the notices **do not take the keyboard** — a key typed while a notice is
//!   up reaches the terminal, and the notice's own dismissal key is the only
//!   one it takes;
//! * and the **kinds are the kinds** — the facts the window raises raise the
//!   kind they name.
//!
//! ## The window's half
//!
//! The **model** is only half of the notice: the window raises the facts, the
//! chrome draws them, and a person dismisses them with the pointer. The
//! second half of this file is that half:
//!
//! * a fact the window raises **is on the screen** — the notice is in the
//!   window's own state, and the chrome's hit map carries it;
//! * a notice **ends by itself** in the window too — the tick expires it;
//! * a **click** on a notice makes it go away;
//! * and a notice **does not trap the keyboard** — the shell behind it keeps
//!   running.

use std::sync::Arc;

use emuterra_ui::app::{Action, TerminalApp};
use emuterra_ui::host_details_dialog::{Clock, TestClock};
use emuterra_ui::notice::{self, Notice, NoticeKey, NoticeKind, NoticeStack};

/// The **window's own clock**, stepped.
///
/// The clock is the one the program already measures time on — the password's
/// reveal and the clipboard's clearing — and a test that **steps** it turns
/// the claim into an assertion instead of a sleep.
fn a_clock() -> TestClock {
    TestClock::new()
}

/// A notice born now, of `kind`.
fn a_notice(kind: NoticeKind, now: u64) -> Notice {
    Notice::new(kind, "the fact", now)
}

/// **A notice ends by itself.**
///
/// The clock is **stepped**, not waited on: a test that sleeps for the
/// notice's lifetime is a test that is slow, and flaky on a loaded machine.
#[test]
fn a_notice_ends_by_itself() {
    let clock = a_clock();
    let mut stack = NoticeStack::new();
    stack.push(a_notice(NoticeKind::TransferFinished, clock.now_ms()));

    // The fact is on screen while it is young.
    assert_eq!(stack.expire(clock.now_ms()), 0, "it is still alive");
    assert_eq!(stack.len(), 1, "and it is still there");

    // The clock moves past the lifetime — **stepped**, not slept on.
    clock.advance(notice::DEFAULT_TTL.as_millis() as u64);
    assert_eq!(
        stack.expire(clock.now_ms()),
        1,
        "the notice that outlived its lifetime is gone"
    );
    assert!(stack.is_empty(), "and the stack is empty");
}

/// **A notice can be dismissed** — the person's own way out, at once.
///
/// A notice that could not be dismissed would be a thing on the screen that
/// a person cannot get rid of.
#[test]
fn a_notice_can_be_dismissed() {
    let clock = a_clock();
    let mut stack = NoticeStack::new();
    stack.push(a_notice(NoticeKind::Copied, clock.now_ms()));
    stack.push(a_notice(NoticeKind::KeySaved, clock.now_ms()));

    // The **top** is the newest, and dismissing it takes that one.
    assert_eq!(stack.get(0).map(|n| n.kind), Some(NoticeKind::KeySaved));
    assert!(stack.dismiss(0), "the newest notice is dismissed");
    assert_eq!(stack.len(), 1, "and it is gone at once");
    assert_eq!(
        stack.get(0).map(|n| n.kind),
        Some(NoticeKind::Copied),
        "the one below it is still there"
    );
    assert!(!stack.dismiss(5), "and there is nothing to dismiss");
}

/// **The newest notice is on top**, and the stack holds them in order.
#[test]
fn the_newest_notice_is_on_top() {
    let clock = a_clock();
    let mut stack = NoticeStack::new();
    for kind in [
        NoticeKind::TransferFinished,
        NoticeKind::KeySaved,
        NoticeKind::HostKeyPinned,
    ] {
        stack.push(a_notice(kind, clock.now_ms()));
    }
    let kinds: Vec<NoticeKind> = stack.live().iter().map(|n| n.kind).collect();
    assert_eq!(
        kinds,
        vec![
            NoticeKind::HostKeyPinned,
            NoticeKind::KeySaved,
            NoticeKind::TransferFinished
        ],
        "the stack reads from the newest down"
    );
}

/// **The notices do not take the keyboard.**
///
/// A key typed while a notice is up reaches the terminal behind it, and the
/// notice's **own** dismissal key — `Esc`, the key a person presses to make a
/// thing go away — is the only one it takes.
#[test]
fn the_notice_takes_no_key_of_its_own() {
    use emuterra_termcore::Key;
    use emuterra_termcore::KeyCode;

    let typed = Key {
        code: KeyCode::Char('l'),
        shift: false,
        ctrl: false,
        alt: false,
    };
    let escape = Key {
        code: KeyCode::Escape,
        shift: false,
        ctrl: false,
        alt: false,
    };

    // **No notice is up**: every key is the shell's.
    assert_eq!(
        notice::notice_key(false, &typed),
        NoticeKey::Pass,
        "a letter reaches the shell"
    );
    assert_eq!(
        notice::notice_key(false, &escape),
        NoticeKey::Pass,
        "and `Esc` reaches it too while no notice is on the screen"
    );

    // **A notice is up**: the dismissal key is the only one it takes.
    assert_eq!(notice::notice_key(true, &escape), NoticeKey::Dismiss);
    assert_eq!(
        notice::notice_key(true, &typed),
        NoticeKey::Pass,
        "and a letter still reaches the shell"
    );
}

/// **The kinds are the kinds.**
///
/// Each kind names the fact it is, and the name is **stable**: the status
/// strip's cell and a log line read it, and a name that changed with the
/// wording would be a second thing to keep in step.
#[test]
fn the_kinds_are_the_kinds() {
    assert_eq!(NoticeKind::TransferFinished.name(), "transfer-finished");
    assert_eq!(NoticeKind::KeySaved.name(), "key-saved");
    assert_eq!(NoticeKind::HostKeyPinned.name(), "host-key-pinned");
    assert_eq!(NoticeKind::Copied.name(), "copied");
    assert_eq!(NoticeKind::Update.name(), "update");
    assert_eq!(NoticeKind::Fact.name(), "fact");
}

/// **The lifetime is one value**, and the stack is bounded.
///
/// A second lifetime would be a second answer to "how long does a fact stay
/// on screen", and an unbounded stack would cover the window's corner.
#[test]
fn the_lifetime_is_one_value_and_the_stack_is_bounded() {
    assert_eq!(notice::DEFAULT_TTL, std::time::Duration::from_secs(6));
    const {
        assert!(notice::MAX_LIVE > 0, "the stack holds at least one notice");
    }

    let mut stack = NoticeStack::new();
    for i in 0..(notice::MAX_LIVE + 3) {
        stack.push(Notice::new(NoticeKind::Fact, format!("{i}"), 0));
    }
    assert_eq!(
        stack.len(),
        notice::MAX_LIVE,
        "the stack does not grow past its bound"
    );
    assert_eq!(
        stack.get(0).map(|n| n.text.clone()),
        Some(format!("{}", notice::MAX_LIVE + 2)),
        "and the newest is the one that is kept"
    );
}

// ---------------------------------------------------------------------------
// The window's half
// ---------------------------------------------------------------------------

/// The number of columns the pane has.
const COLUMNS: u16 = 80;

/// The number of rows the pane has.
const ROWS: u16 = 24;

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A window with one local pane and a **stepped clock**.
fn an_app(clock: &Arc<TestClock>) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(COLUMNS, ROWS).expect("a local shell");
    TerminalApp::with_session(
        "notices",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_clock(clock.clone())
}

/// A typed character, as the window's own key table says it.
fn typed(c: char) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// **A fact the window raises is on the screen.**
///
/// The **one door** (`raise_notice`) is what every fact goes through, and the
/// notice is in the window's own state — the painter reads it and the hit map
/// carries it.
#[test]
fn a_fact_the_window_raises_is_on_the_screen() {
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);

    assert!(app.notices().is_empty(), "no notice before a fact");
    app.raise_notice(NoticeKind::KeySaved, "the key was saved");
    assert_eq!(app.notices().len(), 1, "the fact is on the screen");
    assert_eq!(app.notices()[0].text, "the key was saved");
    assert_eq!(app.notices()[0].kind, NoticeKind::KeySaved);

    // And the **chrome's own hit map** carries it: a notice that cannot be
    // clicked is a thing on the screen nobody can get rid of.
    app.refresh_hits((1200, 800));
    let map = app.hit_map();
    assert!(
        map.notices_hits
            .iter()
            .any(|s| matches!(s.hit, emuterra_ui::chrome::Hit::Notice(0))),
        "the notice is a target of its own"
    );
}

/// **A notice ends by itself in the window too** — the tick expires it.
#[test]
fn a_notice_ends_by_itself_in_the_window() {
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);
    app.raise_notice(NoticeKind::Copied, "copied");

    assert_eq!(app.notices().len(), 1, "the fact is on the screen");
    // The clock moves past the lifetime — **stepped**, not slept on.
    clock.advance(notice::DEFAULT_TTL.as_millis() as u64);
    assert!(app.expire_notices(), "the tick ended the notice");
    assert!(app.notices().is_empty(), "and the fact is gone");
}

/// **A click on a notice makes it go away.**
#[test]
fn a_click_on_a_notice_makes_it_go_away() {
    const WINDOW: (u32, u32) = (1200, 800);
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);
    app.raise_notice(NoticeKind::Copied, "copied");
    app.refresh_hits(WINDOW);

    let spot = app
        .hit_map()
        .notices_hits
        .first()
        .cloned()
        .expect("the notice is in the hit map");
    let at = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        app.click_at(at.0, at.1),
        spot.hit,
        "the click hit the notice"
    );
    assert!(
        app.notices().is_empty(),
        "the notice is gone: the person's own way out"
    );
}

/// **The notice is drawn in the corner, and the newest is the one nearest
/// it.**
///
/// The stack grows **upward**: the newest fact is the one a person is
/// reading, and it is the one closest to the status strip. A notice drawn in
/// the wrong place is a notice that covers the shell.
#[test]
fn the_notice_is_drawn_in_the_corner_and_the_newest_is_the_lowest() {
    const SIZE: (u32, u32) = (1200, 800);
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);
    app.raise_notice(NoticeKind::TransferFinished, "the older fact");
    app.raise_notice(NoticeKind::KeySaved, "the newer fact");

    // The **painted frame**: the labels are what a person sees.
    let painted = app.paint_frame(SIZE);
    let texts: Vec<&str> = painted
        .labels
        .iter()
        .map(|label| label.text.as_str())
        .collect();
    assert!(
        texts.contains(&"the older fact") && texts.contains(&"the newer fact"),
        "both facts are on the screen: {texts:?}"
    );

    // And the **bands**: the newest is **below** the older one, and both are
    // above the status strip and inside the window.
    let map = app.hit_map();
    assert_eq!(map.notices_hits.len(), 2, "one band per fact");
    // The stack is **newest first**, so the **first** band is the newest —
    // and it is the one nearest the corner.
    let newer = map.notices_hits[0].band;
    let older = map.notices_hits[1].band;
    assert!(
        newer.y > older.y,
        "the newest is the lower one: {} vs {}",
        newer.y,
        older.y
    );
    let strip = emuterra_ui::chrome::layout(SIZE, &app.chrome).status_bar;
    assert!(
        newer.y + newer.h <= strip.y + 0.5,
        "the notices sit above the status strip: {} vs {}",
        newer.y + newer.h,
        strip.y
    );
    assert!(
        newer.x >= 0.0 && newer.x + newer.w <= SIZE.0 as f32 + 0.5,
        "and inside the window: {:?}",
        newer
    );
}

/// **`Esc` dismisses the notice** — the notice's own keyboard path.
///
/// A target only a mouse can reach is a target a keyboard-only person cannot
/// use, and the notice is a target of its own.
#[test]
fn escape_dismisses_the_notice() {
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);
    app.raise_notice(NoticeKind::Copied, "copied");
    assert_eq!(app.notices().len(), 1, "the fact is on the screen");

    let escape = emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        winit::keyboard::ModifiersState::empty(),
    );
    assert!(app.press(escape).is_none(), "the key was the notice's");
    assert!(
        app.notices().is_empty(),
        "and the notice is gone at once: the person's own way out"
    );
}

/// **A notice does not trap the keyboard** — the shell behind it keeps
/// running.
#[test]
fn a_notice_does_not_trap_the_keyboard() {
    let clock = Arc::new(a_clock());
    let mut app = an_app(&clock);
    app.raise_notice(NoticeKind::TransferFinished, "a file — transferred");

    // The key produces the write, and the byte goes to the pane behind it.
    let action = app.press(typed('l')).expect("the key produced an action");
    assert!(
        matches!(action, Action::Write(_)),
        "the letter is a write: {action:?}"
    );
    assert!(
        !app.write_targets_for(b"l").is_empty(),
        "and the byte reached the shell behind the notice"
    );
}
