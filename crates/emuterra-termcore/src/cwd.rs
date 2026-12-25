//! The working directory of `OSC 7` — the path a program says it is in.
//!
//! ## What the sequence is
//!
//! `OSC 7 ; file://host/path ST` — the **host** and the **path** of the
//! directory the program is in. A shell sends it after every prompt, and a
//! terminal that shows it puts the directory on the status bar.
//!
//! ## Why it is parsed and not trusted
//!
//! The sequence comes from the **remote end**: anything a program prints can
//! be an `OSC 7`, and a hostile one is a `cat` away. So the payload is
//! **parsed**, never taken as a string:
//!
//! * only a `file://` URL is read at all;
//! * the path is **percent-decoded**, and a decode that is not valid UTF-8 is
//!   refused;
//! * a **control character** anywhere in it is refused — a path with an escape
//!   in it is a path for a terminal, not for a person;
//! * a path over [`MAX_CWD_PATH_BYTES`] is refused, so that one sequence
//!   cannot put a megabyte on the status bar.
//!
//! ## The Windows forms
//!
//! A Windows path reaches the terminal in the **URL form** of RFC 8089: a
//! drive is written `file:///C:/Users/user`, and the slash that starts the
//! URL's path is **not** part of the drive name. Read as a URL path, that
//! slash would stay and the path would be `/C:/Users/user` — a directory
//! that does not exist. So the leading slash of a drive path is dropped
//! when the path is parsed, and the path is kept in the **forward-slash**
//! form a URL writes.
//!
//! A **UNC name** (`\\server\share\dir`) reaches the terminal as
//! `//server/share/dir`, and it is read as one: a server and a share.
//!
//! The path a person reads is a different form again — Windows writes it
//! with the native separator (`C:\Users\user`, `\\server\share`) — and that
//! is [`display_path`]'s rule.
//!
//! ## The host, and what "local to this session" means
//!
//! A `file://host/path` names **a machine**. A path on another machine is not
//! a path this session may open, so the host is kept and compared: a cwd is
//! **local to the session** when its host is empty, or when it is the session's
//! own host ([`Cwd::is_local_to`]). The comparison is done by the caller,
//! because only the caller knows the name of the machine the session is on.

/// The largest working-directory path that is read, in bytes.
///
/// A constant and not a setting: it is a **limit on what is taken from
/// another program** and not a preference — the same reason
/// `emuterra_ui::urls::MAX_URL_LEN` is one. The number is 4096 bytes, which
/// is longer than any path a person reads on a status bar and short enough
/// that one sequence cannot fill the screen.
pub const MAX_CWD_PATH_BYTES: usize = 4096;

/// The working directory a program reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cwd {
    /// The machine the path is on — empty when the program named none.
    pub host: String,
    /// The path, percent-decoded.
    pub path: String,
}

impl Cwd {
    /// Is this directory **on this session's own machine**?
    ///
    /// True when the program named no host at all (the common case: a shell
    /// that sends `file:///home/user`) or when the host it named is the
    /// session's own host.
    ///
    /// ## Why the session's host may be `None`
    ///
    /// Because the window does not always know it: a local shell has no host,
    /// and a session opened under a name that is not a host name has none
    /// either. `None` is **not** "everything is local" — it is "nothing can
    /// be shown to be local", and a directory that names a host is therefore
    /// **not** local. That is the safe direction: a path on somebody else's
    /// machine is not opened and not shown.
    pub fn is_local_to(&self, session_host: Option<&str>) -> bool {
        if self.host.is_empty() {
            return true;
        }
        match session_host {
            Some(host) => self.host.eq_ignore_ascii_case(host),
            None => false,
        }
    }

    /// The directory as a person reads it — see [`display_path`].
    pub fn display_path(&self) -> String {
        display_path(&self.path)
    }
}

/// The path in the form a person reads it on the machine it names.
///
/// ## Why the shape of the path decides
///
/// A path that names a **drive** (`C:/Users/user`) or a **UNC name**
/// (`//server/share/dir`) is a Windows path, and Windows writes it with the
/// native separator: `C:\Users\user`, `\\server\share\dir`. Every other
/// path is a POSIX path and is left exactly as it was — a backslash is a
/// legal character in a POSIX file name, and turning it into a separator
/// would name a different file.
pub fn display_path(path: &str) -> String {
    if is_drive_path(path) {
        return path.replace('/', "\\");
    }
    if let Some(rest) = unc_name(path) {
        return format!("\\\\{}", rest.replace('/', "\\"));
    }
    path.to_string()
}

/// The path in the **canonical** form the window uses: a forward-slash
/// path, as a URL writes it.
///
/// The RFC 8089 Windows form is unwrapped here: `/C:/Users/user` is
/// `C:/Users/user`, and `C:\Users\user` — the form `cmd.exe` sends, because
/// its `%CD%` is written with backslashes — is `C:/Users/user` as well.
fn canonical_path(path: &str) -> String {
    let mut path = path;
    // The slash that starts the URL's path is not part of the drive name.
    if path.starts_with('/') && is_drive_path(&path[1..]) {
        path = &path[1..];
    }
    // `cmd.exe` sends a UNC name as `/\\server\share` — the URL's slash in
    // front of the name.
    if path.starts_with("/\\") {
        path = &path[1..];
    }
    if is_drive_path(path) || path.starts_with("\\\\") || path.starts_with("//") {
        return path.replace('\\', "/");
    }
    path.to_string()
}

/// Is this path a **drive** path — a letter, a colon and the rest of a
/// Windows path (`C:`, `C:/Users/user`)?
fn is_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// The **UNC name** of a path — the server and the share — when the path is
/// one.
///
/// A UNC name needs **both** a server and a share: `//server/share` is one
/// and `//server` is not, so a POSIX path that happens to begin with two
/// slashes is left as it is.
fn unc_name(path: &str) -> Option<&str> {
    let rest = path
        .strip_prefix("//")
        .or_else(|| path.strip_prefix("/\\"))
        .or_else(|| path.strip_prefix("\\\\"))?;
    let mut parts = rest.split(['/', '\\']);
    let server = parts.next()?;
    if server.is_empty() {
        return None;
    }
    let share = parts.next()?;
    if share.is_empty() {
        return None;
    }
    Some(rest)
}

/// Reads an `OSC 7` payload.
///
/// `payload` is everything after the `7;` — for a shell that is
/// `file://host/path`. `None` when the payload is not a path this terminal is
/// willing to show.
pub fn parse_osc7(payload: &str) -> Option<Cwd> {
    let rest = strip_prefix_ignore_case(payload, "file://")?;
    // The authority ends at the first `/`, `?` or `#`.
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, path) = rest.split_at(end);
    // `user@host` — the user is not part of the host.
    let host = match authority.rsplit_once('@') {
        Some((_user, host)) => host,
        None => authority,
    };
    if host.contains(|c: char| c.is_control()) {
        return None;
    }
    let decoded = percent_decode(path.as_bytes());
    if decoded.len() > MAX_CWD_PATH_BYTES {
        return None;
    }
    if decoded.iter().any(|b| b.is_ascii_control()) {
        return None;
    }
    let path = String::from_utf8(decoded).ok()?;
    Some(Cwd {
        host: host.to_string(),
        path: canonical_path(&path),
    })
}

/// The prefix, if the text starts with it — the case does not matter.
fn strip_prefix_ignore_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() < prefix.len() {
        return None;
    }
    let (head, tail) = text.split_at(prefix.len());
    if head.eq_ignore_ascii_case(prefix) {
        Some(tail)
    } else {
        None
    }
}

/// Decodes the `%XX` escapes of a path.
///
/// An escape that is not two hex digits is **kept as it is**: a path with a
/// stray `%` is a path with a `%` in it, and refusing it would refuse a
/// perfectly ordinary directory name.
fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi * 16 + lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

/// The value of a hex digit, if it is one.
fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_parsed() {
        let cwd = parse_osc7("file://example.com/var/log").expect("the path is read");
        assert_eq!(cwd.host, "example.com");
        assert_eq!(cwd.path, "/var/log");
    }

    #[test]
    fn an_empty_host_is_a_local_path() {
        let cwd = parse_osc7("file:///home/user").expect("the path is read");
        assert_eq!(cwd.host, "");
        assert_eq!(cwd.path, "/home/user");
    }

    #[test]
    fn the_path_is_percent_decoded() {
        let cwd = parse_osc7("file://example.com/var/my%20logs").expect("the path is read");
        assert_eq!(cwd.path, "/var/my logs");
    }

    #[test]
    fn a_control_character_is_refused() {
        assert!(parse_osc7("file://example.com/var/\u{1b}log").is_none());
        assert!(parse_osc7("file://exam\u{7}ple.com/var").is_none());
    }

    #[test]
    fn a_path_over_the_bound_is_refused() {
        let long = "a".repeat(MAX_CWD_PATH_BYTES + 1);
        assert!(parse_osc7(&format!("file://example.com/{long}")).is_none());
        // The path **includes** the leading `/`, so this one is exactly at the
        // bound and is read.
        let at = "a".repeat(MAX_CWD_PATH_BYTES - 1);
        assert!(parse_osc7(&format!("file://example.com/{at}")).is_some());
    }

    #[test]
    fn something_that_is_not_a_file_url_is_refused() {
        assert!(parse_osc7("https://example.com/var").is_none());
        assert!(parse_osc7("").is_none());
        assert!(parse_osc7("/var/log").is_none());
    }

    #[test]
    fn a_host_is_local_only_when_it_is_this_session_s_host() {
        let cwd = parse_osc7("file://example.com/var").expect("the path is read");
        assert!(cwd.is_local_to(Some("example.com")));
        assert!(!cwd.is_local_to(Some("other.example")));
        assert!(!cwd.is_local_to(None), "an unknown host is not local");
        let empty = parse_osc7("file:///var").expect("the path is read");
        assert!(empty.is_local_to(None), "no host at all is local");
    }

    /// The Windows form of RFC 8089: the slash that starts the URL's path
    /// is **not** part of the drive name.
    #[test]
    fn a_windows_drive_path_does_not_keep_the_url_slash() {
        let cwd = parse_osc7("file:///C:/Users/user").expect("the path is read");
        assert_eq!(
            cwd.path, "C:/Users/user",
            "the drive name is `C:`, not `/C:`"
        );
        assert_eq!(
            cwd.display_path(),
            "C:\\Users\\user",
            "a person reads the path with the native separator"
        );
    }

    /// `cmd.exe` sends the path of the current directory with **backslashes**
    /// (`%CD%`), because that is how Windows writes it.
    #[test]
    fn a_windows_drive_path_with_backslashes_is_read() {
        let cwd = parse_osc7("file:///C:\\Users\\user").expect("the path is read");
        assert_eq!(cwd.path, "C:/Users/user");
        assert_eq!(cwd.display_path(), "C:\\Users\\user");
    }

    /// A UNC name — a server and a share — is read as one.
    #[test]
    fn a_unc_name_is_read() {
        let cwd = parse_osc7("file:////server/share/dir").expect("the path is read");
        assert_eq!(cwd.path, "//server/share/dir");
        assert_eq!(cwd.display_path(), "\\\\server\\share\\dir");
        let cmd = parse_osc7("file:///\\\\server\\share\\dir").expect("the path is read");
        assert_eq!(cmd.path, "//server/share/dir");
        assert_eq!(cmd.display_path(), "\\\\server\\share\\dir");
    }

    /// A POSIX path is left exactly as it was: a backslash is a legal
    /// character in a POSIX file name.
    #[test]
    fn a_posix_path_is_not_touched() {
        let cwd = parse_osc7("file:///home/user").expect("the path is read");
        assert_eq!(cwd.path, "/home/user");
        assert_eq!(cwd.display_path(), "/home/user");
        let odd = parse_osc7("file:///home/a%5Cb").expect("the path is read");
        assert_eq!(odd.path, "/home/a\\b");
        assert_eq!(odd.display_path(), "/home/a\\b");
    }
}
