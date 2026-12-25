//! The window's **own** chrome: the dark title bar, the window's icon and the
//! process's DPI awareness.
//!
//! ## What this file is for
//!
//! Three facts about the window that are **not** pixels this program draws:
//!
//! 1. the **title bar** is the operating system's own chrome, so on Windows it is
//!    darkened by asking the OS (`DwmSetWindowAttribute`) and everywhere else
//!    there is nothing to do; and
//! 2. the **icon** in the taskbar and beside the title bar is drawn by the
//!    operating system too, from an image this program hands it; and
//! 3. the **DPI awareness** of the process is the operating system's business
//!    as well: a window that is not aware of the DPI is **scaled by the
//!    system**, and the scale is the blur.
//!
//! The first was once a **predicate nobody acted on**
//! (`theme::wants_dark_title_bar` returned `cfg!(windows)` and was called from
//! nowhere) and the second did not exist at all. The claims here are:
//!
//! - `auto` follows the **theme**, by the theme's own `surface-0` luminance, and
//!   not by a list of theme names — a theme added later is right without a second
//!   edit;
//! - `on` and `off` override the theme in both directions;
//! - the icon **rasterises** at the two sizes that matter, and it is a **Color**
//!   icon, so it carries a palette of its own: an icon outside the window cannot
//!   follow the window's theme, and a near-black mark on a dark taskbar is a mark
//!   nobody sees; and
//! - the Windows call is **inside a `#[cfg(windows)]`**, read from the source,
//!   because a `DwmSetWindowAttribute` compiled into the Linux build would be a
//!   link error on every machine that is not Windows.
//!
//! The proof is the last test in this file.

use std::collections::BTreeSet;

use emuterra_session::defaults::spec_for;
use emuterra_session::themes::{self, Role};
use emuterra_session::Settings;
use emuterra_ui::icons::window_icon_rgba;
use emuterra_ui::theme::title_bar_dark;

/// The settings with `ui.dark_title_bar` set to `value`.
fn settings_with(value: &str) -> Settings {
    let mut settings = Settings::default();
    settings
        .set("ui.dark_title_bar", value)
        .unwrap_or_else(|e| panic!("`{value}` is one of the three the schema allows: {e}"));
    settings
}

/// `auto` follows the theme's own darkness, for **every** theme.
///
/// The expectation is computed from the theme's `surface-0` luminance and the
/// schema's threshold, not from a list of which theme is dark — a list would be
/// the second copy of the theme table this test exists to prevent.
#[test]
fn auto_follows_the_theme_luminance() {
    for theme in themes::ALL_THEMES {
        let luminance = themes::relative_luminance(theme.hex_of(Role::Surface0))
            .unwrap_or_else(|| panic!("{} has a readable surface-0", theme.name));
        let want = luminance < themes::DARK_SURFACE_LUMINANCE;
        let got = title_bar_dark(&settings_with("auto"), theme);
        assert_eq!(
            got,
            want,
            "the theme {} has a surface-0 luminance of {luminance:.4} and `auto` answered \
             {got}; the threshold is {}",
            theme.name,
            themes::DARK_SURFACE_LUMINANCE
        );
    }
}

/// The four dark themes and the light one are **actually** on either side of
/// the threshold — so the test above is not vacuous.
#[test]
fn the_themes_of_today_are_on_both_sides_of_the_threshold() {
    let dark = themes::resolve("emuterra-dark").theme;
    let light = themes::resolve("emuterra-light").theme;
    assert!(
        title_bar_dark(&settings_with("auto"), dark),
        "the dark theme wants a dark title bar"
    );
    assert!(
        !title_bar_dark(&settings_with("auto"), light),
        "the light theme wants a light title bar"
    );
}

/// `on` and `off` win over the theme, in **both** directions.
#[test]
fn on_and_off_override_the_theme() {
    let dark = themes::resolve("emuterra-dark").theme;
    let light = themes::resolve("emuterra-light").theme;

    assert!(
        title_bar_dark(&settings_with("on"), light),
        "`on` asked for a dark title bar and the light theme said no"
    );
    assert!(
        title_bar_dark(&settings_with("on"), dark),
        "`on` asked for a dark title bar and the dark theme agreed"
    );
    assert!(
        !title_bar_dark(&settings_with("off"), dark),
        "`off` asked for a light title bar and the dark theme said no"
    );
    assert!(
        !title_bar_dark(&settings_with("off"), light),
        "`off` asked for a light title bar and the light theme agreed"
    );
}

/// The setting is in the schema, with **exactly** the three values.
///
/// The values are a contract with a person who writes `settings.toml` by hand,
/// so the list is checked here rather than left to the code that reads it.
#[test]
fn the_setting_has_exactly_the_three_values() {
    let spec = spec_for("ui.dark_title_bar").expect("the key is in the schema");
    assert_eq!(spec.default, "auto", "the default follows the theme");
    assert_eq!(
        spec.allowed,
        Some(&["auto", "on", "off"][..]),
        "the schema's own list of values"
    );
}

/// The icon rasterises to a **non-empty square** at the two sizes that matter.
///
/// 32 px is what Windows asks for a window icon (`SM_CXICON`); 256 px is the
/// size the `.exe` resource icon will want. An icon that rasterises to nothing
/// is the silent failure `resvg` produces for a feature it does not implement,
/// and it is invisible until somebody looks at the taskbar.
#[test]
fn the_window_icon_rasterises_to_a_non_empty_square_at_32_and_256_px() {
    for px in [32u32, 256] {
        let (rgba, width, height) =
            window_icon_rgba(px).expect("the vendored window icon rasterises");
        assert_eq!((width, height), (px, px), "the icon is not {px} px square");
        assert_eq!(
            rgba.len(),
            (px as usize) * (px as usize) * 4,
            "the icon is not RGBA8 rows-top-to-bottom"
        );

        let pixels: Vec<[u8; 4]> = rgba.as_chunks::<4>().0.to_vec();
        let painted = pixels.iter().filter(|p| p[3] > 0).count();
        assert!(
            painted > 0,
            "the icon at {px} px painted nothing at all — an SVG feature `resvg` does \
             not render draws as an empty image rather than as an error"
        );

        // It is a **Color** icon: more than one colour among the painted pixels.
        // A single colour would mean the tint was applied — and a tinted mark
        // would be a near-black mark on a dark taskbar.
        let mut colours = BTreeSet::new();
        for p in pixels.iter().filter(|p| p[3] > 0) {
            colours.insert([p[0], p[1], p[2]]);
        }
        assert!(
            colours.len() > 1,
            "the window icon at {px} px has {} colour(s); it is a Color icon and carries \
             its own palette, and a single-colour mark on a dark taskbar is a mark \
             nobody sees",
            colours.len()
        );
    }
}

/// The Windows call is inside a `#[cfg(windows)]`.
///
/// ## Why the **source** and not the behaviour
///
/// The behaviour cannot be observed from a Linux test: on Linux the call is not
/// compiled at all, which is the point. So the claim is made about the text, the
/// way `tests/main_wiring.rs` makes its claims.
///
/// A mention inside a **comment** is not a call: this module's own documentation
/// names `DwmSetWindowAttribute` twice, and a check that counted those would be
/// counting prose.
#[test]
fn the_title_bar_call_is_windows_only() {
    let source = include_str!("../src/theme.rs");
    let lines: Vec<&str> = source.lines().collect();

    let mut calls = 0usize;
    for (index, line) in lines.iter().enumerate() {
        let Some(at) = line.find("DwmSetWindowAttribute") else {
            continue;
        };
        // A mention in a comment is prose, not a call.
        if line.find("//").is_some_and(|comment| comment < at) {
            continue;
        }
        calls += 1;

        // The nearest `#[cfg(` above the occurrence decides whether it is compiled.
        let guard = lines[..index]
            .iter()
            .rev()
            .find(|l| l.trim_start().starts_with("#[cfg("))
            .unwrap_or_else(|| {
                panic!(
                    "the mention at line {} has no `#[cfg(..)]` above it, so it is compiled \
                     on every platform",
                    index + 1
                )
            });
        assert!(
            guard.contains("windows"),
            "the mention at line {} is guarded by `{}`, which does not restrict it to \
             Windows",
            index + 1,
            guard.trim()
        );
    }
    // The **import** and the **call** are two mentions and both are code, so the
    // count is two rather than one; what matters is that there is at least one
    // and that every one of them is behind the Windows guard.
    assert!(
        calls >= 2,
        "there are {calls} code mentions of `DwmSetWindowAttribute` in theme.rs; there \
         should be the import and the call"
    );
}

/// The process is **Per-Monitor v2** aware after the product's own call.
///
/// ## Why the **effective context** and not `GetProcessDpiAwareness`
///
/// `GetProcessDpiAwareness` answers only `UNAWARE`, `SYSTEM_AWARE` and
/// `PER_MONITOR_AWARE`. The effective context can: the process's own
/// `DPI_AWARENESS_CONTEXT` is read with `GetDpiAwarenessContextForProcess` and
/// compared with `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`.
///
/// ## Why the comparison is the operating system's **own**
///
/// The constant is the **input** — the pseudo-handle `-4` that is handed to
/// `SetProcessDpiAwarenessContext` — while the context the operating system
/// answers with is **its own handle** for the process's awareness. Comparing
/// the two numbers would compare a handle with a pseudo-handle, so the
/// comparison is the one the API exists for: `AreDpiAwarenessContextsEqual`.
/// It answers the question the gap asks — *is the effective context
/// Per-Monitor **v2**?* — and not the coarser "is it per-monitor at all".
///
/// ## Why this proves the **product** and not the dependency
///
/// `winit` 0.30 sets the same context when the **event loop is built**, so a
/// test that built a loop could not tell the product's call from that one.
/// This test is in the `model` group, whose binary **never builds an event
/// loop**: the two `window::build_event_loop…` functions and the `run_app`
/// call appear only in the `window` group's own targets, which are separate
/// binaries. So the only caller of `SetProcessDpiAwarenessContext` in this
/// process is the product's seam, and the test would fail if the seam were
/// empty.
///
/// ## Why it is the only awareness test in this binary
///
/// The awareness is a property of the **process**, and the tests of a binary
/// run in the threads of one process: a second test that asserted the same
/// fact would be asserting it twice, and the two would race for the same
/// call. The call itself is **idempotent**, so the seam may be called from
/// every builder — but the *assertion* is made once.
#[cfg(windows)]
#[test]
fn the_process_is_per_monitor_v2_aware_after_the_products_own_call() {
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    use windows_sys::Win32::UI::HiDpi::{
        AreDpiAwarenessContextsEqual, GetAwarenessFromDpiAwarenessContext,
        GetDpiAwarenessContextForProcess, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    // The product's **own** call — the one under test.
    emuterra_ui::theme::apply_platform_dpi_awareness();

    // SAFETY: `GetCurrentProcess` hands back the pseudo-handle of the calling
    // process, and `GetDpiAwarenessContextForProcess` reads that process's
    // awareness context. Neither takes a pointer, neither writes anything and
    // neither keeps a reference of ours.
    let context = unsafe { GetDpiAwarenessContextForProcess(GetCurrentProcess()) };

    // SAFETY: the comparison reads two context values and answers whether
    // they are the same one; it takes no pointer and keeps nothing.
    let is_v2 = unsafe {
        AreDpiAwarenessContextsEqual(context, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
    };
    assert!(
        is_v2 != 0,
        "the process is not Per-Monitor v2 aware: the effective context is {context:?} and its \
         awareness is {} (0 unaware, 1 system, 2 per-monitor), so the operating system scales \
         the window and the text is blurred",
        // SAFETY: as above — the awareness of a context the operating system
        // just handed out.
        unsafe { GetAwarenessFromDpiAwarenessContext(context) },
    );
}
