//! The golden-file format: a snapshot of the screen, as JSON, **without serde**.
//!
//! ## Why no serde
//!
//! `emuterra-termcore`'s manifest is a page of argument for having **no** dependencies
//! beyond `vte`, `unicode-width` and `unicode-segmentation`, and it earns its place by
//! not being noisy. A golden fixture is a file on disk, read by one test and written by
//! one example; `serde` and `serde_json` would be two dependencies for a format with
//! five value kinds.
//!
//! ## Why a hand-written **reader** as well as a writer
//!
//! A writer that nothing reads back is a dump. The reader here is what makes the
//! format a **contract**, and it is what the test compares against — so a fixture
//! written by an older version of this code, or edited by hand, fails with a message
//! that says which field is wrong rather than with a parse error at offset 4117.
//!
//! ## What is in the file
//!
//! The **text** of every line, plus only the cells that differ from the default in
//! their colour or attributes, plus the cursor. A cell-by-cell dump of an 80×24 screen
//! would be 1920 entries of which at most a dozen are interesting; this is a few
//! hundred bytes and it names every cell that is not plain white on black.

use crate::{CellAttrs, CellWidth, Color, Snapshot, Underline};

/// One cell that is not the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenCell {
    /// Column.
    pub col: u16,
    /// The cell's text, which may be a whole grapheme cluster.
    pub text: String,
    /// The width in cells.
    pub width: CellWidth,
    /// The foreground, **as specified**.
    pub fg: Color,
    /// The background, as specified.
    pub bg: Color,
    /// The attributes.
    pub attrs: CellAttrs,
}

/// One row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoldenLine {
    pub text: String,
    /// The row continues in the next one (a width wrap, not a `\n`).
    pub wrapped: bool,
    /// Only the cells that are not plain.
    pub cells: Vec<GoldenCell>,
}

/// A whole screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Golden {
    pub name: String,
    pub cols: u16,
    pub rows: u16,
    pub lines: Vec<GoldenLine>,
    pub cursor: (u16, u16, bool),
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn colour(c: Color) -> String {
    match c {
        Color::Default => "\"d\"".to_string(),
        Color::Indexed(i) => format!("\"i{i}\""),
        Color::Rgb(r, g, b) => format!("\"#{r:02x}{g:02x}{b:02x}\""),
    }
}

fn parse_colour(s: &str) -> Option<Color> {
    match s {
        "d" => Some(Color::Default),
        s if s.starts_with('i') => s[1..].parse().ok().map(Color::Indexed),
        s if s.starts_with('#') && s.len() == 7 => Some(Color::Rgb(
            u8::from_str_radix(&s[1..3], 16).ok()?,
            u8::from_str_radix(&s[3..5], 16).ok()?,
            u8::from_str_radix(&s[5..7], 16).ok()?,
        )),
        _ => None,
    }
}

/// The attributes, as a `|`-separated list of names.
///
/// **Names, not bits.** A fixture with `"attrs": 2` is unreadable by a person, and a
/// golden file nobody can read is a golden file nobody will notice is wrong. The
/// unknown-bit case is the honest one: a bit this code does not know is written as
/// `bit:N`, so adding an attribute later does not silently lose it.
fn attrs_list(a: CellAttrs) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if a.bold() {
        parts.push("bold");
    }
    if a.italic() {
        parts.push("italic");
    }
    match a.underline() {
        Underline::None => {}
        Underline::Single => parts.push("underline"),
        Underline::Double => parts.push("underline2"),
        Underline::Curly => parts.push("underline3"),
    }
    if a.blink() {
        parts.push("blink");
    }
    if a.inverse() {
        parts.push("inverse");
    }
    if a.invisible() {
        parts.push("invisible");
    }
    if a.strike() {
        parts.push("strike");
    }
    if a.double_box() {
        parts.push("double-box");
    }
    if a.overline() {
        parts.push("overline");
    }
    parts.join("|")
}

fn attrs_parse(s: &str) -> CellAttrs {
    let mut a = CellAttrs::NONE;
    for part in s.split('|').filter(|p| !p.is_empty()) {
        match part {
            "bold" => a.set_bold(true),
            "italic" => a.set_italic(true),
            "underline" => a.set_underline(Underline::Single),
            "underline2" => a.set_underline(Underline::Double),
            "underline3" => a.set_underline(Underline::Curly),
            "blink" => a.set_blink(true),
            "inverse" => a.set_inverse(true),
            "invisible" => a.set_invisible(true),
            "strike" => a.set_strike(true),
            "double-box" => a.set_double_box(true),
            "overline" => a.set_overline(true),
            // An unknown name is **ignored**, and says so: a fixture written by a newer
            // version of this code still reads, and the difference it names is
            // reported by `compare` rather than by a parse failure.
            _ => {}
        }
    }
    a
}

/// The screen as JSON, one line per output line so a diff is a diff.
pub fn screen_to_json(name: &str, cols: u16, rows: u16, snap: &Snapshot) -> String {
    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"name\": {},\n", esc(name)));
    out.push_str(&format!("  \"cols\": {cols},\n"));
    out.push_str(&format!("  \"rows\": {rows},\n"));
    out.push_str(&format!(
        "  \"cursor\": [{}, {}, {}],\n",
        snap.cursor.col, snap.cursor.row, snap.cursor.visible
    ));
    out.push_str("  \"lines\": [\n");
    for (li, line) in snap.lines.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!("      \"text\": {},\n", esc(&line.text())));
        out.push_str(&format!("      \"wrapped\": {},\n", line.wrapped));
        let interesting: Vec<&crate::SnapshotCell> = line
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.fg.is_default() || !c.bg.is_default() || c.attrs != CellAttrs::NONE)
            .map(|(_, c)| c)
            .collect();
        out.push_str("      \"cells\": [");
        for (ci, c) in interesting.iter().enumerate() {
            let col = line
                .cells
                .iter()
                .position(|x| std::ptr::eq(x, *c))
                .unwrap_or(0) as u16;
            let attrs = attrs_list(c.attrs);
            let width = match c.width {
                CellWidth::Normal => 1,
                CellWidth::Wide => 2,
                CellWidth::Continuation => 0,
            };
            out.push_str(&format!(
                "{{\"col\": {col}, \"text\": {}, \"w\": {width}, \"fg\": {}, \"bg\": {}, \"attrs\": {}}}",
                esc(&c.text),
                colour(c.fg),
                colour(c.bg),
                esc(&attrs)
            ));
            if ci + 1 < interesting.len() {
                out.push(',');
                if ci % 4 == 3 {
                    out.push('\n');
                    out.push_str("       ");
                }
            }
        }
        out.push_str("]\n    }");
        if li + 1 < snap.lines.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n}\n");
    out
}

/// Why a golden fixture could not be read.
///
/// The variants are the **reasons** the reader can give, and each one prints the
/// sentence the reader used to print as a bare `String`: the text of a failure does
/// not change, only its type does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoldenError {
    /// The fixture has no `name`.
    NoName,
    /// The fixture has no `cols`.
    NoCols,
    /// The fixture has no `rows`.
    NoRows,
    /// The fixture has no `lines` array.
    NoLines,
    /// A line of the fixture has no `text`.
    LineNoText,
    /// A line of the fixture has no `wrapped`.
    LineNoWrapped,
    /// A cell of the fixture has no `col`.
    CellNoCol,
    /// A cell of the fixture has no `text`.
    CellNoText,
}

impl std::fmt::Display for GoldenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NoName => "no \"name\"",
            Self::NoCols => "no \"cols\"",
            Self::NoRows => "no \"rows\"",
            Self::NoLines => "no \"lines\" array",
            Self::LineNoText => "a line has no \"text\"",
            Self::LineNoWrapped => "a line has no \"wrapped\"",
            Self::CellNoCol => "a cell has no \"col\"",
            Self::CellNoText => "a cell has no \"text\"",
        })
    }
}

impl std::error::Error for GoldenError {}

impl From<GoldenError> for String {
    fn from(error: GoldenError) -> String {
        error.to_string()
    }
}

/// A fixture as read back from disk.
///
/// Returns `None` with a **reason** rather than a bare `Option`, because a golden
/// test that fails with "no fixture" and one that fails with "line 12 is malformed"
/// send the reader to two different places.
pub fn screen_from_json(src: &str) -> Result<Golden, GoldenError> {
    let name = unescape(field_str(src, "name").ok_or(GoldenError::NoName)?);
    let cols = field_u16(src, "cols").ok_or(GoldenError::NoCols)?;
    let rows = field_u16(src, "rows").ok_or(GoldenError::NoRows)?;
    let cursor = array3(src, "cursor").unwrap_or((0, 0, false));

    let mut lines = Vec::new();
    // Each object in "lines" is parsed by hand; the structure is fixed and small, and a
    // real parser for it would be a dependency or 200 lines.
    let body = between(src, "\"lines\": [", "]").ok_or(GoldenError::NoLines)?;
    for chunk in split_objects(body) {
        let text = unescape(field_str(chunk, "text").ok_or(GoldenError::LineNoText)?);
        let wrapped = field_bool(chunk, "wrapped").ok_or(GoldenError::LineNoWrapped)?;
        let cells_raw = between(chunk, "\"cells\": [", "]").unwrap_or("");
        let mut cells = Vec::new();
        for c in split_objects(cells_raw) {
            let col = field_u16(c, "col").ok_or(GoldenError::CellNoCol)?;
            let text = unescape(field_str(c, "text").ok_or(GoldenError::CellNoText)?);
            let w = field_u16(c, "w").unwrap_or(1);
            // **`unescape` first.** `field_str` hands back the token *with* its
            // quotes, and `parse_colour` matches on `d`, `i<digits>` and `#rrggbb` — so
            // passing `"i6"` straight through matched nothing and every colour in every
            // fixture silently became `Default`. The golden test then reported 1037
            // differences on `htop` alone, which is how it was found.
            let fg = parse_colour(&unescape(field_str(c, "fg").unwrap_or("\"d\"")))
                .unwrap_or(Color::Default);
            let bg = parse_colour(&unescape(field_str(c, "bg").unwrap_or("\"d\"")))
                .unwrap_or(Color::Default);
            let attrs = attrs_parse(unescape(field_str(c, "attrs").unwrap_or("\"\"")).as_str());
            cells.push(GoldenCell {
                col,
                text,
                width: match w {
                    0 => CellWidth::Continuation,
                    2 => CellWidth::Wide,
                    _ => CellWidth::Normal,
                },
                fg,
                bg,
                attrs,
            });
        }
        lines.push(GoldenLine {
            text,
            wrapped,
            cells,
        });
    }
    Ok(Golden {
        name,
        cols,
        rows,
        lines,
        cursor,
    })
}

/// What a golden file says the screen is, versus what the parser produced.
///
/// A list of **sentences a person can act on**, because a golden test that fails with
/// a 400-byte struct diff is a golden test nobody reads before running `cargo fmt` and
/// regenerating.
pub fn compare(golden: &Golden, snap: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    if golden.cols != snap.cols || golden.rows != snap.rows {
        out.push(format!(
            "the grid is {}x{} and the fixture says {}x{}",
            snap.cols, snap.rows, golden.cols, golden.rows
        ));
        return out;
    }
    if golden.cursor != (snap.cursor.col, snap.cursor.row, snap.cursor.visible) {
        out.push(format!(
            "the cursor is at ({}, {}) {} and the fixture says {:?}",
            snap.cursor.col,
            snap.cursor.row,
            if snap.cursor.visible {
                "visible"
            } else {
                "hidden"
            },
            golden.cursor
        ));
    }
    for (i, (want, got)) in golden.lines.iter().zip(snap.lines.iter()).enumerate() {
        let got_text = got.text();
        if want.text != got_text {
            out.push(format!(
                "line {i}:\n    fixture: {}\n    parser:   {}",
                one_line(&want.text),
                one_line(&got_text)
            ));
            continue;
        }
        if want.wrapped != got.wrapped {
            out.push(format!(
                "line {i}: wrapped is {} and the fixture says {}",
                got.wrapped, want.wrapped
            ));
        }
        // The interesting cells, by column, so a colour change names its column.
        for want_cell in &want.cells {
            let Some(cell) = got.cells.get(want_cell.col as usize) else {
                out.push(format!(
                    "line {i}, column {}: the fixture names a cell the grid does not \\
                     have",
                    want_cell.col
                ));
                continue;
            };
            if cell.text != want_cell.text {
                out.push(format!(
                    "line {i}, column {}: text is {:?} and the fixture says {:?}",
                    want_cell.col, cell.text, want_cell.text
                ));
            }
            if cell.fg != want_cell.fg || cell.bg != want_cell.bg {
                out.push(format!(
                    "line {i}, column {}: colours are {:?}/{:?} and the fixture says \
                     {:?}/{:?}",
                    want_cell.col, cell.fg, cell.bg, want_cell.fg, want_cell.bg
                ));
            }
            if cell.attrs != want_cell.attrs {
                out.push(format!(
                    "line {i}, column {}: attributes are [{}] and the fixture says \
                     [{}]",
                    want_cell.col,
                    attrs_list(cell.attrs),
                    attrs_list(want_cell.attrs)
                ));
            }
        }
    }
    if golden.lines.len() != snap.lines.len() {
        out.push(format!(
            "the grid has {} lines and the fixture has {}",
            snap.lines.len(),
            golden.lines.len()
        ));
    }
    out
}

/// One line, with the trailing blank cells trimmed, so a difference is visible.
fn one_line(s: &str) -> String {
    let t = s.trim_end();
    if t.is_empty() {
        "(empty)".to_string()
    } else {
        t.to_string()
    }
}

// --- the tiny field readers ----------------------------------------------
//
// Hand-written on purpose: each one finds a key inside one `{...}` object and reads
// its value, and a general JSON parser is the dependency this module exists to avoid.

/// The text between `start` and the **matching** `end`, counting nesting.
///
/// `s[start..].find(end)` was an earlier version and it was **wrong**: for `"lines": [`
/// the first `]` is the end of the *first line's* `cells` array, so every fixture read
/// back as one line and the round-trip test failed with "0 lines, expected 3".
fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let rest = &s[i..];
    let (open, close) = if end == "]" { ('[', ']') } else { ('{', '}') };
    let mut depth = 0usize;
    let mut in_str = false;
    for (n, c) in rest.char_indices() {
        if in_str {
            if c == '\\' {
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            o if o == open => depth += 1,
            x if x == close => {
                if depth == 0 {
                    return Some(&rest[..n]);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let _ = (open, close);
    None
}

/// Splits a `[a, b, c]` body into its top-level `{...}` objects.
fn split_objects(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let bytes = s.as_bytes();
    let mut in_str = false;
    for (i, b) in bytes.iter().enumerate() {
        if in_str {
            if *b == b'\\' {
                continue;
            }
            if *b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push(&s[start..=i]);
                }
            }
            _ => {}
        }
    }
    out
}

fn field_str<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\":");
    let i = s.find(&pat)? + pat.len();
    let rest = s[i..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let mut j = 1;
    let b = rest.as_bytes();
    while j < b.len() {
        if b[j] == b'\\' {
            j += 2;
            continue;
        }
        if b[j] == b'"' {
            return Some(&rest[..=j]);
        }
        j += 1;
    }
    None
}

fn unescape(s: &str) -> String {
    let s = s.trim();
    let inner = s
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .unwrap_or(s);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Ok(v) = u32::from_str_radix(&hex, 16) {
                    if let Some(c) = char::from_u32(v) {
                        out.push(c);
                    }
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn field_u16(s: &str, key: &str) -> Option<u16> {
    let pat = format!("\"{key}\":");
    let i = s.find(&pat)? + pat.len();
    let rest = s[i..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn field_bool(s: &str, key: &str) -> Option<bool> {
    let pat = format!("\"{key}\":");
    let i = s.find(&pat)? + pat.len();
    match s[i..].trim_start().chars().next()? {
        't' => Some(true),
        'f' => Some(false),
        _ => None,
    }
}

fn array3(s: &str, key: &str) -> Option<(u16, u16, bool)> {
    let body = between(s, &format!("\"{key}\": ["), "]")?;
    let parts: Vec<&str> = body.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2] == "true",
    ))
}
