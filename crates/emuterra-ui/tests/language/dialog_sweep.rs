//! The **visual sweep's guard**: every dialog, in both catalogues, at the
//! 1169×635 window and at a roomy one, at 100 % and at 150 %.
//!
//! ## What is claimed here
//!
//! The sweep is a set of **pictures**, and a picture proves a defect only once
//! somebody has looked at it. This file is the part of the sweep that a
//! machine can answer, and it answers the three questions a picture answers
//! slowest:
//!
//! * **no scroll** — at 1169 × 635, a small window, a panel shows its whole body
//!   (the popup rule);
//! * **no overflow** — every row of the panel is inside the panel, and the
//!   panel is inside the window's terminal band;
//! * **no overlap** — no two rows of the panel share a line of pixels.
//!
//! ## Why this file is in the **language** group
//!
//! Because it **installs** the Serbian catalogue to read the sentences
//! through it, and the installed translator is one process-wide value (see
//! `tests/support/language.rs`). Serbian is the language that decides whether
//! a panel fits, because every sentence is longer.
//!
//! ## What is **not** claimed
//!
//! That the panels look good. This file measures **overflow, overlap and
//! scroll**.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_ui::chrome::{self, ChromeConfig, Measurer};
use emuterra_ui::control_width::kind_for_key;
use emuterra_ui::dialog_link::DialogRequest;
use emuterra_ui::host_details_dialog::TestClock;
use emuterra_ui::modal::{Modal, ModalRow};
use emuterra_ui::prompt::PromptRequest;

/// The **small window** — the size the popup rule names — and a roomy one.
const SIZES: [(u32, u32); 2] = [(1169, 635), (1600, 900)];

/// The window's own **scale**: 100 % and 150 %.
///
/// The scale is the window's **effective** scale
/// ([`emuterra_ui::chrome::ChromeConfig::from_settings_with_scale`]): the
/// display's own factor times the interface's own scale. A 150 % display draws
/// the window at 1.5 × the logical pixels, so the sweep measures the **same
/// logical window** at both scales — the panel that fits at 100 % and does not
/// fit at 150 % is a panel that does not fit on a laptop with a scaled
/// display.
const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

/// The themes the sweep runs in: the default dark one, and the two **light**
/// chromes. The geometry must not depend on the colours, and the sweep
/// is what says so.
const THEMES: [&str; 3] = ["emuterra-dark", "emuterra-light", "emuterra-classic"];

/// The (theme, scale) cases the sweep walks: every scale in the default dark
/// theme, and the two light chromes at the smallest and the largest scale
/// — the colours cannot change a measurement, and the two ends prove it.
fn cases() -> Vec<(&'static str, f32)> {
    let mut out: Vec<(&'static str, f32)> = SCALES.iter().map(|s| (THEMES[0], *s)).collect();
    for theme in &THEMES[1..] {
        out.push((theme, SCALES[0]));
        out.push((theme, SCALES[SCALES.len() - 1]));
    }
    out
}

/// The face the chrome's labels are measured with — the window's own face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The **unknown**-key question.
fn unknown_request() -> PromptRequest {
    PromptRequest::HostKeyUnknown {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        sha256: "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg".into(),
        md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff 00".into(),
        bits: Some(256),
        strict: "ask".into(),
        can_store: true,
    }
}

/// The **changed**-key question.
fn changed_request() -> PromptRequest {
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
        connect_anyway_allowed: true,
        strict: "no".into(),
    }
}

/// The **password** question.
fn password_request() -> PromptRequest {
    PromptRequest::Password {
        host: "192.0.2.10".into(),
        port: 2222,
        user: "demo".into(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the keychain".into(),
        last_error: None,
        host_key_just_accepted: false,
    }
}

/// The **passphrase** question.
fn passphrase_request() -> PromptRequest {
    PromptRequest::Passphrase {
        path: "C:/Users/tester/.ssh/id_ed25519".into(),
        fingerprint: "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg".into(),
        attempts_left: 3,
        remember_offered: true,
        remember_default: false,
        stored_where: "the keychain".into(),
        last_error: None,
    }
}

/// The **vault** question.
fn vault_request() -> PromptRequest {
    PromptRequest::VaultUnlock {
        path: "C:/Users/tester/.config/emuterra/vault.dat".into(),
        create: false,
        last_error: None,
        reason: Some("To save the password for demo@192.0.2.10.".into()),
    }
}

/// The **secret** question.
fn secret_request() -> PromptRequest {
    PromptRequest::Secret {
        prompt: "Password for demo@192.0.2.10:".into(),
        confirm: false,
    }
}

/// The **agent forwarding** question.
fn forward_request() -> PromptRequest {
    PromptRequest::AgentForward {
        host: "192.0.2.10".into(),
    }
}

/// The **add the key to the agent** question.
fn add_keys_request() -> PromptRequest {
    PromptRequest::AddKeysToAgent {
        path: "C:/Users/tester/.ssh/id_ed25519".into(),
    }
}

/// The **keyboard-interactive** question.
fn kbdint_request() -> PromptRequest {
    PromptRequest::KeyboardInteractive {
        host: "192.0.2.10".into(),
        port: 2222,
        user: "demo".into(),
        name: "demo@192.0.2.10".into(),
        instruction: "Verification code:".into(),
        prompts: vec![emuterra_core::kbdint::KbdIntPrompt {
            prompt: "Code:".into(),
            echo: false,
        }],
        saved_password_offered: false,
        remember_offered: true,
        remember_default: false,
        stored_where: "the keychain".into(),
        host_key_just_accepted: false,
    }
}

/// The **dialogs** of the window, with the name each one is known by.
///
/// The list is the sweep's inventory: every dialog the window can open whose
/// **rows** can be built without a window — the panel's shape is a fact about
/// its rows, and a panel's shape is what the sweep measures.
fn the_dialogs() -> Vec<(&'static str, Modal)> {
    let mut dialogs: Vec<(&'static str, Modal)> = vec![
        (
            "the session form",
            emuterra_ui::connect_dialog::modal(&Default::default()),
        ),
        (
            "the tunnel form",
            emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1").modal(),
        ),
        (
            "the parallel run",
            emuterra_ui::parallel_dialog::ParallelDialog::new(
                emuterra_ui::parallel_panel::ParallelForm::from_settings(&Settings::default()),
                emuterra_parallel::Hosts::new(Vec::new(), 8),
            )
            .modal(),
        ),
        (
            "the unknown host key",
            emuterra_ui::host_key_dialog::unknown_dialog(2, &unknown_request()),
        ),
        (
            "the changed host key",
            emuterra_ui::host_key_dialog::changed_dialog(2, &changed_request()),
        ),
        (
            "the vault",
            emuterra_ui::vault_dialog::vault_dialog(2, &vault_request()),
        ),
        (
            "the passphrase",
            emuterra_ui::passphrase_dialog::passphrase_dialog(2, &passphrase_request()),
        ),
        (
            "the password",
            emuterra_ui::password_dialog::password_dialog(2, &password_request()),
        ),
        (
            "the secret",
            emuterra_ui::secret_dialog::secret_dialog(2, &secret_request()),
        ),
        (
            "the agent forwarding",
            emuterra_ui::agent_forward_dialog::agent_forward_dialog(2, &forward_request()),
        ),
        (
            "the add-keys question",
            emuterra_ui::agent_forward_dialog::add_keys_dialog(2, &add_keys_request()),
        ),
        (
            "the keyboard-interactive question",
            emuterra_ui::kbdint_dialog::kbdint_dialog(2, &kbdint_request()),
        ),
        (
            "the AI confirmation",
            emuterra_ui::ai_confirm::confirm_dialog(
                2,
                "shell",
                "Run `uname -a` on demo@192.0.2.10?",
                "192.0.2.10",
            ),
        ),
        ("the AI palette", emuterra_ui::ai_palette::modal()),
        (
            "the AI palette without a profile",
            emuterra_ui::ai_palette::no_profile_modal(),
        ),
        (
            "the key generator",
            emuterra_ui::keygen_dialog::modal(&Default::default()),
        ),
    ];
    dialogs.push((
        "the saved host",
        emuterra_ui::preset_dialog::SavePresetDialog::new("demo", Vec::new()).modal(),
    ));
    dialogs.push((
        "the import checklist",
        emuterra_ui::import_dialog::ImportDialog::new(&[]).modal(),
    ));
    dialogs.push((
        "the new folder",
        emuterra_ui::file_ops_dialog::new_folder_panel(),
    ));
    dialogs.push((
        "the export",
        emuterra_ui::export_dialog::ExportDialog::new("txt").modal(),
    ));
    dialogs.push(("the paste", emuterra_ui::paste_dialog::modal(&[], 0, 0)));
    dialogs.push((
        "the dropped folder",
        emuterra_ui::drop_upload::folder_modal("demo", 3, "/tmp/demo"),
    ));
    dialogs.push((
        "the status details",
        emuterra_ui::status_details::modal(&[]),
    ));
    dialogs.push((
        "the command palette",
        emuterra_ui::command_palette::State::new(Vec::new()).modal(),
    ));
    dialogs.push((
        "the shell integration",
        emuterra_ui::shell_integration_dialog::ShellIntegrationPanel::new(
            emuterra_ui::shell_integration_dialog::ShellIntegrationEnv {
                home: std::path::PathBuf::from("/tmp/demo"),
                settings_path: None,
            },
        )
        .modal(),
    ));
    dialogs.push((
        "the update panel",
        emuterra_ui::update_panel::UpdateState {
            facts: emuterra_ui::update_panel::UpdateFacts {
                server: Some("https://updates.example.invalid".into()),
                channel: "stable".into(),
                ..Default::default()
            },
            checking: None,
            confirming: None,
        }
        .modal(),
    ));
    dialogs.push((
        "the crash report",
        emuterra_ui::crash_panel::CrashPanel {
            path: std::path::PathBuf::from("/tmp/demo/crash.log"),
            text: "the report".into(),
        }
        .modal(),
    ));
    dialogs.push((
        "the AI suggestion",
        emuterra_ui::ai_panel::modal(&emuterra_ui::ai_panel::Suggestion {
            command: "uname -a".into(),
            reason: "the host's kernel".into(),
            changes_system: false,
            origin: None,
        }),
    ));
    dialogs
}

/// The **body** of a panel: every row but its foot and its pin marker.
///
/// The foot stands at the panel's bottom under a rule of its own and never
/// scrolls, and the pin marker is not a row at all.
fn the_body_rows(modal: &Modal, foot: Option<usize>) -> usize {
    modal
        .rows
        .iter()
        .enumerate()
        .filter(|(index, row)| !matches!(row, ModalRow::Pin) && Some(*index) != foot)
        .count()
}

/// The chrome at a given **scale**, and the settings it reads.
fn chrome_at(scale: f32) -> ChromeConfig {
    chrome_in(THEMES[0], scale)
}

/// The chrome at a given scale in a named **theme** .
fn chrome_in(theme: &str, scale: f32) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.theme", theme)
        .expect("the schema accepts a shipped theme");
    ChromeConfig::from_settings_with_scale(&settings, scale)
}

/// The **physical** size of a logical window at a scale.
fn physical(logical: (u32, u32), scale: f32) -> (u32, u32) {
    (
        (f64::from(logical.0) * f64::from(scale)).round() as u32,
        (f64::from(logical.1) * f64::from(scale)).round() as u32,
    )
}

/// The **title** of a panel, cut the way the painter cuts it.
///
/// The painter cuts the title to the room beside the close control, because a
/// name that runs under the button is a name with a button through it. The
/// title is the first thing a reader looks for, so a title that does not fit
/// is a defect the sweep looks for.
fn the_cut_title(
    geo: &chrome::PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    title: &str,
) -> String {
    chrome::modal_title_fit(geo, cfg, m, title).0
}

/// The **labels** of a panel's value rows, cut the way the painter cuts them.
///
/// A label is a **human name**, and a name that is cut to `Maximum
/// authentic…` says nothing about the control beside it — and the panel has
/// no tooltip to say the rest. The painter's own arithmetic is used here, so
/// a label the painter would draw whole is never reported as cut.
fn the_cut_labels(
    modal: &Modal,
    geo: &chrome::PanelGeometry,
    cfg: &ChromeConfig,
    m: &Measurer,
    l: &chrome::Layout,
) -> Vec<(usize, String, String)> {
    let mut cut = Vec::new();
    // A panel with **groups** is a **form**, and it has the form page's own
    // columns — the one label column and the one field width.
    let is_form = modal
        .rows
        .iter()
        .any(|row| matches!(row, ModalRow::Group(_)));
    let wrap = chrome::modal_wrap_width(l, cfg);
    let columns = chrome::input_label_columns(&modal.rows, m, wrap, cfg);
    let form_columns = if is_form {
        let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(cfg)).max(0.0);
        Some(emuterra_ui::form_page::form_columns(
            inner_w,
            emuterra_ui::form_page::form_label_column(&modal.rows, m, cfg),
            cfg,
        ))
    } else {
        None
    };
    for (index, row) in modal.rows.iter().enumerate() {
        let (key, label) = match row {
            ModalRow::Input { key, label, .. }
            | ModalRow::Secret { key, label, .. }
            | ModalRow::Select { key, label, .. } => (key.as_str(), label.as_str()),
            _ => continue,
        };
        let Some(band) = chrome::modal_row_band(geo, cfg, m, index) else {
            continue;
        };
        let kind = kind_for_key(key);
        let shown = match &form_columns {
            Some(columns) => {
                chrome::input_layout_in_popup(m, cfg, &band, kind, label, columns, columns.stacked)
                    .label
            }
            None => {
                chrome::input_layout_in_width_popup(
                    m,
                    cfg,
                    &band,
                    kind,
                    label,
                    columns[index],
                    None,
                )
                .label
            }
        };
        if shown != label {
            cut.push((index, label.to_string(), shown));
        }
    }
    cut
}

/// The measurements of one dialog in one window at one scale.
struct Measured {
    name: &'static str,
    geo: chrome::PanelGeometry,
    bands: Vec<(usize, chrome::Band)>,
    body_rows: usize,
    terminal: chrome::Band,
    /// The **title**, cut the way the painter cuts it — and the title itself.
    title: String,
    shown_title: String,
    /// The **labels** of the value rows, cut the way the painter cuts them,
    /// with the label they were cut from.
    cut_labels: Vec<(usize, String, String)>,
}

/// Measures every dialog of the inventory, in the window and at the scale.
fn measure_in(theme: &str, logical: (u32, u32), scale: f32) -> Vec<Measured> {
    let cfg = chrome_in(theme, scale);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(physical(logical, scale), &cfg);
    the_dialogs()
        .into_iter()
        .map(|(name, modal)| {
            let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
            let bands = modal
                .rows
                .iter()
                .enumerate()
                .filter_map(|(index, _row)| {
                    chrome::modal_row_band(&geo, &cfg, &m, index).map(|band| (index, band))
                })
                .collect();
            let body_rows = the_body_rows(&modal, geo.foot);
            let shown_title = the_cut_title(&geo, &cfg, &m, &modal.title);
            let cut_labels = the_cut_labels(&modal, &geo, &cfg, &m, &l);
            Measured {
                name,
                geo,
                bands,
                body_rows,
                terminal: l.terminal,
                title: modal.title.clone(),
                shown_title,
                cut_labels,
            }
        })
        .collect()
}

/// **No panel scrolls at the small window.**
///
/// At 1169 × 635 a panel shows its whole body,
/// and the panel does not say where it is (`rows 12–27 of 34`) — a note is the
/// panel's own admission that a row is out of reach.
#[test]
fn no_dialog_scrolls_at_a_small_window() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for size in SIZES {
        for (theme, scale) in cases() {
            for measured in measure_in(theme, size, scale) {
                assert_eq!(
                    measured.geo.visible, measured.body_rows,
                    "{} scrolls at {size:?} at scale {scale:.2}: {} of its {} body rows are drawn",
                    measured.name, measured.geo.visible, measured.body_rows
                );
                assert!(
                    measured.geo.foot_note.is_none(),
                    "{} says where it is at {size:?} at scale {scale:.2}: {:?}",
                    measured.name,
                    measured.geo.foot_note
                );
            }
        }
    }
}

/// **No panel leaves the window.**
///
/// Every row of the panel is inside the panel's own frame, and the panel is
/// inside the terminal band it is centred in — a row drawn over the sidebar
/// is a row over the list of hosts a person is reading.
#[test]
fn no_panel_leaves_the_window() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for size in SIZES {
        for (theme, scale) in cases() {
            for measured in measure_in(theme, size, scale) {
                let panel = measured.geo.band;
                assert!(
                    panel.x >= measured.terminal.x - 0.5
                        && panel.y >= measured.terminal.y - 0.5
                        && panel.x + panel.w <= measured.terminal.x + measured.terminal.w + 0.5
                        && panel.y + panel.h <= measured.terminal.y + measured.terminal.h + 0.5,
                    "{} leaves the window at {size:?} at scale {scale:.2}: the panel is {panel:?} in a band of {:?}",
                    measured.name,
                    measured.terminal
                );
                for (index, band) in &measured.bands {
                    assert!(
                        band.x >= panel.x - 0.5
                            && band.y >= panel.y - 0.5
                            && band.x + band.w <= panel.x + panel.w + 0.5
                            && band.y + band.h <= panel.y + panel.h + 0.5,
                        "{} draws row {index} outside its own panel at {size:?} at scale {scale:.2}: \
                         the row is {band:?} and the panel is {panel:?}",
                        measured.name
                    );
                }
            }
        }
    }
}

/// **No panel cuts its title.**
///
/// The title is the panel's own name and the first thing a reader looks for.
/// A title that does not fit is cut to `Connect to…` — and a panel has no
/// tooltip to say the rest of its name.
#[test]
fn no_panel_cuts_its_title() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for size in SIZES {
        for (theme, scale) in cases() {
            for measured in measure_in(theme, size, scale) {
                assert_eq!(
                    measured.shown_title, measured.title,
                    "{} cuts its title at {size:?} at scale {scale:.2}: {:?} is drawn as {:?}",
                    measured.name, measured.title, measured.shown_title
                );
            }
        }
    }
}

/// **No panel cuts the label of a control.**
///
/// A label is a human name, and `Maximum authentic…` says nothing about the
/// control beside it — and a panel has no tooltip to say the rest of the name.
#[test]
fn no_panel_cuts_the_label_of_a_control() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for size in SIZES {
        for (theme, scale) in cases() {
            for measured in measure_in(theme, size, scale) {
                for (index, label, shown) in &measured.cut_labels {
                    assert_eq!(
                        label, shown,
                        "{} cuts the label of row {index} at {size:?} at scale {scale:.2}: \
                         {label:?} is drawn as {shown:?}",
                        measured.name
                    );
                }
            }
        }
    }
}

/// **The guard has teeth.**
///
/// A guard that never fails proves nothing, so this test says what the sweep's
/// own rule says about a window that is **too small**: the panel **does**
/// scroll there, and the guard sees it. The rule is about the small window
/// (1169 × 635) and not about a window nobody opens.
#[test]
fn the_guard_notices_a_panel_that_does_not_fit() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    let cfg = chrome_at(1.0);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout((700, 480), &cfg);
    let modal = emuterra_ui::connect_dialog::modal(&Default::default());
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    let body_rows = the_body_rows(&modal, geo.foot);
    assert!(
        geo.visible < body_rows || geo.foot_note.is_some(),
        "the session form still fits in a 700 x 480 window: {} of its {body_rows} body rows are drawn",
        geo.visible
    );
}

/// **The host manager's column headers are not cut.**
///
/// The table's header names the columns, and a header drawn as `Impo…` names
/// no column at all — and a panel has no tooltip to say the rest of the word.
/// The columns of the table are the panel's own arithmetic
/// ([`emuterra_ui::chrome::choice_cell_layout`]), so the header is measured
/// with the same function the painter draws it with.
#[test]
fn the_host_manager_keeps_its_column_headers_whole() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    // Two hosts of the **demo** fixture: one the store already knows and one
    // it does not, both from a long path — the shape that decides the columns'
    // widths.
    let rows = vec![
        emuterra_ui::hosts_page::HostRow {
            alias: "Demo node".into(),
            source: emuterra_ui::hosts_page::RowSource::Config {
                file: "C:/Temp/emuterra-nvs/.work/manage-hosts/ssh_config".into(),
                line: 3,
            },
            group: Some("Demo hosts/Edge".into()),
            user: "demo".into(),
            hostname: "192.0.2.44".into(),
            port: 22,
            imported: true,
        },
        emuterra_ui::hosts_page::HostRow {
            alias: "example.invalid".into(),
            source: emuterra_ui::hosts_page::RowSource::Config {
                file: "C:/Temp/emuterra-nvs/.work/manage-hosts/ssh_config".into(),
                line: 7,
            },
            group: None,
            user: "demo".into(),
            hostname: "192.0.2.44".into(),
            port: 22,
            imported: false,
        },
    ];
    let page = emuterra_ui::hosts_page::HostsPage::new(rows);

    let cfg = chrome_at(1.0);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout((1169, 635), &cfg);

    // The columns' widths — the painter's own arithmetic, so the
    // measurement cannot disagree with the picture.
    let header = emuterra_ui::hosts_page::HostRow::header().to_vec();
    let lines: Vec<emuterra_ui::chrome::TableLine> = page
        .visible()
        .iter()
        .map(|row| emuterra_ui::chrome::TableLine::Row {
            cells: row.cells().to_vec(),
            hit: emuterra_ui::chrome::Hit::HostsRow(0),
        })
        .collect();
    let band = emuterra_ui::chrome::Band {
        x: l.terminal.x,
        y: l.terminal.y,
        w: l.terminal.w,
        h: 28.0,
    };
    let room = band.w.max(0.0);
    let layout = emuterra_ui::chrome::TablePageLayout {
        page: band,
        title: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: band.w,
            h: 20.0,
        },
        close: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 20.0,
            h: 20.0,
        },
        field: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_well: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_icon: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        field_text: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        },
        header: band,
        rows: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 28.0,
            w: band.w,
            h: 572.0,
        },
        lines: Vec::new(),
        foot: emuterra_ui::chrome::Band {
            x: 0.0,
            y: 600.0,
            w: band.w,
            h: 0.0,
        },
        foot_buttons: Vec::new(),
        visible: lines.len(),
        total: lines.len(),
        scroll: 0,
    };
    let view = emuterra_ui::chrome::TablePageView {
        title: "Hosts",
        field: None,
        header: &header,
        lines: &lines,
        selected: None,
        rows_have_the_keyboard: true,
        foot: &[],
        layout: &layout,
        empty: None,
    };
    let widths = emuterra_ui::chrome::table_column_widths(&view, &m, room);

    for (i, cell) in header.iter().enumerate() {
        assert!(
            m.width(cell) <= widths[i],
            "the host manager cuts its column header {cell:?} to {:.1} px at 1169x635: \
             the word is {:.1} px wide",
            widths[i],
            m.width(cell)
        );
    }
}

/// **No two rows of a panel share a line of pixels.**
///
/// The rows are drawn one under the other, and a row that starts before the
/// row above it ends is a row drawn over a row — the defect a picture shows
/// as two texts on one line.
#[test]
fn no_two_rows_of_a_panel_overlap() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));

    for size in SIZES {
        for (theme, scale) in cases() {
            for measured in measure_in(theme, size, scale) {
                let mut previous: Option<(usize, chrome::Band)> = None;
                for (index, band) in &measured.bands {
                    // The **trailing** button row shares the row above it - the
                    // *Browse...* at the end of the identity file's row - so it
                    // is the same line and not a row over a row.
                    let trailing = chrome::is_trailing_row(&measured.geo.rows[*index]);
                    if let Some((above, above_band)) = previous {
                        if trailing {
                            previous = Some((*index, *band));
                            continue;
                        }
                        assert!(
                            band.y >= above_band.y + above_band.h - 0.5,
                            "{} draws row {index} over row {above} at {size:?} at scale {scale:.2}: \
                             {band:?} over {above_band:?}",
                            measured.name
                        );
                    }
                    previous = Some((*index, *band));
                }
            }
        }
    }
}

// ── every message is a sentence ────────────────────────────────────

/// Whether a string reads as prose (at least two words and a lowercase letter)
/// rather than a name, a fact or a code sample.
fn looks_like_prose(text: &str) -> bool {
    let t = text.trim();
    t.contains(' ') && t.chars().any(|c| c.is_lowercase())
}

/// Why `text` is not a sentence with a capital and a full stop, when it reads
/// as prose at all.
fn sentence_problem(text: &str) -> Option<String> {
    let t = text.trim();
    if !looks_like_prose(t) {
        return None;
    }
    let first = t.chars().next()?;
    let last = t.chars().last()?;
    let starts = first.is_uppercase()
        || first.is_ascii_digit()
        || matches!(first, '«' | '“' | '"' | '\'' | '(');
    let ends = matches!(last, '.' | '!' | '?' | '…' | ':' | ')');
    if starts && ends {
        None
    } else {
        Some(format!("{text:?}"))
    }
}

fn message_strings_with(rows: &[ModalRow], out: &mut Vec<String>, prose_rows: bool) {
    for row in rows {
        match row {
            ModalRow::Text(text) if prose_rows => out.push(text.clone()),
            ModalRow::Help(text) => out.push(text.clone()),
            ModalRow::InfoBar { text, .. } | ModalRow::Status { text, .. } => {
                out.push(text.clone());
            }
            ModalRow::Disclosure { content, .. } => {
                out.extend(content.iter().cloned());
            }
            ModalRow::Expander { rows: inner, .. } => message_strings_with(inner, out, prose_rows),
            _ => {}
        }
    }
}

/// Whether a dialog's `Text` rows are its own words (`true`) or arbitrary
/// content it was handed (a crash report, the command an AI suggested).
fn text_rows_are_messages(name: &str) -> bool {
    !matches!(name, "the crash report" | "the AI suggestion")
}

/// Every message of a dialog is a sentence with a capital and a full
/// stop, and the foot's status text too — in both catalogues.
#[test]
fn every_dialog_message_is_a_sentence_in_both_languages() {
    let _language = super::language::hold();
    let mut failures = Vec::new();
    for lang in ["en", "sr-Latn"] {
        let _installed = _language.install(Translator::for_language(lang));
        for (name, modal) in the_dialogs() {
            let mut strings = Vec::new();
            if let Some(status) = &modal.footer_status {
                strings.push(status.clone());
            }
            message_strings_with(&modal.rows, &mut strings, text_rows_are_messages(name));
            for text in strings {
                if let Some(problem) = sentence_problem(&text) {
                    failures.push(format!("{name} [{lang}]: {problem}"));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} dialog messages are not a sentence:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ── Serbian dialog sentences are formal ─────────────────────────────

/// The short imperative forms a Serbian **button** may carry; a dialog
/// sentence (title, message, help) addresses the person formally instead.
const INFORMAL_IMPERATIVES: &[&str] = &[
    "Proveri",
    "Unesi",
    "Izaberi",
    "Otvori",
    "Pritisni",
    "Sačuvaj",
    "Obriši",
    "Dodaj",
    "Ukloni",
    "Vrati",
    "Postavi",
    "Promeni",
    "Zatvori",
    "Označi",
    "Poveri",
    "Poveži",
    "Isprobaj",
    "Klikni",
    "Prevuci",
    "Pusti",
    "Sačekaj",
    "Nemoj",
    "Nalepi",
    "Pošalji",
    "Prikaži",
    "Sakrij",
    "Kopiraj",
    "Preuzmi",
    "Otpremi",
    "Primeni",
    "Poništi",
    "Nastavi",
    "Prekini",
    "Uklopi",
    "Uvezi",
    "Izvezi",
    "Napravi",
    "Generiši",
    "Prebaci",
    "Pomeri",
    "Kreiraj",
    "Očisti",
    "Zapamti",
    "Zaboravi",
    "Otkucaj",
    "Upiši",
    "Ponovi",
    "Zameni",
    "Instaliraj",
    "Snimi",
    "Sinhronizuj",
    "Uredi",
    "Pregledaj",
    "Izmeni",
    "Pronađi",
    "Prepiši",
    "Odbaci",
    "Preskoči",
    "Zaustavi",
    "Pokreni",
    "Otključaj",
];

const INFORMAL_PRONOUNS: &[&str] = &[
    "tebe",
    "tebi",
    "možeš",
    "želiš",
    "trebaš",
    "imaš",
    "nemaš",
    "vidiš",
    "znaš",
    "smeš",
    "moraš",
    "hoćeš",
    "biraš",
    "ćeš",
    "veruješ",
    "pritisneš",
    "umeš",
];

fn informal_problem(text: &str) -> Option<String> {
    let clean = text.trim();
    for chunk in clean.split(['.', '!', '?', '—', ';', '\n']) {
        let raw = chunk.trim();
        // A quoted button name (*„Sačuvaj kao nacrt“ piše …*) is a label, not
        // the sentence's own verb.
        if raw.starts_with(['„', '"', '\'', '«']) {
            continue;
        }
        let chunk = raw.trim_start_matches('(');
        if let Some(word) = chunk.split_whitespace().next() {
            let alpha: String = word.chars().filter(|c| c.is_alphabetic()).collect();
            if INFORMAL_IMPERATIVES.contains(&alpha.as_str()) {
                return Some(format!("{text:?} opens with the informal `{alpha}`"));
            }
        }
    }
    for word in clean.split(|c: char| !c.is_alphabetic()) {
        if word.is_empty() {
            continue;
        }
        let lower = word.to_lowercase();
        if lower.starts_with("tvoj") || INFORMAL_PRONOUNS.contains(&lower.as_str()) {
            return Some(format!(
                "{text:?} addresses the person informally (`{word}`)"
            ));
        }
        if lower.ends_with('š')
            && !matches!(
                lower.as_str(),
                "još" | "vaš" | "naš" | "vaša" | "naša" | "vaše" | "naše" | "vašim" | "našim"
            )
        {
            return Some(format!(
                "{text:?} uses the singular second person (`{word}`)"
            ));
        }
    }
    None
}

/// Every Serbian dialog sentence addresses the person formally.
#[test]
fn every_dialog_sentence_addresses_the_person_formally() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    let mut failures = Vec::new();
    for (name, modal) in audit_panels() {
        let mut strings = vec![modal.title.clone()];
        if let Some(status) = &modal.footer_status {
            strings.push(status.clone());
        }
        message_strings_with(&modal.rows, &mut strings, text_rows_are_messages(name));
        for text in strings {
            if let Some(problem) = informal_problem(&text) {
                failures.push(format!("{name}: {problem}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} Serbian dialog strings are informal:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ── the automatic audit over every panel builder ─────────────────────

/// The panels the dialog audit measures: the sweep's own inventory plus the
/// builders that live outside it (file operations, presets, remote keys, the
/// host picker, the diff, the status details, the conflict question, rotate,
/// key batch and the Edit session's five sections).
fn audit_panels() -> Vec<(&'static str, Modal)> {
    let mut panels = the_dialogs();
    let add = |panels: &mut Vec<(&'static str, Modal)>, name: &'static str, modal: Modal| {
        panels.push((name, modal));
    };

    // The host-key variants without a store / without "Connect anyway".
    let mut no_store = unknown_request();
    if let PromptRequest::HostKeyUnknown { can_store, .. } = &mut no_store {
        *can_store = false;
    }
    add(
        &mut panels,
        "the unknown host key (no store)",
        emuterra_ui::host_key_dialog::unknown_dialog(2, &no_store),
    );
    let mut no_anyway = changed_request();
    if let PromptRequest::HostKeyChanged {
        connect_anyway_allowed,
        ..
    } = &mut no_anyway
    {
        *connect_anyway_allowed = false;
    }
    add(
        &mut panels,
        "the changed host key (no anyway)",
        emuterra_ui::host_key_dialog::changed_dialog(2, &no_anyway),
    );

    // The file operations: every small form and the delete with many names.
    add(
        &mut panels,
        "the rename form",
        emuterra_ui::file_ops_dialog::rename_panel("report.txt"),
    );
    add(
        &mut panels,
        "the move form",
        emuterra_ui::file_ops_dialog::move_panel("/srv/logs/report.txt"),
    );
    add(
        &mut panels,
        "the duplicate form",
        emuterra_ui::file_ops_dialog::duplicate_panel("report copy.txt"),
    );
    add(
        &mut panels,
        "the filter form",
        emuterra_ui::file_ops_dialog::filter_panel("txt"),
    );
    add(
        &mut panels,
        "the delete form",
        emuterra_ui::file_ops_dialog::delete_panel(&[
            "report.txt".to_string(),
            "notes.txt".to_string(),
            "draft.md".to_string(),
        ]),
    );
    add(
        &mut panels,
        "the delete form (12 names)",
        emuterra_ui::file_ops_dialog::delete_panel(
            &(1..=12)
                .map(|i| format!("/srv/log/file-{i}.txt"))
                .collect::<Vec<_>>(),
        ),
    );
    add(
        &mut panels,
        "the chmod form",
        emuterra_ui::file_ops_dialog::chmod_panel(
            "/srv/logs/report.txt",
            &emuterra_ui::file_ops_dialog::ChmodState::new(0o644, false),
        ),
    );
    add(
        &mut panels,
        "the properties form",
        emuterra_ui::file_ops_dialog::properties_panel(&emuterra_ui::file_ops_dialog::Properties {
            name: "report.txt".to_string(),
            kind: "file".to_string(),
            owner: Some("1000:1000".to_string()),
            size: 2048,
            modified: Some(1_700_000_000),
            mode: Some(0o100644),
        }),
    );

    // The presets, the clipboard, the syntax editor and the import with hosts.
    add(
        &mut panels,
        "the new-host form",
        emuterra_ui::preset_dialog::NewHostDialog::new(vec!["web".into()], Some("web".into()))
            .modal(),
    );
    add(
        &mut panels,
        "the saved host (taken names)",
        emuterra_ui::preset_dialog::SavePresetDialog::new("web-1", vec!["base".into()]).modal(),
    );
    add(
        &mut panels,
        "the clipboard question",
        emuterra_ui::osc52::modal(&emuterra_termcore::osc52::Osc52Request {
            selection: emuterra_termcore::osc52::Osc52Selection::Clipboard,
            payload_len: 12,
            data: Some(b"hello world\n".to_vec()),
        }),
    );
    add(
        &mut panels,
        "the syntax editor",
        emuterra_ui::syntax_editor::editor(std::path::Path::new("."), "custom-1"),
    );
    let import_candidates = || -> Vec<emuterra_session::import::Candidate> {
        vec![emuterra_session::import::Candidate {
            alias: "web-1".to_string(),
            file: std::path::PathBuf::from("/nonexistent/ssh_config"),
            line: 1,
            group: Some("WEB".to_string()),
            user: "root".to_string(),
            hostname: "192.0.2.10".to_string(),
            port: 2222,
            imported: false,
            identity_file: None,
            note: String::new(),
        }]
    };
    add(
        &mut panels,
        "the import checklist (hosts)",
        emuterra_ui::import_dialog::ImportDialog::new(&import_candidates()).modal(),
    );

    // The updates' other rows and the tree's prompts.
    add(
        &mut panels,
        "the update licences",
        Modal::new(
            "Licences",
            emuterra_ui::update_panel::licences_rows(Some("/tmp/NOTICE"), 3, 1),
        ),
    );
    add(
        &mut panels,
        "the tree name prompt",
        emuterra_ui::tree_menu::name_modal("New host", "Host", "web-1"),
    );
    add(
        &mut panels,
        "the tree rename-tab prompt",
        emuterra_ui::tree_menu::rename_tab_modal("Rename tab", "web-1"),
    );
    add(
        &mut panels,
        "the tree confirm prompt",
        emuterra_ui::tree_menu::confirm_modal(
            "Delete host \"web-1\"?",
            "The bookmark and its settings will be deleted.",
            "Delete",
        ),
    );

    // The sync panel and the macro/key-batch editors.
    add(
        &mut panels,
        "the sync panel",
        emuterra_ui::sync_dialog::SyncPanel::new(
            "/srv/a",
            "/srv/b",
            emuterra_transfer::verify::ChecksumAlgo::Blake3,
            true,
        )
        .modal()
        .clone(),
    );
    add(
        &mut panels,
        "the macro steps",
        emuterra_ui::macro_steps::StepEditor::new(
            "web-1",
            vec![
                emuterra_session::macros::Step::Keys(b"ls -la\n".to_vec()),
                emuterra_session::macros::Step::Sleep(500),
                emuterra_session::macros::Step::WaitFor {
                    text: "ready".into(),
                    timeout_ms: Some(2_000),
                },
                emuterra_session::macros::Step::Call("other".into()),
                emuterra_session::macros::Step::Folder {
                    name: "group".into(),
                    steps: Vec::new(),
                },
            ],
        )
        .modal(),
    );
    add(
        &mut panels,
        "the key batch",
        emuterra_ui::key_batch_dialog::KeyBatch::from_status(
            emuterra_core::key_scope::FolderStatus {
                path: "/srv/WEB".to_string(),
                target: emuterra_core::key_scope::KeyTarget::Folder("/srv/WEB".to_string()),
                key: None,
                members: vec![emuterra_core::key_scope::FolderMember {
                    name: "web-1".to_string(),
                    alias: "web-1".to_string(),
                    identity: None,
                    state: emuterra_core::key_scope::MemberState::NotDone,
                    operation: emuterra_core::key_scope::Operation::Install,
                }],
            },
        )
        .modal(),
    );

    // The server keys views and the folder flow.
    for (which, name) in [
        ("list", "the server keys list"),
        ("error", "the server keys error"),
        ("add", "the server keys add"),
        ("add-advanced", "the server keys add (advanced)"),
        ("confirm", "the server keys confirm"),
    ] {
        add(
            &mut panels,
            name,
            emuterra_ui::remote_keys_dialog::HostDialog::for_capture(which).modal(),
        );
    }
    add(
        &mut panels,
        "the folder keys flow",
        emuterra_ui::remote_keys_dialog::FolderDialog::for_capture().modal(),
    );
    let mut folder_setup = emuterra_ui::remote_keys_dialog::FolderDialog::for_capture();
    folder_setup.back();
    add(
        &mut panels,
        "the folder keys flow (setup)",
        folder_setup.modal(),
    );

    // The host picker, the diff, the status details, the agent activity and
    // the conflict question.
    add(
        &mut panels,
        "the host picker",
        emuterra_ui::host_picker::HostPicker::new(vec![
            emuterra_ui::host_picker::PickerHost::new("web-1", "PROD"),
            emuterra_ui::host_picker::PickerHost::new("db-1", ""),
        ])
        .modal(),
    );
    add(
        &mut panels,
        "the text diff",
        emuterra_ui::diff_view::diff_panel(
            "a.txt",
            "b.txt",
            &emuterra_transfer::textdiff::DiffOutcome::Text(Vec::new()),
        ),
    );
    add(
        &mut panels,
        "the status details (one note)",
        emuterra_ui::status_details::modal(&[emuterra_ui::status_details::StatusNote {
            text: "The host could not be reached.".into(),
            at_ms: 12_000,
        }]),
    );
    add(
        &mut panels,
        "the agent activity",
        emuterra_ui::mcp_activity::ActivityLog::new().modal(),
    );
    add(
        &mut panels,
        "the conflict question",
        emuterra_ui::conflict_dialog::modal(&emuterra_ui::conflict_dialog::Facts {
            name: "report.txt".into(),
            existing: "2.0 MB · 2026-12-01".into(),
            incoming: "1.1 MB · 2026-12-02".into(),
            remaining: 3,
            can_resume: false,
        }),
    );

    // The key rotation setup and the tunnel delete question.
    add(
        &mut panels,
        "the rotation setup",
        emuterra_ui::rotate_dialog::setup_modal(&emuterra_ui::rotate_dialog::HostKeyFacts {
            name: "web-1".into(),
            alias: "web-1".into(),
            identity: None,
            operation: emuterra_core::key_scope::Operation::Install,
            folder: Some("PROD".into()),
            default_target: emuterra_core::key_scope::KeyTarget::Own,
            key_type: Default::default(),
        }),
    );
    add(
        &mut panels,
        "the tunnel delete question",
        emuterra_ui::tunnel_form::TunnelQuestion::Delete {
            id: emuterra_tunnels::TunnelId(1),
            name: "db-tunnel".into(),
            running: false,
        }
        .modal(),
    );

    add(
        &mut panels,
        "the AI suggestion (edit)",
        emuterra_ui::ai_panel::edit_modal(&emuterra_ui::ai_panel::Suggestion {
            command: "uname -a".into(),
            reason: "the host's kernel".into(),
            changes_system: false,
            origin: None,
        }),
    );
    add(
        &mut panels,
        "the update confirmation",
        Modal::new(
            "Install the update?",
            emuterra_ui::update_panel::confirmation_rows("1.2.3"),
        ),
    );
    add(
        &mut panels,
        "the typed-ssh offer",
        emuterra_ui::typed_ssh_offer::offer_modal("web-1", true),
    );
    add(
        &mut panels,
        "the rotation in progress",
        emuterra_ui::rotate_dialog::RotationState::new("web-1").modal(),
    );
    let folder_source = emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: std::path::PathBuf::from("/nonexistent/ssh_config"),
        bookmarks: std::path::PathBuf::from("/nonexistent/bookmarks.toml"),
        settings_path: None,
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            policy: emuterra_core::password::PasswordPolicy::Ask,
            cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                std::time::Duration::from_secs(0),
            )),
        },
    };
    add(
        &mut panels,
        "the folder key question",
        emuterra_ui::folder_key_dialog::modal("/srv/WEB", &folder_source, None),
    );

    // The Edit session sheet and the host-details panel as the window builds
    // them: every section of the sheet, with the section's own rows.
    if let Ok(dir) = tempfile::tempdir() {
        std::fs::write(
            dir.path().join("config"),
            "Host web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n",
        )
        .expect("the ssh config");
        std::fs::write(
            dir.path().join("bookmarks.toml"),
            "[[bookmark]]\nname = \"web-1\"\nhostname = \"192.0.2.11\"\nport = 2222\n\
             user = \"deploy\"\nauth = { mode = \"ask\", remember = true }\n\
             legacy_algorithms = true\nidentity_file = \"~/.ssh/id_ed25519\"\n\
             note = \"\"\ntags = []\ntunnels = []\n",
        )
        .expect("the bookmarks");
        let settings = Settings::default();
        let app = emuterra_ui::TerminalApp::with_session(
            "d12-audit",
            emuterra_ui::session::Session::placeholder(80, 24),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(a_font()),
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
            0,
            ChromeConfig::from_settings(&settings),
        );
        let mut app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
            ssh_config: dir.path().join("config"),
            bookmarks: dir.path().join("bookmarks.toml"),
            settings_path: Some(dir.path().join("settings.toml")),
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
            agent: None,
            reveal_s: 30,
            clipboard_clear_s: 60,
            clock: std::sync::Arc::new(TestClock::new()),
        });
        app.set_dialog_windows(true);
        assert!(app.open_host_details("web-1"), "the sheet opens");
        if let Some(DialogRequest::Open(view)) = app.take_dialog_requests().into_iter().next() {
            let mut base = view.modal;
            let nav = base
                .rows
                .iter()
                .position(|row| matches!(row, ModalRow::Nav { .. }))
                .expect("the navigation list");
            let sections = match &base.rows[nav] {
                ModalRow::Nav { items, .. } => items.len(),
                _ => unreachable!(),
            };
            add(&mut panels, "the edit session (Basic)", base.clone());
            for section in 1..sections {
                assert!(app.sheet_nav_click(nav, section), "section {section}");
                let mut modal = base.clone();
                modal.rows = app.modal_rows().to_vec();
                let name = [
                    "the edit session (Advanced)",
                    "the edit session (Terminal)",
                    "the edit session (Keys)",
                    "the edit session (Note)",
                ][section - 1];
                add(&mut panels, name, modal);
            }
            base.rows = app.modal_rows().to_vec();
        }
        if let Some(panel) = app.host_panel() {
            add(&mut panels, "the host details panel", panel.modal());
        }
    }

    panels
}

fn audit_facts<'a>(
    modal: &'a Modal,
    title: &'a str,
    kind: emuterra_ui::modal::PanelKind,
    icon: emuterra_ui::icons::IconId,
) -> chrome::DialogFacts<'a> {
    chrome::DialogFacts {
        modal,
        icon,
        scroll: 0.0,
        help_visible: true,
        kind,
        title,
    }
}

fn audit_critical_source_strings(rows: &[ModalRow], out: &mut Vec<String>) {
    use emuterra_ui::modal::ModalRow as R;
    for row in rows {
        match row {
            R::Code(t)
            | R::Heading(t)
            | R::Group(t)
            | R::Status { text: t, .. }
            | R::InfoBar { text: t, .. } => out.push(t.clone()),
            R::ColumnHeader(t) => {
                out.extend(
                    t.split(emuterra_ui::modal::CELL_SEPARATOR)
                        .map(str::to_string),
                );
            }
            R::Expander {
                title,
                summary,
                rows: inner,
                ..
            } => {
                out.push(title.clone());
                out.push(summary.clone());
                audit_critical_source_strings(inner, out);
            }
            R::Disclosure { label, .. } => out.push(label.clone()),
            R::Labelled { label, value } => {
                out.push(label.clone());
                out.push(value.clone());
            }
            R::Input { label, .. } | R::Secret { label, .. } | R::Tags { label, .. } => {
                out.push(label.clone())
            }
            R::Select { label, options, .. } => {
                out.push(label.clone());
                out.extend(options.iter().map(|o| o.label.clone()));
            }
            R::Choice { label, .. } | R::ChoiceColumn { label, .. } => {
                if label.contains(emuterra_ui::modal::CELL_SEPARATOR) {
                    // A table row: every cell but the last (comment/path gives
                    // way first) is a fact and must stay whole.
                    let cells: Vec<&str> =
                        label.split(emuterra_ui::modal::CELL_SEPARATOR).collect();
                    if cells.len() > 1 {
                        out.extend(cells[..cells.len() - 1].iter().map(|c| c.to_string()));
                    }
                } else {
                    out.push(label.clone());
                }
            }
            R::GroupAction { heading, label, .. } => {
                out.push(heading.clone());
                out.push(label.clone());
            }
            R::Link { label, .. } => out.push(label.clone()),
            R::Buttons { buttons, .. } => out.extend(buttons.iter().map(|b| b.label.clone())),
            R::Nav { items, .. } => out.extend(items.iter().cloned()),
            R::Steps { labels, .. } => out.extend(labels.iter().cloned()),
            R::Tabs {
                labels,
                legend,
                pages,
                ..
            } => {
                out.extend(labels.iter().cloned());
                out.push(legend.clone());
                for page in pages {
                    audit_critical_source_strings(page, out);
                }
            }
            R::List { .. } | R::Text(_) | R::Help(_) | R::Nested(_) | R::Detail(_) | R::Pin => {}
        }
    }
}

fn audit_sources(modal: &Modal) -> Vec<String> {
    let mut out = vec![modal.title.clone()];
    if let Some(status) = &modal.footer_status {
        out.push(status.clone());
    }
    audit_critical_source_strings(&modal.rows, &mut out);
    out
}

fn audit_paint(
    modal: &Modal,
    cfg: &ChromeConfig,
    m: &Measurer,
    client: chrome::Band,
    kind: emuterra_ui::modal::PanelKind,
) -> emuterra_termgpu::pipeline::Chrome {
    use emuterra_ui::chrome::DialogInteraction;
    let facts = audit_facts(modal, &modal.title, kind, emuterra_ui::icons::IconId(""));
    let mut out = emuterra_termgpu::pipeline::Chrome::plain([0.0; 4], 8.0, 16.0, 400, 200);
    out.size = (client.w, client.h);
    chrome::paint_dialog(
        m,
        &mut out,
        cfg,
        client,
        &facts,
        &DialogInteraction::default(),
        &mut emuterra_ui::icons::no_icons(),
    );
    out
}

fn audit_targets_outside(
    modal: &Modal,
    cfg: &ChromeConfig,
    m: &Measurer,
    client: chrome::Band,
    kind: emuterra_ui::modal::PanelKind,
) -> Vec<String> {
    let facts = audit_facts(modal, &modal.title, kind, emuterra_ui::icons::IconId(""));
    let mut hits = chrome::HitMap::blank(0.0, client);
    chrome::hit_dialog(m, cfg, &facts, client, &mut hits);
    let mut out = Vec::new();
    for spot in &hits.modal_buttons {
        let b = spot.band;
        if b.x < -0.5 || b.y < -0.5 || b.x + b.w > client.w + 0.5 || b.y + b.h > client.h + 0.5 {
            out.push(format!("{:?} at {:?} leaves {:?}", spot.hit, b, client));
        }
    }
    out
}

fn audit_labels_outside(
    painted: &emuterra_termgpu::pipeline::Chrome,
    m: &Measurer,
    client: chrome::Band,
) -> Vec<String> {
    let mut out = Vec::new();
    for label in &painted.labels {
        let width = m.width(&label.text);
        if label.x < -0.5
            || label.y < -0.5
            || label.x + width > client.w + 0.5
            || label.y > client.h + 24.0
        {
            out.push(format!(
                "{:?} at ({}, {}) leaves {:?}",
                label.text, label.x, label.y, client
            ));
        }
    }
    out
}

fn audit_ellipsized(
    painted: &emuterra_termgpu::pipeline::Chrome,
    sources: &[String],
) -> Vec<String> {
    painted
        .labels
        .iter()
        .filter(|label| label.text.ends_with('…'))
        .filter(|label| {
            if sources.iter().any(|source| source == &label.text) {
                return false;
            }
            let stem = label.text.trim_end_matches('…');
            // A cut label, button, header or fact: a critical source starts
            // with the drawn stem and is longer than the drawn text.
            sources.iter().any(|source| source.starts_with(stem))
        })
        .map(|label| format!("{:?} is cut", label.text))
        .collect()
}

/// The automatic audit over every panel builder, in English and Serbian
/// at 100 % and 150 % scale:
///
/// * at the natural size no label, button, header or fact is cut with an
///   ellipsis, and nothing scrolls except the lists and long text the panel
///   itself grows;
/// * at the minimum size every control is inside the client;
/// * at an enlarged (1.5×) client no control or label floats outside it.
///
/// The table is printed for the evidence file: panel, kind, natural size,
/// minimum and whether it is resizable.
#[test]
fn the_dialog_audit() {
    let _language = super::language::hold();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let mut failures = Vec::new();
    let mut table: Vec<(&str, Vec<String>)> = vec![
        ("English, scale 1.0", Vec::new()),
        ("Serbian (sr-Latn), scale 1.0", Vec::new()),
    ];
    for lang in ["en", "sr-Latn"] {
        let _installed = _language.install(Translator::for_language(lang));
        for scale in [1.0f32, 1.5] {
            let mut settings = Settings::default();
            settings
                .set("ui.theme", "emuterra-dark")
                .expect("the default theme");
            let cfg = ChromeConfig::from_settings_with_scale(&settings, scale);
            let m = Measurer::new(&font, cfg.font_px);
            for (name, modal) in audit_panels() {
                let kind = modal.kind();
                let facts = audit_facts(&modal, &modal.title, kind, emuterra_ui::icons::IconId(""));
                let sizes = chrome::dialog_sizes(&m, &cfg, &facts, None);
                let (nat_w, nat_h) = sizes.natural;
                let (min_w, min_h) = sizes.min;
                if (scale - 1.0).abs() < 0.01 {
                    let min = if kind == emuterra_ui::modal::PanelKind::Palette {
                        "— (popup)".to_string()
                    } else {
                        format!("{} × {}", min_w.round(), min_h.round())
                    };
                    let row = format!(
                        "| {name} | {kind:?} | {} × {} | {min} | {} |",
                        nat_w.round(),
                        nat_h.round(),
                        if modal.is_resizable() { "yes" } else { "no" }
                    );
                    let slot = if lang == "en" { 0 } else { 1 };
                    table[slot].1.push(row);
                }
                // Palettes are in-window popups, not dialog windows: listed
                // for completeness, they have no window minimum.
                if kind == emuterra_ui::modal::PanelKind::Palette {
                    continue;
                }

                // The natural size: no cut labels, no scroll note, every row drawn.
                let nat_client = chrome::Band {
                    x: 0.0,
                    y: 0.0,
                    w: nat_w,
                    h: nat_h,
                };
                let painted = audit_paint(&modal, &cfg, &m, nat_client, kind);
                let sources = audit_sources(&modal);
                for cut in audit_ellipsized(&painted, &sources) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} natural {}x{}: {cut}",
                        nat_w.round(),
                        nat_h.round()
                    ));
                }
                let l = chrome::dialog_layout(nat_client);
                let geo = chrome::with_dialog_frame(
                    chrome::PanelFrame::Window { client: nat_client },
                    kind,
                    || chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None),
                );
                let foot = geo.foot;
                let body = the_body_rows(&modal, foot);
                if geo.visible != body || geo.foot_note.is_some() {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} natural {}x{} scrolls: {} of {} rows, note {:?}",
                        nat_w.round(),
                        nat_h.round(),
                        geo.visible,
                        body,
                        geo.foot_note
                    ));
                }
                for outside in audit_labels_outside(&painted, &m, nat_client) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} natural {}x{}: {outside}",
                        nat_w.round(),
                        nat_h.round()
                    ));
                }
                for outside in audit_targets_outside(&modal, &cfg, &m, nat_client, kind) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} natural {}x{}: {outside}",
                        nat_w.round(),
                        nat_h.round()
                    ));
                }

                // The minimum: every control inside the client.
                let min_client = chrome::Band {
                    x: 0.0,
                    y: 0.0,
                    w: min_w,
                    h: min_h,
                };
                for outside in audit_targets_outside(&modal, &cfg, &m, min_client, kind) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} minimum {}x{}: {outside}",
                        min_w.round(),
                        min_h.round()
                    ));
                }

                // An enlarged client (1.5× the natural size): no control or
                // label floats outside it.
                let big_client = chrome::Band {
                    x: 0.0,
                    y: 0.0,
                    w: (nat_w * 1.5).ceil(),
                    h: (nat_h * 1.5).ceil(),
                };
                let big = audit_paint(&modal, &cfg, &m, big_client, kind);
                for outside in audit_labels_outside(&big, &m, big_client) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} enlarged {}x{}: {outside}",
                        big_client.w, big_client.h
                    ));
                }
                for outside in audit_targets_outside(&modal, &cfg, &m, big_client, kind) {
                    failures.push(format!(
                        "[{lang} @{scale}] {name} enlarged {}x{}: {outside}",
                        big_client.w, big_client.h
                    ));
                }
            }
        }
    }
    println!("D12_AUDIT_TABLE_BEGIN");
    for (heading, rows) in &table {
        println!("## Table ({heading})");
        println!();
        println!("| Panel | Kind | Natural | Minimum | Resizable |");
        println!("|---|---|---|---|---|");
        for line in rows {
            println!("{line}");
        }
        println!();
    }
    println!("D12_AUDIT_TABLE_END");
    assert!(
        failures.is_empty(),
        "{} dialog audit misses:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ── B3: Serbian titles are noun phrases and action labels short imperatives ─

/// The formal imperatives a Serbian **sentence** uses. A window title must be a
/// noun phrase (or a question), and a button, checkbox or menu row is the short
/// imperative instead ("Sačuvaj", "Zapamti lozinku").
const FORMAL_IMPERATIVES: &[&str] = &[
    "Dodajte",
    "Unesite",
    "Izaberite",
    "Uklonite",
    "Prihvatite",
    "Zapamtite",
    "Proverite",
    "Povežite",
    "Sačuvajte",
    "Otvorite",
    "Pritisnite",
    "Koristite",
    "Nemojte",
    "Ostavite",
    "Izmenite",
    "Potvrdite",
    "Ponovite",
    "Uverite",
    "Sačekajte",
    "Vratite",
    "Zatvorite",
    "Obrišite",
    "Promenite",
    "Kopirajte",
    "Nalepite",
    "Preuzmite",
    "Otkažite",
    "Pošaljite",
    "Isprobajte",
    "Označite",
    "Učitajte",
    "Izvezite",
    "Uvezite",
    "Pokrenite",
    "Zaustavite",
    "Prikažite",
    "Sakrijte",
    "Prebacite",
    "Pomerite",
    "Kreirajte",
    "Očistite",
    "Zaboravite",
    "Otključajte",
    "Pregledajte",
    "Pronađite",
    "Prepišite",
    "Odbacite",
    "Preskočite",
    "Instalirajte",
    "Snimite",
    "Sinhronizujte",
    "Uredite",
    "Duplirajte",
    "Preimenujte",
    "Premestite",
    "Napravite",
    "Filtrirajte",
    "Primenite",
    "Zamenite",
    "Ograničite",
    "Odgovorite",
];

/// The short imperative verbs a title could start with by mistake.
const ANY_IMPERATIVE: &[&str] = &[
    "Proveri",
    "Unesi",
    "Izaberi",
    "Otvori",
    "Pritisni",
    "Sačuvaj",
    "Obriši",
    "Dodaj",
    "Ukloni",
    "Vrati",
    "Postavi",
    "Promeni",
    "Zatvori",
    "Označi",
    "Poveri",
    "Poveži",
    "Isprobaj",
    "Klikni",
    "Prevuci",
    "Pusti",
    "Sačekaj",
    "Nemoj",
    "Nalepi",
    "Pošalji",
    "Prikaži",
    "Sakrij",
    "Kopiraj",
    "Preuzmi",
    "Otpremi",
    "Primeni",
    "Poništi",
    "Nastavi",
    "Prekini",
    "Uklopi",
    "Uvezi",
    "Izvezi",
    "Napravi",
    "Generiši",
    "Prebaci",
    "Pomeri",
    "Kreiraj",
    "Očisti",
    "Zapamti",
    "Zaboravi",
    "Otkucaj",
    "Upiši",
    "Ponovi",
    "Zameni",
    "Instaliraj",
    "Snimi",
    "Sinhronizuj",
    "Uredi",
    "Pregledaj",
    "Izmeni",
    "Pronađi",
    "Prepiši",
    "Odbaci",
    "Preskoči",
    "Zaustavi",
    "Pokreni",
    "Otključaj",
    "Filtriraj",
    "Dupliraj",
    "Preimenuj",
    "Premesti",
    "Zameni",
];

fn first_word(text: &str) -> String {
    text.trim()
        .split(|c: char| !c.is_alphabetic() && c != '‘' && c != '’')
        .find(|w| !w.is_empty())
        .unwrap_or("")
        .to_string()
}

fn action_labels(rows: &[ModalRow], out: &mut Vec<String>) {
    for row in rows {
        match row {
            ModalRow::Buttons { buttons, .. } => {
                out.extend(buttons.iter().map(|b| b.label.clone()));
            }
            ModalRow::Choice { label, .. } | ModalRow::ChoiceColumn { label, .. } => {
                out.push(label.clone());
            }
            ModalRow::Select { options, .. } => {
                out.extend(options.iter().map(|o| o.label.clone()));
            }
            ModalRow::Expander { rows: inner, .. } => action_labels(inner, out),
            _ => {}
        }
    }
}

#[test]
fn serbian_titles_are_noun_phrases_and_action_labels_short_imperatives() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    let mut failures = Vec::new();
    for (name, modal) in audit_panels() {
        let title = modal.title.trim();
        if !title.ends_with('?') {
            let first = first_word(title);
            if FORMAL_IMPERATIVES.contains(&first.as_str())
                || ANY_IMPERATIVE.contains(&first.as_str())
            {
                failures.push(format!(
                    "{name}: the window title {title:?} is an imperative, not a noun phrase"
                ));
            }
        }
        let mut labels = Vec::new();
        action_labels(&modal.rows, &mut labels);
        for label in labels {
            let first = first_word(&label);
            if FORMAL_IMPERATIVES.contains(&first.as_str()) {
                failures.push(format!(
                    "{name}: the action label {label:?} is a formal sentence verb, not a short imperative"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} Serbian wording misses:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// A window may be resized only where more room
/// helps — a table, a list or a multi-line field.
#[test]
fn only_a_window_with_something_that_grows_is_resizable() {
    let _language = super::language::hold();
    let mut offenders = Vec::new();
    for (name, modal) in audit_panels() {
        if modal.is_resizable() && !modal.has_growing_row() {
            offenders.push(name.to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "these panels are resizable with nothing that grows: {offenders:?}"
    );
}
