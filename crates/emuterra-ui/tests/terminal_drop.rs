//! The **drop of a file on a terminal pane**.
//!
//! ## What is proved here
//!
//! * a drop on a pane of an SSH session is an **upload** to the directory the
//!   program reported (`OSC 7`) — and the bytes are really there;
//! * a drop writes **no byte** to the shell: a recording transport holds zero
//!   bytes;
//! * a pane that does not say where it is **asks** for the folder;
//! * a **local** pane ignores the drop **with a sentence**;
//! * a **hostile name** — `a&calc.exe`, `../../x`, a name with spaces and
//!   quotes — is never more than one path component and never a command.
//!
//! ## What is **not** touched
//!
//! No host and no network: the upload runs against the **in-process SFTP
//! server** of `emuterra-sshfs` over an in-memory channel, and the window's
//! own rules are read through the window's own door.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::cwd::Cwd;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::drop_upload::{DropPlan, DropRegion, Dropped};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// A transport that keeps every byte the window writes to the program.
///
/// The **remote** flag is what makes the pane an SSH pane: the pane asks the
/// **transport** whether the bytes come from another machine, and a pane that
/// answered for itself could be wrong.
struct Recorder {
    /// Every byte the window wrote to the program.
    written: Arc<Mutex<Vec<u8>>>,
    /// The bytes the program sent — none, in this file.
    incoming: Arc<Mutex<Vec<u8>>>,
    /// Whether the bytes come from another machine.
    remote: bool,
}

impl Recorder {
    fn new(remote: bool) -> (Recorder, Arc<Mutex<Vec<u8>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        (
            Recorder {
                written: Arc::clone(&written),
                incoming: Arc::new(Mutex::new(Vec::new())),
                remote,
            },
            written,
        )
    }
}

impl Transport for Recorder {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut incoming = self.incoming.lock().expect("the recorder's lock");
        if incoming.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let count = incoming.len().min(buf.len());
        buf[..count].copy_from_slice(&incoming[..count]);
        incoming.drain(..count);
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        self.remote
    }
}

/// The window, over a recording transport.
///
/// `cwd` is the directory the program reported — `None` when it has not said
/// where it is.
///
/// **`terminal.drop_action = upload`.**
fn an_app(remote: bool, cwd: Option<&str>) -> (TerminalApp, Arc<Mutex<Vec<u8>>>) {
    let mut settings = Settings::default();
    settings
        .set("terminal.drop_action", "upload")
        .expect("the upload mode is an allowed value");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let (recorder, written) = Recorder::new(remote);
    let session = Session::from_transport(Box::new(recorder), 80, 24);
    let mut app = TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_settings(&settings);
    if let Some(path) = cwd {
        app.active_session_mut()
            .expect("the pane's session")
            .terminal_mut()
            .set_cwd(Some(Cwd {
                host: String::new(),
                path: path.to_string(),
            }));
    }
    (app, written)
}

/// A file on this machine, for the tests to drop.
///
/// The file's **own name** is the one the test names: the name of a dropped
/// file is what lands on the server, and a test that dropped
/// `emuterra-drop-1234-report.txt` would be testing a different name than it
/// says.
fn a_file(name: &str, bytes: &[u8]) -> PathBuf {
    let directory = kept_temp_dir("emuterra-drop-");
    let path = directory.join(name);
    std::fs::write(&path, bytes).expect("the file is written");
    path
}

/// The drop **uploads** to the working directory — and the bytes are there.
///
/// The window's **rules** say where the file goes, and the **worker** — the
/// thread that moves the bytes — puts it there: the in-process SFTP server of
/// `emuterra-sshfs` serves a directory of this machine over an in-memory
/// channel, so the whole path is proved with **no host and no network**.
#[test]
fn a_drop_uploads_to_the_working_directory() {
    use emuterra_sshfs::test_server::{Faults, TestServer};

    // The **server's** directory: the "remote" machine is a folder of this
    // machine, and the working directory is a folder in it.
    let root = tempfile::TempDir::new().expect("a temporary directory");
    let working = root.path().join("srv/log");
    std::fs::create_dir_all(&working).expect("the working directory is made");

    let (client_side, server_side) = tokio::io::duplex(256 * 1024);
    let server = TestServer::new(root.path(), Faults::default());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime for the server");
    runtime.spawn(server.serve(server_side));

    // The **plan** of the drop — the window's own rules, with the directory
    // the program reported.
    let local = a_file("report.txt", b"the bytes of the report\n");
    let plan = emuterra_ui::drop_upload::plan_drop(true, Some("/srv/log"), &local, Dropped::File);
    let remote = match plan {
        DropPlan::Upload { remote, .. } => remote,
        other => panic!("the drop is an upload: {other:?}"),
    };
    assert_eq!(remote, "/srv/log/report.txt");

    // The **worker** — the product's own thread, over the server's channel.
    let settings = isolated_journal_settings();
    let mut worker = emuterra_ui::drop_worker::DropWorker::start_over(
        client_side,
        settings.clone(),
        "web-1".to_string(),
        "web-1".to_string(),
    );
    let size = std::fs::metadata(&local).expect("the file is there").len();
    worker.send(emuterra_ui::drop_worker::DropUpload {
        local: local.clone(),
        remote: remote.clone(),
        name: "report.txt".to_string(),
        size,
        mtime: emuterra_core::transfer::mtime_of(&local),
    });

    // The **answer**: the file is on the server.
    let mut finished = false;
    for _ in 0..600 {
        for event in worker.drain() {
            match event {
                emuterra_ui::drop_worker::DropEvent::Finished { .. } => finished = true,
                emuterra_ui::drop_worker::DropEvent::Failed { reason } => {
                    panic!("the upload failed: {reason}")
                }
                _ => {}
            }
        }
        if finished {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(finished, "the upload finished");

    let landed = working.join("report.txt");
    assert_eq!(
        std::fs::read(&landed).expect("the file is on the server"),
        b"the bytes of the report\n".to_vec(),
        "the bytes are on the server"
    );
    let _ = std::fs::remove_file(&local);
}

/// A lane that **could not be opened** is said out loud — a note, not
/// silence — and the upload still goes through on the lane that opened.
///
/// The drag-drop worker used to `break` silently when `add_lane` refused a
/// channel, while the command line's transfer front end says "the lane could
/// not be opened". A upload that quietly loses its parallelism gives the
/// person no explanation; the note is the same sentence the other front end
/// uses.
#[test]
fn a_lane_that_could_not_be_opened_is_a_note() {
    use emuterra_sshfs::test_server::{Faults, TestServer};

    let root = tempfile::TempDir::new().expect("a temporary directory");
    let working = root.path().join("srv/log");
    std::fs::create_dir_all(&working).expect("the working directory is made");

    // The **first** lane: a real in-process SFTP server.
    let (client_side, server_side) = tokio::io::duplex(256 * 1024);
    let server = TestServer::new(root.path(), Faults::default());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("a runtime for the server");
    runtime.spawn(server.serve(server_side));

    // The **second** lane: a channel with no server on the other end — the
    // handshake fails and the lane is refused.
    let (broken_client, broken_server) = tokio::io::duplex(1024);
    drop(broken_server);

    let local = a_file("noted.txt", b"the bytes of the note\n");
    let settings = isolated_journal_settings();
    let mut worker = emuterra_ui::drop_worker::DropWorker::start_over_lanes(
        vec![client_side, broken_client],
        settings.clone(),
        "web-1".to_string(),
        "web-1".to_string(),
    );
    let size = std::fs::metadata(&local).expect("the file is there").len();
    worker.send(emuterra_ui::drop_worker::DropUpload {
        local: local.clone(),
        remote: "/srv/log/noted.txt".to_string(),
        name: "noted.txt".to_string(),
        size,
        mtime: emuterra_core::transfer::mtime_of(&local),
    });

    let mut noted = false;
    let mut finished = false;
    for _ in 0..600 {
        for event in worker.drain() {
            match event {
                emuterra_ui::drop_worker::DropEvent::Note { text } => {
                    assert!(
                        text.contains("the lane could not be opened"),
                        "the note names the lane: {text}"
                    );
                    noted = true;
                }
                emuterra_ui::drop_worker::DropEvent::Finished { .. } => finished = true,
                emuterra_ui::drop_worker::DropEvent::Failed { reason } => {
                    panic!("the upload failed: {reason}")
                }
                _ => {}
            }
        }
        if finished {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(noted, "the lane that could not be opened was said out loud");
    assert!(finished, "the upload finished on the lane that opened");
    assert_eq!(
        std::fs::read(working.join("noted.txt")).expect("the file is on the server"),
        b"the bytes of the note\n".to_vec(),
        "the bytes are on the server"
    );
    let _ = std::fs::remove_file(&local);
}

/// A drop writes **no byte** to the shell.
///
/// The pane is an SSH pane and the program has said where it is, so the drop
/// is an upload — and the **shell** is never told about it. A control
/// sequence in the pty would be **input** to the program behind it.
#[test]
fn a_drop_sends_nothing_to_the_shell() {
    let (mut app, written) = an_app(true, Some("/srv/log"));
    let local = a_file("nothing.txt", b"bytes\n");
    app.on_dropped_file(local.clone());
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "not one byte reached the shell"
    );
    let _ = std::fs::remove_file(&local);
}

/// A pane that does not say where it is **asks** for the folder.
#[test]
fn without_osc7_the_folder_is_asked() {
    let (mut app, _written) = an_app(true, None);
    let local = a_file("asked.txt", b"bytes\n");
    app.on_dropped_file(local.clone());
    assert!(
        app.drop_prompt_is_open(),
        "the folder is asked for: {}",
        app.note
    );
    let _ = std::fs::remove_file(&local);
}

/// The question offers the **session's own directory**, never the root.
///
/// The panel used to hold a literal `"/"`: a person who dropped a file on a
/// pane that had not said where it is, and pressed *OK* without reading the
/// field, sent it to the **root of the server** instead of to the directory
/// they were working in. The rule now is the shell's reported directory when
/// there is one, and the session's **home** (`.`) when there is not — the
/// SFTP protocol's own word for it, which `sftp-server` does resolve and does
/// **not** resolve for `~`.
#[test]
fn the_folder_question_offers_the_sessions_own_directory() {
    // With an `OSC 7` directory the question is not asked at all — and the
    // default the rules would offer is that directory.
    assert_eq!(
        emuterra_ui::drop_upload::folder_default(Some("/srv/log")),
        "/srv/log",
        "the directory the program reported is the one offered"
    );
    // Without one, the home — and **never** the root.
    assert_eq!(
        emuterra_ui::drop_upload::folder_default(None),
        ".",
        "a pane that has not said where it is is offered its session's home"
    );
    assert_ne!(
        emuterra_ui::drop_upload::folder_default(None),
        "/",
        "the root is not an answer to \"where are you\""
    );

    // The panel itself, through the window's own door: the field a person sees
    // before typing, which is the value *OK* submits.
    let (mut app, _written) = an_app(true, None);
    let local = a_file("offered.txt", b"bytes\n");
    app.on_dropped_file(local.clone());
    assert!(app.drop_prompt_is_open(), "the folder is asked for");
    assert_eq!(
        app.drop_prompt_default().as_deref(),
        Some("."),
        "the field offers the session's home, not the root"
    );
    let _ = std::fs::remove_file(&local);
}

/// A folder answered as the **home** is written into the home, not refused.
///
/// `safe_directory` demands an absolute path — the rule that keeps a server's
/// name from walking a drop out of a directory. The home marker is the one
/// answer the question itself offers, so `plan_into` accepts it and nothing
/// else that is relative.
#[test]
fn the_home_marker_is_a_destination_and_a_relative_name_is_not() {
    let question = emuterra_ui::drop_upload::FolderQuestion {
        local: PathBuf::from("/tmp/offered.txt"),
        name: "offered.txt".to_string(),
        is_folder: false,
    };
    let plan = emuterra_ui::drop_upload::plan_into(&question, ".");
    match plan {
        DropPlan::Upload { remote, .. } => assert_eq!(
            remote,
            "./offered.txt",
            "the path is the home marker joined with the name — and every SFTP \n               path is relative to the home it starts in"
        ),
        other => panic!("the home marker was not a destination: {other:?}"),
    }
    let escaped = emuterra_ui::drop_upload::plan_into(&question, "reports");
    assert!(
        matches!(escaped, DropPlan::Refused { .. }),
        "a relative name that is not the home marker is still refused"
    );
}

/// A **two-file** drop in the upload mode asks **once**, and the one question
/// carries **both** files.
///
/// This came from a real Explorer drag:
/// the desktop run queued `tëst two.txt` and its twin never arrived. The reason
/// was the question and not the transfer — `apply_drag` planned one file after
/// the other, each file with no `OSC 7` directory became a folder question, and
/// the window has **one** `drop_prompt` slot and one panel, so the second
/// question overwrote the first. The person dropped two files, the panel named
/// one of them, and nothing said the other was forgotten.
///
/// *One* drag has *one* destination, so the set is asked for **together**: the
/// row counts the files the answer carries, and the window holds every file of
/// the drag. That the one answer really plans the whole set is proved by
/// `drop_upload::tests::the_folder_answer_plans_the_whole_set`, and that both
/// files reach the queue and land whole by
/// `queue_worker::a_two_file_drop_uploads_both_files_whole`.
#[test]
fn a_two_file_drop_asks_once_for_the_whole_set() {
    let (mut app, _written) = an_app(true, None);
    let first = a_file("first one.txt", b"the first bytes\n");
    let second = a_file("tëst two.txt", b"the second bytes\n");
    // The drag names both on the way in, as Explorer's does, and then one
    // `DroppedFile` per file, as `winit` sends them.
    app.drag_hover(first.clone());
    app.drag_hover(second.clone());
    app.on_drag_dropped(first.clone(), DropRegion::Terminal);
    app.on_drag_dropped(second.clone(), DropRegion::Terminal);

    assert!(
        app.drop_prompt_is_open(),
        "the folder is asked for: {}",
        app.note()
    );
    // **One** question for the two files, and the window still holds both.
    assert_eq!(
        app.drop_prompt_count(),
        2,
        "the window forgot a file of the drag on the way to the question"
    );
    let asked = app
        .modal_rows()
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" / ");
    assert!(
        asked.contains('2') && asked.contains("dropped files"),
        "the question names the set the answer carries: {asked}"
    );
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

/// A **local** pane ignores the drop **with a sentence**.
#[test]
fn a_local_pane_ignores_the_drop_with_a_sentence() {
    let (mut app, _written) = an_app(false, Some("/srv/log"));
    let local = a_file("local.txt", b"bytes\n");
    app.on_dropped_file(local.clone());
    assert!(
        !app.note.is_empty() && !app.drop_prompt_is_open(),
        "the drop is ignored and the window says why: {}",
        app.note
    );
    let _ = std::fs::remove_file(&local);
}

/// The plan of a drop on a **remote** pane is the working directory and the
/// file's own name.
#[test]
fn the_plan_of_a_drop_is_the_working_directory() {
    let (app, _written) = an_app(true, Some("/srv/log"));
    let local = a_file("plan.txt", b"bytes\n");
    let plan = app.drop_plan(&local);
    match plan {
        DropPlan::Upload { remote, name, .. } => {
            assert_eq!(remote, "/srv/log/plan.txt");
            assert_eq!(name, "plan.txt");
        }
        other => panic!("the drop is an upload: {other:?}"),
    }
    let _ = std::fs::remove_file(&local);
}

/// A **hostile name** is never more than one path component and never a
/// command.
#[test]
fn a_hostile_name_is_one_component_and_not_a_command() {
    for name in ["a&calc.exe", "../../x", "a file \"with\" quotes.txt"] {
        let safe = emuterra_ui::drop_upload::safe_component(name).expect("the name is usable");
        assert!(
            !safe.contains('/') && !safe.contains('\\') && !safe.contains('&'),
            "the name is one component and carries no command: {safe}"
        );
        assert!(
            !safe.contains("..") || safe == ".._.._x",
            "the name does not walk out: {safe}"
        );
    }
}

/// A name that walks out of the directory is refused, and the directory the
/// program reported is checked as well.
#[test]
fn a_directory_that_walks_out_is_refused() {
    let (app, _written) = an_app(true, Some("/srv/../etc"));
    let local = a_file("walk.txt", b"bytes\n");
    let plan = app.drop_plan(&local);
    assert!(
        matches!(plan, DropPlan::Refused { .. }),
        "the directory is refused: {plan:?}"
    );
    let _ = std::fs::remove_file(&local);
}

/// The path of a drop is the **plan's** path — and the plan is the window's
/// own door, so a test and the window cannot disagree about it.
#[test]
fn the_path_of_a_drop_is_built_from_the_directory_and_the_name() {
    assert_eq!(
        emuterra_ui::drop_upload::remote_path("/srv/log", "a.txt"),
        "/srv/log/a.txt"
    );
    assert_eq!(
        emuterra_ui::drop_upload::remote_path("/", "a.txt"),
        "/a.txt"
    );
    let _ = Path::new("/");
}

/// The drop's row and a **planned** row are **two** rows.
///
/// The engine names its tasks with a counter that starts at **one**, and a
/// planned row that carried the same number would be one row with two
/// meanings — the plan would be overwritten by the transfer that happens to
/// carry the same number.
#[test]
fn the_drops_row_and_a_planned_row_are_two_rows() {
    use emuterra_ui::transfer_queue::{FilesTab, PlannedTransfer, QueueRow, QueueState};

    let mut tab = FilesTab::from_settings(&emuterra_ui::transfer_queue::FilesSettings::default());
    tab.enqueue(vec![PlannedTransfer {
        source: "/home/you/report.txt".to_string(),
        destination: "/srv/report.txt".to_string(),
        is_folder: false,
        files: None,
    }]);
    // The engine's **first** task — the drop's upload.
    tab.queue.merge(vec![QueueRow {
        id: 1,
        name: "dropped.txt".to_string(),
        done: 0,
        total: 10,
        state: QueueState::Running,
        ascii: false,
        note: None,
        host: None,
        details: None,
    }]);
    assert_eq!(
        tab.queue.rows().len(),
        2,
        "the plan and the drop are two rows"
    );
}

/// The window puts the engine's row into the **queue of the Files tab**, and
/// the tab is built for it.
#[test]
fn the_drops_row_is_in_the_queue_of_the_files_tab() {
    use emuterra_ui::transfer_queue::{QueueRow, QueueState};

    let (mut app, _written) = an_app(true, Some("/srv/log"));
    app.files_queue_merge(vec![QueueRow {
        id: 1,
        name: "dropped.txt".to_string(),
        done: 4,
        total: 10,
        state: QueueState::Running,
        ascii: false,
        note: None,
        host: None,
        details: None,
    }]);
    let tab = app.files_tab().expect("the Files tab");
    assert_eq!(tab.queue.rows().len(), 1, "the row is in the queue");
    assert_eq!(tab.queue.rows()[0].name, "dropped.txt");
}

thread_local! {
    /// Temporary directories that live as long as the test's own thread and are
    /// removed when it ends (so a run leaves nothing in the temp dir).
    static TEMP_KEEP: std::cell::RefCell<Vec<tempfile::TempDir>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A temporary directory removed when the calling test's thread ends.
fn kept_temp_dir(prefix: &str) -> PathBuf {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("the temporary directory");
    let path = dir.path().to_path_buf();
    TEMP_KEEP.with(|k| k.borrow_mut().push(dir));
    path
}

/// Settings whose transfer journal is a file of the test's own.
///
/// The drop worker writes the journal, and `Settings::default()` names the
/// real profile's: a test run must never leave tasks in the person's
/// Transfers list.
fn isolated_journal_settings() -> Settings {
    let mut settings = Settings::default();
    let journal = kept_temp_dir("emuterra-drop-journal-").join("transfers.json");
    settings
        .set(
            "transfer.journal_path",
            journal.to_str().expect("a UTF-8 temp path"),
        )
        .expect("the journal path is a string setting");
    settings
}

/// An `OSC 7` directory that names the session's **own** host is this session's
/// directory: by its alias, its resolved host name or the short form of it. A
/// directory that names any other host is not.
#[test]
fn a_reported_host_is_accepted_when_it_is_the_sessions_own() {
    let (app, _written) = an_app(true, None);
    let mut app = app.with_host_facts(vec![emuterra_session::filter::HostFacts {
        alias: "hosts".to_string(),
        user: "deploy".to_string(),
        group: String::new(),
        port: "22".to_string(),
        hostname: "web-1.example.com".to_string(),
        tags: Vec::new(),
    }]);
    let local = a_file("own.txt", b"x");
    for (host, own) in [
        ("", true),
        ("hosts", true),
        ("web-1.example.com", true),
        ("WEB-1", true),
        ("other.example.com", false),
        ("web-10", false),
    ] {
        app.active_session_mut()
            .expect("the pane's session")
            .terminal_mut()
            .set_cwd(Some(Cwd {
                host: host.to_string(),
                path: "/srv/log".to_string(),
            }));
        assert_eq!(
            app.active_cwd().as_deref(),
            own.then_some("/srv/log"),
            "the panel, host {host:?}"
        );
        let plan = app.drop_plan(&local);
        assert_eq!(
            matches!(plan, DropPlan::Upload { .. }),
            own,
            "the drop, host {host:?}: {plan:?}"
        );
    }
}

/// Each dragged path is looked at once, however often the preview is asked
/// for while the drag stays.
#[test]
fn a_drag_reads_each_path_once() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let (mut app, _) = an_app(true, None);
    app.open_files_tab();
    for name in ["a", "b", "c"] {
        let path = dir.path().join(name);
        std::fs::write(&path, b"x").expect("a file");
        app.drag_hover(path);
    }
    for _ in 0..5 {
        let _ = app.drop_preview(DropRegion::FilesRemote(None));
    }
    app.refresh_drop_preview_at(None);
    assert_eq!(app.dragged_kinds_read(), 3);
}
