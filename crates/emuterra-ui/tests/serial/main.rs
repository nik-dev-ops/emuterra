// Wall-clock-sensitive UI tests; ci/test.sh runs this target with one test thread. A
// module belongs here only when a **timing bound** or a **real desktop** makes it
// depend on the machine being quiet; everything else lives in `window_parallel`
// (eight threads), which was split out of this group:
//
// * `pump_budget`, `queue_bounded`, `queue_worker`, `queue_worker_scp` pace a
//   transfer or a pump against the wall clock;
// * `dialog_list_rows_live` writes the process-wide dialog list height;
// * the three tests below drive a private Windows desktop through
//   `ci/win-virtual-input.ps1` / `ci/window-capture.ps1`, which have a
//   30-second "window did not appear" bound.
//
// **The window's IPC endpoint is not the reason any more.** Each of those three
// tests puts the processes it starts in an endpoint namespace of its own
// (`EMUTERRA_IPC_NAMESPACE`, `emuterra_ipc::Endpoint::resolve_in`), so none of them
// can see, or be seen by, another window or an `emuterra-cli` test on the machine.
//
// The modules that **swap the process-wide translator** are not here: they live
// in the `language` group, where every test holds the one language lock.
#[path = "../support/shell_ready.rs"]
mod shell_ready;

/// Held by whatever writes `ui.dialog_list_rows`, which is one process-wide
/// value (the dialog builders take no settings): the test that reads back what
/// it wrote, and every window built `with_settings`, which installs it.
static LIST_ROWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn list_rows_lock() -> std::sync::MutexGuard<'static, ()> {
    LIST_ROWS.lock().unwrap_or_else(|e| e.into_inner())
}

#[path = "../dialog_list_rows_live.rs"]
mod dialog_list_rows_live;

// A real dialog window: on a private desktop (Windows) or a private Xvfb (Linux).
#[path = "../dialog_window.rs"]
mod dialog_window;

#[path = "../pump_budget.rs"]
mod pump_budget;
// The queue worker's **bounded work**: the answers that wait, and the rows
// that are kept.
#[path = "../queue_bounded.rs"]
mod queue_bounded;
#[path = "../queue_worker.rs"]
mod queue_worker;
#[path = "../queue_worker_scp.rs"]
mod queue_worker_scp;

/// A namespace for the processes one test starts: unique per process and per
/// test, made of characters `EMUTERRA_IPC_NAMESPACE` keeps.
#[cfg(windows)]
fn endpoint_namespace(test: &str) -> String {
    format!("ser{}{}", std::process::id(), test)
}

#[cfg(windows)]
#[test]
fn virtual_input_captures_the_window_after_its_requested_resize() {
    use std::process::Command;

    let run = tempfile::tempdir().expect("a private capture directory");
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/win-virtual-input.ps1");
    let result = Command::new("powershell.exe")
        .env(emuterra_ipc::NAMESPACE_ENV, endpoint_namespace("resize"))
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-BinaryPath")
        .arg(env!("CARGO_BIN_EXE_emuterra-gui"))
        .arg("-RunDirectory")
        .arg(run.path())
        .args([
            "-CaptureWindow",
            "-ResizeWidth",
            "1200",
            "-ResizeHeight",
            "800",
            "-TimeoutSec",
            "30",
        ])
        .output()
        .expect("the private-desktop capture driver runs");
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success(),
        "capture driver failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("test_process_stopped=True"), "{stdout}");
    assert!(stdout.contains("private_desktop_closed=True"), "{stdout}");

    let image = std::fs::read(run.path().join("00-window-before.png"))
        .expect("the initial window frame was captured");
    assert!(
        image.starts_with(b"\x89PNG\r\n\x1a\n"),
        "the frame is a PNG"
    );
    let width = u32::from_be_bytes(image[16..20].try_into().expect("PNG width"));
    let height = u32::from_be_bytes(image[20..24].try_into().expect("PNG height"));
    assert_eq!((width, height), (1200, 800), "the captured viewport size");
}

#[cfg(windows)]
#[test]
fn a_capture_opens_its_own_window_while_another_window_runs() {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    // The **other window**: a process that holds the machine's endpoint and
    // answers like a window does. It runs in a child process — this same
    // test binary — because the server's accept loop never returns, and the
    // test that starts it has to be able to stop it.
    let namespace = endpoint_namespace("holder");
    let mut holder = Command::new(std::env::current_exe().expect("this test binary"))
        .args([
            "--ignored",
            "--exact",
            "the_other_window_of_the_capture_test",
            "--nocapture",
        ])
        .env("EMUTERRA_CAPTURE_HOLDER", "1")
        .env(emuterra_ipc::NAMESPACE_ENV, &namespace)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the other window starts");

    // The default endpoint of **this test's namespace**: the one a window without
    // a named `cli.ipc_path` answers on in that namespace, and the one the capture
    // below asks. The namespace is the test's own, so no other window sees it.
    let endpoint = emuterra_ipc::Endpoint::resolve_in(
        "",
        &emuterra_session::paths::Paths::resolve()
            .ipc_socket(&emuterra_session::Settings::default()),
        Some(&namespace),
    );
    // Wait for the other window to be up: it answers the question a starting
    // window asks.
    let until = Instant::now() + Duration::from_secs(30);
    while !emuterra_ui::ipc_server::a_window_answers(&endpoint, Duration::from_millis(500)) {
        assert!(
            Instant::now() < until,
            "the other window did not answer on the machine's endpoint"
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    let run = tempfile::tempdir().expect("a private capture directory");
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/win-virtual-input.ps1");
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-BinaryPath")
        .arg(env!("CARGO_BIN_EXE_emuterra-gui"))
        .arg("-RunDirectory")
        .arg(run.path())
        .args(["-CaptureWindow", "-TimeoutSec", "30"])
        .env(emuterra_ipc::NAMESPACE_ENV, &namespace)
        .output()
        .expect("the private-desktop capture driver runs");
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);

    // The other window is stopped whatever the capture did.
    let _ = holder.kill();
    let _ = holder.wait();

    assert!(
        result.status.success(),
        "the capture did not open its own window while another window was running:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("test_process_stopped=True"),
        "the capture's own process was stopped:\n{stdout}"
    );
}

/// The **other window** of [`a_capture_opens_its_own_window_while_another_window_runs`].
///
/// It is a **server** on the machine's default endpoint that answers every
/// request the way a window does — so a window that starts while it is up
/// finds a window running and joins it.
///
/// It runs in a **child process** (this same test binary, started with
/// `EMUTERRA_CAPTURE_HOLDER=1`) because the accept loop never returns: the
/// test that starts it has to be able to stop it.
#[test]
#[ignore = "run only as the child of the capture test"]
fn the_other_window_of_the_capture_test() {
    if std::env::var("EMUTERRA_CAPTURE_HOLDER").is_err() {
        return;
    }
    // The namespace comes from the environment the parent gave this process.
    let endpoint = emuterra_ipc::Endpoint::resolve(
        "",
        &emuterra_session::paths::Paths::resolve()
            .ipc_socket(&emuterra_session::Settings::default()),
    );
    let server =
        emuterra_ipc::Server::bind(&endpoint, 1 << 20, 64, std::time::Duration::from_secs(30))
            .expect("the other window's endpoint");
    server.accept_loop(|request| {
        emuterra_ipc::Answer::ok_value(request.id, serde_json::json!({ "windows": 1 }))
    });
}

#[cfg(windows)]
#[test]
fn the_capture_script_makes_both_sizes_from_portable_demo_data() {
    use std::process::Command;

    let run = tempfile::tempdir().expect("a private capture directory");
    // Another run's profile, in a temporary directory of this test's own: a
    // run must not depend on a folder name that another one uses.
    let temp = tempfile::tempdir().expect("a private temporary directory");
    std::fs::create_dir(temp.path().join("emuterra-window-capture")).expect("another run");
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/window-capture.ps1");
    let result = Command::new("powershell.exe")
        .env(emuterra_ipc::NAMESPACE_ENV, endpoint_namespace("design"))
        .env("TEMP", temp.path())
        .env("TMP", temp.path())
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-BinaryPath")
        .arg(env!("CARGO_BIN_EXE_emuterra-gui"))
        .arg("-RunDirectory")
        .arg(run.path())
        .output()
        .expect("the private native design capture fixture runs");
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success(),
        "design capture fixture failed:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("test_process_stopped=True"), "{stdout}");
    assert!(stdout.contains("private_desktop_closed=True"), "{stdout}");
    assert!(stdout.contains("fixture_bookmark=Demo node"), "{stdout}");

    for (name, expected) in [
        ("native-1200x800.png", (1200, 800)),
        ("native-1920x1080.png", (1920, 1080)),
    ] {
        let image = std::fs::read(run.path().join(name)).expect("a fixture screenshot");
        assert!(image.starts_with(b"\x89PNG\r\n\x1a\n"), "{name} is a PNG");
        let width = u32::from_be_bytes(image[16..20].try_into().expect("PNG width"));
        let height = u32::from_be_bytes(image[20..24].try_into().expect("PNG height"));
        assert_eq!((width, height), expected, "{name} viewport size");
    }
}
