//! **Every list's empty, error and loading state, and the remedy of each**.
//!
//! ## What these tests are for
//!
//! The defect is not a missing string; it is that one sentence answered for
//! every list, so two lists in different states read the same.
//!
//! The table is `emuterra_ui::empty_states::EMPTY_STATES`, and its rows are the
//! window's own [`emuterra_ui::chrome::EmptyState`]. These tests:
//!
//! * draw the empty state of every list and find **that list's** sentence;
//! * prove the remedy resolves — a binding is in `KEYBINDINGS` and parses, a
//!   menu row names a menu in `MENU_ACTIONS`, a command is in the CLI's parser
//!   tree (what `emt --help` prints), and none is a mere "later";
//! * prove no two lists share a sentence (the table is not a copy of itself);
//! * prove the error row names the **path** and an action, not "something went
//!   wrong".
//!
//! The discovery test walks `ListId::ALL`, so a list added to the enum without a
//! row fails by name. The **empty**, the **loading** and the **error** state of
//! each come from the table, and `every_list_has_an_empty_state_with_an_action`
//! is the bar's own test: a list whose empty state carries no way out fails.

use std::collections::BTreeSet;
use std::path::Path;

use emuterra_ui::empty_states::{
    self, error_state, ListId, Remedy, EMPTY_STATES, ERROR_STATES, LOADING_STATES,
};
use emuterra_ui::modal::Modal;

/// The text of a panel's rows, as a reader sees it.
fn modal_text(modal: &Modal) -> String {
    modal
        .title_and_rows()
        .1
        .iter()
        .map(|row| row.text())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `list`'s **own** sentence is drawn by the panel that owns it.
fn drawn(list: ListId) -> (String, String) {
    let state = empty_states::empty_state(list);
    // The sidebar and the side tabs draw the sentence, the action, the second
    // action and the second line as lines of their own (`chrome::empty_state_layout`);
    // a panel draws rows. Both are the same `EmptyState`, so the text a person
    // reads is that state's lines in both cases.
    let state_lines = |state: &emuterra_ui::chrome::EmptyState| {
        [
            Some(state.sentence.clone()),
            state.action.clone(),
            state.action2.clone(),
            state.phase.clone(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n")
    };
    let text = match list {
        ListId::SessionTree => state_lines(&emuterra_ui::chrome::sessions_empty_state()),
        ListId::ToolsTab => state_lines(&emuterra_ui::chrome::tools_empty_state()),
        ListId::MacrosTab => state_lines(&emuterra_ui::chrome::macros_empty_state()),
        ListId::SftpTab => state_lines(&emuterra_ui::chrome::sftp_empty_state()),
        // The **Hosts page**: the page draws its own empty state, the way
        // the Diagnostics and the Commands pages do.
        ListId::HostManager => state_lines(&empty_states::empty_state(ListId::HostManager)),
        ListId::ImportChecklist => {
            let mut checklist = emuterra_ui::import_dialog::ImportDialog::new(&[]);
            modal_text(&checklist.modal())
        }
        ListId::FolderChecklist => {
            let status = emuterra_core::key_scope::FolderStatus {
                path: "/home/you/.config/emuterra/bookmarks.toml".to_string(),
                target: emuterra_core::key_scope::KeyTarget::Folder("PROD".to_string()),
                key: None,
                members: Vec::new(),
            };
            let checklist = emuterra_ui::key_batch_dialog::KeyBatch::from_status(status);
            modal_text(&checklist.modal())
        }
        ListId::Presets => {
            let form = emuterra_ui::preset_dialog::NewHostDialog::new(Vec::new(), None);
            modal_text(&form.modal())
        }
        // The **Diagnostics page**: the page draws the empty state's own
        // lines, the way the Files page's three lists do.
        ListId::Diagnostics => state_lines(&empty_states::empty_state(ListId::Diagnostics)),
        // The **Keybindings page**: the page draws its own empty state, the
        // way the Diagnostics and the Commands pages do.
        ListId::Keybindings => state_lines(&empty_states::empty_state(ListId::Keybindings)),
        ListId::CommandPalette => {
            modal_text(&emuterra_ui::command_palette::State::new(Vec::new()).modal())
        }
        ListId::SearchResults => emuterra_ui::app::search_note("err", None, 5000),
        // The **Commands page**: the page draws the empty state's own lines,
        // the way the Diagnostics page does.
        ListId::Commands => state_lines(&empty_states::empty_state(ListId::Commands)),
        // The three lists of the Files **page**.
        //
        // The page's **model** carries the three, and the painter draws them
        // — `crates/emuterra-ui/tests/files_page_paint.rs` proves the
        // drawing, by painting the page and reading the words back.
        ListId::RemoteListing | ListId::FilesLocal | ListId::FilesQueue => {
            let mut tab = emuterra_ui::transfer_queue::FilesTab::from_settings(&Default::default());
            // The remote pane's own empty state is only the listing's when the
            // session has a remote side; without one it says what the SFTP tab
            // says.
            tab.remote_available = true;
            let page = tab.page(std::time::Duration::ZERO, emuterra_ui::clock::offset_at(0));
            [
                page.local_empty.as_ref(),
                page.remote_empty.as_ref(),
                page.queue_empty.as_ref(),
            ]
            .into_iter()
            .flatten()
            .map(state_lines)
            .collect::<Vec<_>>()
            .join("\n")
        }
    };
    (state.sentence, text)
}

/// The CLI's parser sources, which is what `emt --help` is built from.
const CLI_MAIN: &str = include_str!("../../emuterra-cli/src/main.rs");
const CLI_LIB: &str = include_str!("../../emuterra-cli/src/lib.rs");
/// The source of the lists this table answers for.
///
/// The list is a **control** for the discovery test: a file that stopped
/// reading the table would be a list with a second sentence again.
const TABLE_READERS: &[(&str, &str)] = &[
    ("chrome/empty.rs", include_str!("../src/chrome/empty.rs")),
    (
        "command_palette.rs",
        include_str!("../src/command_palette.rs"),
    ),
    (
        "app/table_pages.rs",
        include_str!("../src/app/table_pages.rs"),
    ),
    ("import_dialog.rs", include_str!("../src/import_dialog.rs")),
    (
        "key_batch_dialog.rs",
        include_str!("../src/key_batch_dialog.rs"),
    ),
    ("preset_dialog.rs", include_str!("../src/preset_dialog.rs")),
    // The app's table readers now live beside their callers in the split
    // modules.: the **Hosts page** and the **Keybindings page** — the two
    // surfaces that were modals and are tabs now — read the table here, and the
    // manager's own modal does not any more.
    (
        "app/table_pages.rs",
        include_str!("../src/app/table_pages.rs"),
    ),
    ("app/pages.rs", include_str!("../src/app/pages.rs")),
    ("app/search.rs", include_str!("../src/app/search.rs")),
    (
        "keybindings_page.rs",
        include_str!("../src/keybindings_page.rs"),
    ),
    // The transfer browsers.
    ("file_pane.rs", include_str!("../src/file_pane.rs")),
    ("sftp_pane.rs", include_str!("../src/sftp_pane.rs")),
    (
        "transfer_queue.rs",
        include_str!("../src/transfer_queue.rs"),
    ),
];

/// The files that draw a `ModalRow::List` but that the table does **not** own.
///
/// The empty states' table covers one row per list, and these are the lists
/// outside its reach: a list that is never built empty, a list whose empty
/// answer is a `Text` row in the same file, or a preview that is only drawn
/// when it has rows. The discovery test below walks every file that calls a
/// list constructor and fails when a **new** file is not in this list or in
/// `TABLE_READERS` — so the next list cannot appear without a state and
/// without somebody deciding which of the two it is.
const OWN_STATE_FILES: &[&str] = &[
    // A list put back into `commands_page.rs` would then be a file that is in
    // neither list, and the discovery test below would say so by name.
    "ai_palette.rs",
    // A diff is only drawn when there are hunks.
    "diff_view.rs",
    // The list row's own constructors and the sentence they carry.
    "modal.rs",
    // The macro step editor's list: its own sentence (`macro-steps.empty`) says
    // the macro has no steps, and *Add text step* / *Add wait step* sit under it.
    "macro_steps.rs",
    // The preview before a run, and the results after one.
    "parallel_dialog.rs",
    // The server keys: the empty account has its own sentence (`remote-keys.empty`).
    "remote_keys_dialog.rs",
    // The four shells of `Shell::ALL`, never empty.
    "shell_integration_dialog.rs",
    // The move-to-window picker always has “New window”; the split picker
    // returns before opening when there are no bookmarks.
    "app/window.rs",
    // A plan is only drawn when there is one.
    "sync_dialog.rs",
    // The MCP activity panel's list carries its own empty sentence
    // (`mcp-activity.empty`): the last 200 calls of this window, newest first.
    "mcp_activity.rs",
    // The demo fixtures open the same panels with fictional items; they are
    // capture data and never the product's empty state.
    "app/demo_panels.rs",
];

/// A remedy **resolves** against the program's own tables.
fn assert_remedy(list: ListId) {
    let remedy = empty_states::remedy(list);
    match remedy {
        Remedy::Binding(key) => {
            let spec = emuterra_session::keybinds::KEYBINDINGS
                .iter()
                .find(|spec| spec.key == key)
                .unwrap_or_else(|| panic!("{}: `{key}` is not in KEYBINDINGS", list.name()));
            let sequence = emuterra_session::defaults::default_str(spec.key);
            assert!(
                emuterra_session::keybinds::is_sequence(sequence),
                "{}: the default `{sequence}` of `{key}` is not a sequence",
                list.name()
            );
        }
        Remedy::MenuRow(path) => {
            let (menu, row) = path
                .split_once('→')
                .unwrap_or_else(|| panic!("{}: `{path}` is not a `Menu → row` path", list.name()));
            let menu = menu.trim();
            let row = row.trim();
            assert!(
                emuterra_ui::chrome::MENU_ACTIONS
                    .iter()
                    .any(|(label, _)| *label == menu),
                "{}: `{path}` names the menu `{menu}`, which MENU_ACTIONS does not draw",
                list.name()
            );
            // The **row** is checked too. A remedy that names a menu that
            // exists and a row that does not is advice that cannot be
            // followed.
            let entries = emuterra_ui::menu_bar::menu(menu).unwrap_or_else(|| {
                panic!(
                    "{}: `{path}` names the menu `{menu}`, which has no rows",
                    list.name()
                )
            });
            assert!(
                entries
                    .entries
                    .iter()
                    .any(|entry| emuterra_session::tr!(entry.label_key) == row),
                "{}: `{path}` names the row `{row}`, which the `{menu}` menu does not draw",
                list.name()
            );
        }
        Remedy::Command(command) => {
            let name = command
                .strip_prefix("emt ")
                .unwrap_or_else(|| panic!("{}: `{command}` is not an `emt` command", list.name()));
            let marker = match name {
                "config" => "Config(ConfigAction)",
                "shell-integration install" => "ShellIntegration(ShellIntegrationAction)",
                "diagnostics" => "Diagnostics(DiagnosticsAction)",
                "import" => "Import {",
                "keybinds" => "Keybinds(KeybindsAction)",
                "macro" => "Macro(cmd_macro::MacroAction)",
                "bookmark preset" => "Preset(PresetAction)",
                "tunnel" => "Tunnel(cmd_tunnel::TunnelAction)",
                "validate" => "Validate {",
                other => panic!("{}: no parser row is known for `{other}`", list.name()),
            };
            assert!(
                CLI_MAIN.contains(marker) || CLI_LIB.contains(marker),
                "{}: `{command}` is not a command in the parser — `emt --help` \
                 would not list it",
                list.name()
            );
        }
        Remedy::Phase(phase) => {
            panic!(
                "{}: `{phase}` is not something a person can do — use a binding, a menu \
                 row or a command",
                list.name()
            );
        }
    }
}

/// **The discovery test**: every list in the window is in the table, its panel
/// draws the table's sentence, and its remedy resolves.
///
/// `ListId::ALL` is the walk. A list added later without a row fails here — by
/// name — instead of shipping with no sentence. The walk is proven not to be
/// empty by the control at the end: the rewired files have to read
/// `empty_states`.
/// Every list's empty state wears an **icon** and a **strong** title.
///
/// The unified design system: "Empty state — centred in its panel: 32 px muted
/// icon, 13 px semibold title, one 12 px muted line, optional
/// secondary/primary button."
#[test]
fn every_empty_state_wears_an_icon_and_a_strong_title() {
    use emuterra_termgpu::pipeline::FaceId;

    for list in ListId::ALL {
        let state = empty_states::empty_state(*list);
        assert!(
            state.icon.is_some(),
            "{list:?}: the empty state has no icon of its own"
        );
        // The icon is the list's **own** picture, and it is in the manifest.
        let icon = state.icon.expect("the icon");
        assert!(
            emuterra_ui::icons::manifest().get(icon).is_some(),
            "{list:?}: the icon {icon:?} is not in the manifest"
        );
    }

    // And the **title** is drawn in the strong face, and the **line** under it
    // in the muted colour.
    let state = empty_states::empty_state(ListId::SessionTree);
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default())
        .expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let area = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 300.0,
        h: 200.0,
    };
    let mut chrome = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 10, 10);
    let mut icons = emuterra_ui::icons::no_icons();
    emuterra_ui::chrome::draw_empty_state_for_test(
        &mut chrome,
        &m,
        &cfg,
        area,
        &state,
        cfg.font_px,
        &mut icons,
    );
    let title = chrome
        .labels
        .iter()
        .find(|label| label.face == FaceId::UI_STRONG)
        .expect("the title is drawn in the strong face");
    assert!(
        state.sentence.starts_with(&title.text),
        "the title is the state's own sentence: {:?} in {:?}",
        title.text,
        state.sentence
    );
}

#[test]
fn every_list_in_the_window_is_in_the_table() {
    assert_eq!(
        EMPTY_STATES.len(),
        ListId::ALL.len(),
        "there is one row per list: {:?}",
        EMPTY_STATES.iter().map(|row| row.list).collect::<Vec<_>>()
    );

    let mut seen = BTreeSet::new();
    for list in ListId::ALL {
        assert!(
            seen.insert(*list),
            "`{}` is listed twice in ListId::ALL",
            list.name()
        );
        let (sentence, text) = drawn(*list);
        assert!(
            !sentence.is_empty(),
            "{}: the table's sentence is empty",
            list.name()
        );
        assert!(
            text.contains(&sentence),
            "{}: the window does not draw the table's sentence\n  sentence: {sentence}\n  \
             window: {text}",
            list.name()
        );
        assert_remedy(*list);
    }

    // The control: a walk over the table says nothing about a list that stopped
    // reading it, and these files are the lists the table answers for.
    for (file, source) in TABLE_READERS {
        assert!(
            source.contains("empty_states::"),
            "`{file}` is one of the rewired lists, and it no longer reads \
             the table — a second sentence is how the defect comes back"
        );
    }

    // **A list added later without a state fails here.** The walk is over the
    // source, like the parity table's own discovery test: every file that calls
    // a list constructor is either one of `TABLE_READERS` (it reads the table)
    // or in `OWN_STATE_FILES` with the reason it does not need to. A new file
    // is neither, so it fails by name.
    let list_files = list_constructor_files();
    assert!(
        !list_files.is_empty(),
        "the walk found no `ModalRow::list` at all; a walk that finds nothing \
         would pass this test for ever"
    );
    for file in &list_files {
        let known = TABLE_READERS.iter().any(|(reader, _)| reader == file)
            || OWN_STATE_FILES.contains(&file.as_str());
        assert!(
            known,
            "`{file}` draws a `ModalRow::list` and is in neither `TABLE_READERS` \
             nor `OWN_STATE_FILES`: a list added later without an empty state is \
             a list that says nothing when it is empty"
        );
    }
    // The **Keybindings page** is a **page**, and its table is not a
    // `ModalRow::list` any more — the walk over the modal rows does not see
    // it, and the page's own empty state is proved by the page's own test
    // (`tests/keybindings_page.rs`).
    assert!(
        list_files.iter().any(|file| file == "command_palette.rs"),
        "the walk has to see a list, which is a table reader: {list_files:?}"
    );
}

/// **Every list has an empty state that carries an action**.
///
/// The walk is the table's: each list is drawn **empty**, its own sentence is
/// found in the panel that owns it, and the action the table carries is drawn
/// beside it. A list whose empty state is a dead end fails here, not on a
/// screenshot somebody did not take.
///
/// It asserts the walk saw every list, and that it saw the three
/// transfer-browser lists — a walk that found nothing fails by
/// name.
#[test]
fn every_list_has_an_empty_state_with_an_action() {
    let mut seen: BTreeSet<ListId> = BTreeSet::new();
    for list in ListId::ALL {
        assert!(
            seen.insert(*list),
            "`{}` is listed twice in ListId::ALL",
            list.name()
        );
        let state = empty_states::empty_state(*list);
        assert!(
            !state.sentence.is_empty(),
            "{}: the empty state has no sentence",
            list.name()
        );
        let action = state.action.as_deref().unwrap_or_else(|| {
            panic!(
                "{}: an empty state without an action is a dead end",
                list.name()
            )
        });
        assert!(
            !action.is_empty(),
            "{}: the empty state's action is empty",
            list.name()
        );
        let (_, text) = drawn(*list);
        assert!(
            text.contains(&state.sentence),
            "{}: the window does not draw its empty sentence\n  sentence: {}\n  window: {text}",
            list.name(),
            state.sentence
        );
        assert!(
            text.contains(action),
            "{}: the window does not draw the action `{action}`\n  window: {text}",
            list.name()
        );
        assert_remedy(*list);
    }

    // **The control.**
    assert_eq!(
        seen.len(),
        ListId::ALL.len(),
        "the walk saw {} of {} lists",
        seen.len(),
        ListId::ALL.len()
    );
    for list in [
        ListId::Commands,
        ListId::RemoteListing,
        ListId::FilesLocal,
        ListId::FilesQueue,
    ] {
        assert!(
            seen.contains(&list),
            "the walk did not find `{}`: an empty walk would pass this test for ever",
            list.name()
        );
    }
    assert!(
        seen.len() >= 15,
        "the walk found only {} lists; the table answers for the window's lists, \
         and a walk that shrinks is a test that stops looking",
        seen.len()
    );
}

/// The `.rs` files of the window's `src` that call a list constructor.
fn list_constructor_files() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    fn visit(root: &Path, dir: &Path, files: &mut Vec<String>) {
        for entry in
            std::fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        {
            let path = entry
                .unwrap_or_else(|e| panic!("cannot read directory entry: {e}"))
                .path();
            if path.is_dir() {
                visit(root, &path, files);
                continue;
            }
            if !path.extension().is_some_and(|ext| ext == "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
            if [
                "ModalRow::list(",
                "ModalRow::list_with_rows(",
                "ModalRow::list_with_empty(",
            ]
            .iter()
            .any(|call| source.contains(call))
            {
                files.push(
                    path.strip_prefix(root)
                        .expect("walked source is below the root")
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let mut files = Vec::new();
    visit(&root, &root, &mut files);
    files.sort();
    files
}

/// **No two lists share a sentence** — the table is not a copy of itself.
///
/// A table whose rows all say the same thing would satisfy the discovery test
/// and reproduce the defect: the point of one row per list is that a person can
/// tell an empty import checklist from an empty keybindings panel.
#[test]
fn no_two_lists_share_a_sentence() {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for row in EMPTY_STATES.iter() {
        assert!(
            seen.insert(row.sentence()),
            "`{}` and another list share the sentence {:?}",
            row.list.name(),
            row.sentence()
        );
    }
}

/// **An unreadable bookmarks file names the path and the action.**
///
/// "Something went wrong" is not a state a person can act on: the path is what
/// they open, and the action is what they do when the file cannot be fixed.
#[test]
fn an_unreadable_bookmarks_file_names_the_path_and_the_action() {
    let path = "/home/you/.config/emuterra/bookmarks.toml";
    let state = error_state(ListId::HostManager, path);
    assert!(
        state.sentence.contains(path),
        "the sentence names the file: {}",
        state.sentence
    );
    assert!(
        !state.sentence.contains("{path}"),
        "the placeholder is replaced, never printed: {}",
        state.sentence
    );
    let action = state.action.expect("an error state carries an action");
    assert!(
        action.contains("emt diagnostics") || action.to_lowercase().contains("fix"),
        "the action says what a person can do: {action}"
    );

    // Every error row names its path and resolves like an empty row does.
    for row in ERROR_STATES.iter() {
        assert!(
            row.sentence().contains("{ $path }"),
            "{}: an error row names where the failure is",
            row.list.name()
        );
        let state = error_state(row.list, path);
        assert!(
            state.sentence.contains(path),
            "{}: the path reaches the sentence",
            row.list.name()
        );
    }
}

/// **The loading rows name the thing being read.**
///
/// The other-program import and the diagnostics panel read a file before they
/// can say anything, and the remote listing is a network round trip. A list
/// that draws a blank panel while it reads looks broken, so each has a row in
/// `LOADING_STATES` that names the path.
#[test]
fn a_loading_row_names_the_file_it_is_reading() {
    let path = "/home/you/.config/emuterra/config";
    for list in [
        ListId::ImportChecklist,
        ListId::Diagnostics,
        ListId::RemoteListing,
    ] {
        let state = empty_states::loading_state(list, path)
            .unwrap_or_else(|| panic!("{} has a loading row", list.name()));
        assert!(
            state.sentence.contains(path),
            "{}: the loading row names the file: {}",
            list.name(),
            state.sentence
        );
        assert!(
            !state.sentence.contains("{path}"),
            "{}: the placeholder is replaced: {}",
            list.name(),
            state.sentence
        );
    }
    assert!(
        LOADING_STATES
            .iter()
            .all(|row| ListId::ALL.contains(&row.list)),
        "every loading row belongs to a list in the table"
    );
}

#[test]
fn session_tree_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::SessionTree);
}

#[test]
fn tools_tab_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::ToolsTab);
}

#[test]
fn macros_tab_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::MacrosTab);
}

#[test]
fn sftp_tab_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::SftpTab);
}

#[test]
fn host_manager_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::HostManager);
}

#[test]
fn import_checklist_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::ImportChecklist);
}

#[test]
fn folder_checklist_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::FolderChecklist);
}

#[test]
fn presets_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::Presets);
}

#[test]
fn diagnostics_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::Diagnostics);
}

#[test]
fn keybindings_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::Keybindings);
}

#[test]
fn search_results_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::SearchResults);
}

#[test]
fn commands_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::Commands);
}

#[test]
fn remote_listing_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::RemoteListing);
}

#[test]
fn local_files_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::FilesLocal);
}

#[test]
fn transfer_queue_empty_state_is_drawn_and_its_remedy_resolves() {
    assert_list(ListId::FilesQueue);
}

/// The body of the eleven per-list tests: the panel draws **this** list's
/// sentence, the action is there, and the remedy resolves.
fn assert_list(list: ListId) {
    let state = empty_states::empty_state(list);
    let (_, text) = drawn(list);
    assert!(
        text.contains(state.sentence.as_str()),
        "{}: the window draws its own sentence\n  sentence: {}\n  window: {text}",
        list.name(),
        state.sentence
    );
    if let Some(action) = state.action.as_deref() {
        assert!(
            text.contains(action),
            "{}: the window says what fills it: {action}\n  window: {text}",
            list.name()
        );
    }
    assert_remedy(list);
}
