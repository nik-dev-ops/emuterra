//! The **pager** — `cli.pager` and `cli.pager_threshold_lines`.
//!
//! ## What is proved here
//!
//! 1. The two keys are **read**: the mode and the threshold come from the
//!    settings.
//! 2. The **decision** is the one the schema promises: a pipe is never
//!    paged, `auto` pages what is longer than the threshold, `always` pages
//!    what there is and `never` pages nothing.
//!
//! ## What is not proved here
//!
//! That a pager **runs**: the pager is a program of the machine (`less`,
//! `more`) and the test does not take a terminal away from the machine it
//! runs on. What is proved is the decision, and the decision is the whole of
//! the setting.

use emuterra_cli::pager::{pages, PagerConfig, PagerMode};
use emuterra_session::Settings;

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set(key, value)
        .expect("the schema takes the value");
    settings
}

/// `cli.pager` — the mode is read.
#[test]
fn the_mode_is_read_from_the_settings() {
    assert_eq!(
        PagerConfig::from_settings(&settings_with("cli.pager", "always")).mode,
        PagerMode::Always,
        "the reader takes the mode the settings name"
    );
    assert_eq!(
        PagerConfig::from_settings(&settings_with("cli.pager", "never")).mode,
        PagerMode::Never,
        "and the other mode"
    );
    assert_eq!(
        PagerConfig::from_settings(&settings_with("cli.pager", "auto")).mode,
        PagerMode::Auto,
        "and the default"
    );
}

/// `cli.pager_threshold_lines` — the number of lines above which the output
/// is paged.
#[test]
fn the_threshold_is_read_from_the_settings() {
    assert_eq!(
        PagerConfig::from_settings(&settings_with("cli.pager_threshold_lines", "10"))
            .threshold_lines,
        10,
        "the reader takes the number the settings name"
    );
}

/// The decision: a **pipe** is never paged, and the mode decides the rest.
#[test]
fn the_decision_is_the_one_the_schema_promises() {
    let auto = PagerConfig::from_settings(&settings_with("cli.pager", "auto"));
    let always = PagerConfig::from_settings(&settings_with("cli.pager", "always"));
    let never = PagerConfig::from_settings(&settings_with("cli.pager", "never"));
    let short = PagerConfig {
        threshold_lines: 10,
        ..auto
    };

    assert!(
        !pages(&short, 100, false),
        "a pipe is a machine's business: the bytes are not paged"
    );
    assert!(!pages(&short, 5, true), "short output is not paged");
    assert!(
        pages(&short, 11, true),
        "output longer than the threshold is paged"
    );
    assert!(pages(&always, 1, true), "`always` pages what there is");
    assert!(!pages(&never, 1000, true), "`never` pages nothing");
}
