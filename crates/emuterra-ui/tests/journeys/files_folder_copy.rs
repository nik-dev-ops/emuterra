//! **Journey 4** — a person copies a **folder** and cancels **part** of it.
//!
//! ## What the day looks like
//!
//! 1. the window connects to the fixture and the **Files** page is open;
//! 2. the person picks the folder and presses `F5` — the copy starts;
//! 3. the queue shows the **per-file** rows: the bytes, the speed, the
//!    remaining time and the file's place in the folder ("2 of 3");
//! 4. the person **cancels one file**;
//! 5. the **other** files finish, and the destination holds them **whole**;
//! 6. the person presses **Cancel all**, and **nothing is left running**.
//!
//! ## What is measured
//!
//! The bytes are read off the **served tree**, the rows are read off the
//! window's own **queue**, and the details ("N of M", the speed, the ETA) are
//! read off the rows the window draws.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::TerminalApp;
use emuterra_ui::session::Session;
use emuterra_ui::transfer_queue::QueueState;
use tokio::net::TcpListener;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The folder the server serves.
const SERVED: &str = "out";

/// The folder the person copies.
const FOLDER: &str = "project";

/// The files in it.
const FILES: [&str; 3] = ["one.bin", "two.bin", "three.bin"];

/// The size of each file — big enough that the copy is measured.
const SIZE: usize = 8 * 1024 * 1024;

/// How long the window may take to reach an awaited state.
const BOUND: Duration = Duration::from_secs(60);

/// How long one poll waits.
const POLL: Duration = Duration::from_millis(5);

// ---------------------------------------------------------------------------
// The fixture
// ---------------------------------------------------------------------------

/// The **SSH fixture**: a real server on the loopback that speaks SFTP.
struct Fixture {
    runtime: Option<tokio::runtime::Runtime>,
    server: Option<TestServerHandle>,
    dir: PathBuf,
    root: PathBuf,
    config: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Fixture {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let dir = std::env::temp_dir().join(format!(
            "emuterra-ui-journey-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the test's directory");
        let root = dir.join("served");
        std::fs::create_dir_all(root.join(SERVED)).expect("the served directory");
        let listener = runtime.block_on(async {
            TcpListener::bind(("127.0.0.1", 0))
                .await
                .expect("a listener on the loopback")
        });
        let port = listener.local_addr().expect("the address").port();
        let host = ed25519_key();
        let client = ed25519_key();
        let files = write_fixture(&dir, port, "tester", &host, &client)
            .expect("the fixture's files are written");
        let server = runtime.block_on(spawn(
            ServerOptions {
                host_key: host.clone(),
                authorized_keys: vec![client.public_key().clone()],
                subsystem: Some(sftp_handler(root.clone())),
                ..Default::default()
            },
            listener,
        ));
        Fixture {
            runtime: Some(runtime),
            server: Some(server),
            dir,
            root,
            config: files.session_config,
        }
    }

    /// The bytes the server holds for the copied folder.
    fn served_file(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.root.join(SERVED).join(FOLDER).join(name);
        std::fs::read(path).ok()
    }

    /// The names the server holds for the copied folder.
    fn served_names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.root.join(SERVED).join(FOLDER))
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.server.take());
        drop(self.runtime.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(root: PathBuf) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        tokio::spawn(async move {
            let server = emuterra_sshfs::test_server::TestServer::new(root, Default::default());
            server.serve(request.stream).await;
        });
    })
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// The settings of the window under test.
fn window_settings(fixture: &Fixture) -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    let journal = fixture.dir.join("transfers.json");
    // The hosts here are typed, not saved; the offer to save them is not what
    // this journey is about.
    settings
        .set("ssh.offer_save_typed", "false")
        .expect("the key is in the schema");
    settings
        .set("transfer.journal_path", &journal.to_string_lossy())
        .expect("the journal's path is a setting");
    settings
        .set("sftp.confirm_transfer", "false")
        .expect("the confirmation is a setting");
    settings
        .set("sftp.copy_mode", "overwrite")
        .expect("the copy mode is a setting");
    settings
        .set("transfer.request_kb", "4")
        .expect("the request size is a setting");
    settings
        .set("transfer.pipeline_depth", "1")
        .expect("the pipeline depth is a setting");
    settings
        .set("transfer.verify", "length")
        .expect("the level is a setting");
    settings
}

/// The window, over the fixture — the product's own connector.
fn a_window(config: &Path, settings: &emuterra_session::Settings) -> TerminalApp {
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::with_session(
        "emuterra",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(settings).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(settings),
    )
    .with_settings(settings);
    let config = config.to_path_buf();
    let passwords = emuterra_ui::connect::PasswordSetup {
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        policy: emuterra_core::password::PasswordPolicy::Always,
        cache: Arc::new(emuterra_core::password::SessionCache::new(
            Duration::from_secs(900),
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

/// A key, with the modifiers the test names and no others.
fn key(code: KeyCode, ctrl: bool, shift: bool) -> Key {
    Key {
        code,
        ctrl,
        shift,
        alt: false,
    }
}

/// Types `text` into the quick-connect row and presses *Enter*.
fn start_a_connect(app: &mut TerminalApp) {
    app.focus_search_box();
    for character in ALIAS.chars() {
        assert!(
            app.filter_press(Key {
                code: KeyCode::Char(character),
                ctrl: false,
                shift: false,
                alt: false,
            }),
            "a character went to the row"
        );
    }
    assert!(
        app.filter_press(Key {
            code: KeyCode::Enter,
            ctrl: false,
            shift: false,
            alt: false,
        }),
        "Enter connects"
    );
}

/// Ticks until `ready` says yes — and the wait is **bounded**.
fn wait_until(app: &mut TerminalApp, what: &str, ready: impl Fn(&TerminalApp) -> bool) {
    let deadline = Instant::now() + BOUND;
    loop {
        app.tick();
        app.collect_opened();
        app.collect_queue_events();
        if ready(app) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{what} within {BOUND:?}; the note is {:?}",
            app.note()
        );
        std::thread::sleep(POLL);
    }
}

/// The place of the queue's **chosen** row, when the row is there.
fn chosen_row_index(app: &TerminalApp) -> Option<usize> {
    let tab = app.files_tab()?;
    let id = tab.chosen?;
    tab.queue.rows().iter().position(|row| row.id == id)
}

/// Walks the page's keyboard to the queue's buttons and presses that button.
///
/// The queue's buttons act on the **chosen** row, and the keyboard is how a
/// person chooses one: `Tab` walks the page's regions, and the queue's region
/// chooses its first row.
fn press_queue_button(app: &mut TerminalApp, wanted: &str) {
    use emuterra_ui::transfer_queue::FilesRegion;
    // The queue's own region: `Tab` walks the page's regions.
    for _ in 0..8 {
        if app.files_tab().expect("the tab").region == FilesRegion::Queue {
            break;
        }
        app.press(key(KeyCode::Tab, false, false));
    }
    assert_eq!(
        app.files_tab().expect("the tab").region,
        FilesRegion::Queue,
        "the keyboard did not reach the queue's region"
    );
    assert!(
        chosen_row_index(app).is_some(),
        "the queue's row is not chosen: the queue's region chooses it"
    );
    // One more `Tab` is the buttons' own region.
    app.press(key(KeyCode::Tab, false, false));
    assert_eq!(
        app.files_tab().expect("the tab").region,
        FilesRegion::QueueButtons,
        "the keyboard did not reach the queue's buttons"
    );
    for _ in 0..emuterra_ui::chrome::FILES_QUEUE_BUTTONS.len() {
        let index = app.files_tab().expect("the tab").button;
        if emuterra_ui::chrome::FILES_QUEUE_BUTTONS[index] == wanted {
            break;
        }
        app.press(key(KeyCode::Right, false, false));
    }
    let index = app.files_tab().expect("the tab").button;
    assert_eq!(
        emuterra_ui::chrome::FILES_QUEUE_BUTTONS[index],
        wanted,
        "the keyboard did not reach the `{wanted}` button"
    );
    app.press(key(KeyCode::Enter, false, false));
}

// ---------------------------------------------------------------------------
// The journey
// ---------------------------------------------------------------------------

/// The whole day, in one test: **a folder copied, and part of it cancelled**.
#[test]
fn a_person_copies_a_folder_and_cancels_part_of_it() {
    let fixture = Fixture::new("folder");
    let settings = window_settings(&fixture);
    let mut app = a_window(&fixture.config, &settings);

    // The folder the person copies: three files of their own.
    let source = fixture.dir.join("source");
    let project = source.join(FOLDER);
    std::fs::create_dir_all(&project).expect("the folder");
    for (index, name) in FILES.iter().enumerate() {
        std::fs::write(project.join(name), vec![index as u8 + 1; SIZE]).expect("the file");
    }

    let mut step = 0;

    // -- 1. the window connects ----------------------------------------------
    step += 1;
    println!("STEP {step}: the window connects to the fixture");
    let tabs_before = app.tab_titles().len();
    start_a_connect(&mut app);
    wait_until(&mut app, "the session did not open", |app| {
        app.tab_titles().len() > tabs_before
    });

    // -- 2. the Files page is open -------------------------------------------
    step += 1;
    println!("STEP {step}: the Files page is open, and the local folder is listed");
    app.open_files_tab();
    {
        let entries =
            emuterra_ui::transfer_queue::local_listing(&source).expect("the local listing");
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = source.clone();
        tab.local.set_entries(entries);
        tab.remote_path = format!("/{SERVED}");
    }

    // -- 3. the person picks the folder and presses F5 -----------------------
    step += 1;
    println!("STEP {step}: the person picks the folder and presses F5");
    app.press(key(KeyCode::Char('a'), true, false));
    assert_eq!(
        app.files_tab().expect("the tab").local.selection_len(),
        1,
        "the folder is selected"
    );
    app.press(key(KeyCode::F(5), false, false));

    // -- 4. the queue shows the per-file rows --------------------------------
    step += 1;
    println!("STEP {step}: the queue shows one row per file, with its place in the folder");
    wait_until(&mut app, "the folder's rows never came", |app| {
        app.files_tab()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .filter(|row| row.details.is_some())
                    .count()
                    == FILES.len()
            })
            .unwrap_or(false)
    });
    let rows = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .filter(|row| row.details.is_some())
        .cloned()
        .collect::<Vec<_>>();
    let mut places: Vec<(usize, usize)> = rows
        .iter()
        .map(|row| {
            let details = row.details.clone().expect("the file's details");
            (
                details.file_number.expect("the file's place"),
                details.file_count.expect("the folder's size"),
            )
        })
        .collect();
    places.sort_unstable();
    assert_eq!(
        places,
        vec![(1, 3), (2, 3), (3, 3)],
        "every file says where it is in the folder: {places:?}"
    );

    // -- 5. the bytes, the speed and the remaining time ----------------------
    step += 1;
    println!("STEP {step}: the row shows the bytes, the speed and the remaining time");
    wait_until(&mut app, "the row never measured the transfer", |app| {
        app.files_tab()
            .map(|tab| {
                tab.queue.rows().iter().any(|row| {
                    row.details.as_ref().is_some_and(|details| {
                        details.speed_bps > 0 && details.eta_seconds.is_some()
                    })
                })
            })
            .unwrap_or(false)
    });
    let measured = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .find_map(|row| {
            row.details.as_ref().and_then(|details| {
                if details.speed_bps > 0 && details.eta_seconds.is_some() {
                    Some((row.name.clone(), details.speed_bps, details.eta_seconds))
                } else {
                    None
                }
            })
        })
        .expect("a measured row");
    println!(
        "       {} moves at {} B/s with {} s to go",
        measured.0,
        measured.1,
        measured.2.unwrap()
    );

    // -- 6. the person cancels ONE file --------------------------------------
    step += 1;
    println!("STEP {step}: the person cancels one file of the folder");
    let cancelled = app
        .files_tab()
        .expect("the tab")
        .queue
        .rows()
        .iter()
        .find(|row| row.details.is_some())
        .cloned()
        .expect("the first file's row");
    press_queue_button(&mut app, emuterra_ui::transfer_queue::CANCEL);
    wait_until(&mut app, "the cancelled file was not cancelled", |app| {
        app.files_tab()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .any(|row| row.name == cancelled.name && row.state == QueueState::Cancelled)
            })
            .unwrap_or(false)
    });
    assert!(
        app.files_tab()
            .expect("the tab")
            .queue
            .rows()
            .iter()
            .all(|row| row.name != cancelled.name || row.state == QueueState::Cancelled),
        "only that file was cancelled"
    );

    // -- 7. the other files finish, and they are whole -----------------------
    step += 1;
    println!("STEP {step}: the other files finish, and they are whole");
    wait_until(&mut app, "the other files never finished", |app| {
        app.files_tab()
            .map(|tab| {
                tab.queue
                    .rows()
                    .iter()
                    .filter(|row| row.name != cancelled.name)
                    .all(|row| row.state.is_finished())
            })
            .unwrap_or(false)
    });
    for (index, name) in FILES.iter().enumerate() {
        let served = fixture.served_file(name);
        if name == &cancelled.name {
            assert!(
                served.is_none(),
                "the cancelled file is not on the server: {served:?}"
            );
            continue;
        }
        let served = served.unwrap_or_else(|| panic!("{name} did not land"));
        assert_eq!(served.len(), SIZE, "{name} is the wrong size on the server");
        assert!(
            served.iter().all(|byte| *byte == index as u8 + 1),
            "{name} does not hold the bytes that were copied"
        );
    }

    // -- 8. Cancel all, and nothing is left running --------------------------
    step += 1;
    println!("STEP {step}: Cancel all, and nothing is left running");
    press_queue_button(&mut app, emuterra_ui::transfer_queue::CANCEL_ALL);
    let served = fixture.served_names();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fixture.served_names(),
        served,
        "nothing moved after Cancel all: a transfer is still running"
    );
    assert!(
        app.files_tab()
            .expect("the tab")
            .queue
            .rows()
            .iter()
            .all(|row| row.state.is_finished()),
        "and every row is finished: {:?}",
        app.files_tab()
            .expect("the tab")
            .queue
            .rows()
            .iter()
            .map(|row| (row.name.clone(), row.state.label()))
            .collect::<Vec<_>>()
    );

    println!("JOURNEY 4: {step} steps, and the folder landed with one file cancelled");
}
