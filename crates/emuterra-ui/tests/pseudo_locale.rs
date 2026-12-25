//! The pseudo-locale and the accessibility snapshot door.
//!
//! Its own test binary: the translator is process-wide.

#[path = "support/pseudo.rs"]
mod pseudo;

use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;

const SIZE: (u32, u32) = (1400, 900);

fn an_app() -> TerminalApp {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let settings = emuterra_session::Settings::default();
    TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(font),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings"),
        60,
        ChromeConfig::from_settings(&settings),
    )
}

#[test]
fn the_window_at_rest_draws_pseudo_text_and_the_tree_reads_it() {
    emuterra_session::i18n::install(pseudo::translator());
    let mut app = an_app();
    let chrome = app.paint_frame(SIZE);
    let marked = chrome
        .labels
        .iter()
        .filter(|l| l.text.contains('⟦'))
        .count();
    assert!(
        marked > 0,
        "no label carries ⟦: {:?}",
        chrome.labels.iter().map(|l| &l.text).collect::<Vec<_>>()
    );

    let tree = app.a11y_snapshot(SIZE);
    let named = tree
        .update
        .nodes
        .iter()
        .filter(|(_, n)| n.label().is_some_and(|s| s.contains('⟦')))
        .count();
    assert!(
        named > 0,
        "no accessibility node is named from the catalogue"
    );
}

// The proof the gate is not vacuous, run by hand once: replace the toolbar
// label's `tr!` in `crates/emuterra-ui/src/chrome.rs` with an English literal and
// this test goes red naming `window at rest` and that text.

use std::collections::BTreeSet;

const DEMO_CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../ci/fixtures/demo/demo-ssh-config"
);

/// Words that are never translated, each with its reason.
const PRODUCT_WORDS: &[(&str, &str)] = &[
    ("emuterra", "the product's name"),
    ("ssh", "protocol name"),
    ("sftp", "protocol name"),
    ("scp", "protocol name"),
    ("sh", "the shell program the fixture launches (/bin/sh)"),
    ("x11", "protocol name"),
    ("tcp", "protocol name"),
    ("ip", "protocol name"),
    ("url", "an acronym every language keeps"),
    ("html", "a format name"),
    (
        "kib",
        "IEC size unit symbol, spelled the same in every language",
    ),
    ("mib", "IEC size unit symbol"),
    ("gib", "IEC size unit symbol"),
    ("bash", "a shell program's name"),
    ("zsh", "a shell program's name"),
    ("fish", "a shell program's name"),
    ("bashrc", "a shell start-up file's name"),
    ("zshrc", "a shell start-up file's name"),
    ("aa", "the case-sensitivity toggle's glyph"),
    ("pid", "an OS term printed as the OS spells it"),
];

/// The names printed on a keyboard's keys, which the chord formatter passes
/// through (`help::display_sequence` capitalises them, it does not translate).
const KEY_NAMES: &[&str] = &[
    "ctrl", "shift", "alt", "esc", "space", "tab", "enter", "insert", "delete", "home", "end",
    "pageup", "pagedown", "up", "down", "left", "right", "plus", "minus",
];

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphabetic() {
            cur.push(c);
        } else {
            if cur.len() >= 2 {
                out.push(cur.to_ascii_lowercase());
            }
            cur.clear();
        }
    }
    out
}

/// What the scene may print that is not catalogue text.
struct Data {
    /// Words from the fixture (host tree, home directory, working directory) and
    /// the short product list: allowed anywhere in a run.
    words: BTreeSet<String>,
    /// Whole values the settings pages print: an enum choice or a one-token
    /// default (`auto`, `block`, `session`). Allowed only as the **entire** run, spelled exactly (lower case, as `settings.toml` has it),
    /// so a value cannot hide the same English word used as a label.
    values: BTreeSet<String>,
    /// Key names, the formatter's spelling of every default chord. Allowed only
    /// in a chord-shaped run (see [`is_chord_run`]), so `Delete` as a button label
    /// is still a finding.
    chord_words: BTreeSet<String>,
}

fn data_of(app: &TerminalApp) -> Data {
    let mut set = BTreeSet::new();
    let config = std::fs::read_to_string(DEMO_CONFIG).expect("the demo config");
    for line in config.lines() {
        if line.starts_with(char::is_whitespace) {
            let t = line.trim();
            if !t.starts_with('#') {
                for w in t.split_whitespace().skip(1) {
                    set.extend(words(w));
                }
            }
        } else if let Some(header) = line.strip_prefix('#') {
            set.extend(words(header)); // a shouted column-0 comment is a group folder
        } else if let Some(rest) = line.strip_prefix("Host ") {
            set.extend(words(rest));
        }
    }
    set.extend(words(&fixture_home().to_string_lossy())); // where the fixture home lives
    if let Ok(entries) = std::fs::read_dir(fixture_home()) {
        for e in entries.flatten() {
            set.extend(words(&e.file_name().to_string_lossy())); // the fixture home's names
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        set.extend(words(&cwd.to_string_lossy()));
    }
    // The Generate-a-key form starts with this machine's `user@host` as the key's
    // comment: the machine's own name, not catalogue text (and not the same on two
    // machines).
    set.extend(words(&emuterra_core::keygen_file::default_comment()));
    // The Licences panel names the notices file by its path, and a path wraps at a
    // separator when the panel's 14 px text is wider than the row: the file's
    // own name is a fact of the build, not catalogue text.
    set.extend(words("THIRD-PARTY-NOTICES.txt"));
    // The Syntax definitions editor prints the directory the definitions live in
    // **and** the file it edits: the platform's own config path and the
    // definition's own file, both facts of the machine. Where the platform
    // gives no config directory (this test sets `HOME`/`USERPROFILE` to a
    // fixture, and Windows then answers none) it is the relative fallback —
    // and the field that shows it is cut by an ellipsis in the middle of its
    // last segment.
    let syntax_dir = emuterra_session::Paths::resolve().syntax_dir();
    set.extend(words(&syntax_dir.to_string_lossy()));
    // The **file** the editor names: the directory's own last segment plus the
    // slot's name and the `.msyn` extension. The slot is the one the window
    // opens the editor on (`custom-1`).
    set.extend(words(&syntax_dir.join("custom-1.msyn").to_string_lossy()));
    set.insert("msyn".to_string());
    for (w, _) in PRODUCT_WORDS {
        set.insert((*w).to_string());
    }
    // the rc-file block the shell-integration page shows is a script, not chrome
    set.extend(words(emuterra_session::shell_integration::BLOCK_BEGIN));
    set.extend(words(emuterra_session::shell_integration::BLOCK_END));

    let mut values = BTreeSet::new();
    let mut chord_words: BTreeSet<String> = KEY_NAMES.iter().map(|k| (*k).to_string()).collect();
    for spec in emuterra_session::defaults::SPECS {
        // A **choice** of an enum setting is shown as a catalogue word
        // (`setting_labels::value_label`). `browser`, `reuse`, `placeholder` in
        // the sr-Latn Settings page) is a finding here.
        let technical = |v: &str| emuterra_ui::setting_labels::value_label(spec.key, v) == v;
        for v in spec.allowed.unwrap_or(&[]) {
            if technical(v) {
                values.insert((*v).to_string());
            }
        }
        if !spec.default.contains(' ') && (spec.allowed.is_none() || technical(spec.default)) {
            values.insert(spec.default.to_string());
        }
        if spec.grammar.is_some() {
            for part in spec.default.split(' ') {
                chord_words.extend(words(&emuterra_ui::help::display_sequence(part)));
            }
        }
    }
    for b in emuterra_session::keybinds::bindings(&emuterra_session::Settings::default(), None) {
        chord_words.extend(words(&emuterra_ui::help::display_sequence(&b.sequence)));
    }
    let _ = app;
    Data {
        words: set,
        values,
        chord_words,
    }
}

/// A run that is a key chord: it has a `+`-joined name or a lone key letter
/// (`Ctrl+Shift+F`, `q Esc`), and nothing else.
fn is_chord_run(text: &str) -> bool {
    let t = text.trim().trim_end_matches('…');
    t.contains('+') || t.split_whitespace().any(|w| w.chars().count() == 1)
}

/// What is left of a run once every `⟦…⟧` segment is removed.
fn residue(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '⟦' => depth += 1,
            '⟧' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// Colours are values, not words: `#3a6ea5`.
fn without_hex(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' {
            let mut hex = String::new();
            while let Some(n) = chars.peek().filter(|n| n.is_ascii_hexdigit()) {
                hex.push(*n);
                chars.next();
            }
            if !matches!(hex.len(), 3 | 4 | 6 | 8) {
                out.push('#');
                out.push_str(&hex);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A line of the shell-integration page's rc-file block: a comment or the
/// `if [ -f … ]; then . …; fi` line. Script text the product writes into a
/// start-up file, shown as the terminal grid shows a program's output.
fn is_script_line(text: &str) -> bool {
    text.starts_with("# ") || text.starts_with("if [") || text.contains("-shell-integration/")
}

/// Identifiers the schema defines: every setting key, the key's segments and a
/// binding's stem (`session_browser` for `ui.session_browser_key`; the Keybindings
/// dialog names actions by catalogue labels, not ids). A run that is
/// **exactly** one of them is a technical name, not a sentence.
fn identifiers() -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    for spec in emuterra_session::defaults::SPECS {
        ids.insert(spec.key.to_string());
        for seg in spec.key.split('.') {
            ids.insert(seg.to_string());
            if let Some(stem) = seg.strip_suffix("_key") {
                ids.insert(stem.to_string());
            }
        }
    }
    ids
}

/// A comma-separated run of a **list** setting's own ids (`homograph,
/// pipe_to_shell`), in the order of one default and spelled as it is there. One id
/// alone is not a list, so a word used as a label is still a finding.
fn is_id_list(text: &str) -> bool {
    let shown: Vec<&str> = text
        .split(',')
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .collect();
    shown.len() > 1
        && emuterra_session::defaults::SPECS
            .iter()
            .filter(|spec| spec.default.starts_with('['))
            .any(|spec| {
                let ids: Vec<&str> = spec
                    .default
                    .trim_matches(['[', ']'])
                    .split(',')
                    .map(|id| id.trim().trim_matches('"'))
                    .collect();
                let (last, whole) = shown.split_last().expect("more than one id");
                ids.starts_with(whole)
                    && ids.get(whole.len()).is_some_and(|id| id.starts_with(last))
            })
}

/// `text` with every dotted setting key (`ui.theme`) removed: the technical-names
/// mode prints the key after the label. A key the label column cuts with an
/// ellipsis (`general.sing…`) is the **front of a key** and is removed too.
fn strip_keys(text: &str, ids: &BTreeSet<String>) -> String {
    text.split([' ', '(', ')'])
        .filter(|w| {
            let cut = w.trim_end_matches('…');
            let a_key = w.contains('.') && ids.contains(*w);
            // A key cut right at its first segment (`general…`) is a front too:
            // the label column is wider, so less of the key fits.
            let the_front_of_a_key = cut.len() < w.len()
                && ((cut.contains('.')
                    && ids.iter().any(|id| id.contains('.') && id.starts_with(cut)))
                    || ids
                        .iter()
                        .any(|id| id.contains('.') && id.starts_with(&format!("{cut}."))));
            !(a_key || the_front_of_a_key)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

struct Walk {
    surfaces: usize,
    judged: usize,
    findings: BTreeSet<String>,
    ids: BTreeSet<String>,
}

impl Walk {
    fn judge(&mut self, surface: &str, app: &mut TerminalApp, data: &Data) {
        let chrome = app.paint_frame(SIZE);
        let mut runs: Vec<(String, String)> = chrome
            .labels
            .iter()
            .map(|l| (format!("({:.0},{:.0})", l.x, l.y), l.text.clone()))
            .collect();
        let tree = app.a11y_snapshot(SIZE);
        for (id, node) in &tree.update.nodes {
            if let Some(label) = node.label() {
                runs.push((format!("a11y {id:?}"), label.to_string()));
            }
        }
        self.surfaces += 1;
        for (at, text) in runs {
            self.judged += 1;
            if self.ids.contains(text.trim()) {
                continue; // the run is exactly a setting key or binding name
            }
            if emuterra_ui::settings_preview::SAMPLE.contains(&text.trim()) {
                // The **terminal preview** draws a terminal's own output (the
                // sample of `settings_preview`), and a terminal's output is
                // not a sentence of the catalogue — it is what the remote
                // program printed. The picture is the one surface that shows
                // text on purpose.
                continue;
            }
            if is_script_line(&text) {
                continue;
            }
            let text = strip_keys(&text, &self.ids);
            let left = without_hex(&residue(&text));
            let cut = left.trim_end().ends_with('…');
            let whole = left.trim().trim_end_matches('…').to_string();
            if data.values.contains(&whole)
                || (cut && data.values.iter().any(|v| v.starts_with(&whole)))
            {
                continue; // the run is one setting value
            }
            if is_id_list(&whole) {
                continue; // the ids of a list setting, as `settings.toml` has them
            }
            let chord = is_chord_run(&left);
            let ws = words(&left);
            for (i, w) in ws.iter().enumerate() {
                // a run cut by an ellipsis ends in the front of a longer word
                if cut
                    && i + 1 == ws.len()
                    && data
                        .words
                        .iter()
                        .chain(data.chord_words.iter())
                        .any(|d| d.starts_with(w.as_str()))
                {
                    continue;
                }
                if data.words.contains(w) || (chord && data.chord_words.contains(w)) {
                    continue;
                }
                // a path cut by a middle ellipsis (`Loca…eudo`): the word before
                // the cut is the front of a data word, the word after its end
                let lower = left.to_lowercase();
                if (lower.contains(&format!("{w}…"))
                    && data.words.iter().any(|d| d.starts_with(w.as_str())))
                    || (lower.contains(&format!("…{w}"))
                        && data.words.iter().any(|d| d.ends_with(w.as_str())))
                {
                    continue;
                }
                self.findings
                    .insert(format!("{surface} {at}: {text:?} -> {w}"));
            }
        }
    }
}

fn fixture_home() -> std::path::PathBuf {
    std::env::temp_dir().join("emuterra-pseudo-home")
}

fn set_up() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        std::env::set_var("EMUTERRA_SSH_CONFIG", DEMO_CONFIG);
        // The window lists the home directory (Files page, upload): a fixture one,
        // never the developer's own.
        let home = fixture_home();
        std::fs::create_dir_all(home.join("projects")).unwrap();
        std::fs::write(home.join("notes.txt"), "example").unwrap();
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
        emuterra_session::i18n::install(pseudo::translator());
    });
}

/// Actions that need a connection, an OS dialog or the real window, by name.
const SKIPPED: &[(&str, &str)] = &[
    ("Quit", "closes the window the test runs in"),
    ("CheckForUpdates", "asks the network"),
];

#[test]
fn every_surface_draws_only_catalogue_text() {
    set_up();
    // Removes the fixture home when the test ends, even by a panic.
    struct HomeGuard;
    impl Drop for HomeGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(fixture_home());
        }
    }
    let _home_guard = HomeGuard;
    let mut walk = Walk {
        surfaces: 0,
        judged: 0,
        findings: BTreeSet::new(),
        ids: identifiers(),
    };
    let data = data_of(&an_app());
    let mut skipped: Vec<String> = Vec::new();
    let skip = |action: &emuterra_ui::chrome::ChromeAction, skipped: &mut Vec<String>| {
        let name = format!("{action:?}");
        let head = name.split('(').next().unwrap_or("").to_string();
        if let Some((_, why)) = SKIPPED.iter().find(|(n, _)| *n == head) {
            let line = format!("{head}: {why}");
            if !skipped.contains(&line) {
                skipped.push(line);
            }
            true
        } else {
            false
        }
    };

    walk.judge("window at rest", &mut an_app(), &data);

    // 2. every menu-bar menu open, every row run once.
    for menu in emuterra_ui::menu_bar::MENUS.iter() {
        let mut app = an_app();
        assert!(app.open_menu_bar(menu.label), "{} opens", menu.label);
        walk.judge(&format!("menu {}", menu.label), &mut app, &data);
        for (i, row) in app.open_menu_rows().into_iter().enumerate() {
            if skip(&row.action, &mut skipped) {
                continue;
            }
            let mut app = an_app();
            app.open_menu_bar(menu.label);
            app.run_chrome_action_value(&row.label, row.action);
            walk.judge(
                &format!("menu {} row {i} ({:?})", menu.label, row.action),
                &mut app,
                &data,
            );
        }
    }
    for (name, action) in emuterra_ui::chrome::MENU_ACTIONS {
        if skip(action, &mut skipped) {
            continue;
        }
        let mut app = an_app();
        app.run_chrome_action_value(name, *action);
        walk.judge(&format!("menu action {name}"), &mut app, &data);
    }
    for (name, action, _) in emuterra_ui::chrome::TOOLBAR_ACTIONS {
        if skip(action, &mut skipped) {
            continue;
        }
        let mut app = an_app();
        app.run_chrome_action_value(name, *action);
        walk.judge(&format!("toolbar {name}"), &mut app, &data);
    }

    // 3. the context menu, and every row of every context table.
    let mut app = an_app();
    app.open_context_menu((400.0, 300.0));
    walk.judge("context menu", &mut app, &data);
    use emuterra_ui::context_menu as cm;
    let tables: [(&str, &[cm::ContextItem]); 11] = [
        ("terminal", &cm::ITEMS),
        ("host", &cm::HOST_ITEMS),
        ("host-no-key", &cm::HOST_ITEMS_NO_KEY),
        ("folder-rotate", &cm::FOLDER_ITEMS_ROTATE),
        ("folder-install", &cm::FOLDER_ITEMS_INSTALL),
        ("tree-empty", &cm::TREE_EMPTY_ITEMS),
        ("sftp-row", &cm::SFTP_ROW_ITEMS),
        ("sftp-file-row", &cm::SFTP_FILE_ROW_ITEMS),
        ("sftp-empty", &cm::SFTP_EMPTY_ITEMS),
        ("tunnel", &cm::TUNNEL_ITEMS),
        ("none", &[]),
    ];
    for (table, items) in tables {
        for item in items {
            let mut app = an_app();
            app.run_context_action(item.action);
            walk.judge(
                &format!("context {table} {}", item.label_key),
                &mut app,
                &data,
            );
        }
    }

    // 3b. surfaces that must not show English: the sidebar's
    // ungrouped root, the Help page, the Files page and the tunnels panel.
    {
        use emuterra_ui::chrome::{RowKind, TreeRow};
        let rows = vec![TreeRow {
            depth: 1,
            label: emuterra_session::hosts::BOOKMARKS.to_string(),
            kind: RowKind::Folder { expanded: true },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }];
        let mut app = an_app().with_tree(rows, "demo");
        walk.judge("sidebar bookmarks root", &mut app, &data);
        let mut app = an_app();
        app.show_help_page();
        walk.judge("help page", &mut app, &data);
        let mut app = an_app();
        app.open_files_tab();
        walk.judge("files page", &mut app, &data);
        let mut app = an_app();
        app.open_tunnel_form();
        walk.judge("tunnel form", &mut app, &data);
        let mut app = an_app();
        app.enter_copy_mode();
        walk.judge("copy mode", &mut app, &data);
        // The move-to-folder prompt (a pick list) and a duplicated title.
        let mut app = an_app();
        app.open_tree_prompt(emuterra_ui::tree_menu::move_to_folder_prompt("web-1"));
        walk.judge("move to folder prompt", &mut app, &data);
        let mut app = an_app();
        app.open_tree_prompt(emuterra_ui::tree_menu::rename_host_prompt("web-1"));
        walk.judge("rename host prompt", &mut app, &data);
        let mut app = an_app();
        app.reload_ssh_config();
        walk.judge("reload ssh config status", &mut app, &data);
    }

    // 4. every Settings category.
    for section in emuterra_session::sections::SECTIONS {
        let mut app = an_app();
        assert!(app.show_settings_page_section(section), "{section} opens");
        walk.judge(&format!("settings {section}"), &mut app, &data);
    }

    println!(
        "pseudo walk: {} surfaces, {} runs judged, {} actions skipped: {skipped:?}",
        walk.surfaces,
        walk.judged,
        skipped.len()
    );
    assert_eq!(skipped.len(), 2, "the skip list grew: {skipped:?}");
    assert!(
        walk.findings.is_empty(),
        "{} findings:\n{}",
        walk.findings.len(),
        walk.findings.iter().cloned().collect::<Vec<_>>().join("\n")
    );
}
