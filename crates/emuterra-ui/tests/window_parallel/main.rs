// The window's model, shell and layout tests that do not need a quiet machine;
// ci/test.sh runs this target with eight test threads. Split out of `serial`: all 18
// modules passed at 8 and at 32 threads in repeated runs, and none of them binds the
// machine's IPC endpoint, writes a path shared with a sibling, or reads the clock for
// more than a deadline of seconds. The modules that do need the one-thread schedule
// stayed in `serial`, each with its reason recorded at the top of
// `tests/serial/main.rs`.
//
// Nothing here installs a catalogue (`language` owns those), so nothing can leak one.
#[path = "../support/shell_ready.rs"]
mod shell_ready;

#[path = "../chrome_actions.rs"]
mod chrome_actions;
#[path = "../default_shell.rs"]
mod default_shell;
#[path = "../device_loss_and_cancel.rs"]
mod device_loss_and_cancel;
#[path = "../keyboard_focus_after_click.rs"]
mod keyboard_focus_after_click;
#[path = "../look.rs"]
mod look;
#[path = "../macro_first_char.rs"]
mod macro_first_char;
#[path = "../macro_window.rs"]
mod macro_window;
#[path = "../mouse.rs"]
mod mouse;
#[path = "../panel_keys.rs"]
mod panel_keys;
#[path = "../panes.rs"]
mod panes;
#[path = "../startup_macro.rs"]
mod startup_macro;
#[path = "../tab_close.rs"]
mod tab_close;
#[path = "../tab_scroll.rs"]
mod tab_scroll;
#[path = "../tabs_broadcast.rs"]
mod tabs_broadcast;
#[path = "../tile_view.rs"]
mod tile_view;
#[path = "../user_themes.rs"]
mod user_themes;
#[path = "../window_features.rs"]
mod window_features;
#[path = "../windows_shell.rs"]
mod windows_shell;
