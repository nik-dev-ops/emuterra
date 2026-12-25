//! The **terminal preview** on the Settings page's *Text* box.
//!
//! ## What is proved here
//!
//! 1. the *Terminal* page's *Text* box carries a **preview** — a picture of the
//!    terminal it is configuring — and no other box and no other page carries
//!    one;
//! 2. the preview is the **pending** image: a font size the page is holding
//!    makes the preview that size, and `Cancel` (which drops the pending value)
//!    gives the saved one back;
//! 3. the preview's own numbers are the **terminal's** numbers — the glyph size
//!    is the font size times the terminal's `px_per_pt`, and the line height is
//!    the terminal's `terminal.line_height` — so the picture is the window's
//!    own arithmetic and not a second copy of it.
//!
//! It is a module of the `settings_page` target and not a target of its own,
//! in the shape the other page modules use; `ci/test-inventory.py --check-layout`
//! keeps it that way.

use emuterra_session::sections::SECTIONS;
use emuterra_session::Settings;
use emuterra_ui::chrome::{Band, ChromeConfig, Measurer};
use emuterra_ui::settings_page::{page_layout, PageGroup, SettingsPage};

/// The page's own band in the test.
const PAGE: Band = Band {
    x: 0.0,
    y: 0.0,
    w: 1200.0,
    h: 800.0,
};

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn category_index(category: &str) -> usize {
    SECTIONS
        .iter()
        .position(|name| *name == category)
        .unwrap_or_else(|| panic!("`{category}` is one of the categories"))
}

/// A page, its model groups and its layout, measured once.
struct Fixture {
    band: Band,
    font: fontdue::Font,
    cfg: ChromeConfig,
    page: SettingsPage,
    groups: Vec<PageGroup>,
    layout: emuterra_ui::settings_page::PageLayout,
}

impl Fixture {
    fn new(category: &str) -> Self {
        let font = a_font();
        let cfg = ChromeConfig::from_settings(&Settings::default());
        let mut page = SettingsPage::new();
        page.category = category_index(category);
        let groups = page.rows(category, &Settings::default());
        let layout = {
            let m = Measurer::new(&font, cfg.font_px);
            page_layout(&PAGE, &m, &cfg, &Settings::default(), &page, &groups)
        };
        Self {
            band: PAGE,
            font,
            cfg,
            page,
            groups,
            layout,
        }
    }

    /// Changes the page's state and measures it again.
    fn with_page(mut self, change: impl FnOnce(&mut SettingsPage)) -> Self {
        change(&mut self.page);
        let layout = {
            let m = Measurer::new(&self.font, self.cfg.font_px);
            page_layout(
                &self.band,
                &m,
                &self.cfg,
                &Settings::default(),
                &self.page,
                &self.groups,
            )
        };
        self.layout = layout;
        self
    }
}

/// The one preview of a measured page, or `None`.
fn the_preview(
    layout: &emuterra_ui::settings_page::PageLayout,
) -> Option<&emuterra_ui::settings_page::PreviewLayout> {
    layout
        .groups
        .iter()
        .find_map(|group| group.preview.as_ref())
}

/// The *Terminal* page's *Text* box carries a **preview** of the terminal.
///
/// The preview is the picture, and it stands in the same box, so the controls
/// and what they make are one reading.
#[test]
fn the_terminal_text_box_carries_a_preview() {
    let f = Fixture::new("Terminal");
    let preview = the_preview(&f.layout).expect("the Terminal page carries a preview");
    assert!(!preview.well.is_empty(), "the preview's well is measured");
    assert!(!preview.caption.is_empty(), "the preview names itself");
    // The preview stands **above** the box's rows: the box's rows are long and
    // a picture under the last of them is below the fold of a window that
    // shows the box's title — a preview nobody sees is not a preview.
    let group = f
        .layout
        .groups
        .iter()
        .find(|group| group.preview.is_some())
        .expect("the group that carries the preview");
    let first_row = group.rows.first().expect("the box has rows");
    assert!(
        preview.well.y + preview.well.h <= first_row.upper.y + 0.01,
        "the preview stands above the box's rows, not under them"
    );
    assert!(
        preview.well.y >= f.layout.property.y - 0.01,
        "the preview is inside the page"
    );
}

/// No other page and no other box carries a preview.
#[test]
fn only_the_terminal_text_box_carries_a_preview() {
    for category in SECTIONS {
        let f = Fixture::new(category);
        let carrying: Vec<usize> = f
            .layout
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.preview.is_some())
            .map(|(index, _)| index)
            .collect();
        if *category == "Terminal" {
            assert_eq!(
                carrying.len(),
                1,
                "the Terminal page carries exactly one preview"
            );
        } else {
            assert!(
                carrying.is_empty(),
                "the `{category}` page carries a preview it has no business carrying"
            );
        }
    }
}

/// The preview follows the **pending** font size, and `Cancel` gives the saved
/// one back.
///
/// The preview is the answer to "what will this look like **now**", so it is
/// the pending image; and `Cancel` drops the pending values, so the preview is
/// the saved ones again — the same rule the page's own rows follow.
#[test]
fn the_preview_follows_the_pending_size_and_cancel_gives_the_saved_one_back() {
    let saved = Fixture::new("Terminal");
    let saved_preview = the_preview(&saved.layout).expect("the preview");
    let saved_height = saved_preview.well.h;
    let saved_px = saved_preview.preview.glyph_px;

    // A bigger font size is **pending**: the preview is the bigger picture.
    let pending = Fixture::new("Terminal").with_page(|page| {
        page.pending
            .insert("terminal.font_size".to_string(), "24".to_string());
    });
    let pending_preview = the_preview(&pending.layout).expect("the preview");
    assert!(
        pending_preview.preview.glyph_px > saved_px,
        "the pending font size did not reach the preview: {} px against {} px",
        pending_preview.preview.glyph_px,
        saved_px
    );
    assert!(
        pending_preview.well.h > saved_height,
        "the preview's well did not grow with the pending size"
    );

    // `Cancel`: the pending value is dropped and the preview is the saved one.
    let cancelled = Fixture::new("Terminal").with_page(|page| {
        page.pending
            .insert("terminal.font_size".to_string(), "24".to_string());
        page.pending.clear();
    });
    let cancelled_preview = the_preview(&cancelled.layout).expect("the preview");
    assert_eq!(
        cancelled_preview.preview.glyph_px, saved_px,
        "Cancel did not give the saved size back to the preview"
    );
    assert_eq!(
        cancelled_preview.well.h, saved_height,
        "Cancel did not give the saved preview back"
    );
}

/// The preview's own numbers are the **terminal's** numbers.
///
/// The glyph size is the font size in points times the terminal's own
/// `px_per_pt`, and the line height is the terminal's own `terminal.line_height`
/// — so the picture is the window's arithmetic read once more, and not a second
/// copy of it that could drift.
#[test]
fn the_preview_reads_the_terminals_own_numbers() {
    let f = Fixture::new("Terminal");
    let preview = the_preview(&f.layout).expect("the preview");
    let settings = Settings::default();
    let font_pt = settings.num_or_default("terminal.font_size");
    let px_per_pt = settings.num_or_default("terminal.px_per_pt");
    let line_height = settings.num_or_default("terminal.line_height");
    assert_eq!(preview.preview.font_pt, font_pt);
    assert_eq!(preview.preview.glyph_px, font_pt * px_per_pt);
    assert_eq!(
        preview.preview.line_px,
        (font_pt * px_per_pt * line_height).round()
    );
}
