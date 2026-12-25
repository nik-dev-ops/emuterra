//! The remote path says **which host** it is on, painted offscreen in both catalogues.
//!
//! ## What a picture here is
//!
//! The frame is the **product's own description of the chrome**
//! ([`TerminalApp::paint_frame`]) drawn by the **product's own CPU renderer**
//! ([`SoftwareRenderer::render_window`]) and written with
//! [`emuterra_ui::capture::write_ppm`].
//!
//! ## What the two scenes are
//!
//! * the **Files page** — the remote path bar with the host's **alias** in
//!   front of the folder (`demo:/srv/log`);
//! * the **sidebar's SFTP pane** — the same claim in the pane's own path row.
//!
//! ## Why this file installs a catalogue
//!
//! The words around the path are the catalogue's, so the Serbian picture needs
//! the Serbian translator, which is one process-wide value. So this module
//! lives in the `language` binary and holds [`crate::language`]'s lock.
//!
//! ## How they are taken
//!
//! ```text
//! EMUTERRA_REMOTE_ALIAS_CAPTURE_DIR=target/screenshots/remote-alias \
//!   cargo test -p emuterra-ui --test language remote_alias_pictures -- --exact
//! ```

use emuterra_core::sftp::{DirectoryLister, RemoteEntry, RemoteFiles, RemoteListing, SftpFault};
use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome;
use emuterra_ui::TerminalApp;

/// The size the no-scroll rule is written at.
const SIZE: (u32, u32) = (1169, 635);

/// The **alias** of the host the remote side belongs to.
const ALIAS: &str = "demo";
/// The **folder** the remote side is in.
const FOLDER: &str = "/srv/log";

/// `(name, language)`, one picture each.
const SCENES: [(&str, &str); 2] = [("remote-alias-en", "en"), ("remote-alias-sr", "sr-Latn")];

/// A remote side that lists an empty directory and refuses every operation.
///
/// The picture is about the **path row**, and a lister that answered with
/// files would only make the capture slower.
struct OneListing;

impl DirectoryLister for OneListing {
    fn list(&mut self, _path: &str) -> Result<RemoteListing, SftpFault> {
        Ok(RemoteListing {
            entries: Vec::new(),
            truncated: false,
        })
    }
}

impl RemoteFiles for OneListing {
    fn mkdir(&mut self, _path: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the capture's remote side makes no folders".into(),
        ))
    }

    fn rename(&mut self, _old: &str, _new: &str) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the capture's remote side renames nothing".into(),
        ))
    }

    fn remove(&mut self, _path: &str, _is_directory: bool) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the capture's remote side removes nothing".into(),
        ))
    }

    fn set_permissions(&mut self, _path: &str, _permissions: u32) -> Result<(), SftpFault> {
        Err(SftpFault::Other(
            "the capture's remote side sets no permissions".into(),
        ))
    }

    fn stat(&mut self, _path: &str) -> Result<RemoteEntry, SftpFault> {
        Err(SftpFault::Other(
            "the capture's remote side stats nothing".into(),
        ))
    }
}

/// The window the pictures belong to — a headless one, with the bundled font.
fn a_window() -> (Settings, TerminalApp) {
    let settings = Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let app = TerminalApp::new(
        "remote-alias",
        std::ffi::OsString::from("/bin/sh"),
        RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&settings),
    );
    (settings, app)
}

/// The scene as pixels: the window's own painted frame through the CPU renderer.
fn picture(s: &Settings, app: &mut TerminalApp, size: (u32, u32)) -> Vec<u8> {
    let painted = app.paint_frame(size);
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

/// The **Files page** and the **sidebar's SFTP pane**, in both catalogues.
#[test]
fn remote_alias_pictures() {
    let _language = crate::language::hold();
    let out = std::env::var("EMUTERRA_REMOTE_ALIAS_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    let mut report = String::from(
        "The remote path with the host's alias in front of it, painted offscreen by the\n\
         product's own painter and CPU renderer at 1169x635, in both catalogues: the\n\
         Files page's remote path bar and the sidebar's SFTP path row.\n\n",
    );
    for (name, language) in SCENES {
        let _installed = _language.install(Translator::for_language(language));
        let (s, mut app) = a_window();

        // --- the Files page: the remote path bar ---------------------------
        app.open_files_tab();
        {
            let tab = app.files_tab_mut().expect("the Files tab");
            // The remote side's **identity** and the folder it is in: the page's
            // remote location is `demo:/srv/log`.
            tab.remote_alias = Some(ALIAS.to_string());
            tab.remote_path = FOLDER.to_string();
            tab.remote_available = true;
            tab.remote.set_entries(vec![
                emuterra_ui::file_pane::Entry::file("nginx.log").with_size(2048),
                emuterra_ui::file_pane::Entry::file("archive").with_size(0),
            ]);
            // The **local** pane shows the repository's own fiction and not the
            // machine's home: a capture never carries a private tree.
            tab.local_path = std::path::PathBuf::from("/home/person");
            tab.local.set_entries(vec![
                emuterra_ui::file_pane::Entry::file("notes.txt").with_size(512),
                emuterra_ui::file_pane::Entry::file("pictures").with_size(0),
            ]);
            // And the **offer** of the last run's journal is not in the picture.
            tab.offer.clear();
        }
        app.refresh_hits(SIZE);
        let painted = app.paint_frame(SIZE);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(
            texts.iter().any(|text| *text == format!("{ALIAS}:")),
            "{name}: the Files page does not draw the alias: {texts:?}"
        );
        assert!(
            texts.contains(&FOLDER),
            "{name}: the Files page does not draw the folder (one text in the path box; \
             it was the breadcrumb's last crumb): {texts:?}"
        );
        report.push_str(&format!(
            "{name} — the Files page, {language}, {SIZE:?}\n  the path bar: {texts:?}\n\n",
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, SIZE);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}-files-page.ppm")),
                SIZE.0,
                SIZE.1,
                &rgba,
            )
            .expect("the picture is written");
        }

        // --- the sidebar's SFTP pane: the path row -------------------------
        app.open_sftp_pane_with(Box::new(OneListing), Some(ALIAS.to_string()));
        if let Some(pane) = app.sftp_pane_mut() {
            pane.open(FOLDER);
        }
        // The browser lives in the sidebar's **SFTP** tab, and the tab is what
        // puts it on the screen.
        app.refresh_hits(SIZE);
        let (x, y) = {
            let map = app.hit_map();
            let spot = map
                .side_tabs
                .iter()
                .find(|spot| spot.hit == chrome::Hit::SideTab(chrome::SideTab::Sftp))
                .expect("the SFTP side tab is on screen");
            (
                spot.band.x + spot.band.w * 0.5,
                spot.band.y + spot.band.h * 0.5,
            )
        };
        app.click_at(x, y);
        app.refresh_hits(SIZE);
        let painted = app.paint_frame(SIZE);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(
            texts.iter().any(|text| *text == format!("{ALIAS}:")),
            "{name}: the SFTP pane does not draw the alias: {texts:?}"
        );
        assert!(
            texts.contains(&FOLDER),
            "{name}: the SFTP pane does not draw the folder: {texts:?}"
        );
        report.push_str(&format!(
            "{name} — the SFTP pane, {language}, {SIZE:?}\n  the path row: {texts:?}\n\n",
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, SIZE);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}-sftp-pane.ppm")),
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
