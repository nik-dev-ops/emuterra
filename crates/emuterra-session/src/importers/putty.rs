//! **PuTTY** — the registry on Windows, `~/.putty/sessions` elsewhere.
//!
//! ## The store is a trait
//!
//! PuTTY keeps its sessions in two places: the Windows registry
//! (`HKCU\Software\SimonTatham\PuTTY\Sessions`) and — on the systems that
//! carry the file form — one file per session under `~/.putty/sessions`. The
//! **parser** is the same for both, so the parser takes a **store** (a trait)
//! and the store is what differs. That is not a shape chosen for tidiness: the
//! registry can only be read on Windows, so a parser that read the registry
//! directly could not be **tested** on the machine that writes the tests. The
//! store is therefore a trait, the file store is the one the tests use, and
//! the registry store is `#[cfg(windows)]`.
//!
//! ## The format
//!
//! One `key=value` line per setting, the value after the first `=`. PuTTY
//! escapes a backslash and the three control characters it may put into a
//! value (`\\`, `\n`, `\r`, `\t`) and this reader undoes exactly those four.
//! A line that is not a `key=value` line is a **fault**, not a setting to skip:
//! the file is a program else's and a line the reader does not understand is
//! the reader's problem to report, with the file and the line.
//!
//! ## The session name
//!
//! PuTTY percent-encodes the session name for the file name and for the
//! registry key, so `web 1` is `web%201`. The reader decodes it, because the
//! name a person knows is the decoded one.
//!
//! ## The fields
//!
//! | PuTTY | where it goes |
//! |---|---|
//! | `HostName` | the host |
//! | `PortNumber` | the port (22 when the setting is absent) |
//! | `UserName` | the user |
//! | `PublicKeyFile` | the bookmark's own `IdentityFile` |
//! | `Protocol` | a session that is not `ssh` is **skipped**, with the reason |
//! | `ProxyHost`, `ProxyPort`, `ProxyMethod` | the **note** — a bookmark has no proxy field |
//! | `PortForwardings` | the **note** — a bookmark has no tunnel field here |
//! | `HostKeyCAFile` | — |
//!
//! ## Teleport
//!
//! PuTTY has **no** per-session Teleport field: a Teleport session is an ordinary SSH session
//! whose extra data is the **proxy triple** (PuTTY 0.78's `ProxyJump`) and the **host
//! certificate authority** that Teleport's host certificates are signed by. Both are read and
//! both are carried as notes, and the note says which they are — a person who reads the note
//! can see that the connection goes through a jump host.
//!
//! The **host CAs** PuTTY trusts live in a **global** store
//! (`HKCU\Software\SimonTatham\PuTTY\HostCAs`), not in the session; the
//! Windows store reads them and names them in every session's note. The file
//! form has no such store, so a file-based session carries no host CA unless
//! the session itself names one (`HostKeyCAFile`).

use super::{ImportError, ImportSource, Imported, Skipped};
use crate::import::Candidate;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One PuTTY session: its name and its settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PuttySession {
    /// The session's name, as PuTTY spells it (decoded).
    pub name: String,
    /// The settings, by name.
    pub values: BTreeMap<String, String>,
}

/// Where PuTTY's sessions come from.
///
/// The trait exists so that the **parser** can be tested on a machine that has
/// no PuTTY — and, on Windows, so that the registry is read in one place.
pub trait PuttyStore {
    /// The sessions, in the store's own order.
    fn sessions(&self) -> Result<Vec<PuttySession>, ImportError>;

    /// The **host certificate authorities** the store trusts.
    ///
    /// Empty by default: the file form of a PuTTY session has no such store.
    fn host_cas(&self) -> Vec<String> {
        Vec::new()
    }
}

/// PuTTY's sessions as **files** — `~/.putty/sessions`, or any directory of
/// them.
#[derive(Debug, Clone)]
pub struct FileSessions {
    /// The directory the session files are in.
    pub dir: PathBuf,
}

impl FileSessions {
    /// The store over a directory.
    pub fn new(dir: PathBuf) -> Self {
        FileSessions { dir }
    }

    /// The store over the user's own `~/.putty/sessions`.
    pub fn default_dir() -> Option<Self> {
        dirs::home_dir().map(|home| FileSessions::new(home.join(".putty").join("sessions")))
    }
}

impl PuttyStore for FileSessions {
    fn sessions(&self) -> Result<Vec<PuttySession>, ImportError> {
        let entries = std::fs::read_dir(&self.dir).map_err(|e| ImportError::Io {
            path: self.dir.clone(),
            error: e.to_string(),
        })?;
        // The names are sorted, so that two runs over the same directory give
        // the same list in the same order — a list that changes order between
        // runs is a list nobody can test.
        let mut files: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| ImportError::Io {
                path: self.dir.clone(),
                error: e.to_string(),
            })?;
            let path = entry.path();
            if path.is_file() {
                files.push(path);
            }
        }
        files.sort();

        let mut sessions = Vec::with_capacity(files.len());
        for path in files {
            let Some(encoded) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let text = super::read_to_string(&path)?;
            let values = parse_values(&text, &path)?;
            sessions.push(PuttySession {
                name: percent_decode(encoded),
                values,
            });
        }
        Ok(sessions)
    }
}

/// PuTTY's sessions in the **Windows registry**. The sessions of a **`.reg`
/// file** — what `regedit` exports from
/// `HKCU\Software\SimonTatham\PuTTY\Sessions`, and what `emt export
/// --format putty` writes.
///
/// The file is read on **every** platform: a `.reg` is a text file, and a
/// session list exported on a Windows machine is read on the Linux one it
/// moves to. `regedit` writes UTF-16LE with a byte order mark; a UTF-8 file
/// (with or without a mark) is read as well.
///
/// Only the keys **directly** under `…\PuTTY\Sessions\` are sessions; a
/// value is a `"Name"="string"` (with `\\` and `\"` escaped) or a
/// `"Name"=dword:xxxxxxxx`, which is read as its decimal number — the same
/// text the file form and the registry reader give.
#[derive(Debug, Clone)]
pub struct RegFileSessions {
    /// The `.reg` file.
    pub path: PathBuf,
}

impl RegFileSessions {
    /// A reader of one `.reg` file.
    pub fn new(path: PathBuf) -> Self {
        RegFileSessions { path }
    }
}

/// The registry path, in a `.reg` section, that PuTTY's sessions are under.
const REG_SESSIONS_PREFIX: &str = r"HKEY_CURRENT_USER\Software\SimonTatham\PuTTY\Sessions\";

impl PuttyStore for RegFileSessions {
    fn sessions(&self) -> Result<Vec<PuttySession>, ImportError> {
        let bytes = std::fs::read(&self.path).map_err(|e| ImportError::Io {
            path: self.path.clone(),
            error: e.to_string(),
        })?;
        let text = decode_reg(&bytes);
        parse_reg(&text, &self.path)
    }
}

/// A `.reg` file's text: UTF-16LE when it starts with `FF FE`, UTF-8
/// otherwise.
fn decode_reg(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (units, _) = rest.as_chunks::<2>();
        let units: Vec<u16> = units
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let text = String::from_utf8_lossy(bytes).into_owned();
    text.trim_start_matches('\u{feff}').to_string()
}

/// The sessions of a `.reg` file's text.
pub fn parse_reg(text: &str, path: &Path) -> Result<Vec<PuttySession>, ImportError> {
    let mut sessions: Vec<PuttySession> = Vec::new();
    let mut current: Option<PuttySession> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with(';')
            || line.starts_with("Windows Registry Editor")
            || line == "REGEDIT4"
        {
            continue;
        }
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            if let Some(done) = current.take() {
                sessions.push(done);
            }
            current = section
                .strip_prefix(REG_SESSIONS_PREFIX)
                .filter(|name| !name.is_empty() && !name.contains('\\'))
                .map(|name| PuttySession {
                    name: percent_decode(name),
                    values: BTreeMap::new(),
                });
            continue;
        }
        let Some(session) = current.as_mut() else {
            continue;
        };
        let Some((key, value)) = parse_reg_value(line) else {
            return Err(ImportError::Malformed {
                path: path.to_path_buf(),
                line: (n + 1) as u32,
                message: format!("the line is not a `\"Name\"=value` line: `{line}`"),
            });
        };
        session.values.insert(key, value);
    }
    if let Some(done) = current.take() {
        sessions.push(done);
    }
    Ok(sessions)
}

/// One `"Name"=value` line: a quoted string or a `dword:`.
fn parse_reg_value(line: &str) -> Option<(String, String)> {
    let (name, rest) = reg_quoted(line)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    if let Some(hex) = rest.strip_prefix("dword:") {
        let n = u32::from_str_radix(hex.trim(), 16).ok()?;
        return Some((name, n.to_string()));
    }
    let (value, _) = reg_quoted(rest)?;
    Some((name, value))
}

/// A quoted `.reg` string at the start of `text`, unescaped, and what follows it.
fn reg_quoted(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let (_, next) = chars.next()?;
                out.push(next);
            }
            '"' => return Some((out, &body[i + 1..])),
            c => out.push(c),
        }
    }
    None
}

#[cfg(windows)]
#[derive(Debug, Clone, Default)]
pub struct RegistrySessions {
    /// The key the sessions are in.
    pub key: PathBuf,
}

#[cfg(windows)]
impl RegistrySessions {
    /// The store over PuTTY's own key.
    pub fn new() -> Self {
        RegistrySessions {
            key: PathBuf::from(r"Software\SimonTatham\PuTTY\Sessions"),
        }
    }

    /// The key the **host certificate authorities** are in.
    fn host_cas_key(&self) -> PathBuf {
        PathBuf::from(r"Software\SimonTatham\PuTTY\HostCAs")
    }
}

#[cfg(windows)]
impl PuttyStore for RegistrySessions {
    fn sessions(&self) -> Result<Vec<PuttySession>, ImportError> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let sessions = hkcu
            .open_subkey_with_flags(&self.key, KEY_READ)
            .map_err(|e| ImportError::Io {
                path: self.key.clone(),
                error: e.to_string(),
            })?;

        let mut out = Vec::new();
        for name in sessions.enum_keys().flatten() {
            let sub = match sessions.open_subkey_with_flags(&name, KEY_READ) {
                Ok(s) => s,
                // A key the reader cannot open is a key the reader skips; the
                // sessions beside it are still readable.
                Err(_) => continue,
            };
            let mut values = BTreeMap::new();
            for key in REGISTRY_KEYS {
                if let Some(value) = registry_value(&sub, key) {
                    values.insert((*key).to_string(), value);
                }
            }
            out.push(PuttySession {
                name: percent_decode(&name),
                values,
            });
        }
        Ok(out)
    }

    fn host_cas(&self) -> Vec<String> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
        use winreg::RegKey;

        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let Ok(cas) = hkcu.open_subkey_with_flags(self.host_cas_key(), KEY_READ) else {
            return Vec::new();
        };
        let mut names: Vec<String> = cas.enum_keys().flatten().collect();
        names.sort();
        names
    }
}

/// The keys the registry reader asks for.
///
/// A **list**, and not "every value of the key", for one reason: the registry
/// holds values this importer has no meaning for, and a reader that took all
/// of them would put a value the file form has no counterpart of into the
/// note.
#[cfg(windows)]
const REGISTRY_KEYS: &[&str] = &[
    "HostName",
    "PortNumber",
    "UserName",
    "PublicKeyFile",
    "Protocol",
    "ProxyHost",
    "ProxyPort",
    "ProxyMethod",
    "PortForwardings",
    "HostKeyCAFile",
];

/// One registry value, as text.
///
/// PuTTY stores the **port** and the **proxy method** as numbers and
/// everything else as text, so the reader asks for the text and falls back to
/// the number — `winreg` refuses a value of the wrong type rather than
/// guessing.
#[cfg(windows)]
fn registry_value(sub: &winreg::RegKey, name: &str) -> Option<String> {
    if let Ok(value) = sub.get_value::<String, _>(name) {
        return Some(value);
    }
    if let Ok(value) = sub.get_value::<u32, _>(name) {
        return Some(value.to_string());
    }
    None
}

/// The store the platform's own PuTTY uses.
///
/// A **path** names a directory of session files (the form PuTTY Portable and
/// the Linux builds use) or a `.reg` file (`regedit`'s export, and `emt
/// export --format putty`'s output). Without a path the platform's own store is read: the
/// registry on Windows, `~/.putty/sessions` elsewhere.
pub fn store_for(path: Option<&Path>) -> Result<Box<dyn PuttyStore>, ImportError> {
    match path {
        Some(path) => {
            if !path.exists() {
                return Err(ImportError::Io {
                    path: path.to_path_buf(),
                    error: "no such file or directory".to_string(),
                });
            }
            if path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("reg"))
            {
                return Ok(Box::new(RegFileSessions::new(path.to_path_buf())));
            }
            if !path.is_dir() {
                return Err(ImportError::UnknownFormat {
                    path: path.to_path_buf(),
                    message: "the PuTTY import reads a **directory** of session files or a \
                              `.reg` file; this is neither"
                        .to_string(),
                });
            }
            Ok(Box::new(FileSessions::new(path.to_path_buf())))
        }
        None => {
            #[cfg(windows)]
            {
                Ok(Box::new(RegistrySessions::new()))
            }
            #[cfg(not(windows))]
            {
                let store =
                    FileSessions::default_dir().ok_or_else(|| ImportError::UnknownFormat {
                        path: PathBuf::new(),
                        message:
                            "the home directory cannot be found, so `~/.putty/sessions` cannot \
                              be read — give the directory as an argument"
                                .to_string(),
                    })?;
                Ok(Box::new(store))
            }
        }
    }
}

/// Reads the sessions of a store into **candidates**.
///
/// The parser, and it is the same parser for the file form and for the
/// registry: the store hands over the sessions and their settings, and
/// everything after that is one piece of code.
pub fn putty_candidates(store: &dyn PuttyStore) -> Result<Imported, ImportError> {
    let host_cas = store.host_cas();
    let sessions = store.sessions()?;
    let mut imported = Imported::empty(ImportSource::Putty);

    for session in sessions {
        let values = &session.values;
        let protocol = values.get("Protocol").map(String::as_str).unwrap_or("ssh");
        if !protocol.eq_ignore_ascii_case("ssh") {
            imported.skipped.push(Skipped {
                name: session.name.clone(),
                reason: format!("not an SSH session (the protocol is `{protocol}`)"),
            });
            continue;
        }
        let Some(hostname) = values
            .get("HostName")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        else {
            imported.skipped.push(Skipped {
                name: session.name.clone(),
                reason: "the session names no host".to_string(),
            });
            continue;
        };
        let port = match values.get("PortNumber") {
            Some(p) => p
                .trim()
                .parse::<u16>()
                .map_err(|_| ImportError::Malformed {
                    path: PathBuf::new(),
                    line: 0,
                    message: format!("the port `{p}` is not a number"),
                })?,
            None => 22,
        };
        let user = values
            .get("UserName")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let mut notes: Vec<String> = Vec::new();
        if let Some(proxy) = values
            .get("ProxyHost")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            let proxy_port = values
                .get("ProxyPort")
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "22".to_string());
            let method = values
                .get("ProxyMethod")
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| "1".to_string());
            notes.push(format!(
                "proxy {proxy}:{proxy_port} (PuTTY method {method}{})",
                if method == "1" { ", ssh" } else { "" }
            ));
        }
        if let Some(ca) = values
            .get("HostKeyCAFile")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            notes.push(format!("host CA file {ca}"));
        }
        if !host_cas.is_empty() {
            notes.push(format!("host CA {}", host_cas.join(", ")));
        }
        if let Some(fwd) = values
            .get("PortForwardings")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            notes.push(format!("port forwardings {fwd}"));
        }

        // PuTTY has no folders, so `emt export --format putty` writes the
        // folder as a **prefix of the session's name** (`PROD/web-1`) — and the
        // importer reads that prefix back as the folder, so an exported file
        // comes back as it went out.
        let (alias, group) = match super::split_folder_prefix(&session.name) {
            Some((folder, leaf)) => (leaf, Some(folder)),
            None => (session.name.clone(), None),
        };

        imported.candidates.push(Candidate {
            alias,
            file: PathBuf::new(),
            line: 0,
            group,
            user,
            hostname: hostname.to_string(),
            port,
            imported: false,
            identity_file: values
                .get("PublicKeyFile")
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            note: super::join_notes(&notes),
        });
    }
    Ok(imported)
}

/// Reads a PuTTY session file's `key=value` lines.
fn parse_values(text: &str, path: &Path) -> Result<BTreeMap<String, String>, ImportError> {
    let mut values = BTreeMap::new();
    for (n, line) in text.lines().enumerate() {
        // A file that starts with a byte order mark is still a file: the mark
        // is not the first setting's name.
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ImportError::Malformed {
                path: path.to_path_buf(),
                line: (n + 1) as u32,
                message: format!("the line is not a `key=value` line: `{}`", line.trim()),
            });
        };
        values.insert(key.trim().to_string(), unescape(value));
    }
    Ok(values)
}

/// Undoes PuTTY's four escapes.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Decodes PuTTY's percent-encoded session name.
pub fn percent_decode(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 3 <= bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A store over a hand-written map — the trait is what makes the parser
    /// testable on a machine with no PuTTY.
    struct MapStore {
        sessions: Vec<PuttySession>,
        cas: Vec<String>,
    }

    impl MapStore {
        fn new(sessions: Vec<PuttySession>) -> Self {
            MapStore {
                sessions,
                cas: Vec::new(),
            }
        }
    }

    impl PuttyStore for MapStore {
        fn sessions(&self) -> Result<Vec<PuttySession>, ImportError> {
            Ok(self.sessions.clone())
        }

        fn host_cas(&self) -> Vec<String> {
            self.cas.clone()
        }
    }

    fn session(name: &str, pairs: &[(&str, &str)]) -> PuttySession {
        PuttySession {
            name: name.to_string(),
            values: pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<BTreeMap<String, String>>(),
        }
    }

    #[test]
    fn a_session_becomes_a_candidate() {
        let store = MapStore::new(vec![session(
            "web-1",
            &[
                ("HostName", "192.0.2.10"),
                ("PortNumber", "2222"),
                ("UserName", "root"),
                ("PublicKeyFile", "/home/you/.ssh/id_ed25519"),
            ],
        )]);
        let imported = putty_candidates(&store).unwrap();
        assert_eq!(imported.candidates.len(), 1);
        let c = &imported.candidates[0];
        assert_eq!(c.alias, "web-1");
        assert_eq!(c.hostname, "192.0.2.10");
        assert_eq!(c.port, 2222);
        assert_eq!(c.user, "root");
        assert_eq!(
            c.identity_file.as_deref(),
            Some("/home/you/.ssh/id_ed25519"),
            "the private key is the bookmark's own `IdentityFile`"
        );
    }

    #[test]
    fn the_default_port_is_twentytwo() {
        let store = MapStore::new(vec![session("web-1", &[("HostName", "192.0.2.10")])]);
        let imported = putty_candidates(&store).unwrap();
        assert_eq!(imported.candidates[0].port, 22);
    }

    #[test]
    fn a_session_that_is_not_ssh_is_skipped_with_the_reason() {
        let store = MapStore::new(vec![session(
            "db-1",
            &[("HostName", "192.0.2.11"), ("Protocol", "telnet")],
        )]);
        let imported = putty_candidates(&store).unwrap();
        assert!(imported.candidates.is_empty());
        assert_eq!(imported.skipped.len(), 1);
        assert_eq!(imported.skipped[0].name, "db-1");
        assert!(
            imported.skipped[0].reason.contains("telnet"),
            "{}",
            imported.skipped[0].reason
        );
    }

    #[test]
    fn the_proxy_and_the_host_ca_are_notes_and_not_fields() {
        let store = MapStore::new(vec![session(
            "web-1",
            &[
                ("HostName", "192.0.2.10"),
                ("ProxyHost", "192.0.2.1"),
                ("ProxyPort", "3022"),
                ("ProxyMethod", "1"),
            ],
        )]);
        let imported = putty_candidates(&store).unwrap();
        let note = &imported.candidates[0].note;
        assert!(note.contains("proxy 192.0.2.1:3022"), "{note}");
        assert!(note.contains("ssh"), "the method is named: {note}");
        assert!(
            imported.candidates[0].identity_file.is_none(),
            "there is no proxy field to put a proxy in"
        );
    }

    #[test]
    fn the_host_cas_of_the_store_are_named_in_the_note() {
        let mut store = MapStore::new(vec![session("web-1", &[("HostName", "192.0.2.10")])]);
        store.cas = vec!["teleport-ca".to_string()];
        let imported = putty_candidates(&store).unwrap();
        assert!(
            imported.candidates[0].note.contains("host CA teleport-ca"),
            "{}",
            imported.candidates[0].note
        );
    }

    #[test]
    fn a_line_that_is_not_a_setting_names_the_file_and_the_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("web%201");
        std::fs::write(&path, "HostName=192.0.2.10\nthis is not a setting\n").unwrap();
        let store = FileSessions::new(dir.path().to_path_buf());
        let e = store.sessions().unwrap_err();
        let text = e.to_string();
        assert!(text.contains("web%201:2"), "{text}");
        assert!(text.contains("key=value"), "{text}");
    }

    #[test]
    fn the_escapes_are_undone() {
        let values = parse_values("A=a\\nb\\tc\\\\d\n", Path::new("/tmp/x")).unwrap();
        assert_eq!(values.get("A").unwrap(), "a\nb\tc\\d");
    }

    #[test]
    fn the_session_name_is_decoded() {
        assert_eq!(percent_decode("web%201"), "web 1");
        assert_eq!(percent_decode("a%2Fb"), "a/b");
        assert_eq!(percent_decode("plain"), "plain");
    }

    #[test]
    fn the_file_store_reads_every_session_of_the_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("web-1"), "HostName=192.0.2.10\n").unwrap();
        std::fs::write(dir.path().join("db-1"), "HostName=192.0.2.11\n").unwrap();
        let store = FileSessions::new(dir.path().to_path_buf());
        let sessions = store.sessions().unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].name, "db-1", "the names are sorted");
    }

    #[test]
    fn a_path_that_is_not_a_directory_is_refused_with_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("web-1");
        std::fs::write(&file, "HostName=192.0.2.10\n").unwrap();
        // `Box<dyn PuttyStore>` is not `Debug`, so the error is taken out by
        // hand rather than through `unwrap_err`.
        let e = match store_for(Some(&file)) {
            Ok(_) => panic!("a file is not a directory of sessions"),
            Err(e) => e,
        };
        assert!(e.to_string().contains("directory"), "{e}");

        let missing = dir.path().join("nowhere");
        let e = match store_for(Some(&missing)) {
            Ok(_) => panic!("a path that is not there is not a directory"),
            Err(e) => e,
        };
        assert!(e.to_string().contains("nowhere"), "{e}");
    }
}
