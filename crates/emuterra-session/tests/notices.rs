//! The **third-party notices** finder — where the file is and what is in it.
//!
//! ## What this file proves
//!
//! 1. the named file is the one read, and its `crate: ` and `asset: ` lines are
//!    counted;
//! 2. the order is the one `emt licenses` documents: named, then **beside
//!    the program**, then **the current directory**;
//! 3. a file that is not there is a named fault, and a file with **no entries**
//!    is refused as *not the notices file*.
//!
//! ## Why the two places are arguments
//!
//! Because a test has no installer and must not write into the build's own
//! target directory: [`find_notices_in`] is the seam, and [`find_notices`] is
//! that function with the environment's answer — the same shape
//! `paths::Paths::select` has for a portable copy.

use std::path::Path;

use emuterra_session::paths::{
    find_notices, find_notices_in, notices_beside_in, NoticesError, NOTICES_NAME,
};

/// A directory for the fixtures of one test.
fn dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("emuterra-notices-{tag}-"))
        .tempdir()
        .expect("a directory")
}

/// A notices file with three crates and two assets in it.
fn notices(dir: &Path) -> std::path::PathBuf {
    let path = dir.join(NOTICES_NAME);
    std::fs::write(
        &path,
        "THIRD-PARTY NOTICES FOR EMUTERRA\n\
         \n\
         crate: ab_glyph 0.2.32 | Apache-2.0\n\
         crate: accesskit 0.25.1 | MIT OR Apache-2.0\n\
         crate: serde 1.0.229 | MIT OR Apache-2.0\n\
         \n\
         asset: DejaVu Sans Mono\n\
         asset: Inter\n",
    )
    .expect("the notices are written");
    path
}

/// The named file is the one read, and what it holds is counted.
#[test]
fn the_named_file_is_read_and_counted() {
    let dir = dir("named");
    let path = notices(dir.path());

    let found = find_notices(Some(&path)).expect("the named file is found");
    assert_eq!(found.path, path);
    assert_eq!(found.crates, 3);
    assert_eq!(found.assets, 2);
    assert_eq!(found.total(), 5);
}

/// A file with **assets only** is a notices file too: the crate list may be
/// empty in a build that vendors nothing.
#[test]
fn an_assets_only_file_is_counted() {
    let dir = dir("assets");
    let path = dir.path().join(NOTICES_NAME);
    std::fs::write(&path, "asset: DejaVu Sans Mono\nasset: Inter\n").expect("the file is written");

    let found = find_notices(Some(&path)).expect("the file is found");
    assert_eq!((found.crates, found.assets), (0, 2));
    assert_eq!(found.total(), 2);
}

/// **Beside the program** comes before the current directory — the order the
/// command documents, because the installer puts the file beside the program
/// and the checkout's copy is the fallback.
#[test]
fn the_file_beside_the_program_wins_over_the_current_directory() {
    let exe = dir("exe");
    let here = dir("here");
    let beside = notices(exe.path());
    let in_checkout = notices(here.path());
    assert_ne!(beside, in_checkout);

    let found = find_notices_in(None, Some(exe.path()), here.path()).expect("the file is found");
    assert_eq!(
        found.path, beside,
        "the file beside the program is the one read"
    );
}

/// With nothing beside the program, the **current directory** is the last
/// place — where the file is in a checkout.
#[test]
fn the_current_directory_is_the_last_place() {
    let exe = dir("empty-exe");
    let here = dir("checkout");
    let in_checkout = notices(here.path());

    let found = find_notices_in(None, Some(exe.path()), here.path()).expect("the file is found");
    assert_eq!(found.path, in_checkout);
    assert_eq!(found.total(), 5);
}

/// [`find_notices`] keeps the fallback **relative**: the path names the file
/// and not the absolute place the person happened to be standing in. The build
/// has no `THIRD-PARTY-NOTICES.txt` beside the test binary and this crate's
/// own directory has none either, so the answer is the named fault — and the
/// name is the bare file name.
#[test]
fn the_current_directory_fallback_stays_relative() {
    let err = find_notices(None).expect_err("there is no notices file here");
    let NoticesError::Unreadable { path, .. } = &err else {
        panic!("an unreadable file is the fault here: {err}");
    };
    assert_eq!(path, Path::new(NOTICES_NAME));
    assert!(err.to_string().contains("cannot be read"), "{err}");
}

/// A file that is not there is a **named fault** — not a silent zero.
#[test]
fn a_file_that_is_not_there_names_the_failure() {
    let dir = dir("missing");
    let missing = dir.path().join(NOTICES_NAME);

    let err = find_notices(Some(&missing)).expect_err("a file that is not there is a fault");
    assert!(
        matches!(&err, NoticesError::Unreadable { path, .. } if path == &missing),
        "{err:?}"
    );
    assert!(err.to_string().contains("cannot be read"), "{err}");
    assert!(
        err.to_string().contains(&missing.display().to_string()),
        "{err}"
    );
}

/// A file with **no entries** is not the notices file.
#[test]
fn a_file_without_entries_is_refused() {
    let dir = dir("wrong");
    let path = dir.path().join(NOTICES_NAME);
    std::fs::write(&path, "a file that is not the notices\n").expect("the file is written");

    let err = find_notices(Some(&path)).expect_err("a file with no entries is refused");
    assert!(matches!(err, NoticesError::NoEntries { .. }), "{err:?}");
    let said = err.to_string();
    assert!(said.contains("no entries"), "{said}");
    assert!(said.contains("it is not the notices file"), "{said}");
    assert!(said.contains(&path.display().to_string()), "{said}");
}

/// The beside-the-program question on its own: the file is answered when it is
/// there, and `None` when it is not.
#[test]
fn the_file_beside_the_program_is_answered_on_its_own() {
    let empty = dir("beside-empty");
    assert_eq!(notices_beside_in(empty.path()), None);

    let with_file = dir("beside-file");
    let path = notices(with_file.path());
    assert_eq!(notices_beside_in(with_file.path()), Some(path));
}

#[test]
fn a_macos_bundle_keeps_the_file_in_its_resources() {
    let root = dir("bundle");
    let programs = root.path().join("Contents").join("MacOS");
    let resources = root.path().join("Contents").join("Resources");
    std::fs::create_dir_all(&programs).expect("the programs' directory is made");
    std::fs::create_dir_all(&resources).expect("the resources' directory is made");
    assert_eq!(notices_beside_in(&programs), None);

    let path = notices(&resources);
    assert_eq!(notices_beside_in(&programs), Some(path));
}

/// The dev fallback walks up from the executable's directory to the checkout
/// (a directory holding both the notices file and a `Cargo.lock`).
#[test]
fn a_dev_build_finds_the_checkouts_notices_above_target() {
    let root = dir("dev-checkout");
    let file = notices(root.path());
    std::fs::write(root.path().join("Cargo.lock"), "").expect("the lock is written");
    let exe = root.path().join("target").join("debug");
    std::fs::create_dir_all(&exe).expect("the build dir is made");
    assert_eq!(
        emuterra_session::paths::dev_checkout_notices(&exe),
        Some(file)
    );

    let other = dir("dev-none");
    assert_eq!(
        emuterra_session::paths::dev_checkout_notices(other.path()),
        None
    );
}

/// A packaged window takes the notices file beside its executable and does not
/// need the development checkout walk.
#[test]
fn the_window_finds_packaged_notices_beside_the_executable() {
    let exe = dir("window-packaged-exe");
    let here = dir("window-packaged-here");
    let beside = exe.path().join(NOTICES_NAME);
    std::fs::write(&beside, "crate: packaged 1.0 | MIT\n").expect("packaged notices written");
    let _different_fallback = notices(here.path());

    let found =
        emuterra_session::paths::find_notices_for_window_in(Some(exe.path()), here.path(), false)
            .expect("the packaged notices are found");

    assert_eq!(found.path, beside);
    assert_eq!((found.crates, found.assets), (1, 0));
}

/// An unpackaged window finds notices above its executable only when the
/// ancestor also identifies a checkout with `Cargo.lock`.
#[test]
fn the_window_finds_debug_checkout_notices_above_the_executable() {
    let checkout = dir("window-dev-checkout");
    let file = notices(checkout.path());
    std::fs::write(checkout.path().join("Cargo.lock"), "").expect("lock written");
    let exe = checkout.path().join("target").join("debug");
    std::fs::create_dir_all(&exe).expect("executable directory created");
    let here = dir("window-dev-cwd");

    let found = emuterra_session::paths::find_notices_for_window_in(Some(&exe), here.path(), true)
        .expect("the development checkout notices are found");

    assert_eq!(found.path, file);
    assert_eq!(found.total(), 5);
}

/// With no adjacent file or qualifying checkout, the window finder returns a
/// missing-file error instead of silently reporting success.
#[test]
fn the_window_finder_reports_missing_notices_without_a_checkout() {
    let exe = dir("window-missing-exe");
    let here = dir("window-missing-cwd");

    let error =
        emuterra_session::paths::find_notices_for_window_in(Some(exe.path()), here.path(), true)
            .expect_err("missing notices are reported");

    assert!(
        matches!(error, NoticesError::Unreadable { .. }),
        "the missing file remains a named read error: {error:?}"
    );
}

/// A release window never walks to a checkout above its executable directory.
#[test]
fn the_window_does_not_walk_to_checkout_notices_in_release_mode() {
    let checkout = dir("window-release-checkout");
    let _file = notices(checkout.path());
    std::fs::write(checkout.path().join("Cargo.lock"), "").expect("lock written");
    let exe = checkout.path().join("target").join("release");
    std::fs::create_dir_all(&exe).expect("executable directory created");
    let here = dir("window-release-cwd");

    let error = emuterra_session::paths::find_notices_for_window_in(Some(&exe), here.path(), false)
        .expect_err("release mode must not search checkout ancestors");

    assert!(
        matches!(error, NoticesError::Unreadable { .. }),
        "the missing packaged file remains a named read error: {error:?}"
    );
}
