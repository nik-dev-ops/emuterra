//! The bounds a session is built with, and where they come from.
//!
//! ## Why this file exists
//!
//! `terminal.max_sequence_len` was in the schema and **read by nothing**: the
//! bound it names was the constant `OSC_MAX_BYTES` in the parser, and
//! `terminal.scrollback_lines` was read by nothing either — the window built
//! every terminal with `Terminal::new`. A key in the schema that nothing reads
//! is a promise the program does not keep.
//!
//! The claims here are about **the product**, not about a function: the
//! numbers the schema carries must reach the terminal that enforces them.

use emuterra_ui::session::limits_from_settings;

/// A settings value with the schema's defaults, one key changed.
fn settings_with(key: &str, value: &str) -> emuterra_session::Settings {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set(key, value)
        .unwrap_or_else(|e| panic!("the key {key} must be settable: {e}"));
    settings
}

#[test]
fn the_sequence_bound_comes_from_the_schema() {
    let limits = limits_from_settings(&settings_with("terminal.max_sequence_len", "512"));
    assert_eq!(
        limits.sequence_bytes, 512,
        "the bound on one escape sequence must be the one the schema names"
    );
}

#[test]
fn the_scrollback_limit_comes_from_the_schema() {
    let limits = limits_from_settings(&settings_with("terminal.scrollback_lines", "1234"));
    assert_eq!(
        limits.scrollback, 1234,
        "the scrollback limit must be the one the schema names"
    );
}

#[test]
fn the_defaults_are_the_schemas_defaults() {
    let limits = limits_from_settings(&emuterra_session::Settings::default());
    assert_eq!(limits.sequence_bytes, 4096);
    assert_eq!(limits.scrollback, 50_000);
    assert!(
        limits.grapheme_clustering,
        "the terminal clusters ZWJ sequences, so it says so"
    );
}

/// The grapheme-clustering switch reaches the terminal, and it governs the
/// **claim** the terminal makes about mode `2027`.
#[test]
fn the_grapheme_clustering_switch_reaches_the_terminal() {
    let limits = limits_from_settings(&settings_with("terminal.grapheme_clustering", "false"));
    assert!(!limits.grapheme_clustering);

    let mut terminal = emuterra_termcore::Terminal::with_limits(20, 3, limits);
    terminal.advance(b"\x1b[?2027$p");
    let replies = terminal.take_replies();
    assert_eq!(
        replies[0],
        b"\x1b[?2027;0$y".to_vec(),
        "a terminal that does not do it must answer 0 (not recognized)"
    );
}

/// The bound the schema names is the bound the terminal enforces.
///
/// This is the claim the other two are about: the number must reach the
/// parser, not merely be read.
#[test]
fn the_bound_the_schema_names_is_the_bound_the_terminal_enforces() {
    let limits = limits_from_settings(&settings_with("terminal.max_sequence_len", "256"));
    let mut terminal = emuterra_termcore::Terminal::with_limits(20, 3, limits);

    terminal.advance(format!("\x1b]0;{}\x07", "a".repeat(256)).as_bytes());
    assert_eq!(
        terminal.title().len(),
        256,
        "a payload of exactly the bound must be kept"
    );

    terminal.advance(format!("\x1b]0;{}\x07", "b".repeat(257)).as_bytes());
    assert_eq!(
        terminal.title(),
        "a".repeat(256),
        "a payload of one byte over the bound must be ignored, and the title \
         the terminal had must be the one that is still there"
    );
}

/// The **palette** the schema names reaches the terminal.
///
/// The claim is about the product: the window's terminal must draw the palette the
/// person chose, and it must draw it in the **same** session the metrics were built
/// from.
#[test]
fn the_palette_reaches_the_terminal() {
    use emuterra_ui::session::config_from_settings;

    let config = config_from_settings(
        &emuterra_session::Settings::default(),
        &emuterra_session::Paths::resolve(),
    );
    let table = emuterra_session::themes::resolve_palette("classic-dark").palette;
    let hex = |s: &str| emuterra_session::colour::hex_to_rgba(s).expect("the palette's own hex");
    let red = hex(table.hex_at(1));
    let configured = config.palette.get(1);
    assert!(
        (f32::from(configured.0) / 255.0 - red[0]).abs() < 0.01,
        "index 1 is the palette's red, not the xterm default's"
    );

    // And the terminal the product builds is that one.
    let terminal = emuterra_termcore::Terminal::with_config(20, 3, config.clone());
    assert_eq!(terminal.palette().get(1), configured);
    assert_eq!(
        terminal.configured_palette().get(1),
        configured,
        "and the configured palette is the reset target"
    );
}

/// The three overrides reach the palette too.
///
/// They are empty by default, and an override that is empty must not become a
/// colour of its own — that is the rule that keeps the palette the only place
/// any of the three values is written down.
#[test]
fn the_three_overrides_reach_the_palette() {
    use emuterra_ui::session::config_from_settings;

    let config = config_from_settings(
        &settings_with("terminal.foreground", "#ff8800"),
        &emuterra_session::Paths::resolve(),
    );
    let want = emuterra_session::colour::hex_to_rgba("#ff8800").expect("a hex");
    assert!(
        (f32::from(config.palette.fg().0) / 255.0 - want[0]).abs() < 0.01,
        "the override is the palette's default text colour"
    );
}

/// The **policy** reaches the terminal, and the three answers are three
/// different answers.
#[test]
fn the_colour_policy_reaches_the_terminal() {
    use emuterra_ui::session::config_from_settings;

    for (name, expected) in [
        ("set", emuterra_termcore::OscColors::Set),
        ("query", emuterra_termcore::OscColors::Query),
        ("off", emuterra_termcore::OscColors::Off),
    ] {
        let config = config_from_settings(
            &settings_with("terminal.osc_colors", name),
            &emuterra_session::Paths::resolve(),
        );
        assert_eq!(config.osc_colors, expected, "the policy for `{name}`");
        let terminal = emuterra_termcore::Terminal::with_config(20, 3, config);
        assert_eq!(terminal.osc_colors(), expected, "and the terminal has it");
    }
}

/// The default is **`set`**, and the schema says so.
///
/// A terminal that ignored the policy would draw the same colours either way,
/// so the default is stated here rather than left to be discovered.
#[test]
fn the_policy_defaults_to_set() {
    use emuterra_ui::session::config_from_settings;

    let settings = emuterra_session::Settings::default();
    assert_eq!(settings.str_or_default("terminal.osc_colors"), "set");
    assert_eq!(
        config_from_settings(&settings, &emuterra_session::Paths::resolve()).osc_colors,
        emuterra_termcore::OscColors::Set
    );
}

/// The scrollback's **shape** comes from the schema.
///
/// Four numbers and a directory: how many lines the history keeps, how many of
/// the newest stay plain, how many lines one compressed block holds, how many
/// lines stay in memory and where the file goes. They are **one decision** and
/// they are read together, so a session cannot be built with one bound from the
/// schema and three defaults.
#[test]
fn the_scrollback_shape_comes_from_the_schema() {
    let settings = settings_with("terminal.scrollback_hot_lines", "1234");
    let limits = limits_from_settings(&settings);
    assert_eq!(limits.scrollback_hot_lines, 1234);

    let settings = settings_with("terminal.scrollback_block_lines", "64");
    let limits = limits_from_settings(&settings);
    assert_eq!(limits.scrollback_block_lines, 64);

    let settings = settings_with("terminal.scrollback_spill_lines", "4321");
    let limits = limits_from_settings(&settings);
    assert_eq!(
        limits.scrollback_memory_lines, 4321,
        "`terminal.scrollback_spill_lines` finally has a reader"
    );
}

/// The spill directory is the **state directory** unless the settings name one.
#[test]
fn the_spill_directory_is_the_state_directory_unless_it_is_named() {
    use emuterra_ui::session::scrollback_spill_dir;
    let paths = emuterra_session::Paths::resolve();
    let settings = emuterra_session::Settings::default();
    assert_eq!(
        scrollback_spill_dir(&settings, &paths),
        Some(paths.scrollback_dir()),
        "empty means the state directory"
    );
    let settings = settings_with("terminal.scrollback_spill_dir", "/tmp/somewhere");
    assert_eq!(
        scrollback_spill_dir(&settings, &paths),
        Some(std::path::PathBuf::from("/tmp/somewhere"))
    );
}

/// A history that cannot be read back **says so**, and the row is a
/// placeholder.
///
/// *"a spill read failure draws a placeholder row and a
/// sentence, never a panic"*. The sentence goes on the **status strip**,
/// because a placeholder row with no explanation is a bug a person cannot
/// report.
#[test]
fn a_history_that_cannot_be_read_says_so_on_the_status_strip() {
    use emuterra_ui::app::TerminalApp;
    use emuterra_ui::session::Session;

    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut config = emuterra_termcore::TerminalConfig::default();
    config.limits.scrollback = 1000;
    config.limits.scrollback_hot_lines = 4;
    config.limits.scrollback_block_lines = 4;
    config.limits.scrollback_memory_lines = 8;
    config.scrollback_spill_dir = Some(dir.path().to_path_buf());

    let mut session = Session::spawn_with_config(
        emuterra_ui::session::configured_shell(&emuterra_session::Settings::default()),
        40,
        10,
        config,
    )
    .expect("a local shell");
    // Fill the history until it has spilled to the file.
    for i in 0..200 {
        let text = format!("line {i}\r\n");
        session.terminal_mut().advance(text.as_bytes());
    }
    let path = session
        .terminal()
        .scrollback()
        .spill_path()
        .expect("the history went to a file")
        .to_path_buf();
    // Corrupt it: the bytes there are not a block any more. The history holds
    // the file open and **locked**, and a byte-range lock refuses a write into
    // the locked range by another handle on Windows — so the file is truncated
    // instead, which is the same corruption (a block that ends in the middle of
    // itself) and is not a write into the locked bytes. See the same fixture in
    // `crates/emuterra-termcore/tests/scrollback.rs`.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("the spill file can be opened for the corruption");
    file.set_len(6).expect("the corruption");

    let settings = emuterra_session::Settings::default();
    let mut app = TerminalApp::with_session(
        "scrollback",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    // Scroll back into the history, so that the rows come out of the file.
    app.active_session_mut()
        .expect("the pane")
        .terminal_mut()
        // Far enough back that the rows come out of the **file** and not
        // out of the hot area: the newest few lines are plain. **Positive**
        // is towards the older output, which is what a wheel pushed away does.
        .scroll_by(100);
    // The **snapshot** is what reads the history — the same read the renderer
    // makes, and the one that fails.
    let _ = app.pane_snapshot(0).expect("the pane is there");
    app.tick();
    assert!(
        app.note().contains("scrollback"),
        "the strip says what went wrong: {:?}",
        app.note()
    );
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The **order** the person set reaches the terminal.
///
/// The key was in the schema and read by **nothing**: the kitty and iTerm2
/// decoders existed and were fuzzed, and no code chose between them in the
/// order the person wrote. The claim here is about the **product**: the
/// terminal the window builds must try the protocols in that order.
#[test]
fn the_image_protocol_order_reaches_the_terminal() {
    use emuterra_ui::session::config_from_settings;

    let config = config_from_settings(
        &settings_with("images.protocols", "[\"iterm2\", \"kitty\"]"),
        &emuterra_session::Paths::resolve(),
    );
    assert_eq!(
        config.image_protocols.names(),
        vec!["iterm2", "kitty"],
        "the order the person set is the order the terminal tries"
    );

    // And the default is the schema's own: kitty first, iTerm2 second.
    let default = config_from_settings(
        &emuterra_session::Settings::default(),
        &emuterra_session::Paths::resolve(),
    );
    assert_eq!(
        default.image_protocols.names(),
        vec!["kitty", "iterm2"],
        "the default order is the schema's own"
    );
}

/// The **synchronised output** timeout reaches the terminal.
///
/// The hold that keeps a full-screen redraw from flickering has to end even
/// when the program never resets the mode, and how long it lasts is the
/// person's setting (`terminal.sync_output_timeout_ms`).
#[test]
fn the_synchronised_output_timeout_reaches_the_terminal() {
    use emuterra_ui::session::config_from_settings;

    let config = config_from_settings(
        &settings_with("terminal.sync_output_timeout_ms", "400"),
        &emuterra_session::Paths::resolve(),
    );
    assert_eq!(
        config.sync_output_timeout_ms, 400,
        "the timeout the person set is the one the terminal holds the frame for"
    );

    // And the default is the schema's own.
    let default = config_from_settings(
        &emuterra_session::Settings::default(),
        &emuterra_session::Paths::resolve(),
    );
    assert_eq!(
        default.sync_output_timeout_ms, 150,
        "the default timeout is the schema's own"
    );
}
