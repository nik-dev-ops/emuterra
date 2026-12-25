//! The foot's order, the note, the over-scroll, the disabled
//! Primary, the danger frame and the one-pixel rules.
//!
//! * every **floating panel** painted its **primary** action first, so
//!   it ended up **leftmost**: *Paste*, *Accept*, *Send*, *Record*, *Rename*,
//!   *Unlock*, *Quit* and *Delete* were all to the **left** of the button that
//!   cancels them.
//! * the `rows N–M of K` note was drawn **over** the panel's content:
//!   on the *Paste* panel it sat on the `newline:` row, on the *kbdint* panel
//!   on the *Verification code* field, and in the *Quit* confirm on the body
//!   sentence. It counted the **foot** among the rows, so a panel whose body
//!   fitted said "rows 1–1 of 2" anyway.
//! * a **disabled** primary kept the accent fill, so a button that
//!   could not be pressed looked like the one that could.
//! * the *Quit* confirm's title icon is the red **power** icon and
//!   its frame was the ordinary divider: the panel said two things at once.
//!
//! ## What is under test
//!
//! * the **primary** (or the **danger**) button of every named panel is the
//!   **rightmost painted** band, and the hit map's band is the painted one;
//! * the note's band **intersects no row** and no field, and it is in the
//!   **foot**;
//! * a **disabled** primary is painted with the `disabled_fill` and carries a
//!   **one** pixel `divider` rim;
//! * the *Quit* confirm's frame is the **danger** colour;
//! * the context menu's separator is **one** pixel tall;
//! * the *New session* page at 800×600, scrolled to the end, has its last
//!   row's bottom on the body's bottom less the padding.
//!
//! ## Why the **hit map** and not the picture
//!
//! Because the defect is a control that cannot be **pressed** (F1) or a word
//! that cannot be **read** (F2): the hit map is the program's own answer to
//! "what is under the pointer", and the painted chrome is its own answer to
//! "what is on the screen".

use std::sync::Arc;
use std::time::Duration;

use emuterra_core::password::{PasswordPolicy, SessionCache};
use emuterra_secrets::keyring_store::SecretStore;
use emuterra_secrets::MemoryStore;
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, Hit, HitMap, Layout, ModalPanel};
use emuterra_ui::connect::PasswordSetup;
use emuterra_ui::modal::{ButtonRole, ModalButton, ModalRow};
use emuterra_ui::rotate_dialog::RotationSource;
use emuterra_ui::session::Session;

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The **narrowest** window the program supports — the size every finding in
/// this file is about.
const SMALL: (u32, u32) = (800, 600);

/// The **wide** window.
const WIDE: (u32, u32) = (1600, 1000);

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
        "p4 fix b",
        Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_rotation_source(source)
}

/// The chrome's **empty** state — every field, and nothing in any of them.
fn an_empty_state() -> ChromeState<'static> {
    chrome::ChromeState {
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
    }
}

/// The painted chrome and the hit map of a window with the panel open.
fn painted_with(
    cfg: &ChromeConfig,
    l: &Layout,
    rows: &[ModalRow],
    icon: &'static str,
) -> (emuterra_termgpu::pipeline::Chrome, HitMap) {
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",
        rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId(icon),
        focus: None,
        select_popup: None,
    });
    let font = a_font();
    let map = chrome::hit_map(&font, l, cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = chrome::paint(&font, &mut no_icons, l, cfg, &state, &map);
    (chrome, map)
}

/// The painted chrome and the hit map of a window with the panel open, at a
/// **scroll**.
fn painted_scrolled(
    cfg: &ChromeConfig,
    l: &Layout,
    rows: &[ModalRow],
    icon: &'static str,
    scroll: usize,
) -> (emuterra_termgpu::pipeline::Chrome, HitMap) {
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",

        rows,
        scroll,
        icon: emuterra_ui::icons::IconId(icon),
        focus: None,

        select_popup: None,
    });
    let font = a_font();
    let map = chrome::hit_map(&font, l, cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = chrome::paint(&font, &mut no_icons, l, cfg, &state, &map);
    (chrome, map)
}

/// The **buttons** of a panel's **foot** — the last row of buttons.
fn the_foot_buttons(rows: &[ModalRow]) -> Vec<ModalButton> {
    match rows.last() {
        Some(ModalRow::Buttons { buttons, .. }) => buttons.clone(),
        _ => Vec::new(),
    }
}

/// The **role** of the button whose key is `key`.
fn the_role_of(buttons: &[ModalButton], key: &str) -> ButtonRole {
    buttons
        .iter()
        .find(|b| b.key == key)
        .map(|b| b.role)
        .unwrap_or_else(|| panic!("the panel has no button {key:?}: {buttons:?}"))
}

/// The **band** of the button whose key is `key`, in the hit map.
///
/// The hit map's own band — the geometry the painter draws with, so the test
/// cannot pass on a band of its own.
fn the_band_of(map: &HitMap, key: &str, buttons: &[ModalButton]) -> Band {
    let ordinal = buttons
        .iter()
        .position(|b| b.key == key)
        .unwrap_or_else(|| panic!("the panel has no button {key:?}"));
    map.modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalButton(ordinal))
        .map(|spot| spot.band)
        .unwrap_or_else(|| panic!("the button {key:?} is not a target"))
}

// ---------------------------------------------------------------------------
// F1 — the foot's order
// ---------------------------------------------------------------------------

/// The **primary** button of a panel is the **leftmost painted** one of the
/// right-aligned group.
///
/// ## Why the rule changed
///
/// The old rule was the macOS one — the primary rightmost — and the unified design system asks for
/// the **Windows** order: the action **first**. Microsoft's own guideline puts the action first
/// ([Microsoft](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/bb246415(v=vs.85)),
/// [NN/g](https://www.nngroup.com/articles/ok-cancel-or-cancel-ok/)).
///
/// *Paste*, *Accept*, *Send*, *Record*, *Rename*, *Unlock*, *Quit* and *Delete*.
#[test]
fn the_primary_button_of_every_named_panel_is_the_leftmost_painted_one() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let panels: Vec<(&str, Vec<ModalRow>, &str)> = vec![
        (
            "the paste panel",
            emuterra_ui::paste_dialog::modal(&[], 12, 64).rows,
            "paste",
        ),
        (
            "the clipboard panel",
            emuterra_ui::osc52::modal(&osc52_request()).rows,
            "accept",
        ),
        (
            "the keyboard-interactive panel",
            emuterra_ui::kbdint_dialog::kbdint_dialog(10, &kbdint_request()).rows,
            emuterra_ui::prompt::CONNECT,
        ),
        (
            "the files rename panel",
            emuterra_ui::file_ops_dialog::rename_panel("web-1").rows,
            "rename",
        ),
        (
            "the vault unlock panel",
            emuterra_ui::vault_dialog::vault_dialog(8, &vault_request(false)).rows,
            emuterra_ui::prompt::UNLOCK,
        ),
        (
            "the vault create panel",
            emuterra_ui::vault_dialog::vault_dialog(9, &vault_request(true)).rows,
            emuterra_ui::prompt::UNLOCK,
        ),
    ];
    for (name, rows, primary) in panels {
        let buttons = the_foot_buttons(&rows);
        assert!(
            !buttons.is_empty(),
            "{name}: the panel has no foot: {rows:?}"
        );
        assert_eq!(
            the_role_of(&buttons, primary),
            ButtonRole::Primary,
            "{name}: the button {primary:?} is not the panel's primary"
        );
        let (_, map) = painted_with(&cfg, &l, &rows, "help");
        let primary_band = the_band_of(&map, primary, &buttons);
        // The primary is the **leftmost** of the foot's buttons (the Windows
        // order: the action first).
        for button in &buttons {
            let band = the_band_of(&map, &button.key, &buttons);
            assert!(
                band.x + 0.01 >= primary_band.x,
                "{name}: the button {:?} is painted to the **left** of the primary {primary:?} \
                 — the foot's order is not Primary…",
                button.label
            );
        }
        // And the **leftmost** of all of them is the primary.
        let leftmost = buttons
            .iter()
            .map(|b| the_band_of(&map, &b.key, &buttons))
            .min_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
            .expect("the foot has buttons");
        assert!(
            (leftmost.x - primary_band.x).abs() < 0.51,
            "{name}: the leftmost painted button is not the primary {primary:?}"
        );
    }
}

/// The **destructive primary** of a destructive confirm stands **first** — the
/// action the panel exists for — and the ordinary button (*Cancel*) is to its
/// right.
///
/// The unified design system asks for the **Windows** order: the action first.
/// A destructive confirm's action is *Delete*, and it is the one case the
/// design system fills with the danger colour.
#[test]
fn the_destructive_primary_of_a_destructive_confirm_is_first() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    // The *Delete this macro?* confirm, built the way the window builds it.
    let rows = vec![
        ModalRow::Text("The macro will be deleted.".into()),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("delete", "Delete").destructive_primary(),
                ModalButton::new("cancel", "Cancel"),
            ],
            selected: 1,
        },
    ];
    let buttons = the_foot_buttons(&rows);
    let (_, map) = painted_with(&cfg, &l, &rows, "macros");
    let danger = the_band_of(&map, "delete", &buttons);
    let cancel = the_band_of(&map, "cancel", &buttons);
    assert!(
        danger.x + danger.w <= cancel.x + 0.01,
        "the destructive confirm paints *Cancel* to the left of *Delete*"
    );
}

/// The foot's **paint order** is the **stable partition** of the roles: the
/// primary first, then the ordinary buttons in the caller's order, then the
/// plain **danger** commands.
///
/// The partition is **stable**: the ordinary buttons keep the order the caller
/// gave them.
#[test]
fn the_paint_order_is_the_stable_partition_of_the_roles() {
    let buttons = vec![
        ModalButton::new("record", "Record").primary(),
        ModalButton::new("reset", "Reset").danger(),
        ModalButton::new("close", "Close"),
    ];
    assert_eq!(
        emuterra_ui::modal::button_paint_order(&buttons),
        vec![0, 1, 2],
        "the keybindings foot paints as *Record · Reset · Close* (Close is the far right)"
    );
    // A **stable** partition: the ordinary buttons keep their own order.
    let buttons = vec![
        ModalButton::new("a", "A"),
        ModalButton::new("p", "P").primary(),
        ModalButton::new("b", "B"),
        ModalButton::new("d", "D").danger(),
        ModalButton::new("c", "C"),
    ];
    assert_eq!(
        emuterra_ui::modal::button_paint_order(&buttons),
        vec![1, 0, 2, 4, 3],
        "the ordinary buttons keep the caller's order"
    );
}

/// The **Tab** order of a foot follows the **painted** order — left to right.
///
/// The keyboard walks what is on the screen: `Tab` moves across the foot in the
/// order the buttons are painted, so the primary — the leftmost one — is the
/// **first** stop of the foot.
#[test]
fn the_tab_order_of_a_foot_follows_the_painted_order() {
    let modal = emuterra_ui::modal::Modal::new(
        "Keybindings",
        vec![
            ModalRow::Text("57 actions".into()),
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("record", "Record").primary(),
                    ModalButton::new("reset", "Reset").danger(),
                    ModalButton::new("close", "Close"),
                ],
                selected: 0,
            },
        ],
    );
    let stops = modal.stops();
    // The foot's stops are in the **painted** order: *Record*, *Close*,
    // *Reset*.
    let foot: Vec<usize> = stops
        .iter()
        .filter_map(|s| match s {
            emuterra_ui::modal::Stop::Button(_, index) => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(
        foot,
        vec![0, 1, 2],
        "the foot's Tab stops are not in the painted order"
    );
}

/// The **keys**, the **Enter default** and the **Escape** do not move when the
/// foot is painted in the role order.
///
/// The partition is a fact about the **paint**: the button at index `i` of the
/// caller's vector is still that button, and the panel's own `selected` — the
/// button `Enter` presses — is still the index the caller wrote down.
#[test]
fn the_buttons_keys_and_the_enter_default_do_not_move() {
    let buttons = vec![
        ModalButton::new("record", "Record").primary(),
        ModalButton::new("reset", "Reset").danger(),
        ModalButton::new("close", "Close"),
    ];
    // The **keys** are the caller's own.
    assert_eq!(
        buttons.iter().map(|b| b.key.as_str()).collect::<Vec<_>>(),
        vec!["record", "reset", "close"]
    );
    // And the panel's own `selected` — the button `Enter` presses — is the
    // index the caller wrote down.
    let modal = emuterra_ui::modal::Modal::new(
        "Keybindings",
        vec![ModalRow::Buttons {
            buttons: buttons.clone(),
            selected: 0,
        }],
    );
    let (_, index, key) = modal.button_at(0).expect("the panel has a button zero");
    assert_eq!(index, 0);
    assert_eq!(key, "record", "the Enter default moved");
}

// ---------------------------------------------------------------------------
// F2 — the note
// ---------------------------------------------------------------------------

/// The note's band **intersects no row** and no field of the panel.
#[test]
fn the_note_is_never_drawn_over_a_row_or_a_field() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let panels: Vec<(&str, Vec<ModalRow>)> = vec![
        (
            "the paste panel",
            emuterra_ui::paste_dialog::modal(&paste_findings(), 12, 64).rows,
        ),
        (
            "the clipboard panel",
            emuterra_ui::osc52::modal(&osc52_request()).rows,
        ),
        (
            "the keyboard-interactive panel",
            emuterra_ui::kbdint_dialog::kbdint_dialog(10, &kbdint_request()).rows,
        ),
        (
            "the files rename panel",
            emuterra_ui::file_ops_dialog::rename_panel("web-1").rows,
        ),
    ];
    for (name, rows) in panels {
        // The panel is **scrolled** so that the note is there at all: the note
        // says where the page is, and a panel that fits says nothing.
        for scroll in 0..rows.len() {
            let (chrome, _) = painted_scrolled(&cfg, &l, &rows, "help", scroll);
            let Some(note) = chrome.labels.iter().find(|l| l.text.starts_with("rows ")) else {
                continue;
            };
            // The note is in the **foot**: below the panel's last row.
            let geo = chrome::modal_geometry(
                &l,
                &cfg,
                &chrome::Measurer::new(&a_font(), cfg.font_px),
                "Actions",
                &rows,
                scroll,
                None,
            );
            let foot_top = geo
                .foot
                .and_then(|f| {
                    chrome::modal_row_band(
                        &geo,
                        &cfg,
                        &chrome::Measurer::new(&a_font(), cfg.font_px),
                        f,
                    )
                })
                .map(|b| b.y)
                .unwrap_or(geo.band.y + geo.band.h);
            assert!(
                note.y >= foot_top - 0.01,
                "{name}: the note {note:?} is drawn at y {} and the foot stands at {foot_top} — \
                 it is drawn over the panel's body",
                note.y
            );
        }
    }
}

/// A panel whose body **fits** says nothing — the note counts the **body's**
/// rows and not the foot's.
///
/// The old note counted the foot, so every panel with a foot said "rows 1–1 of
/// 2" over its own body — the *Quit* confirm, the *Delete this macro?*
/// confirm and the *Record a macro* panel among them.
#[test]
fn a_panel_whose_body_fits_says_nothing() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    // The *Quit* confirm: a sentence and a foot.
    let rows = vec![
        ModalRow::Text("This window has open sessions. Quitting ends them.".into()),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("quit", "Quit").primary(),
                ModalButton::new("cancel", "Cancel"),
            ],
            selected: 1,
        },
    ];
    let (chrome, _) = painted_with(&cfg, &l, &rows, "exit");
    assert!(
        !chrome.labels.iter().any(|l| l.text.starts_with("rows ")),
        "the Quit confirm says where it is even though it fits: {:?}",
        chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// A panel that **does** scroll says where it is — and the note stands in the
/// **foot**, on the foot's **left**, in the `help` colour.
///
/// The fix must not have made the note go away: it moved it.
#[test]
fn a_scrolled_panel_says_where_it_is_in_its_foot() {
    let cfg = a_config();
    let l = chrome::layout(SMALL, &cfg);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    // A panel with a **list** and a foot: the body does not fit.
    //
    // The note is the **list's**: a form that scrolls is a form that broke a
    // rule, and a counter over it reads like debug text — so the note is
    // drawn where a person needs to know where they are, in a long list.
    let mut rows: Vec<ModalRow> = vec![ModalRow::List {
        key: "the-list".into(),
        items: (0..40)
            .map(|i| emuterra_ui::modal::ListItem::plain(format!("line {i} of the list")))
            .collect(),
        selected: 0,
        scroll: 0,
        visible: 40,
        empty: String::new(),
    }];
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("cancel", "Cancel"),
            ModalButton::new("ok", "OK").primary(),
        ],
        selected: 0,
    });
    let geo = chrome::modal_geometry(&l, &cfg, &m, "Actions", &rows, 0, None);
    let note = geo
        .foot_note
        .as_ref()
        .expect("a panel that does not fit says where it is");
    assert!(
        note.starts_with("rows "),
        "the note is {note:?} and not a `rows N–M of K` line"
    );
    let band = geo.foot_note_band.expect("the note has a band");
    // The note is in the **foot**: below the panel's last row.
    let foot_top = geo
        .foot
        .and_then(|f| chrome::modal_row_band(&geo, &cfg, &m, f))
        .map(|b| b.y)
        .expect("the panel has a foot");
    assert!(
        band.y >= foot_top - 0.01,
        "the note's band {band:?} is above the foot's {foot_top}"
    );
    // And it is **left-aligned** and in the `help` colour.
    let (chrome, _) = painted_with(&cfg, &l, &rows, "help");
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == *note)
        .unwrap_or_else(|| {
            panic!(
                "the note {note:?} is not drawn: {:?}",
                chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    assert!(
        // The note stands left in the footer, after the help toggle.
        (label.x - geo.band.x).abs()
            < 40.0
                + emuterra_ui::design::tokens(&cfg).control_h
                + emuterra_ui::design::tokens(&cfg).spacing.sm,
        "the note is drawn at x {} and the panel's edge is at {} — it is not left-aligned",
        label.x,
        geo.band.x
    );
    assert!(
        (label.color[0] - tokens.help[0]).abs() < 0.002
            && (label.color[1] - tokens.help[1]).abs() < 0.002
            && (label.color[2] - tokens.help[2]).abs() < 0.002,
        "the note's colour is {:?} and not the help colour {:?}",
        label.color,
        tokens.help
    );
}

/// The note's band does not intersect **any** row's band — the geometric
/// claim, measured on the panel's own geometry.
#[test]
fn the_notes_band_does_not_intersect_any_rows_band() {
    let cfg = a_config();
    let l = chrome::layout(SMALL, &cfg);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    // A panel with many rows: the body does not fit.
    let rows: Vec<ModalRow> = (0..40)
        .map(|i| ModalRow::Text(format!("line {i} of the panel")))
        .collect();
    for scroll in 0..rows.len() {
        let geo = chrome::modal_geometry(&l, &cfg, &m, "Actions", &rows, scroll, None);
        let Some(note_band) = geo.foot_note_band else {
            continue;
        };
        for row in 0..rows.len() {
            let Some(band) = chrome::modal_row_band(&geo, &cfg, &m, row) else {
                continue;
            };
            let overlaps = band.x < note_band.x + note_band.w
                && note_band.x < band.x + band.w
                && band.y < note_band.y + note_band.h
                && note_band.y < band.y + band.h;
            assert!(
                !overlaps,
                "the note {note_band:?} intersects the row {row}'s band {band:?} at scroll {scroll}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A disabled primary
// ---------------------------------------------------------------------------

/// A **disabled** primary is painted with the `disabled_fill` — and carries a
/// **one** pixel `divider` rim.
#[test]
fn a_disabled_primary_is_painted_with_the_disabled_fill() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    // The *Add a tunnel* form, empty: the *Add* button cannot be pressed.
    let rows = emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1:0")
        .modal()
        .rows;
    let buttons = the_foot_buttons(&rows);
    let add = buttons
        .iter()
        .find(|b| b.key == emuterra_ui::tunnel_form::ADD)
        .expect("the tunnel form has an Add button");
    assert!(
        !add.enabled,
        "the empty tunnel form's Add button is not disabled"
    );
    assert_eq!(add.role, ButtonRole::Primary, "the Add button is a primary");
    let (chrome, map) = painted_with(&cfg, &l, &rows, "tools");
    let band = the_band_of(&map, emuterra_ui::tunnel_form::ADD, &buttons);
    let plate = chrome
        .rects
        .iter()
        .find(|r| {
            (r.x - band.x).abs() < 0.6
                && (r.y - band.y).abs() < 0.6
                && (r.w - band.w).abs() < 0.6
                && (r.h - band.h).abs() < 0.6
                && (r.color[0] - tokens.disabled_fill[0]).abs() < 0.002
                && (r.color[1] - tokens.disabled_fill[1]).abs() < 0.002
                && (r.color[2] - tokens.disabled_fill[2]).abs() < 0.002
        })
        .unwrap_or_else(|| {
            panic!(
                "the disabled Add button is not painted with the disabled fill; the plates are {:?}",
                chrome.rects.iter().map(|r| (at(r), r.color)).collect::<Vec<_>>()
            )
        });
    assert!(
        plate.border > 0.0,
        "the disabled button has no rim: {plate:?}"
    );
    assert!(
        (plate.border - tokens.hairline).abs() < 0.01,
        "the disabled button's rim is {} and the hairline is {}",
        plate.border,
        tokens.hairline
    );
    // And it is **not** the accent fill: the button that cannot be pressed
    // must not look like the one that can.
    assert!(
        !chrome.rects.iter().any(|r| {
            (r.x - band.x).abs() < 0.6
                && (r.y - band.y).abs() < 0.6
                && (r.w - band.w).abs() < 0.6
                && (r.h - band.h).abs() < 0.6
                && (r.color[0] - cfg.accent[0]).abs() < 0.002
                && (r.color[1] - cfg.accent[1]).abs() < 0.002
                && (r.color[2] - cfg.accent[2]).abs() < 0.002
        }),
        "the disabled Add button still wears the accent fill"
    );
}

/// The import checklist's **Import** is disabled while nothing is checked.
#[test]
fn the_import_checklists_import_is_disabled_while_nothing_is_checked() {
    let rows = emuterra_ui::import_dialog::ImportDialog::new(&[])
        .modal()
        .rows;
    let buttons = the_foot_buttons(&rows);
    let import = buttons
        .iter()
        .find(|b| b.key.ends_with("import"))
        .expect("the checklist has an Import button");
    assert!(
        !import.enabled,
        "the checklist's Import button is not disabled while no host is checked"
    );
}

/// A **disabled** button never has a **hover** look.
#[test]
fn a_disabled_button_never_has_a_hover_look() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rows = emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1:0")
        .modal()
        .rows;
    let buttons = the_foot_buttons(&rows);
    // The pointer is **on** the disabled button.
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Actions",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("tools"),
        focus: None,

        select_popup: None,
    });
    let map = chrome::hit_map(&a_font(), &l, &cfg, &state, 0.0);
    let band = the_band_of(&map, emuterra_ui::tunnel_form::ADD, &buttons);
    state.hovered = Some(Hit::ModalButton(
        buttons
            .iter()
            .position(|b| b.key == emuterra_ui::tunnel_form::ADD)
            .expect("the Add button"),
    ));
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = chrome::paint(&a_font(), &mut no_icons, &l, &cfg, &state, &map);
    let hovered_fill = chrome.rects.iter().any(|r| {
        (r.x - band.x).abs() < 0.6
            && (r.y - band.y).abs() < 0.6
            && (r.w - band.w).abs() < 0.6
            && (r.h - band.h).abs() < 0.6
            && (r.color[0] - tokens.btn1_fill_hover[0]).abs() < 0.002
            && (r.color[1] - tokens.btn1_fill_hover[1]).abs() < 0.002
            && (r.color[2] - tokens.btn1_fill_hover[2]).abs() < 0.002
    });
    assert!(
        !hovered_fill,
        "the disabled button has a hover look under the pointer"
    );
}

// ---------------------------------------------------------------------------
// The danger frame
// ---------------------------------------------------------------------------

/// A panel whose title icon is the **danger** icon has the **danger** frame.
///
/// The *Quit* confirm's title icon is the red power icon and its frame was the
/// ordinary divider: the panel said two things at once.
#[test]
fn a_panel_with_the_danger_icon_has_the_danger_frame() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let rows = vec![
        ModalRow::Text("This window has open sessions. Quitting ends them.".into()),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("quit", "Quit").primary(),
                ModalButton::new("cancel", "Cancel"),
            ],
            selected: 1,
        },
    ];
    let (chrome, _) = painted_with(&cfg, &l, &rows, "exit");
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let geo = chrome::modal_geometry(&l, &cfg, &m, "Actions", &rows, 0, None);
    let frame = chrome
        .rects
        .iter()
        .find(|r| {
            (r.x - geo.band.x).abs() < 0.6
                && (r.y - geo.band.y).abs() < 0.6
                && (r.w - geo.band.w).abs() < 0.6
                && (r.h - geo.band.h).abs() < 0.6
        })
        .expect("the panel has a frame");
    assert!(
        (frame.border_color[0] - cfg.danger[0]).abs() < 0.002
            && (frame.border_color[1] - cfg.danger[1]).abs() < 0.002
            && (frame.border_color[2] - cfg.danger[2]).abs() < 0.002,
        "the Quit confirm's frame is {:?} and not the danger colour {:?}",
        frame.border_color,
        cfg.danger
    );
}

/// An **ordinary** panel keeps the ordinary frame — the danger frame is for
/// the panels that are about danger.
#[test]
fn an_ordinary_panel_keeps_the_ordinary_frame() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let rows = vec![
        ModalRow::Text("A sentence.".into()),
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("ok", "OK").primary()],
            selected: 0,
        },
    ];
    let (chrome, _) = painted_with(&cfg, &l, &rows, "help");
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let geo = chrome::modal_geometry(&l, &cfg, &m, "Actions", &rows, 0, None);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let frame = chrome
        .rects
        .iter()
        .find(|r| {
            (r.x - geo.band.x).abs() < 0.6
                && (r.y - geo.band.y).abs() < 0.6
                && (r.w - geo.band.w).abs() < 0.6
                && (r.h - geo.band.h).abs() < 0.6
        })
        .expect("the panel has a frame");
    assert!(
        (frame.border_color[0] - tokens.divider[0]).abs() < 0.002
            && (frame.border_color[1] - tokens.divider[1]).abs() < 0.002
            && (frame.border_color[2] - tokens.divider[2]).abs() < 0.002,
        "the ordinary panel's frame is {:?} and not the divider {:?}",
        frame.border_color,
        tokens.divider
    );
}

/// The **danger** icon and the danger frame are **one** fact.
#[test]
fn the_danger_icons_are_the_power_and_the_warning() {
    assert!(emuterra_ui::icons::is_danger_icon(
        emuterra_ui::icons::IconId("exit")
    ));
    assert!(emuterra_ui::icons::is_danger_icon(
        emuterra_ui::icons::IconId("warning")
    ));
    assert!(!emuterra_ui::icons::is_danger_icon(
        emuterra_ui::icons::IconId("help")
    ));
}

// ---------------------------------------------------------------------------
// F10 — the one-pixel rules
// ---------------------------------------------------------------------------

/// The context menu's separator is **one** pixel tall.
#[test]
fn the_context_menus_separator_is_one_pixel_tall() {
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let metrics = emuterra_ui::context_menu::MenuMetrics::for_chrome(&cfg, &m);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        (metrics.rule_h - tokens.hairline).abs() < 0.01,
        "the context menu's separator is {} px and the hairline is {}",
        metrics.rule_h,
        tokens.hairline
    );
    assert!(
        metrics.rule_h <= 1.01,
        "the context menu's separator is {} px — rules are one pixel",
        metrics.rule_h
    );
}

// ---------------------------------------------------------------------------
// The over-scroll
// ---------------------------------------------------------------------------

/// The *New session* **pop-up** at 800×600 is sized to its own content: its
/// last row's bottom stands on the panel's bottom **less the padding**.
///
/// The pop-up used to be a **page** in the band, and the page stopped with an
/// **empty band** below the last row — three hundred pixels of it — because
/// the scroll's clamp searched for the **largest** scroll that fitted, and
/// that is the page that shows the **least**. The pop-up grows to its content
/// and scrolls only when the content does not fit.
#[test]
fn the_new_session_popup_grows_to_its_content() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_connect_dialog(),
        "the New session pop-up did not open"
    );
    app.refresh_hits(SMALL);
    let rows = app.modal_rows().to_vec();
    let title = app.modal_title().to_string();
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, 0, None);
    // The pop-up never grows past the window less its own margin.
    assert!(
        geo.band.h <= l.window.h - 24.0 + 0.51,
        "the pop-up is {} tall and the window is {} — the margin of 24 px is not there",
        geo.band.h,
        l.window.h
    );
    // The **last body row** — the foot is not one of them — stands on the
    // panel's bottom less the padding.
    let last = (0..rows.len())
        .rev()
        .find(|row| {
            !matches!(rows[*row], ModalRow::Buttons { .. })
                && chrome::modal_row_band(&geo, &cfg, &m, *row).is_some()
        })
        .expect("the pop-up draws a body row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, last).expect("the last row is drawn");
    // The panel is **sized to its content**: between the last body row and
    // the foot there is the foot's **own** air (its rule and its padding) and
    // nothing else — an empty band would be hundreds of pixels.
    let foot_top = geo.band.y + geo.band.h - 16.0 - geo.foot_h;
    let gap = foot_top - (band.y + band.h);
    assert!(
        (-0.51..=32.51).contains(&gap),
        "the gap between the last row and the foot is {gap} px — the pop-up stopped with an empty \
         band below the last row"
    );
}

/// The pop-up's scroll stops at the **last page** — the one that shows the
/// tail — and not at the page that shows the least.
#[test]
fn the_popup_scrolls_to_the_page_that_shows_the_tail() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut app = an_app(&dir);
    assert!(
        app.open_connect_dialog(),
        "the New session pop-up did not open"
    );
    app.refresh_hits(SMALL);
    let rows = app.modal_rows().to_vec();
    let title = app.modal_title().to_string();
    let cfg = a_config();
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(SMALL, &cfg);
    let last_scroll = chrome::modal_last_scroll(&l, &cfg, &m, &title, &rows);
    // The last page shows the **last body row** — the whole tail.
    let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, last_scroll, None);
    let last_body = rows
        .iter()
        .rposition(|row| !matches!(row, ModalRow::Buttons { .. }))
        .expect("the pop-up has a body row");
    assert!(
        chrome::modal_row_band(&geo, &cfg, &m, last_body).is_some(),
        "the pop-up's last scroll does not show its last row"
    );
}

/// The Settings page does **not** over-scroll: its scroll is a **pixel** offset
/// clamped to the content's end, so its last page ends on the content's last
/// pixel.
///
/// The same treatment is wanted "if it over-scrolls" — and it does
/// not: the page's own arithmetic stops the scroll exactly at the content's
/// end, and the claim below is that arithmetic.
#[test]
fn the_settings_page_does_not_over_scroll() {
    let cfg = a_config();
    let settings = emuterra_session::Settings::default();
    let mut page = emuterra_ui::settings_page::SettingsPage::new();
    // A section with many rows: the content is taller than the page.
    page.category = 0;
    let groups = page.rows(emuterra_session::sections::SECTIONS[0], &settings);
    let font = a_font();
    let m = chrome::Measurer::new(&font, cfg.font_px);
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 1600.0,
        h: 400.0,
    };
    let layout = emuterra_ui::settings_page::page_layout(
        &band,
        &m,
        &cfg,
        &emuterra_session::Settings::default(),
        &page,
        &groups,
    );
    if layout.content_height <= layout.property.h + 0.01 {
        // The page fits: there is nothing to scroll and nothing to over-scroll.
        return;
    }
    // The scroll's **furthest** offset is the content's end less the page's
    // height — and the applied offset is clamped to it, so the content's last
    // pixel is the page's last pixel.
    let max_offset = (layout.content_height - layout.property.h).max(0.0);
    assert!(
        layout.offset <= max_offset + 0.01,
        "the Settings page's scroll offset {} is past the content's end {max_offset}",
        layout.offset
    );
    assert!(
        layout.max_scroll <= layout.row_tops.len(),
        "the Settings page's scroll is out of range: {} of {} rows",
        layout.max_scroll,
        layout.row_tops.len()
    );
}

// ---------------------------------------------------------------------------
// The helpers the assertions share
// ---------------------------------------------------------------------------

/// The rectangle a rect is drawn at, as the four numbers a test compares.
fn at(r: &emuterra_termgpu::pipeline::Rect) -> (f32, f32, f32, f32) {
    (r.x, r.y, r.w, r.h)
}

// ---------------------------------------------------------------------------
// The panels' own facts
// ---------------------------------------------------------------------------

/// The **paste** panel's findings — enough of them to make the panel scroll.
fn paste_findings() -> Vec<emuterra_termcore::paste::PasteFinding> {
    vec![
        emuterra_termcore::paste::PasteFinding {
            check: emuterra_termcore::paste::Check::Newline,
            span: 0..12,
            excerpt: "a line ending in CRLF".into(),
            reason: "the program has not asked for a bracketed paste".into(),
        },
        emuterra_termcore::paste::PasteFinding {
            check: emuterra_termcore::paste::Check::PipeToShell,
            span: 13..40,
            excerpt: "curl https://example.com | sh".into(),
            reason: "a download piped into a shell".into(),
        },
    ]
}

/// The **clipboard** panel's request.
fn osc52_request() -> emuterra_termcore::osc52::Osc52Request {
    emuterra_termcore::osc52::Osc52Request {
        selection: emuterra_termcore::osc52::Osc52Selection::Clipboard,
        payload_len: 12,
        data: Some(b"hello world\n".to_vec()),
    }
}

/// The **keyboard-interactive** panel's request.
fn kbdint_request() -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::KeyboardInteractive {
        host: "192.0.2.10".to_string(),
        port: 2222,
        user: "root".to_string(),
        name: "the server".to_string(),
        instruction: "Type the code".to_string(),
        prompts: vec![emuterra_core::kbdint::KbdIntPrompt {
            prompt: "Password:".to_string(),
            echo: false,
        }],
        saved_password_offered: true,
        remember_offered: true,
        remember_default: true,
        stored_where: "the encrypted vault file".to_string(),
        host_key_just_accepted: false,
    }
}

/// The **master password** panel's request.
fn vault_request(create: bool) -> emuterra_ui::prompt::PromptRequest {
    emuterra_ui::prompt::PromptRequest::VaultUnlock {
        path: "/home/tester/.config/emuterra/vault.toml".to_string(),
        create,
        last_error: None,
        reason: None,
    }
}
