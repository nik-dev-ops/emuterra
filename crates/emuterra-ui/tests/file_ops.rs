//! The **file-operation panels**.
//!
//! ## What these tests prove
//!
//! * the **permission editor**'s boxes and its octal field are **one value**;
//! * the **delete** panel names the number of entries and *Cancel* is its
//!   default;
//! * the four one-sentence field descriptions are `Help` rows and the
//!   delete count sentence is not;
//! * a **rename** onto a name that is already there is refused — by the panel
//!   and by the server (the v3 `RENAME` does not overwrite);
//! * the **panel** and the **command line** change the same file the same way;
//! * the **symbolic** mode is `chmod(1)`'s — including a multi-letter `who`.
//!
//! ## Where the server is
//!
//! The **in-process SFTP server** of `emuterra-sshfs`, over an in-memory
//! channel (`tokio::io::duplex`): no host, no `~/.ssh` and no network beyond
//! the process. The windows' own panels are proved against **the same** server
//! the SFTP crate's own tests use.

use std::path::Path;

use emuterra_core::sftp::{
    DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, SftpDirectoryLister, SftpFault,
};
use emuterra_session::Settings;
use emuterra_sshfs::client::{ClientConfig, SftpClient};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_ui::file_ops_dialog::{
    chmod_panel, delete_panel, duplicate_panel, filter_panel, fold, move_panel, new_folder_panel,
    new_folder_target, properties_panel, rename_panel, rename_target, ChmodState, Properties,
    CANCEL, DELETE, MODE, NAME,
};
use emuterra_ui::modal::{Modal, ModalRow};
use tempfile::TempDir;
use tokio::io::DuplexStream;

/// The size of the in-memory channel the two ends talk over.
const CHANNEL: usize = 256 * 1024;

// ── the panel's own helpers ────────────────────────────────────────────────

/// The value of an input row.
fn field_value(panel: &Modal, key: &str) -> String {
    panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key: k, field, .. } if k == key => Some(field.value().to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

/// Writes into an input row.
fn set_field(panel: &mut Modal, key: &str, text: &str) {
    for row in &mut panel.rows {
        if let ModalRow::Input { key: k, field, .. } = row {
            if k == key {
                field.set_text(text);
            }
        }
    }
}

/// The value of a choice row.
fn choice(panel: &Modal, key: &str) -> Option<bool> {
    panel.rows.iter().find_map(|row| match row {
        ModalRow::Choice {
            key: k, selected, ..
        }
        | ModalRow::ChoiceColumn {
            key: k, selected, ..
        } if k == key => Some(*selected),
        _ => None,
    })
}

/// Turns a choice row on or off.
fn set_choice(panel: &mut Modal, key: &str, on: bool) {
    for row in &mut panel.rows {
        if let ModalRow::Choice {
            key: k, selected, ..
        }
        | ModalRow::ChoiceColumn {
            key: k, selected, ..
        } = row
        {
            if k == key {
                *selected = on;
            }
        }
    }
}

/// Every line of text the panel shows.
fn rows_text(panel: &Modal) -> String {
    panel
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Text(text) => Some(text.clone()),
            ModalRow::Heading(text) => Some(text.clone()),
            // A **labelled** row is text the panel shows too — read it with the
            // projection every other reader of a panel uses.
            ModalRow::Labelled { .. } => Some(row.text()),
            _ => None,
        })
        .collect::<Vec<String>>()
        .join(" ")
}

/// The buttons of the panel and which one is the **default**.
fn buttons(panel: &Modal) -> (Vec<String>, usize) {
    panel
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons { buttons, selected } => Some((
                buttons
                    .iter()
                    .map(|b| b.key.clone())
                    .collect::<Vec<String>>(),
                *selected,
            )),
            _ => None,
        })
        .expect("the panel has a buttons row")
}

// ── the fixture ────────────────────────────────────────────────────────────

/// A remote side over the in-process server, and the directory it serves.
struct Fixture {
    /// The remote side — the window's and the command line's operations.
    files: SftpDirectoryLister<DuplexStream>,
    /// The directory the server serves.
    root: TempDir,
}

impl Fixture {
    /// A fixture with one file, `a.txt`, of two bytes.
    fn with_a_file() -> Fixture {
        let fixture = Fixture::empty();
        std::fs::write(fixture.root.path().join("a.txt"), b"hi").expect("the file is written");
        fixture
    }

    /// A fixture with nothing in it.
    fn empty() -> Fixture {
        Fixture::with_faults(Faults::default())
    }

    /// A fixture over a server that **does not** offer `posix-rename`.
    ///
    /// The v3 `RENAME` refuses a target that is already there, and the
    /// OpenSSH extension overwrites it — so a server that does not offer the
    /// extension is the one that shows the v3 rule.
    fn v3() -> Fixture {
        Fixture::with_faults(Faults {
            no_posix_rename: true,
            ..Faults::default()
        })
    }

    /// A fixture over a server with these faults.
    fn with_faults(faults: Faults) -> Fixture {
        let root = tempfile::tempdir().expect("a temporary directory");
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let server = TestServer::new(root.path(), faults);
        let (client_side, server_side) = tokio::io::duplex(CHANNEL);
        runtime.spawn(server.serve(server_side));
        let (client, _version) = runtime.block_on(async {
            SftpClient::start(
                client_side,
                ClientConfig::from_settings(&Settings::default()),
            )
            .await
            .expect("the handshake works")
        });
        Fixture {
            files: SftpDirectoryLister::new(client, runtime),
            root,
        }
    }

    /// The path of a file in the served directory.
    fn path(&self, name: &str) -> String {
        format!("/{name}")
    }

    /// The mode of a file, as the server reports it.
    fn mode(&mut self, name: &str) -> u32 {
        self.files
            .stat(&self.path(name))
            .expect("the attributes")
            .permissions
            .unwrap_or(0)
            & 0o777
    }
}

// ── the tests ──────────────────────────────────────────────────────────────

/// The boxes and the octal field are **one value**.
#[test]
fn the_chmod_boxes_and_the_octal_field_agree() {
    let mut state = ChmodState::new(0o644, false);
    let mut panel = chmod_panel("/srv/logs/notes.txt", &state);

    // The field shows the octal of the mode, and the boxes are its bits.
    assert_eq!(field_value(&panel, MODE), "644");
    assert_eq!(choice(&panel, "u_read"), Some(true));
    assert_eq!(choice(&panel, "u_write"), Some(true));
    assert_eq!(choice(&panel, "u_execute"), Some(false));
    assert_eq!(choice(&panel, "o_execute"), Some(false));

    // A box that is ticked: the **octal field follows**.
    set_choice(&mut panel, "u_execute", true);
    fold(&mut state, &mut panel).expect("the fold");
    assert_eq!(state.mode(), 0o744, "the box is the mode");
    assert_eq!(
        field_value(&panel, MODE),
        "744",
        "the field follows the box — the panel shows one value"
    );

    // The octal field that is typed: the **boxes follow**.
    set_field(&mut panel, MODE, "755");
    fold(&mut state, &mut panel).expect("the fold");
    assert_eq!(state.mode(), 0o755);
    assert_eq!(choice(&panel, "u_execute"), Some(true));
    assert_eq!(choice(&panel, "g_execute"), Some(true));
    assert_eq!(choice(&panel, "o_write"), Some(false));

    // And back again: the boxes are the mode.
    set_choice(&mut panel, "o_write", true);
    fold(&mut state, &mut panel).expect("the fold");
    assert_eq!(state.mode(), 0o757);
    assert_eq!(field_value(&panel, MODE), "757");

    // A box that is **turned off**: the mode follows too.
    set_choice(&mut panel, "u_read", false);
    fold(&mut state, &mut panel).expect("the fold");
    assert_eq!(state.mode(), 0o357);
    assert_eq!(field_value(&panel, MODE), "357");
}

/// The delete panel asks the question with the count, names what goes, and
/// *Cancel* is its default.
#[test]
fn delete_names_the_count_and_cancel_is_the_default() {
    let panel = delete_panel(&[
        "/srv/log/a.txt".to_string(),
        "/srv/log/b.txt".to_string(),
        "/srv/log/c.txt".to_string(),
    ]);
    assert_eq!(panel.title, "Delete 3 files?");
    let text = rows_text(&panel);
    assert!(
        text.contains("a.txt") && text.contains("b.txt") && text.contains("c.txt"),
        "the panel must name what is about to be removed: {text}"
    );

    let (keys, selected) = buttons(&panel);
    assert_eq!(
        keys[selected], CANCEL,
        "the default button is Cancel — a stray `Enter` must not destroy anything"
    );
    assert_ne!(
        keys[0], CANCEL,
        "the delete is a button and not the default"
    );
    assert!(
        keys.contains(&DELETE.to_string()),
        "the panel has the delete button: {keys:?}"
    );
}

/// The body names up to eight entries, then *and N more*, and never
/// repeats the title's question.
#[test]
fn delete_names_eight_entries_then_says_and_more() {
    let names: Vec<String> = (1..=12).map(|i| format!("/srv/log/file-{i}.txt")).collect();
    let panel = delete_panel(&names);
    assert_eq!(panel.title, "Delete 12 files?");
    let text = rows_text(&panel);
    assert!(text.contains("file-1.txt"), "{text}");
    assert!(text.contains("file-8.txt"), "{text}");
    assert!(!text.contains("file-9.txt"), "only eight names: {text}");
    assert!(text.contains("and 4 more"), "{text}");
    assert!(
        !text.to_lowercase().contains("delete 12 files"),
        "the body never repeats the title: {text}"
    );
}

/// The four one-sentence field descriptions — rename, move,
/// duplicate and new folder — are `Help` rows, so the shared help toggle
/// hides them and each panel shrinks; the delete panel's count sentence is
/// the destructive confirmation itself and stays `Text`: a person deciding
/// whether to press *Delete* has to read **how many** entries it names with
/// the help off as well as on.
///
/// This is the assertion the conversion needs: `ModalRow::text` reads a
/// `Help` row exactly like a `Text` one, so every content test above stays
/// green even if a row silently reverts — and a reverted row no longer hides
/// with the help toggle, which is the whole point. The kind is
/// matched by the row's text, not by an ordinal.
#[test]
fn the_field_sentences_are_help_and_the_delete_count_is_not() {
    let kind_of = |panel: &Modal, needle: &str| -> Option<&'static str> {
        panel.rows.iter().find_map(|row| match row {
            ModalRow::Text(t) if t.contains(needle) => Some("Text"),
            ModalRow::Help(t) if t.contains(needle) => Some("Help"),
            _ => None,
        })
    };

    assert_eq!(
        kind_of(&rename_panel("report.txt"), "renamed in the folder"),
        Some("Help"),
        "the rename sentence explains the field: it hides with the help toggle"
    );
    assert_eq!(
        kind_of(&move_panel("/srv/logs/report.txt"), "Edit the path"),
        Some("Help"),
        "the move sentence explains how to edit the path: it hides with the toggle too"
    );
    assert_eq!(
        kind_of(&duplicate_panel("report copy.txt"), "copied on the server"),
        Some("Help"),
        "the duplicate sentence explains where the copy lands: it hides with the toggle"
    );
    assert_eq!(
        kind_of(&new_folder_panel(), "made in the folder"),
        Some("Help"),
        "the new-folder sentence explains where the folder is made: it hides with the toggle"
    );
    assert_eq!(
        kind_of(
            &delete_panel(&[
                "a.txt".to_string(),
                "b.txt".to_string(),
                "c.txt".to_string(),
            ]),
            "will be deleted"
        ),
        Some("Text"),
        "the names sentence is the confirmation the buttons answer — a reason the toggle \
         can hide is a reason that will not be read"
    );
}

/// Each small file form's hint stands under the field it explains.
#[test]
fn a_field_s_hint_stands_under_the_field() {
    for panel in [
        rename_panel("report.txt"),
        move_panel("/srv/logs/report.txt"),
        duplicate_panel("report copy.txt"),
        new_folder_panel(),
        filter_panel("txt"),
    ] {
        let input = panel
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Input { .. }))
            .unwrap_or_else(|| panic!("{}: a field", panel.title));
        let help = panel
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Help(_)))
            .unwrap_or_else(|| panic!("{}: a hint", panel.title));
        assert!(
            help > input,
            "{}: the hint at {help} stands above the field at {input}",
            panel.title
        );
    }
}

/// A rename onto a name that is already there is refused.
#[test]
fn rename_refuses_an_existing_name_on_v3() {
    // The **panel** refuses it before the server is asked.
    let refused = rename_target("/srv", "a.txt", "b.txt", &["b.txt".to_string()]);
    assert!(
        refused.is_err(),
        "the panel must refuse a name that is already there: {refused:?}"
    );

    // And the **server** refuses it too: the v3 `RENAME` does not overwrite.
    let mut fixture = Fixture::v3();
    std::fs::write(fixture.root.path().join("a.txt"), b"a").expect("the file");
    std::fs::write(fixture.root.path().join("b.txt"), b"b").expect("the file");
    let fault = fixture
        .files
        .rename(&fixture.path("a.txt"), &fixture.path("b.txt"))
        .expect_err("the v3 rename refuses an existing target");
    assert!(
        matches!(fault, SftpFault::Refused(_)),
        "the refusal is the server's own: {fault:?}"
    );
    // The file that was there is **untouched**.
    assert_eq!(
        std::fs::read_to_string(fixture.root.path().join("b.txt")).expect("the file"),
        "b",
        "a refused rename must not touch the target"
    );
}

/// The properties panel shows the owner, the size and the modified time.
#[test]
fn properties_show_owner_size_and_mtime() {
    let entry = RemoteEntry {
        name: "a.txt".to_string(),
        kind: RemoteEntryKind::File,
        size: 1234,
        modified: Some(1_700_000_000),
        uid: Some(1000),
        gid: Some(1000),
        permissions: Some(0o100_644),
        target: None,
    };
    let panel = properties_panel(&Properties::of(&entry));
    let text = rows_text(&panel);
    assert!(text.contains("1000:1000"), "the owner is shown: {text}");
    assert!(text.contains("1234"), "the size is shown: {text}");
    assert!(text.contains("2023"), "the modified time is shown: {text}");
    assert!(text.contains("a.txt"), "the name is shown: {text}");
}

/// The panel and the command line change the same file the same way.
#[test]
fn the_panel_and_the_cli_change_the_same_bytes() {
    let mut panel_side = Fixture::with_a_file();
    let mut cli_side = Fixture::with_a_file();

    // The **panel**: the boxes and the octal field are one value, and the
    // mode they hold is what the worker writes.
    let mut state = ChmodState::new(0o644, false);
    state.set_box("u_execute", true);
    assert_eq!(state.mode(), 0o744);
    panel_side
        .files
        .set_permissions(&panel_side.path("a.txt"), state.mode())
        .expect("the panel's chmod");

    // The **command line**: its own door to the **same** rule.
    let mode = emuterra_cli::cmd_sftp::chmod_permissions("u+x", 0o644, false)
        .expect("the command line's chmod");
    cli_side
        .files
        .set_permissions(&cli_side.path("a.txt"), mode)
        .expect("the command line's chmod");

    // The two sides agree.
    let panel_mode = panel_side.mode("a.txt");
    let cli_mode = cli_side.mode("a.txt");
    assert_eq!(panel_mode, cli_mode, "the panel and the CLI must agree");
    // **Both** doors asked for the same mode. This half is platform-free: the
    // mode is a number the protocol carries, and the two doors compute it
    // with one rule.
    assert_eq!(state.mode(), 0o744, "the mode the panel asked for");
    assert_eq!(mode, 0o744, "the mode the command line asked for");
    // What the server **stores** is the platform's own rule. On Unix that is
    // the bits the `SETSTAT` carried. A Windows file has no permission bits —
    // the read-only attribute is the whole of its mode — so its SFTP server
    // reports `0644` for a file whatever was asked, and the file is not
    // "made executable" by a number the platform cannot hold.
    #[cfg(unix)]
    assert_eq!(panel_mode, 0o744, "the mode the panel wrote");
    #[cfg(windows)]
    assert_eq!(
        panel_mode, 0o644,
        "a Windows file's mode is the platform's own: the read-only attribute is the \
         whole of it"
    );
}

/// The symbolic mode is `chmod(1)`'s.
#[test]
fn the_symbolic_mode_is_chmod_ones() {
    // A **multi-letter** `who` touches the user and the group — and not the
    // world.
    assert_eq!(
        emuterra_core::mode::parse_mode("ug=rw", 0o644, false).expect("the mode"),
        0o660,
        "`ug=rw` on a 0644 file gives 0660 — and not 0666"
    );
    assert_eq!(
        emuterra_cli::cmd_sftp::chmod_permissions("ug=rw", 0o644, false).expect("the mode"),
        0o660,
        "the command line and the panel share the rule"
    );
    // `go-w` never takes the **user's** write bit.
    assert_eq!(
        emuterra_core::mode::parse_mode("go-w", 0o644, false).expect("the mode"),
        0o644
    );
    // The octal form is base **eight**.
    assert_eq!(
        emuterra_core::mode::parse_mode("755", 0o644, false).expect("the mode"),
        0o755,
        "`chmod 755` means rwxr-xr-x"
    );
}

/// A new folder may not take a name that is already there.
#[test]
fn a_new_folder_may_not_take_a_name_that_is_there() {
    let refused = new_folder_target("/srv", "logs", &["logs".to_string()]);
    assert!(
        refused.is_err(),
        "the folder may not be made over another one: {refused:?}"
    );
    let empty = new_folder_target("/srv", "  ", &[]);
    assert!(empty.is_err(), "the name may not be empty");
    let ok = new_folder_target("/srv", "logs", &[]).expect("the name is free");
    assert_eq!(ok, "/srv/logs");
}

/// The path of a name in a directory is the **server's** path.
#[test]
fn the_remote_path_is_the_servers_own() {
    assert_eq!(
        emuterra_ui::file_ops_dialog::join_remote("/srv/log", "a.txt"),
        "/srv/log/a.txt"
    );
    assert_eq!(
        emuterra_ui::file_ops_dialog::join_remote("/srv/log/", "a.txt"),
        "/srv/log/a.txt"
    );
}

/// The name of the row the panel reads is the panel's own.
#[test]
fn the_name_row_is_the_panels_own() {
    assert_eq!(NAME, "name");
    assert_eq!(MODE, "mode");
}

/// The files of the fixture are the ones the server serves.
#[test]
fn the_fixture_serves_its_own_directory() {
    let mut fixture = Fixture::with_a_file();
    let listing = fixture.files.list("/").expect("the listing");
    let names: Vec<String> = listing.entries.iter().map(|e| e.name.clone()).collect();
    assert!(
        names.contains(&"a.txt".to_string()),
        "the fixture must really serve the directory: {names:?}"
    );
    assert!(
        Path::new(&fixture.root.path().join("a.txt")).exists(),
        "the file is on the disk the server serves"
    );
}

/// The permission editor is a **3 x 3 grid** - one line per
/// class, one column per permission - and not nine rows in one column. The three
/// boxes of a class stand on one line, left to right, and the classes under each
/// other.
#[test]
fn the_permission_boxes_are_a_three_by_three_grid() {
    use emuterra_ui::chrome::{self, ChromeConfig, Measurer};
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    let face = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let m = Measurer::new(&face, cfg.font_px);
    let panel = chmod_panel("/srv/logs/report.txt", &ChmodState::new(0o644, false));
    let l = chrome::layout((1280, 1000), &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    assert!(
        geo.two_column_choices,
        "the panel is wide enough for its columns"
    );
    let band_of = |key: &str| {
        let index = panel
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::ChoiceColumn { key: k, .. } if k == key))
            .unwrap_or_else(|| panic!("no box {key}"));
        chrome::modal_row_band(&geo, &cfg, &m, index).unwrap_or_else(|| panic!("no band {key}"))
    };
    for class in ["u", "g", "o"] {
        let read = band_of(&format!("{class}_read"));
        let write = band_of(&format!("{class}_write"));
        let execute = band_of(&format!("{class}_execute"));
        assert!((read.y - write.y).abs() < 0.5 && (write.y - execute.y).abs() < 0.5);
        assert!(read.x + read.w <= write.x + 0.5 && write.x + write.w <= execute.x + 0.5);
    }
    // The class stands in the label column of its own line: no row of its own.
    let leads: Vec<&str> = panel
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::ChoiceColumn { lead, .. } if !lead.is_empty() => Some(lead.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(leads, ["User", "Group", "Others"]);
    assert!(
        !panel
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Text(_))),
        "the class words are not lines of their own"
    );
    // Each class line has the pitch of a form row: the same distance as from the
    // last line to the Mode field's row, and the first box column starts where
    // the field's value column does.
    let mode_at = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { .. }))
        .expect("the mode field");
    let mode = chrome::modal_row_band(&geo, &cfg, &m, mode_at).expect("the mode row");
    let pitch = band_of("g_read").y - band_of("u_read").y;
    assert!(
        (pitch - (mode.y - band_of("o_read").y)).abs() < 1.0,
        "class lines have the form row pitch: {pitch} vs {}",
        mode.y - band_of("o_read").y
    );
    assert!(
        band_of("u_read").h >= 28.0 * cfg.scale,
        "a class line is a form row tall: {}",
        band_of("u_read").h
    );
    assert!(
        band_of("u_read").x - mode.x >= 160.0 * cfg.scale,
        "the boxes start at the value column: {} vs {}",
        band_of("u_read").x,
        mode.x
    );
    assert!(band_of("u_read").y < band_of("g_read").y);
    assert!(band_of("g_read").y < band_of("o_read").y);
    assert!(
        (band_of("u_read").x - band_of("o_read").x).abs() < 0.5,
        "the columns line up"
    );
}

/// A file-operation dialog runs on the host it was opened for, whichever host
/// is showing when it is answered.
#[test]
fn a_delete_answered_on_another_tab_reaches_its_own_host() {
    use crate::two_hosts::{a_window, files_row, wait_until, Host};
    use emuterra_ui::file_ops_dialog::DELETE;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let beta = Host::serve("beta", &["a.conf"]);
    let mut app = a_window(Settings::default(), &temp.path().join("cache"));

    alpha.connect(&mut app);
    files_row(&mut app, "alpha", "a.conf");
    app.sftp_select_all();
    app.sftp_delete();
    assert!(
        app.modal_lines().iter().any(|line| line.contains("alpha")),
        "the dialog names the host: {:?}",
        app.modal_lines()
    );

    beta.connect(&mut app);
    files_row(&mut app, "beta", "a.conf");
    assert!(app.file_ops_is_open(), "the dialog is still up");
    app.file_ops_button(DELETE, &[]);
    wait_until(&mut app, "nothing was deleted", |_| {
        !alpha.file("a.conf").exists() || !beta.file("a.conf").exists()
    });
    assert!(beta.file("a.conf").exists(), "beta's file was deleted");
}

/// A dialog whose session is gone says so and does nothing.
#[test]
fn a_delete_whose_session_is_gone_does_nothing() {
    use crate::two_hosts::{a_window, files_row, Host};
    use emuterra_ui::file_ops_dialog::DELETE;

    let temp = tempfile::tempdir().expect("temp");
    let alpha = Host::serve("alpha", &["a.conf"]);
    let beta = Host::serve("beta", &["a.conf"]);
    let mut app = a_window(Settings::default(), &temp.path().join("cache"));

    beta.connect(&mut app);
    alpha.connect(&mut app);
    let pane = app.active_pane_index().expect("the session's pane");
    files_row(&mut app, "alpha", "a.conf");
    app.sftp_select_all();
    app.sftp_delete();
    app.close_pane(pane);
    app.tick();
    app.file_ops_button(DELETE, &[]);
    assert!(app.note().contains("gone"), "{:?}", app.note());
    assert!(beta.file("a.conf").exists(), "beta's file was deleted");
    assert!(alpha.file("a.conf").exists());
}
