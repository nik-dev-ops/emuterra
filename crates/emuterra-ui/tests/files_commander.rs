//! The Files page as a **commander**: the command bar, the splitter, the
//! queue table's columns and batch rows, the sidebar's transfer line, and a
//! move that deletes its originals only after the copy.

use emuterra_session::Settings;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::{self, ChromeConfig, COMMAND_BAR};
use emuterra_ui::file_pane::Entry;
use emuterra_ui::transfer_queue::{FilesSettings, FilesTab, QueueDetails, QueueRow, QueueState};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn row(id: u64, name: &str, state: QueueState, done: u64, total: u64) -> QueueRow {
    QueueRow {
        id,
        name: name.to_string(),
        done,
        total,
        state,
        ascii: false,
        note: None,
        host: None,
        details: None,
    }
}

fn a_tab() -> FilesTab {
    let settings = FilesSettings::from_settings(&Settings::default());
    let mut tab = FilesTab::from_settings(&settings);
    tab.remote_available = true;
    tab.local
        .set_entries(vec![Entry::file("a.txt").with_size(1)]);
    tab.remote
        .set_entries(vec![Entry::file("b.txt").with_size(1)]);
    tab
}

fn layout_of(tab: &FilesTab, size: (u32, u32)) -> chrome::FilesPageLayout {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout(size, &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let page = tab.page(
        std::time::Duration::from_secs(0),
        emuterra_ui::clock::offset_at(0),
    );
    chrome::files_page_layout(l.terminal, &cfg, &m, &page)
}

#[test]
fn the_command_bar_stands_at_the_foot_and_compare_is_enabled_with_a_remote_pane() {
    let layout = layout_of(&a_tab(), (1200, 800));
    assert_eq!(layout.command_buttons.len(), COMMAND_BAR.len());
    let keys: Vec<_> = COMMAND_BAR.iter().map(|entry| entry.key).collect();
    assert_eq!(
        &keys[..7],
        &["F2", "F4", "F5", "F6", "F7", "F8", "Alt+Enter"]
    );
    for (_, band) in &layout.command_buttons {
        assert!(
            band.y >= layout.command_bar.y
                && band.y + band.h <= layout.command_bar.y + layout.command_bar.h + 0.5
        );
        assert!(band.y >= layout.page.y + layout.page.h - layout.command_bar.h - 0.5);
    }
    // The panes and the transfers stand above the bar.
    assert!(layout.transfers.y + layout.transfers.h <= layout.command_bar.y + 0.5);
    // Compare is now a real command (it was disabled with "comes in a later part"
    // until files-c5); like Copy it needs the remote pane.
    let compare = COMMAND_BAR
        .iter()
        .find(|e| e.tool == Some(chrome::FilesPageTool::Compare))
        .expect("compare");
    assert_eq!(compare.key, "Shift+F2");
    assert!(chrome::command_disabled_reason(compare, true).is_none());
    assert!(chrome::command_disabled_reason(compare, false).is_some());
    let copy = &COMMAND_BAR[2];
    assert!(chrome::command_disabled_reason(copy, true).is_none());
    assert!(
        chrome::command_disabled_reason(copy, false).is_some(),
        "copy needs the other pane"
    );
}

#[test]
fn the_splitter_follows_the_share_and_stays_between_the_panes() {
    let mut tab = a_tab();
    let even = layout_of(&tab, (1200, 800));
    assert!(
        (even.local.w - even.remote.w).abs() < 0.5,
        "an even split by default"
    );
    tab.split_permille = 300;
    let narrow = layout_of(&tab, (1200, 800));
    assert!(narrow.local.w < narrow.remote.w);
    assert!(
        (narrow.splitter.w - 4.0).abs() < 0.5,
        "four pixels wide at scale one"
    );
    assert!((narrow.splitter.x - (narrow.local.x + narrow.local.w)).abs() < 0.5);
    assert!((narrow.remote.x - (narrow.splitter.x + narrow.splitter.w)).abs() < 0.5);
}

#[test]
fn the_queue_height_follows_the_lines_and_the_table_has_seven_columns() {
    let mut tab = a_tab();
    for id in 0..8 {
        tab.queue
            .push(row(id + 1, "x.bin", QueueState::Queued, 0, 10));
    }
    let short = layout_of(&tab, (1400, 900));
    tab.queue_lines = 8;
    let tall = layout_of(&tab, (1400, 900));
    assert!(tall.transfers.h > short.transfers.h);
    assert_eq!(
        tall.queue_cols.len(),
        8,
        "Operation, Source, Destination, Transferred, Speed, Time left, Progress, Actions"
    );
    for pair in tall.queue_cols[..7].windows(2) {
        assert!(
            (pair[0].0 + pair[0].1 - pair[1].0).abs() < 0.5,
            "columns touch"
        );
    }
}

#[test]
fn a_closed_batch_is_one_row_and_an_opened_one_shows_its_files() {
    let batch = |id: u64, first: bool| {
        let mut r = row(id, &format!("f{id}.bin"), QueueState::Queued, 0, 10);
        r.details = Some(QueueDetails {
            group: Some(1),
            file_count: Some(3),
            file_number: Some(id as usize),
            ..QueueDetails::default()
        });
        let _ = first;
        r
    };
    let rows = vec![
        batch(1, true),
        batch(2, false),
        batch(3, false),
        row(9, "solo", QueueState::Queued, 0, 1),
    ];
    let closed = chrome::queue_visible_rows(&rows, &Default::default());
    assert_eq!(
        closed,
        vec![0, 3],
        "the batch is one row, then the single file"
    );
    let mut open = std::collections::BTreeSet::new();
    open.insert(1);
    assert_eq!(chrome::queue_visible_rows(&rows, &open), vec![0, 1, 2, 3]);
}

#[test]
fn the_sidebar_line_says_how_many_how_far_and_how_fast() {
    use emuterra_ui::app::sidebar_transfer_line;
    assert!(
        sidebar_transfer_line(&[]).is_none(),
        "nothing queued, no line"
    );
    assert!(
        sidebar_transfer_line(&[row(1, "a", QueueState::Done, 5, 5)]).is_none(),
        "a finished transfer is not a line"
    );
    let mut a = row(1, "a", QueueState::Running, 25, 100);
    a.details = Some(QueueDetails {
        speed_bps: 1024 * 1024,
        ..QueueDetails::default()
    });
    let b = row(2, "b", QueueState::Queued, 25, 100);
    let (text, share) = sidebar_transfer_line(&[a, b]).expect("a line");
    assert!((share - 0.25).abs() < 0.01);
    assert!(
        text.contains("2") && text.contains("25") && text.contains("MiB/s"),
        "{text}"
    );
}

#[test]
fn the_layout_is_remembered_in_the_state_file() {
    let mut state = emuterra_session::sftp_state::SftpState::default();
    assert!(state.is_empty());
    state.page_split = Some(350);
    state.page_queue_lines = Some(9);
    assert!(!state.is_empty());
    let text = serde_json::to_string(&state).expect("serialises");
    let back: emuterra_session::sftp_state::SftpState = serde_json::from_str(&text).expect("reads");
    assert_eq!(back.page_split, Some(350));
    assert_eq!(back.page_queue_lines, Some(9));
}

fn an_app() -> TerminalApp {
    let s = Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
}

/// A move deletes its originals **after** every copy is done, and keeps them
/// when a copy failed.
#[test]
fn a_move_deletes_the_originals_only_after_every_copy_is_done() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let one = dir.path().join("one.txt");
    let two = dir.path().join("two.txt");
    std::fs::write(&one, b"1").unwrap();
    std::fs::write(&two, b"2").unwrap();
    let originals = vec![
        one.to_string_lossy().into_owned(),
        two.to_string_lossy().into_owned(),
    ];

    let mut app = an_app();
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = dir.path().to_path_buf();
        tab.queue.push(row(1, "one.txt", QueueState::Running, 0, 1));
        tab.queue.push(row(2, "two.txt", QueueState::Queued, 0, 1));
    }
    let items: Vec<(u64, String)> = [1, 2].into_iter().zip(originals).collect();
    app.begin_local_move_for_test(items.clone());
    let arrived = |path: &std::path::Path| {
        vec![emuterra_core::transfer::CopiedFile {
            local: path.to_path_buf(),
            remote: String::new(),
            size: 1,
            mtime: 0,
        }]
    };

    // Nothing has arrived, and one of two is not enough.
    app.tick();
    assert!(one.exists() && two.exists());
    app.move_outcome(1, Ok(arrived(&one)));
    app.tick();
    assert!(
        one.exists() && two.exists(),
        "the originals wait for the last copy"
    );
    // Both arrived: both originals go.
    app.move_outcome(2, Ok(arrived(&two)));
    app.tick();
    // The removal runs off the window's thread.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while (one.exists() || two.exists()) && std::time::Instant::now() < deadline {
        app.drain_local_files();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        !one.exists() && !two.exists(),
        "the originals are deleted after the copies"
    );

    // A failed copy keeps the originals.
    std::fs::write(&one, b"1").unwrap();
    std::fs::write(&two, b"2").unwrap();
    app.begin_local_move_for_test(items);
    app.move_outcome(1, Ok(arrived(&one)));
    app.move_outcome(2, Err("two.txt: refused".to_string()));
    app.tick();
    assert!(
        one.exists() && two.exists(),
        "a failed copy keeps every original"
    );
}

#[test]
fn a_cut_path_keeps_its_file_name_whole() {
    let font = a_font();
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let path = "/srv/releases/2026/app-1.4.2.tar.gz";
    assert_eq!(chrome::ellipsize_path_keep_name(&m, path, 10_000.0), path);
    let room = m.width("/srv/re…/app-1.4.2.tar.gz");
    let cut = chrome::ellipsize_path_keep_name(&m, path, room);
    assert!(cut.ends_with("/app-1.4.2.tar.gz"), "{cut}");
    assert!(cut.contains('…') && m.width(&cut) <= room + 0.5, "{cut}");
}

#[test]
fn compare_marks_both_panes_and_counts_in_the_status_lines() {
    use emuterra_ui::transfer_queue::{CompareMark, PaneSide};
    let settings = FilesSettings::from_settings(&Settings::default());
    let mut tab = FilesTab::from_settings(&settings);
    tab.remote_available = true;
    let file = |name: &str, size: u64, at: i64| {
        let mut e = Entry::file(name).with_size(size);
        e.modified = Some(at);
        e
    };
    tab.local.set_entries(vec![
        file("same.txt", 5, 100),
        file("mine.txt", 1, 100),
        file("fresh.txt", 5, 300),
        file("stale.txt", 5, 100),
    ]);
    tab.remote.set_entries(vec![
        file("same.txt", 5, 100),
        file("yours.txt", 1, 100),
        file("fresh.txt", 5, 200),
        file("stale.txt", 5, 400),
    ]);
    let zone = emuterra_ui::clock::offset_at(0);
    let before = tab.page(std::time::Duration::ZERO, zone);
    assert!(before.local.iter().all(|r| r.mark.is_none()));
    assert!(before.local_compare.is_empty());

    tab.compare_panes();
    let page = tab.page(std::time::Duration::ZERO, zone);
    let mark = |rows: &[emuterra_ui::transfer_queue::FilesPageRow], name: &str| {
        rows.iter().find(|r| r.name == name).and_then(|r| r.mark)
    };
    assert_eq!(mark(&page.local, "same.txt"), None);
    assert_eq!(mark(&page.local, "mine.txt"), Some(CompareMark::Only));
    assert_eq!(mark(&page.remote, "yours.txt"), Some(CompareMark::Only));
    assert_eq!(mark(&page.local, "fresh.txt"), Some(CompareMark::Newer));
    assert_eq!(
        mark(&page.remote, "fresh.txt"),
        Some(CompareMark::Different)
    );
    assert_eq!(mark(&page.local, "stale.txt"), Some(CompareMark::Different));
    assert_eq!(mark(&page.remote, "stale.txt"), Some(CompareMark::Newer));
    assert_eq!(page.local_compare, "2 different · 1 only here");
    assert_eq!(page.remote_compare, "2 different · 1 only here");
    assert!(tab
        .compare
        .as_ref()
        .unwrap()
        .line(PaneSide::Local)
        .contains("only here"));

    // Another folder drops the marks; they are not shown for a folder they were
    // not made for.
    tab.remote_path = "/elsewhere".to_string();
    let moved = tab.page(std::time::Duration::ZERO, zone);
    assert!(moved.local.iter().all(|r| r.mark.is_none()));
    assert!(moved.local_compare.is_empty());
}
