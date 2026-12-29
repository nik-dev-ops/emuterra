// Device-free UI model tests. The test sources stay in tests/ so path-based fixtures remain stable.
#[path = "../a11y.rs"]
mod a11y;
#[path = "../agent_forward.rs"]
mod agent_forward;
#[path = "../ai_audit.rs"]
mod ai_audit;
#[path = "../ai_confirm.rs"]
mod ai_confirm;
#[path = "../ai_origin.rs"]
mod ai_origin;
#[path = "../ai_palette.rs"]
mod ai_palette;
#[path = "../ai_panel.rs"]
mod ai_panel;
// The **real** AI provider and auditor — `src/ai_provider.rs`, which the
// library does not depend on. It is included **once** here, because the same
// file may not be loaded as a module twice in one crate.
#[path = "../../src/ai_provider.rs"]
mod ai_provider;
#[path = "../ai_walk.rs"]
mod ai_walk;
#[path = "../app_keys.rs"]
mod app_keys;
#[path = "../badge_tooltip.rs"]
mod badge_tooltip;
#[path = "../bookmark_connect.rs"]
mod bookmark_connect;
#[path = "../budget_gui.rs"]
mod budget_gui;
#[path = "../capture_states.rs"]
mod capture_states;
#[path = "../caret_frame.rs"]
mod caret_frame;
#[path = "../carets.rs"]
mod carets;
#[path = "../chain.rs"]
mod chain;
#[path = "../chords.rs"]
mod chords;
#[path = "../chrome_layers.rs"]
mod chrome_layers;
#[path = "../chrome_layout.rs"]
mod chrome_layout;
#[path = "../click_to_caret.rs"]
mod click_to_caret;
#[path = "../clock.rs"]
mod clock;
#[path = "../close_tab_connections.rs"]
mod close_tab_connections;
#[path = "../column_sweep.rs"]
mod column_sweep;
#[path = "../command_palette.rs"]
mod command_palette;
#[path = "../commands_page.rs"]
mod commands_page;
#[path = "../config_damage.rs"]
mod config_damage;
#[path = "../connect_dialog.rs"]
mod connect_dialog;
#[path = "../connect_fixture.rs"]
mod connect_fixture;
#[path = "../connect_target.rs"]
mod connect_target;
#[path = "../context_rows.rs"]
mod context_rows;
#[path = "../control_width.rs"]
mod control_width;
#[path = "../copy.rs"]
mod copy;
#[path = "../copy_html.rs"]
mod copy_html;
#[path = "../copy_mode.rs"]
mod copy_mode;
#[path = "../copy_mode_machine.rs"]
mod copy_mode_machine;
#[path = "../counted_sentences.rs"]
mod counted_sentences;
#[path = "../crash_build_info.rs"]
mod crash_build_info;
#[path = "../crash_panel.rs"]
mod crash_panel;
#[path = "../design_system.rs"]
mod design_system;
// The **unified design system's** token table and its four button variants.
#[path = "../design_tokens.rs"]
mod design_tokens;
// Every **dialog** on the **shared frame** — the header, the body and the
// Windows footer order.
#[path = "../dialog_frame.rs"]
mod dialog_frame;
// The design system's **contrast** and **weight** rules.
#[path = "../design_contrast.rs"]
mod design_contrast;

#[path = "../detach.rs"]
mod detach;
#[path = "../diagnostics_page.rs"]
mod diagnostics_page;
#[path = "../dialog_link.rs"]
mod dialog_link;
#[path = "../dialog_platform.rs"]
mod dialog_platform;
#[path = "../dialog_window_model.rs"]
mod dialog_window_model;
#[path = "../display_backend.rs"]
mod display_backend;
// The **display scale** changing under the window:
// the cell, the fonts, the chrome and the grid follow the DPI, and the round
// trip back to the first scale lands on the first numbers.
#[path = "../button_and_field_look.rs"]
mod button_and_field_look;
#[path = "../dpi_change.rs"]
mod dpi_change;
#[path = "../drop_paths.rs"]
mod drop_paths;
#[path = "../dropdown.rs"]
mod dropdown;
#[path = "../dropdown_unified.rs"]
mod dropdown_unified;
#[path = "../empty_states.rs"]
mod empty_states;
#[path = "../export.rs"]
mod export;
#[path = "../field.rs"]
mod field;
#[path = "../file_dialog.rs"]
mod file_dialog;
#[path = "../file_ops.rs"]
mod file_ops;
#[path = "../file_pane.rs"]
mod file_pane;
#[path = "../files_columns.rs"]
mod files_columns;
#[path = "../files_commander.rs"]
mod files_commander;
#[path = "../files_edit.rs"]
mod files_edit;
#[path = "../files_page_box.rs"]
mod files_page_box;
#[path = "../files_page_paint.rs"]
mod files_page_paint;
#[path = "../files_sudo_fake.rs"]
mod files_sudo_fake;
#[path = "../files_tab.rs"]
mod files_tab;
#[path = "../files_walk.rs"]
mod files_walk;
#[path = "../focused_field.rs"]
mod focused_field;
#[path = "../fonts.rs"]
mod fonts;
#[path = "../form_page.rs"]
mod form_page;
#[path = "../form_page_layout.rs"]
mod form_page_layout;
#[path = "../help.rs"]
mod help;
#[path = "../help_page.rs"]
mod help_page;
#[path = "../help_page_paint.rs"]
mod help_page_paint;
#[path = "../history_scroll_and_speed.rs"]
mod history_scroll_and_speed;
#[path = "../hit_testing.rs"]
mod hit_testing;
#[path = "../home_start.rs"]
mod home_start;
#[path = "../host_details_dialog.rs"]
mod host_details_dialog;
#[path = "../host_key_dialog.rs"]
mod host_key_dialog;
#[path = "../host_key_policy.rs"]
mod host_key_policy;
#[path = "../host_key_window.rs"]
mod host_key_window;
#[path = "../hosts_page.rs"]
mod hosts_page;
#[path = "../lists_and_small_sidebar.rs"]
mod lists_and_small_sidebar;
#[path = "../sudo_dialog.rs"]
mod sudo_dialog;
#[path = "../sudo_switch.rs"]
mod sudo_switch;
#[path = "../transfer_confirm.rs"]
mod transfer_confirm;
#[path = "../support/two_hosts.rs"]
mod two_hosts;
// The IPC's **bounded work**: the reads and the searches that run on the
// window's tick.
#[path = "../host_tree.rs"]
mod host_tree;
#[path = "../hyperlinks.rs"]
mod hyperlinks;
#[path = "../icon_manifest.rs"]
mod icon_manifest;
#[path = "../icons.rs"]
mod icons;
// The **icon guard**: the rules the window's icons answer to — one command
// one picture, two commands two pictures, and every use the window names a
// use the manifest has.
#[path = "../image_anchor.rs"]
mod image_anchor;
#[path = "../image_focus.rs"]
mod image_focus;
#[path = "../importers.rs"]
mod importers;
#[path = "../injected_text.rs"]
mod injected_text;
#[path = "../input_damage.rs"]
mod input_damage;
#[path = "../instrumentation.rs"]
mod instrumentation;
#[path = "../ipc_bounded.rs"]
mod ipc_bounded;
#[path = "../journeys/close_during_transfer.rs"]
mod journey_close_during_transfer;
#[path = "../journeys/files_folder_copy.rs"]
mod journey_files_folder_copy;
#[path = "../journeys/files_open_in.rs"]
mod journey_files_open_in;
#[path = "../journeys/host_from_tree.rs"]
mod journey_host_from_tree;
#[path = "../journeys/keyboard_only_day.rs"]
mod journey_keyboard_only_day;
#[path = "../journeys/macro_record_edit_play.rs"]
mod journey_macro_record_edit_play;
#[path = "../journeys/multiexec_fleet.rs"]
mod journey_multiexec_fleet;
#[path = "../journeys/quick_connect_bookmark.rs"]
mod journey_quick_connect_bookmark;
#[path = "../journeys/settings_day.rs"]
mod journey_settings_day;
#[path = "../journeys/tunnel_lifecycle.rs"]
mod journey_tunnel_lifecycle;
#[path = "../kbdint_dialog.rs"]
mod kbdint_dialog;
#[path = "../key_batch.rs"]
mod key_batch;
#[path = "../key_picker.rs"]
mod key_picker;
#[path = "../keybindings_page.rs"]
mod keybindings_page;
#[path = "../keyboard_paths.rs"]
mod keyboard_paths;
#[path = "../keyboard_walk.rs"]
mod keyboard_walk;
#[path = "../keygen_dialog.rs"]
mod keygen_dialog;
#[path = "../layout_restore.rs"]
mod layout_restore;
#[path = "../layout_shell.rs"]
mod layout_shell;
#[path = "../macro_mouse.rs"]
mod macro_mouse;
#[path = "../macro_playback.rs"]
mod macro_playback;
#[path = "../macro_recorder.rs"]
mod macro_recorder;
#[path = "../macro_row_menu.rs"]
mod macro_row_menu;
#[path = "../main_wiring.rs"]
mod main_wiring;
#[path = "../menu_bar.rs"]
mod menu_bar;
#[path = "../menu_catalogue.rs"]
mod menu_catalogue;
#[path = "../menu_chords.rs"]
mod menu_chords;
#[path = "../menu_surface.rs"]
mod menu_surface;
#[path = "../modal.rs"]
mod modal;
#[path = "../modal_content.rs"]
mod modal_content;
#[path = "../modal_focus_walk.rs"]
mod modal_focus_walk;
#[path = "../modal_outside_click.rs"]
mod modal_outside_click;
#[path = "../modal_position.rs"]
mod modal_position;
#[path = "../modal_purposes.rs"]
mod modal_purposes;
#[path = "../motion.rs"]
mod motion;
#[path = "../motion_window.rs"]
mod motion_window;
#[path = "../mouse_reporting.rs"]
mod mouse_reporting;
#[path = "../multiexec_keys.rs"]
mod multiexec_keys;
#[path = "../native_ui_icons.rs"]
mod native_ui_icons;
#[path = "../panel_chrome_guards.rs"]
mod panel_chrome_guards;
// The **selected row's icon cell**: the row's own selection colour, and no
// tile behind the picture.
#[path = "../dialog_pointer.rs"]
mod dialog_pointer;
#[path = "../dialog_stale_buttons.rs"]
mod dialog_stale_buttons;
#[path = "../dialog_table_drag.rs"]
mod dialog_table_drag;
#[path = "../dialog_table_width.rs"]
mod dialog_table_width;
#[path = "../folder_key_panel.rs"]
mod folder_key_panel;
#[path = "../keyboard_search_copy_walk.rs"]
mod keyboard_search_copy_walk;
#[path = "../keyboard_tools_walk.rs"]
mod keyboard_tools_walk;
#[path = "../notice.rs"]
mod notice;
#[path = "../onboarding.rs"]
mod onboarding;
#[path = "../osc52.rs"]
mod osc52;
#[path = "../page_behind.rs"]
mod page_behind;
#[path = "../page_container.rs"]
mod page_container;
#[path = "../page_focus_walk.rs"]
mod page_focus_walk;
#[path = "../page_tabs.rs"]
mod page_tabs;
#[path = "../pane_tree.rs"]
mod pane_tree;
#[path = "../panel_buttons_and_selection.rs"]
mod panel_buttons_and_selection;
#[path = "../panel_foot_and_note.rs"]
mod panel_foot_and_note;
#[path = "../panel_state.rs"]
mod panel_state;
#[path = "../parallel_dialog.rs"]
mod parallel_dialog;
#[path = "../parallel_panel.rs"]
mod parallel_panel;
#[path = "../passphrase_dialog.rs"]
mod passphrase_dialog;
#[path = "../password_dialog.rs"]
mod password_dialog;
#[path = "../paste_dialog.rs"]
mod paste_dialog;
#[path = "../path_field_caret.rs"]
mod path_field_caret;
#[path = "../pending_identity.rs"]
mod pending_identity;
#[path = "../popup_keys.rs"]
mod popup_keys;
#[path = "../popups_and_host_picker.rs"]
mod popups_and_host_picker;
#[path = "../presets.rs"]
mod presets;
#[path = "../prompt.rs"]
mod prompt;
#[path = "../prompts.rs"]
mod prompts;
#[path = "../reconnect.rs"]
mod reconnect;
#[path = "../remote_alias.rs"]
mod remote_alias;
#[path = "../remote_keys_account_switch.rs"]
mod remote_keys_account_switch;
#[path = "../remote_keys_dialog.rs"]
mod remote_keys_dialog;
#[path = "../remote_keys_paste.rs"]
mod remote_keys_paste;
#[path = "../restore_after_unlock.rs"]
mod restore_after_unlock;
#[path = "../scroll_sync.rs"]
mod scroll_sync;
#[path = "../search_measure.rs"]
mod search_measure;
#[path = "../search_strip.rs"]
mod search_strip;
#[path = "../search_window.rs"]
mod search_window;
#[path = "../selected_row_icon.rs"]
mod selected_row_icon;
#[path = "../selection_mouse.rs"]
mod selection_mouse;
#[path = "../serial_session.rs"]
mod serial_session;
#[path = "../session_dots.rs"]
mod session_dots;
#[path = "../session_lifecycle.rs"]
mod session_lifecycle;
#[path = "../session_panic.rs"]
mod session_panic;
#[path = "../session_sheet.rs"]
mod session_sheet;
#[path = "../settings_live.rs"]
mod settings_live;
#[path = "../settings_sections.rs"]
mod settings_sections;
#[path = "../settings_watch.rs"]
mod settings_watch;
#[path = "../sftp_browser.rs"]
mod sftp_browser;
#[path = "../sftp_panel_look.rs"]
mod sftp_panel_look;
#[path = "../sftp_tab.rs"]
mod sftp_tab;
#[path = "../shell_choice_width.rs"]
mod shell_choice_width;
#[path = "../shell_integration_dialog.rs"]
mod shell_integration_dialog;
#[path = "../shell_integration_panes.rs"]
mod shell_integration_panes;
#[path = "../sidebar_filter.rs"]
mod sidebar_filter;
#[path = "../sidebar_search.rs"]
mod sidebar_search;
#[path = "../sidebar_toolbar.rs"]
mod sidebar_toolbar;
#[path = "../small_window_reachability.rs"]
mod small_window_reachability;
#[path = "../split_clip.rs"]
mod split_clip;
#[path = "../split_menu.rs"]
mod split_menu;
#[path = "../split_tree.rs"]
mod split_tree;
#[path = "../splitter.rs"]
mod splitter;
#[path = "../status_segments.rs"]
mod status_segments;
#[path = "../tab_titles_and_moves.rs"]
mod tab_titles_and_moves;
// The **status details** — the whole text of a note after the strip has
// forgotten it.
#[path = "../design_token_values.rs"]
mod design_token_values;
#[path = "../dialog_footer.rs"]
mod dialog_footer;
#[path = "../dialog_look.rs"]
mod dialog_look;
#[path = "../dialog_prompts.rs"]
mod dialog_prompts;
#[path = "../dialog_rail.rs"]
mod dialog_rail;
#[path = "../dialog_rows.rs"]
mod dialog_rows;
#[path = "../dialog_sizes.rs"]
mod dialog_sizes;
#[path = "../dialog_window_body.rs"]
mod dialog_window_body;
#[path = "../high_contrast.rs"]
mod high_contrast;
#[path = "../multiline_field.rs"]
mod multiline_field;
#[path = "../panel_kind.rs"]
mod panel_kind;
#[path = "../prompt_panels.rs"]
mod prompt_panels;
#[path = "../status_details.rs"]
mod status_details;
#[path = "../status_tunnels.rs"]
mod status_tunnels;
#[path = "../sync_dialog.rs"]
mod sync_dialog;
#[path = "../sync_dialog_remote.rs"]
mod sync_dialog_remote;
#[path = "../syntax_editor.rs"]
mod syntax_editor;
#[path = "../syntax_settings.rs"]
mod syntax_settings;
#[path = "../tabs.rs"]
mod tabs;
#[path = "../tags_ui.rs"]
mod tags_ui;
#[path = "../target_size.rs"]
mod target_size;
#[path = "../terminal_drop.rs"]
mod terminal_drop;
#[path = "../terminal_limits.rs"]
mod terminal_limits;
#[path = "../title_bar_note.rs"]
mod title_bar_note;
#[path = "../transfer_queue.rs"]
mod transfer_queue;
#[path = "../tree_drag.rs"]
mod tree_drag;
#[path = "../tree_icons.rs"]
mod tree_icons;
#[path = "../tree_menu.rs"]
mod tree_menu;
#[path = "../tree_scrolling.rs"]
mod tree_scrolling;
#[path = "../tunnel_actions.rs"]
mod tunnel_actions;
#[path = "../tunnel_panel.rs"]
mod tunnel_panel;
#[path = "../tunnel_rows.rs"]
mod tunnel_rows;
#[path = "../tunnel_side_tab.rs"]
mod tunnel_side_tab;
#[path = "../type_scale.rs"]
mod type_scale;
#[path = "../typed_ssh.rs"]
mod typed_ssh;
#[path = "../update.rs"]
mod update;
#[path = "../update_schedule.rs"]
mod update_schedule;
#[path = "../urls.rs"]
mod urls;
#[path = "../value_column.rs"]
mod value_column;
#[path = "../vault_on_demand.rs"]
mod vault_on_demand;
#[path = "../vault_unlock.rs"]
mod vault_unlock;
#[path = "../widgets.rs"]
mod widgets;
#[path = "../window_chrome.rs"]
mod window_chrome;
#[path = "../window_close_paths.rs"]
mod window_close_paths;
#[path = "../window_shutdown.rs"]
mod window_shutdown;
#[path = "../windows.rs"]
mod windows;
#[path = "../wizard_panels.rs"]
mod wizard_panels;
#[path = "../zoom.rs"]
mod zoom;
