//! ## What is known, and what is not verified
//!
//! Until then the summary says so.
//!
//! The shape, as far as it is known:
//!
//! * an INI file, CRLF line endings;
//! * one **section per folder** — `[Bookmarks]` is the root, `[Bookmarks_1]`,
//!   `[Bookmarks_2]`, … the others — each with `SubRep=` (the folder's path,
//!   nested with a **backslash**: `PROD\db`) and `ImgNum=` (the folder's icon,
//!   `42` for the root and `41` for a folder);
//! * one line per session in its folder's section:
//!   `name= #109#0%host%port%user%…#<font>%…#0# #-1`.
//!
//! The session line's SSH part, split on `%` (field 0 is the session type, `0`
//! for SSH; `109` before it is the icon):
//!
//! | field | meaning | written |
//! |---|---|---|
//! | 1 | remote host | the host in force |
//! | 2 | port | the port in force |
//! | 3 | user name | the user in force |
//! | 5, 6 | X11 forwarding, compression (`-1` = on) | `-1`, `-1` |
//! | 14 | private key path | the bookmark's key, `~/` → `_ProfileDir_\` — **the position is unverified** |
//! | the rest | — | as quoted |
//!
//! **Names**: `=`, `[`, `]`, `%` and `#` are part of the file's syntax, so a
//! session name that holds one has it replaced by `_` (a line `a=b= #109#…`
//! would be a session called `a`).

use super::{ExportHost, ExportSet};

/// The root folder's icon.
pub const ROOT_IMG: u32 = 42;
/// A folder's icon.
pub const FOLDER_IMG: u32 = 41;

/// The usual default terminal settings, as its exports carry them.
const TERMINAL_DEFAULTS: &str = "DejaVu Sans Mono%10%0%0%-1%15%236,236,236%30,30,30%180,180,192%0%-1%0%%xterm%-1%-1%_Std_Colors_0_%80%24%0%1%-1%<none>%%0%0%-1";

/// The whole file.
pub fn render(set: &ExportSet) -> String {
    let mut out = String::new();
    section(&mut out, "Bookmarks", "", ROOT_IMG);
    for h in set.hosts_in(None) {
        out.push_str(&session_line(h));
    }
    for (i, folder) in set.folders.iter().enumerate() {
        out.push_str("\r\n");
        section(
            &mut out,
            &format!("Bookmarks_{}", i + 1),
            &folder.path.replace(super::FOLDER_SEPARATOR, "\\"),
            FOLDER_IMG,
        );
        for h in set.hosts_in(Some(&folder.path)) {
            out.push_str(&session_line(h));
        }
    }
    out
}

fn section(out: &mut String, name: &str, sub_rep: &str, img: u32) {
    out.push_str(&format!("[{name}]\r\nSubRep={sub_rep}\r\nImgNum={img}\r\n"));
}

/// A session's name with the file's syntax characters replaced.
pub fn session_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '=' | '[' | ']' | '%' | '#' | '\r' | '\n' => '_',
            c => c,
        })
        .collect()
}

/// A key path in the usual spelling: `~/` is the profile directory, and the separator is
/// a backslash. `~/` is the profile directory, and the separator is a backslash.
pub fn key_path(path: &str) -> String {
    let path = match path.strip_prefix("~/") {
        Some(rest) => format!("_ProfileDir_\\{rest}"),
        None => path.to_string(),
    };
    path.replace('/', "\\").replace('%', "_")
}

/// One session line.
pub fn session_line(h: &ExportHost) -> String {
    let key = h
        .bookmark
        .identity_file
        .as_deref()
        .map(key_path)
        .unwrap_or_default();
    let ssh = format!(
        "0%{}%{}%{}%%-1%-1%%%%%0%0%0%{}%%-1%0%0%0%%1080%%0%0%1",
        field(&h.hostname),
        h.port,
        field(&h.user),
        key
    );
    format!(
        "{}= #109#{ssh}#{TERMINAL_DEFAULTS}#0# #-1\r\n",
        session_name(h.name())
    )
}

/// A field of the session line — `%` and `#` are separators.
fn field(text: &str) -> String {
    text.replace(['%', '#'], "_")
}
