//! The window's **scheduled update check**.
//!
//! ## What is proved here
//!
//! 1. **a check that is due is made once**, on the start, and the attempt is
//!    remembered in a file — so the next start does not ask again until the
//!    interval has passed;
//! 2. **a check that is not due is not made**: the person's
//!    `update.check_interval_h` is the whole of the schedule;
//! 3. **the switch is honoured**: with `update.check` off the window asks nobody,
//!    and with `update.url` empty it asks nobody either — an empty URL is not a
//!    request to a stranger;
//! 4. **a failed check is a check that happened**: the attempt is recorded, the
//!    reason is kept where the update page can show it, and the retry is at the
//!    next interval and not on the next frame;
//! 5. **the window never waits**: a worker that has not answered costs the tick
//!    nothing and does not start a second request.
//!
//! ## Why a door and not a server
//!
//! A scheduled check goes out through [`emuterra_ui::update_schedule::Starter`],
//! and every test here hands the window a door of its own: the count of the calls
//! is the schedule's answer, the facts the door was handed are the settings'
//! answer, and the sender the test kept back is the server's whole reply. Nothing
//! reaches a socket, which is the point of the seam — the product's own door is
//! [`emuterra_ui::update_panel::spawn_check`], and *its* fetch is proved over a
//! real loopback server in `crates/emuterra-update/tests/stage.rs`.
//!
//! ## The hour that is not here
//!
//! An interval of **zero hours** is proved where the rule lives, in
//! `crates/emuterra-update/tests/stage.rs::a_zero_interval_never_asks`. It cannot
//! be reached through this window's settings: the schema's floor is one hour, so a
//! written `0` is clamped to a `1` on the way in. That is the honest shape of the
//! two switches — `update.check = false` is the one a person can reach, and a zero
//! is what the rule does with a caller that hands it one.

use emuterra_ui::app::TerminalApp;
use emuterra_ui::update_panel::{CheckOutcome, UpdateCheckError, UpdateFacts, UpdateStatus};
use emuterra_ui::update_schedule::{LastCheck, Starter};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The moment the schedule is walked through, seconds since the epoch.
const T0: u64 = 1_700_000_000;
/// The hour the interval is counted in.
const HOUR: u64 = 3600;

/// The sending half that answers one pending check.
type AnswerSender = std::sync::mpsc::Sender<Result<CheckOutcome, UpdateCheckError>>;

/// A test's door: what it saw, and the sender it answers through.
#[derive(Clone, Default)]
struct Door {
    /// The requests the window made through this door.
    asked: Arc<AtomicUsize>,
    /// The facts each request was made with.
    seen: Arc<Mutex<Vec<UpdateFacts>>>,
    /// The workers that have not answered.
    pending: Arc<Mutex<Vec<AnswerSender>>>,
    /// Whether the door hands over a worker at all. `false` is a door with nobody
    /// behind it — the shape of a check that cannot even be started.
    answers: Arc<AtomicBool>,
}

impl Door {
    fn new() -> Door {
        let door = Door::default();
        door.answers.store(true, Ordering::SeqCst);
        door
    }

    /// The door, as the window takes it.
    fn starter(&self) -> Starter {
        let asked = Arc::clone(&self.asked);
        let seen = Arc::clone(&self.seen);
        let pending = Arc::clone(&self.pending);
        let answers = Arc::clone(&self.answers);
        Box::new(move |facts: &UpdateFacts| {
            asked.fetch_add(1, Ordering::SeqCst);
            seen.lock().unwrap().push(facts.clone());
            if !answers.load(Ordering::SeqCst) {
                return None;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            pending.lock().unwrap().push(tx);
            Some(rx)
        })
    }

    /// The requests made so far.
    fn count(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    /// The facts of the first request, if there was one.
    fn first_facts(&self) -> Option<UpdateFacts> {
        self.seen.lock().unwrap().first().cloned()
    }

    /// Answers the check that is waiting.
    fn answer(&self, answer: Result<CheckOutcome, UpdateCheckError>) {
        let sender = self
            .pending
            .lock()
            .unwrap()
            .pop()
            .expect("a check the window asked for is waiting for its answer");
        sender
            .send(answer)
            .expect("the window is still reading its own channel");
    }
}

/// The door that answers **itself**, at once.
///
/// A server that replies in the same moment it is asked is the shape that
/// turns a schedule that forgot what it did into a request per tick: nothing
/// is in flight, so every tick is free to ask again. The count of the
/// requests is what the test reads.
struct QuickDoor {
    asked: Arc<AtomicUsize>,
    /// The answer every request gets.
    answer: Result<CheckOutcome, UpdateCheckError>,
}

impl QuickDoor {
    fn new(answer: Result<CheckOutcome, UpdateCheckError>) -> QuickDoor {
        QuickDoor {
            asked: Arc::new(AtomicUsize::new(0)),
            answer,
        }
    }

    fn starter(&self) -> Starter {
        let asked = Arc::clone(&self.asked);
        let answer = self.answer.clone();
        Box::new(move |_facts: &UpdateFacts| {
            asked.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(answer.clone())
                .expect("the answer goes to the receiver the window is handed");
            Some(rx)
        })
    }

    fn count(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

/// A directory the schedule is allowed to write in.
///
/// A test holds it, not a window, because the row's whole second half is that
/// **two runs share it**: the attempt one window wrote is the reason the next
/// one asks nobody.
struct Bench {
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Bench {
        Bench {
            dir: tempfile::tempdir().expect("the temporary directory"),
        }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// The record file of this bench's directory.
    fn record(&self) -> emuterra_update::CheckLog {
        emuterra_update::CheckLog::new(self.path().join("update-check"))
    }

    /// A window over these settings, armed on this bench's file and `door`'s
    /// answers.
    ///
    /// The file is in a directory of the test's for the reason the capture
    /// directories exist: the schedule **writes** what it did, and a test has no
    /// business writing in the person's data directory.
    fn window(&self, settings: &[(&str, &str)], door: &Door) -> TerminalApp {
        self.armed(settings, door.starter(), self.path().join("update-check"))
    }

    /// The same window, remembering its checks in the file the caller names and
    /// asking through the starter the caller names.
    ///
    /// The record is the schedule's **memory**, and the memory is what a test
    /// breaks here — a directory that cannot be made, a disk that will not take
    /// the file — while the request itself is the door's business. The two are
    /// proved apart, which is the whole point of the failed-record row.
    fn armed(
        &self,
        settings: &[(&str, &str)],
        starter: Starter,
        record: std::path::PathBuf,
    ) -> TerminalApp {
        let mut app_settings = emuterra_session::Settings::default();
        for (key, value) in settings {
            app_settings
                .set(key, value)
                .unwrap_or_else(|e| panic!("{key} = {value}: {e}"));
        }
        TerminalApp::new(
            "emuterra",
            std::ffi::OsString::from("/bin/sh"),
            emuterra_termgpu::RenderMetrics::from_settings(&app_settings),
            emuterra_termgpu::Faces::single(a_font()),
            emuterra_ui::app::Bindings::from_settings(&app_settings).expect("the bindings"),
            60,
            emuterra_ui::chrome::ChromeConfig::from_settings(&app_settings),
        )
        .with_settings(&app_settings)
        .with_update_check_file(record)
        .with_update_starter(starter)
    }
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The four settings of a program that has a server and asks once a day.
fn daily() -> Vec<(&'static str, &'static str)> {
    vec![
        ("update.url", "http://updates.example.invalid"),
        ("update.channel", "stable"),
        ("update.check", "true"),
        ("update.check_interval_h", "24"),
    ]
}

/// The same, with one of the four set to another value.
fn daily_with(key: &str, value: &'static str) -> Vec<(&'static str, &'static str)> {
    daily()
        .into_iter()
        .map(|(k, v)| (k, if k == key { value } else { v }))
        .collect()
}

/// **A check that is due is made once, on the start.**
///
/// The door is knocked on exactly once: the request is due, the window makes it,
/// and neither a second tick nor an hour of waiting starts another — while the
/// first one is still on its way there is nothing to ask.
#[test]
fn a_check_that_is_due_is_made_once() {
    let bench = Bench::new();
    let door = Door::new();
    let mut app = bench.window(&daily(), &door);

    assert!(
        app.tick_update_schedule_at(T0),
        "a program that has never asked asks on its start"
    );
    assert_eq!(door.count(), 1);

    // The *why* of the count: the door was handed the settings, not a guess.
    let facts = door.first_facts().expect("one request was made");
    assert_eq!(
        facts.server.as_deref(),
        Some("http://updates.example.invalid"),
        "the scheduled check is made against the server the person named"
    );
    assert!(
        facts.automatic,
        "and it is the automatic check, so `update.check` is in what it was told"
    );

    assert_eq!(
        bench.record().last_check(),
        Some(T0),
        "the moment of the attempt is written when the attempt is **made**, not when it answers"
    );

    assert!(!app.tick_update_schedule_at(T0 + HOUR));
    assert_eq!(
        door.count(),
        1,
        "a window does not start a second request over the first one"
    );
}

/// **The attempt is remembered, and the next start reads it.**
///
/// This is the half a file is for. A second window over the same directory — the
/// person restarting the program an hour later — asks nobody, and the one that
/// starts a day later asks again.
#[test]
fn the_attempt_of_one_run_is_the_memory_of_the_next() {
    let bench = Bench::new();
    let first = Door::new();
    let mut app = bench.window(&daily(), &first);
    assert!(app.tick_update_schedule_at(T0));
    assert_eq!(first.count(), 1);

    let second = Door::new();
    let mut restarted = bench.window(&daily(), &second);
    assert!(
        !restarted.tick_update_schedule_at(T0 + HOUR),
        "an hour into a day-long interval, a fresh window asks nobody"
    );
    assert_eq!(
        second.count(),
        0,
        "the record of the last run is what it read"
    );
    assert!(restarted.tick_update_schedule_at(T0 + 24 * HOUR));
    assert_eq!(
        second.count(),
        1,
        "and when the interval has passed, the next start asks"
    );
}

/// **A check that is not due is not made.**
#[test]
fn a_check_that_is_not_due_is_not_made() {
    let bench = Bench::new();
    bench.record().record(T0).expect("the record of a check");

    let door = Door::new();
    let mut app = bench.window(&daily(), &door);
    assert!(
        !app.tick_update_schedule_at(T0 + 23 * HOUR),
        "an hour before the interval has passed, the window has nothing to report"
    );
    assert_eq!(
        door.count(),
        0,
        "the interval is the schedule, and it has not passed"
    );

    assert!(app.tick_update_schedule_at(T0 + 24 * HOUR));
    assert_eq!(door.count(), 1, "and the moment it passes, the window asks");
}

/// **Both switches are honoured**: `update.check` off asks nobody, and so does
/// an empty `update.url`.
#[test]
fn a_window_that_was_told_not_to_ask_asks_nobody() {
    let bench = Bench::new();
    let door = Door::new();
    let off = daily_with("update.check", "false");
    let mut app = bench.window(&off, &door);
    assert!(!app.tick_update_schedule_at(T0));
    assert_eq!(
        door.count(),
        0,
        "`update.check = false` is a window that never asks on its own"
    );
    assert!(!app.tick_update_schedule_at(T0 + 30 * 24 * HOUR));
    assert_eq!(door.count(), 0, "and no interval ever passing changes that");

    let quiet_bench = Bench::new();
    let quiet = Door::new();
    let unconfigured = daily_with("update.url", "");
    let mut app = quiet_bench.window(&unconfigured, &quiet);
    assert!(
        !app.tick_update_schedule_at(T0),
        "with no server named there is nobody to ask, so the schedule asks nobody"
    );
    assert_eq!(quiet.count(), 0, "not even a request that could only fail");
    assert_eq!(
        quiet_bench.record().last_check(),
        None,
        "and a window that asked nobody remembers no attempt"
    );
}

/// **A failed check is a check that happened.**
///
/// The row's *"log failures and retry next interval"*, in the two halves that
/// fail apart: a window that retried on the next frame would ask a dead server
/// sixty times a second, and a window that swallowed the reason would show
/// "nothing newer" beside a server it never reached.
#[test]
fn a_failed_check_is_recorded_and_retried_at_the_next_interval() {
    let bench = Bench::new();
    let door = Door::new();
    let mut app = bench.window(&daily(), &door);
    assert!(app.tick_update_schedule_at(T0));
    assert_eq!(door.count(), 1);

    let reason = "could not reach updates.example.invalid";
    door.answer(Err(UpdateCheckError::Refused {
        reason: reason.to_string(),
    }));
    assert!(
        app.tick_update_schedule_at(T0 + 1),
        "the answer of a failed check is something the window acts on"
    );
    assert_eq!(
        app.update_check_last(),
        Some(&LastCheck::Failed(reason.to_string())),
        "the reason is kept, and not turned into 'up to date'"
    );
    assert_eq!(
        app.update_facts().status(),
        UpdateStatus::CannotCheck(reason.to_string()),
        "and the update page says the same thing the schedule heard"
    );

    // The failure is an attempt: the record moved, so the retry is a whole
    // interval away and not the next frame.
    assert_eq!(
        bench.record().last_check(),
        Some(T0),
        "a failed check keeps the moment it was made"
    );
    assert!(!app.tick_update_schedule_at(T0 + HOUR));
    assert_eq!(door.count(), 1, "a failure is retried at the interval");
    assert!(app.tick_update_schedule_at(T0 + 24 * HOUR));
    assert_eq!(
        door.count(),
        2,
        "and at the next interval it is tried again"
    );
}

/// **What the scheduled check found is what the update page says.**
#[test]
fn what_the_scheduled_check_found_is_what_the_update_page_says() {
    let bench = Bench::new();
    let door = Door::new();
    let mut app = bench.window(&daily(), &door);
    assert!(app.tick_update_schedule_at(T0));
    door.answer(Ok(CheckOutcome {
        version: Some("9.9.9".to_string()),
        reason: "a newer version is available: 9.9.9".to_string(),
    }));
    assert!(app.tick_update_schedule_at(T0 + 1));
    assert_eq!(
        app.update_check_last(),
        Some(&LastCheck::Available("9.9.9".to_string())),
        "the version on offer is the answer the page will show"
    );

    let facts = app.update_facts();
    assert_eq!(facts.available.as_deref(), Some("9.9.9"));
    assert!(
        facts.error.is_none(),
        "an update that was found is not a failure"
    );
    assert!(
        facts.checked,
        "a check that answered is a check that happened"
    );
    assert_eq!(
        facts.status(),
        UpdateStatus::Available("9.9.9".to_string()),
        "the page's one status is the offer, and not 'checking' about a question \
         the window already asked"
    );

    // Nothing newer is its own answer, and it is not an error.
    let bench = Bench::new();
    let door = Door::new();
    let mut app = bench.window(&daily(), &door);
    assert!(app.tick_update_schedule_at(T0));
    door.answer(Ok(CheckOutcome {
        version: None,
        reason: "nothing newer".to_string(),
    }));
    assert!(app.tick_update_schedule_at(T0 + 1));
    assert_eq!(app.update_check_last(), Some(&LastCheck::UpToDate));
    assert_eq!(app.update_facts().status(), UpdateStatus::UpToDate);
}

/// **The window never waits for a server.**
///
/// The door here hands back a worker that says nothing at all. Five hundred ticks
/// over that worker are quick and they start no second request, which is the
/// shape of the rule: the request runs on a thread of its own, the answer comes
/// back on a channel, and `try_recv` is the only thing the window's thread ever
/// calls.
#[test]
fn a_window_never_waits_for_its_scheduled_check() {
    let bench = Bench::new();
    let door = Door::new();
    let mut app = bench.window(&daily(), &door);
    assert!(app.tick_update_schedule_at(T0));
    assert!(app.update_check_running(), "the check is on its way");

    let start = std::time::Instant::now();
    for _ in 0..500 {
        let _ = app.tick_update_schedule_at(T0 + 2);
    }
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "five hundred ticks over a check that has not answered took {elapsed:?} — the \
         window's thread does not wait for a server"
    );
    assert_eq!(door.count(), 1, "an unanswered check is not asked twice");
    assert!(app.update_check_running());

    // The loop is told to wake for the next interval, and the deadline is not a
    // frame-cap in disguise: an idle window sleeps until the hour says so.
    assert!(app.update_check_deadline().is_some());

    // And the answer is read **by the window**, on its tick.
    door.answer(Ok(CheckOutcome {
        version: None,
        reason: "nothing newer".to_string(),
    }));
    assert!(app.tick_update_schedule_at(T0 + 3));
    assert_eq!(app.update_check_last(), Some(&LastCheck::UpToDate));
    assert!(!app.update_check_running());
}

/// **A check that was never made is never recorded.**
///
/// The attempt is remembered *because a request went out*. A window that wrote
/// the record and then asked nobody would go a whole interval without a check on
/// the strength of a request that never happened — the wrong direction to fail
/// in, because it is invisible.
#[test]
fn a_check_that_was_never_made_is_never_recorded() {
    let bench = Bench::new();
    let door = Door::new();
    door.answers.store(false, Ordering::SeqCst);
    let mut app = bench.window(&daily(), &door);

    assert!(
        !app.tick_update_schedule_at(T0),
        "a check with nobody behind its door is not a check the window made"
    );
    assert_eq!(door.count(), 1, "the door was still knocked on once");
    assert_eq!(
        bench.record().last_check(),
        None,
        "and no attempt is remembered for a request that was never made"
    );
    assert!(
        !app.tick_update_schedule_at(T0 + 1),
        "nothing about the window changed — no request is in flight and nothing answered"
    );
    assert_eq!(
        door.count(),
        2,
        "but the next tick asks again, because nothing was asked the time before"
    );
}

/// A window with **nowhere to remember** a check asks nobody on its own.
///
/// `main.rs` hands the real window its file; a window that was never given one —
/// a capture, a unit test's window — starts no scheduled request, because a
/// program that checked on a timer it could not remember would check on every
/// start. The person's own ask still works: the panel needs no memory.
#[test]
fn a_window_with_nowhere_to_remember_asks_nobody() {
    let door = Door::new();
    let settings = emuterra_session::Settings::default();
    let mut app = TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
    .with_update_starter(door.starter());

    assert!(
        !app.tick_update_schedule_at(T0),
        "no file to remember the check in is no scheduled check"
    );
    assert_eq!(door.count(), 0);

    // The check the person asks for is a different thing, and it still opens.
    assert!(app.show_update_check());
    assert!(app.update_panel_is_open());
}

/// **A record that cannot be written is still one check per interval.**
///
/// The schedule's memory is a file, and a file is a thing that can fail: an
/// update directory that cannot be made, a disk that is full, a path the
/// person has put where the program may not write. The attempt was remembered
/// **only** in that file, so a schedule that could not write it read the same
/// empty record on every tick and asked again — and the comment that said the
/// retry is "at the next application start" was not what the code did. With a
/// server that answers at once, one check per interval became one check per
/// frame: the network, the log, and the person's battery.
#[test]
fn a_check_that_cannot_be_recorded_is_still_one_check_per_interval() {
    let bench = Bench::new();
    // The record's own directory is a **file**, so the write of the attempt
    // cannot be made to work — and nothing else about the window is broken.
    let blocked = bench.path().join("a-file");
    std::fs::write(&blocked, b"not a directory").expect("the file the record would live under");
    let record = blocked.join("update-check");
    let door = QuickDoor::new(Err(UpdateCheckError::Refused {
        reason: "could not reach updates.example.invalid".to_string(),
    }));
    let mut app = bench.armed(&daily(), door.starter(), record.clone());

    assert!(
        app.tick_update_schedule_at(T0),
        "a program that never asked asks on its start"
    );
    assert_eq!(door.count(), 1);
    assert_eq!(
        emuterra_update::CheckLog::new(&record).last_check(),
        None,
        "the record could not be written — which is the failure under test"
    );

    // Four hundred ticks, each with the answer already in it. A schedule that
    // remembered nothing would ask in every one of them.
    for second in 1..400u64 {
        app.tick_update_schedule_at(T0 + second);
    }
    assert_eq!(
        door.count(),
        1,
        "an unwritable record is not a request per tick"
    );
    assert_eq!(
        app.update_check_last(),
        Some(&LastCheck::Failed(
            "could not reach updates.example.invalid".to_string()
        )),
        "and the failure is still the answer the update page shows"
    );

    // The interval is what brings the next one.
    assert!(!app.tick_update_schedule_at(T0 + 23 * HOUR));
    assert_eq!(
        door.count(),
        1,
        "the hour has not passed, so nobody is asked"
    );
    assert!(app.tick_update_schedule_at(T0 + 24 * HOUR));
    assert_eq!(
        door.count(),
        2,
        "and the moment it passes, the check is made"
    );
}

/// **The attempt that could not be written is written when the disk lets it.**
///
/// The memory is retried **separately** from the request — a minute of the
/// schedule's own clock, and not every frame — because a record the window
/// never wrote is a record the **next** start will not have either, and a
/// person who fixed the directory should find the attempt in it without
/// making a new request.
#[test]
fn a_record_that_could_not_be_written_is_written_when_the_disk_lets_it() {
    let bench = Bench::new();
    let blocked = bench.path().join("a-file");
    std::fs::write(&blocked, b"not a directory").expect("the file the record would live under");
    let record = blocked.join("update-check");
    let door = QuickDoor::new(Ok(CheckOutcome {
        version: None,
        reason: "nothing newer".to_string(),
    }));
    let mut app = bench.armed(&daily(), door.starter(), record.clone());
    assert!(app.tick_update_schedule_at(T0));
    assert_eq!(door.count(), 1);

    // The person's own fix: the file goes away and the directory is there.
    std::fs::remove_file(&blocked).expect("the file goes");
    std::fs::create_dir(&blocked).expect("and the directory is made");

    // A tick **before** the retry is due changes nothing, and asks nobody.
    app.tick_update_schedule_at(T0 + 1);
    assert_eq!(door.count(), 1, "a tick that is not the retry asks nobody");

    // The retry is the schedule's own constant, and this tick is past it.
    app.tick_update_schedule_at(T0 + emuterra_ui::update_schedule::RECORD_RETRY_AFTER + 1);
    assert_eq!(
        emuterra_update::CheckLog::new(&record).last_check(),
        Some(T0),
        "the attempt the window made is in the record now"
    );
    assert_eq!(
        door.count(),
        1,
        "and writing the memory down is not a reason to ask the server again"
    );
}
