//! The **design token table**:
//! every value, at scale 1 and at 150 %, and a scan that the panel painters and
//! the Settings page keep their sizes in the tokens.

use emuterra_session::Settings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::design::DesignTokens;
use emuterra_ui::look::FormTokens;

fn config(scale: f32) -> ChromeConfig {
    let mut settings = Settings::default();
    settings
        .set("ui.ui_scale", &scale.to_string())
        .expect("the scale is a number");
    ChromeConfig::from_settings(&settings)
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.001, "{what}: {a} is not {b}");
}

fn check(scale: f32) {
    let cfg = config(scale);
    let t = DesignTokens::from(&cfg);
    let f = FormTokens::from(&cfg);
    let s = scale;

    // The spacing scale 4/8/12/16/24/32.
    for (got, want, what) in [
        (t.spacing.xs, 4.0, "spacing xs"),
        (t.spacing.sm, 8.0, "spacing sm"),
        (t.spacing.md, 12.0, "spacing md"),
        (t.spacing.lg, 16.0, "spacing lg"),
        (t.spacing.xl, 24.0, "spacing xl"),
        (t.spacing.xxl, 32.0, "spacing xxl"),
        // Radii.
        (t.radius.control, 4.0, "control radius"),
        (t.radius.frame, 8.0, "frame radius"),
        // Control height.
        (t.control_h, 32.0, "control height"),
        (f.button_h, 32.0, "button height"),
        // Type.
        (t.type_size.body, 14.0, "body"),
        (t.type_size.body_line, 20.0, "body line"),
        (t.type_size.secondary, 12.0, "help"),
        (t.type_size.secondary_line, 16.0, "help line"),
        (t.type_size.section, 14.0, "section"),
        (t.type_size.dialog_title, 20.0, "panel title"),
        (t.type_size.dialog_title_line, 28.0, "panel title line"),
        // Layout.
        (t.metrics.section_gap, 24.0, "section gap"),
        (t.metrics.content_pad, 24.0, "content padding"),
        (t.metrics.page_pad, 32.0, "page padding"),
        (t.metrics.footer_h, 64.0, "footer"),
        (t.metrics.footer_h_confirm, 72.0, "confirm footer"),
        (t.metrics.label_col, 168.0, "label column"),
        (t.metrics.label_col_max, 240.0, "label column max"),
        (t.metrics.label_gap, 12.0, "label to control"),
        (t.metrics.row_gap, 12.0, "row gap"),
        (t.metrics.button_min_w, 96.0, "button min width"),
        (t.metrics.button_pad, 20.0, "button padding"),
        (t.metrics.nav_w, 208.0, "navigation width"),
        (t.metrics.nav_item_h, 36.0, "navigation item"),
        (t.metrics.infobar_pad_v, 12.0, "info bar vertical padding"),
        (t.metrics.infobar_pad_h, 12.0, "info bar horizontal padding"),
        (t.metrics.expander_h, 48.0, "expander header"),
        // The form tokens read the same table.
        (f.row_gap, 12.0, "form row gap"),
        (f.button_min_w, 96.0, "form button min width"),
        (f.button_pad, 20.0, "form button padding"),
        (f.button_gap, 8.0, "button gap"),
        (f.panel_pad, 24.0, "panel padding"),
        (f.label_col_min, 168.0, "form label column"),
        (f.label_col_max, 240.0, "form label column max"),
        (f.label_col_gap, 12.0, "form label gap"),
        (f.control_radius, 4.0, "form control radius"),
        (f.section_gap, 24.0, "form section gap"),
        (f.content_pad, 24.0, "form content padding"),
        (f.page_pad, 32.0, "form page padding"),
        (f.footer_h, 64.0, "form footer"),
        (f.footer_h_confirm, 72.0, "form confirm footer"),
        (f.nav_w, 208.0, "form navigation width"),
        (f.nav_item_h, 36.0, "form navigation item"),
        (f.infobar_pad_v, 12.0, "form info bar vertical padding"),
        (f.infobar_pad_h, 12.0, "form info bar horizontal padding"),
        (f.expander_h, 48.0, "form expander header"),
        (f.body_px, 14.0, "form body px"),
        (f.body_line, 20.0, "form body line"),
        (f.help_px, 12.0, "form help px"),
        (f.help_line, 16.0, "form help line"),
        (f.title_px, 20.0, "form title px"),
        (f.title_line, 28.0, "form title line"),
        (f.section_px, 14.0, "form section px"),
    ] {
        near(got, want * s, &format!("{what} at scale {s}"));
    }
}

#[test]
fn every_dialog_token_holds_at_scale_one() {
    check(1.0);
}

#[test]
fn every_dialog_token_holds_at_150_percent() {
    check(1.5);
}

/// The dialog type scale matches the token table at scale 1 (`px_per_pt` is not in it: the
/// panels' sizes are pixels, and the chrome's own `ui.type_scale` is the terminal
/// chrome's).
#[test]
fn the_dialog_type_scale_is_14_20_12_16_20_28_and_14_semibold() {
    use emuterra_ui::type_scale::DialogType;
    let cfg = config(1.0);
    let t = DialogType::from_chrome(&cfg);
    near(t.body_px, 14.0, "body");
    near(t.body_line, 20.0, "body line");
    near(t.help_px, 12.0, "help");
    near(t.help_line, 16.0, "help line");
    near(t.title_px, 20.0, "title");
    near(t.title_line, 28.0, "title line");
    near(t.section_px, 14.0, "section");
    let cfg = config(1.5);
    let t = DialogType::from_chrome(&cfg);
    near(t.body_px, 21.0, "body at 150 %");
    near(t.title_line, 42.0, "title line at 150 %");
}

/// A square-cornered window keeps its square corners: the control radius never
/// exceeds `ui.corner_radius`.
#[test]
fn the_control_radius_never_exceeds_the_windows_own_setting() {
    let mut settings = Settings::default();
    settings
        .set("ui.corner_radius", "0")
        .expect("the radius is a number");
    let cfg = ChromeConfig::from_settings(&settings);
    assert_eq!(DesignTokens::from(&cfg).radius.control, 0.0);
    assert_eq!(FormTokens::from(&cfg).control_radius, 0.0);
}

// --- the source scan ---------------------------------------------------------

/// The files that draw a panel or the Settings page. A float literal above 2.0
/// is a px size written at the call site; it belongs in the token table.
fn scanned_files() -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![
        root.join("chrome/modal.rs"),
        root.join("chrome/modal_draw.rs"),
        root.join("settings_page.rs"),
    ];
    for entry in std::fs::read_dir(root.join("settings_page")).expect("settings_page dir") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "rs") {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// `(file name, a text of the line, why the literal is not a px size)`.
///
/// A line is allowed only when it holds a literal that is **not** a size in
/// pixels, and the reason says what it is instead.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "modal_draw.rs",
        "contrast_ratio(cfg.accent, cfg.surface_1) >= 4.5",
        "WCAG contrast ratio, not a size",
    ),
    (
        "layout.rs",
        "min(scrollbar.h / 3.0)",
        "a third of the rail for one arrow: a ratio, not a size",
    ),
    (
        "page_rows.rs",
        "* 360.0",
        "hue degrees of the colour picker, not a size",
    ),
    (
        "page_rows.rs",
        "% 360.0",
        "hue degrees of the colour picker, not a size",
    ),
    (
        "modal.rs",
        "const PX_PER_PT_AT_96: f32 = 96.0 / 72.0;",
        "points-to-pixels at 96 dpi, a unit conversion, not a size",
    ),
];

#[test]
fn the_panel_painters_and_the_settings_page_hold_no_bare_px_literals() {
    let mut bad: Vec<String> = Vec::new();
    for file in scanned_files() {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        let text = std::fs::read_to_string(&file).expect("source");
        for (number, line) in text.lines().enumerate() {
            let code = strip_strings_and_comments(line);
            if !has_big_float(&code) {
                continue;
            }
            if ALLOWED
                .iter()
                .any(|(f, fragment, _)| *f == name && line.contains(fragment))
            {
                continue;
            }
            bad.push(format!("{name}:{}: {}", number + 1, line.trim()));
        }
    }
    assert!(
        bad.is_empty(),
        "float literals above 2.0 in the panel painters or the Settings page (use the \
         design tokens, or add an ALLOWED entry with the reason):\n{}",
        bad.join("\n")
    );
}

/// The line without string literals and without a trailing `//` comment; a
/// whole-line comment is empty.
fn strip_strings_and_comments(line: &str) -> String {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return String::new();
    }
    let mut out = String::new();
    let mut in_string = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_string {
            if ch == '\\' {
                chars.next();
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            break;
        }
        out.push(ch);
    }
    out
}

/// Whether the code holds a float literal (`N.N`) whose value is above 2.0.
fn has_big_float(code: &str) -> bool {
    let bytes: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        let starts_number = ch.is_ascii_digit()
            && (i == 0
                || !(bytes[i - 1].is_alphanumeric() || bytes[i - 1] == '_' || bytes[i - 1] == '.'));
        if starts_number {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == '.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                let text: String = bytes[start..i].iter().collect();
                if text.parse::<f32>().is_ok_and(|v| v > 2.0) {
                    return true;
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

/// The Settings page's group titles are the section token size, not a multiple of
/// the window's font written at the call site.
#[test]
fn the_settings_page_group_title_reads_the_section_token() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for file in ["settings_page/layout.rs", "chrome/pages/settings.rs"] {
        let text = std::fs::read_to_string(root.join(file)).expect("source");
        assert!(
            !text.contains("font_px * 1.05"),
            "{file} sizes a group title as font_px * 1.05"
        );
        assert!(
            text.contains("type_size.section"),
            "{file} reads the section type token"
        );
    }
}
