//! **A real dialog window**: the window is
//! created, its CPU surface presents a frame of the panel, and the window's
//! close asks the owner instead of closing itself.
//!
//! ## Where it runs, and why not on the person's screen
//!
//! * Windows: in a **child process on a private desktop**
//!   (`ci/win-private-desktop-launch.ps1`, the harness the other window tests
//!   use; the script fails with exit 73 if any window of the process tree
//!   shows on the person's own desktop). The child is this test binary
//!   started with `--ignored --exact dialog_window::the_dialog_probe_child`.
//! * Linux: in-process on a private `Xvfb` (`tests/support/private_display.rs`).
//!
//! The probe is the dialog window and a bare winit loop, with a plain window
//! standing for the terminal window: on Windows the probe also reads the
//! dialog's owner (`GW_OWNER`), that the owner is disabled while the dialog is
//! open, and that it is enabled again once the dialog is dropped.

#[cfg(windows)]
use std::path::PathBuf;
use std::time::{Duration, Instant};

use emuterra_ui::dialog_link::{DialogInput, DialogView};
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalPurpose, ModalRow};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

fn a_view() -> DialogView {
    let modal = Modal::new(
        "Delete host lab-1",
        vec![
            ModalRow::Text("Delete lab-1 (192.0.2.7)?".into()),
            ModalRow::Input {
                key: "note".into(),
                label: "Reason".into(),
                field: Field::with_text(""),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("no", "Keep"),
                    ModalButton::new("yes", "Delete"),
                ],
                selected: 0,
            },
        ],
    )
    .with_purpose(ModalPurpose::Prompt(3));
    DialogView {
        kind: modal.kind(),
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    }
}

/// The owner window's faces: built once, as it builds them once.
fn owner_faces() -> emuterra_termgpu::Faces {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::Faces::single(
        emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
    )
}

fn an_env() -> DialogEnv {
    an_env_from(&owner_faces())
}

/// An environment the way the owner makes one: the faces go through the same
/// `shared_faces` the owner's `dialog_env` uses.
fn an_env_from(faces: &emuterra_termgpu::Faces) -> DialogEnv {
    DialogEnv {
        settings: emuterra_session::Settings::default(),
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_ui::dialog_window::shared_faces(faces),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

/// The bare loop: open the dialog, wait for its first presented frame, ask it
/// to close, check what it says, leave.
struct Probe {
    dialog: DialogWindow,
    owner: Option<std::sync::Arc<winit::window::Window>>,
    id: Option<WindowId>,
    started: Instant,
    report: Option<String>,
}

impl Probe {
    /// Windows: the dialog's `GW_OWNER` is the owner and the owner is disabled.
    #[cfg(windows)]
    fn owner_facts(&self) -> String {
        let owner = self
            .owner
            .as_ref()
            .and_then(|w| emuterra_ui::window::hwnd_of(w));
        let dialog = self.dialog.window().and_then(emuterra_ui::window::hwnd_of);
        let (Some(owner), Some(dialog)) = (owner, dialog) else {
            return "dialog_owned_by_owner=false owner_disabled_while_open=false".into();
        };
        // SAFETY: both handles belong to windows this thread created and that
        // are alive here; the two calls only read window state.
        #[allow(unsafe_code)]
        let (gw_owner, style) = unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetWindow, GetWindowLongPtrW, GWL_STYLE, GW_OWNER,
            };
            (
                GetWindow(dialog as _, GW_OWNER) as isize,
                GetWindowLongPtrW(owner as _, GWL_STYLE),
            )
        };
        let disabled = style & 0x0800_0000 != 0; // WS_DISABLED
        format!(
            "dialog_owned_by_owner={} owner_disabled_while_open={disabled}",
            gw_owner == owner
        )
    }

    #[cfg(not(windows))]
    fn owner_facts(&self) -> String {
        "dialog_owned_by_owner=true owner_disabled_while_open=true".into()
    }

    /// Windows: the dialog opened without a sizing frame, and gets one with its
    /// maximise button when a table arrives in the open window.
    #[cfg(windows)]
    fn gets_a_sizing_frame_with_a_table(&mut self) -> bool {
        // WS_THICKFRAME and WS_MAXIMIZEBOX.
        const SIZING: isize = 0x0004_0000 | 0x0001_0000;
        let sizing = |dialog: &DialogWindow| {
            let hwnd = dialog
                .window()
                .and_then(emuterra_ui::window::hwnd_of)
                .expect("the dialog's handle");
            // SAFETY: the dialog window is alive on this thread; the call only
            // reads its style.
            #[allow(unsafe_code)]
            let style = unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    hwnd as _,
                    windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE,
                )
            };
            style & SIZING
        };
        let before = sizing(&self.dialog);
        let mut view = a_view();
        view.modal
            .rows
            .insert(0, emuterra_ui::modal::ModalRow::ColumnHeader("Type".into()));
        self.dialog.update(view);
        before == 0 && sizing(&self.dialog) == SIZING
    }

    #[cfg(not(windows))]
    fn gets_a_sizing_frame_with_a_table(&mut self) -> bool {
        true
    }

    /// Drop the dialog (the router does on `Close`) and ask the owner.
    #[cfg(windows)]
    fn owner_enabled_after_close(&mut self) -> bool {
        let owner = self
            .owner
            .as_ref()
            .and_then(|w| emuterra_ui::window::hwnd_of(w));
        drop(std::mem::replace(
            &mut self.dialog,
            DialogWindow::new(a_view(), None, None),
        ));
        let Some(owner) = owner else {
            return false;
        };
        // SAFETY: the owner window is alive on this thread; the call only reads.
        #[allow(unsafe_code)]
        let style = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                owner as _,
                windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE,
            )
        };
        style & 0x0800_0000 == 0
    }

    #[cfg(not(windows))]
    fn owner_enabled_after_close(&mut self) -> bool {
        true
    }
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let owner = std::sync::Arc::new(
            event_loop
                .create_window(winit::window::Window::default_attributes().with_title("owner"))
                .expect("the stand-in owner window"),
        );
        self.dialog = DialogWindow::new(
            a_view(),
            Some(owner.id()),
            Some(DialogEnv {
                owner_window: Some(owner.clone()),
                ..an_env()
            }),
        );
        self.owner = Some(owner);
        self.id = self.dialog.open_window(event_loop);
        if self.id.is_none() {
            self.report = Some("FAIL the dialog window was not created".to_string());
            event_loop.exit();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if Some(id) == self.id {
            self.dialog.on_event(event);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.dialog.frames_painted() >= 1 {
            // The window's own close asks its owner; the window stays.
            self.dialog.on_event(WindowEvent::CloseRequested);
            let inputs = self.dialog.take_inputs();
            // The open told the owner the band it must lay the panel out in.
            let size_told = inputs.iter().any(|i| {
                matches!(i, DialogInput::Resize { width, height, .. }
                    if (*width, *height) == self.dialog.size())
            });
            let asked = size_told && inputs.last() == Some(&DialogInput::CloseRequested);
            let owned = self.owner_facts();
            let window = self.dialog.window().expect("the OS window");
            let inner = window.inner_size();
            let title = window.title();
            let frame = self.dialog.render().expect("paints");
            let drawn = frame.rgba.chunks(4).any(|p| p != &frame.rgba[..4]);
            let frames = self.dialog.frames_painted();
            let size = self.dialog.size();
            let sizing = self.gets_a_sizing_frame_with_a_table();
            // The dialog is dropped: the owner must be enabled again.
            let reopened = self.owner_enabled_after_close();
            self.report = Some(format!(
                "{} frames={} title={} inner={}x{} model={}x{} drawn={} close_asked_owner={} {owned} sizing_frame_with_a_table={sizing} owner_enabled_after_close={reopened}",
                if asked
                    && drawn
                    && (inner.width, inner.height) == size
                    && owned.contains("dialog_owned_by_owner=true owner_disabled_while_open=true")
                    && sizing
                    && reopened
                {
                    "OK"
                } else {
                    "FAIL"
                },
                frames,
                title,
                inner.width,
                inner.height,
                size.0,
                size.1,
                drawn,
                asked,
            ));
            event_loop.exit();
        } else if self.started.elapsed() > Duration::from_secs(20) {
            self.report = Some("FAIL no frame was presented in 20 seconds".to_string());
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(50),
            ));
        }
    }
}

/// Run the probe loop on this thread and answer its report.
fn run_probe() -> String {
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::Auto)
            .expect("an event loop");
    let mut probe = Probe {
        dialog: DialogWindow::new(a_view(), None, Some(an_env())),
        owner: None,
        id: None,
        started: Instant::now(),
        report: None,
    };
    event_loop.run_app(&mut probe).expect("the loop runs");
    probe.report.unwrap_or_else(|| "FAIL no report".to_string())
}

#[cfg(windows)]
#[test]
fn a_dialog_window_opens_paints_and_closes() {
    use std::process::Command;

    let run = tempfile::tempdir().expect("a private directory");
    let out: PathBuf = run.path().join("probe.txt");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ci/win-private-desktop-launch.ps1");
    let arguments = serde_json::json!([
        "--ignored",
        "--exact",
        "dialog_window::the_dialog_probe_child",
        "--nocapture"
    ])
    .to_string();
    let environment = serde_json::json!({ "EMUTERRA_DIALOG_PROBE_OUT": out }).to_string();
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-Executable")
        .arg(std::env::current_exe().expect("this test binary"))
        .arg("-ArgumentsJson")
        .arg(arguments)
        .arg("-EnvironmentJson")
        .arg(environment)
        .output()
        .expect("the private-desktop launcher runs");
    let stdout = String::from_utf8_lossy(&result.stdout);
    let stderr = String::from_utf8_lossy(&result.stderr);

    let said = std::fs::read_to_string(&out).unwrap_or_default();

    // Exit 73 would mean a window of the child showed on the person's desktop.
    assert!(
        result.status.success(),
        "the launcher failed (73 = a window reached the visible desktop); the probe said {said:?}:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains("APPLICATION_EXIT_CODE=0"), "{stdout}");
    assert!(
        stdout.contains("DEFAULT_DESKTOP_TEST_WINDOWS=False"),
        "{stdout}"
    );
    assert!(stdout.contains("PRIVATE_DESKTOP_CLOSED=True"), "{stdout}");
    let report = std::fs::read_to_string(&out).expect("the probe wrote its report");
    println!("{report}");
    assert!(report.starts_with("OK "), "{report}");
    assert!(report.contains("title=Delete host lab-1"), "{report}");
    assert!(report.contains("dialog_owned_by_owner=true"), "{report}");
    assert!(
        report.contains("owner_disabled_while_open=true"),
        "{report}"
    );
    assert!(
        report.contains("owner_enabled_after_close=true"),
        "{report}"
    );
}

/// The child of [`a_dialog_window_opens_paints_and_closes`]: runs the probe
/// loop on the private desktop and writes what it saw.
#[cfg(windows)]
#[test]
#[ignore = "run only as the child of the private-desktop test"]
fn the_dialog_probe_child() {
    let Some(out) = std::env::var_os("EMUTERRA_DIALOG_PROBE_OUT") else {
        return;
    };
    let report = run_probe();
    std::fs::write(out, &report).expect("the report is written");
    assert!(report.starts_with("OK "), "{report}");
}

#[cfg(not(windows))]
#[path = "support/private_display.rs"]
mod private_display;

#[cfg(not(windows))]
#[test]
fn a_dialog_window_opens_paints_and_closes() {
    let _display = private_display::PrivateDisplay::start().expect("a private Xvfb");
    let report = run_probe();
    assert!(report.starts_with("OK "), "{report}");
}

// ---- how long a dialog takes to open, and what it holds --------------------
//
// `cargo test --release -p emuterra-ui --test serial -- --ignored --nocapture
// dialog_window_open_measurement` (Windows; the dialog runs in a child on a
// private desktop, like the test above). The clock starts when the open is
// requested (the dialog is built and its OS window created) and stops at the
// first frame the dialog has presented. 20 runs after one warm-up open; the
// private bytes are `PrivateUsage` with one dialog open against the same
// process with none, from the same runs.

#[cfg(windows)]
fn private_bytes() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: the pseudo-handle of this process is valid for the query; the
    // counters struct is zeroed with `cb` set to the size of the struct the
    // call is told about (the `_EX` struct begins with the plain one).
    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let ok = GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        );
        assert!(ok != 0, "GetProcessMemoryInfo");
        counters.PrivateUsage as u64
    }
}

#[cfg(windows)]
struct Measure {
    /// The owner's faces, built once: the owner holds them for its whole life.
    owner_faces: emuterra_termgpu::Faces,
    owner: Option<std::sync::Arc<winit::window::Window>>,
    dialog: Option<DialogWindow>,
    id: Option<WindowId>,
    started: Instant,
    /// Run 0 is the warm-up and is not counted.
    run: usize,
    runs: usize,
    open_ms: Vec<f64>,
    bytes_without: Vec<u64>,
    bytes_with: Vec<u64>,
    last_without: u64,
    /// Private bytes at the four points of one open: before, after the
    /// environment is built, after the dialog is built, after the OS window.
    phases: Vec<[u64; 4]>,
    this_phases: [u64; 4],
    done: bool,
}

#[cfg(windows)]
impl Measure {
    fn open_one(&mut self, event_loop: &ActiveEventLoop) {
        self.last_without = private_bytes();
        self.this_phases[0] = self.last_without;
        self.started = Instant::now();
        let owner = self.owner.clone();
        let env = DialogEnv {
            owner_window: owner.clone(),
            ..an_env_from(&self.owner_faces)
        };
        self.this_phases[1] = private_bytes();
        let mut dialog = DialogWindow::new(a_view(), owner.as_ref().map(|w| w.id()), Some(env));
        self.this_phases[2] = private_bytes();
        self.id = dialog.open_window(event_loop);
        self.this_phases[3] = private_bytes();
        self.dialog = Some(dialog);
    }
}

#[cfg(windows)]
impl ApplicationHandler for Measure {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.owner = Some(std::sync::Arc::new(
            event_loop
                .create_window(winit::window::Window::default_attributes().with_title("owner"))
                .expect("the stand-in owner window"),
        ));
        self.open_one(event_loop);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if Some(id) == self.id {
            if let Some(dialog) = self.dialog.as_mut() {
                dialog.on_event(event);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let presented = self
            .dialog
            .as_ref()
            .is_some_and(|d| d.frames_painted() >= 1);
        if presented {
            let took = self.started.elapsed().as_secs_f64() * 1000.0;
            let with = private_bytes();
            if self.run > 0 {
                self.open_ms.push(took);
                self.bytes_without.push(self.last_without);
                self.bytes_with.push(with);
                self.phases.push(self.this_phases);
            }
            // Close: the dialog is dropped (the router does it on `Close`).
            self.dialog = None;
            self.run += 1;
            if self.run > self.runs {
                self.done = true;
                event_loop.exit();
                return;
            }
            self.open_one(event_loop);
        } else if self.started.elapsed() > Duration::from_secs(20) {
            event_loop.exit();
            return;
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(2),
        ));
    }
}

#[cfg(windows)]
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

/// The child: 20 measured opens (after one warm-up), the report as JSON.
#[cfg(windows)]
#[test]
#[ignore = "run only as the child of dialog_window_open_measurement"]
fn the_dialog_measure_child() {
    let Some(out) = std::env::var_os("EMUTERRA_DIALOG_MEASURE_OUT") else {
        return;
    };
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::Auto)
            .expect("an event loop");
    let mut measure = Measure {
        owner_faces: owner_faces(),
        owner: None,
        dialog: None,
        id: None,
        started: Instant::now(),
        run: 0,
        runs: std::env::var("EMUTERRA_DIALOG_MEASURE_RUNS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(50),
        open_ms: Vec::new(),
        bytes_without: Vec::new(),
        bytes_with: Vec::new(),
        last_without: 0,
        phases: Vec::new(),
        this_phases: [0; 4],
        done: false,
    };
    event_loop.run_app(&mut measure).expect("the loop runs");
    assert!(measure.done, "the 20 runs did not finish in time");
    let mut sorted = measure.open_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).expect("no NaN"));
    let mut deltas: Vec<i64> = measure
        .bytes_with
        .iter()
        .zip(&measure.bytes_without)
        .map(|(with, without)| *with as i64 - *without as i64)
        .collect();
    deltas.sort_unstable();
    // Steady state: the heap needs about ten opens to settle, so the figure that
    // is reported is the median of the runs after them.
    let steady: Vec<i64> = {
        let mut v: Vec<i64> = measure
            .bytes_with
            .iter()
            .zip(&measure.bytes_without)
            .skip(10)
            .map(|(with, without)| *with as i64 - *without as i64)
            .collect();
        v.sort_unstable();
        v
    };
    // Flatness: the level with a dialog open, first half of the steady runs
    // against the second half. A leak per open would make the second higher.
    let level = |range: std::ops::Range<usize>| -> u64 {
        let mut v: Vec<u64> = measure.phases[range].iter().map(|p| p[3]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    };
    let half = 10 + (measure.phases.len() - 10) / 2;
    let (first_half, second_half) = (level(10..half), level(half..measure.phases.len()));
    let report = serde_json::json!({
        "private_bytes_per_dialog_steady_median": steady[steady.len() / 2],
        "open_level_first_half": first_half,
        "open_level_second_half": second_half,
        "runs": measure.open_ms.len(),
        "open_ms_median": percentile(&sorted, 0.5),
        "open_ms_p95": percentile(&sorted, 0.95),
        "open_ms_min": sorted[0],
        "open_ms_max": sorted[sorted.len() - 1],
        "open_ms_all": measure.open_ms,
        "private_bytes_per_dialog_median": deltas[deltas.len() / 2],
        "private_bytes_per_dialog_all": deltas,
        "private_bytes_before_each_open": measure.bytes_without,
        "private_bytes_phases_env_dialog_window_frame": measure.phases,
    });
    std::fs::write(out, report.to_string()).expect("the report is written");
}

/// The launcher: the child on a private desktop, the numbers on stdout, and the
/// bound (120 ms, median and p95) as the assertion.
#[cfg(windows)]
#[test]
#[ignore = "a measurement: run in release, see the comment above"]
fn dialog_window_open_measurement() {
    use std::process::Command;

    let run = tempfile::tempdir().expect("a private directory");
    let out: PathBuf = run.path().join("measure.json");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../ci/win-private-desktop-launch.ps1");
    let arguments = serde_json::json!([
        "--ignored",
        "--exact",
        "dialog_window::the_dialog_measure_child",
        "--nocapture"
    ])
    .to_string();
    let environment = serde_json::json!({
        "EMUTERRA_DIALOG_MEASURE_OUT": out,
        "EMUTERRA_DIALOG_MEASURE_RUNS": std::env::var("EMUTERRA_DIALOG_MEASURE_RUNS").ok(),
    })
    .to_string();
    let result = Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-Executable")
        .arg(std::env::current_exe().expect("this test binary"))
        .arg("-ArgumentsJson")
        .arg(arguments)
        .arg("-EnvironmentJson")
        .arg(environment)
        .output()
        .expect("the private-desktop launcher runs");
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success() && stdout.contains("APPLICATION_EXIT_CODE=0"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        stdout.contains("DEFAULT_DESKTOP_TEST_WINDOWS=False"),
        "{stdout}"
    );
    let report = std::fs::read_to_string(&out).expect("the report");
    println!("DIALOG_OPEN_REPORT {report}");
    let value: serde_json::Value = serde_json::from_str(&report).expect("JSON");
    assert!(
        value["open_ms_median"].as_f64().expect("median") < 120.0,
        "{report}"
    );
    assert!(
        value["open_ms_p95"].as_f64().expect("p95") < 120.0,
        "{report}"
    );
}
