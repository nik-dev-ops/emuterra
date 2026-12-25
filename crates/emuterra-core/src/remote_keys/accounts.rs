//! Who we are on the server, which accounts it has, and where each account's
//! keys live.
//!
//! Every command here is a **fixed string**. A variable (an account name, a
//! path) either travels on standard input and is read by the script with
//! `read -r`, or is validated and passed through [`sh_quote`]. Output from the
//! server is parsed with limits and treated as data.

use crate::remote_keys::remote::{run, run_status, RemoteShell};
use crate::remote_keys::{RemoteKeysError, Step};

/// Whether `name` is an account name this program will edit:
/// `^[a-z_][a-z0-9_.-]*\$?$`, at most 64 bytes.
pub fn valid_account_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let body = bytes.strip_suffix(b"$").unwrap_or(bytes);
    match body.split_first() {
        Some((first, rest)) => {
            (first.is_ascii_lowercase() || *first == b'_')
                && rest.iter().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
                })
        }
        None => false,
    }
}

/// Whether `path` can travel on a line of standard input and inside quotes: an
/// absolute path of printable characters, no control characters, no NUL.
pub fn safe_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 4096
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|part| part == "..")
}

/// `text` as one POSIX shell word: single quotes, with `'` written as `'\''`.
///
/// Only for validated text; control characters are refused by the callers
/// before they get here.
pub fn sh_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Who this connection is on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The user id.
    pub uid: u32,
    /// The user name.
    pub name: String,
    /// The home directory (`$HOME`).
    pub home: String,
}

impl Identity {
    /// Whether this is root.
    pub fn is_root(&self) -> bool {
        self.uid == 0
    }
}

/// An account of the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The login name.
    pub name: String,
    /// The user id.
    pub uid: u32,
    /// The primary group id.
    pub gid: u32,
    /// The home directory.
    pub home: String,
    /// The login shell.
    pub shell: String,
    /// Whether this program may edit the account's files: a valid name and a
    /// safe home. Other accounts are listed and read-only.
    pub editable: bool,
}

impl Account {
    /// The account the connection itself is logged in as.
    pub fn from_identity(identity: &Identity, gid: u32) -> Self {
        Self {
            name: identity.name.clone(),
            uid: identity.uid,
            gid,
            home: identity.home.clone(),
            shell: String::new(),
            editable: valid_account_name(&identity.name) && safe_path(&identity.home),
        }
    }
}

/// The accounts of a server, as far as the limit allows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountList {
    /// The accounts shown, by user id then name.
    pub accounts: Vec<Account>,
    /// How many more there are ("N more not shown").
    pub hidden: usize,
}

/// `who_am_i`: `id -u`, `id -un` and `$HOME`.
pub fn who_am_i(shell: &mut dyn RemoteShell) -> Result<Identity, RemoteKeysError> {
    let out = run(
        shell,
        Step::Read,
        r#"printf '%s\n%s\n%s\n' "$(id -u)" "$(id -un)" "$HOME""#,
        b"",
    )?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let uid = lines.next().and_then(|l| l.trim().parse::<u32>().ok());
    let name = lines.next().map(|l| l.trim().to_string());
    let home = lines.next().map(|l| l.trim().to_string());
    match (uid, name, home) {
        (Some(uid), Some(name), Some(home)) if !name.is_empty() => Ok(Identity { uid, name, home }),
        _ => Err(RemoteKeysError::server(
            Step::Read,
            "the server did not say who this connection is",
        )),
    }
}

/// The account line of `/etc/passwd`'s format.
fn parse_passwd_line(line: &str) -> Option<Account> {
    let fields: Vec<&str> = line.split(':').collect();
    if fields.len() != 7 {
        return None;
    }
    let uid = fields[2].parse::<u32>().ok()?;
    let gid = fields[3].parse::<u32>().ok()?;
    let name = fields[0].to_string();
    let home = fields[5].to_string();
    Some(Account {
        editable: valid_account_name(&name) && safe_path(&home),
        name,
        uid,
        gid,
        home,
        shell: fields[6].to_string(),
    })
}

/// Whether a shell is one an account can log in with.
fn is_login_shell(shell: &str) -> bool {
    let base = shell.rsplit('/').next().unwrap_or_default();
    !shell.is_empty() && !matches!(base, "nologin" | "false" | "sync" | "halt" | "shutdown")
}

/// One named account, looked up directly (never created and never limited by
/// the list's maximum). An account without a login shell is still an account.
///
pub fn lookup_account(
    shell: &mut dyn RemoteShell,
    name: &str,
) -> Result<Option<Account>, RemoteKeysError> {
    if !valid_account_name(name) {
        return Err(RemoteKeysError::refused(
            Step::Check,
            crate::remote_keys::Refusal::AccountName,
        ));
    }
    let out = run(
        shell,
        Step::Read,
        r#"IFS= read -r n || exit 64
line=$(getent passwd "$n" 2>/dev/null || true)
if [ -z "$line" ]; then
  line=$(awk -F: -v n="$n" '$1 == n { print; exit }' /etc/passwd 2>/dev/null || true)
fi
printf '%s\n' "$line"
"#,
        format!("{name}\n").as_bytes(),
    )?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .next()
        .and_then(parse_passwd_line)
        .filter(|a| a.name == name))
}

/// The accounts of the server: those with a login shell, plus those that
/// already have an authorized-keys file. At most `max` are returned.
pub fn list_accounts(
    shell: &mut dyn RemoteShell,
    max: usize,
) -> Result<AccountList, RemoteKeysError> {
    let out = run(
        shell,
        Step::Read,
        "getent passwd 2>/dev/null || cat /etc/passwd",
        b"",
    )?;
    let text = String::from_utf8_lossy(&out.stdout);
    let all: Vec<Account> = text.lines().filter_map(parse_passwd_line).collect();

    // Accounts without a login shell are kept only when they already have a
    // file. The paths go to the server on standard input, one per line.
    let (login, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|a| is_login_shell(&a.shell));
    let probe: Vec<&Account> = rest.iter().filter(|a| a.editable).collect();
    let mut with_file: Vec<String> = Vec::new();
    if !probe.is_empty() {
        let stdin: String = probe
            .iter()
            .map(|a| format!("{}/.ssh/authorized_keys\n", a.home))
            .collect();
        let found = run(
            shell,
            Step::Read,
            r#"while IFS= read -r p; do if [ -f "$p" ]; then printf '%s\n' "$p"; fi; done"#,
            stdin.as_bytes(),
        )?;
        with_file = String::from_utf8_lossy(&found.stdout)
            .lines()
            .map(str::to_string)
            .collect();
    }
    let mut accounts = login;
    accounts.extend(
        rest.into_iter()
            .filter(|a| with_file.contains(&format!("{}/.ssh/authorized_keys", a.home))),
    );
    accounts.sort_by(|a, b| (a.uid, &a.name).cmp(&(b.uid, &b.name)));
    let hidden = accounts.len().saturating_sub(max);
    accounts.truncate(max);
    Ok(AccountList { accounts, hidden })
}

/// How many keys each of `accounts` accepts in sshd's default files, read in
/// **one** command (the paths travel on standard input, one per line).
///
/// A count is an aid for choosing an account, not a fact the dialog edits on:
/// `None` when the server would not say (an unreadable file, a failed command,
/// an account whose home is not safe). Symbolic links are not followed.
pub fn count_keys(shell: &mut dyn RemoteShell, accounts: &[Account]) -> Vec<Option<usize>> {
    let paths: Vec<Vec<String>> = accounts
        .iter()
        .map(|a| {
            if !a.editable {
                return Vec::new();
            }
            default_locations(a)
                .files
                .into_iter()
                .map(|f| f.path)
                .collect()
        })
        .collect();
    let stdin: String = paths
        .iter()
        .flatten()
        .map(|p| {
            format!(
                "{p}
"
            )
        })
        .collect();
    if stdin.is_empty() {
        return vec![None; accounts.len()];
    }
    let script = r#"while IFS= read -r p; do
if [ -L "$p" ]; then echo x
elif [ -f "$p" ]; then n=$(grep -c -v -E '^[[:space:]]*(#|$)' "$p" 2>/dev/null); printf '%s
' "${n:-x}"
else echo 0; fi
done"#;
    let Ok(out) = run(shell, Step::Read, script, stdin.as_bytes()) else {
        return vec![None; accounts.len()];
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    paths
        .iter()
        .map(|files| {
            if files.is_empty() {
                return None;
            }
            let mut total = Some(0usize);
            for _ in files {
                let n = lines.next().and_then(|l| l.trim().parse::<usize>().ok());
                total = total.zip(n).map(|(a, b)| a + b);
            }
            total
        })
        .collect()
}

/// One file that holds an account's keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyFileSpec {
    /// The absolute path, tokens expanded.
    pub path: String,
    /// Whether it is under the account's home.
    pub inside_home: bool,
}

/// Where an account's keys come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyLocations {
    /// The files, in the order `sshd` reads them.
    pub files: Vec<KeyFileSpec>,
    /// An `AuthorizedKeysCommand`, if the server has one: its keys are
    /// read-only and not shown.
    pub command: Option<String>,
    /// Whether the answer came from `sshd -T` (else the defaults).
    pub from_sshd: bool,
}

/// `AuthorizedKeysFile` entries, tokens expanded: `%h` the home, `%u` the user,
/// `%%` a percent. Any other token makes the entry unusable and it is dropped.
pub fn expand_path(pattern: &str, account: &Account) -> Option<KeyFileSpec> {
    let mut out = String::new();
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'h' => out.push_str(&account.home),
            'u' => out.push_str(&account.name),
            '%' => out.push('%'),
            _ => return None,
        }
    }
    if !out.starts_with('/') {
        out = format!("{}/{}", account.home.trim_end_matches('/'), out);
    }
    if !safe_path(&out) {
        return None;
    }
    let home = account.home.trim_end_matches('/');
    let inside_home = out.starts_with(&format!("{home}/"));
    Some(KeyFileSpec {
        path: out,
        inside_home,
    })
}

/// The built-in answer: `sshd`'s own defaults.
fn default_locations(account: &Account) -> KeyLocations {
    KeyLocations {
        files: [".ssh/authorized_keys", ".ssh/authorized_keys2"]
            .iter()
            .filter_map(|p| expand_path(p, account))
            .collect(),
        command: None,
        from_sshd: false,
    }
}

/// Where `account`'s keys are: `sshd -T` when it can be read, else the
/// defaults. The account must be editable (valid name).
pub fn key_locations(
    shell: &mut dyn RemoteShell,
    account: &Account,
) -> Result<KeyLocations, RemoteKeysError> {
    if !valid_account_name(&account.name) {
        return Ok(default_locations(account));
    }
    let command = format!(
        "PATH=\"$PATH:/usr/sbin:/sbin:/usr/local/sbin\" sshd -T -C {} 2>/dev/null",
        sh_quote(&format!(
            "user={},host=localhost,addr=127.0.0.1",
            account.name
        ))
    );
    let out = run_status(shell, Step::Read, &command, b"")?;
    if out.status != 0 {
        return Ok(default_locations(account));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut files = None;
    let mut key_command = None;
    for line in text.lines().take(10_000) {
        let (keyword, value) = line.split_once(' ').unwrap_or((line, ""));
        match keyword {
            "authorizedkeysfile" => {
                files = Some(
                    value
                        .split_whitespace()
                        .filter_map(|p| expand_path(p, account))
                        .collect::<Vec<_>>(),
                );
            }
            "authorizedkeyscommand" if value.trim() != "none" && !value.trim().is_empty() => {
                key_command = Some(value.trim().to_string());
            }
            _ => {}
        }
    }
    match files {
        Some(files) => Ok(KeyLocations {
            files,
            command: key_command,
            from_sshd: true,
        }),
        None => Ok(default_locations(account)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account() -> Account {
        Account {
            name: "deploy".into(),
            uid: 1001,
            gid: 1001,
            home: "/home/deploy".into(),
            shell: "/bin/bash".into(),
            editable: true,
        }
    }

    #[test]
    fn account_names_follow_the_strict_rule() {
        for ok in ["root", "deploy", "_apt", "svc.web-1", "host$"] {
            assert!(valid_account_name(ok), "{ok}");
        }
        for bad in [
            "",
            "Root",
            "1abc",
            "a b",
            "a;b",
            "a'b",
            "a\nb",
            "-x",
            "$",
            &"a".repeat(65),
        ] {
            assert!(!valid_account_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn quoting_survives_a_single_quote() {
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");
        assert_eq!(sh_quote("plain"), "'plain'");
    }

    #[test]
    fn paths_must_be_absolute_printable_and_without_dotdot() {
        assert!(safe_path("/home/a/.ssh/authorized_keys"));
        for bad in ["rel/path", "/a/../b", "/a\nb", "/a\0b", "/a\x1bb"] {
            assert!(!safe_path(bad), "{bad:?}");
        }
    }

    #[test]
    fn tokens_expand_and_relative_paths_live_in_the_home() {
        let a = account();
        assert_eq!(
            expand_path(".ssh/authorized_keys", &a),
            Some(KeyFileSpec {
                path: "/home/deploy/.ssh/authorized_keys".into(),
                inside_home: true
            })
        );
        assert_eq!(
            expand_path("/etc/ssh/authorized_keys/%u", &a),
            Some(KeyFileSpec {
                path: "/etc/ssh/authorized_keys/deploy".into(),
                inside_home: false
            })
        );
        assert_eq!(expand_path("%h/k%%", &a).unwrap().path, "/home/deploy/k%");
        assert_eq!(expand_path("%U/keys", &a), None);
        assert_eq!(expand_path("../../etc/passwd", &a), None);
    }

    #[test]
    fn one_named_account_is_looked_up_directly_and_an_invalid_name_never_runs() {
        struct Recording {
            reply: String,
            calls: Vec<(String, Vec<u8>)>,
        }
        impl RemoteShell for Recording {
            fn exec(
                &mut self,
                command: &str,
                stdin: &[u8],
            ) -> std::io::Result<emuterra_sshcore::sync_session::ExecBytes> {
                self.calls.push((command.to_string(), stdin.to_vec()));
                Ok(emuterra_sshcore::sync_session::ExecBytes {
                    stdout: self.reply.as_bytes().to_vec(),
                    stderr: Vec::new(),
                    status: 0,
                })
            }
        }
        let mut shell = Recording {
            reply: "deploy:x:1001:1002:Deploy:/home/deploy:/usr/sbin/nologin\n".into(),
            calls: Vec::new(),
        };
        let found = lookup_account(&mut shell, "deploy")
            .unwrap()
            .expect("the account");
        assert_eq!(
            (found.name.as_str(), found.uid, found.gid),
            ("deploy", 1001, 1002)
        );
        assert_eq!(found.home, "/home/deploy");
        assert_eq!(found.shell, "/usr/sbin/nologin");
        assert!(found.editable);
        assert_eq!(shell.calls.len(), 1);
        assert_eq!(
            shell.calls[0].1, b"deploy\n",
            "the name travels on standard input"
        );
        assert!(!shell.calls[0].0.contains("deploy"), "never interpolated");

        shell.reply.clear();
        assert_eq!(lookup_account(&mut shell, "ghost").unwrap(), None);

        shell.calls.clear();
        let err = lookup_account(&mut shell, "Bad Name").unwrap_err();
        assert_eq!(
            (err.step, err.kind),
            (
                Step::Check,
                crate::remote_keys::ErrorKind::Refused(crate::remote_keys::Refusal::AccountName)
            )
        );
        assert!(
            shell.calls.is_empty(),
            "a name that fails validation never reaches the server"
        );
    }

    /// A shell that answers every command with one fixed output.
    struct Canned(&'static str, u32);

    impl RemoteShell for Canned {
        fn exec(
            &mut self,
            _command: &str,
            _stdin: &[u8],
        ) -> std::io::Result<emuterra_sshcore::sync_session::ExecBytes> {
            Ok(emuterra_sshcore::sync_session::ExecBytes {
                stdout: self.0.as_bytes().to_vec(),
                stderr: Vec::new(),
                status: self.1,
            })
        }
    }

    #[test]
    fn counts_add_up_per_account_and_an_unreadable_file_makes_it_unknown() {
        let mut odd = account();
        odd.name = "Bad Name".into();
        odd.editable = false;
        // Two files for each editable account, in the order of the paths.
        let accounts = [account(), odd.clone(), account(), account()];
        let mut shell = Canned(
            "3
0
x
0
2
4
",
            0,
        );
        assert_eq!(
            count_keys(&mut shell, &accounts),
            vec![Some(3), None, None, Some(6)]
        );
        // A failed command counts nothing; no editable account asks nothing.
        assert_eq!(
            count_keys(&mut Canned("", 1), &accounts),
            vec![None; accounts.len()]
        );
        assert_eq!(
            count_keys(
                &mut Canned(
                    "1
", 0
                ),
                &[odd]
            ),
            vec![None]
        );
    }

    #[test]
    fn passwd_lines_become_accounts_and_garbage_is_dropped() {
        let a = parse_passwd_line("deploy:x:1001:1002:Deploy,,,:/home/deploy:/bin/bash").unwrap();
        assert_eq!((a.uid, a.gid, a.editable), (1001, 1002, true));
        assert!(parse_passwd_line("broken:line").is_none());
        let odd = parse_passwd_line("Bad Name:x:5:5::/home/x:/bin/sh").unwrap();
        assert!(!odd.editable);
        assert!(is_login_shell("/bin/bash"));
        assert!(!is_login_shell("/usr/sbin/nologin"));
        assert!(!is_login_shell(""));
    }

    #[test]
    fn defaults_name_both_files() {
        let locations = default_locations(&account());
        assert_eq!(locations.files.len(), 2);
        assert!(!locations.from_sshd);
    }
}
