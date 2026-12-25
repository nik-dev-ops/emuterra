//! The **accessibility tree** — what a screen reader sees.
//!
//! Four claims, and each of them is a property of the tree the window
//! publishes:
//!
//! 1. `every_hit_has_a_node` — every target the window can produce has a node.
//! 2. `a_dialog_row_is_named_and_has_its_role` — a dialog's rows are named and
//!    their roles say what they are.
//! 3. `the_terminal_exposes_the_visible_rows_only` — the terminal says what is
//!    on screen and not what is in the scrollback.
//! 4. `every_hit_has_a_keyboard_path` — every target is somewhere a keyboard
//!    can reach.
//!
//! F1's chrome put two marks into the window, and the tests below say what the
//! tree does with each: the tree's **twisty** is the folder row's own
//! [`Hit::TreeRow`], so it needs no node of its own, and the **status strip's
//! cells** are facts, so they carry no target and no keyboard path.
//!
//! ## Why the fixture has everything open at once
//!
//! Because the tree is a **pure function** of the window's state, and the test
//! needs every kind of target in one place: a state with a populated sidebar
//! has no empty state, and a state with an empty sidebar has no rows. The
//! fixture therefore builds **two** trees — one with everything open and one
//! with an empty sidebar — and the claims are made over both.

use std::collections::BTreeSet;

use emuterra_tunnels::{TunnelKind, TunnelManager, TunnelSettings, TunnelSpec};
use emuterra_ui::a11y::{self, Caret, Contents, Kind, Terminal};
use emuterra_ui::app::Focus;
use emuterra_ui::chrome::{
    self, ChromeState, ContextMenuState, Hit, HomeContent, PaneDivider, QuickConnect, RowKind,
    Scrollbar, SideTab, StatusStrip, Tab, TreeRow,
};
use emuterra_ui::context_menu::{Rows, Submenu, SyntaxItem};
use emuterra_ui::field::Field;
use emuterra_ui::file_pane::EntryKind;
use emuterra_ui::menu_bar::{MenuBarRow, OpenMenu};
use emuterra_ui::modal::{ListItem, Modal, ModalButton, ModalRow, SelectOption};
use emuterra_ui::sftp_pane::PaneRow;
use emuterra_ui::split::SplitAxis;
use emuterra_ui::tunnel_panel::TunnelPanel;

/// A window's worth of state, **owned**, so the tests can hold on to it.
struct Scene {
    menu: Vec<String>,
    toolbar: Vec<emuterra_ui::chrome::ToolbarButton>,
    tabs: Vec<Tab>,
    tree: Vec<TreeRow>,
    sftp: chrome::SftpPaneView,
    /// The **tunnels panel**: the rows the panel draws.
    tunnels: TunnelPanel,
    /// The **macros panel**: the macros the panel draws.
    macros: chrome::MacroPaneView,
    dividers: Vec<PaneDivider>,
    open_menu: OpenMenu,
    context: ContextMenuState,
    home: HomeContent<'static>,
    modal: Modal,
    rows: Vec<String>,
    /// The **grid of tiles**, or `None` for the ordinary window.
    ///
    /// A field and not a separate scene, so the grid's nodes are built from the
    /// same chrome state every other kind is — the check is about the **tree**,
    /// and a second literal state would be a second thing to keep in step.
    tiles: Option<emuterra_ui::tile_view::TilesView>,
    shell_choice_labels: Vec<String>,
    shell_choice_open: bool,
}

impl Scene {
    /// The state with **everything open**.
    fn full() -> Self {
        static RECENT: std::sync::OnceLock<
            Vec<emuterra_session::recent_connections::RecentConnection>,
        > = std::sync::OnceLock::new();
        let recent_connections = RECENT.get_or_init(|| {
            vec![emuterra_session::recent_connections::RecentConnection {
                label: "web-1.example".to_string(),
                connected_at: 1_800_000_000,
            }]
        });
        let modal = Modal::new(
            "Connect to web-1",
            vec![
                ModalRow::Heading("Connection".to_string()),
                ModalRow::Text("The host to reach.".to_string()),
                ModalRow::Input {
                    key: "host".to_string(),
                    label: "Host".to_string(),
                    field: Field::with_text("web-1"),
                },
                ModalRow::Select {
                    key: "auth".to_string(),
                    label: "Authentication".to_string(),
                    options: vec![SelectOption::new("password", "Password")],
                    selected: 0,
                },
                ModalRow::list(
                    "profiles",
                    vec![ListItem::plain("work"), ListItem::plain("home")],
                ),
                ModalRow::Choice {
                    key: "save".to_string(),
                    label: "Save the password".to_string(),
                    selected: false,
                },
                ModalRow::Tags {
                    key: "tags".to_string(),
                    label: "Tags".to_string(),
                    tags: vec!["prod".to_string()],
                    input: Field::default(),
                },
                // A **labelled** pair — the kind the sweep split out of the
                // glued sentences. It is in the fixture so every property
                // walk of this scene reads one.
                ModalRow::Labelled {
                    label: "Protocol".to_string(),
                    value: "SSH-2".to_string(),
                },
                ModalRow::Buttons {
                    buttons: vec![
                        ModalButton::new("connect", "Connect"),
                        ModalButton::new("cancel", "Cancel"),
                    ],
                    selected: 0,
                },
            ],
        );
        Self {
            menu: chrome::MENU_ITEMS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            toolbar: chrome::toolbar_buttons(),
            tabs: vec![
                Tab {
                    title: "one".into(),
                    color: None,
                    active: true,
                    kind: chrome::SessionKind::Local,
                    connected: true,
                    home: false,
                    broadcast: false,
                    agent: false,
                },
                Tab {
                    title: String::new(),
                    color: None,
                    active: false,
                    kind: chrome::SessionKind::Local,
                    connected: false,
                    home: true,
                    broadcast: false,
                    agent: false,
                },
            ],
            tree: vec![
                TreeRow {
                    depth: 0,
                    label: "PROD".to_string(),
                    kind: RowKind::Folder { expanded: true },
                    connected: false,
                    icon: None,
                    badges: Vec::new(),
                    tags: vec!["prod".to_string()],
                },
                TreeRow {
                    depth: 1,
                    label: "web-1".to_string(),
                    kind: RowKind::Session,
                    connected: true,
                    icon: None,
                    badges: vec![emuterra_session::hosts::Badge::SavedPassword],
                    tags: Vec::new(),
                },
            ],
            sftp: chrome::SftpPaneView {
                state: None,
                details_open: false,
                load: Default::default(),
                skeleton: false,
                path: "/srv/app".to_string(),
                alias: Some("web-1".to_string()),
                location: "web-1:/srv/app".to_string(),
                path_edit: None,
                note: String::new(),
                queue: Default::default(),
                focused: false,
                scp: false,
                sudo: false,
                tools: Vec::new(),
                path_error: None,
                path_menu_open: false,
                columns: Vec::new(),
                status: String::new(),
                float: None,
                first: 0,
                total: 0,
                rows: vec![PaneRow {
                    name: "readme.txt".to_string(),
                    kind: EntryKind::File,
                    size: 12,
                    modified: None,
                    owner: None,
                    permissions: None,
                    target: None,
                    faded: false,
                    selected: false,
                }],
            },
            tunnels: tunnel_panel(),
            // The macros panel's row, so its targets have nodes in the
            // tree.
            macros: chrome::MacroPaneView {
                rows: vec!["deploy".to_string()],
                selected: Some(0),
                recording: false,
                scroll: 0,
                keyboard: None,
            },
            dividers: vec![PaneDivider {
                pane: 0,
                axis: SplitAxis::Vertical,
                at: 400.0,
                band: chrome::Band {
                    x: 400.0,
                    y: 0.0,
                    w: 4.0,
                    h: 600.0,
                },
            }],
            open_menu: OpenMenu {
                label: "File",
                at: (10.0, 20.0),
                selected: None,
                rows: vec![MenuBarRow {
                    label: "New session".to_string(),
                    hint: None,
                    action: chrome::ChromeAction::ToggleFilter,
                    checked: false,
                    separator_before: false,
                    mnemonic: None,
                    mnemonic_byte: None,
                }],
            },
            context: ContextMenuState {
                at: (5.0, 6.0),
                selected: None,
                disabled_rows: Vec::new(),
                submenu: Some(Submenu::new(
                    vec![SyntaxItem {
                        name: "standard",
                        label: "Standard".to_string(),
                        swatch: None,
                        mnemonic: None,
                        mnemonic_byte: None,
                    }],
                    0,
                )),
                rows: Rows::Terminal,
                checked_rows: Vec::new(),
            },
            home: HomeContent {
                hosts: 2,
                config_path: Some("/tmp/demo/ssh_config"),
                quick_connect: QuickConnect::Empty,
                onboarding: &emuterra_ui::onboarding::ONBOARDING_STEPS,
                recent_connections,
                recent_enabled: true,
            },
            modal,
            rows: vec!["$ ls".to_string(), "readme.txt".to_string()],
            tiles: None,
            shell_choice_labels: vec![emuterra_session::tr!("local-shell.default")],
            shell_choice_open: false,
        }
    }

    /// The state with an **empty** sidebar — the empty state's two actions.
    fn empty_sidebar() -> Self {
        let mut scene = Self::full();
        scene.tree.clear();
        // The tunnels panel is empty as well, so the **panel's** empty state
        // — *Add a tunnel…* — is on screen too, and its target has a node.
        scene.tunnels = TunnelPanel::new(Vec::new());
        scene
    }

    /// The chrome for this scene.
    fn state(&self) -> ChromeState<'_> {
        ChromeState {
            // The **Hosts page** and the **Keybindings page**: no page is
            // showing in a state that is built by hand.
            hosts_page: None,
            keybindings_page: None,
            help_page: None,
            diagnostics_page: None,
            commands_page: None,
            form_page: None,
            notices: &[],
            alt_held: false,
            tree_has_keyboard: false,
            focused_tab: None,
            focused_side_tab: None,
            sftp: Some(&self.sftp),
            tunnels: Some(&self.tunnels),
            macros: Some(&self.macros),
            dividers: &self.dividers,
            pane_bands: &[],
            hovered: None,
            pressed: None,
            context: Some(&self.context),
            menu_bar: Some(&self.open_menu),
            tooltip: None,
            overlay: &[],
            menu: &self.menu,
            toolbar: &self.toolbar,
            tabs: &self.tabs,

            shell_choice_labels: &self.shell_choice_labels,
            shell_choice_selected: 0,
            shell_choice_open: self.shell_choice_open,
            tree: &self.tree,
            uncollapsed: &self.tree,
            sessions_empty: None,
            selected_row: Some(1),
            status: StatusStrip {
                has_details: true,
                latency_ms: Some(23),
                legacy: Some("ssh-rsa".into()),
                tunnels: 2,
                recording: Some("m1".into()),
                focused: false,
                serial: None,
                path: None,
                hover_url: None,
                connected: Some(true),
                endpoint: "web-1".into(),
                user: "root".into(),
                history: Some(3),
                note: "ready".into(),
                broadcast: None,
                mcp_call: None,
                time: "07:03:37".into(),
            },
            sidebar_search: None,
            side_tab: SideTab::Sessions,
            scrollbar: Scrollbar {
                history: 40,
                rows: 24,
                viewport_top: 3,
                unseen: 7,
                visible: true,
            },
            home: Some(self.home),
            search: None,
            modal: None,
            tab_scroll: 0,
            tiles: self.tiles.as_ref(),
            settings_page: None,
            files_page: None,
            // The sidebar's **host filter**, open and holding the keyboard: the
            // scene that proves "every target the window draws has a node" has to
            // include the fields a person types into, or the filter's own node is
            // proved by no scene at all.
            sidebar_filter: Some(emuterra_ui::chrome::SidebarFilter {
                text: "web",
                caret: 3,
                focused: true,
            }),
            transfer_line: None,
        }
    }

    /// The tree this scene publishes.
    fn tree(&self) -> a11y::Tree {
        let state = self.state();
        let contents = Contents {
            title: "emuterra — web-1",
            chrome: &state,
            modal: Some(&self.modal),
            terminal: Some(Terminal {
                rows: self.rows.clone(),
                caret: Some(Caret { row: 1, col: 0 }),
                selection: None,
            }),
            focus: Focus::Terminal,
            tab_overflow: false,
            sheet_arrows: false,
        };
        a11y::tree(&contents)
    }
}

/// A panel with one tunnel in it — the **rows** the panel draws.
fn tunnel_panel() -> TunnelPanel {
    let mut manager = TunnelManager::new(TunnelSettings::from_settings(
        &emuterra_session::Settings::default(),
    ));
    manager
        .add(
            TunnelSpec::new("logs", TunnelKind::Local, "web-1")
                .with_bind("127.0.0.1")
                .with_port(8080),
        )
        .expect("the tunnel is added");
    TunnelPanel::new(manager.snapshot())
}

/// The tree of a window whose **Settings page** is the tab showing.
///
/// The page's nodes exist only while the page is on screen : they are built
/// where the page is drawn, so the sweep finds a node and not a hole — so
/// the scene that proves every kind of target has a node needs a scene with the
/// page open. The model is arranged so **every** page target is produced: a pending
/// value (which draws a Reset), a search (which draws the hits' list) and a band
/// too short for the category (which draws the scrollbar).
fn page_tree() -> a11y::Tree {
    page_tree_in("Terminal")
}

/// The same page on the **Keyboard** section, whose heading carries the link to
/// the Keybindings dialog.
fn keyboard_page_tree() -> a11y::Tree {
    page_tree_in("Keyboard")
}

/// The tree of a window whose **colour sheet** is open (settings-input **T4**).
///
/// The sheet's own targets — the hue band, the saturation/value square, the hex
/// field and the foot's three buttons — exist only while the sheet is drawn, so
/// the scene that proves every kind of target has a node needs one. The **chip**
/// is here too: the sheet opened on a row, and the row's swatch is a target of
/// its own beside it.
fn colour_sheet_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);

    let mut page = emuterra_ui::settings_page::SettingsPage::new();
    page.category = emuterra_session::sections::SECTIONS
        .iter()
        .position(|name| *name == "Appearance")
        .expect("the category exists");
    page.selected_row = Some("ui.accent");
    // The sheet is **open** on the row's colour: the same state the window's
    // own door opens.
    page.colour = Some(emuterra_ui::settings_page::RowColour::open(
        "ui.accent",
        "",
        "",
        "#4a90d9",
    ));
    let settings = emuterra_session::Settings::default();
    let groups = page.rows("Appearance", &settings);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let layout =
        emuterra_ui::settings_page::page_layout(&band, &m, &cfg, &settings, &page, &groups);

    let mut state = scene.state();
    state.settings_page = Some(chrome::SettingsPageView {
        page: &page,
        settings: &settings,
        groups: &groups,
        layout: &layout,
    });
    let contents = Contents {
        title: "emuterra — settings",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Settings,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

fn page_tree_in(category: &str) -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);

    let mut page = emuterra_ui::settings_page::SettingsPage::new();
    // *Terminal* holds 94 keys, so a 300 px band cannot show them: the page draws
    // its scrollbar, and the three scrollbar targets exist.
    page.category = emuterra_session::sections::SECTIONS
        .iter()
        .position(|name| *name == category)
        .expect("the category exists");
    // The **first** row of the category is the one every scroll position shows, and
    // it is left **differing from its default** so the page draws a Reset there.
    let first = emuterra_ui::settings_page::rows_for(
        category,
        &emuterra_session::Settings::default(),
        false,
    )[0]
    .rows[0]
        .key;
    page.pending
        .insert(first.to_string(), "planted-value".to_string());
    page.search = emuterra_ui::field::Field::with_text("font");
    // The hits' list is drawn while the **search field** has the
    // focus, so the fixture that wants a hit's node gives the field the keyboard.
    page.focus = emuterra_ui::settings_page::PageFocus::Search;
    let settings = emuterra_session::Settings::default();
    let groups = page.rows(category, &settings);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let layout = emuterra_ui::settings_page::page_layout(
        &band,
        &m,
        &cfg,
        &emuterra_session::Settings::default(),
        &page,
        &groups,
    );

    let mut state = scene.state();
    state.settings_page = Some(chrome::SettingsPageView {
        page: &page,
        settings: &settings,
        groups: &groups,
        layout: &layout,
    });
    let contents = Contents {
        title: "emuterra — settings",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Settings,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window whose **Files page** is the tab showing.
///
/// The page's nodes exist only while the page is on screen, so the scene that
/// proves every kind of target has a node needs a scene with the page open. The
/// model is arranged so **every** page target is produced: a row in each pane,
/// a row in the queue, and the toolbar and the queue's own buttons. The Files
/// page with an **empty** remote pane: the pane's empty state and its
/// **action** - a button the reader can press. The sidebar's browser with a
/// **failed** listing that is slow to give up: the state block's buttons and
/// the Cancel are targets with nodes.
fn failed_listing_tree() -> a11y::Tree {
    let mut scene = Scene::full();
    scene.sftp.state = Some(emuterra_ui::file_state::StateBlock::from_fault(
        &emuterra_core::sftp::SftpFault::Refused("Permission denied".to_string()),
        "/srv/app",
        Some("web-1"),
    ));
    scene.sftp.details_open = true;
    scene.sftp.load = emuterra_ui::file_state::LoadPhase::Slow;
    scene.tree()
}

fn files_empty_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font =
        fontdue::Font::from_bytes(font, fontdue::FontSettings::default()).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let settings = emuterra_ui::transfer_queue::FilesSettings::from_settings(
        &emuterra_session::Settings::default(),
    );
    let mut tab = emuterra_ui::transfer_queue::FilesTab::from_settings(&settings);
    // The **local** pane is the empty one - and the local pane is the side
    // the tree's first stop, so its node is the one the sample asks for.
    tab.local_path = std::path::PathBuf::from("/home/user");
    tab.remote_available = false;
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let layout = emuterra_ui::chrome::files_page_layout(band, &cfg, &m, &page);
    let mut state = scene.state();
    state.files_page = Some(chrome::FilesPageView {
        page: &page,
        layout: &layout,
        float: None,
    });
    let contents = Contents {
        title: "emuterra — files",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

fn files_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);

    let settings = emuterra_ui::transfer_queue::FilesSettings::from_settings(
        &emuterra_session::Settings::default(),
    );
    let mut tab = emuterra_ui::transfer_queue::FilesTab::from_settings(&settings);
    tab.local.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("report.txt").with_size(11)
    ]);
    tab.remote.set_entries(vec![
        emuterra_ui::file_pane::Entry::file("run.bin").with_size(9)
    ]);
    tab.local_path = std::path::PathBuf::from("/home/user");
    tab.remote_path = "/srv/log".to_string();
    // The **alias** of the remote side: the page's remote path is named by
    // its location, so a screen reader says which host the folder is on.
    tab.remote_alias = Some("web-1".to_string());
    tab.offer_tasks.push(
        emuterra_transfer::journal::JournalTask::new(
            "resume-offer",
            "web-1",
            "tester@192.0.2.10:22",
        )
        .with_paths("/home/user/source.bin", "/srv/log/resume.bin")
        .with_state(emuterra_transfer::journal::JournalState::Paused),
    );
    // A row in the queue, so the queue's own rows are drawn — and so the
    // queue's buttons have something to act on.
    tab.queue.push(emuterra_ui::transfer_queue::QueueRow {
        id: 1,
        name: "report.txt".to_string(),
        done: 11,
        total: 11,
        state: emuterra_ui::transfer_queue::QueueState::Done,
        ascii: false,
        note: None,
        host: None,
        details: None,
    });
    // A **question** in the queue's row: the answers are buttons in the row
    // that asks, and the scene has to produce them for the kind to be
    // proved.
    tab.questions
        .push(emuterra_ui::transfer_queue::RowQuestion {
            id: 1,
            name: "report.txt".to_string(),
            answers: vec![
                emuterra_ui::transfer_queue::ConflictAnswer::Overwrite,
                emuterra_ui::transfer_queue::ConflictAnswer::Skip,
                emuterra_ui::transfer_queue::ConflictAnswer::Rename,
            ],
            transfer: emuterra_ui::transfer_queue::PlannedTransfer {
                source: "/home/user/report.txt".to_string(),
                destination: "/srv/log/report.txt".to_string(),
                is_folder: false,
                files: None,
            },
            direction: emuterra_core::transfer::Direction::Upload,
            // No session of its own: the scene draws the row's buttons, and
            // nothing is queued anywhere.
            owner: None,
            apply_to_all: false,
            batch_id: 1,
            destination: emuterra_ui::transfer_queue::Destination {
                folder: "/srv/log".to_string(),
                names: vec!["report.txt".to_string()],
            },
            local: false,
        });
    let zone = emuterra_ui::clock::offset_at(0);
    let page = tab.page(std::time::Duration::from_secs(0), zone);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let layout = emuterra_ui::chrome::files_page_layout(band, &cfg, &m, &page);

    let mut state = scene.state();
    state.files_page = Some(chrome::FilesPageView {
        page: &page,
        layout: &layout,
        float: None,
    });
    let contents = Contents {
        title: "emuterra — files",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window whose **Help page** is showing.
///
/// The page's targets are its search field, its rows and the link to the
/// build's facts — and the scene has to produce them for the kinds to be
/// proved.
fn help_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let bindings =
        emuterra_ui::app::Bindings::from_settings(&emuterra_session::Settings::default())
            .expect("the bindings parse");
    let page = emuterra_ui::help_page::HelpPage::new();
    let rows = emuterra_ui::help_page::binding_rows(&bindings);
    let view = page.view(rows);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let layout = emuterra_ui::chrome::help_page_layout(band, &cfg, &m, &view);

    let mut state = scene.state();
    state.help_page = Some(chrome::HelpPageView {
        page: &view,
        layout: &layout,
    });
    let contents = Contents {
        title: "emuterra — help",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Help,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window whose **Diagnostics page** is showing.
///
/// The page's findings and its foot's two answers are targets of their own,
/// and they exist only while the page is showing — so the scene that proves
/// every kind of target has a node has to be a scene with the page open.
fn diagnostics_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let rows = vec![emuterra_ui::chrome::ListRow::new(vec![
        "/tmp/config:2".to_string(),
        "unknown directive".to_string(),
    ])];
    let layout = emuterra_ui::chrome::list_page_layout(
        band,
        &m,
        &cfg,
        true,
        &emuterra_ui::chrome::diagnostics_foot_labels(),
        rows.len(),
        0,
    );
    let empty =
        emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::Diagnostics);

    let mut state = scene.state();
    state.diagnostics_page = Some(chrome::DiagnosticsPageView {
        rows: &rows,
        findings: rows.len(),
        summary: "1 problem — /tmp/config",
        selected: Some(0),
        layout: &layout,
        region: emuterra_ui::diagnostics_page::DiagnosticsRegion::Rows,
        empty: Some(&empty),
    });
    let contents = Contents {
        title: "emuterra — diagnostics",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Diagnostics,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window whose **Commands page** is showing.
///
/// The page's rows are targets of their own, and they exist only while the
/// page is showing — so the scene that proves every kind of target has a node
/// has to be a scene with the page open. The **form page**: the ten purposes
/// that are not questions and became pages.
///
/// The scene carries **one row of every kind the page's rows can have** — an
/// input, a select, a list and a buttons row — so every kind of the page's
/// own targets is in the tree, and the walk over "every target" sees them.
fn form_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    // The band is **short enough that the page scrolls**: a page whose rows
    // are taller than the band has a scrollbar, and the scrollbar's thumb
    // is a node of its own — a control a person drags, and a control a
    // reader has to be able to reach.
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 200.0,
    };
    let panel = Modal::new(
        "Connect",
        vec![
            ModalRow::Input {
                key: "host".to_string(),
                label: "Host".to_string(),
                field: Field::default(),
            },
            ModalRow::Select {
                key: "auth".to_string(),
                label: "Authentication".to_string(),
                options: vec![SelectOption::new("password", "Password")],
                selected: 0,
            },
            ModalRow::List {
                key: "known".to_string(),
                items: vec![ListItem::new("web-1", "192.0.2.10")],
                selected: 0,
                scroll: 0,
                visible: 3,
                empty: "no host".to_string(),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("connect", "Connect")],
                selected: 0,
            },
        ],
    );
    let layout = emuterra_ui::chrome::form_page_layout(band, &cfg, &m, &panel.rows, 0);

    let mut state = scene.state();
    state.form_page = Some(chrome::FormPageView {
        title: &panel.title,
        rows: &panel.rows,
        focus: Some(panel.focus),
        layout: &layout,

        select_popup: None,
    });
    let contents = Contents {
        title: "emuterra \u{2014} connect",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Form,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

fn commands_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };
    let rows = vec![emuterra_ui::chrome::ListRow::new(vec![
        "ls -la".to_string(),
        "exit 0 \u{b7} 3 lines ago".to_string(),
    ])];
    let layout = emuterra_ui::chrome::list_page_layout(band, &m, &cfg, true, &[], rows.len(), 0);
    let empty = emuterra_ui::empty_states::empty_state(emuterra_ui::empty_states::ListId::Commands);

    let mut state = scene.state();
    state.commands_page = Some(chrome::CommandsPageView {
        rows: &rows,
        summary: "1 command \u{2014} newest first",
        selected: Some(0),
        layout: &layout,
        region: emuterra_ui::commands_page::CommandsRegion::Rows,
        empty: Some(&empty),
    });
    let contents = Contents {
        title: "emuterra \u{2014} commands",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Commands,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window with the **Hosts page** showing.
///
/// The page is a **tab** in the strip now, and its targets \u2014 its rows, its
/// filter field, the door to the Diagnostics page and its foot's four
/// answers \u2014 are targets like any other, and the tree names them.
fn hosts_page_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };

    let rows = vec![emuterra_ui::hosts_page::HostRow {
        alias: "web-1".to_string(),
        source: emuterra_ui::hosts_page::RowSource::Bookmark {
            file: std::path::PathBuf::from("/tmp/bookmarks.toml"),
        },
        group: Some("PROD".to_string()),
        user: "deploy".to_string(),
        hostname: "192.0.2.10".to_string(),
        port: 22,
        imported: true,
    }];
    let mut page = emuterra_ui::hosts_page::HostsPage::new(rows);
    page.select(0);
    let lines = vec![
        emuterra_ui::chrome::TableLine::Row {
            cells: vec!["web-1".to_string(), "deploy@192.0.2.10:22".to_string()],
            hit: emuterra_ui::chrome::Hit::HostsRow(0),
        },
        // The **door** to the Diagnostics page — the button the note about
        // the ssh config's problems offers.
        emuterra_ui::chrome::TableLine::Button {
            label: "SSH config diagnostics".to_string(),
            hit: emuterra_ui::chrome::Hit::HostsDiagnostics,
        },
        // The **empty list's** own action — the way to fill it.
        emuterra_ui::chrome::TableLine::Button {
            label: "Import from SSH config…".to_string(),
            hit: emuterra_ui::chrome::Hit::HostsEmptyAction,
        },
    ];
    let header = emuterra_ui::hosts_page::HostRow::header().to_vec();
    let foot: Vec<emuterra_ui::chrome::TableFootButton> = emuterra_ui::hosts_page::foot_buttons()
        .into_iter()
        .enumerate()
        .map(|(index, button)| emuterra_ui::chrome::TableFootButton {
            hit: emuterra_ui::chrome::Hit::HostsFootButton(index),
            button,
        })
        .collect();
    let layout = emuterra_ui::chrome::table_page_layout(
        band,
        &cfg,
        &m,
        &emuterra_ui::chrome::TablePageSpec {
            has_field: true,
            has_header: true,
            foot: foot.iter().map(|b| b.button.clone()).collect(),
            total: lines.len(),
            scroll: 0,
        },
    );

    let mut state = scene.state();
    state.hosts_page = Some(emuterra_ui::chrome::HostsPageView {
        title: "Hosts".to_string(),
        field: emuterra_ui::chrome::TableField {
            value: String::new(),
            placeholder: "Filter".to_string(),
            caret: 0,
            selection: None,
            focused: false,
        },
        header,
        lines,
        selected: Some(0),
        selected_row: Some(0),
        rows_have_the_keyboard: true,
        region: emuterra_ui::hosts_page::HostsRegion::Rows,
        foot,
        layout,
        empty: Some(emuterra_ui::empty_states::empty_state(
            emuterra_ui::empty_states::ListId::HostManager,
        )),
    });
    let contents = Contents {
        title: "emuterra \u{2014} hosts",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Hosts,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window with the **Keybindings page** showing.
fn keybindings_page_tree() -> a11y::Tree {
    let scene = Scene::full();
    let cfg =
        emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default());
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font).expect("the font loads");
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let band = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 900.0,
        h: 600.0,
    };

    let lines = vec![emuterra_ui::chrome::TableLine::Row {
        cells: vec!["Close tab".to_string(), "ctrl+w".to_string()],
        hit: emuterra_ui::chrome::Hit::KeybindingsRow(0),
    }];
    let foot: Vec<emuterra_ui::chrome::TableFootButton> =
        emuterra_ui::keybindings_page::foot_buttons()
            .into_iter()
            .enumerate()
            .map(|(index, button)| emuterra_ui::chrome::TableFootButton {
                hit: emuterra_ui::chrome::Hit::KeybindingsFootButton(index),
                button,
            })
            .collect();
    let layout = emuterra_ui::chrome::table_page_layout(
        band,
        &cfg,
        &m,
        &emuterra_ui::chrome::TablePageSpec {
            has_field: true,
            has_header: false,
            foot: foot.iter().map(|b| b.button.clone()).collect(),
            total: lines.len(),
            scroll: 0,
        },
    );

    let mut state = scene.state();
    state.keybindings_page = Some(emuterra_ui::chrome::KeybindingsPageView {
        title: "Keybindings".to_string(),
        field: emuterra_ui::chrome::TableField {
            value: String::new(),
            placeholder: "Search the actions".to_string(),
            caret: 0,
            selection: None,
            focused: false,
        },
        header: Vec::new(),
        lines,
        selected: Some(0),
        selected_row: Some(0),
        rows_have_the_keyboard: true,
        region: emuterra_ui::keybindings_page::KeybindingsRegion::Rows,
        foot,
        layout,
    });
    let contents = Contents {
        title: "emuterra \u{2014} keybindings",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Keybindings,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window with a **notice** on the screen.
///
/// The notice is a **target of its own** — a person clicks it to make it go
/// away — and it exists only while a fact is on the screen, so the scene that
/// proves every kind of target has a node has to be a scene with a notice.
fn notice_tree() -> a11y::Tree {
    let scene = Scene::full();
    let notices = vec![
        emuterra_ui::notice::Notice::new(
            emuterra_ui::notice::NoticeKind::UndoDelete,
            "Deleted test-bookmark — Undo",
            0,
        ),
        emuterra_ui::notice::Notice::new(
            emuterra_ui::notice::NoticeKind::TransferFinished,
            "a file — transferred",
            0,
        ),
    ];

    let mut state = scene.state();
    state.notices = &notices;
    let contents = Contents {
        title: "emuterra — a notice",
        chrome: &state,
        modal: None,
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: None,
            selection: None,
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// **The page's nodes are in the tree when the page is the active tab**, and each
/// one says what it is.
///
/// The claim is about the page's **whole** node set — the category tabs, a row, a
/// control, the Reset, the search field, a hit, the scrollbar and the three
/// buttons — because a set that is missing one member is the hole F8's sweep would
/// find later: a control a screen-reader user cannot reach, drawn on the screen.
#[test]
fn the_settings_pages_nodes_are_in_the_tree() {
    let tree = page_tree();
    let page = |hit: Hit| {
        tree.node(&hit)
            .unwrap_or_else(|| panic!("the page's {hit:?} has no node"))
    };

    // The category tabs, as a tab list with the selected one marked. The strip is
    // narrower than ten tabs, so the scene draws a **window** of them — the ones it
    // draws have nodes, and the ones it does not are not nodes a reader can land on
    // (the same rule the tabs' own row).
    let mut drawn = 0;
    for (index, category) in emuterra_session::sections::SECTIONS.iter().enumerate() {
        let Some(id) = tree.node(&Hit::PageCategory(index)) else {
            continue;
        };
        drawn += 1;
        let node = body(&tree, id);
        assert_eq!(node.role(), accesskit::Role::Tab, "{category} is a tab");
        assert_eq!(
            node.label(),
            Some(emuterra_ui::settings_page::category_title(category).as_str()),
            "and it is named the way the painter draws it"
        );
        assert_eq!(
            node.is_selected().unwrap_or(false),
            *category == "Terminal",
            "{category}'s selected answer: only the shown category is selected"
        );
    }
    assert!(drawn >= 3, "the strip drew {drawn} categories");
    assert!(
        tree.node(&Hit::PageCategory(
            emuterra_session::sections::SECTIONS
                .iter()
                .position(|name| *name == "Terminal")
                .expect("Terminal is a category")
        ))
        .is_some(),
        "the category the page is showing has a node"
    );

    // The search field is a text field, and it says what is in it.
    let search = body(&tree, page(Hit::PageSearch));
    assert_eq!(search.role(), accesskit::Role::SearchInput);
    assert_eq!(
        search.value(),
        Some("font"),
        "the field says the query it holds"
    );
    // A hit is an option, and it carries the path the list draws.
    let hit = body(&tree, page(Hit::PageHit(0)));
    assert_eq!(hit.role(), accesskit::Role::ListBoxOption);
    assert!(
        hit.value().is_some_and(|path| path.contains('›')),
        "a hit's value is its path: {:?}",
        hit.value()
    );

    // A row is a labelled row, its control is the widget it is drawn as, and the
    // Reset is a button — because the row differs from its default.
    let rows = emuterra_ui::settings_page::rows_for(
        "Terminal",
        &emuterra_session::Settings::default(),
        false,
    );
    let row = rows
        .iter()
        .flat_map(|group| &group.rows)
        .next()
        .expect("the category has a first row");
    let index = 0usize;
    let row_node = body(&tree, page(Hit::PageRow(index)));
    assert_eq!(row_node.role(), accesskit::Role::ListItem);
    assert_eq!(row_node.label(), Some(row.label.as_str()));
    assert_eq!(
        row_node.value(),
        Some("planted-value"),
        "and it says the pending value, which is what the field shows"
    );
    let control = body(&tree, page(Hit::PageControl(index)));
    assert_eq!(
        control.role(),
        match row.widget {
            emuterra_ui::settings_page::PageWidget::FontSelect
            | emuterra_ui::settings_page::PageWidget::Combo => accesskit::Role::ComboBox,
            _ => accesskit::Role::TextInput,
        },
        "a field row's control is a text input, a select's a combo box"
    );
    let reset = body(&tree, page(Hit::PageReset(index)));
    assert_eq!(reset.role(), accesskit::Role::Button);
    assert_eq!(
        reset.label(),
        Some(emuterra_session::tr!("settings-page.reset").as_str())
    );

    // The scrollbar and its two arrows.
    for hit in [Hit::PageScroll, Hit::PageScrollUp, Hit::PageScrollDown] {
        assert!(
            tree.node(&hit).is_some(),
            "the page's scrollbar is drawn, so {hit:?} has a node"
        );
    }

    // And the three buttons the page is answered with, each with its own label.
    for (button, label) in [
        (emuterra_ui::settings_page::PageButton::Ok, "button-ok"),
        (
            emuterra_ui::settings_page::PageButton::Cancel,
            "button-cancel",
        ),
        (
            emuterra_ui::settings_page::PageButton::Apply,
            "button-apply",
        ),
    ] {
        let node = body(&tree, page(Hit::SettingsButton(button)));
        assert_eq!(node.role(), accesskit::Role::Button);
        assert_eq!(
            node.label(),
            Some(emuterra_session::tr!(label).as_str()),
            "{button:?} says the catalogue's word"
        );
    }
}

/// Every kind of target the trees of the two scenes hold.
fn kinds_present() -> BTreeSet<Kind> {
    let mut kinds = BTreeSet::new();
    for tree in [
        Scene::full().tree(),
        shell_choice_tree(),
        Scene::empty_sidebar().tree(),
        searching_tree(),
        overflowing_tabs_tree(),
        tiled_tree(),
        page_tree(),
        keyboard_page_tree(),
        colour_sheet_tree(),
        sheet_tree(),
        sheet_arrows_tree(),
        files_tree(),
        files_empty_tree(),
        failed_listing_tree(),
        help_tree(),
        diagnostics_tree(),
        commands_tree(),
        hosts_page_tree(),
        keybindings_page_tree(),
        notice_tree(),
        form_tree(),
        long_list_dialog_tree(),
    ] {
        for (hit, _) in &tree.nodes {
            if let Some(kind) = a11y::kind_of(hit) {
                kinds.insert(kind);
            }
        }
    }
    kinds
}

/// The tree of a window whose **grid of tiles** is open.
///
/// The grid is a mode of its own: the tab strip is hidden and the tiles, their
/// checkboxes, their crosses, the page arrows and *Exit* exist only here — so
/// the scene that proves every kind of target has a node needs a grid.
fn tiled_tree() -> a11y::Tree {
    use emuterra_ui::tile_view::{TileLayout, TileTab, TilesView};
    let mut scene = Scene::full();
    scene.tiles = Some(TilesView {
        layout: TileLayout::Quad,
        page: 0,
        pages: 2,
        multi: true,
        tabs: vec![
            TileTab {
                tab: 0,
                title: "one".to_string(),
                selected: true,
                active: true,
            },
            TileTab {
                tab: 1,
                title: "two".to_string(),
                selected: false,
                active: false,
            },
        ],
    });
    scene.tree()
}

/// The tree of a window whose **search bar is open**.
///
/// The bar's two switches are controls, and they exist only while the bar is
/// open — so the scene that proves every kind of target has a node has to be a
/// scene with a search in it.
fn searching_tree() -> a11y::Tree {
    let scene = Scene::full();
    let ticks: Vec<chrome::SearchTick> = Vec::new();
    let mut state = scene.state();
    state.search = Some(chrome::SearchBar {
        needle: "web-1",
        // The **field's** caret — at the end of the needle here.
        caret: "web-1".chars().count(),
        regex: false,
        case_sensitive: false,
        count: Some((1, 3)),
        ticks: &ticks,
        highlight: None,
    });
    let contents = Contents {
        title: "emuterra — web-1",
        chrome: &state,
        modal: Some(&scene.modal),
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: Some(Caret { row: 1, col: 0 }),
            selection: None,
        }),
        focus: Focus::Search,
        tab_overflow: false,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The tree of a window whose **tab strip overflows**.
///
/// The two scroll arrows are controls, and they exist only while the strip has more
/// tabs than room — so the scene that proves every kind of target has a node has to
/// be a scene with an overflowing strip.
fn overflowing_tabs_tree() -> a11y::Tree {
    let scene = Scene::full();
    let state = scene.state();
    let contents = Contents {
        title: "emuterra — many tabs",
        chrome: &state,
        modal: None,
        terminal: None,
        focus: Focus::Tabs,
        tab_overflow: true,
        sheet_arrows: false,
    };
    a11y::tree(&contents)
}

/// The node of a target, or the test's own failure.
fn node_of(tree: &a11y::Tree, hit: &Hit) -> accesskit::NodeId {
    tree.node(hit).unwrap_or_else(|| {
        panic!("{hit:?} has no node in the tree");
    })
}

/// The node's own body.
fn body(tree: &a11y::Tree, id: accesskit::NodeId) -> &accesskit::Node {
    tree.update
        .nodes
        .iter()
        .find(|(n, _)| *n == id)
        .map(|(_, node)| node)
        .unwrap_or_else(|| panic!("{id:?} is not in the tree"))
}

/// Every target the window can produce has a node in the tree.
///
/// ## What the claim covers
///
/// Every **kind** of target — and the kinds are the window's own
/// ([`a11y::Kind`]), so a new kind of control cannot be added without a node
/// for it. The kinds are checked over **two** scenes, because the sidebar's
/// empty state and the sidebar's rows cannot be on screen at the same time.
///
/// ## What it does not cover
///
/// A new [`Hit`] **variant** that reuses an existing kind would not be caught
/// by this test; the compile-time guard is the **exhaustive** match in
/// [`a11y::node_id`], which breaks the build when a variant is added. The
/// remote path says **which host** it is on.
///
/// The **name** of the path carries the whole location — `web-1:/srv/log` —
/// and the **value** says it too: a screen reader that reads the field must
/// say which host the folder is on, and not the folder alone.
#[test]
fn the_remote_paths_are_named_by_their_location() {
    let files = files_tree();
    let remote = body(
        &files,
        node_of(
            &files,
            &Hit::FilesPath(emuterra_ui::transfer_queue::PaneSide::Remote),
        ),
    );
    assert!(
        remote
            .label()
            .is_some_and(|label| label.contains("web-1:/srv/log")),
        "the page's remote path is not named by its location: {:?}",
        remote.label()
    );
    assert_eq!(
        remote.value(),
        Some("web-1:/srv/log"),
        "the page's remote path does not say where it is"
    );

    // The **sidebar**'s path row is the same claim.
    let scene = Scene::full();
    let tree = scene.tree();
    let browser = body(&tree, node_of(&tree, &Hit::SftpPath));
    assert!(
        browser
            .label()
            .is_some_and(|label| label.contains("web-1:/srv/app")),
        "the browser's path is not named by its location: {:?}",
        browser.label()
    );
    assert_eq!(
        browser.value(),
        Some("web-1:/srv/app"),
        "the browser's path does not say where it is"
    );
}

#[test]
fn every_hit_has_a_node() {
    let present = kinds_present();
    let missing: Vec<Kind> = Kind::ALL
        .iter()
        .copied()
        .filter(|kind| a11y::sample(*kind).is_some())
        .filter(|kind| !present.contains(kind))
        .collect();
    assert!(
        missing.is_empty(),
        "these kinds of target have no node in the tree: {missing:?}"
    );

    // And the tree's own way back agrees with the mapping: the node of a target
    // is the node the mapping says, so the two cannot drift.
    for tree in [
        Scene::full().tree(),
        Scene::empty_sidebar().tree(),
        hosts_page_tree(),
        keybindings_page_tree(),
        tiled_tree(),
        sheet_tree(),
        files_tree(),
        files_empty_tree(),
        failed_listing_tree(),
        help_tree(),
        diagnostics_tree(),
        commands_tree(),
        notice_tree(),
        form_tree(),
        long_list_dialog_tree(),
    ] {
        for (hit, id) in &tree.nodes {
            assert_eq!(
                a11y::node_id(hit),
                Some(*id),
                "the tree put {hit:?} on {id:?} and the mapping says otherwise"
            );
        }
    }

    // And the **example** of every kind is a hit of that kind: the kinds are
    // numbered by their place in `Kind::ALL`, and a kind whose example were of
    // another kind would make the numbering a second thing to keep in step.
    for kind in Kind::ALL {
        let Some(sample) = a11y::sample(*kind) else {
            continue;
        };
        assert_eq!(
            a11y::kind_of(&sample),
            Some(*kind),
            "the example of {kind:?} is a hit of another kind"
        );
    }
}

/// A dialog's row is **named** and has the **role** its kind implies.
///
/// A node without a name is read as "text field" and nothing else, and a
/// dialog whose fields cannot be told apart is a dialog nobody can fill in.
#[test]
fn a_dialog_row_is_named_and_has_its_role() {
    let scene = Scene::full();
    let tree = scene.tree();
    let modal = &scene.modal;

    // The role each kind of row must have.
    let expected: Vec<(accesskit::Role, &str)> = vec![
        (accesskit::Role::Heading, "heading"),
        (accesskit::Role::Label, "text"),
        (accesskit::Role::TextInput, "input"),
        (accesskit::Role::ComboBox, "select"),
        (accesskit::Role::ListBox, "list"),
        (accesskit::Role::CheckBox, "choice"),
        (accesskit::Role::TextInput, "tags"),
        (accesskit::Role::Label, "labelled"),
        (accesskit::Role::Group, "buttons"),
    ];
    assert_eq!(
        expected.len(),
        modal.rows.len(),
        "the fixture's dialog and this test's table must hold the same rows"
    );

    for (i, (role, what)) in expected.iter().enumerate() {
        let id = node_of(&tree, &Hit::ModalRow(i));
        let node = body(&tree, id);
        assert_eq!(
            node.role(),
            *role,
            "row {i} (the {what} row) has the wrong role"
        );
        let name = node.label().unwrap_or_default();
        assert!(
            !name.is_empty(),
            "row {i} (the {what} row) has no name, so a screen reader says only \
             \"{:?}\"",
            node.role()
        );
    }

    // The field's **value** is the field's own, and the masked field's is the
    // masked one: a password cannot reach the tree by being read aloud.
    let input = node_of(&tree, &Hit::ModalRow(2));
    assert_eq!(
        body(&tree, input).value(),
        Some("web-1"),
        "the input row does not carry its value"
    );

    // The dialog's buttons are named after themselves.
    let connect = node_of(&tree, &Hit::ModalButton(0));
    assert_eq!(
        body(&tree, connect).label(),
        Some("Connect"),
        "the first button of the dialog is not named after itself"
    );
}

/// A popup's number row that **paints** a unit beside its field keeps the
/// unit's meaning **in the accessible name**.
///
/// The screen reads the pair as two pieces — *Timeout* and a muted `ms` after
/// the field — and a reader must hear the one sentence
/// the label carried alone before the unit moved out of it. A count of hosts
/// is not counted in anything, so its name grows no unit of its own.
#[test]
fn a_popup_number_row_keeps_its_painted_unit_in_its_name() {
    let mut scene = Scene::full();
    scene.modal = Modal::new(
        "Run on 1 host",
        vec![
            ModalRow::Input {
                key: emuterra_ui::parallel_dialog::TIMEOUT_FIELD.to_string(),
                label: "Timeout".to_string(),
                field: Field::with_text("5000"),
            },
            ModalRow::Input {
                key: emuterra_ui::parallel_dialog::PARALLEL_FIELD.to_string(),
                label: "Hosts at once".to_string(),
                field: Field::with_text("4"),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("run", "Run"),
                ],
                selected: 1,
            },
        ],
    );
    let tree = scene.tree();

    let timeout = node_of(&tree, &Hit::ModalRow(0));
    assert_eq!(
        body(&tree, timeout).label(),
        Some("Timeout (ms)"),
        "the field's name still says what the number is counted in"
    );
    let concurrency = node_of(&tree, &Hit::ModalRow(1));
    assert_eq!(
        body(&tree, concurrency).label(),
        Some("Hosts at once"),
        "a concurrency counts hosts: no fake unit in its name either"
    );
}

/// The **step editor's** delay row keeps its unit in the name, in the panel the
/// app actually builds.
///
/// The panel is the product's own shape — `StepEditor::modal` for one `Sleep`
/// step — because a hand-built pair would prove the a11y helper and not this
/// dialog: the unit left both catalogues' labels for the field's own side, so a
/// reader of the real panel must still hear *Delay or timeout (ms)*, and the
/// field must still **say** the wait it holds. The step's text row beside it is
/// counted in nothing, and its name grows no unit of its own.
#[test]
fn the_step_editor_names_its_delay_row_with_the_unit_it_paints() {
    use emuterra_session::macros::Step;
    use emuterra_ui::macro_steps::{StepEditor, MS_KEY, TEXT_KEY};

    // A wait step uses only the delay row (a wait has no content field).
    let wait = StepEditor::new("web-1", vec![Step::Sleep(500)]).modal();
    let delay = wait
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == MS_KEY))
        .expect("the editor has a delay row");
    assert!(
        !wait
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == TEXT_KEY)),
        "a wait step has no content field"
    );

    // A text step uses only the content row (a text step has no delay).
    let text_panel = StepEditor::new("web-1", vec![Step::Keys(b"ls\\r".to_vec())]).modal();
    let text = text_panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == TEXT_KEY))
        .expect("the editor has a step-text row");
    assert!(
        !text_panel
            .rows
            .iter()
            .any(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == MS_KEY)),
        "a text step has no delay field"
    );

    let mut scene = Scene::full();
    scene.modal = wait;
    let tree = scene.tree();
    assert_eq!(
        body(&tree, node_of(&tree, &Hit::ModalRow(delay))).label(),
        Some("Delay or timeout (ms)"),
        "the delay row says what its number is counted in"
    );
    assert_eq!(
        body(&tree, node_of(&tree, &Hit::ModalRow(delay))).value(),
        Some("500"),
        "the field says the wait it holds"
    );

    let mut scene = Scene::full();
    scene.modal = text_panel;
    let tree = scene.tree();
    assert_eq!(
        body(&tree, node_of(&tree, &Hit::ModalRow(text))).label(),
        Some("Step content"),
        "a step's text is counted in nothing: no unit in its name either"
    );
}

/// A **labelled** row reads as the pair it is: its **name** is the label
/// column and its **value** is the control column.
///
/// Before the kind existed the fact was **one `Text` sentence** — *"Protocol:
/// SSH-2"* — and the sentence reached a reader whole as the node's name. The
/// split into two columns must not cost the reader the second half: the label
/// names the row and the value is what it says, the same division an input's
/// node already carries. And the row stays a fact — the **role** of the text
/// line, no keyboard stop of its own.
#[test]
fn a_labelled_row_is_named_by_its_label_and_says_its_value() {
    let scene = Scene::full();
    let tree = scene.tree();

    // The fixture's labelled pair is row 7, between the tags and the foot.
    let id = node_of(&tree, &Hit::ModalRow(7));
    let node = body(&tree, id);
    assert_eq!(
        node.role(),
        accesskit::Role::Label,
        "the row keeps the text row's role — it is a fact, not a control"
    );
    assert_eq!(
        node.label(),
        Some("Protocol"),
        "the row is named by its label column"
    );
    assert_eq!(
        node.value(),
        Some("SSH-2"),
        "and it says its value — the half the glued sentence used to carry"
    );

    // **Noninteractive**: the keyboard does not land on the row, and the row
    // is still somewhere a reader inside the dialog can walk to.
    assert!(
        !tree.is_focusable(id),
        "a labelled row is a fact and not a focus stop"
    );
    assert!(
        tree.is_on_the_keyboard_path(id),
        "the row sits inside the dialog, which the keyboard reaches"
    );

    // A **bare** labelled row — no label column — keeps the name invariant:
    // it is named by what it says, the way a label-less input is named by its
    // text. The row's own `ModalRow::text` rule, and no node is nameless.
    let bare = Scene {
        modal: Modal::new(
            "Bare pair",
            vec![
                ModalRow::Labelled {
                    label: String::new(),
                    value: "readme.txt".to_string(),
                },
                ModalRow::Buttons {
                    buttons: vec![ModalButton::new("close", "Close")],
                    selected: 0,
                },
            ],
        ),
        ..Scene::full()
    };
    let bare_tree = bare.tree();
    let bare_node = body(&bare_tree, node_of(&bare_tree, &Hit::ModalRow(0)));
    assert_eq!(
        bare_node.label(),
        Some("readme.txt"),
        "a labelled row with no label is named by its value"
    );
    assert_eq!(
        bare_node.value(),
        Some("readme.txt"),
        "and it still says it"
    );
}

/// **The confirmation panel still says the tool and the host** — the two
/// facts the person must hear before answering.
///
/// Each row was one glued `Text` sentence until it was split into two columns; the claims
/// are read off the panel's **own** rows, so they hold in every language.
/// The pair must arrive as name and value — no more, and no less, than the
/// sentence gave.
#[test]
fn the_confirmation_panel_announces_the_tool_and_the_host() {
    let scene = Scene {
        modal: emuterra_ui::ai_confirm::confirm_dialog(
            1,
            "send_input",
            "rm -rf /tmp/demo",
            "web-1.example",
        ),
        ..Scene::full()
    };
    let tree = scene.tree();

    // Every labelled row of the panel: named by its label, saying its value,
    // a fact and not a control.
    let mut facts: Vec<&str> = Vec::new();
    for (i, row) in scene.modal.rows.iter().enumerate() {
        let ModalRow::Labelled { label, value } = row else {
            continue;
        };
        let node = body(&tree, node_of(&tree, &Hit::ModalRow(i)));
        assert_eq!(
            node.role(),
            accesskit::Role::Label,
            "row {i} keeps its role"
        );
        assert_eq!(
            node.label(),
            Some(label.as_str()),
            "row {i} is named by its label"
        );
        assert_eq!(
            node.value(),
            Some(value.as_str()),
            "row {i} does not say its value, so the tree lost the half the sentence carried"
        );
        assert!(
            !tree.is_focusable(node_of(&tree, &Hit::ModalRow(i))),
            "row {i} is a fact, not a focus stop"
        );
        facts.push(value);
    }

    // **The tool** and **the host** are the pair the panel asks about — both
    // facts are in the tree under their own names.
    assert_eq!(facts.len(), 2, "the panel asks about a tool and a host");
    assert!(
        facts.contains(&"send_input"),
        "the tree does not say which tool asks: {facts:?}"
    );
    assert!(
        facts.contains(&"web-1.example"),
        "the tree does not say the host it asks from: {facts:?}"
    );
}

/// The terminal publishes **where the caret is** and **what is selected**.
///
/// AccessKit's own text semantics ask for a **text structure**: the text is
/// split into **runs** with their character lengths, and a caret or a
/// selection is a **position** in one of those runs.
#[test]
fn the_terminal_publishes_its_caret_and_its_selection() {
    let scene = Scene::full();
    let rows = scene.rows.clone();
    assert_eq!(rows.len(), 2, "the scene's terminal has two rows: {rows:?}");

    // --- the caret ---------------------------------------------------------
    let state = scene.state();
    let contents = Contents {
        title: "emuterra — web-1",
        chrome: &state,
        modal: Some(&scene.modal),
        terminal: Some(Terminal {
            rows: rows.clone(),
            // The caret is on the **second** row, after three characters.
            caret: Some(Caret { row: 1, col: 3 }),
            selection: None,
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    let tree = a11y::tree(&contents);
    let terminal = node_of(&tree, &Hit::Terminal);
    let node = body(&tree, terminal);
    // The rows are **runs** under the terminal, one per visible row.
    let runs: Vec<accesskit::NodeId> = node.children().to_vec();
    assert_eq!(
        runs.len(),
        rows.len(),
        "the terminal does not carry one text run per visible row: {runs:?}"
    );
    for (index, run) in runs.iter().enumerate() {
        let run_node = body(&tree, *run);
        assert_eq!(
            run_node.role(),
            accesskit::Role::TextRun,
            "the run of the row {index} is not a text run"
        );
        assert_eq!(
            run_node.value().unwrap_or_default(),
            rows[index],
            "the run of the row {index} does not carry the row's text"
        );
        assert_eq!(
            run_node.character_lengths().len(),
            rows[index].chars().count(),
            "the run of the row {index} has no character lengths"
        );
    }
    // The **caret** is a position in the run of its row.
    let selection = node
        .text_selection()
        .expect("the terminal publishes no text selection at all");
    assert_eq!(
        selection.focus.node, runs[1],
        "the caret is not in the run of its row"
    );
    assert_eq!(
        selection.focus.character_index, 3,
        "the caret is not at the column it is on"
    );
    assert_eq!(
        selection.anchor, selection.focus,
        "a caret is a degenerate selection: the anchor and the focus are one point"
    );

    // --- the selection -----------------------------------------------------
    let contents = Contents {
        title: "emuterra — web-1",
        chrome: &state,
        modal: Some(&scene.modal),
        terminal: Some(Terminal {
            rows: rows.clone(),
            caret: Some(Caret { row: 1, col: 3 }),
            // The selection covers the end of the first row and the start of
            // the second.
            selection: Some(emuterra_ui::a11y::Selection {
                start_row: 0,
                start_col: 2,
                end_row: 1,
                end_col: 4,
            }),
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    let tree = a11y::tree(&contents);
    let terminal = node_of(&tree, &Hit::Terminal);
    let node = body(&tree, terminal);
    let runs: Vec<accesskit::NodeId> = node.children().to_vec();
    let selection = node
        .text_selection()
        .expect("the terminal publishes no text selection at all");
    assert_eq!(
        selection.anchor.node, runs[0],
        "the selection does not start in the run of its first row"
    );
    assert_eq!(selection.anchor.character_index, 2, "the start column");
    assert_eq!(
        selection.focus.node, runs[1],
        "the selection does not end in the run of its last row"
    );
    assert_eq!(selection.focus.character_index, 4, "the end column");
}

/// The terminal says what is **on screen** and not what is in the scrollback.
///
/// The rows are the ones the grid's **viewport** holds — the same rule the
/// copy path follows — and the tree publishes exactly those.
#[test]
fn the_terminal_exposes_the_visible_rows_only() {
    let scene = Scene::full();
    let tree = scene.tree();
    let id = node_of(&tree, &Hit::Terminal);
    let node = body(&tree, id);

    assert_eq!(
        node.role(),
        accesskit::Role::Terminal,
        "the terminal is not announced as a terminal"
    );
    let value = node.value().unwrap_or_default();
    assert_eq!(
        value, "$ ls\nreadme.txt",
        "the terminal does not carry the visible rows and nothing else"
    );
    // And the scrollback is **not** in it: the rows the tree was given are the
    // rows that are on screen, and the tree does not reach past them.
    assert!(
        !value.contains("scrolled back"),
        "the terminal carries text that is not on screen"
    );
}

/// Every target is somewhere a keyboard can reach.
///
/// The path is the tree's own: a node a keyboard can land on, or a node
/// **inside** one — a badge drawn in a tree row is part of what the row says,
/// and the row is the control.
#[test]
fn every_hit_has_a_keyboard_path() {
    for tree in [
        Scene::full().tree(),
        Scene::empty_sidebar().tree(),
        tiled_tree(),
        page_tree(),
    ] {
        for (hit, id) in &tree.nodes {
            assert!(
                tree.is_on_the_keyboard_path(*id),
                "{hit:?} is on a node a keyboard cannot reach"
            );
        }
    }
}

/// **The status strip's cells are facts, not targets**.
///
/// The strip says what the window is doing — the session, the note and the
/// clock — and nothing in it can be pressed. So it carries **no `Hit`** and no
/// keyboard path: the tree publishes one `Role::Status` label with the cells'
/// words, [`a11y::Kind::Status`] has no example hit (a kind that stands for a
/// target has one), and no hit of the tree is of that kind. A cell that looked
/// pressable to a screen reader would be a control the window does not have.
#[test]
fn the_status_cells_are_facts_and_not_targets() {
    let scene = Scene::full();
    let tree = scene.tree();
    let (left, right) = chrome::bottom_bar_texts(&scene.state().status);
    let status: Vec<accesskit::NodeId> = tree
        .update
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == accesskit::Role::Status)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(
        status.len(),
        2,
        "the strip and connection each publish one status, for {} nodes",
        status.len()
    );
    let id = status
        .iter()
        .copied()
        .find(|id| body(&tree, *id).label().unwrap_or_default().contains(&left))
        .expect("the strip status names its session");
    let text = body(&tree, id).label().unwrap_or_default();
    assert!(
        text.contains(&left),
        "the strip does not say the session `{left}`: {text:?}"
    );
    for part in &right {
        assert!(
            text.contains(part),
            "the strip does not say `{part}`: {text:?}"
        );
    }
    assert!(
        !tree.is_focusable(id),
        "the status strip is a node a keyboard can land on, and it is a fact"
    );
    assert!(
        !tree.is_on_the_keyboard_path(id),
        "the status strip is on the keyboard path, and a fact is not a control"
    );
    assert!(
        a11y::sample(Kind::Status).is_none(),
        "the status kind has an example hit, so a cell is a target"
    );
    assert!(
        !tree.nodes.iter().any(|(_, target)| *target == id),
        "the status strip's node is the target of a hit, and a fact is not a control"
    );
}

/// **The twisty is the folder row's own hit, so it has no node of its own**.
///
/// **This test does not prove the geometry.** The map's band for the triangle
/// is the row's hit, and
/// `crates/emuterra-ui/tests/chrome_layout.rs::the_twisty_is_the_folder_row_s_hit`
/// is the test that proves it. What is asserted here is the tree's half: the
/// folder's node is [`Hit::TreeRow`]'s, it is a `TreeItem` named after the
/// folder and on the keyboard path, and there is **one** node per visible row —
/// so no second target exists for the triangle, and none is needed: the
/// pointer's answer for it is the row.
#[test]
fn the_twisty_is_its_folder_s_hit_and_has_no_node_of_its_own() {
    let scene = Scene::full();
    let tree = scene.tree();
    assert!(
        matches!(scene.tree[0].kind, RowKind::Folder { .. }),
        "the fixture's first row is not the folder whose twisty this test is about"
    );
    let id = node_of(&tree, &Hit::TreeRow(0));
    let node = body(&tree, id);
    assert_eq!(
        node.role(),
        accesskit::Role::TreeItem,
        "the folder's row is read as something other than a tree item"
    );
    assert_eq!(
        node.label(),
        Some("PROD"),
        "the folder's node is not named after the folder"
    );
    assert!(
        tree.is_on_the_keyboard_path(id),
        "the folder's row is on a node a keyboard cannot reach"
    );

    // One node per **visible row**: the triangle's hit is the row's, so a second
    // node in the row's band would be a target the map cannot produce.
    let row_hits: Vec<Hit> = tree
        .nodes
        .iter()
        .map(|(hit, _)| *hit)
        .filter(|hit| a11y::kind_of(hit) == Some(Kind::TreeRow))
        .collect();
    assert_eq!(
        row_hits,
        (0..scene.tree.len()).map(Hit::TreeRow).collect::<Vec<_>>(),
        "the tree's rows are not exactly one node per visible row"
    );
}

/// The **grid's checkbox is a check box**, and the tile carries its cross and
/// the bar carries *Exit* and the page arrows.
#[test]
fn the_grids_checkbox_is_a_check_box_with_its_state() {
    let tree = tiled_tree();
    for hit in [
        Hit::TileBody(0),
        Hit::TileCheck(0),
        Hit::TileClose(0),
        Hit::TileExit,
        Hit::TilePageLeft,
        Hit::TilePageRight,
    ] {
        let id = tree
            .node(&hit)
            .unwrap_or_else(|| panic!("the grid has no node for {hit:?}"));
        assert!(
            tree.is_on_the_keyboard_path(id),
            "{hit:?} is not on the tree's keyboard path"
        );
    }
    let check = body(&tree, tree.node(&Hit::TileCheck(0)).unwrap());
    assert_eq!(
        check.role(),
        accesskit::Role::CheckBox,
        "the exclusion is a check box, not a button with no state"
    );
    assert_eq!(
        check.toggled(),
        Some(accesskit::Toggled::True),
        "the first tile is checked in the fixture"
    );
    assert!(
        check.label().unwrap_or_default().contains("Exclude"),
        "the checkbox's name is the sentence the painter draws: {:?}",
        check.label()
    );
    let second = body(&tree, tree.node(&Hit::TileCheck(1)).unwrap());
    assert_eq!(
        second.toggled(),
        Some(accesskit::Toggled::False),
        "the excluded tile's box is not checked"
    );
    // And the strip's tab nodes are **not** in this tree: a tab node for a strip
    // that is not drawn is a control a reader could reach and a pointer could not.
    assert!(
        tree.node(&Hit::Tab(0)).is_none(),
        "the hidden tab strip still has a tab node"
    );
}

/// The **title bar and the close control** are in the tree.
///
/// The title bar is the panel's drag handle and the close is the second way out of
/// every dialog. A screen reader that cannot name them leaves the panel with a
/// handle and a button it can only call "unknown", and the one thing a reader must
/// be able to find in a dialog is the way out.
#[test]
fn the_dialogs_title_bar_and_close_are_in_the_tree() {
    let scene = Scene::full();
    let tree = scene.tree();

    let title = node_of(&tree, &Hit::ModalTitleBar);
    let title_node = body(&tree, title);
    assert_eq!(
        title_node.role(),
        accesskit::Role::TitleBar,
        "the title bar has the wrong role, so it is read as something else"
    );
    assert_eq!(
        title_node.label(),
        Some(scene.modal.title.as_str()),
        "the title bar is not named after the dialog it moves"
    );
    assert!(
        tree.is_on_the_keyboard_path(title),
        "the title bar is on a node a keyboard cannot reach"
    );

    let close = node_of(&tree, &Hit::ModalClose);
    let close_node = body(&tree, close);
    assert_eq!(
        close_node.role(),
        accesskit::Role::Button,
        "the close control is not read as a button"
    );
    assert_eq!(
        close_node.label(),
        Some(emuterra_session::tr!("button-close").as_str()),
        "the close control has no name a person would recognise"
    );
    assert!(
        tree.is_on_the_keyboard_path(close),
        "the close control is on a node a keyboard cannot reach"
    );

    let toggle = node_of(&tree, &Hit::ModalHelpToggle);
    let toggle_node = body(&tree, toggle);
    assert_eq!(toggle_node.role(), accesskit::Role::Button);
    assert_eq!(
        toggle_node.label(),
        Some(emuterra_session::tr!("popup-help-toggle").as_str())
    );
    assert_eq!(toggle_node.toggled(), Some(accesskit::Toggled::False));
}

/// The tree's **focus** is the node the window's keyboard is on.
///
/// A tree that does not say where the focus is makes a screen reader read the
/// window from the top every time the person comes back to it.
#[test]
fn the_tree_says_where_the_keyboard_is() {
    let scene = Scene::full();
    let state = scene.state();
    let contents = Contents {
        title: "emuterra — web-1",
        chrome: &state,
        modal: Some(&scene.modal),
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: Some(Caret { row: 1, col: 0 }),
            selection: None,
        }),
        focus: Focus::Modal,
        tab_overflow: false,
        sheet_arrows: false,
    };
    let tree = a11y::tree(&contents);
    // The dialog's focus starts on its first **focusable** row, which is the
    // input and not the heading above it — the panel's own rule, read from the
    // panel and not written out here.
    assert_eq!(
        tree.update.focus,
        node_of(&tree, &Hit::ModalRow(scene.modal.focus)),
        "the keyboard is on the dialog's focused row, and the tree says otherwise"
    );
}

/// The setting that decides whether the window publishes a tree at all.
///
/// `off` makes no adapter, and the other two words do.
#[test]
fn the_screen_reader_setting_decides_whether_the_tree_is_published() {
    let mut settings = emuterra_session::Settings::default();
    assert_eq!(
        a11y::ScreenReader::from_settings(&settings),
        a11y::ScreenReader::Auto,
        "the schema's default is `auto`"
    );
    assert!(
        a11y::ScreenReader::Auto.wants_adapter(),
        "`auto` publishes the tree when a screen reader asks"
    );

    settings
        .set("ui.screen_reader", "off")
        .expect("the key is in the schema");
    assert_eq!(
        a11y::ScreenReader::from_settings(&settings),
        a11y::ScreenReader::Off
    );
    assert!(
        !a11y::ScreenReader::Off.wants_adapter(),
        "`off` makes no adapter at all"
    );

    settings
        .set("ui.screen_reader", "on")
        .expect("the key is in the schema");
    assert_eq!(
        a11y::ScreenReader::from_settings(&settings),
        a11y::ScreenReader::On
    );
    assert!(a11y::ScreenReader::On.wants_adapter());
}

/// **The split menu's four rows are in the tree**.
///
/// The toolbar's *Split* opens a menu rather than cutting, and every row of it is a
/// control a screen reader has to be able to land on — the same rule the tab strip's
/// scroll arrows are held to.
#[test]
fn the_split_menu_rows_are_in_the_tree() {
    let mut scene = Scene::full();
    scene.context.rows = Rows::Split;
    let tree = scene.tree();
    for row in 0..emuterra_ui::context_menu::SPLIT_ITEMS.len() {
        assert!(
            tree.node(&Hit::ContextItem(row)).is_some(),
            "row {row} of the split menu has no node"
        );
    }
}

/// **The tab menu's two rows are in the tree**.
#[test]
fn the_tab_menu_rows_are_in_the_tree() {
    let mut scene = Scene::full();
    scene.context.rows = Rows::Tab;
    let tree = scene.tree();
    for row in 0..emuterra_ui::context_menu::TAB_ITEMS.len() {
        assert!(
            tree.node(&Hit::ContextItem(row)).is_some(),
            "row {row} of the tab menu has no node"
        );
    }
}

// ---------------------------------------------------------------------------
// The session sheet's dialog
// ---------------------------------------------------------------------------

/// The **session sheet**'s rows — the same row kinds the window lays out, on
/// *Advanced* (index 1), so the selected tab is not "whatever the first one
/// is".
fn sheet_modal() -> Modal {
    let titles: Vec<String> = emuterra_ui::session_sheet::Tab::ALL
        .iter()
        .map(|tab| tab.title())
        .collect();
    Modal::new(
        "web-1",
        vec![
            ModalRow::Text("The session's sheet.".to_string()),
            ModalRow::Tabs {
                labels: titles.clone(),
                selected: 1,
                legend: emuterra_ui::session_sheet::Tab::ALL[1].group_legend(),
                counts: vec![1, 5, 3, 6],
                pages: Vec::new(),
            },
            ModalRow::Input {
                key: "alias".to_string(),
                label: "Alias".to_string(),
                field: Field::with_text("web-1"),
            },
            ModalRow::Choice {
                key: "remember".to_string(),
                label: "Remember the password".to_string(),
                selected: true,
            },
            ModalRow::Select {
                key: "auth.mode".to_string(),
                label: "Authentication".to_string(),
                options: vec![
                    SelectOption::new("ask", "Ask"),
                    SelectOption::new("password", "Password"),
                ],
                selected: 0,
            },
            ModalRow::Secret {
                key: "password".to_string(),
                label: "Password".to_string(),
                hidden: "\u{2022}\u{2022}\u{2022}".to_string(),
                revealed: None,
            },
            // The **link**: the Terminal tab's link to the program's own
            // terminal settings.
            ModalRow::Link {
                key: emuterra_ui::session_sheet::SETTINGS_TERMINAL.to_string(),
                label: "Settings › Terminal".to_string(),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("show", "Show"),
                    ModalButton::new("copy", "Copy"),
                    ModalButton::new("forget", "Forget"),
                ],
                selected: 0,
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("rotate", "Rotate key"),
                    ModalButton::new("save-as-preset", "Save as preset…"),
                    ModalButton::new("close", "Close"),
                ],
                selected: 2,
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("ok", "OK"),
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("apply", "Apply"),
                ],
                selected: 0,
            },
        ],
    )
}

/// The tree of a window with the **session sheet** open, its strip fitting
/// the plate: the arrows are not drawn, so they have no nodes.
fn sheet_tree() -> a11y::Tree {
    let mut scene = Scene::full();
    scene.modal = sheet_modal();
    scene.tree()
}

/// The tree of the same sheet with its strip **overflowing**: the frame's
/// hit map holds the two arrows, so the tree publishes them — the scene
/// that proves every kind of target has a node needs one.
fn sheet_arrows_tree() -> a11y::Tree {
    let mut scene = Scene::full();
    scene.modal = sheet_modal();
    let state = scene.state();
    let contents = Contents {
        title: "emuterra — web-1",
        chrome: &state,
        modal: Some(&scene.modal),
        terminal: Some(Terminal {
            rows: scene.rows.clone(),
            caret: Some(Caret { row: 1, col: 0 }),
            selection: None,
        }),
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: true,
    };
    a11y::tree(&contents)
}

/// **The sheet's dialog is a reader's sheet, not a wall of rows**: the four tabs are `Tab` nodes in a tab list, the tab the sheet
/// shows says it is the selected one, and every field and every button —
/// *Show*, *Copy*, *Forget* included — has the node a screen reader lands on.
#[test]
fn the_sheets_dialog_names_its_tabs_fields_and_buttons() {
    let tree = sheet_tree();

    // The strip's own row is the tab list the tabs sit in.
    let list = body(&tree, node_of(&tree, &Hit::ModalRow(1)));
    assert_eq!(
        list.role(),
        accesskit::Role::TabList,
        "the strip is a tab list"
    );

    // One `Tab` node per tab, named as the painter names it, and the tab the
    // sheet shows is the one marked selected.
    for (i, tab) in emuterra_ui::session_sheet::Tab::ALL.iter().enumerate() {
        let id = node_of(&tree, &Hit::SheetTab(i));
        let node = body(&tree, id);
        assert_eq!(node.role(), accesskit::Role::Tab, "{tab:?} is a tab");
        assert_eq!(
            node.label(),
            Some(tab.title().as_str()),
            "the tab is named the way the painter draws it"
        );
        assert_eq!(
            node.is_selected().unwrap_or(false),
            i == 1,
            "the active tab says which one is active"
        );
    }

    // Every button of the sheet's rows has its node: the password's three —
    // *Show*, *Copy*, *Forget* — and the foot's three. The ordinals count the
    // rows' buttons in the rows' own order (the panel-wide numbering).
    for (ordinal, label) in [
        (0, "Show"),
        (1, "Copy"),
        (2, "Forget"),
        (6, "OK"),
        (7, "Cancel"),
        (8, "Apply"),
    ] {
        let node = body(&tree, node_of(&tree, &Hit::ModalButton(ordinal)));
        assert_eq!(node.label(), Some(label), "button {ordinal} is `{label}`");
    }

    // A field is its text field — the alias — and a screen reader reads its
    // value.
    let alias = body(&tree, node_of(&tree, &Hit::ModalRow(2)));
    assert_eq!(alias.role(), accesskit::Role::TextInput);
    assert_eq!(alias.value(), Some("web-1"), "the field says what it holds");
    assert_eq!(
        alias.label(),
        Some("Alias"),
        "the field is named the way the painter draws it"
    );

    // The **link** is a **link**: a screen reader announces the role before
    // the name, and a link announced as a line of text is a link nobody would
    // know to follow.
    let link = body(&tree, node_of(&tree, &Hit::ModalRow(6)));
    assert_eq!(
        link.role(),
        accesskit::Role::Link,
        "the link says it is a link"
    );
    assert_eq!(
        link.label(),
        Some("Settings › Terminal"),
        "and it is named by the place it names"
    );
}

/// **The strip's arrows are buttons a reader hears**: when the sheet's four
/// parts do not fit the plate, the ‹ › arrows are targets of their own — named
/// *Previous* and *Next*, children of the strip's tab list — and while the
/// strip fits they are not drawn, so they have no nodes. A reader that cannot
/// hear them cannot reach a part the plate cannot show.
#[test]
fn the_sheets_strip_arrows_are_named_buttons_only_while_they_are_drawn() {
    let tree = sheet_arrows_tree();
    let list = body(&tree, node_of(&tree, &Hit::ModalRow(1)));
    assert_eq!(
        list.role(),
        accesskit::Role::TabList,
        "the strip is a tab list"
    );
    for (hit, name) in [(Hit::SheetPrev, "Previous"), (Hit::SheetNext, "Next")] {
        let id = node_of(&tree, &hit);
        let node = body(&tree, id);
        assert_eq!(node.role(), accesskit::Role::Button, "{hit:?} is a button");
        assert_eq!(
            node.label(),
            Some(name),
            "{hit:?} is named for the part it moves to"
        );
        assert!(
            list.children().contains(&id),
            "{hit:?} stands in the strip's tab list"
        );
    }

    // The strip that fits draws no arrows, and the tree publishes none.
    let fitting = sheet_tree();
    assert!(fitting.node(&Hit::SheetPrev).is_none());
    assert!(fitting.node(&Hit::SheetNext).is_none());
}

// ---------------------------------------------------------------------------
// The **variant sweep**
//
// ## What the kinds' walk does not catch
//
// `every_hit_has_a_node` (above) walks the **kinds**, and its own doc says
// why that is not enough: *"A new [`Hit`] **variant** that reuses an existing
// kind would not be caught by this test."* So the sweep below walks the
// **variants** — every one of them, with a representative hit of each — and
// the enumeration is an **exhaustive match**: a variant that is not listed
// breaks the **build**, not just the test.
//
// ## The three claims, and which layer each belongs to
//
// 1. **The mapping's claim** — `a11y::node_id` answers for every variant:
//    `every_variant_has_a_node`. The hits that deliberately have no node are
//    on `a11y`'s own list, and the sweep asserts that list in **both**
//    directions.
// 2. **The tree builder's claim** — every node the tree publishes is **named**
//    and has a **role**: `every_published_node_has_a_name_and_a_role`.
// 3. **The tree's claim** — every target the tree publishes is somewhere a
//    keyboard can reach: `every_published_target_is_on_the_keyboard_path`.
// ---------------------------------------------------------------------------

/// Every [`Hit`] **variant**, with a representative hit of each.
///
/// The list is written as a **macro** for one reason: the macro emits an
/// **exhaustive** `match` over [`Hit`] — with no wildcard arm — so a new
/// variant breaks the **build** until it is listed here. That is the
/// compile-time guard the kinds' walk does not have.
///
/// The list and the match come from **one** source, so the two cannot drift:
/// a variant that is listed is a variant the match knows, and a variant the
/// match knows is a variant the list holds.
macro_rules! hit_variants {
    ($( $name:literal : $pat:pat => $rep:expr ),* $(,)?) => {
        /// The representative hit of a hit's **variant** — and `None` for a
        /// variant that is not in the list.
        ///
        /// The match is **exhaustive**, so this function answers for every
        /// variant the window knows: a variant that is not listed does not
        /// compile.
        fn representative_of(hit: &Hit) -> Option<Hit> {
            match *hit {
                $( $pat => Some($rep), )*
            }
        }

        /// Every variant, in the list's own order.
        fn every_variant() -> Vec<(&'static str, Hit)> {
            vec![ $( ($name, $rep), )* ]
        }
    };
}

hit_variants! {
    "Nothing" : Hit::Nothing => Hit::Nothing,
    "MenuItem" : Hit::MenuItem(_) => Hit::MenuItem(0),
    "ToolbarButton" : Hit::ToolbarButton(_) => Hit::ToolbarButton(0),
    "SideTab" : Hit::SideTab(_) => Hit::SideTab(SideTab::Sessions),
    "TreeRow" : Hit::TreeRow(_) => Hit::TreeRow(0),
    "TreeDot" : Hit::TreeDot(_) => Hit::TreeDot(0),
    "TreeBadge" : Hit::TreeBadge(_, _) => Hit::TreeBadge(0, 0),
    "TreeTag" : Hit::TreeTag(_, _) => Hit::TreeTag(0, 0),
    "FilesRow" : Hit::FilesRow(_, _) => {
        Hit::FilesRow(emuterra_ui::transfer_queue::PaneSide::Local, 0)
    },
    "FilesTool" : Hit::FilesTool(_, _) => {
        Hit::FilesTool(emuterra_ui::transfer_queue::PaneSide::Local, chrome::FilesPageTool::Up)
    },
    "FilesPath" : Hit::FilesPath(_) => {
        Hit::FilesPath(emuterra_ui::transfer_queue::PaneSide::Local)
    },
    "FilesQueueRow" : Hit::FilesQueueRow(_) => Hit::FilesQueueRow(0),
    "FilesEmptyAction" : Hit::FilesEmptyAction(_) => Hit::FilesEmptyAction(
        emuterra_ui::transfer_queue::PaneSide::Local,
    ),
    "StateButton" : Hit::StateButton(_, _) => Hit::StateButton(
        emuterra_ui::file_state::StateSurface::Sidebar,
        emuterra_ui::file_state::StateButton::Retry,
    ),
    "FilesOfferRow" : Hit::FilesOfferRow(_) => Hit::FilesOfferRow(0),
    "DiagnosticsRow" : Hit::DiagnosticsRow(_) => Hit::DiagnosticsRow(0),
    "DiagnosticsOpen" : Hit::DiagnosticsOpen => Hit::DiagnosticsOpen,
    "DiagnosticsCopy" : Hit::DiagnosticsCopy => Hit::DiagnosticsCopy,
    "CommandsRow" : Hit::CommandsRow(_) => Hit::CommandsRow(0),
    // The **Hosts page**'s and the **Keybindings page**'s targets — the
    // pages that were modals and are tabs now.
    "HostsRow" : Hit::HostsRow(_) => Hit::HostsRow(0),
    "HostsFilter" : Hit::HostsFilter => Hit::HostsFilter,
    "HostsFootButton" : Hit::HostsFootButton(_) => Hit::HostsFootButton(0),
    "HostsDiagnostics" : Hit::HostsDiagnostics => Hit::HostsDiagnostics,
    "HostsEmptyAction" : Hit::HostsEmptyAction => Hit::HostsEmptyAction,
    "KeybindingsRow" : Hit::KeybindingsRow(_) => Hit::KeybindingsRow(0),
    "KeybindingsSearch" : Hit::KeybindingsSearch => Hit::KeybindingsSearch,
    "KeybindingsFootButton" : Hit::KeybindingsFootButton(_) => Hit::KeybindingsFootButton(0),
    "PageClose" : Hit::PageClose => Hit::PageClose,
    "FormRow" : Hit::FormRow(_) => Hit::FormRow(0),
    "FormButton" : Hit::FormButton(_) => Hit::FormButton(0),
    "FormSelect" : Hit::FormSelect { .. } => {
        Hit::FormSelect { row: 0 }
    },
    "FormListItem" : Hit::FormListItem { .. } => {
        Hit::FormListItem { row: 0, index: 0 }
    },
    "Notice" : Hit::Notice(_) => Hit::Notice(0),
    "HelpSearch" : Hit::HelpSearch => Hit::HelpSearch,
    "HelpRow" : Hit::HelpRow(_) => Hit::HelpRow(0),
    "HelpAbout" : Hit::HelpAbout => Hit::HelpAbout,
    // The sidebar's **filter box** and the scrollback search's **needle**
    // — the two controls that had no target before.
    "SidebarFilter" : Hit::SidebarFilter => Hit::SidebarFilter,
    "SearchNeedle" : Hit::SearchNeedle => Hit::SearchNeedle,
    "FilesQueueAnswer" : Hit::FilesQueueAnswer(_, _) => {
        Hit::FilesQueueAnswer(0, emuterra_ui::transfer_queue::ConflictAnswer::Overwrite)
    },
    "FilesQueueApplyToAll" : Hit::FilesQueueApplyToAll(_) => Hit::FilesQueueApplyToAll(0),
    "FilesRowAction" : Hit::FilesRowAction(_, _) => Hit::FilesRowAction(0, emuterra_ui::chrome::RowAction::Pause),
    "FilesQueueButton" : Hit::FilesQueueButton(_) => {
        Hit::FilesQueueButton(emuterra_ui::transfer_queue::PAUSE)
    },
    "SftpRow" : Hit::SftpRow(_) => Hit::SftpRow(0),
    "SftpPath" : Hit::SftpPath => Hit::SftpPath,
    "SftpPathArrow" : Hit::SftpPathArrow => Hit::SftpPathArrow,
    "SftpHeader" : Hit::SftpHeader(_) => Hit::SftpHeader(0),
    "SftpColumnEdge" : Hit::SftpColumnEdge(_) => Hit::SftpColumnEdge(0),
    "FilesPathArrow" : Hit::FilesPathArrow(_) => Hit::FilesPathArrow(emuterra_ui::transfer_queue::PaneSide::Local),
    "FilesHeader" : Hit::FilesHeader(..) => Hit::FilesHeader(emuterra_ui::transfer_queue::PaneSide::Local, 0),
    "FilesColumnEdge" : Hit::FilesColumnEdge(..) => Hit::FilesColumnEdge(emuterra_ui::transfer_queue::PaneSide::Local, 0),
    "FilesQueueColumnEdge" : Hit::FilesQueueColumnEdge(_) => Hit::FilesQueueColumnEdge(0),
    "FilesSplitter" : Hit::FilesSplitter => Hit::FilesSplitter,
    "FilesQueueGrip" : Hit::FilesQueueGrip => Hit::FilesQueueGrip,
    "SidebarTransfersGrip" : Hit::SidebarTransfersGrip => Hit::SidebarTransfersGrip,
    "SidebarTransfers" : Hit::SidebarTransfers => Hit::SidebarTransfers,
    "FilesCommandDisabled" : Hit::FilesCommandDisabled(_) => Hit::FilesCommandDisabled(0),
    "FilesQueueDisclosure" : Hit::FilesQueueDisclosure(_) => Hit::FilesQueueDisclosure(0),
    "SftpTool" : Hit::SftpTool(_) => Hit::SftpTool(chrome::SftpTool::Up),
    "SettingsButton" : Hit::SettingsButton(_) => {
        Hit::SettingsButton(emuterra_ui::settings_page::PageButton::Ok)
    },
    "PageCategory" : Hit::PageCategory(_) => Hit::PageCategory(0),
    "PageRow" : Hit::PageRow(_) => Hit::PageRow(0),
    "PageControl" : Hit::PageControl(_) => Hit::PageControl(0),
    "PageReset" : Hit::PageReset(_) => Hit::PageReset(0),
    "PageSearch" : Hit::PageSearch => Hit::PageSearch,
    "PageSearchClear" : Hit::PageSearchClear => Hit::PageSearchClear,
    "PageKeybindings" : Hit::PageKeybindings => Hit::PageKeybindings,
    "PageHelpDisclosure" : Hit::PageHelpDisclosure => Hit::PageHelpDisclosure,
    "PageHit" : Hit::PageHit(_) => Hit::PageHit(0),
    "PageScrollUp" : Hit::PageScrollUp => Hit::PageScrollUp,
    "PageScrollDown" : Hit::PageScrollDown => Hit::PageScrollDown,
    "PageScroll" : Hit::PageScroll => Hit::PageScroll,
    "PageScrollThumb" : Hit::PageScrollThumb => Hit::PageScrollThumb,
    // The colour picker (settings-input **T4**): the row's swatch and the
    // sheet's own four targets.
    "PageColourChip" : Hit::PageColourChip(_) => Hit::PageColourChip(0),
    "PageColourHue" : Hit::PageColourHue => Hit::PageColourHue,
    "PageColourSquare" : Hit::PageColourSquare => Hit::PageColourSquare,
    "PageColourHex" : Hit::PageColourHex => Hit::PageColourHex,
    "PageColourButton" : Hit::PageColourButton(_) => {
        Hit::PageColourButton(emuterra_ui::settings_page::ColourFoot::Ok)
    },
    "SftpEmpty" : Hit::SftpEmpty => Hit::SftpEmpty,
    "TunnelRow" : Hit::TunnelRow(_) => Hit::TunnelRow(0),
    "TunnelAction" : Hit::TunnelAction(_, _) => {
        Hit::TunnelAction(0, chrome::TunnelAction::Start)
    },
    "TunnelAdd" : Hit::TunnelAdd => Hit::TunnelAdd,
    "StatusLegacy" : Hit::StatusLegacy => Hit::StatusLegacy,
    "StatusRecording" : Hit::StatusRecording => Hit::StatusRecording,
    "StatusDetails" : Hit::StatusDetails => Hit::StatusDetails,
    "StatusTunnels" : Hit::StatusTunnels => Hit::StatusTunnels,
    "MacroRow" : Hit::MacroRow(_) => Hit::MacroRow(0),
    "MacroAction" : Hit::MacroAction(_) => Hit::MacroAction(chrome::MacroAction::Record),
    "Tab" : Hit::Tab(_) => Hit::Tab(0),
    "TabClose" : Hit::TabClose(_) => Hit::TabClose(0),
    "TabScrollLeft" : Hit::TabScrollLeft => Hit::TabScrollLeft,
    "TabScrollRight" : Hit::TabScrollRight => Hit::TabScrollRight,
    "TileBody" : Hit::TileBody(_) => Hit::TileBody(0),
    "TileCheck" : Hit::TileCheck(_) => Hit::TileCheck(0),
    "TileClose" : Hit::TileClose(_) => Hit::TileClose(0),
    "TileExit" : Hit::TileExit => Hit::TileExit,
    "TilePageLeft" : Hit::TilePageLeft => Hit::TilePageLeft,
    "TilePageRight" : Hit::TilePageRight => Hit::TilePageRight,
    "NewTab" : Hit::NewTab => Hit::NewTab,
    "ShellChoice" : Hit::ShellChoice => Hit::ShellChoice,
    "ShellOption" : Hit::ShellOption(_) => Hit::ShellOption(0),
    "HomeStart" : Hit::HomeStart => Hit::HomeStart,
    "HomeNewSession" : Hit::HomeNewSession => Hit::HomeNewSession,
    "HomeRecent" : Hit::HomeRecent(_) => Hit::HomeRecent(0),
    "HomeRecentClear" : Hit::HomeRecentClear => Hit::HomeRecentClear,
    "HomeQuickConnect" : Hit::HomeQuickConnect => Hit::HomeQuickConnect,
    "HomeShowHosts" : Hit::HomeShowHosts => Hit::HomeShowHosts,
    "HomeStep" : Hit::HomeStep(_) => Hit::HomeStep(0),
    "HomeStepDone" : Hit::HomeStepDone(_) => Hit::HomeStepDone(0),
    "HomeStepSkip" : Hit::HomeStepSkip(_) => Hit::HomeStepSkip(0),
    "HomeSkip" : Hit::HomeSkip => Hit::HomeSkip,
    "SidebarEmpty" : Hit::SidebarEmpty => Hit::SidebarEmpty,
    "SidebarEmptyNew" : Hit::SidebarEmptyNew => Hit::SidebarEmptyNew,
    "Terminal" : Hit::Terminal => Hit::Terminal,
    "Splitter" : Hit::Splitter => Hit::Splitter,
    "PaneDivider" : Hit::PaneDivider(_) => Hit::PaneDivider(0),
    "Scrollbar" : Hit::Scrollbar => Hit::Scrollbar,
    "TreeScrollbar" : Hit::TreeScrollbar => Hit::TreeScrollbar,
    "JumpToBottom" : Hit::JumpToBottom => Hit::JumpToBottom,
    "SearchRegex" : Hit::SearchRegex => Hit::SearchRegex,
    "SearchCase" : Hit::SearchCase => Hit::SearchCase,
    // The search strip's three buttons.
    "SearchPrev" : Hit::SearchPrev => Hit::SearchPrev,
    "SearchNext" : Hit::SearchNext => Hit::SearchNext,
    "SearchClose" : Hit::SearchClose => Hit::SearchClose,
    "ContextItem" : Hit::ContextItem(_) => Hit::ContextItem(0),
    "MenuRow" : Hit::MenuRow(_) => Hit::MenuRow(0),
    "ContextSubItem" : Hit::ContextSubItem(_) => Hit::ContextSubItem(0),
    "ModalButton" : Hit::ModalButton(_) => Hit::ModalButton(0),
    "ModalSelect" : Hit::ModalSelect { .. } => {
        Hit::ModalSelect { row: 0 }
    },
    "ModalListScroll" : Hit::ModalListScroll { .. } => Hit::ModalListScroll { row: 0 },
    "ModalListItem" : Hit::ModalListItem { .. } => {
        Hit::ModalListItem { row: 0, index: 0 }
    },
    "ModalTitleBar" : Hit::ModalTitleBar => Hit::ModalTitleBar,
    "ModalClose" : Hit::ModalClose => Hit::ModalClose,
    "ModalHelpToggle" : Hit::ModalHelpToggle => Hit::ModalHelpToggle,
    "ModalRow" : Hit::ModalRow(_) => Hit::ModalRow(0),
    "ModalColumnSeparator" : Hit::ModalColumnSeparator { .. } => Hit::ModalColumnSeparator { row: 0, column: 0 },
    "ModalTagFilter" : Hit::ModalTagFilter(_, _) => Hit::ModalTagFilter(0, 0),
    "ModalTagRemove" : Hit::ModalTagRemove(_, _) => Hit::ModalTagRemove(0, 0),
    "SheetTab" : Hit::SheetTab(_) => Hit::SheetTab(0),
    // The sheet strip's arrows: the previous/next part buttons.
    "SheetPrev" : Hit::SheetPrev => Hit::SheetPrev,
    "SheetNext" : Hit::SheetNext => Hit::SheetNext,
    "FormScrollThumb" : Hit::FormScrollThumb => Hit::FormScrollThumb,
}

/// Every tree the sweep and the kinds' walk read.
///
/// The scenes are **one window each**, and a window cannot show the sidebar's
/// rows and the sidebar's empty state at once — so the list holds both, and
/// every page's own scene, so a control that exists only while a page is
/// showing is in a tree.
fn every_tree() -> Vec<a11y::Tree> {
    vec![
        Scene::full().tree(),
        Scene::empty_sidebar().tree(),
        searching_tree(),
        overflowing_tabs_tree(),
        tiled_tree(),
        page_tree(),
        keyboard_page_tree(),
        colour_sheet_tree(),
        sheet_tree(),
        sheet_arrows_tree(),
        files_tree(),
        files_empty_tree(),
        failed_listing_tree(),
        help_tree(),
        diagnostics_tree(),
        commands_tree(),
        hosts_page_tree(),
        keybindings_page_tree(),
        notice_tree(),
        form_tree(),
        long_list_dialog_tree(),
    ]
}

/// The tree of a dialog whose **list is longer than its page**: the list
/// draws a scrollbar, and its thumb is a node of its own.
fn long_list_dialog_tree() -> a11y::Tree {
    let mut scene = Scene::full();
    scene.modal = Modal::new(
        "Keybindings",
        vec![ModalRow::list(
            "bindings",
            (0..40)
                .map(|i| ListItem::plain(format!("action {i}")))
                .collect(),
        )],
    );
    scene.tree()
}

fn shell_choice_tree() -> a11y::Tree {
    let mut scene = Scene::full();
    scene.shell_choice_open = true;
    scene.tree()
}

/// Every active page and every popup purpose gets its own tree walk. The popup
/// models share a deliberately small form so that a missing purpose cannot be
/// hidden by a representative dialog with a different set of controls.
#[test]
fn every_page_and_popup_exposes_named_roles_and_focus() {
    let pages = [
        ("settings", page_tree()),
        ("settings keyboard", keyboard_page_tree()),
        ("session sheet", sheet_tree()),
        ("files", files_tree()),
        ("help", help_tree()),
        ("diagnostics", diagnostics_tree()),
        ("commands", commands_tree()),
        ("form", form_tree()),
    ];
    for (surface, tree) in pages {
        assert!(
            tree.update
                .nodes
                .iter()
                .any(|(id, _)| *id == tree.update.focus),
            "{surface}: focused node is absent"
        );
        for (hit, id) in &tree.nodes {
            let node = body(&tree, *id);
            assert_ne!(node.role(), accesskit::Role::Unknown, "{surface}: {hit:?}");
            assert!(
                node.label().is_some_and(|name| !name.trim().is_empty()),
                "{surface}: {hit:?} has no accessible name"
            );
        }
    }
    let sheet = sheet_tree();
    assert_eq!(
        body(&sheet, node_of(&sheet, &Hit::SheetTab(1))).is_selected(),
        Some(true),
        "the active sheet tab is selected"
    );
    let search = searching_tree();
    assert_eq!(
        body(&search, node_of(&search, &Hit::SearchRegex)).toggled(),
        Some(accesskit::Toggled::False),
        "the regular-expression switch exposes its unchecked state"
    );
    let folder_scene = Scene::full();
    let folder_index = folder_scene
        .tree
        .iter()
        .position(|row| matches!(row.kind, RowKind::Folder { .. }))
        .expect("fixture contains a folder row");
    let expanded_tree = folder_scene.tree();
    assert_eq!(
        body(
            &expanded_tree,
            node_of(&expanded_tree, &Hit::TreeRow(folder_index))
        )
        .is_expanded(),
        Some(true),
        "expanded host folders expose their state"
    );
    let mut collapsed_scene = folder_scene;
    collapsed_scene.tree[folder_index].kind = RowKind::Folder { expanded: false };
    let collapsed_tree = collapsed_scene.tree();
    assert_eq!(
        body(
            &collapsed_tree,
            node_of(&collapsed_tree, &Hit::TreeRow(folder_index))
        )
        .is_expanded(),
        Some(false),
        "collapsed host folders expose their state"
    );

    let settings = emuterra_session::Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut focus_app = emuterra_ui::app::TerminalApp::new(
        "a11y-purpose-focus",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    focus_app.focus_sidebar_search();

    for purpose in emuterra_ui::modal::ModalPurpose::ALL {
        let mut unavailable = ModalButton::new("unavailable", "Unavailable");
        unavailable.enabled = false;
        let modal = Modal::new(
            "Accessible popup",
            vec![
                ModalRow::Disclosure {
                    key: "details".into(),
                    label: "Details".into(),
                    content: vec!["More information".into()],
                    expanded: true,
                },
                ModalRow::Input {
                    key: "value".into(),
                    label: "Value".into(),
                    field: Field::with_text("example"),
                },
                ModalRow::Choice {
                    key: "remember".into(),
                    label: "Remember".into(),
                    selected: true,
                },
                ModalRow::Buttons {
                    buttons: vec![ModalButton::new("ok", "Continue"), unavailable],
                    selected: 0,
                },
            ],
        )
        .with_purpose(*purpose);
        let scene = Scene {
            modal,
            ..Scene::full()
        };
        let state = scene.state();
        let tree = a11y::tree(&Contents {
            title: "emuterra",
            chrome: &state,
            modal: Some(&scene.modal),
            terminal: None,
            focus: Focus::Modal,
            tab_overflow: false,
            sheet_arrows: false,
        });
        assert!(
            tree.update
                .nodes
                .iter()
                .any(|(id, _)| *id == tree.update.focus),
            "{purpose:?}: focused node is absent"
        );
        let dialog = &tree
            .update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == accesskit::Role::Dialog)
            .expect("popup has a dialog node")
            .1;
        assert!(dialog.is_modal(), "{purpose:?}: modal state");
        let disclosure = body(&tree, node_of(&tree, &Hit::ModalRow(0)));
        assert_eq!(
            disclosure.is_expanded(),
            Some(true),
            "{purpose:?}: disclosure"
        );
        let choice = body(&tree, node_of(&tree, &Hit::ModalRow(2)));
        assert_eq!(
            choice.toggled(),
            Some(accesskit::Toggled::True),
            "{purpose:?}: checked state"
        );
        let unavailable = body(&tree, node_of(&tree, &Hit::ModalButton(1)));
        assert!(unavailable.is_disabled(), "{purpose:?}: disabled");
        assert_eq!(
            body(&tree, node_of(&tree, &Hit::ModalRow(1))).value(),
            Some("example"),
            "{purpose:?}: field value"
        );
        for (hit, id) in &tree.nodes {
            let node = body(&tree, *id);
            assert_ne!(
                node.role(),
                accesskit::Role::Unknown,
                "{purpose:?}: {hit:?}"
            );
            assert!(
                node.label().is_some_and(|name| !name.trim().is_empty()),
                "{purpose:?}: {hit:?} has no accessible name"
            );
        }

        let opener = focus_app.a11y_snapshot((1200, 800)).update.focus;
        focus_app.open_modal(
            Modal::new("Purpose popup", vec![ModalRow::Text("Prompt".into())])
                .with_purpose(*purpose),
            emuterra_ui::icons::IconId("help"),
        );
        let opened = focus_app.a11y_snapshot((1200, 800));
        assert_ne!(
            opened.update.focus, opener,
            "{purpose:?}: opening takes focus"
        );
        assert!(
            opened
                .update
                .nodes
                .iter()
                .any(|(id, _)| *id == opened.update.focus),
            "{purpose:?}: focused popup node is present"
        );
        for (_, node) in &opened.update.nodes {
            if node.role() != accesskit::Role::Window {
                assert_ne!(node.role(), accesskit::Role::Unknown, "{purpose:?}");
                assert!(
                    node.label().is_some_and(|name| !name.trim().is_empty()),
                    "{purpose:?}: popup node has a name"
                );
            }
        }
        focus_app.close_modal();
        let closed = focus_app.a11y_snapshot((1200, 800));
        assert_eq!(
            focus_app.focus(),
            Focus::Filter,
            "{purpose:?}: opener returns"
        );
        assert_eq!(
            closed.update.focus, opener,
            "{purpose:?}: tree focus returns"
        );
    }
}

#[test]
fn a_popup_focuses_its_contents_and_returns_to_the_opener() {
    let settings = emuterra_session::Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::app::TerminalApp::new(
        "a11y-focus",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    app.focus_sidebar_search();
    let opener = app.a11y_snapshot((1200, 800)).update.focus;
    app.open_modal(
        Modal::new("A popup", vec![ModalRow::Text("Question".into())]),
        emuterra_ui::icons::IconId("help"),
    );
    let popup = app.a11y_snapshot((1200, 800));
    assert_ne!(popup.update.focus, opener, "opening focuses the popup");
    assert!(popup
        .update
        .nodes
        .iter()
        .any(|(id, _)| *id == popup.update.focus));
    app.close_modal();
    let closed = app.a11y_snapshot((1200, 800));
    assert_eq!(app.focus(), Focus::Filter);
    assert_eq!(closed.update.focus, opener);
}

#[test]
fn notices_and_connection_state_are_polite_atomic_live_regions() {
    let notice = notice_tree();
    for index in 0..2 {
        let notice_id = node_of(&notice, &Hit::Notice(index));
        let notice_node = body(&notice, notice_id);
        assert_eq!(notice_node.live(), Some(accesskit::Live::Polite));
        assert!(notice_node.is_live_atomic());
    }

    let scene = Scene::full();
    let mut state = scene.state();
    let tree = a11y::tree(&Contents {
        title: "emuterra",
        chrome: &state,
        modal: None,
        terminal: None,
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    });
    let connected = &tree
        .update
        .nodes
        .iter()
        .find(|(_, node)| {
            node.label()
                .is_some_and(|name| name.starts_with("Connected to "))
        })
        .expect("connection state is announced")
        .1;
    assert_eq!(connected.live(), Some(accesskit::Live::Polite));
    assert!(connected.is_live_atomic());

    state.status.connected = Some(false);
    let failed = a11y::tree(&Contents {
        title: "emuterra",
        chrome: &state,
        modal: None,
        terminal: None,
        focus: Focus::Terminal,
        tab_overflow: false,
        sheet_arrows: false,
    });
    assert!(failed.update.nodes.iter().any(|(_, node)| {
        node.label()
            .is_some_and(|name| name.starts_with("Connection to ") && name.ends_with(" failed"))
    }));
}

/// **Every variant has a node** — and the list of the hits that have none is
/// right in **both** directions.
///
/// This is the **mapping's** claim: [`a11y::node_id`] answers for every hit
/// the window can produce. The hits that deliberately have no node are named
/// on [`a11y::NO_NODE`], beside the arms that answer `None` — and the sweep
/// checks the list in **both** directions:
///
/// * a hit **in** the list really has no node — so the list cannot rot;
/// * a hit **not** in the list has one — so a fourth nodeless hit cannot
///   slip in without a reason being written down.
#[test]
fn every_variant_has_a_node() {
    for (name, hit) in every_variant() {
        let id = a11y::node_id(&hit);
        match a11y::no_node_reason(&hit) {
            Some(why) => assert!(
                id.is_none(),
                "{name} is on the no-node list ({why}), so it has no node — and it has {id:?}"
            ),
            None => assert!(
                id.is_some(),
                "{name} has no node and is not on the no-node list, so the list is missing it"
            ),
        }
    }

    // The list cannot rot: every hit it names really has no node, and every
    // hit it names is a **variant** the window knows.
    let variants = every_variant();
    for (hit, why) in a11y::NO_NODE {
        assert!(
            a11y::node_id(hit).is_none(),
            "the no-node list names {hit:?} ({why}), and it has a node"
        );
        assert!(
            variants
                .iter()
                .any(|(_, representative)| representative == hit),
            "the no-node list names {hit:?}, and no variant of the enumeration is it"
        );
    }
}

/// **Every node the tree publishes is named and has a role**.
///
/// This is the **tree builder's** claim. A node with an empty name is a node
/// a screen reader reads as *"button"* and nothing else, and a node with no
/// role is a node the platform cannot place anywhere — so a target the window
/// draws and the tree publishes must say **what it is** and **what it is
/// called**.
///
/// The claim is over the **published** nodes — the ones that stand for a
/// target — and not over the tree's groups: a group is a container, and its
/// name is the reader's way of finding the things inside it.
#[test]
fn every_published_node_has_a_name_and_a_role() {
    for tree in every_tree() {
        for (hit, id) in &tree.nodes {
            let node = body(&tree, *id);
            assert_ne!(
                node.role(),
                accesskit::Role::Unknown,
                "{hit:?} has no role, so a screen reader cannot say what it is"
            );
            let name = node.label().unwrap_or_default();
            assert!(
                !name.is_empty(),
                "{hit:?} has no name, so a screen reader reads it as \"{:?}\" and nothing else",
                node.role()
            );
        }
    }
}

/// **Every target the tree publishes is somewhere a keyboard can reach** — and
/// every node a keyboard can land on is a target the window draws.
///
/// This is the **tree's** claim. The path is the tree's own: a node a
/// keyboard can land on, or a node **inside** one — a badge drawn in a tree
/// row is part of what the row says, and the row is the control.
///
/// ## The two directions, and which one carries the weight
///
/// * *A focusable node is on the keyboard path* — this is **implied by the
///   definition** of [`a11y::Tree::is_on_the_keyboard_path`], and the sweep
///   says so rather than pretending it is a proof.
/// * *A node on the keyboard path is a target, or is inside one* — this is
///   the half that can fail, and the second half of this test is the other
///   direction: **a node a keyboard can land on stands for a target**. A
///   focusable node with no target behind it is a control the reader can
///   reach and the pointer cannot — and the two must not disagree.
#[test]
fn every_published_target_is_on_the_keyboard_path() {
    for tree in every_tree() {
        for (hit, id) in &tree.nodes {
            assert!(
                tree.is_on_the_keyboard_path(*id),
                "{hit:?} is on a node a keyboard cannot reach"
            );
            if tree.is_focusable(*id) {
                // The agreement the two functions must keep: a focusable node
                // is on the path, by the definition of the path.
                assert!(
                    tree.is_on_the_keyboard_path(*id),
                    "{hit:?} is focusable and is not on the keyboard path"
                );
            }
        }

        // And the other direction: every node the keyboard can land on is a
        // target the window draws.
        let published: Vec<accesskit::NodeId> = tree.nodes.iter().map(|(_, id)| *id).collect();
        for (id, node) in &tree.update.nodes {
            if !tree.is_focusable(*id) {
                continue;
            }
            assert!(
                published.contains(id),
                "the node {id:?} is a {:?} a keyboard can land on, and it stands for no \
                 target — so the reader can reach a control the pointer cannot",
                node.role()
            );
        }
    }
}

/// **Every variant the window draws is published in a tree** — and the two
/// that are not are the two on the no-node list.
///
/// The mapping says a variant **has** a node; this says the tree **publishes**
/// it. A hit with a node id that no tree ever carries is a control the window
/// draws and a reader cannot see — and the two are different defects, so they
/// are two claims.
///
/// The **thumb** is the one variant that is published as **another** hit: the
/// page's scrollbar's thumb and its rail are one scrollbar to a reader (the
/// mapping says so), so the tree publishes the bar and the thumb's node is
/// the bar's node.
#[test]
fn every_variant_the_window_draws_is_published() {
    let trees = every_tree();
    let published: Vec<Hit> = trees
        .iter()
        .flat_map(|tree| tree.nodes.iter().map(|(hit, _)| *hit))
        .collect();

    for (name, hit) in every_variant() {
        if a11y::no_node_reason(&hit).is_some() {
            // A hit with no node is not published — and the list says why.
            assert!(
                !published.contains(&hit),
                "{name} is on the no-node list, and a tree publishes it"
            );
            continue;
        }
        let id = a11y::node_id(&hit).expect("the variant has a node");
        // The published hit may carry **another index** — the tree's dot is
        // the **second** row's dot, and the enumeration's representative is
        // the first — so the two are compared as **variants** and, for the
        // one variant the tree publishes as another hit (the scrollbar's
        // thumb is the bar), as **nodes**.
        let shown = published
            .iter()
            .any(|other| representative_of(other) == Some(hit) || a11y::node_id(other) == Some(id));
        assert!(
            shown,
            "{name} is a target the window draws, and no tree publishes its node {id:?}"
        );
    }
}

/// **The new surfaces are in the tree** — the Settings page's tabs, rows,
/// controls, search field and scrollbar, the Files page's panes, queue and
/// buttons, the sheet's four tabs and its fields, and the notice.
///
/// The variant sweep above says every *variant* is published; this says the
/// **surfaces**, one by one, so a surface that lost its
/// nodes cannot hide behind a variant that is still there.
#[test]
fn the_new_surfaces_are_in_the_tree() {
    let settings = page_tree();
    for hit in [
        // The Settings **page**: its category tabs, a row, the row's control,
        // the row's **Reset**, the search field, the scrollbar and its two
        // arrows.
        Hit::PageCategory(0),
        Hit::PageRow(0),
        Hit::PageControl(0),
        Hit::PageReset(0),
        Hit::PageSearch,
        Hit::PageScroll,
        Hit::PageScrollUp,
        Hit::PageScrollDown,
    ] {
        assert!(
            settings.node(&hit).is_some(),
            "the Settings page has no node for {hit:?}"
        );
    }

    let files = files_tree();
    for hit in [
        // The Files **page**: a row in **each** pane, the toolbar's buttons,
        // a row of the queue and the queue's own buttons.
        Hit::FilesRow(emuterra_ui::transfer_queue::PaneSide::Local, 0),
        Hit::FilesRow(emuterra_ui::transfer_queue::PaneSide::Remote, 0),
        Hit::FilesTool(
            emuterra_ui::transfer_queue::PaneSide::Local,
            chrome::FilesPageTool::Up,
        ),
        Hit::FilesOfferRow(0),
        Hit::FilesQueueRow(0),
        Hit::FilesQueueButton(emuterra_ui::transfer_queue::PAUSE),
    ] {
        assert!(
            files.node(&hit).is_some(),
            "the Files page has no node for {hit:?}"
        );
    }

    let sheet = sheet_tree();
    // The **sheet**'s four tabs and its fields.
    for tab in 0..emuterra_ui::session_sheet::Tab::ALL.len() {
        assert!(
            sheet.node(&Hit::SheetTab(tab)).is_some(),
            "the sheet has no node for its tab {tab}"
        );
    }
    assert!(
        sheet.node(&Hit::ModalRow(2)).is_some(),
        "the sheet has no node for its alias field"
    );
    // The strip's **arrows**: published while the strip overflows.
    let arrows = sheet_arrows_tree();
    for hit in [Hit::SheetPrev, Hit::SheetNext] {
        assert!(
            arrows.node(&hit).is_some(),
            "the overflowing sheet has no node for {hit:?}"
        );
    }

    // The **notice**: a fact with a lifetime, and a button a reader can reach.
    let notice = notice_tree();
    assert!(
        notice.node(&Hit::Notice(0)).is_some(),
        "the notice has no node"
    );
}

/// **The `⚠ legacy` cell is published as a label that says which algorithm**: the
/// cell draws a short word, and a screen reader hears the sentence.
#[test]
fn the_legacy_cell_is_a_label_that_names_the_algorithm() {
    let scene = Scene::full();
    let tree = scene.tree();
    let sentence = "legacy algorithm in use: ssh-rsa";
    let found = tree
        .update
        .nodes
        .iter()
        .any(|(_, node)| node.label() == Some(sentence));
    assert!(found, "no node says `{sentence}`");
    assert!(
        a11y::node_id(&Hit::StatusLegacy).is_none(),
        "the cell is a fact and must not be a target"
    );
}

#[test]
fn each_tree_and_details_tag_has_its_own_filter_and_remove_name() {
    let mut scene = Scene::full();
    scene.tree[0].tags = vec!["prod".into()];
    scene.modal = Modal::new(
        "Host details",
        vec![ModalRow::Tags {
            key: "tags".into(),
            label: "Tags".into(),
            tags: vec!["prod".into()],
            input: Field::default(),
        }],
    );
    let tree = scene.tree();
    for hit in [Hit::TreeTag(0, 0), Hit::ModalTagFilter(0, 0)] {
        let id = node_of(&tree, &hit);
        assert_eq!(body(&tree, id).label(), Some("Filter by tag prod"));
    }
    let id = node_of(&tree, &Hit::ModalTagRemove(0, 0));
    assert_eq!(body(&tree, id).label(), Some("Remove tag prod"));
}
