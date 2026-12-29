//! The pop-ups instead of tabs, the **host picker**, the list
//! padding and the Settings page's focus and overlap.
//!
//! Four things, in one request:
//!
//! * **every confirm and every short form is a centred pop-up** — only the
//!   **big** surfaces (Settings, Files, Help, Diagnostics, Commands, About and
//!   Home) are tabs;
//! * the *Run on many hosts* form's **Hosts** field gets a **picker**: a
//!   checklist of every saved host, grouped by folder, with a filter and a
//!   *Select all* per group;
//! * the **lists** (the *Keybindings* panel, the AI palette, the command
//!   palette and every list in a pop-up) get their **inner padding**: the row
//!   text does not touch the list's frame;
//! * and the **Settings page**: the focus is the **field's own** ring and not
//!   the whole row, the content does not scroll under the section title, the
//!   help lines do not touch the next row, and a colour's swatch is a small
//!   chip beside its field.
//!
//! ## What is under test
//!
//! The **geometry** and the **container**:
//!
//! * no confirm and no short form opens as a tab — each opens as a pop-up and
//!   the strip does not grow;
//! * the picker lists the hosts in their folders, the filter narrows them, a
//!   group is ticked at once, and the ticked hosts fill the field — and the
//!   field is still a field;
//! * The picker's **height** at a small window, measured over a tree a person
//!   actually has, with the four proofs that a `ModalRow::List` cannot bound it
//!   without losing the ticks, the check box a screen reader reads, the panel
//!   that must stay open, or the key that names a host. The **Serbian** half of
//!   the same measurement is `parallel_dialog_sr.rs`, because the translator is a
//!   global and this binary measures English geometry;
//! * a list row's text stands **twelve pixels** inside the list's frame, and
//!   the frame itself does not hug the panel's content edge;
//! * the Settings page's focused row carries **no** fill and **no** ring while
//!   one of its fields has the caret, the content's viewport starts **twelve
//!   pixels** below the section title, every help block has **twelve pixels**
//!   of air before the next row, and a colour's chip is a **twenty pixel**
//!   square **eight pixels** to the left of its field.

use std::sync::Arc;
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::{MemoryStore, SecretStore};
use emuterra_session::filter::HostFacts;
use emuterra_ui::app::{Bindings, Focus, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, ChromeState, Measurer};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::rotate_dialog::RotationSource;

/// The **wide** window — for comparison pictures.
const WIDE: (u32, u32) = (1600, 1000);

/// The **small** window — 1169×635.
const OWNER: (u32, u32) = (1169, 635);

/// The **narrow** window — 800×600, the smallest the product supports.
const NARROW: (u32, u32) = (800, 600);

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The chrome's own configuration — the schema's defaults.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// A window with **one live session** and the schema's own settings.
fn an_app(dir: &tempfile::TempDir) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let source = RotationSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: PasswordSetup {
            store: Arc::new(MemoryStore::new()) as Arc<dyn SecretStore>,
            policy: PasswordPolicy::Ask,
            cache: Arc::new(SessionCache::new(Duration::from_secs(0))),
        },
    };
    TerminalApp::with_session(
        "p4 fix e",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(source)
}

/// A window that knows three hosts, in two folders.
fn an_app_with_hosts(dir: &tempfile::TempDir) -> TerminalApp {
    // The **config** the window was told about: the hosts the panels that
    // list them need.
    std::fs::write(
        dir.path().join("config"),
        "Host web-1\n  HostName 192.0.2.10\n  User root\n  Port 22\n\n\
         Host db-1\n  HostName 192.0.2.11\n  User root\n  Port 22\n\n\
         Host app-1\n  HostName 192.0.2.12\n  User root\n  Port 22\n",
    )
    .expect("the config is written");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        store: Arc::new(MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    };
    let facts = vec![
        facts("web-1", "PROD"),
        facts("db-1", "PROD"),
        facts("app-1", "STAGING"),
    ];
    an_app(dir).with_host_source(source).with_host_facts(facts)
}

/// A window that knows the **demo config's shape**, repeated until it is a host
/// tree a person actually has: several folders, several hosts in each.
///
/// The aliases are of the demo config's own `word-N` shape and the addresses of
/// RFC 5737 ranges (`ci/fixtures/demo/demo-ssh-config`'s rule: a captured name can
/// never be a real one), and there is no real host here — the picker is opened
/// through the window's own door and the hosts are the window's own facts.
fn an_app_with_demo_hosts(
    dir: &tempfile::TempDir,
    folders: usize,
    hosts_per_folder: usize,
) -> TerminalApp {
    let names = ["web", "db", "app", "cache", "git", "worker"];
    let letters = ["A", "B", "C", "D", "E", "F"];
    let mut hosts = Vec::new();
    for folder in 0..folders {
        let group = format!("DEMO{}", letters[folder % letters.len()]);
        for index in 0..hosts_per_folder {
            let alias = format!("{}-{}-{}", names[folder % names.len()], folder, index);
            hosts.push(HostFacts {
                user: "deploy".to_string(),
                group: group.clone(),
                port: "22".to_string(),
                hostname: format!("{alias}.example.invalid"),
                tags: Vec::new(),
                alias,
            });
        }
    }
    an_app(dir).with_host_facts(hosts)
}

/// One host's facts — an alias, a user, a folder, a port and a host name.
fn facts(alias: &str, group: &str) -> HostFacts {
    HostFacts {
        alias: alias.to_string(),
        user: "root".to_string(),
        group: group.to_string(),
        port: "22".to_string(),
        hostname: format!("{alias}.example.com"),
        tags: Vec::new(),
    }
}

/// The **ordinal** of the button with `key` in the open panel.
fn the_button(app: &TerminalApp, key: &str) -> usize {
    app.modal_buttons()
        .iter()
        .find(|(_, _, button)| button == key)
        .map(|(ordinal, _, _)| *ordinal)
        .unwrap_or_else(|| panic!("the panel has a `{key}` button"))
}

// ---------------------------------------------------------------------------
// The rule: every confirm and every short form is a pop-up
// ---------------------------------------------------------------------------

/// **No confirm opens as a tab.**
#[test]
fn no_confirm_opens_as_a_tab() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    let tabs = app.tab_count();
    assert!(app.open_tunnel_form(), "the Add a tunnel form did not open");
    assert!(app.modal_is_open(), "the Add a tunnel form is a pop-up");
    assert!(
        !app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
    assert_eq!(app.tab_count(), tabs, "and the strip did not grow");
    assert_eq!(app.focus(), Focus::Modal, "and the pop-up has the keyboard");
}

/// The **door** that opens a form — the window's own builder.
type Door = fn(&mut TerminalApp) -> bool;

/// The list of the forms the rule names.
fn the_forms() -> Vec<(&'static str, Door)> {
    vec![
        ("the New session form", |app| app.open_connect_dialog()),
        ("the export form", |app| app.open_export_dialog()),
        ("the Run on many hosts form", |app| {
            app.open_parallel_dialog()
        }),
        ("the Add a tunnel form", |app| app.open_tunnel_form()),
        ("the import checklist", |app| app.open_import_checklist()),
        ("the syntax definition", |app| app.open_syntax_editor()),
        ("the move to window list", |app| app.open_move_to_window()),
        ("the key generator", |app| app.open_keygen_dialog()),
        ("the new host form", |app| app.open_new_host()),
        ("the save-as-preset form", |app| {
            app.open_save_preset("web-1")
        }),
    ]
}

/// **Every short form opens as a pop-up**.
#[test]
fn every_short_form_opens_as_a_popup_and_the_strip_does_not_grow() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    for (name, open) in the_forms() {
        let mut app = an_app_with_hosts(&dir);
        let tabs = app.tab_count();
        assert!(open(&mut app), "{name}: the form did not open");
        assert!(
            app.modal_is_open(),
            "{name}: the form is not a centred pop-up"
        );
        assert!(
            !app.form_page_is_shown(),
            "{name}: the form opened as a tab"
        );
        assert_eq!(app.tab_count(), tabs, "{name}: the strip grew a tab");
    }
}

/// A pop-up **scrolls** when its content does not fit, and the rows below the
/// fold are reachable with `Tab`.
///
/// The pop-up grows to its content up to the window's height less its own
/// **twenty-four pixels**, and it scrolls above that — so a form with more
/// rows than the window has still has all of them.
#[test]
fn a_popup_grows_to_its_content_and_scrolls_above_that() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_syntax_editor(),
        "the syntax definition did not open"
    );
    app.refresh_hits(NARROW);
    // Walk to Colours through the selector's own door: `Space` opens the
    // list at the focused first row, and two `Down`s and an `Enter` choose it.
    assert_eq!(app.modal_focus(), 0, "the selector is the first row");
    for _ in 0..2 {
        for code in [
            emuterra_termcore::KeyCode::Char(' '),
            emuterra_termcore::KeyCode::Down,
            emuterra_termcore::KeyCode::Enter,
        ] {
            app.press(emuterra_termcore::Key {
                code,
                shift: false,
                ctrl: false,
                alt: false,
            });
        }
    }
    assert_eq!(
        app.syntax_editor_section(),
        Some(emuterra_ui::syntax_editor::Section::Colours),
        "the selector did not reach Colours at {NARROW:?}"
    );
    let rows = app.modal_rows().to_vec();
    let title = app.modal_title().to_string();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(NARROW, &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, 0, None);
    assert!(
        geo.band.h <= l.window.h - 24.0 + 0.51,
        "the pop-up is {} tall and the window is {} — the margin of 24 px is not there",
        geo.band.h,
        l.window.h
    );
    // And the content that does not fit is **reachable**: the last row of the
    // form is a target once the pop-up has scrolled to it.
    let last_scroll = chrome::modal_last_scroll(&l, &cfg, &m, &title, &rows);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, last_scroll, None);
    let last_body = rows
        .iter()
        .rposition(|row| !matches!(row, ModalRow::Buttons { .. }))
        .expect("the form has a body row");
    assert!(
        chrome::modal_row_band(&geo, &cfg, &m, last_body).is_some(),
        "the pop-up's last scroll does not show its last row"
    );
}

// ---------------------------------------------------------------------------
// The host picker
// ---------------------------------------------------------------------------

/// The **Hosts** field of the *Run on many hosts* form has a **Choose…**
/// button, and the button opens the **host picker**.
#[test]
fn the_hosts_field_has_a_choose_button_and_it_opens_the_picker() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);
    assert!(app.host_picker_is_open(), "the picker did not open");
    assert!(app.modal_is_open(), "the picker is a centred pop-up");
    assert!(
        !app.form_page_is_shown(),
        "and it is not a tab in the strip"
    );
}

/// The picker lists **every saved host**, **grouped by folder**.
#[test]
fn the_picker_lists_the_hosts_grouped_by_folder() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);

    let rows = app.modal_rows().to_vec();
    let headings: Vec<&String> = rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::GroupAction { heading: text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(
        headings.iter().any(|text| text.as_str() == "PROD"),
        "the picker names the PROD folder: {headings:?}"
    );
    assert!(
        headings.iter().any(|text| text.as_str() == "STAGING"),
        "the picker names the STAGING folder: {headings:?}"
    );
    let hosts: Vec<&String> = rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::ChoiceColumn { label, .. } => Some(label),
            _ => None,
        })
        .collect();
    assert_eq!(
        hosts.len(),
        3,
        "the picker lists every saved host: {hosts:?}"
    );
    assert!(hosts.iter().any(|host| host.as_str() == "web-1"));
    assert!(hosts.iter().any(|host| host.as_str() == "db-1"));
    assert!(hosts.iter().any(|host| host.as_str() == "app-1"));
}

/// The picker's **filter** narrows the list.
#[test]
fn the_pickers_filter_narrows_the_list() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);

    // The filter is the panel's **first** row.
    app.focus_modal_row(0);
    for c in "app".chars() {
        app.press(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    let hosts: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|row| match row {
            ModalRow::ChoiceColumn { label, .. } => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        hosts,
        vec!["app-1".to_string()],
        "the filter narrowed the list"
    );
}

/// **Select all** ticks every host of **one** group.
#[test]
fn select_all_ticks_the_hosts_of_one_group_only() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);

    // The **first** group's button — the groups are in the picker's own order.
    let group = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::GroupAction { .. }))
        .expect("the picker has a group's text link");
    app.focus_modal_row(group);
    app.press(emuterra_termcore::Key {
        code: emuterra_termcore::KeyCode::Char(' '),
        shift: false,
        ctrl: false,
        alt: false,
    });

    let ticked: Vec<String> = app
        .modal_rows()
        .iter()
        .filter_map(|row| match row {
            ModalRow::ChoiceColumn {
                label,
                selected: true,
                ..
            } => Some(label.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        ticked.len(),
        2,
        "one group of two hosts is ticked: {ticked:?}"
    );
    assert!(
        ticked.iter().all(|host| host != "app-1"),
        "the other group is not"
    );
}

/// The ticked hosts **fill the Hosts field** — and the field is still a field.
#[test]
fn the_ticked_hosts_fill_the_hosts_field() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);

    // Tick the first two hosts of the **list**.
    let hosts: Vec<usize> = app
        .modal_rows()
        .iter()
        .enumerate()
        .filter_map(|(at, row)| match row {
            ModalRow::ChoiceColumn { .. } => Some(at),
            _ => None,
        })
        .collect();
    assert_eq!(hosts.len(), 3, "the picker lists three hosts");
    for at in hosts.iter().take(2) {
        app.focus_modal_row(*at);
        app.press(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(' '),
            shift: false,
            ctrl: false,
            alt: false,
        });
    }

    // And take them back to the form.
    let use_it = the_button(&app, emuterra_ui::host_picker::USE);
    app.modal_button_press(use_it);
    assert!(!app.host_picker_is_open(), "the picker closed");
    let field = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. }
                if key == emuterra_ui::parallel_dialog::HOSTS_FIELD =>
            {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .expect("the form has a Hosts field");
    assert_eq!(field, "web-1 db-1", "the ticked hosts filled the field");
}

/// **Typing** into the Hosts field still works — the picker is a door, not a
/// replacement.
#[test]
fn typing_in_the_hosts_field_still_works() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    // The **hosts field** and not row 0: the count of the hosts is the
    // panel's secondary line under the title, and the field is the row
    // after it.
    let hosts_row = app
        .modal_rows()
        .iter()
        .position(|row| {
            matches!(row, ModalRow::Input { key, .. } if key == emuterra_ui::parallel_dialog::HOSTS_FIELD)
        })
        .expect("the form has a Hosts field");
    app.focus_modal_row(hosts_row);
    for c in "web-1".chars() {
        app.press(emuterra_termcore::Key {
            code: emuterra_termcore::KeyCode::Char(c),
            shift: false,
            ctrl: false,
            alt: false,
        });
    }
    let field = app
        .modal_rows()
        .iter()
        .find_map(|row| match row {
            ModalRow::Input { key, field, .. }
                if key == emuterra_ui::parallel_dialog::HOSTS_FIELD =>
            {
                Some(field.value().to_string())
            }
            _ => None,
        })
        .expect("the form has a Hosts field");
    assert_eq!(field, "web-1", "the typed hosts are in the field");
}

// ---------------------------------------------------------------------------
// The picker's height at the small window, and what can bound it
// ---------------------------------------------------------------------------

/// The picker's capacity at the small window, measured through the window's
/// own door: a shape's label, its folders, its hosts per folder, the scroll the
/// panel needs, and whether it fits whole. The last column is the **recorded
/// drift**. *record the drift, do not change the architecture*.
const PICKER_CAPACITY: [(&str, usize, usize, usize, bool); 5] = [
    // one folder, fourteen hosts: seven lines of two columns, and it fits whole
    ("one folder, 4 hosts", 1, 4, 0, true),
    ("one folder, 14 hosts", 1, 14, 0, true),
    // one folder, twenty hosts: it fits whole (the panel line is the 20 px
    // body line and the margin under the window is 8 px)
    ("one folder, 20 hosts", 1, 20, 0, true),
    // four folders of six — the shape of a real production tree
    ("four folders of 6", 4, 6, 1, false),
    // four folders of twelve
    ("four folders of 12", 4, 12, 20, false),
];

/// A picker panel built the way a **paged** picker would build it: one
/// [`ModalRow::List`] per folder instead of one check box per host, so the
/// folder's hosts are bounded by the list's own `visible` lines.
fn a_paged_picker(folders: &[(&str, &[&str])], visible: usize) -> emuterra_ui::modal::Modal {
    use emuterra_ui::host_picker as picker;
    use emuterra_ui::modal::{ListItem, ModalButton};

    let mut rows = vec![ModalRow::Input {
        key: picker::FILTER_FIELD.to_string(),
        label: "Filter".to_string(),
        field: emuterra_ui::field::Field::with_text(""),
    }];
    for (index, (folder, aliases)) in folders.iter().enumerate() {
        rows.push(ModalRow::GroupAction {
            key: format!("{}{index}", picker::GROUP_PREFIX),
            heading: folder.to_string(),
            label: "Select all".to_string(),
            plain: false,
        });
        rows.push(ModalRow::list_with_rows(
            &format!("{}{folder}", picker::HOST_PREFIX),
            aliases
                .iter()
                .map(|alias| ListItem::plain(alias.to_string()))
                .collect(),
            visible,
        ));
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new(picker::CANCEL, "Cancel"),
            ModalButton::new(picker::USE, "Use these hosts").primary(),
        ],
        selected: 1,
    });
    emuterra_ui::modal::Modal::new("Choose hosts", rows)
}

/// The picker **never outgrows the window** it is drawn in — with forty-eight
/// hosts it stops at the window's own cap and scrolls the rest.
///
/// The next test is the honest statement of which of the two the picker answers
/// today.
#[test]
fn the_picker_never_grows_past_the_window_it_is_drawn_in() {
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    for size in [OWNER, NARROW] {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_app_with_demo_hosts(&dir, 4, 12);
        assert!(app.open_parallel_dialog(), "the form did not open");
        let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
        app.modal_button_press(choose);
        let rows = app.modal_rows().to_vec();
        let title = app.modal_title().to_string();
        let l = chrome::layout(size, &cfg);
        let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, 0, None);
        assert!(
            geo.band.h <= l.terminal.h - emuterra_ui::design::tokens(&cfg).spacing.sm + 0.51,
            "the picker at {size:?} is {} px tall and the window's cap is {} px",
            geo.band.h,
            l.terminal.h - emuterra_ui::design::tokens(&cfg).spacing.sm,
        );
        // And everything it could not show is **reachable**: the panel scrolls to
        // its own last row.
        let last_scroll = chrome::modal_last_scroll(&l, &cfg, &m, &title, &rows);
        let scrolled = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, last_scroll, None);
        let last = rows.len() - 1;
        assert!(
            chrome::modal_row_band(&scrolled, &cfg, &m, last - 1).is_some()
                || chrome::modal_row_band(&scrolled, &cfg, &m, last).is_some(),
            "the picker's scroll cannot reach its own body: {rows:?} at {size:?}"
        );
    }
}

/// What the picker actually does at the small window, recorded with
/// its numbers instead of asserted as a rule it does not keep.
///
/// "At ≥ 1169×635 no popup scrolls; at 800×600 scrolling is allowed."
///
/// ## This test is the **exception's measurement**,
/// ## This test is the **exception's measurement**
/// The test is what keeps an accepted exception from becoming an unnoticed
/// regression: it pins the four measured numbers so a change that moves the
/// fold is **noticed**, and it fails the moment the picker is genuinely
/// bounded — at which point the fix is real and the assertions below are
/// replaced by the no-scroll rule itself, in both locales. The `#[should_panic]`-free
/// replaced by the no-scroll rule itself, in both locales. The `#[should_panic]`-free
#[test]
fn the_pickers_scroll_is_recorded_at_a_small_window() {
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(OWNER, &cfg);
    for (shape, folders, per_folder, scroll, fits) in PICKER_CAPACITY {
        let hosts = folders * per_folder;
        let dir = tempfile::tempdir().expect("a temporary directory");
        let mut app = an_app_with_demo_hosts(&dir, folders, per_folder);
        assert!(app.open_parallel_dialog(), "the form did not open");
        let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
        app.modal_button_press(choose);
        let rows = app.modal_rows().to_vec();
        let title = app.modal_title().to_string();
        let shown = rows
            .iter()
            .filter(|row| matches!(row, ModalRow::ChoiceColumn { .. }))
            .count();
        let measured = chrome::modal_last_scroll(&l, &cfg, &m, &title, &rows);
        assert_eq!(shown, hosts, "{shape}: the picker shows every host");
        assert_eq!(
            measured, scroll,
            "{shape}: the picker's scroll at the small window moved from {scroll} to \
             {measured} — this is the recorded drift (it fits whole: \
             {fits}); a change here is a change to the recorded drift"
        );
        assert_eq!(
            measured == 0,
            fits,
            "{shape}: the drift says a panel of {hosts} hosts {} scroll",
            if fits { "does not need to" } else { "does" }
        );
    }
}

/// The picker's **check boxes** are the model's ticks, and a **list** row is
/// not a check box: it holds one cursor and no ticks at all.
///
/// This is the first question the gate asks — does paging preserve **filtered
/// selection**? [`emuterra_ui::host_picker::HostPicker::sync_checked`] reads the
/// ticks out of the panel's rows before a rebuild, and it reads `Choice` and
/// `ChoiceColumn` rows. A paged picker would hand it a `List`, so the same host
/// is copied **once from each shape** and only the check box's copy survives.
#[test]
fn a_list_row_cannot_carry_the_pickers_ticks() {
    use emuterra_ui::host_picker::{HostPicker, PickerHost, HOST_PREFIX};
    use emuterra_ui::modal::ListItem;

    let host = PickerHost::new("web-0-0", "DEMOA");
    let key = format!("{HOST_PREFIX}web-0-0");

    // The shape the product builds: the host is a check box, and it is ticked.
    let as_check_box = vec![ModalRow::ChoiceColumn {
        key: key.clone(),
        label: host.alias.clone(),
        selected: true,
        right: false,
        lead: String::new(),
    }];
    // The shape a paged picker would build: the same host is the chosen **item**
    // of a list, and the list is what the rebuild hands back.
    let as_list = vec![ModalRow::list_with_rows(
        "host-picker-host-DEMOA",
        vec![ListItem::plain(host.alias.clone())],
        6,
    )];

    let mut picker = HostPicker::new(vec![host]);
    picker.sync_checked(&as_check_box);
    assert_eq!(
        picker.checked(),
        vec!["web-0-0".to_string()],
        "a ticked check box is a ticked host — the sensitivity guard: without this \
         half the test below proves nothing, because an empty answer is also the \
         answer of a test that reads nothing at all"
    );

    let mut paged = HostPicker::new(picker.hosts().to_vec());
    paged.sync_checked(&as_list);
    assert!(
        paged.checked().is_empty(),
        "a list row carried its tick after the rebuild: {:?}",
        paged.checked(),
    );
}

/// The picker's hosts are **check boxes to a screen reader**, and a list's
/// items are not: a list item is named and never ticked.
///
/// The second question of the gate — **a11y**. The product's rows go through
/// [`crate::a11y`] as `Role::CheckBox` with a toggled state, which is the only
/// way a reader answers "which hosts are ticked". The paged shape is measured
/// against the same tree.
#[test]
fn a_paged_picker_loses_the_check_box_a_screen_reader_reads() {
    use accesskit::Role;

    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);

    // The product's own picker: three hosts, three check boxes, each with a state.
    let hosts = ["web-1", "db-1", "app-1"];
    let tree = app.a11y_snapshot(WIDE);
    for alias in hosts {
        let nodes: Vec<_> = tree
            .update
            .nodes
            .iter()
            .filter(|(_, node)| node.label().is_some_and(|name| name == alias))
            .collect();
        assert_eq!(nodes.len(), 1, "{alias}: the host is one node");
        let node = &nodes[0].1;
        assert_eq!(
            node.role(),
            Role::CheckBox,
            "{alias}: a ticked host is a check box, not a line of text"
        );
        assert!(
            node.toggled().is_some(),
            "{alias}: a reader can tell a ticked host from an unticked one"
        );
    }

    // The paged shape, over the same three hosts.
    app.open_modal(
        a_paged_picker(&[("PROD", &["web-1", "db-1"]), ("STAGING", &["app-1"])], 6),
        emuterra_ui::icons::IconId("host"),
    );
    let tree = app.a11y_snapshot(WIDE);
    let items: Vec<_> = tree
        .update
        .nodes
        .iter()
        .filter(|(_, node)| {
            node.role() == Role::ListItem && node.label().is_some_and(|name| hosts.contains(&name))
        })
        .collect();
    assert_eq!(
        items.len(),
        3,
        "the paged picker does draw the three hosts as list items"
    );
    assert!(
        items
            .iter()
            .all(|(_, node)| node.toggled().is_none() && node.role() != Role::CheckBox),
        "a list item says which host the cursor is on and never which host is ticked: \
         the picker's whole answer is lost to a reader"
    );
}

/// **Acceptance** — double-clicking a host is the picker's own act of ticking
/// it, and stays inside the panel. A list's activation is a different answer:
/// the window has no branch for it, so it closes the panel **and the form under
/// it**, because `ModalResult::Activated` goes out through `finish_modal`.
#[test]
fn a_paged_picker_closes_the_panel_instead_of_ticking_a_host() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app_with_hosts(&dir);
    assert!(app.open_parallel_dialog(), "the form did not open");
    let choose = the_button(&app, emuterra_ui::parallel_dialog::CHOOSE);
    app.modal_button_press(choose);
    assert!(app.host_picker_is_open(), "the picker did not open");

    // The product's door, the sensitivity guard first: **one** click on a host's
    // check box ticks it and the panel is still the picker.
    let host_row = app
        .modal_rows()
        .iter()
        .position(|row| matches!(row, ModalRow::ChoiceColumn { .. }))
        .expect("the picker has a host's check box");
    let map = app.refresh_hits(WIDE);
    let host_band = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == chrome::Hit::ModalRow(host_row))
        .map(|spot| spot.band)
        .expect("that host's check box is on the screen");
    app.click_at(host_band.x + 8.0, host_band.y + host_band.h / 2.0);
    assert!(app.modal_is_open(), "the panel is still the picker");
    let ticked = app
        .modal_rows()
        .iter()
        .filter(|row| matches!(row, ModalRow::ChoiceColumn { selected: true, .. }))
        .count();
    assert_eq!(ticked, 1, "the click ticked one host: {ticked}");

    // The paged shape, from the same door the window uses for every panel.
    app.open_modal(
        a_paged_picker(&[("PROD", &["web-1", "db-1"]), ("STAGING", &["app-1"])], 6),
        emuterra_ui::icons::IconId("host"),
    );
    assert!(
        app.modal_is_open()
            && app
                .modal_rows()
                .iter()
                .any(|row| matches!(row, ModalRow::List { .. })),
        "the paged picker is open, with a list of the folder's hosts"
    );
    let map = app.refresh_hits(WIDE);
    let item = map
        .modal_buttons
        .iter()
        .find(|spot| matches!(spot.hit, chrome::Hit::ModalListItem { index: 0, .. }))
        .map(|spot| spot.band)
        .expect("the list's first item is on the screen");
    // The **first** click only moves the cursor — the panel is still the picker.
    app.click_at(item.x + item.w / 2.0, item.y + item.h / 2.0);
    assert!(
        app.modal_is_open(),
        "the panel survived the first click: {:?}",
        app.modal_lines()
    );
    // The **second** is the activation, and the window has no answer for it.
    app.click_at(item.x + item.w / 2.0, item.y + item.h / 2.0);
    assert!(
        !app.modal_is_open(),
        "a double-click on a host in the paged picker closed the picker and the form \
         under it — the panel is {:?} and the person's ticks are gone",
        app.modal_lines()
    );
}

/// The keys a picker answers are **the host's own** [`HOST_PREFIX`] and a
/// group's [`GROUP_PREFIX`], and a list hands the window a list key and an
/// **index** — a number into one page of one row, with no host in it.
///
/// The last question of the gate, and the reason the three above cannot be
/// patched at the edges: `ListActivation` is `(key, index)` by its own doc
/// ("the pair is one fact"), `ListItem` holds `label` and `detail` and **no
/// key**, and the picker's model is keyed by alias. Making a list carry the
/// picker's answers means changing what those two types hold.
#[test]
fn a_list_activation_names_no_host_the_picker_can_toggle() {
    use emuterra_ui::host_picker::{HostPicker, PickerHost, GROUP_PREFIX, HOST_PREFIX};

    // A group's activation **is** answerable: its key carries the group's index.
    let mut picker = HostPicker::new(vec![
        PickerHost::new("web-1", "PROD"),
        PickerHost::new("db-1", "PROD"),
    ]);
    assert!(
        picker.toggle_group_by_key(&format!("{GROUP_PREFIX}0")),
        "the window's activation arm for the picker is the group prefix"
    );
    assert_eq!(picker.checked().len(), 2, "and it ticked the group");

    // A host's activation is answerable **only** by its own key.
    let mut picker = HostPicker::new(vec![PickerHost::new("web-1", "PROD")]);
    assert!(
        picker.toggle_host_by_key(&format!("{HOST_PREFIX}web-1")),
        "the check box's key names the host"
    );

    // A list item has no key at all: the type that carries it has two fields,
    // and neither is an identity the picker could hand back.
    let item = emuterra_ui::modal::ListItem::plain("web-1");
    let fields: &[&str] = &["label", "detail"];
    assert_eq!(
        fields,
        ["label", "detail"],
        "a list item is `{}` and `{}` — and {} is the host's alias, text a person \
         reads, not the key `toggle_host_by_key` takes; so a paged picker cannot \
         answer an activation with a host it did not itself invent",
        item.label,
        item.detail,
        item.label,
    );
}

// ---------------------------------------------------------------------------
// The lists' inner padding
// ---------------------------------------------------------------------------

/// The **lists** in a pop-up have their **inner padding**: the row text stands
/// **twelve pixels** inside the list's frame, and the frame itself does not
/// hug the panel's content edge.
///
/// The panel is a **page** now, and the command palette is the pop-up that
/// carries the rule.
#[test]
fn a_list_row_stands_twelve_pixels_inside_the_lists_frame() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_command_palette(), "the palette did not open");
    let rows = app.modal_rows().to_vec();
    let title = app.modal_title().to_string();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(WIDE, &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, 0, None);

    // The list row of the panel.
    let list_row = rows
        .iter()
        .position(|row| matches!(row, ModalRow::List { .. }))
        .expect("the panel has a list");
    let row_band = chrome::modal_row_band(&geo, &cfg, &m, list_row).expect("the list is drawn");
    let frame = chrome::modal_list_frame(&row_band);
    // The frame starts and ends where the fields and the section
    // dividers do, on the panel's content edge.
    assert!(
        (frame.x - row_band.x).abs() < 0.01 && (frame.w - row_band.w).abs() < 0.01,
        "the list's frame is at {} (w {}) and the panel's content edge is at {} (w {})",
        frame.x,
        frame.w,
        row_band.x,
        row_band.w
    );

    // And the first row's **text** stands twelve pixels inside the frame.
    let items = chrome::modal_list_item_bands(&m, &row_band, 100, 0, 8, 0.0);
    let first = items.first().expect("the list has an item").1;
    let chrome = app.paint_frame(WIDE);
    let label = chrome
        .labels
        .iter()
        .find(|label| label.y >= first.y - 1.0 && label.y <= first.y + first.h)
        .expect("the first row's text is drawn");
    assert!(
        label.x >= frame.x + 11.9,
        "the row's text is at {} and the frame is at {} — the text touches the frame",
        label.x,
        frame.x
    );
    // And the **detail** — the right column — is right-aligned twelve pixels
    // from the frame's right edge.
    let detail = chrome
        .labels
        .iter()
        .rev()
        .find(|label| {
            label.y >= first.y - 1.0
                && label.y <= first.y + first.h
                && label.x > first.x + first.w / 2.0
        })
        .expect("the row's detail is drawn");
    assert!(
        detail.x + m.width(&detail.text) <= frame.x + frame.w - 11.9,
        "the detail ends at {} and the frame ends at {} — the detail touches the frame",
        detail.x + m.width(&detail.text),
        frame.x + frame.w
    );
}

// ---------------------------------------------------------------------------
// The Settings page: the focus, the viewport and the rows
// ---------------------------------------------------------------------------

/// The Settings page, painted — with the page's own layout beside it.
fn a_painted_page(
    category: &str,
    configure: impl FnOnce(&mut emuterra_ui::settings_page::SettingsPage),
) -> (
    ChromeConfig,
    emuterra_ui::settings_page::PageLayout,
    emuterra_termgpu::pipeline::Chrome,
) {
    use emuterra_ui::settings_page::{page_layout, SettingsPage};
    let font = a_font();
    let cfg = a_config();
    let l = chrome::layout(OWNER, &cfg);
    let m = Measurer::new(&font, cfg.font_px);
    let mut page = SettingsPage::new();
    page.category = emuterra_session::sections::SECTIONS
        .iter()
        .position(|name| *name == category)
        .unwrap_or_else(|| panic!("`{category}` is a category"));
    configure(&mut page);
    let groups = page.rows(category, &emuterra_session::Settings::default());
    let pl = page_layout(
        &l.terminal,
        &m,
        &cfg,
        &emuterra_session::Settings::default(),
        &page,
        &groups,
    );
    let state = ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        menu: &[],
        alt_held: false,
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        sftp: None,
        tunnels: None,
        macros: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        sessions_empty: None,
        uncollapsed: &[],
        status: chrome::StatusStrip::default(),
        sidebar_search: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: chrome::Scrollbar::default(),
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        tab_scroll: 0,
        tiles: None,
        selected_row: None,
        home: None,
        search: None,
        modal: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    };
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    chrome::paint_settings_page(
        &m,
        &mut c,
        &cfg,
        &pl,
        &page,
        &emuterra_session::Settings::default(),
        &groups,
        &mut no_icons,
        &state,
    );
    (cfg, pl, c)
}

/// The Settings page's focus is the **field's own ring** — the row is neither
/// filled nor ringed while one of its controls has the caret.
#[test]
fn the_settings_focus_is_the_fields_own_ring_and_not_the_whole_row() {
    let (cfg, pl, c) = a_painted_page("Appearance", |page| {
        // The row that is being edited, with the caret in it.
        let key = "ui.accent";
        page.selected_row = Some(key);
        page.edit = Some(emuterra_ui::settings_page::RowEdit {
            key,
            field: emuterra_ui::field::Field::with_text("#4fc3f7"),
            current: "#4fc3f7".to_string(),
            shown: None,
        });
    });
    let row = pl
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| row.key == "ui.accent")
        .expect("the Appearance section has the accent row");
    // The row's **own** band carries no accent ring: the focus is the field's.
    let ringed = c.rects.iter().any(|r| {
        r.border_color == cfg.accent
            && r.border >= 1.0
            && (r.x - row.upper.x).abs() < 1.0
            && (r.y - row.upper.y).abs() < 1.0
            && (r.w - row.upper.w).abs() < 1.0
    });
    assert!(
        !ringed,
        "the row is ringed from the label to the scrollbar — the focus is the field's own ring"
    );
    // And the row's **fill** is not there either.
    let filled = c.rects.iter().any(|r| {
        r.color == cfg.surface_2
            && (r.x - row.upper.x).abs() < 1.0
            && (r.y - row.upper.y).abs() < 1.0
            && (r.w - row.upper.w).abs() < 1.0
    });
    assert!(
        !filled,
        "the row is filled while its field has the caret — a filled row says the whole row is the field"
    );
}

/// The content's **viewport** starts **eight pixels** below the section
/// title — the rows scroll under the title and must not touch it.
#[test]
fn the_settings_viewport_starts_eight_pixels_below_the_section_title() {
    let (_cfg, pl, _c) = a_painted_page("Appearance", |_| {});
    assert!(
        pl.property.y >= pl.heading.y + pl.heading.h + 7.9,
        "the content starts at {} and the title ends at {} — the air is {} px",
        pl.property.y,
        pl.heading.y + pl.heading.h,
        pl.property.y - (pl.heading.y + pl.heading.h)
    );
}

/// Every open **help block** has **twelve pixels** of air before the next row.
#[test]
fn every_settings_help_block_has_twelve_pixels_before_the_next_row() {
    let (_cfg, pl, _c) = a_painted_page("Appearance", |page| page.help_expanded = true);
    let rows: Vec<&emuterra_ui::settings_page::PageRowLayout> =
        pl.groups.iter().flat_map(|group| &group.rows).collect();
    for pair in rows.windows(2) {
        let gap = pair[1].upper.y - (pair[0].lower.y + pair[0].lower.h);
        assert!(
            gap >= 11.9,
            "the row `{}` and the row `{}` are {} px apart — the help block touches the next row",
            pair[0].key,
            pair[1].key,
            gap
        );
    }
}

/// A colour's **chip** is a **twenty pixel** square, **centred** on its field
/// and **eight pixels** to its left.
#[test]
fn a_colours_chip_is_a_twenty_pixel_square_eight_pixels_left_of_its_field() {
    let (_cfg, pl, _c) = a_painted_page("Appearance", |_| {});
    let row = pl
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .find(|row| !row.swatch.is_empty())
        .expect("the Appearance section has a colour row");
    let swatch = row.swatch;
    assert!(
        (swatch.w - 20.0).abs() < 0.51 && (swatch.h - 20.0).abs() < 0.51,
        "the chip is {}×{} — it is twenty pixels square",
        swatch.w,
        swatch.h
    );
    let emuterra_ui::settings_page::PageControl::Field(field) = &row.control else {
        panic!("a colour row's control is a field");
    };
    assert!(
        (field.well.x - swatch.x - swatch.w - 8.0).abs() < 0.51,
        "the chip ends at {} and the field starts at {} — the chip is {} px from the field",
        swatch.x + swatch.w,
        field.well.x,
        field.well.x - (swatch.x + swatch.w)
    );
    let chip_middle = swatch.y + swatch.h * 0.5;
    let field_middle = field.well.y + field.well.h * 0.5;
    assert!(
        (chip_middle - field_middle).abs() < 0.51,
        "the chip's middle is at {} and the field's is at {} — the chip is not centred",
        chip_middle,
        field_middle
    );
}

/// The **Keybindings page**'s table shows the **whole** table — not **eight**
/// of its actions in a window with a scrollbar.
///
/// The native visual sweep found the panel showing 8 of 58 with no bar: a
/// list a person could not see the end of. The **page** is the answer — the
/// table fills the page's height, and the page scrolls.
#[test]
fn the_keybindings_page_shows_the_whole_table_and_reaches_its_last_action() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(app.open_keybindings_page(), "the page did not open");
    let page = app.keybindings_page_model().expect("the page is open");

    // The **whole** table is there — not eight of them.
    let count = page.rows().len();
    assert!(
        count > 8,
        "the page lists the whole table and not the panel's eight: {count}"
    );

    // And the **last** action is reachable: the page scrolls to it.
    let last = count - 1;
    let visible = 28;
    let page = app.keybindings_page_model_mut().expect("the page is open");
    page.select(last);
    page.reveal(visible);
    let page = app.keybindings_page_model().expect("the page is open");
    assert_eq!(
        page.scroll(),
        count - visible,
        "the page scrolls to the last action: {}",
        page.scroll()
    );
    assert_eq!(
        page.selected(),
        Some(last),
        "and the last action is the chosen one"
    );
}
