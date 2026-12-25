//! The **twelve sections** of the settings, their **groups**, and the rule that puts
//! every key of [`SPECS`] in exactly one group of exactly one section.
//!
//! ## Why this is in `emuterra-session` and not in the window
//!
//! Because the CLI has to answer the same question (`emt config list --section
//! SSH`) and **the CLI must not depend on the window**. One table, read by the window's
//! left category list, its group boxes and the shell, so the two cannot disagree about
//! which keys are in *SSH*.
//!
//! ## Why a table of patterns and not a list of keys
//!
//! The schema grows: a key added tomorrow must land in a group **by itself**, or the
//! page would show it nowhere. A group names its keys with **patterns** — an exact key,
//! a namespace (`ssh.kbdint.*`) or a suffix family (`terminal.*_key`) — and the most
//! specific pattern wins ([`group_of`]). A key no pattern knows answers `None`, and the
//! test that walks `SPECS` fails **with the key's name**; there is no catch-all, because
//! a catch-all is where a new key goes to be forgotten.
//!
//! ## What Advanced is
//!
//! Only the genuinely technical internals: the renderer's knobs, the engine's limits,
//! the interface's pixel metrics, the CLI's own keys and the inline-image limits. Every
//! other key has a place a person would look for it.

use crate::defaults::{spec_for, Kind, SPECS};

/// The twelve sections, **in the order the left list shows them**.
///
/// The names are **identifiers** (the catalogue row `settings-page.category-<id>` is the
/// word the page draws); the CLI accepts them case-insensitively, and the longer
/// spellings of [`canonical_section`].
pub const SECTIONS: &[&str] = &[
    "General",
    "Appearance",
    TERMINAL,
    "Mouse",
    "Keyboard",
    "Shell",
    "SSH",
    "Transfer",
    "Tunnels",
    "AI",
    "Search",
    ADVANCED,
];

/// The *Terminal* section's own name (the window opens it from the context menu).
pub const TERMINAL: &str = "Terminal";

/// The section for genuinely technical internals.
pub const ADVANCED: &str = "Advanced";

/// The section the page **opens on**.
pub const DEFAULT_SECTION: &str = "General";

/// One group box: the section it is in, its id (the catalogue row
/// `settings-page.group-<section>-<id>` is its title) and the patterns of its keys.
///
/// A pattern is an exact key (`ui.theme`), a prefix (`ssh.kbdint.*`), or a prefix and a
/// suffix around one `*` (`terminal.*_key`).
pub type GroupRow = (&'static str, &'static str, &'static [&'static str]);

/// **The** table: every group of every section, in the order they are drawn.
pub const GROUPS: &[GroupRow] = &[
    // ── General ───────────────────────────────────────────────────────────────
    (
        "General",
        "startup",
        &[
            "general.*",
            "ui.language",
            "ui.home_tab",
            "ui.background_activity",
            "ui.confirm_quit",
            "ui.onboarding_started",
            "ui.onboarding_do_not_show",
            "ui.onboarding_import_hosts_done",
            "ui.onboarding_connect_done",
            "ui.onboarding_find_files_done",
            "ui.recent_connections",
            "ui.sidebar_import_offered",
        ],
    ),
    ("General", "updates", &["update.*"]),
    ("General", "privacy", &["log.*", "telemetry.*"]),
    // ── Appearance ────────────────────────────────────────────────────────────
    (
        "Appearance",
        "theme",
        &[
            "ui.theme",
            "ui.accent",
            "ui.dark_title_bar",
            "ui.dialog_windows",
            "ui.follow_high_contrast",
        ],
    ),
    (
        "Appearance",
        "interface",
        &[
            "ui.show_help",
            "ui.font_family",
            "ui.ui_scale",
            "ui.density",
            "ui.chrome_font_pt",
            "ui.type_scale",
            "ui.font_weights",
            "ui.status_bar",
            "ui.focus_ring",
            "ui.screen_reader",
        ],
    ),
    (
        "Appearance",
        "motion",
        &["ui.animations", "ui.animation_ms"],
    ),
    (
        "Appearance",
        "sidebar",
        &[
            "ui.sidebar_width",
            "ui.sidebar_collapsed",
            "ui.sidebar_auto_collapse",
            "ui.sidebar_source",
            "ui.sidebar_sort",
            "ui.sidebar_folders_first",
            "ui.tree_badges",
            "ui.tree_badges_max",
            "ui.tree_indent",
            "ui.tree_row_height",
            "ui.tree_visible_rows",
        ],
    ),
    (
        "Appearance",
        "chrome-colours",
        &[
            "ui.*_bg",
            "ui.text_primary",
            "ui.text_muted",
            "ui.text_on_accent",
        ],
    ),
    // ── Terminal ──────────────────────────────────────────────────────────────
    (
        "Terminal",
        "text",
        &[
            "terminal.font_family",
            "terminal.font_fallback",
            "terminal.font_size",
            "terminal.min_font_size",
            "terminal.max_font_size",
            "terminal.font_zoom_step",
            "terminal.line_height",
            "terminal.font_ligatures",
            "terminal.padding_px",
            "terminal.underlines",
        ],
    ),
    // The **glyph decoration** mechanics — the synthetic bold offset, the
    // italic slant, the underline offset and the decoration thickness.
    //
    // They are **renderer parameters**, not a font choice: a person who makes
    // the terminal easier to read is choosing a family, a size and a line
    // height, and four numbers about how a glyph is drawn are a different
    // question — asked in a different box, under a title that says so.
    (
        "Terminal",
        "rendering",
        &[
            "terminal.bold_offset_px",
            "terminal.italic_slant",
            "terminal.underline_offset_px",
            "terminal.decor_thickness_px",
        ],
    ),
    ("Terminal", "cursor", &["terminal.cursor_*"]),
    (
        "Terminal",
        "colours",
        &[
            "terminal.palette",
            "terminal.foreground",
            "terminal.background",
            "terminal.bold_is_bright",
            "terminal.dim_bold",
            "terminal.selection_color",
            "terminal.search_current",
            "terminal.search_match",
            "terminal.url_underline",
            "terminal.osc_colors",
        ],
    ),
    ("Terminal", "syntax", &["terminal.syntax*"]),
    (
        "Terminal",
        "scrollback",
        &[
            "terminal.scrollback_lines",
            "terminal.scroll_on_output",
            "terminal.scroll_on_keystroke",
            "terminal.scrollbar",
            "terminal.scrollbar_fade_ms",
        ],
    ),
    ("Terminal", "bell", &["terminal.bell"]),
    (
        "Terminal",
        "behaviour",
        &["terminal.reflow", "terminal.sync_output_timeout_ms"],
    ),
    // ── Mouse & clipboard ─────────────────────────────────────────────────────
    (
        "Mouse",
        "selection",
        &[
            "terminal.copy_on_select",
            "terminal.selection_drag",
            "terminal.double_click_word_chars",
            "ui.double_click_ms",
        ],
    ),
    (
        "Mouse",
        "mouse",
        &[
            "terminal.right_click_action",
            "terminal.middle_click",
            "terminal.mouse_reporting",
            "terminal.mouse_bypass_modifier",
            "terminal.alt_scroll",
            "terminal.wheel_lines",
            "terminal.wheel_multiplier",
        ],
    ),
    (
        "Mouse",
        "clipboard",
        &[
            "terminal.paste_checks",
            "terminal.paste_confirm_risky",
            "terminal.paste_default_button",
            "terminal.bracketed_paste",
            "keyboard.paste_warning_kb",
            "terminal.osc52_*",
            "terminal.clipboard_timeout_ms",
            "terminal.clipboard_clear_s",
        ],
    ),
    (
        "Mouse",
        "links",
        &[
            "terminal.hyperlinks",
            "terminal.url_detection",
            "terminal.url_open_modifier",
            "terminal.url_allow_file",
        ],
    ),
    // ── Keyboard ──────────────────────────────────────────────────────────────
    (
        "Keyboard",
        "terminal-shortcuts",
        &["terminal.*_key", "terminal.copy_mode_keys"],
    ),
    (
        "Keyboard",
        "window-shortcuts",
        &["ui.*_key", "ai.palette_key"],
    ),
    ("Keyboard", "files-shortcuts", &["sftp.*_key"]),
    ("Keyboard", "behaviour", &["keyboard.*"]),
    // ── Shell & sessions ──────────────────────────────────────────────────────
    (
        "Shell",
        "shell",
        &[
            "terminal.default_shell",
            "terminal.shell_login",
            "terminal.shell_integration",
            "terminal.cwd_tracking",
            "terminal.drop_action",
            "terminal.focus_reporting",
        ],
    ),
    ("Shell", "bookmarks", &["bookmarks.*"]),
    ("Shell", "macros", &["macro.*"]),
    ("Shell", "serial", &["serial.*"]),
    ("Shell", "parallel", &["parallel.*"]),
    ("Shell", "export", &["export.*"]),
    // ── SSH ───────────────────────────────────────────────────────────────────
    ("SSH", "connection", &["ssh.*"]),
    (
        "SSH",
        "authentication",
        &[
            "ssh.max_auth_attempts",
            "ssh.key_scope",
            "ssh.keygen_type",
            "ssh.kbdint.*",
        ],
    ),
    (
        "SSH",
        "compatibility",
        &[
            "ssh.legacy_algorithms",
            "ssh.allow_legacy_algorithms_per_host",
            "ssh.sftp_subsystem",
            "ui.show_unsupported_algo_banner",
        ],
    ),
    (
        "SSH",
        "security",
        &[
            "ssh.store_known_hosts",
            "ssh.host_key_changed",
            "ssh.accept_and_log_hosts",
        ],
    ),
    (
        "SSH",
        "credentials",
        &[
            "ssh.save_passwords",
            "ssh.password_policy",
            "ssh.password_cache_idle_s",
            "ui.password_reveal_s",
            "secrets.*",
        ],
    ),
    // ── File transfer ─────────────────────────────────────────────────────────
    ("Transfer", "browser", &["sftp.*"]),
    (
        "Transfer",
        "queue",
        &[
            "transfer.confirm_before_overwrite",
            "transfer.atomic_replace",
            "transfer.atomic_replace_space_threshold_mb",
            "transfer.max_files",
            "transfer.global_max_files",
            "transfer.parallel_files",
            "transfer.max_depth",
            "transfer.show_throughput",
            "transfer.journal_interval_ms",
            "transfer.journal_path",
            "transfer.file_list_limit",
            "transfer.priority_levels",
            "transfer.rate_limit_*",
            "transfer.speed_limit_kib",
            "transfer.when_done",
            "transfer.profile",
            "transfer.auto.*",
            "transfer.max_ssh_connections",
            "transfer.max_channels",
            "transfer.max_memory_mb",
        ],
    ),
    ("Transfer", "performance", &["transfer.*"]),
    (
        "Transfer",
        "reliability",
        &[
            "transfer.retry.*",
            "transfer.timeout.*",
            "transfer.adaptive.*",
            "transfer.multiconn.*",
        ],
    ),
    (
        "Transfer",
        "verify",
        &["transfer.verify", "transfer.checksum_algo"],
    ),
    // ── Tunnels ───────────────────────────────────────────────────────────────
    ("Tunnels", "tunnels", &["tunnels.*"]),
    (
        "Tunnels",
        "reconnect",
        &[
            "tunnels.reconnect",
            "tunnels.reconnect_backoff_ms",
            "tunnels.reconnect_max_backoff_ms",
        ],
    ),
    // ── AI ────────────────────────────────────────────────────────────────────
    ("AI", "profile", &["ai.*"]),
    ("AI", "budget", &["ai.budget.*"]),
    ("AI", "retry", &["ai.retry.*", "ai.max_retries"]),
    ("AI", "mcp", &["ai.mcp.*"]),
    // ── Search & filter ───────────────────────────────────────────────────────
    ("Search", "search", &["ui.search_*", "ui.search_key"]),
    (
        "Search",
        "filter",
        &["ui.filter_max_rows", "ui.sidebar_filter_mode"],
    ),
    // ── Advanced ──────────────────────────────────────────────────────────────
    (
        "Advanced",
        "rendering",
        &[
            "ui.renderer",
            "ui.display_backend",
            "ui.dpi_aware",
            "ui.text_gamma",
            "terminal.atlas_dim",
            "terminal.px_per_pt",
            "terminal.subpixel_steps",
            "terminal.fallback_advance_em",
            "terminal.max_fps",
            "terminal.text_gamma",
            "terminal.text_gamma_2x",
            "terminal.text_gamma_inverted",
            "terminal.text_gamma_inverted_2x",
            "terminal.text_contrast",
            "terminal.cell_aspect_ratio",
        ],
    ),
    (
        "Advanced",
        "limits",
        &[
            "terminal.reflow_budget_ms",
            "terminal.max_sequence_len",
            "terminal.grapheme_clustering",
            "terminal.hyperlink_table_max",
            "terminal.shell_marks_max",
            "terminal.scrollback_hot_lines",
            "terminal.scrollback_spill_lines",
            "terminal.scrollback_block_lines",
            "terminal.scrollback_spill_dir",
            "terminal.mouse_motion_max_hz",
            "terminal.copy_max_bytes",
            "ui.rss_log_seconds",
            "ui.layout_save_debounce_ms",
            "ui.note_ms",
            "ui.tooltip_delay_ms",
            "general.lock_stale_ms",
            "general.lock_wait_ms",
        ],
    ),
    (
        "Advanced",
        "metrics",
        &[
            "ui.*_height",
            "ui.*_px",
            "ui.spacing_unit",
            "ui.border_units",
            "ui.corner_radius",
            "ui.scrollbar_width",
            "ui.side_tab_width",
            "ui.sidebar_max_fraction",
            "ui.dialog_list_rows",
            "ui.split_min_cols",
            "ui.split_min_rows",
        ],
    ),
    ("Advanced", "cli", &["cli.*"]),
    ("Advanced", "images", &["images.*"]),
];

/// How specifically `pattern` matches `key`: `None` for no match, otherwise a rank where
/// an exact key beats a prefix-and-suffix family, which beats a bare prefix, and a longer
/// pattern beats a shorter one of the same kind.
fn match_rank(pattern: &str, key: &str) -> Option<(u8, usize)> {
    match pattern.split_once('*') {
        None => (pattern == key).then_some((3, pattern.len())),
        Some((prefix, suffix)) => {
            let fits = key.len() >= prefix.len() + suffix.len()
                && key.starts_with(prefix)
                && key.ends_with(suffix);
            fits.then_some((
                if suffix.is_empty() { 1 } else { 2 },
                prefix.len() + suffix.len(),
            ))
        }
    }
}

/// Every group that claims `key`, with its rank (the test uses this to prove the
/// winner is unique).
pub fn claims_on(key: &str) -> Vec<(usize, (u8, usize))> {
    let mut claims = Vec::new();
    for (index, (_, _, patterns)) in GROUPS.iter().enumerate() {
        let best = patterns.iter().filter_map(|p| match_rank(p, key)).max();
        if let Some(rank) = best {
            claims.push((index, rank));
        }
    }
    claims
}

/// The group index (into [`GROUPS`]) `key` belongs to, or `None` when no pattern
/// knows it.
fn group_index(key: &str) -> Option<usize> {
    claims_on(key)
        .into_iter()
        .max_by_key(|(_, rank)| *rank)
        .map(|(index, _)| index)
}

/// The `(section, group id)` of `key`, or `None` when no pattern knows it.
pub fn group_of(key: &str) -> Option<(&'static str, &'static str)> {
    group_index(key).map(|i| (GROUPS[i].0, GROUPS[i].1))
}

/// The section `key` belongs to, or `None` when no rule knows it.
///
/// `None` and not a fallback: a key no pattern names is a **fault in the table**, and
/// the test that walks `SPECS` names it.
pub fn section_of(key: &str) -> Option<&'static str> {
    group_of(key).map(|(section, _)| section)
}

/// The section `key` belongs to, with *Advanced* for a key no rule knows.
///
/// The **product's** answer, the one the page draws; the test uses [`section_of`].
pub fn section_of_or_advanced(key: &str) -> &'static str {
    section_of(key).unwrap_or(ADVANCED)
}

/// The groups of `section` in the order they are drawn, each with its keys in the
/// schema's order. A group with no key is left out.
pub fn groups_of(section: &str) -> Vec<(&'static str, Vec<&'static str>)> {
    let mut out: Vec<(&'static str, Vec<&'static str>)> = Vec::new();
    for (index, (sec, id, _)) in GROUPS.iter().enumerate() {
        if *sec != section {
            continue;
        }
        let keys: Vec<&'static str> = SPECS
            .iter()
            .map(|s| s.key)
            .filter(|k| group_index(k) == Some(index))
            .collect();
        if !keys.is_empty() {
            out.push((id, keys));
        }
    }
    out
}

/// Keys the window writes for itself (state flags, not choices): the settings page
/// does not draw a row for them; the file, `config get` and `config set` keep them.
pub const INTERNAL_KEYS: &[&str] = &[
    "ui.onboarding_started",
    "ui.onboarding_do_not_show",
    "ui.onboarding_import_hosts_done",
    "ui.onboarding_connect_done",
    "ui.onboarding_find_files_done",
    "ui.sidebar_import_offered",
];

/// Whether `key` is one of [`INTERNAL_KEYS`] (hidden from the settings page).
pub fn is_internal(key: &str) -> bool {
    INTERNAL_KEYS.contains(&key)
}

/// The keys of `section` in the order the page draws them: group by group, and inside
/// a group in the schema's order. One order, so the shell and the window agree.
pub fn section_keys(section: &str) -> Vec<&'static str> {
    groups_of(section)
        .into_iter()
        .flat_map(|(_, keys)| keys)
        .collect()
}

/// How many keys `section` holds.
pub fn section_key_count(section: &str) -> usize {
    section_keys(section).len()
}

/// The longer spellings a person types for a section, matched after
/// [`slug`]: `--section "file transfer"` and `--section clipboard` both work.
const SECTION_ALIASES: &[(&str, &str)] = &[
    ("mouseclipboard", "Mouse"),
    ("mouseandclipboard", "Mouse"),
    ("clipboard", "Mouse"),
    ("shellsessions", "Shell"),
    ("shellandsessions", "Shell"),
    ("sessions", "Shell"),
    ("filetransfer", "Transfer"),
    ("files", "Transfer"),
    ("sftp", "Transfer"),
    ("searchfilter", "Search"),
    ("searchandfilter", "Search"),
    ("filter", "Search"),
];

/// The name with everything but letters and digits removed, lower-cased.
fn slug(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `name` is one of the twelve sections (or one of their longer spellings),
/// case-insensitively.
pub fn is_section(name: &str) -> bool {
    canonical_section(name).is_some()
}

/// The section `name` names, in the table's own spelling, or `None`.
pub fn canonical_section(name: &str) -> Option<&'static str> {
    let wanted = slug(name);
    if wanted.is_empty() {
        return None;
    }
    SECTIONS
        .iter()
        .copied()
        .find(|s| slug(s) == wanted)
        .or_else(|| {
            SECTION_ALIASES
                .iter()
                .find(|(alias, _)| *alias == wanted)
                .map(|(_, section)| *section)
        })
}

/// Whether `key`'s value is chosen from a **fixed list** — a `Select` row.
///
/// ## Why the kind and not the value
///
/// Because a *bool* and an *enum* are both "a value out of a set the schema
/// names", and the set is what the row offers. A string with no `allowed` list is
/// free text — a path, a font name — and a number is a number; neither is a
/// choice out of a list, and offering one would be a list of one.
pub fn is_chooseable(key: &str) -> bool {
    let Some(spec) = spec_for(key) else {
        return false;
    };
    match spec.kind {
        Kind::Bool => true,
        Kind::Str => spec.allowed.is_some(),
        _ => false,
    }
}

/// The values `key` may take, in the schema's order — and `None` for a key whose
/// value is free text.
///
/// A bool's two values are `true` and `false`, in that order, because that is the
/// order a person reads them in and the order the schema writes them in.
pub fn choices_of(key: &str) -> Option<Vec<&'static str>> {
    let spec = spec_for(key)?;
    match spec.kind {
        Kind::Bool => Some(vec!["true", "false"]),
        // `ui.theme` lists the built-ins, then the user's themes from `themes.toml`.
        Kind::Str if key == "ui.theme" => Some(crate::themes::selectable_names()),
        Kind::Str => spec.allowed.map(|a| a.to_vec()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key of the schema maps to exactly one group of exactly one section, and the
    /// walk is over [`SPECS`], so a key added tomorrow is checked the day it is added.
    #[test]
    fn every_key_maps_to_exactly_one_group_and_the_winner_is_unique() {
        for spec in SPECS {
            let claims = claims_on(spec.key);
            assert!(
                !claims.is_empty(),
                "`{}` is in no group: no pattern names it, so nobody would find it",
                spec.key
            );
            let best = claims.iter().map(|(_, rank)| *rank).max().unwrap();
            let winners: Vec<_> = claims.iter().filter(|(_, rank)| *rank == best).collect();
            assert_eq!(
                winners.len(),
                1,
                "`{}` is claimed equally by {} groups: {:?}",
                spec.key,
                winners.len(),
                winners
                    .iter()
                    .map(|(i, _)| (GROUPS[*i].0, GROUPS[*i].1))
                    .collect::<Vec<_>>()
            );
        }
        let total: usize = SECTIONS.iter().map(|s| section_keys(s).len()).sum();
        assert_eq!(total, SPECS.len(), "the sections hold {total} keys");
    }

    /// Group ids are unique inside a section, every group belongs to a section, and every
    /// exact pattern names a real key.
    #[test]
    fn the_table_is_well_formed() {
        for (section, id, patterns) in GROUPS {
            assert!(SECTIONS.contains(section), "`{section}` is not a section");
            assert_eq!(
                GROUPS
                    .iter()
                    .filter(|(s, i, _)| s == section && i == id)
                    .count(),
                1,
                "group `{section}/{id}` is listed twice"
            );
            for pattern in patterns.iter() {
                if !pattern.contains('*') {
                    assert!(
                        spec_for(pattern).is_some(),
                        "`{pattern}` in `{section}/{id}` is not a key of the schema"
                    );
                } else {
                    assert!(
                        SPECS.iter().any(|s| match_rank(pattern, s.key).is_some()),
                        "the pattern `{pattern}` in `{section}/{id}` matches no key"
                    );
                }
            }
        }
    }

    /// No section is empty, and no group the table lists is empty.
    #[test]
    fn no_section_and_no_group_is_empty() {
        for section in SECTIONS {
            assert!(section_key_count(section) > 0, "`{section}` is empty");
        }
        for (section, id, _) in GROUPS {
            assert!(
                groups_of(section).iter().any(|(g, _)| g == id),
                "group `{section}/{id}` holds no key"
            );
        }
    }

    /// Advanced holds **only** the internal families: the renderer's knobs, the engine's
    /// limits, the interface's pixel metrics, the CLI's keys and the image limits.
    #[test]
    fn advanced_holds_only_internals() {
        let families: &[&str] = &["rendering", "limits", "metrics", "cli", "images"];
        for (section, id, _) in GROUPS {
            if *section == ADVANCED {
                assert!(families.contains(id), "Advanced has the group `{id}`");
            }
        }
        for key in section_keys(ADVANCED) {
            let prefix = key.split('.').next().unwrap();
            assert!(
                ["terminal", "ui", "general", "cli", "images"].contains(&prefix),
                "`{key}` is a {prefix} key and is not an internal"
            );
        }
        for key in [
            "ssh.keepalive_interval_secs",
            "sftp.hidden_files",
            "transfer.verify",
            "tunnels.reconnect",
            "ai.enabled",
            "terminal.font_size",
            "ui.theme",
        ] {
            assert_ne!(
                section_of(key),
                Some(ADVANCED),
                "`{key}` is not an internal"
            );
        }
    }

    /// The names a person types.
    #[test]
    fn a_section_name_is_matched_loosely() {
        assert_eq!(canonical_section("ssh"), Some("SSH"));
        assert_eq!(canonical_section(" File transfer "), Some("Transfer"));
        assert_eq!(canonical_section("mouse & clipboard"), Some("Mouse"));
        assert_eq!(canonical_section("search-and-filter"), Some("Search"));
        assert_eq!(canonical_section("nosuch"), None);
        assert_eq!(canonical_section("   "), None);
    }

    /// A key no rule knows is named, not filed under *Advanced*.
    #[test]
    fn a_key_no_rule_knows_is_named() {
        assert_eq!(section_of("no_such_section.some_key"), None);
        assert_eq!(section_of_or_advanced("no_such_section.some_key"), ADVANCED);
        assert_eq!(
            group_of("ssh.kbdint.max_prompts"),
            Some(("SSH", "authentication"))
        );
        assert_eq!(
            group_of("terminal.copy_key"),
            Some(("Keyboard", "terminal-shortcuts"))
        );
        assert_eq!(group_of("ui.search_key"), Some(("Search", "search")));
        assert_eq!(
            group_of("ui.tree_row_height"),
            Some(("Appearance", "sidebar"))
        );
    }
}
