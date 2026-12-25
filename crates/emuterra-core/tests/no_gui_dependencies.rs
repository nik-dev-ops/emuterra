//! "`emuterra-core` without a GUI (`ui` → `core` + `gui`): `cargo tree -p
//! emuterra-cli` does not contain `wgpu`/`winit`."
//!
//! ## Why a test and not a note
//!
//! A note in a commit message is checked by whoever reads it, which is nobody, once.
//! This reads the **actual dependency closure** and fails when a GUI crate appears
//! in it — including by accident, through one dependency of one dependency, which is
//! exactly how `wgpu` arrives in a project that did not mean it to.
//!
//! And the run is `cargo tree` rather than a list written here, because a list is a
//! second source of truth that is correct on the day it was written.
//!
//! ## Where the run looks for the workspace
//!
//! `cargo` finds `Cargo.toml` by walking **up from its working directory**, and a
//! test binary's working directory is whatever the runner started it in — `cargo
//! test` happens to set it to this crate's directory, but a hand-run binary, an
//! IDE, or a `cargo test --workspace` driver may not. Unanchored, the two tests
//! below were red anywhere else:
//!
//! ```text
//! error: could not find `Cargo.toml` in `C:\Users\user\AppData\Local\Temp\cwdtest`
//!        or any parent directory
//! ```
//!
//! so the workspace is named, not searched for: `--manifest-path` built from
//! `env!("CARGO_MANIFEST_DIR")`, which is baked in at compile time and therefore
//! true in every directory. `tests/budget.rs` of `emuterra-cli` anchors the same
//! question, with `.current_dir()` instead of `--manifest-path`.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The crates that must never be under `emuterra-core`.
///
/// The application crates by name, because the direction of the dependency is the
/// rule: `ui` may know `core`, never the other way round.
const FORBIDDEN: &[&str] = &[
    "wgpu",
    "winit",
    "emuterra-ui",
    "emuterra-termgpu",
    "emuterra-ptyx",
];

/// This crate's own manifest — the workspace `cargo tree` is asked about.
fn manifest() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
}

/// The dependency closure, or `None` when `cargo` cannot be started at all.
///
/// The skip is not a convenience: a Windows test binary runs on a machine that
/// may have no Rust toolchain — **this one does not**, and it said so with
///
///     cargo is on PATH for a test binary: Os { code: 3, kind: NotFound }
///
/// while printing two screens of `cargo`'s own usage text, because the `cargo`
/// on `PATH` was the **WSL** binary that interop handed over and it could not
/// answer for the Windows side.
///
/// Nothing is lost by skipping: the graph this test reads is the graph of
/// `Cargo.toml` and `Cargo.lock`, which are **the same for both targets**, and it
/// is checked on the machine that builds the crates. A platform with no toolchain
/// has nothing to add to a question about which crates depend on which.
///
/// `env!("CARGO")` is the cargo that built this binary — the workspace's own, and
/// not a `cargo` found later on `PATH` — and `--manifest-path` names the workspace
/// so that the answer does not depend on the working directory.
fn closure() -> Option<std::process::Output> {
    match Command::new(env!("CARGO"))
        .args(["tree", "--manifest-path"])
        .arg(manifest())
        .args([
            "-p",
            "emuterra-core",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--offline",
            "--color",
            "never",
        ])
        .output()
    {
        Ok(out) => Some(out),
        Err(e) => {
            eprintln!(
                "skipping: `cargo` cannot be started here ({e}). This check reads the \
                 dependency graph, which is identical for both targets and is verified on \
                 the machine that builds the crates; there is no second answer to get."
            );
            None
        }
    }
}

#[test]
fn core_links_no_window_or_gpu_crate() {
    let Some(out) = closure() else {
        return;
    };
    assert!(
        out.status.success(),
        "the gate cannot run `cargo tree --manifest-path {} -p emuterra-core \
         --edges normal --offline`: {}",
        manifest().display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let culprits: Vec<&str> = FORBIDDEN
        .iter()
        .copied()
        .filter(|f| {
            text.lines()
                .any(|l| l.split_whitespace().next().is_some_and(|p| p == *f))
        })
        .collect();
    assert!(
        culprits.is_empty(),
        "emuterra-core must not depend on {culprits:?}; its normal closure is:\n{text}"
    );
}

#[test]
fn core_actually_depends_on_the_transport_it_orchestrates() {
    // The other half of the direction rule, and the one a test that only forbids
    // things cannot state: a crate that depends on **nothing** would also pass the
    // test above, and an empty crate is not a core.
    let Some(out) = closure() else {
        return;
    };
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    for needed in ["emuterra-sshconf", "emuterra-sshcore"] {
        assert!(
            text.lines()
                .any(|l| l.split_whitespace().next().is_some_and(|p| p == needed)),
            "emuterra-core must depend on {needed}; its closure is:\n{text}"
        );
    }
}
