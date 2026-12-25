//! The host's details: **every value with its source**, the key in use, and
//! whether a password is saved — **without the password**.
//!
//! ## Why this is in `emuterra-core`
//!
//! The crate is GUI-free and the CLI prints what this returns — which is what
//! "the CLI prints the same" means.
//!
//! ## The password is **not** here
//!
//! [`HostDetails`] carries `password_saved: bool` and **never** the value. The
//! panel asks the store for the value when the person presses *Show* or
//! *Copy*, and the store's answer is a [`emuterra_secrets::Secret`], whose
//! `Debug` and `Display` are `«redacted»`.
//!
//! That is not a promise this module keeps — it is a property of the **type**:
//! there is no field a value could be put in, so there is no `Debug`, no
//! `Display` and no `serde` that could print one. `crates/emuterra-core/tests/
//! host_details.rs` is the test that holds a store with `MARKER-SECRET-123` in
//! it and greps everything this module produces.
//!
//! ## The three rules about a key's fingerprint
//!
//! * **A `.pub` beside the key gives the fingerprint without reading the
//!   private key.** The private key is the one file on the machine that must
//!   not be read to answer a question about a *public* key, and `ssh-keygen -l
//!   -f id_ed25519.pub` is what a person runs.
//! * **Without a `.pub`, an unencrypted private key gives the fingerprint** —
//!   the public key is derived from it.
//! * **An encrypted private key does not.** The panel says *"encrypted —
//!   fingerprint unknown until unlocked"*, because the fingerprint is a fact
//!   about a key this program cannot open, and inventing one would be a lie
//!   a person acts on (they would compare it against the server's).
//!
//! ## The agent
//!
//! [`Identity::in_agent`] answers "does the ssh-agent already hold this
//! key?" and it is an `Option` because there are **three** answers and not
//! two: *yes*, *no*, and *nobody knows* — the agent was not there, or it did
//! not answer. A `bool` would have to invent one of them.

use std::path::{Path, PathBuf};

use emuterra_secrets::{SecretError, SecretKey, SecretStore};

/// Where a value came from.
///
/// **Re-exported from [`emuterra_session::hosts`]** and not defined here: the
/// sidebar's tree and this panel must name the same sources, and two `Source`
/// types are two answers to "where did this come from". See the crate's
/// `Cargo.toml` for why the edge to `emuterra-session` exists at all.
pub use emuterra_session::hosts::Source;

/// One value of a host, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    /// The name the value is known by — `hostname`, `user`, `port`, `auth`…
    ///
    /// The same names `emt show` prints, because a person who has read
    /// one has read the other.
    pub name: String,
    /// The value itself.
    pub value: String,
    /// Where it came from.
    pub source: Source,
}

/// One identity file, what is known about it, and whether the agent holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// The path, with `~/` already expanded.
    pub path: PathBuf,
    /// Where the file was named.
    pub source: Source,
    /// The key's algorithm (`ssh-ed25519`, `ssh-rsa`…), when it is known.
    pub algorithm: Option<String>,
    /// The `SHA256:` fingerprint, in the form `ssh-keygen -l` prints.
    ///
    /// `None` when the key could not be read — see the module's three rules.
    pub fingerprint_sha256: Option<String>,
    /// Why the fingerprint is missing, in a sentence a person can act on.
    pub note: Option<String>,
    /// Whether the ssh-agent holds this key. `None` = nobody knows.
    pub in_agent: Option<bool>,
}

/// Everything the panel needs about one host.
///
/// ## The password is **not** in here
///
/// Only `password_saved: bool`. The value lives in the store and is asked for
/// when the person presses *Show* or *Copy* — see the module's header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDetails {
    /// The alias the panel is about.
    pub alias: String,
    /// Every value, with its source.
    pub values: Vec<Value>,
    /// The identity files, with what is known about each.
    pub identities: Vec<Identity>,
    /// Whether the store holds a password for this host.
    pub password_saved: bool,
    /// Why the store could not answer, when it could not.
    ///
    /// "There is no saved password" and "your system has no credential store"
    /// are different facts and they send a reader to different places — the
    /// same distinction `emuterra_secrets::SecretError` draws.
    pub store_note: Option<String>,
    /// Whether the store is **locked** — it holds secrets, but it cannot
    /// answer until the master password has been given.
    ///
    /// It is a fact of its own because a locked store has a **way out**: the
    /// master password. A store that is merely broken has none, and the
    /// window's panel offers the way out only when there is one.
    pub store_locked: bool,
    /// The `StrictHostKeyChecking` word the **SSH config** gives this host —
    /// what *inherit* means in the session sheet's *Host key checking* select,
    /// whatever the bookmark overrides it with. `None` when the host has no
    /// resolution of the config (a bookmark-only row).
    pub inherited_host_key_checking: Option<String>,
}

/// Why the details could not be produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetailsError {
    /// No host of that name is in the ssh config or in the bookmarks.
    UnknownHost {
        /// The name that was asked for.
        alias: String,
    },
    /// The ssh config could not be read at all.
    Config(String),
}

impl std::fmt::Display for DetailsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DetailsError::UnknownHost { alias } => write!(
                f,
                "no host named `{alias}` in the ssh config or in the bookmarks"
            ),
            DetailsError::Config(why) => write!(f, "the ssh config could not be read: {why}"),
        }
    }
}

impl std::error::Error for DetailsError {}

/// The ssh-agent's keys, read once.
///
/// The agent is asked **once**, when the panel opens, and the answer is a
/// list of the public keys it holds. Everything afterwards is a comparison,
/// which is why the panel can say "the agent holds this key" without asking
/// the agent again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentSnapshot {
    /// Each key's OpenSSH one-line form, **without the comment**.
    ///
    /// Without the comment because a comment is not part of the key: the
    /// agent may hold `alice@laptop` and the file may say `bob@desktop` for
    /// the same key, and the two must compare equal.
    keys: Vec<String>,
}

impl AgentSnapshot {
    /// An agent that holds nothing.
    pub fn empty() -> Self {
        Self::default()
    }

    /// An agent that holds these keys, given in OpenSSH's one-line form.
    pub fn from_keys(keys: Vec<String>) -> Self {
        Self {
            keys: keys.into_iter().map(|k| key_line(&k)).collect(),
        }
    }

    /// Whether the agent holds this key.
    pub fn holds(&self, key: &emuterra_sshcore::PublicKey) -> bool {
        let Ok(line) = key.to_openssh() else {
            return false;
        };
        self.keys.iter().any(|k| k == &key_line(&line))
    }

    /// How many keys the agent holds.
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    /// Whether the agent holds nothing.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Reads the agent at `source`. `None` when it could not be reached.
    ///
    /// The async half: a caller that already has a runtime uses this.
    pub async fn read(source: &emuterra_sshcore::AgentSource) -> Option<Self> {
        let keys = emuterra_sshcore::agent_keys(source).await.ok()?;
        Some(Self::from_keys(keys))
    }

    /// Reads the agent at `source`, for a caller that is **not** in a runtime.
    ///
    /// The window's event loop is not one, and the panel is opened from it.
    pub fn read_blocking(source: &emuterra_sshcore::AgentSource) -> Option<Self> {
        let runtime = tokio::runtime::Runtime::new().ok()?;
        runtime.block_on(Self::read(source))
    }
}

/// The first two fields of an OpenSSH one-line key: the algorithm and the
/// base64 blob.
///
/// The comment is dropped, and it is dropped **on purpose**: a comment is not
/// part of the key, and the agent's copy and the file's copy of the same key
/// may carry different ones.
fn key_line(line: &str) -> String {
    let mut fields = line.split_whitespace();
    match (fields.next(), fields.next()) {
        (Some(algorithm), Some(blob)) => format!("{algorithm} {blob}"),
        _ => line.trim().to_string(),
    }
}

/// The details of one host.
///
/// ## The arguments, and why each one is here
///
/// * `ssh_config` and `bookmarks` — the two files a host's values live in.
///   The **bookmarks path** is a path and not a store because the function
///   reads the file once and answers; a store would be a second thing to open.
/// * `store` — the credential store, asked **one** question: is there a
///   password for this host? The **value** is never asked for here; the panel
///   asks for it when the person presses *Show* or *Copy*.
/// * `agent` — the agent's keys, already read. `None` = nobody knows.
pub fn host_details(
    alias: &str,
    ssh_config: &Path,
    bookmarks: &Path,
    store: &dyn SecretStore,
    agent: Option<&AgentSnapshot>,
) -> Result<HostDetails, DetailsError> {
    // The loader's own two lines, and the same ones the command line uses
    // (`emuterra_cli::load_ssh_config`): the `Include` patterns resolve against
    // the config's own directory. This crate cannot call that helper — the edge
    // runs the other way — so the reading is short enough to live here once.
    let dir = ssh_config.parent().unwrap_or(ssh_config).to_path_buf();
    let opts = emuterra_sshconf::ResolveOpts::new(dir);
    let parsed = emuterra_sshconf::IncludeLoader::parse(ssh_config).0;
    let report = parsed.scan_all(&opts);
    let config = emuterra_session::hosts::ConfigInHand {
        path: ssh_config,
        parsed: &parsed,
        opts: &opts,
        report: &report,
    };
    host_details_with(alias, &config, bookmarks, store, agent)
}

/// The same answer, from the config the caller **has already parsed**.
///
/// ## Why this is a second door and not a second implementation
///
/// Because the answer is built by the code below and by nothing else.
///
/// `emt show` is the caller that has the config in hand: it resolves the
/// profile it prints from the very same file, and it paid for that parse twice
/// more on the way to the key and the password row (the row `cli_show_warm`,
/// over the 200-host fixture). `ssh_config` is the path that `parsed` came
/// from — the browser needs it for the `Include` directory and for the
/// settings file beside the config.
pub fn host_details_with(
    alias: &str,
    config: &emuterra_session::hosts::ConfigInHand<'_>,
    bookmarks: &Path,
    store: &dyn SecretStore,
    agent: Option<&AgentSnapshot>,
) -> Result<HostDetails, DetailsError> {
    let entry = &emuterra_session::hosts::host_entry_with(
        config,
        bookmarks,
        emuterra_session::hosts::SidebarSource::BookmarksAndConfig,
        alias,
    )
    .ok_or_else(|| DetailsError::UnknownHost {
        alias: alias.to_string(),
    })?;

    let values = the_values(entry);
    let identities = the_identities(entry, agent);

    // The store is asked **one** question, and the question is about a
    // **key**, never about a value: `get` hands back the secret, and the
    // secret is dropped on the floor right here.
    let key = SecretKey::ssh(
        &effective(entry, Attribute::Hostname).unwrap_or_default(),
        effective_port(entry),
        &effective(entry, Attribute::User).unwrap_or_default(),
    );
    let (password_saved, store_note, store_locked) = match store.get(&key) {
        Ok(Some(_)) => (true, None, false),
        Ok(None) => (false, None, false),
        // A **locked** store is not a broken one: it is the one case with a
        // way out, so the fact is kept apart from the sentence.
        Err(SecretError::Locked(message)) => (false, Some(message), true),
        Err(e) => (false, Some(e.to_string()), false),
    };

    Ok(HostDetails {
        alias: alias.to_string(),
        values,
        identities,
        password_saved,
        store_note,
        store_locked,
        inherited_host_key_checking: entry
            .resolved
            .as_ref()
            .map(|r| r.strict_host_key_checking.as_str().to_string()),
    })
}

/// The attribute of a host this module reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Attribute {
    Hostname,
    User,
    Port,
}

/// The value in force for one attribute: the **last** layer, because each one
/// overrides the one below it.
fn effective(entry: &emuterra_session::hosts::HostEntry, attribute: Attribute) -> Option<String> {
    entry
        .layers
        .of(match attribute {
            Attribute::Hostname => emuterra_session::hosts::Attribute::Hostname,
            Attribute::User => emuterra_session::hosts::Attribute::User,
            Attribute::Port => emuterra_session::hosts::Attribute::Port,
        })
        .last()
        .map(|l| l.value.clone())
}

/// The port in force, as a number.
///
/// The layer's value is a **string** — the sidebar draws it as text — so this
/// parses it, and a port that is not a number falls back to the ssh default
/// rather than to zero: a port of zero is not a port anybody connects to.
fn effective_port(entry: &emuterra_session::hosts::HostEntry) -> u16 {
    effective(entry, Attribute::Port)
        .and_then(|p| p.trim().parse::<u16>().ok())
        .unwrap_or(emuterra_sshconf::defaults::DEFAULT_SSH_PORT)
}

/// Every value of the host, with its source.
fn the_values(entry: &emuterra_session::hosts::HostEntry) -> Vec<Value> {
    let mut values = Vec::new();
    for (name, attribute) in [
        ("hostname", Attribute::Hostname),
        ("user", Attribute::User),
        ("port", Attribute::Port),
    ] {
        let layers = entry.layers.of(match attribute {
            Attribute::Hostname => emuterra_session::hosts::Attribute::Hostname,
            Attribute::User => emuterra_session::hosts::Attribute::User,
            Attribute::Port => emuterra_session::hosts::Attribute::Port,
        });
        let Some(layer) = layers.last() else {
            continue;
        };
        values.push(Value {
            name: name.to_string(),
            value: layer.value.clone(),
            source: layer.source.clone(),
        });
    }

    let Some(resolved) = &entry.resolved else {
        // A bookmark with no config host of its own: the three attributes
        // above are all it has.
        return values;
    };

    // The origin of a directive, or `Default` when the config never said.
    let origin = |directive: &str| {
        resolved
            .origins
            .get(&directive.to_ascii_lowercase())
            .map(|o| Source::SshConfig {
                file: o.file.clone(),
                line: o.line,
            })
            .unwrap_or(Source::Default)
    };
    let row = |name: &str, directive: &str, value: String| Value {
        name: name.to_string(),
        value,
        source: origin(directive),
    };

    values.push(row(
        "auth",
        "PreferredAuthentications",
        format!("{:?}", resolved.auth).to_lowercase(),
    ));
    values.push(row(
        "identity_files",
        "IdentityFile",
        if resolved.identity_files.is_empty() {
            "—".to_string()
        } else {
            resolved.identity_files.join(", ")
        },
    ));
    // The bookmark's own override wins, and the source says it came from the
    // bookmark; otherwise the config's word and line.
    values.push(match entry.badge_facts.host_key_override {
        Some(mode) => Value {
            name: "host key checking".to_string(),
            value: mode.as_str().to_string(),
            source: Source::Bookmark,
        },
        None => row(
            "host key checking",
            "StrictHostKeyChecking",
            resolved.strict_host_key_checking.as_str().to_string(),
        ),
    });
    values.push(row(
        "password prompts",
        "NumberOfPasswordPrompts",
        resolved.password_prompts.to_string(),
    ));
    values.push(row(
        "forward agent",
        "ForwardAgent",
        resolved.forward_agent.as_str().to_string(),
    ));
    values
}

/// The identity files of the host, and what is known about each.
///
/// ## The three rules, and where each one is
///
/// * the `.pub` **beside** the key — read it and the private key is never
///   opened;
/// * an **unencrypted** private key — the public key is derived from it;
/// * an **encrypted** private key — the panel says the fingerprint is unknown
///   until the key is unlocked, and **no** fingerprint is invented.
fn the_identities(
    entry: &emuterra_session::hosts::HostEntry,
    agent: Option<&AgentSnapshot>,
) -> Vec<Identity> {
    let Some(resolved) = &entry.resolved else {
        return Vec::new();
    };
    let source = resolved
        .origins
        .get("identityfile")
        .map(|o| Source::SshConfig {
            file: o.file.clone(),
            line: o.line,
        })
        .unwrap_or(Source::Default);

    resolved
        .identity_files
        .iter()
        .map(|raw| {
            let path = expand_home(raw);
            let mut identity = Identity {
                path: path.clone(),
                source: source.clone(),
                algorithm: None,
                fingerprint_sha256: None,
                note: None,
                in_agent: None,
            };
            let key = read_the_key(&path);
            match key {
                KeyRead::Public(public) => {
                    identity.algorithm = Some(public.algorithm().as_str().to_string());
                    identity.fingerprint_sha256 = Some(fingerprint(&public));
                    identity.in_agent = agent.map(|a| a.holds(&public));
                }
                KeyRead::Encrypted => {
                    identity.note = Some(ENCRYPTED_NOTE.to_string());
                }
                KeyRead::Unreadable(why) => {
                    identity.note = Some(why);
                }
            }
            identity
        })
        .collect()
}

/// What is known about a key file.
enum KeyRead {
    /// The public key, from the `.pub` beside it or from the private key.
    Public(emuterra_sshcore::PublicKey),
    /// The private key is encrypted, so the fingerprint is not known.
    Encrypted,
    /// The key could not be read at all.
    Unreadable(String),
}

/// The sentence the panel shows for an encrypted private key.
///
/// A **constant and not a setting**: it is not a distance or a colour a person
/// chooses, it is what the program knows about a key it cannot open, and a
/// window that let it be configured would let a person configure a lie.
const ENCRYPTED_NOTE: &str = "encrypted — fingerprint unknown until unlocked";

/// Read a key's public half, by the three rules.
///
/// The `.pub` beside the key is read **first**, and the private key is not
/// opened at all when it is there: the private key is the one file on the
/// machine that has no business being read to answer a question about a
/// public key.
fn read_the_key(path: &Path) -> KeyRead {
    let public_path = public_beside(path);
    if public_path.exists() {
        return match std::fs::read_to_string(&public_path) {
            Ok(text) => match emuterra_sshcore::PublicKey::from_openssh(&text) {
                Ok(key) => KeyRead::Public(key),
                Err(e) => {
                    KeyRead::Unreadable(format!("the public key file could not be read: {e}"))
                }
            },
            Err(e) => KeyRead::Unreadable(format!("the public key file could not be read: {e}")),
        };
    }

    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => return KeyRead::Unreadable(format!("the key could not be read: {e}")),
    };
    match emuterra_sshcore::PrivateKey::from_openssh(&bytes) {
        Ok(key) => {
            if key.is_encrypted() {
                KeyRead::Encrypted
            } else {
                KeyRead::Public(key.public_key().clone())
            }
        }
        Err(e) => KeyRead::Unreadable(format!("the key could not be read: {e}")),
    }
}

/// The `.pub` file beside a private key: `id_ed25519` → `id_ed25519.pub`.
///
/// **Appended and not a replacement**: `Path::with_extension` would turn
/// `~/.ssh/team.key` into `~/.ssh/team.pub`, which is a different file.
fn public_beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".pub");
    path.with_file_name(name)
}

/// The `SHA256:` fingerprint, in the form `ssh-keygen -l` prints.
///
/// The **one** implementation: `HostKeyEntry::new` computes it for a host key
/// and this computes it for an identity, and two implementations of "the
/// fingerprint of this key" are two answers to one question.
fn fingerprint(key: &emuterra_sshcore::PublicKey) -> String {
    emuterra_sshcore::HostKeyEntry::new(key.clone()).fingerprint_sha256
}

/// `~/` expanded, once.
///
/// The same rule `emuterra_core::connect` follows, and it is done **here**
/// rather than by the caller so that the panel and the connect cannot
/// disagree about which file is meant.
fn expand_home(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(home) = emuterra_sshconf::home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(raw)
}
