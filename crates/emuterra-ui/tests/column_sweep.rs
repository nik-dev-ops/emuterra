//! The column sweep: no clipped text and no layout jump from **80 to 400 columns**.
//!
//! ## What this file is for
//!
//! The window's chrome is a **pure function** of the window's size: [`chrome::layout`]
//! takes the size in pixels and the config and answers the bands, and [`chrome::paint`]
//! draws into them. There is no display server in either call, so a sweep over a
//! thousand window sizes costs nothing but arithmetic — and this file is that sweep.
//!
//! Until now the only thing that held the layout down was `tests/layout_shell.rs`, which
//! asserts **seventeen** things about **six** window sizes (including the two degenerate
//! ones, `320x240` and `1x1`). Six sizes are not a range: between them the layout can do
//! anything it likes, and "the layout is right at 816x639" says nothing about the width
//! a person actually has. This file is the same discipline — the numbers are written out,
//! the claims are about geometry and not about pixels — over a **range of column counts**.
//!
//! **Two scenes** are swept: the window with a **session** in it, and the window on its
//! **Home** page. The Home page is drawn over the terminal band and it is the page with
//! the most text in it (the host count, the config path, the quick-connect line, the
//! button and the first-run steps), and the narrow end of the sweep is where its lines
//! are tightest.
//!
//! ## How the window's width is derived — and why it is not derived here
//!
//! The sweep is over the **terminal's column count** (80…400), because that is what a
//! person means by "my terminal is 120 columns". The width that goes with a column count
//! is not a formula: it is the chrome's own arithmetic, and this file **asks**
//! [`chrome::layout`] for it rather than re-implementing it.
//!
//! The step is: ask the layout for the terminal band at a candidate width; the grid's
//! column count is the terminal band's width divided by the cell's width — the **same**
//! arithmetic the window uses (`app::grid_size` over the terminal band); and the width
//! is then moved by the difference between the wanted and the achieved column count,
//! **in cells**. A sweep that re-implemented the arithmetic would test the copy and not
//! the product, and the copy would keep passing after the product changed.
//!
//! The cell's width comes from [`RenderMetrics::from_settings_and_font`] over the face
//! the program actually resolves (`fonts::resolve_faces`), so it is a **measurement** and
//! not a guess: a sweep built on a guessed cell width would sweep a range of columns the
//! program never has.
//!
//! ## What "clipped" means here, and which of the two the sweep fails on
//!
//! The painter **ellipsizes** a label that does not fit — `Measurer::ellipsize` — and an
//! ellipsis is the window's own answer to "there is no room", not a defect. So this
//! sweep does **not** fail on "an ellipsis was drawn".
//!
//! It fails on the three things that are defects:
//!
//! 1. **A label drawn outside the band it belongs to.** Every label the painter pushes
//!    is measured with the **chrome's own** measurer (`Measurer::width`, the same face
//!    and the same size the painter used) and has to fit inside the band it was drawn
//!    in — the band that contains the label's own origin. A label that runs past the
//!    edge of its band is drawn over whatever is next to it, and that is text that
//!    cannot be read.
//! 2. **A label whose text cannot be read at all** — an empty string, or a string that
//!    is nothing but an ellipsis. The window's own rule is that a label with no room is
//!    empty rather than a single glyph hanging off the edge
//!    (`Measurer::ellipsize`'s own doc), so an empty label is *the product's answer* and
//!    not a defect; what is a defect is a label that claims to say something and says
//!    nothing a person can read.
//! 3. **Two labels drawn over one another.** Text over text is the other way a person
//!    cannot read: the two runs share their pixels and neither of them is legible. The
//!    labels of **one** band are the ones that can meet — the menu bar's entries, the
//!    toolbar's buttons, the tree's rows, the status bar's two ends — and two labels
//!    whose line boxes overlap vertically must not overlap horizontally either.
//!
//! And on the **bands** themselves: no two of them may overlap, because a band drawn over
//! another is a window whose text is drawn over text. The **splitter** is the one
//! exception and it is not an exception to the rule but a **rule of its own**: it is
//! *centred on the sidebar's right edge*, so half of it is over the sidebar and half over
//! the terminal column, on purpose.
//!
//! ## The layout jump
//!
//! The criterion says "no clipped text **and** no layout jump from 80 to 400 columns".
//! A jump is a band that appears, disappears, moves or shrinks while the window grows by
//! one column: the sidebar vanishing at some width, the terminal losing a band, a button
//! moving by a whole cell. This file asserts that every band keeps its identity and its
//! place, that no band's width ever decreases, and that the terminal's band grows by
//! exactly **one cell** per column — the arithmetic that says "the window grew, and only
//! the grid grew with it".
//!
//! ## What is not here
//!
//! No pixels. `ci/gui-demo.sh` and the gallery own the picture; this file owns the
//! geometry, and it owns it over a range.

use emuterra_termgpu::image::ImageId;
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome::{
    self, layout, paint, ChromeConfig, ChromeState, Layout, RowKind, SessionKind, SideTab,
    StatusStrip, Tab, TreeRow,
};

/// The window's height, in pixels.
///
/// The height does not change across the sweep: the criterion is about the **width**
/// (the column count), and a height that moved with it would sweep two variables at
/// once. `744` is the height of a `1904x744` window — a laptop's screen at 100 % — and
/// the height of the shipped gallery's window.
const HEIGHT: u32 = 744;

/// The column counts the sweep covers.
const FIRST_COLUMNS: u16 = 80;
const LAST_COLUMNS: u16 = 400;

/// How far a label may stick out of its band, in pixels.
///
/// A rounding error, and not a margin: the painter ellipsizes to a room computed in
/// `f32`, and the band it is compared with is computed in `f32` too, so the two can
/// disagree by the last bit of a pixel. A whole pixel of slack is more than that and
/// less than a glyph.
const EPSILON: f32 = 1.0;

/// A scene: the window's own chrome, with the contents a person has.
///
/// The same shape as `tests/layout_shell.rs`'s — the menu bar's seven names, the
/// toolbar's buttons, a tree with a folder and a host, a tab, and a status strip with
/// something on it — because a sweep over an **empty** window proves that nothing is
/// drawn and therefore nothing is cut, which is a vacuous claim.
struct Scene {
    cfg: ChromeConfig,
    menu: Vec<String>,
    toolbar: Vec<emuterra_ui::chrome::ToolbarButton>,
    tabs: Vec<Tab>,
    tree: Vec<TreeRow>,
    status: StatusStrip,
    /// The Home page, when the window is showing it.
    home: Option<chrome::HomeContent<'static>>,
}

impl Scene {
    fn new(cfg: ChromeConfig) -> Self {
        Self {
            cfg,
            menu: chrome::MENU_ITEMS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            toolbar: chrome::toolbar_buttons(),
            tabs: vec![Tab {
                title: "web-1-worker".into(),
                color: None,
                active: true,
                kind: SessionKind::Remote,
                connected: true,
                home: false,
                broadcast: false,
                agent: false,
            }],
            tree: vec![
                TreeRow {
                    depth: 0,
                    label: "PROD (22)".into(),
                    kind: RowKind::Folder { expanded: true },
                    connected: false,
                    icon: None,
                    badges: Vec::new(),
                    tags: Vec::new(),
                },
                TreeRow {
                    depth: 1,
                    // A name **long enough to be cut**: the sidebar is a fixed width
                    // whatever the window is, so this row is ellipsized at every column
                    // count in the sweep. It is here so the sweep exercises the
                    // ellipsize path and not only the "it fitted" path — a cut label
                    // that is still inside its band and still readable is the claim.
                    label:
                        "prod-geo3-eu-west-1-a-very-long-host-name-that-does-not-fit-in-the-sidebar"
                            .into(),
                    kind: RowKind::Session,
                    connected: true,
                    icon: None,
                    badges: Vec::new(),
                    tags: Vec::new(),
                },
            ],
            status: StatusStrip {
                has_details: false,
                latency_ms: None,
                legacy: None,
                tunnels: 0,
                recording: None,
                focused: false,
                serial: None,
                connected: Some(true),
                endpoint: "198.51.100.47:22".into(),
                user: "root".into(),
                history: Some(12),
                note: String::new(),
                broadcast: None,
                mcp_call: None,
                time: "12:34:56".into(),
                hover_url: None,
                path: None,
            },
            home: None,
        }
    }

    /// The same window, on the **Home** tab: the start page is drawn over the terminal
    /// band, and it is the page with the most text in it — the host count, the config
    /// path, the quick-connect line, the button and the **first-run steps**. It is swept
    /// too, because the page is drawn over the band that grows with the column count,
    /// and the narrow end of the sweep (80 columns) is where its lines are tightest.
    fn on_home(mut self) -> Self {
        self.tabs.insert(
            0,
            Tab {
                title: String::new(),
                color: None,
                active: true,
                kind: SessionKind::Local,
                connected: false,
                home: true,
                broadcast: false,
                agent: false,
            },
        );
        for t in self.tabs.iter_mut().skip(1) {
            t.active = false;
        }
        self.home = Some(chrome::HomeContent {
            hosts: 22,
            config_path: Some("~/.ssh/config"),
            quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
            onboarding: &emuterra_ui::onboarding::ONBOARDING_STEPS,
            recent_connections: &[],
            recent_enabled: true,
        });
        self
    }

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
            dividers: &[],
            pane_bands: &[],
            menu: &self.menu,
            toolbar: &self.toolbar,
            tabs: &self.tabs,

            shell_choice_labels: &[],
            shell_choice_selected: 0,
            shell_choice_open: false,
            tree: &self.tree,
            uncollapsed: &self.tree,
            sessions_empty: None,
            selected_row: None,
            status: self.status.clone(),
            sidebar_search: None,
            overlay: &[],
            context: None,
            menu_bar: None,
            tooltip: None,
            hovered: None,
            pressed: None,
            side_tab: SideTab::Sessions,
            scrollbar: chrome::Scrollbar::default(),
            home: self.home,
            search: None,
            modal: None,
            // The SFTP pane is **not** drawn in this test — the column sweep
            // measures the window's bands, and the pane is a band of its own
            // that is empty here.
            sftp: None,
            tunnels: None,
            macros: None,
            tab_scroll: 0,
            tiles: None,
            settings_page: None,
            files_page: None,
            sidebar_filter: None,
            transfer_line: None,
        }
    }
}

/// The bands of the window, one per name.
///
/// The **splitter is not in this list**, and that is not an oversight: the splitter is
/// **centred on the sidebar's right edge**, so half of it is over the sidebar and half
/// over the terminal column, and a band that overlaps its neighbours on purpose is not a
/// band that overlaps by accident. `tests/layout_shell.rs` leaves it out for the same
/// reason, and this file follows it rather than inventing a second rule.
fn bands(l: &Layout) -> Vec<(&'static str, chrome::Band)> {
    vec![
        ("menu_bar", l.menu_bar),
        ("toolbar", l.toolbar),
        ("side_tabs", l.side_tabs),
        ("sidebar_header", l.quick_connect),
        ("sidebar", l.sidebar),
        ("tab_bar", l.tab_bar),
        ("status_bar", l.status_bar),
        ("terminal", l.terminal),
    ]
}

/// Whether two bands overlap.
fn overlaps(a: &chrome::Band, b: &chrome::Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The cell's width, in pixels — the **real** one.
///
/// [`RenderMetrics::from_settings_and_font`] over the face the program resolves, so the
/// column count in this sweep is the column count a person with these settings gets.
fn cell_width(settings: &emuterra_session::Settings, faces: &emuterra_termgpu::Faces) -> f32 {
    RenderMetrics::from_settings_and_font(settings, &faces.terminal).cell_width
}

/// The window's width that gives exactly `columns` columns, and the layout at it.
///
/// ## The step, and why it asks the layout
///
/// The grid's column count at a width is the terminal band's width divided by the
/// cell's width — the
/// arithmetic the window itself uses (`app::grid_size` over the terminal band of
/// `chrome::layout`). This function does not re-implement it: it **asks** the layout for
/// the terminal band and moves the width by the difference between the wanted and the
/// achieved column count, in cells. A copy of the arithmetic would keep passing after
/// the product changed, which is the whole reason this file exists.
fn width_for(columns: u16, cfg: &ChromeConfig, cell: f32, height: u32) -> (u32, Layout) {
    // A first guess: the grid, plus a generous allowance for the chrome around it.
    // It is only a starting point — the loop below is what finds the width.
    let mut w = (f32::from(columns) * cell + 600.0).ceil() as u32;
    for _ in 0..64 {
        let l = layout((w, height), cfg);
        let got = (l.terminal.w / cell).floor() as i32;
        if got == i32::from(columns) {
            return (w, l);
        }
        let next = (w as f32 + (f32::from(columns) - got as f32) * cell).round();
        let next = if next.is_finite() && next > 1.0 {
            next as u32
        } else {
            w
        };
        if next == w {
            // No progress: the width cannot be moved, and the caller's assertion says so
            // with a sentence rather than with a hang.
            return (w, l);
        }
        w = next;
    }
    let l = layout((w, height), cfg);
    (w, l)
}

/// The face the chrome's labels are drawn in, and the one the grid's cells are measured
/// with — the program's own, resolved once.
fn faces(settings: &emuterra_session::Settings) -> emuterra_termgpu::Faces {
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(settings);
    faces
}

/// The labels the painter drew, with the width of each measured by the **chrome's own**
/// measurer at the label's own size.
///
/// A width measured with another face, or at another size, is a number about a label
/// that was not drawn.
fn drawn_labels(
    scene: &Scene,
    l: &Layout,
    faces: &emuterra_termgpu::Faces,
) -> Vec<(f32, f32, String, f32)> {
    let map = chrome::hit_map(&faces.ui, l, &scene.cfg, &scene.state(), 0.0);
    let mut resolver = |_id: emuterra_ui::icons::IconId, _px: u32| ImageId::from_slot(1);
    let chrome = paint(
        &faces.ui,
        &mut resolver,
        l,
        &scene.cfg,
        &scene.state(),
        &map,
    );
    chrome
        .labels
        .iter()
        .map(|label| {
            let m = chrome::Measurer::new(&faces.ui, label.px);
            (label.x, label.y, label.text.clone(), m.width(&label.text))
        })
        .collect()
}

/// The band a label was drawn in: the **smallest** band that contains the label's own
/// origin.
///
/// The smallest, because the bands nest in places (the quick-connect field is inside the
/// sidebar's column, the tab strip is beside the sidebar) and the band a label belongs
/// to is the one it was drawn for, not the biggest one that happens to contain it.
fn band_of(l: &Layout, x: f32, y: f32) -> Option<(&'static str, chrome::Band)> {
    bands(l)
        .into_iter()
        .filter(|(_, b)| !b.is_empty() && x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)
        .min_by(|(_, a), (_, b)| {
            (a.w * a.h)
                .partial_cmp(&(b.w * b.h))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// Whether a label of `width` pixels, drawn at `x`, fits inside `band`.
///
/// The band's **right** edge is the one that matters: a label that starts left of its
/// band is drawn over the band beside it, and a label that runs past the right edge is
/// drawn over whatever is next — and both are text a person cannot read.
fn label_fits(band: &chrome::Band, x: f32, width: f32) -> bool {
    x >= band.x - EPSILON && x + width <= band.x + band.w + EPSILON
}

/// Whether a label's text is something a person can read.
///
/// The window's own rule is that a label with no room is **empty** rather than a lone
/// ellipsis (`Measurer::ellipsize`'s own doc), so an empty label is the product's answer
/// and not a defect. What is a defect is a label that is nothing but an ellipsis: it
/// says that something was cut without saying what.
fn label_is_readable(text: &str) -> bool {
    !text.replace('…', "").trim().is_empty()
}

// ── the sweep ──────────────────────────────────────────────────────────────────

/// The criterion: **no band overlaps and no label is cut**, from 80 to 400 columns.
///
/// The three claims, in the order they are checked:
///
/// 1. the width the sweep found gives **exactly** the column count it was asked for —
///    otherwise the sweep is over a range of columns the program does not have;
/// 2. no two bands overlap — the bands are the window's own, and a band that is drawn
///    over another is a window whose text is drawn over text;
/// 3. every label the painter drew is **inside the band it belongs to** and **says
///    something a person can read**.
#[test]
fn no_band_overlaps_and_no_label_is_cut_from_80_to_400_columns() {
    let settings = emuterra_session::Settings::default();
    let faces = faces(&settings);
    let cell = cell_width(&settings, &faces);
    let cfg = ChromeConfig::from_settings(&settings);

    // The window with a session, and the window on its **Home** page: the page is drawn
    // over the terminal band and it is the page with the most text in it.
    for scene in [Scene::new(cfg.clone()), Scene::new(cfg.clone()).on_home()] {
        sweep_one(&scene, &faces, cell);
    }
}

/// The sweep of one scene: every column count from 80 to 400.
fn sweep_one(scene: &Scene, faces: &emuterra_termgpu::Faces, cell: f32) {
    for columns in FIRST_COLUMNS..=LAST_COLUMNS {
        let (w, l) = width_for(columns, &scene.cfg, cell, HEIGHT);

        let got = (l.terminal.w / cell).floor() as i32;
        assert_eq!(
            got,
            i32::from(columns),
            "a window of {w} px gives {got} columns, not {columns}"
        );

        // 2. no two bands overlap.
        let all = bands(&l);
        for (i, (an, a)) in all.iter().enumerate() {
            for (bn, b) in all.iter().skip(i + 1) {
                assert!(
                    !overlaps(a, b),
                    "the {an} and the {bn} bands overlap at {columns} columns \
                     (a window of {w} px): {a:?} and {b:?}"
                );
            }
        }

        // 3. every label is inside its band, and says something.
        let labels = drawn_labels(scene, &l, faces);
        assert!(
            !labels.is_empty(),
            "the window at {columns} columns (a window of {w} px) drew no label at all, \
             so nothing in it could be checked"
        );
        for (x, y, text, width) in &labels {
            let Some((name, band)) = band_of(&l, *x, *y) else {
                panic!(
                    "the label {text:?} at ({x}, {y}) is outside every band at \
                     {columns} columns (a window of {w} px): {}",
                    l.describe()
                );
            };
            assert!(
                label_fits(&band, *x, *width),
                "the label {text:?} at ({x}, {y}) does not fit the {name} band at \
                 {band:?} ({columns} columns, a window of {w} px): it runs to {}",
                x + width
            );
            assert!(
                label_is_readable(text),
                "the label at ({x}, {y}) in the {name} band is {text:?}, which says \
                 nothing a person can read ({columns} columns)"
            );
        }

        // 4. no two labels are drawn over one another.
        //
        // Text over text is the other way a person cannot read: the two runs share
        // their pixels and neither of them is legible. The labels of **one** band are
        // the ones that can meet — the menu bar's entries, the toolbar's buttons, the
        // tree's rows, the status bar's two ends — and two labels whose line boxes
        // overlap vertically must not overlap horizontally either.
        let line = chrome::Measurer::new(&faces.ui, scene.cfg.font_px).line_height();
        for (i, (xi, yi, ti, wi)) in labels.iter().enumerate() {
            for (xj, yj, tj, wj) in labels.iter().skip(i + 1) {
                if (*yi - *yj).abs() >= line {
                    continue;
                }
                let overlap_x = *xi < *xj + *wj && *xj < *xi + *wi;
                assert!(
                    !overlap_x,
                    "the labels {ti:?} and {tj:?} are drawn over one another in the \
                     {columns} columns window of {w} px: {ti:?} runs from {xi} to {} and \
                     {tj:?} from {xj} to {}",
                    xi + wi,
                    xj + wj
                );
            }
        }
    }
}

/// The **control**: the two checks above are able to fail.
///
/// A sweep that cannot fail is a sweep that proves nothing, and the way to know that a
/// check bites is to hand it a label it has to reject. The three rejected cases are the
/// three defects the criterion names: a label that runs past its band, a label that
/// starts left of it, and a label that says nothing.
#[test]
fn the_two_checks_reject_a_label_that_is_cut() {
    let band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 100.0,
        h: 20.0,
    };
    // A label that fits.
    assert!(label_fits(&band, 10.0, 80.0));
    // One that runs past the right edge.
    assert!(!label_fits(&band, 10.0, 120.0));
    // One that starts left of the band.
    assert!(!label_fits(&band, -5.0, 10.0));
    // A label that says something, and one that says nothing.
    assert!(label_is_readable("PROD (22)"));
    assert!(label_is_readable("prod-geo3-…"));
    assert!(!label_is_readable(""));
    assert!(!label_is_readable("…"));
}

/// The other half of the criterion: **no layout jump** from 80 to 400 columns.
///
/// A jump is a band that appears, disappears, moves or shrinks while the window grows
/// by one column. The window's own arithmetic says the grid grows by one cell and
/// nothing else moves, and this is the test that says so.
#[test]
fn the_layout_does_not_jump_from_80_to_400_columns() {
    let settings = emuterra_session::Settings::default();
    let faces = faces(&settings);
    let cell = cell_width(&settings, &faces);
    let cfg = ChromeConfig::from_settings(&settings);
    let scene = Scene::new(cfg);

    let mut previous: Option<(u32, Layout)> = None;
    for columns in FIRST_COLUMNS..=LAST_COLUMNS {
        let (w, l) = width_for(columns, &scene.cfg, cell, HEIGHT);
        if let Some((pw, p)) = previous {
            let pb = bands(&p);
            let cb = bands(&l);
            assert_eq!(
                pb.len(),
                cb.len(),
                "the number of bands changed at {columns} columns"
            );
            for ((pn, pband), (cn, cband)) in pb.iter().zip(cb.iter()) {
                assert_eq!(pn, cn, "the bands are not the same bands any more");
                assert_eq!(
                    pband.is_empty(),
                    cband.is_empty(),
                    "the {pn} band appeared or vanished between {pw} px and {w} px \
                     ({columns} columns)"
                );
                assert!(
                    cband.w >= pband.w - EPSILON,
                    "the {pn} band got narrower from {pw} px to {w} px ({columns} \
                     columns): {pband:?} and {cband:?}"
                );
                assert!(
                    (cband.x - pband.x).abs() <= EPSILON,
                    "the {pn} band moved from x={} to x={} between {pw} px and {w} px \
                     ({columns} columns)",
                    pband.x,
                    cband.x
                );
            }
            // The grid is the only thing that grows, and it grows by one cell.
            let grew = l.terminal.w - p.terminal.w;
            assert!(
                (grew - cell).abs() <= EPSILON,
                "the terminal band grew by {grew} px for one more column at {columns} \
                 columns, and one cell is {cell} px"
            );
        }
        previous = Some((w, l));
    }
}

/// The width the sweep uses is the chrome's own, not a formula written in the test.
///
/// The claim is that the column count a person gets **is** the column count the sweep
/// swept: the width is found by asking [`chrome::layout`] for the terminal band and
/// moving the width by the difference in cells, and the column count is then read back
/// out of the same band the window's own `app::grid_size` reads it out of.
#[test]
fn the_width_of_each_column_count_comes_from_the_chrome_and_not_from_a_formula() {
    let settings = emuterra_session::Settings::default();
    let faces = faces(&settings);
    let cell = cell_width(&settings, &faces);
    let cfg = ChromeConfig::from_settings(&settings);
    let scene = Scene::new(cfg);

    for columns in [FIRST_COLUMNS, 120, 200, 300, LAST_COLUMNS] {
        let (w, l) = width_for(columns, &scene.cfg, cell, HEIGHT);
        // The window's own arithmetic: `app::grid_size` over the terminal band.
        let (cols, _rows) = emuterra_ui::app::grid_size(
            l.terminal.w as u32,
            l.terminal.h as u32,
            &RenderMetrics::from_settings_and_font(&settings, &faces.terminal),
        );
        assert_eq!(
            cols, columns,
            "the window of {w} px holds {cols} columns, not {columns}"
        );
        // And the grid is inside the window, with the chrome's own padding around it.
        assert!(l.terminal.x >= 0.0 && l.terminal.x + l.terminal.w <= l.window.w + EPSILON);
    }
}
