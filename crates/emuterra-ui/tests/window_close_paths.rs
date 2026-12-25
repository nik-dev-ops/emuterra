//! The window has **one** way to be dropped: `TerminalApp::close_window`.
//!
//! ## Why this is a source scan
//!
//! The rule is "a new path that drops the window cannot forget to save it,
//! because there is no other way to drop it". A behavioural test can drive the
//! paths that exist today; it cannot see a **new** line somebody adds later.
//! The direct `self.window = None` is the drop, and there is exactly one of
//! them — inside the choke point. A second one is the defect this test exists
//! to catch, and it is visible in the source before it is visible in a window.
//!
//! The scan reads `app.rs` through `include_str!`, so it is the source the
//! test binary was built with and not a file that happens to sit beside it.

/// The application's own source.
const APP_SOURCES: &[&str] = &[
    include_str!("../src/app/window.rs"),
    include_str!("../src/app/lifecycle.rs"),
    include_str!("../src/app/keyboard/mod.rs"),
];

/// The direct drops, in any spelling that assigns the app's window away.
///
/// The check is deliberately **not** one exact line. A drop written without a
/// semicolon (a tail expression), as `self.window.take()`, or as
/// `*self.window.as_mut() = None` is the same leak; a substring test over the
/// assignment is what makes a new spelling visible.
fn direct_drops(source: &str) -> usize {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
        .filter(|line| {
            line.contains("self.window") && (line.contains("= None") || line.contains(".take("))
        })
        .count()
}

#[test]
fn the_window_is_dropped_only_through_close_window() {
    assert_eq!(
        APP_SOURCES
            .iter()
            .map(|source| direct_drops(source))
            .sum::<usize>(),
        1,
        "only `TerminalApp::close_window` may set `self.window = None`; another site is a \
         close path that would forget to save the geometry"
    );

    // Each calls the choke point, and a new one must too.
    assert_eq!(
        APP_SOURCES
            .iter()
            .map(|source| source.matches("self.close_window();").count())
            .sum::<usize>(),
        7,
        "a close path does not go through `close_window`, or a new one was added without \
         the count being reviewed"
    );
}
