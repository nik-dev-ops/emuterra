//! The transfer queue's **own** tests.
//!
//! The queue's model is the rules of a transfer: the conflict decision, the
//! name a conflicting file is written under, the line endings the mode asks
//! for, and the numbers the rows print. They are this crate's, so they are
//! proved here — without a window and without a transfer.

use emuterra_viewmodel::queue::{
    apply_decision, average_speed, decide_conflict, format_mib, renamed_path, to_dos_line_endings,
    to_unix_line_endings, ConflictAnswer, ConflictDecision, CopyMode, Destination,
};

#[test]
fn the_prompt_mode_asks_and_the_other_modes_answer_themselves() {
    // A mode that is not **prompt** has no question to ask, so it answers
    // itself: the decision is taken when the transfer is planned.
    assert_eq!(CopyMode::Prompt.decision("a.txt"), None);
    assert_eq!(
        CopyMode::Overwrite.decision("a.txt"),
        Some(ConflictDecision::Overwrite)
    );
    assert_eq!(
        CopyMode::Skip.decision("a.txt"),
        Some(ConflictDecision::Skip)
    );
    assert!(matches!(
        CopyMode::Rename.decision("a.txt"),
        Some(ConflictDecision::Rename(_))
    ));
}

#[test]
fn the_prompt_offers_three_answers_and_every_other_mode_offers_one() {
    assert_eq!(CopyMode::Prompt.answers().len(), 3);
    assert_eq!(CopyMode::Overwrite.answers().len(), 1);
    assert_eq!(CopyMode::Skip.answers().len(), 1);
    assert_eq!(CopyMode::Rename.answers().len(), 1);
}

#[test]
fn a_rename_writes_the_file_beside_the_other_one_under_another_name() {
    // The number goes **in front of** the extension, the way a file manager
    // numbers a copy.
    let name = renamed_path("/srv/report.txt");
    assert!(name.ends_with(".txt"), "the extension was lost: {name}");
    assert!(name.contains("(1)"), "the copy is not numbered: {name}");
    assert!(name.starts_with("/srv/"), "the folder was lost: {name}");
}

#[test]
fn a_skip_sends_nothing_and_a_rename_sends_the_file_under_its_new_name() {
    let transfer = emuterra_viewmodel::queue::PlannedTransfer {
        source: "/local/report.txt".to_string(),
        destination: "/srv/report.txt".to_string(),
        is_folder: false,
        files: None,
    };
    assert_eq!(
        apply_decision(transfer.clone(), ConflictDecision::Skip),
        None,
        "a skip still planned a transfer"
    );
    let renamed = apply_decision(
        transfer.clone(),
        ConflictDecision::Rename("/srv/report (1).txt".to_string()),
    )
    .expect("a rename plans a transfer");
    assert_eq!(renamed.destination, "/srv/report (1).txt");
    // An overwrite sends the file as it is.
    let overwritten = apply_decision(transfer, ConflictDecision::Overwrite).expect("a transfer");
    assert_eq!(overwritten.destination, "/srv/report.txt");
}

#[test]
fn the_answer_and_the_mode_produce_the_same_decision() {
    assert_eq!(
        decide_conflict(CopyMode::Overwrite, ConflictAnswer::Overwrite, "a.txt"),
        ConflictDecision::Overwrite
    );
    assert_eq!(
        decide_conflict(CopyMode::Skip, ConflictAnswer::Skip, "a.txt"),
        ConflictDecision::Skip
    );
    assert!(matches!(
        decide_conflict(CopyMode::Rename, ConflictAnswer::Rename, "a.txt"),
        ConflictDecision::Rename(_)
    ));
}

/// Files second pass, the design: *Replace if newer* replaces only a source
/// that is strictly newer and never guesses; *Resume* needs a shorter,
/// non-empty destination; both have names a script can say. *Replace if
/// newer* replaces only a source that is strictly newer and never guesses;
/// *Resume* needs a shorter, non-empty destination; both have names a script
/// can say.
#[test]
fn replace_if_newer_and_resume_decide_from_the_two_files_facts() {
    use emuterra_viewmodel::queue::{can_resume, newer_decision};
    assert_eq!(
        newer_decision(Some(20), Some(10)),
        ConflictDecision::Overwrite
    );
    assert_eq!(newer_decision(Some(10), Some(10)), ConflictDecision::Skip);
    assert_eq!(newer_decision(Some(5), Some(10)), ConflictDecision::Skip);
    assert_eq!(newer_decision(None, Some(10)), ConflictDecision::Skip);
    assert_eq!(newer_decision(Some(10), None), ConflictDecision::Skip);

    assert!(can_resume(Some(100), Some(40)));
    assert!(!can_resume(Some(100), Some(100)), "equal is not shorter");
    assert!(!can_resume(Some(100), Some(0)), "nothing to continue");
    assert!(!can_resume(Some(100), None));

    for answer in [ConflictAnswer::OverwriteIfNewer, ConflictAnswer::Resume] {
        assert_eq!(ConflictAnswer::parse(answer.name()), Some(answer));
    }
    assert_eq!(
        ConflictAnswer::OverwriteIfNewer.name(),
        "overwrite-if-newer"
    );
    assert_eq!(ConflictAnswer::Resume.name(), "resume");
}

#[test]
fn the_line_endings_follow_the_mode() {
    assert_eq!(to_unix_line_endings(b"a\r\nb\r\n"), b"a\nb\n".to_vec());
    assert_eq!(to_dos_line_endings(b"a\nb\n"), b"a\r\nb\r\n".to_vec());
    // A line that already has its ending keeps it.
    assert_eq!(to_unix_line_endings(b"a\r\n"), b"a\n".to_vec());
}

#[test]
fn a_destination_knows_what_it_holds() {
    let folder = Destination {
        folder: "/srv/backup".to_string(),
        names: vec!["report.txt".to_string()],
    };
    assert!(folder.holds("report.txt"));
    assert!(!folder.holds("other.txt"));
}

#[test]
fn the_numbers_the_rows_print_are_the_numbers_they_measure() {
    // A transfer that took no time has no speed, and not a division by zero.
    assert_eq!(average_speed(100, std::time::Duration::ZERO), 0);
    assert_eq!(average_speed(1024, std::time::Duration::from_secs(2)), 512);
    // The unit is in the text and not implied.
    assert_eq!(format_mib(1024 * 1024), "1.0");
}

/// One unit for both numbers, chosen by the larger: a small file is never
/// `0.0/0.0 MiB`.
#[test]
fn progress_is_spelled_in_an_adaptive_unit() {
    use emuterra_viewmodel::queue::{format_progress_pair, format_rate};
    assert_eq!(
        format_progress_pair(300, 300),
        ("300".to_string(), "300".to_string(), "B")
    );
    assert_eq!(
        format_progress_pair(1024, 2048),
        ("1.0".to_string(), "2.0".to_string(), "KiB")
    );
    assert_eq!(
        format_progress_pair(0, 5 * 1024 * 1024),
        ("0.0".to_string(), "5.0".to_string(), "MiB")
    );
    assert_eq!(format_rate(512), ("512".to_string(), "B"));
    assert_eq!(format_rate(3 * 1024), ("3.0".to_string(), "KiB"));
}

/// The viewmodel's row says the same as the window's.
#[test]
fn a_finished_small_row_says_file_n_of_m_and_no_instant() {
    use emuterra_viewmodel::queue::{QueueDetails, QueueRow, QueueState};
    let row = QueueRow {
        id: 1,
        name: "a.json".to_string(),
        done: 2_300,
        total: 2_300,
        state: QueueState::Done,
        ascii: false,
        note: None,
        host: None,
        details: Some(QueueDetails {
            file_number: Some(3),
            file_count: Some(7),
            speed_bps: 4_600,
            duration: Some(std::time::Duration::from_micros(300)),
            ..QueueDetails::default()
        }),
    };
    let text = row.text();
    assert!(text.contains("2.2/2.2 KiB"), "{text}");
    assert!(text.contains("file 3 of 7"), "{text}");
    assert!(text.contains("done in under 0.1 s"), "{text}");
    assert!(!text.contains("instant") && !text.contains("/s"), "{text}");
}

/// A **remote** rename must not pick a name the remote folder already holds
/// (CODE-B-3).
///
/// The rule used to ask the **local** disk whether a name was free, so an
/// upload into a remote folder that held `report.txt` and `report (1).txt`
/// was sent to `/srv/report (1).txt` and replaced the file that was there.
#[test]
fn a_remote_rename_skips_a_name_the_remote_folder_already_holds() {
    use emuterra_viewmodel::queue::renamed_path_for;
    let destination = Destination {
        folder: "/srv".to_string(),
        names: vec!["report.txt".to_string(), "report (1).txt".to_string()],
    };
    let name = renamed_path_for("/srv/report.txt", &destination, false);
    assert_eq!(
        name, "/srv/report (2).txt",
        "the rename must skip the name the remote folder already holds"
    );
}

/// A **local** rename still asks the disk as well as the listing.
#[test]
fn a_local_rename_asks_the_listing_and_the_disk() {
    use emuterra_viewmodel::queue::renamed_path_for;
    // A directory of this test's own, removed when the test ends.
    let dir = std::env::temp_dir().join(format!(
        "emuterra-viewmodel-rename-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the directory of the test");
    std::fs::write(dir.join("report (1).txt"), b"x").expect("the file is written");

    let folder = dir.to_string_lossy().replace('\\', "/");
    let destination = Destination {
        folder: folder.clone(),
        names: vec!["report.txt".to_string()],
    };
    let name = renamed_path_for(&format!("{folder}/report.txt"), &destination, true);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        name,
        format!("{folder}/report (2).txt"),
        "a name on the local disk is occupied too"
    );
}
