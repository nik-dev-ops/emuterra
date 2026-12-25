// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../alternate_screen.rs"]
mod alternate_screen;
#[path = "../bracketed_paste.rs"]
mod bracketed_paste;
#[path = "../cell_budget.rs"]
mod cell_budget;
#[path = "../chunking.rs"]
mod chunking;
#[path = "../damage.rs"]
mod damage;
#[path = "../device_attributes.rs"]
mod device_attributes;
#[path = "../file_links.rs"]
mod file_links;
#[path = "../fuzz_invariants.rs"]
mod fuzz_invariants;
#[path = "../golden_vt.rs"]
mod golden_vt;
#[path = "../html.rs"]
mod html;
#[path = "../htop_capture.rs"]
mod htop_capture;
#[path = "../hyperlinks.rs"]
mod hyperlinks;
#[path = "../images.rs"]
mod images;
#[path = "../io_boundary.rs"]
mod io_boundary;
#[path = "../keys.rs"]
mod key_tests;
#[path = "../line_ids.rs"]
mod line_ids;
#[path = "../modes.rs"]
mod modes;
#[path = "../mouse_encoding.rs"]
mod mouse_encoding;
#[path = "../msyn.rs"]
mod msyn;
#[path = "../no_gui_dependencies.rs"]
mod no_gui_dependencies;
#[path = "../onlcr.rs"]
mod onlcr;
#[path = "../osc52.rs"]
mod osc52;
#[path = "../osc7.rs"]
mod osc7;
#[path = "../osc_colors.rs"]
mod osc_colors;
#[path = "../paste_safety.rs"]
mod paste_safety;
#[path = "../preset_names.rs"]
mod preset_names;
#[path = "../preset_probe.rs"]
mod preset_probe;
#[path = "../presets.rs"]
mod presets;
#[path = "../reflow.rs"]
mod reflow;
#[path = "../reflow_lazy.rs"]
mod reflow_lazy;
#[path = "../screen.rs"]
mod screen;
#[path = "../scroll_regions.rs"]
mod scroll_regions;
#[path = "../scrollback.rs"]
mod scrollback;
#[path = "../scrollback_defaults.rs"]
mod scrollback_defaults;
#[path = "../search.rs"]
mod search;
#[path = "../selection.rs"]
mod selection;
#[path = "../selection_bounds.rs"]
mod selection_bounds;
#[path = "../sgr_colours.rs"]
mod sgr_colours;
#[path = "../shell_marks.rs"]
mod shell_marks;
#[path = "../snapshot_clip.rs"]
mod snapshot_clip;
#[path = "../style.rs"]
mod style;
#[path = "../syntax.rs"]
mod syntax;
#[path = "../tui_sequences.rs"]
mod tui_sequences;
#[path = "../urls.rs"]
mod urls;
#[path = "../viewport.rs"]
mod viewport;
#[path = "../widths.rs"]
mod widths;
#[path = "../window_queries.rs"]
mod window_queries;
