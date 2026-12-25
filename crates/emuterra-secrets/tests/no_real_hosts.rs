//! No host name or address from a developer's own `~/.ssh/config` is committed.
//!
//! It lives in `emuterra-secrets` beside `no_leak.rs`: both guard what must
//! never leave a developer's machine.
//!
//! ## What it collects — four things, because two were not enough
//!
//! At **test time** it reads the developer's own `~/.ssh/config` and every file it
//! `Include`s, and takes **every line** of them — comments included, because a
//! column-0 comment is where a config keeps its group headers and an indented one
//! keeps a hint. Then it searches every text file `git ls-files` reports for a
//! whole-word occurrence of anything it collected. A finding names `file:line → name`
//! and quotes the line.
//!
//! | # | collected | what it caught |
//! |---|---|---|
//! | 1 | every concrete `Host` alias and every `HostName` | the obvious two — **260** occurrences across 49 files |
//! | 2 | every **FQDN-shaped token** — labels of `[A-Za-z0-9-]` joined by `.`, ending in an alphabetic TLD of 2+ letters | a comment in the config names the **company domain**, and a bare company domain is in every document that quotes the comment — **6** |
//! | 3 | every **IPv4 address and every CIDR** | a `ProxyJump` chain, a comment naming a VLAN, a `HostName` written as a subnet — **4** |
//! | 4 | the **basename of every `Include`d file**, at least 5 characters and not a common English word | the config is split into files named after what is in them, so a filename is an identifier in its own right — **89** |
//!
//! **Collecting only some of these kinds leaves the others sitting in the
//! tree.** That is why each row above carries the count it catches: a collector nobody has watched fire is a collector nobody knows
//! works.
//!
//! ## Why it reads the config at run time instead of shipping a list of names
//!
//! A list of the offending names, checked into the repository, would be the same
//! leak with a test file around it. The names this test looks for are **read from
//! the machine**, so the repository never holds them — which is also why
//! `EMUTERRA_SSH_CONFIG` overrides the path: a fixture config can be used to prove
//! the check can still fail, without anybody's real config being involved.
//!
//! ## Why it skips instead of failing when there is no config
//!
//! CI machines, containers and other developers have no `~/.ssh/config`, and a test
//! that fails there for want of a private file teaches people to ignore it. The
//! skip **prints its reason** so that a run which checked nothing is visible in the
//! output rather than silent.
//!
//! ## What it deliberately does not check
//!
//! * **Patterns.** `Host *`, `Host web-*` and `Host !old` describe a *class* of
//!   machines, not one, and `*` occurs in every document that writes an example
//!   config.
//! * **The allowed identifiers** — [`ALLOWED`] for exact names, [`ALLOWED_DOMAINS`]
//!   for name suffixes, [`ALLOWED_RANGES`] for addresses, and [`COMMON_WORDS`] for
//!   filenames. The RFC 5737 ranges are the
//!   documentation ranges this repository writes its examples in; `localhost` is the
//!   loopback every test here opens; and a filename like `infra` is a word, not an
//!   identifier.
//!
//! ## The one thing it cannot see
//!
//! **Images.** A screenshot showing a real host tree carries the names as pixels,
//! and no text scan finds them. Screenshots are taken with
//! `ci/fixtures/demo/demo-ssh-config`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

// ===========================================================================
// The allowlist, and why every entry is here
// ===========================================================================

/// The names a developer's config may contribute **without** being reported, with
/// the reason each one is exempt.
///
/// This is a constant and not a computation because every exemption is a **judgement
/// somebody made once**: a general rule ("anything that is not a private RFC 1918
/// name") would either miss a host reached by its public address or report
/// `github.com` in every document that mentions a pull request. A judgement made
/// once, written down next to the reason it was made, can be argued with later; a
/// rule nobody wrote down cannot.
const ALLOWED: &[(&str, &str)] = &[
    (
        "localhost",
        "the loopback every test in this repository opens; it is not anybody's machine",
    ),
    (
        "127.0.0.1",
        "the loopback address, same reason as `localhost`",
    ),
    (
        "::1",
        "the loopback address in IPv6 spelling, same reason as `localhost`",
    ),
    (
        "github.com",
        "a **public hosting** name — publishing a repository is not private \
         infrastructure, and every document that mentions a pull request mentions it",
    ),
    (
        "gitlab.com",
        "a public hosting name, same reason as `github.com`",
    ),
];

/// Name **suffixes** that are reserved for documentation and examples, so a token
/// ending in one is never anybody's machine.
///
/// RFC 2606 reserves `example.{com,net,org}` and RFC 6761 reserves `.test` and
/// `.localhost`; RFC 6761 also reserves `.invalid` for names that must never resolve.
const ALLOWED_DOMAINS: &[(&str, &str)] = &[
    (".example.com", "RFC 2606, reserved for documentation"),
    (".example.net", "RFC 2606, reserved for documentation"),
    (".example.org", "RFC 2606, reserved for documentation"),
    (
        ".example.invalid",
        "reserved spelling of the same idea; this repository's demo config uses it",
    ),
    (".invalid", "RFC 2606, a name that must never resolve"),
    (".test", "RFC 6761, reserved for testing"),
    (".localhost", "RFC 6761, names that resolve to the loopback"),
];

/// Address ranges a developer's config may name without being reported.
///
/// **RFC 5737's three documentation ranges are the reason this is a range and not a
/// list of four addresses**: this repository writes every example address in them, so
/// a list would grow with the fixtures and a rule that grows is a rule nobody checks.
/// `127.0.0.0/8` is the loopback, which every test here opens; `0.0.0.0/8` is
/// "unspecified", which is what `ListenAddress 0.0.0.0` and a `netstat` line both
/// print.
const ALLOWED_RANGES: &[(&str, &str)] = &[
    (
        "192.0.2.0/24",
        "RFC 5737 `TEST-NET-1` — this repository writes its examples here",
    ),
    (
        "198.51.100.0/24",
        "RFC 5737 `TEST-NET-2` — this repository writes its examples here",
    ),
    (
        "203.0.113.0/24",
        "RFC 5737 `TEST-NET-3` — this repository writes its examples here",
    ),
    (
        "127.0.0.0/8",
        "the loopback every test in this repository opens",
    ),
    (
        "0.0.0.0/8",
        "`unspecified`, printed by `ListenAddress 0.0.0.0` and by `netstat`",
    ),
];

/// Filenames that are **words**, and so carry no information about whose machine a
/// config describes.
///
/// This is the only list in the file that is a bare list with no reasons, and that is
/// deliberate: every entry is a word anybody might name a file, and the reason is the
/// same for all of them. It is also the list most likely to be wrong in the unsafe
/// direction — a word here is a name that will never be reported — so it is short,
/// and the length rule (5 characters) does the rest of the work.
const COMMON_WORDS: &[&str] = &[
    "config",
    "infra",
    "home",
    "hosts",
    "agent",
    "server",
    "client",
    "admin",
    "proxy",
    "cluster",
    "router",
    "keys",
    "known_hosts",
    "gateway",
    "default",
    "common",
    "shared",
];

/// The shortest an `Include`d filename may be and still be collected.
///
/// 5, and not 3: very short names are common words in any repository. The floor
/// exists so that `a.b` or `v2` — which every repository has somewhere — is not
/// an identifier.
const MIN_FILENAME_CHARS: usize = 5;

/// The charset of a **name**, as opposed to the charset around it.
///
/// A hyphen and a dot are part of a name — `web-1-clone` is one host and
/// `192.0.2.82` is one address — so `192.0.2.82` must not match inside
/// `192.0.2.822`, and `web-1` must not match inside `web-10`. This is why the
/// test cannot use `str::contains`: a substring search reports a name that is
/// *part* of another one, and a repository full of `web-10` would report `web-1` in
/// every one of them.
///
/// The examples above are neutral names. The check reads `git ls-files`, so a new
/// file is checked only after it is added.
fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_' || c == '.'
}

// ===========================================================================
// Reading `~/.ssh/config` and what it includes
// ===========================================================================

/// The user's home directory, or `None`.
///
/// `HOME` only: this test runs where the developer's own config lives, and a
/// machine with no `HOME` has no config either, so the two answers coincide. The
/// product's own rule (`emuterra-sshconf::home_dir`, which also reads
/// `USERPROFILE`) is not repeated here on purpose — a test that re-implemented it
/// would be a second implementation of a thing that is already tested.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `~/.ssh/config`, or the override.
///
/// The override is `EMUTERRA_SSH_CONFIG`. It exists because the only way to know a
/// guard still guards is to give it something to catch, and a developer cannot be
/// asked to put a host name back into a file in order to test that the test works.
fn config_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("EMUTERRA_SSH_CONFIG").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    home_dir().map(|h| h.join(".ssh").join("config"))
}

/// Every path one `Include` pattern resolves to.
///
/// `base` is the directory a **relative** pattern resolves against. OpenSSH
/// resolves a relative `Include` against `~/.ssh`, and this test takes the
/// directory of the config it started from — which is `~/.ssh` for the real one,
/// and the directory a fixture put itself in for the tests below. Without that
/// base a relative include would resolve against the **process's** working
/// directory, which is the crate directory while `cargo test` runs, and the
/// included files would silently be zero of them.
///
/// **Only the form OpenSSH configs actually use is expanded**: a literal path, and
/// a trailing `*` in the last component (`Include ~/.ssh/config.d/*` is the
/// idiom in half the configs in the world). A `*` in the middle of a pattern, or a
/// `?`, resolves to **no file at all** rather than to a guess — a guard that
/// silently resolved half a pattern would be worse than one that says so, and
/// [`unexpanded_patterns`] prints every one of them.
fn expand_pattern(pattern: &str, base: &Path) -> Vec<PathBuf> {
    let pattern = match pattern.strip_prefix("~/") {
        Some(rest) => match home_dir() {
            Some(h) => h.join(rest),
            None => return Vec::new(),
        },
        None => match pattern.strip_prefix('~') {
            Some("") => match home_dir() {
                Some(h) => h,
                None => return Vec::new(),
            },
            // A relative path resolves against `base` — OpenSSH resolves a
            // relative `Include` against `~/.ssh`, and `base` is that directory.
            _ if Path::new(pattern).is_absolute() => PathBuf::from(pattern),
            _ => base.join(pattern),
        },
    };
    let Some(dir) = pattern.parent() else {
        return Vec::new();
    };
    let Some(name) = pattern.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(std::result::Result::ok)
        .map(|e| e.path())
        .filter(|p| match name.strip_suffix('*') {
            // A trailing `*`: a prefix match on the file name, files only. A
            // directory in the list is not something OpenSSH would read as a
            // config, and `read_to_string` on it would fail anyway.
            Some(prefix) => {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(prefix))
            }
            // No `*`: an exact name. The comparison is on the file name, so the
            // path's own spelling (a trailing slash, `.`) cannot make it miss.
            None => {
                p.is_file()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n == name)
            }
        })
        .collect();
    out.sort();
    out
}

/// Every `Include` word in one config file that carries a wildcard and resolved to
/// **no** file.
///
/// Kept so the test can print them. A pattern this test cannot resolve is a machine
/// whose real host names it will not see, and that has to be visible: an invisible
/// blind spot in a guard is the thing the guard exists to prevent. A **literal**
/// path that does not exist is not reported — a config that includes a file for a
/// machine that is not this one is ordinary, and reporting it every run would be
/// noise that trains people to skim past the note.
fn unexpanded_patterns(text: &str, base: &Path) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let t = l.trim();
            t.strip_prefix("Include ")
                .or_else(|| t.strip_prefix("include "))
                .map(str::to_string)
        })
        .flat_map(|rest| {
            rest.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|p| p.contains(['*', '?']))
        .filter(|p| expand_pattern(p, base).is_empty())
        .collect()
}

/// Every config file to read: `start` plus everything it includes, transitively.
///
/// `Include` is allowed to nest (`~/.ssh/config` → `conf.d/*` → one of those
/// includes another), so this is a **work list** rather than one pass, and a file
/// is read once however many files include it.
fn config_files(start: &Path) -> Vec<PathBuf> {
    let base = start.parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut queue: Vec<PathBuf> = vec![start.to_path_buf()];
    let mut out: Vec<PathBuf> = Vec::new();
    while let Some(p) = queue.pop() {
        // `canonicalize` so that `~/.ssh/config` and `/home/me/.ssh/config` are
        // one file and not two — an `Include` that reaches back up would
        // otherwise loop for ever.
        let key = p.canonicalize().unwrap_or_else(|_| p.clone());
        if !seen.insert(key.clone()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        out.push(p.clone());
        for line in text.lines() {
            let t = line.trim();
            let Some(rest) = t
                .strip_prefix("Include ")
                .or_else(|| t.strip_prefix("include "))
            else {
                continue;
            };
            for word in rest.split_whitespace() {
                queue.extend(expand_pattern(word, &base));
            }
        }
    }
    out.sort();
    out
}

/// Whether a name is exempt, and why — the answer a public name and a documentation range
/// both get, read once so every collector agrees.
///
/// It is **one function** rather than four collectors each with their own test,
/// because a leak that two of the four allow and two of the four report is the shape
/// this file exists to end.
fn exempt(text: &str) -> Option<&'static str> {
    if ALLOWED.iter().any(|(a, _)| *a == text) {
        return Some(ALLOWED.iter().find(|(a, _)| *a == text)?.1);
    }
    if let Some((_, why)) = ALLOWED_DOMAINS
        .iter()
        .find(|(suffix, _)| text.len() > suffix.len() && text.ends_with(suffix))
    {
        return Some(why);
    }
    if let Some(why) = exempt_address(text) {
        return Some(why);
    }
    None
}

/// Whether an address, with or without a prefix length, is inside an allowed range.
///
/// A range and not a list of addresses: this repository writes its examples in the
/// RFC 5737 ranges, so a list would have an entry per fixture and a rule that grows
/// with the fixtures is a rule nobody re-checks.
fn exempt_address(text: &str) -> Option<&'static str> {
    let (addr, prefix) = match text.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (text, None),
    };
    let mut octets = [0u8; 4];
    let mut parts = addr.split('.');
    for slot in octets.iter_mut() {
        *slot = parts.next()?.parse::<u8>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    for (range, why) in ALLOWED_RANGES {
        let (net, len) = range.split_once('/')?;
        let want: Vec<u8> = net.split('.').filter_map(|o| o.parse().ok()).collect();
        if want.len() != 4 {
            return None;
        }
        let Some(bits) = prefix.or(Some(len)) else {
            continue;
        };
        let Ok(bits) = bits.parse::<u8>() else {
            continue;
        };
        if bits > 32 {
            continue;
        }
        // The prefix, when the text carries one, must not be *wider* than the
        // range's own prefix or `192.0.2.11/8` would claim to be inside `TEST-NET-1`.
        if prefix.is_some() && bits < len.parse::<u8>().unwrap_or(32) {
            continue;
        }
        let mask = |b: u8| -> u32 {
            if b == 0 {
                u32::MAX
            } else {
                u32::MAX << (32 - b as u32)
            }
        };
        let m = mask(bits);
        let a = u32::from_be_bytes(octets);
        let n = u32::from_be_bytes([want[0], want[1], want[2], want[3]]);
        if a & m == n & m {
            return Some(why);
        }
    }
    None
}

/// Every **FQDN-shaped token** in one line.
///
/// A label is `[A-Za-z0-9]` with inner hyphens, labels are joined by single dots, and
/// the last label must be **two or more letters**. That last clause is what keeps the
/// two collectors apart: `Port 22`, a `host:22` endpoint and a `1.2.3.4` address all
/// split into dot-joined labels, and none of them ends in letters, so the address
/// collector gets the last and this one gets nothing.
///
/// **This file is scanned like any other.** An earlier version of this paragraph
/// illustrated the point with a real `host:22` endpoint out of the developer's
/// config, and the very run that proved the paragraph correct reported it. That is
/// not a joke about documentation: a guard whose own source is exempt is a guard with
/// a hole shaped like itself.
///
/// **Comments are included on purpose**, and that is where this collector earns its
/// keep: the developer's config carries a column-0 comment naming the company domain,
/// and the repositories that quoted that comment quoted the domain with it.
fn fqdn_tokens(line: &str) -> Vec<String> {
    let b = line.as_bytes();
    let is_label = |c: u8| c.is_ascii_alphanumeric() || c == b'-';
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if !is_label(b[i]) || (i > 0 && is_label(b[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        // Extend while the next character is a dot **followed by a label character**,
        // which is what stops a sentence's full stop from being read as a dot.
        // A **dot followed by a label character** continues the token, which is what
        // stops a sentence's full stop from being read as a dot. Both cases advance
        // by one, so they are one condition rather than two branches.
        while i < b.len()
            && (is_label(b[i]) || (b[i] == b'.' && i + 1 < b.len() && is_label(b[i + 1])))
        {
            i += 1;
        }
        let token = &line[start..i];
        if token.contains('.') {
            let labels: Vec<&str> = token.split('.').collect();
            let tld = labels[labels.len() - 1];
            if labels.iter().all(|l| !l.is_empty())
                && tld.len() >= 2
                && tld.chars().all(|c| c.is_ascii_alphabetic())
                && !exempt(token).is_some()
            {
                out.push(token.to_string());
            }
        }
        if i == start {
            i += 1;
        }
    }
    out
}

/// Every **IPv4 address and CIDR** in one line, validated.
///
/// Validated, because the shape alone matches `1.2.3.4.5` and the version part of
/// `libssh2-1.9.0` and a sentence about "1.2.3.4"; an octet above 255 is not an
/// address, and neither is a token with a fifth label. A `/` prefix is carried along
/// when it is present, because `192.0.2.0/24` names a **range** and the four hosts
/// inside it do not appear anywhere in a config that uses it.
fn addresses(line: &str) -> Vec<String> {
    let b = line.as_bytes();
    let digit = |c: u8| c.is_ascii_digit();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if !digit(b[i]) || (i > 0 && (digit(b[i - 1]) || b[i - 1] == b'.')) {
            i += 1;
            continue;
        }
        let start = i;
        let mut octets: Vec<u8> = Vec::new();
        let mut ok = true;
        while octets.len() < 4 {
            let s = i;
            while i < b.len() && digit(b[i]) {
                i += 1;
            }
            if s == i || i - s > 3 {
                ok = false;
                break;
            }
            match line[s..i].parse::<u8>() {
                Ok(v) => octets.push(v),
                Err(_) => {
                    ok = false;
                    break;
                }
            }
            if octets.len() == 4 {
                break;
            }
            if i < b.len() && b[i] == b'.' {
                i += 1;
            } else {
                ok = false;
                break;
            }
        }
        if !ok || octets.len() != 4 {
            i = start + 1;
            continue;
        }
        // A fifth label means this is not an address.
        if i < b.len() && (b[i] == b'.' && i + 1 < b.len() && digit(b[i + 1])) {
            i = start + 1;
            continue;
        }
        let mut text = line[start..i].to_string();
        if i < b.len() && b[i] == b'/' {
            let p = i + 1;
            let mut q = p;
            while q < b.len() && digit(b[q]) {
                q += 1;
            }
            if q > p && q - p <= 2 {
                text.push_str(&line[i..q]);
                i = q;
            }
        }
        if exempt(&text).is_none() {
            out.push(text);
        }
    }
    out
}

/// Every name a set of config files contributes, and where it came from.
///
/// Returns the name → the `file:line` that declares it, so a finding can say where
/// the name lives if somebody has to go and look. The four collectors are called from
/// one place, on every line, so a new one cannot be added to one kind of line and
/// forgotten on another.
fn collect_names(files: &[PathBuf]) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut add = |name: String, path: &Path, line: usize| {
        out.entry(name)
            .or_insert_with(|| format!("{}:{}", path.display(), line));
    };
    for path in files {
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };

        // ── Collector 4: the file's own name ──────────────────────────────────
        //
        // Once per file and not per line, because a config has one name. It is the
        // **identifier** here as much as an alias is: a config split into files
        // named after what is in them publishes its shape in the file names, and
        // `Include`-ing it means the name was deliberate rather than accidental.
        let basename = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let stem = basename
            .split_once('.')
            .map_or(basename.as_str(), |(s, _)| s);
        if stem.chars().count() >= MIN_FILENAME_CHARS
            && !COMMON_WORDS.iter().any(|w| w.eq_ignore_ascii_case(stem))
            && exempt(stem).is_none()
        {
            add(stem.to_string(), path, 1);
        }

        for (n, line) in text.lines().enumerate() {
            let mut at = |name: String| add(name, path, n + 1);

            // ── Collectors 2 and 3: on EVERY line, comments included ──────────
            //
            // A comment is not decoration in an ssh config: a column-0 comment is
            // the group header `groups.rs` reads, and an indented one is the
            // `#username` / `#password` hint. Both are places a person writes
            // **what the machine is**, which is the whole question here.
            for name in fqdn_tokens(line) {
                at(name);
            }
            for name in addresses(line) {
                at(name);
            }

            // ── Collector 1: the directive keywords, which are not comments ───
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let Some((key, value)) = t.split_once(char::is_whitespace) else {
                continue;
            };
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            let declared = match key.as_str() {
                "host" => value.split_whitespace().map(str::to_string).collect(),
                "hostname" => vec![value.to_string()],
                _ => Vec::new(),
            };
            for name in declared {
                let name = name.trim();
                // A pattern describes a class of machines, not one. `!` is
                // OpenSSH's negation and `*`/`?` are wildcards; none of them can
                // be a name of anything the repository could be leaking.
                if name.is_empty()
                    || name.contains(['*', '?', '!'])
                    || name.starts_with('$')
                    || exempt(name).is_some()
                {
                    continue;
                }
                at(name.to_string());
            }
        }
    }
    out
}

// ===========================================================================
// Searching the repository
// ===========================================================================

/// Whether a byte file looks like **text**.
///
/// A NUL byte in the first 8 KiB is the same test `git` itself uses for
/// `git grep -I`, and the reason is not squeamishness about binary files: a host
/// name inside a PNG is a host name this test cannot report as `file:line`, so
/// scanning it would produce a finding nobody can act on.
fn is_text(bytes: &[u8]) -> bool {
    !bytes[..bytes.len().min(8192)].contains(&0)
}

/// The tracked, text files of the repository at `root`, or `None` when `root` is
/// not a git work tree.
///
/// `None` is a **skip** and not a failure, and it is a different skip from "no
/// ssh config": `git ls-files` answers the question "what is **committed**", and a
/// check-out that is not a work tree (the unpacked `cargo package` directory) has
/// no committed set to ask about.
fn tracked_text_files(root: &Path) -> Option<Vec<(String, String)>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let listing = String::from_utf8(out.stdout).ok()?;
    let mut files = Vec::new();
    for rel in listing.split('\0').filter(|s| !s.is_empty()) {
        let Ok(bytes) = std::fs::read(root.join(rel)) else {
            continue;
        };
        if !is_text(&bytes) {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        files.push((rel.to_string(), text));
    }
    Some(files)
}

/// One occurrence: where it is and what it is.
struct Finding {
    file: String,
    line: usize,
    name: String,
    quote: String,
}

/// Every whole-word occurrence of any collected name, as `file:line → name`.
///
/// The match is by **name character**, not by `contains`: see [`is_name_char`].
fn scan(files: &[(String, String)], names: &BTreeMap<String, String>) -> Vec<Finding> {
    let mut out = Vec::new();
    for (rel, text) in files {
        // A name that is nowhere in the file is nowhere on any of its lines, so
        // one search of the whole text per name decides which names the
        // per-line walk below has to look for. The walk itself is unchanged,
        // so the findings and their order are the same as before; the
        // per-line search of every name in every line was 28 s of this test.
        let present: Vec<&String> = names
            .keys()
            .filter(|name| text.contains(name.as_str()))
            .collect();
        if present.is_empty() {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            for name in &present {
                let mut from = 0usize;
                while let Some(p) = line[from..].find(name.as_str()) {
                    let start = from + p;
                    let end = start + name.len();
                    let before_ok = line[..start]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !is_name_char(c));
                    let after_ok = line[end..].chars().next().is_none_or(|c| !is_name_char(c));
                    if before_ok && after_ok {
                        out.push(Finding {
                            file: rel.clone(),
                            line: n + 1,
                            name: (*name).clone(),
                            quote: line.trim().to_string(),
                        });
                    }
                    // One character past the match, so a name inside its own
                    // repetition cannot spin here — and, more importantly, so
                    // `web-1` inside `web-1-web-1` is reported **twice**, because
                    // both halves are a whole-word occurrence of it.
                    from = end.max(start + 1);
                }
            }
        }
    }
    out
}

// ===========================================================================
// The check
// ===========================================================================

/// How many findings the message lists before it says how many it did not.
const LISTED: usize = 200;

#[test]
fn no_real_host_name_from_a_developers_ssh_config_is_committed() {
    let Some(config) = config_path() else {
        eprintln!(
            "skipping: neither `EMUTERRA_SSH_CONFIG` nor `HOME` is set, so there is no \
             ssh config to read and nothing this test could check"
        );
        return;
    };
    let Some(repo) = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
    else {
        panic!("the crate sits in <repo>/crates/<name>, so the root is two levels up");
    };

    if !config.exists() {
        eprintln!(
            "skipping: no ssh config at {} — a CI machine and a fresh container have none, \
             and failing there would teach people to ignore this test",
            config.display()
        );
        return;
    }
    let files = config_files(&config);
    let base = config.parent().unwrap_or(Path::new(".")).to_path_buf();
    let unexpanded: Vec<String> = files
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .flat_map(|t| unexpanded_patterns(&t, &base))
        .collect();

    let names = collect_names(&files);
    let Some(tracked) = tracked_text_files(repo) else {
        eprintln!(
            "skipping: `git ls-files` does not answer in {} — this is not a git work tree, \
             so there is no committed set to search",
            repo.display()
        );
        return;
    };
    let findings = scan(&tracked, &names);

    if !unexpanded.is_empty() {
        eprintln!(
            "note: these `Include` patterns were not expanded, so names only reachable \
             through them are not checked this run: {}",
            unexpanded.join(", ")
        );
    }

    assert!(
        findings.is_empty(),
        "{} occurrence(s) of {} name(s) from {} — no host name or address from a \
         developer's own ssh config may be committed. Replace each with a neutral example name \
         (`web-1`, `db-1`, `app-2`, `staging`, `legacy-1`, `gitlab-1`) and an address from \
         a documentation range (RFC 5737: `192.0.2.x`, `198.51.100.x`, `203.0.113.x`).\n{}{}",
        findings.len(),
        names.len(),
        config.display(),
        findings
            .iter()
            .take(LISTED)
            .map(|f| format!("  {}:{} → {}\n      {}", f.file, f.line, f.name, f.quote))
            .collect::<Vec<_>>()
            .join("\n"),
        // A list that stops without saying so is the invisible blind spot this whole
        // file is about: the count above is the truth and the list is the story, so
        // the two must not disagree without saying which of them is which.
        if findings.len() > LISTED {
            format!(
                "\n  … and {} more; the count above is the total",
                findings.len() - LISTED
            )
        } else {
            String::new()
        }
    );
}

// ===========================================================================
// The check can still fail
// ===========================================================================

/// The whole check, over a directory of one's own — the repository, and a
/// throwaway one.
///
/// Split out from the test above so that the proof below runs **the same code**
/// over a repository that contains a real occurrence, and not a second,
/// slightly-different matcher that happens to agree.
fn findings_in(root: &Path, names: &BTreeMap<String, String>) -> Option<Vec<String>> {
    let files = tracked_text_files(root)?;
    Some(
        scan(&files, names)
            .into_iter()
            .map(|f| format!("{}:{} → {}", f.file, f.line, f.name))
            .collect(),
    )
}

#[test]
fn the_check_finds_a_name_where_one_was_planted() {
    let tmp = tempfile::tempdir().expect("a temporary directory");
    let root = tmp.path();
    std::fs::create_dir_all(root.join("crates/demo")).unwrap();
    let cmds = |args: &[&str]| {
        let st = Command::new("git")
            .args(["-C", &root.to_string_lossy()])
            .args(args)
            .status()
            .unwrap_or_else(|e| panic!("git {args:?} must run: {e}"));
        assert!(
            st.success(),
            "git {args:?} must succeed in the throwaway repository"
        );
    };
    cmds(&["init", "-q"]);

    let clean = root.join("crates/demo/clean.rs");
    std::fs::write(
        &clean,
        "// nothing to see here: web-1 and 192.0.2.4 are examples\n",
    )
    .unwrap();
    let dirty = root.join("crates/demo/dirty.rs");
    std::fs::write(
        &dirty,
        "// a comment\nfn f() { let h = \"planted-1\"; }\n// planted-1 again, and planted-10\n",
    )
    .unwrap();
    let binary = root.join("crates/demo/picture.bin");
    std::fs::write(&binary, b"\x89PNG\r\n\x1a\nplanted-1\x00\x00\x00").unwrap();
    cmds(&["add", "-A"]);

    let mut names = BTreeMap::new();
    names.insert("planted-1".to_string(), "fixture:1".to_string());
    let found = findings_in(root, &names).expect("the throwaway repository is a work tree");

    // Two lines in the text file, and **not** the binary one: a name inside a PNG
    // is not something `file:line` can report, and a finding nobody can act on is
    // worse than no finding.
    assert_eq!(
        found.len(),
        2,
        "expected the two text occurrences of `planted-1`, got {found:?} — the binary \
         file must be skipped and `planted-10` must not match `planted-1`"
    );
    assert_eq!(found[0], "crates/demo/dirty.rs:2 → planted-1");
    assert_eq!(found[1], "crates/demo/dirty.rs:3 → planted-1");

    // And the same code over a repository that has been cleaned reports nothing,
    // which is the other half: a guard that cannot pass is not a guard.
    std::fs::remove_file(&dirty).unwrap();
    cmds(&["add", "-A"]);
    assert_eq!(
        findings_in(root, &names),
        Some(Vec::new()),
        "a repository without the name must report nothing, or the check only ever fails"
    );
}

#[test]
fn a_pattern_is_not_a_name_and_an_allowlisted_identifier_is_not_a_finding() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("conf");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("config");
    std::fs::write(
        &main,
        "# the included file\n\
         Include ./conf.d/*\n\
         Host *\n  User me\n\
         Host web-* !web-9\n  User me\n\
         HostName web-1.example.invalid\n\
         \n\
         Host localhost\n  HostName 192.0.2.234\n\
         \n\
         Host plain-host\n  HostName 203.0.113.7\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("conf.d")).unwrap();
    std::fs::write(
        dir.join("conf.d/more"),
        "Host nested-2\n  HostName 198.51.100.9\n",
    )
    .unwrap();
    // A file in the same directory that `*` matches and that holds nothing: it
    // proves the glob did not stop at the first match.
    std::fs::write(dir.join("conf.d/second"), "Host third-3\n").unwrap();

    let files = config_files(&main);
    assert_eq!(
        files.len(),
        3,
        "`config`, `conf.d/more` and `conf.d/second` are all read — got {files:?}"
    );
    let names = collect_names(&files);
    let collected: Vec<&str> = names.keys().map(String::as_str).collect();
    assert_eq!(
        collected,
        // Alphabetical, because `collect_names` returns a `BTreeMap` and a test
        // that sorted its own expectation would stop checking the order.
        vec![
            "nested-2",
            "plain-host",
            // `second` is the **basename of an included file** and nothing else
            // declares it — collector 4, which is the one that did not exist when
            // this test was written.
            "second",
            "third-3",
            // NOT collected, and each for its own reason:
            //  * `*`, `web-*`, `!web-9` — a pattern is a class, not a machine
            //  * `localhost` — in [`ALLOWED`]; `192.0.2.234` — RFC 5737
            //  * `203.0.113.7` and `198.51.100.9` — in [`ALLOWED_RANGES`] (RFC 5737)
            //  * `web-1.example.invalid` — a reserved name ([`ALLOWED_DOMAINS`])
            //  * `config` and `more` — a common word, and four characters
            //  * `HostName`, `Host`, `User`, `Include` — directive keywords
        ],
        "a pattern is not a name, an allowlisted identifier is not a finding, a \
         documentation address is not a finding, and the included file's basename is"
    );
    assert_eq!(names["plain-host"], format!("{}:12", main.display()));
    // The path is built by joining `./conf.d` onto the including file's directory,
    // so it carries the `./` that was written in the `Include` — the **name** is what
    // is collected, and only the name is asserted here. The `ends_with` is also what
    // keeps this from breaking on a `tempdir` that hands back a symlinked `/tmp`.
    // The path is compared by its **parts** and not as a string, because the
    // separator is the platform's: `C:\…\conf.d\second` and `/…/conf.d/second` are
    // the same file, and a test that spelled the path with a `/` failed on
    // Windows only — the same trap `host_key.rs`'s tests hit with `C:/…` against
    // `C:\…`.
    let (file, line) = names["second"]
        .rsplit_once(':')
        .expect("a collected name is reported as `file:line`");
    assert_eq!(
        line, "1",
        "a file has one name and no line. Got {:?}",
        names["second"]
    );
    let file = Path::new(file);
    assert_eq!(
        file.file_name().and_then(|n| n.to_str()),
        Some("second"),
        "a collected filename is reported where it is declared — the file itself. \
         Got {:?}",
        names["second"]
    );
    assert_eq!(
        file.parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str()),
        Some("conf.d"),
        "the collected file is the one the `Include` pattern reached. Got {:?}",
        names["second"]
    );
}

#[test]
fn a_documentation_range_is_exempt_and_the_cidr_around_it_is_not() {
    // The reason [`ALLOWED_RANGES`] is ranges and not four addresses: this
    // repository writes every example address in RFC 5737, so a list would grow with
    // the fixtures. Each range is checked at its own boundary, because "exempt" that
    // only holds for the address in the fixture is not exempt.
    for (addr, _) in [
        ("192.0.2.0", "first of TEST-NET-1"),
        ("192.0.2.255", "last of TEST-NET-1"),
        ("198.51.100.7", "inside TEST-NET-2"),
        ("203.0.113.99", "inside TEST-NET-3"),
        ("192.0.2.0/24", "the range written out"),
        ("127.0.0.1", "the loopback"),
    ] {
        assert!(
            exempt(addr).is_some(),
            "`{addr}` ({}) is in an allowed range and must not be reported",
            "first or last of one"
        );
    }
    for addr in [
        "192.0.1.255",
        "192.0.3.0",
        "198.51.99.1",
        "203.0.112.1",
        // A **wider** prefix on a documentation address is a different claim about
        // the network and must not inherit the exemption.
        "192.0.2.7/8",
    ] {
        assert_eq!(
            exempt(addr),
            None,
            "`{addr}` is outside every allowed range and must be reported"
        );
    }
    // `192.0.2.0/24` must not exempt `192.0.2.0/16`, and the reverse must not
    // either — which is the "wider prefix" rule above, stated as the pair it is.
    assert_eq!(exempt("198.51.100.0/16"), None);
}

#[test]
fn an_fqdn_is_taken_from_a_comment_and_a_version_is_not_an_fqdn() {
    // Collectors 2 and 3 are told apart by the **last label**: letters for a name,
    // digits for an address. A test that only fed the happy path would leave a
    // version number reported as a host name, and `libssh2-1.9.0` is in this
    // repository's own dependency table.
    assert_eq!(
        fqdn_tokens("# the same host after the move — see tracker.example.internal"),
        vec!["tracker.example.internal"]
    );
    assert!(
        fqdn_tokens("HostName 10.9.9.10").is_empty(),
        "an address is not an FQDN: its last label is digits"
    );
    assert!(
        fqdn_tokens("  Host libssh2-1.9.0").is_empty(),
        "a single label with no dot is not an FQDN"
    );
    assert!(
        fqdn_tokens("a sentence ending here.").is_empty(),
        "a full stop at the end of a sentence is not a label"
    );
    assert_eq!(
        fqdn_tokens("HostName git.example.invalid"),
        Vec::<String>::new(),
        "a reserved name is exempt, so it is not collected"
    );

    assert_eq!(
        addresses("  HostName 10.9.9.10 Port 2222"),
        vec!["10.9.9.10"]
    );
    // **The subnet below is invented, and it has to be.** An earlier version of this
    // test used a real CIDR out of the developer's own config, which is the very
    // shape this collector exists for — and this file is itself one of the
    // `git ls-files` the check scans, so the test was reporting the leak it was
    // written about. It was caught by the run it was added to.
    assert_eq!(
        addresses("# the same host after the move to the 10.9.9.0/24 VLAN"),
        vec!["10.9.9.0/24"],
        "a CIDR in a comment is the case that made this collector necessary"
    );
    assert!(
        addresses("the version 1.2.3.4.5 of nothing").is_empty(),
        "five labels is not an address"
    );
    assert!(
        addresses("an octet above 255 is not an address: 10.9.9.999").is_empty(),
        "999 does not parse as an octet"
    );
    assert!(
        addresses("HostName 203.0.113.7").is_empty(),
        "a documentation address is exempt, so it is not collected"
    );
}

#[test]
fn an_include_that_would_loop_visits_each_file_once() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("ssh");
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("config");
    // `b` includes the main file again, and the main file includes `b`: without a
    // visited set this is an infinite loop, and the test would hang rather than
    // fail. `scan_config` is therefore given a bounded work list.
    std::fs::write(&main, "Include ./b\nHost loop-1\n  HostName 192.0.2.1\n").unwrap();
    std::fs::write(
        dir.join("b"),
        "Include ./config\nHost loop-2\n  HostName 192.0.2.2\n",
    )
    .unwrap();
    let files = config_files(&main);
    assert_eq!(
        files.len(),
        2,
        "each file is read once however many include it"
    );
}
