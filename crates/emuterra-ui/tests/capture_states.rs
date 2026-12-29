//! The **modal-readability captures**' claims, as reachable states.
//!
//! ## What this file is, and what it is not
//!
//! The screenshots are taken by `ci/linux-capture.sh` through the
//! window's own `--demo-state` doors. A picture is evidence of the **pixels**; the
//! state behind it is a claim of its own, and these tests pin the claim: the panel
//! the Settings picture names shows **human labels** and the schema's own default
//! under each one, the Sessions drop-down is the window's own menu with its own
//! rows, the terminal menu and its syntax submenu open through the same doors the
//! picture's state uses, the split button opens the split menu, the grid of tiles
//! can be entered with one tab **excluded**, and twelve tabs overflow a 1200-px
//! strip so that both arrows exist.
//!
//! It is **not** a substitute for the capture: a test can prove the state is in the
//! window and cannot prove the panel was painted.

use std::io;

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::{ChromeConfig, RowKind, TreeRow};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

const WINDOW: (u32, u32) = (1200, 800);

/// A transport that accepts every byte and says nothing — the window these states
/// are built on needs a session, not a program.
struct Quiet;

impl Transport for Quiet {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The window the pictures are built on: one session, three example hosts, the
/// shipped chrome.
fn a_window() -> emuterra_ui::TerminalApp {
    let session = Session::from_transport(Box::new(Quiet), 80, 24);
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let rows = ["web-1", "db-1", "cache-1"]
        .into_iter()
        .map(|label| TreeRow {
            depth: 0,
            label: label.to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        })
        .collect();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(rows, "hosts".to_string());
    app.refresh_hits(WINDOW);
    app
}

/// The settings picture's claim: **human names and descriptions**, the schema's
/// `Default:` line, and the value column — on the Terminal category, which is the
/// one the capture opens (it has a number, a select and a text row).
#[test]
fn the_settings_picture_shows_human_names_descriptions_and_the_column() {
    let mut app = a_window();
    assert!(app.show_settings_page_section("Terminal"), "the page opens");
    assert!(
        app.settings_page_is_shown(),
        "the page's tab is in the strip"
    );
    let groups = app
        .settings_page()
        .rows("Terminal", &emuterra_session::Settings::default());
    let text: Vec<String> = groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| {
            format!(
                "{}\n{}\n{}",
                row.label,
                row.doc.unwrap_or(""),
                row.default_line()
            )
        })
        .collect();
    let joined = text.join("\n");
    assert!(
        joined.contains("Terminal padding"),
        "the human name of terminal.padding is a row: {joined}"
    );
    assert!(
        !joined.contains("terminal.padding:"),
        "the raw key is not the label: {joined}"
    );
    assert!(
        joined.contains("Default:"),
        "the default line is the short one: {joined}"
    );
    assert!(
        joined.contains("The margin around the grid"),
        "the schema's own description is under the name: {joined}"
    );
}

/// The settings picture's **file**: the About view names the settings file
/// the caller resolved, which is the capture's own file and not the person's
/// `settings.toml`.
///
/// The first take of the picture said *"writes nowhere — this window was built
/// without a settings file"*: `shell` read `--settings` and never handed the path
/// to the window. This pins the mechanism the fix uses — the page's About facts
/// are `with_about`'s, the same ones the Help panel draws.
#[test]
fn the_settings_page_names_the_file_the_capture_staged() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let file = dir.path().join("settings.toml");
    std::fs::write(&file, "schema = 1\n").expect("the staged file");
    let settings = emuterra_session::Settings::default();
    let paths = emuterra_session::Paths::resolve();
    let mut app = a_window().with_about(&settings, &paths);
    assert!(app.show_about(), "the Help page's About view opens");
    let said = format!("{:?}", app.about_facts());
    assert!(
        said.contains("settings.toml"),
        "the About view names the settings file: {said}"
    );
    // And the page writes the file it was given: one path, not a second one.
    let mut app = app.with_settings_path(file.clone());
    app.settings_page_mut()
        .pending
        .insert("ui.theme".to_string(), "dracula".to_string());
    assert!(app.settings_commit(), "the batch wrote the staged file");
    let on_disk = std::fs::read_to_string(&file).expect("the file was written");
    assert!(on_disk.contains("dracula"), "{on_disk}");
}

/// The Sessions picture's claim: the `Sessions` **label** opens the Sessions
/// **menu**, and its rows are the window's own.
#[test]
fn the_sessions_picture_is_the_window_s_own_drop_down() {
    let mut app = a_window();
    assert!(app.open_menu_bar("Sessions"), "the label opens its menu");
    assert_eq!(app.open_menu_label(), Some("Sessions"));
    let rows = app.open_menu_rows();
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert!(
        labels.contains(&"New session…"),
        "the menu's first row is there: {labels:?}"
    );
    assert!(
        labels.contains(&"Export sessions…"),
        "the menu's last row is there: {labels:?}"
    );
}

/// The context-menu and submenu pictures' claim: the terminal's menu opens at the
/// window's own terminal band, and the *Syntax highlighting* row opens the
/// submenu — both through the doors their states use.
#[test]
fn the_context_menu_and_its_submenu_open_at_the_window_s_own_band() {
    let mut app = a_window();
    let l = app.layout_for(WINDOW);
    let at = (
        l.terminal.x + l.terminal.w / 2.0,
        l.terminal.y + l.terminal.h / 2.0,
    );
    app.open_context_menu(at);
    let rows = app.context_menu().expect("the menu is open");
    assert!(
        rows.iter()
            .any(|row| emuterra_session::tr!(row.label_key) == "Syntax highlighting"),
        "the row the submenu hangs from is in the menu"
    );
    assert!(app.open_syntax_submenu(), "the submenu opens");
    assert!(
        app.syntax_submenu_is_open(),
        "the submenu is the window's state and not a second panel"
    );
}

/// The Split picture's claim: the toolbar's *Split* opens the **split menu**, and
/// its three split rows are the menu's own.
#[test]
fn the_split_picture_opens_the_split_menu() {
    let mut app = a_window();
    app.open_split_menu();
    let labels: Vec<String> = app
        .context_menu()
        .expect("the split menu is open")
        .iter()
        .map(|row| emuterra_session::tr!(row.label_key))
        .collect();
    for row in ["Split vertically", "Split horizontally", "Split into four"] {
        assert!(
            labels.iter().any(|label| label == row),
            "`{row}` is in the split menu: {labels:?}"
        );
    }
}

/// The MultiExec picture's claim: the grid opens through *MultiExec*, every tab
/// is selected, and a tab can be **excluded** — the unticked checkbox the picture
/// shows.
#[test]
fn the_multiexec_picture_has_an_excluded_tile() {
    let mut app = a_window();
    for _ in 0..4 {
        assert!(app.open_local_tab(), "a local tab opens");
    }
    assert!(app.tab_count() >= 5, "five session tabs");
    assert!(app.open_multi_exec(), "MultiExec opens the grid");
    assert!(app.in_tiles() && app.multi_exec(), "the grid and its mode");
    let selected = app.tab_count();
    assert!(selected >= 5);
    assert_eq!(
        app.toggle_broadcast_tab(2),
        Some(false),
        "the third tab is excluded"
    );
    assert!(
        !app.broadcast_tab_selected(2),
        "the excluded tab is not ticked"
    );
    assert!(
        app.tile_page_tabs().len() >= 5,
        "the grid shows the five tabs on one page"
    );
}

/// The 12-tab picture's claim: twelve tabs overflow a 1200-px strip, so **both**
/// arrows are targets, and stepping the strip keeps every tab reachable.
///
/// Unix-only because the tabs are real local shells: the claim is about the
/// strip's arithmetic, and a Windows CI job should not pay for twelve `cmd.exe`
/// processes to prove it.
#[cfg(unix)]
#[test]
fn twelve_tabs_overflow_the_strip_and_both_arrows_exist() {
    let mut app = a_window();
    for _ in 0..11 {
        assert!(app.open_local_tab(), "a local tab opens");
    }
    assert_eq!(
        app.tab_count(),
        13,
        "twelve session tabs and the pinned Home tab"
    );
    assert!(app.select_tab(6), "a middle tab is the active one");
    let map = app.refresh_hits(WINDOW);
    assert!(
        map.tab_scroll_left.is_some(),
        "the strip has hidden tabs on the left, so the left arrow is a target"
    );
    assert!(
        map.tab_scroll_right.is_some(),
        "the strip has hidden tabs on the right, so the right arrow is a target"
    );
    assert!(app.scroll_tabs_by(-1), "the strip steps left");
}

/// Every state the capture script names is a state the window accepts by name —
/// an unknown name is a message and not a silently ordinary window.
#[test]
fn every_capture_state_is_one_the_window_knows() {
    for name in [
        "settings",
        "menu-sessions",
        "context-menu",
        "submenu",
        "modal-dragged",
        "tiles-multiexec",
        "tiles-ssh-4",
        "tabs-12",
        "tab-color-menu",
        "typed-ssh-offer",
        "copy-limit-panel",
        "host-key-changed",
        "dropped-ssh",
        "undo-toast",
        "reopen-closed-tab",
        "split-menu",
        "sftp-download",
    ] {
        let app = a_window().with_demo_state(name);
        // The names are validated by the example's parser and applied by the
        // window; here the claim is that the builder takes every one of them and
        // that the window keeps it as the pending state it will try.
        assert!(
            app.pending_demo_state() == Some(name),
            "`{name}` is the window's pending state"
        );
    }
}

#[test]
fn a_dropped_ssh_capture_uses_a_disconnected_remote_placeholder_with_reconnect() {
    let mut app = a_window().with_demo_state("dropped-ssh");
    app.perf.record_frame(std::time::Duration::from_millis(1));
    assert!(
        app.apply_pending_demo_state(),
        "the dropped SSH demo state was not applied"
    );
    let tab = app
        .tab_titles()
        .into_iter()
        .find(|tab| tab.title == "demo-host")
        .expect("the fictional remote tab is present");
    assert_eq!(tab.kind, emuterra_ui::chrome::SessionKind::Remote);
    assert!(!tab.connected, "the demo pane depicts a dropped session");
    assert!(
        app.pane_contains(1, "Reconnect"),
        "the disconnected pane draws its Reconnect button"
    );
}

/// **The `settings` state opens the page on *Terminal***.
///
/// The state is the capture script's name, and its picture is the page — so the
/// state must open the page, on the category with 94 keys, and not the panel the
/// slice is retiring. The claim is asked through the window's **own** dispatch
/// ([`TerminalApp::apply_pending_demo_state`]), which is the one the capture
/// drives, so a state that opens something else is caught here and not in a
/// picture nobody compares.
#[test]
fn the_settings_state_opens_the_page_on_terminal() {
    let mut app = a_window().with_demo_state("settings");
    // The state applies on the tick after the window's first frame.
    app.perf.record_frame(std::time::Duration::from_millis(1));
    assert!(
        app.apply_pending_demo_state(),
        "the `settings` state was not applied"
    );
    assert!(
        app.settings_page_is_shown(),
        "the `settings` state did not open the page"
    );
    assert_eq!(
        emuterra_session::sections::SECTIONS[app.settings_page().category],
        "Terminal",
        "the picture is of *Terminal*, the category with 94 keys"
    );
    assert!(
        !app.modal_is_open(),
        "the state opened a panel as well as the page"
    );
}

/// **The `copy-limit-panel` state opens the large-copy panel**.
///
/// The panel has **no door of its own** in the window — it appears after a copy
/// that is over the limit — so the capture reaches it through the window's own
/// **demo state**, and the state must open **that** panel: the one whose title
/// names the goal and the subject, whose only explanation is the size, and
/// whose **Cancel is the default**.
#[test]
fn the_copy_limit_panel_state_opens_the_large_copy_panel() {
    let mut app = a_window().with_demo_state("copy-limit-panel");
    app.perf.record_frame(std::time::Duration::from_millis(1));
    assert!(
        app.apply_pending_demo_state(),
        "the `copy-limit-panel` state was not applied"
    );
    assert!(app.modal_is_open(), "the state opened no panel");
    let title = app.modal_title().to_string();
    assert_eq!(
        title,
        emuterra_session::tr!("copy-limit.title"),
        "the panel is not the large-copy panel"
    );
    // **One** explanation and the foot — no repeated heading. The size
    // sentence is long enough to be the panel's **intro line** (the
    // constructor's own rule), so it is a `Help` row and not a `Text` one.
    let rows = app.modal_rows().to_vec();
    let explanations: Vec<String> = rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Text(text)
            | emuterra_ui::modal::ModalRow::Help(text)
            | emuterra_ui::modal::ModalRow::InfoBar { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        explanations.len(),
        1,
        "the panel carries one explanation and not a heading: {explanations:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row, emuterra_ui::modal::ModalRow::Heading(_))),
        "the panel repeats its title as a heading"
    );
    // And **Cancel is the default**: a stray `Enter` must not put a hundred
    // megabytes on the clipboard.
    assert_eq!(
        app.modal_default_button().as_deref(),
        Some("cancel"),
        "the panel's default is not Cancel"
    );
}

/// **The `modal-dragged` state drags a modal that still exists**.
///
/// The state used the settings **panel** to show a dragged modal, and the panel is
/// being retired — so the state names the modal that still exists. A state that
/// photographed the panel would be a picture of a surface the product no longer
/// has.
///
/// The **Keybindings panel** is a **page** now, so the state drags the **key
/// generator** — the modal that still exists — for the same reason.
#[test]
fn the_modal_dragged_state_drags_a_modal_that_exists() {
    let mut app = a_window().with_demo_state("modal-dragged");
    app.perf.record_frame(std::time::Duration::from_millis(1));
    // The state opens the panel on one attempt and writes the origin on the next,
    // so the picture is of a **dragged** panel and not a centred one.
    assert!(
        !app.apply_pending_demo_state(),
        "the first attempt placed the panel and the origin in one frame"
    );
    assert!(
        app.apply_pending_demo_state(),
        "the state was never applied"
    );
    assert!(
        app.modal_is_open(),
        "the dragged modal is not on the screen"
    );
    assert_eq!(
        app.modal_origin(),
        Some((72.0, 56.0)),
        "the panel is dragged to the state's own origin"
    );
}

/// The **presented capture's handshake**: the window reads
/// the request from the directory it was *given*, answers an id once, and an
/// ordinary window — one that was never armed — reads no file at all.
///
/// ## Why this is a test and not only part of the capture
///
/// The capture itself needs a device, a desktop and a second camera, so it cannot
/// run in a suite. What can run here is the **half that is arithmetic**: which
/// directory is asked about, and which ask counts as answered. A handshake that
/// read the person's own home directory, or that answered the same request on every
/// frame for the rest of the session, would still produce two pictures — of slightly
/// different moments — and the row's claim would be quietly false.
#[test]
fn the_presented_capture_answers_only_the_request_in_the_directory_it_was_given() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let at = dir.path();

    // An ordinary window is not being photographed: it fixes no clock and it reads
    // no file, whatever is lying around in some directory.
    let plain = a_window();
    assert!(
        !plain.capturing_a_picture(),
        "a window nobody armed is not a capture"
    );
    std::fs::write(at.join(emuterra_ui::capture::READBACK_REQUEST_FILE), "11\n")
        .expect("a request stands in the directory");
    assert_eq!(
        plain.readback_request(),
        None,
        "and it does not answer a request it was never pointed at"
    );

    // Armed, the same directory's request is the window's business.
    let app = a_window().capturing_readback(at.to_path_buf());
    assert!(
        app.capturing_a_picture(),
        "armed, the window is being photographed — and its status strip's clock is \
         the capture's own, which is what makes two pictures milliseconds apart alike"
    );
    assert_eq!(
        app.readback_request(),
        Some((at.to_path_buf(), 11)),
        "the ask is seen, with the directory it came from"
    );

    // The answer closes the ask: the same id is not photographed again.
    let pixels = vec![0_u8; 2 * 2 * 4];
    emuterra_ui::capture::answer_readback_request(at, 11, 2, 2, &pixels)
        .expect("the frame is answered");
    assert_eq!(
        app.readback_request(),
        None,
        "one request, one frame — or the capture would be a movie and the diff a lie"
    );

    // A new id is a new ask, and the driver may ask as often as it wants.
    std::fs::write(at.join(emuterra_ui::capture::READBACK_REQUEST_FILE), "12\n")
        .expect("the second request is written");
    assert_eq!(
        app.readback_request().map(|(_, id)| id),
        Some(12),
        "the second ask is seen over the first answer"
    );
}

/// Every `panel-*` demo state opens its panel with its kind, and the list
/// covers every panel the states name.
#[test]
fn every_panel_demo_state_opens_its_panel() {
    use emuterra_ui::modal::PanelKind;
    use PanelKind::*;
    let expected: &[(&str, PanelKind)] = &[
        ("panel-paste-risk", Confirm),
        ("panel-osc52", Prompt),
        ("panel-kbdint", Prompt),
        ("panel-password", Prompt),
        ("panel-passphrase", Prompt),
        ("panel-vault", Prompt),
        ("panel-secret", Prompt),
        ("panel-sudo", Prompt),
        ("panel-agent-forward", Prompt),
        ("panel-agent-add-key", Prompt),
        ("panel-ai-confirm", Prompt),
        ("panel-ai-confirm-rule", Prompt),
        ("panel-ai-edit", SmallForm),
        ("panel-host-key-unknown", Prompt),
        ("panel-host-key-changed", Prompt),
        ("panel-close-confirm", Confirm),
        ("panel-typed-ssh-offer", Confirm),
        ("panel-tunnel-add", Editor),
        ("panel-tunnel-delete", Confirm),
        ("panel-tunnel-conflict", Confirm),
        ("panel-keybinding-reset", Confirm),
        ("panel-tree-delete", Confirm),
        ("panel-tree-rename", SmallForm),
        ("panel-tree-new-folder", SmallForm),
        ("panel-transfer-confirm", Confirm),
        ("panel-file-conflict", Confirm),
        ("panel-file-delete", Confirm),
        ("panel-file-rename", SmallForm),
        ("panel-file-new-folder", SmallForm),
        ("panel-file-chmod", SmallForm),
        ("panel-file-move", SmallForm),
        ("panel-drop-upload", Confirm),
        ("panel-copy-large", Confirm),
        ("panel-macro-record", SmallForm),
        ("panel-macro-name", SmallForm),
        ("panel-macro-steps", Editor),
        ("panel-macro-export", SmallForm),
        ("panel-move-to-window", SmallForm),
        ("panel-split-bookmark", SmallForm),
        ("panel-host-picker", Manager),
        ("panel-preset-save", SmallForm),
        ("panel-preset-new-host", SmallForm),
        ("panel-keygen", SmallForm),
        ("panel-connect-new", Editor),
        ("panel-connect-edit", Editor),
        ("panel-sheet-basic", Editor),
        ("panel-sheet-advanced", Editor),
        ("panel-sheet-terminal", Editor),
        ("panel-sheet-keys", Editor),
        ("panel-sheet-note", Editor),
        ("panel-sheet-config-basic", Editor),
        ("panel-sheet-config-advanced", Editor),
        ("panel-sheet-config-terminal", Editor),
        ("panel-sheet-config-keys", Editor),
        ("panel-sheet-config-note", Editor),
        ("panel-syntax-editor", Editor),
        ("panel-rotate", Wizard),
        ("panel-rotate-long", Wizard),
        ("panel-rotate-open", Wizard),
        ("panel-rotate-progress", Wizard),
        ("panel-key-batch", Wizard),
        ("panel-folder-key", Wizard),
        ("panel-parallel-form", Wizard),
        ("panel-parallel-results", Wizard),
        ("panel-parallel-output", Wizard),
        ("panel-sync", Wizard),
        ("panel-diff", Info),
        ("panel-import-source", Manager),
        ("panel-import-list", Wizard),
        ("panel-export", Wizard),
        ("panel-shell-integration", Wizard),
        ("panel-update-none", Wizard),
        ("panel-update-available", Wizard),
        ("panel-update-install", Confirm),
        ("panel-remote-keys", Manager),
        ("panel-remote-keys-empty", Manager),
        ("panel-remote-keys-add", Manager),
        ("panel-remote-keys-confirm", Confirm),
        ("panel-remote-keys-folder-setup", Wizard),
        ("panel-remote-keys-folder-preview", Wizard),
        ("panel-remote-keys-folder-done", Wizard),
        ("panel-remote-keys-error", Manager),
        ("panel-mcp-activity", Manager),
        ("panel-status-messages", Manager),
        ("panel-licences", Info),
        ("panel-crash-report", Info),
    ];
    let names = emuterra_ui::TerminalApp::panel_demo_state_names();
    for (name, kind) in expected {
        assert!(names.contains(name), "the state list lacks `{name}`");
        let mut app = a_window().with_demo_state(*name);
        app.perf.record_frame(std::time::Duration::from_millis(1));
        let mut applied = false;
        for _ in 0..4 {
            if app.apply_pending_demo_state() {
                applied = true;
                break;
            }
        }
        assert!(applied, "`{name}` did not apply");
        assert!(app.modal_is_open(), "`{name}` opened no panel");
        assert_eq!(
            app.modal_kind(),
            Some(*kind),
            "`{name}` opened the wrong kind (title {:?})",
            app.modal_title()
        );
    }
    assert_eq!(
        names.len(),
        expected.len(),
        "a panel state exists without a row in the table"
    );
}

/// A window may be resized only where more room
/// helps — a table, a list or a multi-line field. A kind that *allows* a
/// resize is not a reason: a window with nothing that grows gets no maximise
/// button, and every panel state is walked here.
#[test]
fn only_a_panel_with_something_that_grows_is_resizable() {
    use emuterra_ui::modal::ModalRow;
    let mut offenders = Vec::new();
    for name in emuterra_ui::TerminalApp::panel_demo_state_names() {
        let mut app = a_window().with_demo_state(*name);
        app.perf.record_frame(std::time::Duration::from_millis(1));
        let mut applied = false;
        for _ in 0..4 {
            if app.apply_pending_demo_state() {
                applied = true;
                break;
            }
        }
        assert!(applied, "`{name}` did not apply");
        let grows = app.modal_rows().iter().any(|row| match row {
            ModalRow::List { .. } | ModalRow::ColumnHeader(_) => true,
            ModalRow::Input { field, .. } => field.is_multiline(),
            _ => false,
        });
        if app.modal_is_resizable() == Some(true) && !grows {
            offenders.push(*name);
        }
    }
    assert!(
        offenders.is_empty(),
        "these panels are resizable with nothing that grows: {offenders:?}"
    );
}

/// *New session* has no table, list or multi-line field, so its window
/// is fixed. (*Edit session* has the Note field and is resizable: that is
/// proved with a real bookmark in `language/edit_session_window.rs`; this
/// bare window has no host source.)
#[test]
fn new_session_has_nothing_that_grows_and_is_fixed() {
    let mut app = a_window().with_demo_state("panel-connect-new");
    app.perf.record_frame(std::time::Duration::from_millis(1));
    let mut applied = false;
    for _ in 0..4 {
        if app.apply_pending_demo_state() {
            applied = true;
            break;
        }
    }
    assert!(applied, "the state did not apply");
    assert_eq!(app.modal_is_resizable(), Some(false));
}

/// The macro **name** panel is a single-field form, so it
/// is the small-form size like *Record macro* — not a 776 px editor.
#[test]
fn the_macro_name_panel_is_a_small_form() {
    use emuterra_ui::modal::PanelKind;
    let mut app = a_window().with_demo_state("panel-macro-name");
    app.perf.record_frame(std::time::Duration::from_millis(1));
    let mut applied = false;
    for _ in 0..4 {
        if app.apply_pending_demo_state() {
            applied = true;
            break;
        }
    }
    assert!(applied, "the state did not apply");
    assert_eq!(app.modal_kind(), Some(PanelKind::SmallForm));
    assert_eq!(app.modal_is_resizable(), Some(false));
}

/// Type roles and edges, walked over **every** panel state: nothing is
/// painted past the dialog's content rect, no fact stands in the help role,
/// and a disclosure body is indented under its header. Every expander is
/// opened first, so the closed state cannot hide a violation.
#[test]
fn every_panel_state_keeps_to_the_type_roles_and_the_edges() {
    use emuterra_session::Settings;
    use emuterra_termgpu::pipeline::Chrome;
    use emuterra_ui::chrome::{self, Band, DialogFacts, DialogInteraction, Measurer};
    use emuterra_ui::modal::ModalRow;

    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let mut problems: Vec<String> = Vec::new();
    let mut role_of: Vec<(String, String, emuterra_termgpu::pipeline::FaceId, f32)> = Vec::new();
    for name in emuterra_ui::TerminalApp::panel_demo_state_names() {
        let mut app = a_window().with_demo_state(*name);
        app.perf.record_frame(std::time::Duration::from_millis(1));
        let mut applied = false;
        for _ in 0..4 {
            if app.apply_pending_demo_state() {
                applied = true;
                break;
            }
        }
        assert!(applied, "`{name}` did not apply");
        let (Some(mut modal), Some(kind)) = (app.modal_snapshot(), app.modal_kind()) else {
            continue;
        };
        for at in (0..modal.rows.len()).rev() {
            if matches!(modal.rows[at], ModalRow::Expander { open: false, .. }) {
                modal.toggle_expander(at);
            }
        }
        // A help line is the explanation of a control: it must not stand
        // right after a fact row (text, label/value, code, heading). The
        // first row may be the panel's description line.
        for at in 0..modal.rows.len() {
            let fact = |row: Option<&ModalRow>| {
                matches!(
                    row,
                    Some(ModalRow::Text(_) | ModalRow::Labelled { .. } | ModalRow::Code(_))
                )
            };
            // A help line standing between facts (or right before them) is a
            // fact drawn in the help role: the old Rotate form's key path.
            if matches!(modal.rows[at], ModalRow::Help(_))
                && ((at > 0 && fact(modal.rows.get(at - 1)))
                    || (at == 0
                        && matches!(modal.rows.get(1), Some(ModalRow::Labelled { .. }))
                        && modal.rows[0].text().contains(": ")
                        && !modal.rows[0].text().ends_with('.')))
            {
                problems.push(format!(
                    "`{name}`: help-role text at row {at} stands next to a fact row: {:?}",
                    modal.rows.iter().map(|r| r.text()).collect::<Vec<_>>()
                ));
            }
        }
        // Bare fact lines. Before the first control, a body line that states
        // a fact (no sentence punctuation at its end) must be a label/value
        // row; and no text row may be an inline "label: value" pair.
        let first_control = modal.rows.iter().position(|r| r.focusable());
        for (at, row) in modal.rows.iter().enumerate() {
            let (ModalRow::Text(text) | ModalRow::Heading(text)) = row else {
                continue;
            };
            let line = text.lines().next().unwrap_or("").trim();
            // A sentence ends with punctuation or has at least four words; a
            // fact is data (a path, an address, a name with a digit or dash).
            let sentence = line.ends_with(['.', '?', '!', '\u{2026}', ':'])
                || line.split_whitespace().count() >= 4;
            let data = line.contains(['/', '\\', '@', ':', '-'])
                || line.chars().any(|c| c.is_ascii_digit());
            let before_control = first_control.is_none_or(|c| at < c);
            // The property sheet's first line is its subject (the host's
            // name above the section strip), the one sanctioned bare line.
            let sheet_subject = name.starts_with("panel-sheet-") && at == 0;
            if before_control && !sentence && data && !line.is_empty() && !sheet_subject {
                problems.push(format!("`{name}`: bare fact line `{line}` at row {at}"));
            }
            // Command output and log lines are the user's data, not a label.
            let is_data_panel = matches!(*name, "panel-parallel-output" | "panel-status-messages");
            if let (false, Some((head, _))) = (is_data_panel, line.split_once(": ")) {
                if head.split_whitespace().count() <= 3 && !head.contains(['.', '?']) {
                    problems.push(format!("`{name}`: inline label/value line `{line}`"));
                }
            }
        }
        let facts = DialogFacts {
            modal: &modal,
            icon: emuterra_ui::icons::IconId("help"),
            scroll: 0.0,
            help_visible: true,
            kind,
            title: &modal.title,
        };
        let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
        let mut icons = emuterra_ui::icons::no_icons();
        chrome::paint_dialog(
            &m,
            &mut out,
            &cfg,
            client,
            &facts,
            &DialogInteraction::default(),
            &mut icons,
        );
        // One label column: every label/value, input and select label of
        // the dialog is painted at the same x.
        let label_texts: Vec<&str> = modal
            .rows
            .iter()
            .filter_map(|row| match row {
                ModalRow::Labelled { label, .. }
                | ModalRow::Input { label, .. }
                | ModalRow::Select { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        let mut xs: Vec<(f32, &str)> = label_texts
            .iter()
            .filter_map(|t| out.labels.iter().find(|l| l.text == *t).map(|l| (l.x, *t)))
            .collect();
        xs.dedup_by(|a, b| (a.0 - b.0).abs() < 1.0);
        if xs.len() > 1 {
            problems.push(format!("`{name}`: label columns are not aligned: {xs:?}"));
        }
        // The content rect: the window's client band less the panel padding.
        // (Window furniture, the title bar and the foot's rule, is drawn by
        // the frame at full width, so only the rows' rects are held to it.)
        let limit = client.x + client.w - chrome::modal_pad(&cfg);
        // A focus ring is drawn just outside its band (ring width + gap).
        const RING: f32 = 4.0;
        for label in &out.labels {
            let right = label.x + m.with_px(label.px).width(&label.text);
            if right > limit + 0.5 {
                problems.push(format!(
                    "`{name}`: `{}` ends at {right:.1}, past the content edge {limit:.1}",
                    label.text
                ));
            }
        }
        for rect in &out.rects {
            if rect.x > client.x + 0.5
                && rect.x + rect.w < client.x + client.w - 0.5
                && rect.x + rect.w > limit + RING
            {
                problems.push(format!(
                    "`{name}`: a rect at x {:.1} w {:.1} is past the content edge {limit:.1}",
                    rect.x, rect.w
                ));
            }
        }
        // A sentence must not sit between two fact rows: facts stand together,
        // the sentence goes before them.
        let is_fact = |row: Option<&ModalRow>| {
            matches!(
                row,
                Some(ModalRow::Labelled { .. } | ModalRow::Code(_) | ModalRow::GroupAction { .. })
            )
        };
        for at in 1..modal.rows.len() {
            if matches!(modal.rows[at], ModalRow::Text(_) | ModalRow::InfoBar { .. })
                && is_fact(modal.rows.get(at - 1))
                && is_fact(modal.rows.get(at + 1))
                // A label standing over its monospace value is part of it.
                && !matches!(modal.rows.get(at + 1), Some(ModalRow::Code(_)))
            {
                problems.push(format!(
                    "`{name}`: a sentence (`{}`) sits between two fact rows",
                    modal.rows[at].text()
                ));
            }
        }
        // The foot's buttons stand on one line: every foot button label is
        // painted at one y.
        if let Some(ModalRow::Buttons { buttons, .. }) = modal.rows.last() {
            let ys: Vec<f32> = buttons
                .iter()
                .filter_map(|b| out.labels.iter().rfind(|l| l.text == b.label).map(|l| l.y))
                .collect();
            if ys.windows(2).any(|w| (w[0] - w[1]).abs() > 1.0) {
                problems.push(format!(
                    "`{name}`: the foot buttons wrap onto more than one line: {ys:?}"
                ));
            }
        }
        // The same fact name is drawn in the same role (face) and at the same
        // indent in every dialog: collected here, compared after the walk.
        for (at, row) in modal.rows.iter().enumerate() {
            let label = match row {
                ModalRow::GroupAction { heading, .. } => Some(heading.as_str()),
                ModalRow::Text(t) if matches!(modal.rows.get(at + 1), Some(ModalRow::Code(_))) => {
                    Some(t.as_str())
                }
                _ => None,
            };
            if let Some(label) = label {
                if let Some(l) = out.labels.iter().find(|l| l.text == label) {
                    role_of.push((label.to_string(), name.to_string(), l.face, l.x));
                }
            }
        }
        // A disclosure body stands to the right of its header's title... of
        // the header's own left edge, at the title's x.
        let nested: Vec<&str> = modal
            .rows
            .iter()
            .filter_map(|row| match row {
                ModalRow::Nested(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        for text in nested {
            // Only a body line that is painted whole (not wrapped) can be
            // matched exactly; a text that appears twice is a text row too.
            let mut bodies = out.labels.iter().filter(|l| l.text == text);
            let (Some(body), None) = (bodies.next(), bodies.next()) else {
                continue;
            };
            let header = modal.rows.iter().find_map(|row| match row {
                ModalRow::Expander { title, .. } => Some(title.as_str()),
                _ => None,
            });
            if let Some(title) = header {
                if let Some(head) = out.labels.iter().find(|l| l.text.starts_with(title)) {
                    if (body.x - head.x).abs() > 1.0 {
                        problems.push(format!(
                            "`{name}`: disclosure body at x {:.1}, header title at x {:.1}",
                            body.x, head.x
                        ));
                    }
                }
            }
        }
    }
    // Fingerprint labels (and any other stacked label) share one face and one x.
    for (label, dialog, face, x) in &role_of {
        if label.to_lowercase().contains("fingerprint") {
            let (_, first_dialog, first_face, first_x) = &role_of
                .iter()
                .find(|r| r.0.to_lowercase().contains("fingerprint"))
                .expect("one");
            if face != first_face || (x - first_x).abs() > 1.0 {
                problems.push(format!(
                    "`{dialog}`: label `{label}` is drawn in role {face:?} at x {x:.1}, `{first_dialog}` uses {first_face:?} at x {first_x:.1}"
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "type-role problems:\n{}",
        problems.join("\n")
    );
}

/// The picture of the session editor has the product's title.
#[test]
fn the_sheet_picture_names_its_session() {
    let mut app = a_window();
    assert_eq!(
        app.apply_panel_demo_state("panel-sheet-config-basic"),
        Some(true)
    );
    assert!(
        app.modal_title().ends_with("— cfg-web-1") || app.modal_title().ends_with("— web-1"),
        "{:?}",
        app.modal_title()
    );
}
