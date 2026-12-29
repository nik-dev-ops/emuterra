use super::*;

mod commands;
mod diagnostics;
mod form;
mod help;
mod settings;
mod table;
mod table_views;

pub(crate) use commands::{command_cells, commands_page_hits, paint_commands_page};
pub use commands::{
    list_foot_bands, list_page_layout, list_page_layout_titled, paint_list_foot,
    paint_list_foot_with, paint_list_rows, CommandsPageView, ListPageLayout, ListRow,
    ListSelection,
};
pub use diagnostics::{diagnostics_foot_labels, DiagnosticsPageView};
pub(crate) use diagnostics::{diagnostics_page_hits, paint_diagnostics_page};
pub use form::{
    form_page_has_foot, form_page_layout, form_page_row_band, form_select_popup, group_look,
    paint_form_page, paint_group_look, section_header_h, FormPageLayout, FormPageView, GroupLook,
};
pub(crate) use form::{form_page_hits, paint_page_control};
pub use help::{
    help_page_about_header, help_page_about_label, help_page_layout, help_page_search_placeholder,
    help_page_shortcuts_label, HelpColumns, HelpPageLayout, HelpPageView,
};
pub(crate) use help::{help_page_hits, paint_help_page};
pub(crate) use settings::settings_page_hits;
pub use settings::{paint_settings_page, SettingsPageView};
pub use table::{
    paint_table_page, table_column_widths, table_page_layout, TableField, TableFootButton,
    TableLine, TablePageLayout, TablePageSpec, TablePageView,
};
pub(crate) use table_views::{
    hosts_page_hits, keybindings_page_hits, paint_hosts_page, paint_keybindings_page,
};
pub use table_views::{HostsPageView, KeybindingsPageView};

/// The room a **page's content** has inside the terminal band: the page margin
/// (24 px) at the left and the right, a little air above the title, and the
/// foot's own padding below. The page's surface fills the whole band; its
/// content stands inside this one.
pub(crate) fn page_inner(terminal: Band, cfg: &ChromeConfig) -> Band {
    let margin = (crate::form_page::PAGE_MARGIN * cfg.scale).min(terminal.w * 0.25);
    let top = (8.0 * cfg.scale).min(terminal.h * 0.1);
    let bottom = (12.0 * cfg.scale).min(terminal.h * 0.1);
    Band::at(
        terminal.x + margin,
        terminal.y + top,
        (terminal.w - 2.0 * margin).max(0.0),
        (terminal.h - top - bottom).max(0.0),
    )
}

/// The gap between a page's last row and its foot's rule, which stands in the
/// middle of it.
pub(crate) fn page_foot_gap(cfg: &ChromeConfig) -> f32 {
    12.0 * cfg.scale
}

/// Draws the one-pixel rule above a page's foot.
pub(crate) fn paint_page_foot_rule(c: &mut Chrome, cfg: &ChromeConfig, page: &Band, foot: &Band) {
    if foot.is_empty() {
        return;
    }
    let tokens = crate::look::FormTokens::from(cfg);
    let y = (foot.y - page_foot_gap(cfg) * 0.5).round();
    fill(
        c,
        &Band::at(foot.x, y, foot.w.min(page.w), tokens.hairline),
        tokens.divider,
    );
}
