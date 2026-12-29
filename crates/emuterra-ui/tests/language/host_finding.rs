//! The **host-finding** surfaces, painted offscreen in both catalogues.
//!
//! ## What a picture here is
//!
//! The frame is the **product's own description of the chrome**
//! ([`TerminalApp::paint_frame`], the step a real frame takes on the way to the surface)
//! drawn by the **product's own CPU renderer** ([`SoftwareRenderer::render_window`]) and
//! written with [`emuterra_ui::capture::write_ppm`].
//!
//! It is **not** a swapchain readback of a live window, and it does not claim
//! to be: the window's own icons are the painter's documented fallback, and
//! what these pictures are about — the **words** and **where they sit** — is
//! the real thing.
//!
//! ## Why this file installs a catalogue
//!
//! Both sentences are the catalogue's — the field's hint and the Home page's
//! way in to the hosts — so the Serbian picture needs the Serbian translator,
//! which is one process-wide value. So this module lives in the `language`
//! binary and holds [`crate::language`]'s lock, the rule that group's own
//! header states.
//!
//! ## How they are taken
//!
//! ```text
//! EMUTERRA_HOST_FINDING_CAPTURE_DIR=target/screenshots/host-finding \
//!   cargo test -p emuterra-ui --test language host_finding -- --exact
//! ```
//!
//! With the variable unset the same test still paints both scenes and asserts
//! what each one shows, so the gate runs the code path even where no picture
//! is owed.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome;
use emuterra_ui::TerminalApp;

/// The narrow window the laptop makes: the size where the sidebar is
/// **closed** and the Home page has to offer the way in.
const SIZE: (u32, u32) = (800, 600);

/// `(name, language)`, one picture each.
const SCENES: [(&str, &str); 2] = [("host-finding-en", "en"), ("host-finding-sr", "sr-Latn")];

/// The hosts the window holds — enough that the list is a list.
fn host_names() -> Vec<String> {
    (0..50).map(|i| format!("web-{i}")).collect()
}

/// A window with the hosts, its sidebar open and the Home tab on.
fn a_window() -> (Settings, TerminalApp) {
    let s = Settings::default();
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&s);
    let metrics = RenderMetrics::from_settings_and_font(&s, &faces.terminal);
    let mut app = TerminalApp::with_session(
        "host-finding",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 80, 24).expect("a local shell"),
        metrics,
        faces,
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(chrome::session_tree(&host_names(), None), "host-finding");
    // The Home tab is the first one, and it is what the window shows.
    app.select_tab(0);
    (s, app)
}

/// The scene as pixels: the window's own painted frame through the CPU renderer.
fn picture(s: &Settings, app: &mut TerminalApp, size: (u32, u32)) -> Vec<u8> {
    let painted = app.paint_frame(size);
    // The Home tab is **over** the terminal band, and no session is on it, so
    // the grid behind it is an empty one — the picture is the chrome.
    let grid = emuterra_termcore::Grid::new(80, 24);
    let snapshot = emuterra_termcore::Snapshot::of(&grid);
    let metrics = RenderMetrics::from_settings(s);
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(s);
    let mut renderer = SoftwareRenderer::new(metrics, faces.clone());
    renderer.set_ui_faces(faces.ui.clone(), faces.ui_strong.clone());
    let frame = SoftwareFrame {
        size,
        origin: painted.origin,
        background: painted.background,
        cursor_rects: &[],
    };
    let fb = renderer.render_window(&snapshot, &frame, &painted);
    fb.rgba.clone()
}

#[test]
fn host_finding() {
    let _language = crate::language::hold();
    let out = std::env::var("EMUTERRA_HOST_FINDING_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    let mut report = String::from(
        "The host-finding surfaces, painted offscreen by the product's own painter and\n\
         CPU renderer at 800x600, in both catalogues. The words are the catalogue's\n\
         own, and the bands are the frame's own.\n\n",
    );
    for (name, language) in SCENES {
        let _installed = _language.install(Translator::for_language(language));
        let (s, mut app) = a_window();

        // --- the closed sidebar: the Home page offers the way in -------------
        app.toggle_sidebar();
        app.refresh_hits(SIZE);
        let painted = app.paint_frame(SIZE);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        let map = app.hit_map();
        let show_hosts = map
            .home_show_hosts
            .as_ref()
            .expect("the closed Home page offers the hosts");
        assert!(
            show_hosts.band.w > 0.0 && show_hosts.band.h > 0.0,
            "{name}: the action has no band: {:?}",
            show_hosts.band
        );
        assert!(
            texts
                .iter()
                .any(|t| t.contains(&show_hosts_label(language))),
            "{name}: the action is not drawn: {texts:?}"
        );
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("double-click one in the sidebar")
                    || t.contains("dvokliknite jedan u bočnoj traci")),
            "{name}: the closed Home page still promises a double-click: {texts:?}"
        );
        report.push_str(&format!(
            "{name} — {language}, {SIZE:?}\n  \
             the way in to the hosts: {:?} at x={:.1} y={:.1} w={:.1} h={:.1}\n  \
             the words: {:?}\n\n",
            show_hosts.hit,
            show_hosts.band.x,
            show_hosts.band.y,
            show_hosts.band.w,
            show_hosts.band.h,
            texts,
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, SIZE);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}.ppm")),
                SIZE.0,
                SIZE.1,
                &rgba,
            )
            .expect("the picture is written");
        }
    }
    if let Some(dir) = out.as_ref() {
        // One trailing newline: the record is a tracked file, and `git diff
        // --check` refuses a blank line at its end.
        let record = format!("{}\n", report.trim_end());
        std::fs::write(dir.join("labels.txt"), record).expect("the record is written");
    } else {
        println!("{report}");
    }
}

/// The label of the Home page's way in to the hosts, in the language of the
/// scene — read from the catalogue, not written a second time.
fn show_hosts_label(language: &str) -> String {
    Translator::for_language(language).t("home.show-hosts")
}

// -- the sidebar's one search box -------------------------------

/// Fictional hosts with RFC 5737 addresses, in two folders.
fn searchable_window() -> (Settings, TerminalApp) {
    let s = Settings::default();
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&s);
    let metrics = RenderMetrics::from_settings_and_font(&s, &faces.terminal);
    let folder = |label: &str| chrome::TreeRow {
        depth: 0,
        label: label.into(),
        kind: chrome::RowKind::Folder { expanded: true },
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    let host = |label: &str| chrome::TreeRow {
        depth: 1,
        label: label.into(),
        kind: chrome::RowKind::Session,
        connected: false,
        icon: None,
        badges: Vec::new(),
        tags: Vec::new(),
    };
    let hosts = [
        ("web-1", "192.0.2.1", "PROD"),
        ("web-2", "192.0.2.3", "PROD"),
        ("db-1", "192.0.2.2", "PROD"),
        ("st-web", "198.51.100.5", "STAGE"),
        ("st-db", "198.51.100.6", "STAGE"),
    ];
    let mut rows = vec![folder("PROD")];
    let mut facts = Vec::new();
    for (alias, address, group) in hosts {
        if group == "STAGE" && rows.iter().all(|r| r.label != "STAGE") {
            rows.push(folder("STAGE"));
        }
        rows.push(host(alias));
        facts.push(emuterra_session::filter::HostFacts {
            alias: alias.into(),
            user: "root".into(),
            group: group.into(),
            port: "22".into(),
            hostname: address.into(),
            tags: Vec::new(),
        });
    }
    let mut app = TerminalApp::with_session(
        "search",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 80, 24).expect("a local shell"),
        metrics,
        faces,
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(rows, "search")
    .with_host_facts(facts);
    app.select_tab(0);
    (s, app)
}

/// The three pictures of the box: by address, by name, and the *Connect to …*
/// row. With the variable unset the test still types each text and asserts the
/// rows, so the gate runs the path where no picture is owed.
///
/// ```text
/// EMUTERRA_SIDEBAR_SEARCH_CAPTURE_DIR=target/screenshots/sidebar-search \
///   cargo test -p emuterra-ui --test language sidebar_search_pictures -- --exact
/// ```
#[test]
fn sidebar_search_pictures() {
    let _language = crate::language::hold();
    let _installed = _language.install(Translator::for_language("en"));
    let out = std::env::var("EMUTERRA_SIDEBAR_SEARCH_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    const WINDOW: (u32, u32) = (1400, 640);
    let scenes: [(&str, &str, &[&str]); 3] = [
        ("search-by-address", "192.0.2.1", &["web-1"]),
        ("search-by-name", "web", &["web-1", "web-2", "st-web"]),
        (
            "search-connect-row",
            "root@198.51.100.77:2222",
            &["root@198.51.100.77:2222"],
        ),
    ];
    for (name, text, expected) in scenes {
        let (s, mut app) = searchable_window();
        app.focus_search_box();
        for c in text.chars() {
            assert!(app.filter_press(emuterra_termcore::Key {
                code: emuterra_termcore::KeyCode::Char(c),
                shift: false,
                ctrl: false,
                alt: false,
            }));
        }
        let shown: Vec<String> = app.tree().iter().map(|r| r.label.clone()).collect();
        assert_eq!(shown, expected, "{name}: the rows of {text:?}");
        app.refresh_hits(WINDOW);
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, WINDOW);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}.ppm")),
                WINDOW.0,
                WINDOW.1,
                &rgba,
            )
            .expect("the picture is written");
        }
    }
}
