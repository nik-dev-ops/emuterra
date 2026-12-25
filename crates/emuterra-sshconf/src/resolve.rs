use crate::algo::AlgoList;
use crate::defaults;
use crate::diagnostics::Origin;
use crate::include::{glob_matches, IncludeLoader, TokenCtx};
use crate::parser::{Directive, HostBlock, MatchCondition, ParsedConfig};
use crate::Diagnostic;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrictMode {
    Yes,
    No,
    AcceptNew,
    Ask,
}

impl StrictMode {
    /// The word `ssh/config` spells this policy with — `yes`, `no`, `accept-new`,
    /// `ask`.
    ///
    /// ## Why it lives beside the parser and not in the dialog
    ///
    /// Because the vocabulary is **this crate's**.
    ///
    /// ## `no`, not `off`
    ///
    /// The parser accepts both (`off` is an alias for `no`), so `as_str` could
    /// write either. It writes `no` because that is the word OpenSSH documents,
    /// because it is the only one of the two that is not an alias, and because a
    /// dialog that showed a policy nobody wrote in their config would look like it
    /// were telling the person their own file says something it does not. The
    /// policy is shown, not the file.
    pub fn as_str(self) -> &'static str {
        match self {
            StrictMode::Yes => "yes",
            StrictMode::No => "no",
            StrictMode::AcceptNew => "accept-new",
            StrictMode::Ask => "ask",
        }
    }

    /// The policy a word names — the inverse of [`StrictMode::as_str`].
    ///
    /// `yes`, `no`, `accept-new` and `ask`, case-insensitive, and `off` as the
    /// alias `ssh_config(5)` documents for `no`. Anything else is `None`: a
    /// bookmark's override or a command-line flag that named a fifth word is a
    /// mistake to say, not a policy to guess.
    pub fn from_word(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "yes" => Some(StrictMode::Yes),
            "no" | "off" => Some(StrictMode::No),
            "accept-new" => Some(StrictMode::AcceptNew),
            "ask" => Some(StrictMode::Ask),
            _ => None,
        }
    }
}

/// `ForwardAgent` — and the setting `ssh.forward_agent` — in one vocabulary.
///
/// ## Why the three words and not a `bool`
///
/// A `bool` cannot say "ask": `ForwardAgent` has three values in
/// `ssh_config(5)` (`yes`, `no`, `ask`) and the program's own setting has the
/// same three. A `bool` would have had to spell "ask" as "false", and then
/// "the config says no" and "the config says ask" would be one answer to two
/// different questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ForwardPolicy {
    /// Never forward the agent.
    #[default]
    No,
    /// Ask the person, once per connect.
    Ask,
    /// Forward the agent without asking.
    Yes,
}

impl ForwardPolicy {
    /// The word the config and the setting spell it with.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Ask => "ask",
            Self::Yes => "yes",
        }
    }

    /// The policy a word names — `None` for a word that is not one of the three.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "no" | "false" | "off" => Some(Self::No),
            "ask" => Some(Self::Ask),
            "yes" | "true" | "on" => Some(Self::Yes),
            _ => None,
        }
    }

    /// The design's rule: **both** have to say yes. **both** have to say yes.
    ///
    /// ## The table, and why it is a table
    ///
    /// The host's config and the program's setting are two independent
    /// decisions, and the forwarding happens only where they agree:
    ///
    /// | the host's config | the setting | the result |
    /// |---|---|---|
    /// | `no` | anything | **no** — the config is a refusal and nothing overrides it |
    /// | anything | `no` | **no** — the program refuses, whatever the config says |
    /// | `yes` | `yes` | **yes** |
    /// | anything else | anything else | **ask** |
    ///
    /// The last row is the whole of the "ask" case: a host that says `ask` and
    /// a setting that says `yes` still ask, because **one** of the two has not
    /// said yes. A rule that let `yes` win would make the `ask` word in
    /// `ssh_config(5)` meaningless.
    pub fn decide(host: Self, setting: Self) -> Self {
        match (host, setting) {
            (Self::No, _) | (_, Self::No) => Self::No,
            (Self::Yes, Self::Yes) => Self::Yes,
            _ => Self::Ask,
        }
    }
}

/// One hop of a `ProxyJump` chain, **as it is written in the config**.
///
/// ## Why the spelling and not the resolved host
///
/// The value of `ProxyJump` is `[user@]host[:port]`, and `host` may be an
/// **alias** of the config — `ProxyJump bastion` where `bastion` is a `Host`
/// block of its own. The alias is expanded **later**, by this crate's own
/// `chain` module (`validate_chain`), because the expansion needs the
/// resolver and the resolver is a question about the **config** — which is
/// this crate's business.
///
/// The three fields are `Option` because a hop that does not name a user or a
/// port takes them from the alias — and a hop that **does** name them
/// overrides the alias, which is OpenSSH's rule (`ssh -J user@host:port`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpHop {
    /// The `user@` part — `None` when the config did not name a user.
    pub user: Option<String>,
    /// The host — an alias of the config, or a host name.
    pub host: String,
    /// The `:port` part — `None` when the config did not name a port.
    pub port: Option<u16>,
}

impl JumpHop {
    /// The hop as one word, for the status bar and for a message: `user@host:port`.
    ///
    /// The **spelling**, not the resolved host: the chain builder knows the
    /// alias and the chain text is `k8s-1 → docker-1 → host`.
    pub fn label(&self) -> String {
        let mut out = String::new();
        if let Some(user) = &self.user {
            out.push_str(user);
            out.push('@');
        }
        out.push_str(&self.host);
        if let Some(port) = self.port {
            out.push(':');
            out.push_str(&port.to_string());
        }
        out
    }
}

/// The `ProxyJump` value of a line, split into its hops.
///
/// `none` (and an empty value) means **no hops** — the chain is cleared.
///
/// A hop with a `%` in it is a hop
/// this build cannot resolve, and it is reported rather than expanded into
/// something that connects somewhere else.
pub fn parse_jump_list(raw: &str) -> Result<Vec<JumpHop>, String> {
    let raw = raw.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut hops = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err("a hop of the chain is empty".to_string());
        }
        hops.push(parse_jump_hop(part)?);
    }
    Ok(hops)
}

/// One hop of the chain: `[user@]host[:port]`.
pub fn parse_jump_hop(text: &str) -> Result<JumpHop, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a hop of the chain is empty".to_string());
    }
    let (user, rest) = match text.rsplit_once('@') {
        Some((user, rest)) if !user.is_empty() => (Some(user.to_string()), rest),
        Some(_) => return Err(format!("`{text}` has no host after the `@`")),
        None => (None, text),
    };
    if rest.is_empty() {
        return Err(format!("`{text}` has no host"));
    }
    let (host, port) = split_host_and_port(rest);
    if host.is_empty() {
        return Err(format!("`{text}` has no host"));
    }
    Ok(JumpHop { user, host, port })
}

/// The host and the port of a hop.
///
/// The port is only a port when the text after the **last** colon is a number
/// **and** the host part has no colon of its own — otherwise `::1` (an IPv6
/// address without brackets) would be read as the host `::` and the port `1`.
/// A bracketed address (`[::1]:2222`) is read the way it is written.
fn split_host_and_port(text: &str) -> (String, Option<u16>) {
    if let Some(rest) = text.strip_prefix('[') {
        if let Some((inside, tail)) = rest.split_once(']') {
            let port = tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
            return (inside.to_string(), port);
        }
    }
    match text.rsplit_once(':') {
        Some((host, port))
            if !host.contains(':')
                && !port.is_empty()
                && port.chars().all(|c| c.is_ascii_digit()) =>
        {
            (host.to_string(), port.parse::<u16>().ok())
        }
        _ => (text.to_string(), None),
    }
}

/// The order in which we will try authentication, derived from
/// `PreferredAuthentications` + `PubkeyAuthentication`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthPolicy {
    PasswordOnly,
    KeyOnly,
    KeyThenPassword,
    PasswordThenKey,
    /// `PreferredAuthentications keyboard-interactive` and **nothing else**.
    ///
    /// The variant exists because the other four cannot say it. A host that
    /// names only the keyboard-interactive method — a two-factor server that
    /// has no password and no key — used to resolve to
    /// [`AuthPolicy::KeyThenPassword`] (the method counted as a key), so the
    /// plan tried publickey and then **password** first. The password step is
    /// what the person was asked for, and on a host with no password it ended
    /// the connection before the question the server actually asks was ever
    /// put on the screen. The proof's own keyboard-interactive connect found
    /// it: `fixture-kbdint: the authentication failed: No password was
    /// provided for this session`.
    KeyboardInteractiveOnly,
}

/// Whether `PreferredAuthentications` names `method` **and nothing else**.
///
/// The comparison is case-insensitive and empty entries are ignored, so
/// `keyboard-interactive` and `Keyboard-Interactive,` are the same list.
fn names_only(list: &str, method: &str) -> bool {
    let mut any = false;
    for part in list.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if !part.eq_ignore_ascii_case(method) {
            return false;
        }
        any = true;
    }
    any
}

/// Whether `list` names `method` **after** `other`.
///
/// `ssh_config(5)`: `PreferredAuthentications` "specifies the order in which
/// the client should try authentication methods" — so the list's own order is
/// the order, and this is the question "where does this method stand in it".
///
/// The comparison is case-insensitive and the empty entries are ignored, and
/// the **first** mention of the method decides: a list that names it twice is
/// a list a person wrote by accident, and the first mention is the one that
/// was meant.
fn names_after(list: &str, method: &str, other: &str) -> bool {
    let mut seen_other = false;
    for part in list.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.eq_ignore_ascii_case(other) {
            seen_other = true;
        }
        if part.eq_ignore_ascii_case(method) {
            return seen_other;
        }
    }
    false
}

/// Where the keyboard-interactive method stands in the order of the methods.
///
/// ## Why the order is a fact of the **config**
///
/// `ssh(1)` documents the order of the methods it supports as **publickey,
/// keyboard-interactive, password** — and `ssh_config(5)` says
/// `PreferredAuthentications` "specifies the order in which the client should
/// try authentication methods". So the method goes **before** the password
/// unless the config's own list says otherwise.
///
/// ## Why the default matters
///
/// On a two-factor server that uses the keyboard-interactive method, a
/// password attempt **first** burns one of the `NumberOfPasswordPrompts` the
/// config allows — and a server that counts the wrong passwords can lock the
/// account before the challenge the server actually asks for is ever put on
/// the screen. The order `ssh(1)` documents is the order that does not do
/// that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KbdInteractiveOrder {
    /// **Before** the password — `ssh(1)`'s order, and the default.
    #[default]
    BeforePassword,
    /// **After** the password — the config's own `PreferredAuthentications`
    /// puts it there.
    AfterPassword,
}

/// What `resolve` has to know **besides** the config itself.
///
/// `ssh_dir` is deliberately here and not in `IncludeLoader`: a relative
/// `Include` path resolves **relative to the directory the config was loaded
/// from**, and not to `$HOME/.ssh`. A check that does not know that would, for a
/// test file in `/tmp/…/.ssh/config`, look for
/// `/home/<user>/.ssh/<relative path>` and report a `MissingInclude` that does not
/// exist.
#[derive(Debug, Clone)]
pub struct ResolveOpts {
    pub ssh_dir: PathBuf,
    pub max_depth: usize,
    /// The directives given on the **command line** — `(key, value)` pairs, in
    /// the order they were given.
    ///
    /// ## Why the pairs and not the text
    ///
    /// Because the command line is read by [`crate::parser::parse_dash_o`],
    /// which knows which directives exist and refuses the ones that do not.
    /// A `String` here would push that decision into every caller, and the
    /// **CLI** and the **window** would then have two answers to "is
    /// `-o Nonsense yes` a directive".
    ///
    /// ## The rule they are applied under
    ///
    /// The command line is **obtained first**: `ssh_config(5)`'s rule is "the
    /// first obtained value for each parameter is used", and the command line
    /// is obtained before the file is read. So a value given on the command
    /// line **wins** over the same value in `~/.ssh/config`.
    pub command_line: Vec<(String, String)>,
}

/// The file name a directive from the **command line** is reported under.
///
/// It is not a file: it is the place a value came from, and a value that came
/// from the command line has no line in a file at all. The name is the one the
/// UI shows next to the value (`← <command line>`), so it has to read as a
/// place and not as a path that could be opened.
pub const COMMAND_LINE_SOURCE: &str = "<command line>";

impl Default for ResolveOpts {
    /// `home::home_dir()` is the only source: `HOME` **does not exist on
    /// Windows** (there it is `USERPROFILE`), so the earlier reading of that
    /// variable silently gave `Include ~/.ssh/config.d/*` → `\.ssh\config.d\*`.
    ///
    /// **A documented exception.** When the home still is not known, it does not
    /// fall back to `/` nor to `.` — `/` is relative on Windows (it has no disk
    /// prefix), and both lead into a silent read of the wrong file. It falls back
    /// to `home::fallback_home()`, whose path **cannot exist**, so an `Include`
    /// there gives `MissingInclude` instead of the wrong content. There is no
    /// `Result` here as in the CLI: `Default` is a failure-free constructor in
    /// the middle of a resolution and nobody asks it — the reason for the
    /// deviation is written at the place of the deviation, in
    /// `home::fallback_home`.
    fn default() -> Self {
        let home = crate::home::home_dir().unwrap_or_else(crate::home::fallback_home);
        Self {
            ssh_dir: home.join(".ssh"),
            max_depth: defaults::MAX_INCLUDE_DEPTH,
            command_line: Vec::new(),
        }
    }
}

impl ResolveOpts {
    pub fn new(ssh_dir: impl Into<PathBuf>) -> Self {
        Self {
            ssh_dir: ssh_dir.into(),
            max_depth: defaults::MAX_INCLUDE_DEPTH,
            command_line: Vec::new(),
        }
    }

    pub fn with_max_depth(ssh_dir: impl Into<PathBuf>, max_depth: usize) -> Self {
        Self {
            ssh_dir: ssh_dir.into(),
            max_depth,
            command_line: Vec::new(),
        }
    }

    /// The options **with a command line** — the directives given on it, as
    /// `(key, value)` pairs.
    ///
    /// ## Why the command line is a **field** and not a parameter of
    /// `resolve`
    ///
    /// Because the command line is **obtained first**, and every rule about
    /// which value wins is a rule about **when** a value was obtained. A
    /// parameter of `resolve` would have to be threaded through the walk, the
    /// accumulator and the chain of `Include`s; a field of the options is read
    /// in one place — at the start of the walk — and every other rule stays
    /// where it is.
    ///
    /// ## The pairs come from [`crate::parser::parse_dash_o`]
    ///
    /// Which is where an unknown directive is refused and where the three
    /// spellings of one directive (`Port=2222`, `Port 2222`, `Port = 2222`) are
    /// made equal.
    ///
    /// ## The other fields
    ///
    /// `ssh_dir` and `max_depth` keep their own values: the command line does
    /// not carry a directory. A caller that needs both writes
    /// `ResolveOpts { ssh_dir, ..ResolveOpts::with_command_line(pairs) }`.
    pub fn with_command_line(command_line: Vec<(String, String)>) -> Self {
        Self {
            command_line,
            ..Self::default()
        }
    }
}

/// Everything `validate` has to see, in one pass over the config.
///
/// `resolve(alias)` sees only what **that** alias activates, so it cannot report
/// a `MissingInclude` in a file that no alias opens. `scan_all` goes through
/// **every** block, with the context of that block, and therefore sees all the
/// diagnostics — and it does not invent them: `Include` is resolved exactly as in
/// `resolve`, only without the restriction to active branches.
#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    /// Diagnostics from all included files, including the main config.
    pub diagnostics: Vec<Diagnostic>,
    /// Files in the order of reading (the main one first).
    pub files: Vec<PathBuf>,
    /// `Host` blocks from all included files, in the order of the stream.
    pub hosts: Vec<HostBlock>,
}

impl ParsedConfig {
    /// A pass through **every** block, with the context of each block.
    pub fn scan_all(&self, opts: &ResolveOpts) -> ScanReport {
        let alias = self.context_alias();
        let mut walk = Walk::new(opts, Purpose::Scan, &alias);
        walk.seen = self.initial_seen();
        walk.files = self
            .source()
            .map(|p| vec![p.to_path_buf()])
            .unwrap_or_default();
        walk.diags.extend(self.diagnostics.clone());
        walk.walk(&self.stream, 0);
        ScanReport {
            diagnostics: walk.diags,
            files: walk.files,
            hosts: walk.hosts,
        }
    }

    /// The alias with which we walk through the header of the file (the
    /// directives before the first block).
    ///
    /// The plan has no single choice, but it must be **deterministic** and must
    /// not invent a glob: the first concrete (unpatterned, not a negation)
    /// pattern in the stream is taken, and if there is none the context stays
    /// empty, so `%h` in the header gives exactly what the file says ("the file
    /// `.conf` does not exist") instead of an arbitrary machine name.
    fn context_alias(&self) -> String {
        for item in &self.stream {
            if let crate::parser::Item::HostBegin { patterns, .. } = item {
                if let Some(p) = patterns.iter().find(|p| concrete(p)) {
                    return p.clone();
                }
            }
        }
        String::new()
    }

    /// The realpath of the main file into `seen`, so that an `Include` returning
    /// to it is recognised as a cycle.
    fn initial_seen(&self) -> HashSet<PathBuf> {
        let mut seen = HashSet::new();
        // Most configs have no Include directive at all. In that case this
        // set can never be consulted, and canonicalizing the same source once
        // per resolved alias turns a hosts listing into one filesystem call
        // per row on Windows.
        let has_include = self.stream.iter().any(|item| {
            matches!(item, crate::parser::Item::Dir(d) if d.key.eq_ignore_ascii_case("Include"))
        });
        if has_include {
            if let Some(src) = self.source() {
                seen.insert(std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf()));
            }
        }
        seen
    }
}

/// Directives that accumulate — a first-obtained-value must not destroy the
/// other `IdentityFile` in a later block.
fn is_list_directive(key: &str) -> bool {
    defaults::LIST_DIRECTIVES
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
}

fn is_algo_directive(key: &str) -> bool {
    defaults::ALGO_DIRECTIVES
        .iter()
        .any(|k| k.eq_ignore_ascii_case(key))
}

/// Directives that are **not** first-obtained-value: the last one wins.
/// (SSH semantics are first-wins; this deliberate deviation would need an
/// opt-in.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedHost {
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identity_files: Vec<String>,
    pub identities_only: bool,
    pub auth: AuthPolicy,
    /// Where the keyboard-interactive method stands in the order of the
    /// methods — the config's own `PreferredAuthentications` decides, and
    /// `ssh(1)`'s order (publickey, keyboard-interactive, password) is the
    /// default.
    pub kbd_interactive_order: KbdInteractiveOrder,
    pub pubkey_auth: bool,
    pub password_auth: bool,
    pub kbd_interactive_auth: bool,
    pub password_prompts: u8,
    pub kex: Vec<String>,
    pub host_keys: Vec<String>,
    pub ciphers: Vec<String>,
    pub macs: Vec<String>,
    pub known_hosts_files: Vec<String>,
    /// `GlobalKnownHostsFile`, in the order the design reads them **after** the
    /// user's own files.
    pub global_known_hosts_files: Vec<String>,
    /// `HashKnownHosts yes` — whether an entry **this client writes** gets its host
    /// field hashed (`|1|salt|hash`).
    pub hash_known_hosts: bool,
    /// `ForwardAgent` — `no`, `ask` or `yes`.
    pub forward_agent: ForwardPolicy,
    /// `AddKeysToAgent` — the **raw** value of the directive, or `None` when the
    /// config does not name it.
    ///
    /// ## Why it is not typed here
    ///
    /// Because the four words (`no`, `ask`, `confirm`, `yes`) are the
    /// **engine's** decision — what the program does with the agent — and the
    /// engine is `emuterra-sshcore`, which must not depend on the config
    /// crate. A second enum with the same four values in this crate would be a
    /// second answer to "what does `AddKeysToAgent yes` mean", and the two
    /// could disagree.
    ///
    /// So the config crate **reads** the directive and the engine
    /// **interprets** it (`emuterra_sshcore::AddKeysPolicy::parse`), the same
    /// way it reads `ProxyCommand` and hands it on as the string it is. The
    /// value is still **validated** — by the parser of the engine, which is
    /// the one that acts on it.
    pub add_keys_to_agent: Option<String>,
    pub strict_host_key_checking: StrictMode,
    /// The `ProxyJump` chain of this host, **in the order the hops are used**.
    ///
    /// Empty when the config names no chain — and also when it says
    /// `ProxyJump none`, which **clears** an inherited chain.
    ///
    /// The hops are the **spellings** (`[user@]host[:port]`); an alias among
    /// them is expanded by `emuterra-core`'s chain builder, which owns the
    /// resolver.
    pub proxy_jump: Vec<JumpHop>,
    /// The `ProxyCommand` — read so that it can be **reported** as unsupported.
    ///
    /// It is read and shown, not ignored — a chain the user believes is in
    /// force and is not is the fault this field exists to prevent.
    pub proxy_command: Option<String>,
    /// The directives of this host's own configuration that this build does
    /// **not** honour — each with the place it was written.
    ///
    /// ## Why they travel with the resolution
    ///
    /// Because the **resolution** is the one pass that knows which blocks
    /// belong to this alias **and** which of them live in a file the config
    /// `Include`s — and a directive in an included file is exactly the one a
    /// person would not think of. The list is collected **while the walk
    /// happens**, so it is the walk's own answer and not a second pass over
    /// the file.
    ///
    /// The **refusal** is the core's business (`emuterra_core::open_target`),
    /// because the core is the one way to open a session — and a refusal in
    /// two places would be two answers.
    pub unsupported: Vec<crate::unsupported::UnsupportedDirective>,
    /// The **forwarding directives** of this host's own configuration —
    /// `LocalForward`, `RemoteForward` and `DynamicForward`, each with the
    /// place it was written.
    ///
    /// ## Why they travel with the resolution
    ///
    /// Because the **resolution** is the one pass that knows which blocks
    /// belong to this alias **and** which of them live in a file the config
    /// `Include`s — and a directive in an included file is exactly the one a
    /// person would not think of. The list is collected **while the walk
    /// happens**, so it is the walk's own answer and not a second pass over
    /// the file.
    ///
    /// The **value** is the one OpenSSH's spelling writes (`[bind:]port
    /// host:hostport`), and it is read by the **core** — the config crate
    /// does not depend on the tunnels runtime.
    pub forwards: Vec<crate::forwards::ForwardDirective>,
    /// Whether this host opts into the in-process shared connection pool.
    pub control_master: bool,
    /// `ControlPersist` seconds to retain an otherwise idle pooled connection.
    pub control_persist_seconds: Option<u64>,
    /// Whether SSH packet compression is enabled for this host.
    pub compression: bool,
    /// Why each applied value — the UI shows "the value comes from here".
    pub origins: BTreeMap<String, Origin>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ResolvedHost {
    /// A host that is **not** in the config — the name is used as it is
    /// written.
    ///
    /// It is what a `ProxyJump` hop names when the name is not an alias of
    /// the config (`ProxyJump 192.0.2.10`), and it carries **the defaults**
    /// of an empty config: the default port, the default user, the default
    /// algorithms and the default `known_hosts` file.
    ///
    /// The defaults are the ones `resolve` gives a host of a config that says
    /// nothing — and a test pins the two together
    /// (`a_literal_hop_and_an_empty_config_agree`), because two places that
    /// answer "what is the default" differently are two answers.
    pub fn literal(host: &str, user: Option<&str>, port: Option<u16>) -> Self {
        Self {
            alias: host.to_string(),
            hostname: host.to_string(),
            port: port.unwrap_or(defaults::DEFAULT_SSH_PORT),
            user: user
                .map(str::to_string)
                .unwrap_or_else(defaults::default_user),
            identity_files: Vec::new(),
            identities_only: false,
            auth: AuthPolicy::KeyThenPassword,
            kbd_interactive_order: KbdInteractiveOrder::BeforePassword,
            pubkey_auth: true,
            password_auth: true,
            kbd_interactive_auth: true,
            password_prompts: defaults::DEFAULT_PASSWORD_PROMPTS,
            kex: defaults::DEFAULT_KEX
                .iter()
                .map(|s| s.to_string())
                .collect(),
            host_keys: defaults::DEFAULT_HOST_KEYS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ciphers: defaults::DEFAULT_CIPHERS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            macs: defaults::DEFAULT_MACS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            known_hosts_files: vec![format!("{}/known_hosts", defaults::DEFAULT_SSH_DIR)],
            global_known_hosts_files: Vec::new(),
            hash_known_hosts: false,
            forward_agent: ForwardPolicy::No,
            add_keys_to_agent: None,
            strict_host_key_checking: StrictMode::Ask,
            proxy_jump: Vec::new(),
            proxy_command: None,
            unsupported: Vec::new(),
            forwards: Vec::new(),
            control_master: false,
            control_persist_seconds: None,
            compression: false,
            origins: BTreeMap::new(),
            diagnostics: Vec::new(),
        }
    }
}

#[derive(Default)]
struct Accumulator {
    /// first-obtained-value wins
    first: BTreeMap<String, String>,
    /// they accumulate (IdentityFile and the like)
    lists: BTreeMap<String, Vec<String>>,
    /// algorithm lists: the last one wins because `+`/`-` must see all previous
    algos: BTreeMap<String, String>,
    origins: BTreeMap<String, Origin>,
    /// The `ProxyJump` in force — see [`ProxyJumpState`].
    proxy_jump: ProxyJumpState,
}

/// The `ProxyJump` of a host, and the rule that decides which line is in force.
///
/// ## Why this is not an ordinary "first value wins" key
///
/// `ssh_config(5)`: "The value `none` can be used to clear an inherited
/// setting." So `ProxyJump none` has to **clear** a chain that an earlier
/// block set — while the ordinary first-obtained-value rule (`Host *` before
/// `Host web`) has to keep the **first** chain that was obtained.
///
/// The states are exactly those two rules:
///
/// * `Unset` — no `ProxyJump` line was read for this alias yet;
/// * `Hops` — the chain of the first line that named one;
/// * `Cleared` — a line said `none`, and the chain is empty;
/// * `CommandLine` — the chain came from the **command line**.
///
/// `none` **in a file** always clears, whatever was there before it — that is
/// the documented meaning of the word. A chain named **after** a `none` does
/// not come back: the `none` was obtained first, and the first obtained value
/// wins.
///
/// ## Why the command line is a state of its own
///
/// Because the command line is **obtained before the file is read**, and the
/// file must not be able to take a chain away from it. `ssh -J bastion web`
/// with `ProxyJump none` in the config connects **through** `bastion`: the
/// `none` in the file was obtained second, and the first obtained value wins.
///
/// So the file's `none` does not clear a command-line chain, and a chain from
/// the file does not replace one from the command line. The `none` of the
/// **command line** clears the file's chain — for the same reason: it was
/// obtained first.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
enum ProxyJumpState {
    #[default]
    Unset,
    Cleared,
    Hops(Vec<JumpHop>),
    /// The chain of the **command line** — the file cannot clear it.
    CommandLine(Vec<JumpHop>),
}

/// Where a directive came from.
///
/// It is **not** a decoration: the command line is obtained first and the file
/// second, and one rule (`ProxyJump`) reads the difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// From a file — the config itself or one it `Include`s.
    File,
    /// From the **command line**.
    CommandLine,
}

/// What this pass is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// The production path: only the blocks that match the alias are applied.
    Resolve,
    /// Scanning for `validate`: every block is walked with its own context.
    Scan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SectionKind {
    /// The header of the file: the directives are global and always active.
    None,
    Host,
    Match,
}

/// One pass through the stream. The same code for `resolve` and `scan_all` — the
/// only difference is the `purpose`; if the scan had its own pass, it could
/// differ from the resolution and invent diagnostics that `resolve` would never
/// see.
struct Walk<'a> {
    opts: &'a ResolveOpts,
    loader: IncludeLoader,
    purpose: Purpose,
    alias: String,
    ctx: TokenCtx,
    /// The environment's values, read **once** for the whole walk.
    ///
    /// The scan builds a fresh context for every block — the block's own alias
    /// is `%h` there — and the fresh context used to be built from the
    /// environment **every time**: a home directory, a user name, a host name
    /// and a real uid, per block. The environment does not change while a
    /// config is walked, so the values are read once and the block's context
    /// is the cached one with the block's name in it.
    base_ctx: TokenCtx,
    section: SectionKind,
    /// The name of the block for `Origin`; `None` in the header of the file.
    block: Option<String>,
    block_active: bool,
    acc: Accumulator,
    /// The file-level group in force, reset at every `Include` boundary.
    group: crate::groups::GroupPath,
    hosts: Vec<HostBlock>,
    files: Vec<PathBuf>,
    diags: Vec<Diagnostic>,
    seen: HashSet<PathBuf>,
    /// The scanner of the directives this build does not honour. It is
    /// **the** rule — the pure function over a parsed config drives the same
    /// scanner, so the two cannot answer differently.
    unsupported_scanner: crate::unsupported::UnsupportedScanner,
    /// The directives this build does not honour, in the order they were read.
    unsupported: Vec<crate::unsupported::UnsupportedDirective>,
    /// The forwarding directives, in the order they were read.
    forwards: Vec<crate::forwards::ForwardDirective>,
}

impl<'a> Walk<'a> {
    fn new(opts: &'a ResolveOpts, purpose: Purpose, alias: &str) -> Self {
        let base_ctx = TokenCtx::from_env();
        let mut ctx = base_ctx.clone();
        ctx.alias = alias.to_string();
        ctx.host = alias.to_string();
        Self {
            opts,
            loader: IncludeLoader::new(),
            purpose,
            alias: alias.to_string(),
            ctx,
            base_ctx,
            section: SectionKind::None,
            block: None,
            block_active: true,
            acc: Accumulator::default(),
            group: crate::groups::GroupPath::default(),
            hosts: Vec::new(),
            files: Vec::new(),
            diags: Vec::new(),
            seen: HashSet::new(),
            unsupported_scanner: crate::unsupported::UnsupportedScanner::new(alias),
            unsupported: Vec::new(),
            forwards: Vec::new(),
        }
    }

    /// A directive outside a block is a global part of the config and OpenSSH
    /// applies it, so it is active regardless of the block.
    fn active(&self) -> bool {
        self.section == SectionKind::None || self.block_active
    }

    fn walk(&mut self, items: &[crate::parser::Item], depth: usize) {
        let mut index = 0;
        while index < items.len() {
            let item = &items[index];
            match item {
                // A column-0 comment is the file's structure. `apply` decides
                // whether it opens a group; anything that is prose leaves the
                // path exactly as it was.
                crate::parser::Item::GroupComment { text, .. } => {
                    self.group = crate::groups::apply(&self.group, text);
                }
                crate::parser::Item::HostBegin {
                    patterns,
                    hints,
                    line,
                    file,
                } => {
                    if self.purpose == Purpose::Scan {
                        // The scan does not want **some** alias, but every block
                        // with **its own** context: `%h` must be the same as it
                        // would be in `resolve` for that block.
                        self.alias = patterns
                            .iter()
                            .find(|p| concrete(p))
                            .cloned()
                            .unwrap_or_else(|| patterns.first().cloned().unwrap_or_default());
                        self.ctx = self.initial_ctx();
                    } else {
                        // `HostBegin` resets the context: `%h` inside the block
                        // sees the name that block set, not the one from the
                        // previous.
                        // `%n` (alias) is constant for the whole resolve, and
                        // resetting `%h` in place reuses its existing buffer.
                        self.ctx.host.clear();
                        self.ctx.host.push_str(&self.alias);
                        self.ctx.user = None;
                        self.ctx.port = None;
                    }
                    self.section = SectionKind::Host;
                    // The scanner keeps the **same** answer about the block: one rule, two questions asked of it.
                    let applies = self.unsupported_scanner.host_begin(patterns);
                    self.block_active = self.purpose == Purpose::Scan || applies;
                    self.block = self.block_active.then(|| patterns.join(" "));
                    if self.purpose == Purpose::Resolve && !self.block_active {
                        // A nonmatching Host block cannot contribute values or
                        // active Includes. Skip its directives as a range
                        // instead of checking each one for every resolved
                        // alias. Match boundaries remain visible because they
                        // begin a different section with their own rules.
                        while index + 1 < items.len()
                            && !matches!(
                                items[index + 1],
                                crate::parser::Item::HostBegin { .. }
                                    | crate::parser::Item::MatchBegin { .. }
                                    | crate::parser::Item::MatchEnd { .. }
                            )
                        {
                            index += 1;
                        }
                    }
                    if self.purpose == Purpose::Scan {
                        self.hosts.push(HostBlock {
                            patterns: patterns.clone(),
                            directives: Vec::new(),
                            hints: hints.clone(),
                            start_line: *line,
                            file: file.clone(),
                            group: (!self.group.is_empty()).then(|| self.group.clone()),
                        });
                    }
                }
                crate::parser::Item::MatchBegin { conditions, .. } => {
                    self.section = SectionKind::Match;
                    // A bare `Match` has no arguments by definition, so `Match 0`
                    // names nothing that stands in the file — a number that is
                    // shown nowhere else is read as a line or block number next
                    // to the name. A block without conditions is therefore named
                    // without an index. For a conditional block `Match <n>` stays:
                    // there `n` is the number of real arguments from the line.
                    self.block = Some(match conditions.len() {
                        0 => "Match".to_string(),
                        n => format!("Match {n}"),
                    });
                    // `is_final` is **not** evaluated here and must not be a short
                    // circuit in front of the conditions. `ssh_config(5)`: "The
                    // final keyword requests that the configuration be re-parsed
                    // (regardless of whether CanonicalizeHostname is enabled), and
                    // matches only during this final pass." — that is `final` is a
                    // **criterion** that holds in the pass that establishes the
                    // connection, and that pass is exactly this one (`resolve`
                    // knows nothing about a connected session). The criteria are
                    // AND-ed, so `Match host other final` does not hold for `web`.
                    //
                    // Proof on a real machine (OpenSSH_10.2p1, `ssh -G -F b.conf
                    // web`): the config
                    //
                    // ```text
                    // Match host other final
                    //     Port 2200
                    // Match host web
                    //     Port 2203
                    // ```
                    //
                    // gives `port 2203` — that is `final` neither skips the
                    // criterion, **nor** stops later sections. Before the change
                    // the section was active for every alias, so the value from the
                    // `final` block leaked into all hosts without a message.
                    self.block_active = self.purpose == Purpose::Scan
                        || match_applies(conditions, &self.alias, &self.ctx.host);
                    // The scanner is told the **same** answer.
                    self.unsupported_scanner.match_begin(
                        self.purpose == Purpose::Scan
                            || match_applies(conditions, &self.alias, &self.ctx.host),
                    );
                }
                crate::parser::Item::MatchEnd { .. } => {
                    self.section = SectionKind::None;
                    self.block = None;
                    self.block_active = true;
                    // The scanner is told the same thing.
                    self.unsupported_scanner.match_end();
                }
                crate::parser::Item::Dir(d) => {
                    if !self.active() {
                        index += 1;
                        continue;
                    }
                    if d.key.eq_ignore_ascii_case("Include") {
                        self.descend(d, depth);
                        index += 1;
                        continue;
                    }
                    self.ctx.update(d);
                    // The directives this build does **not** honour are
                    // collected **here**, while the walk is at the line —
                    // so the list carries the file and the line of every one of
                    // them, and a directive in a file the config `Include`s is
                    // found as well.
                    if self.purpose == Purpose::Resolve {
                        if let Some(found) = self.unsupported_scanner.directive(d) {
                            self.unsupported.push(found);
                        }
                        // The **forwarding directives** are collected here, by
                        // the **same** scanner's answer to "does this line
                        // belong to this host" — one rule, two questions asked
                        // of it. They are not refused any more: the session's
                        // forwards run them.
                        if self.unsupported_scanner.applies() {
                            if let Some(kind) = crate::forwards::ForwardKind::of_directive(d) {
                                self.forwards
                                    .push(crate::forwards::ForwardDirective::in_file(
                                        kind,
                                        &d.value,
                                        d.file.clone(),
                                        d.line,
                                    ));
                            }
                        }
                    }
                    match self.purpose {
                        Purpose::Resolve => self.apply(d, Source::File),
                        // A `Match` section is not a `Host` block, so its
                        // directives are assigned to no block in the `ScanReport` —
                        // `validate` does not need them.
                        Purpose::Scan => {
                            // `validate` is the command whose job it is to report
                            // a bad value, and `scan_all` is its only pass —
                            // `apply` is not called there, so the value was
                            // nowhere resolved and `BadValue` could not appear.
                            // The check is at the place where the line was read,
                            // so it carries the real file and line.
                            if let Some(error) = bad_value_at_line(d) {
                                self.diags.push(error);
                            }
                            // The same for a method of `PreferredAuthentications`
                            // that this build does not implement: the person who
                            // wrote it must learn that it is not in force.
                            self.diags.extend(unsupported_auth_at_line(d));
                            if self.section == SectionKind::Host {
                                if let Some(h) = self.hosts.last_mut() {
                                    h.directives.push(d.clone());
                                }
                            }
                        }
                    }
                }
            }
            index += 1;
        }
    }

    /// Descends into the `Include` **at the place of the directive** and
    /// continues walking the items that were read in that file.
    ///
    /// Why the descent stops when the block is not active: `resolve` of one
    /// alias does not need the files that alias does not activate, while
    /// `scan_all` (which is the `Scan` purpose) goes through every branch.
    /// Walk an `Include`d file, with the group path **saved, cleared, restored**.
    ///
    /// The rule, and it is the one thing a reader cannot guess: a group header's
    /// scope is **its own file**. An `Include` inlines another file, so a header in
    /// `conf-a` must not swallow the hosts of `conf-b` when `conf-b` declares no
    /// header of its own — that is not hypothetical, it is the shape of this
    /// machine's real config, where `~/.ssh/config` has no comments at all and
    /// every group lives inside an included file.
    ///
    /// It is **restored** rather than cleared on the way out, so a header written
    /// before an `Include` still covers the hosts after it in the *same* file. The
    /// file's structure is the file's; the included file has its own.
    ///
    /// ## The **block state** is saved and restored too — and that is the fix
    ///
    /// The block state (`section`, `block`, `block_active`) is the **including
    /// file's**, and the included file's own blocks are **its own** — the same
    /// rule the group path follows.
    ///
    /// Without the restore, the included file's **last** `Host` block stayed in
    /// force in the parent file, and `section` is never set back to `None`
    /// (`ssh_config(5)` has no "end of a block"), so `active()` became
    /// `block_active` alone — and `block_active` is false for every alias that
    /// does not match that block. The parent's **next** `Include` was therefore
    /// read as if it were inside that block, and was **skipped**.
    ///
    /// The effect was measured (a fixture of 2000 hosts over eight included
    /// files): the resolver found **250** of the 2000 hosts — the ones in the
    /// **first** included file — while `emt validate` (the same walk with
    /// another purpose) read **all nine** files. Two passes of one crate over one
    /// file answered two different questions, and `emt show <host>` answered
    /// the **defaults** for every host that lives in the second or a later included
    /// file.
    ///
    /// The **rule that is not broken**: an `Include` inside a `Host` block that
    /// does **not** match the alias is still skipped — that is OpenSSH's own
    /// rule, and the check at the top of this function is it. What is fixed is
    /// that a **top-level** `Include` in the parent file is read whatever the
    /// included file's last block did.
    fn descend(&mut self, d: &Directive, depth: usize) {
        if !self.active() {
            return;
        }
        // The including file's own state, saved **before** anything is changed.
        //
        // The included file is read as a file **of its own**: it starts at its
        // own top level (`section` = `None`, no block, active), and the parent's
        // state is put back when the descent is over. The group path is handled
        // the same way (saved, cleared, restored) for the same reason — a group
        // header's scope is its own file.
        let section = std::mem::replace(&mut self.section, SectionKind::None);
        let block = self.block.take();
        let block_active = std::mem::replace(&mut self.block_active, true);
        let ctx = self.ctx.clone();
        let outer = std::mem::take(&mut self.group);

        self.ctx.depth = depth + 1;
        let (items, diags, files) =
            self.loader
                .expand_tracked(d, &self.ctx, self.opts, &mut self.seen, depth + 1);
        self.diags.extend(diags);
        self.files.extend(files);
        self.walk(&items, depth + 1);

        // The parent's state, back in force. The `ctx` is restored as well: the
        // included file's `HostName` (and its `%h`) must not become the
        // parent's "currently known hostname".
        self.group = outer;
        self.section = section;
        self.block = block;
        self.block_active = block_active;
        self.ctx = ctx;
    }

    fn initial_ctx(&self) -> TokenCtx {
        // The **cached** environment, with this block's name in it — the
        // environment is read once for the whole walk (see `Walk::base_ctx`).
        let mut ctx = self.base_ctx.clone();
        ctx.alias = self.alias.clone();
        ctx.host = self.alias.clone();
        ctx
    }

    fn apply(&mut self, d: &Directive, source: Source) {
        let origin = Origin {
            file: d.file.clone(),
            line: d.line,
            block: self.block.clone().unwrap_or_default(),
        };
        // The key is canonicalised to lower case **once here**, so it is read in
        // the same lower case in `finish` (`get`, `list`, `algo`).
        //
        // `ssh_config(5)`: "Keywords are case insensitive." Before the change the
        // key was kept verbatim (`d.key.clone()`), while `finish` read
        // `get("Port")`, `get("HostName")`, `get("Ciphers")` … in upper case. The
        // consequence was not only "a line in lower case is not applied":
        // `origins` was at the same time **overwritten** by that line
        // (`origins.insert(d.key.to_ascii_lowercase())`), so `emt show` for a
        // value it had not taken pointed at a line that says the opposite —
        // "port 22 ← a line with `port 2222`". The origin must point at the line
        // that has the applied value.
        let key = d.key.to_ascii_lowercase();
        if key == "proxyjump" {
            // The chain has its **own** rule (`none` clears an inherited one),
            // so it does not go through the ordinary "first value wins" path.
            self.apply_proxy_jump(&key, d, origin, source);
            return;
        }
        if is_algo_directive(&key) {
            // the last list wins because `+`/`-` must see all previous ones
            self.acc.algos.insert(key.clone(), d.value.clone());
            // the last algo-list wins → and its origin too
            self.acc.origins.insert(key, origin);
            return;
        }
        if is_list_directive(&key) {
            self.acc
                .lists
                .entry(key.clone())
                .or_default()
                .push(d.value.clone());
            self.acc.origins.entry(key).or_insert(origin);
            return;
        }
        // `HostName` is stored **expanded**, so the output model holds the value
        // the config means rather than the text it was written as.
        //
        // It has to happen **here**, and only for the key that wins, and neither
        // of those is obvious:
        //
        // * not in `TokenCtx::update` — that runs for every active directive, so
        //   `ctx.host` ends up holding the **last** `HostName`, while the
        //   accumulator holds the first. Under first-obtained-value-wins those are
        //   two different values and the second block would win.
        // * not in `finish`, for the same reason: by then `ctx` no longer knows
        //   what `%h` meant on the line it applies to.
        //
        // `ctx` was updated immediately above, so here `%h` is the "currently
        // known hostname" `ssh_config(5)` means.
        //
        // An earlier version of this fix expanded all three, which turned one
        // corrected defect into three unrecorded deviations.
        //
        // `User %u` and `Port %p` therefore stay literal, and `Port %p` still
        // produces its `BadValue` — which is right: OpenSSH rejects it too, and a
        // silent fallback to 22 would connect to the wrong service instead.
        //
        // It reuses the value `TokenCtx::update` **already expanded** rather than
        // expanding again. Expanding here expanded `%h` twice — the first pass set
        // `ctx.host` to the line's own result, the second pass read it back — so
        // `HostName %h.example` came out as `web.example.example`. The expansion
        // must happen exactly once, and `update` is where it belongs, because it
        // is the only place that still sees the context as it was **before** this
        // directive.
        let value = if key == "hostname" {
            self.ctx.host.clone()
        } else {
            d.value.clone()
        };

        // first-obtained-value-wins: the first block that sets the key wins
        // (the same key = the same value, regardless of upper/lower case)
        if let std::collections::btree_map::Entry::Vacant(v) = self.acc.first.entry(key.clone()) {
            v.insert(value);
            self.acc.origins.insert(key, origin);
        }
    }

    /// `ProxyJump` — the chain of hops, and the rule that decides which of the
    /// lines in force.
    ///
    /// The rule is [`ProxyJumpState`]'s: `none` clears whatever was there, and
    /// the first chain that was named wins over a later one — with the one
    /// exception the command line brings: a chain from the **command line** is
    /// obtained first, so the file cannot clear it and cannot replace it.
    ///
    /// A hop that cannot be read is a **diagnostic** and not a silent skip: a
    /// chain the user believes is in force and is not is a fault.
    fn apply_proxy_jump(&mut self, key: &str, d: &Directive, origin: Origin, source: Source) {
        let raw = d.value.trim();
        match parse_jump_list(raw) {
            Ok(hops) if hops.is_empty() => {
                match source {
                    // `ProxyJump none` **on the command line**: it was obtained
                    // before the file was read, so no chain in the file can come
                    // back.
                    Source::CommandLine => {
                        self.acc.proxy_jump = ProxyJumpState::CommandLine(Vec::new());
                        self.acc.origins.insert(key.to_string(), origin);
                    }
                    // `ProxyJump none` **in the file**: it clears an inherited
                    // chain — but not a chain from the command line, which was
                    // obtained first.
                    Source::File => {
                        if !matches!(self.acc.proxy_jump, ProxyJumpState::CommandLine(_)) {
                            self.acc.proxy_jump = ProxyJumpState::Cleared;
                            self.acc.origins.insert(key.to_string(), origin);
                        }
                    }
                }
            }
            Ok(hops) => match source {
                Source::CommandLine => {
                    self.acc.proxy_jump = ProxyJumpState::CommandLine(hops);
                    self.acc.origins.insert(key.to_string(), origin);
                }
                Source::File => {
                    if matches!(self.acc.proxy_jump, ProxyJumpState::Unset) {
                        self.acc.proxy_jump = ProxyJumpState::Hops(hops);
                        self.acc.origins.insert(key.to_string(), origin);
                    }
                }
            },
            Err(_) => {
                self.diags.push(Diagnostic::BadValue {
                    file: d.file.clone(),
                    line: d.line,
                    directive: "ProxyJump".to_string(),
                    value: raw.to_string(),
                    expected: "[user@]host[:port], comma separated",
                });
            }
        }
    }

    /// The command line, applied **before** the file.
    ///
    /// ## Why before
    ///
    /// Because the command line is **obtained first** and `ssh_config(5)`'s rule
    /// is "the first obtained value for each parameter is used". A value given
    /// on the command line therefore **wins** over the same value in the file —
    /// which is what `ssh -o Port=2222` does with a config that says
    /// `Port 2200`.
    ///
    /// ## Why the algorithm lists are **not** here
    ///
    /// Because they are the one kind of directive that is **not**
    /// first-obtained-value: the last one wins, because `+` and `-` have to see
    /// all the previous ones. A command line that named an algorithm would
    /// therefore be overwritten by the file's — the opposite of every other
    /// directive and the opposite of what the person asked for. So the
    /// algorithm lists of the command line are applied **after** the file, by
    /// [`Walk::apply_command_line_algorithms`].
    ///
    /// ## The list directives
    ///
    /// `IdentityFile` and the other lists **accumulate**, so the command line's
    /// entry is the **first** one and the file's follow it. That is the order
    /// the keys are tried in, and the command line's key is the one the person
    /// named on this run.
    fn apply_command_line(&mut self) {
        let opts = self.opts;
        for (key, value) in &opts.command_line {
            if is_algo_directive(key) {
                continue;
            }
            // The **forwarding directives** of the command line are the same
            // rule as the file's lines: a `-o LocalForward=…` is a forward, and
            // it is collected with the command line's own name as its place.
            if let Some(kind) = crate::forwards::ForwardKind::of_key(key) {
                self.forwards
                    .push(crate::forwards::ForwardDirective::in_command_line(
                        kind, value,
                    ));
            }
            self.apply_command_line_directive(key, value);
        }
    }

    /// The algorithm lists of the command line, applied **after** the file.
    ///
    /// See [`Walk::apply_command_line`] for why they are not applied with the
    /// rest: the last one wins, so the command line has to be last to win.
    fn apply_command_line_algorithms(&mut self) {
        let opts = self.opts;
        for (key, value) in &opts.command_line {
            if !is_algo_directive(key) {
                continue;
            }
            self.apply_command_line_directive(key, value);
        }
    }

    /// One directive of the command line, as a directive of a file.
    ///
    /// It is a [`Directive`] like any other, so it goes through the **same**
    /// `apply` — the same first-obtained-value rule, the same expansion of
    /// `%h`, the same `ProxyJump` rule. The only thing that is different is
    /// where it is **reported** from: `<command line>` and no line number,
    /// because a command line has no lines.
    fn apply_command_line_directive(&mut self, key: &str, value: &str) {
        let directive = Directive {
            key: key.to_string(),
            value: value.to_string(),
            line: 0,
            file: PathBuf::from(COMMAND_LINE_SOURCE),
        };
        // The context is updated **before** the value is applied, exactly as
        // in the walk: `%h` in a command-line `HostName` has to see the alias
        // the command line is about.
        self.ctx.update(&directive);
        self.apply(&directive, Source::CommandLine);
    }
}

impl TokenCtx {
    /// `%h`/`%r`/`%p` fill in while walking, in the **order from the file**:
    /// `ssh_config(5)` says that `%h` is the "currently known" hostname, so
    ///
    /// ```text
    /// Host foo
    ///     Include %h.conf     # reads foo.conf
    ///     HostName bar
    ///     Include %h.conf     # reads bar.conf
    /// ```
    ///
    /// resolves two **different** files out of the same block.
    fn update(&mut self, d: &Directive) {
        match d.key.to_ascii_lowercase().as_str() {
            "hostname" => {
                let v = crate::include::expand_tokens(&d.value, self);
                self.host = v;
            }
            "user" => {
                let v = crate::include::expand_tokens(&d.value, self);
                self.user = Some(v);
            }
            "port" => {
                let v = crate::include::expand_tokens(&d.value, self);
                self.port = Some(v.parse().unwrap_or(defaults::DEFAULT_SSH_PORT));
            }
            _ => {}
        }
    }
}

/// Resolves an alias into a fully described session by the rule
/// **first-obtained-value wins** (`ssh_config(5)`), including the `+`/`-`
/// semantics of the algorithms.
///
/// Relative `Include` paths resolve relative to `$HOME/.ssh`. For a config in
/// another directory use `resolve_with`.
pub fn resolve(cfg: &ParsedConfig, alias: &str) -> ResolvedHost {
    resolve_with(cfg, alias, &ResolveOpts::default())
}

pub fn resolve_with(cfg: &ParsedConfig, alias: &str, opts: &ResolveOpts) -> ResolvedHost {
    let mut walk = Walk::new(opts, Purpose::Resolve, alias);
    walk.seen = cfg.initial_seen();
    walk.files = cfg
        .source()
        .map(|p| vec![p.to_path_buf()])
        .unwrap_or_default();
    walk.diags.extend(cfg.diagnostics.clone());
    // The command line is **obtained first**, so it is applied before the file
    // is walked: a value given on the command line wins over the same value in
    // the config (`ssh_config(5)`: "the first obtained value for each
    // parameter is used").
    walk.apply_command_line();
    walk.walk(&cfg.stream, 0);
    walk.apply_command_line_algorithms();
    // The algorithm lists are the one kind of directive that is **not**
    // first-obtained-value, so the command line's are applied after the file —
    // otherwise the file would overwrite the command line, which is the
    // opposite of what the person asked for.
    walk.apply_command_line_algorithms();
    // `walk.diags` already carries `cfg.diagnostics` (`walk.diags.extend(..)`
    // above), so the same vector is **not passed** a second time: `finish` does
    // `diags.extend(walk.diags)` at the start and the final list was
    // `cfg ++ (cfg ++ …)`. It is visible in `emt show --json` as two
    // identical elements of the `diagnostics` array.
    finish(walk, alias, Vec::new())
}

/// The type `resolve` understands for a scalar directive.
///
/// The set is **exactly** what `finish` can interpret — not wider (then
/// `validate` would report errors that `resolve` does not see) and not narrower
/// (then `validate` would be quieter than `resolve`, which was the real bug).
///
/// Deliberately **no** `ForwardAgent`: `ssh_config(5)` says "The argument may be
/// yes, no, an explicit path to an agent socket or the name of an environment
/// variable", so a closed list of values for it would not be accurate — every
/// socket path would be a "bad value". The check exists only where the set of
/// values is finite and known from the documentation.
fn value_type(key: &str) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    Some(match key.as_str() {
        "identitiesonly"
        | "pubkeyauthentication"
        | "passwordauthentication"
        | "kbdinteractiveauthentication"
        // Before it was read at all, `HashKnownHosts maybe` parsed fine and only
        // decided what the client wrote.
        | "hashknownhosts" => "yes|no",
        // `Port 0` is not the default port: `ssh` rejects it ("Bad port '0'",
        // exit 255). Therefore a range, not only a type.
        "port" => "1..=65535",
        "numberofpasswordprompts" => "u8",
        "stricthostkeychecking" => "yes|no|accept-new|ask|off",
        _ => return None,
    })
}

/// Whether a value matches the type from `value_type`. `None` means "I do not
/// know this type" (not an error), `Some((value, expected))` means "the value
/// does not match" and carries a message about the expected shape for
/// `BadValue`.
fn value_mismatch(key: &str, value: &str) -> Option<(String, &'static str)> {
    let expected = value_type(key)?;
    let v = value.trim().to_ascii_lowercase();
    let ok = match expected {
        "yes|no" => matches!(v.as_str(), "yes" | "no" | "true" | "false"),
        "yes|no|accept-new|ask|off" => {
            matches!(
                v.as_str(),
                "yes" | "no" | "true" | "false" | "accept-new" | "ask" | "off"
            )
        }
        "1..=65535" => v.parse::<u16>().is_ok_and(|p| p != 0),
        "u8" => v.parse::<u8>().is_ok(),
        _ => true,
    };
    if ok {
        None
    } else {
        Some((v, expected))
    }
}

/// `BadValue` for `scan_all` (`validate`): the place of the error is the file
/// and line from which the directive was read.
fn bad_value_at_line(d: &Directive) -> Option<Diagnostic> {
    let (v, expected) = value_mismatch(&d.key, &d.value)?;
    Some(Diagnostic::BadValue {
        file: d.file.clone(),
        line: d.line,
        directive: d.key.clone(),
        value: v,
        expected,
    })
}

/// `BadValue` with the **real** place of the error: the line from which the
/// value was taken.
///
/// Before the change this stood as `PathBuf::from("<merged>")` and `line: 0` — an
/// invented location in a message which by its purpose is supposed to say "skip
/// to this line". Only a value that has **no** origin falls to `<merged>`, and
/// for a directive from a file that cannot happen (`apply` writes `origins`
/// together with the value).
fn bad_value(
    directive: &str,
    bad: String,
    expected: &'static str,
    acc: &Accumulator,
    alias: &str,
) -> Diagnostic {
    let (file, line) = match acc.origins.get(&directive.to_ascii_lowercase()) {
        Some(o) => (o.file.clone(), o.line),
        None => (PathBuf::from(format!("<config for {alias}>")), 0),
    };
    Diagnostic::BadValue {
        file,
        line,
        directive: directive.to_string(),
        value: bad,
        expected,
    }
}

/// The methods of a `PreferredAuthentications` value that this build does
/// **not** implement — the names as the config wrote them.
///
/// The empty entries are ignored and the comparison is case-insensitive, for
/// the reason [`names_only`] gives.
fn unsupported_auth_methods(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter(|part| crate::unsupported::auth_method_spec_for(part).is_some())
        .map(|part| part.to_string())
        .collect()
}

/// The diagnostic for a method this build does not implement, with the
/// **real** place of the error: the line the directive was written on.
fn unsupported_auth_method(method: &str, acc: &Accumulator, alias: &str) -> Diagnostic {
    let (file, line) = match acc.origins.get("preferredauthentications") {
        Some(o) => (o.file.clone(), o.line),
        None => (PathBuf::from(format!("<config for {alias}>")), 0),
    };
    Diagnostic::UnsupportedAuthMethod {
        file,
        line,
        method: method.to_string(),
    }
}

/// The diagnostics for the methods this build does not implement, for
/// `scan_all` (`validate` and the window's diagnostics panel): the place of
/// the error is the file and the line from which the directive was read.
///
/// **One diagnostic per method** — a list that names two of them says two
/// things, and a report that named only the first would hide the second.
fn unsupported_auth_at_line(d: &Directive) -> Vec<Diagnostic> {
    if !d.key.eq_ignore_ascii_case("PreferredAuthentications") {
        return Vec::new();
    }
    unsupported_auth_methods(&d.value)
        .into_iter()
        .map(|method| Diagnostic::UnsupportedAuthMethod {
            file: d.file.clone(),
            line: d.line,
            method,
        })
        .collect()
}

/// The common end of both passes: from the accumulator into `ResolvedHost`.
fn finish(walk: Walk<'_>, alias: &str, mut diags: Vec<Diagnostic>) -> ResolvedHost {
    let acc = walk.acc;
    diags.extend(walk.diags);
    // The directives this build does not honour, as the walk collected
    // them.
    let walk_unsupported = walk.unsupported;
    // The forwarding directives, as the walk collected them — and the ones the
    // **command line** named (`-o LocalForward=…`), which the walk's own
    // command-line pass collected.
    let walk_forwards = walk.forwards;

    // The keys in the accumulator are canonicalised to lower case (`apply`), so
    // they are read in lower case here too.
    let get = |key: &str| acc.first.get(&key.to_ascii_lowercase()).cloned();
    let list = |key: &str| acc.lists.get(&key.to_ascii_lowercase()).cloned();
    let get_bool = |key: &str, default: bool, diags: &mut Vec<Diagnostic>| match get(key) {
        None => default,
        Some(v) => match value_mismatch(key, &v) {
            None => matches!(v.to_ascii_lowercase().as_str(), "yes" | "true"),
            Some((bad, expected)) => {
                diags.push(bad_value(key, bad, expected, &acc, alias));
                default
            }
        },
    };

    let identities_only = get_bool("IdentitiesOnly", false, &mut diags);
    let pubkey_auth = get_bool("PubkeyAuthentication", true, &mut diags);
    let password_auth = get_bool("PasswordAuthentication", true, &mut diags);
    let kbd_interactive_auth = get_bool("KbdInteractiveAuthentication", true, &mut diags);
    let forward_agent = match get("ForwardAgent") {
        None => ForwardPolicy::No,
        Some(value) => {
            // `ssh_config(5)`: the value is `yes`, `no`, `ask` **or the path to
            // an agent socket**. A path is a decision to forward — the person
            // wrote down *which* agent — so it is `yes`.
            match ForwardPolicy::parse(&value) {
                Some(policy) => policy,
                None => ForwardPolicy::Yes,
            }
        }
    };

    // `AddKeysToAgent` — **raw**, because the four words are the engine's
    // decision (`emuterra_sshcore::AddKeysPolicy`) and the config crate must
    // not hold a second copy of them. Absent means the directive was not
    // named, and the engine's own default is `no`.
    let add_keys_to_agent = get("AddKeysToAgent");

    let auth = match get("PreferredAuthentications").as_deref() {
        // `keyboard-interactive` **alone** is its own policy. It has to come
        // first: the arms below would count the method as a key and put a
        // password attempt in front of the question the server asks.
        Some(v) if kbd_interactive_auth && names_only(v, "keyboard-interactive") => {
            AuthPolicy::KeyboardInteractiveOnly
        }
        Some(v)
            if v.split(',')
                .any(|m| m.trim().eq_ignore_ascii_case("password")) =>
        {
            let keys = v.split(',').any(|m| {
                m.trim().eq_ignore_ascii_case("publickey")
                    || m.trim().eq_ignore_ascii_case("keyboard-interactive")
            });
            if keys && !pubkey_auth {
                AuthPolicy::PasswordOnly
            } else if keys {
                AuthPolicy::KeyThenPassword
            } else {
                AuthPolicy::PasswordOnly
            }
        }
        _ if !pubkey_auth => AuthPolicy::PasswordOnly,
        _ if !password_auth && !kbd_interactive_auth => AuthPolicy::KeyOnly,
        _ => AuthPolicy::KeyThenPassword,
    };

    // **Where the keyboard-interactive method stands.** The config's own
    // `PreferredAuthentications` decides it (`ssh_config(5)`: the directive
    // "specifies the order in which the client should try authentication
    // methods"), and `ssh(1)`'s order — publickey, keyboard-interactive,
    // password — is what a config that says nothing gets.
    let kbd_interactive_order = match get("PreferredAuthentications").as_deref() {
        Some(v) if names_after(v, "keyboard-interactive", "password") => {
            KbdInteractiveOrder::AfterPassword
        }
        _ => KbdInteractiveOrder::BeforePassword,
    };

    let control_master = match get("ControlMaster") {
        None => false,
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "yes" | "true" | "auto" | "autoask" => true,
            "no" | "false" | "off" | "ask" => false,
            _ => {
                diags.push(bad_value(
                    "ControlMaster",
                    value,
                    "yes, no, auto or autoask",
                    &acc,
                    alias,
                ));
                false
            }
        },
    };
    let compression = get_bool("Compression", false, &mut diags);
    let control_persist_seconds = match get("ControlPersist") {
        None => None,
        Some(value) => match value.trim().to_ascii_lowercase().as_str() {
            "yes" | "true" => None,
            "no" | "false" | "off" | "0" => None,
            seconds => match seconds.parse::<u64>() {
                Ok(seconds) if seconds > 0 => Some(seconds),
                _ => {
                    diags.push(bad_value(
                        "ControlPersist",
                        value,
                        "yes, no or a number of seconds",
                        &acc,
                        alias,
                    ));
                    None
                }
            },
        },
    };

    // The methods of `PreferredAuthentications` that this build does **not**
    // implement — reported, because a method that is dropped in silence is a
    // method the person believes is in force.
    if let Some(v) = get("PreferredAuthentications").as_deref() {
        for method in unsupported_auth_methods(v) {
            diags.push(unsupported_auth_method(&method, &acc, alias));
        }
    }

    let port = match get("Port") {
        None => defaults::DEFAULT_SSH_PORT,
        Some(v) => match value_mismatch("Port", &v) {
            // `0` is already excluded above (`is_ok_and(..)`), so `unwrap_or` here
            // is not a silent acceptance of a bad value but a boundary case.
            None => v
                .trim()
                .parse::<u16>()
                .unwrap_or(defaults::DEFAULT_SSH_PORT),
            Some((bad, expected)) => {
                diags.push(bad_value("Port", bad, expected, &acc, alias));
                defaults::DEFAULT_SSH_PORT
            }
        },
    };

    // An unknown `StrictHostKeyChecking` value earlier silently became `Ask` —
    // the same kind of loss as `Port`: the user meant something else and got
    // "ask for confirmation" without a message. Now it is reported, as are the
    // other scalar values.
    let strict = match get("StrictHostKeyChecking") {
        None => StrictMode::Ask,
        Some(v) => match value_mismatch("StrictHostKeyChecking", &v) {
            None => match v.trim().to_ascii_lowercase().as_str() {
                "no" | "off" => StrictMode::No,
                "yes" => StrictMode::Yes,
                "accept-new" => StrictMode::AcceptNew,
                _ => StrictMode::Ask,
            },
            Some((bad, expected)) => {
                diags.push(bad_value(
                    "StrictHostKeyChecking",
                    bad,
                    expected,
                    &acc,
                    alias,
                ));
                StrictMode::Ask
            }
        },
    };

    let password_prompts = match get("NumberOfPasswordPrompts") {
        Some(v) => match value_mismatch("NumberOfPasswordPrompts", &v) {
            None => v
                .trim()
                .parse::<u8>()
                .unwrap_or(defaults::DEFAULT_PASSWORD_PROMPTS),
            Some((bad, expected)) => {
                diags.push(bad_value(
                    "NumberOfPasswordPrompts",
                    bad,
                    expected,
                    &acc,
                    alias,
                ));
                defaults::DEFAULT_PASSWORD_PROMPTS
            }
        },
        None => defaults::DEFAULT_PASSWORD_PROMPTS,
    };

    let algo = |key: &str, base: &[&str]| -> Vec<String> {
        match acc.algos.get(&key.to_ascii_lowercase()) {
            Some(v) => AlgoList::parse(v).materialize(base),
            None => base.iter().map(|s| s.to_string()).collect(),
        }
    };

    // The chain of hops — empty when the config names none, and also when it
    // says `none` (which clears an inherited chain).
    let proxy_jump = match &acc.proxy_jump {
        ProxyJumpState::Hops(hops) => hops.clone(),
        ProxyJumpState::CommandLine(hops) => hops.clone(),
        ProxyJumpState::Unset | ProxyJumpState::Cleared => Vec::new(),
    };

    ResolvedHost {
        alias: alias.to_string(),
        hostname: get("HostName").unwrap_or_else(|| alias.to_string()),
        port,
        user: get("User").unwrap_or_else(defaults::default_user),
        identity_files: list("IdentityFile").unwrap_or_default(),
        identities_only,
        auth,
        kbd_interactive_order,
        pubkey_auth,
        password_auth,
        kbd_interactive_auth,
        password_prompts,
        kex: algo("KexAlgorithms", defaults::DEFAULT_KEX),
        host_keys: algo("HostKeyAlgorithms", defaults::DEFAULT_HOST_KEYS),
        ciphers: algo("Ciphers", defaults::DEFAULT_CIPHERS),
        macs: algo("MACs", defaults::DEFAULT_MACS),
        known_hosts_files: list("UserKnownHostsFile")
            .unwrap_or_else(|| vec![format!("{}/known_hosts", defaults::DEFAULT_SSH_DIR)]),
        global_known_hosts_files: list("GlobalKnownHostsFile").unwrap_or_default(),
        hash_known_hosts: get_bool("HashKnownHosts", false, &mut diags),
        forward_agent,
        add_keys_to_agent,
        strict_host_key_checking: strict,
        proxy_jump,
        proxy_command: get("ProxyCommand"),
        origins: acc.origins,
        diagnostics: diags,
        // The directives this build does not honour — collected by the
        // walk, so they carry the file and the line of every one of them.
        unsupported: walk_unsupported,
        forwards: walk_forwards,
        control_master,
        control_persist_seconds,
        compression,
    }
}

/// An alias is concrete if it is not a pattern (`*`, `?`) and not a negation
/// (`!`) — the same criterion as for `emt hosts`, but at the place where
/// **one** alias context is needed and not the whole list of hosts.
fn concrete(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.starts_with('!') && !pattern.contains(['*', '?'])
}

/// The verdict of one `Host` block's patterns for one alias: does the block
/// apply, and did a negation exclude the alias?
///
/// ## Why this is a **shared** answer
///
/// Because the rule — "a negated pattern that matches excludes the alias, a
/// positive one that matches includes it" — is the rule [`host_matches`]
/// applies, and it is the rule the **resolution** walks.
///
/// ## Why the negation is **named**
///
/// Because "this block does not apply" and "this block does not apply
/// **because** `!secret` excluded the host" are different facts, and a person
/// reading a configuration wants the second one: the negation is the line in
/// their file that keeps a host out of a wildcard block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockVerdict {
    /// Whether the block applies to the alias.
    pub applies: bool,
    /// The negated pattern that excluded the alias, when one did.
    pub excluded_by: Option<String>,
}

/// The verdict of one block's patterns for one alias — see [`BlockVerdict`].
pub fn block_verdict(patterns: &[String], alias: &str) -> BlockVerdict {
    for pattern in patterns {
        if let Some(rest) = pattern.strip_prefix('!') {
            if pattern_matches(rest, alias) {
                return BlockVerdict {
                    applies: false,
                    excluded_by: Some(pattern.clone()),
                };
            }
        }
    }
    BlockVerdict {
        applies: host_matches(patterns, alias),
        excluded_by: None,
    }
}

/// `ssh_config(5)` pattern matching: `*`, `?` and the negation `!` (one
/// non-negated must match, no negated one may). The roles are
/// case-insensitive.
pub fn host_matches(patterns: &[String], alias: &str) -> bool {
    let mut positive = false;
    for p in patterns {
        if let Some(rest) = p.strip_prefix('!') {
            if pattern_matches(rest, alias) {
                return false;
            }
        } else if pattern_matches(p, alias) {
            // `Host a b`: the block applies when **any** positive pattern
            // matches (and no negated one does) — not when all of them do.
            positive = true;
        }
    }
    positive || patterns.is_empty()
}

fn pattern_matches(pattern: &str, alias: &str) -> bool {
    // Exact Host names are by far the common case. `resolve` checks each
    // configured block for every listed alias, so lowercasing both strings
    // and building the glob matcher's character buffers here used to repeat
    // thousands of short-lived allocations for a typical hosts listing.
    // Keep wildcard matching on the same path so its existing semantics stay
    // unchanged.
    if !pattern.contains(['*', '?', '[']) {
        return pattern.eq_ignore_ascii_case(alias);
    }
    glob_matches(&pattern.to_ascii_lowercase(), &alias.to_ascii_lowercase())
}

/// Whether a `Match` section holds at all for the alias.
///
/// The earlier shape (`conditions.iter().any(..)`) returned `false` for an empty
/// set, so such a section was **silently inert**: a user who writes `Match` +
/// `Compression yes` believes they have set compression, they have not, and
/// nobody tells them. For `~/.ssh/config` a silently wrong value is worse than a
/// loud error.
///
/// `host` and `originalhost` look at **different** things (`ssh_config(5)`: "The
/// criteria for the host keyword are matched against the target hostname, after
/// any substitution by the Hostname or CanonicalizeHostname options. The
/// originalhost keyword matches against the hostname as it was specified on the
/// command-line."), and the earlier shape found them on the same argument — the
/// alias.
///
/// `host` is `ctx.host`, that is the "remote hostname **currently known**", and not
/// always the alias. That not only follows the specification: it follows the order
/// from the file too. `CanonicalizeHostname` exists as a known directive but is not
/// implemented, so there is no canonicalization and the "target hostname" is exactly
/// what `HostName` gives. On a real machine (`ssh -G`, OpenSSH_10.2p1):
///
/// ```text
/// Host web              # r.conf → port 2200   (condition 10.0.0.1, after HostName)
///     HostName 10.0.0.1
/// Match host 10.0.0.1
///     Port 2200
///
/// Host web              # t.conf → port 22     (condition web, after HostName)
///     HostName 10.0.0.1
/// Match host web
///     Port 2200
/// ```
///
/// So after the `HostName` line the alias no longer passes `Match host`, while
/// as long as it is unknown `ctx.host` **is** what the user called it with — both
/// cases fall into the same expression. Before the change `host` always looked at
/// the alias, so the last case worked and the first did not.
///
/// Every criterion on a `Match` line has to hold (`ssh_config(5)` ANDs them);
/// an empty condition list is a bare `Match` and holds. A criterion this walk
/// does not evaluate contributes `false`, so a section with an unevaluated
/// criterion never applies — we cannot prove it holds.
///
/// A criterion's values are a pattern-list: `!` negates a pattern (also across
/// a comma list, as `ssh_config(5)` writes one), and a name matches only when
/// a positive pattern matches it and no negated pattern does.
///
/// `pub(crate)`: the **scanner** of the unsupported directives asks the same
/// question (`crate::unsupported`), and a second implementation of "does this
/// section apply to this alias" would be a second answer to one question.
pub(crate) fn match_applies(conditions: &[MatchCondition], alias: &str, host: &str) -> bool {
    conditions.iter().all(|c| match c.kind.as_str() {
        "host" => criterion_matches(&c.values, host),
        "originalhost" => criterion_matches(&c.values, alias),
        "all" => true,
        // A criterion we do not evaluate contributes neither to "holds".
        // **Not** means "unknown": `exec`, `user`, `canonical` and the rest
        // are legitimate criteria per `ssh_config(5)`, this walk just does
        // not know how to read them. The difference between what the parser
        // recognises and what is evaluated here is reported by `parser` as
        // `UnsupportedMatch`, through `criterion_is_evaluated` — not through
        // this `_` arm.
        _ => false,
    })
}

/// One `Match` criterion's values as a pattern-list: a name matches when a
/// positive pattern matches it and no negated one does. A pattern-list with no
/// positive match does not match.
fn criterion_matches(values: &[String], name: &str) -> bool {
    let mut positive = false;
    for value in values {
        for pattern in value.split(',').filter(|p| !p.is_empty()) {
            if let Some(rest) = pattern.strip_prefix('!') {
                if pattern_matches(rest, name) {
                    return false;
                }
            } else if pattern_matches(pattern, name) {
                positive = true;
            }
        }
    }
    positive
}

/// The criteria `match_applies` **actually** evaluates.
///
/// This is the only source of truth about what a `Match` section knows how to
/// interpret, and therefore the two ways are tied together: `match_applies` has
/// an arm for each of these criteria (every other one falls into
/// `_ => false`), and `parser` reports as `UnsupportedMatch` exactly what this
/// list **does not** contain. The list is public because the message that
/// `emt validate` prints must state the same set of supported criteria and
/// not its own copy.
///
/// `final` is **not** here because it is kept during the walk as a flag
/// (`MatchBlock::is_final`), not as a condition: in the only pass `resolve` knows
/// it is always satisfied, so the section is not unapplied because of it and it
/// needs no report.
pub const EVALUATED_CRITERIA: [&str; 3] = ["all", "host", "originalhost"];

/// Whether `match_applies` understands this criterion.
pub fn criterion_is_evaluated(kind: &str) -> bool {
    EVALUATED_CRITERIA.contains(&kind)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;
    use std::path::Path;

    fn r(src: &str, alias: &str) -> ResolvedHost {
        resolve(&parse(src, Path::new("t.conf")), alias)
    }

    /// The identity file of a **quoted** value keeps its trailing space.
    ///
    /// The name of a key can end with a space, and the config that names it
    /// says so in quotes. The resolution must hand the path over as it was
    /// written — a trimmed path names another file.
    #[test]
    fn a_quoted_identity_file_keeps_its_trailing_space() {
        let host = r("Host x\n    IdentityFile \"/keys/id \"\n", "x");
        assert_eq!(host.identity_files, ["/keys/id "]);
    }

    #[test]
    fn a_config_without_includes_does_not_seed_the_cycle_guard() {
        let cfg = parse("Host web-1\n    User tester\n", Path::new("fixture/config"));
        assert!(cfg.initial_seen().is_empty());
    }

    /// FIX-4: `EVALUATED_CRITERIA` and the arms of `match_applies` are **the
    /// same** list.
    ///
    /// `EVALUATED_CRITERIA` exists so that `parser` knows what to report as
    /// `UnsupportedMatch`. If it diverges from the arms in `match_applies`, two
    /// bugs appear at once and both are silent:
    ///
    /// * a criterion that `match_applies` evaluates but that is not in the list →
    ///   the user gets a "we do not evaluate this" report for a condition that
    ///   **holds** (that was the original bug with `Match host 10.0.0.1`);
    /// * a criterion that is in the list but that `match_applies` does not
    ///   evaluate → the user gets no report for a section that is silently not
    ///   applied.
    ///
    /// That is why this test does not read the list and compare it with itself,
    /// but **calls `match_applies`**: for each criterion it constructs a
    /// condition whose result would be `true` if `match_applies` understood it,
    /// and requires the result to be equal to `criterion_is_evaluated`. They can
    /// no longer diverge silently.
    ///
    /// The check for each criterion from `MAN` goes through `is_condition_keyword`
    /// (`parser`), not through a hardcoded list: the list of criteria must have
    /// **one** source, and that is `ssh_config(5)`, not this test.
    #[test]
    fn evaluated_criteria_agree_with_match_applies() {
        const FROM_SSH_CONFIG_5: &[&str] = &[
            "canonical",
            "exec",
            "localnetwork",
            "host",
            "originalhost",
            "tag",
            "command",
            "user",
            "localuser",
            "version",
            "sessiontype",
            "all",
        ];
        for k in FROM_SSH_CONFIG_5 {
            assert!(
                crate::parser::is_condition_keyword(k),
                "`{k}` must be in the list of criteria from `ssh_config(5)`"
            );
            // A value that would match anything (`*`), so the only reason for
            // `false` is that `match_applies` does not understand that criterion.
            let probe = [MatchCondition {
                kind: k.to_string(),
                values: vec!["*".to_string()],
            }];
            assert_eq!(
                match_applies(&probe, "web", "10.0.0.1"),
                criterion_is_evaluated(k),
                "`{k}`: the list the parser reports and the arms of `match_applies` are not \
                 the same — the user would get a report for a condition that holds, or would lose \
                 it for one that does not"
            );
        }
    }

    /// A bare `Match` and an empty list of conditions hold regardless of the
    /// criteria — that is the limit from the previous task and here it is a pin,
    /// not a new claim.
    #[test]
    fn an_empty_condition_list_is_evaluated_unconditionally() {
        assert!(
            match_applies(&[], "web", "10.0.0.1"),
            "a bare `Match` is per `ssh_config(5)` the same as `Match all`"
        );
    }

    #[test]
    fn first_obtained_value_wins_over_later_block() {
        let h = r("Host *\n    Port 2200\nHost web\n    Port 2222\n", "web");
        assert_eq!(h.port, 2200, "`Host *` is read first, its value wins");
    }

    #[test]
    fn origin_records_the_winning_line() {
        let h = r("Host *\n    Port 2200\nHost web\n    Port 2222\n", "web");
        assert_eq!(h.origins["port"].line, 2);
    }

    #[test]
    fn negation_pattern_excludes_alias() {
        let h = r("Host * !secret\n    User shared\n", "secret");
        assert_eq!(
            h.user,
            defaults::default_user(),
            "'!' excludes the alias from the block"
        );
    }

    #[test]
    fn a_host_line_with_several_aliases_applies_to_each_of_them() {
        let src = "Host db-1 db-2\n  HostName 192.0.2.22\n  Port 2200\n";
        for alias in ["db-1", "db-2"] {
            let h = r(src, alias);
            assert_eq!(h.hostname, "192.0.2.22", "{alias}");
            assert_eq!(h.port, 2200, "{alias}");
        }
        assert_eq!(r(src, "db-3").hostname, "db-3");
    }

    #[test]
    fn negation_still_applies_to_matching_aliases() {
        let h = r("Host * !secret\n    User shared\n", "public");
        assert_eq!(h.user, "shared");
    }

    #[test]
    fn the_verdict_of_a_block_names_the_negation_that_excluded_the_alias() {
        let patterns = vec!["*".to_string(), "!secret".to_string()];
        let excluded = super::block_verdict(&patterns, "secret");
        assert!(!excluded.applies, "the negation excludes the alias");
        assert_eq!(
            excluded.excluded_by.as_deref(),
            Some("!secret"),
            "and the negation is named"
        );
        let included = super::block_verdict(&patterns, "public");
        assert!(included.applies, "the wildcard applies to the other alias");
        assert_eq!(included.excluded_by, None);
        assert!(
            !super::block_verdict(&["other".to_string()], "public").applies,
            "a block that does not match does not apply"
        );
    }

    #[test]
    fn defaults_when_nothing_configured() {
        let h = r("Host x\n", "x");
        assert_eq!(h.port, 22);
        assert_eq!(h.user, defaults::default_user());
        assert_eq!(h.password_prompts, defaults::DEFAULT_PASSWORD_PROMPTS);
        assert!(h.pubkey_auth && h.password_auth);
        assert_eq!(h.kex, defaults::DEFAULT_KEX);
        assert!(!h.control_master);
        assert_eq!(h.control_persist_seconds, None);
        assert!(!h.compression);
    }

    #[test]
    fn control_master_and_persist_are_resolved_from_ssh_config() {
        let h = r(
            "Host shared\n    ControlMaster auto\n    ControlPersist 45\n    Compression yes\n",
            "shared",
        );
        assert!(h.control_master);
        assert_eq!(h.control_persist_seconds, Some(45));
        assert!(h.compression);
        assert!(h.diagnostics.is_empty());
    }

    #[test]
    fn plus_prefixed_cipher_list_survives_resolve() {
        let h = r(
            "Host legacy-1\n    Ciphers +aes128-cbc,3des-cbc\n",
            "legacy-1",
        );
        assert!(h.ciphers.iter().any(|c| c == "3des-cbc"));
        assert!(
            h.ciphers
                .iter()
                .any(|c| c == "chacha20-poly1305@openssh.com"),
            "the default list must stay alongside the user's one"
        );
    }

    #[test]
    fn minus_prefixed_legacy_kex_removes_from_defaults() {
        let h = r(
            "Host x\n    KexAlgorithms -diffie-hellman-group14-sha256\n",
            "x",
        );
        assert!(!h.kex.iter().any(|k| k == "diffie-hellman-group14-sha256"));
    }

    #[test]
    fn plain_list_replaces_defaults() {
        let h = r("Host x\n    Ciphers 3des-cbc,aes128-cbc\n", "x");
        assert_eq!(h.ciphers, ["3des-cbc", "aes128-cbc"]);
    }

    #[test]
    fn preferred_keyboard_interactive_alone_is_its_own_policy() {
        // The fixture's `fixture-kbdint` host. Before the variant existed
        // this resolved to `KeyThenPassword`, and the proof's real connect
        // was asked for a password first and ended with *"No password was
        // provided for this session"* — the server's own question was never
        // put on the screen.
        let h = r(
            "Host kbd\n    PubkeyAuthentication no\n    \
             PreferredAuthentications keyboard-interactive\n    \
             KbdInteractiveAuthentication yes\n",
            "kbd",
        );
        assert_eq!(h.auth, AuthPolicy::KeyboardInteractiveOnly);
        // The spelling is the config's, and a list that also names another
        // method is not this policy.
        let mixed = r(
            "Host both\n    PreferredAuthentications password,keyboard-interactive\n",
            "both",
        );
        assert_eq!(mixed.auth, AuthPolicy::KeyThenPassword);
    }

    #[test]
    fn pubkey_authentication_no_with_password_pref_is_password_only() {
        let h = r(
            "Host legacy-1\n    PubkeyAuthentication no\n    PreferredAuthentications password\n",
            "legacy-1",
        );
        assert_eq!(h.auth, AuthPolicy::PasswordOnly);
        assert!(!h.pubkey_auth);
    }

    #[test]
    fn bad_port_is_diagnostic_and_falls_back() {
        let h = r("Host x\n    Port notanumber\n", "x");
        assert_eq!(h.port, 22);
        assert!(h.diagnostics.iter().any(|d| matches!(
            d,
            Diagnostic::BadValue {
                expected: "1..=65535",
                ..
            }
        )));
    }

    #[test]
    fn identity_files_accumulate_across_blocks() {
        let h = r(
            "Host *\n    IdentityFile ~/.ssh/common\nHost x\n    IdentityFile ~/.ssh/specific\n",
            "x",
        );
        assert_eq!(h.identity_files, ["~/.ssh/common", "~/.ssh/specific"]);
    }

    #[test]
    fn strict_host_key_checking_is_parsed() {
        assert_eq!(
            r("Host x\n    StrictHostKeyChecking no\n", "x").strict_host_key_checking,
            StrictMode::No
        );
        assert_eq!(
            r("Host x\n    StrictHostKeyChecking accept-new\n", "x").strict_host_key_checking,
            StrictMode::AcceptNew
        );
        assert_eq!(r("Host x\n", "x").strict_host_key_checking, StrictMode::Ask);
    }

    #[test]
    fn unknown_alias_falls_back_to_defaults() {
        let h = r("Host other\n    User u\n", "nowhere");
        assert_eq!(h.hostname, "nowhere");
        assert_eq!(h.port, 22);
    }

    #[test]
    fn match_host_block_applies() {
        let h = r("Match host web\n    Port 2200\n", "web");
        assert_eq!(h.port, 2200);
    }

    #[test]
    fn header_directive_before_any_block_applies() {
        // The header of the file is a global part of the config, so such a
        // directive is applied and not reported as `BadValue`.
        let h = r("StrictHostKeyChecking no\nHost x\n    User u\n", "x");
        assert_eq!(h.strict_host_key_checking, StrictMode::No);
    }

    #[test]
    fn hostname_defaults_to_alias_and_can_be_overridden() {
        assert_eq!(
            r("Host x\n    HostName 10.0.0.1\n", "x").hostname,
            "10.0.0.1"
        );
    }

    #[test]
    fn origin_records_the_real_file_not_a_placeholder() {
        let cfg = parse(
            "Host x\n    Port 2200\n",
            Path::new("/etc/ssh/ssh_config.d/acme"),
        );
        let r = resolve(&cfg, "x");
        assert_eq!(
            r.origins["port"].file,
            std::path::PathBuf::from("/etc/ssh/ssh_config.d/acme")
        );
    }

    #[test]
    fn origins_are_keyed_case_insensitively() {
        let h = r("Host x\n    HostName 10.0.0.1\n", "x");
        assert!(
            h.origins.contains_key("hostname"),
            "the key is canonicalised to lower case: {:?}",
            h.origins.keys().collect::<Vec<_>>()
        );
    }

    #[test]
    fn origins_cover_every_applied_directive() {
        let h = r("Host x\n    User u\n    Port 22\n", "x");
        assert!(h.origins.contains_key("user"));
        assert!(h.origins.contains_key("port"));
    }

    #[test]
    fn user_known_hosts_defaults_to_dot_ssh() {
        let h = r("Host x\n", "x");
        assert_eq!(h.known_hosts_files, ["~/.ssh/known_hosts"]);
    }

    /// The user's files and the system files are read as **two** lists, in the order
    /// the design gives ("`UserKnownHostsFile` from the profile,
    /// `~/.ssh/known_hosts`, `~/.ssh/known_hosts2`, `/etc/ssh/ssh_known_hosts`, …"),
    /// and a `known_hosts` a distribution ships under `/etc/ssh` is a trust decision
    /// like any other.
    #[test]
    fn the_global_known_hosts_files_accumulate_and_default_to_none() {
        let none = r("Host x\n", "x");
        assert!(
            none.global_known_hosts_files.is_empty(),
            "the system paths are OpenSSH's default, and this parser does not invent them: {:?}",
            none.global_known_hosts_files
        );

        let two = r(
            "Host x\n    GlobalKnownHostsFile /etc/ssh/ssh_known_hosts\n\
             Host x\n    GlobalKnownHostsFile /etc/ssh/ssh_known_hosts2\n",
            "x",
        );
        assert_eq!(
            two.global_known_hosts_files,
            ["/etc/ssh/ssh_known_hosts", "/etc/ssh/ssh_known_hosts2"],
            "`GlobalKnownHostsFile` is a list: `ssh_config(5)` says the files are \
             \"processed in the order specified\", so keeping only the last one would \
             silently drop the first"
        );
    }

    /// `HashKnownHosts` decides whether an entry **this client writes** gets its host
    /// field hashed, so the default matters: `ssh_config(5)` says "The default value
    /// is \"no\"", and writing `|1|…` into a file the person reads by hand would be
    /// a surprise they never asked for.
    #[test]
    fn hash_known_hosts_is_off_until_the_config_asks_for_it() {
        assert!(!r("Host x\n", "x").hash_known_hosts);
        assert!(r("Host x\n    HashKnownHosts yes\n", "x").hash_known_hosts);
        assert!(!r("Host x\n    HashKnownHosts no\n", "x").hash_known_hosts);
        // `true` is accepted by `get_bool` for every boolean in this schema, so a
        // file that spells it that way must not silently turn hashing off.
        assert!(r("Host x\n    HashKnownHosts true\n", "x").hash_known_hosts);
    }

    /// A value that is neither is a diagnostic, not a silent `false` — the same rule
    /// `Port` and `StrictHostKeyChecking` already follow.
    #[test]
    fn a_bad_hash_known_hosts_value_is_reported() {
        let report = scan_src("Host x\n    HashKnownHosts maybe\n");
        assert!(
            has_bad_value(&report, "HashKnownHosts"),
            "the report must name the directive and the bad value: {:?}",
            report.diagnostics
        );
    }

    // =======================================================================
    // `origins` must point at the line that **has** the applied value
    // =======================================================================
    //
    // `ssh_config(5)`: "Keywords are case insensitive." The key was kept verbatim
    // (`apply`: `entry(d.key.clone())`), while `finish` reads `get("Port")`,
    // `get("HostName")`, `get("KexAlgorithms")` … in upper case. Therefore the
    // line `port 2222` is not applied (`Port` is read), but `origins` was
    // **overwritten** by that very line (`origins.insert(d.key.to_ascii_lowercase(),
    // ..)`).
    //
    // The user reads: "port 22, and that from line 4" — and line 4 says `2222`.
    // The origin not only fails to help, it accuses the wrong line.

    /// The first obtained value wins, and `origins` points at it — not at the line
    /// that wrote the same key with a different case.
    #[test]
    fn origins_do_not_name_the_line_that_has_the_opposite_value() {
        let h = r("Host x\n    Port 2200\nHost x\n    port 2222\n", "x");
        assert_eq!(
            h.port, 2200,
            "the first obtained value wins regardless of the upper/lower case of the key"
        );
        assert_eq!(
            h.origins["port"].line, 2,
            "the origin must be the line that says `Port 2200`, not the line that says `port 2222`"
        );
    }

    /// A scalar directive written in lower case is **applied**.
    #[test]
    fn a_lowercase_key_is_applied_as_a_scalar() {
        let h = r("Host x\n    port 2222\n", "x");
        assert_eq!(
            h.port, 2222,
            "`port` is the same key as `Port` (`ssh_config(5)`)"
        );
        assert_eq!(h.origins["port"].line, 2);
    }

    /// A list (`IdentityFile`) also accumulates in lower case — otherwise
    /// `identityfile` is kept in `lists["identityfile"]` while `finish` reads
    /// `lists["IdentityFile"]` and sees an empty list.
    #[test]
    fn a_lowercase_key_accumulates_as_a_list() {
        let h = r("Host x\n    identityfile ~/.ssh/a\n", "x");
        assert_eq!(
            h.identity_files,
            ["~/.ssh/a"],
            "the list is lost because it is read under a different key"
        );
    }

    /// And an algorithm list (`Ciphers`) — the last one wins, so `+`/`-` must see
    /// all previous ones; a split by case was read as "there is no user list" and
    /// returned the default.
    #[test]
    fn a_lowercase_key_is_applied_as_an_algo_list() {
        let h = r("Host x\n    ciphers 3des-cbc\n", "x");
        assert_eq!(
            h.ciphers,
            ["3des-cbc"],
            "the default list is not the user's list"
        );
    }

    /// A **pin**: a default value has no origin, and `origins` must say so by
    /// absence, not with an invented line.
    ///
    /// `emt show` for `user` without a `User` directive prints the value
    /// from `defaults::DEFAULT_USER` and the message `← default` (the origin from
    /// `cmd_show.rs::origin_of`, not from this crate). This test locks down that
    /// `origins` has nothing to offer there: the value is **not** from any line,
    /// so it must not carry any.
    #[test]
    fn a_default_value_has_no_origin() {
        let h = r("Host x\n", "x");
        assert_eq!(h.user, defaults::default_user());
        assert!(
            !h.origins.contains_key("user"),
            "a default value is not from a line: {:?}",
            h.origins
        );
    }

    // =======================================================================
    // `BadValue` must be reachable by the command whose job it is (`validate`)
    // =======================================================================
    //
    // `scan_all` (`Purpose::Scan`) does not call `apply`, so no value was resolved
    // and `BadValue` could **not appear** from `validate`: a config with `Port
    // notanumber` passed validation without a single message (`{ "diagnostics": [],
    // "hosts": 1 }`, exit 0).

    /// The scalar types `resolve` can read — the same set in both passes.
    fn scan_src(src: &str) -> ScanReport {
        parse(src, Path::new("t.conf")).scan_all(&ResolveOpts::new(Path::new("/none/ssh")))
    }

    fn has_bad_value(report: &ScanReport, directive: &str) -> bool {
        report
            .diagnostics
            .iter()
            .any(|d| matches!(d, Diagnostic::BadValue { directive: x, .. } if x == directive))
    }

    #[test]
    fn validate_sees_a_bad_port_value() {
        let report = scan_src("Host x\n    Port notanumber\n");
        assert!(
            has_bad_value(&report, "Port"),
            "`Port notanumber` is an error `validate` must report: {:?}",
            report.diagnostics
        );
    }

    #[test]
    fn validate_sees_a_bad_bool_value() {
        let report = scan_src("Host x\n    IdentitiesOnly maybe\n");
        assert!(
            has_bad_value(&report, "IdentitiesOnly"),
            "{:?}",
            report.diagnostics
        );
    }

    #[test]
    fn validate_sees_a_bad_password_prompt_count() {
        let report = scan_src("Host x\n    NumberOfPasswordPrompts abc\n");
        assert!(
            has_bad_value(&report, "NumberOfPasswordPrompts"),
            "{:?}",
            report.diagnostics
        );
    }

    #[test]
    fn validate_sees_an_unknown_strict_host_key_checking_value() {
        let report = scan_src("Host x\n    StrictHostKeyChecking nonsense\n");
        assert!(
            has_bad_value(&report, "StrictHostKeyChecking"),
            "an unknown value silently turned into `ask`: {:?}",
            report.diagnostics
        );
    }

    /// `Port 0` is a bad value, not "the default port".
    ///
    /// `ssh` was measured on this machine: `ssh -G -F p0.conf x` →
    /// `p0.conf line 2: Bad port '0'.` + `terminating, 1 bad configuration
    /// options`, exit **255**. With us `0` silently fell to the default 22 — the
    /// same class of loss as `Port notanumber`, only without a message. It is in
    /// the same `value_type` set, so `validate` and `resolve` see the same thing.
    #[test]
    fn port_zero_is_reported_as_a_bad_value() {
        let report = scan_src("Host x\n    Port 0\n");
        assert!(
            has_bad_value(&report, "Port"),
            "`ssh` rejects `Port 0` (exit 255); we must not silently turn it into 22: {:?}",
            report.diagnostics
        );
        assert_eq!(
            r("Host x\n    Port 0\n", "x").port,
            22,
            "the value that is used"
        );
    }

    /// A **pin**: a good value produces no diagnostic — `validate` must not be
    /// louder than `ssh`.
    #[test]
    fn validate_does_not_report_good_values() {
        let report = scan_src(concat!(
            "Host x\n",
            "    Port 222\n",
            "    IdentitiesOnly yes\n",
            "    StrictHostKeyChecking no\n",
            "    NumberOfPasswordPrompts 1\n",
        ));
        assert!(report.diagnostics.is_empty(), "{:?}", report.diagnostics);
    }

    /// `StrictHostKeyChecking off` is the same as `no` (`ssh_config(5)`: "If this
    /// flag is set to no or off").
    ///
    /// Before the change `off` fell into `Some(_) => StrictMode::Ask`, so a user
    /// who had **disabled** the host key check got "ask for confirmation" — and
    /// that silently. The map was changed precisely because the validation of
    /// values (`value_type`) was introduced in the same pass: if `off` were not
    /// accepted as a good value, `validate` would report a legal config as
    /// broken.
    #[test]
    fn strict_host_key_checking_off_behaves_like_no() {
        let h = r("Host x\n    StrictHostKeyChecking off\n", "x");
        assert_eq!(
            h.strict_host_key_checking,
            StrictMode::No,
            "`off` is `no` per `ssh_config(5)`; `Ask` would ask for a confirmation the user \
             does not want"
        );
    }

    /// A **pin**: legal values that `validate` must not report as an error.
    ///
    /// There are two so that the accuracy of the list is checked, and not so
    /// that it is more expensive: `off` (`ssh_config(5)` for
    /// `StrictHostKeyChecking`), and the path to the agent for `ForwardAgent`
    /// ("The argument may be yes, no, an explicit path to an agent socket or the
    /// name of an environment variable"). A closed list of values for
    /// `ForwardAgent` would be a **false positive** — that is the reason why that
    /// directive is not in `value_type`.
    #[test]
    fn validate_does_not_report_legal_values_from_ssh_config_man() {
        let report = scan_src(
            "Host x\n    StrictHostKeyChecking off\n    ForwardAgent /run/user/1000/agent.sock\n",
        );
        assert!(
            report.diagnostics.is_empty(),
            "a legal value must not be reported as an error: {:?}",
            report.diagnostics
        );
    }

    /// `BadValue` from `resolve` carries the **real** place of the error, not an
    /// invented one.
    ///
    /// Before the change `file` was `PathBuf::from("<merged>")` and `line` 0 — a
    /// value that does not exist in any file, in a message whose whole point is
    /// "click to skip to the line".
    #[test]
    fn bad_value_from_resolve_has_the_real_path_and_line() {
        let cfg = parse(
            "Host x\n    Port notanumber\n",
            Path::new("/etc/ssh/x.conf"),
        );
        let h = resolve(&cfg, "x");
        let d = h
            .diagnostics
            .iter()
            .find(|d| matches!(d, Diagnostic::BadValue { .. }))
            .expect("BadValue");
        assert!(
            matches!(d, Diagnostic::BadValue { file, line, .. }
                if file.as_os_str() == "/etc/ssh/x.conf" && *line == 2),
            "the message must point at the line that is wrong, got: {d:?}"
        );
    }

    /// `ResolvedHost.diagnostics` does not contain the same diagnostic twice.
    ///
    /// `resolve_with` put `cfg.diagnostics` into `walk.diags` (460), and then
    /// passed the same vector on into `finish` (462), which `extend`s it at the
    /// start — the final list was `cfg ++ (cfg ++ …)`. It is visible in
    /// `emt show --json` as two identical elements of the array.
    #[test]
    fn diagnostics_are_not_repeated() {
        let cfg = parse("Host x\n    UnknownThing 1\n", Path::new("t.conf"));
        let h = resolve(&cfg, "x");
        let from_parse = cfg
            .diagnostics
            .iter()
            .filter(|d| matches!(d, Diagnostic::UnknownDirective { .. }))
            .count();
        let in_resolve = h
            .diagnostics
            .iter()
            .filter(|d| matches!(d, Diagnostic::UnknownDirective { .. }))
            .count();
        assert_eq!(from_parse, 1, "before the change: the parser sees one");
        assert_eq!(
            in_resolve, from_parse,
            "the final list must not duplicate the source"
        );
    }
}
