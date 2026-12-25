//! The **selected row's icon cell** — the row's own selection colour, and no
//! tile behind the picture.
//!
//! ## What this file is for
//!
//! A selection is the **row's own highlight and the accent bar** — the same
//! everywhere — and a tile behind one picture is a second selection mark that
//! says something else.
//!
//! ## How the claim is checked
//!
//! In **pixels**: the window's own chrome is painted and drawn by the product's
//! **CPU renderer** ([`emuterra_termgpu::software::SoftwareRenderer`]), and the
//! cell of the selected row's picture is read out of the framebuffer. The cell
//! must carry the **row's selection colour** — the `Secondary` fill the
//! selected row's plate wears — and **not** the `surface_0` a tile would be.
//!
//! The picture is not drawn in this fixture (the resolver answers "no icon"),
//! so the cell is the row's own colour and nothing else: the tile is what the
//! claim is about.

use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};
use emuterra_ui::chrome::{
    hit_map, layout, paint, tree_marks, Band, ChromeConfig, ChromeState, RowKind, StatusStrip,
    TreeRow,
};
use emuterra_ui::icons::no_icons;

const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

/// The window the other fixtures use, so a row's band is the same rectangle.
const WINDOW: (u32, u32) = (1200, 800);

fn inter() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("Inter loads")
}

/// Two rows: a group and a saved session. The second one is the selected row.
fn a_tree() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: "Demo hosts".to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "Demo node".to_string(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

fn a_state(rows: &[TreeRow], selected: Option<usize>) -> ChromeState<'_> {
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
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu: &[],
        toolbar: &[],
        tabs: &[],
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: rows,
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: selected,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The framebuffer of the window with the tree drawn and `selected` chosen.
fn a_frame(selected: Option<usize>) -> (Framebuffer, ChromeConfig, Vec<TreeRow>, Vec<Band>) {
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font = inter();
    let rows = a_tree();
    let l = layout(WINDOW, &cfg);
    let state = a_state(&rows, selected);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut none = no_icons();
    let painted = paint(&font, &mut none, &l, &cfg, &state, &map);
    let bands: Vec<Band> = map.tree_rows.iter().map(|spot| spot.band).collect();

    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&settings);
    let mut renderer =
        SoftwareRenderer::new(RenderMetrics::from_settings(&settings), faces.clone());
    renderer.set_ui_faces(faces.ui.clone(), faces.ui_strong.clone());
    let grid = Grid::new(80, 24);
    let snap = Snapshot::of(&grid);
    let frame = SoftwareFrame {
        size: WINDOW,
        origin: (0.0, 0.0),
        background: painted.background,
        cursor_rects: &[],
    };
    let fb = renderer.render_window(&snap, &frame, &painted);
    (fb, cfg, rows, bands)
}

/// The colour of the pixel at the middle of `band`.
fn a_pixel(fb: &Framebuffer, band: Band) -> [u8; 4] {
    let x = (band.x + band.w * 0.5).round().max(0.0) as u32;
    let y = (band.y + band.h * 0.5).round().max(0.0) as u32;
    fb.pixel(x, y).unwrap_or_else(|| {
        panic!("the framebuffer has no pixel at {x},{y} — the window is {WINDOW:?}")
    })
}

#[test]
fn the_selected_row_draws_no_tile_behind_its_picture() {
    let (fb, cfg, rows, bands) = a_frame(Some(1));
    let selected = bands[1];
    let font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let marks = tree_marks(
        &m,
        &cfg,
        &layout(WINDOW, &cfg),
        &rows[1],
        selected.y,
        selected.h,
    );
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let pixel = a_pixel(&fb, marks.icon);

    assert_eq!(
        pixel,
        Framebuffer::bytes_of(tokens.btn2_fill),
        "the selected row's picture cell carries {:?}, and it must carry the row's \
         own selection colour — a selection is the row's highlight and the accent \
         bar, and nothing else",
        pixel
    );
    assert_ne!(
        pixel,
        Framebuffer::bytes_of(cfg.surface_0),
        "the selected row's picture cell is a tile of its own: the painter put a \
         plate behind the picture, and a tile behind one picture is a second \
         selection mark that says something else"
    );
}

#[test]
fn an_unselected_row_wears_no_tile_either() {
    // The rule is not "a selected row may wear a tile": it is that **no** row
    // wears one, and the unselected row's picture cell is the sidebar's own
    // colour.
    let (fb, cfg, rows, bands) = a_frame(None);
    let row = bands[0];
    let font = inter();
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let marks = tree_marks(&m, &cfg, &layout(WINDOW, &cfg), &rows[0], row.y, row.h);
    let pixel = a_pixel(&fb, marks.icon);
    assert_ne!(
        pixel,
        Framebuffer::bytes_of(cfg.surface_0),
        "the unselected row's picture cell is a tile of its own"
    );
}
