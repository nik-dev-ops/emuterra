//! The font resolver.
//!
//! What is decided here, and what would break if it were decided differently:
//!
//! * An **empty** family selects its bundled fallback, not "no font". Two faces are
//!   bundled, so an empty `terminal.font_family` is JetBrains Mono and an empty
//!   `ui.font_family` is Inter — the same window on a machine with no font
//!   package installed. The schema's terminal preference is Consolas.
//! * A family that is **not installed falls back and says so**. A silent
//!   fallback is how `terminal.font_family` stayed unread through M1 without
//!   anyone noticing, so the fallback carries a sentence into the Details history.
//! * A **proportional face is refused for the terminal** and accepted for the
//!   chrome.
//! * `TerminalBold` with a system family that has no bold face is `None`, which
//!   is what keeps the renderer's synthetic bold alive for a third-party face.
//! * The faces are **embedded**, not read from the build tree at run time.

use emuterra_ui::fonts::{resolve, FontRole, FontSource, NoSystemFonts, SystemFonts};

/// What "installed" means to a test: a table, not this machine.
struct Fake(Vec<(&'static str, bool, Vec<u8>)>);
impl SystemFonts for Fake {
    fn find(&self, family: &str, bold: bool) -> Option<(Vec<u8>, std::path::PathBuf)> {
        self.0
            .iter()
            .find(|(f, b, _)| f.eq_ignore_ascii_case(family) && *b == bold)
            .map(|(_, _, bytes)| (bytes.clone(), std::path::PathBuf::from("/fake")))
    }
}

fn bundled_inter() -> Vec<u8> {
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf").to_vec()
}
fn bundled_cascadia() -> Vec<u8> {
    include_bytes!("../../../assets/fonts/CascadiaMono-Regular.ttf").to_vec()
}
fn bundled_cascadia_bold() -> Vec<u8> {
    include_bytes!("../../../assets/fonts/CascadiaMono-Bold.ttf").to_vec()
}

#[test]
fn an_empty_family_resolves_to_the_bundled_face() {
    let r = resolve(FontRole::Terminal, "", &NoSystemFonts).unwrap();
    assert_eq!(r.source, FontSource::Bundled("JetBrainsMono-Regular.ttf"));
    assert!(r.note.is_none());

    let r = resolve(FontRole::Ui, "", &NoSystemFonts).unwrap();
    assert_eq!(r.source, FontSource::Bundled("Inter-Regular.ttf"));
}

#[test]
fn an_unknown_family_falls_back_and_says_so() {
    let r = resolve(FontRole::Terminal, "No Such Mono", &NoSystemFonts).unwrap();
    assert!(matches!(r.source, FontSource::Bundled(_)));
    let note = r.note.expect("a fallback must say so");
    assert!(
        note.contains("No Such Mono") && note.contains("JetBrains Mono"),
        "{note}"
    );
}

/// The bundled fallback is **JetBrains Mono**, and the evidence is the file's own
/// `name` table rather than this repository's word for it.
///
/// ## Why the font says it itself
///
/// `fontdue::Font::name()` is name ID 4, the Full Name, read out of the same
/// `name` table the rasteriser parses to load the face — so a face substituted
/// for the file on disk cannot pass this. The alternative, a literal
/// `"JetBrainsMono-Regular.ttf"` in the assertion, checks that a **path** is what
/// it says: a rename, a second JetBrains face in the same file, or a face whose
/// family was edited and whose file was not would all pass it.
///
/// ## Why the family is read out of the file too
///
/// The Full Name of the Regular cut is `JetBrains Mono Regular` — the **family**
/// is name ID 1, and it is a different string. A file whose family had been
/// edited while its file name stayed the same would answer the Full Name above
/// and still be the wrong face, so `family_of` reads ID 1 out of the same table
/// and the test asks for the family too.
///
/// ## What the choice is
///
/// The licence is SIL OFL 1.1, which permits bundling in a commercial product
/// provided the licence travels with the font; the shipped copy is
/// `assets/fonts/JetBrainsMono-LICENSE.txt`.
#[test]
fn the_bundled_terminal_fallback_says_it_is_jetbrains_mono() {
    let r =
        resolve(FontRole::Terminal, "", &NoSystemFonts).expect("the bundled fallback must resolve");
    let face =
        emuterra_termgpu::atlas::load_font(&r.bytes).expect("the bundled fallback must be a font");
    assert_eq!(
        face.name(),
        Some("JetBrains Mono Regular"),
        "the terminal's bundled fallback must announce itself from its own name table; \
         it announced {:?}",
        face.name()
    );
    assert_eq!(
        family_of(&r.bytes),
        Some("JetBrains Mono".to_string()),
        "and the family it belongs to must be JetBrains Mono, out of the same table"
    );
    assert!(
        emuterra_ui::fonts::is_monospace(&face),
        "a fallback that is not monospaced is defect V2 arriving through the font swap"
    );
}

/// The bold is a **real** bold of the same family, not the synthetic weight.
///
/// A `TerminalBold` that fell through to the regular face would make SGR 1 change
/// nothing at all on a face that *has* a bold — which is the whole reason
/// `resolve` answers `None` only for a third-party family rather than substituting
/// silently.
#[test]
fn the_bundled_terminal_fallback_bold_is_jetbrains_mono_bold() {
    let r = resolve(FontRole::TerminalBold, "", &NoSystemFonts)
        .expect("the bundled fallback must have a real bold");
    assert_eq!(r.source, FontSource::Bundled("JetBrainsMono-Bold.ttf"));
    let face =
        emuterra_termgpu::atlas::load_font(&r.bytes).expect("the bundled bold must be a font");
    assert_eq!(face.name(), Some("JetBrains Mono Bold"));
    assert_eq!(
        family_of(&r.bytes),
        Some("JetBrains Mono".to_string()),
        "the bold must be a bold of the same family, not a face of another one"
    );
}

/// Read the **family** (name ID 1) out of a TrueType file's `name` table.
///
/// The window's rasteriser reads this same table, and the test asks the file
/// rather than the repository's word for it. It is a small reader because the
/// table is small and fixed: `offset table → table directory → the `name`
/// table → the record with the wanted name ID`.
///
/// It answers `None` for a file it cannot read, and a test that cannot read the
/// font's own name table has nothing to say about the font.
fn family_of(bytes: &[u8]) -> Option<String> {
    /// The name ID the **family** is.
    const FAMILY: u16 = 1;

    let u16_at = |at: usize| -> Option<u16> {
        let b = bytes.get(at..at + 2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b = bytes.get(at..at + 4)?;
        Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    };

    // The sfnt header: the number of tables and where the directory starts.
    let num_tables = u16_at(4)? as usize;
    let name_table = (0..num_tables).find_map(|i| {
        let at = 12 + i * 16;
        let tag = bytes.get(at..at + 4)?;
        if tag == b"name" {
            Some((u32_at(at + 8)? as usize, u32_at(at + 12)? as usize))
        } else {
            None
        }
    })?;

    // The `name` table's header: how many records, and where the strings start.
    let (table_at, _) = name_table;
    let count = u16_at(table_at + 2)? as usize;
    let strings_at = table_at + u16_at(table_at + 4)? as usize;

    // The **Windows** record (platform 3) is the one the platform readers use,
    // and it is stored as UTF-16BE; the Macintosh record (platform 1) is
    // single-byte. A record with the wanted name ID on platform 3 wins; a file
    // that carries only the Macintosh one is still answered.
    let mut mac: Option<&[u8]> = None;
    for i in 0..count {
        let at = table_at + 6 + i * 12;
        let (platform, _encoding, _language, name_id, length, offset) = (
            u16_at(at)?,
            u16_at(at + 2)?,
            u16_at(at + 4)?,
            u16_at(at + 6)?,
            u16_at(at + 8)? as usize,
            u16_at(at + 10)? as usize,
        );
        if name_id != FAMILY {
            continue;
        }
        let raw = bytes.get(strings_at + offset..strings_at + offset + length)?;
        if platform == 3 || platform == 0 {
            let (pairs, _) = raw.as_chunks::<2>();
            let units: Vec<u16> = pairs
                .iter()
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            return String::from_utf16(&units).ok();
        }
        mac = Some(raw);
    }
    mac.map(|raw| String::from_utf8_lossy(raw).into_owned())
}

/// Cascadia Mono **stays selectable**: each change moved the default, not the
/// alternatives.
///
/// The three faces are kept for different reasons and none is a placeholder.
#[test]
fn cascadia_mono_stays_selectable_alongside_the_new_default() {
    let sys = Fake(vec![
        ("Cascadia Mono", false, bundled_cascadia()),
        ("Cascadia Mono", true, bundled_cascadia_bold()),
    ]);

    let r = resolve(FontRole::Terminal, "Cascadia Mono", &sys).unwrap();
    assert!(
        matches!(r.source, FontSource::System { .. }),
        "a person who asked for Cascadia Mono gets Cascadia Mono"
    );
    assert!(r.note.is_none(), "and nothing to say about it");

    let r = resolve(FontRole::TerminalBold, "Cascadia Mono", &sys).unwrap();
    let face = emuterra_termgpu::atlas::load_font(&r.bytes).expect("a font");
    assert_eq!(
        face.name(),
        Some("Cascadia Mono Bold"),
        "and its bold face is asked for by name too"
    );
}

/// The schema requests system **Consolas** for the terminal; an empty family
/// remains an explicit choice of the bundled fallback.
#[test]
fn the_schema_requests_consolas_and_keeps_the_ui_family_empty() {
    let s = emuterra_session::Settings::default();
    assert_eq!(
        s.get_str("terminal.font_family"),
        Some("Consolas"),
        "the preferred system family is the terminal default"
    );
    assert_eq!(
        s.get_str("ui.font_family"),
        Some(""),
        "the chrome's default face is chosen the same way"
    );
}

#[test]
fn a_proportional_face_is_refused_for_the_terminal_with_a_note() {
    let sys = Fake(vec![("Inter", false, bundled_inter())]);
    let r = resolve(FontRole::Terminal, "Inter", &sys).unwrap();
    assert!(matches!(r.source, FontSource::Bundled(_)));
    assert!(r.note.unwrap().contains("not monospaced"));
}

#[test]
fn a_proportional_face_is_accepted_for_the_ui() {
    let sys = Fake(vec![("Inter", false, bundled_inter())]);
    let r = resolve(FontRole::Ui, "Inter", &sys).unwrap();
    assert!(matches!(r.source, FontSource::System { .. }));
}

#[test]
fn an_installed_monospace_face_is_used_for_the_terminal() {
    let sys = Fake(vec![("Cascadia Mono", false, bundled_cascadia())]);
    let r = resolve(FontRole::Terminal, "Cascadia Mono", &sys).unwrap();
    assert!(matches!(r.source, FontSource::System { .. }));
    assert!(r.note.is_none());
}

#[test]
fn a_system_family_without_bold_gives_no_bold_face() {
    let sys = Fake(vec![("Cascadia Mono", false, bundled_cascadia())]);
    assert!(resolve(FontRole::TerminalBold, "Cascadia Mono", &sys).is_none());
    assert!(
        resolve(FontRole::TerminalBold, "", &sys).is_some(),
        "the bundled default has a real bold"
    );
}

/// The binary's source: `main.rs` and, after it, the files of `main/` in name
/// order.
fn binary_source(src: &std::path::Path) -> String {
    let mut text = std::fs::read_to_string(src.join("main.rs")).expect("main.rs is readable");
    let mut parts: Vec<_> = std::fs::read_dir(src.join("main"))
        .expect("the binary's modules are readable")
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    parts.sort();
    for part in parts {
        text.push('\n');
        text.push_str(&std::fs::read_to_string(part).expect("a module is readable"));
    }
    text
}

#[test]
fn the_bundled_faces_are_embedded_not_read_from_the_build_tree() {
    let src = binary_source(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(
        !src.contains("std::fs::read(concat!(env!(\"CARGO_MANIFEST_DIR\")"),
        "main.rs must not read fonts from the source tree at run time"
    );
}

/// The one test that touches `fontdb`.
///
/// The seven above answer through `Fake`, so nothing they say covers the real
/// lookup — and the real lookup is where `fontdb`'s *nearest weight* rule, the
/// `FaceInfo::source`-instead-of-`path` shape and the directory scan live. A
/// regression there compiles, passes all seven, and reaches a window.
///
/// It **skips** on a machine with no family in the list, and says which: a test
/// that reported `0 families found` as a pass would be a passing lie about an
/// environment nobody controls. Both families are common on Linux, macOS and
/// Windows; on a bare container this is the one line that skips.
#[test]
fn the_real_lookup_finds_an_installed_family_and_refuses_a_proportional_one() {
    use emuterra_ui::fonts::{resolve, FontDb};

    let sys = FontDb::load_system();

    let mono = ["DejaVu Sans Mono", "Liberation Mono", "Courier New"]
        .into_iter()
        .find(|f| sys.find(f, false).is_some());
    let Some(mono) = mono else {
        panic!(
            "no monospace family of {} is installed, so the real fontdb path is \
             untested here",
            ["DejaVu Sans Mono", "Liberation Mono", "Courier New"].join(", ")
        );
    };
    let r = resolve(FontRole::Terminal, mono, &sys)
        .unwrap_or_else(|| panic!("`{mono}` is installed, so it must resolve"));
    assert!(
        matches!(r.source, FontSource::System { .. }),
        "`{mono}` is installed and monospaced, so it must be used: {:?}",
        r.source
    );
    assert!(r.note.is_none(), "{mono} was found, so nothing to say");
    // And the bytes are a font the renderer can actually load.
    let face = emuterra_termgpu::atlas::load_font(&r.bytes).expect("the located bytes are a font");
    assert!(
        emuterra_ui::fonts::is_monospace(&face),
        "`{mono}` was located as monospaced and must measure that way"
    );

    let proportional = ["DejaVu Sans", "Liberation Sans", "Segoe UI"]
        .into_iter()
        .find(|f| sys.find(f, false).is_some());
    let Some(proportional) = proportional else {
        panic!(
            "no proportional family of {} is installed, so the refusal is untested here",
            ["DejaVu Sans", "Liberation Sans", "Segoe UI"].join(", ")
        );
    };
    let r = resolve(FontRole::Terminal, proportional, &sys).unwrap();
    assert!(
        matches!(r.source, FontSource::Bundled(_)),
        "`{proportional}` is installed and must still be refused for the terminal"
    );
    assert!(r.note.unwrap().contains("not monospaced"));

    // **The weight rule**, and this is the half that is easy to leave untested:
    // `fontdb` answers a Bold query with the *nearest* face, so a family that has
    // only a Regular would be handed back as "bold" and the renderer would draw it
    // as bold without anything in the file being bold. A family with no bold face
    // is therefore discovered here — by asking both weights — and must yield **no
    // bold face**, which is what keeps `terminal.bold_offset_px`'s synthetic
    // weight alive for it.
    let no_bold = [
        "DejaVu Math TeX Gyre",
        "Droid Sans Fallback",
        "FreeMono",
        "Liberation Mono",
        "DejaVu Sans Mono",
    ]
    .into_iter()
    .find(|f| sys.find(f, false).is_some() && sys.find(f, true).is_none());
    let Some(no_bold) = no_bold else {
        panic!(
            "none of the families probed has a regular face and no bold one, so the \
             weight rule is untested here — every candidate ships at least two weights"
        );
    };
    assert!(
        resolve(FontRole::TerminalBold, no_bold, &sys).is_none(),
        "`{no_bold}` has no bold face, so the renderer must be told so rather than \
         handed a regular and told to draw it bold"
    );
}

// ── `ui.font_weights` ──────────────────────────────────────────

#[test]
fn the_weights_pick_the_bundled_face_for_each_chrome_slot() {
    use emuterra_ui::fonts::{ui_roles_for, FontRole};
    assert_eq!(ui_roles_for([400, 600]), (FontRole::Ui, FontRole::UiStrong));
    assert_eq!(ui_roles_for([400, 400]), (FontRole::Ui, FontRole::Ui));
    assert_eq!(
        ui_roles_for([600, 600]),
        (FontRole::UiStrong, FontRole::UiStrong)
    );
}

#[test]
fn a_regular_regular_pair_turns_bold_chrome_off() {
    let advance = |f: &fontdue::Font| f.metrics('M', 20.0).advance_width;
    let mut s = emuterra_session::Settings::default();
    s.set("terminal.font_family", "")
        .expect("use the bundled fallback so this UI-weight test is machine-independent");
    let (shipped, _) = emuterra_ui::fonts::resolve_faces(&s);
    assert!(
        (advance(&shipped.ui) - advance(&shipped.ui_strong)).abs() > 0.01,
        "SemiBold must differ from Regular, or the next assertion proves nothing"
    );
    s.set("ui.font_weights", r#"["400", "400"]"#).unwrap();
    let (faces, notes) = emuterra_ui::fonts::resolve_faces(&s);
    assert_eq!(advance(&faces.ui), advance(&faces.ui_strong));
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn a_weight_that_is_not_bundled_is_said_in_the_font_notes() {
    let mut s = emuterra_session::Settings::default();
    s.set("ui.font_weights", r#"["300", "700"]"#).unwrap();
    let (_faces, notes) = emuterra_ui::fonts::resolve_faces(&s);
    assert!(
        notes.iter().any(|n| n.contains("ui.font_weights")),
        "{notes:?}"
    );
}

#[test]
fn resolving_the_faces_does_not_read_the_fallback_faces() {
    // Start-up budget: the fallback chain is a loader that runs the first time a
    // character is missing, never while the faces are resolved.
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&emuterra_session::Settings::default());
    assert!(!faces.fallback.is_loaded());
    // A missing character loads it, and the bundled JetBrains Mono answers for a
    // check mark and braille is drawn without a face.
    assert!(faces.fallback.find('\u{2713}').is_some());
    assert!(faces.fallback.is_loaded());
}
