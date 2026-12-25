//! The window's **layers**: every floating thing is drawn in a layer of its
//! own, over the window it floats above and over it **completely**.
//!
//! ## The defect this file exists for
//!
//! The renderer used to draw a frame in three batches — every **rectangle**,
//! then every **icon**, then every **label** — so a drop-down's rectangle was
//! drawn *before* the toolbar's labels, and the toolbar's words came back
//! **through** the drop-down.
//!
//! ## What this file pins
//!
//! That the **painter** marks the boundaries: the drop-down, the panel and the
//! tooltip each start a layer of their own, and the window's own chrome stays
//! in the base layer. The pixels are the claim in
//! `crates/emuterra-termgpu/tests/layers.rs`; this file is the claim about the
//! description the renderer reads, and it is what makes the pixel test
//! meaningful — a painter that forgot a boundary would leave the drop-down in
//! the base layer, under the toolbar's words.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, ChromeConfig, ChromeState, ModalPanel, Scrollbar, SideTab, StatusStrip, Tooltip,
};
use emuterra_ui::menu_bar::{MenuBarRow, OpenMenu};
use emuterra_ui::modal::ModalRow;

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window's layout and its configuration.
fn layout_and_config() -> (chrome::Layout, ChromeConfig) {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let l = chrome::layout((1200, 800), &cfg);
    (l, cfg)
}

/// A state with **nothing open** — the window's own frame and nothing else.
fn an_empty_state<'a>() -> ChromeState<'a> {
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
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: Scrollbar::default(),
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

/// The painted chrome of a state.
fn painted(state: &ChromeState<'_>) -> Chrome {
    let (l, cfg) = layout_and_config();
    let map = chrome::hit_map(&a_font(), &l, &cfg, state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    chrome::paint(&a_font(), &mut no_icons, &l, &cfg, state, &map)
}

/// Which **layer** the label at `index` is in.
///
/// The layers are ranges into the chrome's flat label list, so the question
/// "which layer is this word in" has exactly one answer.
fn layer_of_label(chrome: &Chrome, index: usize) -> usize {
    chrome
        .layers()
        .iter()
        .position(|layer| layer.labels.contains(&index))
        .unwrap_or_else(|| {
            panic!(
                "the label at {index} is in no layer at all: the chrome has {} labels",
                chrome.labels.len()
            )
        })
}

/// The index of the label whose text is `text`.
fn index_of_label(chrome: &Chrome, text: &str) -> usize {
    chrome
        .labels
        .iter()
        .position(|label| label.text == text)
        .unwrap_or_else(|| panic!("no label says {text:?}"))
}

/// The menu bar's own label — the window's frame, and the thing a drop-down
/// has to be **over**.
fn the_menu_bar_label(chrome: &Chrome) -> usize {
    index_of_label(chrome, "Terminal")
}

/// The drop-down's row — the floating thing.
fn the_drop_down_label(chrome: &Chrome) -> usize {
    index_of_label(chrome, "New local session")
}

/// The menu bar's **drop-down** is in a layer of its own.
///
/// The claim is that the drop-down's own words are in a layer **after** the
/// window's, because the renderer draws a layer completely before the next one
/// starts — and the drop-down is drawn last of the two.
#[test]
fn the_drop_down_is_in_a_layer_of_its_own() {
    let mut state = an_empty_state();
    // The menu bar's own labels come from the **state**, not from the table.
    let menu = ["Terminal".to_string(), "Sessions".to_string()];
    state.menu = &menu;
    let open = OpenMenu {
        label: "Terminal",
        at: (0.0, 24.0),
        selected: None,
        rows: vec![MenuBarRow {
            label: "New local session".to_string(),
            hint: None,
            action: emuterra_ui::chrome::ChromeAction::NewLocalSession,
            checked: false,
            separator_before: false,
            mnemonic: None,
            mnemonic_byte: None,
        }],
    };
    state.menu_bar = Some(&open);
    let painted = painted(&state);

    let bar = layer_of_label(&painted, the_menu_bar_label(&painted));
    let drop = layer_of_label(&painted, the_drop_down_label(&painted));
    assert_eq!(
        bar, 0,
        "the menu bar's own words are the base layer's: they are the window's frame"
    );
    assert!(
        drop > bar,
        "the drop-down's words are in layer {drop} and the menu bar's in layer {bar}: \
         the drop-down is drawn under the menu bar"
    );
    // The drop-down is the **only** floating thing in this frame, so the frame has
    // exactly **two** layers: the window's and the drop-down's. A painter that
    // forgot the drop-down's boundary would leave one layer — and the drop-down's
    // words in the base layer, under the toolbar's.
    assert_eq!(
        painted.layers().len(),
        2,
        "a frame with one floating thing has two layers: the window's and its own"
    );
}

/// The **panel** is in a layer of its own — and so is its dim.
///
/// The dim is the panel's own layer's first rectangle, and the panel's words
/// come after it in the same layer: that is what makes the dim a veil over the
/// window rather than a rectangle the window's words are drawn over.
#[test]
fn the_panel_and_its_dim_are_in_a_layer_of_its_own() {
    let mut state = an_empty_state();
    let rows = vec![ModalRow::Text("A line of the panel".to_string())];
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Password",
        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,
        select_popup: None,
    });
    let painted = painted(&state);

    let title = layer_of_label(&painted, index_of_label(&painted, "Password"));
    assert!(
        title > 0,
        "the panel's own words are in the base layer: the panel is drawn under the window"
    );
    // The panel is the only floating thing in this frame, so the frame has two
    // layers.
    assert_eq!(
        painted.layers().len(),
        2,
        "a frame with one floating thing has two layers: the window's and its own"
    );
    // The dim's rectangles and the panel's words are in the **same** layer.
    let (_, cfg) = layout_and_config();
    let scrims: Vec<usize> = painted
        .rects
        .iter()
        .enumerate()
        .filter(|(_, r)| r.color == cfg.scrim)
        .map(|(i, _)| i)
        .collect();
    assert!(
        !scrims.is_empty(),
        "no panel, and yet the window is not dimmed: the scrim is {:?}",
        cfg.scrim
    );
    for index in scrims {
        let layer = painted
            .layers()
            .iter()
            .position(|l| l.rects.contains(&index))
            .expect("the dim is in a layer");
        assert_eq!(
            layer, title,
            "the dim is in layer {layer} and the panel's words in layer {title}: \
             the panel's own words would be dimmed"
        );
    }
}

/// The **tooltip** is the last layer of all.
///
/// It is drawn last of everything, so it is the layer with the highest number:
/// a tooltip drawn under the drop-down it is a hint about would be a hint
/// nobody can read.
#[test]
fn the_tooltip_is_the_last_layer() {
    let mut state = an_empty_state();
    state.tooltip = Some(Tooltip {
        text: "A hint about the thing under the pointer".to_string(),
        at: (300.0, 200.0),
        anchor: None,
    });
    let painted = painted(&state);

    let tip = layer_of_label(
        &painted,
        index_of_label(&painted, "A hint about the thing under the pointer"),
    );
    let layers = painted.layers();
    assert_eq!(
        tip,
        layers.len() - 1,
        "the tooltip is in layer {tip} of {} and it is the last one",
        layers.len()
    );
    assert_eq!(
        layers.len(),
        2,
        "a frame with one floating thing has two layers: the window's and its own"
    );
}

/// **A tooltip never covers the control it is about, nor its neighbours.**
///
/// The pointer is in the top ten pixels of a 28 px icon at the window's
/// right edge: the plate used to start 18 px under the pointer, inside the
/// icon row, and slide left over the other icons.
#[test]
fn a_tooltip_is_placed_below_its_control_and_clamped_sideways_only() {
    let window = (1200.0, 800.0);
    let icon = (1100.0, 560.0, 28.0, 28.0);
    let plate = (220.0, 28.0);
    let (x, y) = chrome::tooltip_origin((1110.0, 562.0), Some(icon), plate, window, 6.0);
    assert!(y >= icon.1 + icon.3, "below the icon row: {y}");
    assert!(x + plate.0 <= window.0, "inside the window: {x}");
    // Near the foot there is no room below: the plate goes above.
    let low = (1100.0, 780.0, 28.0, 28.0);
    let (_, y) = chrome::tooltip_origin((1110.0, 782.0), Some(low), plate, window, 6.0);
    assert!(y + plate.1 <= low.1, "above the control: {y}");
    // Without a control the old rule holds: beside the pointer.
    let (x, y) = chrome::tooltip_origin((100.0, 100.0), None, plate, window, 6.0);
    assert_eq!((x, y), (112.0, 118.0));
}
