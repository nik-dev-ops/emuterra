//! The shared look of every dialog window. One painter,
//! so the pictures cannot drift per panel.

use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, DialogInteraction, Measurer};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalRow, PanelKind};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

struct Fx {
    cfg: ChromeConfig,
    font: fontdue::Font,
}

impl Fx {
    fn new() -> Self {
        Self {
            cfg: ChromeConfig::from_settings(&Settings::default()),
            font: font(),
        }
    }
    fn paint(&self, modal: &Modal, w: f32, h: f32) -> Chrome {
        self.paint_with_icon(modal, w, h, emuterra_ui::icons::IconId("help"))
    }
    fn paint_with_icon(
        &self,
        modal: &Modal,
        w: f32,
        h: f32,
        icon: emuterra_ui::icons::IconId,
    ) -> Chrome {
        let m = Measurer::new(&self.font, self.cfg.font_px);
        let client = Band {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        let mut out = Chrome::plain([0.0; 4], 8.0, 16.0, 200, 100);
        let facts = DialogFacts {
            modal,
            icon,
            scroll: 0.0,
            help_visible: true,
            kind: PanelKind::Editor,
            title: &modal.title,
        };
        chrome::paint_dialog(
            &m,
            &mut out,
            &self.cfg,
            client,
            &facts,
            &DialogInteraction::default(),
            &mut emuterra_ui::icons::no_icons(),
        );
        out
    }
}

fn foot() -> ModalRow {
    ModalRow::Buttons {
        buttons: vec![
            emuterra_ui::modal::ModalButton::new("ok", "Save").primary(),
            emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
        ],
        selected: 0,
    }
}

fn input(label: &str) -> ModalRow {
    ModalRow::Input {
        key: label.to_lowercase(),
        label: label.into(),
        field: Field::with_text(""),
    }
}

/// A `Heading` used as a section and a `Group` paint the same title
/// (14 px, strong face) and the same one-pixel divider.
#[test]
fn a_heading_and_a_group_paint_the_same_section_header() {
    let fx = Fx::new();
    let paint = |row: ModalRow| {
        let modal = Modal::new_keep_groups("Form", vec![input("Name"), row, input("Host"), foot()]);
        fx.paint(&modal, 760.0, 400.0)
    };
    let heading = paint(ModalRow::Heading("Section".into()));
    let group = paint(ModalRow::Group("Section".into()));
    let title = |c: &Chrome| {
        c.labels
            .iter()
            .find(|l| l.text == "Section")
            .map(|l| (l.x, l.y, l.px, l.face, l.color))
            .unwrap_or_else(|| {
                panic!(
                    "the section title is drawn: {:?}",
                    c.labels.iter().map(|l| l.text.clone()).collect::<Vec<_>>()
                )
            })
    };
    assert_eq!(title(&heading), title(&group));
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let size = emuterra_ui::design::tokens(&fx.cfg).type_size.section;
    assert_eq!(title(&heading).2, size, "14 px at the shipped scale");
    assert_eq!(
        title(&heading).3,
        emuterra_termgpu::pipeline::FaceId::UI_STRONG
    );
    let rule = |c: &Chrome| {
        c.rects
            .iter()
            .find(|r| r.h == tokens.hairline && r.color == tokens.divider && r.w > 300.0)
            .map(|r| (r.x, r.y, r.w))
            .expect("the divider under the title")
    };
    assert_eq!(rule(&heading), rule(&group));
}

/// An info bar is a tinted plate with a 1 px border of its tone and a
/// 4 px radius, as tall as one line of text plus 12 px above and below, with a
/// 16 px severity icon.
#[test]
fn an_info_bar_is_a_tinted_one_line_plate_with_a_severity_icon() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups(
        "Form",
        vec![
            ModalRow::InfoBar {
                tone: emuterra_ui::modal::Tone::Warning,
                text: "The key changed.".into(),
            },
            input("Name"),
            input("Host"),
            foot(),
        ],
    );
    let out = fx.paint(&modal, 760.0, 400.0);
    let tokens = emuterra_ui::design::tokens(&fx.cfg);
    let plate = out
        .rects
        .iter()
        .find(|r| r.border > 0.0 && r.border_color == fx.cfg.warning && r.w > 300.0)
        .expect("the bar's plate has a border of its tone");
    let expected = tokens.type_size.body_line + 2.0 * 12.0 * fx.cfg.scale;
    assert!(
        (plate.h - expected).abs() < 0.6,
        "one line + 12 px padding: {} vs {expected}",
        plate.h
    );
    assert_eq!(plate.radius, tokens.radius.control);
    assert_ne!(plate.color, fx.cfg.surface_1, "the fill is tinted");
    assert!(
        !out.rects
            .iter()
            .any(|r| r.w <= 4.0 * fx.cfg.scale && (r.h - plate.h).abs() < 0.6 && r.x == plate.x),
        "no tone bar at the left edge"
    );
    let disc = out
        .rects
        .iter()
        .find(|r| {
            r.color == fx.cfg.warning && (r.w - 16.0 * fx.cfg.scale).abs() < 0.1 && r.radius > 0.0
        })
        .expect("a 16 px round severity icon");
    assert!(disc.y > plate.y && disc.y + disc.h < plate.y + plate.h);
}

/// An info bar is a message, not an input: it does not claim the first
/// focus (the ring around a sentence would read as an editable row).
#[test]
fn an_info_bar_does_not_take_the_first_focus() {
    let bar = ModalRow::InfoBar {
        tone: emuterra_ui::modal::Tone::Accent,
        text: "This host lives only in the ssh config: import it to edit it.".into(),
    };
    assert!(!bar.focusable(), "a message is not a control");
    assert!(!bar.takes_focus(), "the keyboard never stops on a message");
    let modal = Modal::new("Edit session", vec![bar.clone(), input("Alias"), foot()]);
    assert_eq!(modal.focus, 1, "the first editable field takes the focus");
    assert!(matches!(modal.rows[modal.focus], ModalRow::Input { .. }));
    let only_buttons = Modal::new(
        "Message",
        vec![
            bar,
            ModalRow::Buttons {
                buttons: vec![emuterra_ui::modal::ModalButton::new("ok", "Close").primary()],
                selected: 0,
            },
        ],
    );
    assert_eq!(only_buttons.focus, 1, "else the foot's button takes it");
}

/// A panel without its own icon draws none, and its title starts at
/// the content edge (the title band's own x, not after an icon and its pad).
#[test]
fn a_panel_without_an_icon_starts_its_title_at_the_content_edge() {
    let fx = Fx::new();
    let modal = Modal::new("Plain", vec![input("Name"), foot()]);
    let out = fx.paint_with_icon(&modal, 760.0, 400.0, emuterra_ui::icons::IconId(""));
    let title = out
        .labels
        .iter()
        .find(|l| l.text == "Plain")
        .expect("the title is drawn");
    let pad = chrome::modal_pad(&fx.cfg);
    assert!(
        (title.x - pad).abs() < 0.01,
        "the title starts at {} instead of the content edge {pad}",
        title.x
    );
    let with_icon = fx.paint(&modal, 760.0, 400.0);
    let title_with_icon = with_icon
        .labels
        .iter()
        .find(|l| l.text == "Plain")
        .expect("the title is drawn");
    assert!(
        title_with_icon.x > title.x + fx.cfg.small_icon_px,
        "an icon pushes the title right: {} vs {}",
        title_with_icon.x,
        title.x
    );
}

fn expander(open: bool) -> ModalRow {
    ModalRow::Expander {
        key: "adv".into(),
        title: "Advanced options".into(),
        summary: "Defaults".into(),
        open,
        rows: vec![input("Timeout")],
    }
}

/// An expander is a 1 px bordered plate with radius 4 and a chevron
/// that points right when closed and down when open.
#[test]
fn an_expander_has_a_bordered_plate_and_a_chevron() {
    let fx = Fx::new();
    let tokens = emuterra_ui::design::tokens(&fx.cfg);
    let hairline = emuterra_ui::look::FormTokens::from(&fx.cfg).hairline;
    let extent = |open: bool| {
        let modal = Modal::new_keep_groups(
            "Form",
            vec![input("Name"), expander(open), input("Host"), foot()],
        );
        let out = fx.paint(&modal, 760.0, 500.0);
        let plate = out
            .rects
            .iter()
            .find(|r| r.h == tokens.metrics.expander_h && r.border > 0.0)
            .expect("the header plate");
        assert_eq!(plate.border, hairline);
        assert_eq!(plate.radius, tokens.radius.control);
        let dots: Vec<_> = out
            .rects
            .iter()
            .filter(|r| {
                r.color == fx.cfg.text_muted
                    && r.w < 4.0 * fx.cfg.scale
                    && r.x > plate.x
                    && r.x < plate.x + 40.0 * fx.cfg.scale
                    && r.y > plate.y
                    && r.y < plate.y + plate.h
            })
            .collect();
        assert!(!dots.is_empty(), "a chevron is drawn");
        let x0 = dots.iter().map(|r| r.x).fold(f32::MAX, f32::min);
        let x1 = dots.iter().map(|r| r.x).fold(f32::MIN, f32::max);
        let lowest = dots
            .iter()
            .max_by(|a, b| a.y.partial_cmp(&b.y).unwrap())
            .unwrap();
        // Where the lowest dot stands across the chevron: 0 = left edge, 0.5 = middle.
        (lowest.x - x0) / (x1 - x0).max(0.001)
    };
    let closed = extent(false);
    assert!(
        closed < 0.15,
        "closed points right: the lowest dot is at the left ({closed})"
    );
    let open = extent(true);
    assert!(
        (open - 0.5).abs() < 0.15,
        "open points down: the lowest dot is in the middle ({open})"
    );
}

/// A select's text starts at the same distance inside its frame as a
/// text field's.
#[test]
fn a_selects_text_starts_where_a_text_fields_does() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups(
        "Form",
        vec![
            ModalRow::Group("Sign-in".into()),
            input("Host"),
            ModalRow::Select {
                key: "auth".into(),
                label: "Auth mode".into(),
                options: vec![emuterra_ui::modal::SelectOption::new(
                    "always",
                    "Always offer",
                )],
                selected: 0,
            },
            foot(),
        ],
    );
    let out = fx.paint(&modal, 760.0, 400.0);
    let plate_x = |label: &str| out.labels.iter().find(|l| l.text == label).map(|l| l.x);
    let field = out
        .rects
        .iter()
        .filter(|r| r.border > 0.0 && r.w > 300.0)
        .map(|r| r.x)
        .fold(f32::MAX, f32::min);
    let select_text = plate_x("Always offer").expect("the select's text");
    let host_label = plate_x("Host").expect("label");
    assert!(host_label < field);
    let inset = select_text - field;
    let pad = fx.cfg.density.pad_px(fx.cfg.spacing_unit);
    assert!(
        (inset - pad).abs() < 0.6,
        "inset {inset} vs the field's {pad}"
    );
}

/// A list's frame is a hairline box that starts and ends where the
/// section divider does.
#[test]
fn a_list_frame_is_as_wide_as_the_section_divider() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups(
        "Form",
        vec![
            input("Name"),
            ModalRow::Group("Hosts".into()),
            ModalRow::List {
                key: "hosts".into(),
                items: vec![emuterra_ui::modal::ListItem::new("web-1", "")],
                selected: 0,
                scroll: 0,
                visible: 4,
                empty: "none".into(),
            },
            foot(),
        ],
    );
    let out = fx.paint(&modal, 760.0, 500.0);
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let rule = out
        .rects
        .iter()
        .find(|r| r.h == tokens.hairline && r.color == tokens.divider && r.w > 300.0)
        .expect("the section divider");
    let frame = out
        .rects
        .iter()
        .find(|r| r.border > 0.0 && r.border_color == tokens.divider && r.h > 40.0 && r.w > 300.0)
        .expect("the list frame");
    assert_eq!((frame.x, frame.w), (rule.x, rule.w));
}

/// The foot has one divider, not two a few pixels apart.
#[test]
fn the_foot_has_one_divider() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups("Form", vec![input("Name"), input("Host"), foot()]);
    let out = fx.paint(&modal, 760.0, 400.0);
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let rules: Vec<f32> = out
        .rects
        .iter()
        .filter(|r| r.h == tokens.hairline && r.color == tokens.divider && r.w > 600.0)
        .map(|r| r.y)
        .filter(|y| *y > 250.0)
        .collect();
    assert_eq!(rules.len(), 1, "foot dividers at {rules:?}");
}

fn geo_of(fx: &Fx, modal: &Modal, w: f32, h: f32) -> (chrome::PanelGeometry, Vec<Option<Band>>) {
    let m = Measurer::new(&fx.font, fx.cfg.font_px);
    let client = Band {
        x: 0.0,
        y: 0.0,
        w,
        h,
    };
    let l = chrome::dialog_layout(client);
    let geo = chrome::with_dialog_frame(
        chrome::PanelFrame::Window { client },
        PanelKind::Editor,
        || chrome::modal_geometry(&l, &fx.cfg, &m, &modal.title, &modal.rows, 0, None),
    );
    let bands = (0..modal.rows.len())
        .map(|i| chrome::modal_row_band(&geo, &fx.cfg, &m, i))
        .collect();
    (geo, bands)
}

/// An info bar above a rail spans the whole panel, so one line of text
/// is one line tall (text + 2 x 12 px), not two.
#[test]
fn an_info_bar_above_a_rail_is_one_line_tall() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups(
        "Edit session",
        vec![
            ModalRow::InfoBar {
                tone: emuterra_ui::modal::Tone::Accent,
                text: "This host lives only in the ssh config: import it to edit it.".into(),
            },
            ModalRow::Nav {
                items: vec!["Basic".into(), "Advanced".into()],
                selected: 0,
            },
            input("Alias"),
            foot(),
        ],
    );
    let (_, bands) = geo_of(&fx, &modal, 760.0, 560.0);
    let bar = bands[0].expect("the bar");
    let expected = emuterra_ui::design::tokens(&fx.cfg).type_size.body_line + 24.0 * fx.cfg.scale;
    assert!((bar.h - expected).abs() < 0.6, "{} vs {expected}", bar.h);
}

/// 24 px above a section header, also after a row with a trailing
/// button (Identity file + Browse).
#[test]
fn a_section_header_has_24_px_above_it_after_a_trailing_button_too() {
    let fx = Fx::new();
    let modal = Modal::new_keep_groups(
        "Form",
        vec![
            input("Host"),
            input("Identity file"),
            ModalRow::Buttons {
                buttons: vec![
                    emuterra_ui::modal::ModalButton::new("browse", "Browse...").trailing()
                ],
                selected: 0,
            },
            ModalRow::Group("Sign-in".into()),
            input("User"),
            input("Port"),
            foot(),
        ],
    );
    let (_, bands) = geo_of(&fx, &modal, 760.0, 600.0);
    let field = bands[1].expect("identity");
    let group = bands[3].expect("group");
    let gap = group.y - (field.y + field.h);
    assert!(
        (gap - 24.0 * fx.cfg.scale).abs() < 0.6,
        "{gap} px between the last row and the header"
    );
}

/// B2 (second design pass): a fact a person decides on is drawn in the primary
/// text colour, not muted — the names in a delete confirmation, the host in a
/// prompt, the command in the AI review — and the AI command is monospace.
#[test]
fn a_deciding_fact_is_primary_text_and_the_ai_command_is_monospace() {
    let fx = Fx::new();
    let delete = Modal::new(
        "Delete 1 file?",
        vec![ModalRow::Text("report.txt".into()), foot()],
    );
    let out = fx.paint(&delete, 420.0, 240.0);
    let name = out
        .labels
        .iter()
        .find(|l| l.text == "report.txt")
        .expect("the name is painted");
    assert_eq!(
        name.color, fx.cfg.text_primary,
        "the name the decision is about is primary text, not muted"
    );

    let suggestion = emuterra_ui::ai_panel::Suggestion::new(
        "rm -rf ./old && echo done",
        "it removes the old folder",
        false,
    );
    let review = emuterra_ui::ai_panel::modal(&suggestion);
    let out = fx.paint(&review, 760.0, 420.0);
    let command = out
        .labels
        .iter()
        .find(|l| l.text == "rm -rf ./old && echo done")
        .expect("the command is painted");
    assert_eq!(
        command.color, fx.cfg.text_primary,
        "the command is primary text"
    );
    assert_eq!(
        command.face,
        emuterra_termgpu::pipeline::FaceId::TERMINAL,
        "the command is monospace"
    );
}

/// B4 (second design pass): the first section header or body row stands 16 px
/// below the title's rule; it no longer touches it.
#[test]
fn the_first_row_stands_sixteen_px_under_the_title_rule() {
    let fx = Fx::new();
    let modal = Modal::new(
        "Edit session",
        vec![
            ModalRow::Heading("Connection".into()),
            input("Host"),
            foot(),
        ],
    );
    let out = fx.paint(&modal, 760.0, 420.0);
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let title_rule = out
        .rects
        .iter()
        .filter(|r| r.h == tokens.hairline && r.color == tokens.divider && r.w > 300.0)
        .min_by(|a, b| a.y.partial_cmp(&b.y).unwrap())
        .expect("the title rule");
    let heading = out
        .labels
        .iter()
        .find(|l| l.text == "Connection")
        .expect("the first section header");
    let air = heading.y - (title_rule.y + title_rule.h);
    assert!(
        air >= 16.0 * fx.cfg.scale,
        "the first row stands only {air} px under the title rule"
    );
}

/// B5 (second design pass): a narrow table gives the comment way first, then
/// the fingerprint with a middle ellipsis; the type and status stay whole. An
/// explanation under the table spans the table's width from its left edge.
#[test]
fn a_narrow_table_gives_way_middle_ellipsis_and_help_spans_the_table() {
    let fx = Fx::new();
    let sep = emuterra_ui::modal::CELL_SEPARATOR.to_string();
    let fingerprint = "SHA256:9kLm2PqR4sTuVwXyZ3aBcDeFgHiJkOmNpQrStUvWxYz1";
    let modal = Modal::new(
        "Keys accepted by web-01",
        vec![
            ModalRow::ColumnHeader(["Type", "Fingerprint", "Status", "Comment"].join(&sep)),
            ModalRow::Choice {
                key: "r0".into(),
                label: [
                    "ssh-ed25519".to_string(),
                    fingerprint.to_string(),
                    "your key · in the agent".to_string(),
                    "a very long comment that must give way in a narrow window".to_string(),
                ]
                .join(&sep),
                selected: false,
            },
            ModalRow::Help(
                "This explanation under the table spans the whole table width from its left edge."
                    .into(),
            ),
            foot(),
        ],
    )
    .with_table_columns(vec![
        emuterra_ui::modal::ColumnSqueeze::Fixed,
        emuterra_ui::modal::ColumnSqueeze::Middle,
        emuterra_ui::modal::ColumnSqueeze::Fixed,
        emuterra_ui::modal::ColumnSqueeze::End,
    ]);
    let out = fx.paint(&modal, 640.0, 360.0);
    let fp: Vec<_> = out
        .labels
        .iter()
        .filter(|l| l.text.starts_with("SHA256:") || l.text.contains('\u{2026}'))
        .collect();
    let cut_fp = fp
        .iter()
        .find(|l| l.text.starts_with("SHA256:") && l.text.contains('\u{2026}'))
        .unwrap_or_else(|| {
            panic!(
                "the fingerprint is cut in the middle: {:?}",
                out.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
            )
        });
    assert!(
        !cut_fp.text.ends_with('\u{2026}'),
        "the fingerprint keeps both ends: {}",
        cut_fp.text
    );
    assert!(
        out.labels.iter().any(|l| l.text == "ssh-ed25519"),
        "the type stays whole"
    );
    assert!(
        out.labels
            .iter()
            .any(|l| l.text == "your key · in the agent"),
        "the status stays whole in words"
    );
    let header = out
        .labels
        .iter()
        .find(|l| l.text == "Type")
        .expect("the table header");
    let help = out
        .labels
        .iter()
        .find(|l| l.text.starts_with("This explanation"))
        .expect("the table explanation");
    assert!(
        help.x < header.x,
        "the explanation starts at the table's left edge: help x {} vs header x {}",
        help.x,
        header.x
    );
}

/// B6 (second design pass): the import checklist draws one separator per
/// column boundary; the empty Imported column no longer adds a second line
/// after Adresa.
#[test]
fn the_import_checklists_header_draws_one_separator_per_boundary() {
    let fx = Fx::new();
    let candidate = emuterra_session::import::Candidate {
        alias: "web-1".into(),
        file: std::path::PathBuf::from("/tmp/hosts.rdm"),
        line: 0,
        group: Some("PROD".into()),
        user: "deploy".into(),
        hostname: "192.0.2.10".into(),
        port: 22,
        imported: false,
        identity_file: None,
        note: String::new(),
    };
    let modal = emuterra_ui::import_dialog::ImportDialog::new(&[candidate]).modal();
    let out = fx.paint(&modal, 1000.0, 600.0);
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let seps: Vec<_> = out
        .rects
        .iter()
        .filter(|r| r.w == tokens.hairline && r.color == tokens.divider && r.h > 8.0 && r.h < 30.0)
        .collect();
    assert_eq!(
        seps.len(),
        2,
        "one separator after Name and one after Address, not two after Address: {seps:?}"
    );
}

/// B9 (second design pass): a short panel under 200 px — the secret prompt —
/// keeps the standard padding: 24 px to the rule and the first row from the
/// title, 16 px of air under the title rule, and the body at the same edge.
#[test]
fn a_short_secret_prompt_keeps_the_standard_padding() {
    let fx = Fx::new();
    let modal = emuterra_ui::secret_dialog::secret_dialog(
        2,
        &emuterra_ui::prompt::PromptRequest::Secret {
            prompt: "Password:".into(),
            confirm: false,
        },
    );
    let out = fx.paint(&modal, 480.0, 208.0);
    let tokens = emuterra_ui::look::FormTokens::from(&fx.cfg);
    let rule = out
        .rects
        .iter()
        .filter(|r| r.h == tokens.hairline && r.color == tokens.divider && r.w > 200.0)
        .min_by(|a, b| a.y.partial_cmp(&b.y).unwrap())
        .expect("the title rule");
    let prompt = out
        .labels
        .iter()
        .find(|l| l.text == "Password:")
        .expect("the program's prompt");
    assert!(
        prompt.x >= rule.x - 0.5,
        "the body starts at the standard padding: {} vs {}",
        prompt.x,
        rule.x
    );
    let air = prompt.y - (rule.y + rule.h);
    assert!(
        air >= 16.0 * fx.cfg.scale,
        "the first row is {air} px under the title rule"
    );
    let pad = emuterra_ui::chrome::modal_pad(&fx.cfg);
    assert!(
        rule.x >= pad - 0.5,
        "the title rule keeps the panel padding: {pad} vs {}",
        rule.x
    );
}
