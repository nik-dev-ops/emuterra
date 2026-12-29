//! The **sync panel over the server**.
//!
//! ## What these tests prove
//!
//! * the **panel and `emt sync`** produce the **same plan** over the
//!   same server — one comparison for both;
//! * a comparison over the server **never blocks a frame**: the work happens
//!   on the worker's thread and the answer arrives later;
//! * ***Delete extras* is still unticked by default** over the server, and
//!   the removals are in the plan only when it is ticked;
//! * a **text diff** of a pair whose one side is on the server is **refused**
//!   above the bound — and not fatal.
//!
//! ## Where the server is
//!
//! The **in-process SFTP server** of `emuterra-sshfs`, served over a **real
//! `russh` server** with the SFTP subsystem: a real connection, a real
//! channel, a real protocol — **no host**, no `~/.ssh` and no network beyond
//! the loopback. The command line is driven over the **same** server, so the
//! two plans are two answers to one question.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_cli::cmd_sync::SyncArgs;
use emuterra_cli::cmd_transfer::{Progress, TransferProgress};
use emuterra_cli::Ctx;
use emuterra_core::host_key::{KnownHostsVerifier, NoDecider};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_session::Settings;
use emuterra_sshconf::ResolvedHost;
use emuterra_sshcore::test_support::{
    ed25519_key, spawn, write_fixture, ServerOptions, SubsystemHandler, SubsystemRequest,
    TestServerHandle,
};
use emuterra_sshcore::NoPassword;
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_transfer::compare::SyncPlan;
use emuterra_transfer::textdiff::DiffSettings;
use emuterra_ui::modal::{Modal, ModalRow};
use emuterra_ui::sftp_worker::{SyncEvent, SyncWorker};
use emuterra_ui::sync_dialog::{RemoteEnd, SyncPanel, DELETE_EXTRAS};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

/// The alias the fixture's configuration uses.
const ALIAS: &str = "fixture";

/// The directory the SFTP server serves.
const SERVED: &str = "srv";

/// How long a test waits for an answer — **bounded**, always.
const ANSWER: Duration = Duration::from_secs(30);

// ── the fixture ────────────────────────────────────────────────────────────

/// The handler that serves the **SFTP server** over the channel's stream.
fn sftp_handler(root: PathBuf, faults: Faults) -> SubsystemHandler {
    Arc::new(move |request: SubsystemRequest| {
        let root = root.clone();
        let faults = faults.clone();
        tokio::spawn(async move {
            let server = TestServer::new(root, faults);
            server.serve(request.stream).await;
        });
    })
}

/// Everything one test needs: the server, the files and the runtime.
struct Harness {
    /// The runtime the fixture's server runs on — it has to outlive the test.
    #[allow(dead_code, reason = "the runtime has to be kept alive with the server")]
    runtime: Runtime,
    /// The fixture's server.
    #[allow(dead_code, reason = "the server has to be kept alive with the runtime")]
    server: TestServerHandle,
    /// The directory the fixture's files live in.
    dir: PathBuf,
    /// The directory the SFTP server serves.
    root: PathBuf,
    /// The configuration that authenticates with the **key**.
    config: PathBuf,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Raises the fixture server and writes its files.
fn harness() -> Harness {
    harness_with(Faults::default())
}

/// The same, over a server with these faults.
fn harness_with(faults: Faults) -> Harness {
    let runtime = Runtime::new().expect("a runtime");
    let dir = std::env::temp_dir().join(format!(
        "emuterra-ui-sync-remote-6-21b-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory of the test");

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
    let files = write_fixture(&dir, port, "tester", &host, &client).expect("the fixture's files");
    let server = runtime.block_on(spawn(
        ServerOptions {
            host_key: host.clone(),
            authorized_keys: vec![client.public_key().clone()],
            subsystem: Some(sftp_handler(root.clone(), faults)),
            ..Default::default()
        },
        listener,
    ));

    Harness {
        runtime,
        server,
        dir,
        root,
        config: files.session_config,
    }
}

/// The host as the config resolves it.
fn resolve(config: &Path) -> ResolvedHost {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    emuterra_sshconf::resolve(&parsed, ALIAS)
}

/// The settings of the test: the schema's own defaults.
fn settings() -> Settings {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    settings
}

/// The algorithm the checksums are taken with — the settings' own.
fn algo() -> emuterra_transfer::verify::ChecksumAlgo {
    emuterra_transfer::verify::Verifier::from_settings(&Settings::default()).algo()
}

/// The **worker** — the panel's half, over a channel to the fixture.
///
/// The channel is opened on the **test's** thread here (the test may wait for
/// a server); the **handshake** and the work happen on the worker's thread,
/// which is the rule the product follows too.
fn worker(harness: &Harness) -> SyncWorker {
    let resolved = resolve(&harness.config);
    let settings = settings();
    let stream = emuterra_core::transfer::open_channel(
        &resolved,
        Box::new(NoPassword),
        Arc::new(KnownHostsVerifier::new(
            &resolved,
            true,
            Arc::new(NoDecider),
        )),
        &settings,
    )
    .expect("the SFTP channel opens");
    SyncWorker::start_over(stream, settings, algo())
}

/// The command line's context — the fixture's config and nothing else.
fn ctx(harness: &Harness) -> Ctx {
    let settings = harness.dir.join("settings.toml");
    std::fs::write(
        &settings,
        format!(
            "transfer.journal_path = \"{}\"\n",
            harness
                .dir
                .join("transfers.json")
                .to_string_lossy()
                .replace('\\', "/")
        ),
    )
    .expect("the settings");
    Ctx {
        json: false,
        ssh_config: Some(harness.config.clone()),
        settings_path: Some(settings),
        bookmarks_path: Some(harness.dir.join("bookmarks.toml")),
        vault_path: Some(harness.dir.join("vault.dat")),
        ..Default::default()
    }
}

/// The store the command is handed — never the OS keyring.
fn store() -> Arc<dyn SecretStore> {
    Arc::new(MemoryStore::new())
}

/// A sink that keeps nothing.
fn sink() -> Progress {
    Arc::new(Mutex::new(|_: TransferProgress| {}))
}

// ── the panel's own helpers ────────────────────────────────────────────────

/// The value of a choice row.
fn choice(panel: &Modal, key: &str) -> Option<bool> {
    panel.rows.iter().find_map(|row| match row {
        ModalRow::Choice {
            key: k, selected, ..
        } if k == key => Some(*selected),
        _ => None,
    })
}

/// The items of the panel's **plan** — the labels of its list.
fn plan_items(panel: &Modal) -> Vec<String> {
    panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::List { key, items, .. } if key == emuterra_ui::sync_dialog::PLAN => {
                Some(items.iter().map(|item| item.label.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// The **paths** of the copies in the plan the panel shows.
fn copy_paths(plan: &SyncPlan) -> Vec<String> {
    plan.copies
        .iter()
        .map(|copy| String::from_utf8_lossy(&copy.path).into_owned())
        .collect()
}

/// The **paths** of the removals in the plan.
fn removal_paths(plan: &SyncPlan) -> Vec<String> {
    plan.removals
        .iter()
        .map(|removal| String::from_utf8_lossy(&removal.path).into_owned())
        .collect()
}

/// Waits for the **plan** — and the wait is bounded.
fn wait_for_plan(worker: &mut SyncWorker) -> SyncPlan {
    let deadline = Instant::now() + ANSWER;
    while Instant::now() < deadline {
        for event in worker.drain() {
            match event {
                SyncEvent::Compared { plan } => return plan,
                SyncEvent::Failed { reason } => panic!("the comparison failed: {reason}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the comparison did not answer in time");
}

/// Waits for the **run** to finish — and the wait is bounded.
fn wait_for_run(worker: &mut SyncWorker) -> emuterra_core::sync::SyncReport {
    let deadline = Instant::now() + ANSWER;
    while Instant::now() < deadline {
        for event in worker.drain() {
            match event {
                SyncEvent::Ran { report } => return report,
                SyncEvent::Failed { reason } => panic!("the run failed: {reason}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the run did not finish in time");
}

/// Waits for the **failure** — and the wait is bounded.
fn wait_for_failure(worker: &mut SyncWorker) -> String {
    let deadline = Instant::now() + ANSWER;
    while Instant::now() < deadline {
        for event in worker.drain() {
            if let SyncEvent::Failed { reason } = event {
                return reason;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the worker did not answer in time");
}

/// A folder of this machine, inside the test's own directory.
fn local_folder(harness: &Harness, name: &str) -> PathBuf {
    let path = harness.dir.join(name);
    std::fs::create_dir_all(&path).expect("the folder");
    path
}

// ── the tests ──────────────────────────────────────────────────────────────

/// The panel and `emt sync` produce the same plan — over the server.
#[test]
fn the_remote_plan_is_the_plan_the_command_makes() {
    let harness = harness();
    let source = local_folder(&harness, "source");
    std::fs::write(source.join("new.txt"), b"new").expect("the file");
    // The server's folder holds a file of its own.
    std::fs::write(harness.root.join(SERVED).join("old.txt"), b"old").expect("the file");

    // **The panel**: the comparison, over the server, on the worker.
    let mut worker = worker(&harness);
    let mut panel = SyncPanel::with_remote(
        source.to_string_lossy().into_owned(),
        format!("/{SERVED}"),
        RemoteEnd::Destination,
        algo(),
        false,
    );
    assert!(
        panel.request_compare(&worker),
        "the comparison is asked of the worker"
    );
    let plan = wait_for_plan(&mut worker);
    panel.show_plan(plan.clone());
    let panel_copies = copy_paths(&plan);
    let panel_removals = removal_paths(&plan);

    // **The command line**: the same comparison, printed as a dry run.
    let args = SyncArgs {
        source: source.to_string_lossy().into_owned(),
        destination: format!("{ALIAS}:/{SERVED}"),
        delete: false,
        dry_run: true,
        checksum: false,
        stdin: false,
    };
    let out = emuterra_cli::cmd_sync::sync_output(&ctx(&harness), &args, store(), sink());
    let cli_copies: Vec<String> = out
        .stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix('+'))
        .map(|line| line.trim().to_string())
        .collect();
    let cli_removals: Vec<String> = out
        .stdout
        .lines()
        .filter_map(|line| line.trim().strip_prefix('-'))
        .map(|line| line.trim().to_string())
        .collect();

    assert!(
        !panel_copies.is_empty(),
        "the plan names the file it would copy: {panel_copies:?}"
    );
    assert_eq!(
        panel_copies, cli_copies,
        "the panel and the command line must produce the same plan"
    );
    assert_eq!(
        panel_removals, cli_removals,
        "and the same removals — none of them, until they are asked for"
    );
}

/// A comparison over the server never blocks a frame.
#[test]
fn a_remote_comparison_never_blocks_a_frame() {
    // The server delays every listing by two seconds: the comparison has to
    // wait for the tree, and the window must not.
    let harness = harness_with(Faults {
        delay_readdir: Some(Duration::from_secs(2)),
        ..Faults::default()
    });
    let source = local_folder(&harness, "source");
    std::fs::write(source.join("new.txt"), b"new").expect("the file");

    let mut worker = worker(&harness);
    let panel = SyncPanel::with_remote(
        source.to_string_lossy().into_owned(),
        format!("/{SERVED}"),
        RemoteEnd::Destination,
        algo(),
        false,
    );

    // **The ask** returns at once — the window goes on drawing.
    let started = Instant::now();
    assert!(
        panel.request_compare(&worker),
        "the comparison is asked of the worker"
    );
    let asked = started.elapsed();
    assert!(
        asked < Duration::from_secs(1),
        "the ask must not wait for the server: it took {asked:?}"
    );

    // And the answer has **not** arrived: the work is on the worker's thread.
    assert!(
        worker.drain().is_empty(),
        "the comparison must not be done before the server answered"
    );

    // The answer arrives **later** — and it is the plan.
    let plan = wait_for_plan(&mut worker);
    assert!(
        copy_paths(&plan).iter().any(|path| path == "new.txt"),
        "the plan names the file: {plan:?}"
    );
}

/// *Delete extras* is unticked by default — over the server too.
#[test]
fn delete_extras_over_the_server_still_asks_and_is_unticked() {
    let harness = harness();
    let source = local_folder(&harness, "source");
    std::fs::write(source.join("new.txt"), b"new").expect("the file");
    // The server holds a file of its own — the **extra** one.
    std::fs::write(harness.root.join(SERVED).join("old.txt"), b"old").expect("the file");

    let mut worker = worker(&harness);
    let mut panel = SyncPanel::with_remote(
        source.to_string_lossy().into_owned(),
        format!("/{SERVED}"),
        RemoteEnd::Destination,
        algo(),
        false,
    );

    // **Unticked**, and the plan has no removal in it.
    assert!(
        !panel.delete_extras(),
        "the removals are asked for every time — and not by default"
    );
    assert_eq!(
        choice(panel.modal(), DELETE_EXTRAS),
        Some(false),
        "the panel's own row is unticked"
    );
    panel.request_compare(&worker);
    let plan = wait_for_plan(&mut worker);
    panel.show_plan(plan.clone());
    assert!(
        removal_paths(&plan).is_empty(),
        "the plan has no removal in it: {plan:?}"
    );
    assert!(
        !plan_items(panel.modal())
            .iter()
            .any(|item| item.starts_with('-')),
        "the panel shows no removal: {:?}",
        plan_items(panel.modal())
    );

    // The **run** copies the file and leaves the extra one alone.
    panel
        .request_run(&worker)
        .expect("the run is asked of the worker");
    let report = wait_for_run(&mut worker);
    assert!(report.all_done(), "the run finished: {report:?}");
    assert!(
        harness.root.join(SERVED).join("old.txt").exists(),
        "the extra file is still there — the removals were not asked for"
    );
    assert!(
        harness.root.join(SERVED).join("new.txt").exists(),
        "the file was copied to the server"
    );

    // **Ticked**: the plan says what will be removed.
    panel.set_delete_extras(true).expect("the tick");
    assert!(panel.delete_extras());
    panel.request_compare(&worker);
    let plan = wait_for_plan(&mut worker);
    assert!(
        removal_paths(&plan).iter().any(|path| path == "old.txt"),
        "the plan names the file that will be removed: {plan:?}"
    );
}

/// A text diff above the bound is refused — and not fatal.
#[test]
fn a_remote_text_diff_above_the_bound_is_refused_not_fatal() {
    let harness = harness();
    let source = local_folder(&harness, "source");
    // A file of four kibibytes — above the bound the test gives — and the
    // server's file of the same name is **bigger**, so the pair is in the plan.
    std::fs::write(source.join("big.txt"), vec![b'a'; 4096]).expect("the file");
    std::fs::write(harness.root.join(SERVED).join("big.txt"), vec![b'b'; 8192]).expect("the file");

    let mut worker = worker(&harness);
    let mut panel = SyncPanel::with_remote(
        source.to_string_lossy().into_owned(),
        format!("/{SERVED}"),
        RemoteEnd::Destination,
        algo(),
        false,
    );
    panel.request_compare(&worker);
    let plan = wait_for_plan(&mut worker);
    panel.show_plan(plan);

    // The pair is the first row of the plan.
    let settings = DiffSettings {
        max_text_bytes: 1024,
    };
    assert_eq!(
        panel.request_text(&worker, 0, settings),
        Some(true),
        "the pair is asked of the worker"
    );

    // The refusal is a **sentence**, and the process lives.
    let reason = wait_for_failure(&mut worker);
    assert!(
        reason.contains("too large to compare as text"),
        "the refusal says what is wrong: {reason}"
    );

    // And the worker is still there: a second question is answered.
    panel.request_compare(&worker);
    let plan = wait_for_plan(&mut worker);
    assert!(
        copy_paths(&plan).iter().any(|path| path == "big.txt"),
        "the worker is still answering: {plan:?}"
    );
}

/// The sync runs on the host whose folder is in the panel, not on the one the
/// first sync was opened on.
#[test]
fn a_sync_runs_on_the_host_in_the_panel() {
    use crate::two_hosts::{a_window, files_row, wait_until, Host};
    use emuterra_ui::sync_dialog::{CANCEL, COMPARE, DESTINATION, RUN, SOURCE};

    let temp = tempfile::tempdir().expect("temp");
    let source = temp.path().join("source");
    std::fs::create_dir_all(&source).expect("source");
    std::fs::write(source.join("new.txt"), b"new\n").expect("a file to sync");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let beta = Host::serve("beta", &["a.conf"]);
    let mut app = a_window(Settings::default(), &temp.path().join("cache"));
    let values = vec![
        (SOURCE.to_string(), source.to_string_lossy().into_owned()),
        (DESTINATION.to_string(), ".".to_string()),
    ];

    alpha.connect(&mut app);
    files_row(&mut app, "alpha", "a.conf");
    app.files_sync();
    app.sync_button(CANCEL, &values);

    beta.connect(&mut app);
    files_row(&mut app, "beta", "a.conf");
    app.files_sync();
    assert!(
        app.modal_lines().iter().any(|line| line.contains("beta")),
        "the panel names the host: {:?}",
        app.modal_lines()
    );
    app.sync_button(COMPARE, &values);
    wait_until(&mut app, "the plan did not arrive", |app| {
        app.note().contains('1')
    });
    app.sync_button(RUN, &values);
    wait_until(&mut app, "the file did not arrive", |_| {
        beta.file("new.txt").exists() || alpha.file("new.txt").exists()
    });
    assert!(!alpha.file("new.txt").exists(), "alpha was written");
}

/// A session that is gone when *Compare* is pressed is said, and no other host
/// takes its place.
#[test]
fn a_sync_whose_session_is_gone_says_so() {
    use crate::two_hosts::{a_window, files_row, Host};
    use emuterra_ui::sync_dialog::{COMPARE, DESTINATION, SOURCE};

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let mut app = a_window(Settings::default(), &temp.path().join("cache"));
    alpha.connect(&mut app);
    let pane = app.active_pane_index().expect("the session's pane");
    files_row(&mut app, "alpha", "a.conf");
    app.files_sync();
    app.close_pane(pane);
    app.sync_button(
        COMPARE,
        &[
            (
                SOURCE.to_string(),
                temp.path().to_string_lossy().into_owned(),
            ),
            (DESTINATION.to_string(), ".".to_string()),
        ],
    );
    assert!(app.note().contains("gone"), "{:?}", app.note());
}
