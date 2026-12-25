use crate::parser::{parse, Directive, Item, ParsedConfig};
use crate::resolve::ResolveOpts;
use crate::Diagnostic;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The context for the `%` tokens of `ssh_config(5)`.
///
/// Split into **local** values (about the machine `emuterra` runs on) and
/// **resolve-time** values (`alias`, `host`, `user`, `port`), which are filled
/// in while `resolve` walks the stream. The separation is not stylistic: by
/// `ssh_config(5)` `%h` is the **remote** hostname and `%r` the **remote** user.
/// An earlier `TokenCtx` read `/etc/hostname` for `%h` too, and that **at file
/// load time** — before the alias is known at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenCtx {
    /// `%d` — the local home directory (`$HOME`).
    pub home: PathBuf,
    /// `%u` — the local user name (`$USER`).
    pub local_user: String,
    /// `%l` — the full local host name (`gethostname()`).
    pub local_host: String,
    /// `%L` — the short local host name (without the domain).
    pub local_host_short: String,
    /// `%i` — the local real uid.
    pub uid: u32,
    /// `%n` — the original hostname, that is the alias as the user entered it.
    pub alias: String,
    /// `%h` — the **currently known** remote hostname (`HostName` from the
    /// active block that has already been read, otherwise the alias).
    pub host: String,
    /// `%r` — the remote user (`User` from the active block). `None` while it is
    /// unknown; `%r` then expands into an empty string, as in OpenSSH.
    pub user: Option<String>,
    /// `%p` — the port (`Port` from the active block). `None` while unknown.
    pub port: Option<u16>,
    /// The inclusion level at which this context arose.
    pub depth: usize,
}

impl TokenCtx {
    /// The local values from the environment; `alias`/`host`/`user`/`port` are
    /// filled in during `resolve`.
    ///
    /// `home` comes from `crate::home::home_dir()` — the same source that
    /// `ResolveOpts::default` uses, and on purpose: if they differed, an
    /// `Include ~/.ssh/…` would resolve a path that `%d` does not point to.
    /// `HOME` does not exist on Windows (there it is `USERPROFILE`), so the old
    /// fallback to `"/"` meant here that `%d` and `~` give `/`. Why the
    /// fallback is nevertheless allowed, and why it is not `"/"`, is written in
    /// `crate::home::fallback_home` — the deviation is recorded where it was
    /// created, not here in passing.
    pub fn from_env() -> Self {
        let home = crate::home::home_dir().unwrap_or_else(crate::home::fallback_home);
        let local_user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        let local_host = local_hostname();
        Self {
            home,
            local_user,
            local_host_short: local_host.split('.').next().unwrap_or("").to_string(),
            local_host,
            uid: real_uid(),
            alias: String::new(),
            host: String::new(),
            user: None,
            port: None,
            depth: 0,
        }
    }
}

/// The local host name. On Unix `/etc/hostname` is what `ssh` reads too, and on
/// Windows that file does not exist so `COMPUTERNAME` is the source. An empty
/// name is allowed: `%l`/`%L` in an `Include` path then expand into an empty
/// string, which gives a `MissingInclude` with the exact path instead of a
/// silent miss.
fn local_hostname() -> String {
    // The process's local hostname file does not change while it runs. Cache
    // both a successful read and the common Windows miss: resolving each host
    // in `emt hosts` otherwise repeats this filesystem probe per alias.
    static FROM_FILE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let from_file = FROM_FILE
        .get_or_init(|| {
            std::fs::read_to_string("/etc/hostname")
                .map(|s| s.trim().to_string())
                .ok()
                .filter(|s| !s.is_empty())
        })
        .clone();
    from_file
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_default()
}

/// The local **real** uid, without `libc` and without `unsafe`.
///
/// On Linux the owner of `/proc/self` is the **real** uid of the process (not
/// the effective one), so `MetadataExt::uid()` gives exactly what
/// `ssh_config(5)` calls `%i`. Where `/proc` is absent, `0` is returned:
/// `ssh(1)` would report a fault there, and we have no channel to report one,
/// and `%i` in an `Include` path gives a bad file, not a dangerous action.
#[cfg(unix)]
fn real_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(0)
}

#[cfg(not(unix))]
fn real_uid() -> u32 {
    0
}

/// Expands the `%` tokens per `ssh_config(5)` and the leading `~`.
///
/// An unknown token stays literal (`%x` → `%x`) instead of being silently
/// destroyed. `%r`/`%p` whose context is not yet known expand into an empty
/// string, because they are not unknown tokens but insufficiently known
/// context.
pub fn expand_tokens(pattern: &str, ctx: &TokenCtx) -> String {
    let mut out = String::with_capacity(pattern.len());
    let mut it = pattern.chars().peekable();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('d') => out.push_str(&ctx.home.display().to_string()),
            Some('u') => out.push_str(&ctx.local_user),
            Some('h') => out.push_str(&ctx.host),
            Some('i') => out.push_str(&ctx.uid.to_string()),
            Some('L') => out.push_str(&ctx.local_host_short),
            Some('l') => out.push_str(&ctx.local_host),
            Some('n') => out.push_str(&ctx.alias),
            Some('p') => out.push_str(&ctx.port.map(|p| p.to_string()).unwrap_or_default()),
            Some('r') => out.push_str(ctx.user.as_deref().unwrap_or("")),
            Some('%') => out.push('%'),
            Some(other) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
    if let Some(rest) = out.strip_prefix('~') {
        if rest.is_empty() || rest.starts_with('/') {
            return format!("{}{}", ctx.home.display(), rest);
        }
    }
    out
}

/// A minimal glob matcher: `*`, `?`, `[abc]`, `[a-z]`, `[!abc]`.
/// `*` does not cross `/`, as in most of the glob implementations that
/// ssh_config uses.
pub fn glob_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    glob_here(&p, &t)
}

/// One element of a compiled glob.
enum GlobToken {
    Star,
    Any,
    Set {
        negated: bool,
        items: Vec<char>,
    },
    Lit(char),
    /// A `[` with no closing `]` (or an empty set): matches nothing.
    Invalid,
}

fn compile_glob(p: &[char]) -> Vec<GlobToken> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < p.len() {
        match p[i] {
            '*' => {
                // consecutive stars are one star
                if !matches!(out.last(), Some(GlobToken::Star)) {
                    out.push(GlobToken::Star);
                }
                i += 1;
            }
            '?' => {
                out.push(GlobToken::Any);
                i += 1;
            }
            '[' => {
                let close = p[i..].iter().position(|c| *c == ']').map(|c| c + i);
                match close {
                    Some(close) if close > i + 1 => {
                        let mut set = &p[i + 1..close];
                        let negated = set.first() == Some(&'!') || set.first() == Some(&'^');
                        if negated {
                            set = &set[1..];
                        }
                        out.push(GlobToken::Set {
                            negated,
                            items: set.to_vec(),
                        });
                        i = close + 1;
                    }
                    _ => {
                        out.push(GlobToken::Invalid);
                        i = p.len();
                    }
                }
            }
            c => {
                out.push(GlobToken::Lit(c));
                i += 1;
            }
        }
    }
    out
}

fn set_hit(set: &[char], negated: bool, c: char) -> bool {
    let mut hit = false;
    let mut i = 0;
    while i < set.len() {
        if i + 2 < set.len() && set[i + 1] == '-' {
            if (set[i]..=set[i + 2]).contains(&c) {
                hit = true;
            }
            i += 3;
        } else {
            if set[i] == c {
                hit = true;
            }
            i += 1;
        }
    }
    hit != negated
}

/// One-character match of a non-star token (`*` never crosses `/`).
fn token_matches(token: &GlobToken, c: char) -> bool {
    match token {
        GlobToken::Any => c != '/',
        GlobToken::Lit(l) => *l == c,
        GlobToken::Set { negated, items } => set_hit(items, *negated, c),
        GlobToken::Star | GlobToken::Invalid => false,
    }
}

/// Iterative matcher with single-star backtracking: O(pattern * text), never
/// exponential.
fn glob_here(p: &[char], t: &[char]) -> bool {
    let tokens = compile_glob(p);
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<(usize, usize)> = None;
    loop {
        if pi < tokens.len() {
            if matches!(tokens[pi], GlobToken::Star) {
                star = Some((pi, ti));
                pi += 1;
                continue;
            }
            if ti < t.len() && token_matches(&tokens[pi], t[ti]) {
                pi += 1;
                ti += 1;
                continue;
            }
        } else if ti == t.len() {
            return true;
        }
        // mismatch: let the last star take one more character, unless it is `/`
        match star {
            Some((sp, st)) if st < t.len() && t[st] != '/' => {
                star = Some((sp, st + 1));
                pi = sp + 1;
                ti = st + 1;
            }
            _ => return false,
        }
    }
}

/// Resolves the `Include` directives into the stream.
///
/// This used to be a **loader**: `IncludeLoader::load` resolved all the tokens
/// at load time and appended the included blocks to the end of the config.
/// Now `parse` loads **only the main file**, and `expand` resolves one
/// directive **at the place where it stands** and with the context `resolve`
/// already has.
#[derive(Debug, Clone)]
pub struct IncludeLoader {
    pub max_depth: usize,
}

impl Default for IncludeLoader {
    fn default() -> Self {
        Self {
            max_depth: crate::defaults::MAX_INCLUDE_DEPTH,
        }
    }
}

impl IncludeLoader {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_max_depth(max_depth: usize) -> Self {
        Self { max_depth }
    }

    /// Reads **only** the main file. `Include` stays `Item::Dir` in the stream
    /// and `resolve`/`scan_all` resolves it, with the context of the alias.
    ///
    /// Returns (config, files in reading order); the second element is only the
    /// main file, because nothing else has been read yet.
    pub fn parse(path: &Path) -> (ParsedConfig, Vec<PathBuf>) {
        match read_lossy(path) {
            Ok(text) => {
                // lossy: invalid UTF-8 must not abort the parsing
                (parse(&text, path), vec![path.to_path_buf()])
            }
            Err(e) => {
                let mut cfg = ParsedConfig::default();
                cfg.diagnostics.push(Diagnostic::UnreadableFile {
                    path: path.to_path_buf(),
                    error: e.to_string(),
                });
                (cfg, Vec::new())
            }
        }
    }

    /// Resolves **one** `Include` directive into the items that are inserted
    /// into the stream at its place, together with the diagnostics that arose
    /// while reading.
    ///
    /// `depth` is the level of the file loaded by this call. `seen` is the set
    /// of **realpath**s already read **in this pass** — deliberately not
    /// global: two different aliases have to see the same included files.
    pub fn expand(
        &self,
        directive: &Directive,
        ctx: &TokenCtx,
        opts: &ResolveOpts,
        seen: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> (Vec<Item>, Vec<Diagnostic>) {
        let (items, diags, _) = self.expand_tracked(directive, ctx, opts, seen, depth);
        (items, diags)
    }

    /// `expand` + the files in reading order.
    ///
    /// Separate because `ScanReport` has to know **which** files it went
    /// through (the message of the `validate` command is "N file(s)"), while
    /// the public signature of `expand` is a requirement of the plan and has
    /// no such output.
    pub(crate) fn expand_tracked(
        &self,
        directive: &Directive,
        ctx: &TokenCtx,
        opts: &ResolveOpts,
        seen: &mut HashSet<PathBuf>,
        depth: usize,
    ) -> (Vec<Item>, Vec<Diagnostic>, Vec<PathBuf>) {
        let mut items: Vec<Item> = Vec::new();
        let mut diags: Vec<Diagnostic> = Vec::new();
        let mut files: Vec<PathBuf> = Vec::new();

        for pattern in directive.value.split_whitespace() {
            let expanded = expand_tokens(pattern, ctx);
            let mut list = match self.resolve_pattern(&expanded, &opts.ssh_dir) {
                Resolved::Files(list) => list,
                Resolved::Missing => {
                    diags.push(Diagnostic::MissingInclude {
                        file: directive.file.clone(),
                        line: directive.line,
                        pattern: expanded.clone(),
                    });
                    continue;
                }
            };
            // OpenSSH sorts the glob result; the reading order determines
            // first-obtained-value-wins.
            list.sort();
            for f in list {
                if depth > opts.max_depth {
                    diags.push(Diagnostic::IncludeDepth {
                        path: f,
                        limit: opts.max_depth,
                    });
                    continue;
                }
                if seen.len() >= MAX_INCLUDE_FILES {
                    diags.push(Diagnostic::UnreadableFile {
                        path: f,
                        error: format!("more than {MAX_INCLUDE_FILES} included files"),
                    });
                    continue;
                }
                let key = std::fs::canonicalize(&f).unwrap_or_else(|_| f.clone());
                if !seen.insert(key) {
                    diags.push(Diagnostic::IncludeCycle { path: f });
                    continue;
                }
                match read_lossy(&f) {
                    Ok(text) => {
                        let parsed = parse(&text, &f);
                        diags.extend(parsed.diagnostics.clone());
                        items.extend(parsed.stream);
                        files.push(f);
                    }
                    Err(error) => diags.push(Diagnostic::UnreadableFile {
                        path: f,
                        error: error.to_string(),
                    }),
                }
            }
        }

        (items, diags, files)
    }

    fn resolve_pattern(&self, pattern: &str, ssh_dir: &Path) -> Resolved {
        let raw = Path::new(pattern);
        let candidate = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            ssh_dir.join(raw)
        };
        if !pattern_has_glob(pattern) {
            return if candidate.is_file() {
                Resolved::Files(vec![candidate])
            } else if candidate.exists() {
                // a directory, FIFO or device is never read as a config
                Resolved::Files(Vec::new())
            } else {
                Resolved::Missing
            };
        }
        let file_pattern = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| pattern.to_string());
        let dir = candidate.parent().unwrap_or(ssh_dir).to_path_buf();
        // A glob that finds nothing is **not** a fault — not even when the
        // directory does not exist. Before the change `Resolved::Missing` for
        // both cases went into `MissingInclude`, so `validate` exited 8 ("the
        // config is broken") on a config that `ssh` accepts.
        //
        // `Resolved::Missing` is therefore left **only** for a path without glob
        // characters that does not exist.
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Resolved::Files(Vec::new());
        };
        let mut out = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if glob_matches(&file_pattern, &name) && e.path().is_file() {
                out.push(e.path());
            }
        }
        Resolved::Files(out)
    }
}

/// Largest config file read: real ones are a few KiB.
pub(crate) const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
/// Most files one include pass may read.
pub(crate) const MAX_INCLUDE_FILES: usize = 256;

/// Reads a **regular** file of at most [`MAX_CONFIG_BYTES`] (a FIFO or
/// `/dev/zero` is refused, not read).
fn read_lossy(path: &Path) -> std::io::Result<String> {
    // A file that another process holds for a moment (Windows: a virus
    // scanner or the search indexer opens a fresh file without sharing) is
    // asked for again a few times. Giving up at once turns the whole config
    // into "no hosts", and a host name then falls back to its alias.
    let mut tries = 0;
    loop {
        match read_lossy_once(path) {
            Err(e) if is_sharing_violation(&e) && tries < LOCK_RETRIES => {
                tries += 1;
                std::thread::sleep(LOCK_RETRY_DELAY);
            }
            other => return other,
        }
    }
}

/// How often a file that is locked by another process is read again. The
/// first value (20, half a second) was not enough once: the push gate saw
/// the same `No such host` again while two builds ran, so the window is two
/// seconds. A file that is not locked pays nothing for it.
const LOCK_RETRIES: u32 = 80;

/// The wait between two reads of a locked file (80 x 25 ms = two seconds).
const LOCK_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(25);

/// Windows `ERROR_SHARING_VIOLATION` (32) and `ERROR_LOCK_VIOLATION` (33): the
/// file is open elsewhere, and the open will work again when it is closed.
fn is_sharing_violation(error: &std::io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

fn read_lossy_once(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let meta = std::fs::metadata(path)?;
    if !meta.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(std::io::Error::other("the file is larger than 1 MiB"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

enum Resolved {
    Files(Vec<PathBuf>),
    Missing,
}

fn pattern_has_glob(pattern: &str) -> bool {
    pattern.contains(['*', '?', '['])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The matcher is not exponential and keeps its semantics.
    #[test]
    fn glob_is_linear_and_correct() {
        let text = "a".repeat(5000);
        assert!(!glob_matches("*a*a*a*a*a*a*a*b", &text));
        assert!(glob_matches("*a*a*a*b", "xaxaxab"));
        assert!(glob_matches("config.d/*", "config.d/x.conf"));
        assert!(!glob_matches("*", "a/b"));
        assert!(glob_matches("a?c", "abc"));
        assert!(!glob_matches("a?c", "a/c"));
        assert!(glob_matches("[a-c]x", "bx"));
        assert!(glob_matches("[!a-c]x", "dx"));
        assert!(!glob_matches("[abc", "a"));
        assert!(glob_matches("**", "abc"));
        assert!(glob_matches("a*", "a"));
    }

    /// An oversized or non-regular include is refused, not read.
    #[test]
    fn oversized_include_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let big = d.path().join("big");
        std::fs::write(&big, vec![b'#'; (MAX_CONFIG_BYTES as usize) + 10]).unwrap();
        assert!(read_lossy(&big).is_err());
        assert!(read_lossy(d.path()).is_err());
        let ok = d.path().join("ok");
        std::fs::write(&ok, "Host a\n").unwrap();
        assert!(read_lossy(&ok).is_ok());
    }

    /// A config that another process holds open for a moment (a scanner on
    /// Windows) is read when the hold ends, not taken for an empty config.
    #[cfg(windows)]
    #[test]
    fn a_config_locked_for_a_moment_is_read_afterwards() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("config");
        std::fs::write(&path, "Host web-1\n    HostName 192.0.2.1\n").unwrap();
        // share_mode(0): nobody else may open the file while this handle lives.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(lock);
        });
        let (cfg, files) = IncludeLoader::parse(&path);
        release.join().unwrap();
        assert_eq!(
            names(&cfg),
            ["web-1"],
            "the diagnostics: {:?}",
            cfg.diagnostics
        );
        assert_eq!(files.len(), 1);
    }

    fn names(cfg: &crate::parser::ParsedConfig) -> Vec<String> {
        cfg.host_blocks()
            .iter()
            .map(|h| h.patterns[0].clone())
            .collect()
    }

    fn write(path: &std::path::Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    /// A fixture that mirrors the user's shape: `~/.ssh/config` with
    /// `Include config.d/*` and the files separated by organisation.
    fn scratch() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        write(&ssh.join("config.d/b.conf"), "Host beta\n    User b\n");
        write(&ssh.join("config.d/a.conf"), "Host alpha\n    User a\n");
        write(
            &ssh.join("config"),
            "Include config.d/*\nHost main\n    User m\n",
        );
        d
    }

    /// All included blocks, in the order in which `resolve` reads them.
    fn scan(d: &tempfile::TempDir) -> crate::resolve::ScanReport {
        let ssh = d.path().join(".ssh");
        let cfg = IncludeLoader::parse(&ssh.join("config")).0;
        cfg.scan_all(&crate::resolve::ResolveOpts::new(&ssh))
    }

    #[test]
    fn include_glob_expands_in_sorted_order() {
        let d = scratch();
        let report = scan(&d);
        assert_eq!(
            report
                .hosts
                .iter()
                .map(|h| h.patterns[0].clone())
                .collect::<Vec<_>>(),
            ["alpha", "beta", "main"]
        );
        assert_eq!(report.files.len(), 3, "main + two included");
    }

    #[test]
    fn included_blocks_keep_their_own_origin_file() {
        let d = scratch();
        let report = scan(&d);
        let alpha = report
            .hosts
            .iter()
            .find(|h| h.patterns[0] == "alpha")
            .expect("alpha");
        let user = alpha.directives.iter().find(|d| d.key == "User").unwrap();
        assert_eq!(user.line, 2);
    }

    #[test]
    fn parse_reads_only_the_main_file() {
        let d = scratch();
        let ssh = d.path().join(".ssh");
        let (cfg, files) = IncludeLoader::parse(&ssh.join("config"));
        assert_eq!(
            names(&cfg),
            ["main"],
            "the included files are not read at load time"
        );
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn missing_include_without_glob_is_diagnostic_and_parsing_continues() {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        write(
            &ssh.join("config"),
            "Include config.d/nope\nHost x\n    User u\n",
        );
        let cfg = IncludeLoader::parse(&ssh.join("config")).0;
        let report = cfg.scan_all(&crate::resolve::ResolveOpts::new(&ssh));
        assert!(report
            .diagnostics
            .iter()
            .any(|d| matches!(d, crate::Diagnostic::MissingInclude { .. })));
        assert_eq!(names(&cfg), ["x"], "the parsing continues");
        assert_eq!(report.hosts.len(), 1);
    }

    // =======================================================================
    // `Include` glob without a match is not an error
    // =======================================================================
    //
    // "If the path **contains no glob characters**, does the file exist → read
    // it; it does not exist → diagnostic". About a glob it says nothing — and
    // the real `ssh` reports nothing either: on the machine where this was
    // measured, `Include ~/.ssh/config.d/*` with an **empty** `config.d/` gives
    // `ssh -G` exit 0, and the same row with a directory that **does not
    // exist** also 0.
    //
    // Before the change `Resolved::Missing` for an empty glob result went into
    // `MissingInclude`, so `validate` exited 8 on a config that `ssh` accepts
    // without a single message — "the config is broken" for a config that is
    // not broken.

    /// An empty directory covered by a glob: no diagnostic, the blocks are
    /// read.
    #[test]
    fn an_empty_directory_with_a_glob_is_not_an_error() {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("config.d")).unwrap();
        write(
            &ssh.join("config"),
            "Include config.d/*\nHost x\n    User u\n",
        );
        let cfg = IncludeLoader::parse(&ssh.join("config")).0;
        let report = cfg.scan_all(&crate::resolve::ResolveOpts::new(&ssh));
        assert!(
            !report
                .diagnostics
                .iter()
                .any(|d| matches!(d, crate::Diagnostic::MissingInclude { .. })),
            "a glob without a match is not a fault (the same as `ssh -G`, exit 0): {:?}",
            report.diagnostics
        );
        assert_eq!(
            report.hosts.len(),
            1,
            "the content of the main file is still read"
        );
    }

    /// A directory that does not exist covered by a glob: likewise without a
    /// diagnostic.
    #[test]
    fn a_directory_for_the_glob_that_does_not_exist_is_not_an_error() {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        write(
            &ssh.join("config"),
            "Include config.d/*\nHost x\n    User u\n",
        );
        let cfg = IncludeLoader::parse(&ssh.join("config")).0;
        let report = cfg.scan_all(&crate::resolve::ResolveOpts::new(&ssh));
        assert!(
            !report
                .diagnostics
                .iter()
                .any(|d| matches!(d, crate::Diagnostic::MissingInclude { .. })),
            "a glob that finds nothing is a normal state (like `ssh -G`, exit 0): {:?}",
            report.diagnostics
        );
        assert_eq!(report.hosts.len(), 1);
    }

    #[test]
    fn unreadable_main_file_is_diagnostic_not_panic() {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        let (cfg, files) = IncludeLoader::parse(&ssh.join("config"));
        assert!(
            cfg.diagnostics
                .iter()
                .any(|d| matches!(d, crate::Diagnostic::UnreadableFile { .. })),
            "an unreadable main file is a diagnostic, not a panic: {:?}",
            cfg.diagnostics
        );
        assert!(files.is_empty(), "nothing was read");
    }

    #[test]
    fn invalid_utf8_bytes_on_disk_do_not_panic() {
        let d = tempfile::tempdir().unwrap();
        let ssh = d.path().join(".ssh");
        let mut bytes = b"Host weirdo\n    IdentityFile ~\xE8/key\n".to_vec();
        bytes.push(b'\n');
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), bytes).unwrap();
        let cfg = IncludeLoader::parse(&ssh.join("config")).0;
        let blocks = cfg.host_blocks();
        let id = blocks
            .iter()
            .find(|h| h.patterns[0] == "weirdo")
            .expect("a surviving block")
            .directives
            .iter()
            .find(|d| d.key == "IdentityFile")
            .unwrap();
        assert!(
            id.value.contains('\u{FFFD}'),
            "a lossy conversion, not a panic"
        );
    }

    #[test]
    fn percent_tokens_expand() {
        let ctx = TokenCtx {
            home: std::path::PathBuf::from("/home/tester"),
            local_user: "tester".into(),
            local_host: "box".into(),
            local_host_short: "box".into(),
            uid: 4242,
            alias: "alias".into(),
            host: "remote".into(),
            user: Some("root".into()),
            port: Some(2222),
            depth: 0,
        };
        assert_eq!(
            expand_tokens("~/.ssh/%u/%h", &ctx),
            "/home/tester/.ssh/tester/remote"
        );
        assert_eq!(expand_tokens("100%%", &ctx), "100%");
        assert_eq!(expand_tokens("%n@%p", &ctx), "alias@2222");
        assert_eq!(expand_tokens("%r/%i", &ctx), "root/4242");
        assert_eq!(expand_tokens("%l|%L", &ctx), "box|box");
    }

    #[test]
    fn unset_remote_tokens_expand_to_nothing() {
        let ctx = TokenCtx {
            user: None,
            port: None,
            ..TokenCtx::from_env()
        };
        assert_eq!(
            expand_tokens("x%r%py", &ctx),
            "xy",
            "insufficiently known context is not an unknown token"
        );
    }

    #[test]
    fn tilde_expands_only_at_start_of_path() {
        let ctx = TokenCtx {
            home: std::path::PathBuf::from("/home/tester"),
            ..TokenCtx::from_env()
        };
        assert_eq!(expand_tokens("~", &ctx), "/home/tester");
        assert_eq!(
            expand_tokens("~a/b", &ctx),
            "~a/b",
            "~user is not supported"
        );
    }

    #[test]
    fn glob_matching_handles_star_question_and_class() {
        assert!(glob_matches("*.conf", "a.conf"));
        assert!(!glob_matches("*.conf", "a.txt"));
        assert!(glob_matches("a?c", "abc"));
        assert!(!glob_matches("a?c", "ac"));
        assert!(glob_matches("[ab]x", "ax"));
        assert!(!glob_matches("[ab]x", "cx"));
        assert!(glob_matches("[!ab]x", "cx"), "the negation of a class");
        assert!(!glob_matches("[!ab]x", "ax"));
        assert!(glob_matches("a*b*c", "axxbyyc"));
        assert!(!glob_matches("a*b*c", "axxbyy"));
    }
}
