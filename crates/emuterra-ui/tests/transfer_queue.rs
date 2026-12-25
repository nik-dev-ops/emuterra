//! The **transfer queue** — the rows, the aggregate and the decisions.
//!
//! ## What is under test
//!
//! The queue is a **pure projection** of the engine's tasks, so every rule
//! here is a test with **no display server**, **no host** and **no thread**:
//!
//! * `F5` copies the selection to the other pane, and a **folder** is copied
//!   as a **tree**;
//! * every row shows its progress, and the aggregate **adds up**;
//! * cancelling one transfer leaves the others alone, and *"cancel all"*
//!   **asks first**;
//! * the overwrite prompt offers **overwrite**, **skip** and **rename**;
//! * ASCII mode converts the line endings **and says what it costs**;
//! * the journal is the **one** answer: the window's resume offer and the
//!   CLI's `emt transfer ls` read the same file.

use std::time::Duration;

use emuterra_ui::transfer_queue::{
    decide_conflict, local_entries, resume_offer, to_dos_line_endings, to_unix_line_endings,
    ConflictAnswer, ConflictDecision, CopyMode, FileState, FilesTab, Journal, JournalState,
    JournalTask, PaneSide, PlannedTransfer, Priority, QueueRow, QueueState, Side, TaskId, TaskView,
    TransferDirection, TransferMode, TransferQueue,
};

/// The **index** of a row in the pane's view — the pane sorts the folders
/// first, so the position is not the position in the listing.
fn index_of(pane: &emuterra_ui::file_pane::FilePane, name: &str) -> i64 {
    pane.rows()
        .iter()
        .position(|row| row.entry.name == name)
        .unwrap_or_else(|| panic!("the pane holds a row called `{name}`")) as i64
}

/// Selects **one** row, by its name.
fn select(pane: &mut emuterra_ui::file_pane::FilePane, name: &str) {
    let index = index_of(pane, name);
    pane.move_cursor(index);
    assert!(
        pane.is_selected(pane.cursor().expect("a cursor").id),
        "the row `{name}` is selected"
    );
}

/// Selects **two** rows, by their names: the second is **extended** to.
fn select_two(pane: &mut emuterra_ui::file_pane::FilePane, first: &str, second: &str) {
    let first_index = index_of(pane, first);
    let second_index = index_of(pane, second);
    pane.move_cursor(first_index);
    pane.extend_selection(second_index - first_index);
    assert_eq!(pane.selection_len(), 2, "both rows are selected");
}

/// A task of the engine, as the queue sees it.
fn view(name: &str, done: u64, size: u64, state: FileState) -> TaskView {
    TaskView {
        id: TaskId(1),
        session: "fixture".to_string(),
        source: format!("/srv/{name}"),
        destination: format!("/home/you/{name}"),
        size,
        done,
        verification_done: if matches!(&state, FileState::Verifying) {
            done
        } else {
            0
        },
        chunk_size: 256 * 1024,
        done_chunks: Vec::new(),
        priority: Priority::new(0),
        source_side: Side::Remote,
        destination_side: Side::Local,
        state,
        note: None,
        resumed: false,
        destination_size: Some(size),
    }
}

/// A **Files tab** with a local listing of two files and one folder.
fn files_tab() -> FilesTab {
    let mut tab = FilesTab::from_settings(&Default::default());
    tab.local_path = std::path::PathBuf::from("/home/you");
    tab.remote_path = "/srv".to_string();
    tab.local.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("report.txt"),
        emuterra_ui::file_pane::Entry::file("notes.md"),
        emuterra_ui::file_pane::Entry::dir("project"),
    ]);
    tab
}

/// `F5` copies the selection of one pane to the other.
#[test]
fn f5_enqueues_the_selection_to_the_other_pane() {
    let mut tab = files_tab();
    // The **row** is selected by its name: the pane sorts the folders first,
    // so the position in the listing is not the position on the screen.
    select(&mut tab.local, "report.txt");

    let plan = tab.plan_copy(PaneSide::Local);
    assert_eq!(plan.len(), 1, "one row was selected");
    assert_eq!(plan[0].source, "/home/you/report.txt");
    assert_eq!(
        plan[0].destination, "/srv/report.txt",
        "the copy goes to the **other** pane"
    );

    tab.enqueue(plan);
    assert_eq!(tab.queue.rows().len(), 1);
    assert_eq!(tab.queue.rows()[0].state, QueueState::Queued);
}

/// `F5` on a **folder** enqueues the **tree**, and the row says so.
#[test]
fn f5_on_a_folder_enqueues_the_tree() {
    let mut tab = files_tab();
    // The **folder** — the pane sorts the folders first, so it is the first
    // row on the screen.
    select(&mut tab.local, "project");

    let plan = tab.plan_copy(PaneSide::Local);
    assert_eq!(plan.len(), 1);
    assert!(
        plan[0].is_folder,
        "a folder is copied as a tree, not as a file"
    );
    assert_eq!(plan[0].source, "/home/you/project");
    assert!(
        plan[0].text().contains("folder"),
        "the row says it is a folder: {}",
        plan[0].text()
    );
}

/// Every row shows its progress, and the aggregate **adds up**.
#[test]
fn each_row_shows_progress_and_the_aggregate_adds_up() {
    let views = vec![
        view(
            "a.bin",
            1024 * 1024,
            4 * 1024 * 1024,
            FileState::Running {
                done: 0,
                chunks_done: 0,
                channel: 0,
            },
        ),
        view(
            "b.bin",
            0,
            1024 * 1024,
            FileState::Queued {
                priority: Priority::new(0),
            },
        ),
        view(
            "c.bin",
            0,
            0,
            FileState::Done {
                elapsed: Duration::from_secs(1),
                bytes: 0,
            },
        ),
        view(
            "d.bin",
            0,
            0,
            FileState::Failed {
                attempts: 3,
                last_error: emuterra_transfer::engine::TransferError::Permanent("no".to_string()),
            },
        ),
    ];
    let rows = emuterra_ui::transfer_queue::rows_from_views(&views);
    assert_eq!(rows.len(), 4);
    assert!(
        rows[0].text().contains("1.0/4.0 MiB"),
        "the row shows the progress: {}",
        rows[0].text()
    );

    let counts = emuterra_ui::transfer_queue::aggregate(&rows, Duration::from_secs(2));
    assert_eq!(counts.active, 1);
    assert_eq!(counts.waiting, 1);
    assert_eq!(counts.done, 1);
    assert_eq!(counts.failed, 1);
    assert_eq!(counts.total(), 4, "every row is counted once");
    assert_eq!(counts.bytes_total, 5 * 1024 * 1024);

    let line = emuterra_ui::transfer_queue::aggregate_line(&counts, false);
    assert_eq!(line, "1 active · 1 waiting · 1 done · 1 failed");
    let with_speed = emuterra_ui::transfer_queue::aggregate_line(&counts, true);
    assert!(
        // 1 MiB over two seconds: the unit follows the number (512.0 KiB/s).
        with_speed.ends_with("KiB/s"),
        "the throughput is there when the setting asks for it: {with_speed}"
    );
}

/// Per-row samples remain monotonic and calculate speed and ETA from the same
/// engine snapshots that drive the progress bar.
#[test]
fn row_details_show_monotonic_bytes_speed_and_eta() {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow, TransferQueue};

    let mut queue = TransferQueue::new();
    let row = |done| QueueRow {
        id: 81,
        name: "large.bin".to_string(),
        done,
        total: 8 * 1024 * 1024,
        state: QueueState::Running,
        ascii: false,
        note: None,
        host: None,
        details: Some(QueueDetails::default()),
    };
    queue.merge(vec![row(1024)]);
    std::thread::sleep(Duration::from_millis(20));
    queue.merge(vec![row(2048)]);
    let details = queue.rows()[0]
        .details
        .as_ref()
        .expect("a running row has details");
    assert_eq!(queue.rows()[0].done, 2048);
    assert!(details.speed_bps > 0, "the row has a measured speed");
    assert!(details.eta_seconds.is_some(), "the row has an ETA");

    queue.merge(vec![row(1024)]);
    assert_eq!(
        queue.rows()[0].done,
        2048,
        "a stale snapshot cannot regress"
    );
}

/// A short transfer reports its average rate after it finishes.
#[test]
fn a_short_transfer_keeps_its_average_speed_and_duration() {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow, TransferQueue};

    let mut queue = TransferQueue::new();
    let row = |done, state| QueueRow {
        id: 93,
        name: "small.bin".to_string(),
        done,
        total: 3 * 1024 * 1024,
        state,
        ascii: false,
        note: None,
        host: None,
        details: Some(QueueDetails::default()),
    };
    queue.set_rows(vec![row(0, QueueState::Running)]);
    // The average speed is shown for a run of a second or more; a shorter run
    // says only how long it took (see the small-file tests below).
    std::thread::sleep(Duration::from_millis(1100));
    queue.merge(vec![row(3 * 1024 * 1024, QueueState::Done)]);

    let finished = &queue.rows()[0];
    let details = finished
        .details
        .clone()
        .expect("finished row keeps details");
    assert!(details.speed_bps > 0, "the 3 MiB / 1.1 s average is shown");
    assert!(
        finished.text().contains("done in"),
        "the duration remains visible"
    );
    assert!(
        finished.text().contains("MiB/s"),
        "the average speed remains visible"
    );
}

/// The aggregate reports live throughput while a transfer is running.
#[test]
fn the_running_aggregate_shows_throughput_by_default() {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow, TransferQueue};

    let mut queue = TransferQueue::new();
    let row = |done| QueueRow {
        id: 94,
        name: "upload.bin".to_string(),
        done,
        total: 3 * 1024 * 1024,
        state: QueueState::Running,
        ascii: false,
        note: None,
        host: None,
        details: Some(QueueDetails::default()),
    };
    queue.set_rows(vec![row(0)]);
    std::thread::sleep(Duration::from_millis(300));
    queue.merge(vec![row(3 * 1024 * 1024 / 2)]);

    let line = queue.aggregate_line(Duration::from_millis(300));
    assert!(
        line.contains("MiB/s"),
        "the running aggregate has a rate: {line}"
    );
}

/// A zero-length sample interval is safe and has no finite rate.
#[test]
fn zero_duration_has_no_division_by_zero() {
    assert_eq!(
        emuterra_ui::transfer_queue::average_speed(3 * 1024 * 1024, Duration::ZERO),
        0
    );
}

/// Cancelling **one** transfer leaves the others alone.
#[test]
fn cancel_one_leaves_the_others() {
    let mut tab = files_tab();
    select_two(&mut tab.local, "report.txt", "notes.md");
    let plan = tab.plan_copy(PaneSide::Local);
    assert_eq!(plan.len(), 2, "both rows are copied");
    tab.enqueue(plan);

    let note = tab.cancel_chosen(Some(0));
    assert!(note.contains("report.txt") || note.contains("notes.md"));
    let states: Vec<QueueState> = tab.queue.rows().iter().map(|row| row.state).collect();
    assert_eq!(
        states,
        vec![QueueState::Cancelled, QueueState::Queued],
        "the other transfer is exactly as it was"
    );
}

/// *"Cancel all"* **asks first** — and the second press does it.
#[test]
fn cancel_all_asks_first() {
    let mut tab = files_tab();
    select_two(&mut tab.local, "report.txt", "notes.md");
    let plan = tab.plan_copy(PaneSide::Local);
    tab.enqueue(plan);

    let (done, note) = tab.cancel_all();
    assert!(!done, "the first press does not cancel anything");
    assert!(
        note.contains("again"),
        "the note says what the second press will do: {note}"
    );
    assert!(
        tab.queue
            .rows()
            .iter()
            .all(|row| row.state == QueueState::Queued),
        "nothing was cancelled yet"
    );

    let (done, note) = tab.cancel_all();
    assert!(done, "the second press does it");
    assert!(
        tab.queue
            .rows()
            .iter()
            .all(|row| row.state == QueueState::Cancelled),
        "every transfer is cancelled: {note}"
    );
}

/// An existing file is decided by `sftp.copy_mode`.
#[test]
fn an_existing_file_asks_per_copy_mode() {
    // *prompt* asks, and it offers the three answers.
    assert_eq!(
        CopyMode::Prompt.answers(),
        vec![
            ConflictAnswer::Overwrite,
            ConflictAnswer::Skip,
            ConflictAnswer::Rename,
        ]
    );
    // The other modes ask nothing: they have one answer each.
    assert_eq!(
        CopyMode::Overwrite.answers(),
        vec![ConflictAnswer::Overwrite]
    );
    assert_eq!(CopyMode::Skip.answers(), vec![ConflictAnswer::Skip]);
    assert_eq!(CopyMode::Rename.answers(), vec![ConflictAnswer::Rename]);
}

/// The transfer-wide confirmation switch applies when the copy mode is prompt.
#[test]
fn disabling_transfer_overwrite_confirmation_uses_overwrite_as_the_default() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("transfer.confirm_before_overwrite", "false")
        .expect("the setting is in the schema");
    assert_eq!(
        CopyMode::from_settings(&settings),
        CopyMode::Overwrite,
        "the Files queue honors the transfer confirmation setting"
    );
}

/// The overwrite prompt offers **overwrite**, **skip** and **rename** — and
/// the decision each answer produces.
#[test]
fn the_overwrite_prompt_offers_overwrite_skip_and_rename() {
    let path = "/srv/report.txt";
    assert_eq!(
        decide_conflict(CopyMode::Prompt, ConflictAnswer::Overwrite, path),
        ConflictDecision::Overwrite
    );
    assert_eq!(
        decide_conflict(CopyMode::Prompt, ConflictAnswer::Skip, path),
        ConflictDecision::Skip
    );
    match decide_conflict(CopyMode::Prompt, ConflictAnswer::Rename, path) {
        ConflictDecision::Rename(name) => {
            assert_eq!(
                name, "/srv/report (1).txt",
                "the number is in front of the extension"
            );
            assert_ne!(name, path, "and it is not the file that was there");
        }
        other => panic!("a rename is a rename: {other:?}"),
    }
}

/// ASCII mode converts the line endings — **and says what it costs**.
#[test]
fn ascii_mode_converts_line_endings_and_says_so() {
    assert_eq!(to_unix_line_endings(b"a\r\nb\r\n"), b"a\nb\n");
    assert_eq!(to_dos_line_endings(b"a\nb\n"), b"a\r\nb\r\n");
    // A lone carriage return is a carriage return a program asked for.
    assert_eq!(to_dos_line_endings(b"a\rb"), b"a\rb");
    // And it is already CRLF: the conversion does not double it.
    assert_eq!(to_dos_line_endings(b"a\r\nb"), b"a\r\nb");

    assert_eq!(TransferMode::parse("ascii"), TransferMode::Ascii);
    assert_eq!(TransferMode::parse("binary"), TransferMode::Binary);
    assert!(
        TransferMode::Ascii.cost_note().is_some(),
        "the cost of the ASCII mode is said out loud"
    );
    assert!(
        TransferMode::Binary.cost_note().is_none(),
        "the binary mode costs nothing to say"
    );
}

/// The window offers the journal's tasks at start-up.
#[test]
fn the_window_offers_to_resume_the_journal_at_start() {
    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("id-1", "fixture", "root@192.0.2.10:22")
            .with_paths("/home/you/a.bin", "/srv/a.bin")
            .with_state(JournalState::Paused)
            .with_direction(TransferDirection::ToLocal),
    );
    journal.push(
        JournalTask::new("id-2", "fixture", "root@192.0.2.10:22")
            .with_paths("/home/you/b.bin", "/srv/b.bin")
            .with_state(JournalState::Done)
            .with_direction(TransferDirection::ToLocal),
    );

    let offer = resume_offer(&journal);
    assert_eq!(
        offer.len(),
        1,
        "only a resumable task is offered: {offer:?}"
    );
    assert!(
        offer[0].contains("a.bin"),
        "the offer names the file: {offer:?}"
    );
}

#[test]
fn the_resume_offer_deduplicates_identical_task_identity_and_paths() {
    let duplicate = JournalTask::new("id-1", "fixture", "root@192.0.2.10:22")
        .with_paths("/home/you/a.bin", "/srv/a.bin")
        .with_state(JournalState::Running)
        .with_direction(TransferDirection::ToLocal);
    let same_paths = JournalTask::new("old-id", "fixture", "root@192.0.2.10:22")
        .with_paths("/home/you/a.bin", "/srv/a.bin")
        .with_state(JournalState::Paused)
        .with_direction(TransferDirection::ToLocal);
    let mut journal = Journal::new();
    journal.push(duplicate.clone());
    journal.push(duplicate);
    journal.push(same_paths);

    let offer = emuterra_ui::transfer_queue::resume_offer_tasks(&journal);
    assert_eq!(offer.len(), 1, "same transfer is listed once: {offer:?}");
}

#[test]
fn choosing_a_resume_offer_selects_only_that_journal_task() {
    let mut tab =
        FilesTab::from_settings(&emuterra_ui::transfer_queue::FilesSettings::from_settings(
            &emuterra_session::Settings::default(),
        ));
    let first = JournalTask::new("shared-id", "host-a", "root@192.0.2.10:22")
        .with_paths("/home/you/a.bin", "/srv/a.bin")
        .with_state(JournalState::Running);
    let second = JournalTask::new("shared-id", "host-b", "root@192.0.2.11:22")
        .with_paths("/home/you/b.bin", "/srv/b.bin")
        .with_state(JournalState::Paused);
    tab.offer_tasks = vec![first, second];

    assert!(tab.select_resume_offer(1));
    assert_eq!(
        tab.selected_resume_offer().map(|task| (
            task.alias.as_str(),
            task.target.as_str(),
            task.remote.as_str()
        )),
        Some(("host-b", "root@192.0.2.11:22", "/srv/b.bin")),
        "the host-qualified selection disambiguates colliding task ids"
    );
    assert!(
        !tab.select_resume_offer(2),
        "out-of-range offers cannot be selected"
    );
    assert_eq!(
        tab.selected_resume_offer()
            .map(|task| (task.alias.as_str(), task.target.as_str())),
        Some(("host-b", "root@192.0.2.11:22"))
    );
}

/// **The row's answer overrides the global key, for that row only**.
///
/// With `sftp.copy_mode = prompt` every conflicting transfer asks, and the
/// answer is **that row's**: the global key is the **default** and not a
/// lock, so a person who answered one row has not answered the next one.
#[test]
fn the_rows_answer_is_its_own_and_the_next_row_still_asks() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    // The destination holds the name — so the transfer conflicts.
    let destination = emuterra_ui::transfer_queue::Destination {
        folder: "/srv/log".to_string(),
        names: vec!["report.txt".to_string(), "other.txt".to_string()],
    };
    let plan = vec![PlannedTransfer {
        source: "/home/you/report.txt".to_string(),
        destination: "/srv/log/report.txt".to_string(),
        is_folder: false,
        files: None,
    }];

    // The transfer asks: nothing goes. The mode is the **tab's own** — the
    // one the window passes — so the key is the **default** and not a lock.
    assert_eq!(tab.copy_mode, CopyMode::Prompt, "the default asks");
    let ready = tab.ask_conflicts(
        tab.copy_mode,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[7],
        &destination,
    );
    assert!(ready.is_empty(), "the row asks: {ready:?}");
    assert_eq!(tab.questions.len(), 1, "and the question is open");

    // The answer is **overwrite**, and it is **this row's**.
    let (transfer, _conflict) = tab
        .answer_question(7, ConflictAnswer::Overwrite)
        .expect("the answer sends the transfer");
    assert_eq!(
        transfer.destination, "/srv/log/report.txt",
        "an overwrite sends it as it is"
    );
    assert!(
        tab.questions.is_empty(),
        "the question is closed: {:?}",
        tab.questions
    );

    // And the **next** row still asks: the global key is the default and not
    // a lock.
    let plan = vec![PlannedTransfer {
        source: "/home/you/other.txt".to_string(),
        destination: "/srv/log/other.txt".to_string(),
        is_folder: false,
        files: None,
    }];
    let ready = tab.ask_conflicts(
        tab.copy_mode,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[8],
        &destination,
    );
    assert!(ready.is_empty(), "the next row asks too: {ready:?}");
    assert_eq!(
        tab.questions.len(),
        1,
        "the answered row did not answer the next one"
    );
}

/// A mode that is **not** `prompt` answers itself — and the transfer goes at
/// once, with no question anywhere.
#[test]
fn a_mode_that_is_not_prompt_answers_itself() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    let destination = emuterra_ui::transfer_queue::Destination {
        folder: "/srv/log".to_string(),
        names: vec!["report.txt".to_string()],
    };
    let plan = vec![PlannedTransfer {
        source: "/home/you/report.txt".to_string(),
        destination: "/srv/log/report.txt".to_string(),
        is_folder: false,
        files: None,
    }];

    let ready = tab.ask_conflicts(
        CopyMode::Skip,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[7],
        &destination,
    );
    assert!(ready.is_empty(), "a skip sends nothing: {ready:?}");
    assert!(tab.questions.is_empty(), "and it asks nothing");

    // A **rename** writes beside the destination, under another name.
    let plan = vec![PlannedTransfer {
        source: "/home/you/report.txt".to_string(),
        destination: "/srv/log/report.txt".to_string(),
        is_folder: false,
        files: None,
    }];
    let ready = tab.ask_conflicts(
        CopyMode::Rename,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[8],
        &destination,
    );
    assert_eq!(ready.len(), 1, "the transfer goes: {ready:?}");
    assert_eq!(
        ready[0].1.destination, "/srv/log/report (1).txt",
        "under another name"
    );
    assert!(tab.questions.is_empty(), "and it asks nothing");
}

/// **The resume offer is a start-up fact with no queue row**.
///
/// The offer is on the page's own bar and it is **not** a task in the queue:
/// a task that was running when the window was killed is offered, and the
/// program does not resume it for the person.
#[test]
fn the_resume_offer_is_on_the_pages_bar_and_is_not_a_queue_row() {
    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("id-1", "fixture", "root@192.0.2.10:22")
            .with_paths("/home/you/a.bin", "/srv/a.bin")
            .with_state(JournalState::Running)
            .with_direction(TransferDirection::ToLocal),
    );
    let offer = resume_offer(&journal);
    assert_eq!(offer.len(), 1, "the task is offered: {offer:?}");

    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    tab.offer = offer;
    let page = tab.page(Duration::from_secs(0), emuterra_ui::clock::offset_at(0));

    assert_eq!(page.offer.len(), 1, "the page's bar carries it");
    assert!(
        page.offer[0].contains("a.bin"),
        "and it names the file: {:?}",
        page.offer
    );
    assert!(
        page.queue.is_empty(),
        "and it is **not** a queue row: {:?}",
        page.queue
    );
}

/// **The question sees a file the pane does not show**.
///
/// The pane's rows are the **shown** ones, and a hidden file is not shown. A
/// question that asked about the pane's rows would not ask about a hidden
/// file — and the file would be replaced without anybody being asked.
#[test]
fn the_question_sees_a_file_the_pane_does_not_show() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    tab.remote.set_entries(vec![emuterra_ui::file_pane::Entry {
        name: ".hidden".to_string(),
        kind: emuterra_ui::file_pane::EntryKind::File,
        size: 0,
        modified: None,
        owner: None,
        hidden: false,
        permissions: None,
    }]);
    // The person turned the hidden files **off** (`sftp.hidden_files`), so
    // the pane does not show them.
    tab.remote.set_show_hidden(false);
    assert!(
        tab.remote
            .rows()
            .iter()
            .all(|row| row.entry.name != ".hidden"),
        "the pane does not show it: {:?}",
        tab.remote.rows()
    );
    assert!(
        tab.destination_remote()
            .names
            .contains(&".hidden".to_string()),
        "and the question sees it: {:?}",
        tab.destination_remote().names
    );

    // And a transfer of that name **asks**.
    let destination = tab.destination_remote();
    let plan = vec![PlannedTransfer {
        source: "/home/you/.hidden".to_string(),
        destination: "/srv/log/.hidden".to_string(),
        is_folder: false,
        files: None,
    }];
    let ready = tab.ask_conflicts(
        CopyMode::Prompt,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[9],
        &destination,
    );
    assert!(ready.is_empty(), "the hidden file asks too: {ready:?}");
    assert_eq!(tab.questions.len(), 1, "and the question is open");
    let mut same_batch = tab.questions[0].clone();
    same_batch.id = 10;
    tab.questions.push(same_batch);
    assert!(tab.toggle_apply_to_all(9));
    assert_eq!(tab.batch_question_ids(9), vec![9, 10]);
    assert!(tab.questions[0].apply_to_all);
}

#[test]
fn verifying_rows_show_a_separate_phase_and_rate_slot() {
    use emuterra_ui::transfer_queue::{rows_from_views, QueuePhase, QueueState};
    let mut task = view("verify.bin", 1024, 1024, FileState::Verifying);
    task.verification_done = 256;
    let rows = rows_from_views(&[task]);
    let row = &rows[0];
    let details = row.details.clone().expect("phase details are present");
    assert_eq!(row.state, QueueState::Verifying);
    assert_eq!(details.phase, QueuePhase::Verifying);
    assert_eq!((details.phase_done, details.phase_total), (256, 1024));
    assert_eq!(details.transfer_speed_bps, 0);
    assert_eq!(details.verification_speed_bps, 0);
    assert!(row.text().contains("verifying"));
}

/// The queue and `emt transfer ls` agree — the **journal** is the one
/// answer.
#[test]
fn the_queue_and_transfer_ls_agree() {
    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("id-1", "fixture", "root@192.0.2.10:22")
            .with_paths("/home/you/a.bin", "/srv/a.bin")
            .with_state(JournalState::Paused)
            .with_direction(TransferDirection::ToLocal),
    );

    // The window's own row says *paused* …
    let mut queue = TransferQueue::new();
    queue.push(QueueRow {
        id: 1,
        name: "a.bin".to_string(),
        done: 0,
        total: 1024,
        state: QueueState::Paused,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    assert_eq!(
        queue.rows()[0].state.label(),
        emuterra_session::tr!("transfer-queue.state.paused")
    );
    // The **English wording**, pinned literally — the catalogue lookup above
    // compares the window with the catalogue, and this line compares it with
    // the sentence the window drew before the catalogue existed.
    assert_eq!(
        queue.rows()[0].state.label(),
        "paused",
        "the English wording"
    );

    // … and the journal — the file the CLI's `transfer ls` reads — says
    // *paused* too.
    let task = journal.tasks().first().expect("the task");
    assert_eq!(task.state, JournalState::Paused);
    assert!(
        task.state.is_resumable(),
        "and it is offered for a resume, which is what `transfer resume` looks for"
    );
    assert_eq!(
        emuterra_ui::transfer_queue::queue_state(&FileState::Paused {
            done: 0,
            reason: "the person".to_string(),
        }),
        QueueState::Paused,
        "the queue's state and the journal's state are one answer"
    );
}

/// The **Files page** carries the two panes, the queue and the aggregate.
///
/// The **page** and not the panel: the panel is gone, and a test that still
/// read the panel would prove a window that is not there.
#[test]
fn the_files_page_shows_both_panes_and_the_queue() {
    let mut tab = files_tab();
    select(&mut tab.local, "report.txt");
    let plan = tab.plan_copy(PaneSide::Local);
    tab.enqueue(plan);

    let page = tab.page(Duration::from_secs(1), emuterra_ui::clock::offset_at(0));
    assert_eq!(
        page.local_path, "/home/you",
        "the local pane is named: {:?}",
        page.local_path
    );
    assert_eq!(
        page.remote_path, "/srv",
        "the remote pane is named: {:?}",
        page.remote_path
    );
    assert!(
        page.queue.iter().any(|row| row.name.contains("report.txt")),
        "the queue's row is there: {:?}",
        page.queue
    );
    assert!(
        page.aggregate.contains("active"),
        "and the aggregate line is there: {:?}",
        page.aggregate
    );
}

/// The local listing is read from the **folder** and not from the working
/// directory.
#[test]
fn the_local_listing_is_read_from_the_folder() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("a.txt"), b"x").expect("the file");
    std::fs::create_dir(dir.path().join("sub")).expect("the folder");

    let entries = local_entries(dir.path());
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"a.txt"), "{names:?}");
    assert!(names.contains(&"sub"), "{names:?}");
    assert!(
        entries
            .iter()
            .find(|entry| entry.name == "a.txt")
            .map(|entry| entry.size == 1)
            .unwrap_or(false),
        "and the size is the file's own"
    );
}

/// The plan of a copy is the **same plan** whichever pane it starts in.
#[test]
fn the_copy_goes_to_the_other_pane_whichever_pane_it_starts_in() {
    let mut tab = files_tab();
    tab.remote
        .set_entries(vec![emuterra_ui::file_pane::Entry::file("server.txt")]);
    select(&mut tab.remote, "server.txt");

    let plan = tab.plan_copy(PaneSide::Remote);
    assert_eq!(plan[0].source, "/srv/server.txt");
    assert_eq!(plan[0].destination, "/home/you/server.txt");
}

/// A planned transfer is a **value**, and the queue's row names it.
#[test]
fn a_planned_transfer_names_itself() {
    let transfer = PlannedTransfer {
        source: "/home/you/project".to_string(),
        destination: "/srv/project".to_string(),
        is_folder: true,
        files: Some(12),
    };
    assert_eq!(transfer.name(), "project");
    assert!(
        transfer.text().contains("12 files"),
        "the row says how many files the folder holds: {}",
        transfer.text()
    );
}

/// The **queue's rows and the CLI's `transfer ls`** say the same thing.
///
/// ## Why this is not a second copy of the state mapping
///
/// The two readers are the **product's own**: the window's rows are
/// [`resume_offer`] — the projection the Files tab and the resume offer read —
/// and the command's text is `emuterra_cli::cmd_transfer::output`, the function
/// `emt transfer ls` prints. The **one** journal file is written to a
/// temporary directory and read back by the command, so what is compared is
/// the window and the command line over one file and not two structs over one heap value.
#[test]
fn the_windows_queue_and_the_cli_transfer_ls_say_the_same_thing() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let journal_path = dir.path().join("transfers.json");
    let settings_path = dir.path().join("settings.toml");

    let mut journal = Journal::new();
    journal.push(
        JournalTask::new("paused.bin", "fixture", "tester@127.0.0.1:22")
            .with_paths("/home/you/paused.bin", "/srv/paused.bin")
            .with_source(4096, 0, 1024)
            .with_state(JournalState::Paused)
            .with_direction(TransferDirection::ToLocal),
    );
    journal.push(
        JournalTask::new("running.bin", "fixture", "tester@127.0.0.1:22")
            .with_paths("/home/you/running.bin", "/srv/running.bin")
            .with_source(8192, 0, 1024)
            .with_state(JournalState::Running)
            .with_direction(TransferDirection::ToLocal),
    );
    std::fs::write(
        &journal_path,
        journal.to_bytes().expect("the journal serialises"),
    )
    .expect("the journal is written");
    std::fs::write(
        &settings_path,
        format!(
            "transfer.journal_path = \"{}\"\n",
            journal_path.to_string_lossy().replace('\\', "/")
        ),
    )
    .expect("the settings");

    // The **command's** answer.
    let ctx = emuterra_cli::Ctx {
        settings_path: Some(settings_path),
        ..Default::default()
    };
    let out = emuterra_cli::cmd_transfer::output(&ctx, emuterra_cli::TransferAction::Ls);
    assert_eq!(out.code, 0, "transfer ls succeeded: {}", out.stderr);
    assert!(
        out.stdout.contains("paused.bin"),
        "the command names the paused task: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("running.bin"),
        "the command names the running one: {}",
        out.stdout
    );
    let paused_line = out
        .stdout
        .lines()
        .find(|line| line.contains("paused.bin"))
        .expect("the paused line");
    let running_line = out
        .stdout
        .lines()
        .find(|line| line.contains("running.bin"))
        .expect("the running line");
    assert!(
        paused_line.contains("paused"),
        "the paused line says paused: {paused_line}"
    );
    assert!(
        running_line.contains("running"),
        "the running line says running: {running_line}"
    );

    // The **window's** answer — the rows the Files tab's resume offer shows.
    let rows = resume_offer(&journal);
    assert_eq!(
        rows,
        vec![
            "paused.bin — paused".to_string(),
            "running.bin — was running".to_string(),
        ],
        "the window's rows name the same two files with the same two states"
    );
}

/// The **chosen** queue row survives the panel's rebuild.
///
/// The panel is rebuilt after every pause and resume, and the rebuilt list
/// started on its **first** row — so a person who clicked the second transfer
/// and pressed *Pause*, then *Resume*, resumed the **first** one. The sweep
/// saw it: *Pause* said `notes.md: paused` and *Resume* said `project: started
/// again`. The id is what survives the rebuild.
#[test]
fn the_chosen_queue_row_survives_a_rebuild() {
    let mut tab = files_tab();
    select(&mut tab.local, "report.txt");
    tab.enqueue(tab.plan_copy(PaneSide::Local));
    // The pane's cursor is a **delta** (`move_cursor`), so the row one above
    // the cursor is `-1`; `select` is written for a pane whose cursor is at
    // the top.
    tab.local.move_cursor(-1);
    assert_eq!(
        tab.local.cursor().map(|row| row.entry.name.as_str()),
        Some("notes.md"),
        "the cursor is on the second file"
    );
    tab.enqueue(tab.plan_copy(PaneSide::Local));
    assert_eq!(tab.queue.rows().len(), 2, "two transfers are queued");

    // The **second** row is the chosen one, as a click on it leaves it.
    let note = tab.pause_chosen(Some(1));
    assert!(
        note.contains("notes.md"),
        "the second row was paused: {note}"
    );
    assert_eq!(
        tab.queue.rows()[1].state,
        QueueState::Paused,
        "the second row is paused, and the first one is not"
    );
    assert_eq!(
        tab.queue.rows()[0].state,
        QueueState::Queued,
        "the first row waits"
    );

    // The rebuilt **page** still has the **second** row chosen: the next
    // button acts on the transfer the person clicked.
    //
    // The page and not the panel: the panel is gone, and the chosen row is
    // the **tab's** own fact (`FilesTab::chosen`) — the id, not the index.
    assert_eq!(
        tab.chosen,
        Some(tab.queue.rows()[1].id),
        "the chosen row is still the second one"
    );
    let page = tab.page(Duration::from_millis(1), emuterra_ui::clock::offset_at(0));
    assert_eq!(page.queue.len(), 2, "the page holds both rows");
    assert_eq!(
        page.queue[1].state,
        QueueState::Paused,
        "and the second one is the paused one"
    );
}

/// A **folder** that is there already is **merged**, not refused.
///
/// The folder's name is in the destination, and the copy is a **tree**: the
/// files that are only in the source are added, and the files that are on
/// **both** sides follow the person's own conflict choice. The **skip** is
/// that choice for the files that are on both sides — and it does **not**
/// throw the whole folder away.
#[test]
fn a_folder_that_is_there_already_is_merged_and_not_refused() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    // The destination holds the **folder** of the same name.
    let destination = emuterra_ui::transfer_queue::Destination {
        folder: "/srv".to_string(),
        names: vec!["docs".to_string()],
    };
    let plan = vec![PlannedTransfer {
        source: "/home/you/docs".to_string(),
        destination: "/srv/docs".to_string(),
        is_folder: true,
        files: None,
    }];

    // The **skip** mode: the folder still goes, and the rule says that the
    // files that are on both sides are left as they are.
    let ready = tab.ask_conflicts(
        CopyMode::Skip,
        emuterra_core::transfer::Direction::Upload,
        plan.clone(),
        &[7],
        &destination,
    );
    assert_eq!(ready.len(), 1, "the folder goes: {ready:?}");
    assert_eq!(
        ready[0].2,
        emuterra_ui::transfer_queue::ConflictRule::Skip,
        "and the files that are on both sides are left as they are"
    );
    assert_eq!(
        ready[0].1.destination, "/srv/docs",
        "the tree's root is the folder itself — that is the merge"
    );

    // The **overwrite** mode: the same folder, and the files that are on
    // both sides are the source's.
    let ready = tab.ask_conflicts(
        CopyMode::Overwrite,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[8],
        &destination,
    );
    assert_eq!(ready.len(), 1, "the folder goes: {ready:?}");
    assert_eq!(
        ready[0].2,
        emuterra_ui::transfer_queue::ConflictRule::Overwrite,
        "and the files that are on both sides are the source's"
    );
}

/// The **prompt** asks about the folder, and the answer is the **merge's**
/// rule.
///
/// The row's own question is asked — the one that is already there — and the
/// answer says what happens to the files that are on **both** sides: the
/// **overwrite** replaces them and the **skip** leaves them as they are.
#[test]
fn the_prompts_answer_is_the_merges_rule() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    let destination = emuterra_ui::transfer_queue::Destination {
        folder: "/srv".to_string(),
        names: vec!["docs".to_string()],
    };
    let plan = vec![PlannedTransfer {
        source: "/home/you/docs".to_string(),
        destination: "/srv/docs".to_string(),
        is_folder: true,
        files: None,
    }];

    let ready = tab.ask_conflicts(
        CopyMode::Prompt,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[7],
        &destination,
    );
    assert!(ready.is_empty(), "the row asks: {ready:?}");
    assert_eq!(tab.questions.len(), 1, "and the question is open");

    // The **overwrite**: the files that are on both sides are the source's.
    let (transfer, conflict) = tab
        .answer_question(7, ConflictAnswer::Overwrite)
        .expect("the answer sends the folder");
    assert_eq!(
        conflict,
        emuterra_ui::transfer_queue::ConflictRule::Overwrite,
        "the overwrite is the merge's rule"
    );
    assert_eq!(
        transfer.destination, "/srv/docs",
        "the tree's root is the folder itself"
    );

    // The **skip**: the folder still goes, and the files that are on both
    // sides are left as they are.
    let ready = tab.ask_conflicts(
        CopyMode::Prompt,
        emuterra_core::transfer::Direction::Upload,
        vec![PlannedTransfer {
            source: "/home/you/docs".to_string(),
            destination: "/srv/docs".to_string(),
            is_folder: true,
            files: None,
        }],
        &[8],
        &destination,
    );
    assert!(ready.is_empty(), "the row asks again: {ready:?}");
    let (transfer, conflict) = tab
        .answer_question(8, ConflictAnswer::Skip)
        .expect("the skip sends the folder too: the merge keeps the files that are there");
    assert_eq!(
        conflict,
        emuterra_ui::transfer_queue::ConflictRule::Skip,
        "the skip is the merge's rule"
    );
    assert_eq!(
        transfer.destination, "/srv/docs",
        "and the tree's root is still the folder itself"
    );
}

/// The row of a small file of a folder batch, finished in a blink.
fn small_row(
    done: u64,
    duration: Duration,
    number: usize,
) -> emuterra_ui::transfer_queue::QueueRow {
    use emuterra_ui::transfer_queue::{QueueDetails, QueueRow};
    QueueRow {
        id: 1,
        name: "e301531523bb105c.json".to_string(),
        done,
        total: done,
        state: QueueState::Done,
        ascii: false,
        note: None,
        host: Some("docker-dev".to_string()),
        details: Some(QueueDetails {
            file_number: Some(number),
            file_count: Some(7),
            speed_bps: done * 2,
            duration: Some(duration),
            ..QueueDetails::default()
        }),
    }
}

/// A small file is spelled in bytes, never as `0.0/0.0 MiB`.
#[test]
fn a_small_file_row_uses_an_adaptive_unit() {
    let text = small_row(2_300, Duration::from_millis(500), 3).text();
    assert!(text.contains("2.2/2.2 KiB"), "{text}");
    assert!(!text.contains("0.0/0.0"), "{text}");
    let tiny = small_row(300, Duration::from_millis(500), 3).text();
    assert!(tiny.contains("300/300 B"), "{tiny}");
}

/// A run under a second says how long it took, and no speed; "instant" is
/// not a word of the row.
#[test]
fn a_quick_finish_has_no_speed_and_no_instant() {
    let text = small_row(2_300, Duration::from_micros(300), 3).text();
    assert!(text.contains("done in under 0.1 s"), "{text}");
    assert!(!text.contains("instant") && !text.contains("/s"), "{text}");
    let half = small_row(2_300, Duration::from_millis(500), 3).text();
    assert!(
        half.contains("done in 0.5 s") && !half.contains("/s"),
        "{half}"
    );
}

/// A long run shows the average in an adaptive unit.
#[test]
fn a_long_finish_shows_the_speed_in_the_unit_it_reaches() {
    let text = small_row(4_096, Duration::from_secs(2), 3).text();
    assert!(text.contains("done in 2.0 s · 8.0 KiB/s"), "{text}");
}

/// A file of a batch says which file it is, as a position and not as a
/// count of finished files.
#[test]
fn a_batch_file_says_file_n_of_m() {
    let text = small_row(2_300, Duration::from_millis(500), 3).text();
    assert!(text.contains("file 3 of 7"), "{text}");
    assert!(!text.contains("3 of 7 files"), "{text}");
}

/// The **answer** of a rename skips the names the destination already holds
/// (CODE-B-3).
///
/// The row's question carries the destination, so the answer path asks the
/// folder the bytes land in — and not the local disk, which knows nothing
/// about a remote folder's names.
#[test]
fn a_rename_answer_skips_the_names_the_remote_folder_holds() {
    let settings = emuterra_session::Settings::default();
    let mut tab = FilesTab::from_settings(
        &emuterra_ui::transfer_queue::FilesSettings::from_settings(&settings),
    );
    let entry = |name: &str| emuterra_ui::file_pane::Entry {
        name: name.to_string(),
        kind: emuterra_ui::file_pane::EntryKind::File,
        size: 0,
        modified: None,
        owner: None,
        hidden: false,
        permissions: None,
    };
    tab.remote
        .set_entries(vec![entry("report.txt"), entry("report (1).txt")]);

    let destination = tab.destination_remote();
    let plan = vec![PlannedTransfer {
        source: "/home/you/report.txt".to_string(),
        destination: "/srv/log/report.txt".to_string(),
        is_folder: false,
        files: None,
    }];
    let ready = tab.ask_conflicts(
        CopyMode::Prompt,
        emuterra_core::transfer::Direction::Upload,
        plan,
        &[11],
        &destination,
    );
    assert!(ready.is_empty(), "the file that is there asks: {ready:?}");

    let (transfer, _rule) = tab
        .answer_question(11, ConflictAnswer::Rename)
        .expect("the answer plans the transfer");
    assert_eq!(
        transfer.destination, "/srv/log/report (2).txt",
        "the rename must not pick a name the remote folder already holds"
    );
}
