//! The left navigation rail, the interactive Nav and expander rows, and one
//! value column for every control kind in a window-framed editor.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, DialogFacts, DialogInteraction, Hit, HitMap, Measurer, PanelFrame,
};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalRow, PanelKind, SelectOption};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn input(key: &str, label: &str, text: &str) -> ModalRow {
    ModalRow::Input {
        key: key.into(),
        label: label.into(),
        field: Field::with_text(text),
    }
}

fn buttons(labels: &[&str]) -> ModalRow {
    ModalRow::Buttons {
        buttons: labels
            .iter()
            .map(|l| ModalButton::new(&l.to_lowercase(), *l))
            .collect(),
        selected: 0,
    }
}

/// The rows of the Edit session's Basic section, as `session.rs` builds them.
fn basic_rows() -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("web-1".into()),
        ModalRow::Nav {
            items: ["Basic", "Advanced", "Terminal", "Shortcuts", "Note"]
                .map(String::from)
                .to_vec(),
            selected: 0,
        },
        ModalRow::Group("Connection".into()),
        input("alias", "Alias", "web-1"),
        input("host", "Host", "192.0.2.11"),
        input("port", "Port", "2222"),
        input("user", "User", "deploy"),
        ModalRow::Group("Sign in".into()),
        ModalRow::select(
            "auth",
            "Sign-in method",
            vec![
                SelectOption::new("ask", "ask"),
                SelectOption::new("key", "key"),
            ],
            "ask",
        )
        .expect("a select"),
        ModalRow::Secret {
            key: "password".into(),
            label: "Password".into(),
            hidden: "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}".into(),
            revealed: None,
        },
        buttons(&["Show", "Copy", "Change", "Forget"]),
        ModalRow::Choice {
            key: "remember".into(),
            label: "Remember password".into(),
            selected: true,
        },
        input("identity", "Key file", "~/.ssh/id_ed25519"),
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("browse", "Browse...").trailing()],
            selected: 0,
        },
        buttons(&["Install key...", "Server keys..."]),
        ModalRow::Group("Organization".into()),
        ModalRow::Tags {
            key: "tags".into(),
            label: "Tags".into(),
            tags: Vec::new(),
            input: Field::default(),
        },
        buttons(&["Save as preset..."]),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("ok", "Save").primary(),
                ModalButton::new("cancel", "Cancel"),
                ModalButton::new("apply", "Apply"),
            ],
            selected: 0,
        },
    ]
}

struct Fixture {
    cfg: ChromeConfig,
    font: fontdue::Font,
}

impl Fixture {
    fn new() -> Self {
        Self {
            cfg: ChromeConfig::from_settings(&Settings::default()),
            font: font(),
        }
    }
    fn m(&self) -> Measurer<'_> {
        Measurer::new(&self.font, self.cfg.font_px)
    }
    fn geo(&self, modal: &Modal, client: Band, scroll: usize) -> chrome::PanelGeometry {
        let m = self.m();
        let l = chrome::dialog_layout(client);
        chrome::with_dialog_frame(PanelFrame::Window { client }, PanelKind::Editor, || {
            chrome::modal_geometry(&l, &self.cfg, &m, &modal.title, &modal.rows, scroll, None)
        })
    }
    fn hits(&self, modal: &Modal, client: Band) -> HitMap {
        let m = self.m();
        let mut hits = HitMap::blank(0.0, client);
        chrome::hit_dialog(&m, &self.cfg, &facts(modal), client, &mut hits);
        hits
    }
    fn paint(&self, modal: &Modal, client: Band) -> Chrome {
        let m = self.m();
        let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
        chrome::paint_dialog(
            &m,
            &mut out,
            &self.cfg,
            client,
            &facts(modal),
            &DialogInteraction::default(),
            &mut emuterra_ui::icons::no_icons(),
        );
        out
    }
}

fn facts(modal: &Modal) -> DialogFacts<'_> {
    DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind: PanelKind::Editor,
        title: &modal.title,
    }
}

fn client(w: f32, h: f32) -> Band {
    Band {
        x: 0.0,
        y: 0.0,
        w,
        h,
    }
}

fn edit_modal() -> Modal {
    Modal::new("Edit session", basic_rows())
}

#[test]
fn the_nav_stands_in_a_208_px_rail_on_the_left_and_the_other_rows_on_the_right() {
    let fx = Fixture::new();
    let modal = edit_modal();
    let c = client(760.0, 560.0);
    let geo = fx.geo(&modal, c, 0);
    let m = fx.m();
    let nav = chrome::modal_row_band(&geo, &fx.cfg, &m, 1).expect("the rail is drawn");
    assert!((nav.w - 208.0 * fx.cfg.scale).abs() < 0.6, "rail {nav:?}");
    assert!(
        (nav.h - 5.0 * 36.0 * fx.cfg.scale).abs() < 0.6,
        "rail {nav:?}"
    );
    let heading = chrome::modal_row_band(&geo, &fx.cfg, &m, 0).expect("heading");
    assert!(
        nav.y >= heading.y + heading.h - 0.5,
        "title stays above the rail"
    );
    // every row after the rail starts to the right of it
    let mut seen = 0;
    for i in 2..modal_rows(&modal) - 1 {
        if let Some(band) = chrome::modal_row_band(&geo, &fx.cfg, &m, i) {
            seen += 1;
            assert!(
                band.x >= nav.x + nav.w - 0.5,
                "row {i} {band:?} overlaps the rail {nav:?}"
            );
            assert!(
                band.x + band.w <= c.w + 0.5,
                "row {i} {band:?} leaves the window"
            );
        }
    }
    assert!(seen > 4, "the section's rows are on the page");
    // the foot keeps the whole width
    let foot = geo.foot_band.expect("a foot");
    assert!(foot.x < nav.x + nav.w);
}

fn modal_rows(modal: &Modal) -> usize {
    modal.rows.len()
}

#[test]
fn paint_and_hits_agree_on_the_rail_items() {
    let fx = Fixture::new();
    let modal = edit_modal();
    let c = client(760.0, 560.0);
    let geo = fx.geo(&modal, c, 0);
    let m = fx.m();
    let nav = chrome::modal_row_band(&geo, &fx.cfg, &m, 1).expect("rail");
    let hits = fx.hits(&modal, c);
    let out = fx.paint(&modal, c);
    for (j, name) in ["Basic", "Advanced", "Terminal", "Shortcuts", "Note"]
        .iter()
        .enumerate()
    {
        let spot = hits
            .modal_buttons
            .iter()
            .find(|s| matches!(s.hit, Hit::ModalListItem { row: 1, index } if index == j))
            .unwrap_or_else(|| panic!("item {j} has a target"));
        assert!((spot.band.x - nav.x).abs() < 0.5 && (spot.band.w - nav.w).abs() < 0.5);
        assert!((spot.band.h - 36.0 * fx.cfg.scale).abs() < 0.5);
        let word = out
            .labels
            .iter()
            .find(|l| l.text == *name)
            .unwrap_or_else(|| panic!("{name} is painted"));
        assert!(word.x >= spot.band.x && word.x <= spot.band.x + spot.band.w);
        assert!(word.y + 0.5 >= spot.band.y && word.y <= spot.band.y + spot.band.h);
    }
}

#[test]
fn the_basic_section_scrolls_only_in_the_right_column_at_the_window_minimum() {
    let fx = Fixture::new();
    let modal = edit_modal();
    let m = fx.m();
    let c = client(760.0, 560.0);
    let geo = fx.geo(&modal, c, 0);
    let hidden: Vec<usize> = (0..modal.rows.len() - 1)
        .filter(|i| {
            geo.row_lines[*i] > 0 && chrome::modal_row_band(&geo, &fx.cfg, &m, *i).is_none()
        })
        .collect();
    println!(
        "760x560: {} of {} rows visible, hidden {hidden:?}, panel h {}",
        geo.visible,
        modal.rows.len(),
        geo.band.h
    );
    // scrolled to the last hidden row the rail is still there, whole, and in place
    let last = fx.geo(&modal, c, hidden.first().copied().unwrap_or(0).max(3));
    let rail0 = chrome::modal_row_band(&geo, &fx.cfg, &m, 1).expect("rail");
    let rail1 = chrome::modal_row_band(&last, &fx.cfg, &m, 1).expect("rail while scrolled");
    assert!((rail1.x - rail0.x).abs() < 0.5 && (rail1.h - rail0.h).abs() < 0.5);
    let hits = {
        let mut f = facts(&modal);
        f.scroll = 3.0;
        let mut h = HitMap::blank(0.0, c);
        chrome::hit_dialog(&m, &fx.cfg, &f, c, &mut h);
        h
    };
    assert!(hits
        .modal_buttons
        .iter()
        .any(|s| matches!(s.hit, Hit::ModalListItem { row: 1, index: 4 })));
}

#[test]
fn the_named_panels_have_the_kinds_the_table_gives_them() {
    for (name, kind) in [
        ("import-dialog-modal", PanelKind::Wizard),
        ("export-dialog-modal", PanelKind::Wizard),
        ("remote-keys-folder-flow", PanelKind::Wizard),
        ("update-install-confirm", PanelKind::Confirm),
        ("remote-keys-remove-confirm", PanelKind::Confirm),
    ] {
        let modal = Modal::new("T", vec![ModalRow::Text("x".into())]).with_help_kind(name);
        assert_eq!(modal.kind(), kind, "{name}");
    }
}

fn nav_selected(modal: &Modal) -> usize {
    modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Nav { selected, .. } => Some(*selected),
            _ => None,
        })
        .expect("a nav")
}

#[test]
fn the_nav_is_a_keyboard_stop_and_up_down_home_end_move_its_selection() {
    use emuterra_ui::field::FieldKey;
    let mut modal = edit_modal();
    assert!(modal.rows[1].takes_focus());
    assert!(
        !modal.rows[1].focusable(),
        "the first focus stays on the first control"
    );
    modal.focus = 1;
    modal.move_focus(1);
    assert_eq!((modal.focus, nav_selected(&modal)), (1, 1));
    modal.move_focus(1);
    assert_eq!(nav_selected(&modal), 2);
    modal.move_focus(-1);
    assert_eq!(nav_selected(&modal), 1);
    modal.key(FieldKey::End);
    assert_eq!(nav_selected(&modal), 4);
    modal.move_focus(1);
    assert_eq!(nav_selected(&modal), 4, "stops at the end");
    modal.key(FieldKey::Home);
    assert_eq!(nav_selected(&modal), 0);
    // Tab reaches the rail and leaves it
    modal.focus = 0;
    modal.cycle_focus(1);
    assert_eq!(modal.focus, 1);
    modal.cycle_focus(1);
    assert!(modal.focus > 1);
}

#[test]
fn the_driver_dump_names_the_nav_items() {
    let fx = Fixture::new();
    let modal = edit_modal();
    let c = client(760.0, 560.0);
    let hits = fx.hits(&modal, c);
    let spot = hits
        .modal_buttons
        .iter()
        .find(|s| matches!(s.hit, Hit::ModalListItem { row: 1, index: 2 }))
        .expect("item 2");
    let text = emuterra_ui::driver_text::modal_nav_text(&modal.rows, &hits);
    assert!(text.contains("modalnav"), "{text}");
    assert!(text.contains("label=Terminal"), "{text}");
    assert!(text.contains(&format!("y={:.1}", spot.band.y)), "{text}");
}

fn expander_modal(open: bool) -> Modal {
    Modal::new(
        "Options",
        vec![
            ModalRow::Group("Advanced".into()),
            input("jump", "Jump host", ""),
            ModalRow::Expander {
                key: "legacy".into(),
                title: "Legacy algorithms".into(),
                summary: "off".into(),
                open,
                rows: vec![
                    ModalRow::Help("Old servers only.".into()),
                    ModalRow::Choice {
                        key: "legacy".into(),
                        label: "Allow legacy algorithms".into(),
                        selected: false,
                    },
                    input("note", "Reason", ""),
                ],
            },
            buttons(&["Save", "Cancel"]),
        ],
    )
}

fn choice_selected(modal: &Modal) -> Option<bool> {
    modal.rows.iter().find_map(|row| match row {
        ModalRow::Choice { selected, .. } => Some(*selected),
        _ => None,
    })
}

#[test]
fn the_rows_inside_an_open_expander_are_real_rows_and_a_closed_one_has_none() {
    use emuterra_ui::field::FieldKey;
    let open = expander_modal(true);
    let at = open
        .rows
        .iter()
        .position(|r| matches!(r, ModalRow::Choice { .. }))
        .expect("the inner switch is a row of the panel");
    assert!(open.rows[at].focusable());
    assert!(open.rows[at + 1].focusable(), "and so is the inner field");
    assert!(expander_modal(false)
        .rows
        .iter()
        .all(|r| !matches!(r, ModalRow::Choice { .. })));

    // the keyboard walks into them and edits them
    let mut modal = open;
    modal.focus = at;
    modal.key(FieldKey::Char(' '));
    assert_eq!(choice_selected(&modal), Some(true));
    modal.key(FieldKey::Down);
    modal.focus = at + 1;
    modal.key(FieldKey::Char('x'));
    match &modal.rows[at + 1] {
        ModalRow::Input { field, .. } => assert_eq!(field.display(), "x"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn enter_and_space_on_an_expander_header_toggle_it_and_never_submit() {
    use emuterra_ui::field::FieldKey;
    use emuterra_ui::modal::ModalOutcome;
    for toggle in [FieldKey::Submit, FieldKey::Char(' ')] {
        let mut modal = expander_modal(false);
        let header = modal
            .rows
            .iter()
            .position(|r| matches!(r, ModalRow::Expander { .. }))
            .unwrap();
        modal.focus = header;
        assert_eq!(modal.key(toggle), ModalOutcome::Keep, "{toggle:?} opens");
        assert!(matches!(
            &modal.rows[header],
            ModalRow::Expander { open: true, .. }
        ));
        assert_eq!(
            choice_selected(&modal),
            Some(false),
            "the inner rows appear"
        );
        // edit inside, then close and reopen: the edit is kept
        let inner = header + 2;
        modal.focus = inner;
        modal.key(FieldKey::Char(' '));
        modal.focus = header;
        assert_eq!(modal.key(toggle), ModalOutcome::Keep, "{toggle:?} closes");
        assert_eq!(choice_selected(&modal), None);
        assert_eq!(modal.key(toggle), ModalOutcome::Keep);
        assert_eq!(choice_selected(&modal), Some(true), "the edit survived");
        assert_eq!(modal.focus, header);
    }
}

#[test]
fn the_inner_rows_of_an_open_expander_are_hit_targets_inside_their_painted_band() {
    let fx = Fixture::new();
    let modal = expander_modal(true);
    let c = client(760.0, 560.0);
    let hits = fx.hits(&modal, c);
    let out = fx.paint(&modal, c);
    let m = fx.m();
    let geo = fx.geo(&modal, c, 0);
    for (i, row) in modal.rows.iter().enumerate() {
        if !matches!(row, ModalRow::Choice { .. } | ModalRow::Input { .. }) {
            continue;
        }
        let band = chrome::modal_row_band(&geo, &fx.cfg, &m, i).expect("on the page");
        assert!(
            hits.modal_buttons
                .iter()
                .any(|s| matches!(s.hit, Hit::ModalRow(r) if r == i)
                    && (s.band.y - band.y).abs() < 0.5),
            "row {i} {row:?} has its target"
        );
    }
    assert!(out
        .labels
        .iter()
        .any(|l| l.text == "Allow legacy algorithms"));
}

fn painted_rect(out: &Chrome, band: &Band) -> bool {
    out.rects.iter().any(|r| {
        (r.x - band.x).abs() < 0.6
            && (r.y - band.y).abs() < 0.6
            && (r.w - band.w).abs() < 0.6
            && (r.h - band.h).abs() < 0.6
    })
}

/// Every select and button target of a grouped form is exactly a painted control, at
/// the sizes where the form stacks and where it does not, in a window and in the sheet.
#[test]
fn every_hit_rect_of_a_grouped_form_is_its_painted_control() {
    let fx = Fixture::new();
    for (w, h) in [(1200.0, 800.0), (760.0, 640.0), (500.0, 700.0)] {
        let modal = edit_modal();
        let c = client(w, h);
        let hits = fx.hits(&modal, c);
        let out = fx.paint(&modal, c);
        let mut checked = 0;
        for spot in &hits.modal_buttons {
            if matches!(spot.hit, Hit::ModalSelect { .. } | Hit::ModalButton(_)) {
                checked += 1;
                assert!(
                    painted_rect(&out, &spot.band),
                    "{w}x{h}: {:?} at {:?} is not a painted control",
                    spot.hit,
                    spot.band
                );
            }
        }
        assert!(checked >= 5, "{w}x{h}: {checked} targets");
    }
}

/// The in-window sheet: the same rule, through the window's own paint and hit map.
#[test]
fn every_select_and_button_target_of_a_grouped_sheet_is_its_painted_control() {
    let fx = Fixture::new();
    for size in [(1200u32, 800u32), (1400, 900), (900, 640)] {
        let rows: Vec<ModalRow> = basic_rows()
            .into_iter()
            .filter(|r| !matches!(r, ModalRow::Nav { .. }))
            .collect();
        let modal = Modal::new("Edit session", rows);
        let l = chrome::layout(size, &fx.cfg);
        let mut state = chrome::ChromeState::for_dialog(&DialogInteraction::default());
        state.modal = Some(chrome::ModalPanel {
            title: &modal.title,
            rows: &modal.rows,
            help_visible: true,
            scroll: 0,
            origin: None,
            icon: emuterra_ui::icons::IconId("help"),
            select_popup: None,
            focus: Some(modal.focus),
            close_focused: false,
        });
        let map = chrome::hit_map(&fx.font, &l, &fx.cfg, &state, 0.0);
        let mut icons = emuterra_ui::icons::no_icons();
        let out = chrome::paint(&fx.font, &mut icons, &l, &fx.cfg, &state, &map);
        let mut checked = 0;
        for spot in &map.modal_buttons {
            if matches!(spot.hit, Hit::ModalSelect { .. } | Hit::ModalButton(_)) {
                checked += 1;
                assert!(
                    painted_rect(&out, &spot.band),
                    "{size:?}: {:?} at {:?} is not a painted control",
                    spot.hit,
                    spot.band
                );
            }
        }
        assert!(checked >= 1, "{size:?}: {checked} targets");
    }
}

/// The open list of a select stands under the control that was painted and is pressed,
/// in a grouped sheet at every size and in a window (one layout function, three readers).
#[test]
fn the_open_list_of_a_grouped_select_stands_under_its_painted_control() {
    let fx = Fixture::new();
    for size in [(1200u32, 800u32), (1400, 900), (900, 640)] {
        let rows: Vec<ModalRow> = basic_rows()
            .into_iter()
            .filter(|r| !matches!(r, ModalRow::Nav { .. }))
            .collect();
        let mut modal = Modal::new("Edit session", rows);
        let select = modal
            .rows
            .iter()
            .position(|r| matches!(r, ModalRow::Select { .. }))
            .unwrap();
        assert!(modal.open_select_popup(select));
        let l = chrome::layout(size, &fx.cfg);
        let mut state = chrome::ChromeState::for_dialog(&DialogInteraction::default());
        state.modal = Some(chrome::ModalPanel {
            title: &modal.title,
            rows: &modal.rows,
            help_visible: true,
            scroll: 0,
            origin: None,
            icon: emuterra_ui::icons::IconId("help"),
            select_popup: modal.select_popup.as_ref(),
            focus: Some(modal.focus),
            close_focused: false,
        });
        let map = chrome::hit_map(&fx.font, &l, &fx.cfg, &state, 0.0);
        let Some(spot) = map
            .modal_buttons
            .iter()
            .find(|s| matches!(s.hit, Hit::ModalSelect { row } if row == select))
        else {
            continue;
        };
        let m = fx.m();
        let popup = chrome::sheet_select_popup(
            &m,
            &fx.cfg,
            &l,
            &modal.title,
            &modal.rows,
            0,
            None,
            modal.select_popup.as_ref().unwrap(),
        )
        .expect("the list");
        assert!(
            (popup.panel.x - spot.band.x).abs() < 0.6,
            "{size:?}: list at x {} under a control at {:?}",
            popup.panel.x,
            spot.band
        );
        assert!(
            (popup.panel.y - (spot.band.y + spot.band.h)).abs() < 12.0,
            "{size:?}: list at y {} under a control at {:?}",
            popup.panel.y,
            spot.band
        );
    }
}

fn plate_of(out: &Chrome, band: &Band) -> Option<Band> {
    // the field plate: a rect inside the row's band, with a border
    out.rects
        .iter()
        .filter(|r| r.border > 0.0 && r.y >= band.y - 1.0 && r.y + r.h <= band.y + band.h + 1.0)
        .map(|r| Band {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        })
        .max_by(|a, b| a.w.total_cmp(&b.w))
}

/// One value column: the number field, the select, the secret, the inline action
/// buttons and the tag chips all start at the text fields' x. The controls end at
/// the column's right edge, except the number field, which is short.
#[test]
fn every_control_kind_stands_in_one_value_column() {
    let fx = Fixture::new();
    for (w, h) in [(1200.0, 800.0), (760.0, 560.0)] {
        let modal = edit_modal();
        let c = client(w, h);
        let geo = fx.geo(&modal, c, 0);
        let m = fx.m();
        let out = fx.paint(&modal, c);
        let hits = fx.hits(&modal, c);
        let band = |i: usize| chrome::modal_row_band(&geo, &fx.cfg, &m, i);
        let alias = plate_of(&out, &band(3).expect("alias")).expect("alias plate");
        let column_x = alias.x;
        let right = band(3).unwrap().x + band(3).unwrap().w;
        // Input rows (host, port, user), the secret and the key file: one left edge,
        // and the same right edge as the alias.
        for i in [4usize, 5, 6, 9, 12] {
            let Some(b) = band(i) else {
                assert!(w < 1000.0, "{w}x{h}: row {i} is on the page");
                continue;
            };
            let plate =
                plate_of(&out, &b).unwrap_or_else(|| panic!("{w}x{h}: row {i} has a plate"));
            assert!(
                (plate.x - column_x).abs() < 0.6,
                "{w}x{h}: row {i} at {plate:?}, column {column_x}"
            );
            if matches!(&modal.rows[i], emuterra_ui::modal::ModalRow::Input { key, .. } if key.ends_with("port"))
            {
                // A number keeps the short field.
                assert!(
                    (plate.w - 96.0 * fx.cfg.scale).abs() < 0.6,
                    "{w}x{h}: row {i} {plate:?} is not a number's field"
                );
            } else if i != 12 {
                assert!(
                    (plate.x + plate.w - right).abs() < 0.6,
                    "{w}x{h}: row {i} {plate:?} right {right}"
                );
            }
        }
        // the select
        let select = hits
            .modal_buttons
            .iter()
            .find(|s| matches!(s.hit, Hit::ModalSelect { .. }))
            .expect("select");
        assert!(
            (select.band.x - column_x).abs() < 0.6,
            "{w}x{h}: select {:?}",
            select.band
        );
        assert!(
            (select.band.x + select.band.w - right).abs() < 0.6,
            "{w}x{h}: select {:?}",
            select.band
        );
        // the inline action buttons (rows 10, 14 and 17) start at the column
        for row in [10usize, 14, 17] {
            let Some(b) = band(row) else {
                assert!(w < 1000.0, "{w}x{h}: row {row} is on the page");
                continue;
            };
            let first = hits
                .modal_buttons
                .iter()
                .filter(|s| {
                    matches!(s.hit, Hit::ModalButton(_))
                        && s.band.y >= b.y - 1.0
                        && s.band.y < b.y + b.h
                })
                .map(|s| s.band.x)
                .fold(f32::MAX, f32::min);
            assert!(
                (first - column_x).abs() < 0.6,
                "{w}x{h}: buttons of row {row} start at {first}, column {column_x}"
            );
        }
        // the tag row: its label is at the labels' x and its chips' input at the column
        let Some(tags) = band(16) else {
            assert!(w < 1000.0, "{w}x{h}: tags on the page");
            continue;
        };
        let label = out.labels.iter().find(|l| l.text == "Tags").expect("label");
        assert!((label.x - band(3).unwrap().x).abs() < 0.6);
        let input = out
            .labels
            .iter()
            .filter(|l| l.y + 0.5 >= tags.y && l.y <= tags.y + tags.h && l.text != "Tags")
            .map(|l| l.x)
            .fold(f32::MAX, f32::min);
        assert!(
            (input - column_x).abs() < 0.6,
            "{w}x{h}: tag input at {input}, column {column_x}"
        );
    }
}

/// Rows that have lines but no band in the window at `c`: the ones that are clipped
/// or scrolled out.
fn clipped_rows(fx: &Fixture, modal: &Modal, c: Band) -> Vec<usize> {
    let geo = fx.geo(modal, c, 0);
    let m = fx.m();
    (0..modal.rows.len() - 1)
        .filter(|i| {
            geo.row_lines[*i] > 0 && chrome::modal_row_band(&geo, &fx.cfg, &m, *i).is_none()
        })
        .collect()
}

#[test]
fn the_content_size_of_an_editor_with_a_rail_measures_the_body_beside_the_rail() {
    let fx = Fixture::new();
    let modal = edit_modal();
    let (w, h) = chrome::dialog_content_size(&fx.m(), &fx.cfg, &facts(&modal));
    let c = client(w, h);
    let clipped = clipped_rows(&fx, &modal, c);
    assert!(
        clipped.is_empty(),
        "the window {w}x{h} clips rows {clipped:?}: the body was measured at the full width"
    );
    // and it is the natural height: one pixel row less already clips
    let short = clipped_rows(&fx, &modal, client(w, h - 40.0 * fx.cfg.scale));
    assert!(
        !short.is_empty() || h <= PanelKind::Editor.min_size().1 * fx.cfg.scale + 0.5,
        "the height {h} is more than the rows need"
    );
}

#[test]
fn the_window_is_as_tall_as_the_tallest_section_whichever_one_is_shown() {
    let fx = Fixture::new();
    let tall = edit_modal();
    let mut short = Modal::new(
        "Edit session",
        vec![
            ModalRow::Heading("web-1".into()),
            ModalRow::Nav {
                items: ["Basic", "Advanced", "Terminal", "Shortcuts", "Note"]
                    .map(String::from)
                    .to_vec(),
                selected: 4,
            },
            input("note", "Note", "x"),
            buttons(&["Save"]),
        ],
    );
    let alone = chrome::dialog_content_size(&fx.m(), &fx.cfg, &facts(&short));
    let all = chrome::dialog_content_size(&fx.m(), &fx.cfg, &facts(&tall));
    assert!(alone.1 < all.1, "the short section is shorter on its own");
    short.measure_sections = vec![tall.rows.clone(), short.rows.clone()];
    let with_siblings = chrome::dialog_content_size(&fx.m(), &fx.cfg, &facts(&short));
    assert_eq!(
        with_siblings, all,
        "showing the short section opens the window as tall as the tallest one"
    );
}
