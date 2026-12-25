//! The file pane's model — the half of the browser that is **pure**.
//!
//! ## What is proved here
//!
//! The pane is a model of one virtualised list: entries, columns, sort, filter,
//! selection, the hidden toggle and the scroll. It has **no I/O** and **no drawing**,
//! so every rule is a test with no display server — which is the whole reason it is a
//! module of pure functions.
//!
//! Six claims, each of them a rule a person would state:
//!
//! 1. a hundred thousand entries give back **only the visible slice** — the
//!    list is virtualised, so the painter never holds the whole list;
//! 2. every column sorts, the sort is **stable**, and **directories come
//!    first** whatever the column is;
//! 3. A hidden entry is either **not there** or **faded**.
//! 4. `Shift` **extends** the selection and `Ctrl` **toggles** one entry;
//! 5. *invert* selects **the rest**;
//! 6. the filter keeps the **cursor on a visible entry** — a cursor on a row
//!    that is not on screen is a cursor nobody can see.
//!
//! The keys themselves are **not** tested here: they are settings, and the
//! table that holds them is `emuterra_session::keybinds` — the subject of
//! `crates/emuterra-session/tests/keybinds.rs`.
//!
//! ## The **copy and the paste**
//!
//! The last three claims are about the pane's **copy** (`Ctrl+C`) and its
//! **paste** (`Ctrl+V`): the selection's **paths** go on the clipboard, and a
//! name that may not become a path component is **refused with a reason** —
//! never mangled into something that looks safe.

use emuterra_session::Settings;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::clipboard::{ClipError, Clipboard};
use emuterra_ui::file_pane::{Entry, EntryKind, FilePane, Owner, SortColumn, ViewMode};

/// A file entry with the given name.
fn file(name: &str) -> Entry {
    Entry::file(name)
}

/// A directory entry with the given name.
fn dir(name: &str) -> Entry {
    Entry::dir(name)
}

/// The names of the rows the pane shows, in order.
fn names(pane: &FilePane) -> Vec<String> {
    pane.rows().iter().map(|r| r.entry.name.clone()).collect()
}

/// The pane's own id of the entry called `name` — the ids are the pane's
/// business and a test should not have to know how they are made.
fn id_of(pane: &FilePane, name: &str) -> usize {
    pane.rows()
        .iter()
        .find(|r| r.entry.name == name)
        .unwrap_or_else(|| panic!("{name} is not in the pane"))
        .id
}

#[test]
fn a_hundred_thousand_entries_return_only_the_visible_slice() {
    let mut pane = FilePane::new();
    let entries: Vec<Entry> = (0..100_000)
        .map(|i| file(&format!("f{i:06}.txt")))
        .collect();
    pane.set_entries(entries);

    // The list holds them all …
    assert_eq!(pane.rows().len(), 100_000, "the listing is the whole list");
    // … and the painter is given only the slice.
    let visible = pane.visible(20);
    assert_eq!(visible.len(), 20, "only the visible slice is handed out");
    assert_eq!(visible[0].entry.name, "f000000.txt");
    assert_eq!(visible[19].entry.name, "f000019.txt");
}

#[test]
fn sort_by_each_column_is_stable_and_directories_first() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![
        file("b.txt").with_size(10),
        dir("z-dir"),
        file("a.txt").with_size(30),
        dir("a-dir"),
        file("a.txt").with_size(20),
    ]);

    // By name: the directories first, then the files, and the two files that
    // are called the same keep the order they arrived in.
    pane.sort_by(SortColumn::Name);
    assert_eq!(
        names(&pane),
        vec!["a-dir", "z-dir", "a.txt", "a.txt", "b.txt"],
        "directories first, then the names"
    );
    // The two `a.txt` entries have the same name, so the name sort cannot
    // tell them apart — and they keep the order they arrived in. **That** is
    // what a stable sort means.
    let a_files: Vec<u64> = pane
        .rows()
        .iter()
        .filter(|r| r.entry.name == "a.txt")
        .map(|r| r.entry.size)
        .collect();
    assert_eq!(a_files, vec![30, 20], "the sort is stable");

    // By size: the directories still come first, and the files are ordered by
    // their size.
    pane.sort_by(SortColumn::Size);
    assert_eq!(
        names(&pane),
        vec!["z-dir", "a-dir", "b.txt", "a.txt", "a.txt"],
        "directories first, then the sizes"
    );
    let sizes: Vec<u64> = pane
        .rows()
        .iter()
        .filter(|r| r.entry.kind == EntryKind::File)
        .map(|r| r.entry.size)
        .collect();
    assert_eq!(sizes, vec![10, 20, 30], "the sizes are ordered");
}

#[test]
fn hidden_entries_are_faded_or_hidden() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![file(".hidden"), file("shown")]);

    // The hidden files are **off** in this pane until the setting says so.
    assert!(
        !pane.show_hidden(),
        "the pane starts with the hidden files off"
    );
    assert_eq!(names(&pane), vec!["shown"], "the hidden entry is not there");

    // The toggle brings it back — **faded**, not in a different colour.
    pane.toggle_hidden();
    assert!(pane.show_hidden());
    assert_eq!(
        names(&pane),
        vec![".hidden", "shown"],
        "the hidden entry is there"
    );
    assert!(
        pane.is_faded(&pane.rows()[0].entry),
        "a hidden entry is faded"
    );
    assert!(
        !pane.is_faded(&pane.rows()[1].entry),
        "an ordinary entry is not faded"
    );
}

#[test]
fn shift_extends_and_ctrl_toggles() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![file("a"), file("b"), file("c"), file("d")]);

    // A plain move puts the cursor on one entry and selects it.
    pane.move_cursor(1);
    assert_eq!(pane.cursor().map(|r| r.entry.name.as_str()), Some("b"));
    assert_eq!(
        pane.selection_len(),
        1,
        "the entry under the cursor is selected"
    );

    // `Shift` extends from there: three entries are selected now.
    pane.extend_selection(2);
    assert_eq!(pane.cursor().map(|r| r.entry.name.as_str()), Some("d"));
    assert_eq!(pane.selection_len(), 3, "the range is selected");
    assert!(pane.is_selected(id_of(&pane, "b")));
    assert!(pane.is_selected(id_of(&pane, "c")));
    assert!(pane.is_selected(id_of(&pane, "d")));
    assert!(
        !pane.is_selected(id_of(&pane, "a")),
        "the range starts at the anchor"
    );

    // `Ctrl` toggles **one** entry and leaves the rest alone. The cursor is
    // still on "d", the end of the range.
    pane.toggle_selection();
    assert!(
        !pane.is_selected(id_of(&pane, "d")),
        "Ctrl on a selected entry takes it out"
    );
    assert_eq!(pane.selection_len(), 2, "and only that one");
    assert!(
        pane.is_selected(id_of(&pane, "b")),
        "the others are untouched"
    );
    assert!(pane.is_selected(id_of(&pane, "c")));
}

#[test]
fn invert_selects_the_rest() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![file("a"), file("b"), file("c")]);

    pane.move_cursor(1); // "b"
    assert_eq!(pane.selection_len(), 1);

    pane.invert();
    assert_eq!(pane.selection_len(), 2, "the rest is selected");
    assert!(
        !pane.is_selected(id_of(&pane, "b")),
        "the one that was selected is not"
    );
    assert!(pane.is_selected(id_of(&pane, "a")));
    assert!(pane.is_selected(id_of(&pane, "c")));

    // Inverting twice gives the first selection back.
    pane.invert();
    assert_eq!(pane.selection_len(), 1);
    assert!(pane.is_selected(id_of(&pane, "b")));
}

#[test]
fn the_filter_keeps_the_cursor_on_a_visible_entry() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![file("alpha"), file("beta"), file("gamma")]);

    pane.move_cursor(2); // "gamma"
    assert_eq!(pane.cursor().map(|r| r.entry.name.as_str()), Some("gamma"));

    // A filter that leaves the cursor's entry out must move the cursor: a
    // cursor on a row that is not on the screen is a cursor nobody can see.
    pane.set_filter("al");
    assert_eq!(names(&pane), vec!["alpha"]);
    let cursor = pane.cursor().expect("the cursor is on something");
    assert_eq!(
        cursor.entry.name, "alpha",
        "the cursor is on a visible entry"
    );
    assert!(
        pane.rows().iter().any(|r| r.id == cursor.id),
        "and that entry is one of the rows"
    );

    // A filter that matches nothing leaves no cursor, rather than one on a
    // row that is not there.
    pane.set_filter("nothing-matches-this");
    assert!(pane.cursor().is_none(), "no cursor on an empty list");
}

/// A **re-listing** of the same folder keeps the rows that are still there.
///
/// The difference between a **new listing** and a **re-listing** is the
/// folder: a new folder's rows say nothing about the old one's, so
/// `set_entries` clears the selection. A folder that is **read again** — a
/// transfer landed a file in it, a refresh was pressed — is the same folder,
/// and the rows that are still in it are still the ones the person chose.
///
/// The rows are matched by **name**: the pane's own ids are positions in the
/// listing, and a listing that gained a file moved every id after it.
#[test]
fn a_re_listing_keeps_the_rows_that_are_still_there_selected() {
    let mut pane = FilePane::new();
    pane.set_entries(vec![file("a.txt"), file("b.txt"), file("c.txt")]);
    pane.move_cursor(1); // "b.txt"
    pane.extend_selection(1); // "b.txt" and "c.txt"
    assert_eq!(pane.selection_len(), 2);

    // The folder is read again and a file has landed in it.
    pane.relist(vec![
        file("a.txt"),
        file("b.txt"),
        file("c.txt"),
        file("landed.txt"),
    ]);

    assert_eq!(
        pane.selection_len(),
        2,
        "the re-listing dropped the selection of the rows that are still there"
    );
    assert!(
        pane.is_selected(id_of(&pane, "b.txt")),
        "the first chosen row is still chosen"
    );
    assert!(
        pane.is_selected(id_of(&pane, "c.txt")),
        "and so is the second"
    );
    assert!(
        !pane.is_selected(id_of(&pane, "landed.txt")),
        "the row that just landed is not chosen: nobody chose it"
    );
    assert_eq!(
        pane.cursor().map(|r| r.entry.name.as_str()),
        Some("c.txt"),
        "the cursor is still on the row it was on"
    );

    // A row that is **gone** leaves the selection: it is not there to be
    // chosen.
    pane.relist(vec![file("a.txt"), file("b.txt")]);
    assert_eq!(
        pane.selection_len(),
        1,
        "the row that is gone cannot stay chosen"
    );
    assert!(pane.is_selected(id_of(&pane, "b.txt")));
}

#[test]
fn the_pane_reads_its_four_settings() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "[sftp]\nhidden_files = false\ndefault_sort = \"size\"\nshow_owner = false\n\
         view_mode = \"list\"\n",
    )
    .expect("the file is written");

    let settings = Settings::load(&path).expect("the file parses");
    let pane = FilePane::from_settings(&settings);

    assert!(!pane.show_hidden(), "sftp.hidden_files is read");
    assert_eq!(
        pane.sort_column(),
        SortColumn::Size,
        "sftp.default_sort is read"
    );
    assert_eq!(pane.view_mode(), ViewMode::List, "sftp.view_mode is read");
    assert!(
        pane.view_mode_note().is_some(),
        "a view mode that is not drawn says so"
    );

    // The details view is the one that is drawn, and it says nothing.
    let mut pane = FilePane::from_settings(&settings);
    pane.set_view_mode(ViewMode::Details);
    assert_eq!(pane.view_mode(), ViewMode::Details);
    assert!(
        pane.view_mode_note().is_none(),
        "the details view is drawn, so it says nothing"
    );
}

#[test]
fn the_owner_column_follows_the_setting() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let on = dir.path().join("on.toml");
    std::fs::write(&on, "[sftp]\nshow_owner = true\n").expect("the file is written");
    let off = dir.path().join("off.toml");
    std::fs::write(&off, "[sftp]\nshow_owner = false\n").expect("the file is written");

    let entry = file("a").with_owner(Owner {
        uid: 1000,
        gid: 1000,
        user: Some("web".to_string()),
        group: Some("web".to_string()),
    });

    let mut pane = FilePane::from_settings(&Settings::load(&on).expect("the file parses"));
    pane.set_entries(vec![entry.clone()]);
    assert_eq!(
        pane.owner_label(&pane.rows()[0].entry).as_deref(),
        Some("1000:1000 (web)"),
        "the owner is uid:gid and the name when there is one"
    );

    let mut pane = FilePane::from_settings(&Settings::load(&off).expect("the file parses"));
    pane.set_entries(vec![entry]);
    assert_eq!(
        pane.owner_label(&pane.rows()[0].entry),
        None,
        "with the setting off there is no owner column at all"
    );
}

// ---------------------------------------------------------------------------
// The copy and the paste
// ---------------------------------------------------------------------------

/// A clipboard the test can **read**.
///
/// The window owns the clipboard as a boxed trait object, and a test that
/// cannot look into it cannot say what the copy put there.
#[derive(Clone, Default)]
struct SharedClipboard {
    text: std::sync::Arc<std::sync::Mutex<String>>,
}

impl SharedClipboard {
    /// A clipboard holding `text`.
    fn holding(text: &str) -> SharedClipboard {
        SharedClipboard {
            text: std::sync::Arc::new(std::sync::Mutex::new(text.to_string())),
        }
    }

    /// What the clipboard holds.
    fn text(&self) -> String {
        self.text.lock().expect("the lock").clone()
    }
}

impl Clipboard for SharedClipboard {
    fn set_text(&mut self, text: &str) -> Result<(), ClipError> {
        *self.text.lock().expect("the lock") = text.to_string();
        Ok(())
    }

    fn get_text(&self) -> Result<String, ClipError> {
        Ok(self.text())
    }

    fn has_text(&self) -> bool {
        !self.text().is_empty()
    }

    fn is_available(&self) -> bool {
        true
    }
}

/// An application with the real settings, the real font and the test's own
/// clipboard.
fn an_app(clipboard: &SharedClipboard) -> TerminalApp {
    let s = emuterra_session::Settings::default();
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
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_clipboard(Box::new(clipboard.clone()))
}

/// The **copy** puts the selection's **paths** on the clipboard.
///
/// The paths and not the names: a path is what another pane — or another
/// program — needs.
#[test]
fn copy_puts_the_paths_on_the_clipboard() {
    // The **model**: every selected row is a path, and the path is the
    // folder's own with the row's name.
    let mut pane = FilePane::new();
    pane.set_entries(vec![file("a.txt"), file("b.txt")]);
    pane.move_cursor(0);
    pane.extend_selection(1);
    let plan = pane.copy_paths("/srv/notes");
    assert_eq!(
        plan.paths(),
        vec![
            "/srv/notes/a.txt".to_string(),
            "/srv/notes/b.txt".to_string()
        ],
        "every selected row is a path"
    );
    assert!(plan.refusals.is_empty(), "and nothing was refused");

    // The **window**: the copy puts the path on the clipboard.
    let clipboard = SharedClipboard::default();
    let mut app = an_app(&clipboard);
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = std::path::PathBuf::from("/srv/notes");
        tab.local.set_entries(vec![file("a.txt"), file("b.txt")]);
        tab.local.move_cursor(0);
    }

    app.files_copy_selection();
    assert_eq!(
        clipboard.text(),
        "/srv/notes/a.txt",
        "the path of the selected row is on the clipboard"
    );
}

/// A name that may not become a path component is **refused**, and a name
/// with a shell character is carried **verbatim**.
///
/// A name is **data**: it is never a command and never a fragment of one,
/// and a name that is not one component of a path never becomes one.
#[test]
fn a_hostile_name_is_refused_and_a_shell_character_is_carried_verbatim() {
    let mut pane = FilePane::new();
    // The hidden entries are shown, so the name that begins with a dot is
    // **there** to be refused — a refusal of a name nobody can see would be
    // a refusal of nothing.
    pane.set_show_hidden(true);
    pane.set_entries(vec![file("a&calc.exe"), file("../../x")]);
    pane.move_cursor(0);
    pane.extend_selection(1);

    let plan = pane.copy_paths("/srv");
    assert_eq!(
        plan.paths(),
        vec!["/srv/a&calc.exe".to_string()],
        "the shell character is carried as a path component and nothing else"
    );
    assert_eq!(plan.refusals.len(), 1, "the other name was refused");
    assert!(
        plan.refusals[0].contains("../../x"),
        "the reason names the name: {}",
        plan.refusals[0]
    );
}

/// The **paste** queues the clipboard's paths — the same enqueue `F5` makes.
#[test]
fn a_paste_queues_the_clipboards_paths() {
    let clipboard = SharedClipboard::holding("/srv/notes/a.txt");
    let mut app = an_app(&clipboard);
    app.open_files_tab();

    app.files_paste();
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.queue.rows().len(), 1, "one transfer was queued");
    assert_eq!(tab.queue.rows()[0].name, "a.txt");
}

/// **A transfer that lands in the folder the person is looking at does not
/// take the selection away.**
///
/// The re-read is the **same folder read again**, not a new one: the rows that
/// are still in it are still the ones the person chose. A person who selects
/// a second row while a background transfer finishes must not find nothing
/// selected afterwards.
#[test]
fn a_re_read_of_the_same_folder_keeps_the_selection() {
    let dir = tempfile::tempdir().expect("an isolated temporary folder");
    std::fs::write(dir.path().join("alpha.txt"), b"a").expect("a file is written");
    std::fs::write(dir.path().join("beta.txt"), b"b").expect("a file is written");

    let mut app = an_app(&SharedClipboard::holding("/srv/notes/a.txt"));
    app.open_files_tab();
    app.files_read_local(dir.path().to_path_buf());
    // The listing arrives on the local-files worker (CODE-A-9).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app
        .files_tab()
        .is_none_or(|tab| tab.local.rows().len() != 2)
    {
        app.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "the listing never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    // The person chooses the second row.
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.focus = emuterra_ui::transfer_queue::PaneSide::Local;
        tab.local.move_cursor(1);
    }
    {
        let tab = app.files_tab().expect("the tab");
        assert_eq!(tab.local.selection_len(), 1, "one row is chosen");
    }

    // A transfer lands in the folder and the window reads it again.
    std::fs::write(dir.path().join("landed.txt"), b"c").expect("a file lands");
    app.files_read_local(dir.path().to_path_buf());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.files_tab().is_none_or(|tab| {
        !tab.local
            .rows()
            .iter()
            .any(|row| row.entry.name == "landed.txt")
    }) {
        app.tick();
        assert!(
            std::time::Instant::now() < deadline,
            "the re-read never arrived"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let tab = app.files_tab().expect("the tab");
    assert_eq!(
        tab.local.selection_len(),
        1,
        "the re-read took the selection away: the row the person chose is still there"
    );
    let chosen = tab
        .local
        .rows()
        .iter()
        .find(|row| tab.local.is_selected(row.id))
        .map(|row| row.entry.name.clone());
    assert_eq!(
        chosen.as_deref(),
        Some("beta.txt"),
        "and the row that is chosen is the one the person chose"
    );
}

/// The **direction** of a paste is the pane the keyboard is in.
///
/// Into the **remote** pane the pasted paths are **local** ones and the copy
/// is an **upload**; into the **local** pane they are **remote** ones and the
/// copy is a **download**.
#[test]
fn the_direction_of_a_paste_is_the_pane_the_keyboard_is_in() {
    let clipboard = SharedClipboard::holding("/srv/notes/a.txt");
    let mut app = an_app(&clipboard);
    app.open_files_tab();
    {
        let tab = app.files_tab_mut().expect("the tab");
        tab.local_path = std::path::PathBuf::from("/home/web/notes");
        tab.remote_path = "/srv/notes".to_string();
    }

    // The **local** pane has the keyboard: the pasted path is a **remote**
    // one and the copy lands in the local folder.
    app.files_paste();
    {
        let tab = app.files_tab().expect("the tab");
        assert_eq!(tab.queue.rows().len(), 1, "one transfer was queued");
        assert_eq!(tab.queue.rows()[0].name, "a.txt");
    }

    // The **remote** pane has the keyboard: the pasted path is a **local**
    // one and the copy lands on the server.
    let tab = app.files_tab_mut().expect("the tab");
    tab.focus = emuterra_ui::transfer_queue::PaneSide::Remote;
    app.files_paste();
    let tab = app.files_tab().expect("the tab");
    assert_eq!(tab.queue.rows().len(), 2, "another transfer was queued");
    assert_eq!(tab.queue.rows()[1].name, "a.txt");

    // The **destinations** are where the direction shows: the local folder
    // for the local pane, the server's folder for the remote one.
    let sources = vec!["/srv/notes/a.txt".to_string()];
    let tab = app.files_tab().expect("the tab");
    let into_local = tab.plan_paste(&sources, emuterra_ui::transfer_queue::PaneSide::Local);
    assert_eq!(
        into_local.transfers[0].destination, "/home/web/notes/a.txt",
        "into the local pane the copy is a download"
    );
    let into_remote = tab.plan_paste(&sources, emuterra_ui::transfer_queue::PaneSide::Remote);
    assert_eq!(
        into_remote.transfers[0].destination, "/srv/notes/a.txt",
        "into the remote pane the copy is an upload"
    );
}
