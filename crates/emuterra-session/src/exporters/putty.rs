//! The **PuTTY** export — the sessions as a registry file (`.reg`).
//!
//! ```text
//! Windows Registry Editor Version 5.00
//!
//! [HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\PROD/web-1]
//! "HostName"="192.0.2.10"
//! "PortNumber"=dword:00000016
//! "UserName"="root"
//! "Protocol"="ssh"
//! ```
//!
//! Double-clicking the file imports it into the registry.
//!
//! * **The session key's name** is PuTTY's own escaping (`mungestr` in
//!   PuTTY's `windows/storage.c`): a space, `\`, `*`, `?`, `%`, a control
//!   character, anything above `~`, and a `.` in the first position become
//!   `%XX`.
//! * **PuTTY has no folders**, so the folder is a **prefix of the name** —
//!   `PROD/web-1` — and an empty folder is not carried.
//! * **PuTTY stores no passwords**, so none is written.
//! * **The key** is written as `PublicKeyFile`, as the bookmark has it. PuTTY
//!   reads `.ppk` keys, and the summary says an OpenSSH key needs PuTTYgen.
//! * **The encoding** is UTF-16LE with a byte order mark and CRLF — what
//!   `regedit` itself writes, and what it reads without a question.

use super::{ExportHost, ExportSet, FOLDER_SEPARATOR};

/// The registry key PuTTY's sessions live under.
pub const SESSIONS_KEY: &str = r"HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions";

/// The `.reg` header.
pub const HEADER: &str = "Windows Registry Editor Version 5.00";

/// The file, as text (before it is encoded).
pub fn render_text(set: &ExportSet) -> String {
    let mut out = format!("{HEADER}\r\n\r\n");
    for h in &set.hosts {
        out.push_str(&session(h));
        out.push_str("\r\n");
    }
    out
}

/// The file, as `regedit` writes it: UTF-16LE with a byte order mark.
pub fn render(set: &ExportSet) -> Vec<u8> {
    let text = render_text(set);
    let mut bytes = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// The session's name in PuTTY: the folder as a prefix.
pub fn session_name(h: &ExportHost) -> String {
    match h.folder() {
        Some(folder) => format!("{folder}{FOLDER_SEPARATOR}{}", h.name()),
        None => h.name().to_string(),
    }
}

fn session(h: &ExportHost) -> String {
    let mut out = format!("[{SESSIONS_KEY}\\{}]\r\n", mungestr(&session_name(h)));
    out.push_str(&format!("\"HostName\"=\"{}\"\r\n", reg_string(&h.hostname)));
    out.push_str(&format!("\"PortNumber\"=dword:{:08x}\r\n", h.port));
    out.push_str(&format!("\"UserName\"=\"{}\"\r\n", reg_string(&h.user)));
    out.push_str("\"Protocol\"=\"ssh\"\r\n");
    if let Some(key) = h.bookmark.identity_file.as_deref() {
        out.push_str(&format!("\"PublicKeyFile\"=\"{}\"\r\n", reg_string(key)));
    }
    out
}

/// PuTTY's escaping of a session name into a registry key name.
pub fn mungestr(name: &str) -> String {
    let mut out = String::new();
    for (i, &b) in name.as_bytes().iter().enumerate() {
        let escape = b == b' '
            || b == b'\\'
            || b == b'*'
            || b == b'?'
            || b == b'%'
            || !(b' '..=b'~').contains(&b)
            || (b == b'.' && i == 0);
        if escape {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

/// A `.reg` string value: a backslash and a quote are escaped.
pub fn reg_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
