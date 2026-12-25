//! **The ssh config's problems, collected once for two callers.**
//!
//! `emt validate` has always printed every [`Diagnostic`] the parser found,
//! and the window's *SSH config diagnostics* panel has to print **the same**
//! problems. Two collectors would be two answers to "what is wrong with my
//! config", and the two would drift the moment a diagnostic grew a field — so
//! the collection lives **here**, and the window and the command line call it.
//!
//! ## Why this crate
//!
//! Because it is the crate both of them already depend on: the CLI reads its
//! settings with it and the window reads its settings with it, and it already
//! depends on `emuterra-sshconf` (the parser). A crate of its own would have
//! been a new edge in two manifests for a module of two hundred lines.
//!
//! ## What the collection is
//!
//! *every* diagnostic of the config **and of the files it includes** — not the
//! ones a single alias's resolution sees. The source is `scan_all`, which walks
//! every block with that block's context; the diagnostics of an included file
//! are found there, and a collector that read only the main file would miss the
//! very faults an `Include` is prone to.
//!
//! ## The order
//!
//! By file, then by line, then deduplicated — the order the command has always
//! printed them in, and the order a person reads them in. The command's output
//! is a **contract**, so the order is part of it and a test pins the bytes.

use std::path::{Path, PathBuf};

use emuterra_sshconf::{Diagnostic, ParsedConfig};

/// One problem in the config, as the two callers see it.
///
/// The parser's [`Diagnostic`] has a shape per variant — a cycle has no line, a
/// bad value has a directive and an expectation — and every caller would
/// otherwise have to match on the nine variants to say three things about it:
/// **where** it is, **what kind** it is and **what** it says. That match is
/// here, once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The file the problem is in.
    pub file: PathBuf,
    /// The line the problem is on, when it is known.
    ///
    /// `None` when it is **really** unknown — a cycle and a depth describe a
    /// whole file, and an unreadable file has no line at all. `Some(0)` would
    /// be a lie: line 0 is not a line of the file.
    pub line: Option<usize>,
    /// The kind, in the words the JSON contract uses: `unknown-directive`,
    /// `missing-include`, `include-cycle`, …
    pub kind: &'static str,
    /// The sentence: what is wrong, in words.
    pub message: String,
}

impl Finding {
    /// Where the problem is, as `file:line`.
    ///
    /// The file alone when the line is unknown — a `file:` with nothing after
    /// it would be a pointer to a place that does not exist.
    pub fn location(&self) -> String {
        match self.line {
            Some(line) => format!("{}:{}", self.file.display(), line),
            None => self.file.display().to_string(),
        }
    }

    /// The short form a **tooltip** says: `line N: sentence` (the file is the
    /// tree row's own host's, and the row says which host).
    pub fn brief(&self) -> String {
        match self.line {
            Some(line) => format!("line {line}: {}", self.message),
            None => self.message.clone(),
        }
    }

    /// The row a person reads: `file:line — sentence`.
    ///
    /// The two halves are the list row's **label** and **detail**, and the
    /// panel's own projection joins them with an em dash — so the row and this
    /// string are the same sentence.
    pub fn sentence(&self) -> String {
        format!("{} — {}", self.location(), self.message)
    }

    /// The JSON object the command's `--json` output carries.
    ///
    /// The **same four keys** and the **same values** the command has always
    /// printed, so a script that reads `emt validate --json` sees exactly
    /// what it saw before the collection moved.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "file": self.file.display().to_string(),
            "line": self.line,
            "kind": self.kind,
            "message": self.message,
        })
    }
}

/// Everything the report holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigReport {
    /// The config that was read.
    pub path: PathBuf,
    /// How many files were read — the main one and the ones it includes.
    pub files: usize,
    /// How many `Host` blocks were found.
    pub hosts: usize,
    /// The problems, in the order they are printed in.
    pub findings: Vec<Finding>,
    /// The **host aliases** each finding belongs to, parallel to
    /// [`findings`](Self::findings).
    ///
    /// A finding whose line stands inside a `Host` block belongs to that block's
    /// concrete aliases; a finding in the file's header, in a `Match` block or
    /// without a line belongs to **no** host and its list is empty.
    pub finding_hosts: Vec<Vec<String>>,
}

impl ConfigReport {
    /// How many problems there are.
    pub fn problem_count(&self) -> usize {
        self.findings.len()
    }

    /// Whether the config is clean.
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// The problems of every host, by alias: each entry is the sentence a
    /// tooltip says (`line N: what is wrong`).
    ///
    /// The window marks a tree row with it and the Diagnostics page lists the
    /// host with each problem; both ask this one function.
    pub fn host_problems(&self) -> std::collections::BTreeMap<String, Vec<String>> {
        let mut out: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (finding, aliases) in self.findings.iter().zip(&self.finding_hosts) {
            for alias in aliases {
                out.entry(alias.clone()).or_default().push(finding.brief());
            }
        }
        out
    }
}

/// Which hosts each finding belongs to — one list per finding, in the findings' order.
///
/// The files are read again and only their block openings are kept: a block
/// runs from its `Host`/`Match` line to the next one **of the same file**, so a
/// finding belongs to the nearest opening at or above its line, and it belongs
/// to a host only when that opening is a `Host` line.
///
/// `main` is the file `parsed` was read from, and it is **not read again**: a
/// caller that has the config in hand has already paid for it. The other files
/// of the list are the includes, and they are read one by one because the
/// stream of the main file says nothing about where an included block opens.
fn hosts_of_findings(
    files: &[PathBuf],
    findings: &[Finding],
    main: Option<(&Path, &ParsedConfig)>,
) -> Vec<Vec<String>> {
    use emuterra_sshconf::parser::Item;
    let mut starts: std::collections::BTreeMap<PathBuf, Vec<(usize, Vec<String>)>> =
        Default::default();
    for path in files {
        let parsed_of_file: std::borrow::Cow<'_, ParsedConfig> = match main {
            Some((at, cfg)) if at == path => std::borrow::Cow::Borrowed(cfg),
            _ => std::borrow::Cow::Owned(emuterra_sshconf::IncludeLoader::parse(path).0),
        };
        for item in &parsed_of_file.stream {
            match item {
                Item::HostBegin {
                    patterns,
                    line,
                    file,
                    ..
                } => starts.entry(file.clone()).or_default().push((
                    *line as usize,
                    patterns
                        .iter()
                        .filter(|p| emuterra_sshconf::is_concrete_alias(p))
                        .cloned()
                        .collect(),
                )),
                Item::MatchBegin { line, file, .. } => starts
                    .entry(file.clone())
                    .or_default()
                    .push((*line as usize, Vec::new())),
                _ => {}
            }
        }
    }
    findings
        .iter()
        .map(|f| {
            let Some(line) = f.line else {
                return Vec::new();
            };
            starts
                .get(&f.file)
                .and_then(|list| list.iter().rfind(|(start, _)| *start <= line))
                .map(|(_, aliases)| aliases.clone())
                .unwrap_or_default()
        })
        .collect()
}

/// Reads the config at `path` and collects **every** problem in it and in the
/// files it includes.
///
/// The reading is the parser's own: the file is parsed, and then `scan_all`
/// walks every block with that block's context — which is what resolves the
/// `Include` directives and therefore what finds the faults of the included
/// files. A collector that read only the main file would report a config as
/// clean while one of its includes was missing.
///
/// The `ssh_dir` — the directory the `Include` patterns are resolved against —
/// is the config's own directory, which is what `emt validate` has always
/// used.
pub fn collect(path: &Path) -> ConfigReport {
    let dir = path.parent().unwrap_or(path).to_path_buf();
    let opts = emuterra_sshconf::ResolveOpts::new(dir);
    let (cfg, _files) = emuterra_sshconf::IncludeLoader::parse(path);
    collect_with(path, &cfg, &opts)
}

/// The same report, from the config **the caller has already parsed**.
///
/// ## Why this exists
///
/// Because `collect` is a reader, and a reader that is handed a file it has
/// just read parses it a second time: `emt show` parses the config for its
/// own rows, the host browser parses it for the tree, and the browser asks this
/// function for the hosts with faults — **three** readings of one file for one
/// command, on a 200-host config the bulk of the row `cli_show_warm` measures.
/// One parse, and the answer to "which block is this finding in" comes from the
/// stream that is already in hand.
///
/// `opts` is the caller's own — the same `ssh_dir` the parse was made against,
/// or the report is a report about a different file than the one in hand.
pub fn collect_with(
    path: &Path,
    cfg: &ParsedConfig,
    opts: &emuterra_sshconf::ResolveOpts,
) -> ConfigReport {
    let scan = cfg.scan_all(opts);
    collect_from_scan(path, cfg, &scan)
}

/// The same report, from the scan **the caller has already made**.
///
/// ## Why this exists
///
/// Because a walk of the config is a walk of the config: the caller that has
/// the scan in hand — the host browser, which walks the config to list its
/// hosts — asked this function for the hosts with faults, and the answer came
/// from a **second** walk of the same file. The scan is the same walk, and the
/// report is built from it.
///
/// The findings are the same findings and the hosts are the same hosts: the
/// scan holds the diagnostics and the files, and the block openings come from
/// the parsed config that is in hand.
pub fn collect_from_scan(
    path: &Path,
    cfg: &ParsedConfig,
    scan: &emuterra_sshconf::ScanReport,
) -> ConfigReport {
    let mut diagnostics = scan.diagnostics.clone();
    // The diagnostics from the included files carry their own `file`, because
    // the parser already separates them.
    diagnostics.sort_by_key(|d| (file_of(d), line_of(d)));
    diagnostics.dedup();

    let findings: Vec<Finding> = diagnostics.iter().map(describe).collect();
    let mut files = scan.files.clone();
    if !files.iter().any(|f| f == path) {
        files.push(path.to_path_buf());
    }
    let finding_hosts = hosts_of_findings(&files, &findings, Some((path, cfg)));
    ConfigReport {
        path: path.to_path_buf(),
        files: scan.files.len(),
        hosts: scan.hosts.len(),
        findings,
        finding_hosts,
    }
}

/// The one description of a diagnostic.
///
/// Nine variants, three facts: **where** it is, **what kind** it is and **what**
/// it says. Every caller asks this function and none of them matches on the
/// variants itself.
pub fn describe(d: &Diagnostic) -> Finding {
    Finding {
        file: file_of(d),
        line: line_of(d),
        kind: kind_of(d),
        message: message_of(d),
    }
}

/// The file the diagnostic is in.
fn file_of(d: &Diagnostic) -> PathBuf {
    match d {
        Diagnostic::UnterminatedQuote { file, .. }
        | Diagnostic::UnknownDirective { file, .. }
        | Diagnostic::BadValue { file, .. }
        | Diagnostic::EmptyPattern { file, .. } => file.clone(),
        Diagnostic::MissingInclude { file, .. } => file.clone(),
        Diagnostic::IncludeCycle { path } | Diagnostic::IncludeDepth { path, .. } => path.clone(),
        Diagnostic::UnsupportedMatch { file, .. } => file.clone(),
        Diagnostic::UnreadableFile { path, .. } => path.clone(),
        Diagnostic::UnsupportedAuthMethod { file, .. } => file.clone(),
    }
}

/// The line the diagnostic arose on.
///
/// `None` when it is **really unknown** — and then the JSON carries `null`. The
/// missing value used to be `0` and the file was literally `"Match"`: `line: 0`
/// in the JSON output looks like the first row of the file, and `"Match"` like a
/// file name. For a script that opens the file and jumps to the line that is a
/// pointer to the wrong place, which is worse than leaving out the field.
fn line_of(d: &Diagnostic) -> Option<usize> {
    let line = match d {
        Diagnostic::UnterminatedQuote { line, .. }
        | Diagnostic::UnknownDirective { line, .. }
        | Diagnostic::BadValue { line, .. }
        | Diagnostic::EmptyPattern { line, .. }
        | Diagnostic::MissingInclude { line, .. }
        | Diagnostic::UnsupportedMatch { line, .. }
        | Diagnostic::UnsupportedAuthMethod { line, .. } => *line,
        // A cycle and a depth describe the **whole file**, not one directive,
        // and IncludeDepth is a limit crossed in one of the including files.
        Diagnostic::IncludeCycle { .. } | Diagnostic::IncludeDepth { .. } => return None,
        Diagnostic::UnreadableFile { .. } => return None,
    };
    // 0 is reserved for "unknown" in the internal representation, but the output
    // has to be `null` and not `0` — otherwise it cannot be told apart from `0`.
    (line > 0).then_some(line as usize)
}

/// The kind, in the words the JSON contract uses.
fn kind_of(d: &Diagnostic) -> &'static str {
    match d {
        Diagnostic::UnterminatedQuote { .. } => "unterminated-quote",
        Diagnostic::UnknownDirective { .. } => "unknown-directive",
        Diagnostic::BadValue { .. } => "bad-value",
        Diagnostic::MissingInclude { .. } => "missing-include",
        Diagnostic::IncludeCycle { .. } => "include-cycle",
        // It must not share `kind` with `include-cycle`: crossing the depth limit
        // and a cycle have different causes and different fixes.
        Diagnostic::IncludeDepth { .. } => "include-depth",
        Diagnostic::UnsupportedMatch { .. } => "unsupported-match",
        Diagnostic::UnreadableFile { .. } => "unreadable-file",
        Diagnostic::EmptyPattern { .. } => "empty-pattern",
        Diagnostic::UnsupportedAuthMethod { .. } => "unsupported-auth-method",
    }
}

/// The sentence: what is wrong, in words.
fn message_of(d: &Diagnostic) -> String {
    match d {
        Diagnostic::UnknownDirective { name, .. } => format!("unknown directive `{name}`"),
        Diagnostic::BadValue {
            directive,
            value,
            expected,
            ..
        } => format!("`{directive} = {value}` must be {expected}"),
        Diagnostic::MissingInclude { pattern, .. } => {
            format!("include target not found: {pattern}")
        }
        Diagnostic::IncludeCycle { path } => format!("include cycle at {}", path.display()),
        Diagnostic::IncludeDepth { path, limit } => {
            format!("include nesting deeper than {limit} at {}", path.display())
        }
        Diagnostic::UnsupportedMatch { condition, .. } => {
            format!("match condition ignored: {condition}")
        }
        Diagnostic::UnreadableFile { path, error } => {
            format!("cannot read {}: {error}", path.display())
        }
        Diagnostic::UnterminatedQuote { .. } => "unterminated quote".into(),
        Diagnostic::EmptyPattern { .. } => "`Host` line has no pattern".into(),
        // The sentence is the sshconf crate's own — the one place that knows
        // what a method this build does not implement is called.
        Diagnostic::UnsupportedAuthMethod { method, .. } => {
            emuterra_sshconf::unsupported::unsupported_auth_sentence(method)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config with one fault of a kind, written to a temporary directory.
    fn fixture(body: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(&path, body).unwrap();
        (dir, path)
    }

    #[test]
    fn a_clean_config_has_no_findings() {
        let (_d, path) = fixture("Host web-1\n    HostName 192.0.2.10\n");
        let report = collect(&path);
        assert!(report.is_clean(), "{:?}", report.findings);
        assert_eq!(report.problem_count(), 0);
    }

    #[test]
    fn an_unknown_directive_is_a_finding_with_its_line() {
        let (_d, path) = fixture("Host web-1\n    Frobnicate yes\n");
        let report = collect(&path);
        assert_eq!(report.findings.len(), 1, "{:?}", report.findings);
        let f = &report.findings[0];
        assert_eq!(f.kind, "unknown-directive");
        assert_eq!(f.line, Some(2));
        assert!(f.message.contains("Frobnicate"), "{}", f.message);
    }

    #[test]
    fn the_findings_are_sorted_by_file_and_line() {
        let (_d, path) = fixture("Host web-1\n    Frobnicate yes\n\nHost db-1\n    Blah blah\n");
        let report = collect(&path);
        let lines: Vec<Option<usize>> = report.findings.iter().map(|f| f.line).collect();
        let mut sorted = lines.clone();
        sorted.sort();
        assert_eq!(lines, sorted, "{lines:?}");
    }

    #[test]
    fn the_location_of_a_finding_without_a_line_is_the_file_alone() {
        let f = Finding {
            file: PathBuf::from("/tmp/x/config"),
            line: None,
            kind: "include-cycle",
            message: "include cycle".into(),
        };
        assert_eq!(f.location(), "/tmp/x/config");
        let f = Finding { line: Some(7), ..f };
        assert_eq!(f.location(), "/tmp/x/config:7");
    }

    #[test]
    fn a_problem_belongs_to_the_host_block_that_contains_its_line() {
        let (_d, path) = fixture(
            "Host web-1\n    HostName 192.0.2.10\n\nHost db-1 db-2\n    Frobnicate yes\n    Port abc\n\nHost app-1\n    User x\n",
        );
        let report = collect(&path);
        let by_host = report.host_problems();
        assert_eq!(report.findings.len(), 2, "{:?}", report.findings);
        assert_eq!(
            by_host.keys().map(String::as_str).collect::<Vec<_>>(),
            ["db-1", "db-2"],
            "{by_host:?}"
        );
        assert_eq!(by_host["db-1"].len(), 2);
        assert!(
            by_host["db-1"][0].starts_with("line 5:"),
            "{:?}",
            by_host["db-1"]
        );
    }

    #[test]
    fn a_problem_in_a_match_block_or_the_header_belongs_to_no_host() {
        let (_d, path) =
            fixture("Frobnicate yes\nHost web-1\n    User x\nMatch host zz\n    Blah blah\n");
        let report = collect(&path);
        assert_eq!(report.findings.len(), 2, "{:?}", report.findings);
        assert!(
            report.host_problems().is_empty(),
            "{:?}",
            report.host_problems()
        );
    }

    #[test]
    fn a_problem_in_an_included_file_belongs_to_the_host_there() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("config");
        std::fs::write(&main, "Include extra\nHost web-1\n    User x\n").unwrap();
        std::fs::write(dir.path().join("extra"), "Host inc-1\n    Frobnicate yes\n").unwrap();
        let report = collect(&main);
        let by_host = report.host_problems();
        assert_eq!(
            by_host.keys().map(String::as_str).collect::<Vec<_>>(),
            ["inc-1"],
            "{:?} {by_host:?}",
            report.findings
        );
    }
}
