//! `emt launch` — the **launcher**: the program that starts the window
//! and outlives it.
//!
//! ## What it does
//!
//! 1. runs the **swap** when an update is staged (`Staging::swap`: the staged
//!    build takes the window's place, the build it replaced goes to
//!    `previous/`);
//! 2. **arms** the rollback after a swap (`Rollback::arm`: the record is
//!    written and the old first-frame marker is removed);
//! 3. starts `emuterra-gui` with the arguments it was given;
//! 4. waits until the window **exits** or the **marker** appears — whichever
//!    comes first — for at most [`MARKER_BOUND`];
//! 5. asks `Rollback::resolve` what to do. When the build never drew, the
//!    previous build is already restored by `resolve`, and the launcher
//!    starts it **once**.
//!
//! The decision is the update crate's (sans-IO); starting processes, waiting
//! and the clock are here. A start where nothing is armed just runs the
//! window and returns its exit code. **Nothing here touches the network.**
//!
//! ## The bound
//!
//! There is no setting for the wait, so it is a constant: a window that has
//! neither drawn nor exited after [`MARKER_BOUND`] is hung, and it is killed
//! (the launcher started it) before the rollback decides.
//!
//! ## What is not wired yet
//!
//! The AppImage `AppRun`, the NSIS shortcut and the portable zip still start
//! `emuterra-gui` directly; pointing them at `emt launch` is the
//! packaging change that comes with the update server.

#[cfg(feature = "trust")]
use crate::EXIT_CONFIG;
use crate::{Ctx, Output};
#[cfg(feature = "trust")]
use std::path::{Path, PathBuf};
#[cfg(feature = "trust")]
use std::time::Duration;

/// How long the launcher waits for the window to draw its first frame.
#[cfg(feature = "trust")]
pub const MARKER_BOUND: Duration = Duration::from_secs(30);

/// How often the launcher looks at the window and at the marker.
#[cfg(feature = "trust")]
const POLL: Duration = Duration::from_millis(50);

/// What a launch did, for a test and for the exit code.
#[cfg(feature = "trust")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launched {
    /// A swap put a new build in place at this start.
    pub swapped: bool,
    /// The rollback restored the previous build, which was started once.
    pub rolled_back: bool,
    /// The exit code of the build that ran last.
    pub code: i32,
}

/// Runs the launcher with the real window next to this program.
pub fn run(ctx: &Ctx, args: &[String]) -> u8 {
    output(ctx, args).print()
}

/// The command's output without printing it.
#[cfg(feature = "trust")]
pub fn output(ctx: &Ctx, args: &[String]) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let keep_previous = settings.get_bool("update.keep_previous").unwrap_or(true);
    let paths = emuterra_session::Paths::resolve();
    let (target, forwarded) = target_args(args);
    let gui = match gui_path(target.as_deref()) {
        Ok(gui) => gui,
        Err(reason) => return Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    };
    match launch_with(
        &paths.updates_dir(),
        &gui,
        &forwarded,
        keep_previous,
        MARKER_BOUND,
    ) {
        Ok(done) => {
            let code = u8::try_from(done.code).unwrap_or(1);
            Output::fault(String::new(), code)
        }
        Err(reason) => Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    }
}

/// The message of a build without the updater.
#[cfg(not(feature = "trust"))]
pub fn output(ctx: &Ctx, args: &[String]) -> Output {
    let _ = (ctx, args);
    Output::fault(
        "✗ this build of Emuterra has no launcher\n  \
         this installation does not include it\n",
        crate::EXIT_CONFIG,
    )
}

/// The window's file: `emuterra-gui` beside this program.
#[cfg(feature = "trust")]
pub(crate) fn gui_path(target: Option<&str>) -> Result<PathBuf, String> {
    let me =
        std::env::current_exe().map_err(|e| format!("cannot find this program's own file: {e}"))?;
    let default = if cfg!(windows) {
        "emuterra-gui.exe"
    } else {
        "emuterra-gui"
    };
    let name = target.unwrap_or(default);
    if Path::new(name).file_name().and_then(|value| value.to_str()) != Some(name) {
        return Err("the launcher target must be a file name beside emuterra".into());
    }
    Ok(me.with_file_name(name))
}

/// Removes the launcher's optional target selector before forwarding window arguments.
#[cfg(feature = "trust")]
fn target_args(args: &[String]) -> (Option<String>, Vec<String>) {
    let mut target = None;
    let mut forwarded = Vec::with_capacity(args.len());
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--target" {
            target = iter.next().cloned();
        } else {
            forwarded.push(arg.clone());
        }
    }
    (target, forwarded)
}

/// The launcher with every input named — the seam the tests use.
///
/// `root` is the update area, `gui` the window's file (also the file the swap
/// replaces and the rollback restores).
#[cfg(feature = "trust")]
pub fn launch_with(
    root: &Path,
    gui: &Path,
    args: &[String],
    keep_previous: bool,
    bound: Duration,
) -> Result<Launched, String> {
    use emuterra_update::{Rollback, Staging};
    let staging = Staging::new(root, gui);
    let swapped = staging
        .swap()
        .map_err(|e| format!("the staged update could not be swapped in: {e}"))?;
    let rollback = Rollback::new(staging, keep_previous);
    if swapped.is_some() {
        make_executable(gui);
    }
    if let Some(swap) = &swapped {
        rollback
            .arm(&swap.version, &swap.name)
            .map_err(|e| format!("the rollback could not be armed: {e}"))?;
    }

    let mut child = start(gui, args)?;
    if rollback.pending().is_none() {
        let code = wait_exit(&mut child)?;
        return Ok(Launched {
            swapped: swapped.is_some(),
            rolled_back: false,
            code,
        });
    }

    // Armed: wait for the exit or the marker, within the bound.
    let mut waited = Duration::ZERO;
    let mut exited = None;
    while waited < bound && !rollback.drew() {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("cannot wait for the window: {e}"))?
        {
            exited = Some(status.code().unwrap_or(-1));
            break;
        }
        std::thread::sleep(POLL);
        waited += POLL;
    }
    // A window that is neither drawn nor gone after the bound is hung.
    if exited.is_none() && !rollback.drew() {
        let _ = child.kill();
        exited = Some(wait_exit(&mut child)?);
    }
    // A crash can leave the marker written just before; the file is the truth.
    let outcome = rollback
        .resolve()
        .map_err(|e| format!("the rollback could not be resolved: {e}"))?;
    let code = match exited {
        Some(code) => code,
        None => wait_exit(&mut child)?,
    };
    if outcome.rolled_back() {
        eprintln!("{}", outcome.reason());
        make_executable(gui);
        let mut previous = start(gui, args)?;
        let code = wait_exit(&mut previous)?;
        return Ok(Launched {
            swapped: true,
            rolled_back: true,
            code,
        });
    }
    Ok(Launched {
        swapped: swapped.is_some(),
        rolled_back: false,
        code,
    })
}

#[cfg(feature = "trust")]
fn start(gui: &Path, args: &[String]) -> Result<std::process::Child, String> {
    // `ETXTBSY` ("Text file busy", errno 26 on Linux) is the one failure that
    // heals itself: a file that was **just written** is still open for writing in
    // the child another thread forked a moment ago, until that child execs. The
    // window is a few milliseconds, so the start is retried for about a second
    // before it is reported — a spawn that failed once for that reason and works
    // on the next try is not a crash of the build that was swapped in.
    let mut tries = 0;
    loop {
        match std::process::Command::new(gui).args(args).spawn() {
            Ok(child) => return Ok(child),
            Err(e) if is_text_file_busy(&e) && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(format!("cannot start {}: {e}", gui.display())),
        }
    }
}

/// Whether the error is `ETXTBSY` (errno 26 on Linux and macOS).
#[cfg(feature = "trust")]
fn is_text_file_busy(e: &std::io::Error) -> bool {
    cfg!(unix) && e.raw_os_error() == Some(26)
}

#[cfg(feature = "trust")]
fn wait_exit(child: &mut std::process::Child) -> Result<i32, String> {
    let status = child
        .wait()
        .map_err(|e| format!("cannot wait for the window: {e}"))?;
    Ok(status.code().unwrap_or(-1))
}

/// A staged file is written without the execute bit; the build that is put in
/// place has to be startable, so the launcher sets it (Unix; Windows has no bit).
#[cfg(feature = "trust")]
fn make_executable(file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755));
    }
    #[cfg(not(unix))]
    let _ = file;
}

#[cfg(all(test, feature = "trust"))]
mod tests {
    #[test]
    fn target_selector_is_removed_before_window_arguments_are_forwarded() {
        let args = vec![
            "--target".to_string(),
            "emuterra-gui.exe".to_string(),
            "--safe-mode".to_string(),
        ];
        let (target, forwarded) = super::target_args(&args);
        assert_eq!(target.as_deref(), Some("emuterra-gui.exe"));
        assert_eq!(forwarded, ["--safe-mode"]);
    }

    #[test]
    fn target_selector_cannot_escape_the_launcher_directory() {
        assert!(super::gui_path(Some("..\\other.exe")).is_err());
    }
}
