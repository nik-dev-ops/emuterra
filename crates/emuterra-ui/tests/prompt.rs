//! The **prompt bridge**: a connect worker that is asking, a window that is
//! answering, and every way the two can fail to meet.
//!
//! ## What is asserted here and why each one is a separate claim
//!
//! | Test | Claim |
//! |---|---|
//! | [`a_worker_blocks_on_ask_until_the_window_answers`] | the worker **parks** and the answer wakes it |
//! | [`two_workers_get_two_ids`] | an answer cannot reach the wrong worker |
//! | [`cancel_all_releases_a_blocked_worker_and_closes_the_bridge`] | — |
//! | [`dropping_the_inbox_releases_a_blocked_worker_too`] | the same, without the method |
//! | [`the_decider_maps_each_answer_and_refuses_anything_else`] | a panel cannot make the verifier connect |
//! | [`a_failed_connect_puts_the_reason_in_the_status_strip`] | — |
//! | [`a_panicking_connector_arrives_as_an_error_and_the_window_survives`] | `catch_unwind` kept |
//! | [`a_password_prompt_is_masked_and_submits_what_was_typed`] | — |
//!
//! ## Why the bound is a **named constant** and not a `sleep`
//!
//! The failure this file exists to catch is a **thread that never comes back**. A
//! test that sleeps and then asserts cannot tell "released" from "slow", and one that
//! joins without a bound hangs the suite until CI's job timeout — which is a
//! 45-minute failure that says nothing. So every wait here is a
//! `recv_timeout`/`join`-by-channel against [`RELEASE_BOUND`], and a worker that is
//! not released fails in five seconds **with the number printed**.

use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, UnknownDecision, UnknownRequest,
};
use emuterra_secrets::Secret;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::prompt::{
    prompt_channel, prompt_modal, prompt_reply, BridgeDecider, PromptId, PromptReply,
    PromptRequest, CANCEL, CONNECT, CONNECT_ANYWAY, CONNECT_ONCE, REPLACE, TRUST_AND_SAVE,
};
use emuterra_ui::session::Session;

/// How long a worker released by `cancel_all` (or by the inbox being dropped) may
/// take before this file calls it a leak.
///
/// **Five seconds** because the assertion is about a thread waking up, not about
/// how fast it wakes up: on a loaded CI runner a thread can be descheduled for a
/// long time and a bound tuned to this machine's idle speed would fail for a reason
/// that has nothing to do with the bridge. It is a `const` rather than a literal at
/// each `recv_timeout` because a bound written twice is a bound that will be
/// changed in one place.
const RELEASE_BOUND: Duration = Duration::from_secs(5);

/// How long a *question* may take to reach the inbox.
const ARRIVAL_BOUND: Duration = Duration::from_secs(5);

/// The marker the repository's `no_leak` convention uses, and the string that must
/// not appear in a panel, a note or a `Debug`.
const MARKER: &str = "MARKER-SECRET-123";

// -- fixtures ----------------------------------------------------------------

/// A password question for `root@db-1:22`.
fn a_password_request(remember_offered: bool, remember_default: bool) -> PromptRequest {
    a_password_request_for("db-1", remember_offered, remember_default)
}

/// The same question, about another host — so two of them are told apart by what the
/// panel says rather than by nothing at all.
fn a_password_request_for(
    host: &str,
    remember_offered: bool,
    remember_default: bool,
) -> PromptRequest {
    PromptRequest::Password {
        host: host.to_string(),
        port: 22,
        user: "root".to_string(),
        attempts_left: 3,
        remember_offered,
        remember_default,
        stored_where: "the system keyring".to_string(),
        last_error: None,
        host_key_just_accepted: false,
    }
}

/// The design's unknown-host request, as `emuterra-core`'s verifier builds
/// it.
fn an_unknown_request() -> UnknownRequest {
    UnknownRequest {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        fingerprint_sha256: "SHA256:newkey".to_string(),
        fingerprint_md5: "aa:bb:cc".to_string(),
        fingerprint_hex: "aa bb cc".to_string(),
        bits: Some(256),
        strict: emuterra_sshconf::StrictMode::Ask,
        can_store: true,
    }
}

/// The design's changed-host request, as `emuterra-core`'s verifier builds
/// it.
fn a_changed_request(can_connect_anyway: bool) -> ChangedRequest {
    ChangedRequest {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        fingerprint_sha256: "SHA256:newkey".to_string(),
        fingerprint_md5: "aa:bb:cc".to_string(),
        fingerprint_hex: "aa bb cc".to_string(),
        bits: Some(256),
        recorded_file: std::path::PathBuf::from("/home/u/.ssh/known_hosts"),
        recorded_line: 12,
        recorded_fingerprint_sha256: "SHA256:oldkey".to_string(),
        recorded_fingerprint_md5: "11:22:33".to_string(),
        recorded_fingerprint_hex: "11 22 33".to_string(),
        recorded_bits: Some(256),
        strict: if can_connect_anyway {
            emuterra_sshconf::StrictMode::No
        } else {
            emuterra_sshconf::StrictMode::Ask
        },
        can_connect_anyway,
    }
}

// -- helpers -----------------------------------------------------------------

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// An application with one live session and no window, over the schema's defaults.
fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
}

fn typed(c: char) -> Key {
    Key {
        code: KeyCode::Char(c),
        shift: false,
        ctrl: false,
        alt: false,
    }
}

fn named(n: winit::keyboard::NamedKey) -> Key {
    emuterra_ui::app::key_from(
        winit::keyboard::Key::Named(n),
        winit::keyboard::ModifiersState::empty(),
    )
}

/// Polls `inbox` until a question arrives, or gives up with a sentence that says
/// which thread was supposed to send one.
fn wait_for_a_question(inbox: &mut emuterra_ui::prompt::PromptInbox) -> (PromptId, PromptRequest) {
    let deadline = Instant::now() + ARRIVAL_BOUND;
    loop {
        if let Some(pair) = inbox.poll() {
            return pair;
        }
        assert!(
            Instant::now() < deadline,
            "no question reached the inbox within {ARRIVAL_BOUND:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Waits for a reply to come back through `rx`, or fails with the bound.
fn wait_for_a_reply(rx: &mpsc::Receiver<PromptReply>) -> PromptReply {
    rx.recv_timeout(RELEASE_BOUND).unwrap_or_else(|e| {
        panic!(
            "the worker was not released within {RELEASE_BOUND:?}: {e}. A worker blocked \
             on `ask` with nobody to answer it is the defect this bound exists for."
        )
    })
}

/// A connector, spelled out, because two helpers in this file return one and the
/// type is long enough that `clippy::type_complexity` asks for a name — and the
/// name is the second thing this file proves (the first being that the signature
/// **is** this shape).
type AskingConnector = Box<
    dyn Fn(
            &emuterra_ui::connect::ConnectTarget,
            emuterra_ui::prompt::PromptBridge,
        ) -> Result<Session, String>
        + Send
        + Sync,
>;

/// Where a connector's questions' answers are collected.
type CollectedReplies = Arc<std::sync::Mutex<Vec<PromptReply>>>;

/// A connector that asks one question on a worker and hands the answer back here.
///
/// **The question goes through the connector's own bridge**, not through a bridge
/// the test built, because that is the only way the id, the panel and the answer are
/// the same three values the application would use in a running window.
fn a_asking_connector(request: PromptRequest) -> (AskingConnector, mpsc::Receiver<PromptReply>) {
    let (tx, rx) = mpsc::channel();
    // `Arc`, because the closure is `Fn` and may be called again — a second click on
    // the same row asks the same question, and moving a non-`Clone` value out of an
    // `Fn` closure does not compile.
    let question = Arc::new(request);
    let connector: AskingConnector = Box::new(move |_target, bridge| {
        let asked = question.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let reply = bridge.ask((*asked).clone());
            let _ = tx.send(reply);
        });
        // The window is what opens a tab; this connector never does. It answers
        // `Err` so `collect_opened_inner` says nothing about a session that was
        // never opened, and the test asserts on the note and the panel instead.
        Err("this test opens no session".to_string())
    });
    (connector, rx)
}

/// Starts a connect through the quick-connect row, which is the public path into
/// `start_connecting` that needs no hit map.
fn start_a_connect(app: &mut TerminalApp, name: &str) {
    app.focus_search_box();
    for c in name.chars() {
        assert!(app.filter_press(typed(c)), "a character went to the row");
    }
    assert!(app.filter_press(key_of(KeyCode::Enter)), "Enter connects");
}

fn key_of(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// Runs `tick` until the window has a panel, or fails with the bound.
fn wait_for_a_panel(app: &mut TerminalApp) {
    let deadline = Instant::now() + ARRIVAL_BOUND;
    while !app.modal_is_open() {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "no prompt panel opened within {ARRIVAL_BOUND:?}; note is {:?}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

// -- the bridge --------------------------------------------------------------

#[test]
fn a_worker_blocks_on_ask_until_the_window_answers() {
    let (bridge, mut inbox) = prompt_channel();
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        let reply = bridge.ask(a_password_request(true, true));
        tx.send(reply).expect("the test is still here");
    });

    let (id, request) = wait_for_a_question(&mut inbox);
    assert!(
        matches!(request, PromptRequest::Password { .. }),
        "the question that arrives is the one that was asked"
    );
    assert!(
        !worker.is_finished(),
        "the worker is **parked**: it cannot finish before somebody answers, and a \
         worker that finished here would mean `ask` did not block"
    );
    assert_eq!(
        inbox.pending_len(),
        1,
        "one question is waiting for an answer"
    );

    inbox.answer(
        id,
        PromptReply::Password {
            password: Secret::new("hunter2"),
            remember: true,
        },
    );

    let reply = wait_for_a_reply(&rx);
    assert_eq!(
        reply,
        PromptReply::Password {
            password: Secret::new("hunter2"),
            remember: true,
        },
        "the answer arrives **as it was given** — the window does not re-wrap it"
    );
    // **Bounded**, like every other join in this file: the reply has arrived, so the
    // worker is about to exit, but "about to" is not "has", and an unbounded
    // `join()` on the test thread is the same hang by another route.
    wait_on(worker);
    assert_eq!(inbox.pending_len(), 0, "answering removes the question");
}

#[test]
fn two_workers_get_two_ids() {
    let (bridge, mut inbox) = prompt_channel();
    let mut workers = Vec::new();
    for _ in 0..2 {
        let bridge = bridge.clone();
        workers.push(std::thread::spawn(move || {
            bridge.ask(a_password_request(true, false))
        }));
    }

    let first = wait_for_a_question(&mut inbox);
    let second = wait_for_a_question(&mut inbox);
    assert_ne!(
        first.0, second.0,
        "two workers must not share an id: an answer delivered to the wrong id would \
         hand one connect another connect's password"
    );

    // Answer them in the **wrong** order relative to their ids, and check that the
    // answer still reaches whoever asked — the id is what decides, not the order.
    inbox.answer(
        second.0,
        PromptReply::Password {
            password: Secret::new("second"),
            remember: false,
        },
    );
    inbox.answer(
        first.0,
        PromptReply::Password {
            password: Secret::new("first"),
            remember: true,
        },
    );

    let mut seen: Vec<String> = workers
        .into_iter()
        .map(|w| {
            let reply = wait_on(w);
            match reply {
                PromptReply::Password { password, .. } => password.expose().to_string(),
                other => panic!("a password question was answered with {other:?}"),
            }
        })
        .collect();
    seen.sort();
    assert_eq!(seen, vec!["first".to_string(), "second".to_string()]);
}

/// Joins with the bound: a worker that never comes back fails here rather than
/// hanging the suite.
fn wait_on<T: Send + 'static>(worker: std::thread::JoinHandle<T>) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(worker.join());
    });
    rx.recv_timeout(RELEASE_BOUND)
        .unwrap_or_else(|e| panic!("a worker did not finish within {RELEASE_BOUND:?}: {e}"))
        .expect("the worker panicked")
}

/// `bridge.ask(request)` **on a worker thread**, joined with [`RELEASE_BOUND`].
///
/// ## Why this helper exists, and it is not tidiness
///
/// [`PromptBridge::ask`] ends in a **blocking `recv`**, so calling it on the *test*
/// thread is a hang with no assertion able to fire. That is not hypothetical: the
/// regression that produced the shared-`closed`-flag bug — two `Arc`s, `cancel_all`
/// setting the inbox's and the bridge reading its own — left exactly this call parked
/// for ever, and this suite was **killed at 625 s and 0 % CPU with an empty log**. A
/// test that can hang is not a test, and "the bridge answers immediately" is only an
/// assertion if something is there to fail when it does not.
///
/// So **every `ask` in this file goes through here**, worker or test thread, and a
/// regression is a five-second failure with the bound in the message.
fn ask_bounded(bridge: emuterra_ui::prompt::PromptBridge, request: PromptRequest) -> PromptReply {
    wait_on(std::thread::spawn(move || bridge.ask(request)))
}

/// Workers asking **while** the window closes: every one of them comes back.
///
/// The race this pins: `ask` read "open", was pre-empted, `cancel_all` drained the
/// channel and closed the bridge, and then `ask` sent — into a channel nobody would
/// read again — and parked for ever. It was seen once in a full-suite run, and it
/// is why the closed flag is a `Mutex` held across the check and the send.
/// Thirty-two workers released by one barrier, with `cancel_all` behind the same
/// barrier, make that window as wide as a test can make it.
#[test]
fn workers_asking_while_the_window_closes_are_all_answered() {
    const WORKERS: usize = 32;
    let (bridge, mut inbox) = prompt_channel();
    let start = Arc::new(std::sync::Barrier::new(WORKERS + 1));
    let (tx, rx) = mpsc::channel();
    for _ in 0..WORKERS {
        let (bridge, start, tx) = (bridge.clone(), start.clone(), tx.clone());
        std::thread::spawn(move || {
            start.wait();
            let reply = bridge.ask(a_password_request(true, true));
            let _ = tx.send(reply);
        });
    }
    start.wait();
    inbox.cancel_all();
    for n in 0..WORKERS {
        assert_eq!(
            rx.recv_timeout(RELEASE_BOUND).unwrap_or_else(|e| panic!(
                "worker {n} of {WORKERS} did not come back within {RELEASE_BOUND:?}: {e}"
            )),
            PromptReply::Cancelled,
            "a question asked while the window closed is refused, never left waiting"
        );
    }
}

#[test]
fn cancel_all_releases_a_blocked_worker_and_closes_the_bridge() {
    let (bridge, mut inbox) = prompt_channel();
    let (tx, rx) = mpsc::channel();
    let worker_bridge = bridge.clone();
    std::thread::spawn(move || {
        let reply = worker_bridge.ask(a_password_request(true, true));
        tx.send(reply).expect("the test is still here");
    });

    // **Polled**, which is the state the method has to handle: the reply sender is
    // in the inbox's own map and not in the channel.
    let _ = wait_for_a_question(&mut inbox);
    inbox.cancel_all();

    assert_eq!(
        wait_for_a_reply(&rx),
        PromptReply::Cancelled,
        "a worker waiting on a question nobody will answer is released \
         with `Cancelled`, and not left to park for the life of the process"
    );
    assert!(inbox.is_closed(), "the inbox says it is closed");

    // A **later** `ask` returns at once rather than parking on a receiver that will
    // never be read — the worker that connects after the window closed must not be
    // the one that hangs. **`ask_bounded` and not `ask`**: on this thread `ask` is a
    // bare `recv`, so the regression this assertion exists for would hang the suite
    // instead of failing it (see `ask_bounded`).
    let started = Instant::now();
    assert_eq!(
        ask_bounded(bridge.clone(), a_password_request(true, true)),
        PromptReply::Cancelled
    );
    assert!(
        started.elapsed() < RELEASE_BOUND,
        "a closed bridge answers immediately, in {:?}, and not by parking",
        started.elapsed()
    );
    assert!(!bridge.is_open(), "the bridge knows it is closed too");
    assert!(
        inbox.poll().is_none(),
        "a cancelled question is not shown after the fact"
    );
}

#[test]
fn cancel_all_also_answers_a_question_that_was_never_polled() {
    let (bridge, mut inbox) = prompt_channel();
    let (tx, rx) = mpsc::channel();
    let worker_bridge = bridge.clone();
    std::thread::spawn(move || {
        let reply = worker_bridge.ask(a_password_request(true, true));
        tx.send(reply).expect("the test is still here");
    });
    // **Not** polled this time. A method that only drained `pending` would leave
    // this worker parked with its sender still inside the envelope, and the test
    // below is the only thing that says so.
    std::thread::sleep(Duration::from_millis(50));

    inbox.cancel_all();
    assert_eq!(
        wait_for_a_reply(&rx),
        PromptReply::Cancelled,
        "a question that was sent but never displayed is still a worker"
    );
}

#[test]
fn dropping_the_inbox_releases_a_blocked_worker_too() {
    let (bridge, mut inbox) = prompt_channel();
    let (tx, rx) = mpsc::channel();
    let worker_bridge = bridge.clone();
    std::thread::spawn(move || {
        let reply = worker_bridge.ask(a_password_request(true, true));
        tx.send(reply).expect("the test is still here");
    });

    let _ = wait_for_a_question(&mut inbox);
    drop(inbox);
    assert_eq!(
        wait_for_a_reply(&rx),
        PromptReply::Cancelled,
        "a window that was dropped rather than closed still has to release its workers"
    );

    let started = Instant::now();
    assert_eq!(
        ask_bounded(bridge, a_password_request(true, true)),
        PromptReply::Cancelled
    );
    assert!(
        started.elapsed() < RELEASE_BOUND,
        "and a connect started afterwards fails at once, in {:?}",
        started.elapsed()
    );
}

// -- the decider -------------------------------------------------------------

#[test]
fn the_decider_maps_each_answer_and_refuses_anything_else() {
    for (reply, expected) in [
        (
            PromptReply::HostKeyUnknown(UnknownDecision::TrustAndSave),
            UnknownDecision::TrustAndSave,
        ),
        (
            PromptReply::HostKeyUnknown(UnknownDecision::ConnectOnce),
            UnknownDecision::ConnectOnce,
        ),
        (
            PromptReply::HostKeyUnknown(UnknownDecision::Cancel),
            UnknownDecision::Cancel,
        ),
        // **Not** the matching variant, and the refusal itself. Both must be `Cancel`,
        // because both are ways for a panel to produce something the verifier does
        // not understand, and `Cancel` is the only answer that cannot connect.
        (
            PromptReply::HostKeyChanged(ChangedDecision::Replace),
            UnknownDecision::Cancel,
        ),
        (PromptReply::Cancelled, UnknownDecision::Cancel),
    ] {
        assert_eq!(
            ask_unknown(reply.clone()),
            expected,
            "the unknown-host answer {reply:?} maps to {expected:?}"
        );
    }

    for (reply, expected) in [
        (
            PromptReply::HostKeyChanged(ChangedDecision::Replace),
            ChangedDecision::Replace,
        ),
        (
            PromptReply::HostKeyChanged(ChangedDecision::ConnectAnyway),
            ChangedDecision::ConnectAnyway,
        ),
        (
            PromptReply::HostKeyChanged(ChangedDecision::Cancel),
            ChangedDecision::Cancel,
        ),
        (
            PromptReply::HostKeyUnknown(UnknownDecision::TrustAndSave),
            ChangedDecision::Cancel,
        ),
        (PromptReply::Cancelled, ChangedDecision::Cancel),
    ] {
        assert_eq!(
            ask_changed(reply.clone(), true),
            expected,
            "the changed-host answer {reply:?} maps to {expected:?}"
        );
    }
}

/// Asks the unknown-host question on a worker and answers it with `reply`.
fn ask_unknown(reply: PromptReply) -> UnknownDecision {
    let (bridge, mut inbox) = prompt_channel();
    let decider = BridgeDecider(bridge.clone());
    let request = Arc::new(an_unknown_request());
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.unknown(&asked));
    let (id, question) = wait_for_a_question(&mut inbox);
    assert!(
        matches!(question, PromptRequest::HostKeyUnknown { .. }),
        "the decider sends a `HostKeyUnknown`"
    );
    assert_eq!(
        inbox.pending_len(),
        1,
        "and the question is waiting for the panel's answer"
    );
    inbox.answer(id, reply);
    wait_on(worker)
}

/// Asks the changed-host question on a worker and answers it with `reply`.
fn ask_changed(reply: PromptReply, can_connect_anyway: bool) -> ChangedDecision {
    let (bridge, mut inbox) = prompt_channel();
    let decider = BridgeDecider(bridge.clone());
    let request = Arc::new(a_changed_request(can_connect_anyway));
    let asked = request.clone();
    let worker = std::thread::spawn(move || decider.changed(&asked));
    let (id, question) = wait_for_a_question(&mut inbox);
    match &question {
        PromptRequest::HostKeyChanged {
            host,
            line,
            file,
            connect_anyway_allowed,
            ..
        } => {
            assert_eq!(host, "db-1", "the host travels with the question");
            assert_eq!(*line, 12, "and the line of the recorded key");
            assert!(file.ends_with("known_hosts"), "and its file: {file}");
            assert_eq!(
                *connect_anyway_allowed, can_connect_anyway,
                "whether \"connect anyway\" may be drawn travels with the question, so \
                 the dialog cannot offer a button the verifier refuses"
            );
        }
        other => panic!("the decider sent {other:?} for a changed key"),
    }
    inbox.answer(id, reply);
    wait_on(worker)
}

// -- the window's side -------------------------------------------------------

#[test]
fn a_failed_connect_puts_the_reason_in_the_status_strip() {
    let mut app = an_app().on_open_session(|_name, _bridge| {
        Err("db-1 is recorded in /home/u/.ssh/known_hosts:12 with SHA256:oldkey".to_string())
    });
    start_a_connect(&mut app, "db-1");

    let deadline = Instant::now() + ARRIVAL_BOUND;
    while !app.note().starts_with("db-1: ") || app.note() == "db-1: " {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "no note arrived: {:?}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(
        app.note(),
        "db-1: db-1 is recorded in /home/u/.ssh/known_hosts:12 with SHA256:oldkey",
        "**the reason**, not \"could not connect\": otherwise every failure would say \
         the same four words and a person had four places to look instead of one"
    );
    assert_eq!(
        app.pane_count(),
        2,
        "and the connect that failed has the one tab that shows it"
    );
}

#[test]
fn a_panicking_connector_arrives_as_an_error_and_the_window_survives() {
    let mut app = an_app().on_open_session(|_name, _bridge| panic!("the key path is wrong"));
    start_a_connect(&mut app, "db-1");

    let deadline = Instant::now() + ARRIVAL_BOUND;
    while !app.note().contains("internal error while connecting") {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "no note arrived: {:?}",
            app.note()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        app.note().contains("the key path is wrong"),
        "the panic's own words are in the note, which is the only thing that makes a \
         report from it: {:?}",
        app.note()
    );

    // The window is still a window: a panic on a worker thread that was not caught
    // would have taken the process, and "the application still answers" is the only
    // assertion that says so.
    app.focus_search_box();
    assert!(
        app.filter_press(typed('x')),
        "the window still takes a keystroke"
    );
    assert_eq!(
        app.pane_count(),
        2,
        "and the shell it started with is still there, beside the tab of the failure"
    );
}

#[test]
fn a_password_prompt_is_masked_and_submits_what_was_typed() {
    let (connector, rx) = a_asking_connector(a_password_request(true, true));
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");
    wait_for_a_panel(&mut app);

    // -- what the panel **shows**, before anything is typed.
    let lines = app.modal_lines();
    assert!(
        lines.iter().any(|l| l.contains("root@db-1:22")),
        "the dialog says who it is for: {lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("Remember the password")),
        "and the choice itself: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Stored in the system keyring.")),
        "and what \"remember\" means, in the store — on a row of its own, so the \
         sentence is not cut in half: {lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains(MARKER)),
        "nothing said about the panel contains the password"
    );

    // -- typed into a **masked** field.
    for c in MARKER.chars() {
        assert!(app.modal_press(typed(c)), "a character went to the panel");
    }
    let after = app.modal_lines().join("\n");
    assert!(
        !after.contains(MARKER),
        "the typed value is **not** in what the panel says — the mask is the whole \
         point of a masked field: {after}"
    );
    assert!(
        after.contains('•'),
        "and what is drawn in its place is a bullet per grapheme: {after}"
    );

    // -- `Enter` in the field: submitted, with the remember flag.
    assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));
    assert!(!app.modal_is_open(), "the answer closes the panel");
    app.tick();

    match wait_for_a_reply(&rx) {
        PromptReply::Password { password, remember } => {
            assert_eq!(password.expose(), MARKER, "the **value** is submitted");
            assert!(
                remember,
                "and the choice was on by default (`remember_default = true`), so the \
                 answer carries it"
            );
        }
        other => panic!("a password question was answered with {other:?}"),
    }
}

#[test]
fn a_password_prompt_offers_no_remember_when_the_policy_forbids_it() {
    let (connector, rx) = a_asking_connector(a_password_request(false, false));
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");
    wait_for_a_panel(&mut app);

    let lines = app.modal_lines().join("\n");
    assert!(
        !lines.contains("Remember"),
        "the policy says no, so the row is not drawn: {lines}"
    );

    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }
    app.modal_press(named(winit::keyboard::NamedKey::Enter));
    app.tick();

    match wait_for_a_reply(&rx) {
        PromptReply::Password { password, remember } => {
            assert_eq!(password.expose(), "hunter2");
            assert!(
                !remember,
                "**absent means off**: a missing value read as \"unset\" would store a \
                 password the policy says must not be stored"
            );
        }
        other => panic!("a password question was answered with {other:?}"),
    }
}

#[test]
fn escape_cancels_a_password_prompt_and_the_worker_hears_it() {
    let (connector, rx) = a_asking_connector(a_password_request(true, true));
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");
    wait_for_a_panel(&mut app);

    assert!(app.modal_press(named(winit::keyboard::NamedKey::Escape)));
    assert!(!app.modal_is_open(), "`Esc` closes the panel");
    app.tick();

    assert_eq!(
        wait_for_a_reply(&rx),
        PromptReply::Cancelled,
        "and the worker is told so: a worker promised an answer and given none is the \
         thread this whole module exists to avoid"
    );
}

#[test]
fn the_connect_button_and_the_field_submit_the_same_answer() {
    let (connector, rx) = a_asking_connector(a_password_request(true, false));
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");
    wait_for_a_panel(&mut app);

    for c in "hunter2".chars() {
        app.modal_press(typed(c));
    }
    // Down to the buttons row, right to "Connect", and press it.
    app.focus_modal_row(2);
    app.modal_press(key_of(KeyCode::Right));
    app.modal_press(named(winit::keyboard::NamedKey::Enter));
    app.tick();

    match wait_for_a_reply(&rx) {
        PromptReply::Password { password, remember } => {
            assert_eq!(password.expose(), "hunter2");
            assert!(!remember, "the choice was off and stays off");
        }
        other => panic!("a password question was answered with {other:?}"),
    }
}

/// A connector that puts **two** different questions on two workers and collects
/// the answers here.
///
/// Two, and not one, because "every worker is released" and "the last worker is
/// released" are different claims and a one-question test cannot tell them apart.
/// The two questions name **different hosts**, so the panels a second one would
/// open are distinguishable from the first's.
fn a_two_question_connector() -> (AskingConnector, CollectedReplies) {
    let replies = Arc::new(std::sync::Mutex::new(Vec::new()));
    let collected = replies.clone();
    let connector: AskingConnector = Box::new(move |_target, bridge| {
        let (first, second) = (bridge.clone(), bridge.clone());
        let into_first = collected.clone();
        let into_second = collected.clone();
        // **Ask first, lock second.** Writing
        // `lock().push(bridge.ask(..))` would hold the mutex for as long as
        // the question is unanswered — so the second thread blocked on the lock
        // instead of asking, and the window waited for a question that was never
        // sent. A test bug of exactly the kind this file exists to catch.
        std::thread::spawn(move || {
            let reply = first.ask(a_password_request_for("db-1", true, true));
            into_first
                .lock()
                .expect("the mutex is not poisoned")
                .push(reply);
        });
        std::thread::spawn(move || {
            let reply = second.ask(a_password_request_for("db-2", true, true));
            into_second
                .lock()
                .expect("the mutex is not poisoned")
                .push(reply);
        });
        Err("this test opens no session".to_string())
    });
    (connector, replies)
}

/// Waits until `replies` holds `n` answers, or fails with the bound.
fn wait_for_replies(replies: &CollectedReplies, n: usize) -> Vec<PromptReply> {
    let deadline = Instant::now() + RELEASE_BOUND;
    loop {
        let got = replies.lock().expect("the mutex is not poisoned").clone();
        if got.len() >= n {
            return got;
        }
        assert!(
            Instant::now() < deadline,
            "{got:?} arrived within {RELEASE_BOUND:?}, and {n} were expected"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn closing_the_window_answers_every_worker_with_cancelled() {
    let (connector, replies) = a_two_question_connector();
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");
    // Let both questions reach the inbox **before** the window closes: a close that
    // beat them would answer them at the `send`, which is the other path, and it is
    // what `a_worker_blocks_on_ask_until_the_window_answers` covers.
    let deadline = Instant::now() + ARRIVAL_BOUND;
    while app.pending_prompt_count() < 2 {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the two questions did not arrive; {} is waiting",
            app.pending_prompt_count()
        );
        std::thread::sleep(Duration::from_millis(5));
    }

    app.cancel_pending_prompts();

    assert_eq!(
        wait_for_replies(&replies, 2),
        vec![PromptReply::Cancelled, PromptReply::Cancelled],
        "**every** worker waiting on a question is answered `Cancelled` \
         when the window goes, and not left to park for the life of the process"
    );
    assert!(
        !app.modal_is_open(),
        "and the panel for the question goes with the workers: a dialog nobody can \
         answer is a window that cannot be used"
    );
    assert_eq!(
        app.pending_prompt_count(),
        0,
        "nothing is left waiting after the close"
    );
}

#[test]
fn one_panel_at_a_time_and_the_rest_wait_in_the_inbox() {
    let (connector, _replies) = a_two_question_connector();
    let mut app = an_app().on_open_session(connector);
    start_a_connect(&mut app, "db-1");

    wait_for_a_panel(&mut app);
    let shown = app.open_prompt_id().expect("the open panel is a prompt");
    // **Whichever asked first.** The two workers are two threads, and which of them
    // reaches the channel first is the scheduler's choice: this test asserted `db-1`
    // and failed 3 runs in 30 when `db-2` won. What is being tested is that the panel
    // on screen **stays** the one that opened, not which one that was.
    let on_screen = app.modal_lines().join("\n");
    let first_host = ["db-1", "db-2"]
        .into_iter()
        .find(|host| on_screen.contains(host))
        .unwrap_or_else(|| panic!("the panel names one of the two hosts: {on_screen}"));

    // Wait for the second worker's question to arrive, bounded, then tick again. The
    // window has a panel, so it must **not** open a second one over it.
    let deadline = Instant::now() + ARRIVAL_BOUND;
    while app.pending_prompt_count() < 2 {
        app.tick();
        assert!(
            Instant::now() < deadline,
            "the second question did not arrive within {ARRIVAL_BOUND:?}; {} is waiting",
            app.pending_prompt_count()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    app.tick();

    assert_eq!(
        app.open_prompt_id(),
        Some(shown),
        "the same question is still on screen"
    );
    assert!(
        app.modal_lines().join("\n").contains(first_host),
        "and it is still the **first** one: two panels over one keyboard is the defect \
         `open_modal` records for the search bar, because the next keystroke would go \
         somewhere the person did not choose"
    );
    assert_eq!(
        app.pending_prompt_count(),
        2,
        "the second question is **waiting in the inbox**, not lost"
    );
}

// -- the panels themselves ---------------------------------------------------

#[test]
fn the_host_key_dialogs_say_both_fingerprints_and_open_on_cancel() {
    let unknown = prompt_modal(
        1,
        &PromptRequest::HostKeyUnknown {
            host: "db-1".to_string(),
            port: 22,
            algorithm: "ssh-ed25519".to_string(),
            sha256: "SHA256:newkey".to_string(),
            md5: "aa:bb:cc".to_string(),
            hex: "aa bb cc".to_string(),
            bits: Some(256),
            strict: "ask".to_string(),
            can_store: true,
        },
    )
    .expect("an unknown key is asked with a panel");
    let lines: Vec<String> = unknown.rows.iter().map(|r| r.text()).collect();
    assert!(
        lines
            .windows(2)
            .any(|w| w[0].starts_with("Fingerprint") && w[1] == "SHA256:newkey"),
        "the key type and a **labelled** fingerprint are named (label row, then the value in monospace): {lines:?}"
    );
    // The other spelling is behind "Show details": the same question,
    // drawn with the disclosure open.
    let opened = emuterra_ui::prompt::prompt_modal_with(
        1,
        &PromptRequest::HostKeyUnknown {
            host: "db-1".to_string(),
            port: 22,
            algorithm: "ssh-ed25519".to_string(),
            sha256: "SHA256:newkey".to_string(),
            md5: "aa:bb:cc".to_string(),
            hex: "aa bb cc".to_string(),
            bits: Some(256),
            strict: "ask".to_string(),
            can_store: true,
        },
        true,
    )
    .expect("a panel");
    let mut open_lines: Vec<String> = opened.rows.iter().map(|r| r.text()).collect();
    for row in &opened.rows {
        if let emuterra_ui::modal::ModalRow::Expander { rows, .. } = row {
            open_lines.extend(rows.iter().map(|r| r.text()));
        }
    }
    assert!(
        open_lines.iter().any(|l| l == "aa:bb:cc"),
        "and both spellings once the details are open: {open_lines:?}"
    );
    assert_eq!(
        unknown.focused_button_key(),
        Some(CANCEL.to_string()),
        "refused by default, so a stray `Enter` does not trust a key"
    );
    assert_eq!(
        unknown.focus,
        unknown.rows.len() - 1,
        "the focus is on the buttons"
    );

    let changed = prompt_modal(
        2,
        &PromptRequest::HostKeyChanged {
            host: "db-1".to_string(),
            port: 22,
            algorithm: "ssh-ed25519".to_string(),
            new_sha256: "SHA256:newkey".to_string(),
            new_md5: "aa:bb:cc".to_string(),
            new_hex: "aa bb cc".to_string(),
            new_bits: Some(256),
            old_sha256: "SHA256:oldkey".to_string(),
            old_md5: "11:22:33".to_string(),
            old_hex: "11 22 33".to_string(),
            old_bits: Some(256),
            file: "/home/u/.ssh/known_hosts".to_string(),
            line: 12,
            connect_anyway_allowed: true,
            strict: "no".to_string(),
        },
    )
    .expect("a changed key is asked with a panel");
    let lines: Vec<String> = changed.rows.iter().map(|r| r.text()).collect();
    // **Each fingerprint alone on a row of its own**, named by the row above it,
    // and that row carries the value's own copy action.
    //
    // The rows used to be two sentences with the values glued onto their ends —
    // `Recorded (<file>:<line>): SHA256:…` and `Offered now: SHA256:…` — and the
    // glue is why the two fingerprints began at two different x and why the
    // recorded row was the row most often cut mid-value. The claim a reader
    // needs is unchanged and is now simpler: **which** key is recorded, and
    // **which** key is offered, each whole on a row of its own.
    let at = |name: &str| lines.iter().position(|l| l.starts_with(name));
    let saved = at("Saved fingerprint").expect("the saved fingerprint's row");
    let offered = at("New fingerprint").expect("the new fingerprint's row");
    assert_eq!(
        lines.get(saved + 1).map(String::as_str),
        Some("SHA256:oldkey"),
        "the recorded key, whole, alone under its name: {lines:?}"
    );
    assert_eq!(
        lines.get(offered + 1).map(String::as_str),
        Some("SHA256:newkey"),
        "and the offered key the same way: {lines:?}"
    );
    assert!(
        saved + 1 < offered,
        "the saved pair is read before the offered pair: {lines:?}"
    );
    // The **place** the recorded key lives — which file, which line — is behind
    // Details now. It is not part of the comparison a person is making, and it is
    // what made the recorded row longer than its own value.
    assert!(
        !lines.iter().any(|l| l.contains("known_hosts")),
        "the collapsed panel is the comparison, and the provenance is not in it: \
         {lines:?}"
    );
    let opened = emuterra_ui::host_key_dialog::changed_dialog_with(
        2,
        &PromptRequest::HostKeyChanged {
            host: "db-1".to_string(),
            port: 22,
            algorithm: "ssh-ed25519".to_string(),
            new_sha256: "SHA256:newkey".to_string(),
            new_md5: "aa:bb:cc".to_string(),
            new_hex: "aa bb cc".to_string(),
            new_bits: Some(256),
            old_sha256: "SHA256:oldkey".to_string(),
            old_md5: "11:22:33".to_string(),
            old_hex: "11 22 33".to_string(),
            old_bits: Some(256),
            file: "/home/u/.ssh/known_hosts".to_string(),
            line: 12,
            connect_anyway_allowed: true,
            strict: "no".to_string(),
        },
        true,
    );
    let mut open_lines: Vec<String> = opened.rows.iter().map(|r| r.text()).collect();
    for row in &opened.rows {
        if let emuterra_ui::modal::ModalRow::Expander { rows, .. } = row {
            open_lines.extend(rows.iter().map(|r| r.text()));
        }
    }
    assert!(
        open_lines
            .iter()
            .any(|l| l.contains("/home/u/.ssh/known_hosts") && l.contains("12")),
        "a person deciding needs **which file and which line** the recorded key \
         is in, and Details says it: {open_lines:?}"
    );
    assert!(
        open_lines.contains(&"11:22:33".to_string())
            && open_lines.contains(&"aa:bb:cc".to_string()),
        "**both** spellings of both keys, as rows a reader can read whole, once the \
         details are open: {open_lines:?}"
    );
    assert_eq!(changed.focused_button_key(), Some(CANCEL.to_string()));
    assert!(
        changed
            .rows
            .iter()
            .any(|r| r.text().contains("Connect anyway")),
        "and \"connect anyway\" is drawn, because the policy allows it"
    );
}

#[test]
fn connect_anyway_is_not_drawn_when_the_policy_forbids_it() {
    let panel = prompt_modal(
        3,
        &PromptRequest::HostKeyChanged {
            host: "db-1".to_string(),
            port: 22,
            algorithm: "ssh-ed25519".to_string(),
            new_sha256: "SHA256:newkey".to_string(),
            new_md5: "aa:bb:cc".to_string(),
            new_hex: "aa bb cc".to_string(),
            new_bits: Some(256),
            old_sha256: "SHA256:oldkey".to_string(),
            old_md5: "11:22:33".to_string(),
            old_hex: "11 22 33".to_string(),
            old_bits: Some(256),
            file: "/home/u/.ssh/known_hosts".to_string(),
            line: 12,
            connect_anyway_allowed: false,
            strict: "ask".to_string(),
        },
    )
    .expect("a changed key is asked with a panel");
    let labels: Vec<String> = panel.rows.iter().map(|r| r.text()).collect();
    assert!(
        !labels.iter().any(|l| l.contains("Connect anyway")),
        "a button the verifier refuses must not be drawn: {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.contains("Replace the key"))
            && labels.iter().any(|l| l.contains("Reject")),
        "the two answers allowed under `ask` are still there: {labels:?}"
    );
}

#[test]
fn every_button_key_becomes_the_decision_it_names() {
    let unknown = PromptRequest::HostKeyUnknown {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        sha256: "SHA256:newkey".to_string(),
        md5: "aa:bb:cc".to_string(),
        hex: "aa bb cc".to_string(),
        bits: Some(256),
        strict: "ask".to_string(),
        can_store: true,
    };
    for (button, expected) in [
        (TRUST_AND_SAVE, UnknownDecision::TrustAndSave),
        (CONNECT_ONCE, UnknownDecision::ConnectOnce),
        (CANCEL, UnknownDecision::Cancel),
        // A key the panel does not have, e.g. one left over from an earlier panel.
        ("trust", UnknownDecision::Cancel),
    ] {
        assert_eq!(
            prompt_reply(
                &unknown,
                emuterra_ui::modal::ModalResult::Chosen {
                    button: button.to_string(),
                    values: Vec::new(),
                }
            ),
            PromptReply::HostKeyUnknown(expected),
            "the button {button:?} means {expected:?}"
        );
    }

    let changed = PromptRequest::HostKeyChanged {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        new_sha256: "SHA256:newkey".to_string(),
        new_md5: "aa:bb:cc".to_string(),
        new_hex: "aa bb cc".to_string(),
        new_bits: Some(256),
        old_sha256: "SHA256:oldkey".to_string(),
        old_md5: "11:22:33".to_string(),
        old_hex: "11 22 33".to_string(),
        old_bits: Some(256),
        file: "/home/u/.ssh/known_hosts".to_string(),
        line: 12,
        connect_anyway_allowed: true,
        strict: "no".to_string(),
    };
    for (button, expected) in [
        (REPLACE, ChangedDecision::Replace),
        (CONNECT_ANYWAY, ChangedDecision::ConnectAnyway),
        (CANCEL, ChangedDecision::Cancel),
    ] {
        assert_eq!(
            prompt_reply(
                &changed,
                emuterra_ui::modal::ModalResult::Chosen {
                    button: button.to_string(),
                    values: Vec::new(),
                }
            ),
            PromptReply::HostKeyChanged(expected),
            "the button {button:?} means {expected:?}"
        );
    }

    // A panel that was **closed** rather than answered, and a host-key panel whose
    // `Enter` somehow submitted instead of choosing: both are refusals.
    for result in [
        emuterra_ui::modal::ModalResult::Cancelled,
        emuterra_ui::modal::ModalResult::Submitted(Vec::new()),
    ] {
        assert_eq!(
            prompt_reply(&unknown, result.clone()),
            PromptReply::Cancelled,
            "{result:?} is not an answer to an unknown key"
        );
    }
}

#[test]
fn the_password_reply_comes_from_the_values_not_from_the_label() {
    let request = a_password_request(true, true);
    for result in [
        emuterra_ui::modal::ModalResult::Submitted(vec![
            ("password".to_string(), MARKER.to_string()),
            ("remember".to_string(), "true".to_string()),
        ]),
        emuterra_ui::modal::ModalResult::Chosen {
            button: CONNECT.to_string(),
            values: vec![
                ("password".to_string(), MARKER.to_string()),
                ("remember".to_string(), "true".to_string()),
            ],
        },
    ] {
        match prompt_reply(&request, result.clone()) {
            PromptReply::Password { password, remember } => {
                assert_eq!(password.expose(), MARKER);
                assert!(remember);
            }
            other => panic!("{result:?} was answered with {other:?}"),
        }
    }

    // The "Cancel" button of the password dialog is a **refusal**, not an empty
    // password: sending "" to a server is a round trip and a log line for a decision
    // the person refused to make.
    assert_eq!(
        prompt_reply(
            &request,
            emuterra_ui::modal::ModalResult::Chosen {
                button: "cancel".to_string(),
                values: vec![("password".to_string(), MARKER.to_string())],
            }
        ),
        PromptReply::Cancelled,
        "a dialog whose default is \"Connect\" still has a Cancel that cancels"
    );
}

#[test]
fn a_reply_never_prints_the_password() {
    let reply = PromptReply::Password {
        password: Secret::new(MARKER),
        remember: true,
    };
    let debug = format!("{reply:?}");
    assert!(
        !debug.contains(MARKER),
        "a `Debug` reaches test failures, `tracing` records and panic messages, none of \
         which anybody chose to publish a password into: {debug}"
    );
    assert!(
        debug.contains("«redacted»"),
        "and it says the value was withheld rather than printing nothing: {debug}"
    );
    // `Secret` withholds on its own too, so a caller that formats the **value**
    // rather than the enum is safe as well.
    let PromptReply::Password { password, .. } = &reply else {
        panic!("the reply is not a password answer: {reply:?}");
    };
    assert!(
        format!("{password}").contains("«redacted»"),
        "`Secret`'s own `Display` withholds, which is the second of the two ways out"
    );
}

// -- the changed-key panel's Copy links, through the window ------------------

/// A clipboard the test can read after the window is done with it.
///
/// The window owns a `Box<dyn Clipboard>`, so the memory clipboard lives behind
/// an `Arc` — the same shape `tests/copy.rs` uses, for the same reason.
struct SharedClipboard(Arc<std::sync::Mutex<emuterra_ui::clipboard::MemoryClipboard>>);

impl emuterra_ui::clipboard::Clipboard for SharedClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").set_text(text)
    }

    fn get_text(&self) -> Result<String, emuterra_ui::clipboard::ClipError> {
        self.0.lock().expect("the clipboard's lock").get_text()
    }

    fn has_text(&self) -> bool {
        self.0.lock().expect("the clipboard's lock").has_text()
    }

    fn is_available(&self) -> bool {
        true
    }
}

/// The design's changed-key question as the verifier's bridge carries it.
fn a_changed_key_prompt_request() -> PromptRequest {
    PromptRequest::HostKeyChanged {
        host: "db-1".to_string(),
        port: 22,
        algorithm: "ssh-ed25519".to_string(),
        new_sha256: "SHA256:newkey".to_string(),
        new_md5: "aa:bb:cc".to_string(),
        new_hex: "aa bb cc".to_string(),
        new_bits: Some(256),
        old_sha256: "SHA256:oldkey".to_string(),
        old_md5: "11:22:33".to_string(),
        old_hex: "11 22 33".to_string(),
        old_bits: Some(256),
        file: "/home/u/.ssh/known_hosts".to_string(),
        line: 12,
        connect_anyway_allowed: false,
        strict: "ask".to_string(),
    }
}

/// **A Copy link copies the exact bytes and asks the same question again.**
///
/// ## Why this is driven through the window
///
/// Because the claim is about the whole path: the row the panel drew, the key
/// the row carries, the bytes the window puts on the clipboard and the fact that
/// the worker is **still parked**. A test of the panel alone cannot see the
/// clipboard, and a test of the clipboard alone cannot see that a copy was
/// mistaken for an answer — which is the one way this panel could connect to a
/// host somebody only wanted to check.
#[test]
fn a_copy_link_of_the_changed_key_panel_copies_that_fingerprint_and_asks_again() {
    for (key, expected) in [
        (
            emuterra_ui::host_key_dialog::COPY_SAVED,
            "SHA256:oldkey".to_string(),
        ),
        (
            emuterra_ui::host_key_dialog::COPY_NEW,
            "SHA256:newkey".to_string(),
        ),
    ] {
        let (connector, rx) = a_asking_connector(a_changed_key_prompt_request());
        let clip = Arc::new(std::sync::Mutex::new(
            emuterra_ui::clipboard::MemoryClipboard::new(),
        ));
        let mut app = an_app()
            .on_open_session(connector)
            .with_clipboard(Box::new(SharedClipboard(clip.clone())));
        start_a_connect(&mut app, "db-1");
        wait_for_a_panel(&mut app);

        // The keyboard's own walk to the action, and `Enter` on it. The action
        // is the value's **label row**, and the window answers a click on that
        // row and this key alike.
        let row = app
            .modal_rows()
            .iter()
            .position(|r| {
                matches!(
                    r,
                    emuterra_ui::modal::ModalRow::GroupAction { key: k, .. } if k == key
                )
            })
            .unwrap_or_else(|| panic!("the panel draws a `{key}` action"));
        let stops = app.modal_stops().len();
        for _ in 0..stops + 1 {
            if app.modal_focus() == row {
                break;
            }
            assert!(
                app.modal_press(named(winit::keyboard::NamedKey::Tab)),
                "`Tab` belongs to the panel"
            );
        }
        assert_eq!(
            app.modal_focus(),
            row,
            "the walk reached `{key}` — a control the keyboard cannot reach is a \
             control that is not there"
        );
        assert!(app.modal_press(named(winit::keyboard::NamedKey::Enter)));
        app.tick();

        assert_eq!(
            {
                use emuterra_ui::clipboard::Clipboard as _;
                clip.lock().expect("the clipboard's lock").get_text()
            },
            Ok(expected),
            "`{key}` puts **those bytes** and nothing else on the clipboard"
        );
        assert!(
            app.modal_is_open(),
            "and the panel is still on the screen: a copy is not an answer"
        );
        assert_eq!(
            app.open_prompt_id(),
            Some(1),
            "the same question is still being waited for"
        );
        assert!(
            rx.try_recv().is_err(),
            "no answer reached the worker — `Enter` on a copy link must not \
             resolve the trust decision"
        );
        assert!(
            app.note().contains("clipboard"),
            "and the strip says what it did: {:?}",
            app.note()
        );
    }
}

/// **The pointer presses the same action.** A word which
/// looks like a control and answers nothing is a word that lies, and the panel's
/// copy rows are drawn exactly like the rest of the window's links.
///
/// ## Why this is its own test
///
/// Because the keyboard and the pointer reach the panel through **two** doors —
/// `Modal::key` answers the focused row, `panel_row_click` answers the row under
/// the caret — and the door the sweep drives is the one that lost answers before.
/// A copy that works with `Tab` and not with the mouse is a copy half the people
/// in front of this dialog cannot make.
#[test]
fn a_click_on_a_copy_action_copies_the_same_bytes_the_keyboard_copies() {
    let (connector, _rx) = a_asking_connector(a_changed_key_prompt_request());
    let clip = Arc::new(std::sync::Mutex::new(
        emuterra_ui::clipboard::MemoryClipboard::new(),
    ));
    let mut app = an_app()
        .on_open_session(connector)
        .with_clipboard(Box::new(SharedClipboard(clip.clone())));
    start_a_connect(&mut app, "db-1");
    wait_for_a_panel(&mut app);

    let row = app
        .modal_rows()
        .iter()
        .position(|r| {
            matches!(
                r,
                emuterra_ui::modal::ModalRow::GroupAction { key, .. }
                    if key == emuterra_ui::host_key_dialog::COPY_NEW
            )
        })
        .expect("the panel draws the new fingerprint's copy action");
    let map = app.refresh_hits((1169, 635));
    let spot = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == emuterra_ui::chrome::Hit::ModalRow(row))
        .unwrap_or_else(|| {
            panic!(
                "row {row} is a target: {:?}",
                map.modal_buttons.iter().map(|s| s.hit).collect::<Vec<_>>()
            )
        });
    let hit = app.click_at(
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert_eq!(hit, emuterra_ui::chrome::Hit::ModalRow(row));
    app.tick();

    assert_eq!(
        {
            use emuterra_ui::clipboard::Clipboard as _;
            clip.lock().expect("the clipboard's lock").get_text()
        },
        Ok("SHA256:newkey".to_string()),
        "the click copied the same bytes `Enter` copies"
    );
    assert!(
        app.modal_is_open(),
        "and the question is still the question: a click that copied also refused \
         the connect would be the worse half of the same bug"
    );
}
