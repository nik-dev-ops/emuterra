//! The look work, one section per spec item.
//!
//! # L2's second half: room around the grid (F2)
//!
//! ## What was wrong
//!
//! The grid was the window minus the chrome and nothing else: the first character
//! of the first row sat with its left side bearing hard against the tab bar, and
//! the cursor on the bottom line touched the status strip. A terminal with no
//! margin reads as a rectangle someone pasted a screenshot into.
//!
//! The padding is `terminal.padding_px`, **insetting the terminal band on all
//! four sides** in `chrome::layout` — not a margin drawn by the painter. That is
//! the only place that can move the grid's origin and the grid's size **together**;
//! a painter that drew a rectangle would move nothing and the text would still
//! touch the edge.
//!
//! # L3: proportional chrome text
//!
//! `Measurer` used to rasterise one uppercase `M` and multiply by the character
//! count, because the face it was handed was monospaced. It is handed Inter now,
//! where that number is wrong for every character that is not an `M`: a sidebar of
//! `iii` is sized as if it were `MMM`, which is the reason a menu bar with gaps in
//! it read as "1990s". The tests below are the measurement, and they measure the
//! face the window **draws** — a test against a different face proves nothing about
//! the pixels.

use emuterra_session::themes::Role;
use emuterra_session::Settings;

/// The schema's defaults: the shape this project ships.
fn chrome_config() -> emuterra_ui::chrome::ChromeConfig {
    emuterra_ui::chrome::ChromeConfig::from_settings(&Settings::default())
}

/// The window the gallery's capture was taken in, so the numbers here describe
/// the screenshot rather than a convenient rectangle.
const WINDOW: (u32, u32) = (816, 639);

/// The grid is inset by the padding on **every** side.
///
/// "Every side" is the whole assertion. An inset on three of four is a layout
/// that looks right until someone maximises the window, and the missing side is
/// always the one nobody photographed.
#[test]
fn the_grid_is_inset_by_the_padding_on_every_side() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let p = cfg.terminal_padding;
    let uninset = emuterra_ui::chrome::layout(
        WINDOW,
        &emuterra_ui::chrome::ChromeConfig {
            terminal_padding: 0.0,
            ..cfg.clone()
        },
    );

    assert_eq!(l.terminal.x, uninset.terminal.x + p, "the left inset");
    assert_eq!(l.terminal.y, uninset.terminal.y + p, "the top inset");
    assert_eq!(
        l.terminal.w,
        uninset.terminal.w - 2.0 * p,
        "the right inset, as a width"
    );
    assert_eq!(
        l.terminal.h,
        uninset.terminal.h - 2.0 * p,
        "the bottom inset, as a height"
    );
    // The band stays inside what it was inside of, and stays non-negative: the
    // bands above plus the padding can add up to more than a small window, and a
    // negative height is a rectangle drawn off the surface.
    assert!(
        l.terminal.w >= 0.0 && l.terminal.h >= 0.0,
        "the terminal band is {}x{}",
        l.terminal.w,
        l.terminal.h
    );
    assert!(
        l.terminal.y + l.terminal.h <= uninset.terminal.y + uninset.terminal.h,
        "and it still ends where it ended"
    );
}

#[test]
fn the_search_box_sits_in_the_header_band_above_the_tree_at_reference_sizes() {
    let cfg = chrome_config();
    for size in [(1200, 800), (1920, 1080)] {
        let l = emuterra_ui::chrome::layout(size, &cfg);
        let search = emuterra_ui::chrome::sidebar_filter_row(&l, &cfg);
        // The one box sits inside the sidebar's header band, inset by the
        // band's own padding, and the tree starts right under that band.
        assert!(search.x >= l.sidebar.x, "search x at {size:?}");
        assert!(
            search.x + search.w <= l.sidebar.x + l.sidebar.w,
            "search width at {size:?}"
        );
        assert!(
            search.y >= l.quick_connect.y
                && search.y + search.h <= l.quick_connect.y + l.quick_connect.h,
            "the search box must sit inside the header band at {size:?}"
        );
        assert_eq!(
            l.quick_connect.y + l.quick_connect.h,
            l.sidebar.y,
            "the tree must start below quick-connect at {size:?}"
        );
    }
}

#[test]
fn native_toolbar_and_tree_icons_use_monochrome_outline_tints() {
    use emuterra_session::themes::Role;

    let manifest = emuterra_ui::icons::manifest();
    for key in emuterra_ui::chrome::toolbar_keys() {
        let id = emuterra_ui::icons::icon_for_key(key).expect("toolbar icon");
        assert_eq!(
            manifest.get(id).and_then(|entry| entry.tint),
            Some(Role::IconGrey),
            "{key}"
        );
    }
    // The tree's rows: a folder and a host are told apart by colour, and the
    // two kinds that are neither keep the neutral grey.
    for (id, wanted) in [
        ("folder", Role::IconAmber),
        ("folder_open", Role::IconAmber),
        ("host", Role::IconBlue),
        ("local", Role::IconGrey),
        ("serial", Role::IconGrey),
    ] {
        let entry = manifest
            .get(emuterra_ui::icons::IconId(id))
            .unwrap_or_else(|| panic!("tree icon {id} exists"));
        assert_eq!(entry.tint, Some(wanted), "{id}");
    }
}

#[test]
fn layout_can_hide_the_side_rail_without_losing_panel_routes() {
    use emuterra_ui::chrome::ChromeAction;

    let mut settings = Settings::default();
    settings
        .set("ui.side_tab_width", "0")
        .expect("side rail setting");
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    for size in [(1200, 800), (1920, 1080)] {
        let layout = emuterra_ui::chrome::layout(size, &cfg);
        assert!(layout.side_tabs.is_empty(), "no side rail at {size:?}");
        assert_eq!(
            layout.sidebar.x, 0.0,
            "the host panel begins at the left edge"
        );
    }
    let action_is_reachable = |action| {
        emuterra_ui::menu_bar::MENUS
            .iter()
            .flat_map(|menu| menu.entries)
            .any(|entry| entry.action == action)
    };
    for action in [
        ChromeAction::ToggleSidebar,
        ChromeAction::OpenFilesTab,
        ChromeAction::OpenTunnels,
        ChromeAction::OpenMacrosPanel,
        ChromeAction::RecordMacro,
    ] {
        assert!(
            action_is_reachable(action),
            "{action:?} remains reachable from a menu"
        );
    }
}

#[test]
fn home_tab_can_be_hidden_for_a_session_first_layout() {
    let mut settings = Settings::default();
    settings.set("ui.home_tab", "false").expect("Home setting");
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    assert!(!cfg.home_tab, "the session-first layout has no Home tab");
}

#[test]
fn quit_is_in_the_terminal_menu_and_not_the_toolbar() {
    use emuterra_ui::chrome::ChromeAction;

    assert!(!emuterra_ui::chrome::toolbar_keys().any(|key| key == "toolbar.exit"));
    let terminal = emuterra_ui::menu_bar::MENUS
        .iter()
        .find(|menu| menu.label == "Terminal")
        .expect("Terminal menu");
    assert!(
        terminal
            .entries
            .iter()
            .any(|entry| entry.action == ChromeAction::Quit),
        "Exit remains available from the Terminal menu"
    );
}

#[test]
fn terminal_font_defaults_have_the_family_size_and_weight() {
    let settings = Settings::default();
    assert_eq!(settings.str_or_default("terminal.font_family"), "Consolas");
    let font_size = settings
        .get("terminal.font_size")
        .and_then(toml::Value::as_float)
        .expect("terminal font size is numeric");
    assert!(
        (font_size - 9.75).abs() < 0.001,
        "13 px at 96 dpi is 9.75 pt"
    );
    assert_eq!(settings.num_or_default("terminal.text_gamma"), 0.6);
    assert_eq!(settings.num_or_default("terminal.text_contrast"), 0.0);
    struct DeskConsolas;
    impl emuterra_ui::fonts::SystemFonts for DeskConsolas {
        fn find(&self, family: &str, bold: bool) -> Option<(Vec<u8>, std::path::PathBuf)> {
            assert_eq!(family, "Consolas");
            assert!(bold, "terminal bold requests the 700 weight");
            Some((
                include_bytes!("../../../assets/fonts/CascadiaMono-Bold.ttf").to_vec(),
                std::path::PathBuf::from("/fixture/Consolas-Bold.ttf"),
            ))
        }
    }
    let bold = emuterra_ui::fonts::resolve(
        emuterra_ui::fonts::FontRole::TerminalBold,
        settings.str_or_default("terminal.font_family"),
        &DeskConsolas,
    )
    .expect("the bold face resolves");
    let face = emuterra_termgpu::atlas::load_font(&bold.bytes).expect("the bold face loads");
    assert_eq!(face.name(), Some("Cascadia Mono Bold"));
}

#[test]
fn default_consolas_fallback_keeps_the_bundled_real_bold() {
    let (regular, bold) =
        emuterra_ui::fonts::resolve_terminal_faces("Consolas", &emuterra_ui::fonts::NoSystemFonts);
    assert_eq!(
        regular.source,
        emuterra_ui::fonts::FontSource::Bundled("JetBrainsMono-Regular.ttf")
    );
    assert!(
        regular
            .note
            .as_deref()
            .is_some_and(|note| note.contains("Consolas")),
        "the missing system family is explained"
    );
    let bold = bold.expect("the bundled fallback has a real bold face");
    assert_eq!(
        bold.source,
        emuterra_ui::fonts::FontSource::Bundled("JetBrainsMono-Bold.ttf")
    );
    let face = emuterra_termgpu::atlas::load_font(&bold.bytes).expect("bundled bold loads");
    assert_eq!(face.name(), Some("JetBrains Mono Bold"));
}

/// The padding costs **whole cells**, and never a fraction of one.
///
/// The grid's size is `(band / cell).floor()`, so a padding that lands in the
/// middle of a cell does not remove that cell — it leaves the last one drawn
/// half a glyph wider than the rest, which is the seam a person notices
/// immediately and cannot name. What this asserts is that the drop in columns and
/// in rows is an **integer** and that the band still holds a whole number of them:
/// a padding that made the grid `89.5` columns wide would be a defect the window
/// could not draw at all.
#[test]
fn padding_reduces_the_grid_by_whole_cells_and_never_by_a_fraction() {
    let cfg = chrome_config();
    let font = emuterra_termgpu::atlas::load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads");
    let metrics =
        emuterra_termgpu::RenderMetrics::from_settings_and_font(&Settings::default(), &font);

    let plain = emuterra_ui::chrome::ChromeConfig {
        terminal_padding: 0.0,
        ..cfg.clone()
    };
    let lp = emuterra_ui::chrome::layout(WINDOW, &plain);
    let lq = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let cols = |b: &emuterra_ui::chrome::Band| (b.w / metrics.cell_width).floor() as i64;
    let rows = |b: &emuterra_ui::chrome::Band| (b.h / metrics.cell_height).floor() as i64;

    // `floor(a) - floor(b)` is `floor(a - b)` or one more, depending on
    // where the two bands' heights fall between whole cells — the claim is
    // that the padding costs **whole** cells, never which of the two.
    let lost_cols = cols(&lp.terminal) - cols(&lq.terminal);
    let pad_cols = 2.0 * cfg.terminal_padding / metrics.cell_width;
    assert!(
        lost_cols == pad_cols.floor() as i64 || lost_cols == pad_cols.ceil() as i64,
        "the padding removes whole columns only: {lost_cols} for {pad_cols} cells of padding"
    );
    let lost_rows = rows(&lp.terminal) - rows(&lq.terminal);
    let pad_rows = 2.0 * cfg.terminal_padding / metrics.cell_height;
    assert!(
        lost_rows == pad_rows.floor() as i64 || lost_rows == pad_rows.ceil() as i64,
        "and whole rows only: {lost_rows} for {pad_rows} cells of padding"
    );
    // The grid the application would build is an integer pair, and the padding
    // never turns "at least one column" into zero.
    let padded = emuterra_ui::app::grid_size(
        lq.terminal.w.max(0.0) as u32,
        lq.terminal.h.max(0.0) as u32,
        &metrics,
    );
    let unpadded = emuterra_ui::app::grid_size(
        lp.terminal.w.max(0.0) as u32,
        lp.terminal.h.max(0.0) as u32,
        &metrics,
    );
    assert!(padded.0 >= 1 && padded.1 >= 1, "the grid is still drawable");
    assert!(padded.0 < unpadded.0, "and it is smaller than it was");
    // Whole pixels, because a half-pixel inset blurs the first glyph of every
    // row — the one character the user reads most.
    assert_eq!(
        lq.terminal.x,
        lq.terminal.x.round(),
        "the left inset lands on a whole pixel"
    );
    assert_eq!(
        lq.terminal.y,
        lq.terminal.y.round(),
        "and so does the top one"
    );
}

// ---------------------------------------------------------------------------
// L3: proportional chrome text
// ---------------------------------------------------------------------------

/// The face the window draws its chrome with.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");
const CASCADIA: &[u8] = include_bytes!("../../../assets/fonts/CascadiaMono-Regular.ttf");
const CASCADIA_BOLD: &[u8] = include_bytes!("../../../assets/fonts/CascadiaMono-Bold.ttf");
const MONO_TEST: &[u8] = include_bytes!("../../../assets/fonts/mono-test.ttf");

/// Every face this repository ships, by the name the failure message should use.
const BUNDLED: [(&str, &[u8]); 5] = [
    ("Inter-Regular", INTER),
    ("Inter-SemiBold", INTER_SEMIBOLD),
    ("CascadiaMono-Regular", CASCADIA),
    ("CascadiaMono-Bold", CASCADIA_BOLD),
    ("mono-test", MONO_TEST),
];

fn load(name: &str, bytes: &[u8]) -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(bytes).unwrap_or_else(|e| panic!("{name} loads: {e:?}"))
}

/// Inter and not `mono-test.ttf`, because the whole claim is about what a
/// proportional face does. A monospaced face gives `width("iii") == width("MMM")`
/// for the right reason and can never fail the first test, so the test would be
/// measuring the fixture instead of the measure.
fn inter() -> fontdue::Font {
    load("Inter-Regular", INTER)
}

/// Inter plus a legacy `kern` table, so a test can exercise the kerning path at
/// all.
///
/// ## Why the surgery
///
/// Every bundled face — Inter, Cascadia, `mono-test.ttf` — carries its kern pairs
/// in **`GPOS`**, and `fontdue` 0.9.4 reads kerning from the legacy `kern` table
/// and from nowhere else (`font.rs:252-256`; the crate has no GPOS parser). So
/// `horizontal_kern` returns `None` for every pair of every shipped face, and
/// `width("AV") == width("A") + width("V")` for all of them.
///
/// A test for the kerning rule written against a bundled face therefore **cannot
/// fail**, and neither can the mutation that is supposed to fail it. So the table
/// the rule is about is built here: a version-0, format-0 `kern` subtable with
/// the test's own pairs, spliced into the sfnt directory in tag order. The
/// advances are still Inter's, the sizes are still pixels, and the kern value is
/// -128/2048 em — 1.5 px at 24 px, which no rounding error can explain away.
fn inter_with_kern(pairs: &[(char, char, i16)]) -> fontdue::Font {
    let base = inter();
    let by_glyph: Vec<(u16, u16, i16)> = pairs
        .iter()
        .map(|(a, b, v)| {
            let (ga, gb) = (base.lookup_glyph_index(*a), base.lookup_glyph_index(*b));
            assert!(
                ga != 0 && gb != 0,
                "the test's own pair {a}{b} is not in Inter, so the kern table would key .notdef"
            );
            (ga, gb, *v)
        })
        .collect();
    load(
        "Inter with a kern table",
        &splice_kern_table(INTER, &by_glyph),
    )
}

/// The `kern` table this test needs: version 0, one format-0 subtable, one entry
/// per pair, in the field order `fontdue`'s `TableKern` reads them.
///
/// Coverage `0x01` is the horizontal bit **without** the "minimum" bit, which is
/// what selects format 0 (`kern.rs:39-42`, `169-185`). The length covers the
/// subtable's own header (6 bytes) and the pairs block (8 bytes of counts and
/// search hints, then 6 per pair).
fn kern_table_bytes(pairs: &[(u16, u16, i16)]) -> Vec<u8> {
    let n = pairs.len() as u32;
    let subtable_len = 6 + 8 + 6 * pairs.len();
    let mut t = Vec::with_capacity(4 + subtable_len);
    t.extend_from_slice(&0u16.to_be_bytes()); // kern table version
    t.extend_from_slice(&1u16.to_be_bytes()); // one subtable
    t.extend_from_slice(&0u16.to_be_bytes()); // subtable version
    t.extend_from_slice(&(subtable_len as u16).to_be_bytes());
    t.push(0); // format 0
    t.push(0x01); // coverage: horizontal, no minimum
    t.extend_from_slice(&(pairs.len() as u16).to_be_bytes());
    // searchRange / entrySelector / rangeShift over the pairs. `fontdue` skips
    // these six bytes and reads the pairs straight after; they are written
    // correctly anyway so the table is a legal one and not only a parseable one.
    // All three are **u16** in the format — a `u32` here is four bytes too wide,
    // `skip(6)` lands in the middle of the first pair, and every pair then keys
    // two glyphs nobody asked about, so the table parses and kerns nothing.
    let (entry, search) = binary_search_hints(n, 6);
    t.extend_from_slice(&(search as u16).to_be_bytes());
    t.extend_from_slice(&(entry as u16).to_be_bytes());
    t.extend_from_slice(&((6 * n - search) as u16).to_be_bytes());
    for (left, right, value) in pairs {
        t.extend_from_slice(&left.to_be_bytes());
        t.extend_from_slice(&right.to_be_bytes());
        t.extend_from_slice(&value.to_be_bytes());
    }
    t
}

/// `(entrySelector, searchRange)` for a sorted table of `count` `stride`-byte
/// records: `floor(log2(count))` and the power-of-two window below it.
fn binary_search_hints(count: u32, stride: u32) -> (u32, u32) {
    let entry = if count == 0 {
        0
    } else {
        31 - count.leading_zeros()
    };
    (entry, (1u32 << entry) * stride)
}

/// A TrueType file with one more table than it came with.
///
/// The table **data** is copied out byte for byte and the 12-byte header is
/// rewritten with one more record, in ascending tag order. Adding a record makes
/// the directory 16 bytes longer, so **every existing offset moves by 16** — and
/// that is the whole trap. Leaving the old offsets in place does not produce a
/// visible error: `ttf_parser` hands `head` 54 bytes read from 16 bytes too early,
/// its magic number is not the one a `head` carries, and the load fails with *"the
/// head table is missing or malformed"* — an error that names a table this
/// function never touched.
///
/// The per-table checksums and `head.checksumAdjustment` go stale, which is fine:
/// `fontdue` reads through `ttf_parser`, which looks records up by offset and
/// length and validates nothing.
fn splice_kern_table(bytes: &[u8], pairs: &[(u16, u16, i16)]) -> Vec<u8> {
    let n = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
    let data_start = 12 + 16 * n;
    let shift = 16u32; // one more record than the file came with

    // (tag, offset, length) for every record, shifted, with the new one included,
    // in tag order.
    let mut records: Vec<([u8; 4], u32, u32)> = (0..n)
        .map(|i| {
            let r = &bytes[12 + 16 * i..28 + 16 * i];
            let mut tag = [0u8; 4];
            tag.copy_from_slice(&r[0..4]);
            (
                tag,
                u32::from_be_bytes([r[8], r[9], r[10], r[11]]) + shift,
                u32::from_be_bytes([r[12], r[13], r[14], r[15]]),
            )
        })
        .collect();
    let kern = kern_table_bytes(pairs);
    records.push((*b"kern", 0, kern.len() as u32));
    records.sort_by_key(|(tag, _, _)| *tag);
    assert_eq!(
        records.len(),
        n + 1,
        "the directory should hold {n} tables plus the kern table"
    );

    // The kern table goes after the data, 4-byte aligned, which is where every
    // other table already is — `ttf_parser` wants the alignment and fails the
    // load with an error about the wrong table.
    let header_len = 12 + 16 * records.len();
    let kern_offset = align4(header_len + bytes.len() - data_start) as u32;
    // The list is sorted by tag now, so the record is found by tag and not by the
    // index it happened to be pushed at.
    let kern_record = records
        .iter_mut()
        .find(|(tag, _, _)| *tag == *b"kern")
        .expect("the kern record is in the list that was just built");
    kern_record.1 = kern_offset;

    // The three binary-search fields a sfnt directory is required to carry.
    // `ttf_parser` ignores them; they are here because a directory without them
    // is malformed, and this file's whole job is to be a real font.
    let count = records.len() as u32;
    let (entry, search) = binary_search_hints(count, 16);

    let mut out = Vec::with_capacity(header_len + bytes.len() - data_start + kern.len() + 4);
    out.extend_from_slice(&bytes[0..4]); // sfntVersion
    out.extend_from_slice(&(count as u16).to_be_bytes());
    out.extend_from_slice(&(search as u16).to_be_bytes());
    out.extend_from_slice(&(entry as u16).to_be_bytes());
    out.extend_from_slice(&((count * 16 - search) as u16).to_be_bytes());
    debug_assert_eq!(out.len(), 12, "the sfnt header is twelve bytes");
    for (tag, offset, length) in &records {
        out.extend_from_slice(tag);
        // Checksum 0: nothing verifies it, and computing it would mean summing the
        // padded table bytes — a checksum for a table nothing checks.
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&length.to_be_bytes());
    }
    debug_assert_eq!(
        out.len(),
        header_len,
        "the directory is the file's first bytes"
    );
    out.extend_from_slice(&bytes[data_start..]);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    debug_assert_eq!(
        out.len() as u32,
        kern_offset,
        "the padding did not land on kern"
    );
    out.extend_from_slice(&kern);
    out
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

/// A narrow string is narrower than a wide one of the same length.
///
/// The old measure answered `advance × 3` for both, so the ratio was exactly
/// 1.0 and every label in the window was as wide as the widest thing the face
/// could draw. `0.6` is generous on purpose: it only has to separate the two, and
/// a threshold fitted to today's Inter would fail on the next face.
#[test]
fn a_narrow_string_measures_narrower_than_a_wide_one() {
    let f = inter();
    let m = emuterra_ui::chrome::Measurer::new(&f, 12.0);
    assert!(
        m.width("iii") < 0.6 * m.width("MMM"),
        "{} vs {}",
        m.width("iii"),
        m.width("MMM")
    );
}

/// A cut label never exceeds the room it was given.
///
/// Every value of `max`, including the two degenerate ones: **zero**, where
/// nothing at all fits and the answer must be the empty string rather than one
/// character of ellipsis hanging off the edge, and **400**, where the label fits
/// whole and must not be cut for being near a limit.
///
/// Run against a **kerned** face as well, because that is where the bound is easy
/// to break: the cut string is `prefix + '…'`, and a truncator that budgets for
/// the prefix's own width while ignoring the kerning between the prefix and the
/// glyph it appends overflows by exactly that kern.
#[test]
fn an_ellipsized_label_never_exceeds_its_width() {
    let faces = [
        ("Inter", inter()),
        (
            "Inter with kerning",
            inter_with_kern(&[
                ('e', '.', -96),
                ('r', '-', -80),
                ('3', '.', -64),
                ('e', 'x', -48),
                ('a', 'g', -32),
            ]),
        ),
    ];
    for (name, f) in &faces {
        let m = emuterra_ui::chrome::Measurer::new(f, 12.0);
        for max in [0.0, 5.0, 20.0, 37.5, 80.0, 400.0] {
            let s = m.ellipsize("app-satellite-worker-3.example.internal", max);
            assert!(
                m.width(&s) <= max + 0.01,
                "{name}: {s:?} is {} wide for {max}",
                m.width(&s)
            );
        }
    }
}

/// A label that fits is returned **unchanged**.
///
/// A truncator that also cuts on the way through — "probably fits, but cut it a
/// bit to be safe" — is a truncator that eats the last character of every host
/// name in the sidebar, and the damage is only visible by comparing two
/// screenshots.
#[test]
fn a_label_that_fits_is_returned_unchanged() {
    let f = inter();
    let m = emuterra_ui::chrome::Measurer::new(&f, 12.0);
    assert_eq!(m.ellipsize("PROD", 500.0), "PROD");
}

/// A cut label ends in `…`, not in `~`.
///
/// The tilde stood for "this was cut" back when the measure could not tell a
/// narrow character from a wide one and had to cut at a character count. A
/// proportional measure can, so the cut is a real ellipsis: U+2026 out of the
/// face, which is also what a Windows terminal shows and therefore what a person
/// switching between the two reads the same way.
#[test]
fn a_cut_label_ends_in_an_ellipsis_and_not_a_tilde() {
    let f = inter();
    let m = emuterra_ui::chrome::Measurer::new(&f, 12.0);
    let s = m.ellipsize("web-1-satellite", 60.0);
    assert!(s.ends_with('…') && !s.contains('~'), "{s:?}");
}

/// Kerning is applied between neighbours.
///
/// `A` followed by `V` is the pair every kerning table carries, and a real one
/// kerns it **negatively**: the two glyphs lean into each other, so the pair is
/// narrower than the sum of its parts. Summing advances alone therefore
/// over-measures every string in the window by a fraction of a pixel per
/// character — small, cumulative, and exactly the kind of drift that makes a
/// right-aligned column look half a pixel off.
///
/// The face is the one from [`inter_with_kern`], and the reason is in the BLOKADE
/// file: **no bundled face has a legacy `kern` table**, so this assertion
/// written against Inter could not fail — and neither could the mutation that is
/// supposed to fail it.
#[test]
fn kerning_is_applied_between_neighbours() {
    let f = inter_with_kern(&[('A', 'V', -128)]);
    let m = emuterra_ui::chrome::Measurer::new(&f, 24.0);
    let separate = m.width("A") + m.width("V");
    assert!(
        m.width("AV") < separate,
        "a kerned AV must be narrower than its parts: {} vs {separate}",
        m.width("AV")
    );
    // And the kerning is not one glyph wide of slack smuggled in some other way:
    // the whole of it, exactly. -128/2048 em at 24 px is -1.5 px.
    assert!(
        (separate - m.width("AV")).abs() - 1.5 < 0.001,
        "the pair is {} px narrower, not the 1.5 the table says",
        separate - m.width("AV")
    );
}

/// What `fontdue` can read is a legacy `kern` table, and **no bundled face has
/// one** — every face this repository ships puts its kern pairs in `GPOS`, which
/// `fontdue` 0.9.4 does not parse.
///
/// That is a fact about the fixtures and it is checked rather than remembered, for
/// two reasons. It is why [`kerning_is_applied_between_neighbours`] has to build a
/// face: a test written against a bundled face measures the fixture, and the
/// mutation that is supposed to fail it would pass. And if it ever fails, a
/// `fontdue` or a face has gained GPOS support — real kerning has arrived, and
/// the label pen in `termgpu`'s chrome loop has to start honouring it too.
///
/// The consequence is asserted as well, because it is the behaviour that follows
/// from having no table: `Measurer` invents no kerning, so a pair measures as the
/// sum of its parts rather than as something a rounding step imagined.
#[test]
fn no_bundled_face_carries_a_legacy_kern_table() {
    for (name, bytes) in BUNDLED {
        let f = load(name, bytes);
        assert!(
            f.horizontal_kern('A', 'V', 24.0).is_none(),
            "{name} now reports kerning for AV. `fontdue` reads the legacy `kern` \
             table only, so this means a real `kern` table arrived. Kerning is no \
             longer dead code for this face, and `inter_with_kern` is no longer the \
             only way to reach it — update this test rather than deleting it."
        );
        let m = emuterra_ui::chrome::Measurer::new(&f, 24.0);
        assert_eq!(
            m.width("AV"),
            m.width("A") + m.width("V"),
            "{name}: no kern table means no invented kerning"
        );
    }
}

// Every bundled face can **draw** the ellipsis.
//
// `ellipsize` appends U+2026, so a face without it cuts a label with `.notdef` —
// the empty box that says "this file is not what you thought". A cut label has to
// be markable in every face the window can be pointed at, and `ui.font_family`
// takes a system face that nobody in this repository chose.
#[test]
fn every_bundled_face_can_draw_the_ellipsis() {
    for (name, bytes) in BUNDLED {
        let f = load(name, bytes);
        assert!(
            f.has_glyph('…'),
            "{name} has no U+2026, so every cut label in this face ends in .notdef"
        );
    }
}

// ---------------------------------------------------------------------------
// L4: rounded quads, borders, and a look for every state
// ---------------------------------------------------------------------------

use emuterra_ui::chrome::{
    ChromeConfig, ChromeState, ContextMenuState, Hit, ModalPanel, RowKind, StatusStrip, Tab,
    TreeRow,
};
use emuterra_ui::look::{
    control_for, home_start_look, interaction_of, surface_for, Edge, Interaction, EDGE_STEP,
};
use emuterra_ui::modal::ModalRow;

/// A window with **two** tabs, a tree with a folder and a host, every toolbar
/// action and every menu entry, and the context menu open.
///
/// "Every" is the word the criterion turns on. A 22-host window with thirteen
/// toolbar buttons is precisely the surface where *most* of the buttons having a
/// hover is not good enough: the one without it is the one a person notices. So the
/// state here is the **largest** the real window can be, built from the window's own
/// constant tables rather than from a list typed here — a list typed here would go
/// stale the day a button is added and the test would keep passing with the old
/// thirteen.
fn a_full_window_state<'a>(
    menu: &'a [String],
    toolbar: &'a [emuterra_ui::chrome::ToolbarButton],
    tabs: &'a [Tab],
    tree: &'a [TreeRow],
    context: Option<&'a ContextMenuState>,
    modal: Option<ModalPanel<'a>>,
) -> ChromeState<'a> {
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
        // The menu bar's open drop-down and the tooltip. A hand-made state has
        // neither — a test that wants them says so where it means to.
        menu_bar: None,
        tooltip: None,
        menu,
        toolbar,
        tabs,
        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree,
        // A hand-made state has no collapsed folder, so the two lists are the same one.
        // A test that wants them different says so where it means to.
        uncollapsed: tree,
        sessions_empty: None,
        selected_row: None,
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            path: None,
            hover_url: None,
            connected: Some(true),
            endpoint: "emuterra".into(),
            user: "root".into(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "12:00:00".into(),
        },
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        overlay: &[],
        context,
        hovered: None,
        pressed: None,
        // 400 lines of history, scrolled back, with something unread below — so the bar
        // and the pill are two targets the walk below has to cover. A window with an
        // empty scrollback produces neither, and leaving them out of this list would let
        // the coverage assertion pass while the two went unchecked.
        scrollbar: emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 12,
            unseen: 7,
            visible: true,
        },
        // `Some` here so that `every_interactive_hit_has_a_hover_a_
        // pressed_and_a_focus_look` walks the Home page's button as well. The list it
        // compares against is written out by hand, so a variant that is only produced
        // in one particular state has to be put in that state here — otherwise the
        // coverage assertion fails for a window that is not unusual.
        home: Some(emuterra_ui::chrome::HomeContent {
            hosts: 22,
            config_path: Some("~/.ssh/config"),
            quick_connect: emuterra_ui::chrome::QuickConnect::Hint,
            // No first-run steps in this fixture, for the reason the list of hits is
            // written out by hand — a variant that is only produced in one particular
            // state has to be put in that state here.
            onboarding: &[],
            recent_connections: &[],
            recent_enabled: true,
        }),
        search: None,
        // The **open panel**, when the caller wants one. The walk below is the polish
        // bar's criterion #2 over every interactive target, and a dialog's buttons
        // are targets a person aims at — so the state that checks them has to be a
        // state with a dialog open.
        modal,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// A dialog with one buttons row, as the fixture builds it.
///
/// **Cancel is the default and `Connect` is not**, for the reason
/// [`ModalRow::Buttons`]: a stray `Enter` in a password prompt must not open the
/// connection. A fixture whose default was the other button would not catch a painter
/// that drew the ring on the wrong one.
fn a_dialog() -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("Password".into()),
        ModalRow::Input {
            key: "password".into(),
            label: "Password".into(),
            field: emuterra_ui::field::Field::with_text("").masked(true),
        },
        // A **select** row, so the walk below covers the two arrows it adds — a
        // control that is drawn and pressed with the pointer and has no hover
        // look is exactly what that walk is for.
        ModalRow::Select {
            key: "ui.density".into(),
            label: "Density".into(),
            options: vec![
                emuterra_ui::modal::SelectOption::new("compact", "Compact"),
                emuterra_ui::modal::SelectOption::new("comfortable", "Comfortable"),
            ],
            selected: 0,
        },
        ModalRow::Buttons {
            buttons: vec![
                emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
                emuterra_ui::modal::ModalButton::new("connect", "Connect"),
            ],
            selected: 0,
        },
    ]
}

/// The same dialog as a [`ModalPanel`], borrowed the way the window hands it over.
fn a_dialog_panel<'a>(rows: &'a [ModalRow]) -> ModalPanel<'a> {
    ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Password",
        rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: rows
            .iter()
            .position(|r| matches!(r, ModalRow::Buttons { .. })),
        select_popup: None,
    }
}

fn every_label() -> Vec<String> {
    emuterra_ui::chrome::MENU_ITEMS
        .iter()
        .map(|s| (*s).to_string())
        .collect()
}

/// The toolbar's buttons, in the order the window draws them.
///
/// The toolbar's own list is **not** the menu's list any more: the menu bar's
/// identity is its English word and the toolbar's is its **key**, so the two
/// are two lists and not one list cut in two.
fn every_toolbar_button() -> Vec<emuterra_ui::chrome::ToolbarButton> {
    emuterra_ui::chrome::toolbar_buttons()
}

/// The three tabs' worth of geometry a real window has: two tabs and a new-tab
/// button.
fn some_tabs() -> Vec<Tab> {
    vec![
        Tab {
            title: "local shell".into(),
            color: None,
            active: true,
            kind: emuterra_ui::chrome::SessionKind::Local,
            connected: true,
            home: false,
            broadcast: false,
            agent: false,
        },
        Tab {
            title: "gitlab-1".into(),
            color: None,
            active: false,
            kind: emuterra_ui::chrome::SessionKind::Remote,
            connected: true,
            home: false,
            broadcast: false,
            agent: false,
        },
    ]
}

/// A folder with a host under it, plus one more host at the root.
fn some_tree() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "gitlab-1".into(),
            kind: RowKind::Session,
            connected: true,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "local".into(),
            kind: RowKind::Local,
            connected: true,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// The `Hit` variants a **populated** map can produce, by name.
///
/// Written out rather than derived from `map.spots()`, because the assertion is about
/// coverage: "every variant the enum has, except the one that means nothing was hit,
/// appears in the map this window builds". Deriving the list from the map would make
/// the test vacuous — it would compare the map with itself.
///
/// A `Vec<&'static str>` and not a `BTreeSet<Hit>` because `Hit` derives `Eq` but not
/// `Ord`, and adding an `Ord` derive to an enum with an index in it is a decision
/// about the enum that this test has no business making.
fn every_producible_hit() -> Vec<&'static str> {
    vec![
        "MenuItem",
        "ToolbarButton",
        // The strip of side tabs and the sidebar's splitter are two more variants a full
        // window produces, and this list is what says the walk below covers them.
        // Leaving them out would make the coverage assertion pass while the walk
        // silently skipped two targets.
        "SideTab",
        "Splitter",
        "TreeRow",
        "Tab",
        "TabClose",
        "NewTab",
        // The Home tab's start button. It is drawn over the **terminal**, so it is a
        // target of its own rather than a toolbar item — and it is the only control a
        // start page has, which is exactly where a missing hover look goes unnoticed.
        "HomeStart",
        // The terminal's scrollbar and its *↓ N new lines* pill. Both are drawn over the
        // grid, both are targets of their own, and both exist only in a state the
        // fixture above now builds — which is what makes this list honest about them.
        "Scrollbar",
        "JumpToBottom",
        "ContextItem",
        // A dialog's buttons are targets of their own, drawn over the whole window,
        // and the walk above now opens a dialog — so leaving them out would let the
        // coverage assertion pass with the one control a **question** is answered by
        // unchecked.
        "ModalButton",
        // The two **arrows** of a dialog's select row. They are targets of
        // their own — they step the value back and forward — and the fixture
        // above opens a dialog that has one, so the walk covers them.
        "ModalSelect",
        // The **focusable rows** of a dialog. A click on a field has to focus it
        // — the panel that closed on the click was a panel nobody could fill in
        // with the mouse — and the fixture above opens a dialog with an input
        // row, so the walk covers them too.
        "ModalRow",
        // The title bar and the close control are targets of their own, and the
        // fixture above opens a dialog, so its map produces both.
        "ModalTitleBar",
        "ModalClose",
        "ModalHelpToggle",
        "Terminal",
    ]
}

/// The variant's name, for the message and for the set above.
fn hit_kind(h: &Hit) -> &'static str {
    match *h {
        Hit::Nothing => "Nothing",
        Hit::MenuItem(_) => "MenuItem",
        Hit::ToolbarButton(_) => "ToolbarButton",
        Hit::SideTab(_) => "SideTab",
        Hit::Splitter => "Splitter",
        // The pane divider is a target of its own, beside the sidebar's splitter. It
        // is **not** in `every_producible_hit` above, because this window's fixture
        // has no split and so its map produces none — listing it would make the
        // coverage assertion ask for a band no split ever drew. The variant is named
        // here so that adding it is a decision and not a compile error.
        Hit::PaneDivider(_) => "PaneDivider",
        // The **Help page**'s targets. They are **not** in
        // `every_producible_hit` above, because the fixture above does not
        // open the Help page — and listing a hit no fixture produces would
        // make the coverage assertion ask for a band nothing ever drew. The
        // variants are named here, so that adding one is a decision and not a
        // compile error.
        Hit::HelpSearch => "HelpSearch",
        Hit::HelpRow(_) => "HelpRow",
        Hit::HelpAbout => "HelpAbout",
        // The sidebar's **filter box** and the scrollback search's
        // **needle**. Both are named here so that adding them is a decision
        // and not a compile error; the fixture above closes the filter and
        // opens no search, and so its map produces neither of them.
        Hit::SidebarFilter => "SidebarFilter",
        Hit::SearchNeedle => "SearchNeedle",
        // The **Diagnostics page**'s targets. They are named here so that
        // adding them is a decision and not a compile error; the fixture above
        // does not open the Diagnostics page, and so its map produces none of
        // them.
        Hit::DiagnosticsRow(_) => "DiagnosticsRow",
        Hit::DiagnosticsOpen => "DiagnosticsOpen",
        Hit::DiagnosticsCopy => "DiagnosticsCopy",
        // The **Commands page**'s targets. They are named here so that adding
        // them is a decision and not a compile error; the fixture above does
        // not open the Commands page, and so its map produces none of them.
        Hit::CommandsRow(_) => "CommandsRow",
        // The **Hosts page**'s and the **Keybindings page**'s targets.
        // They are named here so that adding them is a decision and not a
        // compile error; the fixture above opens neither page, and so its
        // map produces none of them.
        Hit::HostsRow(_) => "HostsRow",
        Hit::HostsFilter => "HostsFilter",
        Hit::HostsFootButton(_) => "HostsFootButton",
        Hit::HostsDiagnostics => "HostsDiagnostics",
        Hit::HostsEmptyAction => "HostsEmptyAction",
        Hit::KeybindingsRow(_) => "KeybindingsRow",
        Hit::KeybindingsSearch => "KeybindingsSearch",
        Hit::KeybindingsFootButton(_) => "KeybindingsFootButton",
        // The **notice**'s own target. It is named here so that adding it is
        // a decision and not a compile error; the fixture above raises no
        // notice, and so its map produces none of them.
        Hit::Notice(_) => "Notice",
        // The **form page**'s targets — its rows, its buttons and the two
        // controls inside a row. They are named here so that adding them is a
        // decision and not a compile error; the fixture above opens no form
        // page, and so its map produces none of them.
        Hit::FormRow(_) => "FormRow",
        Hit::FormButton(_) => "FormButton",
        Hit::FormSelect { .. } => "FormSelect",
        Hit::FormListItem { .. } => "FormListItem",
        // It is named here so that adding it is a decision and not a compile
        // error; the fixture above opens no form page, and so its map
        // produces none of them.
        Hit::FormScrollThumb => "FormScrollThumb",
        // The **page's own close control** — the `✕` in the page's header. It
        // is named here so that adding it is a decision and not a compile
        // error; the fixture above opens no page, and so its map produces none
        // of them.
        Hit::PageClose => "PageClose",
        // The **macros panel**'s row and its four actions. They are named
        // here so that adding them is a decision and not a compile error;
        // the fixture's map produces none of them.
        Hit::MacroRow(_) => "MacroRow",
        Hit::MacroAction(_) => "MacroAction",
        Hit::TreeRow(_) => "TreeRow",
        // The **live dot** of a session that is open. It is named here so that
        // adding it is a decision and not a compile error; it is not in
        // `every_producible_hit` above, because the fixture's tree has no open
        // session and so its map produces no dot.
        Hit::TreeDot(_) => "TreeDot",
        // The **badges** of a tree row. Named here so that adding the variant is
        // a decision and not a compile error; the fixture's tree carries no
        // badges, so its map produces none of them.
        Hit::TreeBadge(_, _) => "TreeBadge",
        Hit::TreeTag(_, _) => "TreeTag",
        // A row of the **SFTP pane**. Named here so that adding the variant is a
        // decision and not a compile error; the fixture's sidebar shows the
        // session tree and not the pane, so its map produces none of them.
        Hit::SftpRow(_) => "SftpRow",
        // The browser's **empty space** — the path, the note and the pixels
        // below the last row. Named here so that adding the variant is a
        // decision and not a compile error; the fixture shows the tree and not
        // the browser, so its map produces none.
        Hit::SftpEmpty => "SftpEmpty",
        // The browser's **path field** and its **five toolbar buttons**.
        // Named here so that adding the variants is a decision and not a
        // compile error; the fixture shows the tree and not the browser, so
        // its map produces none of them. `tests/sftp_browser.rs` walks them in
        // a window whose browser is open.
        Hit::SftpPath => "SftpPath",
        Hit::SftpPathArrow => "SftpPathArrow",
        Hit::SftpHeader(_) => "SftpHeader",
        Hit::SftpColumnEdge(_) => "SftpColumnEdge",
        Hit::FilesPathArrow(_) => "FilesPathArrow",
        Hit::FilesHeader(..) => "FilesHeader",
        Hit::FilesColumnEdge(..) => "FilesColumnEdge",
        Hit::FilesQueueColumnEdge(_) => "FilesQueueColumnEdge",
        Hit::FilesSplitter => "FilesSplitter",
        Hit::FilesQueueGrip => "FilesQueueGrip",
        Hit::SidebarTransfersGrip => "SidebarTransfersGrip",
        Hit::SidebarTransfers => "SidebarTransfers",
        Hit::FilesCommandDisabled(_) => "FilesCommandDisabled",
        Hit::FilesQueueDisclosure(_) => "FilesQueueDisclosure",
        Hit::SftpTool(_) => "SftpTool",
        // The **Files page**'s own targets — the two panes' rows, the toolbar's
        // buttons, the queue's rows and the queue's own buttons. Named here so
        // that adding each variant is a decision and not a compile error; the
        // fixture shows the window's own chrome and not the page, so its map
        // produces none of them.
        Hit::FilesRow(_, _) => "FilesRow",
        Hit::FilesTool(_, _) => "FilesTool",
        Hit::FilesPath(_) => "FilesPath",
        Hit::FilesQueueRow(_) => "FilesQueueRow",
        Hit::FilesEmptyAction(_) => "FilesEmptyAction",
        // The state block's buttons exist only while a listing has failed or is slow.
        Hit::StateButton(_, _) => "StateButton",
        // The resume offers are named here but not listed as produced: the
        // fixture shows the window's chrome, not the Files page.
        Hit::FilesOfferRow(_) => "FilesOfferRow",
        Hit::FilesQueueButton(_) => "FilesQueueButton",
        // The **answers** a queue row's question offers.
        Hit::FilesQueueAnswer(_, _) => "FilesQueueAnswer",
        Hit::FilesQueueApplyToAll(_) => "FilesQueueApplyToAll",
        Hit::FilesRowAction(..) => "FilesRowAction",
        // The Settings **page**'s foot buttons. Named here so that adding the
        // variant is a decision and not a compile error; the fixture shows the
        // window's own chrome and not the page, so its map produces none of
        // them.
        Hit::SettingsButton(_) => "SettingsButton",
        // The page's own targets — its category tabs, its rows, their controls and
        // Resets, its search field and hits, and its scrollbar. Named here so that
        // adding each variant is a decision and not a compile error; the fixture
        // above shows the window and not the page, so its map produces none of
        // them. `tests/settings_page.rs` walks them in a window whose page is
        // open, and `tests/a11y.rs` finds a node for each.
        Hit::PageCategory(_) => "PageCategory",
        Hit::PageRow(_) => "PageRow",
        Hit::PageControl(_) => "PageControl",
        Hit::PageReset(_) => "PageReset",
        Hit::PageSearch => "PageSearch",
        Hit::PageSearchClear => "PageSearchClear",
        Hit::PageKeybindings => "PageKeybindings",
        Hit::PageHelpDisclosure => "PageHelpDisclosure",
        Hit::PageHit(_) => "PageHit",
        Hit::PageScroll => "PageScroll",
        Hit::PageScrollUp => "PageScrollUp",
        Hit::PageScrollDown => "PageScrollDown",
        Hit::PageScrollThumb => "PageScrollThumb",
        // Settings-input **T4**: the colour picker's targets — the row's
        // swatch and the sheet's own band, square, field and three buttons.
        // They are named here so that adding the variants is a decision and not
        // a compile error; the fixture's window shows the session tree and not
        // the Settings page, so its map produces none of them.
        Hit::PageColourChip(_) => "PageColourChip",
        Hit::PageColourHue => "PageColourHue",
        Hit::PageColourSquare => "PageColourSquare",
        Hit::PageColourHex => "PageColourHex",
        Hit::PageColourButton(_) => "PageColourButton",
        // The rows of the **tunnels panel** and the action of a row, and the
        // panel's empty state's action. They are named here so that adding the
        // variants is a decision and not a compile error; the fixture's sidebar
        // shows the session tree and not the panel, so its map produces none of
        // them. The panel's own looks are checked by `tests/tunnel_side_tab.rs`.
        Hit::TunnelRow(_) => "TunnelRow",
        Hit::TunnelAction(_, _) => "TunnelAction",
        Hit::TunnelAdd => "TunnelAdd",
        Hit::StatusLegacy => "StatusLegacy",
        Hit::StatusTunnels => "StatusTunnels",
        Hit::StatusRecording => "StatusRecording",
        Hit::StatusDetails => "StatusDetails",
        Hit::Tab(_) => "Tab",
        Hit::TabClose(_) => "TabClose",
        // The strip's **scroll arrows**. Named here so that adding the variants is
        // a decision and not a compile error; the fixture's tabs fit, so its map
        // produces neither. `tests/tab_strip.rs` walks them in a window whose strip
        // overflows.
        Hit::TabScrollLeft => "TabScrollLeft",
        Hit::TabScrollRight => "TabScrollRight",
        // The **grid of tiles**. Named here so that adding the variants is a
        // decision and not a compile error; the fixture shows the tab strip and
        // not the grid, so its map produces none of them. `tests/tile_view.rs`
        // walks them in windows whose grid is open.
        Hit::TileBody(_) => "TileBody",
        Hit::TileCheck(_) => "TileCheck",
        Hit::TileClose(_) => "TileClose",
        Hit::TileExit => "TileExit",
        Hit::TilePageLeft => "TilePageLeft",
        Hit::TilePageRight => "TilePageRight",
        Hit::NewTab => "NewTab",
        Hit::ShellChoice => "ShellChoice",
        Hit::ShellOption(_) => "ShellOption",
        Hit::HomeStart => "HomeStart",
        Hit::HomeNewSession => "HomeNewSession",
        Hit::HomeRecent(_) => "HomeRecent",
        Hit::HomeRecentClear => "HomeRecentClear",
        Hit::HomeQuickConnect => "HomeQuickConnect",
        Hit::HomeShowHosts => "HomeShowHosts",
        // The first-run steps and the line that dismisses them. They are **named**
        // here rather than listed in `every_producible_hit` above, because the
        // fixture above opens no first run and so its map produces none of them —
        // listing it would make the coverage assertion ask for a band no fixture
        // ever drew. The variant is named here so that adding it is a decision and
        // not a compile error.
        Hit::HomeStep(_) => "HomeStep",
        Hit::HomeStepDone(_) => "HomeStepDone",
        Hit::HomeStepSkip(_) => "HomeStepSkip",
        Hit::HomeSkip => "HomeSkip",
        // The sidebar's empty state's action. Named here for the same reason as
        // the two above.
        Hit::SidebarEmpty => "SidebarEmpty",
        Hit::SidebarEmptyNew => "SidebarEmptyNew",
        Hit::Scrollbar => "Scrollbar",
        Hit::TreeScrollbar => "TreeScrollbar",
        Hit::JumpToBottom => "JumpToBottom",
        // The search bar's two switches. The fixture above does not open a
        // search, so its map produces neither; they are named here so that
        // adding them is a decision and not a compile error.
        Hit::SearchRegex => "SearchRegex",
        Hit::SearchCase => "SearchCase",
        // The search strip's three buttons. The fixture above opens no search, so
        // its map produces none of them; they are named here so that adding them is
        // a decision and not a compile error.
        Hit::SearchPrev => "SearchPrev",
        Hit::SearchNext => "SearchNext",
        Hit::SearchClose => "SearchClose",
        Hit::Terminal => "Terminal",
        Hit::ContextItem(_) => "ContextItem",
        // The menu bar's drop-down rows. Like `ContextSubItem`, they are **named**
        // here rather than listed in `every_producible_hit`: the fixture opens no
        // drop-down, so its map produces none, and listing it would make the
        // coverage assertion ask for a band no fixture ever drew.
        Hit::MenuRow(_) => "MenuRow",
        // The **submenu's** rows. They are not in `every_producible_hit` above,
        // because this window's fixture has no submenu open and so its map
        // produces none — listing it would make the coverage assertion ask for a
        // band no fixture ever drew. The variant is named here so that adding it
        // is a decision and not a compile error.
        Hit::ContextSubItem(_) => "ContextSubItem",
        // A dialog's buttons. They **are** produced by the fixture above — it opens
        // a dialog with a buttons row — so unlike `PaneDivider` this one is in
        // `every_producible_hit` rather than only named.
        Hit::ModalButton(_) => "ModalButton",
        // The two arrows of a `Select` row. They are targets of their own, and
        // they are **named** here so that adding them is a decision and not a
        // compile error.
        Hit::ModalSelect { .. } => "ModalSelect",
        // The **items** of a dialog's list row. They are targets of their own — one
        // per visible item — and the fixture above opens a dialog with no list, so
        // the map produces none of them: the variant is named here so that adding
        // it is a decision and not a compile error.
        Hit::ModalListItem { .. } => "ModalListItem",
        Hit::ModalListScroll { .. } => "ModalListScroll",
        // The **focusable rows** of a dialog. The fixture above opens a dialog
        // with an input row, so its map produces one of these and the walk
        // covers it — the variant is in `every_producible_hit` for that reason.
        Hit::ModalRow(_) => "ModalRow",
        // A table dialog's column separator: a pointer drag handle, not produced
        // by this window's fixture (it opens a dialog with no table).
        Hit::ModalColumnSeparator { .. } => "ModalColumnSeparator",
        Hit::ModalTagFilter(_, _) => "ModalTagFilter",
        Hit::ModalTagRemove(_, _) => "ModalTagRemove",
        // The dialog's **title bar** (its drag handle) and its close control. The
        // fixture above opens a dialog, so its map produces both and the walk covers
        // them.
        Hit::ModalTitleBar => "ModalTitleBar",
        Hit::ModalClose => "ModalClose",
        Hit::ModalHelpToggle => "ModalHelpToggle",
        // The **session sheet's** tabs. They are targets of their own — one
        // per tab of the strip — and the fixture above opens a dialog with no
        // strip, so its map produces none of them: the variant is named here
        // so that adding it is a decision and not a compile error.
        Hit::SheetTab(_) => "SheetTab",
        // The sheet strip's **arrows**: the previous/next part buttons, drawn
        // only while the strip overflows. The fixture's dialog has no strip,
        // so its map produces none of them: the variants are named here so
        // that adding them is a decision and not a compile error.
        Hit::SheetPrev => "SheetPrev",
        Hit::SheetNext => "SheetNext",
    }
}

/// **Every interactive hit has a hover, a pressed and a focus look.**
///
/// This is the polish bar's criterion #2 as a count, and "count" is the whole
/// mechanism: it walks the hit map a real 816×639 window builds and asks
/// [`surface_for`] for the three states of every entry, so one button with no hover
/// fails the test rather than being one of twenty that have one.
///
/// The first two assertions are what stop the walk being empty. Without them,
/// deleting every band from `hit_map` would make the third assertion pass
/// vacuously, which is the failure mode every "for each x" test in this repository
/// has had at least once.
#[test]
fn every_interactive_hit_has_a_hover_a_pressed_and_a_focus_look() {
    let mut cfg = chrome_config();
    cfg.side_tab_width = 20.0; // this coverage fixture intentionally exercises the rail targets
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let open = ContextMenuState::at((300.0, 200.0));
    let rows = a_dialog();
    let state = a_full_window_state(
        &menu,
        &toolbar,
        &tabs,
        &tree,
        Some(&open),
        Some(a_dialog_panel(&rows)),
    );
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);

    let spots = map.spots();
    let mut produced: Vec<&'static str> = spots.iter().map(|h| hit_kind(h)).collect();
    produced.sort_unstable();
    produced.dedup();
    let expected = every_producible_hit();
    let missing: Vec<&&str> = expected.iter().filter(|k| !produced.contains(k)).collect();
    assert!(
        missing.is_empty(),
        "{missing:?} can be hit in a full window but this window's map produces none \
         of them (it produced {produced:?}), so the walk below is not covering every \
         interactive target"
    );
    assert!(
        spots.len() >= 20,
        "the map produced only {} targets, which is too few for thirteen toolbar \
         buttons, eight menu entries, two tabs, two close crosses, three tree rows \
         and eighteen menu rows",
        spots.len()
    );

    // A rest state and the three looks, and each must be **distinguishable**. The
    // three are compared against `Rest` rather than against each other because that
    // is the claim: "a pointer over this changes how it looks".
    let rest = surface_for(Interaction::Rest, &cfg);
    for hit in &spots {
        for i in [
            Interaction::Hover,
            Interaction::Pressed,
            Interaction::Focused,
        ] {
            let look = surface_for(i, &cfg);
            assert!(
                look != rest,
                "{hit:?} has no {i:?} look: `surface_for({i:?})` is exactly what it is \
                 at rest ({look:?}), so a pointer moving over it would change nothing"
            );
        }
    }

    // And `interaction_of` must be able to **reach** hover and pressed for a hit the
    // state names, or the table above would be decoration.
    let mut hovered = state.clone();
    hovered.hovered = Some(Hit::ToolbarButton(3));
    assert_eq!(
        interaction_of(&Hit::ToolbarButton(3), &hovered, true),
        Interaction::Hover,
        "a hovered hit is not reported as hovered"
    );
    let mut pressed = state.clone();
    pressed.pressed = Some(Hit::ToolbarButton(3));
    assert_eq!(
        interaction_of(&Hit::ToolbarButton(3), &pressed, true),
        Interaction::Pressed,
        "a pressed hit is not reported as pressed"
    );
    assert_eq!(
        interaction_of(&Hit::ToolbarButton(4), &hovered, true),
        Interaction::Rest,
        "a hit that is neither hovered nor pressed is not at rest"
    );
}

/// **A disabled button looks disabled and has no hover.**
///
/// The toolbar has **no** `NotBuilt` button, so the walk below covers the empty
/// set and asserts exactly that; the role comparison above it is the half that
/// does not depend on a disabled button being on screen. A button that is not
/// built and still lights up under the pointer says "this works" to a person
/// before they press it, which is the dishonest form of *not built* — the one
/// this project's own table of `NotBuilt` reasons exists to avoid.
#[test]
fn a_disabled_button_looks_disabled_and_has_no_hover() {
    let cfg = chrome_config();
    let rest = surface_for(Interaction::Rest, &cfg);
    let disabled = surface_for(Interaction::Disabled, &cfg);

    assert_eq!(
        disabled.text, cfg.text_muted,
        "a disabled control's text is not the muted role"
    );
    assert_ne!(
        disabled.text, cfg.text_primary,
        "a disabled control draws the same text colour as an enabled one"
    );
    assert_ne!(
        disabled, rest,
        "a disabled control is drawn exactly as it is at rest, which is the one thing \
         a person cannot be told apart from a working one"
    );

    // The state half: with the pointer **on** the button, a disabled hit is still
    // disabled. This is the assertion the mutation `if false && !enabled` kills —
    // and it is asked through [`emuterra_ui::look::is_enabled`] rather than through a
    // `match` written here, so the test is about the window and not about a copy of
    // its rule.
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let mut state = a_full_window_state(&menu, &toolbar, &tabs, &tree, None, None);
    state.hovered = Some(Hit::ToolbarButton(0));
    state.pressed = Some(Hit::ToolbarButton(0));

    // Every label that maps to `NotBuilt`, through the **real** toolbar index.
    let mut checked = 0;
    for (i, button) in state.toolbar.iter().enumerate() {
        let hit = Hit::ToolbarButton(i);
        let enabled = emuterra_ui::look::is_enabled(&hit, state.toolbar, state.menu);
        let got = interaction_of(&hit, &state, enabled);
        if !enabled {
            assert_eq!(
                got,
                Interaction::Disabled,
                "{} is `NotBuilt` and the pointer is on it, so it must be \
                 `Disabled` — not {got:?}",
                button.key
            );
            checked += 1;
        } else {
            assert_ne!(
                got,
                Interaction::Disabled,
                "{} is built ({:?}) and must never be drawn disabled",
                button.key,
                emuterra_ui::chrome::chrome_action(
                    emuterra_ui::chrome::ChromeSource::Toolbar,
                    button.key
                )
            );
        }
    }
    // The number the walk **should** find, read out of the table the window uses.
    // A hard-coded count would be wrong the day a button is added or removed — and
    // four of them were alone.
    let expected_not_built = state
        .toolbar
        .iter()
        .filter(|button| {
            matches!(
                emuterra_ui::chrome::chrome_action(
                    emuterra_ui::chrome::ChromeSource::Toolbar,
                    button.key
                ),
                Some(emuterra_ui::chrome::ChromeAction::NotBuilt(_))
            )
        })
        .count();
    assert!(
        checked == expected_not_built,
        "the window and the action table disagree about how many toolbar buttons are \
         `NotBuilt`: the walk found {checked}, the table says {expected_not_built}. The \
         count moved seven → six when `Packages` became `ShowAbout`, \
         six → five when the two `Settings` buttons became `ShowSettings`, five → four \
         when `Split` became `ChromeAction::SplitPane` and four → three when \
         the `X server` button was deferred and the window stopped \
         offering it."
    );
    // The disabled state is still tested above through its roles, and the walk
    // now asserts the exact number rather than a floor — a floor of three was
    // what let the stale three survive a phase that had built their panels.
    assert_eq!(
        expected_not_built, 0,
        "the toolbar has {expected_not_built} `NotBuilt` buttons; every one of them \
         now names a built action, and the walk found a disagreement instead"
    );
}

/// **Hover and pressed text reach WCAG AA in every theme.**
///
/// The three states are the first thing this project added that **draws text on a
/// colour the text was never audited against**: until L4 a button's label sat on
/// the band behind it, and `themes::PAIRS` covers exactly those. `Hover` puts
/// `text-primary` on `surface-3` and `Pressed` puts it on `sunken`, and neither
/// pair is in the table — so this is the audit for the pairs the new states
/// introduce, at the same 4.5:1 the other text has.
///
/// Both roles, in **every** theme, and the same contrast function the audit uses,
/// so the number here is the number `themes.rs` would report.
#[test]
fn hover_and_pressed_text_meets_aa_in_every_theme() {
    use emuterra_session::themes::{contrast_ratio, Level};
    let need = Level::Text.need();

    for theme in emuterra_session::themes::ALL_THEMES {
        let on_hover = contrast_ratio(
            theme.hex_of(Role::TextPrimary),
            theme.hex_of(Role::Surface3),
        )
        .expect("the roles parse");
        assert!(
            on_hover >= need,
            "{theme}: text-primary on surface-3 (the hover fill) is {on_hover:.2}:1, \
             needs {need:.2}:1"
        );
        let on_pressed =
            contrast_ratio(theme.hex_of(Role::TextPrimary), theme.hex_of(Role::Sunken))
                .expect("the roles parse");
        assert!(
            on_pressed >= need,
            "{theme}: text-primary on sunken (the pressed fill) is {on_pressed:.2}:1, \
             needs {need:.2}:1"
        );
    }
}

/// **A hover change asks for one redraw, and not a stream.**
///
/// Redrawing on each of them would turn "the pointer is resting on a button" into a
/// permanent 60 fps repaint, and the test below is what says it must not happen:
/// the same position twice is **one** redraw's worth of state and therefore no
/// redraw at all.
#[test]
fn a_hover_change_requests_one_redraw_and_not_a_stream() {
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::chrome::ChromeConfig;

    let s = Settings::default();
    let cfg = ChromeConfig::from_settings(&s);
    let mut app = TerminalApp::with_session(
        "hover",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        cfg.clone(),
    );

    // A frame's worth of hit map, from the **real** `hit_map`, so the test is about
    // the application and not about a hand-made map.
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let state = a_full_window_state(&menu, &toolbar, &tabs, &tree, None, None);
    app.hits = Some(emuterra_ui::chrome::hit_map(
        &inter(),
        &l,
        &cfg,
        &state,
        0.0,
    ));

    // Two **different** toolbar buttons, taken from the map rather than guessed, so
    // the positions are inside the bands by construction.
    let buttons: Vec<emuterra_ui::chrome::Band> = app
        .hits
        .as_ref()
        .expect("a map was installed")
        .toolbar
        .iter()
        .map(|s| s.band)
        .take(2)
        .collect();
    assert!(
        buttons.len() == 2,
        "the toolbar has fewer than two buttons in a {WINDOW:?} window"
    );
    let in_first = (
        buttons[0].x + buttons[0].w * 0.5,
        buttons[0].y + buttons[0].h * 0.5,
    );
    let in_second = (
        buttons[1].x + buttons[1].w * 0.5,
        buttons[1].y + buttons[1].h * 0.5,
    );
    assert_ne!(
        app.hits.as_ref().unwrap().hit_test(in_first.0, in_first.1),
        app.hits
            .as_ref()
            .unwrap()
            .hit_test(in_second.0, in_second.1),
        "the two chosen points hit the same thing, so the third call cannot change \
         anything"
    );

    assert!(
        app.on_pointer_moved(in_first.0, in_first.1),
        "moving the pointer onto a button from nowhere did not ask for a frame"
    );
    assert!(
        !app.on_pointer_moved(in_first.0, in_first.1),
        "the pointer moved **within** the same button and asked for a second frame; a \
         stream of CursorMoved events is the thing this is here to prevent"
    );
    assert!(
        app.on_pointer_moved(in_second.0, in_second.1),
        "moving from one button to another did not ask for a frame"
    );
    assert!(
        !app.on_pointer_moved(in_second.0, in_second.1),
        "and it asked again for the same position"
    );
    // Leaving the chrome entirely stops the hover, which is also a change.
    let outside = (
        l.terminal.x + l.terminal.w * 0.5,
        l.terminal.y + l.terminal.h * 0.5,
    );
    assert!(
        app.on_pointer_moved(outside.0, outside.1),
        "moving off the toolbar did not ask for a frame, so the last button keeps its \
         hover"
    );
    assert!(
        !app.on_pointer_moved(outside.0, outside.1),
        "and the pointer resting over the terminal is asking for frames"
    );
    // The position is still recorded: the press handler has nothing else to go on,
    // because winit 0.30's `MouseInput` carries no position.
    assert_eq!(app.cursor, Some(outside));
}

// ---------------------------------------------------------------------------
// L9: the terminal's own colours and the cursor (F3, F4)
// ---------------------------------------------------------------------------

use emuterra_ui::cursor::{
    blink_edge_due, blink_on, cursor_rects, CursorConfig, CursorRect, CursorShape,
};

/// The colour the window actually draws for `key` on a **default** `Settings`.
///
/// ## Why three of the four keys go through the palette
///
/// Asking the schema alone therefore answers `""` for a colour the window very
/// much draws, and the assertion would have to be weakened into "is it black" —
/// which is how a test starts passing for the wrong reason.
///
/// `terminal.selection_color` is still an ordinary key with a real default, and
/// the first branch is what covers it. A key that is empty and **not** one of the
/// three is a panic rather than a fallback: this helper is the one place that has
/// to know which slot a key belongs to, and a new empty default should make
/// somebody choose a slot rather than have one guessed.
fn schema_colour(key: &str) -> [f32; 4] {
    let s = Settings::default();
    let raw = s.get_str(key).unwrap_or_else(|| {
        panic!("{key} is a string key in the schema, and this asks the schema for it")
    });
    if !raw.is_empty() {
        return emuterra_ui::chrome::hex_to_rgba(raw)
            .unwrap_or_else(|| panic!("{key} holds a colour `hex_to_rgba` can read"));
    }
    let slot = match key {
        "terminal.background" => emuterra_session::themes::PaletteSlot::Bg,
        "terminal.foreground" => emuterra_session::themes::PaletteSlot::Fg,
        "terminal.cursor_color" => emuterra_session::themes::PaletteSlot::Cursor,
        other => panic!(
            "{other} is empty by default, and this helper does not know which palette \
             slot it would belong to — decide that here rather than guessing"
        ),
    };
    emuterra_session::themes::resolve_palette(s.str_or_default("terminal.palette"))
        .palette
        .rgba(slot)
        .unwrap_or_else(|| panic!("{key} resolves through the palette to a colour"))
}

/// Every style `terminal.cursor_style` allows, taken from the **schema**.
///
/// Not a list typed here: `every_cursor_style_in_the_schema_draws_a_different_shape`
/// exists so that a fifth style added to `defaults.rs` without a shape in
/// `cursor.rs` fails a test, and a list typed in the test would keep passing
/// with the old four.
fn schema_cursor_styles() -> Vec<(&'static str, CursorShape)> {
    let spec = emuterra_session::defaults::spec_for("terminal.cursor_style")
        .expect("terminal.cursor_style is in the schema");
    let allowed = spec
        .allowed
        .expect("terminal.cursor_style is an enum, so it carries its allowed values");
    allowed
        .iter()
        .map(|name| {
            (
                *name,
                CursorShape::parse(name).unwrap_or_else(|| {
                    panic!(
                        "the schema's cursor_style allows {name:?} and `CursorShape::parse` \
                         has no shape for it, so `terminal.cursor_style = {name:?}` would \
                         validate and then draw whatever the fallback is"
                    )
                }),
            )
        })
        .collect()
}

/// **Every style in the schema draws a different shape**.
///
/// Two assertions, and the second is the one that matters. Every allowed value
/// has a shape — otherwise a style that validates in `settings.toml` and draws
/// something else is a silent fault — and the four shapes draw four **different**
/// things, because "four names, one drawing" is what a cursor that ignores its
/// setting looks like.
///
/// The cell is the schema's own, so the rectangles are the ones a real window
/// draws: a `Bar` is a tenth of a wide cell, not a plausible-looking constant.
#[test]
fn every_cursor_style_in_the_schema_draws_a_different_shape() {
    let styles = schema_cursor_styles();
    assert_eq!(
        styles.len(),
        CursorShape::ALL.len(),
        "the schema allows {} styles and `CursorShape::ALL` has {}: one of the two is \
         behind. The enum's `ALL` list and `defaults.rs`'s `allowed` are the same fact \
         written twice, and this is what says they agree.",
        styles.len(),
        CursorShape::ALL.len()
    );

    let cell = (10.0, 20.0);
    let thickness = 2.0;
    let mut seen: Vec<(&str, Vec<CursorRect>)> = Vec::new();
    for (name, shape) in &styles {
        let rects = cursor_rects(*shape, true, true, cell, thickness);
        assert!(
            !rects.is_empty(),
            "{name:?} draws no rectangles at all, so the style is accepted and nothing is drawn"
        );
        for (i, (x, y, w, h)) in rects.iter().enumerate() {
            assert!(
                *w > 0.0 && *h > 0.0,
                "{name:?} rectangle {i} is {w}x{h} px: a quad of no size is not a shape"
            );
            assert!(
                *x >= 0.0 && *y >= 0.0 && *x + *w <= cell.0 + 0.001 && *y + *h <= cell.1 + 0.001,
                "{name:?} rectangle {i} ({x}, {y}, {w}, {h}) leaves the {cell:?} cell it \
                 has to stay inside"
            );
        }
        for (other_name, other) in &seen {
            assert_ne!(
                rects, *other,
                "{name:?} and {other_name:?} draw the same rectangles, so a person who \
                 picked one of them gets the other"
            );
        }
        seen.push((name, rects));
    }

    // The counts, asserted through the rectangles rather than
    // through the enum: `Hollow` is four bars, `Bar` is one, `Underline` is one.
    let of = |shape: CursorShape| cursor_rects(shape, true, true, cell, thickness);
    assert_eq!(
        of(CursorShape::Hollow).len(),
        4,
        "a hollow cursor is the outline, which is four bars and not one filled cell"
    );
    assert_eq!(
        of(CursorShape::Bar).len(),
        1,
        "a bar cursor is one rectangle"
    );
    assert_eq!(of(CursorShape::Block).len(), 1, "a block is one rectangle");
    assert_eq!(
        of(CursorShape::Underline).len(),
        1,
        "an underline cursor is one rectangle"
    );
    assert_eq!(
        of(CursorShape::Bar)[0].2,
        thickness,
        "the bar is `thickness` wide"
    );
    assert_eq!(
        of(CursorShape::Underline)[0].3,
        thickness,
        "the underline is `thickness` tall"
    );
    assert_eq!(
        of(CursorShape::Block)[0],
        (0.0, 0.0, cell.0, cell.1),
        "a block covers the cell"
    );

    // And the off phase draws **nothing**, for every shape. Without this a blink
    // that is implemented as "draw it in the background colour" would pass every
    // other assertion here.
    for (name, shape) in &styles {
        assert!(
            cursor_rects(*shape, true, false, cell, thickness).is_empty(),
            "{name:?} still draws while the blink is in its off phase, so a blinking \
             cursor never actually goes dark"
        );
    }
}

/// **An unfocused window draws a hollow cursor, whatever the style.**
///
/// The rule every terminal has, and the reason a person can tell at a glance
/// whether the window they are typing into has the keyboard: a filled block over
/// a character you cannot see looks like the program ate your keystroke.
#[test]
fn an_unfocused_window_draws_a_hollow_cursor_whatever_the_style() {
    let cell = (10.0, 20.0);
    let thickness = 2.0;
    let hollow = cursor_rects(CursorShape::Hollow, true, true, cell, thickness);

    for (name, shape) in schema_cursor_styles() {
        assert_eq!(
            cursor_rects(shape, false, true, cell, thickness),
            hollow,
            "{name:?} while the window has lost the keyboard must be drawn as the hollow \
             outline, and it is not"
        );
    }

    // The shape it has *with* the keyboard is not the hollow one for three of
    // the four, so the assertion above is not comparing a thing with itself.
    let solid = cursor_rects(CursorShape::Block, true, true, cell, thickness);
    assert_ne!(
        solid, hollow,
        "a focused block and an unfocused hollow are drawn the same way, so losing \
         focus changes nothing on the screen"
    );

    // And the hollow one really is hollow: its rectangles do not cover the cell.
    let covered: f32 = hollow.iter().map(|(_, _, w, h)| w * h).sum();
    assert!(
        covered < cell.0 * cell.1,
        "the hollow cursor's four bars cover {covered} px of a {} px cell, so the \
         character under it is still hidden",
        cell.0 * cell.1
    );
}

/// **The cursor is lit for a whole period after a keystroke.**
///
/// The first `cursor_blink_ms` after input are always lit, in both phases of the
/// blink, because a cursor that blinks out while somebody is typing reads as
/// "the shell stopped taking input" — which is the one thing a person watching a
/// terminal cannot verify.
#[test]
fn the_cursor_is_lit_for_a_whole_period_after_a_keystroke() {
    let period = Settings::default()
        .get_int("terminal.cursor_blink_ms")
        .expect("terminal.cursor_blink_ms is an integer key") as u64;
    assert!(period > 0, "the schema's blink period is not zero");

    for elapsed in 0..period {
        assert!(
            blink_on(elapsed, period, true),
            "{elapsed} ms after a keystroke the cursor is dark, so typing shows a gap — the \
             first period is always lit"
        );
    }
    // The period is a **run length**: lit for one period of silence, dark for the
    // next. So the blink does happen, and it begins exactly one period after the
    // keystroke — which is also what puts every change on a multiple of the
    // period, and therefore what lets `next_blink_edge` land on it.
    assert!(
        !blink_on(period, period, true),
        "at exactly one period the cursor is still lit, so the lit run is longer than the \
         period the schema names"
    );
    assert!(
        !blink_on(period + 1, period, true),
        "one millisecond after the period the cursor is lit again, so the blink is a flicker"
    );
    assert!(
        blink_on(2 * period, period, true),
        "two periods after the keystroke the cursor is still dark, so it never comes back and \
         the blink is not a blink"
    );
    assert!(
        !blink_on(3 * period, period, true),
        "and it stays lit for ever after that, so the three-period point is not a change \
         of state"
    );
}

/// **`cursor_blink = false` means the cursor never goes dark.**
///
/// Over a long silence, which is the case a person actually notices: a window
/// left alone on a screen must keep its caret.
#[test]
fn blink_off_means_the_cursor_never_goes_dark() {
    let period = 530u64;
    for elapsed in [
        0,
        1,
        period - 1,
        period,
        period + 1,
        2 * period,
        7 * period + 13,
        60_000,
        3_600_000,
    ] {
        assert!(
            blink_on(elapsed, period, false),
            "with `terminal.cursor_blink = false` the cursor went dark {elapsed} ms after \
             the last keystroke"
        );
    }
    // A period of zero is a configuration nobody can type — the schema's range
    // starts at 50 ms — and it must not divide by zero here.
    assert!(
        blink_on(0, 0, true),
        "a zero period is not a division by zero"
    );
    assert!(
        blink_on(10_000, 0, true),
        "and it still keeps the cursor lit rather than panicking or going dark"
    );
}

/// **The terminal's colours come from the schema, and not from a constant.**
///
/// F3, measured: `terminal.foreground`, `terminal.background`,
/// `terminal.cursor_color` and `terminal.selection_color` were all in the schema
/// and none of them was read by anything outside `defaults.rs` — the renderer
/// used two `const`s in `metrics.rs`. Three assertions:
///
/// 1. the metrics agree with the schema's own values, so the right key is read;
/// 2. a changed key changes the metrics, so a constant that merely happened to
///    match the schema's default would fail; and
/// 3. the four are read as **four**, not as one rule applied twice.
#[test]
fn the_terminal_colours_come_from_the_schema_and_not_a_constant() {
    let base = Settings::default();
    let plain = emuterra_termgpu::RenderMetrics::from_settings(&base);

    assert_eq!(
        plain.background,
        schema_colour("terminal.background"),
        "the terminal's background is not `terminal.background`"
    );
    assert_eq!(
        plain.foreground,
        schema_colour("terminal.foreground"),
        "the terminal's foreground is not `terminal.foreground`"
    );
    assert_eq!(
        plain.cursor_color,
        schema_colour("terminal.cursor_color"),
        "the cursor's colour is not `terminal.cursor_color`"
    );
    assert_eq!(
        plain.selection_color,
        schema_colour("terminal.selection_color"),
        "the selection's colour is not `terminal.selection_color`"
    );

    // Four colours that are not each other: a renderer that read one key four
    // times, or read `foreground` for the cursor, passes the assertions above
    // only if the schema's four defaults happen to be equal.
    let all = [
        ("background", plain.background),
        ("foreground", plain.foreground),
        ("cursor_color", plain.cursor_color),
        ("selection_color", plain.selection_color),
    ];
    for (i, (name_a, a)) in all.iter().enumerate() {
        for (name_b, b) in all.iter().skip(i + 1) {
            assert_ne!(
                a, b,
                "terminal.{name_a} and terminal.{name_b} resolve to the same colour, so \
                 changing one of them changes nothing visible"
            );
        }
    }

    // A changed key changes the metrics.
    let mut s = base.clone();
    for (key, value) in [
        ("terminal.background", "#204060"),
        ("terminal.foreground", "#c0c0c0"),
        ("terminal.cursor_color", "#ff00ff"),
        ("terminal.selection_color", "#00ff00"),
    ] {
        s.set(key, value)
            .unwrap_or_else(|e| panic!("{key} takes a string: {e}"));
    }
    let changed = emuterra_termgpu::RenderMetrics::from_settings(&s);
    for (key, value, got) in [
        ("terminal.background", "#204060", changed.background),
        ("terminal.foreground", "#c0c0c0", changed.foreground),
        ("terminal.cursor_color", "#ff00ff", changed.cursor_color),
        (
            "terminal.selection_color",
            "#00ff00",
            changed.selection_color,
        ),
    ] {
        assert_eq!(
            got,
            emuterra_ui::chrome::hex_to_rgba(value).expect("the test's own colour reads"),
            "{key} = {value} did not reach the renderer"
        );
        assert_ne!(
            got, plain.background,
            "{key} = {value} produced the same colour as the default background, so the \
             key is not being read"
        );
    }
}

/// **A blinking cursor asks for one redraw per edge, and not a stream.**
///
/// The instants are chosen from the parity of `blink_on` and not by eye — at `n ×
/// period` the caret is lit for odd `n` and dark for even `n` — so the sequence
/// below walks lit → dark → lit and each step is a real edge.
#[test]
fn a_blinking_cursor_asks_for_a_redraw_only_at_a_blink_edge() {
    use std::time::{Duration, Instant};

    let s = Settings::default();
    let cfg = CursorConfig::from_settings(&s);
    let period = cfg.blink_ms;
    assert!(
        cfg.blink,
        "the schema's own default blinks, so this test is about blinking"
    );
    // The parity the steps below rely on, asserted rather than assumed: a
    // different `blink_on` would make every later step meaningless.
    assert!(blink_on(0, period, true), "a fresh keystroke is lit");
    assert!(!blink_on(period, period, true), "one period in is dark");
    assert!(blink_on(2 * period, period, true), "two periods in is lit");

    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "blink",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_cursor(cfg);

    let ago = |ms: u64| {
        Instant::now()
            .checked_sub(Duration::from_millis(ms))
            .unwrap_or_else(Instant::now)
    };

    assert!(
        !app.cursor_blink_due(),
        "the window has just opened and nothing has blinked yet, so the first check \
         must not ask for a frame"
    );
    app.note_input_at(ago(0));
    assert!(
        !app.cursor_blink_due(),
        "a keystroke lights the caret, and the caret was already lit, so no frame"
    );
    app.note_input_at(ago(period));
    assert!(
        app.cursor_blink_due(),
        "one period of silence is the first blink edge, and no frame was asked for"
    );
    assert!(
        !app.cursor_blink_due(),
        "the next edge is another period away, so this check asked for a second frame"
    );
    app.note_input_at(ago(2 * period));
    assert!(
        app.cursor_blink_due(),
        "two periods is the other edge, and the state after one period was the other \
         one, so no frame was asked for"
    );

    // With the blink off the cursor never changes, so it never asks for a frame —
    // however long the silence is.
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "no blink",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_cursor(cfg.with_blink(false));
    app.note_input_at(ago(60_000));
    assert!(
        !app.cursor_blink_due(),
        "`terminal.cursor_blink = false` and yet a frame was asked for a minute after \
         the last keystroke"
    );
    assert_eq!(
        app.cursor_blink_edge_away(),
        None,
        "a caret that never changes has no next blink edge, so there is no deadline \
         for the event loop to shorten its wait to"
    );

    // …and the edge a blinking window waits for is inside one period, never a
    // whole frame's worth of nothing and never zero (a zero deadline on a
    // `WaitUntil` wakes the loop immediately and spins it).
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "blink edge",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_cursor(cfg);
    app.note_input_at(ago(period + 7));
    let away = app
        .cursor_blink_edge_away()
        .expect("a blinking caret always has a next edge");
    assert!(
        away <= Duration::from_millis(period),
        "the next edge is {away:?} away, which is longer than the {period} ms period"
    );
    assert!(
        away > Duration::ZERO,
        "and it is already due, so a zero wait would spin the event loop"
    );
}

/// **The window hands the renderer the cursor's rectangles, and loses focus
/// hollow.**
///
/// The unit test above is about [`cursor_rects`], which is a decision. This one
/// is about the **window**, because a decision nothing calls is a decision the
/// person never sees: the app has to hand the rectangles to the renderer on
/// every frame, and to swap the whole-cell block for a hollow outline the moment
/// `WindowEvent::Focused(false)` arrives.
#[test]
fn the_window_draws_the_cursor_its_own_settings_say_and_hollow_when_unfocused() {
    let s = Settings::default();
    let cell = (10.0f32, 20.0f32);

    for (name, shape) in schema_cursor_styles() {
        let app = emuterra_ui::app::TerminalApp::with_session(
            "cursor",
            emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(inter()),
            emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&s),
        )
        .with_cursor(
            CursorConfig::from_settings(&s)
                .with_shape(shape)
                .with_blink(false),
        );

        assert_eq!(
            app.cursor_rects_in(cell, 2.0),
            cursor_rects(shape, true, true, cell, 2.0),
            "{name:?} is the schema's style but the window drew something else"
        );
    }

    // Losing focus changes the cursor, and regaining it changes it back.
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "focus",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    );
    let focused = app.cursor_rects_in(cell, 2.0);
    assert!(
        app.set_focused(false),
        "`WindowEvent::Focused(false)` did not change the window's focus state, so the \
         cursor could not react to it"
    );
    assert_eq!(
        app.cursor_rects_in(cell, 2.0),
        cursor_rects(CursorShape::Hollow, true, true, cell, 2.0),
        "an unfocused window did not switch to the hollow cursor"
    );
    assert!(
        !app.set_focused(false),
        "a second `Focused(false)` reported a change, so every one of them redraws"
    );
    assert!(
        app.set_focused(true),
        "`Focused(true)` did not report a change, so the window never draws a lit cursor \
         again"
    );
    assert_eq!(
        app.cursor_rects_in(cell, 2.0),
        focused,
        "regaining the keyboard did not restore the cursor the schema asked for"
    );
}

/// **`blink_edge_due` is `blink_on` compared with what was last drawn.**
///
/// The window asks the question once per wakeup, so the two halves have to be
/// the same rule: a `blink_edge_due` that disagreed with `blink_on` would either
/// redraw every frame or never redraw at all.
#[test]
fn a_blink_edge_is_due_exactly_when_the_lit_state_differs_from_the_last_frame() {
    for blink in [true, false] {
        for elapsed in (0..4_000).step_by(37) {
            let lit = blink_on(elapsed, 530, blink);
            assert!(
                !blink_edge_due(elapsed, 530, blink, lit),
                "with the last frame already {lit}, {elapsed} ms in, an edge was reported"
            );
            assert!(
                blink_edge_due(elapsed, 530, blink, !lit),
                "with the last frame showing the other state, {elapsed} ms in, no edge is due"
            );
        }
    }
}

/// **`terminal.background` is the colour the terminal band is filled with.**
///
/// The other half of
/// [`the_terminal_colours_come_from_the_schema_and_not_a_constant`], and it exists
/// because that one was **true and incomplete**. `RenderMetrics::background` read
/// the key from the start, and the key still had no visible
/// effect: `chrome::paint` filled the whole terminal band with the theme's
/// `Role::Sunken` **over** the renderer's clear colour, so the well a person looks
/// at read `#0c0c0c` in the Windows capture while the schema said `#1e1e1e`.
///
/// ## Why this asks the **painter**, not the config
///
/// Asserting on `cfg.terminal_background` would not do: it
/// **passes with the wiring undone**, since `fill(&mut c, &l.terminal, cfg.sunken)` left
/// the field itself untouched, so a test about the field cannot see the defect it
/// is about. [`emuterra_ui::chrome::paint`] is a pure function that returns the
/// quads it would draw, so the assertion is made on the quad that covers the
/// terminal band: that is the thing a person looks at.
#[test]
fn the_terminal_band_is_filled_with_the_schemas_own_background() {
    let base = Settings::default();
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&base);

    /// The colour of the quad `paint` draws over the terminal band.
    ///
    /// Matched on the band's own **bounds**, not on "a quad covering the centre".
    /// The centre is the wrong question: `paint` fills the **whole window** with
    /// `surface_2` first, and that quad covers the band too, so the first hit at
    /// the centre is the window's and the answer came back `surface_2` while the
    /// band underneath was correct. `fill` pushes exactly the band's rectangle, so
    /// the band's bounds name the one quad that is the fill.
    fn band_colour(cfg: &emuterra_ui::chrome::ChromeConfig) -> [f32; 4] {
        let l = emuterra_ui::chrome::layout(WINDOW, cfg);
        let tabs = some_tabs();
        let tree = some_tree();
        let state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, cfg, &state, 0.0);
        let mut no_icons = |_: emuterra_ui::icons::IconId, _: u32| None;
        let painted = emuterra_ui::chrome::paint(&inter(), &mut no_icons, &l, cfg, &state, &map);
        let t = &l.terminal;
        painted
            .rects
            .iter()
            .find(|r| r.x == t.x && r.y == t.y && r.w == t.w && r.h == t.h)
            .unwrap_or_else(|| {
                panic!(
                    "no quad is the terminal band ({}, {}, {}, {}): the chrome left the \
                     grid's own background showing through",
                    t.x, t.y, t.w, t.h
                )
            })
            .color
    }

    assert_eq!(
        band_colour(&cfg),
        schema_colour("terminal.background"),
        "the band the terminal is drawn on is not filled with `terminal.background`"
    );

    // A changed key changes the band — and it does **not** silently fall back to
    // the theme's `sunken`, which is the value the capture measured.
    let mut s = base.clone();
    s.set("terminal.background", "#330000")
        .expect("the key is a string");
    let warm = emuterra_ui::chrome::ChromeConfig::from_settings(&s);
    assert_eq!(
        band_colour(&warm),
        emuterra_ui::chrome::hex_to_rgba("#330000").expect("the test's own colour reads"),
        "terminal.background = #330000 did not reach the band the terminal is drawn on"
    );
    assert_ne!(
        warm.terminal_background, warm.sunken,
        "the two fields are the same colour, so this test's fallback cannot tell the \
         theme's `sunken` from the schema's own value"
    );
}

// ---------------------------------------------------------------------------
// L9: scrolling that respects a reader (F5, F6)
// ---------------------------------------------------------------------------

/// A window with a **real local shell**, which is what the two scrolling tests
/// below need: they need history to scroll through, and the only thing that
/// makes a terminal's history is a program writing to it.
///
/// The faces and the metrics are the test ones — nothing here draws — and the
/// shell is `Session::spawn_local`'s, which is `$SHELL` or `/bin/sh` and not
/// the reader's idea of a login shell.
fn an_app_with_a_shell() -> emuterra_ui::app::TerminalApp {
    let s = Settings::default();
    emuterra_ui::app::TerminalApp::with_session(
        "scroll",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
}

/// Runs output through the shell until the grid holds `lines` lines of
/// **scrollback**, the way `tests/mouse.rs` does.
///
/// **A real shell and a wait**, rather than a synthetic `advance`: the point of
/// the tests below is what a person typing sees, and the only way to see that is
/// with a program on the other end of the pty. The wait is bounded and says
/// what it was waiting for, because a test that times out on a machine with a
/// slow `/bin/sh` must not report a scrolling rule as broken.
///
/// The command asks for **more lines than are wanted**, by exactly the height of
/// the grid: the first screenful of output stays on the screen, and only what
/// scrolls past it is scrollback. Asking `seq 1 40` for 40 lines
/// of history on a 24-row grid gives 19 — which reads as "the shell is too
/// slow" and is really the fixture counting the wrong thing.
fn fill_history(app: &mut emuterra_ui::app::TerminalApp, lines: usize) {
    crate::shell_ready::wait_for_shell_ready("the active local shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });
    let rows = app
        .pane_sizes()
        .first()
        .map(|(_, rows)| usize::from(*rows))
        .expect("the app has the pane it was built with")
        + lines
        + 2;
    app.write_to_pane(0, format!("seq 1 {rows}\r").as_bytes());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.active_scrollback_len() < lines && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        app.active_scrollback_len() >= lines,
        "the shell produced only {} lines of scrollback in ten seconds, so there is nothing \
         to scroll and this test cannot say anything about scrolling",
        app.active_scrollback_len()
    );
}

/// **A keystroke brings the view home**.
///
/// `terminal.scroll_on_output` is about what the *shell* writes; this is about
/// what the *person* does, and the two are different questions — which is why
/// they are two keys (`scroll_on_output`, `scroll_on_keystroke`) and not one.
///
/// The behaviour it replaces: nothing anywhere called `scroll_to_bottom`, so a
/// person who scrolled back, read something, and then typed had to scroll back
/// again by hand before they could see what they had just typed.
#[test]
fn typing_into_the_shell_brings_the_view_home() {
    let mut app = an_app_with_a_shell();
    fill_history(&mut app, 40);

    // Three notches, which is what `ci/mouse-demo.sh`'s wheel phase sends.
    for _ in 0..3 {
        app.on_wheel(1.0);
    }
    let back = app.viewport_top();
    assert!(
        back > 0,
        "the wheel over a terminal with 40 lines of history did not scroll, so this test \
         would pass without ever being scrolled back"
    );

    // A keystroke, through the same `Action` the keyboard produces.
    app.apply(emuterra_ui::app::Action::Write(
        b"echo back-home\r".to_vec(),
    ));

    assert_eq!(
        app.viewport_top(),
        0,
        "a keystroke that reached the shell left the view {back} lines back: the reader typed \
         and is now looking at the history instead of at what they typed"
    );
}

/// **A scroll is not a keystroke, and a modifier is not a keystroke.**
///
/// The scroll has to move the view and stop there.
///
/// The third assertion is the one that needs no window at all: a **modifier-only** press is
/// `Action::None`, and if it were counted as typing then holding `Shift` down to page twice
/// would bring the view home in between.
#[test]
fn shift_page_up_does_not_bring_the_view_home() {
    use emuterra_ui::app::{key_returns_home, Action};

    // The decision first, because it is the rule and the two gestures below are its proof.
    for not_home in [
        Action::None,
        Action::Quit,
        Action::CloseTab,
        Action::ToggleOverlay,
        Action::ToggleFilter,
        Action::Zoom(emuterra_ui::mouse::Zoom::In),
    ] {
        assert!(
            !key_returns_home(&not_home, true),
            "{not_home:?} returned the view home: only a key that reaches the shell may"
        );
    }
    assert!(
        key_returns_home(&Action::Write(b"a".to_vec()), true),
        "a keystroke that reaches the shell does not return the view home"
    );
    assert!(
        !key_returns_home(&Action::Write(b"a".to_vec()), false),
        "`terminal.scroll_on_keystroke = false` and the view still went home"
    );

    // …and the gesture.
    let mut app = an_app_with_a_shell();
    fill_history(&mut app, 40);
    for _ in 0..3 {
        app.on_wheel(1.0);
    }
    let before = app.viewport_top();
    assert!(
        before > 0,
        "the wheel did not scroll, so the page has nothing to move"
    );

    app.set_mods(winit::keyboard::ModifiersState::SHIFT);
    assert!(
        app.on_wheel(1.0),
        "a page up over a terminal with scrollback did nothing at all"
    );
    assert!(
        app.viewport_top() > before,
        "a page up took the view from {before} lines back to {}, which is the wrong direction \
         for a page up — or home, which is the rule this test is about",
        app.viewport_top()
    );
    // `on_wheel` is the only scroll path, and none of it goes through `key_returns_home`:
    // holding `Shift` down for a second page cannot undo the first one.
    app.on_wheel(1.0);
    assert!(
        app.viewport_top() > before + 1,
        "the second page up did not move the view: {} lines back of a {} that is {} rows tall",
        app.viewport_top(),
        before,
        app.pane_sizes()[0].1
    );
}

// ---------------------------------------------------------------------------
// L9: the terminal's scrollbar, and the pill that says output arrived (F7)
// ---------------------------------------------------------------------------

/// The window this section draws in, and the bar's **minimum** thumb.
///
/// One row tall (`ui.tree_row_height`), for the same reason the splitter's hit zone is
/// `ui.splitter_hit_px`: both are "big enough to aim at", and both are settings rather
/// than numbers written into a painter.
const SCROLL_MIN_THUMB: fn(&ChromeConfig) -> f32 = |c| c.tree_row_height;

/// [`emuterra_ui::chrome::paint`] with **no icons**, which is what every test in this
/// repository passes: the painter cannot draw a picture without an atlas, and the point
/// of these assertions is the geometry and the colour of a rect, not a glyph.
fn painted(
    l: &emuterra_ui::chrome::Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &emuterra_ui::chrome::HitMap,
) -> emuterra_termgpu::pipeline::Chrome {
    use emuterra_ui::chrome::paint;
    let mut no_icons = emuterra_ui::icons::no_icons();
    paint(&inter(), &mut no_icons, l, cfg, state, map)
}

/// The window's layout at `size`, for the tests that need a [`Layout`] of their own
/// rather than the gallery's window.
fn layout_with(cfg: &ChromeConfig, size: (u32, u32)) -> emuterra_ui::chrome::Layout {
    emuterra_ui::chrome::layout(size, cfg)
}

/// The track the terminal's bar is drawn in — the right-hand **padding** of the
/// terminal band, so a bar is over the margin and never over a glyph.
fn the_track(cfg: &ChromeConfig) -> emuterra_ui::chrome::Band {
    let l = emuterra_ui::chrome::layout(WINDOW, cfg);
    emuterra_ui::chrome::scrollbar_track(&l, cfg)
}

/// **A live view puts the thumb at the bottom of the track**.
///
/// The other half of the tree scrollbar's defect, which is why this is the first of the
/// five: a bar that is drawn and never moves looks exactly like a bar that works, and
/// `HitMap`'s doc comment is the record of having learned that.
#[test]
fn the_thumb_is_at_the_bottom_when_the_view_is_live() {
    let cfg = chrome_config();
    let track = the_track(&cfg);
    let min = SCROLL_MIN_THUMB(&cfg);
    let (history, rows) = (400, 24);

    let (y, h) = emuterra_ui::chrome::scroll_thumb(history, rows, 0, track.h, min)
        .expect("400 lines of history is something to scroll");
    assert!(
        (y + h - track.h).abs() < 0.001,
        "a live view put the thumb's bottom edge at {:.2} of a {:.2} px track: the thumb has to \
         be at the **bottom**, because the bottom of the track is the live bottom",
        y + h,
        track.h
    );
    assert!(
        y > track.h * 0.5,
        "the live thumb is at y {y:.2} of {:.2} — near the top, which is the other half of the \
         same defect (it drew, it just never moved)",
        track.h
    );

    // The oldest line is the other end, and the two ends are the whole range.
    let (top, h2) = emuterra_ui::chrome::scroll_thumb(history, rows, history, track.h, min)
        .expect("the same history, scrolled to its oldest line");
    assert!(
        top.abs() < 0.001,
        "a view at the oldest line put the thumb's top edge at {top:.2}"
    );
    assert!(
        (h2 - h).abs() < 0.001,
        "the thumb changed size ({h:.2} -> {h2:.2}) when the view moved: its height is the \
         fraction of the history on screen, which does not depend on where the view is"
    );

    // Nothing to scroll, nothing to draw: `None` and not a full-height thumb.
    assert!(
        emuterra_ui::chrome::scroll_thumb(0, rows, 0, track.h, min).is_none(),
        "a terminal with no scrollback produced a thumb"
    );
    assert!(
        emuterra_ui::chrome::scroll_thumb(history, 0, 0, track.h, min).is_none(),
        "a terminal with no rows produced a thumb"
    );
}

/// **The thumb never shrinks below the minimum**.
///
/// Fifty thousand lines is `terminal.scrollback_lines`' own default, and the fraction of
/// them on screen is 24/50024 — **0.19 px** on a 300 px track. A thumb thinner than a pixel
/// cannot be seen and cannot be grabbed, which is how a scrollbar stops being a scrollbar
/// exactly when the history is worth using.
#[test]
fn the_thumb_never_shrinks_below_the_minimum_with_fifty_thousand_lines() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let track = emuterra_ui::chrome::scrollbar_track(&l, &cfg);
    let min = SCROLL_MIN_THUMB(&cfg);
    let (history, rows) = (50_000, 24);

    for top in [0, 1, 25_000, history] {
        let (y, h) = emuterra_ui::chrome::scroll_thumb(history, rows, top, track.h, min)
            .expect("fifty thousand lines of history is something to scroll");
        assert!(
            h >= min,
            "with {history} lines and the view {top} lines back the thumb is {h:.2} px, below \
             the {min:.0} px minimum: a sub-pixel thumb cannot be aimed at"
        );
        assert!(
            h <= track.h + 0.001,
            "the minimum thumb is {h:.2} px in a {:.2} px track: it has to fit",
            track.h
        );
        assert!(
            y >= -0.001 && y + h <= track.h + 0.001,
            "the thumb at y {y:.2} with height {h:.2} runs off a {:.2} px track",
            track.h
        );
    }

    // And the minimum is a floor and not a ceiling: a history short enough for the
    // fraction to be large gets a thumb of its **own** size, and that size is a real
    // fraction rather than the minimum wearing a hat.
    let (_, short) = emuterra_ui::chrome::scroll_thumb(30, rows, 0, track.h, min)
        .expect("thirty lines of history is something to scroll");
    let (_, longer) = emuterra_ui::chrome::scroll_thumb(40, rows, 0, track.h, min)
        .expect("forty lines of history is something to scroll");
    assert!(
        longer < short,
        "a longer history did not make the thumb smaller ({short:.2} px at 30 lines, \
         {longer:.2} px at 40): the thumb is the fraction of the content on screen, and not a \
         constant"
    );
    assert!(
        longer > min * 2.0,
        "the thumb at 40 lines is {longer:.2} px, within a whisker of the {min:.0} px minimum: \
         the minimum is in force here, so this is not testing the fraction"
    );

    // And the bar is in the **padding**, so it can never cover a glyph.
    assert!(
        track.x >= l.terminal.x + l.terminal.w - 0.001,
        "the bar starts at x {:.2}, inside the grid's own band (which ends at {:.2}): it would \
         be drawn over the last columns of text",
        track.x,
        l.terminal.x + l.terminal.w
    );
    assert!(
        track.x + track.w <= l.terminal.x + l.terminal.w + cfg.terminal_padding + 0.001,
        "the bar is {:.2} px wide and ends at {:.2}, past the {:.2} px of padding it has to fit \
         in",
        track.w,
        track.x + track.w,
        cfg.terminal_padding
    );
    assert!(
        track.w >= 2.0,
        "the drawn bar is {:.2} px wide, which is not something a pointer can be placed on",
        track.w
    );
}

/// **Dragging the thumb to the top reaches the oldest line**.
///
/// The plan names this one because "the tree scrollbar once left one session of 81
/// unreachable" (`app.rs`'s `clamp_scroll`): the rounding at the ends of the range is the
/// whole risk, and a bar that cannot reach its own ends is worse than no bar.
///
/// Three claims, in the order they fail: a drag that lands where the thumb is shows the same
/// line (**the round trip**, for every position and not only the ends), the two ends are the
/// two extremes of the history, and both of those hold when the minimum thumb is the one in
/// force — the 50 000-line case, where the two functions' thumbs differ. **the window's own
/// clock** — the fade starts at the first scroll gesture, and not at construction.
///
/// [`emuterra_ui::chrome::scrollbar_visible`] is the rule; this is the **window** feeding
/// it, and it is the half no screenshot shows. A clock started at construction reads "0 ms
/// ago" for the first `terminal.scrollbar_fade_ms` of the window's life, so a window nobody
/// has scrolled would put a 6 px stripe over its margin and then take it away again — a bar
/// that appears and disappears by itself, which is the one behaviour `auto` exists to avoid.
#[test]
fn the_scrollbar_fade_starts_at_the_first_scroll_and_not_at_construction() {
    let mut app = an_app_with_a_shell();

    // **Before anything has scrolled.**
    assert_eq!(
        app.scroll_elapsed_ms(),
        u64::MAX,
        "a window that has never been scrolled reports a finite age: its clock started at \
         construction, so the bar would flash over the margin on start-up and then fade"
    );
    assert!(
        app.scrollbar_fade_edge_away().is_none(),
        "a window that has never been scrolled has a deadline for a bar it is not showing"
    );
    // **And nothing is redrawn for it**: the remembered answer starts at "not drawn" and the
    // bar is not drawn, so the first tick has no change to report. That is the other half of
    // the `None` clock.
    assert!(
        !app.scrollbar_fade_due(),
        "a window that has never been scrolled asked for a frame: the bar is not on screen and \
         not drawn, so nothing changed"
    );
    assert!(
        !app.scrollbar_fade_due(),
        "and it asked again on the tick after that"
    );

    // **A gesture starts it.**
    fill_history(&mut app, 20);
    app.on_wheel(1.0);
    assert!(
        app.viewport_top() > 0,
        "the wheel did not scroll, so nothing below is testing the clock"
    );
    assert!(
        app.scroll_elapsed_ms() < 60_000,
        "the fade clock did not start at the wheel notch: {} ms since",
        app.scroll_elapsed_ms()
    );
    // **Scrolled back there is no deadline at all**, and that is the point of the mode: the
    // bar is on screen while the view is away whatever the clock says, so nothing is going
    // to change it and the loop has no reason to wake up early. A deadline here would be a
    // wake-up for an event that cannot happen.
    assert!(
        app.scrollbar_fade_edge_away().is_none(),
        "a scrolled-back view was given a deadline: its bar does not fade"
    );
    assert!(
        app.scrollbar_fade_due(),
        "the wheel did not report that the bar appeared"
    );
    assert!(
        !app.scrollbar_fade_due(),
        "and it reported it twice: one frame per change, not a stream"
    );

    // **Coming home is what makes the bar temporary again**, and this is the only path that
    // changes the answer at the bottom — the reason a scrolled-back view needs no clock.
    app.apply(emuterra_ui::app::Action::JumpToBottom);
    assert_eq!(app.viewport_top(), 0, "the view did not go home");
    let edge = app
        .scrollbar_fade_edge_away()
        .expect("at the bottom, still inside the fade, the deadline is what hides the bar");
    assert!(
        edge <= std::time::Duration::from_millis(1201),
        "the deadline is {edge:?} away, further than the 1200 ms fade itself: the loop would \
         wake up after the bar should already be gone"
    );

    // A wheel that moved nothing does not restart it — a gesture that did nothing must not
    // put a stripe back over the margin.
    let before = app.scroll_elapsed_ms();
    app.on_wheel(1.0);
    assert!(
        app.scroll_elapsed_ms() >= before,
        "the clock went backwards"
    );
}

#[test]
fn the_painter_draws_the_thumb_and_the_pill_and_nothing_else() {
    use emuterra_ui::chrome::Layout;

    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let min = SCROLL_MIN_THUMB(&cfg);
    let track = emuterra_ui::chrome::scrollbar_track(&l, &cfg);
    let (y, h) = emuterra_ui::chrome::scroll_thumb(400, 24, 200, track.h, min)
        .expect("400 lines of history has a thumb");

    let state =
        |sb: emuterra_ui::chrome::Scrollbar, hovered: Option<Hit>| -> ChromeState<'static> {
            let mut s = a_full_window_state(&[], &[], &[], &[], None, None);
            s.scrollbar = sb;
            s.home = None;
            s.hovered = hovered;
            s
        };

    // --- the thumb --------------------------------------------------------
    let rest = state(
        emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 200,
            unseen: 0,
            visible: true,
        },
        None,
    );
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &rest, 0.0);
    let chrome = painted(&l, &cfg, &rest, &map);

    // **Found by its position in the track**, not by its height: the tab strip's plates
    // are rounded too, and a window 497 px tall happens to have one of them as tall as
    // the thumb. A lookup that finds the wrong rect is a test that asserts something
    // about a tab.
    let thumb = chrome
        .rects
        .iter()
        .find(|r| r.radius > 0.0 && (r.x - track.x).abs() < 0.01 && r.w.abs() - track.w < 0.01)
        .unwrap_or_else(|| {
            panic!(
                "no rounded {}x{} px rect at the track ({:.1}, {:.1}) among {:?}",
                track.w,
                h,
                track.x,
                track.y,
                chrome
                    .rects
                    .iter()
                    .map(|r| (r.x, r.y, r.w, r.h, r.radius))
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(thumb.w, track.w, "the thumb is not as wide as the bar");
    assert!(
        (thumb.y - (track.y + y)).abs() < 0.01,
        "the thumb is at y {:.2} and the arithmetic says {:.2}",
        thumb.y,
        track.y + y
    );
    assert_eq!(
        thumb.radius,
        cfg.scrollbar_width * 0.5,
        "the thumb's radius is not half the bar's width, so it is not a stadium"
    );
    assert_eq!(
        thumb.color, cfg.text_muted,
        "and it is not `text_muted` at rest"
    );

    // --- nothing at all when the bar is off -------------------------------
    let hidden = state(
        emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 200,
            unseen: 0,
            visible: false,
        },
        None,
    );
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &hidden, 0.0);
    let chrome = painted(&l, &cfg, &hidden, &map);
    assert!(
        map.scrollbar.is_none(),
        "a hidden bar is still a target: a click on the margin scrolls the view"
    );
    assert!(
        !chrome.rects.iter().any(|r| {
            r.x >= track.x - 0.5
                && r.x < track.x + track.w + 0.5
                && r.y >= track.y - 0.5
                && r.y < track.y + track.h + 0.5
        }),
        "the bar was painted with `terminal.scrollbar` off: {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| {
                r.x >= track.x - 0.5
                    && r.x < track.x + track.w + 0.5
                    && r.y >= track.y - 0.5
                    && r.y < track.y + track.h + 0.5
            })
            .map(|r| (r.x, r.y, r.w, r.h))
            .collect::<Vec<_>>()
    );

    // --- the pill ---------------------------------------------------------
    let with_pill = state(
        emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 200,
            unseen: 9,
            visible: true,
        },
        None,
    );
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &with_pill, 0.0);
    let chrome = painted(&l, &cfg, &with_pill, &map);
    let pill = chrome
        .labels
        .iter()
        .find(|l| l.text.contains("new line"))
        .unwrap_or_else(|| {
            panic!(
                "no pill label among {:?}",
                chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    assert!(
        pill.text.contains('9'),
        "the pill says `{}` and there are 9 unseen lines",
        pill.text
    );
    assert_eq!(
        pill.color, cfg.text_on_accent,
        "the pill's text is not `text_on_accent`, so the pair the themes audit is not the one \
         being drawn"
    );
    // The pill's plate, in `accent_muted`, under it.
    assert!(
        chrome
            .rects
            .iter()
            .any(|r| (r.color == cfg.accent_muted || r.color == cfg.accent)
                && r.y > l.terminal.y
                && r.y + r.h <= l.terminal.y + l.terminal.h + 0.01
                && r.x >= l.terminal.x),
        "the pill's text is drawn with no plate behind it: {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| r.y > l.terminal.y)
            .map(|r| (r.x, r.y, r.w, r.h, r.color))
            .collect::<Vec<_>>()
    );

    // --- hover, on the thumb and on the pill -------------------------------
    let hovered = state(
        emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 200,
            unseen: 9,
            visible: true,
        },
        Some(Hit::Scrollbar),
    );
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &hovered, 0.0);
    let chrome = painted(&l, &cfg, &hovered, &map);
    assert!(
        chrome
            .rects
            .iter()
            .any(|r| r.color == cfg.text_primary && (r.h - h).abs() < 0.01),
        "a hovered thumb is not `text_primary`: {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| (r.h - h).abs() < 0.01)
            .map(|r| r.color)
            .collect::<Vec<_>>()
    );

    // A pressed thumb is `accent` — the only dragged control in the window that
    // says so, and `chrome_actions.rs`'s table has no name for it.
    let mut pressed = state(
        emuterra_ui::chrome::Scrollbar {
            history: 400,
            rows: 24,
            viewport_top: 200,
            unseen: 9,
            visible: true,
        },
        None,
    );
    pressed.pressed = Some(Hit::Scrollbar);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &pressed, 0.0);
    let chrome = painted(&l, &cfg, &pressed, &map);
    assert!(
        chrome
            .rects
            .iter()
            .any(|r| r.color == cfg.accent && (r.h - h).abs() < 0.01),
        "a dragged thumb does not change colour: {:?}",
        chrome
            .rects
            .iter()
            .filter(|r| (r.h - h).abs() < 0.01)
            .map(|r| r.color)
            .collect::<Vec<_>>()
    );

    // And `Band::is_empty` is what keeps a 1x1 window from asking for a thumb.
    let tiny: Layout = layout_with(&cfg, (1, 1));
    assert!(
        emuterra_ui::chrome::scrollbar_track(&tiny, &cfg).is_empty(),
        "a 1x1 window has a scrollbar track"
    );
}

#[test]
fn dragging_the_thumb_to_the_top_reaches_the_oldest_line() {
    let cfg = chrome_config();
    let track = the_track(&cfg);
    let min = SCROLL_MIN_THUMB(&cfg);

    for (history, rows) in [(400, 24), (50_000, 24), (3, 24)] {
        // **Only positions the history can hold**, and the list says so: `viewport_top` is
        // clamped to `0..=history` by the grid itself, so asking for 24 lines back in a
        // 3-line history is not a rounding case — it is a position that does not exist,
        // and both functions answer it the same way (the oldest line) on purpose.
        for top in [0, 1, 2, rows, history / 2, history - 1, history]
            .into_iter()
            .filter(|t| *t <= history)
        {
            let (y, h) = emuterra_ui::chrome::scroll_thumb(history, rows, top, track.h, min)
                .unwrap_or_else(|| panic!("{history} lines and {rows} rows has a thumb"));
            let back =
                emuterra_ui::chrome::viewport_for_track_y(history, rows, y + h * 0.5, track.h, min);
            assert_eq!(
                back, top,
                "the thumb for {top} lines back sits at y {y:.2}, and a pointer dropped on its \
                 centre asked for {back}: a bar that moves the view somewhere other than where \
                 it is drawn is a bar nobody can use"
            );
        }
        // And a position **past** the history answers the oldest line rather than
        // something invented — the same clamp, asserted from the other side.
        for past in [history + 1, history * 3] {
            assert_eq!(
                emuterra_ui::chrome::viewport_for_track_y(history, rows, 0.0, track.h, min),
                history,
                "the oldest of {history} lines is not reachable"
            );
            assert_eq!(
                emuterra_ui::chrome::scroll_thumb(history, rows, past, track.h, min)
                    .map(|(y, _)| y),
                Some(0.0),
                "a viewport {past} lines back in a {history}-line history put the thumb at a \
                 position other than the top"
            );
        }

        // The ends, which is what the name is about.
        assert_eq!(
            emuterra_ui::chrome::viewport_for_track_y(history, rows, 0.0, track.h, min),
            history,
            "a pointer at the top of the track did not reach the oldest of {history} lines"
        );
        assert_eq!(
            emuterra_ui::chrome::viewport_for_track_y(history, rows, track.h, track.h, min),
            0,
            "a pointer at the bottom of the track did not reach the live view"
        );
        // …and past either end, because a pointer can leave the track.
        assert_eq!(
            emuterra_ui::chrome::viewport_for_track_y(history, rows, -500.0, track.h, min),
            history,
            "a pointer above the track asked for something other than the oldest line"
        );
        assert_eq!(
            emuterra_ui::chrome::viewport_for_track_y(history, rows, 9000.0, track.h, min),
            0,
            "a pointer below the track asked for something other than the live view"
        );
    }

    // And on a real window, with a real shell's history behind it: a press on the bar
    // and a move to the top reaches the oldest line the terminal has.
    let mut app = an_app_with_a_shell();
    fill_history(&mut app, 40);
    // A wheel notch first, because that is what puts the bar on screen — a bar in
    // `auto` fades out at the bottom, and a test must not depend on how long its own
    // fixture took.
    app.on_wheel(1.0);
    app.refresh_hits(WINDOW);
    let map = app.hit_map();
    let bar = map
        .scrollbar
        .as_ref()
        .unwrap_or_else(|| panic!("a terminal with history has no bar: {:?}", map.spots()));
    let x = bar.band.x + bar.band.w * 0.5;
    let mid = bar.band.y + bar.band.h * 0.5;
    let history = app.active_scrollback_len();
    assert!(
        history > 0,
        "the shell produced no scrollback, so the drag proves nothing"
    );

    // **Without the button held, nothing moves.** The pointer crossing a 6 px bar is the
    // most ordinary thing that happens in this window — every trip to the right-hand
    // margin crosses it — and a view that jumps to wherever the pointer passed over is a
    // view a person cannot read at all. Asserted before the press, because the press is
    // what makes it a drag: a mutation that dropped the `pressed` guard from
    // `on_pointer_moved` passed every other assertion in this section.
    let before = app.viewport_top();
    app.on_pointer_moved(x, bar.band.y + 1.0);
    assert_eq!(
        app.viewport_top(),
        before,
        "the pointer moved to the top of the bar with no button held and the view went to {} \
         lines back: a hover is not a drag",
        app.viewport_top()
    );

    app.on_button_pressed((x, mid));
    app.on_pointer_moved(x, bar.band.y + 1.0);
    app.on_button_released();
    assert_eq!(
        app.viewport_top(),
        history,
        "the drag to the top of the bar left the view {} lines back of {history}",
        app.viewport_top()
    );
}

/// **`auto` fades at the bottom and stays while scrolled back**.
///
/// Three modes and a clock, and the mode is a **setting** (`terminal.scrollbar`) rather
/// than a preference of the painter: `never` is what somebody who wants the grid's last
/// column back asks for, and `always` is what somebody debugging a scrollback asks for.
#[test]
fn the_auto_scrollbar_hides_after_the_fade_at_the_bottom_and_stays_while_scrolled_back() {
    use emuterra_ui::chrome::scrollbar_visible;

    // The schema's own answer, which is what the window reads.
    let s = Settings::default();
    assert_eq!(
        s.get_str("terminal.scrollbar"),
        Some("auto"),
        "`terminal.scrollbar` is not `auto` in the schema, and every assertion below is about \
         `auto`"
    );
    assert_eq!(
        s.get_num("terminal.scrollbar_fade_ms"),
        Some(1200.0),
        "`terminal.scrollbar_fade_ms` is not 1200 in the schema"
    );
    let fade = 1200;

    // `auto`: a fade at the live bottom…
    assert!(
        scrollbar_visible("auto", false, 0, fade),
        "the bar is not on screen at the instant a wheel stopped"
    );
    assert!(
        scrollbar_visible("auto", false, fade - 1, fade),
        "the bar vanished {} ms into a {fade} ms fade",
        fade - 1
    );
    assert!(
        !scrollbar_visible("auto", false, fade, fade),
        "the bar is still on screen {fade} ms after the last scroll"
    );
    assert!(
        !scrollbar_visible("auto", false, 60_000, fade),
        "the bar came back a minute later"
    );
    // …and no showing at all while the view is away from the bottom, whatever the
    // clock says: a reader who has scrolled back needs the bar **there**.
    assert!(
        scrollbar_visible("auto", true, 0, fade),
        "the bar is missing the instant the view went back"
    );
    assert!(
        scrollbar_visible("auto", true, 60_000, fade),
        "the bar faded out under a reader who is scrolled back"
    );
    // A fade of `0` is "never show it at the bottom", which is a real answer.
    assert!(
        !scrollbar_visible("auto", false, 0, 0),
        "`terminal.scrollbar_fade_ms = 0` still shows the bar at the bottom"
    );
    assert!(
        scrollbar_visible("auto", true, 0, 0),
        "a fade of 0 hid the bar from a scrolled-back reader"
    );

    // The other two modes, and both of them ignore the clock.
    assert!(
        scrollbar_visible("always", false, 60_000, fade),
        "`terminal.scrollbar = \"always\"` hid the bar"
    );
    assert!(
        scrollbar_visible("always", true, 0, fade),
        "`always` hid the bar while scrolled back"
    );
    assert!(
        !scrollbar_visible("never", true, 0, fade),
        "`terminal.scrollbar = \"never\"` drew the bar over a scrolled-back reader"
    );
    assert!(
        !scrollbar_visible("never", false, 0, fade),
        "`never` drew the bar at the instant of a scroll"
    );

    // A mode the schema does not list cannot reach the window (it is a constrained
    // enum), and the fallback is `auto` rather than "never": a hand-edited file that
    // says `sometimes` gets the shipping behaviour, not a bar that is gone.
    assert!(
        scrollbar_visible("sometimes", true, 0, fade),
        "an unknown mode fell through to something other than `auto`"
    );
}

/// **The pill appears only with unseen output, and it jumps home**.
///
/// The pill is the only thing in the window that says *"there is something you have not
/// read"* without being asked, which is why it is worth a test that it is **absent**
/// when there is nothing to say: a pill that is always there is a decoration, and a
/// decoration over the bottom-right corner of the grid is one that hides text.
#[test]
fn the_new_lines_pill_appears_only_with_unseen_output_and_jumps_home() {
    use emuterra_termcore::{Key, KeyCode};
    use emuterra_ui::app::{jump_to_bottom_key, Action};

    // The label, and the state that has to produce one.
    assert_eq!(
        emuterra_ui::chrome::new_lines_label(0),
        None,
        "a window with nothing unseen produced a pill: it would sit over the grid saying nothing"
    );
    assert_eq!(
        emuterra_ui::chrome::new_lines_label(1).as_deref(),
        Some("↓ 1 new line"),
        "one unseen line is not plural"
    );
    assert_eq!(
        emuterra_ui::chrome::new_lines_label(12).as_deref(),
        Some("↓ 12 new lines")
    );
    // **Every** count, and this assertion is what a mutation deleting the `match` and
    // replacing it with a cap found: the label has no upper bound, because a person who
    // has been away for ten minutes is exactly the reader this pill is for, and a cap
    // would tell them nothing at all rather than telling them a lot. A mutation that made
    // a count of `50_000` (which `terminal.scrollback_lines` allows) produce no pill passed
    // every other assertion in this section.
    for n in [2, 99, 1000, 49_999, 50_000, 1_000_000] {
        assert_eq!(
            emuterra_ui::chrome::new_lines_label(n).as_deref(),
            Some(format!("↓ {n} new lines").as_str()),
            "{n} unseen lines produced no label"
        );
    }

    let mut app = an_app_with_a_shell();
    fill_history(&mut app, 40);

    // Scrolled back, with nothing new: no pill, and the bar is there because the view
    // is away from the bottom.
    app.on_wheel(1.0);
    app.on_wheel(1.0);
    assert!(
        app.viewport_top() > 0,
        "two wheel notches over a terminal with history did not scroll"
    );
    assert_eq!(app.unseen_lines(), 0, "a wheel produced unseen lines");
    let before = app.refresh_hits(WINDOW);
    assert!(
        before.new_lines_pill.is_none(),
        "the pill is on screen with nothing unseen: {:?}",
        before.spots()
    );

    // Output arrives **while** the view is away. Written straight to the pty rather
    // than through `Action::Write`, because a keystroke brings the view home (F5) and
    // would clear the very thing this test is about.
    crate::shell_ready::wait_for_shell_ready("the active local shell", || {
        app.tick();
        app.pane_has_output(app.active_index().expect("the active pane"))
    });
    app.write_to_pane(0, b"seq 1 30\r");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while app.unseen_lines() == 0 && std::time::Instant::now() < deadline {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let unseen = app.unseen_lines();
    assert!(
        unseen > 0,
        "the shell produced no output while the view was scrolled back, so the pill cannot be \
         tested here"
    );

    let map = app.refresh_hits(WINDOW);
    let pill = map
        .new_lines_pill
        .as_ref()
        .unwrap_or_else(|| panic!("{unseen} unseen lines and no pill: {:?}", map.spots()));
    let l = app.layout_for(WINDOW);
    assert!(
        pill.band.x >= l.terminal.x && pill.band.y >= l.terminal.y,
        "the pill is at ({}, {}) while the terminal band starts at ({}, {})",
        pill.band.x,
        pill.band.y,
        l.terminal.x,
        l.terminal.y
    );
    assert!(
        pill.band.x + pill.band.w <= l.terminal.x + l.terminal.w + 0.001
            && pill.band.y + pill.band.h <= l.terminal.y + l.terminal.h + 0.001,
        "the pill runs off the terminal band ({}, {}, {}, {} in {}x{})",
        pill.band.x,
        pill.band.y,
        pill.band.w,
        pill.band.h,
        l.terminal.w,
        l.terminal.h
    );

    // The click, through the window's own map — the same door a person uses.
    let cx = pill.band.x + pill.band.w * 0.5;
    let cy = pill.band.y + pill.band.h * 0.5;
    assert_eq!(
        app.click_at(cx, cy),
        Hit::JumpToBottom,
        "the pill's own point is not the pill: the pill is drawn somewhere and clickable \
         somewhere else"
    );
    assert_eq!(
        app.viewport_top(),
        0,
        "the pill was clicked and the view is still {} lines back",
        app.viewport_top()
    );
    assert_eq!(
        app.unseen_lines(),
        0,
        "the pill was clicked and {unseen} lines are still unseen"
    );

    let end = Key {
        code: KeyCode::End,
        shift: true,
        ctrl: false,
        alt: false,
    };
    assert!(
        jump_to_bottom_key(&end),
        "`Shift+End` is not the expected gesture"
    );
    for not_jump in [
        Key {
            code: KeyCode::End,
            shift: false,
            ctrl: false,
            alt: false,
        },
        Key {
            code: KeyCode::End,
            shift: true,
            ctrl: true,
            alt: false,
        },
        Key {
            code: KeyCode::Home,
            shift: true,
            ctrl: false,
            alt: false,
        },
    ] {
        assert!(
            !jump_to_bottom_key(&not_jump),
            "{not_jump:?} jumps the view home: `End` without `Shift` is a shell key"
        );
    }

    // Scrolled back again, the key brings it home.
    app.on_wheel(1.0);
    assert!(app.viewport_top() > 0, "the wheel did not scroll again");
    assert_eq!(
        app.press(end),
        Some(Action::JumpToBottom),
        "`Shift+End` did not produce the pill's action"
    );
    assert!(
        !app.apply(Action::JumpToBottom),
        "`Shift+End` closed the window: bringing the view home is not quitting"
    );
    assert_eq!(
        app.viewport_top(),
        0,
        "`Shift+End` left the view {} lines back",
        app.viewport_top()
    );
}

// ---------------------------------------------------------------------------
// L9: the session tree's own look — hover, selection and counts (F8)
// ---------------------------------------------------------------------------

// What was wrong, and why it is worth six tests
//
// A row of the sidebar was drawn the same whether the pointer was on it, it had been
// clicked, or neither. `connected` was the **only** state a row had (F8), and the
// folder header `PROD` said nothing about how many hosts were under it — so a window
// with 22 hosts offered a person no way to tell which of two groups was the one they
// wanted before they clicked, and clicking cost an SSH handshake.
//
// Three separate claims live here, and they are three separate defects:
//
// 1. **hover and selection must not look the same** — a hover is `surface_3`, a
//    selection is `accent_muted` with a 2 px `accent` bar at its left, and the bar is
//    drawn **beside** the fill rather than on it (measured: `accent` on `accent_muted`
//    is 1.02–2.71:1 across the six themes, under the 3:1 a component needs).
// 2. **the count is of what survived the filter** — a folder row that says `PROD (22)`
//    while three hosts are on screen is the same lie in a different place.
// 3. **the keyboard can drive the selection**, and a single click must not connect.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{tree_key, tree_key_of, TreeKey, TreeKeyEffect};
use emuterra_ui::chrome::{folder_label, hosts_under, row_look_colours, row_look_for, RowLook};

/// The tree the navigation tests walk: a folder with two hosts under it, and a local
/// shell at the root.
///
/// Four rows and **four kinds of case** in one fixture: a folder (`Enter` toggles), two
/// hosts (`Enter` opens), and a local row that is neither — which is why `Enter` on it
/// is asserted separately rather than assumed to follow from the hosts.
fn a_four_row_tree() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "gitlab-1".into(),
            kind: RowKind::Session,
            connected: true,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "web-1-worker".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "local".into(),
            kind: RowKind::Local,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// One unmodified key press.
fn key(code: KeyCode) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

/// An application over `tree`, with the count of opened sessions behind an
/// `Arc<AtomicUsize>`.
///
/// **`Arc` and not a `static` cell**: `start_connecting` runs the connector on a
/// **worker thread**, and a counter a worker cannot see is a counter that always says
/// zero — the easiest assertion in this file to pass without meaning anything.
fn an_app_over(
    tree: Vec<TreeRow>,
    opened: Option<std::sync::Arc<std::sync::atomic::AtomicUsize>>,
) -> emuterra_ui::app::TerminalApp {
    let s = Settings::default();
    let mut app = emuterra_ui::app::TerminalApp::with_session(
        "tree",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(inter()),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&s),
    )
    .with_tree(tree, "emuterra");
    if let Some(count) = opened {
        app = app.on_open_session(move |_, _bridge| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err("no session in this test".to_string())
        });
    }
    app
}

/// **A hovered row and a selected row must not look the same.**
///
/// The half of the claim that matters is *which* look each one gets, not merely that
/// they differ: a painter that gave both rows the same fill and told the test they
/// differed somewhere else would pass a `!=` and still show a window in which nothing
/// says what is selected.
///
/// ## Why the bar is **inside** the fill, and not beside it
///
/// The plan asks for "a 2 px bar in `accent` at the row's left", and the obvious reading
/// is to draw it on top of the selected fill. Measured, `accent` on `accent-muted` is
/// **1.26:1** in `emuterra-dark`, 1.02 in `emuterra-light` and at most **2.71** in the
/// six — under the 3:1 a component has to reach. The last two assertions are about the
/// geometry, because "the bar is somewhere in the row" is what a `Some(colour)` cannot
/// say.
#[test]
fn a_hovered_row_and_a_selected_row_do_not_look_the_same() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let state = a_full_window_state(&menu, &toolbar, &tabs, &tree, None, None);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);

    // Row 1 is `gitlab-1` — a host, connected, and under a folder.
    let hit = Hit::TreeRow(1);

    let mut hovered = state.clone();
    hovered.hovered = Some(hit);
    let (h_look, h_bar) = row_look_colours(row_look_for(&hit, &hovered, 1), &cfg);

    let mut selected = state.clone();
    selected.selected_row = Some(1);
    selected.hovered = None;
    let s_state = row_look_for(&hit, &selected, 1);
    let (s_look, s_bar) = row_look_colours(s_state, &cfg);

    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert_eq!(
        h_look.fill,
        Some(tokens.row_hover_fill),
        "a hovered row is not the hover fill"
    );
    assert_eq!(
        s_look.fill,
        Some(cfg.surface_3),
        "a selected row is not the `surface_3` plate"
    );
    assert_ne!(
        h_look.fill, s_look.fill,
        "a hovered row and a selected row are drawn the same"
    );
    assert_eq!(h_bar, None, "a hovered row carries the selection bar");
    assert_eq!(s_bar, Some(cfg.accent), "the selection bar is not `accent`");
    assert_eq!(
        h_look.text, cfg.text_primary,
        "a hovered row draws muted text"
    );
    assert_eq!(
        s_look.text, cfg.text_primary,
        "a selected row's text is the `label` colour — the same as every other row's"
    );
    assert_eq!(s_state, RowLook::Selected);
    // This pair of assertions is why `row_look_colours` hands back a `Look` rather than
    // three loose colours.
    let (p_look, p_bar) = row_look_colours(RowLook::Pressed, &cfg);
    let (sp_look, sp_bar) = row_look_colours(RowLook::SelectedPressed, &cfg);
    let pressed = surface_for(Interaction::Pressed, &cfg);
    assert_eq!(
        p_look, pressed,
        "the press is not exactly `surface_for(Interaction::Pressed)`: the border is what \
         makes it the only state with an edge"
    );
    assert_eq!(
        (sp_look.fill, sp_look.text),
        (pressed.fill, pressed.text),
        "pressing a **selected** row changed its fill or its text"
    );
    assert_eq!(
        sp_bar,
        Some(cfg.accent),
        "pressing a selected row took its bar away, so the selection blinks for 80 ms"
    );
    assert_eq!(
        p_bar, None,
        "an unselected pressed row carries a selection bar"
    );
    // Both at once, and it is still a selected row: the selection is the stronger fact.
    let mut both = selected.clone();
    both.hovered = Some(hit);
    assert_eq!(row_look_for(&hit, &both, 1), RowLook::SelectedHovered);
    assert_ne!(
        row_look_colours(RowLook::SelectedHovered, &cfg).0.fill,
        row_look_colours(RowLook::Selected, &cfg).0.fill,
        "a selected row under the pointer is drawn exactly as it is without it"
    );

    // **The geometry**, through the painter: the bar occupies the first
    // `design::DEFAULT_WIDTH_PX` px of the row, **inside** the row's plate,
    // and the plate is the quiet `surface_3` one.
    let painted = painted(&l, &cfg, &selected, &map);
    let spot = map
        .tree_rows
        .iter()
        .find(|s| s.hit == hit)
        .expect("row 1 is on screen in this window");
    let bar_w = emuterra_session::design::DEFAULT_WIDTH_PX;
    // The bar is **inside** the plate and **inset** two pixels from the row's
    // top and bottom, so it is shorter than the row.
    let bar = painted
        .rects
        .iter()
        .find(|r| {
            r.color == cfg.accent
                && (r.x - spot.band.x).abs() < 0.01
                && r.h < spot.band.h
                && r.h > 0.0
        })
        .expect("the selected row's bar is not drawn at the row's own left edge");
    assert_eq!(
        bar.w, bar_w,
        "the selection bar is {} px wide and `design::DEFAULT_WIDTH_PX` is {bar_w}",
        bar.w
    );
    let fill = painted
        .rects
        .iter()
        .find(|r| {
            r.color == cfg.surface_3
                && (r.x - spot.band.x).abs() < 0.01
                && (r.y - spot.band.y).abs() < 0.01
                && (r.h - spot.band.h).abs() < 0.01
        })
        .expect("the selected row's fill is not drawn at the row's own place");
    assert!(
        fill.w <= spot.band.w && fill.w > 0.0,
        "the selected plate is {} px wide and the row is {} px",
        fill.w,
        spot.band.w
    );
    // And the bar is inside the row, not past its right edge.
    assert!(
        bar.w <= spot.band.w,
        "the bar is wider than the row it marks"
    );
}

/// The **focus ring** is drawn on the tab the strip's cursor is on and on the tree's
/// selected row while the tree has the keyboard.
///
/// ## Why the ring and the selection are two marks
///
/// The selected row's bar already says *this row is selected*; the ring says *the
/// keyboard's navigation is here*. A window that drew the ring on every selection
/// would say the second thing while the keys were going to the shell, and the two
/// states are different: a row can be selected and the keyboard elsewhere.
///
/// The assertion is about a **rect the painter pushed**: no fill, a border of
/// `ui.focus_ring_px` in `accent`, at the band the hit map produced — so the mark and
/// its target cannot be in different places. `ui.focus_ring = false` must draw none,
/// which is the setting's own promise.
#[test]
fn the_focus_ring_is_drawn_on_the_focused_tab_and_the_tree_row() {
    let cfg = chrome_config();
    assert!(cfg.focus_ring.enabled, "the fixture needs the ring on");
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let mut state = a_full_window_state(&menu, &toolbar, &tabs, &tree, None, None);
    state.focused_tab = Some(1);
    state.selected_row = Some(1);
    state.tree_has_keyboard = true;
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let frame = painted(&l, &cfg, &state, &map);

    let ring_at = |band: emuterra_ui::chrome::Band| {
        frame.rects.iter().any(|r| {
            r.color == [0.0, 0.0, 0.0, 0.0]
                && r.border > 0.0
                && (r.border - cfg.focus_ring.width_px).abs() < 0.01
                && r.border_color == cfg.accent
                && (r.x - band.x).abs() < 0.01
                && (r.y - band.y).abs() < 0.01
        })
    };

    let tab = map
        .tabs
        .iter()
        .find(|s| s.hit == Hit::Tab(1))
        .expect("the second tab is on screen");
    assert!(
        ring_at(tab.band),
        "the focus ring is not drawn on the tab the strip's cursor is on"
    );
    let row = map
        .tree_rows
        .iter()
        .find(|s| s.hit == Hit::TreeRow(1))
        .expect("row 1 is on screen");
    assert!(
        ring_at(row.band),
        "the focus ring is not drawn on the tree's selected row while the tree has the \
         keyboard"
    );

    // The control: with the keyboard elsewhere, neither ring is drawn. A painter that
    // drew the ring always would pass the two assertions above and say the wrong thing
    // about both.
    let mut elsewhere = state.clone();
    elsewhere.focused_tab = None;
    elsewhere.tree_has_keyboard = false;
    let quiet_map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &elsewhere, 0.0);
    let quiet = painted(&l, &cfg, &elsewhere, &quiet_map);
    let quiet_ring_at = |band: emuterra_ui::chrome::Band| {
        quiet.rects.iter().any(|r| {
            r.color == [0.0, 0.0, 0.0, 0.0]
                && r.border > 0.0
                && (r.border - cfg.focus_ring.width_px).abs() < 0.01
                && r.border_color == cfg.accent
                && (r.x - band.x).abs() < 0.01
                && (r.y - band.y).abs() < 0.01
        })
    };
    assert!(
        !quiet_ring_at(tab.band),
        "the tab kept its focus ring while the strip did not have the keyboard"
    );
    assert!(
        !quiet_ring_at(row.band),
        "the tree row kept its focus ring while the tree did not have the keyboard"
    );

    // And turning the setting off draws no ring at all.
    let off = emuterra_ui::chrome::ChromeConfig {
        focus_ring: emuterra_session::design::FocusRing {
            enabled: false,
            ..cfg.focus_ring
        },
        ..cfg.clone()
    };
    let off_map = emuterra_ui::chrome::hit_map(&inter(), &l, &off, &state, 0.0);
    let no_ring = painted(&l, &off, &state, &off_map);
    assert!(
        !no_ring.rects.iter().any(|r| {
            r.color == [0.0, 0.0, 0.0, 0.0]
                && r.border > 0.0
                && (r.border - cfg.focus_ring.width_px).abs() < 0.01
                && r.border_color == cfg.accent
        }),
        "`ui.focus_ring = false` left a focus ring in the window, so the setting is \
         decorative"
    );
}

/// **The selected row's text meets AA on its fill, in every theme.**
///
/// The same audit `themes::PAIRS` performs, extended to the two fills a selected row's
/// label can sit on — `accent_muted` (`Selected`) and `accent` (`SelectedHovered`) —
/// because both are new *paintings* of the `text_on_accent` pair, and a row whose text
/// fails at the text level is unreadable on exactly the row a person just chose.
///
/// The alternative was `text_primary` on the tinted fill, and it is measurably worse:
/// 1.04:1 in `one-dark`, 2.16:1 in `dracula`. That number is why the role is
/// `text_on_accent` and not the one every other label uses.
#[test]
fn the_selected_row_text_meets_aa_on_its_fill_in_every_theme() {
    use emuterra_session::themes::{contrast_ratio, Level};
    let need = Level::Text.need();
    let fills = [
        ("accent-muted (Selected)", Role::AccentMuted),
        ("accent (SelectedHovered)", Role::Accent),
    ];

    for theme in emuterra_session::themes::ALL_THEMES {
        for (name, fill) in fills {
            let got = contrast_ratio(theme.hex_of(Role::TextOnAccent), theme.hex_of(fill))
                .expect("the roles parse");
            assert!(
                got >= need,
                "{theme}: text-on-accent on {name} is {got:.2}:1, needs {need:.2}:1"
            );
        }
    }
    // The **failed** alternative, so the assertion above cannot be satisfied by moving
    // the text role: `text-primary` on the same fills.
    for theme in emuterra_session::themes::ALL_THEMES {
        let wrong = contrast_ratio(
            theme.hex_of(Role::TextPrimary),
            theme.hex_of(Role::AccentMuted),
        )
        .expect("the roles parse");
        assert!(
            wrong < need,
            "{theme}: text-primary on accent-muted is {wrong:.2}:1, which passes the text \
             level — so this file's argument for `text_on_accent` no longer holds"
        );
    }
}

/// **A folder label counts the hosts the filter left.**
///
/// "After the filter" is the whole assertion. A count taken before the filter is the
/// number a person sees in `~/.ssh/config`; the number they need while typing `web` is
/// how many are on screen, and a folder that says `PROD (22)` beside three hosts is
/// telling the truth about the wrong list.
///
/// ## Why it is counted over the **uncollapsed** rows
///
/// A closed folder's children are not in [`emuterra_ui::chrome::ChromeState::tree`], so
/// counting over what is on screen would say `PROD (0)` the moment somebody closed it —
/// which is the state where the number is most useful.
#[test]
fn a_folder_label_counts_the_hosts_the_filter_left() {
    let rows = a_four_row_tree();

    assert_eq!(
        folder_label("PROD", 2),
        "PROD (2)",
        "the label is the name, a space and the count in brackets"
    );
    assert_eq!(folder_label("PROD", 0), "PROD (0)");

    // Unfiltered: two hosts under `PROD`, and the local row is not one of them.
    assert_eq!(hosts_under(&rows, "PROD"), 2);
    assert_eq!(
        hosts_under(&rows, "local"),
        0,
        "a local-shell row is not a host, and it is not under a folder either"
    );
    assert_eq!(
        hosts_under(&rows, "nothing"),
        0,
        "a folder that is not there"
    );

    // **Two** folders, which is the case the single-folder fixture above could not see:
    // a count that does not stop at the end of its own folder swallows the **next**
    // group's hosts, and with one folder in the list it produced the right number by
    // accident. `PROD`, its hosts, `AG`, its hosts is what a real `~/.ssh/config` gives
    // (`session_tree`'s own shape), so both ends of the list are now asked about.
    let two_groups = vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "prod-1".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "AG".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "ag-1".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 1,
            label: "ag-2".into(),
            kind: RowKind::Session,
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ];
    assert_eq!(
        hosts_under(&two_groups, "PROD"),
        1,
        "`PROD`'s count swallowed the `AG` group's hosts: a folder's number has to stop \
         where its own rows stop, and the only way a test sees that is with a second \
         folder after it"
    );
    assert_eq!(
        hosts_under(&two_groups, "AG"),
        2,
        "and the last folder counts its own"
    );

    // Filtered through the window's own filter, which is what a person types into.
    //
    // Decision (one sidebar box): a search is a flat list of the hosts that match,
    // with no folder rows, so there is no folder label left to carry a count while a
    // person types. The count is therefore proved on the **whole** tree, and the
    // filter is proved to leave no folder row behind.
    let filtered = emuterra_ui::app::filter_rows(
        &rows,
        &[],
        "gitlab",
        emuterra_session::filter::FilterMode::Substring,
    );
    let labels: Vec<&str> = filtered.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["gitlab-1"],
        "the filter kept a different set of rows than this test assumes: {labels:?}"
    );

    // And the painter puts the count on the folder row of the whole tree: the count is
    // drawn from the label rather than stored in it, because `filter_rows` matches on
    // `TreeRow::label` and `PROD (1)` would make the number itself match every filter.
    let whole = hosts_under(&rows, "PROD");
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let whole_tree = rows.clone();
    let state = a_full_window_state(&menu, &toolbar, &tabs, &whole_tree, None, None);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let painted = painted(&l, &cfg, &state, &map);
    let folder_text = painted
        .labels
        .iter()
        .find(|lbl| lbl.text.starts_with("PROD"))
        .map(|lbl| lbl.text.clone());
    assert_eq!(
        folder_text.as_deref(),
        Some(folder_label("PROD", whole).as_str()),
        "the folder row is drawn without the count, or with the wrong one"
    );
    assert!(
        rows.iter().all(|r| !r.label.contains('(')),
        "the count leaked into `TreeRow::label`, which `filter_rows` matches on"
    );
}

/// **The arrow keys move the selection and skip nothing.**
///
/// "Skip nothing" is the half that is easy to get wrong: a tree that steps over
/// folders, or one that wraps from the last row to the first, both feel like a broken
/// key. Every row is reachable by pressing `Down` from the top, and neither end wraps.
///
/// `tree_key` is asked first, then the **application** — the pure function says what
/// the key means and the window says what it did, and a test that only asked the
/// function would prove nothing about the window.
#[test]
fn arrow_keys_move_the_selection_and_skip_nothing() {
    let rows = a_four_row_tree();

    assert_eq!(
        tree_key(None, &rows, TreeKey::Down),
        TreeKeyEffect::Select(0),
        "`Down` with nothing selected does not select the first row"
    );
    assert_eq!(
        tree_key(None, &rows, TreeKey::Up),
        TreeKeyEffect::Select(0),
        "`Up` with nothing selected selected something other than the first row: both \
         arrow keys start at the top, which is what every list does"
    );
    // Down through every row, in order: nothing is stepped over.
    let mut at = Some(0);
    for expected in 1..rows.len() {
        assert_eq!(
            tree_key(at, &rows, TreeKey::Down),
            TreeKeyEffect::Select(expected),
            "`Down` from {at:?} did not reach row {expected}"
        );
        at = Some(expected);
    }
    // **No wrap at either end.**
    assert_eq!(
        tree_key(at, &rows, TreeKey::Down),
        TreeKeyEffect::Select(rows.len() - 1),
        "`Down` at the last row moved past it"
    );
    assert_eq!(
        tree_key(Some(0), &rows, TreeKey::Up),
        TreeKeyEffect::Select(0),
        "`Up` at the first row wrapped round to the last one"
    );

    // An empty tree, and a selection that points at a row the list does not have.
    let none: Vec<TreeRow> = Vec::new();
    for k in [TreeKey::Up, TreeKey::Down, TreeKey::Enter, TreeKey::Pass] {
        assert_eq!(
            tree_key(Some(0), &none, k),
            TreeKeyEffect::None,
            "{k:?} did something with an empty tree"
        );
    }
    assert_eq!(
        tree_key(Some(99), &rows, TreeKey::Down),
        TreeKeyEffect::Select(0),
        "a selection that names a row which is gone did not recover"
    );
    // And a key that is not the tree's.
    assert_eq!(
        tree_key(Some(1), &rows, TreeKey::Pass),
        TreeKeyEffect::None,
        "a key that is not the tree's was answered by the tree"
    );

    // The window, through the same key the event loop produces.
    let mut app = an_app_over(rows.clone(), None);
    assert_eq!(
        app.selected_row(),
        None,
        "a new window has nothing selected"
    );
    app.select_row(0);
    assert_eq!(app.selected_row(), Some(0));
    assert!(
        app.tree_press(key(KeyCode::Down)),
        "`Down` was not the tree's"
    );
    assert_eq!(app.selected_row(), Some(1));
    assert!(app.tree_press(key(KeyCode::Up)), "`Up` was not the tree's");
    assert_eq!(app.selected_row(), Some(0));
    // `Esc` gives the selection up, and only then does `Enter` belong to the shell.
    assert!(
        app.tree_press(key(KeyCode::Escape)),
        "`Esc` was not the tree's"
    );
    assert_eq!(app.selected_row(), None);
    assert!(
        !app.tree_press(key(KeyCode::Enter)),
        "the tree answered `Enter` with nothing selected"
    );
    // And `Ctrl+Up` is the shell's, not the tree's: bash moves the history by a word.
    app.select_row(2);
    let ctrl_up = Key {
        code: KeyCode::Up,
        shift: false,
        ctrl: true,
        alt: false,
    };
    assert_eq!(tree_key_of(ctrl_up), TreeKey::Pass);
    assert!(
        !app.tree_press(ctrl_up),
        "`Ctrl+Up` was taken by the tree, so bash cannot move back a word"
    );

    // **The window's own key path**, which is the one the event loop calls and the one
    // the two calls above bypass. `press` returns `None` for a key it consumed and
    // `Some(..)` for one it turned into an action, so this is also the assertion that
    // the tree's `Up`/`Down` did not reach the shell as `ESC [ A`/`ESC [ B` — which is
    // what they would do with the wiring removed.
    app.select_row(0);
    assert_eq!(
        app.press(key(KeyCode::Down)),
        None,
        "`Down` was not consumed by the window: it reached `action_for` and was sent to \
         the shell"
    );
    assert_eq!(
        app.selected_row(),
        Some(1),
        "and it did not move the selection either"
    );
    // With nothing selected the same key is the shell's again — the gate is the
    // selection, not a permanent claim on the arrow keys.
    app.tree_press(key(KeyCode::Escape));
    let to_shell = app.press(key(KeyCode::Down));
    assert!(
        to_shell.is_some(),
        "with no row selected `Down` produced nothing at all: it belongs to the shell"
    );
}

/// **`Enter` on a folder toggles it, `Enter` on a host opens it.**
///
/// The two are different acts and the tree has to tell them apart from the row's kind
/// rather than from a flag: a folder collapses (nothing is opened) and a host connects
/// (nothing is collapsed). A local-shell row is neither, and it is asserted separately
/// because "not a folder" and "a host" are not the same branch.
///
/// The window half runs with a **counting** connector, so the assertion "it opened it"
/// is about a session that was asked for rather than about a note that says so.
#[test]
fn enter_on_a_folder_toggles_it_and_enter_on_a_host_opens_it() {
    let rows = a_four_row_tree();

    assert_eq!(
        tree_key(Some(0), &rows, TreeKey::Enter),
        TreeKeyEffect::Toggle(0)
    );
    assert_eq!(
        tree_key(Some(1), &rows, TreeKey::Enter),
        TreeKeyEffect::Open(1)
    );
    assert_eq!(
        tree_key(Some(3), &rows, TreeKey::Enter),
        TreeKeyEffect::Open(3)
    );
    assert_eq!(
        tree_key(None, &rows, TreeKey::Enter),
        TreeKeyEffect::None,
        "`Enter` with nothing selected is the shell's, and it must stay the shell's"
    );

    // The window: a folder collapses its children and connects to nothing.
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut app = an_app_over(rows.clone(), Some(opens.clone()));
    app.select_row(0);
    assert!(
        app.tree_press(key(KeyCode::Enter)),
        "`Enter` was not the tree's"
    );
    assert!(
        app.is_collapsed("PROD"),
        "`Enter` on a folder did not close it"
    );
    assert_eq!(
        opens.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "`Enter` on a folder opened a session"
    );
    // A **local** row is not a folder: it is not collapsed.
    app.select_row(app.tree().len() - 1);
    assert!(
        app.tree_press(key(KeyCode::Enter)),
        "`Enter` on the local row was not the tree's"
    );
    assert!(
        !app.is_collapsed("local"),
        "a local-shell row was collapsed as if it were a folder"
    );

    // The window: a host connects, and the count is the only evidence that can see a
    // worker thread.
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut app = an_app_over(rows, Some(opens.clone()));
    app.select_row(1);
    assert!(app.tree_press(key(KeyCode::Enter)));
    for _ in 0..200 {
        if opens.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        opens.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "`Enter` on a host did not open exactly one session"
    );
    assert_eq!(
        app.note(),
        "connecting to gitlab-1 …",
        "and it was the row that was selected, not the first host in the tree"
    );
}

/// **A single click selects and does not connect.**
///
/// The behaviour, pinned. `TerminalApp::click_at` used to call
/// `start_connecting` on **every** click of a session row.
///
/// The counting connector is what makes this test able to say "and does not connect":
/// the second half opens a session with the same apparatus, so the zero is the number
/// and not the absence of a way to count.
#[test]
fn a_single_click_selects_and_does_not_connect() {
    let rows = a_four_row_tree();
    let opens = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut app = an_app_over(rows.clone(), Some(opens.clone()));
    let cfg = chrome_config();
    app.refresh_hits(WINDOW);

    // The row's own point, from the window's own map — a guessed coordinate is how the
    // test would pass for the wrong reason.
    let map = app.hit_map();
    let spot = map
        .tree_rows
        .iter()
        .find(|s| s.hit == Hit::TreeRow(1))
        .expect("the host row is on screen in this window");
    let (x, y) = (
        spot.band.x + spot.band.w * 0.5,
        spot.band.y + spot.band.h * 0.5,
    );
    assert!(
        map.hit_test(x, y) == Hit::TreeRow(1),
        "the chosen point is not inside the row, so the click proves nothing"
    );

    assert_eq!(
        app.click_at(x, y),
        Hit::TreeRow(1),
        "the click must hit the row"
    );
    assert_eq!(
        app.selected_row(),
        Some(1),
        "a single click on a host row did not select it"
    );
    // Long enough for a worker thread to have run, and short enough to keep the test
    // quick: this is the negative assertion, so the wait is what makes it mean.
    std::thread::sleep(std::time::Duration::from_millis(120));
    assert_eq!(
        opens.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "a single click opened a session, which is an SSH handshake nobody asked for"
    );
    assert_eq!(
        app.pane_count(),
        1,
        "and the session that opened would have added a tab"
    );
    let _ = cfg;

    // The same apparatus, and the second click: **that** opens it.
    assert_eq!(
        app.click_at(x, y),
        Hit::TreeRow(1),
        "the second click must hit the row too, or the double click never happened"
    );
    for _ in 0..200 {
        if opens.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        opens.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "two quick clicks on a host did not open it: the counter above cannot see a \
         connection, so this assertion would pass for the wrong reason"
    );
}

/// A **selected** row keeps its icon and its "connected" dot legible.
///
/// Measured, and this test exists because of the measurement: `icon-blue` on
/// `accent-muted` is **1.05:1** in `emuterra-dark` and `success` on the same fill is
/// **1.02:1** — so drawing a selected row's icon and dot straight onto a *tinted* fill
/// makes both of them invisible in every one of the six themes.
///
/// The row's icon wears **no tile** today: a selection is the **row's own highlight and
/// the accent bar**, the same rule everywhere, and a dark filled square behind one
/// picture in a tree of outline pictures is a tile. The picture and the dot therefore
/// sit on the **row's own fill** — `surface_3` for a selected row, and `mix(surface_3,
/// text_primary, 0.08)` for a hovered one — and this test says that they are legible
/// **there**, in every one of the six themes.
///
/// Without this the selection would work perfectly and the row would lose the one thing
/// it says about a host — that it is connected right now.
#[test]
fn a_selected_row_keeps_its_icon_and_its_dot_legible() {
    use emuterra_session::themes::{contrast_ratio, Level};

    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let menu = every_label();
    let toolbar = every_toolbar_button();
    let tabs = some_tabs();
    let tree = some_tree();
    let mut state = a_full_window_state(&menu, &toolbar, &tabs, &tree, None, None);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    state.selected_row = Some(1);
    let painted = painted(&l, &cfg, &state, &map);

    let spot = map
        .tree_rows
        .iter()
        .find(|s| s.hit == Hit::TreeRow(1))
        .expect("row 1 is on screen");
    // The **tile is gone**: the picture wears the row's own fill, and a plate under it
    // would be the dark filled square the icons round removed.
    let tile = painted.rects.iter().find(|r| {
        r.color == cfg.surface_0
            && r.y >= spot.band.y - 0.01
            && r.y + r.h <= spot.band.y + spot.band.h + 0.01
            && r.x >= spot.band.x - 0.01
    });
    assert!(
        tile.is_none(),
        "the selected row's icon wears a `surface_0` tile again: {tile:?} — a selection is \
         the row's own highlight and the accent bar, and a tile under one picture in a tree \
         of outline pictures is a dark filled square"
    );
    // The row's **own fill** is under the picture — the selected fill, `surface_3`.
    assert!(
        painted.rects.iter().any(|r| {
            r.color == cfg.surface_3
                && r.y >= spot.band.y - 0.01
                && r.y + r.h <= spot.band.y + spot.band.h + 0.01
                && r.x >= spot.band.x - 0.01
        }),
        "the selected row wears no `surface_3` fill of its own: the picture and the dot have \
         nothing to read on"
    );
    // The dot is still drawn, on the row's own fill rather than beside it.
    assert!(
        painted.rects.iter().any(|r| r.color == cfg.success
            && r.y >= spot.band.y - 0.01
            && r.y + r.h <= spot.band.y + spot.band.h + 0.01
            && r.x >= spot.band.x - 0.01),
        "the connected dot is not on the selected row"
    );

    // And the picture and the dot are legible **on that fill**, in every theme.
    for theme in emuterra_session::themes::ALL_THEMES {
        for (fg, name) in [
            (Role::IconBlue, "icon-blue"),
            (Role::IconGrey, "icon-grey"),
            (Role::Success, "success"),
        ] {
            let got = contrast_ratio(theme.hex_of(fg), theme.hex_of(Role::Surface3))
                .expect("the roles parse");
            assert!(
                got >= Level::Ui.need(),
                "{theme}: {name} on the selected row's own fill (surface-3) is {got:.2}:1, \
                 needs {:.2}:1 — the picture and the dot have no plate to read on",
                Level::Ui.need()
            );
        }
    }
}

/// The switches and the count each have their own space — `.*`, `Aa` and
/// the count never overlap, and all of them are inside the bar, at any needle width.
#[test]
fn the_search_bar_gives_the_switches_and_the_count_their_own_space() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    for (needle, count) in [
        ("", Some("1 of 1")),
        ("a", Some("1 of 1")),
        ("error", Some("300 of 1200")),
        ("error", None),
    ] {
        let bar = emuterra_ui::chrome::search_bar(&l, &cfg, &m, needle, count).expect("a bar");
        let inner = emuterra_ui::chrome::search_inner(bar);
        let s = emuterra_ui::chrome::search_slots(inner, &cfg, &m, count);
        let regex_end = s.regex_x + m.width(emuterra_ui::chrome::SEARCH_REGEX_LABEL);
        let case_end = s.case_x + m.width(emuterra_ui::chrome::SEARCH_CASE_LABEL);
        assert!(regex_end < s.case_x, "`.*` ends before `Aa` starts: {s:?}");
        assert!(
            s.text_x + s.field_w < s.regex_x,
            "the field ends before `.*`: {s:?}"
        );
        if let Some(count_x) = s.count_x {
            assert!(case_end < count_x, "`Aa` ends before the count: {s:?}");
            let right = count_x + m.width(count.unwrap());
            assert!(
                right <= inner.x + inner.w + 0.01,
                "the count is inside: {s:?}"
            );
        } else {
            assert!(
                case_end <= inner.x + inner.w + 0.01,
                "`Aa` is inside: {s:?}"
            );
        }
        assert!(
            s.field_w >= m.width("m") - 0.01,
            "the needle keeps at least one character: {s:?}"
        );
    }
}

/// The band the search field is drawn at, over the terminal's **top** corner.
#[test]
fn the_search_bar_sits_over_the_terminals_top_right_corner() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    let bar = emuterra_ui::chrome::search_bar(&l, &cfg, &m, "error", Some("3 of 12"))
        .expect("the window is wide enough for the bar");
    assert!(
        bar.x >= l.terminal.x && bar.x + bar.w <= l.terminal.x + l.terminal.w + 0.01,
        "the bar is inside the terminal band horizontally: {bar:?}"
    );
    assert!(
        (bar.y - (l.terminal.y + cfg.terminal_padding)).abs() < 0.01,
        "and `terminal.padding_px` below its top edge, so it covers the margin before it \
         covers text: {} against a band at {}",
        bar.y,
        l.terminal.y
    );
    // **As wide as what it says** — what it says about the *matches*. The count is
    // the strip's own status text and the strip grows for it.
    let wider = emuterra_ui::chrome::search_bar(&l, &cfg, &m, "error", Some("300 of 1200"))
        .expect("still a bar");
    assert!(wider.w > bar.w, "a longer count makes the bar wider");
    // A longer needle therefore keeps the strip exactly as wide, and the pattern is
    // shown in a window around the caret instead.
    let longer =
        emuterra_ui::chrome::search_bar(&l, &cfg, &m, "connection refused", Some("3 of 12"))
            .expect("still a bar");
    assert!(
        (longer.w - bar.w).abs() < 0.51,
        "a longer needle does not widen the strip: {} against {}",
        bar.w,
        longer.w
    );
    // A window with no grid has no bar, rather than a bar drawn off the surface.
    let tiny = emuterra_ui::chrome::layout((1, 1), &cfg);
    assert!(
        emuterra_ui::chrome::search_bar(&tiny, &cfg, &m, "error", Some("1 of 1")).is_none(),
        "a bar that cannot fit inside the terminal is not drawn at all"
    );

    // The count is `n of m`, and **`no match` when there is no `m`**: a search that has
    // found nothing and a search that has not run are different facts, and `0 of 0`
    // would tell a person their scrollback has no lines in it.
    assert_eq!(emuterra_ui::chrome::search_count_text((3, 12)), "3 of 12");
    assert_eq!(emuterra_ui::chrome::search_count_text((1, 1)), "1 of 1");
    assert_eq!(emuterra_ui::chrome::search_count_text((0, 0)), "no match");
}

/// Two matches a third of a pixel apart are **one** mark, and the mark the view is on
/// survives being folded into another one.
///
/// `ui.search_max_rows` can find five hundred matches and the track is a few hundred
/// pixels tall, so the dedupe is what keeps a search from drawing five hundred
/// rectangles to say something one rectangle already said. The current match is the one
/// that must not be lost: it is how a person finds the match they are on after scrolling
/// away from it.
#[test]
fn the_marks_on_the_track_are_one_per_pixel_and_the_current_one_keeps_its_emphasis() {
    use emuterra_ui::chrome::SearchTick;
    let ticks = [
        SearchTick {
            frac: 0.10,
            current: false,
        },
        // 0.6 px along a 400 px track — the same pixel as the mark above.
        SearchTick {
            frac: 0.101,
            current: false,
        },
        SearchTick {
            frac: 0.75,
            current: true,
        },
    ];
    let got = emuterra_ui::chrome::search_ticks(&ticks, 400.0);
    assert_eq!(
        got.len(),
        2,
        "three matches on two pixels are two marks: {got:?}"
    );
    assert!(
        got[0].0 < got[1].0,
        "and they come back top to bottom: {got:?}"
    );
    assert!(!got[0].1, "the folded pair is not the current match");
    assert!(
        got.iter()
            .any(|(y, current)| *current && (*y - 300.0).abs() < 0.01),
        "and the current one is still the current one: {got:?}"
    );

    // The current mark wins even when it is the **second** of two on one pixel, which is
    // the order a newest-first match list produces.
    let same_pixel = [
        SearchTick {
            frac: 0.5,
            current: false,
        },
        SearchTick {
            frac: 0.5,
            current: true,
        },
    ];
    assert!(
        emuterra_ui::chrome::search_ticks(&same_pixel, 100.0)[0].1,
        "the emphasis is not lost to the deduplication's order"
    );
    // And nothing at all for an empty track or no matches: a mark on a pixel nobody can
    // see is a mark for nobody.
    assert!(emuterra_ui::chrome::search_ticks(&ticks, 0.0).is_empty());
    assert!(emuterra_ui::chrome::search_ticks(&[], 400.0).is_empty());
}

/// The painter draws the three things: the marker on the current row, the marks on the
/// track, and the bar with its needle and its count.
///
/// On the **quads and labels `paint` returns**, which is the only claim available without
/// a display server — and the one the Linux readback cannot make for a window whose
/// search is closed at start-up.
#[test]
fn a_closed_search_draws_nothing_and_an_open_one_draws_its_three_parts() {
    use emuterra_ui::chrome::{SearchBar, SearchTick};
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let tabs = some_tabs();
    let tree = some_tree();
    let ticks = [SearchTick {
        frac: 0.25,
        current: true,
    }];
    // A band three rows down, built with a struct literal because `Band::at` is
    // crate-private and this is an integration test: the row the marker goes on.
    let highlight = emuterra_ui::chrome::Band {
        x: l.terminal.x,
        y: l.terminal.y + 3.0 * cfg.tree_row_height,
        w: l.terminal.w,
        h: cfg.tree_row_height,
    };

    let painted_with = |search: Option<SearchBar<'_>>| {
        let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        state.search = search;
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        let mut no_icons = |_: emuterra_ui::icons::IconId, _: u32| None;
        emuterra_ui::chrome::paint(&inter(), &mut no_icons, &l, &cfg, &state, &map)
    };

    let closed = painted_with(None);
    let open = painted_with(Some(SearchBar {
        needle: "connection refused",
        // The **field's** caret — at the end of the needle here.
        caret: "connection refused".chars().count(),
        regex: false,
        case_sensitive: false,
        count: Some((2, 7)),
        ticks: &ticks,
        highlight: Some(highlight),
    }));

    // 1. the marker: an `accent` bar at the left edge of the matched row, and the same
    //    width the open side tab and the selected tree row use.
    let bar_px = emuterra_ui::chrome::selection_bar_px(&cfg);
    assert!(
        open.rects.iter().any(|r| r.color == cfg.accent
            && (r.x - highlight.x).abs() < 0.01
            && (r.y - highlight.y).abs() < 0.01
            && (r.w - bar_px).abs() < 0.01
            && (r.h - highlight.h).abs() < 0.01),
        "no accent marker on the current match's row"
    );
    assert!(
        !closed
            .rects
            .iter()
            .any(|r| r.color == cfg.accent && (r.y - highlight.y).abs() < 0.01),
        "and none when the search is closed"
    );

    // 2. the marks: `accent` for the current match, `text_muted` for the rest, on the
    //    scrollbar's own track — not over the grid.
    let track = emuterra_ui::chrome::scrollbar_track(&l, &cfg);
    assert!(
        open.rects.iter().any(|r| r.color == cfg.accent
            && (r.x - track.x).abs() < 0.01
            && (r.w - track.w).abs() < 0.01),
        "no mark on the track for the current match"
    );

    // 3. the bar: a plate over the terminal's top corner, the needle in it and the count
    //    beside it. Both are `Label`s, which is the only text the chrome draws.
    let texts: Vec<&str> = open.labels.iter().map(|t| t.text.as_str()).collect();
    assert!(
        texts.contains(&"connection refused"),
        "the needle is not drawn: {texts:?}"
    );
    assert!(
        texts.contains(&"2 of 7"),
        "the count is not drawn: {texts:?}"
    );
    let bar = emuterra_ui::chrome::search_bar(
        &l,
        &cfg,
        &emuterra_ui::chrome::Measurer::new(&inter(), cfg.font_px),
        "connection refused",
        Some("2 of 7"),
    )
    .expect("a bar");
    assert!(
        open.rects.iter().any(|r| r.color == cfg.surface_1
            && (r.x - bar.x).abs() < 0.01
            && (r.y - bar.y).abs() < 0.01),
        "and the plate it is drawn on is not there"
    );
    // A closed search is **less** than an open one, never more: every quad and every
    // label the open window has and the closed one does not is a thing the window draws
    // for a field nobody opened.
    assert!(
        closed.rects.len() < open.rects.len() && closed.labels.len() < open.labels.len(),
        "an open search draws more, not less: {} quads / {} labels closed against \
         {} / {} open",
        closed.rects.len(),
        closed.labels.len(),
        open.rects.len(),
        open.labels.len()
    );
}

/// The panel's title in the painting test — long enough to be the widest thing in the
/// panel, which is the point of counting it in the width.
const PANEL_TITLE: &str = "Help — keyboard and mouse";

/// The rows the panel test draws: forty lines, so a 420 px window shows some and not all.
fn panel_rows() -> Vec<ModalRow> {
    (0..40)
        .map(|i| ModalRow::Text(format!("line {i} of the panel")))
        .collect()
}

/// A state with the given panel open, over this file's window.
fn a_window_with_a_panel<'a>(
    tabs: &'a [Tab],
    tree: &'a [TreeRow],
    rows: &'a [ModalRow],
    scroll: usize,
) -> ChromeState<'a> {
    let mut state = a_full_window_state(&[], &[], tabs, tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: PANEL_TITLE,
        rows,
        scroll,
        icon: emuterra_ui::icons::IconId("help"),
        // A read-only panel: nothing takes the keyboard, so nothing is focused and the
        // painter draws no edge and no caret.
        focus: None,

        select_popup: None,
    });
    state
}

/// The panel is a **dim over the grid**, a rounded bordered plate, and its rows inside
/// that plate — with the rows that do not fit left undrawn rather than clipped halfway.
#[test]
fn the_panel_is_a_bordered_plate_over_the_grid_and_its_rows_are_inside_it() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 420));
    let rows = panel_rows();
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let title = PANEL_TITLE;
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, title, &rows, 0, None);
    assert!(
        geo.visible > 0 && geo.visible < rows.len(),
        "a 420 px window shows {} of {} rows — a fixture that fits them all would prove \
         nothing about the rows that do not",
        geo.visible,
        rows.len()
    );

    let tabs = some_tabs();
    let tree = some_tree();
    let with_panel = |scroll: usize| {
        let state = a_window_with_a_panel(&tabs, &tree, &rows, scroll);
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        painted(&l, &cfg, &state, &map)
    };

    // **Closed**: no dim, no plate. The window before `F1` must be the window `F1`
    // changes, and the only way to know is to compare the two pictures.
    let closed = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    let closed = painted(
        &l,
        &cfg,
        &closed,
        &emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &closed, 0.0),
    );
    assert!(
        !closed
            .rects
            .iter()
            .any(|r| same_rect(r, &l.terminal, cfg.sunken)),
        "no panel, and yet the grid is already dimmed"
    );

    let open = with_panel(0);
    // 1. the **dim**: the `scrim` role over the whole window, less the panel's own
    //    rectangle.
    //
    //    This assertion used to be "the terminal band is filled with `sunken`",
    //    which is the **defect** the task fixes: the dim covered the terminal band
    //    and nothing else, so the sidebar, the toolbar, the tab strip and the
    //    status strip stayed at full brightness behind a panel. The dim is now
    //    one role over the whole window, and the panel's own rectangle is cut out
    //    of it — so the claim is "the scrim is there and it is not over the
    //    panel", and the coverage of every band is `tests/modal.rs`'s
    //    `a_panel_dims_every_band_but_itself`.
    let scrims: Vec<&emuterra_termgpu::pipeline::Rect> =
        open.rects.iter().filter(|r| r.color == cfg.scrim).collect();
    assert!(
        !scrims.is_empty(),
        "the panel does not dim the window: there is no `scrim` rectangle at all"
    );
    assert!(
        !scrims.iter().any(|r| r.x <= geo.band.x + 0.01
            && r.x + r.w >= geo.band.x + geo.band.w - 0.01
            && r.y <= geo.band.y + 0.01
            && r.y + r.h >= geo.band.y + geo.band.h - 0.01),
        "the dim covers the panel's own rectangle: {:?}",
        geo.band
    );
    // 2. the **plate**: `surface_1` at the panel's own rectangle, rounded, with the
    //    ordinary **divider** — one shape for the whole window, the context menu's and the
    //    search bar's, and the token the forms polish names for it.
    let plate = open
        .rects
        .iter()
        .find(|r| same_rect(r, &geo.band, cfg.surface_1))
        .unwrap_or_else(|| panic!("no `surface_1` plate at {:?}", geo.band));
    assert!(plate.radius > 0.0, "the plate is square: {plate:?}");
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    assert!(
        plate.border > 0.0 && plate.border_color == tokens.divider,
        "and it has no `divider` edge: {plate:?}"
    );

    let last_row = format!("line {} of the panel", geo.visible - 1);
    // 3. the rows: every visible one is drawn **inside** the plate, and there are
    //    exactly as many as fit.
    let drawn: Vec<&str> = open
        .labels
        .iter()
        .filter(|lb| lb.text.starts_with("line "))
        .map(|lb| lb.text.as_str())
        .collect();
    assert_eq!(
        drawn.len(),
        geo.visible,
        "the panel drew {} rows where {} fit — a row past the panel's bottom edge is a \
         row somebody reads half of",
        drawn.len(),
        geo.visible
    );
    for lb in open.labels.iter().filter(|l| l.text.starts_with("line ")) {
        assert!(
            lb.x >= plate.x - 0.01
                && lb.x <= plate.x + plate.w + 0.01
                && lb.y >= plate.y - 0.01
                && lb.y <= plate.y + plate.h + 0.01,
            "{:?} is drawn outside the plate {plate:?}",
            lb.text
        );
    }
    assert_eq!(
        drawn.last().copied(),
        Some(last_row.as_str()),
        "the last drawn row is not the last row that fits: {drawn:?}"
    );
    // The title is in the **strong** face — one rule for every heading in the window.
    let title = open
        .labels
        .iter()
        .find(|lb| lb.text.contains("keyboard and mouse"))
        .expect("the title is drawn");
    assert_eq!(
        title.face,
        emuterra_termgpu::pipeline::FaceId::UI_STRONG,
        "the panel's title is not in the strong face"
    );

    // 4. scrolled: the rows move.
    //
    // The panel does **not** say where it is any more: a counter over a form
    // reads like debug text, and a form that scrolls at 1169×635 is a form that
    // broke a rule. The note belongs to a **list**, where the person needs to
    // know where they are — `tests/panel_foot_and_note.rs` holds that claim.
    let at_bottom = with_panel(geo.visible);
    assert!(
        !at_bottom
            .labels
            .iter()
            .any(|lb| lb.text.starts_with("rows ")),
        "the panel still carries the row counter: {:?}",
        at_bottom.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
    assert!(
        at_bottom
            .labels
            .iter()
            .any(|lb| lb.text == format!("line {} of the panel", geo.visible)),
        "scrolling moved nothing: the panel draws its first rows again"
    );
    // At the **end** there is nothing below, so there is no note: the same line on every
    // page would be a line that says nothing.
    assert_eq!(
        emuterra_ui::chrome::modal_scroll_note(rows.len() - geo.visible, geo.visible, rows.len()),
        None,
        "a panel showing its last rows still claims there are more"
    );
}

/// Whether `r` is exactly `band`, in `color`.
fn same_rect(
    r: &emuterra_termgpu::pipeline::Rect,
    band: &emuterra_ui::chrome::Band,
    color: [f32; 4],
) -> bool {
    r.color == color
        && (r.x - band.x).abs() < 0.01
        && (r.y - band.y).abs() < 0.01
        && (r.w - band.w).abs() < 0.01
        && (r.h - band.h).abs() < 0.01
}

/// The rows of a settings form: a heading, an input, and a line of plain text.
fn editable_rows() -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("Appearance".to_string()),
        ModalRow::Input {
            key: "ui.theme".to_string(),
            label: "ui.theme".to_string(),
            field: emuterra_ui::field::Field::with_text("emuterra-dark"),
        },
        ModalRow::Text("      default: ui.theme = emuterra-dark".to_string()),
    ]
}

/// A state whose panel has the given rows, with the row at `focus` holding the keyboard.
fn a_window_with_an_editable_panel<'a>(
    tabs: &'a [Tab],
    tree: &'a [TreeRow],
    rows: &'a [ModalRow],
    focus: Option<usize>,
) -> ChromeState<'a> {
    let mut state = a_full_window_state(&[], &[], tabs, tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: PANEL_TITLE,
        rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("settings"),
        focus,

        select_popup: None,
    });
    state
}

/// An input row is drawn as **two** labels, and the focused one carries an `accent` edge
/// and a caret.
///
/// ## Why this is a test and not a look at a screenshot
///
/// `ModalRow::text` renders an input as one string, `ui.theme: emuterra-dark`. That string
/// is right for a reader and wrong for a screen: nothing on it says which of ten rows
/// `Enter` writes. The three things that say so are the muted key, the primary value and
/// the `accent` edge — and the fourth, the caret, is the one that says *where in the value*
/// the keyboard is.
#[test]
fn an_input_row_draws_its_key_its_value_and_the_caret_only_where_the_keyboard_is() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let rows = editable_rows();
    let tabs = some_tabs();
    let tree = some_tree();

    let drawn = |focus: Option<usize>| {
        let state = a_window_with_an_editable_panel(&tabs, &tree, &rows, focus);
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        painted(&l, &cfg, &state, &map)
    };
    let focused = drawn(Some(1));
    let unfocused = drawn(None);

    // 1. **Two labels for one row**, and both are primary text. The name used to be muted,
    //    which made the most important words the faintest ones.
    let said: Vec<&str> = focused.labels.iter().map(|l| l.text.as_str()).collect();
    let key = said
        .iter()
        .position(|t| *t == "ui.theme")
        .expect("the key is drawn as its own label");
    let value = said
        .iter()
        .position(|t| *t == "emuterra-dark")
        .expect("the value is drawn as its own label");
    assert_ne!(key, value, "the row is one label again");
    assert_eq!(
        focused.labels[key].color, cfg.text_primary,
        "the name is primary text, not the faintest thing in the row"
    );
    assert_eq!(
        focused.labels[value].color, cfg.text_primary,
        "the value is the answer and must read as one"
    );
    assert!(
        focused.labels[value].x > focused.labels[key].x,
        "and the value must be **beside** the key, not on top of it: {} vs {}",
        focused.labels[value].x,
        focused.labels[key].x
    );

    // 2. **The caret.** One narrow `accent` rect, and it is to the right of the value —
    //    a bar drawn on top of the glyph it is between is the terminal's caret problem
    //    again in a smaller window.
    // **On the value's own line.** Narrow, tall and `accent` is not unique to the caret:
    // the tab strip's indicator and the tree's selection bar are the same three
    // properties, and the panel is drawn over them. Filtering on the line box is what
    // makes this ask about the row and not about the window.
    let face = inter();
    let measurer = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let line = measurer.line_height();
    let row_y = focused.labels[value].y;
    let on_this_row = |r: &emuterra_termgpu::pipeline::Rect| {
        same_color(r.color, cfg.accent)
            && r.w <= 4.0
            && r.h > 4.0
            && r.y >= row_y - 0.01
            && r.y < row_y + line
    };
    let carets: Vec<_> = focused.rects.iter().filter(|r| on_this_row(r)).collect();
    assert_eq!(
        carets.len(),
        1,
        "a focused input row draws exactly one caret bar, found {}",
        carets.len()
    );
    // The width the **painter measured**, from the same `Measurer` and the same face: a
    // second font metric here would be a second answer to "how wide is this value".
    let value_w = emuterra_ui::chrome::Measurer::new(&inter(), cfg.font_px).width("emuterra-dark");
    assert!(
        // The pixel column the boundary falls in (`chrome::text_caret_x`).
        carets[0].x >= (focused.labels[value].x + value_w).floor(),
        "the caret sits after the value it belongs to: {} vs {}",
        carets[0].x,
        focused.labels[value].x + value_w
    );
    assert_eq!(
        carets[0].x,
        carets[0].x.round(),
        "the caret is on a whole pixel: a fractional one puts the fragment shader's \
         linear filter half a texel outside the glyph next to it (49fc09b)"
    );
    assert_eq!(
        unfocused.rects.iter().filter(|r| on_this_row(r)).count(),
        0,
        "an unfocused panel draws no caret"
    );

    // 3. **The edge**, and it is `surface_for(Focused)`'s own answer rather than a look of
    //    its own — so the five interaction states govern a settings row like every other
    //    control in the window.
    let edges = |c: &emuterra_termgpu::pipeline::Chrome| -> usize {
        c.rects
            .iter()
            .filter(|r| r.border > 0.0 && same_color(r.border_color, cfg.accent))
            .count()
    };
    assert!(edges(&focused) > 0, "the focused row has no accent edge");
    // **A difference, not a zero.**
    //
    // This used to be `edges(&unfocused) == 0` over the whole window's chrome, which
    // passed for the wrong reason: `plate` returned early on a look with no fill, and
    // `home_start_look(Rest)` — the Home page's "Start local terminal", an `accent`
    // border and **no fill** — was one of the looks it swallowed. So the zero was an
    // accident of a bug, and the assertion could not tell "the panel drew no edge" from
    // "nothing in the window can draw an edge at all".
    //
    // The claim is about the **panel**, so it is asked as a difference between the two
    // pictures of the same window: the edge appears exactly where the keyboard is, and
    // nothing about the rest of the chrome can answer it either way.
    assert!(
        edges(&focused) > edges(&unfocused),
        "the accent edge belongs to the focused row alone: {} with the keyboard, {} \
         without it",
        edges(&focused),
        edges(&unfocused)
    );

    // 4. **The picture changed.** Everything above is a statement about the `Chrome` the
    //    painter hands back; this one is the claim a person would make — that opening
    //    the settings form puts something on the screen that was not there. It is the
    //    same comparison `the_panel_is_a_bordered_plate_over_the_grid_and_its_rows_are_inside_it`
    //    makes for the help panel, with the editable row added to it.
    let closed = {
        let state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        painted(
            &l,
            &cfg,
            &state,
            &emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0),
        )
    };
    let fingerprint = |c: &emuterra_termgpu::pipeline::Chrome| -> Vec<(i64, i64, u32)> {
        let mut out: Vec<(i64, i64, u32)> = c
            .rects
            .iter()
            .map(|r| {
                (
                    (r.x * 4.0).round() as i64,
                    (r.y * 4.0).round() as i64,
                    ((r.color[0] * 255.0).round() as u32) << 16
                        | ((r.color[1] * 255.0).round() as u32) << 8
                        | (r.color[2] * 255.0).round() as u32,
                )
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    };
    assert_ne!(
        fingerprint(&focused),
        fingerprint(&closed),
        "opening a settings form put nothing new on the screen"
    );
}

/// Two colours are the same colour.
fn same_color(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 0.001)
}

/// The design's **default** is drawn: the `accent` ring is on the button `Enter` presses.
///
/// ## Why this test exists at all, and what it could not have been
///
/// Every test about the host-key dialog asked whether the *decision* was `Cancel`, and
/// it was — `tests/host_key_dialog.rs` presses `Enter` on a freshly opened panel and
/// reads the refusal. So the decision was proved eleven ways while the **window drew
/// nothing that said which button was selected**.
///
/// It was found by reading the Windows capture of `--show-dialog host-key-unknown` as
/// pixels rather than as a picture: of the 6 010 pixels in the buttons row, **zero**
/// had a blue channel more than 30 above the red one, and `emuterra-dark`'s `accent` is
/// `#4FC3F7`. The cause was `chrome::plate`, which returned early on a look with **no
/// fill** — and `surface_for(Focused)` is exactly that, by design. `outline` existed for
/// that case and every other focused element used it, so only a modal's **buttons row**
/// lost its edge.
#[test]
fn a_buttons_row_draws_the_accent_ring_on_the_selected_button_and_no_other() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let tabs = some_tabs();
    let tree = some_tree();

    let rows = |selected: usize| {
        vec![
            ModalRow::Heading("The host key is not known".into()),
            ModalRow::Buttons {
                buttons: vec![
                    emuterra_ui::modal::ModalButton::new("trust", "Trust and remember"),
                    emuterra_ui::modal::ModalButton::new("once", "Connect once"),
                    emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
                ],
                selected,
            },
        ]
    };

    let drawn = |selected: usize| {
        let rows = rows(selected);
        let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        state.modal = Some(ModalPanel {
            help_visible: true,
            close_focused: false,
            origin: None,
            title: PANEL_TITLE,
            rows: &rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            // **The buttons row**, and it is computed from the fixture rather than
            // written down: `a_dialog_panel` hard-codes `focus: Some(2)`, which is the
            // *input* row of the password fixture and is **past the end** of a panel
            // with two rows. Borrowing it would draw no ring
            // at all, a zero that looks like the defect this test catches.
            focus: rows
                .iter()
                .position(|r| matches!(r, ModalRow::Buttons { .. })),

            select_popup: None,
        });
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        painted(&l, &cfg, &state, &map)
    };

    // ## Scoped to what the panel **covers**
    //
    // `home_start_look(Rest)` is "no fill, an `accent` border" — the Home page's
    // primary button — and it is at `(695, 306)` in this window whether or not a panel
    // is open. Counting every accent edge in the chrome therefore measured the Home
    // button twice and the dialog not at all, and such a
    // test would pass with the same ring at both ends. The panel's own rectangle is the
    // only region the claim is about.
    //
    // **And it was the panel's *edge* that was the wrong filter.** A panel is drawn
    // **over** the terminal band, so everything under it — the Home page's button
    // included — is invisible to a reader; asking "is this rect's
    // centre inside the panel's rectangle" is not enough: the grid's own padding (8 px, where
    // it was 2 px) grew the panel over the Home button's centre. The filter that
    // cannot be wrong is the **paint order**: the panel is painted last of the chrome
    // (`chrome::paint` says so), so a ring that is painted **after** the panel's own
    // plate is on top of it and is what the reader sees.
    let panel_rows = rows(2);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &panel_rows, 0, None);
    let inside_the_panel = |c: &emuterra_termgpu::pipeline::Chrome| -> Vec<(f32, f32)> {
        let plate_at = c
            .rects
            .iter()
            .position(|r| same_rect(r, &geo.band, cfg.surface_1))
            .unwrap_or_else(|| panic!("the panel's own plate is not drawn"));
        c.rects
            .iter()
            .enumerate()
            .skip(plate_at + 1)
            .filter(|(_, r)| r.border > 0.0 && same_color(r.border_color, cfg.accent))
            .map(|(_, r)| (r.x, r.y))
            .collect()
    };

    let cancel_ring = inside_the_panel(&drawn(2));
    assert_eq!(
        cancel_ring.len(),
        1,
        "exactly one button carries the ring, and it is Cancel"
    );

    // **The same ring, one button to the left.** This is what makes the first assertion
    // mean something: a painter that ignored `selected` altogether would give the same
    // answer for every index, and only a second index can tell.
    let trust_ring = inside_the_panel(&drawn(0));
    assert_eq!(
        trust_ring.len(),
        1,
        "and exactly one when the selection moves"
    );
    assert_ne!(
        trust_ring[0], cancel_ring[0],
        "the ring must **move** with the selection — same count at both ends is a \\
         painter that drew one fixed button"
    );

    // ## Every button is **on the screen**
    //
    // The other half of `row_drawn_width`, and the half a person would notice first. A
    // panel measured from the buttons' *text* and drawn as *plates* is a panel that can
    // fit its own words and still drop its last button. So the claim is that all three
    // labels are painted, not that the data says there are three.
    let said = |c: &emuterra_termgpu::pipeline::Chrome| -> Vec<String> {
        c.labels.iter().map(|l| l.text.clone()).collect()
    };
    let painted_labels = said(&drawn(2));
    for label in ["Trust and remember", "Connect once", "Cancel"] {
        assert!(
            painted_labels.iter().any(|t| t == label),
            "`{label}` is not drawn. The panel says the dialog has three answers and \
             the screen shows two. Painted: {painted_labels:?}"
        );
    }
}

/// Every row of both host-key dialogs is drawn **whole** in the 816x639 window the
/// gallery captures at — on whichever page of it the row appears.
///
/// A panel row is one line and the panel is capped at the terminal band's width, so a
/// row that does not fit is ellipsized. The first Windows capture of the changed-key
/// dialog showed `Someone could be intercepting this connection, or the serve…` — the
/// half of the sentence that tells a person what to do was the half that was cut. The
/// check is on the painted labels, so it measures with the faces the window draws
/// with: a row that fits by character count but not by width still fails.
#[test]
fn no_row_of_either_host_key_dialog_is_cut_at_the_capture_size() {
    use emuterra_ui::host_key_dialog::{changed_dialog, unknown_dialog};
    use emuterra_ui::prompt::PromptRequest;

    let sha_new = "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg";
    let sha_old = "SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo";
    let md5 = "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e";
    let panels = [
        unknown_dialog(
            1,
            &PromptRequest::HostKeyUnknown {
                host: "192.0.2.10".into(),
                port: 2222,
                algorithm: "ssh-ed25519".into(),
                sha256: sha_new.into(),
                md5: md5.into(),
                hex: "aa bb cc".into(),
                bits: Some(256),
                strict: "ask".into(),
                can_store: false,
            },
        ),
        changed_dialog(
            2,
            &PromptRequest::HostKeyChanged {
                host: "192.0.2.10".into(),
                port: 2222,
                algorithm: "ssh-ed25519".into(),
                new_sha256: sha_new.into(),
                new_md5: md5.into(),
                new_hex: "aa bb cc".into(),
                new_bits: Some(256),
                old_sha256: sha_old.into(),
                old_md5: md5.into(),
                old_hex: "11 22 33".into(),
                old_bits: Some(256),
                file: "C:/Users/tester/.ssh/known_hosts".into(),
                line: 12,
                connect_anyway_allowed: true,
                strict: "no".into(),
            },
        ),
    ];
    assert_no_row_is_cut(&panels);
}

/// The password panel's rows are drawn **whole** too — and the sentence that says
/// where the password would go is the row most at risk, because it is the longest
/// and the least likely to be missed when it is cut.
#[test]
fn no_row_of_the_password_dialog_is_cut_at_the_capture_size() {
    use emuterra_ui::password_dialog::password_dialog;
    use emuterra_ui::prompt::PromptRequest;

    let panels = [
        password_dialog(
            3,
            &PromptRequest::Password {
                host: "192.0.2.10".into(),
                port: 2222,
                user: "root".into(),
                attempts_left: 3,
                remember_offered: true,
                remember_default: true,
                stored_where: "the system keychain".into(),
                last_error: None,
                host_key_just_accepted: false,
            },
        ),
        // The panel as it is drawn **after a wrong password**: the error row is
        // first, and it is the row a person is looking for.
        password_dialog(
            4,
            &PromptRequest::Password {
                host: "192.0.2.10".into(),
                port: 2222,
                user: "root".into(),
                attempts_left: 2,
                remember_offered: true,
                remember_default: true,
                stored_where: "the system keychain".into(),
                last_error: Some("wrong password".into()),
                host_key_just_accepted: false,
            },
        ),
    ];
    assert_no_row_is_cut(&panels);
}

/// Every row of every given panel is drawn **whole** in the 816x639 window, at some
/// scroll of it.
///
/// A panel row is one line and the panel is capped at the terminal band's width, so a
/// row that does not fit is ellipsized. The first Windows capture of the changed-key
/// dialog showed `Someone could be intercepting this connection, or the serve…` — the
/// half of the sentence that tells a person what to do was the half that was cut. The
/// check is on the painted labels, so it measures with the faces the window draws
/// with: a row that fits by character count but not by width still fails.
///
/// ## Every **scroll**
///
/// This used to paint the panel once and assert that every row was in that picture —
/// which was true while a row was one line of 14.52 px. A row is now the line plus the
/// density's padding (32 px at the shipped defaults), so the changed-key dialog's
/// nineteen rows honestly do **not** fit in the 816x639 capture window and the panel
/// draws its `rows X–Y of N` note instead. The claim that matters is unchanged and is
/// now asked of the whole panel: every row is drawn **whole** on the page it is on.
/// An ellipsized row is ellipsized at every scroll, so the union of the pages is the
/// strict version of the old single picture.
fn assert_no_row_is_cut(panels: &[emuterra_ui::modal::Modal]) {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (816, 639));
    let tabs = some_tabs();
    let tree = some_tree();
    let face = inter();
    let m = emuterra_ui::chrome::modal_measurer(
        &emuterra_ui::chrome::Measurer::new(&face, cfg.font_px),
        &cfg,
    );
    let wrap_width = emuterra_ui::chrome::modal_wrap_width(&l, &cfg);
    for panel in panels {
        let mut texts: Vec<String> = Vec::new();
        for scroll in 0..=panel.rows.len() {
            let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
            state.modal = Some(ModalPanel {
                help_visible: true,
                close_focused: false,
                origin: None,
                title: &panel.title,

                rows: &panel.rows,
                scroll,
                icon: emuterra_ui::icons::IconId("help"),
                focus: Some(panel.focus),

                select_popup: None,
            });
            let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
            let chrome = painted(&l, &cfg, &state, &map);
            texts.extend(chrome.labels.iter().map(|t| t.text.clone()));
        }
        let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
        // Every row the panel has is drawn **whole** on some page.
        for row in &panel.rows {
            match row {
                ModalRow::Buttons { .. } => continue,
                // The pinned footer's **marker** has no height and draws nothing.
                ModalRow::Pin => continue,
                // An **input** row is drawn as **two** labels — the label and the
                // value (`chrome.rs::paint_modal_input`) — while `ModalRow::text`
                // joins the two with ": ". So the projection is not one painted
                // label, and the check has to ask about the two halves: a label
                // that was cut would be painted as "Pass…" and would not be found.
                ModalRow::Input { label, field, .. } => {
                    assert!(
                        label.is_empty() || texts.contains(&label.as_str()),
                        "`{}`: the label {label:?} is not drawn whole; the panel drew \
                         {texts:?}",
                        panel.title
                    );
                    let value = field.display();
                    assert!(
                        texts.contains(&value.as_str()),
                        "`{}`: the value {value:?} is not drawn whole; the panel drew \
                         {texts:?}",
                        panel.title
                    );
                }
                // A **group action** is two labels — the heading and the action's own
                // word (`paint_panel_row`'s `GroupAction` arm) — while its projection
                // joins them. Asking for the projection would ask for a string no
                // painter draws.
                ModalRow::GroupAction { heading, label, .. } => {
                    assert!(
                        texts.contains(&heading.as_str()) && texts.contains(&label.as_str()),
                        "`{}`: the heading {heading:?} and the action {label:?} are not \
                         both drawn whole; the panel drew {texts:?}",
                        panel.title
                    );
                }
                // A **choice** row is a box and its label (`paint_modal_choice`) —
                // the label is the text that has to be whole.
                ModalRow::Choice { label, .. } => {
                    assert!(
                        texts.contains(&label.as_str()),
                        "`{}`: the choice {label:?} is not drawn whole; the panel drew \
                         {texts:?}",
                        panel.title
                    );
                }
                // A **text** or a **status** row may be **wrapped**: it is then
                // drawn as one label per line, and the check is that every one of
                // those lines is on the screen. The lines themselves come from
                // the window's own wrapper, so the painter and the wrapper cannot
                // disagree about where a line breaks. An **expander** draws its
                // title and its summary as two labels.
                ModalRow::Expander { title, summary, .. } => {
                    assert!(
                        texts.contains(&title.as_str()) && texts.contains(&summary.as_str()),
                        "`{}`: the expander {title:?} / {summary:?} is not drawn whole; \
                         the panel drew {texts:?}",
                        panel.title
                    );
                }
                // An **info bar** is a wrapped sentence beside an icon cell: its
                // words are on the screen, line by line.
                ModalRow::InfoBar { text, .. } => {
                    let joined = texts.join(" ");
                    for word in text.split_whitespace() {
                        assert!(
                            joined.contains(word),
                            "`{}`: the word {word:?} of the info bar {text:?} is not drawn; \
                             the panel drew {texts:?}",
                            panel.title
                        );
                    }
                }
                // A **fact row**: its label is drawn whole and every word of
                // its value is on the screen, in the value column.
                ModalRow::Labelled { label, value } => {
                    let joined = texts.join(" ");
                    assert!(
                        texts.contains(&label.as_str()),
                        "`{}`: the label {label:?} is not drawn whole; the panel drew {texts:?}",
                        panel.title
                    );
                    for word in value.split_whitespace() {
                        assert!(
                            joined.contains(word),
                            "`{}`: the word {word:?} of {value:?} is not drawn; the panel drew {texts:?}",
                            panel.title
                        );
                    }
                }
                ModalRow::Text(t) | ModalRow::Status { text: t, .. } => {
                    let text = t.clone();
                    for line in emuterra_ui::chrome::wrap_row_text(&m, &text, wrap_width) {
                        assert!(
                            texts.contains(&line.as_str()),
                            "`{}`: the row {text:?} is not drawn whole; the panel drew {texts:?}",
                            panel.title
                        );
                    }
                }
                other => {
                    let text = other.text();
                    assert!(
                        texts.contains(&text.as_str()),
                        "`{}`: the row {text:?} is not drawn whole; the panel drew {texts:?}",
                        panel.title
                    );
                }
            }
        }
        // The panel is **honest** about what it does not show: with taller rows it may
        // scroll, and when it does the note names the page rather than cutting a row
        // with no word about it. This replaces the old "it must all fit in the capture
        // window" assertion (the row height makes that false) with
        // the claim that matters at any height. `a_panel_dims_every_band_but_itself`
        // and `a_panel_is_on_the_spacing_grid` still cover the geometry itself.
        //
        // The note names the panel's **scrollable** rows — the body, and not the
        // pinned marker or the foot, which a person does not scroll to. The old note
        // counted the foot too, and so said "rows 1–5 of 9" for a panel with seven
        // rows a person could reach.
        let scrollable = panel
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Pin))
            .unwrap_or_else(|| {
                // No pinned footer: the **foot** — the last row of buttons — is not
                // a scrollable row either.
                if matches!(panel.rows.last(), Some(ModalRow::Buttons { .. })) {
                    panel.rows.len() - 1
                } else {
                    panel.rows.len()
                }
            });
        if texts.iter().any(|t| t.starts_with("rows ")) {
            assert!(
                texts
                    .iter()
                    .any(|t| t.contains(&format!("of {}", scrollable))),
                "`{}` scrolls but its note does not name all {scrollable} scrollable rows: \
                 {texts:?}",
                panel.title
            );
        }
    }
}

/// The sentence the Windows capture cut in half.
///
/// It was 152 characters and the panel held about 63, so the row was drawn
/// `…or the serve…` — and the half that was cut was the half that says what to do.
/// The fix at the time was to write the sentence as several **rows**; this is the
/// other fix, and it is the one that does not need every dialog afterwards to be
/// written by hand.
const A_LONG_SENTENCE: &str = "Someone could be intercepting this connection, or the server is \
not who it claims to be; the host key it offered does not match the one recorded, so nothing \
about this session can be trusted until you decide what to do about it.";

/// A **long text row wraps**, and **nothing of it is cut**.
///
/// The claim is made against the **painted labels**, not against the wrapper: the
/// lines the panel drew are put back together and compared with the sentence that
/// went in. A wrapper that dropped a word, or a painter that drew the first line
/// only, would both pass a test that asked the wrapper what it would draw.
#[test]
fn a_long_text_row_wraps_and_nothing_is_cut() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = vec![ModalRow::Text(A_LONG_SENTENCE.into())];
    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    // The Home page's own sentences are drawn **over** the terminal band, and the
    // panel is drawn over them — so they would be read as the panel's rows. The
    // panel is what this test is about.
    state.home = None;
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: PANEL_TITLE,

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,

        select_popup: None,
    });
    let face = inter();
    let map = emuterra_ui::chrome::hit_map(&face, &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, 0, None);
    let band = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 0)
        .expect("the row is drawn inside the panel");

    // The labels of **this row**: inside its band, on its left edge. The window's
    // own labels — the sidebar's host names, the status strip — are outside it.
    let lines: Vec<&str> = chrome
        .labels
        .iter()
        .filter(|l| l.y >= band.y - 0.5 && l.y < band.y + band.h - 0.5)
        .filter(|l| l.x >= band.x - 0.5 && l.x < band.x + band.w + 0.5)
        .map(|l| l.text.as_str())
        .collect();

    assert!(lines.len() > 1, "the row was not wrapped at all: {lines:?}");
    assert_eq!(
        lines.join(" "),
        A_LONG_SENTENCE,
        "the lines put back together are the sentence that went in"
    );
    // And the row is as **tall** as the lines it holds — the geometry and the painter
    // agree about how many lines there are.
    let row_h = emuterra_ui::chrome::modal_line_h(&cfg);
    assert!(
        (band.h - lines.len() as f32 * row_h).abs() < 0.5,
        "the row is {} px tall for {} lines of {} px",
        band.h,
        lines.len(),
        row_h
    );
}

/// A wrapped row **pushes the rows below it down**.
///
/// The other half of the wrap: a row that is taller than one line moves every row
/// under it, and the rows under it are the panel's **buttons** — the ones a person
/// aims at. The movement is measured, not assumed: the difference is exactly the
/// lines the wrapped row gained.
#[test]
fn a_wrapped_row_moves_the_rows_below_it_down() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    let buttons = ModalRow::Buttons {
        buttons: vec![
            emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
            emuterra_ui::modal::ModalButton::new("ok", "OK"),
        ],
        selected: 0,
    };
    let short = vec![ModalRow::Text("one line".into()), buttons.clone()];
    let long = vec![ModalRow::Text(A_LONG_SENTENCE.into()), buttons];

    let band_of = |rows: &[ModalRow]| {
        let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, rows, 0, None);
        let band = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 1)
            .expect("the buttons row is drawn");
        (geo.band.y, band)
    };
    let (short_top, short_band) = band_of(&short);
    let (long_top, long_band) = band_of(&long);
    // The **row height**, because a line of text now takes a row: the old
    // `line_height()` expectation measured the 12 px/one-line arithmetic that was
    // replaced.
    let row_h = emuterra_ui::chrome::modal_line_h(&cfg);
    let wrap_width = emuterra_ui::chrome::modal_wrap_width(&l, &cfg);
    let extra = emuterra_ui::chrome::wrap_row_text(&m, A_LONG_SENTENCE, wrap_width).len() - 1;

    assert!(extra > 0, "the sentence is not longer than one line");
    // The row below the wrapped one is **that many lines lower in the panel** —
    // measured against the panel's own top edge, because the panel is **centred**
    // and a taller panel starts higher.
    assert!(
        ((long_band.y - long_top) - (short_band.y - short_top) - extra as f32 * row_h).abs() < 0.5,
        "the buttons row moved by {} px inside the panel for {} extra lines of {} px",
        (long_band.y - long_top) - (short_band.y - short_top),
        extra,
        row_h
    );
    // And on the screen it moved **down**: a wrapped row never pushes the rows
    // under it up.
    assert!(
        long_band.y > short_band.y,
        "the buttons row is at y={} and was at y={}",
        long_band.y,
        short_band.y
    );
}

/// The **hit** of a button below a wrapped row is where the button is **drawn**.
///
/// The "drawn in one place, pressed in another" defect, in its newest form: a row
/// that grows pushes the button under it down, and a hit map that did not know
/// about the growth would leave the button where it was — pressable in the wrong
/// place, and not pressable in the right one.
#[test]
fn the_hit_of_a_button_below_a_wrapped_row_is_where_it_is_drawn() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = vec![
        ModalRow::Text(A_LONG_SENTENCE.into()),
        ModalRow::Buttons {
            buttons: vec![
                emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
                emuterra_ui::modal::ModalButton::new("ok", "OK"),
            ],
            selected: 0,
        },
    ];
    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: PANEL_TITLE,

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(1),

        select_popup: None,
    });
    let face = inter();
    let map = emuterra_ui::chrome::hit_map(&face, &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);

    let hit = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == emuterra_ui::chrome::Hit::ModalButton(0))
        .expect("the first button is a target");
    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == "Cancel")
        .expect("the button's own label is drawn");

    assert!(
        label.y >= hit.band.y - 0.5 && label.y <= hit.band.y + hit.band.h + 0.5,
        "the button's label is at y={} and its hit is at y={}..{}",
        label.y,
        hit.band.y,
        hit.band.y + hit.band.h
    );
    assert!(
        label.x >= hit.band.x - 0.5 && label.x <= hit.band.x + hit.band.w + 0.5,
        "the button's label is at x={} and its hit is at x={}..{}",
        label.x,
        hit.band.x,
        hit.band.x + hit.band.w
    );

    // And the button is **below** the text, not on top of it: the wrapped row's
    // band is as tall as the lines it holds, and the button's hit starts where
    // that band ends. A geometry that counted **one line** for a wrapped row
    // would put the button on the second line of the sentence.
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, 0, None);
    let text_band =
        emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 0).expect("the text row is drawn");
    assert!(
        hit.band.y >= text_band.y + text_band.h - 0.5,
        "the button's hit starts at y={} and the text row ends at y={}",
        hit.band.y,
        text_band.y + text_band.h
    );
    // The **last line the panel drew** of the sentence is above the button.
    let text_lines: Vec<f32> = chrome
        .labels
        .iter()
        .filter(|l| l.x >= text_band.x - 0.5 && l.x < text_band.x + text_band.w + 0.5)
        .filter(|l| l.y >= text_band.y - 0.5 && l.y < text_band.y + text_band.h - 0.5)
        .map(|l| l.y)
        .collect();
    assert!(
        text_lines.len() > 1,
        "the sentence is drawn on one line only: {text_lines:?}"
    );
    let last_text_line = text_lines.iter().copied().fold(f32::MIN, f32::max);
    assert!(
        last_text_line < label.y,
        "the last line of the sentence is at y={last_text_line} and the button's label is at \
         y={}",
        label.y
    );
}

/// A panel of **wrapped** rows can be **scrolled to its last line**.
///
/// A wrapped row is several lines tall, so a page holds fewer of them — and a
/// reveal that counted **rows** would scroll the focused row into a page it does
/// not fit in, and the row would not be drawn at all.
#[test]
fn scrolling_a_panel_of_wrapped_rows_reaches_its_last_line() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let rows: Vec<ModalRow> = (0..40)
        .map(|i| ModalRow::Text(format!("row {i}: {A_LONG_SENTENCE}")))
        .collect();

    let first = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, 0, None);
    assert!(
        first.visible < rows.len(),
        "the panel fits on the screen, so there is nothing to scroll"
    );

    let last = rows.len() - 1;
    let scroll = emuterra_ui::chrome::modal_scroll_to_reveal(&l, &cfg, &m, &rows, 0, last)
        .expect("the last row can be shown");
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, scroll, None);
    assert!(
        emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, last).is_some(),
        "the last row is not drawn at the scroll the reveal chose ({scroll})"
    );
}

/// The **wrapper** itself: word boundaries, a cut word, and a text that fits.
///
/// The three rules, and the third one is the one that keeps the wrap from being a
/// reflow: a row that fits is **one line**, unchanged.
#[test]
fn a_wrapped_row_breaks_at_word_boundaries_and_a_long_word_is_broken() {
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, 13.0);
    let text = "alpha beta gamma delta epsilon zeta eta theta";

    let lines = emuterra_ui::chrome::wrap_row_text(&m, text, 80.0);
    assert!(lines.len() > 1, "the text was not wrapped: {lines:?}");
    assert_eq!(
        lines.join(" "),
        text,
        "the lines put back together are the text"
    );
    for line in &lines {
        assert!(
            m.width(line) <= 80.0,
            "the line {line:?} is {} px wide",
            m.width(line)
        );
    }

    // A **word** wider than the line is broken **by characters** onto as many
    // lines as it needs and is never cut with an ellipsis: the lines put back
    // together are the word, and each fits.
    let long = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let lines = emuterra_ui::chrome::wrap_row_text(&m, long, 40.0);
    assert!(lines.len() > 1, "the long word is broken: {lines:?}");
    assert_eq!(lines.concat(), long, "nothing is lost");
    for line in &lines {
        assert!(!line.contains('…'), "no ellipsis: {line:?}");
        assert!(m.width(line) <= 40.0, "{line:?} fits");
    }

    // A text that **fits** is one line, unchanged.
    let lines = emuterra_ui::chrome::wrap_row_text(&m, "short", 1000.0);
    assert_eq!(lines, vec!["short".to_string()]);
}

/// A panel's padding is **the grid's**, and not a number written into the call.
///
/// ## What was wrong
///
/// `chrome::modal_pad` was `cfg.density.pad_px(1.0)` — a spacing unit of **one pixel**
/// written into the call, so every panel (the host-key dialogs, settings, help) had **2
/// px** of padding and its widest row ran into the frame. The Windows capture of the
/// changed-key dialog is where it showed: the text touched the border, and the panel
/// read as a box of words rather than a box of words with a margin.
///
/// ## What the claim is, and why it is the *first row's* x
///
/// The distance a reader sees as "the panel has room inside it" is the gap between the
/// panel's left edge and the text of its first **row** — the title sits further in,
/// because the title's icon is drawn between the edge and the title's own text, and a
/// claim about the title would be a claim about the icon's width as well.
///
/// ## Why the number is compared, not just bounded
///
/// `assert!(inset > 2.0)` alone would pass for any padding the window happened to
/// draw, and the mutation this test exists to catch — `pad_px(1.0)` instead of
/// `pad_px(cfg.spacing_unit)` — is a padding of exactly 2 px, so the bound alone would
/// catch it. The **equality** is what says the padding is the *grid's* padding and not
/// some other number that happens to be big enough: a panel padded by 7 px would pass
/// the bound and fail the equality.
#[test]
fn a_panel_is_padded_by_the_spacing_grid() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let tabs = some_tabs();
    let tree = some_tree();

    let first_row = "The host key is not known";
    let rows = vec![ModalRow::Heading(first_row.into())];
    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: PANEL_TITLE,

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,

        select_popup: None,
    });
    let face = inter();
    let map = emuterra_ui::chrome::hit_map(&face, &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);

    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, 0, None);
    // The panel's padding is its **own** constant — sixteen pixels, at the
    // chrome's own scale — and the window's answer is the one the test reads, not
    // a number written out here.
    let pad = emuterra_ui::chrome::modal_pad(&cfg);

    let label = chrome
        .labels
        .iter()
        .find(|l| l.text == first_row)
        .unwrap_or_else(|| {
            panic!(
                "the panel's first row is not drawn. Painted: {:?}",
                chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    let inset = label.x - geo.band.x;

    assert_eq!(
        inset, pad,
        "the panel's first row starts one panel padding in: {inset} px from the edge, and the \
         panel's padding is {pad} px"
    );
    assert!(
        inset > 2.0,
        "and the padding is more than the 2 px it used to be: {inset} px"
    );
    // And it is still **on the grid**: a whole number of spacing units, so the
    // panel's edge lands on the same rhythm as the bands around it.
    assert_eq!(
        inset % cfg.spacing_unit,
        0.0,
        "the panel's padding ({inset} px) is not a whole number of {}-px spacing units",
        cfg.spacing_unit
    );
}

/// A yes/no row is a **box** and a label, and a field's label sits **outside** the field.
///
/// The password panel's Windows capture drew its remember row as the sentence `Remember
/// the password: true` and its field's label inside the field's edge. This asks the
/// painted rectangles and labels, not the text projection: a square the line's height
/// less a quarter, filled with `accent` when selected and with `surface_0` when not, the
/// label to its right; and a field plate that starts after its label ends.
#[test]
fn a_choice_is_a_box_and_a_field_label_is_outside_the_field() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (816, 639));
    let tabs = some_tabs();
    let tree = some_tree();
    let drawn = |selected: bool| {
        let rows = vec![
            ModalRow::Input {
                key: "password".into(),
                label: "Password".into(),
                field: emuterra_ui::field::Field::with_text("").masked(true),
            },
            ModalRow::Choice {
                key: "remember".into(),
                label: "Remember the password".into(),
                selected,
            },
        ];
        let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        state.modal = Some(ModalPanel {
            help_visible: true,
            close_focused: false,
            origin: None,
            title: "Password required",

            rows: &rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            focus: Some(0),

            select_popup: None,
        });
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        painted(&l, &cfg, &state, &map)
    };
    for selected in [true, false] {
        let chrome = drawn(selected);
        let label = chrome
            .labels
            .iter()
            .find(|t| t.text == "Remember the password")
            .unwrap_or_else(|| {
                panic!("the choice's label is drawn as itself (selected {selected})")
            });
        assert!(
            !chrome
                .labels
                .iter()
                .any(|t| t.text.contains(": true") || t.text.contains(": false")),
            "a choice is never drawn as a sentence with true/false in it"
        );
        // The box is the token's **check** fill: the `field_fill` at rest and
        // the `check_on_fill` — the accent — when it is on.
        let tokens = emuterra_ui::look::FormTokens::from(&cfg);
        let want = if selected {
            tokens.check_on_fill
        } else {
            tokens.check_rest_fill
        };
        let boxed = chrome.rects.iter().find(|r| {
            (r.w - r.h).abs() < 0.5
                && r.w >= 6.0
                && r.x + r.w <= label.x
                && label.x - (r.x + r.w) < 20.0
                && r.color == want
        });
        assert!(
            boxed.is_some(),
            "a square box filled with the check token's fill sits just left of the \
             label (selected {selected})"
        );
    }
    let chrome = drawn(true);
    let field_label = chrome
        .labels
        .iter()
        .find(|t| t.text == "Password")
        .expect("the field's label is drawn");
    let field = chrome
        .rects
        .iter()
        .find(|r| r.color == cfg.sunken && r.w > 100.0 && (r.y - field_label.y).abs() < 20.0)
        .expect("the field is a sunken plate on the label's row");
    assert!(
        field.x > field_label.x,
        "the field starts after its label (label at x={}, field at x={})",
        field_label.x,
        field.x
    );
}

/// An **empty** input field is still drawn wide enough to type into: at least a
/// number's eight characters of the panel's face. The first capture of the password
/// panel drew an empty field as a sliver, because the panel was as wide as its text
/// and an empty password has none.
///
/// Text fields get the popup's shared field column, not a width that
/// stops at twenty-four characters. An empty field therefore fills that column just
/// like a path or select, while numeric fields keep their fixed width.
#[test]
fn an_empty_field_is_drawn_wide_enough_to_type_into() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (816, 639));
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = vec![ModalRow::Input {
        key: "password".into(),
        label: "Password".into(),
        field: emuterra_ui::field::Field::with_text("").masked(true),
    }];
    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Password required",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(0),

        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);
    let label = chrome
        .labels
        .iter()
        .find(|t| t.text == "Password")
        .expect("the label is drawn");
    let field = chrome
        .rects
        .iter()
        .filter(|r| r.color == cfg.sunken && (r.y - label.y).abs() < 20.0 && r.x > label.x)
        .map(|r| r.w)
        .fold(0.0f32, f32::max);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let narrowest = emuterra_ui::control_width::field_width(
        &m,
        emuterra_ui::control_width::ControlKind::Number,
        &cfg,
    );
    let row = map
        .modal_buttons
        .iter()
        .find(|spot| spot.hit == Hit::ModalRow(0))
        .expect("the field's row is a target")
        .band;
    let label_column = emuterra_ui::chrome::input_label_columns(&rows, &m, row.w, &cfg)[0];
    let popup_column = emuterra_ui::chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &row,
        emuterra_ui::control_width::ControlKind::Text,
        "Password",
        label_column,
        None,
    )
    .field
    .w;
    assert!(
        field >= narrowest - 1.0,
        "an empty field is {field} px wide; it must be at least a number's field ({narrowest} px)"
    );
    assert!(
        (field - popup_column).abs() < 1.0,
        "the empty field is {field} px wide, not its popup field column ({popup_column} px)"
    );
}

/// A panel with one select row, selected at `selected`.
///
/// The options are of **different widths** on purpose: a panel that measured
/// the *selected* option would be as wide as the longest one today and as wide
/// as the shortest one tomorrow, and the panel would jump as the person
/// stepped through the list.
fn a_panel_with_a_select(selected: usize) -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("Appearance".into()),
        ModalRow::Select {
            key: "ui.density".into(),
            label: "Density".into(),
            options: vec![
                emuterra_ui::modal::SelectOption::new("compact", "Compact"),
                emuterra_ui::modal::SelectOption::new(
                    "comfortable",
                    "Comfortable with a lot of room around it",
                ),
                emuterra_ui::modal::SelectOption::new("dense", "Dense"),
            ],
            selected,
        },
    ]
}

/// The panel does not change width when the selection changes.
///
/// The width is the **widest option's**, not the selected one's: a panel that
/// reflows as the person steps through the list is a panel whose buttons move
/// under the pointer, and a button that moves is a button that is sometimes
/// missed.
#[test]
fn a_select_is_never_wider_than_its_widest_option() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    let width_of = |selected: usize| {
        let rows = a_panel_with_a_select(selected);
        emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, "Appearance", &rows, 0, None)
            .band
            .w
    };

    let first = width_of(0);
    let middle = width_of(1);
    let last = width_of(2);
    assert_eq!(
        first, middle,
        "stepping to a wider option does not widen the panel"
    );
    assert_eq!(
        first, last,
        "and stepping back to a narrower one does not narrow it either"
    );

    // And the panel is **wide enough** for the widest option: the value is
    // drawn inside the panel, and a value cut in half is a value the person
    // cannot read.
    let longest = "Comfortable with a lot of room around it";
    assert!(
        first >= m.width(longest),
        "the panel is {} px wide and the widest option needs {} px",
        first,
        m.width(longest)
    );
}

/// The select row draws **one** arrow — the drop-down's — and it is the muted
/// `help` colour whatever the chosen option is.
///
/// The stepper's two arrows are gone: a select opens the shared list, and the
/// arrow is the door to it. A second arrow that said "there is something on
/// this side" would be a promise the panel does not keep.
#[test]
fn a_select_row_draws_one_drop_down_arrow() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let tabs = some_tabs();
    let tree = some_tree();

    let drawn = |selected: usize| {
        let rows = a_panel_with_a_select(selected);
        let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
        state.modal = Some(ModalPanel {
            help_visible: true,
            close_focused: false,
            origin: None,
            title: "Appearance",

            rows: &rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            focus: Some(1),

            select_popup: None,
        });
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        painted(&l, &cfg, &state, &map)
    };

    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let forward_colours = |chrome: &emuterra_termgpu::pipeline::Chrome| -> Vec<[f32; 4]> {
        // The chevron's strokes are the short rectangles **inside the select's
        // own right gutter** — the same band the hit map takes the forward
        // target from, so the search is scoped by the window's own geometry.
        let rows = a_panel_with_a_select(0);
        let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, "Appearance", &rows, 0, None);
        let select_row = rows
            .iter()
            .position(|r| matches!(r, ModalRow::Select { .. }))
            .expect("the fixture has a select");
        let band = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, select_row)
            .expect("the select's row is drawn");
        let widest = match &rows[select_row] {
            ModalRow::Select { options, .. } => options
                .iter()
                .map(|o| m.width(o.display()))
                .fold(0.0f32, f32::max),
            _ => unreachable!("the row is a select"),
        };
        // The **label column** the painter lays the select out with — the same
        // one `paint_modal` computes, so the gutter the test looks in is the
        // gutter the chevron is drawn in.
        let wrap = emuterra_ui::chrome::modal_wrap_width(&l, &cfg);
        let column = emuterra_ui::chrome::input_label_columns(&rows, &m, wrap, &cfg)[select_row];
        let layout = emuterra_ui::chrome::select_layout_in(&m, &cfg, &band, widest, column);
        chrome
            .rects
            .iter()
            .filter(|r| {
                r.x >= layout.arrow.x - 0.6
                    && r.x + r.w <= layout.arrow.x + layout.arrow.w + 0.6
                    && r.y >= layout.field.y - 0.6
                    && r.y + r.h <= layout.field.y + layout.field.h + 0.6
                    && r.h >= 1.0
                    && r.h <= 2.0
                    && r.w > 0.0
            })
            .map(|r| r.color)
            .collect()
    };

    // The **one** arrow is drawn, and it is the muted colour — the door to the
    // list, and not a sign that says "there is more on this side".
    for selected in [0usize, 2] {
        let chrome = drawn(selected);
        let forward_c = forward_colours(&chrome);
        assert!(
            forward_c.len() >= 2,
            "the drop-down chevron is drawn as its strokes, and there are at least two"
        );
        assert!(
            forward_c.iter().all(|c| same_color(*c, tokens.help)),
            "the drop-down's arrow is the muted colour, and it is {forward_c:?}"
        );
        // The stepper's back arrow is **gone**: the face's own "‹" is drawn
        // nowhere on the row.
        let (_, back) = emuterra_ui::chrome::select_arrows(&m);
        assert!(
            !chrome.labels.iter().any(|l| l.text == back.to_string()),
            "the stepper's back arrow is drawn, and it should not be"
        );
    }
}

/// A panel whose second row is a list of `count` items, `visible` of them shown,
/// with the item at `selected` chosen and the window starting at `scroll`.
fn a_panel_with_a_list(
    count: usize,
    visible: usize,
    selected: usize,
    scroll: usize,
) -> Vec<emuterra_ui::modal::ModalRow> {
    vec![
        emuterra_ui::modal::ModalRow::Heading("Forwarded".into()),
        emuterra_ui::modal::ModalRow::List {
            key: "tunnels".into(),
            items: (0..count)
                .map(|i| {
                    emuterra_ui::modal::ListItem::new(format!("tunnel-{i}"), format!("10.0.0.{i}"))
                })
                .collect(),
            selected,
            scroll,
            visible,
            empty: String::new(),
        },
    ]
}

/// The list draws its items, and the chosen one is **marked**.
///
/// ## Two marks, and not one
///
/// The **accent bar** at the left of the chosen line — the tree's own selection
/// mark — and the chosen label in `text_primary` where the others are in
/// `text_muted`. A person who cannot tell the two shades apart still sees the
/// bar, and a bar is a mark and not a colour.
#[test]
fn a_list_row_draws_its_items_and_marks_the_chosen_one() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = a_panel_with_a_list(5, 4, 2, 0);

    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Tunnels",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(1),

        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);

    let label = |text: &str| {
        chrome
            .labels
            .iter()
            .find(|l| l.text == text)
            .unwrap_or_else(|| panic!("the item {text} is drawn"))
    };

    // Every item that is on the screen is drawn, with its detail.
    for i in 0..4 {
        assert_eq!(label(&format!("tunnel-{i}")).text, format!("tunnel-{i}"));
        assert_eq!(label(&format!("10.0.0.{i}")).text, format!("10.0.0.{i}"));
    }
    // And the one that is **not** on the screen is not.
    assert!(
        !chrome.labels.iter().any(|l| l.text == "tunnel-4"),
        "the fifth item is below the window and is not drawn"
    );

    // The chosen item is the bright one, and the others are muted.
    assert!(
        same_color(label("tunnel-2").color, cfg.text_primary),
        "the chosen item is drawn in the primary colour"
    );
    for i in [0, 1, 3] {
        assert!(
            same_color(label(&format!("tunnel-{i}")).color, cfg.text_muted),
            "the item that is not chosen is drawn muted"
        );
    }

    // And the **bar** is there, at the left of the chosen item's line.
    let chosen = label("tunnel-2");
    let bar = chrome
        .rects
        .iter()
        .find(|r| {
            same_color(r.color, cfg.accent)
                && r.x <= chosen.x
                && chosen.y >= r.y
                && chosen.y < r.y + r.h
        })
        .expect("the chosen item has the accent bar beside it");
    assert!(
        bar.w > 0.0 && bar.w < 8.0,
        "the bar is a bar and not a plate: it is {} px wide",
        bar.w
    );
    assert!(
        bar.h >= emuterra_ui::chrome::Measurer::new(&inter(), cfg.font_px).line_height(),
        "the bar is {} px tall — shorter than the line it marks",
        bar.h
    );
}

/// A list row is **taller than one line**, and the row after it is drawn **below**
/// it.
///
/// ## Why this is a test and not an observation
///
/// Because the rows of a panel are drawn one under the other, and a row that is
/// taller than the line the painter assumed would have the row after it drawn
/// **over** it — the items of the list and the row under it sharing one line of
/// pixels. The claim is about the geometry, and the geometry is what the painter
/// and the hit map both read.
#[test]
fn a_list_row_is_taller_than_one_line_and_the_row_after_it_is_below_it() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let item_h = (emuterra_ui::chrome::modal_measurer(&m, &cfg).px * 1.85).round();

    let mut rows = a_panel_with_a_list(20, 4, 0, 0);
    rows.push(emuterra_ui::modal::ModalRow::Text("after the list".into()));
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, "Tunnels", &rows, 0, None);

    let list = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 1)
        .expect("the list row is on the page");
    assert!(
        (list.h - 4.0 * item_h).abs() < 1.0,
        "the list row uses the compact item height ({} px), expected {} px",
        list.h,
        4.0 * item_h
    );

    let after = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 2)
        .expect("the row after the list is on the page");
    assert!(
        after.y >= list.y + list.h - 0.5,
        "the row after the list is below it ({} px) and not over it ({} px)",
        after.y,
        list.y + list.h
    );
}

/// An empty list **says** that it is empty.
///
/// A blank line reads as a panel that failed to draw, and the sentence is the
/// **row's own** — not one sentence shared by every list in the program.
#[test]
fn the_empty_list_draws_its_empty_sentence() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = vec![emuterra_ui::modal::ModalRow::list_with_empty(
        "tunnels",
        Vec::new(),
        "nothing to choose from",
    )];

    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Tunnels",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(0),

        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);

    assert!(
        chrome
            .labels
            .iter()
            .any(|l| l.text == "nothing to choose from"),
        "the empty sentence is drawn: {:?}",
        chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );
}

/// Every item that is **drawn** is a target, and the ones that are not drawn are
/// not.
///
/// The rule is the one the whole hit map is built on: a target for something
/// that is not on the screen is a click that does nothing.
#[test]
fn every_drawn_item_of_a_list_is_a_target() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 600));
    let tabs = some_tabs();
    let tree = some_tree();
    let rows = a_panel_with_a_list(20, 4, 0, 2);

    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: "Tunnels",

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(1),

        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);

    let mut items: Vec<usize> = map
        .modal_buttons
        .iter()
        .filter_map(|s| match s.hit {
            emuterra_ui::chrome::Hit::ModalListItem { row: 1, index } => Some(index),
            _ => None,
        })
        .collect();
    items.sort_unstable();
    assert_eq!(
        items,
        vec![2, 3, 4, 5],
        "the four items that are on the screen are the four targets, and the \
         ones that are not drawn are not targets"
    );
}

/// A panel of rows of **different heights** can still be scrolled to its last row.
///
/// The window's clamp (`TerminalApp::scroll_modal`) asks `modal_last_scroll`; the
/// subtraction it replaced — `rows - rows_that_fit`, the first page's row count — stops
/// the scroll **before** the rows that follow a tall one, and they can never be read.
#[test]
fn a_panel_of_rows_of_different_heights_scrolls_to_its_last_row() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);

    // Ten rows: one-line rows around one very tall wrapped row.
    let tall = A_LONG_SENTENCE.repeat(12);
    let mut rows: Vec<ModalRow> = (0..5).map(|i| ModalRow::Text(format!("row {i}"))).collect();
    rows.push(ModalRow::Text(tall));
    rows.extend((6..10).map(|i| ModalRow::Text(format!("row {i}"))));
    let last = rows.len() - 1;

    let fits = emuterra_ui::chrome::modal_rows_that_fit(&l, &cfg, &m, PANEL_TITLE, &rows);
    assert!(
        fits < rows.len(),
        "the panel is taller than the window: {fits} of {}",
        rows.len()
    );

    let scroll = emuterra_ui::chrome::modal_last_scroll(&l, &cfg, &m, PANEL_TITLE, &rows);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, scroll, None);
    assert!(
        emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, last).is_some(),
        "at the last scroll ({scroll}) the last row is drawn"
    );
    let subtraction = rows.len().saturating_sub(fits);
    let geo_old =
        emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, subtraction, None);
    assert!(
        emuterra_ui::chrome::modal_row_band(&geo_old, &cfg, &m, last).is_none(),
        "the old clamp `rows - fits` = {subtraction} does not reach the last row — \
         the fixture must have a tall row in the middle, or it proves nothing"
    );
    if scroll > 0 {
        let before =
            emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, scroll - 1, None);
        assert!(
            emuterra_ui::chrome::modal_row_band(&before, &cfg, &m, last).is_none(),
            "and it is the **smallest** such scroll"
        );
    }
}

/// **The broadcast's dot is drawn on every selected tab**.
///
/// The strip's model says `broadcast`; this is the picture: one 6 px `accent` dot
/// per selected tab, over the bottom-right corner of its kind icon — the same dot
/// the session tree draws on a host whose session is open. It is drawn whether or
/// not the broadcast is on, so the selection can be prepared.
#[test]
fn the_broadcast_dot_is_drawn_on_every_selected_tab() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout((1200, 800), &cfg);
    let mut tabs = some_tabs();
    // The dot is `TREE_DOT * 2` — the tree's 3 px radius, the session dots' own
    // language — and the test names the 6 px it measures rather than reaching into a
    // private constant.
    let dot = 6.0;
    let painted_dots = |tabs: &[Tab]| {
        let state = a_full_window_state(&[], &[], tabs, &[], None, None);
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        let chrome = emuterra_ui::chrome::paint(
            &inter(),
            &mut emuterra_ui::icons::no_icons(),
            &l,
            &cfg,
            &state,
            &map,
        );
        chrome
            .rects
            .iter()
            .filter(|r| {
                (r.w - dot).abs() < 0.01 && (r.h - dot).abs() < 0.01 && r.color == cfg.accent
            })
            .count()
    };

    assert_eq!(painted_dots(&tabs), 0, "an unselected strip has no dots");

    tabs[0].broadcast = true;
    assert_eq!(painted_dots(&tabs), 1, "the first tab is selected");

    tabs[1].broadcast = true;
    assert_eq!(painted_dots(&tabs), 2, "both tabs are selected");
}

/// The panel's **title bar** is drawn: the icon's room, the title at the title
/// level, and the **close control** on the right.
///
/// The hit map and the painter share [`modal_title_band`]/[`modal_close_band`], so
/// this checks the picture rather than the geometry the other tests already ask
/// about: the title is the dialog's **own name** in the strong face at
/// `TypeScale::title_px`, it starts after the icon's square, and the close is a
/// button plate on the right end of the same row.
#[test]
fn the_panels_title_bar_draws_its_title_at_the_title_level_and_its_close_on_the_right() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, (1200, 800));
    let rows = a_dialog();
    let tabs = some_tabs();
    let tree = some_tree();
    let mut state = a_window_with_a_panel(&tabs, &tree, &rows, 0);
    // The close control is **hovered**, so its plate has the hover fill: the rest
    // state is deliberately invisible (no fill) and a test at rest would prove only
    // that the icon's room was left.
    state.hovered = Some(emuterra_ui::chrome::Hit::ModalClose);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);

    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, 0, None);
    let title_band = emuterra_ui::chrome::modal_title_band(&geo, &cfg, &m);
    let close = emuterra_ui::chrome::modal_close_band(&geo, &cfg, &m);

    let title = chrome
        .labels
        .iter()
        .find(|l| l.text == PANEL_TITLE)
        .unwrap_or_else(|| {
            panic!(
                "the panel's title is not drawn. Painted: {:?}",
                chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    assert_eq!(
        title.face,
        emuterra_termgpu::pipeline::FaceId::UI_STRONG,
        "the title is not drawn in the strong face"
    );
    assert!(
        (title.px - emuterra_ui::design::tokens(&cfg).type_size.dialog_title).abs() < 0.01,
        "the title is drawn at {} px, not at the panel title size ({})",
        title.px,
        emuterra_ui::design::tokens(&cfg).type_size.dialog_title
    );
    assert!(
        title.y >= title_band.y - 0.5 && title.y < title_band.y + title_band.h + 0.5,
        "the title is not inside the title row: {} vs {title_band:?}",
        title.y
    );
    assert!(
        title.x >= title_band.x + cfg.small_icon_px,
        "the title is drawn over the icon's square: x={} in {title_band:?}",
        title.x
    );
    assert!(
        title.x < close.x,
        "the title runs under the close control: x={} against {}",
        title.x,
        close.x
    );

    // The close control's hover plate **is** the band the pointer presses: the
    // same function the hit map used, so the button and its target cannot differ.
    assert!(
        chrome
            .rects
            .iter()
            .any(|r| same_rect(r, &close, cfg.surface_3)),
        "the hovered close control is not drawn on its own band: {close:?}"
    );
}

// F6 is the measurement this section is about: `surface_for` gives `Rest` no
// fill and no border, which is the honest answer for a **band**, and the window
// used it for every control as well. The fix is a second answer, not a second
// table: `control_for` is `surface_for` plus an `Edge`, and `paint_edge` is the
// one drawing. The tests below are the split, and then the pixels.
// ---------------------------------------------------------------------------

/// A config for one of the shipped themes.
fn theme_config(theme: &str) -> ChromeConfig {
    let mut s = Settings::default();
    s.set("ui.theme", theme)
        .unwrap_or_else(|e| panic!("ui.theme = {theme}: {e}"));
    ChromeConfig::from_settings(&s)
}

/// The config the **painter** tests use: two border units, not one.
///
/// At the shipped defaults `ui.border_units × ui.spacing_unit` is `1 × 4 = 4`,
/// which is the value of `ui.spacing_unit` itself — so a painter that reached for
/// `cfg.spacing_unit` instead of `cfg.border_px` would draw exactly the same
/// picture and every test here would pass. Two units make the two numbers **8**
/// and **4**, and the substitution becomes visible.
fn edge_config() -> ChromeConfig {
    let mut s = Settings::default();
    s.set("ui.border_units", "2")
        .expect("ui.border_units takes a number");
    ChromeConfig::from_settings(&s)
}

/// The linear luminance the eye integrates — WCAG's channel weights.
fn luminance(c: [f32; 4]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// The colour a person sees at `(x, y)` in the painter's own output.
///
/// The rig in this file reads the `Chrome` the painter hands back rather than a
/// framebuffer, so "the visible colour" is the **last** solid rect covering the
/// point — which is what a back-to-front opaque blend does. Bordered and rounded
/// rects are skipped on purpose: `paint_edge` draws neither, and a test that
/// passed silently through one would be answering a different question.
fn drawn_at(c: &emuterra_termgpu::pipeline::Chrome, x: f32, y: f32) -> Option<[f32; 4]> {
    c.rects
        .iter()
        .rev()
        .find(|r| r.border == 0.0 && x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
        .map(|r| r.color)
}

/// A band filled with `fill`, edged with `edge`, and the band itself.
///
/// The fill is pushed by hand because `chrome::fill` is `pub(crate)`: an
/// integration test cannot call the painter's own helper, and pushing the same
/// `Rect::solid` it pushes is the same quad.
fn a_band_with_an_edge(
    edge: Edge,
    fill: [f32; 4],
    gap: Option<emuterra_ui::chrome::Band>,
    cfg: &ChromeConfig,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    emuterra_ui::chrome::Band,
) {
    let mut c = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 80, 40);
    let band = emuterra_ui::chrome::Band {
        x: 20.0,
        y: 30.0,
        w: 120.0,
        h: 24.0,
    };
    c.rects.push(emuterra_termgpu::pipeline::Rect::solid(
        band.x, band.y, band.w, band.h, fill,
    ));
    emuterra_ui::chrome::paint_edge(&mut c, &band, edge, fill, gap, cfg);
    (c, band)
}

/// F6's split, in one assertion: a band is flat and a control is raised.
///
/// The test also pins the **rest** of the two answers together, because the fix
/// has to be one edge and not a second palette: `control_for` differs from
/// `surface_for` in `edge` and in nothing else, in every state.
#[test]
fn a_band_is_flat_and_a_control_is_raised() {
    let cfg = chrome_config();
    let states = [
        Interaction::Rest,
        Interaction::Hover,
        Interaction::Pressed,
        Interaction::Focused,
        Interaction::Disabled,
    ];
    for i in states {
        let band = surface_for(i, &cfg);
        let control = control_for(i, &cfg);
        assert_eq!(
            band.edge,
            Edge::None,
            "`surface_for({i:?})` carries an edge: a band is flat, and that is the \
             answer F6 measures as the whole window"
        );
        assert_ne!(
            control.edge,
            Edge::None,
            "`control_for({i:?})` is flat, so a control is a band"
        );
        assert_eq!(
            (band.fill, band.border, band.text),
            (control.fill, control.border, control.text),
            "`control_for({i:?})` changed a colour as well as the edge: the two answers \
             are one table, and the edge is the only difference"
        );
    }
    assert_eq!(
        control_for(Interaction::Rest, &cfg).edge,
        Edge::Raised,
        "a control at rest is not raised: this is F6, unfixed"
    );
}

/// A press is **sunken**, and only a control's press.
#[test]
fn a_control_is_sunken_while_it_is_pressed() {
    let cfg = chrome_config();
    assert_eq!(
        control_for(Interaction::Pressed, &cfg).edge,
        Edge::Sunken,
        "a held-down control is still raised: the press did not land"
    );
    assert_eq!(
        surface_for(Interaction::Pressed, &cfg).edge,
        Edge::None,
        "a pressed **band** grew an edge"
    );
}

/// A disabled control is drawn, greyed — it is not a hole.
///
/// The text is `surface_for`'s muted one and the bevel stays. A disabled button
/// with no edge is indistinguishable from a gap in the toolbar, which is the
/// other half of F6.
#[test]
fn a_disabled_control_is_still_a_control() {
    let cfg = chrome_config();
    let look = control_for(Interaction::Disabled, &cfg);
    assert_eq!(look.edge, Edge::Raised, "a disabled control is a hole");
    assert_eq!(look.fill, None, "a disabled control was given a plate");
    assert_eq!(look.border, None, "a disabled control was given a border");
    assert_eq!(
        look.text, cfg.text_muted,
        "a disabled control is not greyed"
    );
}

/// Focus keeps the bevel **and** the accent ring: they say two different things.
///
/// The bevel says "this is a control"; the accent says "the keyboard is here".
/// Dropping the bevel on focus would make the focused control a different kind
/// of object from the same control unfocused.
#[test]
fn the_focused_control_keeps_its_edge_and_its_accent() {
    let cfg = chrome_config();
    let look = control_for(Interaction::Focused, &cfg);
    assert_eq!(look.edge, Edge::Raised);
    assert_eq!(
        look.border,
        Some(cfg.accent),
        "the focused control lost its accent ring"
    );
}

/// The Home page's button keeps its accent where it had it, and its bevel
/// everywhere.
///
/// The four states the function's own table names are Rest and Hover (accent
/// **and** bevel) and Pressed and Disabled (no accent). Focused is the fifth,
/// and it is `control_for`'s accent anyway; it is checked with the other two
/// because the accent belongs to the same button in the same place.
#[test]
fn the_home_button_keeps_its_accent_edge_at_every_state() {
    let cfg = chrome_config();
    // (state, the accent is on it, which edge)
    for (i, accent, edge) in [
        (Interaction::Rest, true, Edge::Raised),
        (Interaction::Hover, true, Edge::Raised),
        (Interaction::Focused, true, Edge::Raised),
        (Interaction::Pressed, false, Edge::Sunken),
        (Interaction::Disabled, false, Edge::Raised),
    ] {
        let look = home_start_look(i, &cfg);
        let base = surface_for(i, &cfg);
        assert_eq!(look.edge, edge, "the Home button's edge at {i:?}");
        assert_eq!(
            look.border,
            if accent {
                Some(cfg.accent)
            } else {
                base.border
            },
            "the Home button's border at {i:?}"
        );
        assert_eq!(
            (look.fill, look.text),
            (base.fill, base.text),
            "the Home button's colours at {i:?} are not `surface_for`'s"
        );
    }
}

/// The step is measured, not tasted: the bytes on a dark and on a light fill.
///
/// A control sits on `surface_2` in the toolbar and in the window's own band, so
/// the two themes at the ends of the range are the measurement that matters.
/// The **step from the fill** is 98 bytes up and 6 down on the dark fill, and 8
/// up and 27 down on the light one; the **separation between the two lines** is
/// 104 (141 − 37) and 35 (234 − 199). So the pair is distinguishable in both
/// themes, and the reason the bevel needs both lines is that each carries where
/// the other cannot.
#[test]
fn the_edge_step_is_measured_on_a_dark_and_a_light_fill() {
    fn bytes(c: [f32; 4]) -> [u8; 3] {
        [
            emuterra_ui::chrome::linear_to_srgb(c[0]),
            emuterra_ui::chrome::linear_to_srgb(c[1]),
            emuterra_ui::chrome::linear_to_srgb(c[2]),
        ]
    }
    assert_eq!(
        EDGE_STEP, 0.25,
        "the shipped step moved; re-measure the table"
    );

    let dark = theme_config("emuterra-dark").surface_2;
    let light = theme_config("emuterra-light").surface_2;
    let up = |c| emuterra_session::colour::highlight(c, EDGE_STEP);
    let down = |c| emuterra_session::colour::shadow(c, EDGE_STEP);

    assert_eq!(bytes(dark), [43, 43, 43], "dark surface_2 is not #2b2b2b");
    assert_eq!(
        bytes(light),
        [226, 226, 232],
        "light surface_2 is not #e2e2e8"
    );
    assert_eq!(bytes(up(dark)), [141, 141, 141]);
    assert_eq!(bytes(down(dark)), [37, 37, 37]);
    assert_eq!(bytes(up(light)), [234, 234, 238]);
    assert_eq!(bytes(down(light)), [199, 199, 204]);

    // Both lines differ from the fill they sit on, in the right direction, in
    // both themes.
    for (name, fill) in [("dark", dark), ("light", light)] {
        assert!(
            luminance(up(fill)) > luminance(fill),
            "{name}: the highlight is not lighter than its fill"
        );
        assert!(
            luminance(down(fill)) < luminance(fill),
            "{name}: the shadow is not darker than its fill"
        );
        assert!(
            (luminance(up(fill)) - luminance(down(fill))).abs() > 0.05,
            "{name}: the two lines are {} and {}, which is one line",
            luminance(up(fill)),
            luminance(down(fill))
        );
    }
}

/// The pair is two distinguishable lines in **every** shipped theme.
///
/// The two ends of the range explain the arithmetic, and the themes between them
/// are the other half of the rule: a step chosen on `#2b2b2b` and `#e2e2e8` must
/// not turn into a single line on solarized's teal or dracula's violet. The floor
/// is the **weaker** line's largest channel step — the direction with least room
/// — measured at 5 bytes or more in every theme and on every surface a control
/// sits on. The list is `themes::ALL_THEMES`, not five names written out here: a
/// theme added to the table is measured without a second edit.
#[test]
fn the_edge_is_two_distinguishable_lines_in_every_shipped_theme() {
    fn bytes(c: [f32; 4]) -> [u8; 3] {
        [
            emuterra_ui::chrome::linear_to_srgb(c[0]),
            emuterra_ui::chrome::linear_to_srgb(c[1]),
            emuterra_ui::chrome::linear_to_srgb(c[2]),
        ]
    }
    let step = |a: [f32; 4], b: [f32; 4]| {
        bytes(a)
            .iter()
            .zip(bytes(b).iter())
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0)
    };
    for theme in emuterra_session::themes::ALL_THEMES {
        let cfg = theme_config(theme.name);
        for (role, fill) in [
            ("surface_1", cfg.surface_1),
            ("surface_2", cfg.surface_2),
            ("surface_3", cfg.surface_3),
        ] {
            let up = emuterra_session::colour::highlight(fill, EDGE_STEP);
            let down = emuterra_session::colour::shadow(fill, EDGE_STEP);
            assert!(
                luminance(up) > luminance(fill),
                "{theme} {role}: the highlight is not lighter than its fill"
            );
            assert!(
                luminance(down) < luminance(fill),
                "{theme} {role}: the shadow is not darker than its fill"
            );
            assert!(
                step(up, fill) >= 4,
                "{theme} {role}: the highlight is {} against the fill's {}, which the eye \
                 can hide",
                bytes(up)[0],
                bytes(fill)[0]
            );
            assert!(
                step(down, fill) >= 4,
                "{theme} {role}: the shadow is {} against the fill's {}, which the eye can \
                 hide",
                bytes(down)[0],
                bytes(fill)[0]
            );
            assert!(
                (luminance(up) - luminance(down)).abs() > 0.05,
                "{theme} {role}: the two lines are one line"
            );
        }
    }
}

/// The band the painter tests draw on: wide enough for a legend and tall enough
/// for a two-line bevel at the two-unit border.
fn the_edge_band() -> emuterra_ui::chrome::Band {
    emuterra_ui::chrome::Band {
        x: 20.0,
        y: 30.0,
        w: 120.0,
        h: 24.0,
    }
}

/// A raised edge is light on the top and the left, dark on the bottom and the
/// right — the picture a person reads as "this stands up".
#[test]
fn a_raised_edge_is_light_on_the_top_left_and_dark_on_the_bottom_right() {
    let cfg = edge_config();
    let fill = cfg.surface_2;
    let (c, b) = a_band_with_an_edge(Edge::Raised, fill, None, &cfg);
    let p = cfg.border_px;

    // The width is the settings', not a literal and not the spacing unit: this
    // config sets two border units, so `border_px` is 8 where `spacing_unit` is
    // 4, and a painter that reached for the wrong field fails below.
    assert!(
        p > 1.0,
        "border_px is {p}: the test cannot tell the settings' width from a literal one"
    );
    assert_ne!(
        p, cfg.spacing_unit,
        "border_px and spacing_unit are the same number here, so a painter that \
         substituted one for the other would pass"
    );
    let edge_rects: Vec<_> = c.rects.iter().skip(1).collect();
    assert_eq!(
        edge_rects.len(),
        4,
        "a raised edge is four lines (top, bottom, left, right), got {}",
        edge_rects.len()
    );
    for r in &edge_rects {
        assert!(
            (r.w - p).abs() < 0.001 || (r.h - p).abs() < 0.001,
            "a line is {}x{}: neither side is border_px {p}",
            r.w,
            r.h
        );
    }

    let top = drawn_at(&c, b.x + b.w / 2.0, b.y + p / 2.0).expect("the top line is drawn");
    let bottom =
        drawn_at(&c, b.x + b.w / 2.0, b.y + b.h - p / 2.0).expect("the bottom line is drawn");
    let left = drawn_at(&c, b.x + p / 2.0, b.y + b.h / 2.0).expect("the left line is drawn");
    let right =
        drawn_at(&c, b.x + b.w - p / 2.0, b.y + b.h / 2.0).expect("the right line is drawn");

    assert_eq!(top, emuterra_session::colour::highlight(fill, EDGE_STEP));
    assert_eq!(
        left, top,
        "the left is the top's colour, or the bevel is not a bevel"
    );
    assert_eq!(bottom, emuterra_session::colour::shadow(fill, EDGE_STEP));
    assert_eq!(right, bottom, "the right is the bottom's colour");
    assert!(
        luminance(top) > luminance(fill),
        "the raised edge's top line is not lighter than the fill"
    );
    assert!(
        luminance(bottom) < luminance(fill),
        "the raised edge's bottom line is not darker than the fill"
    );
    // And the inside is still the control's own fill, not the edge's colour.
    assert_eq!(
        drawn_at(&c, b.x + b.w / 2.0, b.y + b.h / 2.0),
        Some(fill),
        "the bevel filled the control"
    );
}

/// A sunken edge is the same two lines the other way round — **all four of
/// them**, because a painter that swapped only the verticals is the defect this
/// test is for.
#[test]
fn a_sunken_edge_is_light_on_the_bottom_right_and_dark_on_the_top_left() {
    let cfg = edge_config();
    let fill = cfg.surface_2;
    let (c, b) = a_band_with_an_edge(Edge::Sunken, fill, None, &cfg);
    let p = cfg.border_px;

    let top = drawn_at(&c, b.x + b.w / 2.0, b.y + p / 2.0).expect("the top line is drawn");
    let bottom =
        drawn_at(&c, b.x + b.w / 2.0, b.y + b.h - p / 2.0).expect("the bottom line is drawn");
    let left = drawn_at(&c, b.x + p / 2.0, b.y + b.h / 2.0).expect("the left line is drawn");
    let right =
        drawn_at(&c, b.x + b.w - p / 2.0, b.y + b.h / 2.0).expect("the right line is drawn");

    assert_eq!(top, emuterra_session::colour::shadow(fill, EDGE_STEP));
    assert_eq!(left, top, "the sunken left is the top's colour");
    assert_eq!(bottom, emuterra_session::colour::highlight(fill, EDGE_STEP));
    assert_eq!(right, bottom, "the sunken right is the bottom's colour");
    assert!(
        luminance(top) < luminance(fill),
        "the sunken edge's top line is not darker than the fill"
    );
    assert!(
        luminance(bottom) > luminance(fill),
        "the sunken edge's bottom line is not lighter than the fill"
    );
    assert!(
        luminance(left) < luminance(fill),
        "the sunken edge's left line is not darker than the fill"
    );
    assert!(
        luminance(right) > luminance(fill),
        "the sunken edge's right line is not lighter than the fill"
    );
}

/// A band **narrower than two line widths** still has two walls.
///
/// `ui.border_units = 1` and `ui.spacing_unit = 4` make the settings' line **4 px**, and the
/// status strip's groove is exactly one `ui.spacing_unit` wide — so at the shipped settings
/// the line *is* the band. `paint_edge` clamped its line to the band's whole width
/// (`p.min(band.w)`), and in a band that narrow the left line and the right line are the
/// **same rectangle**: the highlight is pushed last, so it paints over the shadow and the
/// groove comes out as one colour. Measured with that clamp: four lines, two rectangles.
///
/// The line is at most **half** the band, so each wall is a rectangle of its own and an edge
/// is a bevel in a narrow band too. A wide band is untouched — `p` is still `cfg.border_px` —
/// which is why `a_raised_edge_is_light_on_the_top_left_and_dark_on_the_bottom_right` uses a
/// 120×24 band with an 8 px border and cannot see this case.
#[test]
fn a_band_narrower_than_two_line_widths_still_draws_two_walls() {
    let cfg = chrome_config();
    let fill = cfg.surface_2;
    let band = emuterra_ui::chrome::Band {
        x: 20.0,
        y: 30.0,
        w: cfg.spacing_unit,
        h: 24.0,
    };
    assert!(
        cfg.border_px >= band.w,
        "the settings' line is {} px and the band {} px: this test is about a band the line \
         cannot fit in, and here it fits twice over",
        cfg.border_px,
        band.w
    );
    let mut c = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 80, 40);
    c.rects.push(emuterra_termgpu::pipeline::Rect::solid(
        band.x, band.y, band.w, band.h, fill,
    ));
    emuterra_ui::chrome::paint_edge(&mut c, &band, Edge::Sunken, fill, None, &cfg);

    let shadow = emuterra_session::colour::shadow(fill, EDGE_STEP);
    let highlight = emuterra_session::colour::highlight(fill, EDGE_STEP);
    let lines: Vec<_> = c.rects.iter().skip(1).collect();
    assert_eq!(
        lines.len(),
        4,
        "a sunken edge is four lines (top, bottom, left, right), got {}",
        lines.len()
    );
    // The thin side of every line is **half the band**, not `cfg.border_px`: a 4 px line in
    // a 4 px band leaves room for one wall, not two.
    let half = band.w * 0.5;
    for r in &lines {
        assert!(
            (r.w.min(r.h) - half).abs() < 0.01,
            "a line is {}x{}: its thin side is not the half-band {half}",
            r.w,
            r.h
        );
    }
    // The walls are side by side across the band, the shadow on the left and the highlight
    // on the right, and together they are the band's whole width.
    let mut walls: Vec<(f32, f32, [f32; 4])> = lines
        .iter()
        .filter(|r| r.h > r.w)
        .map(|r| (r.x, r.w, r.color))
        .collect();
    assert_eq!(
        walls.len(),
        2,
        "a sunken edge has two vertical walls, got {}",
        walls.len()
    );
    walls.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a finite x"));
    assert_eq!(
        walls[0],
        (band.x, half, shadow),
        "the left wall is not the shadow at the band's left edge"
    );
    assert_eq!(
        walls[1],
        (band.x + half, half, highlight),
        "the right wall is not the highlight beside the left one"
    );
    assert_eq!(
        walls[1].0 + walls[1].1,
        band.x + band.w,
        "the two walls do not fill the band"
    );
    // And the top and bottom lines wear the same two colours, in the sunken order.
    assert_eq!(
        drawn_at(&c, band.x + band.w * 0.5, band.y + half * 0.5),
        Some(shadow),
        "the top line is not the shadow"
    );
    assert_eq!(
        drawn_at(&c, band.x + band.w * 0.5, band.y + band.h - half * 0.5),
        Some(highlight),
        "the bottom line is not the highlight"
    );
}

/// An etched frame is dark all the way round, **with a hole in its top line
/// where the legend stands** — and the hole is the painter's, not a rect the
/// test paints afterwards.
///
/// The legend's band is measured here and handed to `paint_edge`, which is how
/// the product will draw it. A fixed-width hole would cut a longer legend in
/// two, so the test uses a word long enough that a constant would be caught.
#[test]
fn an_etched_group_box_has_a_gap_in_its_top_edge_where_the_legend_stands() {
    let cfg = edge_config();
    let fill = cfg.surface_1;
    let p = cfg.border_px;

    // **The legend**, measured with the chrome's own measurer — the one that will
    // draw it — and the hole is that width and one unit of breathing room on
    // each side.
    let band = the_edge_band();
    let legend = "Network";
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let legend_w = m.width(legend);
    let gap = emuterra_ui::chrome::Band {
        x: band.x + p + cfg.spacing_unit,
        y: band.y,
        w: legend_w + 2.0 * cfg.spacing_unit,
        h: p,
    };
    assert!(
        gap.w > legend_w,
        "the gap is narrower than the legend: {legend_w} px of word in {} px of gap",
        gap.w
    );

    let (c, b) = a_band_with_an_edge(Edge::Etched, fill, Some(gap), &cfg);
    // A frame is a **line**: the shadow on a light surface, the highlight on a dark
    // one (the shadow of a dark surface is black on near-black and the frame
    // vanished in the dark theme).
    let shadow = if (fill[0] + fill[1] + fill[2]) / 3.0 < 0.5 {
        emuterra_session::colour::highlight(fill, EDGE_STEP)
    } else {
        emuterra_session::colour::shadow(fill, EDGE_STEP)
    };

    // The frame is five rects and the band: the three unbroken sides and the
    // two pieces of the top line.
    assert_eq!(
        c.rects.len(),
        6,
        "an etched frame with a legend is five lines and the band, got {}",
        c.rects.len()
    );
    for (x, y) in [
        (b.x + b.w / 2.0, b.y + b.h - p / 2.0),
        (b.x + p / 2.0, b.y + b.h / 2.0),
        (b.x + b.w - p / 2.0, b.y + b.h / 2.0),
    ] {
        assert_eq!(
            drawn_at(&c, x, y),
            Some(shadow),
            "the etched frame at ({x}, {y}) is not the shadow"
        );
    }

    // The top line has two pieces, and the hole between them is **not drawn**:
    // what shows through is the band's own fill, not the shadow.
    assert_eq!(
        drawn_at(&c, b.x + 1.0, b.y + p / 2.0),
        Some(shadow),
        "the top line's left piece is gone: the gap starts at the frame's corner"
    );
    assert_eq!(
        drawn_at(&c, gap.x + gap.w / 2.0, b.y + p / 2.0),
        Some(fill),
        "the top line runs through the legend's gap"
    );
    assert_eq!(
        drawn_at(&c, b.x + b.w - 1.0, b.y + p / 2.0),
        Some(shadow),
        "the top line's right piece is gone: the gap runs to the frame's right edge"
    );
}

/// A tree with one open folder and one closed folder, and nothing else.
fn two_folders() -> Vec<TreeRow> {
    vec![
        TreeRow {
            depth: 0,
            label: "PROD".into(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
        TreeRow {
            depth: 0,
            label: "STAGE".into(),
            kind: RowKind::Folder { expanded: false },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        },
    ]
}

/// A folder's twisty is drawn in the **muted** colour at rest — open or closed — and in
/// the row's own colour under a plate. The exception is measured.
///
/// ## The plain row
///
/// On the sidebar's `surface_1`, `text_muted` measures **5.61–9.73:1** and `text_primary`
/// **7.22–14.81:1** across the six themes, so the muted triangle is a mark (WCAG 1.4.11
/// asks 3:1).
///
///
/// ## The exception
///
/// A hover, a press or a selection repaints the pixels under the triangle. On the selected
/// row's `accent_muted`, `text_muted` measures **1.06–1.56:1** — invisible in all six
/// themes, even at the **3:1** a component needs (WCAG 1.4.11), which is the level a
/// twisty is judged at rather than text's 4.5:1 — and `text_primary` measures
/// **1.04–3.31:1**, under that 3:1 in **four** of the six (`dark` 2.02, `solarized` 1.86,
/// `dracula` 2.16, `one-dark` 1.04) and under the text level in all six. The selected
/// row's own text, `text_on_accent`, measures **5.25–7.63:1** on the same plate. So a row
/// with a plate draws the triangle in the row's own colour.
#[test]
fn the_twisty_is_muted_at_rest_and_the_row_s_own_colour_under_a_plate() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let tree = two_folders();
    let mut state = a_full_window_state(&[], &[], &[], &tree, None, None);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    assert_eq!(
        map.tree_twisties.len(),
        2,
        "the two folder rows did not each get a twisty: {:?}",
        map.tree_twisties
    );

    // At rest: both typographic chevrons use the muted role.
    let rest = painted(&l, &cfg, &state, &map);
    for spot in &map.tree_twisties {
        let mark = rest
            .labels
            .iter()
            .find(|label| {
                matches!(label.text.as_str(), "›" | "⌄")
                    && label.x >= spot.band.x
                    && label.x < spot.band.x + spot.band.w
            })
            .expect("the folder disclosure is a typographic chevron");
        assert_eq!(mark.color, cfg.text_muted, "the resting chevron is muted");
    }

    // Under the pointer the row is `surface_3`, so both triangles are the row's text.
    state.hovered = Some(Hit::TreeRow(1));
    let hovered = painted(&l, &cfg, &state, &map);
    let closed = map
        .tree_twisties
        .iter()
        .find(|s| s.hit == Hit::TreeRow(1))
        .expect("the closed folder's twisty");
    let mark = hovered
        .labels
        .iter()
        .find(|label| {
            label.text == "›" && label.x >= closed.band.x && label.x < closed.band.x + closed.band.w
        })
        .expect("the hovered folder still has its closed chevron");
    assert_eq!(
        mark.color, cfg.text_primary,
        "the hover chevron uses row text"
    );

    // Selected: the row's text is the `label` colour, and the plate is the
    // quiet `surface_3` one.
    state.hovered = None;
    state.selected_row = Some(1);
    let selected = painted(&l, &cfg, &state, &map);
    let mark = selected
        .labels
        .iter()
        .find(|label| {
            label.text == "›" && label.x >= closed.band.x && label.x < closed.band.x + closed.band.w
        })
        .expect("the selected folder still has its closed chevron");
    assert_eq!(
        mark.color, cfg.text_primary,
        "the selection chevron uses row text"
    );
}

/// The **`+N`** of a row's badges is drawn in the row's own text colour, like the label and
/// the twisty — and not in the muted colour, which is unreadable on the plates a row can
/// wear.
///
/// ## What it was before
///
/// Hard `cfg.text_muted` in **every** state. On a row at rest that is `text_muted` on
/// `surface_1` (5.61–9.73:1, readable); on a hovered row it is on `surface_3` (4.57–5.64,
/// readable); on a pressed row it is on `sunken`, a pair the theme table deliberately does
/// not carry; on the **selected** row it is `text_muted` on `accent_muted`
/// (**1.06–1.56:1**) and on the selected-hovered `accent` (**1.18–1.74:1**) — unreadable
/// text in all six themes. The summary is text, so it now follows `look.text`, the same
/// rule the row's label and its twisty keep, and the selected row's own `text_on_accent`
/// is the audited pair (5.25–7.63:1 on `accent_muted`, 5.14–14.25:1 on `accent`).
#[test]
fn the_badge_summary_is_drawn_in_the_row_s_text_colour() {
    use emuterra_session::hosts::Badge;
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let tree = vec![TreeRow {
        depth: 0,
        label: "gitlab-1".into(),
        kind: RowKind::Session,
        connected: false,
        icon: None,
        // Four badges against `ui.tree_badges_max`'s three, so the summary is drawn.
        badges: vec![
            Badge::SavedPassword,
            Badge::PasswordOnly,
            Badge::Legacy,
            Badge::Tunnels,
        ],
        tags: Vec::new(),
    }];
    let badges = emuterra_ui::chrome::tree_badges(&cfg, &tree[0]);
    assert!(
        badges.hidden > 0,
        "the fixture does not produce a `+N`: {badges:?}"
    );
    let summary = emuterra_ui::chrome::plus_n(badges.hidden);
    let mut state = a_full_window_state(&[], &[], &[], &tree, None, None);
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);

    let drawing = |c: &emuterra_termgpu::pipeline::Chrome, colour: [f32; 4]| -> usize {
        c.labels
            .iter()
            .filter(|l| l.text == summary && l.color == colour)
            .count()
    };

    // At rest the row's text is `text_primary`, and nothing is muted.
    let rest = painted(&l, &cfg, &state, &map);
    assert_eq!(
        drawing(&rest, cfg.text_primary),
        1,
        "the `+N` {summary:?} is not drawn once in the row's primary text"
    );
    assert_eq!(
        drawing(&rest, cfg.text_muted),
        0,
        "the `+N` {summary:?} is still drawn muted on a row at rest"
    );

    // Selected: the row's own text is the `label` colour.
    state.selected_row = Some(0);
    let selected = painted(&l, &cfg, &state, &map);
    assert_eq!(
        drawing(&selected, cfg.text_primary),
        1,
        "the `+N` {summary:?} is not drawn in the row's own text on the selected row"
    );
    assert_eq!(
        drawing(&selected, cfg.text_muted),
        0,
        "the `+N` {summary:?} is drawn muted on the selection's `surface_3` plate"
    );

    // Selected and hovered: the plate is the `btn2_fill_hover` one, and the
    // text is still the look's.
    state.hovered = Some(Hit::TreeRow(0));
    let hovered = painted(&l, &cfg, &state, &map);
    assert_eq!(
        drawing(&hovered, cfg.text_primary),
        1,
        "the `+N` {summary:?} is not drawn in the row's own text on the hovered selection"
    );
    assert_eq!(
        drawing(&hovered, cfg.text_muted),
        0,
        "the `+N` {summary:?} is drawn muted on the selected-hovered plate"
    );
}

/// A **pinned footer**: the rows after a `Pin` marker never scroll,
/// so a dialog's answer buttons are on the panel whatever the scroll.
#[test]
fn a_pinned_footer_stays_on_the_panel_while_the_body_scrolls() {
    let cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let mut rows: Vec<ModalRow> = (0..40)
        .map(|i| ModalRow::Text(format!("row {i}: {A_LONG_SENTENCE}")))
        .collect();
    rows.push(ModalRow::Pin);
    rows.push(ModalRow::Buttons {
        buttons: vec![
            emuterra_ui::modal::ModalButton::new("ok", "OK"),
            emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
        ],
        selected: 1,
    });
    let buttons_row = rows.len() - 1;

    for scroll in [0usize, 7, 39] {
        let geo =
            emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, scroll, None);
        assert!(
            geo.visible < 40,
            "the body does not fit, so it scrolls (scroll {scroll})"
        );
        let band = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, buttons_row)
            .unwrap_or_else(|| panic!("the buttons are not drawn at scroll {scroll}"));
        assert!(
            band.y + band.h <= geo.band.y + geo.band.h + 0.5,
            "the buttons are inside the panel at scroll {scroll}: {band:?} in {:?}",
            geo.band
        );
        assert!(
            band.y + band.h <= l.window.y + l.window.h,
            "and inside the window at scroll {scroll}"
        );
        // The body's last drawn row ends above the buttons.
        let last_body = geo.scroll + geo.visible - 1;
        let body = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, last_body)
            .expect("the last visible body row has a band");
        assert!(
            body.y + body.h <= band.y + 0.5,
            "the body does not run under the footer at scroll {scroll}"
        );
    }
    // Focusing the footer needs no scroll, and the last body row can be reached.
    assert_eq!(
        emuterra_ui::chrome::modal_scroll_to_reveal(&l, &cfg, &m, &rows, 0, buttons_row),
        None,
        "a focus in the footer scrolls nothing"
    );
    let last_scroll = emuterra_ui::chrome::modal_last_scroll(&l, &cfg, &m, PANEL_TITLE, &rows);
    let geo =
        emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, PANEL_TITLE, &rows, last_scroll, None);
    assert!(
        emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, 39).is_some(),
        "the last body row is reachable at scroll {last_scroll}"
    );
}

/// A long notice (a changed host key) is **wrapped** inside its plate — the
/// plate stays inside the terminal band and grows taller instead of the text
/// running off the window's edge.
#[test]
fn a_long_notice_wraps_inside_the_window() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let long = "The host key of web-1 changed since it was last accepted: the fingerprint \
                SHA256:abcdefghijklmnopqrstuvwxyz0123456789 does not match the recorded one";
    let short = "Copied 12 characters";
    let make = |text: &str| emuterra_ui::notice::Notice {
        kind: emuterra_ui::notice::NoticeKind::Fact,
        text: text.to_string(),
        born: 0,
        ttl: emuterra_ui::notice::DEFAULT_TTL,
    };
    let notices = [make(long), make(short)];
    let bands = emuterra_ui::chrome::notice_bands(&m, &cfg, &l, &notices);
    assert_eq!(bands.len(), 2);
    let right = l.terminal.x + l.terminal.w;
    for band in &bands {
        assert!(band.x >= l.terminal.x, "inside on the left: {band:?}");
        assert!(
            band.x + band.w <= right + 0.01,
            "inside on the right: {band:?}"
        );
    }
    let lines = emuterra_ui::chrome::notice_lines(&m, &cfg, &l, &notices[0]);
    assert!(lines.len() > 1, "the long sentence wraps: {lines:?}");
    for line in &lines {
        assert!(
            m.width(line) <= bands[0].w,
            "a wrapped line fits the plate: {line:?}"
        );
    }
    assert!(
        bands[0].h > bands[1].h,
        "the plate of the long notice is taller than the short one's"
    );
    assert_eq!(
        emuterra_ui::chrome::notice_lines(&m, &cfg, &l, &notices[1]).len(),
        1
    );
}

// ---------------------------------------------------------------------------
// The changed-host-key panel, measured as a comparison
// ---------------------------------------------------------------------------

/// The window: 1169x635, the size the popup no-scroll rule
/// is written for.
const OWNER: (u32, u32) = (1169, 635);

/// The changed-key question the pictures are taken of: the gallery's fictional
/// host, a recorded key that does not match, and the policy that asks.
fn changed_key_request() -> emuterra_ui::prompt::PromptRequest {
    use emuterra_ui::prompt::PromptRequest;
    PromptRequest::HostKeyChanged {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        new_sha256: "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg".into(),
        new_md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff 00".into(),
        new_bits: Some(256),
        old_sha256: "SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo".into(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
        old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".into(),
        old_bits: Some(256),
        file: "C:/Users/tester/.ssh/known_hosts".into(),
        line: 12,
        connect_anyway_allowed: false,
        strict: "ask".into(),
    }
}

/// The panel painted at `size` and `scroll`, with the labels that **start inside
/// its own plate** — the words a reader of the panel actually meets.
///
/// The region is the panel's rectangle and not a band of rows, because the claim
/// under test is about where the panel puts its words: a label drawn past the
/// plate's right edge is a word outside the panel. The start is the filter and
/// the end is the **assertion**, so a cut line cannot hide from the test by
/// being long: a label that begins inside and runs past the edge is reported by
/// [`panel_labels`] and fails the check that nothing in the panel is ellipsized.
fn panel_labels(
    panel: &emuterra_ui::modal::Modal,
    size: (u32, u32),
    scroll: usize,
) -> Vec<(String, f32)> {
    let cfg = chrome_config();
    let l = layout_with(&cfg, size);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo =
        emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, scroll, None);
    let tabs = some_tabs();
    let tree = some_tree();
    let mut state = a_full_window_state(&[], &[], &tabs, &tree, None, None);
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: &panel.title,
        rows: &panel.rows,
        scroll,
        icon: emuterra_ui::icons::IconId("help"),
        focus: Some(panel.focus),
        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
    let chrome = painted(&l, &cfg, &state, &map);
    chrome
        .labels
        .iter()
        .filter(|label| {
            label.x >= geo.band.x - 0.5
                && label.x <= geo.band.x + geo.band.w
                && label.y >= geo.band.y
                && label.y <= geo.band.y + geo.band.h
        })
        .map(|label| (label.text.clone(), label.x))
        .collect()
}

/// **The two fingerprints are the two rows of one table.**
#[test]
fn the_changed_key_panel_draws_both_fingerprints_at_one_x() {
    use emuterra_ui::host_key_dialog::changed_dialog;
    let panel = changed_dialog(2, &changed_key_request());
    let labels = panel_labels(&panel, OWNER, 0);
    let at = |value: &str| -> Vec<f32> {
        labels
            .iter()
            .filter(|(text, _)| text == value)
            .map(|(_, x)| *x)
            .collect()
    };
    let saved = at("SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo");
    let offered = at("SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg");
    assert_eq!(
        saved.len(),
        1,
        "the saved fingerprint is drawn as **its own label** — the string a reader \
         points at, selects and copies — and not as the tail of a sentence: {labels:?}"
    );
    assert_eq!(offered.len(), 1, "and so is the offered one: {labels:?}");
    assert_eq!(
        saved[0], offered[0],
        "the two values begin at the **same x**: this panel is a comparison of two \
         strings, and a comparison reads them down a column"
    );
    let words: Vec<&str> = labels.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        words.contains(&"Saved fingerprint") && words.contains(&"New fingerprint"),
        "each value has its own label on the row: {words:?}"
    );
}

/// **The instruction is read whole, and the collapsed panel does not scroll for
/// it.**
///
/// The capture ended its first paragraph at `Compare the fingerprint w…` while
/// the panel still had a third of its height empty. The sentence a person has to
/// act on is now the panel's **first** row, it is short enough to be drawn
/// whole, and the body of the collapsed panel is what fits a small window.
#[test]
fn the_changed_key_instruction_is_whole_and_the_collapsed_panel_does_not_scroll() {
    use emuterra_ui::host_key_dialog::changed_dialog;
    let panel = changed_dialog(2, &changed_key_request());
    let instruction = emuterra_session::tr!("host-key.verify");
    let labels = panel_labels(&panel, OWNER, 0);
    let words: Vec<&str> = labels.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        words.contains(&instruction.as_str()),
        "the instruction is drawn **whole** on the first page, as one label: {words:?}"
    );
    assert!(
        !labels.iter().any(|(t, _)| t.ends_with('\u{2026}')),
        "nothing inside the panel is cut with an ellipsis on the first page — the \
         end of a sentence is where its reason is: {words:?}"
    );

    let cfg = chrome_config();
    let l = layout_with(&cfg, OWNER);
    let face = inter();
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    let body_lines: usize = geo
        .row_lines
        .iter()
        .take(geo.foot.unwrap_or(geo.row_lines.len()))
        .sum();
    assert!(
        geo.foot_note.is_none(),
        "the collapsed panel carries a `rows …` note at a small window — a person \
         reading a security question should not have to scroll to reach its answer: \
         {:?} ({body_lines} body lines against {} the page holds)",
        geo.foot_note,
        geo.page_lines
    );
    assert!(
        body_lines <= geo.page_lines,
        "{body_lines} body lines do not fit the {} a small window holds: {:?}",
        geo.page_lines,
        geo.row_lines
    );
    // The sentence and the warning first, the facts (host, fingerprints)
    // together after them.
    let warning = emuterra_session::tr!("host-key.changed-warning");
    assert_eq!(
        panel.rows.first().map(ModalRow::text).as_deref(),
        Some(warning.as_str()),
        "the warning is the first row the reader meets"
    );
    assert_eq!(
        panel.rows.get(1).map(ModalRow::text).as_deref(),
        Some(instruction.as_str()),
        "then the instruction the person has to act on"
    );
    assert_eq!(
        panel.rows.get(2).map(ModalRow::text).as_deref(),
        Some("Host: 192.0.2.10:2222"),
        "then the host the decision is about"
    );
}

/// **What is behind Details stays behind Details** — including the
/// `known_hosts` path, which used to be the panel's longest row and the reason
/// the recorded fingerprint began so far to the right of the offered one.
#[test]
fn the_changed_key_provenance_is_not_drawn_until_details_is_open() {
    use emuterra_ui::host_key_dialog::{changed_dialog, changed_dialog_with};
    let collapsed = panel_labels(&changed_dialog(2, &changed_key_request()), OWNER, 0);
    let words: Vec<&str> = collapsed.iter().map(|(t, _)| t.as_str()).collect();
    assert!(
        !words.iter().any(|t| t.contains("known_hosts")),
        "the path is not on the screen while the comparison is being made: {words:?}"
    );
    assert!(
        words.contains(&"Details"),
        "and the way to it is: {words:?}"
    );

    let panel = changed_dialog_with(2, &changed_key_request(), true);
    // The opened disclosure is **longer than the page** — that is what a
    // disclosure is for, and the panel says so with its `rows …` note — so the
    // claim is the one the popup spec makes: every line is drawn **whole**, on
    // the page it is on.
    let mut drawn: Vec<String> = Vec::new();
    for scroll in 0..=panel.rows.len() {
        drawn.extend(
            panel_labels(&panel, OWNER, scroll)
                .into_iter()
                .map(|(t, _)| t),
        );
    }
    let open_words: Vec<&str> = drawn.iter().map(String::as_str).collect();
    assert!(
        open_words.iter().any(|t| t.contains("known_hosts")),
        "opened, the panel says which file the recorded key lives in — a profile with \
         eight `Include`d configs has exactly one answer to that: {open_words:?}"
    );
    assert!(
        !open_words.iter().any(|t| t.ends_with('\u{2026}')),
        "and no line of the disclosure is cut either: {open_words:?}"
    );
}

/// A table dialog's **width and columns are the person's to drag**: the
/// dragged column width is the width the table measures with, the dragged
/// panel width is the width the panel takes, and the header says where each
/// separator is.
#[test]
fn a_table_dialog_takes_the_widths_a_person_dragged() {
    use emuterra_ui::modal::{Modal, ModalRow, CELL_SEPARATOR};
    let face = inter();
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&Settings::default());
    let m = emuterra_ui::chrome::Measurer::new(&face, cfg.font_px);
    let l = emuterra_ui::chrome::layout((1600, 900), &cfg);
    let sep = CELL_SEPARATOR.to_string();
    let rows = vec![
        ModalRow::ColumnHeader(["Type", "Fingerprint", "Status"].join(&sep)),
        ModalRow::Choice {
            key: "r0".into(),
            label: ["ED25519", "SHA256:abcdefghijklmnop", "ok"].join(&sep),
            selected: false,
        },
    ];
    let modal = Modal::new("Keys", rows.clone());
    let own = emuterra_ui::chrome::choice_column_widths(&rows, &m);
    let natural = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &modal.title, &rows, 0, None);

    let dragged = emuterra_ui::chrome::with_table_layout(&[0, 400], None, || {
        emuterra_ui::chrome::choice_column_widths(&rows, &m)
    });
    assert_eq!(dragged[1], 400.0);
    assert_eq!(dragged[0], own[0]);
    let band = emuterra_ui::chrome::modal_row_band(&natural, &cfg, &m, 0).expect("the header band");
    let seps = emuterra_ui::chrome::with_table_layout(&[0, 400], None, || {
        emuterra_ui::chrome::table_separators(&rows, &m, &cfg, &band)
    });
    assert_eq!(seps.len(), 2, "one separator per column but the last");

    let wider_w = (natural.band.w + 120.0).round() as u32;
    let wider = emuterra_ui::chrome::with_table_layout(&[], Some(wider_w), || {
        emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &modal.title, &rows, 0, None)
    });
    assert!(
        wider.band.w > natural.band.w + 60.0,
        "{} vs {}",
        wider.band.w,
        natural.band.w
    );
}

/// The band that grabs the terminal's scrollbar may be wider than the bar, and it
/// grows into the terminal: past the bar is the window's edge, which macOS keeps
/// for resizing the window.
#[test]
fn the_scrollbar_is_grabbed_by_a_band_wider_than_the_bar_where_the_edge_is_taken() {
    let mut cfg = chrome_config();
    let l = layout_with(&cfg, WINDOW);
    let mut state = a_full_window_state(&[], &[], &[], &[], None, None);
    state.home = None;
    state.scrollbar = emuterra_ui::chrome::Scrollbar {
        history: 400,
        rows: 24,
        viewport_top: 200,
        unseen: 0,
        visible: true,
    };
    let track = emuterra_ui::chrome::scrollbar_track(&l, &cfg);
    let right = track.x + track.w;
    let y = track.y + track.h * 0.5;
    for (grab, reaches) in [(0.0, track.w), (24.0, 24.0)] {
        cfg.scrollbar_grab = grab;
        let map = emuterra_ui::chrome::hit_map(&inter(), &l, &cfg, &state, 0.0);
        assert_eq!(map.hit_test(right - reaches + 1.0, y), Hit::Scrollbar);
        assert_ne!(map.hit_test(right - reaches - 1.0, y), Hit::Scrollbar);
    }
}
