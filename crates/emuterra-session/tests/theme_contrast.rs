//! The design system's rules, made checkable.
//!
//! | — | test |
//! |--------|------|
//! | both themes exist from version 1 | [`every_theme_the_schema_accepts_is_defined`] |
//! | both meet WCAG AA, ≥ 4.5:1 for text | [`every_theme_meets_wcag_aa_for_every_pair_it_draws`] |
//! | colours are semantic roles, not values | [`every_role_is_read_by_the_painter`] |
//! | all distances are multiples of `ui.spacing_unit` | [`every_distance_is_a_whole_number_of_spacing_units`] |
//! | 3 type sizes + weights 400/600 | [`the_type_scale_is_three_sizes_and_two_weights`] |
//! | a 2 px accent focus ring | [`the_focus_ring_is_two_accent_pixels`] |
//!
//! ## What the first two caught, measured rather than argued
//!
//! ```text
//! ui.theme named five themes out of a themes.toml that did not exist
//! four WCAG AA failures in the shipped dark chrome, worst 1.45:1
//! ```

use emuterra_session::defaults::SPECS;
use emuterra_session::design::Density;
use emuterra_session::themes::{self, Level, Role};
use emuterra_session::Settings;

/// The source of `emuterra-ui`'s painter, read as text.
///
/// The test reads the file rather than calling into it because the thing being checked is
/// **which fields the painter touches**, and that is a property of the source. A rule that
/// a refactor can satisfy by renaming a field is not a rule.
const PAINTER: &str = concat!(
    include_str!("../../emuterra-ui/src/chrome/config.rs"),
    include_str!("../../emuterra-ui/src/chrome/empty.rs"),
    include_str!("../../emuterra-ui/src/chrome/files_page.rs"),
    include_str!("../../emuterra-ui/src/chrome/hits.rs"),
    include_str!("../../emuterra-ui/src/chrome/home.rs"),
    include_str!("../../emuterra-ui/src/chrome/icons.rs"),
    include_str!("../../emuterra-ui/src/chrome/layout.rs"),
    include_str!("../../emuterra-ui/src/chrome/menus.rs"),
    include_str!("../../emuterra-ui/src/chrome/measurer.rs"),
    include_str!("../../emuterra-ui/src/chrome/modal.rs"),
    include_str!("../../emuterra-ui/src/chrome/modal_draw.rs"),
    include_str!("../../emuterra-ui/src/chrome/paint.rs"),
    include_str!("../../emuterra-ui/src/chrome/primitives.rs"),
    include_str!("../../emuterra-ui/src/chrome/quick_connect.rs"),
    include_str!("../../emuterra-ui/src/chrome/search.rs"),
    include_str!("../../emuterra-ui/src/chrome/sidebar.rs"),
    include_str!("../../emuterra-ui/src/chrome/status.rs"),
    include_str!("../../emuterra-ui/src/chrome/tabs.rs"),
    include_str!("../../emuterra-ui/src/chrome/toolbar.rs"),
    include_str!("../../emuterra-ui/src/chrome/tree.rs"),
    include_str!("../../emuterra-ui/src/chrome/pages/commands.rs"),
    include_str!("../../emuterra-ui/src/chrome/pages/diagnostics.rs"),
    include_str!("../../emuterra-ui/src/chrome/pages/form.rs"),
    include_str!("../../emuterra-ui/src/chrome/pages/help.rs"),
    include_str!("../../emuterra-ui/src/chrome/pages/settings.rs"),
);

#[test]
fn every_theme_the_schema_accepts_is_defined() {
    // `ui.theme`'s enum is the **contract**: those five strings are what a person's
    // `settings.toml` may contain, and every one of them validated while no theme was
    // defined anywhere. A schema entry that promises something the code cannot deliver is
    // worse than a missing key.
    let spec = SPECS
        .iter()
        .find(|s| s.key == "ui.theme")
        .expect("`ui.theme` is in the schema");
    let accepted: Vec<&str> = spec.allowed.unwrap_or(&[]).to_vec();

    assert_eq!(
        accepted.len(),
        6,
        "the ui.theme enum should list the six shipped themes; if this test is the thing \
         that is wrong, say so here rather than deleting the assertion"
    );

    let defined = themes::names();
    let missing: Vec<&&str> = accepted.iter().filter(|n| !defined.contains(n)).collect();
    assert!(
        missing.is_empty(),
        "the schema accepts {missing:?} but themes.rs defines {defined:?}. A `settings.toml` \
         containing one of those values validates and then draws the default theme, and \
         nothing says so."
    );

    // And the other direction: a theme nobody can select is dead code.
    let unreachable: Vec<&&str> = defined.iter().filter(|n| !accepted.contains(n)).collect();
    assert!(
        unreachable.is_empty(),
        "{unreachable:?} is defined in themes.rs but the ui.theme enum does not accept it, so \
         it can never be selected. Either add it to the enum or delete the theme."
    );
}

/// The classic chrome is **light**, and it is light in the direction the roles mean.
///
/// The audit below is about contrast, and contrast is **symmetric**: a theme that put a
/// near-black `surface-0` under a near-white `surface-3` would pass every ratio in
/// `themes::PAIRS` and still be a dark window with the planes upside down. The "light"
/// in `emuterra-classic` is therefore a claim about *which way* the planes run, and this
/// is where it is checked: the frame (`surface-0`) is lighter than the raised plane
/// (`surface-3`), and the primary text is darker than the muted text — the two
/// directions a person reads a light theme by.
///
/// It is also the theme `ui.dark_title_bar = "auto"` calls **light**, by the same
/// luminance threshold the window uses (`DARK_SURFACE_LUMINANCE`), so the OS title bar
/// and the band under it cannot disagree about which kind of window this is.
#[test]
fn the_classic_theme_is_a_light_chrome() {
    let classic = themes::CLASSIC;
    assert_eq!(classic.name, "emuterra-classic");

    let luminance = |role: Role| {
        themes::relative_luminance(classic.hex_of(role))
            .unwrap_or_else(|| panic!("classic {role} is not a colour"))
    };
    let frame = luminance(Role::Surface0);
    let raised = luminance(Role::Surface3);
    assert!(
        frame > raised,
        "emuterra-classic's surface-0 ({frame:.4}) is not lighter than its surface-3 \
         ({raised:.4}), so the chrome's planes run the way a dark theme's do"
    );
    assert!(
        frame > themes::DARK_SURFACE_LUMINANCE,
        "emuterra-classic's surface-0 measures {frame:.4}, which is below the {} threshold \
         the window uses to decide the title bar's brightness",
        themes::DARK_SURFACE_LUMINANCE
    );

    let primary = luminance(Role::TextPrimary);
    let muted = luminance(Role::TextMuted);
    assert!(
        primary < muted,
        "emuterra-classic's text-primary ({primary:.4}) is not darker than its text-muted \
         ({muted:.4}); muted text is the same ink with less of it, not a lighter one"
    );

    // The two assertions below cannot fail, and they are kept as the sentence that says
    // so — the shape `tests/settings.rs` uses for
    // `every_theme_themes_rs_defines_is_accepted_by_the_schema`. `CLASSIC` is a `const`
    // in `ALL_THEMES`' literal and `resolve` searches that same table, so both answers
    // are fixed by the source above; what they say is what the table promises — the
    // theme a person selects by this name is the theme in this file.
    assert!(
        themes::ALL_THEMES.iter().any(|t| t.name == classic.name),
        "emuterra-classic is a theme nothing lists, so nobody can select it"
    );
    assert_eq!(
        themes::resolve(classic.name).theme.name,
        classic.name,
        "the schema's own list resolves the classic theme to something else"
    );
}

#[test]
fn every_theme_meets_wcag_aa_for_every_pair_it_draws() {
    let findings = themes::audit_all();
    assert!(
        findings.is_empty(),
        "{} of {} pairs across {} themes miss their WCAG level:\n  {}",
        findings.len(),
        themes::PAIRS.len() * themes::ALL_THEMES.len(),
        themes::ALL_THEMES.len(),
        findings
            .iter()
            .map(|f| format!("  - {f}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// **The six icon roles reach 3:1 on both surfaces a toolbar button can sit on**.
///
/// ## Why these two backgrounds and not one
///
/// The toolbar's own band is `surface-2`, and a hovered button's plate is `surface-3`
/// (`look::surface_for`). An icon that passes on the band and fails on the plate is
/// legible until the pointer arrives, which is the opposite of what a hover is for, so
/// both are checked rather than the comfortable one.
///
/// ## 3:1 and not 4.5:1
///
/// WCAG 1.4.11 Non-text Contrast: an icon that carries meaning beside a **text** label
/// is a graphical object, and 3:1 is the component level `themes.rs` already uses for
/// the focus ring and the border. The label beside every toolbar icon is drawn at
/// `Level::Text`, which is where 4.5:1 is enforced and where it passes.
///
/// ## What is **not** audited, and why that is a statement rather than a gap
///
/// The seven **Color** icons carry the vendor's own palette (`toolbox`, `star`,
/// `settings`, `question_circle`, `code`, `home`, `document_folder`) and a theme cannot
/// change it, so no ratio in this file can be moved to fix them.
#[test]
fn every_icon_role_reaches_3_to_1_on_both_toolbar_surfaces_in_every_theme() {
    let roles = [
        Role::IconBlue,
        Role::IconGreen,
        Role::IconAmber,
        Role::IconRed,
        Role::IconViolet,
        Role::IconGrey,
    ];
    let backgrounds = [Role::Surface2, Role::Surface3];
    let mut checked = 0;
    let mut findings: Vec<String> = Vec::new();
    for theme in themes::ALL_THEMES {
        for role in roles {
            for bg in backgrounds {
                let got = themes::contrast_ratio(theme.hex_of(role), theme.hex_of(bg));
                checked += 1;
                match got {
                    Some(r) if r >= Level::Ui.need() => {}
                    Some(r) => findings.push(format!(
                        "{theme} {role} on {bg} is {r:.2}:1, needs {:.2}:1 ({})",
                        Level::Ui.need(),
                        Level::Ui.as_str()
                    )),
                    None => findings.push(format!(
                        "{theme} {role} or {bg} is not a colour this file can read, so the \
                         pair cannot be checked at all"
                    )),
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "{} of {checked} icon-role pairs across {} themes miss 3:1:\n  {}",
        findings.len(),
        themes::ALL_THEMES.len(),
        findings.join("\n  "),
    );
}

#[test]
fn the_contrast_numbers_are_the_ones_the_standard_gives() {
    // Three anchors from WCAG 2.1, so that `contrast_ratio` is not a plausible-looking
    // formula that is off by a factor. The 21.0 and 4.54 are *the* published figures for
    // black-on-white and #767676-on-white.
    assert_eq!(themes::contrast_ratio("#000000", "#ffffff"), Some(21.0));
    let grey_on_white = themes::contrast_ratio("#767676", "#ffffff").expect("parses");
    assert!(
        (grey_on_white - 4.54).abs() < 0.01,
        "#767676 on white is {grey_on_white:.2}, and the standard's own figure for it is 4.54"
    );
    // And the boundary WCAG quotes for "large text and UI components": `#949494` on white
    // is **3.03**, not 3.0.
    //
    // An earlier version of this assertion allowed 0.01 and failed with "3.03 and the
    // standard quotes 3.0" — which is the assertion being wrong, not the formula. WCAG
    // quotes the hex value that *rounds* to 3.0, and the exact ratio of `#949494` is
    // 3.0302. A tolerance of 0.05 admits the standard's own rounding and still rejects a
    // formula that is off by more than a rounding, so that is what it is.
    let at_three = themes::contrast_ratio("#949494", "#ffffff").expect("parses");
    assert!(
        (at_three - 3.0).abs() < 0.05,
        "#949494 on white is {at_three:.2}, which is outside 0.05 of the 3.0 the standard \
         quotes for it"
    );
    // And the ratio moves **monotonically** with lightness, which is what makes 3.03 a
    // plausible answer and 0.9 not: on white, a *darker* grey has *more* contrast. An
    // earlier version checked `#858585` and had the direction backwards — it failed with
    // "3.69 is not darker than 3.03", which was the assertion being wrong, not the
    // formula.
    //
    // The measured ladder, all against white:
    //
    // ```text
    // #6e6e6e 5.10   #8a8a8a 3.45   #a6a6a6 2.43
    // #7a7a7a 4.29   #949494 3.03   #b0b0b0 2.17
    // ```
    for (darker, lighter) in [("#7a7a7a", "#a6a6a6"), ("#8a8a8a", "#b0b0b0")] {
        let d = themes::contrast_ratio(darker, "#ffffff").expect("parses");
        let l = themes::contrast_ratio(lighter, "#ffffff").expect("parses");
        assert!(
            d > l,
            "{darker} ({d:.2}) is not higher-contrast than {lighter} ({l:.2}) on white, so \
             the ratio does not move monotonically with lightness"
        );
    }
    // And the tolerance still rejects a real error: `#b0b0b0` is 2.17, which is 0.83 from
    // the boundary — sixteen times the 0.05 the anchor allows.
    let far = themes::contrast_ratio("#b0b0b0", "#ffffff").expect("parses");
    assert!(
        (far - 3.0).abs() > 0.05,
        "the 0.05 tolerance would accept a formula that is {far:.2} at the boundary"
    );
}

#[test]
fn the_pair_table_covers_every_role() {
    // A role no pair mentions is a role nobody checked. `border` and `danger` arrived
    // with this refactor and the table is what forced them to be drawn somewhere.
    let mut mentioned = std::collections::BTreeSet::new();
    for p in themes::PAIRS {
        mentioned.insert(p.fg);
        mentioned.insert(p.bg);
    }
    let unchecked: Vec<&str> = Role::ALL
        .into_iter()
        .filter(|r| !mentioned.contains(r))
        .map(|r| r.key())
        .collect();
    assert!(
        unchecked.is_empty(),
        "{unchecked:?} appear in no pair in themes::PAIRS, so no theme's contrast was checked \
         against them. A role the audit does not look at is a role whose colour nobody has \
         looked at."
    );
}

#[test]
fn every_role_is_read_by_the_painter() {
    // "No raw colours in the code — only semantic roles". Each role's Rust field name
    // (`surface_0`, `text_on_accent`, …) must appear in the painter. A role nothing
    // draws is a name for a colour nobody sees, and it is also the place a raw colour
    // would be put next time.
    let missing: Vec<String> = Role::ALL
        .into_iter()
        .map(|r| r.key().replace('-', "_"))
        .filter(|field| !PAINTER.contains(field.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "{missing:?} are roles with no reader in emuterra-ui/src/chrome.rs. Either draw them \
         or take them out of Role::ALL — an undrawn role is a colour nobody chose."
    );
}

#[test]
fn the_painter_holds_no_raw_colours() {
    // Two patterns:
    //
    //   * a float quadruple written inline in a call — `[0.5, 0.2, 0.9, 1.0]`
    //   * a hex literal — `"#4fc3f7"`
    //
    // Both are how colours got into the painter the first time: the status chips carried
    // `[1.0, 1.0, 1.0, 1.0]` while the chip next to them carried a theme colour.
    let offenders: Vec<&str> = PAINTER
        .lines()
        .filter(|l| {
            let code = l.split("//").next().unwrap_or(l);
            code.contains("#") && code.contains('"') || is_inline_rgba(code)
        })
        .map(|l| l.trim())
        .collect();
    assert!(
        offenders.is_empty(),
        "emuterra-ui/src/chrome.rs writes a raw colour instead of a role:\n  {}\n\n\
         No raw colours in the code — only semantic roles. Add the role to \
         themes::Role and use it, or delete the literal.",
        offenders.join("\n  ")
    );
}

/// Whether a line contains `[f, f, f, f]` — four float **literals** in a bracket.
///
/// ## Why the rule is strict, and why it was not at first
///
/// An earlier version required the line to also mention `color`, `Color` or `cfg.`, to
/// avoid matching a geometry `[x, y, w, h]`. That was the wrong discriminator, and a
/// mutation proved it:
///
/// ```text
/// the [1.0, 1.0, 1.0, 1.0] status-chip literals come back ->  14 passed, 0 failed
/// ```
///
/// The literals it was written to catch are exactly the ones that do **not** mention
/// `cfg.` — they are the shortcut around the theme. So the rule is now: four literals, and
/// the only exemption is a fully transparent quad, which is not a colour but a
/// "draw nothing".
///
/// That became possible once `chrome.rs`'s own black fallback moved into a named
/// `const UNRESOLVED`: a constant's value is not an *inline* literal, so a strict rule and
/// a last-resort value stop being in conflict.
fn is_inline_rgba(code: &str) -> bool {
    let Some(open) = code.find('[') else {
        return false;
    };
    let Some(close) = code[open..].find(']') else {
        return false;
    };
    let parts: Vec<&str> = code[open + 1..open + close]
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() != 4 {
        return false;
    }
    let literal = |p: &str| {
        let bytes = p.as_bytes();
        !bytes.is_empty()
            && bytes
                .iter()
                .all(|b| b.is_ascii_digit() || *b == b'.' || *b == b'-')
            && p.parse::<f32>().is_ok()
    };
    if !parts.iter().all(|p| literal(p)) {
        return false;
    }
    // `[0, 0, 0, 0]` is fully transparent: "draw nothing", not black. `icons.rs` uses it to
    // knock the interior out of a mark, and it is not a colour anybody chose.
    //
    // An earlier version of **this** line compared the parts as strings against a prefix
    // strip, which made `"1.0"` count as transparent — so `[1.0, 1.0, 1.0, 1.0]`, the exact
    // literal the rule exists to catch, was **exempt**, and the mutation passed a second
    // time. The definition is arithmetic: every channel is zero.
    let transparent = parts.iter().all(|p| p.parse::<f32>() == Ok(0.0));
    !transparent
}

#[test]
fn every_distance_is_a_whole_number_of_spacing_units() {
    // "All distances are multiples of 4 px (`ui.spacing_unit`)".
    //
    // The chrome's **geometry** comes out of `ChromeConfig`, which reads
    // `ui.spacing_unit`. What is checked here is the rule that makes that possible: every
    // padding, gap and inset the painter adds on top of a configured height is a multiple
    // of the unit, so a density change moves the whole layout together.
    let unit = spacing_unit();
    assert!(
        unit >= 1.0,
        "ui.spacing_unit is {unit}, which cannot divide anything"
    );

    // The heights a person may set: the bands, the row height, the indent, the sidebar.
    let s = Settings::default();
    let heights = [
        ("ui.menu_bar_height", s.get_num("ui.menu_bar_height")),
        ("ui.toolbar_height", s.get_num("ui.toolbar_height")),
        (
            "ui.quick_connect_height",
            s.get_num("ui.quick_connect_height"),
        ),
        ("ui.tab_bar_height", s.get_num("ui.tab_bar_height")),
        ("ui.status_bar_height", s.get_num("ui.status_bar_height")),
        ("ui.tree_row_height", s.get_num("ui.tree_row_height")),
        ("ui.tree_indent", s.get_num("ui.tree_indent")),
    ];
    for (key, value) in heights {
        let v = value.unwrap_or_else(|| panic!("{key} is in the schema and has a number"));
        let n = (v / unit).round();
        assert!(
            (v / unit - n).abs() < 1e-6,
            "{key} is {v} px, which is not a whole number of {unit} px spacing units \
             ({:.3} units). Every distance is a multiple of ui.spacing_unit.",
            v / unit
        );
    }
}

fn spacing_unit() -> f32 {
    Settings::default()
        .get_num("ui.spacing_unit")
        .expect("ui.spacing_unit is in the schema and has a number")
}

#[test]
fn the_three_densities_move_the_row_height_and_nothing_else() {
    // "Three modes: comfortable / compact / dense (it changes the padding and the row
    // height)". A density that moved only the padding would be called "compact padding"
    // and the tree would be exactly as tall.
    let base = spacing_unit() * 5.0; // the shipped `ui.tree_row_height = 20` at unit 4
    let heights: Vec<f32> = Density::ALL
        .iter()
        .map(|d| d.row_px(base, spacing_unit()))
        .collect();
    assert!(
        heights[0] > heights[1] && heights[1] > heights[2],
        "the three densities do not give three descending row heights: {heights:?}"
    );
    let pads: Vec<f32> = Density::ALL
        .iter()
        .map(|d| d.pad_px(spacing_unit()))
        .collect();
    assert!(
        pads[0] >= pads[1] && pads[1] >= pads[2],
        "the padding does not shrink with density: {pads:?}"
    );
    assert!(
        pads[1] == pads[2],
        "compact and dense have the same padding ({}) but different row heights ({} vs \
         {}), so one of the two densities is padding-only, which is padding and \
         not a density",
        pads[1],
        heights[1],
        heights[2]
    );
    // Every one of them a whole number of spacing units, which is the whole point of
    // computing in units (see `design.rs`).
    for d in Density::ALL {
        for value in [d.row_px(base, spacing_unit()), d.pad_px(spacing_unit())] {
            let n = (value / spacing_unit()).round();
            assert!(
                (value / spacing_unit() - n).abs() < 1e-4,
                "{d} produced {value} px, which is not a whole number of {} px units",
                spacing_unit()
            );
        }
    }
}

#[test]
fn the_type_scale_is_three_sizes_and_two_weights() {
    // "3 sizes (`ui.type_scale = [11, 13, 15]`) + weights 400/600".
    let s = Settings::default();
    let scale = s
        .get("ui.type_scale")
        .and_then(|v| v.as_array().map(|a| a.to_vec()))
        .unwrap_or_default();
    assert_eq!(
        scale.len(),
        3,
        "ui.type_scale has {} entries ({scale:?}); it has three",
        scale.len()
    );
    // The schema's list kind holds **strings** — a numeric list would need a list kind
    // the schema does not have — so the values are parsed before they are compared. And
    // a value that does not parse is itself the finding: `config set ui.type_scale
    // '["big"]'` must not validate quietly and then draw nothing.
    let numbers: Vec<f64> = scale
        .iter()
        .map(|v| {
            v.as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .unwrap_or_else(|| panic!("ui.type_scale holds {v:?}, which is not a number"))
        })
        .collect();
    assert!(
        numbers.windows(2).all(|w| w[1] > w[0]),
        "ui.type_scale {numbers:?} is not in strictly ascending order"
    );

    let weights = s
        .get("ui.font_weights")
        .and_then(|v| v.as_array().map(|a| a.to_vec()))
        .unwrap_or_default();
    assert_eq!(
        weights.len(),
        2,
        "ui.font_weights has {} entries ({weights:?}); they are 400 and 600",
        weights.len()
    );
}

#[test]
fn the_focus_ring_is_two_accent_pixels_and_on() {
    // "An always-visible focus ring (a 2 px accent), never `outline: none` without a
    // replacement". Three separate claims and all three are checked here, because an
    // earlier version of this test only checked the schema key — which is a **number in a
    // table**, not the ring the window draws.
    let s = Settings::default();
    assert_eq!(
        s.get_bool("ui.focus_ring"),
        Some(true),
        "ui.focus_ring defaults to off, so the ring is not *always* visible"
    );
    assert_eq!(
        s.get_num("ui.focus_ring_px"),
        Some(2.0),
        "the ring is not 2 px wide"
    );

    // **The value the painter receives is checked in the other crate.**
    // `emuterra-ui/tests/design_system.rs` asserts what `ChromeConfig::from_settings` does
    // with these three keys, because `emuterra-ui` depends on `emuterra-session` and not
    // the other way round — a dev-dependency here to reach `ChromeConfig` would be a
    // cycle, and the cycle is the finding. What this side owns is the **rule**: 2 px, on,
    // and read from the schema.
}

#[test]
fn the_generated_themes_file_parses_and_matches_the_table() {
    // The file a person is invited to edit is **generated from the table**, so the two can
    // only disagree if the generator is broken. Asserted by re-reading the generated text
    // rather than by trusting `write_themes_toml`: a generator that emits a key the
    // parser does not read is a silent fault, and this is where it would show.
    let text = themes::write_themes_toml();
    for theme in themes::ALL_THEMES {
        let header = format!("[{}]", theme.name);
        assert!(
            text.contains(&header),
            "the generated themes.toml has no {} section, so `{name}` cannot be selected",
            header,
            name = theme.name
        );
        for role in Role::ALL {
            let needle = format!("\"{}\" = \"{}\"", role.key(), theme.hex_of(role));
            assert!(
                text.contains(&needle),
                "the generated themes.toml is missing `{role}` = `{}` for {name}, so a person \
                 who edits the file would edit a key the code never reads",
                theme.hex_of(role),
                name = theme.name
            );
        }
    }
}

#[test]
fn resolving_an_unknown_theme_says_so_rather_than_being_silent() {
    let ok = themes::resolve("dracula");
    assert_eq!(ok.theme.name, "dracula");
    assert!(ok.problem.is_none(), "a known theme reported a problem");

    let missing = themes::resolve("solarized-light");
    assert_eq!(
        missing.theme.name,
        themes::fallback().name,
        "an unknown theme did not fall back to the default"
    );
    let problem = missing
        .problem
        .expect("an unknown theme was resolved silently, which is the defect this guards");
    assert!(
        problem.contains("solarized-light"),
        "the message does not name what was asked for: {problem}"
    );
    for known in themes::names() {
        assert!(
            problem.contains(known),
            "the message does not list `{known}` as an alternative: {problem}"
        );
    }
}

#[test]
fn the_audit_would_notice_a_theme_that_broke() {
    // A test that only ever passes proves nothing. A theme with one role moved one step is
    // the smallest possible regression, and it must be reported.
    let mut broken = themes::ALL_THEMES[0];
    let found = themes::audit(&broken);
    assert!(
        found.is_empty(),
        "the shipped default theme does not pass its own audit"
    );

    // `text-muted` is the role the shipped chrome got wrong, so moving it to the value it
    // used to have must reproduce the measured failure.
    broken.hex[Role::ALL
        .iter()
        .position(|r| *r == Role::TextMuted)
        .expect("TextMuted is a role")] = "#3a3a3a";
    let found = themes::audit(&broken);
    assert!(
        !found.is_empty(),
        "moving text-muted to #3a3a3a changed no finding, so the audit is not looking at it"
    );
    assert!(
        found
            .iter()
            .any(|f| f.fg == Role::TextMuted && f.level == Level::Text),
        "the regression was found, but not as a text-level failure on text-muted: {:?}",
        found
    );
}

#[test]
fn every_pair_names_a_level_that_matches_what_it_is() {
    // The level of a pair is a judgement, so the judgements are written out where they can
    // be read and argued with. This test does not decide them; it makes sure a pair was
    // not left at a default and forgotten.
    for (i, p) in themes::PAIRS.iter().enumerate() {
        // Every text role must be audited at Text level against every background it is
        // drawn on, and nothing else. A `text-primary` at `Ui` level would be a 3:1 text
        // that passes and is unreadable.
        let is_text = matches!(
            p.fg,
            Role::TextPrimary | Role::TextMuted | Role::TextOnAccent
        );
        if is_text {
            assert_eq!(
                p.level,
                Level::Text,
                "pair {i} ({:?} on {:?}) draws text at {:?}; text is {}",
                p.fg,
                p.bg,
                p.level,
                Level::Text.as_str()
            );
        }
        // And a surface must never be the foreground of a pair.
        assert!(
            !matches!(
                p.fg,
                Role::Surface0 | Role::Surface1 | Role::Surface2 | Role::Surface3 | Role::Sunken
            ),
            "pair {i} ({:?} on {:?}) has a surface as its foreground; surfaces are \
             backgrounds, never what you read on",
            p.fg,
            p.bg
        );
    }
}

// ── the terminal palette ───────────────────────────────────
//
// A second table, a second audit and a second key, and the reason is in the ledger:
// the chrome's twenty roles and the terminal's sixteen colours are **different
// shapes**, and the chrome default stays `emuterra-dark` while the terminal's
// becomes `classic-dark`. Putting the palette in `Theme` would have forced all six
// chrome themes to carry nineteen values nobody sets.

use emuterra_session::themes::{PaletteSlot, PALETTE_COUNT};

/// The usual sixteen colours, the default text colour, the background and the cursor —
/// **exactly** the values spec table records, normal column first and bright second.
///
/// Read as literals rather than through `ALL_PALETTES[0]`, because a test that asks the
/// table what it says cannot notice the table changing.
#[test]
fn the_classic_dark_palette_is_the_specs_exact_colours() {
    let p = themes::resolve_palette("classic-dark").palette;
    assert_eq!(p.name, "classic-dark");
    assert_eq!(p.fg, "#ECECEC");
    assert_eq!(p.bg, "#1E1E1E");
    assert_eq!(p.cursor, "#B4B4C0");
    // 0..8 black, red, green, yellow, blue, magenta, cyan, white.
    assert_eq!(
        p.normal,
        ["#1E1E1E", "#FF6060", "#0EB16C", "#BEBE12", "#1296BE", "#FF4DFF", "#54CCEF", "#CCCCCC",]
    );
    // 8..16 the bright column.
    assert_eq!(
        p.bright,
        ["#808080", "#FF8080", "#18ED93", "#DEDC12", "#1BBAE9", "#FF7DFF", "#8EDDF4", "#CCCCCC",]
    );
}

/// **The sixth theme is a chrome, and the terminal keeps the usual colours.**.
///
/// A person on `emuterra-classic` gets a light window with a **dark** terminal. That is
/// only true because the two tables are separate: a [`themes::Theme`] has
/// twenty-one chrome roles and no terminal slot, `terminal.palette` has its own table,
/// and the well the grid sits in is the **palette's** background
/// (`emuterra-ui/src/chrome.rs`'s `terminal_background`). The sixth theme therefore
/// changes nothing about the terminal, and this is where that is checked from the
/// session side of the boundary.
///
/// The last assertion is the one a "hybrid" change could break: the classic chrome's
/// `sunken` is **white** — a light window's content well — and the terminal's background
/// is `#1E1E1E`. If the grid's well were ever taken from the chrome, this theme would
/// paint the terminal white, which is exactly the failure the sixth theme exists to
/// avoid.
#[test]
fn the_terminal_palette_is_not_the_chrome_theme() {
    // One palette, and the sixth theme did not add a second one. The table's own length
    // is not compared with the count here: a palette added without raising
    // `PALETTE_COUNT` fails to compile, the way a theme added without raising
    // `THEME_COUNT` does.
    assert_eq!(
        themes::PALETTE_COUNT,
        1,
        "a theme was added as a palette, or a palette was added with the sixth theme: the \
         chrome is `ui.theme` and the terminal is `terminal.palette`, and the classic theme \
         changes only the first"
    );
    assert_eq!(
        themes::ALL_THEMES.len(),
        6,
        "the sixth theme is the chrome's"
    );

    // The key's enum and its default are **not** asserted here:
    // `terminal_palette_defaults_to_classic_dark_and_the_schema_accepts_exactly_the_table`
    // owns that claim, and the schema passes `ALL_PALETTE_NAMES` and `DEFAULT_PALETTE`
    // by reference, so a second copy here could not fail for any reason of its own.
    //
    // This one can: the default is a literal a rename would leave behind, and a palette
    // named after a chrome theme would make the two tables reachable by one word.
    assert_eq!(themes::DEFAULT_PALETTE, "classic-dark");
    for name in themes::names() {
        assert!(
            !themes::ALL_PALETTE_NAMES.contains(&name),
            "the chrome theme `{name}` is also a palette name, so the two tables are one"
        );
    }

    let palette = themes::resolve_palette(themes::DEFAULT_PALETTE).palette;
    assert_eq!(
        palette.bg, "#1E1E1E",
        "the terminal's background moved with the chrome"
    );
    assert_eq!(palette.fg, "#ECECEC");
    assert_eq!(palette.cursor, "#B4B4C0");

    // And the two wells are different by design: the terminal is dark, the classic
    // chrome's content well is white. The window draws the grid on the **palette's**
    // background, so the theme can be light without the terminal becoming so.
    let terminal = themes::relative_luminance(palette.bg).expect("the palette parses");
    assert!(
        terminal < themes::DARK_SURFACE_LUMINANCE,
        "the terminal's background measures {terminal:.4}, so `emuterra-classic` would \
         give a person a light terminal as well as a light chrome"
    );
    let well = themes::relative_luminance(themes::CLASSIC.hex_of(Role::Sunken))
        .expect("the classic theme parses");
    assert!(
        well > themes::DARK_SURFACE_LUMINANCE,
        "the classic chrome's content well is {well:.4}, which is not a light plane — so \
         this test no longer draws the contrast between the two tables it exists for"
    );
    assert_ne!(
        themes::CLASSIC.hex_of(Role::Sunken),
        palette.bg,
        "the chrome's well and the terminal's background are the same colour, so the two \
         tables the hybrid palette rests on have been merged"
    );
}

/// `hex_at` is the xterm index, so SGR 30 and SGR 90 cannot disagree about which
/// value is which.
#[test]
fn the_palette_index_is_the_xterm_index() {
    let p = themes::resolve_palette("classic-dark").palette;
    for i in 0..8u8 {
        assert_eq!(p.hex_at(i), p.normal[i as usize], "index {i}");
        assert_eq!(p.hex_at(i + 8), p.bright[i as usize], "index {}", i + 8);
    }
    assert_eq!(p.hex_at(15), "#CCCCCC", "index 15 is bright white");
}

/// The key exists, defaults to `classic-dark`, and accepts **exactly** what the table
/// defines — read out of the table, not written beside it.
///
/// The shape of this test is the one `every_theme_the_schema_accepts_is_defined`
/// has for `ui.theme`, for the same reason: a schema that accepts a value nothing
/// defines is a lie with a type on it, and the bug it caught was five such values.
#[test]
fn terminal_palette_defaults_to_classic_dark_and_the_schema_accepts_exactly_the_table() {
    let spec = SPECS
        .iter()
        .find(|s| s.key == "terminal.palette")
        .expect("`terminal.palette` is in the schema");
    let accepted: Vec<&str> = spec.allowed.unwrap_or(&[]).to_vec();

    assert_eq!(
        accepted,
        themes::palette_names(),
        "the schema's enum and the palette table must be the same list"
    );
    assert_eq!(
        accepted.len(),
        PALETTE_COUNT,
        "and the count is written down"
    );

    let s = Settings::default();
    assert_eq!(
        s.get_str("terminal.palette"),
        Some(themes::DEFAULT_PALETTE),
        "the default has to be a name the key accepts, or a fresh install draws a \
         palette nothing can name"
    );
    assert_eq!(themes::DEFAULT_PALETTE, "classic-dark");
    assert!(accepted.contains(&themes::DEFAULT_PALETTE));
}

/// Every palette meets the audit. Empty findings is the claim; the pairs are in
/// `themes::PALETTE_PAIRS`.
#[test]
fn every_palette_meets_wcag_for_every_pair_the_terminal_draws() {
    assert!(
        !themes::ALL_PALETTES.is_empty(),
        "there is no palette to audit"
    );
    let mut all = Vec::new();
    for p in themes::ALL_PALETTES {
        all.extend(themes::audit_palette(p));
    }
    assert!(
        all.is_empty(),
        "the terminal palette fails WCAG where it is drawn:\n{}",
        all.iter()
            .map(|f| f.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Two pairs **cannot** reach text level, and both are the usual own values.
///
/// The ratios are asserted here to two decimals because "it fails" stops being
/// information the moment somebody asks by how much, and a doc comment is not
/// re-checked by anything.
#[test]
fn the_two_greys_that_cannot_reach_text_level_are_named_and_measured() {
    const EXEMPT: &[(PaletteSlot, f64)] = &[
        // SGR 30 on `#1E1E1E`: the colour is *the background*. It is 1.00:1 — the
        // output is invisible, and that is what a program asking for black means.
        (PaletteSlot::Ansi(0), 1.00),
        // SGR 90 (`#808080`) on `#1E1E1E`: 4.22:1, short of 4.5 and above 3.0.
        (PaletteSlot::Ansi(8), 4.22),
    ];

    let p = themes::resolve_palette("classic-dark").palette;
    let exempt: Vec<PaletteSlot> = themes::PALETTE_PAIRS
        .iter()
        .filter(|pair| pair.exempt.is_some())
        .map(|pair| pair.slot)
        .collect();

    assert_eq!(
        exempt,
        EXEMPT.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
        "the set of exempt pairs is a decision; a new one needs the decision written down, \
         not a silently added row"
    );

    for (slot, want) in EXEMPT {
        let (fg, bg) = slot.colours(p);
        let got = themes::contrast_ratio(fg, bg)
            .unwrap_or_else(|| panic!("{slot:?} is not a pair of colours this file can read"));
        assert!(
            (got - want).abs() < 0.005,
            "{slot:?} on the background is {got:.2}:1, and the record says {want:.2}:1. \
             Either the palette changed — which is a decision, not an accident — or the \
             number above is stale."
        );
        let pair = themes::PALETTE_PAIRS
            .iter()
            .find(|pair| pair.slot == *slot)
            .expect("an exempt slot is in the pair table");
        assert!(
            pair.exempt.is_some_and(|why| !why.trim().is_empty()),
            "{slot:?} is exempt and must say why: {pair:?}"
        );
    }
}

/// The audit would notice a palette that broke — the same mutation check
/// `the_audit_would_notice_a_theme_that_broke` makes for the chrome.
#[test]
fn the_palette_audit_would_notice_a_palette_that_broke() {
    let p = themes::resolve_palette("classic-dark").palette;
    assert!(
        themes::audit_palette(p).is_empty(),
        "the shipped palette does not pass its own audit"
    );

    let mut broken = *p;
    // One step of red: still a colour, still legible-ish, and it must be reported.
    broken.normal[1] = "#8a2f2f";
    let found = themes::audit_palette(&broken);
    assert!(
        found
            .iter()
            .any(|f| f.slot == PaletteSlot::Ansi(1) && f.level == themes::Level::Text),
        "a dimmed red changed no text-level finding, so the palette audit is not looking \
         at index 1: {found:?}"
    );

    // And the background itself: a palette whose background went pale must fail its
    // own default text, because nothing else in the table notices.
    let mut pale = *p;
    pale.bg = "#f0f0f0";
    let found = themes::audit_palette(&pale);
    assert!(
        found.iter().any(|f| f.slot == PaletteSlot::Fg),
        "a pale background changed no finding for the default text: {found:?}"
    );
}

/// An unknown palette name falls back **and says so**, the way a theme does.
///
/// The message is what the status strip shows, so it has to name the value that
/// was asked for and every name that would work.
#[test]
fn an_unknown_palette_falls_back_and_lists_the_names_that_work() {
    let r = themes::resolve_palette("no-such-palette");
    assert_eq!(r.palette.name, themes::DEFAULT_PALETTE);
    let problem = r.problem.expect("a fallback must say so");
    assert!(problem.contains("no-such-palette"), "{problem}");
    assert!(problem.contains("classic-dark"), "{problem}");
    assert_eq!(themes::resolve_palette("classic-dark").problem, None);
}

// ── the selection and the matches ─────────────────────────────
//
// A selection and a search match are an **opaque background override** drawn
// over the grid, and the text on them has to be readable. The two colours that
// carry text are therefore a **pair**, and a pair is a contrast question — so
// it is asked here, where the WCAG formula already is.

/// **The selection and the match defaults meet text contrast.**
///
/// Three pairs, and each one is a pair of **hexes the product ships**:
///
/// | what | background | text over it |
/// |---|---|---|
/// | the selection | `terminal.selection_color` | the palette's own text colour |
/// | the current match | `terminal.search_current` | the terminal's own background |
/// | any other match | `terminal.search_match` | the terminal's own background |
///
/// The two colours a match is drawn in are **light**, which is why the text on them
/// is the terminal's own **background** and not its foreground.
#[test]
fn the_selection_and_match_defaults_meet_text_contrast() {
    let s = Settings::default();
    let palette = themes::resolve_palette("classic-dark").palette;

    // The selection: its own colour, and the text colour the terminal draws
    // ordinary text in.
    let selection = s
        .get_str("terminal.selection_color")
        .expect("terminal.selection_color is in the schema");
    assert_eq!(
        selection, "#3a5fcd",
        "the selection's default changed, so the number below is stale"
    );
    // The current match, out of the schema.
    let current = s
        .get_str("terminal.search_current")
        .expect("terminal.search_current is in the schema");
    assert_eq!(
        current, "#ffd166",
        "the current match's default changed, so the number below is stale"
    );
    // The other matches: out of the schema, like the two above.
    let search_match = s
        .get_str("terminal.search_match")
        .expect("terminal.search_match is in the schema");
    assert_eq!(
        search_match, "#b38f00",
        "the match's default changed, so the number below is stale"
    );

    let pairs = [
        ("the selection", palette.fg, selection),
        ("the current match", palette.bg, current),
        ("a match", palette.bg, search_match),
    ];
    for (what, fg, bg) in pairs {
        let got = themes::contrast_ratio(fg, bg)
            .unwrap_or_else(|| panic!("{what}: {fg} on {bg} is not a pair this file can read"));
        assert!(
            got >= 4.5,
            "{what}: {fg} on {bg} is {got:.2}:1, short of the 4.5:1 that text needs. \
             The selection and the matches are drawn over the grid, so their text has \
             to be readable."
        );
    }
}

// -- the dim -------------------------------------------------------------

/// The **scrim** — the dim a panel lays over the window — is audited, and the
/// pair that is audited is the panel's **hairline** against it.
///
/// ## Why the hairline and not the panel's own surface
///
/// **That pair is arithmetically unreachable in three of the six themes** for a
/// dim that *darkens*, and the arithmetic is short:
///
/// | theme | `surface-1` | the scrim | the ratio |
/// |---|---|---|---|
/// | emuterra-dark | `#252526` | `#060608` | **1.32:1** |
/// | dracula | `#21222c` | `#0b0b12` | **1.24:1** |
/// | one-dark | `#21252b` | `#0b0d12` | **1.26:1** |
/// | solarized | `#073642` | `#00151a` | 1.44:1 |
/// | emuterra-light | `#ececf0` | `#101014` | 16.11:1 |
/// | emuterra-classic | `#e8e8e8` | `#101010` | 15.53:1 |
///
/// The floor is 1.5:1, and the dark themes cannot reach it with **any** colour
/// that darkens the window: the panel's own surface is already so close to black
/// that even pure black is only 1.37:1 away from it.
///
/// The choice made here is the one that can be **drawn** and that means
/// something: the veil is a dark colour, and what has to be visible against it is
/// the panel's **hairline**, which is the `border` role. That pair is the one the
/// window draws, and it is the one audited here.
///
/// The measured `surface-1`-on-`scrim` ratios are printed by
/// `the_surface_one_on_the_scrim_ratios_are_recorded` beside it, so the numbers
/// this rule is about are in the test output and not only in this comment.
#[test]
fn scrim_against_the_panel_border_meets_the_hairline_level() {
    for theme in themes::ALL_THEMES {
        let ratio = themes::contrast_ratio(theme.hex_of(Role::Border), theme.hex_of(Role::Scrim))
            .unwrap_or_else(|| panic!("{}: the scrim is not a colour", theme.name));
        assert!(
            ratio >= Level::Hairline.need(),
            "{}: the panel's hairline on the scrim is {ratio:.2}:1, and the floor is \
             {:.2}:1 — the panel's edge is what separates it from the dimmed window, \
             and an edge nobody can see is not an edge",
            theme.name,
            Level::Hairline.need(),
        );
    }
}

/// The `surface-1`-on-`scrim` ratios, **recorded**.
///
/// Not audited — the arithmetic above says they cannot reach 1.5:1 in three of
/// the six themes — but printed, because a rule that is not checked should at
/// least be *measured*, and because the numbers are the reason the audited pair
/// is the hairline.
#[test]
fn the_surface_one_on_the_scrim_ratios_are_recorded() {
    for theme in themes::ALL_THEMES {
        let ratio = themes::contrast_ratio(theme.hex_of(Role::Surface1), theme.hex_of(Role::Scrim))
            .unwrap_or_else(|| panic!("{}: the scrim is not a colour", theme.name));
        // The panel and the dim must be **different**: a ratio of 1.0 would mean
        // the panel is invisible against the veil.
        assert!(
            ratio > 1.05,
            "{}: the panel's surface and the scrim are the same colour ({ratio:.2}:1)",
            theme.name,
        );
        println!(
            "SCRIM {}: surface-1 on scrim {ratio:.2}:1, border on scrim {:.2}:1",
            theme.name,
            themes::contrast_ratio(theme.hex_of(Role::Border), theme.hex_of(Role::Scrim))
                .unwrap_or(0.0)
        );
    }
}

/// The scrim is **translucent**, and its alpha is the theme's own.
///
/// Two claims, and they are different: the veil has to be translucent at all
/// (an opaque scrim is a second modal, not a dim), and the strength of the veil
/// has to be the theme's number rather than a constant in the painter.
#[test]
fn the_scrim_is_translucent_and_its_alpha_is_the_theme_s_own() {
    for theme in themes::ALL_THEMES {
        assert!(
            theme.scrim_alpha > 0 && theme.scrim_alpha < 255,
            "{}: the scrim's alpha is {} — a veil of 0 is no veil and a veil of 255 \
             is a second modal",
            theme.name,
            theme.scrim_alpha,
        );
        let rgba = theme.scrim_rgba();
        assert!(
            (rgba[3] - f32::from(theme.scrim_alpha) / 255.0).abs() < 0.001,
            "{}: the scrim's alpha is {} in the theme and {} in the drawn colour",
            theme.name,
            theme.scrim_alpha,
            rgba[3],
        );
    }
}

/// The veil has to be **seen** over the terminal's own text.
///
/// The scrim is blended in linear light, so 50 % black over a light glyph is only a
/// quarter off in perceived brightness: in the dark theme the terminal behind a panel
/// read as "at full brightness". The veil is drawn above the terminal's glyphs (the
/// panel's layer comes after the base layer, which holds the grid's text), and its
/// strength is what this pins: a full-brightness glyph must lose at least 60 % of its
/// linear luminance, in every theme.
#[test]
fn the_veil_takes_the_terminal_text_well_below_full_brightness() {
    for theme in themes::ALL_THEMES {
        let alpha = f64::from(theme.scrim_alpha) / 255.0;
        // The terminal's glyphs are the palette's, not the chrome's text colour, and
        // the brightest of them is white: the worst case for a veil.
        let glyph = 1.0_f64;
        let veil = themes::relative_luminance(theme.hex_of(Role::Scrim))
            .unwrap_or_else(|| panic!("{}: the scrim is not a colour", theme.name));
        let dimmed = glyph * (1.0 - alpha) + veil * alpha;
        assert!(
            dimmed <= glyph * 0.40,
            "{}: text under the veil keeps {:.0} % of its luminance; the veil is too weak \
             to read as a dim over the terminal",
            theme.name,
            dimmed / glyph * 100.0,
        );
    }
}
