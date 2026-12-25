use super::*;

/// What the command line asked for.
///
/// `Debug` because `Result::expect_err` demands it of the **success** type and every test
/// below reads the refusal out of an `Err`; it prints no secret and there is no secret in a
/// path the user typed.
#[derive(Debug)]
pub(super) struct Args {
    /// `-h` / `--help` was asked for: print [`USAGE`] on **stdout** and exit **0**.
    ///
    /// `parse_args` answered `Err(USAGE)` for it and `main` mapped **every** `Err` to
    /// `ExitCode::FAILURE`, so the one command line that prints the right text then
    /// reported failure — and on the wrong stream, because the usage was `eprintln!`ed.
    /// `tests/cli_exit_codes.rs` runs the real binary for both answers.
    pub(super) help: bool,
    /// `--version`: print the build — the version, the commit, the build date,
    /// the SSH stack and the settings schema — on **stdout** and exit **0**.
    ///
    /// The same success shape as `help`: a question the binary answers, not a
    /// window. `ci/stamp-check.sh` runs the **built binary** with it before a
    /// native capture launches it, because a shared `CARGO_TARGET_DIR` can hand
    /// this checkout a binary stamped with another tree's commit — and a
    /// picture of that window is not a picture of this tree.
    pub(super) version: bool,
    /// `~/.ssh/config` unless `--ssh-config` named another one.
    pub(super) ssh_config: Option<std::path::PathBuf>,
    /// The settings profile to apply after reading settings.toml.
    pub(super) profile: Option<String>,
    /// Which proof to run, and how many frames to draw for it.
    ///
    /// **One** proof and not two `Option`s, because two proofs in one loop is a state the
    /// caller has to remember is impossible: both count the same frames down and the first
    /// that reaches zero calls `process::exit`, so a second flag would be accepted and then
    /// silently never run. One field makes "two proofs" unrepresentable, and the refusal for
    /// a second `--verify`/`--zoom-verify` names the two flags that clashed.
    pub(super) proof: Option<(Proof, u32)>,
    /// `--metrics <PATH>`: the design's report, written when the loop ends.
    ///
    /// **A path and not a flag**, because `ci/measure.py --gui-binary` runs the window with
    /// `--metrics <file>` and reads the file: a mode that measured a window and then said
    /// nothing would leave the script with a number it cannot show anybody.
    pub(super) metrics: Option<std::path::PathBuf>,
    /// `--capture-dir <PATH>`: the directory the window reads **everything** of the
    /// person's from — its settings, its bookmarks, its data and its cache.
    ///
    /// **A capture flag and not a product one.** A screenshot of the window has to
    /// show the *product* and not the *person*: the sidebar is built from the
    /// bookmarks, so a capture taken against the real `bookmarks.toml` would put
    /// real host names into a picture, and `crates/emuterra-secrets/tests/
    /// no_real_hosts.rs` cannot read a PNG. The directory is named by the caller,
    /// the window reads its settings and its bookmarks from there, and nothing of
    /// the person's own is touched.
    pub(super) capture_dir: Option<std::path::PathBuf>,
    /// `--capture-hits <PATH>`: write the window's **hit map** to PATH, once per
    /// frame, for a driving script to read.
    ///
    /// The hit map is the window's **own** answer to "where is the `Sessions`
    /// label", and it is the answer the click handler uses — so a script that
    /// clicks where the map says the label is, clicks where the person would.
    /// The file is rewritten only when its contents change, because a frame that
    /// changes nothing does not need a new file.
    pub(super) capture_hits: Option<std::path::PathBuf>,
    /// `--capture-serial <NAME>`: open a **fake serial tab** before the first
    /// frame.
    ///
    /// **A capture flag and not a product one.** The Windows proof needs the
    /// picture of a serial tab and the capture must open **no device**: the
    /// port behind this tab is bytes in no buffer (a read says "nothing yet"),
    /// and the tab's status bar says the name the flag gave. The real device
    /// path is the window's own and is proved over a **pty** on Unix
    /// (`crates/emuterra-ui/tests/serial_session.rs`).
    pub(super) capture_serial: Option<String>,
    /// `--capture-readback <DIR>`: answer the **presented-capture handshake** in
    /// DIR from the window's own swapchain readback, and stay up.
    ///
    /// **A capture flag and not a product one.** The acceptance map's row **R-4**
    /// asks whether what is **on the screen** is what the window drew. So the window
    /// offers the half only it can supply (the pixels it presented, of the frame a
    /// driver names) and the driver supplies the other half from the desktop's own
    /// compositor. See [`emuterra_ui::capture`] for the three files of the exchange.
    pub(super) capture_readback: Option<std::path::PathBuf>,
    /// `--capture-dpi <DIR>`: the **display-scale capture** — the window is told
    /// that its monitor changed, so the layout can be proved at 96, 144 and
    /// 192 dpi on a machine with one display.
    ///
    /// **A capture flag and not a product one.** The directory holds the
    /// caller's `request` file (the DPI it wants) and receives the window's
    /// `applied` file (the DPI it drew at); see [`emuterra_ui::capture_dpi`].
    pub(super) capture_dpi: Option<std::path::PathBuf>,
    /// `--show-dialog <NAME>`: open a panel before the first frame.
    ///
    /// The panels a picture can show are the ones the window can open on its own
    /// (`show_dialog`'s arm), and the name is checked **here** — a name this build
    /// does not know is a refusal on stderr and a non-zero exit, not a window that
    /// quietly opened something else. `settings` opens the **page**: the panel it
    /// used to open is retired.
    pub(super) show_dialog: Option<String>,
    /// `--demo-state <NAME>`: put the window into a **state** a capture
    /// photographs.
    ///
    /// The states are the **capture's** vocabulary — a picture or a proof, not
    /// a product feature — and the list is the **window's own**
    /// ([`TerminalApp::demo_state_names`]), so the flag cannot accept a state
    /// the window refuses.
    pub(super) demo_state: Option<String>,
    /// `--quick-connect <TEXT>`: put the keyboard in the quick-connect row and
    /// type `TEXT` into it.
    ///
    /// The text goes through the window's **own** key path (`quick_press`), so the
    /// row holds exactly what a person typing it would hold.
    pub(super) quick_connect: Option<String>,
    /// `--quick-connect-submit`: press `Enter` in the quick-connect row.
    ///
    /// **A separate flag and not a part of `--quick-connect`**, because the two are
    /// different facts: a row with a name in it, and a connect that was asked
    /// for. A capture of the first is a picture of a row; a capture of the second
    /// is a picture of a program trying to reach a host.
    pub(super) quick_connect_submit: bool,
    /// `--settings-section <NAME>`: open the settings **page** on that category.
    ///
    /// A **capture** flag, for the same reason `--show-dialog` is one: the
    /// page's category is a state a person reaches with the page's own **tab
    /// strip**, and a picture of a category nobody can name would be a picture
    /// of a state that is not the product. The name is checked against the
    /// **ten-category table** (`sections::SECTIONS`), which refuses one it does
    /// not know.
    pub(super) settings_section: Option<String>,
    /// The **hosts** the command line names, as the positional arguments.
    ///
    /// `emuterra-gui web-1 db-1` opens a tab for each of them, and a **second**
    /// instance hands them over to the window that is already running instead
    /// of opening a window of its own.
    ///
    /// A positional argument and not a flag, because it is a **thing to open**
    /// and not a setting of the program — the same shape `ssh` has.
    pub(super) hosts: Vec<String>,
    /// `--dump-layout`: print the layout file and exit.
    ///
    /// The **proof** of the layout: the window writes the file after every
    /// change, so a script can start the window, cut it, wait for the debounce,
    /// kill it and read the file back. It prints the file **as the window's own
    /// reader sees it**, so a print and a file are one thing.
    pub(super) dump_layout: bool,
    /// `--scrollback-proof <LINES>`: fill the scrollback with `LINES` lines and
    /// report what they cost.
    ///
    /// The lines go through the window's own terminal, so what is measured is
    /// the history the product really keeps.
    ///
    /// It **raises the scrollback limit** to the number asked for, because the
    /// limit in the settings is a person's choice and a measurement may not be
    /// one: with the default 50 000 the proof could not hold a million lines.
    pub(super) scrollback_proof: Option<usize>,
}

impl Args {
    /// Whether this window was asked for a **capture**.
    ///
    /// A capture is a private, scripted window: a picture, a hit map, a
    /// readback or a fake serial tab. It is not the person's window, and it
    /// must not take part in the machine's single-instance protocol — see
    /// the rule in [`run_window`].
    pub(super) fn is_capture(&self) -> bool {
        // A capture that draws its **own window** (the hit map, the readback,
        // a serial capture) never hands over. `--capture-dir` alone only says
        // where pictures go; a run with just that still hands its command line
        // to the window that is running (`ipc_server` tests rely on it).
        self.capture_hits.is_some()
            || self.capture_serial.is_some()
            || self.capture_readback.is_some()
    }
}

/// Which of the two proofs `--verify` and `--zoom-verify` select.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Proof {
    /// Draw, read the surface back, print the ink and exit.
    Verify,
    /// Open a panel, read the surface back with the dim, with the dim lifted
    /// and without the panel, and print what changed in the sidebar's band and
    /// in the panel's own.
    PanelVerify,
    /// Zoom the terminal once, read the surface back at both sizes, print the ink, the grid
    /// and whether the chrome moved, and exit.
    ///
    /// This is the only zoom proof that can be run on **Windows**: a posted `WM_MOUSEWHEEL`
    /// carries no keyboard state, so `Ctrl`+wheel cannot be synthesised from WSL — but a zoom
    /// applied from inside the process goes through the same `zoom_by` the gesture does, and
    /// the pixels it leaves behind are the same pixels.
    ZoomVerify,
}

// developer's own: command line output
pub(super) const USAGE: &str = "\
emuterra-gui — an SSH terminal

USAGE:
    emuterra-gui [OPTIONS]
    emuterra-gui [OPTIONS] HOST...

OPTIONS:
    --ssh-config <PATH>   Read this ssh config instead of ~/.ssh/config.
    --profile NAME        Use the [profiles.NAME] table from settings.toml.
                          EMUTERRA_PROFILE does the same; this option wins.
    --version             Print the version and build information, then exit.
    -h, --help            Print this help, then exit.

DIAGNOSTIC AND CAPTURE OPTIONS:
    --metrics <PATH>      Write a performance report to PATH, then exit.
    --metrics-live <PATH> Keep the window open and keep the report in PATH current.
    --verify [FRAMES]     Draw FRAMES frames, check the rendered output, then exit.
    --zoom-verify [FRAMES]
                          Zoom once, check the rendered output, then exit.
    --panel-verify [FRAMES]
                          Open a panel, check the rendered output, then exit.
    --frames N            Number of frames for the checks above.
    --scrollback-proof N  Fill the scrollback with N lines and report the cost.
    --dump-layout         Print the saved layout, then exit.
    --capture-dir PATH    Use settings and data from PATH instead of your own.
    --capture-hits PATH   Write the positions of menus and controls to PATH.
    --capture-serial NAME
                          Open a serial tab on a simulated port.
    --capture-readback DIR
                          Save drawn frames on request through DIR.
    --capture-dpi DIR     Apply display scale changes requested through DIR.
    --show-dialog NAME    Open a dialog before the first frame.
    --settings-section NAME
                          Open the Settings page on a category.
    --quick-connect TEXT  Type TEXT into the quick-connect row.
    --quick-connect-submit
                          Press Enter in the quick-connect row.

With no options the window opens on a local shell, with the hosts from the ssh
config in the sidebar. Double-click a host to connect.

A host named on the command line (`emuterra-gui web-1 db-1`) opens a tab for
each. If a window is already running, `general.single_instance` decides: `reuse`
hands the hosts to it, `spawn` opens another window and `error` exits with code 9.

The command line tool is `emuterra`; run `emt --help` for its commands.
";

/// Parse the command line.
///
/// A fault is a **line on stderr and a non-zero exit**, never a silent default: an
/// application that ignores `--ssh-config` and connects somewhere else is worse
/// than one that refuses to start.
pub(super) fn parse_args(argv: impl Iterator<Item = String>) -> Result<Args, String> {
    parse_args_with_profile(
        argv,
        std::env::var("EMUTERRA_PROFILE")
            .ok()
            .filter(|name| !name.is_empty()),
    )
}

// developer's own: command line output
pub(super) fn parse_args_with_profile(
    argv: impl Iterator<Item = String>,
    environment_profile: Option<String>,
) -> Result<Args, String> {
    let mut ssh_config = None;
    let mut proof: Option<Proof> = None;
    let mut frames: Option<u32> = None;
    let mut metrics = None;
    // `--metrics-live`: the report without the implied proof (the window stays up).
    let mut metrics_live = false;
    let mut scrollback_proof = None;
    let mut capture_dir = None;
    let mut capture_hits = None;
    let mut capture_serial = None;
    let mut capture_readback = None;
    let mut capture_dpi = None;
    let mut show_dialog = None;
    let mut demo_state = None;
    let mut quick_connect = None;
    let mut quick_connect_submit = false;
    let mut settings_section = None;
    let mut hosts: Vec<String> = Vec::new();
    let mut dump_layout = false;
    let mut profile = environment_profile;
    let mut it = argv.peekable();
    while let Some(a) = it.next() {
        match a.as_str() {
            // `-h` / `--help` is a **success**, so it is an `Args` and not an `Err`:
            // the text goes to stdout and the process exits 0. It short-circuits the
            // rest of the line, so `emuterra-gui --help --nope` still prints the usage
            // rather than refusing a flag the person cannot see the meaning of.
            "-h" | "--help" => {
                return Ok(Args {
                    help: true,
                    version: false,
                    ssh_config: None,
                    profile: None,
                    proof: None,
                    metrics: None,
                    scrollback_proof: None,
                    capture_dir: None,
                    capture_hits: None,
                    capture_serial: None,
                    capture_readback: None,
                    capture_dpi: None,
                    show_dialog: None,
                    demo_state: None,
                    quick_connect: None,
                    quick_connect_submit: false,
                    settings_section: None,
                    hosts: Vec::new(),
                    dump_layout: false,
                });
            }
            // `--version` is the other **success** short-circuit: the line goes
            // to stdout, the process exits 0, and no window opens. The line is
            // the shared build script's (`build_support.rs` composes it for both
            // binaries), so the window cannot say a different commit than
            // `emt version` for the same build.
            "--version" => {
                return Ok(Args {
                    help: false,
                    version: true,
                    ssh_config: None,
                    profile: None,
                    proof: None,
                    metrics: None,
                    scrollback_proof: None,
                    capture_dir: None,
                    capture_hits: None,
                    capture_serial: None,
                    capture_readback: None,
                    capture_dpi: None,
                    show_dialog: None,
                    demo_state: None,
                    quick_connect: None,
                    quick_connect_submit: false,
                    settings_section: None,
                    hosts: Vec::new(),
                    dump_layout: false,
                });
            }
            "--ssh-config" => {
                let v = it.next().ok_or("--ssh-config needs a path")?;
                ssh_config = Some(std::path::PathBuf::from(v));
            }
            "--profile" => {
                let v = it.next().ok_or("--profile needs a name")?;
                profile = Some(v);
            }
            // The path is demanded rather than guessed, because a report nobody can find
            // measures nothing.
            "--metrics" => {
                let v = it
                    .next()
                    .ok_or("--metrics needs a path to write the report to")?;
                metrics = Some(std::path::PathBuf::from(v));
            }
            // The same report, but the window **stays up** until it is quit (IPC `quit`
            // or closing it). `ci/measure.py --gui-bookmark` opens tabs over the IPC and
            // reads the report, which is rewritten whenever a session's prompt became
            // visible (`prompt_events`) and when the loop ends.
            "--metrics-live" => {
                let v = it
                    .next()
                    .ok_or("--metrics-live needs a path to write the report to")?;
                metrics = Some(std::path::PathBuf::from(v));
                metrics_live = true;
            }
            "--verify" | "--zoom-verify" | "--panel-verify" => {
                let this = match a.as_str() {
                    "--verify" => Proof::Verify,
                    "--zoom-verify" => Proof::ZoomVerify,
                    _ => Proof::PanelVerify,
                };
                if let Some(already) = proof {
                    return Err(format!(
                        "two proofs were asked for ({already:?} and {this:?}) and one event \
                         loop can only run the first of them; run one at a time"
                    ));
                }
                proof = Some(this);
                // The count may be written **after** the flag (`--verify 240`) or after
                // `--frames` (`--verify --frames 240`), because both spellings are in use:
                // the scripts pass `--frames`, and a person at a prompt types the number
                // where it reads. Peeked at, never demanded — `--verify --ssh-config x` must
                // not swallow the next flag as a number.
                if let Some(v) = it.peek() {
                    if let Ok(n) = v.parse::<u32>() {
                        it.next();
                        frames = Some(n);
                    }
                }
            }
            // The scrollback proof: a number of lines, and nothing else.
            "--scrollback-proof" => {
                let v = it
                    .next()
                    .ok_or("--scrollback-proof needs a number of lines")?;
                let n = v
                    .parse::<usize>()
                    .map_err(|_| format!("`{v}` is not a number of lines"))?;
                scrollback_proof = Some(n);
            }
            "--frames" => {
                let v = it.next().ok_or("--frames needs a number of frames")?;
                frames = Some(
                    v.parse::<u32>()
                        .map_err(|_| format!("`{v}` is not a frame count"))?,
                );
            }
            // The capture flags. Each one names a thing the window can do on its
            // own, and each one is refused here when the name is not one this
            // build knows — a flag that opens something else is worse than a flag
            // that is refused.
            "--capture-dir" => {
                let v = it.next().ok_or("--capture-dir needs a directory")?;
                capture_dir = Some(std::path::PathBuf::from(v));
            }
            "--capture-hits" => {
                let v = it.next().ok_or("--capture-hits needs a path to write")?;
                capture_hits = Some(std::path::PathBuf::from(v));
            }
            "--capture-serial" => {
                let v = it.next().ok_or("--capture-serial needs a device name")?;
                capture_serial = Some(v);
            }
            "--capture-readback" => {
                let v = it.next().ok_or("--capture-readback needs a directory")?;
                capture_readback = Some(std::path::PathBuf::from(v));
            }
            "--capture-dpi" => {
                let v = it.next().ok_or("--capture-dpi needs a directory")?;
                capture_dpi = Some(std::path::PathBuf::from(v));
            }
            "--show-dialog" => {
                let v = it.next().ok_or("--show-dialog needs a panel's name")?;
                if !DIALOG_NAMES.contains(&v.as_str()) {
                    return Err(format!(
                        "--show-dialog: `{v}` is not a panel this build opens; the names are {}",
                        DIALOG_NAMES.join(", ")
                    ));
                }
                show_dialog = Some(v);
            }
            "--demo-state" => {
                let v = it.next().ok_or("--demo-state needs a state's name")?;
                let names = emuterra_ui::app::TerminalApp::demo_state_names();
                if !names.contains(&v.as_str()) {
                    eprintln!("--demo-state: `{v}` is not one of {}", names.join(", "));
                    return Err(format!(
                        "--demo-state: `{v}` is not one of {}",
                        names.join(", ")
                    ));
                }
                demo_state = Some(v);
            }
            "--settings-section" => {
                let v = it
                    .next()
                    .ok_or("--settings-section needs a section's name")?;
                settings_section = Some(v);
            }
            "--quick-connect" => {
                let v = it.next().ok_or("--quick-connect needs the text to type")?;
                quick_connect = Some(v);
            }
            "--quick-connect-submit" => {
                quick_connect_submit = true;
            }
            "--dump-layout" => {
                dump_layout = true;
            }
            // The **hosts**: a positional argument names a host to open, and
            // a **second** instance hands it over to the window that is
            // already running.
            //
            // A name that starts with a dash is an option and not a host, and
            // an option this build does not know is a refusal — the same
            // refusal the flags above give.
            other if other.starts_with('-') => {
                return Err(format!("`{other}` is not an option of `emuterra-gui`"));
            }
            // The binary's own name, which is `emuterra-gui` — the CLI is `emuterra`
            // (`crates/emuterra-cli/Cargo.toml`), and one message naming the wrong binary
            // sends the reader to the wrong `--help`.
            other => hosts.push(other.to_string()),
        }
    }
    // `--metrics` **implies** the plain proof, and it implies nothing else: the verify pass
    // is what terminates the loop, and a mode that measured a window and then waited for a
    // person to close it would hang every job that used it. An explicitly asked-for proof
    // still wins — `--metrics --zoom-verify` measures the zoom, as `examples/shell.rs`
    // does, and writes the same report on the way out.
    //
    // The frame count is resolved **here** rather than at the call site, because
    // `ci/measure.py` passes `--metrics <path> --frames 900` and a count that only reached
    // `proof` would be dropped on the floor for a command line with no proof flag in it.
    if proof.is_none() && metrics.is_some() && !metrics_live {
        proof = Some(Proof::Verify);
    }
    Ok(Args {
        help: false,
        version: false,
        ssh_config,
        profile,
        proof: proof.map(|p| (p, frames.unwrap_or(DEFAULT_VERIFY_FRAMES))),
        metrics,
        scrollback_proof,
        capture_dir,
        capture_hits,
        capture_serial,
        capture_readback,
        capture_dpi,
        show_dialog,
        demo_state,
        quick_connect,
        quick_connect_submit,
        settings_section,
        hosts,
        dump_layout,
    })
}

/// The panels `--show-dialog` can open.
///
/// The list is **here** rather than in the parser's arm: a name the build does
/// not know has to be refused with the names it does know, and a list written
/// twice is a list that rots.
pub(super) const DIALOG_NAMES: [&str; 18] = [
    "transfer-confirm",
    "file-conflict",
    // The Files browser's sudo password question.
    "sudo-password",
    "settings",
    "diagnostics",
    "keygen",
    "keybindings",
    "keybindings-recording",
    "paste-risk",
    "osc52",
    "kbdint",
    // The server keys dialog over a fictional account: its three views and the
    // folder's plan. Opened through the dialog's own code; nothing connects.
    "remote-keys",
    "remote-keys-add",
    "remote-keys-confirm",
    "remote-keys-folder",
    "remote-keys-error",
    "remote-keys-add-advanced",
    // The key install's run panel after a failure, with the long sentence.
    "key-run-failed",
];
