//! Dialog sizes: default and minimum sizes come from the content, a window gives
//! its surplus to the rows that can use it, and a remembered size is held
//! inside the minimum and the work area.

use emuterra_session::Settings;
use emuterra_ui::chrome::{self, Band, ChromeConfig, DialogFacts, Measurer, PanelFrame};
use emuterra_ui::dialog_window::{dialog_geometry, Rect};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{ListItem, Modal, ModalButton, ModalRow};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn input(label: &str) -> ModalRow {
    ModalRow::Input {
        key: label.to_lowercase(),
        label: label.into(),
        field: Field::with_text(""),
    }
}

fn foot() -> ModalRow {
    ModalRow::Buttons {
        buttons: vec![
            ModalButton::new("ok", "Save").primary(),
            ModalButton::new("cancel", "Cancel"),
        ],
        selected: 0,
    }
}

fn list(visible: usize) -> ModalRow {
    ModalRow::List {
        key: "hosts".into(),
        items: (0..20)
            .map(|i| ListItem::new(format!("host-{i}"), ""))
            .collect(),
        selected: 0,
        scroll: 0,
        visible,
        empty: "none".into(),
    }
}

fn facts(modal: &Modal) -> DialogFacts<'_> {
    DialogFacts {
        modal,
        icon: emuterra_ui::icons::IconId("help"),
        scroll: 0.0,
        help_visible: true,
        kind: modal.kind(),
        title: &modal.title,
    }
}

fn sizes(modal: &Modal, work: Option<(f32, f32)>) -> chrome::DialogSizes {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = font();
    let m = Measurer::new(&font, cfg.font_px);
    chrome::dialog_sizes(&m, &cfg, &facts(modal), work)
}

/// An editor with three fields is as tall as its content plus the foot,
/// not the kind's 560 px.
#[test]
fn a_small_editor_is_as_tall_as_its_content_not_560() {
    let modal = Modal::new_keep_groups(
        "Tunnel",
        vec![input("Name"), input("Host"), input("Port"), foot()],
    );
    let s = sizes(&modal, None);
    assert!(s.natural.1 < 330.0, "{:?}", s.natural);
    assert!(s.natural.1 > 150.0, "{:?}", s.natural);
}

/// A list makes a window resizable whatever its kind; a prompt-like
/// small form without one stays fixed.
#[test]
fn a_list_makes_a_window_resizable_and_a_plain_small_form_is_fixed() {
    let plain = Modal::new_keep_groups("Rename", vec![input("Name"), foot()]);
    assert!(!plain.has_growing_row());
    let with_list = Modal::new_keep_groups("Pick", vec![list(8), foot()]);
    assert!(with_list.is_resizable());
    let multiline = Modal::new_keep_groups(
        "Note",
        vec![
            ModalRow::Input {
                key: "note".into(),
                label: "Note".into(),
                field: Field::with_text("").multiline(6),
            },
            foot(),
        ],
    );
    assert!(multiline.is_resizable());
}

/// A fixed window's minimum is its natural size; a resizable one with a
/// list can shrink the list but never below the kind's width or its content.
#[test]
fn the_minimum_is_the_content_and_never_above_the_natural_size() {
    let modal = Modal::new_keep_groups("Pick", vec![input("Filter"), list(10), foot()]);
    let s = sizes(&modal, None);
    assert!(s.min.0 <= s.natural.0 && s.min.1 < s.natural.1, "{s:?}");
    let plain = Modal::new_keep_groups("Edit", vec![input("Name"), foot()]);
    let s = sizes(&plain, None);
    assert!(s.min.0 <= s.natural.0 && s.min.1 <= s.natural.1, "{s:?}");
}

/// The default size is held to 90 % of the work area.
#[test]
fn the_default_size_is_held_to_ninety_percent_of_the_work_area() {
    let modal = Modal::new_keep_groups("Pick", vec![input("Filter"), list(40), foot()]);
    let s = sizes(&modal, Some((800.0, 500.0)));
    assert!(s.natural.0 <= 720.01 && s.natural.1 <= 450.01, "{s:?}");
}

/// The surplus height of a window goes to the list, not between the rows.
#[test]
fn a_taller_window_shows_more_list_rows_and_keeps_the_other_rows_where_they_were() {
    let modal = Modal::new_keep_groups("Pick", vec![input("Filter"), list(4), foot()]);
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let font = font();
    let m = Measurer::new(&font, cfg.font_px);
    let band = |h: f32| {
        let client = Band {
            x: 0.0,
            y: 0.0,
            w: 640.0,
            h,
        };
        let l = chrome::dialog_layout(client);
        let geo = chrome::with_dialog_frame(PanelFrame::Window { client }, modal.kind(), || {
            chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None)
        });
        (
            chrome::modal_row_band(&geo, &cfg, &m, 0).unwrap(),
            chrome::modal_row_band(&geo, &cfg, &m, 1).unwrap(),
        )
    };
    let natural = sizes(&modal, None).natural.1;
    let (filter_a, list_a) = band(natural);
    let (filter_b, list_b) = band(natural + 200.0);
    assert_eq!(filter_a, filter_b, "the field stays put");
    assert!(
        list_b.h >= list_a.h + 150.0,
        "the list takes the surplus: {} -> {}",
        list_a.h,
        list_b.h
    );
}

/// A remembered size is never below the content's minimum and never
/// larger than the work area.
#[test]
fn a_remembered_size_is_held_between_the_minimum_and_the_work_area() {
    let area = Rect {
        x: 0,
        y: 0,
        w: 1000,
        h: 700,
    };
    let owner = Rect {
        x: 100,
        y: 100,
        w: 800,
        h: 500,
    };
    let tiny = Rect {
        x: 10,
        y: 10,
        w: 50,
        h: 50,
    };
    let (size, _) = dialog_geometry((600, 400), (500, 300), owner, area, Some(tiny));
    assert_eq!(size, (500, 300));
    let huge = Rect {
        x: 0,
        y: 0,
        w: 5000,
        h: 5000,
    };
    let (size, _) = dialog_geometry((600, 400), (500, 300), owner, area, Some(huge));
    assert_eq!(size, (1000, 700));
}

// -- a window follows its content while it is open ---------------

use emuterra_ui::dialog_link::DialogView;
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::modal::ModalPurpose;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;

fn env() -> DialogEnv {
    DialogEnv {
        settings: Settings::default(),
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::SharedFaces::from(emuterra_termgpu::Faces::single(font())),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

fn view(title: &str, fields: usize, purpose: ModalPurpose) -> DialogView {
    let mut rows: Vec<ModalRow> = (0..fields).map(|i| input(&format!("Field {i}"))).collect();
    rows.push(foot());
    let modal = Modal::new_keep_groups(title, rows).with_purpose(purpose);
    DialogView {
        kind: modal.kind(),
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    }
}

/// Content that grows while the window is open (an error bar, a confirm row, an
/// opened expander) grows a fixed window; it never cuts the bottom.
#[test]
fn a_window_grows_when_its_content_no_longer_fits() {
    let mut dialog = DialogWindow::new(view("Rename", 2, ModalPurpose::Preset), None, Some(env()));
    let before = dialog.size();
    dialog.update(view("Rename", 5, ModalPurpose::Preset));
    let after = dialog.size();
    assert!(after.1 > before.1, "{before:?} -> {after:?}");
    assert_eq!(
        after.1,
        dialog.content_size().1,
        "the window is its content's height"
    );
}

/// A small change never shrinks the window (no jumping).
#[test]
fn a_window_does_not_shrink_on_a_small_change() {
    let mut dialog = DialogWindow::new(view("Rename", 5, ModalPurpose::Preset), None, Some(env()));
    let before = dialog.size();
    dialog.update(view("Rename", 4, ModalPurpose::Preset));
    assert_eq!(dialog.size(), before);
}

/// A different panel in the same window takes its own natural size.
#[test]
fn a_replaced_panel_takes_its_own_natural_size() {
    let mut dialog = DialogWindow::new(view("Rename", 6, ModalPurpose::Preset), None, Some(env()));
    let big = dialog.size();
    dialog.update(view("Results", 2, ModalPurpose::Preset));
    assert!(dialog.size().1 < big.1, "{big:?} -> {:?}", dialog.size());
}

/// A size the person gave is kept; the window grows only when something would
/// be cut, and then only to the content's minimum.
#[test]
fn a_size_the_person_gave_is_kept_unless_something_would_be_cut() {
    let mut dialog = DialogWindow::new(view("Edit", 3, ModalPurpose::Editor), None, Some(env()));
    dialog.on_event(WindowEvent::Resized(PhysicalSize::new(1000, 900)));
    dialog.update(view("Edit", 5, ModalPurpose::Editor));
    assert_eq!(dialog.size(), (1000, 900), "five fields fit in 1000x900");
    dialog.update(view("Edit", 30, ModalPurpose::Editor));
    assert!(dialog.size().1 > 900, "{:?}", dialog.size());
}

/// The window never grows past the work area, and neither does its minimum.
#[test]
fn the_size_and_the_minimum_stay_inside_the_work_area() {
    let mut dialog = DialogWindow::new(view("Edit", 3, ModalPurpose::Editor), None, Some(env()));
    dialog.set_work_area(Some((800, 400)));
    dialog.update(view("Edit", 30, ModalPurpose::Editor));
    let (w, h) = dialog.size();
    assert!(w <= 800 && h <= 400, "{w}x{h}");
    let (mw, mh) = dialog.min_content_size();
    assert!(mw <= 800 && mh <= 400, "{mw}x{mh}");
}

/// A display-scale change uses the same natural/minimum sizing as a new or
/// updated panel, and stays inside the work area.
#[test]
fn a_scale_change_uses_the_same_sizing() {
    let mut dialog = DialogWindow::new(view("Edit", 3, ModalPurpose::Editor), None, Some(env()));
    dialog.set_work_area(Some((1920, 1080)));
    let before = dialog.size();
    dialog.scale_factor_changed(1.5);
    let after = dialog.size();
    assert!(
        after.0 > before.0 || after.1 > before.1,
        "the window did not grow with the scale: {before:?} -> {after:?}"
    );
    assert_eq!(
        after,
        dialog.content_size(),
        "a scale change takes the content's natural size at the new scale"
    );
    assert!(after.0 <= 1920 && after.1 <= 1080, "{after:?}");
    let (mw, mh) = dialog.min_content_size();
    assert!(mw <= 1920 && mh <= 1080, "{mw}x{mh}");

    dialog.set_work_area(Some((640, 360)));
    dialog.scale_factor_changed(2.0);
    let (w, h) = dialog.size();
    assert!(
        w <= 640 && h <= 360,
        "the cap holds at the new scale: {w}x{h}"
    );
    let (mw, mh) = dialog.min_content_size();
    assert!(mw <= 640 && mh <= 360, "and the minimum too: {mw}x{mh}");
}

/// The DPI proof (200 % then back to 100 %) found that a window nobody sized
/// stayed at the 200 % size when the scale fell: the sizing only ever grew.
/// It takes the natural size at the new scale, smaller as well as larger.
#[test]
fn a_scale_change_back_down_shrinks_the_window_to_its_natural_size() {
    let mut dialog = DialogWindow::new(view("Edit", 3, ModalPurpose::Editor), None, Some(env()));
    dialog.set_work_area(Some((1920, 1152)));
    let natural_at_one = dialog.content_size();
    dialog.scale_factor_changed(2.0);
    assert!(dialog.size().0 > natural_at_one.0, "{:?}", dialog.size());
    dialog.scale_factor_changed(1.0);
    assert_eq!(
        dialog.size(),
        dialog.content_size(),
        "back at 100 % the window is its natural size again"
    );
    assert_eq!(dialog.size(), natural_at_one);
}

/// A window the person sized keeps its proportions through a scale change, and
/// never ends below the minimum it reports at the new scale (the OS-suggested
/// size is the old one scaled, which the 150 % proof showed can be too small).
#[test]
fn a_scale_change_never_leaves_the_window_below_its_minimum() {
    let mut dialog = DialogWindow::new(view("Edit", 3, ModalPurpose::Editor), None, Some(env()));
    dialog.set_work_area(Some((1920, 1080)));
    dialog.scale_factor_changed(1.5);
    let (w, h) = dialog.size();
    let (mw, mh) = dialog.min_content_size();
    assert!(w >= mw && h >= mh, "{w}x{h} is below the minimum {mw}x{mh}");
}

/// B6 (second design pass): a checklist, table or list window shows at least
/// eight rows of height by default, even with one item, so it does not open
/// as a slit.
#[test]
fn a_short_checklist_or_list_opens_at_least_eight_rows_tall() {
    use emuterra_session::import::Candidate;
    use emuterra_ui::import_dialog::ImportDialog;
    use emuterra_ui::status_details::{self as sd, StatusNote};
    let candidate = Candidate {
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
    let notes = vec![StatusNote {
        text: "one note".into(),
        at_ms: 1,
    }];
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let row_h = chrome::modal_line_h(&cfg);
    let panels: Vec<(&str, Modal)> = vec![
        ("import", ImportDialog::new(&[candidate]).modal()),
        (
            "host picker",
            emuterra_ui::host_picker::HostPicker::new(vec![
                emuterra_ui::host_picker::PickerHost::new("web-1", "PROD"),
            ])
            .modal(),
        ),
        ("status messages", sd::modal(&notes)),
        (
            "AI activity",
            emuterra_ui::mcp_activity::ActivityLog::new().modal(),
        ),
        (
            "export",
            emuterra_ui::export_dialog::ExportDialog::new("emuterra").modal(),
        ),
    ];
    for (name, modal) in panels {
        let s = sizes(&modal, None);
        assert!(
            s.natural.1 >= 8.0 * row_h + 40.0,
            "{name}: the default height is {} px, under eight rows ({})",
            s.natural.1,
            8.0 * row_h
        );
    }
}

/// The window of *Server keys* opens while the keys are read: it may be resized
/// from then on, with the table and in the add form after it.
#[test]
fn a_window_that_can_be_resized_stays_so_in_every_step() {
    use emuterra_ui::remote_keys_dialog::HostDialog;
    let of = |modal: Modal| DialogView {
        kind: modal.kind(),
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    };
    let mut loading = HostDialog::for_capture("list");
    loading.load_account("root");
    let modal = loading.modal();
    assert!(!modal.has_growing_row(), "no table while the keys are read");
    let mut dialog = DialogWindow::new(of(modal), None, Some(env()));
    assert!(dialog.view().modal.is_resizable(), "while reading");
    dialog.update(of(HostDialog::for_capture("list").modal()));
    assert!(dialog.view().modal.is_resizable(), "with the table");
    dialog.update(of(HostDialog::for_capture("add").modal()));
    assert!(dialog.view().modal.is_resizable(), "in the add form");
}
