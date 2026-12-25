//! The **columns** of the sidebar browser and the **status line** under its
//! list.
//!
//! Name, Size and Modified are the sidebar's default; Permissions, Owner and
//! Type are optional (the header's right-click menu). This module is **data
//! only**: which columns, how wide, what a cell says, and what the status line
//! says. The painter and the hit map read the one [`layout_columns`], so a
//! separator drawn at one place is the separator dragged there.

use std::collections::BTreeMap;

/// One column of the browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Column {
    /// The entry's name (always shown).
    Name,
    /// The size, human (`1.2 KiB`); a folder's cell is empty.
    Size,
    /// The modification time, `yyyy-mm-dd hh:mm`.
    Modified,
    /// The permissions, `rwxr-xr-x`.
    Permissions,
    /// The owner, `uid:gid`.
    Owner,
    /// The type (the extension, or `directory`).
    Type,
}

/// Every column, in the order the header's menu lists them.
pub const ALL: [Column; 6] = [
    Column::Name,
    Column::Size,
    Column::Modified,
    Column::Permissions,
    Column::Owner,
    Column::Type,
];

impl Column {
    /// The word the settings and the state file use.
    pub fn key(self) -> &'static str {
        match self {
            Column::Name => "name",
            Column::Size => "size",
            Column::Modified => "modified",
            Column::Permissions => "permissions",
            Column::Owner => "owner",
            Column::Type => "type",
        }
    }

    /// The column a word names.
    pub fn parse(word: &str) -> Option<Column> {
        ALL.into_iter().find(|c| c.key() == word.trim())
    }

    /// The heading, from the catalogue.
    pub fn label(self) -> String {
        emuterra_session::tr!(match self {
            Column::Name => "transfer-queue.column-name",
            Column::Size => "transfer-queue.column-size",
            Column::Modified => "transfer-queue.column-modified",
            Column::Permissions => "sidebar-columns.permissions",
            Column::Owner => "sidebar-columns.owner",
            Column::Type => "transfer-queue.column-type",
        })
    }

    /// The model's sort column, when the column sorts.
    pub fn sort(self) -> Option<crate::file_pane::SortColumn> {
        match self {
            Column::Name => Some(crate::file_pane::SortColumn::Name),
            Column::Size => Some(crate::file_pane::SortColumn::Size),
            Column::Modified => Some(crate::file_pane::SortColumn::Date),
            Column::Type => Some(crate::file_pane::SortColumn::Type),
            Column::Permissions | Column::Owner => None,
        }
    }

    /// The column that heads a model sort.
    pub fn of_sort(sort: crate::file_pane::SortColumn) -> Column {
        match sort {
            crate::file_pane::SortColumn::Name => Column::Name,
            crate::file_pane::SortColumn::Size => Column::Size,
            crate::file_pane::SortColumn::Date => Column::Modified,
            crate::file_pane::SortColumn::Type => Column::Type,
        }
    }

    /// The width, in characters of the interface font, a column starts with
    /// (the name takes what the others leave).
    pub fn default_chars(self) -> f32 {
        match self {
            Column::Name => 0.0,
            Column::Size => 8.0,
            Column::Modified => 16.0,
            Column::Permissions => 10.0,
            Column::Owner => 9.0,
            Column::Type => 9.0,
        }
    }
}

/// The three rows of the item count (`1 item`, `2 items`, `5 items`).
pub const ITEMS_KEYS: [&str; 3] = [
    "sidebar-columns.items-one",
    "sidebar-columns.items-few",
    "sidebar-columns.items-many",
];

/// The columns a list names, in its order. `name` is always first and shown,
/// an unknown word is dropped, and a word repeated is shown once.
pub fn parse_list(list: &str) -> Vec<Column> {
    let mut out = vec![Column::Name];
    for word in list.split(',') {
        if let Some(column) = Column::parse(word) {
            if !out.contains(&column) {
                out.push(column);
            }
        }
    }
    out
}

/// The list a set of columns is written as.
pub fn write_list(columns: &[Column]) -> Vec<String> {
    columns.iter().map(|c| c.key().to_string()).collect()
}

/// The set after the person ticked or unticked `column` in the header's menu.
/// `Name` cannot be removed.
pub fn toggled(columns: &[Column], column: Column) -> Vec<Column> {
    if column == Column::Name {
        return columns.to_vec();
    }
    if columns.contains(&column) {
        return columns.iter().copied().filter(|c| *c != column).collect();
    }
    // Back in the order of the menu, so the header reads the same each time.
    ALL.into_iter()
        .filter(|c| columns.contains(c) || *c == column)
        .collect()
}

/// The widths of the columns on a frame of `total` pixels.
///
/// `stored` holds the widths the person dragged (by column key, in pixels at
/// scale 1); a column without one starts at its default of `char_w` pixels per
/// character. The **name** takes what is left, never less than `min_name`, and
/// when the sum would overflow the others give way from the right.
pub fn layout_columns(
    total: f32,
    columns: &[Column],
    stored: &BTreeMap<String, u32>,
    scale: f32,
    char_w: f32,
    min_name: f32,
) -> Vec<f32> {
    layout_columns_floored(
        total,
        columns,
        stored,
        scale,
        char_w,
        min_name,
        &BTreeMap::new(),
    )
}

/// [`layout_columns`] with a **floor** per column, in pixels: a column with a
/// floor is never narrower than it, whatever was dragged and however narrow the
/// pane (the Size column's floor is its widest value and its heading, so a size
/// is never cut). The name gives way instead.
pub fn layout_columns_floored(
    total: f32,
    columns: &[Column],
    stored: &BTreeMap<String, u32>,
    scale: f32,
    char_w: f32,
    min_name: f32,
    floors: &BTreeMap<Column, f32>,
) -> Vec<f32> {
    let floor_of = |column: &Column| floors.get(column).copied().unwrap_or(0.0).max(char_w * 3.0);
    let mut widths: Vec<f32> = columns
        .iter()
        .map(|column| match column {
            Column::Name => 0.0,
            other => stored
                .get(other.key())
                .map(|w| *w as f32 * scale)
                .unwrap_or(other.default_chars() * char_w)
                .max(floor_of(other)),
        })
        .collect();
    let others: f32 = widths.iter().sum();
    let mut name = total - others;
    if name < min_name {
        // Take the shortage back from the last columns, one at a time.
        let mut shortage = min_name - name;
        for (index, width) in widths.iter_mut().enumerate().rev() {
            if shortage <= 0.0 {
                break;
            }
            let floor = columns.get(index).map_or(char_w * 3.0, floor_of);
            let give = (*width - floor).max(0.0).min(shortage);
            *width -= give;
            shortage -= give;
        }
        name = (total - widths.iter().sum::<f32>()).max(0.0);
    }
    if let Some(first) = widths.first_mut() {
        *first = name;
    }
    widths
}

/// A size in the shortest true spelling: `512 B`, `1.2 KiB`, `4.1 MiB`.
pub fn human_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// `yyyy-mm-dd hh:mm` in this machine's zone, empty when the server sent none.
pub fn modified_text(seconds: Option<i64>) -> String {
    match seconds {
        Some(seconds) => {
            let stamp = crate::clock::from_unix(seconds);
            format!("{} {:02}:{:02}", stamp.date(), stamp.hour, stamp.minute)
        }
        None => String::new(),
    }
}

/// `rwxr-xr-x` from a mode, with the type letter of the entry in front when
/// the mode carries one (`d` for a folder, `l` for a link).
pub fn permissions_text(mode: Option<u32>) -> String {
    let Some(mode) = mode else {
        return String::new();
    };
    let kind = match mode & 0o170000 {
        0o040000 => 'd',
        0o120000 => 'l',
        _ => '-',
    };
    let mut out = String::from(kind);
    for shift in [6u32, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        out.push(if bits & 4 != 0 { 'r' } else { '-' });
        out.push(if bits & 2 != 0 { 'w' } else { '-' });
        out.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    out
}

/// The status line: `12 items · 3 selected (4.1 MiB) · 5 hidden`, with the
/// active filter after it. Parts that are zero are left out, except the items.
pub fn status_line(
    items: usize,
    selected: usize,
    selected_bytes: u64,
    hidden: usize,
    filter: &str,
) -> String {
    let mut parts = vec![emuterra_session::tr!(
        emuterra_viewmodel::status::counted_key(ITEMS_KEYS, items),
        "count" => &items.to_string()
    )];
    if selected > 0 {
        let size = if selected_bytes > 0 {
            format!(" ({})", human_size(selected_bytes))
        } else {
            String::new()
        };
        parts.push(format!(
            "{}{size}",
            emuterra_session::tr!(
                "sidebar-columns.selected",
                "count" => &selected.to_string()
            )
        ));
    }
    if hidden > 0 {
        parts.push(emuterra_session::tr!(
            "sidebar-columns.hidden",
            "count" => &hidden.to_string()
        ));
    }
    if !filter.is_empty() {
        parts.push(emuterra_session::tr!(
            "sidebar-columns.filter",
            "filter" => filter
        ));
    }
    parts.join(" \u{b7} ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_the_name_first_and_drops_what_it_does_not_know() {
        assert_eq!(
            parse_list("size,bogus,modified,size"),
            [Column::Name, Column::Size, Column::Modified]
        );
        assert_eq!(parse_list(""), [Column::Name]);
        assert_eq!(
            parse_list("modified,name"),
            [Column::Name, Column::Modified]
        );
    }

    #[test]
    fn a_column_toggles_in_the_menus_order_and_the_name_stays() {
        let base = parse_list("name,size,modified");
        let with_type = toggled(&base, Column::Type);
        assert_eq!(
            with_type,
            [Column::Name, Column::Size, Column::Modified, Column::Type]
        );
        let with_owner = toggled(&with_type, Column::Owner);
        assert_eq!(
            with_owner,
            [
                Column::Name,
                Column::Size,
                Column::Modified,
                Column::Owner,
                Column::Type
            ]
        );
        assert_eq!(toggled(&with_owner, Column::Owner), with_type);
        assert_eq!(toggled(&base, Column::Name), base);
    }

    #[test]
    fn the_name_takes_what_the_other_columns_leave() {
        let columns = parse_list("name,size,modified");
        let widths = layout_columns(400.0, &columns, &BTreeMap::new(), 1.0, 8.0, 80.0);
        assert_eq!(widths.len(), 3);
        assert_eq!(widths[1], 64.0);
        assert_eq!(widths[2], 128.0);
        assert_eq!(widths[0], 400.0 - 64.0 - 128.0);
        assert!((widths.iter().sum::<f32>() - 400.0).abs() < 0.01);
    }

    #[test]
    fn a_dragged_width_is_kept_and_a_narrow_pane_squeezes_the_last_columns() {
        let columns = parse_list("name,size,modified");
        let mut stored = BTreeMap::new();
        stored.insert("size".to_string(), 100);
        let widths = layout_columns(400.0, &columns, &stored, 1.0, 8.0, 80.0);
        assert_eq!(widths[1], 100.0);
        // 200 px: the name wants 80, so the others give 108 px back, last first.
        let narrow = layout_columns(200.0, &columns, &stored, 1.0, 8.0, 80.0);
        assert!(narrow[0] >= 80.0 - 0.01, "the name keeps its minimum");
        assert!((narrow.iter().sum::<f32>() - 200.0).abs() < 0.01);
        assert!(narrow[2] < 128.0, "the last column gave way first");
    }

    #[test]
    fn sizes_dates_and_modes_read_as_expected() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(1229), "1.2 KiB");
        assert_eq!(human_size(4_299_161), "4.1 MiB");
        assert_eq!(modified_text(None), "");
        let text = modified_text(Some(1_700_000_000));
        // yyyy-mm-dd hh:mm, whatever zone the machine is in.
        assert_eq!(text.len(), 16, "{text}");
        assert_eq!(&text[4..5], "-");
        assert_eq!(&text[10..11], " ");
        assert_eq!(&text[13..14], ":");
        assert_eq!(permissions_text(Some(0o100644)), "-rw-r--r--");
        assert_eq!(permissions_text(Some(0o040755)), "drwxr-xr-x");
        assert_eq!(permissions_text(None), "");
    }

    #[test]
    fn the_status_line_leaves_out_what_is_zero() {
        assert_eq!(status_line(12, 0, 0, 0, ""), "12 items");
        assert_eq!(
            status_line(12, 3, 4_299_161, 5, ""),
            "12 items \u{b7} 3 selected (4.1 MiB) \u{b7} 5 hidden"
        );
        assert_eq!(status_line(1, 0, 0, 0, "log"), "1 item \u{b7} Filter: log");
        // Folders only: no size in the parentheses.
        assert_eq!(status_line(4, 2, 0, 0, ""), "4 items \u{b7} 2 selected");
    }
}
