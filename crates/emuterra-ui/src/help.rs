//! The Help page's and the About facts' **contents**, generated rather than written.
//!
//! The Help **panel** is a **page** now, and the panel's rows are gone: the page draws
//! [`crate::help_page::binding_rows`], which reads the table below through the window's
//! bindings. The table is the **one** home of the facts.
//!
//! The window's other texts are written by hand, and they can be: a string nobody has to
//! keep in step with a plan is a string worth writing. A list of **key bindings** is not
//! that.
//!
//! * [`Route::Bound`] carries an accessor into [`Bindings`], so the help prints **this
//!   person's** key — the one their `settings.toml` says, not the schema's default.
//! * [`Route::Planned`] carries **why the row has no key yet**, because a help window that
//!   lists twenty sequences and answers to none of the twelve that are not built is worse
//!   than one that says which are missing.
//!
//! ## The table holds **keys**, and the words are the catalogue's
//!
//! A `const` table of `&'static str` cannot hold a translation: the translation is a
//! runtime value. So the table holds the **catalogue's key** — the row's **identity**, the
//! way the toolbar's buttons hold theirs — and the sentence is read out of the catalogue
//! where the row is painted.

use emuterra_session::tr;

use crate::app::{Binding, Bindings};

/// How one row of the design is reached in this window.
#[derive(Clone, Copy)]
pub enum Route {
    /// The window reads the sequence from a settings key, through this accessor.
    Bound(fn(&Bindings) -> Vec<Binding>),
    /// The design's row with nothing behind it yet, and why.
    ///
    /// The reason is part of the value rather than something a caller supplies, for the
    /// reason `ChromeAction::NotBuilt`'s is: a row that says "no key yet" without saying
    /// what to use instead is a dead end in a help window.
    ///
    /// The payload is the **catalogue's key** of the reason, and not the
    /// reason itself: a reason a person reads is a sentence, and a sentence
    /// has to be translatable.
    Planned(&'static str),
}

/// One row of the design's binding table.
#[derive(Clone, Copy)]
pub struct BindingRow {
    /// The **catalogue's key** of the design's own name for the action — the
    /// row's **identity**.
    pub action_key: &'static str,
    /// The design's sequence cell, spelled the way **`settings.toml`** spells it, so
    /// [`display_sequence`] is the only thing that turns it into something to press.
    /// Two sequences are separated by ` / `, as the plan writes them.
    pub sequence: &'static str,
    /// Which of the two halves of the design this row is: a key the window has, or one
    /// it does not.
    pub route: Route,
}

impl BindingRow {
    /// The row's **action**, in the language the window speaks.
    ///
    /// The name a person reads is the catalogue's; the identity is
    /// [`BindingRow::action_key`], and the two are one fact.
    pub fn action(&self) -> String {
        tr!(self.action_key)
    }
}

/// The design, in its order and in its words.
///
/// The rest are `Planned`, with the reason in the same row.
///
/// *Quick connect* is `Ctrl+Shift+P` and **not** `Ctrl+P`, which is readline's and
/// Emacs's *previous line*.
pub const PLAN_BINDINGS: &[BindingRow] = &[
    BindingRow {
        action_key: "help.bindings.new-tab",
        sequence: "ctrl+shift+t",
        route: Route::Bound(|b| vec![b.new_tab]),
    },
    BindingRow {
        action_key: "help.bindings.close-tab",
        sequence: "ctrl+shift+w",
        route: Route::Bound(|b| vec![b.close_tab]),
    },
    BindingRow {
        action_key: "help.bindings.split-vertically",
        sequence: "ctrl+shift+e",
        route: Route::Bound(|b| vec![b.split_vertical]),
    },
    BindingRow {
        action_key: "help.bindings.split-horizontally",
        sequence: "ctrl+shift+o",
        route: Route::Bound(|b| vec![b.split_horizontal]),
    },
    BindingRow {
        action_key: "help.bindings.focus-cycle",
        sequence: "ctrl+tab / ctrl+shift+tab",
        route: Route::Bound(|b| vec![b.next_tab, b.prev_tab]),
    },
    // The **panes'** own cycle and the panes' swap. The row above is the
    // **tabs'** cycle — `Ctrl+Tab` belongs to the tab strip and a chord
    // cannot belong to two features.
    BindingRow {
        action_key: "help.bindings.focus-pane-cycle",
        sequence: "ctrl+alt+right / ctrl+alt+left",
        route: Route::Bound(|b| vec![b.next_pane, b.prev_pane]),
    },
    BindingRow {
        action_key: "help.bindings.swap-pane",
        sequence: "ctrl+shift+right / ctrl+shift+left",
        route: Route::Bound(|b| vec![b.swap_pane_next, b.swap_pane_prev]),
    },
    BindingRow {
        action_key: "help.bindings.session-browser",
        sequence: "ctrl+shift+s",
        route: Route::Bound(|b| vec![b.filter]),
    },
    // **`Ctrl+Shift+P` and not `Ctrl+P`**, for the reason the schema's row says:
    // `Ctrl+P` is readline's and Emacs's *previous line*.
    BindingRow {
        action_key: "help.bindings.quick-connect",
        sequence: "ctrl+shift+p",
        route: Route::Bound(|b| vec![b.quick_connect]),
    },
    // *View → Show sidebar*.
    BindingRow {
        action_key: "help.bindings.show-sidebar",
        sequence: "ctrl+shift+j",
        route: Route::Bound(|b| vec![b.sidebar_toggle]),
    },
    BindingRow {
        action_key: "help.bindings.tunnels-panel",
        sequence: "ctrl+shift+u",
        // The chord is **bound** now — the window's *Tools → Port forwarding…*
        // row opens the **same** panel, and the chord it prints beside it is
        // this person's chord (`ui.tunnels_key`).
        route: Route::Bound(|b| vec![b.tunnels]),
    },
    BindingRow {
        action_key: "help.bindings.terminal-search",
        sequence: "ctrl+shift+f",
        route: Route::Bound(|b| vec![b.find]),
    },
    BindingRow {
        action_key: "help.bindings.broadcast",
        sequence: "ctrl+shift+b",
        route: Route::Bound(|b| vec![b.broadcast]),
    },
    BindingRow {
        action_key: "help.bindings.parallel-exec-dialog",
        sequence: "ctrl+shift+x",
        // The chord is **bound** now — the window's *Tools → Run on many
        // hosts…* row opens the **same** panel, and the chord it prints beside
        // it is this person's chord (`ui.parallel_key`).
        route: Route::Bound(|b| vec![b.parallel]),
    },
    BindingRow {
        action_key: "help.bindings.copy",
        sequence: "ctrl+shift+c",
        route: Route::Bound(|b| vec![b.copy]),
    },
    BindingRow {
        action_key: "help.bindings.paste",
        sequence: "ctrl+shift+v",
        route: Route::Bound(|b| vec![b.paste]),
    },
    BindingRow {
        action_key: "help.bindings.clear-screen",
        sequence: "ctrl+shift+l",
        route: Route::Bound(|b| vec![b.clear_scrollback]),
    },
    BindingRow {
        action_key: "help.bindings.zoom",
        sequence: "ctrl+plus / ctrl+minus",
        route: Route::Bound(|b| vec![b.zoom_in, b.zoom_out]),
    },
    BindingRow {
        action_key: "help.bindings.font-size-reset",
        sequence: "ctrl+0",
        route: Route::Bound(|b| vec![b.zoom_reset]),
    },
    BindingRow {
        action_key: "help.bindings.repeat-last-command",
        sequence: "f3",
        // It puts the command **back** on the line and never runs it: the
        // bytes go out without a line ending, and the person presses `Enter`.
        route: Route::Bound(|b| vec![b.rerun]),
    },
    BindingRow {
        action_key: "help.bindings.new-window",
        sequence: "ctrl+shift+n",
        route: Route::Bound(|b| vec![b.new_window]),
    },
    BindingRow {
        action_key: "help.bindings.reload-ssh-config",
        sequence: "ctrl+shift+r",
        route: Route::Bound(|b| vec![b.reload_ssh_config]),
    },
    BindingRow {
        action_key: "help.bindings.profile-fps",
        sequence: "f12",
        route: Route::Bound(|b| vec![b.overlay]),
    },
    BindingRow {
        action_key: "help.bindings.detach-session",
        sequence: "ctrl+shift+d",
        // The chord moves the **focused pane** into a **new window of this
        // process**, with its session running. It is **bound** now, and the
        // binding is read from the schema — the table's sequence is the
        // schema's default.
        route: Route::Bound(|b| vec![b.detach_pane]),
    },
    BindingRow {
        action_key: "help.bindings.help",
        sequence: "f1",
        route: Route::Bound(|b| vec![b.help]),
    },
    // The keyboard's way into the chrome that had none. The menu bar opens with
    // its first **enabled** row highlighted, and the two region keys walk
    // Terminal → Tree → Tabs → Terminal in both directions.
    BindingRow {
        action_key: "help.bindings.open-menu-bar",
        sequence: "ctrl+f10",
        route: Route::Bound(|b| vec![b.menu_bar]),
    },
    BindingRow {
        action_key: "help.bindings.focus-region-forward",
        sequence: "ctrl+f6",
        route: Route::Bound(|b| vec![b.focus_region]),
    },
    BindingRow {
        action_key: "help.bindings.focus-region-back",
        sequence: "ctrl+shift+f6",
        route: Route::Bound(|b| vec![b.focus_region_back]),
    },
];

/// The heading the keyboard table is drawn under, and the test's handle on it.
pub const KEYBOARD_HEADING: &str = "help.keyboard-heading";

/// The heading the mouse table is drawn under.
pub const MOUSE_HEADING: &str = "help.mouse-heading";

/// `F1`, as the schema spells `ui.help_key` — read, not written out.
///
/// It was `pub const DEFAULT_HELP_KEY: &str = "f1"`, which is a second copy of a
/// default in the same crate as the window that reads it, and the two use sites here
/// (`help_rows`, the table below) each wanted "the help key with no settings object in
/// hand". `schema_help_key` answers that from `SPECS`.
pub fn schema_help_key() -> &'static str {
    emuterra_session::defaults::default_str("ui.help_key")
}

/// The panel's title, and what `Focus::Modal` was opened by.
pub const HELP_TITLE: &str = "help.title";

/// The About panel's title.
pub const ABOUT_TITLE: &str = "help.about-title";

/// Which half of the About facts a fact belongs to.
///
/// The old About panel had two headings — the build's own facts and *as this
/// window is configured* — and the page keeps that division as a **section** on
/// each fact rather than as a line between rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutSection {
    /// What this build is, and every file it reads or writes.
    Build,
    /// The settings this window is running with.
    AsConfigured,
}

impl AboutSection {
    /// The heading the Settings page draws above the section's facts.
    pub fn title(self) -> String {
        match self {
            AboutSection::Build => tr!("settings-page.about-build"),
            AboutSection::AsConfigured => tr!("settings-page.about-as-configured"),
        }
    }
}

/// One fact the About category shows: **a label, a value, and the section** it
/// sits in.
///
/// This is the page's vocabulary and not the modal's: a [`ModalRow`] is already
/// formatted (its two-space indent is a modal convention) and a page that drew a
/// list of them would be the modal's drawing inside a page.
/// Both readers — the page's group box and [`about_lines`] — read **this** list,
/// so the two cannot drift.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutFact {
    /// The half of the About facts this one belongs to.
    pub section: AboutSection,
    /// What the fact is — *Version*, *Settings file*, *Notices and licences*.
    pub label: String,
    /// What it says.
    pub value: String,
}

impl AboutFact {
    fn new(section: AboutSection, label: &str, value: impl Into<String>) -> Self {
        Self {
            section,
            label: label.to_string(),
            value: value.into(),
        }
    }
}

/// The build's facts, **structured** — the one home the About category and
/// [`about_lines`] read.
///
/// ## Why the paths are the point
///
/// A page that prints a version and nothing else is a plaque. The question a
/// person actually brings to it is "where do I edit that?" or "which file is it
/// reading my hosts from?", and `--ssh-config` exists — so a page that always
/// said `~/.ssh/config` would be wrong for anybody who used it. Every path
/// below therefore comes from the [`emuterra_session::paths::Paths`] the window
/// was started with, and
/// [`ssh_config_file`](emuterra_session::paths::Paths::ssh_config_file) is a
/// method rather than a field for exactly the reason `HOME` does not exist on
/// Windows.
///
/// ## Why the notices are here and not in the UI crate
///
/// The notices file **is** the licences, and *where it is* and *how many
/// entries it holds* are answered by [`emuterra_session::paths::find_notices`]
/// — the finder `emt licenses` calls. A second finder
/// in this crate would be the second answer to be avoided, so the value
/// below is that finder's answer, including its refusal when the file is not
/// there.
pub fn about_facts(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> Vec<AboutFact> {
    use AboutSection::{AsConfigured, Build};

    let found = emuterra_session::paths::find_notices_for_window();
    // A shipped build that cannot find its notices file shows no line about it: "not found" is a fact about a copied exe, not about the
    // program, and the installer puts the file beside it. A debug build keeps the
    // sentence, so a developer sees the fault.
    let show_notices = found.is_ok() || cfg!(debug_assertions);
    let notices = notices_value(found);

    let mut facts = vec![
        AboutFact::new(
            Build,
            &tr!("settings-page.about-version"),
            env!("CARGO_PKG_VERSION"),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-settings"),
            paths.settings_file().display().to_string(),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-ssh-config"),
            paths.ssh_config_file().display().to_string(),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-bookmarks"),
            paths.bookmarks_file().display().to_string(),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-logs"),
            paths.logs_dir().display().to_string(),
        ),
        // **What the program sends**: the position, in the page a person reads
        // when they ask "does this thing phone home?". The answer is the
        // **schema's own** — the two keys are read through the core's one
        // function, so the page and the command line cannot say different
        // things.
        AboutFact::new(
            Build,
            &tr!("settings-page.about-crash-files"),
            paths.crashes_dir().display().to_string(),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-telemetry"),
            telemetry_position(&emuterra_core::crash::TelemetrySettings::from_settings(
                settings,
            )),
        ),
        AboutFact::new(
            Build,
            &tr!("settings-page.about-command-line"),
            tr!("settings-page.about-command-line-value"),
        ),
        AboutFact::new(
            AsConfigured,
            &tr!("settings-page.about-theme"),
            settings.str_or_default("ui.theme"),
        ),
        AboutFact::new(AsConfigured, &tr!("settings-page.about-terminal-font"), {
            // The **words** are the catalogue's: the family is the
            // family's name and the size is the number, and the sentence
            // around them is the About page's.
            let family =
                family_or_bundled(settings.get_str("terminal.font_family"), "JetBrains Mono");
            let size = settings.num_or_default("terminal.font_size").to_string();
            tr!("help.font-at-size", "family" => &family, "size" => &size)
        }),
        AboutFact::new(
            AsConfigured,
            &tr!("settings-page.about-interface-font"),
            family_or_bundled(settings.get_str("ui.font_family"), "Inter"),
        ),
    ];
    if show_notices {
        // After the crash files and the telemetry, before the command line.
        let at = facts
            .iter()
            .position(|fact| fact.label == tr!("settings-page.about-command-line"))
            .unwrap_or(facts.len());
        facts.insert(
            at,
            AboutFact::new(Build, &tr!("settings-page.about-notices"), notices),
        );
    }
    facts
}

/// The telemetry position in the language the window speaks: the
/// core's own sentence is English, so the About page chooses the catalogue's
/// by the same facts.
fn telemetry_position(telemetry: &emuterra_core::crash::TelemetrySettings) -> String {
    if !telemetry.enabled {
        return tr!("help.telemetry-off");
    }
    match telemetry.crash_reports {
        emuterra_core::crash::CrashReports::Off => tr!("help.telemetry-on-crash-off"),
        emuterra_core::crash::CrashReports::Ask => tr!("help.telemetry-on-crash-ask"),
    }
}

/// The About-page sentence for the window finder's answer.
fn notices_value(
    result: Result<emuterra_session::paths::Notices, emuterra_session::paths::NoticesError>,
) -> String {
    match result {
        Ok(found) => {
            // The **words** are the catalogue's: the counts are the numbers
            // the finder found and the words around them are the sentence the
            // About page says.
            let path = found.path.display().to_string();
            let crates = found.crates.to_string();
            let assets = found.assets.to_string();
            tr!(
                "help.notices-found",
                "path" => &path,
                "crates" => &crates,
                "assets" => &assets
            )
        }
        // A sentence, never the raw OS error (`No such file (os error 2)`).
        Err(_) => tr!("help.notices-missing"),
    }
}

/// The About facts as plain text — the same facts, read as lines.
///
/// A **projection and not a second list**: the page draws the facts and this
/// returns them, so a fact the page shows and a line this returns cannot be
/// different. The heading lines are the sections' titles.
pub fn about_lines(
    settings: &emuterra_session::Settings,
    paths: &emuterra_session::paths::Paths,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut shown: Option<AboutSection> = None;
    for fact in about_facts(settings, paths) {
        if shown != Some(fact.section) {
            if shown.is_some() {
                lines.push(String::new());
            }
            lines.push(fact.section.title());
            shown = Some(fact.section);
        }
        lines.push(format!("  {:<18} {}", fact.label, fact.value));
    }
    lines
}

#[cfg(test)]
mod notices_tests {
    use super::*;
    use emuterra_session::paths::{find_notices_for_window_in, NOTICES_NAME};

    #[test]
    fn the_about_sentence_uses_the_window_finders_success_and_missing_answers() {
        let packaged = tempfile::tempdir().expect("packaged directory");
        let notices_path = packaged.path().join(NOTICES_NAME);
        std::fs::write(
            &notices_path,
            "crate: fixture-one 1.0 | MIT\ncrate: fixture-two 2.0 | MIT\nasset: fixture-font\n",
        )
        .expect("packaged notices written");
        let found = find_notices_for_window_in(Some(packaged.path()), packaged.path(), false)
            .expect("the window finder reads packaged notices");
        let found_sentence = notices_value(Ok(found));
        let path = notices_path.display().to_string();
        assert_eq!(
            found_sentence,
            tr!("help.notices-found", "path" => &path, "crates" => "2", "assets" => "1")
        );

        let missing = tempfile::tempdir().expect("empty directory");
        let error = find_notices_for_window_in(Some(missing.path()), missing.path(), false)
            .expect_err("the window finder reports absent packaged notices");
        let missing_sentence = notices_value(Err(error));
        assert_eq!(missing_sentence, tr!("help.notices-missing"));
        assert!(
            !missing_sentence.contains("os error") && !missing_sentence.contains("No such file"),
            "the About sentence hides the filesystem error: {missing_sentence}"
        );
    }
}

/// The family a setting names, or what the **bundled** face is when it names none.
///
/// Printing an empty family would say the window is drawing nothing, which is not what
/// an empty setting means, and the two faces are named here because a person reading
/// an About panel is usually asking "which font is this".
fn family_or_bundled(setting: Option<&str>, bundled: &str) -> String {
    match setting.map(str::trim) {
        Some(f) if !f.is_empty() => f.to_string(),
        // The **word** beside the bundled face is the catalogue's: the About
        // page says which face the build carries, in the language the page is
        // read in.
        _ => tr!("help.family-bundled", "family" => bundled),
    }
}

/// A `settings.toml` sequence written the way a person reads it: `Ctrl+Shift+F`,
/// `F12`, `Ctrl+plus`.
///
/// ## Why capitalised, and why only this function
///
/// [`Binding::spec`] is the **settings** spelling — it has to be, because that is the
/// string `parse_binding` reads back and a status strip that named a key no setting could
/// spell teaches nobody anything. A *panel* is the other case: `ctrl+shift+f` in a
/// table of twenty rows reads as a typo, and the plan itself writes its own table as
/// `Ctrl+Shift+F`.
///
/// The key part is left alone **except** for the two kinds that are not what they look
/// like: a single character is upper-cased (`ctrl+q` → `Ctrl+Q`, because `CTRL+Q` on a
/// keyboard is a capital) and a function key is (`f12` → `F12`, because the key is
/// labelled `F12`). `plus`, `minus` and `enter` keep their names — they are not on the
/// key, and `Ctrl++` names a sequence `parse_binding` cannot read.
pub fn display_sequence(spec: &str) -> String {
    let mut parts = spec.split('+');
    let key = parts.next_back().unwrap_or_default();
    let mut out = String::new();
    for modifier in parts {
        match modifier.trim() {
            "ctrl" => out.push_str("Ctrl+"),
            "shift" => out.push_str("Shift+"),
            "alt" => out.push_str("Alt+"),
            other => {
                out.push_str(other);
                out.push('+');
            }
        }
    }
    out.push_str(&display_key(key.trim()));
    out
}

/// The key part of a sequence, as the keyboard is labelled.
fn display_key(key: &str) -> String {
    if key.chars().count() == 1 {
        return key.to_uppercase();
    }
    if let Some(digits) = key.strip_prefix("f").or_else(|| key.strip_prefix("F")) {
        // `f12` → `F12`, and **only** when what follows is all digits: `fn` is not a
        // key this module invented, and printing it as `FN` would be a second guess
        // about a name `parse_binding` may one day accept.
        if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
            return format!("F{digits}");
        }
    }
    // `tab` → `Tab`: a named key is a **word the key is labelled with**, so it is spelled
    // the way the label is. The two that are not words are `plus` and `minus`.
    if matches!(key, "plus" | "minus") {
        return key.to_string();
    }
    let mut chars = key.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::new();
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
            out
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::parse_binding;

    #[test]
    fn a_sequence_is_written_the_way_the_keyboard_is_labelled() {
        for (spec, said) in [
            ("ctrl+shift+f", "Ctrl+Shift+F"),
            ("ctrl+q", "Ctrl+Q"),
            ("f12", "F12"),
            ("ctrl+plus", "Ctrl+plus"),
            ("ctrl+minus", "Ctrl+minus"),
            ("ctrl+0", "Ctrl+0"),
            ("ctrl+shift+tab", "Ctrl+Shift+Tab"),
            ("alt+enter", "Alt+Enter"),
        ] {
            assert_eq!(display_sequence(spec), said, "{spec}");
        }
        // The two that are **not** what they look like: neither is on the key, and
        // `Ctrl++` is a sequence `parse_binding` cannot read back.
        assert_ne!(display_sequence("ctrl+plus"), "Ctrl++");
        assert_ne!(display_sequence("ctrl+plus"), "Ctrl+=");
    }

    #[test]
    fn every_bound_row_prints_a_key_and_every_planned_row_says_why() {
        let bindings =
            Bindings::from_settings(&emuterra_session::Settings::default()).expect("bindings");
        for row in PLAN_BINDINGS {
            match row.route {
                Route::Bound(get) => {
                    let keys = get(&bindings);
                    assert!(
                        !keys.is_empty() && keys.iter().all(|b| !b.is_never()),
                        "{} is `Bound` and produced no key",
                        row.action_key
                    );
                    for k in &keys {
                        assert!(
                            parse_binding(&k.spec()).is_some(),
                            "{}: `{}` is not a sequence this window can read back",
                            row.action_key,
                            k.spec()
                        );
                    }
                }
                Route::Planned(reason_key) => {
                    let why = tr!(reason_key);
                    assert!(
                        why.len() > 4 && !why.ends_with("."),
                        "{} is `Planned` with no usable reason: {why:?}",
                        row.action_key
                    );
                }
            }
        }
    }

    /// The **page** and the plain text are the **same rows**.
    ///
    /// The page is the Help **panel**'s successor, and the two are **one**
    /// list: a projection that could differ from the page is a second list.
    #[test]
    fn the_help_lines_are_the_page_it_draws() {
        let bindings =
            Bindings::from_settings(&emuterra_session::Settings::default()).expect("bindings");
        let rows = crate::help_page::binding_rows(&bindings);
        let lines = crate::help_page::binding_lines(&bindings);
        let mut expected = Vec::new();
        let mut section: Option<&'static str> = None;
        for row in &rows {
            if section != Some(row.section) {
                section = Some(row.section);
                expected.push(emuterra_session::tr!(row.section).to_string());
            }
            expected.push(row.text());
        }
        assert_eq!(
            expected, lines,
            "a projection that could differ from the page is a second list"
        );
    }

    #[test]
    fn the_about_facts_name_every_file_it_reads() {
        let paths = emuterra_session::paths::Paths {
            config: "/cfg".into(),
            data: "/data".into(),
            cache: "/cache".into(),
            portable_base: None,
        };
        let said = about_lines(&emuterra_session::Settings::default(), &paths).join("\n");
        // The two file paths are built with `Path::join`, **not** written out.
        // `/cfg` is a Unix-absolute path and `join` produces `/cfg/settings.toml`
        // there, `\cfg\settings.toml` on Windows — and `display_path` only
        // normalises `\` to `/` **inside** the `~/` branch, because outside it the
        // native spelling is the one that identifies the file to the person
        // reading it. So the product was right and the literal was the Unix-only
        // half of the claim; it failed on the Windows runner with
        //
        //     /cfg/settings.toml is missing from:
        //       settings     /cfg\settings.toml
        for want in [
            paths.config.join("settings.toml"),
            paths.config.join("bookmarks.toml"),
        ] {
            assert!(
                said.contains(&want.display().to_string()),
                "{} is missing from:\n{said}",
                want.display()
            );
        }
        // The ssh config is the one `Paths::ssh_config_file` answers — under
        // `EMUTERRA_SSH_CONFIG` (every test run sets it) that is not a `.ssh`
        // path, so the claim is the function's answer and not the word `.ssh`.
        assert!(
            said.contains(&paths.ssh_config_file().display().to_string()),
            "the ssh config is missing from:\n{said}"
        );
        for want in ["config", env!("CARGO_PKG_VERSION"), "emt config"] {
            assert!(said.contains(want), "{want} is missing from:\n{said}");
        }
        // The schema explicitly requests Consolas, so the report names the configured face.
        assert!(said.contains("Consolas at 9.75 pt"), "{said}");
        assert!(said.contains("Inter (bundled)"), "{said}");
    }
}
