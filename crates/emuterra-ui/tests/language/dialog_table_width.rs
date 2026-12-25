//! A table dialog window opens wide enough for its content: the natural
//! width is the check box, the widest cell of every column, the gaps and the
//! padding, up to the work area. The four key types of the server keys panel
//! are never cut, in English and in Serbian.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_ui::chrome;
use emuterra_ui::design::fixed::VALUE_GAP;
use emuterra_ui::dialog_link::DialogView;
use emuterra_ui::dialog_window::{DialogEnv, DialogWindow};
use emuterra_ui::look::FormTokens;
use emuterra_ui::modal::ModalRow;
use emuterra_ui::remote_keys_dialog::HostDialog;

const TYPES: [&str; 4] = ["ED25519", "RSA 4096", "ECDSA P-256", "ED25519-SK"];

fn an_env() -> DialogEnv {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled UI face");
    DialogEnv {
        settings: Settings::default(),
        metrics: emuterra_termgpu::RenderMetrics::for_test(),
        faces: emuterra_termgpu::SharedFaces::from(emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        )),
        zoom: 1.0,
        surface_scale: 1.0,
        owner_window: None,
        settings_path: None,
    }
}

fn a_dialog() -> DialogWindow {
    let modal = HostDialog::for_capture("types").modal();
    let view = DialogView {
        kind: modal.kind(),
        title: modal.title.clone(),
        modal,
        icon: None,
        scroll: 0.0,
        help_visible: false,
    };
    DialogWindow::new(view, None, Some(an_env()))
}

#[test]
fn the_keys_table_window_is_wide_enough_for_its_columns_in_both_languages() {
    let _language = super::language::hold();
    for (language, translator) in [
        ("en", Translator::for_language("en")),
        ("sr-Latn", Translator::for_language("sr-Latn")),
    ] {
        let _shown = _language.install(translator);
        let dialog = a_dialog();
        let text = dialog
            .view()
            .modal
            .rows
            .iter()
            .map(ModalRow::text)
            .collect::<Vec<_>>()
            .join("\n");
        for label in TYPES {
            assert!(
                text.contains(label),
                "{language}: the row names {label}: {text}"
            );
        }
        let cfg = dialog.config();
        let tokens = FormTokens::from(cfg);
        let natural = dialog.natural_column_widths();
        assert_eq!(natural.len(), 4, "{language}: four table columns");
        let expected = tokens.check_side
            + tokens.check_gap
            + VALUE_GAP * (natural.len() - 1) as f32
            + natural.iter().sum::<f32>()
            + 2.0 * chrome::modal_pad(cfg);
        let (w, _) = dialog.size();
        // A table opens at most 960 logical px wide; the comment column
        // gives way, the facts do not.
        let target = expected.min(960.0 * cfg.scale);
        assert!(
            w as f32 >= target - 0.01,
            "{language}: the window is {w} px, narrower than its {target} px default width"
        );
        assert!(
            w as f32 <= target + cfg.spacing_unit + 0.01,
            "{language}: the window is {w} px, wider than the grid-rounded {target} px default width"
        );
        assert!(
            w as f32 >= dialog.view().kind.min_size().0,
            "{language}: never below the kind's minimum"
        );
        assert!(
            w as f32 <= 1920.0 * 0.9,
            "{language}: never past 90% of a 1920 px work area: {w}"
        );

        // At the default size the columns keep their natural widths, so the
        // type column is drawn whole.
        let header = dialog.table_header_band().expect("the header band");
        let room = header.w - (tokens.check_side + tokens.check_gap);
        let cells = chrome::choice_cell_layout_explicit(&natural, &[], room);
        // Every column but the last (the comment) keeps its natural width.
        for (i, width) in natural.iter().enumerate().take(natural.len() - 1) {
            assert!(
                cells[i].1 + 0.5 >= *width,
                "{language}: column {i} is {} px, narrower than its {width} px natural width",
                cells[i].1
            );
        }
        let seps = dialog.table_separators();
        assert!(
            (seps[0].2 - natural[0]).abs() <= 0.5,
            "{language}: the type column is {} px against its {} px natural width",
            seps[0].2,
            natural[0]
        );
    }
}
