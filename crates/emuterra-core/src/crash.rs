//! The **crash file** and the **telemetry position**.
//!
//! ## What this is
//!
//! A panic hook that writes a file a person can **send to somebody else**:
//!
//! ```text
//! <data>/crashes/20261022-134501.txt
//! ```
//!
//! It holds the version, the commit, the operating system, the panic's own
//! message, the place it happened and the backtrace — and **nothing else**.
//! In particular it holds **no terminal content** (what the person was looking
//! at) and **no setting's value** (what the person configured): a crash report
//! is a **fact about the crash**, not a transcript of the session.
//!
//! ## The four rules, and why each of them is a rule
//!
//! 1. **A report holds no home path and no host**. The report is a file a
//!    person sends to somebody else, so the person's directory and the names
//!    of the machines they connect to must not be in it. The rule is
//!    [`Redactor`], and the proof is a test **over the bytes** of a written
//!    file — not a claim in a comment.
//! 2. **Nothing is sent by default.** The crash file is **written**, and
//!    sending it is a **separate, explicit act**. A program that sends by
//!    itself is a program that phones home, and there is no endpoint in this
//!    build at all: "send" opens a **draft**.
//! 3. **A report is shown before it is sent.** The person sees exactly what
//!    would leave the machine. [`SendPlan`] has **no** arm that means "sent":
//!    the type itself is the proof, and the plan for `ask` carries the report
//!    that is shown.
//! 4. **The position is stated, not implied.** `telemetry.enabled` is `false`
//!    and `telemetry.crash_reports` is `off`, and the module has **no network
//!    code in it at all** — a test reads the source and says so.
//!
//! ## Why this crate and not the window
//!
//! Because the window owns no settings and no paths: the **directory** and the
//! **policy** are the caller's, and the rules are here so that the window and
//! the command line cannot disagree about them. The crate has no window and no
//! GPU, which is exactly what a crash reporter should not have.
//!
//! ## The redaction, and why it is a list and not a pattern
//!
//! The home directory is known to everybody (`home_dir()`), and an **address**
//! is recognised by its own shape — four octets, or eight groups. A **host
//! name** has no shape: `web-1` is a name the person chose. So the names come
//! from the places the program already knows them — the ssh config's aliases
//! and host names, and the aliases of the session that is running — and the
//! redactor hides every one of them.
//!
//! The names are read from the config **when the report is written**, and not
//! when the program starts: a program that parses the config on every start
//! to be ready for a crash pays for the crash on every run.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use emuterra_session::Settings;

/// The **facts about the build** a report carries.
///
/// They are **arguments** and not values read from the environment here: the
/// commit and the build date are produced by the front-end's own `build.rs`,
/// and this crate must not read a clock or an environment variable of its
/// own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildInfo {
    /// The product's version.
    pub version: String,
    /// The commit the program was built from, or `unknown`.
    pub git_sha: String,
    /// The operating system and the architecture.
    pub os: String,
}

impl BuildInfo {
    /// The build facts, from what the caller knows.
    ///
    /// The two values are the ones the front-end's `build.rs` produced; a build
    /// without them says `unknown`, which is honest and is not a fault.
    pub fn new(version: &str, git_sha: &str) -> Self {
        BuildInfo {
            version: version.to_string(),
            git_sha: git_sha.to_string(),
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        }
    }
}

/// The placeholder that replaces a host name or an address.
///
/// It is **not** an empty string and **not** a star: a report that says
/// `«host»` tells the reader that something was there, and a report that
/// says nothing looks like a report about a machine with no hosts.
pub const REDACTED: &str = "«host»";

/// The **redactor**: the rules that keep a report free of the person's data.
///
/// ## The rules, in the order they are applied
///
/// 1. the **home directory** becomes `~` — and every path under it becomes
///    `~/…`, because the prefix is what is replaced;
/// 2. every **known name** — an alias, a host name, an address the program
///    knows — becomes `«host»`, the **longest** name first, so that a name
///    that is a prefix of another one does not leave the rest of it behind;
/// 3. an **address** that nothing else claimed — an IPv4 literal, an IPv6
///    literal — becomes `«host»` as well.
///
/// ## Why the names are a list
///
/// Because a host name has no shape. `web-1` is a name the person chose, and
/// the only way to know it is to be told. The program is told: the ssh config
/// names it, and the session that is running names it.
#[derive(Debug, Clone, Default)]
pub struct Redactor {
    /// The person's home directory, as a string.
    home: Option<String>,
    /// The names the program knows: aliases, host names, addresses.
    names: Vec<String>,
    /// A file whose host names are read **when a report is written**.
    ///
    /// The ssh config, and not the bookmarks: the config is the file every
    /// session's name comes from, and reading it **late** means a program that
    /// never crashes never parses it.
    config: Option<PathBuf>,
}

impl Redactor {
    /// A redactor that knows the person's home directory.
    ///
    /// The home comes from `emuterra_sshconf::home_dir` and **not** from
    /// `HOME`: `HOME` does not exist on Windows, and the two places in this
    /// repository that read it were both defects.
    pub fn new() -> Self {
        Redactor {
            home: emuterra_sshconf::home_dir().map(|p| p.to_string_lossy().into_owned()),
            names: Vec::new(),
            config: None,
        }
    }

    /// A redactor that knows a home directory of its own.
    ///
    /// An **argument** and not the environment, because a test must be able to
    /// say what the home is — and because a program that runs beside somebody
    /// else's home (a portable copy on a stick) has a different one.
    pub fn with_home(home: impl Into<PathBuf>) -> Self {
        Redactor {
            home: Some(home.into().to_string_lossy().into_owned()),
            names: Vec::new(),
            config: None,
        }
    }

    /// Hide one more name.
    ///
    /// A name shorter than three characters is **ignored**: a two-letter name
    /// would replace half of every word in the report, and a report nobody can
    /// read is not a report.
    pub fn hide(&mut self, name: impl Into<String>) {
        let name = name.into();
        let name = name.trim();
        if name.len() < 3 || name.contains(char::is_whitespace) {
            return;
        }
        if !self.names.iter().any(|n| n == name) {
            self.names.push(name.to_string());
        }
    }

    /// Hide every host name the ssh config names.
    ///
    /// The file is read **when a report is written** and not now, so that a
    /// program that never crashes never parses it.
    pub fn hide_configured_hosts(&mut self, config: impl Into<PathBuf>) {
        self.config = Some(config.into());
    }

    /// The names to hide: the ones given and the ones the config names.
    fn names(&self) -> Vec<String> {
        let mut names = self.names.clone();
        if let Some(config) = &self.config {
            names.extend(host_names_in(config));
        }
        // The **longest** first: `web-1.example.com` has to go before
        // `web-1`, or the shorter one would leave `«host».example.com` — half
        // of the name the report was supposed to hide.
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        names.dedup();
        names
    }

    /// The text, with everything that must not leave the machine removed.
    pub fn redact(&self, text: &str) -> String {
        let mut out = text.to_string();
        if let Some(home) = &self.home {
            out = out.replace(home.as_str(), "~");
            // The Windows spelling of the same directory: a path in a backtrace
            // is written the way the platform writes it.
            let windows = home.replace('/', "\\");
            if windows != *home {
                out = out.replace(windows.as_str(), "~");
            }
        }
        for name in self.names() {
            out = out.replace(name.as_str(), REDACTED);
        }
        redact_credentials(&redact_addresses(&out))
    }
}

/// The placeholder for a credential value found by shape.
pub const REDACTED_SECRET: &str = "«secret»";

/// Removes values that look like credentials: the value after `password=`,
/// `passphrase:`, `token=`, `secret=`, `api_key=` (any case, an optional
/// quote or space around the separator), and bare `sk-…` / `Bearer …`
/// tokens. A panic message built with `{:?}` of a struct that holds a plain
/// `String` credential is caught by shape, not only by the registered names.
pub fn redact_credentials(text: &str) -> String {
    const KEYS: [&str; 7] = [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "token",
        "api_key",
        "apikey",
    ];
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if !text.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &lower[i..];
        let key = KEYS.iter().find(|k| rest.starts_with(**k));
        let bearer = rest.starts_with("bearer ");
        let sk = rest.starts_with("sk-") && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        if let Some(key) = key {
            let mut j = i + key.len();
            while j < text.len() && matches!(bytes[j], b'\"' | b'\'' | b' ') {
                j += 1;
            }
            if j < text.len() && matches!(bytes[j], b'=' | b':') {
                j += 1;
                while j < text.len() && matches!(bytes[j], b'\"' | b'\'' | b' ') {
                    j += 1;
                }
                let mut end = j;
                while end < text.len()
                    && !matches!(
                        bytes[end],
                        b' ' | b'\n' | b'\r' | b'\t' | b'"' | b'\'' | b',' | b';' | b'}' | b')'
                    )
                {
                    end += 1;
                }
                if end > j {
                    out.push_str(&text[i..j]);
                    out.push_str(REDACTED_SECRET);
                    i = end;
                    continue;
                }
            }
        } else if bearer || sk {
            let start = if bearer { i + 7 } else { i };
            let mut end = start;
            while end < text.len()
                && !bytes[end].is_ascii_whitespace()
                && !matches!(bytes[end], b'\"' | b'\'')
            {
                end += 1;
            }
            if end - start >= 8 {
                out.push_str(&text[i..start]);
                out.push_str(REDACTED_SECRET);
                i = end;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// The host names the ssh config knows: the aliases and the `HostName` values.
///
/// The **aliases** and not only the addresses, because the alias is what a
/// panic message usually carries (`no host web-1`), and the address is what
/// a backtrace of a connect carries.
fn host_names_in(config: &Path) -> Vec<String> {
    let parsed = emuterra_sshconf::IncludeLoader::parse(config).0;
    let mut names = Vec::new();
    for block in parsed.host_blocks() {
        for pattern in &block.patterns {
            if emuterra_sshconf::is_concrete_alias(pattern) {
                names.push(pattern.clone());
            }
        }
        for directive in &block.directives {
            if directive.key.eq_ignore_ascii_case("hostname") {
                names.push(directive.value.clone());
            }
        }
    }
    names
}

/// Replace the **addresses** nothing else claimed.
///
/// An IPv4 literal is four octets; an IPv6 literal is eight groups or a
/// `::`. A **time** (`12:34:56`) is neither — three groups — and a version
/// (`0.1.0`) is neither — three octets — so neither is lost.
fn redact_addresses(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    while i < chars.len() {
        if !is_address_char(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && is_address_char(chars[i]) {
            i += 1;
        }
        let run: String = chars[start..i].iter().collect();
        // A sentence's full stop is not part of the address.
        let trimmed = run.trim_end_matches('.');
        let tail = &run[trimmed.len()..];
        if is_ipv4(trimmed) || is_ipv6(trimmed) {
            out.push_str(REDACTED);
        } else {
            out.push_str(trimmed);
        }
        out.push_str(tail);
    }
    out
}

/// The characters an address may be made of.
fn is_address_char(c: char) -> bool {
    c.is_ascii_hexdigit() || c == '.' || c == ':'
}

/// Whether the text is an IPv4 literal: four octets, each `0..=255`.
fn is_ipv4(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|part| {
        !part.is_empty()
            && part.len() <= 3
            && part.bytes().all(|b| b.is_ascii_digit())
            && part.parse::<u16>().is_ok_and(|n| n <= 255)
    })
}

/// Whether the text is an IPv6 literal: eight groups, or a `::`.
fn is_ipv6(text: &str) -> bool {
    if !text.contains(':') {
        return false;
    }
    if text.contains("::") {
        return text
            .split(':')
            .all(|group| group.is_empty() || group.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    let groups: Vec<&str> = text.split(':').collect();
    groups.len() == 8
        && groups
            .iter()
            .all(|group| !group.is_empty() && group.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// A **crash report**: the facts about the crash and nothing else.
///
/// The type has **no** field for terminal content and **no** field for a
/// setting's value, and that is the rule: a report that could hold either
/// would hold them the day somebody added the field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashReport {
    /// The panic's own message.
    pub message: String,
    /// Where it happened, when the panic carries a place.
    pub location: Option<String>,
    /// The backtrace, as the runtime gave it.
    pub backtrace: String,
    /// The build the crash happened in.
    pub build: BuildInfo,
    /// When it happened, in seconds since the epoch.
    pub at_unix: u64,
}

impl CrashReport {
    /// A report, built from the facts.
    pub fn new(
        message: impl Into<String>,
        location: Option<String>,
        backtrace: impl Into<String>,
        build: BuildInfo,
    ) -> Self {
        CrashReport {
            message: message.into(),
            location,
            backtrace: backtrace.into(),
            build,
            at_unix: now_unix(),
        }
    }

    /// A report from a panic.
    ///
    /// The payload is read as a string when it is one; a payload that is not
    /// (a panic with a struct in it) is reported as such rather than printed
    /// with its `Debug` — a `Debug` of an arbitrary value can hold anything.
    pub fn from_panic(payload: &str, location: Option<String>, build: BuildInfo) -> Self {
        CrashReport::new(payload, location, backtrace_now(), build)
    }

    /// The report as **text**, with everything that must not leave the machine
    /// removed.
    pub fn render(&self, redactor: &Redactor) -> String {
        let mut out = String::new();
        out.push_str("emt crash report\n");
        out.push_str(&format!("generated: {}\n", stamp_utc(self.at_unix)));
        out.push_str(&format!("version: {}\n", self.build.version));
        out.push_str(&format!("git-sha: {}\n", self.build.git_sha));
        out.push_str(&format!("os: {}\n", self.build.os));
        out.push_str("\npanic:\n");
        for line in redactor.redact(&self.message).lines() {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
        if let Some(location) = &self.location {
            out.push_str("\nlocation:\n  ");
            out.push_str(&redactor.redact(location));
            out.push('\n');
        }
        out.push_str("\nbacktrace:\n");
        for line in redactor.redact(&self.backtrace).lines() {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    /// Write the report into `dir` and answer the file it was written to.
    ///
    /// The file is named after the **time** of the crash
    /// (`20261022-134501.txt`), so the files sort by age and a person can see
    /// which crash is which. Two crashes in the same second get a counter, and
    /// **neither** overwrites the other: a report that replaced the report of
    /// the crash before it is a report that lost a crash.
    pub fn write(&self, dir: &Path, redactor: &Redactor) -> Result<PathBuf, CrashError> {
        std::fs::create_dir_all(dir).map_err(|e| CrashError::Io {
            path: dir.to_path_buf(),
            message: e.to_string(),
        })?;
        let text = self.render(redactor);
        let stamp = stamp_file(self.at_unix);
        let mut path = dir.join(format!("{stamp}.txt"));
        let mut counter = 1;
        while path.exists() {
            path = dir.join(format!("{stamp}-{counter}.txt"));
            counter += 1;
        }
        emuterra_fsutil::write_atomic_detailed(&path, text.as_bytes()).map_err(|e| {
            CrashError::Io {
                path: path.clone(),
                message: e.to_string(),
            }
        })?;
        Ok(path)
    }
}

/// What went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashError {
    /// A file could not be read or written.
    Io { path: PathBuf, message: String },
    /// The hook is already installed in this process.
    AlreadyInstalled,
}

impl std::fmt::Display for CrashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CrashError::Io { path, message } => {
                write!(f, "{}: {message}", path.display())
            }
            CrashError::AlreadyInstalled => {
                write!(f, "the crash hook is already installed in this process")
            }
        }
    }
}

impl std::error::Error for CrashError {}

/// The state the hook needs, and the **one** place it lives.
struct CrashState {
    /// Where the reports go.
    dir: PathBuf,
    /// The build the reports name.
    build: BuildInfo,
    /// What must not leave the machine.
    redactor: Mutex<Redactor>,
}

static STATE: OnceLock<CrashState> = OnceLock::new();

/// Install the panic hook.
///
/// The hook writes a report **locally** and then calls the hook that was
/// there before, so the program's own output is unchanged: a person still
/// sees the panic on the terminal, and the file is there afterwards.
///
/// It is installed **once** per process: a second call is
/// [`CrashError::AlreadyInstalled`] and not a second hook, because two hooks
/// would write two files for one crash.
pub fn install(dir: &Path, build: BuildInfo, redactor: Redactor) -> Result<(), CrashError> {
    let state = CrashState {
        dir: dir.to_path_buf(),
        build,
        redactor: Mutex::new(redactor),
    };
    STATE.set(state).map_err(|_| CrashError::AlreadyInstalled)?;
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // A closed stdout pipe (`| head`) is not a crash: no report, no message.
        if is_broken_pipe_panic(info) {
            std::process::exit(1);
        }
        write_from_panic(info);
        previous(info);
    }));
    Ok(())
}

/// Whether the panic is `print!` failing on a closed stdout (`Broken pipe`).
fn is_broken_pipe_panic(info: &std::panic::PanicHookInfo<'_>) -> bool {
    let payload = info.payload();
    let text = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("");
    is_broken_pipe_text(text)
}

/// The string half of [`is_broken_pipe_panic`], separate so the wording can be
/// tested without a real panic.
///
/// Unix says `Broken pipe` (EPIPE). Windows has no EPIPE text: a closed pipe is
/// `ERROR_NO_DATA` (232, "The pipe is being closed") or `ERROR_BROKEN_PIPE`
/// (109, "The pipe has been ended"). The OS's own words are **localized**, so
/// the match is on the stable `(os error <code>)` suffix that Rust's `io::Error`
/// Display prints, not on the words — matching only "Broken pipe" is what let
/// `emt hosts | Select-Object -First 1` panic on Windows.
fn is_broken_pipe_text(text: &str) -> bool {
    if !text.contains("failed printing to std") {
        return false;
    }
    text.contains("Broken pipe")
        || text.contains("(os error 232)")
        || text.contains("(os error 109)")
}

/// Hide one more name, for the rest of this process's life.
///
/// The **session** that is running names the host it is on, and the host's
/// name is exactly the thing a crash report must not carry.
pub fn note_host(name: &str) {
    if let Some(state) = STATE.get() {
        let mut redactor = state.redactor.lock().unwrap_or_else(|e| e.into_inner());
        redactor.hide(name);
    }
}

/// Write the report of a panic.
///
/// It must not panic: a panic **inside** a panic hook aborts the process, and
/// a process that aborts leaves no report. Everything here is therefore
/// wrapped, and a failure is a failure of the report and not of the program.
fn write_from_panic(info: &std::panic::PanicHookInfo<'_>) {
    let Some(state) = STATE.get() else {
        return;
    };
    let payload = info.payload();
    let message = if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_string()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        "a panic whose payload is not a string".to_string()
    };
    let location = info
        .location()
        .map(|place| format!("{}:{}", place.file(), place.line()));
    let build = state.build.clone();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let report = CrashReport::from_panic(&message, location, build);
        let redactor = state.redactor.lock().unwrap_or_else(|e| e.into_inner());
        let _ = report.write(&state.dir, &redactor);
    }));
}

/// The backtrace, as the runtime gives it.
///
/// `force_capture` and not the `RUST_BACKTRACE` variable: a report that is
/// empty because an environment variable was not set is a report that says
/// nothing about where the crash was.
fn backtrace_now() -> String {
    std::backtrace::Backtrace::force_capture().to_string()
}

/// The time, in seconds since the epoch.
fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The **telemetry position**.
///
/// ## What the two keys mean
///
/// * `telemetry.enabled` — **false** by default, and **no** code path in this
///   build sends usage data whatever it says. The key exists to **state**
///   the position, so that a person can read it in the settings and in the
///   About panel.
/// * `telemetry.crash_reports` — `off` (the default) writes the crash file
///   locally and sends nothing; `ask` shows every report to the person
///   **before** anything could leave the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TelemetrySettings {
    /// `telemetry.enabled`.
    pub enabled: bool,
    /// `telemetry.crash_reports`.
    pub crash_reports: CrashReports,
}

impl TelemetrySettings {
    /// The position, read out of the settings.
    ///
    /// A value the schema does not know is the **default**: the schema drops
    /// an invalid enum value with a warning, and the program carries on with
    /// the default.
    pub fn from_settings(settings: &Settings) -> Self {
        let enabled = settings.bool_or_default("telemetry.enabled");
        let crash_reports = match settings.str_or_default("telemetry.crash_reports") {
            "ask" => CrashReports::Ask,
            _ => CrashReports::Off,
        };
        TelemetrySettings {
            enabled,
            crash_reports,
        }
    }

    /// The sentence the About panel and the command line print.
    pub fn position(&self) -> String {
        if !self.enabled {
            return "telemetry is off: this program sends nothing".to_string();
        }
        match self.crash_reports {
            CrashReports::Off => {
                "telemetry is on, the crash reporter is off: crash files stay on this machine"
                    .to_string()
            }
            CrashReports::Ask => {
                "telemetry is on, the crash reporter asks: every report is shown before \
                 anything would leave this machine"
                    .to_string()
            }
        }
    }
}

/// What the crash reporter does with a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrashReports {
    /// Write the file locally; send nothing.
    Off,
    /// Show the report to the person; sending stays their act.
    Ask,
}

/// What happens to a report, given the position.
///
/// ## Why there is no "sent" arm
///
/// Because the program has **no endpoint** and sends nothing at all. The type
/// is the proof: the plan can keep a report here or show it to the person,
/// and there is **no third answer** that means "it left the machine". A day
/// when there is one, this enum grows an arm and every caller of it has to
/// answer for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendPlan {
    /// Nothing leaves the machine; the file stays where it was written.
    Keep { reason: String },
    /// The report is **shown** to the person; the next step is theirs.
    Show { report: String, note: String },
}

/// What the program does with a report, given the position.
///
/// The report is **rendered** (and so redacted) in the `Show` arm, because
/// the text that is shown is the text that would leave the machine — and a
/// plan that showed the raw report and sent the redacted one would show the
/// person less than what would be sent.
pub fn plan_send(
    settings: &TelemetrySettings,
    report: &CrashReport,
    redactor: &Redactor,
) -> SendPlan {
    if !settings.enabled {
        return SendPlan::Keep {
            reason: "telemetry is off (`telemetry.enabled` is false)".to_string(),
        };
    }
    match settings.crash_reports {
        CrashReports::Off => SendPlan::Keep {
            reason: "the crash reporter is off (`telemetry.crash_reports` is `off`)".to_string(),
        },
        CrashReports::Ask => SendPlan::Show {
            report: report.render(redactor),
            note: "the report is shown first; nothing is sent by this program, and the \
                   draft is opened by hand"
                .to_string(),
        },
    }
}

/// One file in the crashes directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashFile {
    /// The file's name — the time of the crash, and a counter.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// How many bytes it holds.
    pub bytes: u64,
}

/// The crash files in `dir`, oldest first.
///
/// A directory that does not exist holds **no** files and is not a fault: a
/// program that has never crashed has nothing to show.
pub fn list(dir: &Path) -> Vec<CrashFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<CrashFile> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("txt") {
                return None;
            }
            let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(CrashFile { name, path, bytes })
        })
        .collect();
    // The names carry the time, so the order is the order of the names.
    files.sort_by(|a, b| a.name.cmp(&b.name));
    files
}

/// The **draft** — the "send" that opens a mail or an issue draft.
///
/// There is **no endpoint** in this build, so "send" is a text the person
/// pastes into an issue or a mail, with the file named for attaching. Nothing
/// is transmitted, and the draft says so.
pub fn draft(path: &Path, report: &str, build: &BuildInfo) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Subject: Emuterra crash ({} {})\n",
        build.version, build.git_sha
    ));
    out.push('\n');
    out.push_str("The report below was written by Emuterra when it crashed.\n");
    out.push_str("It holds the version, the commit, the operating system, the panic's\n");
    out.push_str("message and the backtrace — and nothing about the session.\n");
    out.push('\n');
    out.push_str("Attach this file:\n");
    out.push_str(&format!("  {}\n", path.display()));
    out.push('\n');
    out.push_str(report);
    out
}

/// The time, as `YYYYMMDD-HHMMSS` — the **name** of a crash file.
///
/// ## Why the arithmetic is here
///
/// Because the calendar is four lines of arithmetic and the **window** cannot
/// be a dependency of this crate (it is above it). The same conversion is in
/// `crates/emuterra-ui/src/clock.rs` for the status strip.
fn stamp_file(unix_seconds: u64) -> String {
    let (year, month, day, hour, minute, second) = civil(unix_seconds);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The time, as `YYYY-MM-DD HH:MM:SS UTC` — the **header** of a report.
fn stamp_utc(unix_seconds: u64) -> String {
    let (year, month, day, hour, minute, second) = civil(unix_seconds);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// The UTC date and time of a number of seconds since the epoch.
///
/// The days-from-civil algorithm (Howard Hinnant's), which is exact for every
/// date the program will ever print.
fn civil(unix_seconds: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (unix_seconds / 86_400) as i64;
    let rest = unix_seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        m,
        d,
        (rest / 3600) as u32,
        ((rest % 3600) / 60) as u32,
        (rest % 60) as u32,
    )
}

#[cfg(test)]
mod broken_pipe_wording_tests {
    use super::is_broken_pipe_text;

    #[test]
    fn the_unix_wording_is_recognized() {
        assert!(is_broken_pipe_text(
            "failed printing to stdout: Broken pipe (os error 32)"
        ));
    }

    #[test]
    fn the_windows_closed_pipe_wording_is_recognized() {
        // ERROR_NO_DATA (232) — the message this machine actually prints, in
        // English here; the match is on the code, so any locale works.
        assert!(is_broken_pipe_text(
            "failed printing to stdout: The pipe is being closed. (os error 232)"
        ));
        // ERROR_BROKEN_PIPE (109) — the other way Windows names a closed pipe.
        assert!(is_broken_pipe_text(
            "failed printing to stdout: The pipe has been ended. (os error 109)"
        ));
    }

    #[test]
    fn a_localized_windows_message_is_still_recognized_by_its_code() {
        // The OS words are not English; the stable suffix carries the answer.
        assert!(is_broken_pipe_text(
            "failed printing to stdout: Die Pipe wird geschlossen. (os error 232)"
        ));
    }

    #[test]
    fn another_panic_is_not_a_broken_pipe() {
        assert!(!is_broken_pipe_text("a bug somewhere else entirely"));
        assert!(!is_broken_pipe_text(
            "failed printing to stdout: Access is denied. (os error 5)"
        ));
    }
}
