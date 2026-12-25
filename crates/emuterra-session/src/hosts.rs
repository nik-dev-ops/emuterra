//! The list the window's sidebar shows: the **bookmarks** the person chose,
//! grouped by their group — and, one switch away, `~/.ssh/config`'s hosts as
//! well.
//!
//! ## Where this lives, and why not in `emuterra-core`
//!
//! This function is half config and half bookmarks, so it is here, and
//! `emuterra-core` will call it.
//!
//! ## The layers, and why all of them are kept
//!
//! So [`Layered`] is a list per attribute rather than a single value: the effective
//! value is the last layer, and the ones below it are what a window needs to answer
//! "where did this come from?".
//!
//! The bottom layer is the **schema's** default, not a blank. That is the point of
//! it: a user who never wrote `User` anywhere still gets a row, and the window can
//! say the value came from the schema rather than from nothing.
//!
//! ## The `ssh_config` layer names a file and a line
//!
//! The same `file:line` `emt show` already prints. The window and the command line naming the
//! same line is the point — a user who is told "the port is wrong" needs to know
//! *which* file says it, and in a config that `Include`s seven files there is no
//! other answer.
//!
//! ## What the sidebar lists — the decision
//!
//! [`SidebarSource::BookmarksAndConfig`] keeps the old tree one switch away
//! (`ui.sidebar_source`), so the change is reversible and a person who wants the
//! old behaviour has one line in `settings.toml`.
//!
//! ## An imported bookmark carries **no** values
//!
//! Such a bookmark contributes **no** layer — the row's stack is `default →
//! ssh_config`, and the config's own resolution is carried on the row
//! ([`HostEntry::resolved`]).

use crate::bookmarks::BookmarkStore;
use emuterra_sshconf::{
    AuthPolicy, IncludeLoader, ParsedConfig, ResolveOpts, ResolvedHost, ScanReport, StrictMode,
};
use std::collections::BTreeSet;
use std::path::Path;

/// The label a host with no group header gets.
///
/// Named in English and capitalised because the tree shows it beside real group
/// labels, and a row reading `ungrouped` next to `PROD` looks like a name somebody
/// chose rather than a bucket they did not.
pub const UNGROUPED: &str = "Ungrouped";

/// The label a bookmark with no `ssh_config` entry gets.
pub const BOOKMARKS: &str = "Bookmarks";

/// What the sidebar lists.
///
/// ## Why this is an enum and not a bool
///
/// Because the two names in `ui.sidebar_source` are `bookmarks` and
/// `bookmarks+config`, and a bool would have to be spelled twice in the schema
/// and once more in the code that reads it. The enum is the **one** list of the
/// names, and the schema's `allowed` list is read out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarSource {
    /// Only the bookmarks — the hosts the person chose.
    #[default]
    Bookmarks,
    /// The bookmarks **and** every host of `~/.ssh/config`.
    BookmarksAndConfig,
}

impl SidebarSource {
    /// The two names `ui.sidebar_source` accepts.
    ///
    /// A `const` and not a function, because the schema's `allowed` list is a
    /// `&'static [&'static str]` inside a `const` — the same reason
    /// `themes::ALL_THEME_NAMES` is a `const fn` and not a function.
    pub const ALL: &'static [&'static str] = &["bookmarks", "bookmarks+config"];

    /// The name this source is written as in `settings.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            SidebarSource::Bookmarks => "bookmarks",
            SidebarSource::BookmarksAndConfig => "bookmarks+config",
        }
    }

    /// The name → the source. `None` for a name the setting does not accept.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "bookmarks" => Some(SidebarSource::Bookmarks),
            "bookmarks+config" => Some(SidebarSource::BookmarksAndConfig),
            _ => None,
        }
    }
}

/// The source out of the settings.
///
/// The schema's own default when the file names something the setting does not
/// accept — a value `Settings::load` has already refused, so this is the
/// belt to that braces.
pub fn source_from_settings(settings: &crate::Settings) -> SidebarSource {
    settings
        .get("ui.sidebar_source")
        .and_then(|v| v.as_str())
        .and_then(SidebarSource::parse)
        .unwrap_or_default()
}

/// The kind of key a **rotation** generates — `ssh.keygen_type`.
///
/// ## Why the **name** and not the type
///
/// Because the vocabulary belongs to the engine
/// (`emuterra_sshcore::keygen::KeyType`) and this crate must not depend on
/// it: the edge would put `russh` and its 165 packages into the CLI's binary
/// closure, which `docs/budgets.md` budgets. The caller hands the name to
/// `KeyType::parse` — and the two lists are checked against each other by
/// `crates/emuterra-sshcore/tests/keygen_names.rs`.
pub fn keygen_type(settings: &crate::Settings) -> &str {
    settings
        .get_str("ssh.keygen_type")
        .unwrap_or_else(|| crate::defaults::default_str("ssh.keygen_type"))
}

/// One resolved attribute, from `host_browser`'s point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attribute {
    Hostname,
    User,
    Port,
}

impl Attribute {
    /// The key `emt show` prints for this attribute, so a window and the CLI
    /// name the same thing the same way.
    pub fn key(self) -> &'static str {
        match self {
            Attribute::Hostname => "hostname",
            Attribute::User => "user",
            Attribute::Port => "port",
        }
    }
}

/// Where one layer of a value came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The schema's own default.
    Default,
    /// A `Host` block, at 1-based `line` of `file`.
    SshConfig { file: std::path::PathBuf, line: u32 },
    /// A `[[bookmark]]` entry.
    Bookmark,
    /// Supplied at connect time rather than stored anywhere.
    Runtime,
}

impl Source {
    /// Whether a window should draw this layer as the effective one.
    pub fn is_effective_source(&self) -> bool {
        !matches!(self, Source::Default)
    }
}

/// One value, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    pub source: Source,
    pub value: String,
}

impl Layer {
    fn new(source: Source, value: impl Into<String>) -> Self {
        Self {
            source,
            value: value.into(),
        }
    }
}

/// Every layer of every attribute of one host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layered {
    pub hostname: Vec<Layer>,
    pub user: Vec<Layer>,
    pub port: Vec<Layer>,
}

impl Layered {
    /// The layers of one attribute, bottom first.
    pub fn of(&self, attr: Attribute) -> &Vec<Layer> {
        match attr {
            Attribute::Hostname => &self.hostname,
            Attribute::User => &self.user,
            Attribute::Port => &self.port,
        }
    }

    /// The value in force: the **last** layer, because each one overrides the last.
    pub fn effective(&self, attr: Attribute) -> Option<&str> {
        self.of(attr).last().map(|l| l.value.as_str())
    }
}

/// One row of the tree.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HostEntry {
    /// What to connect to.
    pub alias: String,
    /// Whether `~/.ssh/config` has an entry for it.
    pub in_ssh_config: bool,
    /// Whether `bookmarks.toml` has one.
    pub in_bookmarks: bool,
    /// The design/the design's stack, every layer kept.
    pub layers: Layered,
    /// The **bookmark's** own syntax highlighting definition, if it has one.
    ///
    /// ## Why this is **one** layer and not a [`Layered`]
    ///
    /// Because the other three attributes are the **ssh** ones — a host, a
    /// user, a port — and their bottom layer is `sshconf`'s own default. The
    /// syntax definition's bottom layer is the **schema's** (`terminal.syntax`),
    /// and `host_browser` takes no `Settings` and must not: the sidebar's list
    /// is the config and the bookmarks, and the schema's value belongs to the
    /// caller that has the settings.
    ///
    /// So this is the **bookmark's** layer and only that, and the caller
    /// resolves the stack above it: the schema's default, then
    /// `terminal.syntax`, then this.
    pub syntax: Option<String>,
    /// The **bookmark's** own icon, if it has one.
    ///
    /// ## Why it is **one** field and not a [`Layered`]
    ///
    /// For the same reason the syntax definition above is one: an icon is not
    /// a value the config has, and there is nothing for a layer to fall back
    /// to — a row with no icon of its own draws the **kind's** icon, and that
    /// is the painter's business, not the browser's.
    ///
    /// The **name** and not an icon: the vendored icon set is the window's, and
    /// `emuterra-session` must not depend on it. A name this build does not
    /// have is a name the **caller** falls back from and says so about.
    pub icon: Option<String>,
    /// The normalized tags owned by the bookmark, empty for config-only rows.
    pub tags: Vec<String>,
    /// The `ssh_config` resolution, when there is one.
    ///
    /// `None` for a bookmark-only row. That is why the connect path takes a
    /// resolution and not just an alias: re-resolving in the front end would put
    /// `sshconf` back where `emuterra-core` exists to keep it out.
    pub resolved: Option<ResolvedHost>,
    /// The facts the row's **badges** are computed from.
    ///
    /// ## Why the facts and not the badges
    ///
    /// Because one of the seven badges — *a saved password in the keychain* —
    /// needs the credential store, and the store is not this crate's business:
    /// `emuterra-session` must not depend on `emuterra-secrets`, which pulls the
    /// keyring and 96 packages into every consumer's closure. So the row carries
    /// the **facts**, the caller hands over the store's keys **once** (a
    /// [`StoreIndex`]), and [`badges`] turns the two into the list.
    ///
    /// ## Why the facts live on the row at all
    ///
    /// Because the facts are the **resolved** ones: the config's `ProxyJump`, the
    /// config's `StrictHostKeyChecking`, the bookmark's tunnels and the bookmark's
    /// own `legacy_algorithms`. A front end that recomputed them would be a
    /// second answer to "what is this host's fact", and the shell and the window
    /// would draw different badges for the same host.
    pub badge_facts: BadgeFacts,
}

/// The credential store, as the **badges** see it.
///
/// ## Why a trait and not the store itself
///
/// Because `emuterra-session` must not depend on `emuterra-secrets`: the keyring
/// is 96 packages on Linux, and this crate is what the **fast** CLI reads its
/// settings with. The store's **format** (`v1/{user}@{host}:{port}`) belongs to
/// the store, and the caller — which *has* the store — asks it for the key.
///
/// ## Why `keys()` is a **whole listing**
///
/// Because the store is listed **once** per tree and asked about **nothing**
/// afterwards: a keyring query per row would ask the operating system's keychain
/// forty times at start-up. The trait makes the listing a single call, and a
/// counting store in the tests can prove it.
pub trait StoreKeys {
    /// Every key the store holds.
    fn keys(&self) -> Vec<String>;

    /// The key a host's password is stored under.
    fn password_key(&self, user: &str, host: &str, port: u16) -> String;
}

/// The badges of **every** host in a tree, by alias.
///
/// ## Why the store is listed **here** and not by the caller
///
/// Because the listing is the one thing that must happen **once** per tree, and a
/// caller that listed it per row would be the defect this function exists to
/// prevent. A counting store in the tests proves it: the store is asked **once**,
/// however many hosts the tree holds.
pub fn tree_badges(
    browser: &HostBrowser,
    store: &impl StoreKeys,
) -> std::collections::BTreeMap<String, Vec<Badge>> {
    // **One** listing for the whole tree.
    let index = StoreIndex::from_keys(store.keys());
    let mut out = std::collections::BTreeMap::new();
    for group in &browser.groups {
        for host in &group.hosts {
            let mut facts = host.badge_facts.clone();
            let effective = |attr| host.layers.effective(attr).unwrap_or_default();
            let port = effective(Attribute::Port)
                .parse::<u16>()
                .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT);
            facts.password_key = Some(store.password_key(
                effective(Attribute::User),
                effective(Attribute::Hostname),
                port,
            ));
            out.insert(host.alias.clone(), badges(&facts, &index));
        }
    }
    out
}

/// The seven badges of the design's icon column, **in that order**.
///
/// ## Why the order is the type's business
///
/// Because the order is a **fact about the product**. The order lives here, in
/// one place, and [`Badge::ALL`] is it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Badge {
    /// `⚠` (red) — the host's block in the ssh config has **errors**.
    ///
    /// **First**, so that `ui.tree_badges_max` never hides it: a host that will
    /// not connect the way its block says is the badge a person must see.
    ConfigProblem,
    /// `●` — the host has a saved password in the keychain.
    SavedPassword,
    /// `🔑` — password auth only (`PreferredAuthentications password`).
    PasswordOnly,
    /// `⚠` — the host needs the legacy algorithms.
    Legacy,
    /// `⇄` — the host has tunnel definitions.
    Tunnels,
    /// `⤷` — the host has a `ProxyJump`.
    ProxyJump,
    /// `📁` — the host has SFTP notes or tags.
    SftpNotes,
    /// `⚑` — the host's `StrictHostKeyChecking` is `no`.
    InsecureHostKey,
}

impl Badge {
    /// The badges, in the design's order (the config-problem mark first).
    pub const ALL: [Badge; 8] = [
        Badge::ConfigProblem,
        Badge::SavedPassword,
        Badge::PasswordOnly,
        Badge::Legacy,
        Badge::Tunnels,
        Badge::ProxyJump,
        Badge::SftpNotes,
        Badge::InsecureHostKey,
    ];

    /// The name the JSON and the tests use — a **stable** name, and not the icon's
    /// use name: the icon set may be replaced by another vendor's tomorrow, and a
    /// script that read the icon's name would break on that day.
    pub fn key(self) -> &'static str {
        match self {
            Badge::ConfigProblem => "config-problem",
            Badge::SavedPassword => "saved-password",
            Badge::PasswordOnly => "password-only",
            Badge::Legacy => "legacy",
            Badge::Tunnels => "tunnels",
            Badge::ProxyJump => "proxy-jump",
            Badge::SftpNotes => "sftp-notes",
            Badge::InsecureHostKey => "insecure-host-key",
        }
    }

    /// The **icon use** the window draws (`assets/icons/MANIFEST.toml`).
    ///
    /// ## Why a name and not an `IconId`
    ///
    /// Because the icon set is the **window's** and this crate must not depend on
    /// it. A name this build does not have is a name the **caller** falls back
    /// from and says so about — the same rule a bookmark's own `icon = "server"`
    /// follows.
    pub fn use_name(self) -> &'static str {
        match self {
            Badge::ConfigProblem => "badge_config_problem",
            Badge::SavedPassword => "badge_saved_password",
            Badge::PasswordOnly => "badge_password_only",
            Badge::Legacy => "badge_legacy",
            Badge::Tunnels => "badge_tunnels",
            Badge::ProxyJump => "badge_proxy_jump",
            Badge::SftpNotes => "badge_sftp_notes",
            Badge::InsecureHostKey => "badge_insecure",
        }
    }

    /// The sentence the badge's **tooltip** says.
    ///
    /// ## Why each badge names itself
    ///
    /// Because a picture of a fact is a picture a person has to decode, and the
    /// only place the decoding happens is the tooltip — so the sentence belongs to
    /// the badge and not to the window that draws it.
    ///
    /// The **words** are the catalogue's: the badge's **kind** is its identity,
    /// and a Serbian window says the badge's sentence in Serbian.
    pub fn meaning(self) -> String {
        match self {
            Badge::ConfigProblem => crate::tr!("badge.config-problem"),
            Badge::SavedPassword => crate::tr!("badge.saved-password"),
            Badge::PasswordOnly => crate::tr!("badge.password-only"),
            Badge::Legacy => crate::tr!("badge.legacy"),
            Badge::Tunnels => crate::tr!("badge.tunnels"),
            Badge::ProxyJump => crate::tr!("badge.proxy-jump"),
            Badge::SftpNotes => crate::tr!("badge.sftp-notes"),
            Badge::InsecureHostKey => crate::tr!("badge.insecure-host-key"),
        }
    }
}

/// What the badges are computed from.
///
/// ## Why this is **not** [`filter::HostFacts`]
///
/// Because the filter's facts are the ones a **query** is matched against — the
/// alias, the user, the group, the port and the host name — and a badge needs six
/// other facts the filter never asks about. Widening [`filter::HostFacts`] would
/// have put the badges' facts into every row the filter builds and into every
/// place that fills one, for facts nothing there reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BadgeFacts {
    /// The host's alias — for the sentence a badge's tooltip may name.
    pub alias: String,
    /// The host authenticates with a **password only**.
    pub password_only: bool,
    /// The host needs the **legacy** algorithms.
    pub legacy: bool,
    /// The host has **tunnel** definitions.
    pub tunnels: bool,
    /// The host is reached through a **`ProxyJump`**.
    pub proxy_jump: bool,
    /// The host has **notes or tags**.
    pub sftp_notes: bool,
    /// The host's **effective** `StrictHostKeyChecking` is **`no`** — the
    /// bookmark's override when it has one, else the config's.
    pub insecure_host_key: bool,
    /// The bookmark's own `StrictHostKeyChecking`, when it overrides the
    /// config's. `None` = inherited from the config.
    pub host_key_override: Option<StrictMode>,
    /// The host's block in the ssh config has **errors**: the
    /// parser's diagnostics, mapped to the block that contains their line.
    pub config_problem: bool,
    /// The **store key** of this host's password, when the caller knows it.
    ///
    /// ## Why the **key** and not a `bool`
    ///
    /// Because the key's format (`v1/{user}@{host}:{port}`) belongs to the
    /// credential store, and this crate must not depend on it. The caller — which
    /// *has* the store — builds the key with the store's own function and hands
    /// it over, so the format is written down once.
    pub password_key: Option<String>,
}

/// The credential store's keys, listed **once** for a whole tree.
///
/// ## Why the store is listed **once**
///
/// Because the alternative is one keyring query **per row**, and a tree of forty
/// hosts would then ask the operating system's keychain forty times at start-up —
/// a prompt on some systems and a stall on all of them. The index is built once
/// and asked once per row, and a row's answer is a **lookup**, not a question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoreIndex {
    keys: BTreeSet<String>,
}

impl StoreIndex {
    /// An index over the keys the store listed.
    pub fn from_keys(keys: impl IntoIterator<Item = String>) -> Self {
        Self {
            keys: keys.into_iter().collect(),
        }
    }

    /// An index over **nothing** — the store could not be read.
    ///
    /// A store that cannot be read is **not** a fault here: the badges are a
    /// picture of what the program knows, and a program that cannot reach the
    /// keychain knows of no saved password. The one badge that disappears is the
    /// one about a secret, and a missing secret is the safer direction.
    pub fn empty() -> Self {
        Self::default()
    }

    /// How many keys the store listed.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether the store listed nothing.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Whether the store holds this key.
    pub fn has(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    /// Every key the store listed.
    pub fn keys(&self) -> Vec<String> {
        self.keys.iter().cloned().collect()
    }
}

/// The badges of one host, in the design's order.
///
/// ## Why the store is an **argument**
///
/// Because the saved-password badge is the only one that needs it, and a function
/// that asked the store itself would be asked once per row. The caller lists the
/// store **once** and hands the index over.
pub fn badges(facts: &BadgeFacts, store: &StoreIndex) -> Vec<Badge> {
    let mut out = Vec::new();
    if facts.config_problem {
        out.push(Badge::ConfigProblem);
    }
    if facts
        .password_key
        .as_deref()
        .is_some_and(|key| store.has(key))
    {
        out.push(Badge::SavedPassword);
    }
    if facts.password_only {
        out.push(Badge::PasswordOnly);
    }
    if facts.legacy {
        out.push(Badge::Legacy);
    }
    if facts.tunnels {
        out.push(Badge::Tunnels);
    }
    if facts.proxy_jump {
        out.push(Badge::ProxyJump);
    }
    if facts.sftp_notes {
        out.push(Badge::SftpNotes);
    }
    if facts.insecure_host_key {
        out.push(Badge::InsecureHostKey);
    }
    out
}

/// The badges' facts of one host, from the resolution and the bookmark.
///
/// ## Why **one** function
///
/// Because the facts are read in two places.
pub fn badge_facts(
    alias: &str,
    resolved: Option<&ResolvedHost>,
    bookmark: Option<&crate::bookmarks::Bookmark>,
) -> BadgeFacts {
    BadgeFacts {
        alias: alias.to_string(),
        password_only: resolved.is_some_and(|r| r.auth == AuthPolicy::PasswordOnly),
        legacy: resolved.is_some_and(weak_algorithms)
            || bookmark.is_some_and(|b| b.legacy_algorithms),
        tunnels: bookmark.is_some_and(|b| !b.tunnels.is_empty()),
        proxy_jump: resolved.is_some_and(|r| !r.proxy_jump.is_empty()),
        sftp_notes: bookmark.is_some_and(|b| !b.note.trim().is_empty() || !b.tags.is_empty()),
        // The bookmark's own `StrictHostKeyChecking` wins over the
        // config's: the badge says what the connect will do.
        insecure_host_key: effective_strict(resolved, bookmark) == Some(StrictMode::No),
        host_key_override: bookmark.and_then(|b| b.strict_host_key_checking),
        // Filled by `host_browser`, which has the config's problems.
        config_problem: false,
        // The store key is the **caller's**: the format belongs to the credential
        // store, and this crate must not depend on it.
        password_key: None,
    }
}

/// The `StrictHostKeyChecking` a connect of this host uses: the bookmark's
/// own override when it has one, else the config's resolution, else nothing
/// known (a bookmark-only row has no resolution and no override).
pub fn effective_strict(
    resolved: Option<&ResolvedHost>,
    bookmark: Option<&crate::bookmarks::Bookmark>,
) -> Option<StrictMode> {
    bookmark
        .and_then(|b| b.strict_host_key_checking)
        .or_else(|| resolved.map(|r| r.strict_host_key_checking))
}

/// Whether the resolution names an algorithm this build calls **legacy**.
///
/// ## Why the rule is written out here
///
/// And because the badge is a fact about the **host**. The two are different
/// questions and they answer different things: the badge says "this host needs
/// the old algorithms", the rule says "this host may use them".
///
/// The rule is the one the shell's `[legacy]` marker already used, so the badge
/// and the marker cannot disagree.
fn weak_algorithms(resolved: &ResolvedHost) -> bool {
    resolved.kex.iter().any(|k| k.ends_with("-sha1"))
        || resolved.ciphers.iter().any(|c| c.contains("3des"))
        || resolved.host_keys.iter().any(|k| k == "ssh-rsa")
}

/// A group of rows. `depth` is 0 for a `#` header and 1 for a `##` subgroup.
#[derive(Debug, Clone, PartialEq)]
pub struct HostGroup {
    pub label: String,
    pub depth: u8,
    /// The folder's **full path** (`B/C`) — what identifies it. The label is
    /// what the tree prints; two sub-folders may share a label, and never a
    /// path.
    pub path: String,
    pub hosts: Vec<HostEntry>,
}

/// Everything the sidebar needs, and nothing it does not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HostBrowser {
    /// Config groups in config order, then [`BOOKMARKS`] if anything landed there.
    pub groups: Vec<HostGroup>,
    /// The parser's diagnostics, in the same wording the CLI's `validate` uses.
    pub diagnostics: Vec<String>,
    /// The paths of the `[[folder]]` entries of the bookmark file, in the
    /// file's order: the manual order of sibling folders
    /// ([`crate::tree_order::manual_order`]).
    pub folder_order: Vec<String>,
}

/// Build the list.
///
/// Two files, two stores, one list. Neither file is required to exist: a first run
/// has no `bookmarks.toml`, and that is the common case rather than an error, so
/// `bookmarks.toml` missing yields the config hosts and no `Bookmarks` row at all.
///
/// ## The `source` argument
///
/// What the sidebar lists: the bookmarks, or the bookmarks **and** the config's
/// hosts. It is an argument and not a `Settings` because the window owns no
/// settings: the caller reads the key and hands the value over.
///
/// **There is no `Settings` parameter, and there was one.** It was added because the
/// plan's task list mentioned a settings-aware variant, and it sat unused — nothing
/// in the output depends on a setting, because the bottom layer's values are the
/// **sshconf** defaults (`emuterra_sshconf::defaults`), not a second set written
/// here. A parameter nothing reads is a promise the signature does not keep.
///
/// Both now come from the one place they live.
pub fn host_browser(ssh_config: &Path, bookmarks: &Path, source: SidebarSource) -> HostBrowser {
    let ssh_dir = ssh_config.parent().unwrap_or(Path::new("."));
    let opts = ResolveOpts::new(ssh_dir);
    let parsed = IncludeLoader::parse(ssh_config).0;
    host_browser_with(ssh_config, &parsed, &opts, bookmarks, source)
}

/// The browser, from the config **the caller has already parsed**.
///
/// ## Why the parsed config is an argument
///
/// Because building the tree is not one reading of the file but three: the
/// browser parses it, `scan_all` walks it, and the fault of one block is asked
/// of [`crate::config_report`], which parsed it **again**. `emt show` did
/// the first reading itself before it asked for the key and the password, and
/// the row `cli_show_warm` is the cost of the rest: one command, one file,
/// **three** parses.
///
/// So the caller that has the config hands it over, and this is the one
/// builder: [`host_browser`] is the two lines that read the file and call it.
///
/// `opts` is the caller's own resolution — the same `ssh_dir` the parse was
/// made against, or the tree is a tree of different files than the ones in hand.
pub fn host_browser_with(
    ssh_config: &Path,
    parsed: &ParsedConfig,
    opts: &ResolveOpts,
    bookmarks: &Path,
    source: SidebarSource,
) -> HostBrowser {
    let report = parsed.scan_all(opts);
    browser_for(ssh_config, parsed, opts, &report, bookmarks, source, None)
}

/// The config **in hand**: the path it was read from, the parsed config, the
/// resolution's options and the scan of it.
///
/// ## Why these four are one thing
///
/// Because they always travel together: the path says **where** the file is
/// (the `Include` patterns resolve against its directory), the parsed config
/// **is** the file, the options are the resolution's, and the scan is the walk
/// of the same file. A caller that has one of them has all of them, and a
/// function that wants one of them wants the others too — so they are one
/// argument and not four.
///
/// ## Why the scan is one of them
///
/// Because the scan is **expensive** and it is made **once**: the command
/// line's `show` walks the config for its own rows and hands the walk down,
/// and the browser and the fault report read that walk instead of making
/// their own.
#[derive(Debug, Clone, Copy)]
pub struct ConfigInHand<'a> {
    /// The file the config was read from.
    pub path: &'a Path,
    /// The parsed config.
    pub parsed: &'a ParsedConfig,
    /// The resolution's options — the same `ssh_dir` the parse was made
    /// against.
    pub opts: &'a ResolveOpts,
    /// The walk of the config.
    pub report: &'a ScanReport,
}

/// The entry of **one** alias — the row the browser would list for it.
///
/// ## Why this door exists
///
/// The browser is **every** row, and every row of the config is **resolved** on
/// its own: a config of 200 hosts is 200 resolutions, and a resolution is a
/// walk of the whole config. The browser is therefore **O(n²)** in the number
/// of hosts, and the row `cli_show_warm` (`emt show <host>`) paid for all
/// of it to answer a question about **one** host: which key that host uses and
/// whether a password is saved for it.
///
/// So this door answers the same question about **one** alias, and it answers it
/// with the **same** rules: the same rows, the same layers, the same
/// resolution. The rows that are not about this alias are not built, and the
/// bookmarks that are not about it are not read into it.
///
/// ## Why the answer is the browser's answer
///
/// Because both come from [`browser_for`]: the browser builds **every** row,
/// this builds the rows of **one** alias (and of the config row a bookmark of
/// that name stands on), and the merge rules are the same rules in the same
/// order. A second implementation of "the row of this alias" would be two
/// answers to one question.
pub fn host_entry_with(
    config: &ConfigInHand<'_>,
    bookmarks: &Path,
    source: SidebarSource,
    alias: &str,
) -> Option<HostEntry> {
    let browser = browser_for(
        config.path,
        config.parsed,
        config.opts,
        config.report,
        bookmarks,
        source,
        Some(alias),
    );
    browser
        .groups
        .into_iter()
        .flat_map(|group| group.hosts)
        .find(|host| host.alias == alias)
}

/// The browser — with the rows of **one** alias only, when `only` names one.
///
/// The filter is not a second set of rules: it is the **same** body, and the
/// rows it skips are rows nobody asked for.
fn browser_for(
    ssh_config: &Path,
    parsed: &ParsedConfig,
    opts: &ResolveOpts,
    report: &ScanReport,
    bookmarks: &Path,
    source: SidebarSource,
    only: Option<&str>,
) -> HostBrowser {
    let ssh_dir = ssh_config.parent().unwrap_or(Path::new("."));
    // The hosts whose block has errors, by alias. The **same** walk
    // the rows come from — a second walk of the same file would be a second
    // reading of it.
    let problem_hosts =
        crate::config_report::collect_from_scan(ssh_config, parsed, report).host_problems();

    let diagnostics: Vec<String> = report
        .diagnostics
        .iter()
        .map(|d| format!("{d:?}"))
        .collect();

    // The bottom layer of every value: **sshconf's** defaults, so there is one home
    // for them and not a second set written here. `DEFAULT_HOSTNAME` does not exist
    // in `sshconf` because the resolver's own rule is "no `HostName` means the
    // alias", and the bottom layer follows that rather than inventing `localhost`.
    let default_user = emuterra_sshconf::defaults::default_user();
    let default_port = emuterra_sshconf::defaults::DEFAULT_SSH_PORT.to_string();

    // The bookmarks, read **before** the config's rows: the filter (the one
    // alias) has to know which config row a bookmark of that name may stand on,
    // and the bookmark file is the only place that says.
    //
    // A missing file is `Ok(vec![])`, which `load` already guarantees.
    let store =
        BookmarkStore::with_settings(bookmarks.to_path_buf(), ssh_dir.join("settings.toml"));
    let loaded = match store.load() {
        Ok(v) => v,
        Err(e) => {
            let config_rows = config_rows(report, parsed, opts, &problem_hosts, None);
            let mut b = HostBrowser {
                groups: groups_of(&config_rows, source),
                diagnostics,
                folder_order: Vec::new(),
            };
            b.diagnostics.push(format!("bookmarks: {e}"));
            return b;
        }
    };

    // The aliases this pass needs a row for: the one that was asked for, and the
    // config row a bookmark of that name stands on.
    let wanted: Option<Vec<String>> = only.map(|alias| {
        let mut names = vec![alias.to_string()];
        for bm in &loaded {
            if bm.name == alias {
                let base = base_key_of(bm);
                if !names.contains(&base) {
                    names.push(base);
                }
            }
        }
        names
    });

    // The config's hosts, in the config's order, each with the group it sits under.
    let config_rows: Vec<ConfigRow> =
        config_rows(report, parsed, opts, &problem_hosts, wanted.as_deref());

    let mut groups = groups_of(&config_rows, source);

    for bm in &loaded {
        // The rows of the aliases nobody asked for are not built: the filter is
        // the one alias, and a bookmark of another name is another row.
        if let Some(names) = &wanted {
            if !names.contains(&bm.name) {
                continue;
            }
        }
        // The config host this bookmark is **over**.
        //
        // The rule has two cases and the second is the imported one:
        //
        // * a bookmark that **sets** values of its own is over the config host
        //   its **name** names — the rule, and the one the `bookmarks+config`
        //   tree has always used;
        // * a bookmark that sets **no** value of its own — the shape the import
        //   writes — is over the config host its **`alias`** names, because that
        //   alias is the whole of what it says. Its name is the fallback, so a
        //   hand-written alias-only bookmark still finds its host.
        let base_key = base_key_of(bm);
        let base = config_rows
            .iter()
            .find(|r| r.entry.alias == base_key)
            .map(|r| &r.entry);

        // The row the bookmark contributes.
        let mut entry = match base {
            // The config's values, and the config's resolution: the bookmark adds
            // a name to a host, not a host of its own.
            Some(row) => HostEntry {
                alias: bm.name.clone(),
                in_ssh_config: true,
                in_bookmarks: true,
                layers: row.layers.clone(),
                syntax: bm.syntax().map(str::to_string),
                icon: bm.icon().map(str::to_string),
                tags: bm.tags.clone(),
                resolved: row.resolved.clone(),
                // The badges' facts: the config's resolution **and** the
                // bookmark's own (its tunnels, its note and tags, its
                // `legacy_algorithms`) — the row is one host and its badges are
                // about that host.
                badge_facts: BadgeFacts {
                    config_problem: row.badge_facts.config_problem,
                    ..badge_facts(&bm.name, row.resolved.as_ref(), Some(bm))
                },
            },
            None => HostEntry {
                alias: bm.name.clone(),
                in_ssh_config: false,
                in_bookmarks: true,
                layers: Layered {
                    hostname: vec![Layer::new(Source::Default, bm.name.clone())],
                    user: vec![Layer::new(Source::Default, default_user.clone())],
                    port: vec![Layer::new(Source::Default, default_port.clone())],
                },
                syntax: bm.syntax().map(str::to_string),
                icon: bm.icon().map(str::to_string),
                tags: bm.tags.clone(),
                resolved: None,
                // A bookmark-only row has no resolution, so the only facts there
                // are the bookmark's own.
                badge_facts: badge_facts(&bm.name, None, Some(bm)),
            },
        };
        push_bookmark_layers(&mut entry, bm);

        // Where the row goes.
        //
        // In the "everything" mode a bookmark **over** a config host is one row
        // with one more layer — the rule, and the reason a bookmark does not
        // produce a second copy of a host. In the "bookmarks only" mode there is
        // no config row to merge with, and the row goes into the **bookmark's**
        // group: the group the person chose, which the import fills with the
        // config's own group.
        let merged = source == SidebarSource::BookmarksAndConfig
            && groups
                .iter()
                .flat_map(|g| g.hosts.iter())
                .any(|h| h.alias == bm.name);
        if merged {
            let row = groups
                .iter_mut()
                .flat_map(|g| g.hosts.iter_mut())
                .find(|h| h.alias == bm.name)
                .expect("just found it");
            row.in_bookmarks = true;
            // The bookmark's **syntax** layer, for the same reason the other
            // three are pushed here: the bookmark over the config host is one
            // row with one more layer.
            row.syntax = bm.syntax().map(str::to_string);
            // The bookmark's **icon**, for the same reason the syntax is: the
            // bookmark over the config host is one row with one more layer.
            row.icon = bm.icon().map(str::to_string);
            row.tags = bm.tags.clone();
            // The badges' facts, for the same reason: the row is **one** host,
            // and the bookmark's tunnels and tags are facts about it.
            row.badge_facts = badge_facts(&row.alias, row.resolved.as_ref(), Some(bm));
            push_bookmark_layers(row, bm);
        } else {
            // A bookmark's group is a folder **path**: the row goes into the
            // folder with that path, and the folders above it are made when
            // they are not there yet, so `B/C` is drawn as `C` under `B`. A
            // one-segment group that names no folder by path falls back to
            // the folder with that **label** — the shape an older import
            // wrote, when only the leaf was kept.
            let path = bm
                .group
                .as_deref()
                .map(crate::bookmarks::normalise_folder)
                .filter(|p| !p.is_empty());
            match path {
                None => match groups.iter_mut().find(|g| g.path == BOOKMARKS) {
                    Some(g) => g.hosts.push(entry),
                    None => groups.push(HostGroup {
                        label: BOOKMARKS.to_string(),
                        depth: 1,
                        path: BOOKMARKS.to_string(),
                        hosts: vec![entry],
                    }),
                },
                Some(path) => {
                    let single = !path.contains(crate::bookmarks::FOLDER_SEPARATOR);
                    if let Some(g) = groups.iter_mut().find(|g| g.path == path) {
                        g.hosts.push(entry);
                    } else if let Some(g) = single
                        .then(|| groups.iter_mut().find(|g| g.label == path))
                        .flatten()
                    {
                        g.hosts.push(entry);
                    } else {
                        push_folder(&mut groups, &path).hosts.push(entry);
                    }
                }
            }
        }
    }

    // The **empty folders**: the `[[folder]]` entries of the bookmark file
    // that hold no host.
    //
    // A folder a person created **before** it had a host exists only as such
    // an entry, and a tree that cannot show it would make the folder
    // disappear the moment it was created — which is the one moment a person
    // is looking at it.
    let mut folder_order = Vec::new();
    if let Ok(folders) = store.folders() {
        for folder in folders {
            folder_order.push(crate::bookmarks::normalise_folder(&folder.path));
            let path = crate::bookmarks::normalise_folder(&folder.path);
            if path.is_empty() || groups.iter().any(|g| g.path == path) {
                continue;
            }
            push_folder(&mut groups, &path);
        }
    }

    HostBrowser {
        groups,
        diagnostics,
        folder_order,
    }
}

/// The folder at `path`, made — with every folder above it — when it is not
/// there yet. A child is placed **after** its parent and the parent's other
/// children, so the tree, which draws the list in order, nests it.
fn push_folder<'a>(groups: &'a mut Vec<HostGroup>, path: &str) -> &'a mut HostGroup {
    let segments = crate::bookmarks::folder_segments(path);
    let sep = crate::bookmarks::FOLDER_SEPARATOR.to_string();
    let mut at = groups.len();
    for n in 1..=segments.len() {
        let prefix = segments[..n].join(&sep);
        match groups.iter().position(|g| g.path == prefix) {
            Some(i) => at = i,
            None => {
                // After the parent's last descendant, or at the end for a root.
                let insert = if n == 1 {
                    groups.len()
                } else {
                    let parent = segments[..n - 1].join(&sep);
                    let below = format!("{parent}{sep}");
                    groups
                        .iter()
                        .rposition(|g| g.path == parent || g.path.starts_with(&below))
                        .map_or(groups.len(), |i| i + 1)
                };
                groups.insert(
                    insert,
                    HostGroup {
                        label: segments[n - 1].to_string(),
                        depth: (n - 1).min(u8::MAX as usize) as u8,
                        path: prefix,
                        hosts: Vec::new(),
                    },
                );
                at = insert;
            }
        }
    }
    &mut groups[at]
}

/// One row of the config's hosts, with the group it sits under.
struct ConfigRow {
    label: String,
    depth: u8,
    /// The group's full path.
    path: String,
    entry: HostEntry,
}

/// The config's rows — every host of the config, or only the named ones.
///
/// The `wanted` list is the filter of the **one alias** the CLI's `show` asks
/// about: a row of another alias is a row nobody asked for, and building it
/// costs a **resolution** — a walk of the whole config. The rows that are
/// built are the same rows the browser builds, in the same order, and the
/// lookup finds the same row.
fn config_rows(
    report: &ScanReport,
    parsed: &ParsedConfig,
    opts: &ResolveOpts,
    problem_hosts: &std::collections::BTreeMap<String, Vec<String>>,
    wanted: Option<&[String]>,
) -> Vec<ConfigRow> {
    let default_user = emuterra_sshconf::defaults::default_user();
    let default_port = emuterra_sshconf::defaults::DEFAULT_SSH_PORT.to_string();
    // The alias and **every** block that names it.
    //
    // ## Why the blocks are collected first
    //
    // Because OpenSSH **merges** the blocks of one alias: `Host wsl` twice in
    // one file is one host, and the **first obtained** value wins. So the row
    // is one row, and it is placed where the alias's **first** block is — and
    // the value of every attribute is the one the first block that names it
    // gives, which is the value that is in force.
    //
    // The rule itself is the config crate's (`blocks_by_alias`), because the
    // command line's own listing has to follow the same one.
    let by_alias = emuterra_sshconf::blocks_by_alias(&report.hosts);

    by_alias
        .into_iter()
        .filter(|(alias, _)| match wanted {
            None => true,
            Some(names) => names.contains(alias),
        })
        .map(|(alias, blocks)| {
            // The block the row is **placed** at: the alias's first one.
            let block = blocks[0];
            let resolved = emuterra_sshconf::resolve_with(parsed, &alias, opts);
            // The badges' facts, from the resolution alone: a config host has no
            // bookmark of its own.
            let mut facts = badge_facts(&alias, Some(&resolved), None);
            facts.config_problem = problem_hosts.contains_key(alias.as_str());

            let mut entry = HostEntry {
                alias: alias.clone(),
                in_ssh_config: true,
                in_bookmarks: false,
                layers: Layered {
                    // `resolve_with` uses the alias when there is no `HostName`, so the
                    // bottom layer does the same rather than naming `localhost`.
                    hostname: vec![Layer::new(Source::Default, alias.clone())],
                    user: vec![Layer::new(Source::Default, default_user.clone())],
                    port: vec![Layer::new(Source::Default, default_port.clone())],
                },
                syntax: None,
                // A config host has no icon of its own: the icon is the
                // **bookmark's** layer, and a row with none draws the kind's.
                icon: None,
                tags: Vec::new(),
                resolved: Some(resolved),
                badge_facts: facts,
            };

            // The `ssh_config` layer, with the file and line it came from — the same
            // `file:line` `emt show` prints.
            //
            // The **first** block that names the attribute is the one whose value
            // is in force (the first obtained value wins), so the layer is that
            // block's directive — and not the last block's.
            for (key, layer) in [
                ("User", &mut entry.layers.user),
                ("HostName", &mut entry.layers.hostname),
                ("Port", &mut entry.layers.port),
            ] {
                let directive = blocks.iter().find_map(|candidate| {
                    candidate
                        .directives
                        .iter()
                        .find(|d| d.key.eq_ignore_ascii_case(key))
                });
                if let Some(d) = directive {
                    layer.push(Layer::new(
                        Source::SshConfig {
                            file: d.file.clone(),
                            line: d.line,
                        },
                        d.value.clone(),
                    ));
                }
            }

            // Where it goes: the block's group path, or the synthetic bucket.
            // The label is computed **once**, because an earlier version computed it
            // in a `by_path` list and again in the lookup, and two computations of
            // the same string is a pair that can disagree.
            //
            // The lookup is by `(depth, label)` and not by the whole path, so two
            // groups that share a leaf name under different parents stay apart.
            let path: Vec<String> = block
                .group
                .as_ref()
                .map(|g| g.0.clone())
                .unwrap_or_default();
            let label = path
                .last()
                .cloned()
                .unwrap_or_else(|| UNGROUPED.to_string());
            let depth = path.len().saturating_sub(1) as u8;
            let full = if path.is_empty() {
                label.clone()
            } else {
                path.join(&crate::bookmarks::FOLDER_SEPARATOR.to_string())
            };
            ConfigRow {
                label,
                depth,
                path: full,
                entry,
            }
        })
        .collect()
}

/// The config host a bookmark is **over**.
///
/// The rule is the one, in one place: a bookmark that sets values of its own is
/// over the config host its **name** names, and a bookmark that sets none — the
/// shape the import writes — is over the config host its **`alias`** names.
fn base_key_of(bm: &crate::bookmarks::Bookmark) -> String {
    if bm.is_alias_only() {
        bm.alias
            .as_deref()
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .unwrap_or(bm.name.as_str())
            .to_string()
    } else {
        bm.name.clone()
    }
}

/// The groups the config's hosts make — and nothing, when the sidebar shows the
/// bookmarks only.
fn groups_of(rows: &[ConfigRow], source: SidebarSource) -> Vec<HostGroup> {
    if source == SidebarSource::Bookmarks {
        return Vec::new();
    }
    let mut groups: Vec<HostGroup> = Vec::new();
    for row in rows {
        match groups.iter_mut().find(|g| g.path == row.path) {
            Some(g) => g.hosts.push(row.entry.clone()),
            None => groups.push(HostGroup {
                label: row.label.clone(),
                depth: row.depth,
                path: row.path.clone(),
                hosts: vec![row.entry.clone()],
            }),
        }
    }
    groups
}

/// The bookmark's own layers — **only** for the attributes it sets.
///
/// ## Why an unset attribute contributes no layer
///
/// Because an empty layer is a layer that says "the user is `""`", and that is
/// a value nobody set. An earlier version pushed a layer for every attribute, so
/// a bookmark without a `user` overrode the config's `deploy` with an empty
/// string, and the imported bookmark — which sets **nothing** — would have
/// overridden the config's host, port and user with three empty values.
///
/// A bookmark contributes a layer for the hostname when it has one, for the user
/// when it has one, and for the port when the port is not `0`. The **import**
/// writes a bookmark that sets none of them, and the config stays the source of
/// the values it sets.
fn push_bookmark_layers(entry: &mut HostEntry, bm: &crate::bookmarks::Bookmark) {
    if !bm.hostname.is_empty() {
        entry
            .layers
            .hostname
            .push(Layer::new(Source::Bookmark, bm.hostname.clone()));
    }
    if !bm.user.is_empty() {
        entry
            .layers
            .user
            .push(Layer::new(Source::Bookmark, bm.user.clone()));
    }
    if bm.port != 0 {
        entry
            .layers
            .port
            .push(Layer::new(Source::Bookmark, bm.port.to_string()));
    }
}

// ---------------------------------------------------------------------------
// The sidebar's **Serial** section
// ---------------------------------------------------------------------------

/// What a row of the sidebar's **Serial** section is.
///
/// Two kinds and not one, because the two rows open **different things**: a
/// profile opens the device *and the line* it names, and a port opens the
/// device with the settings' line. A row that did not say which it was would
/// make the window guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SerialRowKind {
    /// A **profile** — a device the person named (`switch-1`).
    Profile,
    /// A **port** the machine has (`/dev/ttyUSB0`).
    Port,
}

/// A row of the sidebar's **Serial** section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialRow {
    /// The label the row shows: the profile's name, or the port's name.
    pub label: String,
    /// The **device** — the path the port is opened by.
    pub port: String,
    /// What the row is.
    pub kind: SerialRowKind,
}

/// A **port** of the machine, as the sidebar's section needs it.
///
/// The window does not read `/dev` or the registry itself, and
/// `emuterra-serial` cannot be a dependency of this crate — it depends on
/// **this** one. The port is therefore a **value** the caller hands over, and
/// this crate's model never learns where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialDevice {
    /// The name a person recognises: `ttyUSB0`, `COM3`.
    pub name: String,
    /// The path the port is opened by: `/dev/ttyUSB0`, `COM3`.
    pub path: String,
}

/// The rows of the sidebar's **Serial** section: the profiles first, then the
/// ports.
///
/// ## The two lists and the one rule
///
/// A profile names a **device**, not a port — so a device a profile already
/// names is **one row**, the profile's. The enumeration is the fallback and
/// the profiles are the answer; a section that listed `/dev/ttyUSB0` twice —
/// once as *switch-1* and once as the port it is — would make a person open
/// the same device twice without knowing it.
///
/// A profile with **no device** is skipped: there is nothing to open, and a
/// row that opens nothing is a row that lies.
pub fn serial_rows(
    profiles: &[crate::serial_profiles::SerialProfile],
    ports: &[SerialDevice],
) -> Vec<SerialRow> {
    let mut rows: Vec<SerialRow> = Vec::new();
    for profile in profiles {
        let port = profile.port.trim();
        if port.is_empty() {
            continue;
        }
        rows.push(SerialRow {
            label: profile.name.clone(),
            port: port.to_string(),
            kind: SerialRowKind::Profile,
        });
    }
    for device in ports {
        let key = port_key(&device.path);
        if rows.iter().any(|row| port_key(&row.port) == key) {
            continue;
        }
        rows.push(SerialRow {
            label: device.name.clone(),
            port: device.path.clone(),
            kind: SerialRowKind::Port,
        });
    }
    rows
}

/// What two names of one port have in common.
///
/// A Windows port is named `COM3` or `\\.\COM3`, in either case. A Unix device
/// is a path, and a path is compared as it is written.
fn port_key(port: &str) -> String {
    if port.starts_with('/') {
        return port.to_string();
    }
    port.strip_prefix(r"\\.\")
        .unwrap_or(port)
        .to_ascii_lowercase()
}

/// The resolution with the bookmark's `IdentityFile` override applied.
///
/// ## Why the key is the one attribute the bookmark overrides
///
/// Without this the rotated host would go on using the old key — which the
/// rotation has just renamed.
///
/// ## Why `IdentitiesOnly` comes with it
///
/// Because the override says "**this** key", and a client that also offers
/// the agent and the rest of `~/.ssh` would offer the old key too — the very
/// key the rotation retired.
pub fn apply_identity_override(resolved: &mut ResolvedHost, bookmark: &crate::bookmarks::Bookmark) {
    let Some(identity) = bookmark.identity_file() else {
        return;
    };
    if identity.trim().is_empty() {
        return;
    }
    resolved.identity_files = vec![identity.to_string()];
    resolved.identities_only = true;
}
