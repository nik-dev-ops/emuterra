//! The command lines of **SFTP through `sudo`**.
//!
//! The browser's second SFTP channel runs the server's `sftp-server` program
//! under `sudo` on an `exec` channel, and speaks SFTP on its stdio. Everything
//! here is **sans-IO**: the strings that are sent and the reading of what
//! came back. The channel itself is opened by `emuterra-core`.
//!
//! ## What is sent, and what never is
//!
//! * the probe, the check and the server command are **fixed words plus a
//!   path** that passed [`valid_server_path`]; the shell never sees anything
//!   else the person typed;
//! * the password is **not** part of any command line: it travels as the first
//!   line of the channel's stdin (`sudo -S -p ''`), so it is in no process
//!   list, no `exec` log and no status line.

/// The server paths tried when `sftp.sudo_server_paths` is empty.
pub const DEFAULT_SERVER_PATHS: [&str; 4] = [
    "/usr/lib/openssh/sftp-server",
    "/usr/libexec/openssh/sftp-server",
    "/usr/lib/ssh/sftp-server",
    "/usr/libexec/sftp-server",
];

/// The start of the probe command: the fixture and the client agree on it.
pub const PROBE_PREFIX: &str = "for p in ";

/// The check command: does `sudo` run without a password?
pub const CHECK_COMMAND: &str = "sudo -n true";

/// The start of the server command that takes **no** password.
pub const NO_PASSWORD_PREFIX: &str = "sudo -n -- ";

/// The start of the server command that reads the password from stdin. The
/// prompt is empty, so nothing the person typed is ever echoed into a stream
/// the SFTP client reads.
pub const PASSWORD_PREFIX: &str = "sudo -S -p '' -- ";

/// Whether `path` may be put in a command line: absolute, printable, and made
/// of characters that need no shell quoting.
pub fn valid_server_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 256
        && !path.contains("..")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+'))
}

/// The paths to probe: the setting's, minus any that may not be put in a
/// command line, or the defaults when none is left.
pub fn probe_paths(configured: &[String]) -> Vec<String> {
    let good: Vec<String> = configured
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| valid_server_path(p))
        .collect();
    if good.is_empty() {
        DEFAULT_SERVER_PATHS.iter().map(|p| p.to_string()).collect()
    } else {
        good
    }
}

/// The command that prints the first of `paths` that is an executable file,
/// and exits with `1` when none is.
pub fn probe_command(paths: &[String]) -> String {
    format!(
        "{PROBE_PREFIX}{}; do [ -x \"$p\" ] && echo \"$p\" && exit 0; done; exit 1",
        paths.join(" ")
    )
}

/// The command that runs the SFTP server under `sudo`.
///
/// `with_password` selects `sudo -S -p ''` (the password is the first line of
/// stdin); without it `sudo -n` refuses to ask anything. The path is checked
/// again here: a caller that skipped [`valid_server_path`] gets `None`.
pub fn server_command(path: &str, with_password: bool) -> Option<String> {
    if !valid_server_path(path) {
        return None;
    }
    let prefix = if with_password {
        PASSWORD_PREFIX
    } else {
        NO_PASSWORD_PREFIX
    };
    Some(format!("{prefix}{path}"))
}

/// What the check command said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SudoCheck {
    /// `sudo` runs commands without a password.
    NoPasswordNeeded,
    /// `sudo` wants a password: the person is asked.
    NeedsPassword,
    /// `sudo` exists and refuses this account, or is not there: the reason is
    /// the server's own sentence (one line, control characters removed).
    Refused(String),
}

/// Reads the answer of [`CHECK_COMMAND`]: its exit status and stderr.
pub fn classify_check(status: Option<u32>, stderr: &str) -> SudoCheck {
    if status == Some(0) {
        return SudoCheck::NoPasswordNeeded;
    }
    let lower = stderr.to_ascii_lowercase();
    if lower.contains("a password is required") || lower.contains("password is required") {
        return SudoCheck::NeedsPassword;
    }
    SudoCheck::Refused(one_line(stderr, status))
}

/// A server's sentence made safe to show: the first non-empty line, control
/// characters removed, at most 160 characters.
pub fn one_line(text: &str, status: Option<u32>) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let clean: String = line.chars().filter(|c| !c.is_control()).take(160).collect();
    if clean.is_empty() {
        match status {
            Some(127) => "sudo is not installed on the server".to_string(),
            Some(code) => format!("sudo exited with status {code}"),
            None => "sudo did not answer".to_string(),
        }
    } else {
        clean
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_command_is_fixed_words_and_a_path() {
        assert_eq!(
            server_command("/usr/lib/openssh/sftp-server", false).as_deref(),
            Some("sudo -n -- /usr/lib/openssh/sftp-server")
        );
        assert_eq!(
            server_command("/usr/lib/openssh/sftp-server", true).as_deref(),
            Some("sudo -S -p '' -- /usr/lib/openssh/sftp-server")
        );
    }

    #[test]
    fn a_path_with_shell_syntax_is_refused() {
        for bad in [
            "sftp-server",
            "/x; rm -rf /",
            "/x$(id)",
            "/x`id`",
            "/a b",
            "/../etc/x",
            "/x\n/y",
            "/x'",
        ] {
            assert!(!valid_server_path(bad), "{bad:?}");
            assert!(server_command(bad, false).is_none());
        }
    }

    #[test]
    fn the_probe_lists_only_valid_paths_and_falls_back_to_the_defaults() {
        let paths = probe_paths(&["/x; id".to_string(), "/opt/sftp-server".to_string()]);
        assert_eq!(paths, vec!["/opt/sftp-server".to_string()]);
        assert_eq!(probe_paths(&[]).len(), DEFAULT_SERVER_PATHS.len());
        let command = probe_command(&paths);
        assert!(command.starts_with(PROBE_PREFIX) && command.contains("/opt/sftp-server"));
    }

    #[test]
    fn the_check_tells_the_three_answers_apart() {
        assert_eq!(classify_check(Some(0), ""), SudoCheck::NoPasswordNeeded);
        assert_eq!(
            classify_check(Some(1), "sudo: a password is required\n"),
            SudoCheck::NeedsPassword
        );
        match classify_check(Some(1), "sudo: deploy is not in the sudoers file.\n") {
            SudoCheck::Refused(reason) => assert!(reason.contains("sudoers"), "{reason}"),
            other => panic!("{other:?}"),
        }
        match classify_check(Some(127), "") {
            SudoCheck::Refused(reason) => assert!(reason.contains("not installed")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_servers_sentence_is_one_clean_line() {
        let line = one_line("\u{1b}[31mbad\u{7}\nsecond", Some(1));
        assert_eq!(line, "[31mbad");
    }
}
