//! The **narrow sheet**: the rows never reach the foot's buttons.
//!
//! ## What this file proves
//!
//! The critique saw the Serbian **Host details** sheet at 800×600 with the
//! *rows 1–6 of 61* note running **into** the *Cancel* button: the note
//! stood on the foot's first line and the foot's buttons stood on the
//! **same** line, so the two words were drawn over each other.
//!
//! The rule the sheet keeps:
//!
//! * the foot's **buttons** are always on the page — the sheet's foot is
//!   **pinned**, and the rows above it **scroll**;
//! * the **note** (the `rows 1–6 of 61` line) never stands where a button
//!   stands: it takes a line of its own above the buttons when it needs one.
//!
//! ## Why the Serbian
//!
//! The note is **longer** in Serbian (*redova 1–6 od 61*) than in English
//! (*rows 1–6 of 61*), and the note is what decides whether the foot grows a
//! line for it. So the case that breaks is the Serbian one, and the test is
//! in the **language** group — the only binary that may swap the
//! process-wide catalogue.

use emuterra_session::i18n::Translator;
use emuterra_ui::chrome::{layout, ChromeConfig, Measurer};
use emuterra_ui::modal::{ModalButton, ModalRow};

/// The window sizes the sheet must survive: the smallest the product
/// supports, and the smallest size at which nothing has to scroll.
const SIZES: [(u32, u32); 2] = [(800, 600), (1169, 635)];

/// The sheet's rows — a **Keys**-shaped tab: the strip, many field rows, the
/// panel's own actions and the foot's three buttons.
fn the_sheet_rows(fields: usize) -> Vec<ModalRow> {
    let mut rows = vec![
        ModalRow::Heading("web-1".to_string()),
        ModalRow::Tabs {
            labels: vec![
                "Osnovno".to_string(),
                "Napredno".to_string(),
                "Terminal".to_string(),
                "Tastature".to_string(),
            ],
            selected: 3,
            legend: "Prečice tastature".to_string(),
            counts: vec![5, 7, 2, fields],
            pages: Vec::new(),
        },
    ];
    for index in 0..fields {
        rows.push(ModalRow::Input {
            key: format!("key-{index}"),
            label: format!("Prečica {index}"),
            field: emuterra_ui::field::Field::with_text("ctrl+q"),
        });
    }
    rows.push(ModalRow::Buttons {
        buttons: vec![ModalButton::new("close", "Zatvori")],
        selected: 0,
    });
    rows.push(ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("ok", emuterra_session::tr!("button-ok")).primary(),
            ModalButton::new("cancel", emuterra_session::tr!("button-cancel")),
            ModalButton::new("apply", emuterra_session::tr!("button-apply")),
        ],
        selected: 0,
    });
    rows
}

/// Whether two bands share any pixel.
fn overlaps(a: emuterra_ui::chrome::Band, b: emuterra_ui::chrome::Band) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The note and the buttons must not share a pixel, and the buttons must be
/// inside the panel.
#[test]
fn the_narrow_sheets_note_never_reaches_its_buttons() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    for size in SIZES {
        let rows = the_sheet_rows(40);
        let facts = emuterra_ui::chrome::sheet_facts(&rows).expect("the sheet's facts");
        let settings = emuterra_session::Settings::default();
        let cfg = ChromeConfig::from_settings(&settings);
        let font_bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
        let m = Measurer::new(&font, cfg.font_px);
        let l = layout(size, &cfg);
        let geo =
            emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, "Detalji hosta", &rows, 0, None);
        let sheet = emuterra_ui::chrome::sheet_layout(
            &l,
            &cfg,
            &m,
            "Detalji hosta",
            &rows,
            0,
            None,
            &facts.titles,
            &facts.legends,
            &facts.counts,
        );
        assert!(
            geo.foot_note.is_none(),
            "the sheet fits at {size:?} and still carries a note: {:?}",
            geo.foot_note
        );
        if geo.foot_note.is_none() {
            continue;
        }
        let note = geo.foot_note_band.expect("the note has a band");
        for (index, button) in sheet.foot_buttons.iter().enumerate() {
            let Some(button) = button else {
                continue;
            };
            assert!(
                !overlaps(note, *button),
                "the note {:?} and the button {index} ({:?}) share a pixel at {size:?}",
                geo.foot_note,
                button
            );
            assert!(
                button.x >= sheet.band.x
                    && button.x + button.w <= sheet.band.x + sheet.band.w + 0.01
                    && button.y >= sheet.band.y
                    && button.y + button.h <= sheet.band.y + sheet.band.h + 0.01,
                "the button {index} ({:?}) is outside the sheet's panel ({:?}) at {size:?}",
                button,
                sheet.band
            );
        }
        // The rows above the foot must not reach into it: the foot is
        // **pinned** and the rows **scroll**.
        for (index, row) in sheet.rows.iter().enumerate() {
            if row.h <= 0.0 || index + 1 == sheet.rows.len() {
                continue;
            }
            assert!(
                row.y + row.h <= sheet.foot.y + 0.01,
                "the row {index} ({:?}) reaches into the foot ({:?}) at {size:?}",
                row,
                sheet.foot
            );
        }
    }
}
