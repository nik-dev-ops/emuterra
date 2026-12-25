//! The **file picker's own rules** — the order the helpers are asked in, the
//! command line they are asked with, the way their answer is read, and the
//! worker thread the call runs on.
//!
//! ## What is proved here
//!
//! 1. the **fallback order** is written down and is one answer: the
//!    platform's own dialog, then `zenity`, then `kdialog`, then the app's
//!    own pane;
//! 2. the **command line** is a function of the request — the folder it
//!    opens in, the name it suggests, whether several files may be chosen —
//!    and not a guess written at the call site;
//! 3. the **answer** is parsed in the order the helper named the paths, the
//!    empty lines are dropped, and a path that is not there is refused;
//! 4. a **cancelled** answer is not an error: the person who changed their
//!    mind is not shown a message;
//! 5. the call runs on a **worker thread**, so the terminal behind the
//!    dialog keeps running.
//!
//! ## What is **not** proved here
//!
//! The Windows half is **compiled** on this machine and **not opened**: a
//! compiled dialog is not a dialog somebody opened.

use std::path::PathBuf;
use std::time::Duration;

use emuterra_ui::file_dialog::{
    answer_from, helper_chain, helper_command, helper_for, on_worker, parse_lines, parse_quoted,
    paths_that_exist, program_on_path, Helper, Pick, PickKind, PickRequest, PickerError,
};
// Only the Unix tests below call the seam: on Windows it opens a real dialog.
#[cfg(unix)]
use emuterra_ui::file_dialog::{pick_open_in, pick_save_in};

/// The **order** the helpers are asked in is written down once, and the app's
/// own pane is **last**: it is the fallback, and a fallback that is asked
/// first would be the answer on every machine.
///
/// The chain is the **same on every platform** — what differs is which of
/// them is **there**. The platform's own dialog is Windows' shell, and Linux
/// has no such dialog in the closure.
#[test]
fn the_helper_chain_is_the_platform_first_then_the_desktop_helpers_then_the_own_pane() {
    let chain = helper_chain();

    assert_eq!(
        chain,
        vec![
            Helper::Platform,
            Helper::Zenity,
            Helper::Kdialog,
            Helper::OwnPane
        ],
        "the order is the platform's own dialog, then zenity, then kdialog, then the app's own pane"
    );
    assert_eq!(
        chain.last(),
        Some(&Helper::OwnPane),
        "the app's own pane is the last resort"
    );
}

/// **The helper the seam would use is the first one that is there** — the
/// order is a **function**, so the answer for a machine with and without
/// `zenity` can be asked for and checked.
#[test]
fn the_helper_the_seam_would_use_is_the_first_that_is_there() {
    assert_eq!(
        helper_for(true, true, true),
        Helper::Platform,
        "the platform's own dialog comes before the helpers"
    );
    assert_eq!(
        helper_for(false, true, true),
        Helper::Zenity,
        "zenity is asked when it is there"
    );
    assert_eq!(
        helper_for(false, false, true),
        Helper::Kdialog,
        "kdialog is asked when zenity is not"
    );
    assert_eq!(
        helper_for(false, false, false),
        Helper::OwnPane,
        "and the app's own pane is the last resort"
    );
}

/// **Upload folder…** asks a **directory** picker, and both helpers are made
/// transient for our window where the window has an X11 id.
#[test]
fn the_directory_pick_builds_the_right_command_line() {
    use emuterra_ui::file_dialog::helper_command_for;
    let request = PickRequest::open().directory(true);
    let zenity = helper_command_for(Helper::Zenity, PickKind::Open, &request, Some(4242))
        .expect("zenity is a command");
    // `--attach=<id>` is an X11 window id: the product passes it only on Unix
    // (`zenity_command`), so the same request builds a line without it on Windows.
    let mut expected = vec![
        "--file-selection".to_string(),
        "--directory".to_string(),
        "--modal".to_string(),
    ];
    if cfg!(unix) {
        expected.push("--attach=4242".to_string());
    }
    assert_eq!(zenity, expected);
    let kdialog = helper_command_for(Helper::Kdialog, PickKind::Open, &request, Some(4242))
        .expect("kdialog is a command");
    let mut expected = Vec::new();
    if cfg!(unix) {
        expected.push("--attach".to_string());
        expected.push("4242".to_string());
    }
    expected.push("--getexistingdirectory".to_string());
    assert_eq!(kdialog, expected);
    // No window id (Wayland): nothing is attached.
    let bare = helper_command_for(Helper::Zenity, PickKind::Open, &request, None).unwrap();
    assert!(!bare.iter().any(|a| a.starts_with("--attach")));
}

/// **The command line is built from the request**, not guessed at the call
/// site: the save carries the name it suggests and the folder it opens in,
/// and a multi-select open carries `--multiple`.
#[test]
fn the_command_line_is_built_from_the_request() {
    let folder = PathBuf::from("/tmp/downloads");

    // A **save**: the dialog suggests the file the person is about to write.
    let save = PickRequest::save("report.txt").in_folder(folder.clone());
    let args = helper_command(Helper::Zenity, PickKind::Save, &save).expect("zenity is a command");
    assert_eq!(
        args,
        vec![
            "--file-selection".to_string(),
            "--save".to_string(),
            "--confirm-overwrite".to_string(),
            "--modal".to_string(),
            format!("--filename={}", folder.join("report.txt").display()),
        ],
        "the save asks for the name and the folder"
    );

    // A **multi-select open**: several files may be chosen.
    let open = PickRequest::open().in_folder(folder.clone()).multiple(true);
    let args = helper_command(Helper::Zenity, PickKind::Open, &open).expect("zenity is a command");
    assert_eq!(
        args,
        vec![
            "--file-selection".to_string(),
            "--multiple".to_string(),
            "--modal".to_string(),
            format!("--filename={}", folder.display()),
        ],
        "the open asks for the folder and for several files"
    );

    // `kdialog` takes the folder as its **positional** argument.
    let args =
        helper_command(Helper::Kdialog, PickKind::Open, &open).expect("kdialog is a command");
    assert_eq!(
        args,
        vec![
            "--getopenfilename".to_string(),
            "--multiple".to_string(),
            folder.display().to_string(),
        ],
        "kdialog takes the folder last"
    );

    // And the platform's own dialog and the app's own pane are **not
    // commands**: one is a COM call and the other is drawn by the caller.
    assert!(helper_command(Helper::Platform, PickKind::Open, &open).is_none());
    assert!(helper_command(Helper::OwnPane, PickKind::Open, &open).is_none());
}

/// **The answer is parsed in the order the helper named the paths**, and the
/// empty lines are dropped: a helper that writes a trailing newline has not
/// named two files.
#[test]
fn the_answer_is_parsed_in_order_and_the_empty_lines_are_dropped() {
    let names = parse_lines("/tmp/one\n\n/tmp/two\n   \n/tmp/three\n");
    assert_eq!(
        names,
        vec!["/tmp/one", "/tmp/two", "/tmp/three"],
        "the order is kept and the empty lines are gone"
    );
    assert!(parse_lines("").is_empty(), "no output names nothing");
}

/// **`kdialog`'s quoted answer is parsed too**: it writes several chosen
/// files as `"/one" "/two"` on one line, and a single file plainly.
#[test]
fn the_quoted_answer_is_parsed() {
    assert_eq!(
        parse_quoted("\"/tmp/one\" \"/tmp/two\"\n"),
        vec!["/tmp/one", "/tmp/two"],
        "the quoted paths are the paths"
    );
    assert_eq!(
        parse_quoted("/tmp/one\n"),
        vec!["/tmp/one"],
        "a single file is written plainly"
    );
    assert!(parse_quoted("   ").is_empty(), "no output names nothing");
}

/// **A path that is not there is not an answer**: a picker that names a file
/// that does not exist named something nobody can open.
#[test]
fn a_path_that_is_not_there_is_refused() {
    let dir = tempfile::tempdir().expect("a directory");
    let there = dir.path().join("there.txt");
    std::fs::write(&there, b"x").expect("the file");
    let missing = dir.path().join("missing.txt");

    let kept = paths_that_exist(vec![there.clone(), missing.clone()]);
    assert_eq!(
        kept,
        vec![there.clone()],
        "the path that is there is kept and the one that is not is dropped"
    );

    // And the seam's own reading of an answer says the same.
    let answer = answer_from(
        Helper::Zenity,
        PickKind::Open,
        0,
        &format!("{}\n{}\n", there.display(), missing.display()),
    )
    .expect("the answer");
    assert_eq!(
        answer.paths(),
        &[there],
        "the answer holds only the path that is there"
    );
}

/// **A save names a file that is not there yet** — the person is about to
/// write it — so the answer keeps it.
#[test]
fn a_save_keeps_a_path_that_is_not_there_yet() {
    let answer = answer_from(
        Helper::Zenity,
        PickKind::Save,
        0,
        "/tmp/does-not-exist-yet.txt\n",
    )
    .expect("the answer");
    assert_eq!(
        answer.paths(),
        &[PathBuf::from("/tmp/does-not-exist-yet.txt")],
        "the file the person is about to write is kept"
    );
}

/// **A cancelled answer is not an error.** The person who changed their mind
/// has done nothing wrong, and the program does not show them a message.
#[test]
fn a_cancelled_answer_is_not_an_error() {
    let answer =
        answer_from(Helper::Zenity, PickKind::Open, 1, "").expect("a cancel is not an error");
    assert!(answer.is_cancelled(), "the answer is a cancel");
    assert!(answer.paths().is_empty(), "and it names no file");

    // A **failure** is an error, and it is a different thing.
    let failure =
        answer_from(Helper::Zenity, PickKind::Open, 2, "").expect_err("a failure is an error");
    assert!(
        matches!(failure, PickerError::Failed(_)),
        "and it says what failed: {failure}"
    );
}

/// **There is no picker on a machine without one**, and the answer is
/// [`PickerError::NoPicker`] — the **caller** draws the app's own pane then,
/// and the fallback is not a failure the person is shown.
///
/// Unix-only by nature: on Windows the platform's own dialog is always there
/// (`helper_for(true, ..)` is `Platform`, pinned above), so `pick_open_in` would
/// open a real native dialog on the person's desktop instead of answering
/// `NoPicker`.
#[cfg(unix)]
#[test]
fn there_is_no_picker_on_a_machine_without_one() {
    let request = PickRequest::open();

    let answer = pick_open_in(&request, None).expect_err("there is no picker here");
    assert_eq!(
        answer,
        PickerError::NoPicker,
        "the seam says the machine has no picker"
    );

    let answer =
        pick_save_in(&PickRequest::save("report.txt"), None).expect_err("there is no picker here");
    assert_eq!(answer, PickerError::NoPicker);
}

/// **The helper is looked for on the `PATH`**, and the `PATH` is a
/// parameter — so the answer can be asked about a machine that is not this
/// one.
#[test]
fn the_helper_is_looked_for_on_the_path() {
    let dir = tempfile::tempdir().expect("a directory");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("the bin directory");
    std::fs::write(bin.join("zenity"), b"#!/bin/sh\n").expect("the program");

    assert!(
        program_on_path("zenity", Some(bin.as_os_str())),
        "the program that is there is found"
    );
    assert!(
        !program_on_path("kdialog", Some(bin.as_os_str())),
        "and the one that is not is not found"
    );
    assert!(
        !program_on_path("zenity", None),
        "a machine with no PATH has no helper"
    );
}

/// **The seam runs the helper and reads its answer** — end to end, with a
/// **fake** helper: a script that writes the answer and exits.
///
/// The fake opens **no window**: what is proved here is the seam's own
/// running of a helper and its reading of what the helper said — the
/// desktop's dialog is the desktop's own.
///
/// The fake is **first** on the `PATH` the seam is given, and the seam runs
/// **that** one: the program that was found is the program that is run.
#[cfg(unix)]
#[test]
fn the_seam_runs_the_helper_and_reads_its_answer() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("a directory");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("the bin directory");
    let one = dir.path().join("one.txt");
    let two = dir.path().join("two.txt");
    std::fs::write(&one, b"x").expect("the first file");
    std::fs::write(&two, b"x").expect("the second file");

    let helper = bin.join("zenity");
    std::fs::write(
        &helper,
        format!(
            "#!/bin/sh\nprintf '{}\\n{}\\n'\n",
            one.display(),
            two.display()
        ),
    )
    .expect("the helper");
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
        .expect("the helper is executable");

    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let answer = pick_open_in(
        &PickRequest::open().multiple(true),
        Some(std::ffi::OsStr::new(&path)),
    )
    .expect("the helper answered");
    assert_eq!(
        answer.paths(),
        &[one, two],
        "the seam ran the helper and read the paths it named"
    );
}

/// **A helper that cancels is not an error** — end to end, with a fake helper
/// that exits the cancel code.
#[cfg(unix)]
#[test]
fn a_helper_that_cancels_is_not_an_error_end_to_end() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("a directory");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("the bin directory");
    let helper = bin.join("zenity");
    std::fs::write(&helper, "#!/bin/sh\nexit 1\n").expect("the helper");
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
        .expect("the helper is executable");

    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let answer = pick_open_in(&PickRequest::open(), Some(std::ffi::OsStr::new(&path)))
        .expect("a cancel is not an error");
    assert!(answer.is_cancelled(), "the seam read the cancel");
}

/// **A helper that fails says what it said**: its own words on its error
/// output are part of the failure, because "the picker failed" on its own
/// tells nobody anything.
#[cfg(unix)]
#[test]
fn a_helper_that_fails_says_what_it_said() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("a directory");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("the bin directory");
    let helper = bin.join("zenity");
    std::fs::write(&helper, "#!/bin/sh\necho 'no display' >&2\nexit 2\n").expect("the helper");
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
        .expect("the helper is executable");

    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let failure = pick_open_in(&PickRequest::open(), Some(std::ffi::OsStr::new(&path)))
        .expect_err("the helper failed");
    assert!(
        failure.to_string().contains("no display"),
        "the failure carries what the helper said: {failure}"
    );
}

/// **The pick runs on another thread, and the caller is not made to wait.**
///
/// The OS's dialog is modal to itself: it does not return until the person
/// answers it. Run on the window's thread that would freeze the terminal
/// behind it, so the call is made on a **worker**.
#[test]
fn the_pick_runs_on_another_thread_and_the_caller_is_not_blocked() {
    let caller = std::thread::current().id();
    let (ran_sender, ran_receiver) = std::sync::mpsc::channel();
    let (go_sender, go_receiver) = std::sync::mpsc::channel();

    let handle = on_worker(move || {
        let worker = std::thread::current().id();
        let _ = ran_sender.send(worker);
        // The work waits for the test's word: the answer **cannot** arrive
        // before the test says so, and the check below is therefore not a
        // race. The wait has a **timeout**, so a seam that ran the work on
        // the caller's thread would fail the test instead of hanging it.
        let _ = go_receiver.recv_timeout(Duration::from_secs(5));
        Ok(Pick::Cancelled)
    });

    let worker = ran_receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("the work ran");
    assert_ne!(caller, worker, "the pick ran on another thread");
    assert!(
        handle.answer().is_none(),
        "and the caller was not made to wait for it"
    );

    go_sender.send(()).expect("the work is waiting");
    let answer = handle.wait().expect("the answer");
    assert!(answer.is_cancelled(), "and the answer comes back whole");
}

/// **A directory pick runs the helper with `--directory`** and reads the
/// folder it names — end to end with a fake `zenity` that records its
/// arguments.
#[cfg(unix)]
#[test]
fn a_directory_pick_runs_the_helper_with_directory() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("a directory");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).expect("the bin directory");
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).expect("the folder");
    let args_file = dir.path().join("args.txt");
    let helper = bin.join("zenity");
    std::fs::write(
        &helper,
        format!(
            "#!/bin/sh\necho \"$@\" > {}\nprintf '{}\\n'\n",
            args_file.display(),
            site.display()
        ),
    )
    .expect("the helper");
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755))
        .expect("the helper is executable");
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let answer = pick_open_in(
        &PickRequest::open().directory(true),
        Some(std::ffi::OsStr::new(&path)),
    )
    .expect("the helper answered");
    assert_eq!(answer.paths(), &[site]);
    let said = std::fs::read_to_string(&args_file).expect("the arguments");
    assert!(said.contains("--directory"), "{said}");
    assert!(said.contains("--modal"), "{said}");
}
