//! **The changed-host-key panel fits a small window in Serbian**.
//!
//! ## Why this is the Serbian's test and not English's
//!
//! **No scroll at 1169×635**. English meets it with room to spare and Serbian
//! is the language that decides whether it is true — every sentence is longer,
//! and the panel's body is counted in *lines*, so one wrapped sentence is the
//! difference between a question a person reads whole and a question that says
//! `rows 1–8 of 9`. `tests/look.rs` measures the English shape and the painted
//! geometry; this binary is where the Serbian is measured because the
//! translator is a **global** and this file installs the Serbian catalogue for
//! its own body under `support/language.rs`'s lock.
//!
//! ## What is claimed, and what is not
//!
//! The body of the **collapsed** panel fits the page, the panel carries no
//! scroll note, and the instruction. Nothing is claimed about the opened
//! disclosure: it is long in both languages by design, and the pinned foot is
//! what keeps its answer on the screen while it scrolls.

use emuterra_session::i18n::Translator;
use emuterra_ui::chrome::{layout, ChromeConfig, Measurer};
use emuterra_ui::modal::ModalRow;
use emuterra_ui::prompt::PromptRequest;

/// A small window, and the smallest size the product supports — the second
/// is here so the claim that it *may* scroll is measured and not assumed.
const SIZES: [(u32, u32); 2] = [(1169, 635), (800, 600)];

const OLD_SHA: &str = "SHA256:T3xBrJ5oAmJuYicmG+i+nb2bm7zj0k2G+rIBqqj54lo";
const NEW_SHA: &str = "SHA256:z0YqUXu08RdobYgHdq+egXgFL3RDQi7lJCT/B+YUqrg";

fn request() -> PromptRequest {
    PromptRequest::HostKeyChanged {
        host: "192.0.2.10".into(),
        port: 2222,
        algorithm: "ssh-ed25519".into(),
        new_sha256: NEW_SHA.into(),
        new_md5: "6d:92:69:10:29:e0:c8:17:96:30:47:5e:ca:1f:5f:3e".into(),
        new_hex: "11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff 00".into(),
        new_bits: Some(256),
        old_sha256: OLD_SHA.into(),
        old_md5: "aa:bb:cc:dd:ee:ff:00:11:22:33:44:55:66:77:88:99".into(),
        old_hex: "00 11 22 33 44 55 66 77 88 99 aa bb cc dd ee ff".into(),
        old_bits: Some(256),
        file: "C:/Users/tester/.ssh/known_hosts".into(),
        line: 12,
        connect_anyway_allowed: true,
        strict: "no".into(),
    }
}

/// The collapsed panel's lines at `size`, with the shipped Serbian installed.
#[test]
fn the_serbian_changed_key_panel_fits_a_small_window() {
    let _language = super::language::hold();
    let _serbian = _language.install(Translator::for_language("sr-Latn"));
    // The **guard**: the words are the Serbian catalogue's own, so a measurement
    // of the English sentence would be a measurement of another panel.
    assert_eq!(
        emuterra_session::tr!("host-key.verify"),
        "Proverite novi otisak sa administratorom servera pre zamene sačuvanog ključa.",
        "the Serbian instruction is the catalogue's own sentence"
    );
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let m = Measurer::new(&font, cfg.font_px);
    let panel = emuterra_ui::host_key_dialog::changed_dialog(2, &request());
    for size in SIZES {
        let l = layout(size, &cfg);
        let geo =
            emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
        let body_lines: usize = geo
            .row_lines
            .iter()
            .take(geo.foot.unwrap_or(geo.row_lines.len()))
            .sum();
        // The instruction's own line count, from the window's own wrapper.
        let instruction = match panel.rows.get(1) {
            Some(ModalRow::Text(text)) => text.clone(),
            other => {
                panic!("row 1 is the instruction (after the warning bar), not {other:?}")
            }
        };
        let wrapped = emuterra_ui::chrome::wrap_row_text(
            &m,
            &instruction,
            (geo.band.w - 2.0 * emuterra_ui::chrome::modal_pad(&cfg)).max(0.0),
        );
        if size == (1169, 635) {
            assert!(
                geo.foot_note.is_none(),
                "the Serbian panel scrolls at the small window: {:?} \
                 ({body_lines} body lines against {} the page holds)",
                geo.foot_note,
                geo.page_lines
            );
            assert!(
                body_lines <= geo.page_lines,
                "{body_lines} Serbian body lines do not fit the {} the \
                 window holds: {:?}",
                geo.page_lines,
                geo.row_lines
            );
            assert!(
                wrapped.len() <= 2,
                "the instruction is the panel's first sentence and it has to fit in \
                 two lines: {} in Serbian: {wrapped:?}",
                instruction.len()
            );
        } else {
            // 800×600 may scroll but it may not
            // scroll *less* than the small window did, or the row heights are
            // not the page's unit. (The bound was the literal 8 while the row unit
            // was 24 px; the page unit is the body line now, so the bound is the
            // 1169×635 window's own page.)
            let owner = emuterra_ui::chrome::modal_geometry(
                &layout((1169, 635), &cfg),
                &cfg,
                &m,
                &panel.title,
                &panel.rows,
                0,
                None,
            );
            assert!(
                geo.page_lines <= owner.page_lines,
                "the narrow page holds {} lines, which is not narrower than the \
                 wide window: {:?}",
                geo.page_lines,
                geo.row_lines
            );
        }
        // **Neither fingerprint is cut at either size.** The row is `Text` and so
        // gets the panel's whole inner width; the claim is that the inner width
        // is wider than the string — the reason the value is not in a labelled
        // row's value column.
        let inner = (geo.band.w - 2.0 * emuterra_ui::chrome::modal_pad(&cfg)).max(0.0);
        for value in [OLD_SHA, NEW_SHA] {
            assert!(
                m.width(value) <= inner,
                "{value} is {:.1} px and the Serbian panel's inner width at \
                 {size:?} is {inner:.1} px — the value would be cut mid-fingerprint",
                m.width(value),
            );
        }
    }
}
