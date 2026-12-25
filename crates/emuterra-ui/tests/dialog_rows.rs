//! The rows — info bar, expander, nav list and step indicator — each has a
//! paint, hits and a model projection.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, Hit, HitMap, Measurer,
};
use emuterra_ui::modal::{Modal, ModalButton, ModalRow, PanelKind, Tone};

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn foot() -> ModalRow {
    ModalRow::Buttons {
        buttons: vec![ModalButton::new("ok", "OK").primary()],
        selected: 0,
    }
}

struct Painted {
    out: Chrome,
    hits: HitMap,
    client: Band,
    geo: chrome::PanelGeometry,
    cfg: ChromeConfig,
}

fn paint(modal: &Modal, kind: PanelKind) -> Painted {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = face();
    let m = Measurer::new(&font, cfg.font_px);
    let facts = DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind,
        title: &modal.title,
    };
    let (w, h) = chrome::dialog_content_size(&m, &cfg, &facts);
    let client = Band {
        x: 0.0,
        y: 0.0,
        w,
        h,
    };
    let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
    let mut icons = emuterra_ui::icons::no_icons();
    chrome::paint_dialog(
        &m,
        &mut out,
        &cfg,
        client,
        &facts,
        &DialogInteraction::default(),
        &mut icons,
    );
    let mut hits = HitMap::blank(0.0, client);
    chrome::hit_dialog(&m, &cfg, &facts, client, &mut hits);
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(chrome::PanelFrame::Window { client }, kind, || {
        chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
    });
    Painted {
        out,
        hits,
        client,
        geo,
        cfg,
    }
}

fn row_band(p: &Painted, index: usize, modal: &Modal) -> Band {
    let font = face();
    let m = Measurer::new(&font, p.cfg.font_px);
    let _ = modal;
    chrome::modal_row_band(&p.geo, &p.cfg, &m, index).expect("the row is on the page")
}

#[test]
fn an_info_bar_is_a_toned_strip_with_its_wrapped_sentence() {
    let modal = Modal::new(
        "Bar",
        vec![
            ModalRow::InfoBar {
                tone: Tone::Warning,
                text: "The host key changed since the last time you connected here, so check it with the administrator first.".into(),
            },
            foot(),
        ],
    );
    let p = paint(&modal, PanelKind::Info);
    let band = row_band(&p, 0, &modal);
    // the strip: a plate on the row's band with a border of the warning colour
    assert!(
        p.out
            .rects
            .iter()
            .any(|r| (r.x - band.x).abs() < 0.5 && (r.w - band.w).abs() < 0.5),
        "the plate is drawn on the row's band"
    );
    assert!(
        p.out.rects.iter().any(|r| r.border > 0.0
            && r.border_color == p.cfg.warning
            && (r.x - band.x).abs() < 0.5),
        "the plate has a border of the tone (no bar at the left)"
    );
    // the sentence is wrapped into lines that stay inside the band, and the row is
    // as tall as the lines plus the paddings
    let words: Vec<_> = p
        .out
        .labels
        .iter()
        .filter(|l| l.y >= band.y && l.y < band.y + band.h)
        .collect();
    assert!(words.len() > 1, "the long sentence wraps");
    assert!(words.iter().all(|l| l.x >= band.x && l.x < band.x + band.w));
    assert_eq!(modal.rows[0].text(), "The host key changed since the last time you connected here, so check it with the administrator first.");
}

#[test]
fn an_expander_is_a_header_that_grows_when_open() {
    let rows = vec![
        ModalRow::Text("inner one".into()),
        ModalRow::Text("inner two".into()),
    ];
    let closed = Modal::new(
        "Exp",
        vec![
            ModalRow::Expander {
                key: "adv".into(),
                title: "Advanced".into(),
                summary: "3 options".into(),
                open: false,
                rows: rows.clone(),
            },
            foot(),
        ],
    );
    // Opening brings the inner rows into the panel right after the header, so the
    // panel grows by their height.
    let mut open = closed.clone();
    assert!(open.toggle_expander(0));
    assert_eq!(open.rows.len(), closed.rows.len() + 2);
    let (pc, po) = (
        paint(&closed, PanelKind::Info),
        paint(&open, PanelKind::Info),
    );
    assert!(po.geo.band.h >= pc.geo.band.h);
    let (hc, ho) = (row_band(&pc, 0, &closed), row_band(&po, 0, &open));
    let inner = row_band(&po, 1, &open);
    assert!(
        inner.y >= ho.y + ho.h - 0.5,
        "the inner rows stand under the header"
    );
    assert!((hc.h - ho.h).abs() < 0.5);
    for text in ["Advanced", "3 options"] {
        assert!(
            pc.out.labels.iter().any(|l| l.text == text),
            "{text} is painted"
        );
    }
    assert!(
        !pc.out.labels.iter().any(|l| l.text == "inner one"),
        "closed hides its rows"
    );
    assert!(
        po.out.labels.iter().any(|l| l.text == "inner one"),
        "open shows its rows"
    );
    // the header is a target (the row), and the space key toggles it
    assert!(pc
        .hits
        .modal_buttons
        .iter()
        .any(|s| s.hit == Hit::ModalRow(0)));
    let mut toggled = closed.clone();
    toggled.focus = 0;
    toggled.key(emuterra_ui::field::FieldKey::Char(' '));
    assert!(matches!(
        toggled.rows[0],
        ModalRow::Expander { open: true, .. }
    ));
}

#[test]
fn a_nav_list_has_one_target_per_item_and_marks_the_selected_one() {
    let modal = Modal::new(
        "Nav",
        vec![
            ModalRow::Nav {
                items: vec!["General".into(), "Network".into(), "Keys".into()],
                selected: 1,
            },
            foot(),
        ],
    );
    let p = paint(&modal, PanelKind::Manager);
    let items: Vec<_> = p
        .hits
        .modal_buttons
        .iter()
        .filter_map(|s| match s.hit {
            Hit::ModalListItem { row: 0, index } => Some((index, s.band)),
            _ => None,
        })
        .collect();
    assert_eq!(items.len(), 3, "one target per item");
    for (index, band) in &items {
        assert!((band.h - 36.0).abs() < 0.5, "item {index} is 36 px tall");
    }
    for name in ["General", "Network", "Keys"] {
        assert!(
            p.out.labels.iter().any(|l| l.text == name),
            "{name} is painted"
        );
    }
    let selected = items.iter().find(|(i, _)| *i == 1).expect("item 1").1;
    assert!(
        p.out
            .rects
            .iter()
            .any(|r| r.color == p.cfg.accent && (r.y - selected.y).abs() < 4.0 && r.w <= 4.0),
        "the selected item has the accent bar"
    );
}

#[test]
fn a_step_indicator_fills_the_dots_up_to_the_current_step() {
    let modal = Modal::new(
        "Steps",
        vec![
            ModalRow::Steps {
                labels: vec!["Choose".into(), "Check".into(), "Done".into()],
                current: 1,
            },
            foot(),
        ],
    );
    let p = paint(&modal, PanelKind::Wizard);
    let band = row_band(&p, 0, &modal);
    let dots: Vec<_> = p
        .out
        .rects
        .iter()
        .filter(|r| {
            r.radius > 0.0 && (r.w - r.h).abs() < 0.5 && r.y >= band.y && r.y < band.y + band.h
        })
        .collect();
    assert_eq!(dots.len(), 3, "three dots");
    let filled = dots.iter().filter(|r| r.color == p.cfg.accent).count();
    assert_eq!(filled, 2, "the dots up to the current step are filled");
    for name in ["Choose", "Check", "Done"] {
        assert!(
            p.out.labels.iter().any(|l| l.text == name),
            "{name} is painted"
        );
    }
    assert!(p.client.w > 0.0);
}

#[test]
fn a_multiline_field_is_as_tall_as_its_rows_and_paints_its_lines() {
    let mut modal = Modal::new(
        "Note",
        vec![
            ModalRow::Input {
                key: "note".into(),
                label: "Note".into(),
                field: emuterra_ui::field::Field::with_text(
                    "first line\nsecond line\nthird line\nfourth",
                )
                .multiline(3),
            },
            foot(),
        ],
    );
    modal.focus = 0;
    let p = paint(&modal, PanelKind::SmallForm);
    let band = row_band(&p, 0, &modal);
    assert!(band.h >= 3.0 * 20.0, "three rows of 20 px: {}", band.h);
    // the caret is at the end: the view shows the last three lines
    let shown = |t: &str| p.out.labels.iter().any(|l| l.text == t);
    assert!(!shown("first line"), "scrolled out");
    for t in ["second line", "third line", "fourth"] {
        assert!(shown(t), "{t} is painted");
    }
}
