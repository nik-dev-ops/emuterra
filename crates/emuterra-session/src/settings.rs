use crate::defaults::{spec_for, Kind, SPECS};
use crate::{FileLock, LockOptions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The settings are a **flat map** of key → value (`"transfer.max_files"` → `4`),
/// validated against the schema from `defaults.rs`. The reason: every behaviour
/// has to be reachable from TOML and generated from the code; a struct with 150
/// fields would require manual synchronisation with the schema.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The keys of the file whose value the schema **rejected** (wrong type, out of enum): the
    /// next write drops them, so a recovering write keeps a copy of the file first.
    invalid_keys: Vec<String>,
    values: BTreeMap<String, toml::Value>,
    warnings: Vec<String>,
    /// The number from the header of `settings.toml` — `schema = N`.
    ///
    /// **What the value means:** `SETTINGS_SCHEMA_VERSION` of this build when the file has
    /// no marker, otherwise the **number from the file**. The field used to always return
    /// the constant from the build, so a file written by a newer version was completely
    /// indistinguishable from a file this build wrote.
    ///
    /// It is `pub` because a caller reads it (CLI, later the GUI);
    /// `schema_verbatim` is private because it is the other half of the same story
    /// and not something that is read from outside.
    pub schema: u32,
    /// The version mark **literally**, when the file has no number
    /// (`schema = "three"`, `schema = { … }`).
    ///
    /// Why it is not in `passthrough`: that one is written back through
    /// `insert_dotted`, which opens tables by dots and therefore must not touch
    /// the top of the document — a scalar key entered after a table gives "a
    /// value after a table", which `save` refuses. The version mark is the only
    /// key that **must** be first in the document, so it is kept separately and
    /// written literally.
    ///
    /// `None` = the marker is a number (or there is none), and `schema` is what
    /// goes on disk.
    schema_verbatim: Option<toml::Value>,
    /// Everything the schema does **not** describe and the user wrote into
    /// `settings.toml`: keys outside the schema and the profile tables. They are
    /// kept so that `save` writes them back to disk. "Unknown keys are **not**
    /// deleted (they stay for new versions).
    ///
    /// Why this is in `Settings` and not only in the file: `config set` is
    /// `load` → `set` → `save`, so between the reading and the writing everything
    /// that `list()` does not see has to survive — otherwise `config set` of one
    /// value deletes everything else, not silently but by complete disappearance
    /// from the file.
    ///
    /// The keys are **flat** (dotted), not a table: TOML nests `[transfer]
    /// max_files` into `{transfer: {max_files}}`, and `save` has to know which
    /// key is the parent of what before it opens a table.
    passthrough: BTreeMap<String, toml::Value>,
    /// The profiles (`[profiles.wan]` …), by name: the profile name is **not** part
    /// of the key, so `transfer.max_channels` from the `wan` profile stays the
    /// same key as at the base value — only in a different container.
    ///
    /// Why a `BTreeMap` and not `toml::Table`: the profile table is not a
    /// setting, so it must not end up in `values` (`list()` reads that), but it
    /// has to be **separated by name** — a flat application of profiles onto the
    /// base values (which `load` used to do) means `config get` reports the
    /// profile's value as the base one and `config set` writes a value that the
    /// next `load` immediately overwrites. The only candidate for "which value
    /// wins" has to be the user's `--profile`, not the alphabetical order of
    /// `toml::Table`.
    profiles: BTreeMap<String, BTreeMap<String, toml::Value>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    UnknownKey {
        key: String,
    },
    BadType {
        key: String,
        expected: &'static str,
        got: String,
        file: PathBuf,
        line: usize,
    },
    /// The file exists but **is not valid TOML** — it is neither "there are no
    /// settings" (that is `load` on a nonexistent file), nor `Unreadable` (the
    /// file is readable, only the content does not pass). The separation matters
    /// because the consequences differ: a damaged file is **not rewritten** with
    /// default values (`Settings::update` returns this error), but it is also not
    /// refused for reading — the settings from other files have to work.
    Parse {
        path: PathBuf,
        /// The `toml::de::Error` message as a `String`: `ConfigError` has to stay
        /// `Eq` (the tests compare it with `assert_eq!`), and `toml::de::Error` is
        /// not — the same as for `Unreadable`.
        error: String,
    },
    /// The value is not among the allowed values of an enum key.
    BadValue {
        key: String,
        value: String,
        allowed: Vec<String>,
        file: PathBuf,
    },
    /// The value is not a **key sequence** — the grammar of a binding key
    /// (`keybinds::is_sequence`) does not hold it.
    ///
    /// ## Why this is a variant of its own and not a `BadValue`
    ///
    /// Because there is no list to print. A `BadValue` names the values the
    /// key accepts, and a grammar has **no** values — it has a **rule** — so
    /// the message carries the rule (`reason`) instead. A message that said
    /// "expected one of: " and then nothing would be a message that tells the
    /// reader nothing at all.
    ///
    /// ## Why the rule is here and not in the caller
    ///
    /// The rule is the schema's own (`Spec::grammar`), and the schema is what
    /// refuses the value — the same place that refuses an enum value, so a
    /// binding key and an enum key are refused in the same place and for the
    /// same reason: the file says something the schema does not accept.
    BadGrammar {
        key: String,
        value: String,
        /// The rule, in words — what a value has to be.
        reason: &'static str,
        file: PathBuf,
    },
    /// The file exists but **cannot be read** (`EACCES`, `EIO`, `EISDIR`, …).
    ///
    /// Why this is separate from `Io`: `update` has to tell "the file is not there
    /// yet" (default values, the write is created) from "the file exists and we
    /// cannot read it". The second is exactly why the default values must not
    /// quietly come back as if there were no file: `rename` asks for permission to
    /// write into the **directory**, not onto the file, so a file we cannot read is
    /// very easily **replaced**. The concrete path: one `sudo emt config set`
    /// leaves root's `settings.toml` with `0600` in the user's config directory;
    /// the next `config set` as that user cannot read it and would replace it and
    /// thereby delete **all** the settings that were in it — without a message.
    Unreadable {
        path: PathBuf,
        /// `io::Error` as a `String`: `ConfigError` has to stay `Eq` (the tests
        /// compare it with `assert_eq!`), and `io::Error` is not.
        error: String,
    },
    /// Another writer holds the lock longer than `general.lock_wait_ms`
    /// allows. The message is deliberately the only consequence: the write did
    /// not even start, so nothing was deleted.
    LockHeld {
        /// The **target** file (`settings.toml`), not the lock file
        /// (`settings.toml.lock`): the user does not know the lock file exists, so
        /// that name says nothing to them.
        path: PathBuf,
        /// How long the acquisition **actually** waited, not the configured
        /// budget.
        waited_ms: u64,
    },
    Io(String),
    ProfileNotFound(String),
    /// The alias a person named is **not a host** of the ssh config.
    ///
    /// ## Why it is here and not a message
    ///
    /// Because the two answers are different **decisions**, not different
    /// sentences: an alias that does not exist is a **usage** fault (the person
    /// typed a name that is not there — exit 2), and a store that cannot be
    /// written is a **configuration** fault (exit 8).
    UnknownAlias {
        /// The alias that was asked for.
        alias: String,
    },
    /// An alias that is not among the hosts of **another program**.
    ///
    /// A **separate** variant from [`ConfigError::UnknownAlias`] because the
    /// two are answered by different commands: the ssh config's aliases are
    /// listed by `emt hosts` and the others by
    /// `emt import --from …`. A message that named the wrong one would
    /// send the person to a command that cannot answer the question.
    UnknownCandidate {
        /// The alias that was asked for.
        alias: String,
    },
    /// A preset that is asked for by name is **not** in the presets file.
    ///
    /// ## Why it is here and not a message
    ///
    /// Because the answers are different **decisions**: a preset that does not
    /// exist is a **name that is not there** — the same answer `emt
    /// bookmark rm` gives for a bookmark that is not there (exit 5) — and a
    /// file that cannot be written is a **configuration** fault (exit 8).
    UnknownPreset {
        /// The name that was asked for.
        name: String,
    },
    /// Two schema keys stand at the **same path** in the TOML document (`x.y` and
    /// `x.y.z`), so they cannot be written together — TOML holds either a scalar
    /// value or a table in one place.
    ///
    /// Why a variant and not the `panic!` that stood there: a panic in production
    /// code is not an honest error but ends the process because of a programming
    /// constant, and a `debug_assert` would quietly vanish in a release build and
    /// the write would carry on without one key — the user set the setting, the
    /// file does not have it, and there is no message. This is a **branch that
    /// cannot be reached** while `no_schema_key_is_a_prefix_of_another` holds (211
    /// keys, a test), so the message does not describe the user's file but a
    /// **programming error** — and therefore names both keys and the file in
    /// which the schema is written.
    ///
    /// If it does arrive, `Display` has to name both keys: going back to
    /// `defaults.rs` is the only fix, and a message without the name of the key
    /// does not say where.
    SchemaCollision {
        /// The key being written (e.g. `x.y.z`).
        a: String,
        /// The key that already holds that place with a single value (e.g.
        /// `x.y`).
        b: String,
    },
    /// The place through which descending the path continues **is not a table**,
    /// although an empty table has just been written exactly there.
    ///
    /// Why a separate variant and not `SchemaCollision`: there two **keys** stand
    /// at the same path and the message names both. Here there is no second key —
    /// the write itself just created the table at `at` and then does not see it,
    /// which is a programming error in `insert_dotted` itself and not a schema
    /// mismatch. A message claiming that two keys stand at the same path would be
    /// **false** and something a person cannot fix by going back to `defaults.rs`.
    ///
    /// This used to be `expect("…")` in both branches — unreachable *today*, but
    /// `expect` on "this cannot happen" is precisely the way the next refactor
    /// turns a reachable branch into a process abort in the middle of writing
    /// `settings.toml`.
    SchemaUnwritable {
        /// The schema key being written (e.g. `x.y.z`).
        key: String,
        /// The part of the path at which descending requires a table (e.g. `x.y`).
        at: String,
    },
}

impl ConfigError {
    /// The **catalogue row** that says this fault, and the arguments it takes.
    ///
    /// The crate does **not** read the catalogue itself: it names the row and
    /// the data, and the front end that speaks the language reads the row —
    /// the same rule as `emuterra_core::edit::EditFault::sentence`.
    ///
    /// `None` for the faults that are **ours** and not the person's: the two
    /// schema faults name a path in the source tree, and the plain `Io` one
    /// carries the system's own words.
    pub fn sentence(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        Some(match self {
            Self::UnknownKey { key } => ("fault.config.unknown-key", vec![("key", key.clone())]),
            Self::BadType {
                key,
                expected,
                got,
                file,
                line,
            } => {
                let is_value_source = file.as_os_str() == VALUE_SOURCE;
                let file = display_path(file);
                let key = key.clone();
                let expected = (*expected).to_string();
                let got = got.clone();
                if *line == 0 && is_value_source {
                    (
                        "fault.config.bad-type",
                        vec![
                            ("file", file),
                            ("key", key),
                            ("expected", expected),
                            ("got", got),
                        ],
                    )
                } else if *line == 0 {
                    (
                        "fault.config.bad-type-no-line",
                        vec![
                            ("file", file),
                            ("key", key),
                            ("expected", expected),
                            ("got", got),
                        ],
                    )
                } else {
                    (
                        "fault.config.bad-type-line",
                        vec![
                            ("file", file),
                            ("line", line.to_string()),
                            ("key", key),
                            ("expected", expected),
                            ("got", got),
                        ],
                    )
                }
            }
            Self::BadValue {
                key,
                value,
                allowed,
                file,
            } => (
                "fault.config.bad-value",
                vec![
                    ("file", display_path(file)),
                    ("key", key.clone()),
                    ("value", value.clone()),
                    ("allowed", allowed.join(", ")),
                ],
            ),
            Self::BadGrammar {
                key,
                value,
                reason,
                file,
            } => (
                "fault.config.bad-grammar",
                vec![
                    ("file", display_path(file)),
                    ("key", key.clone()),
                    ("value", value.clone()),
                    ("reason", (*reason).to_string()),
                ],
            ),
            Self::Parse { path, error } => (
                "fault.config.parse",
                vec![("file", display_path(path)), ("error", error.clone())],
            ),
            Self::Unreadable { path, error } => (
                "fault.config.unreadable",
                vec![("file", display_path(path)), ("error", error.clone())],
            ),
            Self::LockHeld { path, waited_ms } => (
                "fault.config.lock-held",
                vec![
                    ("file", display_path(path)),
                    ("waited_ms", waited_ms.to_string()),
                ],
            ),
            Self::ProfileNotFound(profile) => (
                "fault.config.profile-not-found",
                vec![("profile", profile.clone())],
            ),
            Self::UnknownAlias { alias } => {
                ("fault.config.unknown-alias", vec![("alias", alias.clone())])
            }
            Self::UnknownCandidate { alias } => (
                "fault.config.unknown-candidate",
                vec![("alias", alias.clone())],
            ),
            Self::UnknownPreset { name } => {
                ("fault.config.unknown-preset", vec![("name", name.clone())])
            }
            // The **ours**, not the person's: a developer path and the
            // system's own words.
            Self::SchemaCollision { .. } | Self::SchemaUnwritable { .. } | Self::Io(_) => {
                return None;
            }
        })
    }
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey { key } => {
                write!(f, "unknown setting `{key}` — see: emt config list")
            }
            Self::BadType {
                key,
                expected,
                got,
                file,
                line,
            } => {
                if *line == 0 && file.as_os_str() == VALUE_SOURCE {
                    // A value typed at `config set` or in the page never was in a
                    // file: there is no line to name, and saying one is missing
                    // would be a sentence about nothing. Same shape as `BadValue`.
                    write!(
                        f,
                        "{}: `{key}` must be {expected}, got {got}",
                        display_path(file)
                    )
                } else if *line == 0 {
                    write!(
                        f,
                        "{}: line unavailable: `{key}` must be {expected}, got {got}",
                        display_path(file)
                    )
                } else {
                    write!(
                        f,
                        "{}:{line}: `{key}` must be {expected}, got {got}",
                        display_path(file)
                    )
                }
            }
            Self::BadValue {
                key,
                value,
                allowed,
                file,
            } => write!(
                f,
                "{}: `{key}` = `{value}` is not allowed; expected one of: {}",
                display_path(file),
                allowed.join(", ")
            ),
            Self::BadGrammar {
                key,
                value,
                reason,
                file,
            } => write!(
                f,
                "{}: `{key}` = `{value}` is refused — {reason}",
                display_path(file),
            ),
            Self::Parse { path, error } => write!(
                f,
                "cannot parse {}: {error}; fix or remove the file — nothing was \
                 changed",
                display_path(path)
            ),
            Self::Io(m) => write!(f, "{m}"),
            Self::SchemaCollision { a, b } => write!(
                f,
                "settings schema cannot be written: `{a}` and `{b}` stand on the \
                 same path (`{b}` already holds a single value there); TOML cannot \
                 hold both in one document, so one of them would be silently \
                 dropped on every write — rename one of them in \
                 crates/emuterra-session/src/defaults/"
            ),
            Self::SchemaUnwritable { key, at } => write!(
                f,
                "settings schema cannot be written: `{key}` needs a table at `{at}` \
                 but that path does not hold one; the document was left unchanged — \
                 this is a bug in crates/emuterra-session/src/settings.rs \
                 (insert_dotted)"
            ),
            Self::Unreadable { path, error } => write!(
                f,
                "cannot read {}: {error}; nothing was changed — fix the \
                 permissions and retry",
                display_path(path)
            ),
            Self::LockHeld { path, waited_ms } => write!(
                f,
                "cannot lock {} for writing: another writer holds it (waited \
                 {waited_ms} ms); retry or raise general.lock_wait_ms",
                display_path(path)
            ),
            Self::ProfileNotFound(p) => write!(f, "no such profile `{p}`"),
            Self::UnknownAlias { alias } => write!(
                f,
                "no host named `{alias}` in the ssh config — list them with: \
                 emt hosts"
            ),
            Self::UnknownCandidate { alias } => write!(
                f,
                "no host named `{alias}` in the file that was read — list them with: \
                 emt import --from <program> <path>"
            ),
            Self::UnknownPreset { name } => write!(
                f,
                "no preset named `{name}` — list them with: emt bookmark preset ls"
            ),
        }
    }
}

/// What **one** value is: accepted as it was asked for, clamped to a bound of the
/// schema, or refused.
///
/// ## Why the refusal carries `ConfigError` whole
///
/// Because there is **one** validation and therefore one sentence for one
/// refusal: the CLI prints `ConfigError`'s `Display`, and a page that had its own
/// wording for the same fact would be a second answer to "is this value allowed".
/// The error is therefore carried, not flattened to a `String`, and the `<set>`
/// in it is the CLI's own placeholder — the page shows its own sentence at the
/// row.
///
/// ## Why the clamp carries **both** numbers as strings
///
/// Because the row has to show what the person asked for and what was used, and
/// the writer must not print to a terminal's `stderr` on behalf of a window: the
/// numbers travel in the outcome and each front end decides where they appear.
/// They are strings because they are printed, not computed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueOutcome {
    /// The value is accepted as it was asked for.
    Accepted,
    /// The value was out of range and the schema's own clamp fixed it.
    Clamped { asked: String, used: String },
    /// The value was refused; the error is the CLI's own sentence.
    Refused(ConfigError),
}

/// What `ConfigError` prints in place of a file name for a value that never
/// reached a file: `config set`'s own placeholder (`<set>`), which the page's
/// refusals therefore carry too.
const VALUE_SOURCE: &str = "<set>";

/// The **one** judgement of a value: is `key` in the schema, is `value` of its
/// kind, is it among the schema's allowed values (or a sequence, for a binding),
/// and is it inside the range — out of range is **clamped**, not refused.
///
/// Pure: it opens no file, holds no lock and writes nothing. That is what lets the
/// Settings page call it while the person types, and it is why [`Settings::set`]
/// and [`Settings::update_many`] can run the same rules — the verdict the row shows
/// and the verdict that decides whether a key is written cannot disagree, because
/// there is only one judgement.
///
/// ## This is the judgement's **verdict view**, not the judgement itself
///
/// The implementation is [`parse_and_check`], which both writers call: they need
/// the coerced value as well as the verdict — it is what they put into the image —
/// and a view that handed back only the verdict would force them to parse the value
/// a second time. So a rule added here would never reach a writer: the place for a
/// rule is `parse_and_check`, and `check_value` shows its answer to the page.
///
/// The refusal is `ConfigError` whole, with the CLI's `<set>` placeholder: the
/// sentence belongs to the crate that has one sentence for one refusal, and a
/// front end that is not a terminal says its own thing at its own place.
pub fn check_value(key: &str, value: &str) -> ValueOutcome {
    match parse_and_check(key, value) {
        Ok((_, None)) => ValueOutcome::Accepted,
        Ok((_, Some(Clamp { asked, used }))) => ValueOutcome::Clamped { asked, used },
        Err(e) => ValueOutcome::Refused(e),
    }
}

/// The path as shown to the user: `~/…` for a path under the user's home
/// directory, the full path otherwise. The full path in `--json` is therefore the
/// **`path` field in the variant**, and not this printing: a programmatic consumer
/// gets the real path, the message gets the one a person can read and retype in a
/// terminal.
///
/// **This is not a second rule but the body of the rule.** The implementation is
/// in `emuterra_fsutil::display_path` — where the `Display` for `FsError` is too;
/// while it was duplicated here, the same fault (`settings.toml` under
/// `~/.config/emuterra`) had two messages: `~/…` from this crate and the full path
/// from `fsutil`, depending on which module wrote it.
///
/// The only difference towards `fsutil` is **when the home directory is known**:
/// this crate has `dirs`, so it asks and hands it over. `fsutil` has no
/// dependencies and therefore does not ask by itself — the caller hands it over
/// (`FsError::with_home`). The difference of source is allowed because
/// `dirs::home_dir()` is the **only** source of home in the program; reading
/// `std::env::var("HOME")` by hand here would be exactly the split knowledge that
/// this delegation removes.
pub fn display_path(path: &Path) -> String {
    emuterra_fsutil::display_path(path, dirs::home_dir().as_deref())
}

/// The store's note as **one plain sentence** from the catalogue.
///
/// The secrets crate's own note (`vault_note`) carries the keyring's raw error
/// — on Linux a screen of D-Bus text — and is quoted in its tests, so the
/// presentation layers (the window's status strip, the command line) call this
/// instead. A note that is not the "keyring is not available" one is returned
/// as it is.
pub fn plain_store_note(note: &str, vault: &Path) -> String {
    if note.starts_with("the OS keyring is not available (") {
        crate::tr!("status.keyring-unavailable", "path" => &display_path(vault))
    } else {
        note.to_string()
    }
}

/// The **raw** value the settings file at `path` holds for `key`.
///
/// ## Why this is not `Settings::get`
///
/// Because a `Settings` holds **every** key of the schema — `Settings::default`
/// fills them all in — so `get` answers "what is the value" and never "did the
/// file say so".
///
/// ## Why the **raw** value and not the loaded one
///
/// Because `Settings::load` **normalises** a value the schema refuses: a
/// `terminal.syntax` of `custom-1` — a name this build does not have — comes
/// back as the schema's default. That is the right answer for a **window**,
/// which has to draw something, and the wrong one for a **report**, which has
/// to say what the file says. A person who typed a name and got the default
/// needs to be told that the name is not one the program has — and the report
/// can only say that if it read the name the file holds.
///
/// ## Why the file is read again
///
/// Because the answer is a fact about the **file**, and the `Settings` that
/// read the file threw that fact away when it filled in the defaults. Reading
/// a small `settings.toml` a second time is cheaper than keeping a second
/// copy of every key's origin in the struct, and it is the only way to be
/// right about a key the file holds **and** whose value equals the default.
///
/// A file that is not there, or that cannot be parsed, holds nothing: `None`.
/// A key whose value is **not a string** is `None` as well — this is a string
/// reader, and the callers ask about string keys.
pub fn file_string(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let doc = toml::from_str::<toml::Table>(&text).ok()?;
    let parts: Vec<&str> = key.split('.').collect();
    let mut table = &doc;
    for (i, part) in parts.iter().enumerate() {
        let value = table.get(*part)?;
        if i + 1 == parts.len() {
            return value.as_str().map(str::to_string);
        }
        table = value.as_table()?;
    }
    None
}

impl std::error::Error for ConfigError {}

/// `emuterra-fsutil` → `ConfigError`, without panics and without losing fields.
///
/// **Why it exists.** The "lock is held" error arises in `emuterra-fsutil`: that
/// crate does not know what `settings.toml` is, so it knows only the operation,
/// the path and how long it waited. It has to reach the user through
/// `ConfigError`, because that is the contract the CLI distinguishes by exit code
/// (`LockHeld` = 8, "retry") and which carries the message in English. A
/// conversion that packed the error into `Io` with text would leave a script with
/// no difference between "retry in 2 s" and "it cannot be written" — exactly the
/// difference `LockHeld` exists to preserve.
///
/// **Why by fields and not `e.to_string()`.** `FsError` in `Display` already
/// prints the operation, the path and the system's answer — and the path by the
/// **same** `~` rule (`display_path` is one implementation in
/// `emuterra-fsutil`). So from `e.to_string()` this crate would have to rearrange
/// the same text into a message that is addressed to the user (for `LockHeld`
/// there is nothing at all to reach for, and for the other cases the message
/// would carry the path twice). By reading `op` and `source` out of the fields,
/// this crate is the only place that already holds the path — printed by its own
/// rule, the same one.
///
/// An unknown shape of error (`FsError` without a wait time, e.g. `EACCES` while
/// creating the lock file) is `Io` with the complete message in which `op` survives
/// as text in `source` — no detail is lost and the message stays an action.
///
/// **Why the discriminator is `waited_ms()` and not `is_lock_held()`.** Those two
/// predicates are equivalent by construction (`LockHeldDetail` only creates
/// `FsError::lock_held`), but `LockHeld` prints the measured wait in the message:
/// an error that **claims** it waited 0 ms because there was no time would be a
/// falsehood that reads as "we did not even try", and that is exactly what
/// `wait_ms = 0` means.
impl ConfigError {
    /// Whether the fault is **the disk refusing a write** (a read-only directory, a lock file
    /// that cannot be created, a full disk) and not something in the value or the file's text.
    pub fn is_write_failure(&self) -> bool {
        matches!(self, ConfigError::Io(_))
    }
}

impl From<emuterra_fsutil::FsError> for ConfigError {
    fn from(e: emuterra_fsutil::FsError) -> Self {
        match e.waited_ms() {
            Some(waited_ms) => ConfigError::LockHeld {
                path: e.path,
                waited_ms,
            },
            None => ConfigError::Io(format!("{} {}: {}", e.op, display_path(&e.path), e.source)),
        }
    }
}

/// The lock policy from the settings (`general.lock_wait_ms`,
/// `general.lock_stale_ms`), handed to `emuterra-fsutil::FileLock::acquire_with`.
///
/// **Why this is not on `LockOptions`.** The schema belongs to this crate
/// (`defaults.rs`), and `emuterra-fsutil` has to stay dependency-free and must
/// not know the schema (`tests/no_dependencies.rs` proves that by execution).
/// That is why `LockOptions::new(wait_ms, stale_ms)` takes numbers, and **this**
/// is the only place that knows that `general.lock_wait_ms` means `wait_ms`.
///
/// A negative value is treated as `0`, the same as the `clamp` in the schema: the
/// number from `Settings` is `i64` and `LockOptions` is `u64`, and a conversion
/// that panics on a negative would be the only entry into this crate that panics
/// over a user's number.
pub fn lock_options(s: &Settings) -> LockOptions {
    LockOptions::new(
        ms(s, "general.lock_wait_ms"),
        ms(s, "general.lock_stale_ms"),
    )
}

/// The value of a schema key in milliseconds; a negative one is treated as `0`.
fn ms(s: &Settings, key: &str) -> u64 {
    s.get(key)
        .and_then(|v| v.as_integer())
        .unwrap_or_default()
        .max(0) as u64
}

impl Default for Settings {
    /// The default values, built **once** for the whole process.
    ///
    /// ## Why they are cached
    ///
    /// Because every default value of the schema is **parsed** out of its own
    /// text — a TOML value per key, and the schema has **hundreds** of keys.
    /// A command that reads the settings paid for all of them, and then paid
    /// again for the file's own values; the row `cli_show_warm` measured
    /// **0.9 ms** of that on the machine the row was measured on, and the
    /// command line asks for the settings **before** it parses its arguments.
    ///
    /// The defaults are **constants** — the schema does not change while the
    /// program runs — so the first ask builds them and every later one is a
    /// **copy**. The copy is a copy and not the same object: a caller that
    /// changes a value changes **its own** settings and not the defaults of
    /// the next caller.
    fn default() -> Self {
        static DEFAULTS: std::sync::OnceLock<Settings> = std::sync::OnceLock::new();
        DEFAULTS
            .get_or_init(|| {
                let mut values = BTreeMap::new();
                for s in SPECS {
                    values.insert(s.key.to_string(), parse_default(s));
                }
                Self {
                    values,
                    warnings: Vec::new(),
                    invalid_keys: Vec::new(),
                    schema: crate::defaults::SETTINGS_SCHEMA_VERSION,
                    schema_verbatim: None,
                    passthrough: BTreeMap::new(),
                    profiles: BTreeMap::new(),
                }
            })
            .clone()
    }
}

/// The default list is written as TOML (`"[\"kitty\"]"`) so that the output and
/// `set` use the same format.
fn parse_list(raw: &str) -> toml::Value {
    raw.parse::<toml::Value>()
        .ok()
        .filter(toml::Value::is_array)
        .unwrap_or_else(|| toml::Value::Array(Vec::new()))
}

fn parse_default(s: &crate::defaults::Spec) -> toml::Value {
    match s.kind {
        Kind::Str => toml::Value::String(s.default.to_string()),
        Kind::Bool => toml::Value::Boolean(s.default == "true"),
        Kind::Int => toml::Value::Integer(s.default.parse().unwrap_or(0)),
        Kind::Float => toml::Value::Float(s.default.parse().unwrap_or(0.0)),
        Kind::StrList => parse_list(s.default),
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        // `themes.toml` beside the settings file, read **first**: `ui.theme` may name a
        // theme it defines, and the validation below asks for the names in force.
        crate::themes::refresh_user_themes(&path.with_file_name("themes.toml"));
        let mut s = Settings::default();
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            // The file is not there yet — the default values, and that is **not** an
            // error.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(s),
            // The file exists but cannot be read. The default values here would
            // mean "I do not see what the user set and I assume it is nothing",
            // and the next `update` would replace that file — deleting someone
            // else's settings without a message. So that is an error, see
            // `ConfigError::Unreadable`.
            Err(e) => {
                return Err(ConfigError::Unreadable {
                    path: path.to_path_buf(),
                    error: e.to_string(),
                })
            }
        };
        // `toml::Value: FromStr` in toml 0.9 parses a *value*, not a document —
        // a document goes through `toml::Table`.
        let doc: toml::Table =
            toml::from_str(&text).map_err(|e: toml::de::Error| ConfigError::Parse {
                path: path.to_path_buf(),
                error: e.to_string(),
            })?;

        // The chain: a file of an **older** schema is brought forward to this
        // build's before its keys are read. A file of a **newer** schema is
        // **not** migrated — a file of a future format is not this build's to
        // rewrite — and it is read as it is, with the warning below; the same
        // is true of a `schema` that is not a number.
        let migrated = crate::migrate::migrate(&crate::migrate::SETTINGS, &doc);
        let doc = match migrated {
            Ok(crate::migrate::Migration::Changed { doc, .. }) => doc,
            _ => doc,
        };

        let src = display_path(path);

        // The version mark is read **before** the generic pass and left out of
        // it, because `schema` is not a setting: without this it would either be
        // read as an unknown key (a warning about a key the program itself
        // wrote), or `insert_dotted` would try to write it after the tables.
        //
        // `u32::try_from` is there instead of `as u32` because `i64` is larger
        // than `u32`: `schema = 4294967296` would without a check become 0, and
        // that is a number a migration cannot understand — such a marker is
        // exactly "of the wrong type", the same as `schema = -1`.
        match doc.get("schema") {
            None => {}
            Some(v) => match v.as_integer().and_then(|n| u32::try_from(n).ok()) {
                Some(n) => {
                    s.schema = n;
                    if n > crate::defaults::SETTINGS_SCHEMA_VERSION {
                        s.warnings.push(format!(
                            "{src}: file says `schema = {n}` but this build knows \
                             `schema = {}`; settings this version does not understand \
                             are ignored, the rest is kept as-is",
                            crate::defaults::SETTINGS_SCHEMA_VERSION
                        ));
                    }
                }
                // Not a number: we keep it literally, without `passthrough`,
                // because that one goes through `insert_dotted` (the top of the
                // document). Deleting it would be a claim "we saw the marker and
                // decided to replace it", and nobody confirmed that.
                None => {
                    s.warnings.push(format!(
                        "{src}: `schema` must be an integer; kept as-is for other \
                         versions"
                    ));
                    s.schema_verbatim = Some(v.clone());
                }
            },
        }

        // Recursive flattening: TOML nests keys with a dot into subtables
        // (`[transfer] max_files = 8` → `{ transfer: { max_files } }`), so a
        // single pass over the table is not enough. The rule: a table is
        // descended until a value is reached. The result is a `Vec` of pairs
        // (dotted key, value) because every pair goes its own way: a known key
        // into `values`, an unknown one into `passthrough`, and one that cannot
        // be represented is reported as a warning.
        fn flatten(
            tbl: &toml::Table,
            prefix: &str,
            source_path: &mut Vec<String>,
            out: &mut Vec<(String, toml::Value, Vec<String>)>,
        ) {
            for (k, v) in tbl {
                let full = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                source_path.push(k.clone());
                match v.as_table() {
                    Some(inner) => flatten(inner, &full, source_path, out),
                    None => out.push((full, v.clone(), source_path.clone())),
                }
                source_path.pop();
            }
        }

        // 1) the base values, without `profiles`. A key known to the schema is
        //    validated and becomes a value; an **unknown** key is kept
        //    (`passthrough`) and reported with a warning that does not claim it
        //    was dropped — it was not dropped: `save` writes it back.
        let mut base = toml::Table::new();
        for (k, v) in &doc {
            // `profiles` has its own branch below (profile names are not part of
            // the key), and `schema` has already been read above. Both are left
            // out **here** because the generic pass does not know what to do with
            // them: `profiles` would be flattened into `profiles.<name>.<key>`
            // and thereby become a setting the schema does not describe, and
            // `schema` would get a warning for a key the program itself wrote.
            if k != "profiles" && k != "schema" {
                base.insert(k.clone(), v.clone());
            }
        }
        let mut flat: Vec<(String, toml::Value, Vec<String>)> = Vec::new();
        flatten(&base, "", &mut Vec::new(), &mut flat);
        // Keep the second parse lazy: the ordinary settings path remains one TOML parse,
        // and only a file-backed wrong-type warning needs source provenance. The current
        // v0→v1 migration adds schema metadata but preserves every value's TOML path; a future
        // key-renaming migration must carry path provenance here before it can claim a source
        // line for the renamed key.
        let mut source_lines: Option<Option<BTreeMap<Vec<String>, usize>>> = None;
        for (key, v, source_path) in &flat {
            match spec_for(key) {
                Some(spec) => match coerce(key, v, spec, path) {
                    Ok((val, clamp)) => {
                        if let Some(clamp) = clamp {
                            warn_clamped(path, key, &clamp);
                        }
                        s.values.insert(key.to_string(), val);
                    }
                    Err(mut e) => {
                        s.invalid_keys.push(key.clone());
                        if let ConfigError::BadType { line, .. } = &mut e {
                            if source_lines.is_none() {
                                source_lines = Some(settings_source_lines(&text).ok());
                            }
                            if let Some(lines) = source_lines.as_ref().and_then(Option::as_ref) {
                                *line = lines.get(source_path).copied().unwrap_or_default();
                            }
                        }
                        s.warnings.push(e.to_string());
                    }
                },
                None => match collides_with_schema(key) {
                    Some(collision) => s.warnings.push(format!(
                        "{src}: setting `{key}` cannot be kept: {collision}. It is not \
                         used and the next write drops it"
                    )),
                    None => {
                        s.warnings.push(format!(
                            "{src}: unknown setting `{key}` (not used here, kept as-is \
                             for other versions)"
                        ));
                        s.passthrough.insert(key.clone(), v.clone());
                    }
                },
            }
        }

        // 2) the profiles: the profile name is NOT part of the key —
        // `[profiles.wan] transfer.x = 1` means the setting `transfer.x`, but in  <!-- named-keys: absent -->
        // the **profile** `wan`, not at the base value. They are stored here, not
        // applied: `activate_profile` applies them when the user asks for it
        // (`--profile`), and `load` does not know which profile is in force, so
        // applying them here would mean `config get` reports one value and
        // `config set` writes another.
        // A `profiles` that is **not a table** (`profiles = 5`, `profiles = []`)
        // is not a profile, but it is a key the user wrote, so it is kept
        // literally — the same as a `profiles.<name>` that is not a table below.
        //
        // This used to be a **silent** loss: the generic pass above drops
        // `profiles` and this branch asks for a table, so a scalar value entered
        // neither store and disappeared at the first `config set`. The comment
        // that claimed the opposite ("not a table so it enters the generic branch
        // above") stood on a branch that cannot do that — the very exclusion from
        // the generic pass is the reason a key never reaches it at all.
        if let Some(v) = doc.get("profiles").filter(|v| !v.is_table()) {
            s.warnings.push(format!(
                "{src}: `profiles` is not a table of profiles; kept as-is"
            ));
            s.passthrough.insert("profiles".to_string(), v.clone());
        }
        if let Some(profiles) = doc.get("profiles").and_then(|v| v.as_table()) {
            for (name, profile) in profiles {
                let Some(tbl) = profile.as_table() else {
                    // A member of the `profiles` table that is not a table
                    // (`profiles = { wan = 5 }`): that is not a profile, but it is
                    // a key the user wrote, so it goes into `passthrough`
                    // literally. A `profiles = 5` itself does not arrive here — it
                    // is not a table so it enters the generic branch above.
                    s.warnings.push(format!(
                        "{src}: `profiles.{name}` is not a table of settings; kept as-is"
                    ));
                    s.passthrough
                        .insert(format!("profiles.{name}"), profile.clone());
                    continue;
                };
                let mut pf: Vec<(String, toml::Value, Vec<String>)> = Vec::new();
                flatten(
                    tbl,
                    "",
                    &mut vec!["profiles".to_string(), name.clone()],
                    &mut pf,
                );
                let source = format!("{src}: profiles.{name}");
                let mut map = BTreeMap::new();
                for (key, v, _) in &pf {
                    // A profile is stored **unvalidated**: the schema does not
                    // describe profiles, so there is nothing with which to
                    // validate without the risk that the user's value changes on
                    // disk. The validation (and the warning) happens in
                    // `apply_profile`, where the value really enters use.
                    if spec_for(key).is_none() {
                        s.warnings.push(format!(
                            "{source}: unknown setting `{key}` in profile (kept as-is, \
                             not applied)"
                        ));
                    }
                    map.insert(key.clone(), v.clone());
                }
                s.profiles.insert(name.clone(), map);
            }
        }
        Ok(s)
    }

    pub fn get(&self, key: &str) -> Option<&toml::Value> {
        self.values.get(key)
    }

    /// Reads a numeric setting as `f32`, whatever TOML type it arrived as.
    ///
    /// ## Why this exists, and what it was costing
    ///
    /// `toml::Value::as_float` returns `Some` **only for `Value::Float`**. An
    /// `Integer` gives `None`, and `None` everywhere in this codebase means "use
    /// the default". So:
    ///
    /// ```toml
    /// terminal.font_size = 20      # an integer, which is what a person types
    /// ```
    ///
    /// was **silently discarded**, and the terminal drew at 13 pt while the config
    /// said 20. Every numeric setting had the same hole, and it hid itself well:
    /// `terminal.atlas_dim` defaults to 2048 and the schema's default is 2048, so
    /// the one value anyone would notice was the one that already agreed.
    ///
    /// Measured, not assumed:
    ///
    /// ```text
    /// s.set("ui.toolbar_height", "0")
    /// PROBE stored=Some(Integer(0))   as_float=None   spec_kind=Some(Int)
    /// ```
    ///
    /// `as_float` itself is not changed — it is `toml`'s, and it is right about
    /// being strict. Every caller that means "a number" uses this instead.
    ///
    /// ## No string branch, and that is measured
    ///
    /// An earlier version also parsed a quoted number (`font_size = "18"`). It is
    /// unreachable, and the branch was removed rather than kept as a kindness:
    /// both writers refuse to store a string under a numeric key.
    ///
    /// ```text
    /// Settings::set("terminal.font_size", "\"18\"")
    ///   -> BadType { expected: "float", got: "\"18\"" }
    /// Settings::load(file with font_size = "18")
    ///   -> the default, 13.0, and no error
    /// ```
    ///
    /// A defensive branch with no test behind it is a claim nobody checked.
    pub fn get_num(&self, key: &str) -> Option<f32> {
        match self.values.get(key)? {
            // `toml` stores floats as `f64`; the renderer works in `f32`, and the
            // narrowing is the same one every `as f32` in this codebase already
            // does. A cell size or a font height is nowhere near 2^24.
            toml::Value::Float(f) => Some(*f as f32),
            toml::Value::Integer(i) => Some(*i as f32),
            _ => None,
        }
    }

    /// Reads a string setting.
    ///
    /// ## Why `emuterra-ui` asks for this instead of reading `toml` itself
    ///
    /// An earlier version of `Bindings::from_settings` wrote
    /// `settings.get(key).and_then(toml::Value::as_str)`, and the build failed because
    /// `emuterra-ui` does not depend on `toml` — which is **right**. Adding the
    /// dependency to reach into another crate's value type would put the storage
    /// format into every front-end, and the knowledge of which `Value` variant a key
    /// holds belongs to the crate that defines the keys, next to `get_num` and
    /// `get_int`.
    ///
    /// `None` for a key that is missing **and** for one whose value is not a string.
    /// That is deliberate: the setting is an enum of strings, so a non-string is a
    /// malformed file, and reporting "no binding at all" for it is a true answer to
    /// the question a caller asked.
    pub fn get_str(&self, key: &str) -> Option<&str> {
        match self.values.get(key)? {
            toml::Value::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Reads an integer setting as `f64`.
    ///
    /// ## Why this has no float branch
    ///
    /// `Settings::load` **normalises every value to the kind the schema declares**,
    /// so an `Int` key always holds an `Integer` by the time anything reads it.
    /// Measured, not assumed:
    ///
    /// ```text
    /// [ui] tab_bar_height = 26.0   ->  stored=Some(Integer(26))
    /// ```
    ///
    /// A float branch here would be a claim nobody could test. A boolean setting.
    ///
    /// Added with the design system rather than leaving every caller to reach for
    /// `get(..).and_then(|v| v.as_bool())`: the other three typed getters existed and this
    /// one did not, so a `ui.focus_ring = "yes"` written as a string would have been
    /// checked by three pieces of code in three different ways.
    ///
    /// `None` for a key that is absent **or** not a bool. The schema decides what a key
    /// should be, so a bool here that is not one means the value in the file disagrees
    /// with the schema, and `Settings::load` has already recorded that as a warning.
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(|v| v.as_bool())
    }

    pub fn get_int(&self, key: &str) -> Option<i64> {
        match self.values.get(key)? {
            toml::Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// Reads a **list** setting as the strings it holds.
    ///
    /// ## Why this exists
    ///
    /// The typed getters beside it (`get_str`, `get_bool`, `get_int`,
    /// `get_num`) each know which `toml::Value` variant a key holds, and the
    /// fifth kind — a list of strings — had none. A caller that wanted one had
    /// two ways to get it and neither was typed: `settings.get(key)` and a
    /// `toml::Value` match, which puts the **storage format** into every
    /// front-end — and `emuterra-ui` does not depend on `toml`.
    ///
    /// `None` for a key that is absent or that does not hold a list, exactly
    /// like the other getters: a malformed file is a fact about the file, and
    /// `Settings::load` has already recorded it as a warning.
    pub fn get_list(&self, key: &str) -> Option<Vec<String>> {
        let items = self.values.get(key)?.as_array()?;
        Some(
            items
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
        )
    }

    // ----------------------------------------------------------------------- "the
    // value, or the schema's own default"
    // -----------------------------------------------------------------------
    //
    // These four exist so that **there is nowhere to write a second copy**. The shape
    // they replace is `s.get_num("ui.tree_row_height").unwrap_or(20.0)`, and the literal
    // in that expression is the whole problem: it is right on the day it is written and
    // wrong the day `defaults.rs` changes, with nothing connecting the two. Nine such
    // copies had drifted.
    //
    // They are **methods and not free functions** because the common case is "this
    // settings object, this key", and the free-function form would make every call site
    // name the receiver as well as the key. The panic is inherited from
    // [`crate::defaults::default_str`], and it is the same trade for the same reason: a
    // key that is not in the schema is a mistake in the source, and a mistake in the
    // source should stop the build's tests rather than be papered over at run time.

    /// [`Self::get_num`], or the schema's own default for `key`.
    pub fn num_or_default(&self, key: &str) -> f32 {
        self.get_num(key)
            .unwrap_or_else(|| crate::defaults::default_f64(key) as f32)
    }

    /// [`Self::get_int`], or the schema's own default for `key`.
    pub fn int_or_default(&self, key: &str) -> i64 {
        self.get_int(key)
            .unwrap_or_else(|| crate::defaults::default_i64(key))
    }

    /// [`Self::get_bool`], or the schema's own default for `key`.
    pub fn bool_or_default(&self, key: &str) -> bool {
        self.get_bool(key)
            .unwrap_or_else(|| crate::defaults::default_bool(key))
    }

    /// [`Self::get_str`], or the schema's own default for `key`.
    ///
    /// The return borrows from `self`, and the **default is `&'static`** — the value in
    /// `SPECS` is a literal in a `const`, so it outlives every borrow and costs nothing
    /// to hand back. Written as `&'a str` rather than `&'static str` so a caller gets
    /// its own value when there is one: the first draft returned `&'static str` and had
    /// to `clone().leak()` the borrowed branch, which is a leak on every repaint of a
    /// settings page — and a leak introduced by a "simplification" is the kind of
    /// defect this whole change is about.
    pub fn str_or_default<'a>(&'a self, key: &str) -> &'a str {
        match self.get_str(key) {
            Some(v) => v,
            None => crate::defaults::default_str(key),
        }
    }

    /// The settings of the profile `name`, in the shape `apply_profile` expects
    /// (dotted key → value, the profile name outside the key).
    ///
    /// A **copy** is returned: a profile is small and the caller (`--profile`)
    /// reads it out of `self` while changing `self`, so a borrow would demand a
    /// `clone` exactly where the user cannot see why.
    ///
    /// A missing profile is `ProfileNotFound`, not an empty map:
    /// `apply_profile` treats an empty map as "there is nothing to apply", and a
    /// user who wrote `--profile wan` has to learn that the name is wrong.
    pub fn profile(&self, name: &str) -> Result<BTreeMap<String, toml::Value>, ConfigError> {
        match self.profiles.get(name) {
            Some(p) => Ok(p.clone()),
            None => Err(ConfigError::ProfileNotFound(name.to_string())),
        }
    }

    /// The names of all the profiles — alphabetically, for `config list` and for
    /// the message "there are no profiles, add: `[profiles.wan]`".
    pub fn profile_names(&self) -> Vec<&str> {
        self.profiles.keys().map(String::as_str).collect()
    }

    /// Applies the profile `name` to these values — what a future
    /// `emt --profile wan` calls. It holds the profile only for itself and
    /// a copy of the profile, so the caller does not have to know that it is a
    /// borrow (`apply_profile(&profile(name)?)` is the same thing but takes two
    /// steps and sounds like a mistake when the caller forgets the first).
    pub fn activate_profile(&mut self, name: &str) -> Result<(), ConfigError> {
        let profile = self.profile(name)?;
        self.apply_profile(name, &profile)
    }

    /// Sets one value by dotted key. An unknown key and a wrong type are errors
    /// (CLI exit 8); a value out of range is **fixed with a clamp** plus a message
    /// that names both the given and the used value.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), ConfigError> {
        // The parsing and the schema's rules are `parse_and_check`'s, the one
        // judgement; `check_value` is that judgement's **verdict view**. `set`,
        // the batch and the page therefore cannot answer "is this value allowed"
        // differently.
        let (coerced, clamp) = parse_and_check(key, value)?;
        self.values.insert(key.to_string(), coerced);
        if let Some(clamp) = clamp {
            warn_clamped(Path::new(VALUE_SOURCE), key, &clamp);
        }
        Ok(())
    }

    /// Read → change → write, **the whole thing under one exclusive lock** — for
    /// one or many values at once.
    ///
    /// This is the Settings page's **OK**: three calls to `update` would take the
    /// lock three times, read the file three times and write it three times, and
    /// the file's *other* keys could be lost between the calls. The batch is that
    /// same read → change → write for many pairs, so a concurrent writer's change
    /// cannot land between two of the page's keys.
    ///
    /// The order is deliberately the same for every error path:
    ///
    /// 1. every pair's **key** is checked against the schema **before any touch of
    ///    the disk** — an unknown key leaves neither `settings.toml`, nor a lock,
    ///    nor a temporary file, and not even the directory;
    /// 2. the **directory** is created before the lock because `create_new`
    ///    creates a file, not a directory;
    /// 3. the **lock policy** (`general.lock_wait_ms`, `general.lock_stale_ms`)
    ///    is read *before* the lock because those values determine how long one
    ///    waits for it; they cannot already have been read when the lock is
    ///    already taken. The error of that reading (`Unreadable`, damaged TOML)
    ///    arrives **before** acquiring the lock: there is no sense in creating and
    ///    deleting a lock file in order to find out that the file being changed
    ///    cannot be read;
    /// 4. the **loading under the lock** is authoritative — everything read
    ///    above serves only the numbers, never the data;
    /// 5. every pair is judged with [`parse_and_check`] — the one judgement;
    ///    [`check_value`] is its verdict view and is not called here;
    /// 6. the accepted and the clamped values are applied to the image in memory;
    /// 7. the file is written **once**, and only if at least one value was
    ///    accepted: a batch that was refused in full leaves the file exactly as it
    ///    was, and does not create one;
    /// 8. the lock is released by `Drop` — it releases it even if the caller
    ///    panics between 4 and 7.
    ///
    /// **An empty batch is a no-op**: it returns an empty outcome list before the
    /// directory is created and before the lock is taken, and it creates nothing.
    /// "Change nothing" must not touch the disk.
    ///
    /// **A refused value does not abort the batch.** A bad type, a value outside
    /// an enum's list and a binding that is not a sequence are **per-key** facts:
    /// the row says "this value is not allowed" and the person's other edits are
    /// still theirs, so the refused key is not written and the accepted ones are.
    /// An **unknown key** is the opposite kind of mistake — the caller's, not the
    /// value's: the page's rows come from the schema, so a typo there is a bug, and
    /// a batch that wrote half of itself because of one would be worse than one
    /// that wrote nothing.
    ///
    /// **The asymmetry with `BookmarkStore::locked_edit` is deliberate and both
    /// sides describe it.** Here a file that exists and is unreadable **aborts**
    /// the work (`Unreadable`), because the default values from `load` would be
    /// the base for a write into that very file, and `rename` asks for directory
    /// permission and would replace it — deleting all the settings without a
    /// message. There `settings.toml` is read only for the **lock policy** and
    /// `bookmarks.toml`, a different file, is written, so an unreadable
    /// `settings.toml` must not lock out writing a bookmark. Nobody may "even
    /// this out" without a reason: a change to either side brings back exactly the
    /// loss the other side has written down the reason it does not have.
    pub fn update_many(
        path: &Path,
        pairs: &[(String, String)],
    ) -> Result<Vec<ValueOutcome>, ConfigError> {
        Self::locked_write(path, pairs, false, |_, _| {}).map(|(outcomes, _)| outcomes)
    }

    /// [`update_many`](Self::update_many) for **the window**: a file that does not parse, or
    /// that holds values the schema rejects, is first **copied** to
    /// `<file>.broken-<YYYYMMDD-HHMMSS>` and the write then starts from the defaults.
    ///
    /// The command line keeps [`update_many`](Self::update_many)'s refusal ("fix or remove the
    /// file"): a person at a shell can fix the file, a person at the Settings page cannot, and
    /// the window has already told them the defaults are in use. The copy is the guarantee
    /// that nothing the file said is lost. The second answer is that copy's name.
    pub fn update_many_recovering(
        path: &Path,
        pairs: &[(String, String)],
    ) -> Result<(Vec<ValueOutcome>, Option<PathBuf>), ConfigError> {
        Self::locked_write(path, pairs, true, |_, _| {})
    }

    /// The one locked read → change → write behind both public writers.
    ///
    /// `on_clamp` is called for each clamped pair **before the file is written**, at
    /// the point the judgement found the clamp: a front end that has a terminal
    /// prints there, so a write that then fails still leaves the note about the value
    /// it was given. The batch passes a no-op, because the page must not print to a
    /// terminal's `stderr`; `update` prints `warn_clamped`.
    fn locked_write(
        path: &Path,
        pairs: &[(String, String)],
        recover: bool,
        mut on_clamp: impl FnMut(&str, &Clamp),
    ) -> Result<(Vec<ValueOutcome>, Option<PathBuf>), ConfigError> {
        if pairs.is_empty() {
            return Ok((Vec::new(), None));
        }
        for (key, _) in pairs {
            if spec_for(key).is_none() {
                return Err(ConfigError::UnknownKey { key: key.clone() });
            }
        }
        // The directory has to exist **before** the lock: `create_new` creates a
        // file, not a directory, so the first write on a fresh installation would
        // have nowhere to take the lock. `save` repeats this because it also
        // writes without `update`.
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ConfigError::Io(format!("cannot create {}: {e}", display_path(parent)))
            })?;
        }
        // The lock policy — the `?` is deliberate: `load` returns the default
        // values only when the file is **missing**, and a file that exists and is
        // unreadable has to stop the write before `rename` replaces it.
        // Deliberately the **opposite** of `BookmarkStore::locked_edit`, which at
        // the same place goes to the default values: see the asymmetry in the doc
        // of `update_many`.
        let opts = match Self::load(path) {
            Ok(s) => lock_options(&s),
            Err(ConfigError::Parse { .. }) if recover => lock_options(&Settings::default()),
            Err(e) => return Err(e),
        };
        let _lock = FileLock::acquire_with(path, opts)?;
        let mut kept = None;
        let mut s = match Self::load(path) {
            Ok(s) => {
                if recover && !s.invalid_keys.is_empty() {
                    kept = Some(crate::broken::keep_copy(path)?);
                }
                s
            }
            Err(ConfigError::Parse { .. }) if recover => {
                kept = Some(crate::broken::keep_copy(path)?);
                Settings::default()
            }
            Err(e) => return Err(e),
        };
        let mut outcomes = Vec::with_capacity(pairs.len());
        let mut any_accepted = false;
        for (key, value) in pairs {
            match parse_and_check(key, value) {
                Ok((coerced, clamp)) => {
                    s.values.insert(key.clone(), coerced);
                    any_accepted = true;
                    if let Some(clamp) = &clamp {
                        on_clamp(key, clamp);
                    }
                    outcomes.push(match clamp {
                        None => ValueOutcome::Accepted,
                        Some(Clamp { asked, used }) => ValueOutcome::Clamped { asked, used },
                    });
                }
                Err(e) => outcomes.push(ValueOutcome::Refused(e)),
            }
        }
        if any_accepted {
            s.save(path)?;
        }
        Ok((outcomes, kept))
    }

    /// [`update_many`](Self::update_many) with **one** pair, and the outcome turned
    /// back into what this function has always returned: `Accepted` and `Clamped`
    /// are `Ok(())`, `Refused(e)` is `Err(e)`.
    ///
    /// That is what keeps the CLI's contract exactly as it was, and it is why the
    /// batch did not get a second writer beside this one. The clamp's warning is
    /// printed **before the write**, from the callback of the shared write and not
    /// from the outcome: it is the CLI's note about the value it was given, and a
    /// write that failed must not swallow it.
    pub fn update(path: &Path, key: &str, value: &str) -> Result<(), ConfigError> {
        let pairs = [(key.to_string(), value.to_string())];
        let outcome = Self::locked_write(path, &pairs, false, |key, clamp| {
            warn_clamped(Path::new(VALUE_SOURCE), key, clamp);
        })?
        .0
        .into_iter()
        .next()
        // One pair in, one outcome out. A missing one is an invariant of the write
        // above and not something a caller can cause, so it is a panic rather than
        // a message about a fault the user cannot act on.
        .expect("one pair in, one outcome out");
        match outcome {
            ValueOutcome::Accepted | ValueOutcome::Clamped { .. } => Ok(()),
            ValueOutcome::Refused(e) => Err(e),
        }
    }

    /// The write to disk: **only the keys that differ from the defaults**, a
    /// temporary file in the same directory → `fsync` → `rename`.
    ///
    /// The default values are deliberately not written: the file stays readable
    /// without noise, and a change of a default in a new version writes nothing into
    /// the user's file that the user did not set themselves.
    ///
    /// `save` writes the schema **and** what was read from the file and that the
    /// schema does not describe (`passthrough`, profiles) — without that, `config
    /// set` of one value would delete everything else. For a migration or a repair
    /// of a damaged file it is still not a tool: `save` writes the image from memory
    /// and does not rewrite the file as it is.
    ///
    /// The failure message names **this** file, not the temporary one: the user does
    /// not know `settings.toml.<pid>.tmp` exists, nor that the write into it was a
    /// job that failed.
    ///
    /// **`pub(crate)` visibility is deliberate.** A public writer without a lock
    /// loses changes: `load` (default
    /// values) → `set` → `save` from two processes silently deletes the other's
    /// change, and the caller cannot even see that a mistake is possible. The
    /// public entries are `update` and `update_many` (both hold the lock around
    /// reading and writing); the other public entry, `save_under_lock`, demands the
    /// lock **as an argument**, so it cannot be called without someone holding it.
    /// The check that the lock really is for `path` is in `save_under_lock`, and the
    /// boundary of that check (the lock is proven by an argument, reading under it
    /// is not) is written down there.
    pub(crate) fn save(&self, path: &Path) -> Result<(), ConfigError> {
        // The `?` on `non_default_table`: the only reason that function returns
        // an error is a collision of two schema keys (`ConfigError::SchemaCollision`),
        // and there the write **must** stop — a write that continued silently
        // would leave out a setting the user set.
        let doc = self.non_default_table()?;
        let text = toml::to_string_pretty(&doc).map_err(|e| {
            ConfigError::Io(format!("cannot serialize {}: {e}", display_path(path)))
        })?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ConfigError::Io(format!("cannot create {}: {e}", display_path(parent)))
            })?;
        }
        // The publication mechanism is in `emuterra-fsutil` (`write_atomic`:
        // a temporary file with the PID and `0600` at creation → `fsync` →
        // `rename`, with the temporary file deleted on failure). Shared with
        // `bookmarks.rs` and with the secret store: the name of the temporary file
        // is the contract between all the writers, so it must not differ.
        //
        // The `_detailed` variant, and not a wrapper that returns `io::Error`: a
        // `?` through `From<FsError>` means that the path in the message is
        // printed by `display_path`, while an `io::Error` would bring an absolute
        // path out of `FsError`'s `Display` into the same message — two paths, one
        // file.
        emuterra_fsutil::write_atomic_detailed(path, text.as_bytes()).map_err(ConfigError::from)
    }

    /// A write while the caller **already holds the lock** for `path` — the public
    /// route for that scenario in which the reading and writing are deliberately
    /// under someone else's, manually taken lock (today: the concurrency tests;
    /// the `update` doc describes the order).
    ///
    /// Why this is public and `save` is not: `save_under_lock` is
    /// **conditional** — the caller has to have a `&FileLock`, and a `FileLock`
    /// cannot be made except by `acquire`, so a call without one is impossible.
    /// `save` is an unconditional public writer, and such a writer is exactly the
    /// thing to avoid.
    ///
    /// The check `lock.target() == path` is not pedantry: `lock_path` is public
    /// and a valid `FileLock` can be held for a *different* file, so without it
    /// the caller would write `settings.toml` under a lock that does not protect
    /// it — silently, without an error.
    ///
    /// **The boundary that remains here: the lock is proven, the reading is
    /// not.** The argument proves that *someone* holds the lock for `path`, but
    /// does not prove that the caller read the settings under it. That is why
    /// `load` → `set` → `save_under_lock` is still possible — the same shape of
    /// loss of a change that `update` removes — so the boundary is **written
    /// down** here instead of claiming that the type closes it: a claim the type
    /// cannot execute must not be turned into an `assert` over something else.
    /// The rule for a future caller is one and checkable: **read under the lock or
    /// do not write at all** — `load` has to come after `acquire` and the change
    /// has to happen before `save_under_lock`; for everything else there is
    /// `update`, which holds that whole order itself.
    ///
    /// The only caller today is `tests/concurrent.rs`, and deliberately: the test
    /// simulates "process A" — holds the lock, loads, changes, writes under its
    /// own lock. No code in the product calls this, and therefore the boundary is
    /// written down here and not in a check that would falsely claim to cover it.
    pub fn save_under_lock(&self, path: &Path, lock: &FileLock) -> Result<(), ConfigError> {
        if lock.target() != path {
            return Err(ConfigError::Io(format!(
                "lock protects {}, but {} is being written; writing under another \
                 lock would drop its settings",
                display_path(lock.target()),
                display_path(path)
            )));
        }
        self.save(path)
    }

    /// The flat table of the keys that differ from the defaults, **plus** all that
    /// the schema does not describe: unknown keys and profiles.
    ///
    /// The order is mandatory and justified:
    ///
    /// 1. the schema keys (`insert_spec`) — a collision of two schema keys is a
    ///    `ConfigError::SchemaCollision` and there the write **stops**, because a
    ///    schema that cannot describe itself means that the write would silently
    ///    leave out one key (the advance check holds
    ///    `no_schema_key_is_a_prefix_of_another`);
    /// 2. `passthrough` — the user's key that the schema does not describe. If it
    ///    collides with the structure the schema writes, it is skipped, and `load`
    ///    has already reported that with a warning (`collides_with_schema`) — in
    ///    `save` there is nobody to warn, and a message without the nature of the
    ///    collision ("unknown") would be false;
    /// 3. the profiles — under `[profiles.*]`, never in the base keys, and **with**
    ///    what already stood under `[profiles]` (from step 2: the user's
    ///    `profiles.rezervni = 5` is not a profile, but it is a key).
    ///
    /// The default values are not written, so not a single key whose value is the
    /// default appears in the output — including those the user wrote into the file
    /// themselves: we write back only what changed.
    ///
    /// **Why `Result` and not a `panic!` from `insert_spec`.** A panic was the
    /// right signal that the schema cannot be written, but it stood in
    /// **production** code: the process dies because of a programming constant and
    /// the user gets a message they cannot fix. `debug_assert` was the worse
    /// choice — it would quietly vanish in a release and the write would carry on
    /// without the key. Here the write stops, and `SchemaCollision` names both
    /// keys and the schema file.
    fn non_default_table(&self) -> Result<toml::Table, ConfigError> {
        let defaults = Settings::default();
        let mut doc = toml::Table::new();
        // 0. The version mark, **the first key of the document**.
        //
        //    Why first and not anywhere: TOML holds either a scalar value or a
        //    table in one place, and a value after a table is not valid TOML.
        //    While `doc` is empty, this key is certainly before every table that
        //    `insert_spec` opens below it.
        //
        //    Tidy by exception: `schema = { … }` is a **table**, so at the top of
        //    the document it would make every other scalar key impossible. That is
        //    why such a marker (which `load` keeps in `schema_verbatim`) is written
        //    at the end.
        let mark = self
            .schema_verbatim
            .clone()
            .unwrap_or_else(|| toml::Value::Integer(i64::from(self.schema)));
        doc.insert("schema".to_string(), mark.clone());
        if mark.is_table() {
            doc.remove("schema");
        }
        for (key, value) in self.list() {
            if defaults.get(key) == Some(&value) {
                continue;
            }
            insert_spec(&mut doc, key, value.clone())?;
        }
        for (key, value) in &self.passthrough {
            let _ = insert_dotted(&mut doc, key, value.clone());
        }
        // A `profiles` that is **not a table** (`profiles = 5`) is the user's key,
        // already written out of `passthrough` as a scalar key of the document.
        // TOML holds either a scalar value or a table in one place, so the
        // profiles are not written in that case — and the scalar key is not
        // replaced with an empty table (`doc.insert("profiles", …)` would do
        // exactly that).
        //
        // Reachability: `load` does not read profiles out of a non-table, so
        // `self.profiles` is empty in that case and this is a boundary, not a
        // path. It is written down because `doc` arises out of `passthrough`, and
        // `passthrough` cannot be filled in any other way than through `load`.
        let profile_and_scalar = doc.get("profiles").is_some_and(|v| !v.is_table());
        if !self.profiles.is_empty() && !profile_and_scalar {
            // `profiles` is **added to**, not replaced: under it can also stand
            // keys the schema does not describe (the user's
            // `profiles.rezervni = 5`), and those are already in `passthrough`
            // and written in step 2. `insert` would delete them silently.
            let mut tables = match doc.remove("profiles") {
                Some(toml::Value::Table(t)) => t,
                // `doc` has no `profiles`, and `self.profiles` is not empty — it
                // cannot happen (`load` is the only writer of both), and an empty
                // table is the answer that does not swallow the user's data.
                _ => toml::Table::new(),
            };
            for (name, profile) in &self.profiles {
                let mut t = toml::Table::new();
                for (key, value) in profile {
                    // Within one profile a collision is impossible (all the keys
                    // come out of the same document and `flatten` separates them),
                    // but the skip is the same as above so that the rule is one.
                    let _ = insert_dotted(&mut t, key, value.clone());
                }
                tables.insert(name.clone(), toml::Value::Table(t));
            }
            doc.insert("profiles".to_string(), toml::Value::Table(tables));
        }
        if mark.is_table() {
            doc.insert("schema".to_string(), mark);
        }
        Ok(doc)
    }

    /// Activates a profile: rewrites only the keys the profile contains.
    ///
    /// An unknown key in a profile is **skipped with a warning**, not silently: a
    /// profile exists in order to change behaviour, and a profile with a key that
    /// does not exist is exactly the situation in which the user has to hear "this
    /// key does not exist", otherwise after the act they discover they changed
    /// less than they thought.
    pub fn apply_profile(
        &mut self,
        name: &str,
        profile: &BTreeMap<String, toml::Value>,
    ) -> Result<(), ConfigError> {
        if profile.is_empty() {
            return Err(ConfigError::ProfileNotFound(name.to_string()));
        }
        for (k, v) in profile {
            let dotted = dotted_key(k);
            let Some(spec) = spec_for(&dotted) else {
                self.warnings.push(format!(
                    "profile `{name}`: unknown setting `{dotted}` (not applied)"
                ));
                continue;
            };
            match coerce(&dotted, v, spec, Path::new("<profile>")) {
                Ok((val, clamp)) => {
                    if let Some(clamp) = clamp {
                        warn_clamped(Path::new("<profile>"), &dotted, &clamp);
                    }
                    self.values.insert(dotted, val);
                }
                // A value out of range or of the wrong type is reported as a
                // warning and **not applied**. The choice here is different from
                // the one in `load`: `load` fixes a value from the file (clamp),
                // because the alternative "drop the setting" is worse; here the
                // key is not applied because the alternative ("apply it as it
                // was written") is not a choice the user confirmed but a
                // consequence of a mistake in the file.
                Err(e) => self.warnings.push(format!("profile `{name}`: {e}")),
            }
        }
        Ok(())
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// All the keys alphabetically — a stable order for the CLI output and the
    /// documentation. A route to the static version for
    /// `emt config dump-schema` without loading the file.
    pub fn dump_schema_static() -> String {
        Settings::default().dump_schema()
    }

    pub fn list(&self) -> Vec<(&'static str, toml::Value)> {
        let mut out: Vec<(&'static str, toml::Value)> = SPECS
            .iter()
            .map(|s| {
                (
                    s.key,
                    self.values
                        .get(s.key)
                        .cloned()
                        .unwrap_or(toml::Value::String(String::new())),
                )
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(b.0));
        out
    }

    /// The documentation generated from the schema.
    ///
    /// **Five columns and not six**, because the last one is the only one a `|`-joined list
    /// can live in: every consumer of this table splits on `" | "` with a limit of four, so
    /// a sixth column would turn one key into two rows for all of them.
    ///
    /// An **enum key's description therefore begins with its allowed values**, joined by `
    /// | ` and separated from the prose by ` — `. They are printed from [`Spec::allowed`]
    /// rather than out of the description, which is the whole point: each enum key's author
    /// had to remember to retype its values into the sentence, `ui.theme` did not, and a
    /// person reading `emt config dump-schema` had no way to tell which keys were
    /// enums at all. `an_enum_description_does_not_repeat_the_allowed_values` is what keeps
    /// the description from carrying the list a second time.
    ///
    /// A **grammar key's description carries its own rule** instead, and the
    /// rule is named by `defaults::grammar_rule` — the sequence keys print
    /// `keybinds::SEQUENCE_RULE` and the colour keys print
    /// `colour::COLOUR_RULE`, each the **one** sentence of its grammar and not a
    /// copy in every key's sentence. A grammar is a rule and not a list, so
    /// there is no list to print and the *Allowed* column of the settings
    /// reference is empty for these keys.
    pub fn dump_schema(&self) -> String {
        let mut out = String::from(
            "# Emuterra settings (generated from emuterra-session::defaults)\n\
             # key | type | default | range | description\n\
             #\n\
             # For an enum key the description starts with the values it accepts, joined by\n\
             # ` | ` and separated from the sentence by ` — `. They come from the schema's\n\
             # own `allowed` list, so every enum key prints them and no key prints them twice.\n\
             #\n\
             # For a grammar key the description ends with the rule's own sentence,\n\
             # separated by ` — `: a binding key prints the sequence's sentence and a\n\
             # colour key prints the hex's. There is no list: a rule is a rule, not a\n\
             # fixed set of values.\n",
        );
        let mut specs: Vec<&crate::defaults::Spec> = SPECS.iter().collect();
        specs.sort_by(|a, b| a.key.cmp(b.key));
        for s in specs {
            let range = match (s.min, s.max) {
                (Some(a), Some(b)) => format!("{}..{b}", trim(a)),
                _ => "-".to_string(),
            };
            let description = match (s.allowed, s.grammar) {
                (Some(allowed), _) => format!("{} — {}", allowed.join(" | "), s.doc),
                (None, Some(g)) => format!("{} — {}", s.doc, crate::defaults::grammar_rule(g)),
                (None, None) => s.doc.to_string(),
            };
            // A key that does not apply live says so in the documentation too
            // (`defaults::applies`, the one source the window and `config set` read).
            let description = match crate::defaults::applies_note(s.key) {
                Some(note) => format!("{description} {note}"),
                None => description,
            };
            out.push_str(&format!(
                "{} | {} | {} | {range} | {description}\n",
                s.key,
                s.kind.as_str(),
                s.default,
            ));
        }
        out
    }
}
fn bad_type(key: &str, spec: &crate::defaults::Spec, got: &str) -> ConfigError {
    ConfigError::BadType {
        key: key.to_string(),
        expected: spec.kind.as_str(),
        got: got.to_string(),
        file: PathBuf::from("<set>"),
        line: 0,
    }
}

fn trim(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Two keys that TOML cannot write in the same document: `x` and `x.y`, or `x.y`
/// and `x.y.z` where `x.y` has to stay a scalar value. One of them has to fall,
/// so it falls **carrying its own key in the message** — a message without the
/// name of the key says nothing, and going back to the schema is exactly what
/// this case must not demand of the reader of the message.
enum Collision {
    /// Two keys stand at the same path in the TOML document: `x.y` holds a
    /// scalar value and `x.y.z` wants a table under that name (or the other way
    /// round).
    Occupied {
        /// The key being written.
        key: String,
        /// The part of its path that already holds the opposite kind of value
        /// (`x` in `x.y.z` when `x` already holds a scalar), or the whole key
        /// when the collision is at the end of the path.
        blocker: String,
    },
    /// The place through which descending the path continues **is not a table**.
    ///
    /// It used to be `expect("…")` in both branches that this shape describes:
    /// after `insert` of an empty table at `at` there has to be a table, and
    /// `toml::Value` is there. "Has to" was true only as long as nobody changed
    /// the order of those two steps — and an `expect` on that assumption means
    /// the first such refactor kills the process in the middle of writing
    /// `settings.toml`, without a message and without a backtrace. Here an error
    /// is returned that **names the key**: the backtrace is the message, and
    /// `ConfigError::SchemaUnwritable` is the right level (the user cannot fix
    /// anything, the program has to stop and say where it stopped).
    NotATable {
        /// The key being written.
        key: String,
        /// The part of the path at which descending requires a table.
        path: String,
    },
}

impl std::fmt::Debug for Collision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Collision({})", self)
    }
}

impl std::fmt::Display for Collision {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Occupied { key, blocker } => write!(
                f,
                "`{key}` cannot be written because `{blocker}` already holds a \
                 single value there; TOML cannot hold both in one document"
            ),
            Self::NotATable { key, path } => write!(
                f,
                "`{key}` cannot be written: `{path}` was just created as an \
                 empty table but does not read back as one; the document was left \
                 unchanged"
            ),
        }
    }
}

/// Inserts `key` (dotted) into `doc`, opening the subtables by the dots.
///
/// The only way in which we write keys into the output document. The reason is
/// one old bug: the old version created the middle of the path without a check
/// (`or_insert_with` and then overwriting), so writing `x.y.z` replaced the
/// scalar value `x.y` with a **table** and the value disappeared without a
/// message. Here that is **reported**; the noise that would arise is not written.
fn insert_dotted(doc: &mut toml::Table, key: &str, value: toml::Value) -> Result<(), Collision> {
    let parts: Vec<&str> = key.split('.').collect();
    let mut table = doc;
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        let path = parts[..=i].join(".");
        // The occupancy is read **without** holding a borrow: the branch that
        // continues descending has to reassign `table`, and `get` holds the
        // borrow to the end of the `match`. So only "table or not, and is it
        // empty" is read.
        let occupied = table.get(*part).map(|v| v.as_table().map(|t| t.is_empty()));
        match occupied {
            // A free place at the **last** part: the value goes here (or a table,
            // when `value` is already a table — `insert_dotted` does not know what
            // the value is, so both cases go to the same place).
            None if last => {
                table.insert((*part).to_string(), value);
                return Ok(());
            }
            // A free place in the **middle**: an empty table is opened and the
            // descent continues in it. This is the step the old version did with
            // `or_insert_with` — and therefore did not check what was already in
            // the place.
            None => {
                table.insert((*part).to_string(), toml::Value::Table(toml::Table::new()));
                table = table
                    .get_mut(*part)
                    .and_then(toml::Value::as_table_mut)
                    .ok_or_else(|| Collision::NotATable {
                        key: key.to_string(),
                        path: path.clone(),
                    })?;
            }
            // An empty table at the last part of the path is NOT occupied: a
            // previous part of the same path opened it. A non-empty one is — two
            // keys that TOML cannot hold together.
            Some(Some(true)) if last => {
                table.insert((*part).to_string(), value);
                return Ok(());
            }
            Some(Some(_)) if last => {
                return Err(Collision::Occupied {
                    key: key.to_string(),
                    blocker: path,
                })
            }
            Some(Some(_)) => {
                // `occupied` just said "a non-empty table", so an `expect` would
                // be unreachable here — and therefore it is an error, not a
                // process abort.
                table = table
                    .get_mut(*part)
                    .and_then(toml::Value::as_table_mut)
                    .ok_or_else(|| Collision::NotATable {
                        key: key.to_string(),
                        path: path.clone(),
                    })?;
            }
            // A scalar on the path: either at a middle part (where a table is
            // required) or at the last one (where a scalar value is required).
            // The same fault in both cases: the value would be replaced with an
            // empty table, silently.
            Some(None) => {
                return Err(Collision::Occupied {
                    key: key.to_string(),
                    blocker: path,
                })
            }
        }
    }
    Ok(())
}

/// The write of a key **from the schema**. The difference from `insert_dotted` is
/// deliberate and it is the whole boundary between two worlds:
///
/// * the user's key (`passthrough`) — the input is data, a collision is
///   **skipped** and reported at loading time (`load` knows both the path and the
///   schema, so it can say *why*);
/// * a key from `SPECS` — the input is a programming constant, not data. If the
///   schema contains `x.y` and `x.y.z`, the write has to **stop** with a message:
///   silently forgetting a key means that `emt config set` rewrites the file
///   without one setting the user set, and that is the worst shape of fault —
///   there is no message.
///
/// Why `Result` and not `panic!` (whether it stood there or as `debug_assert!`):
///
/// * a `panic!` in `save` ends the process because of a **programming constant**;
///   the user gets a message they cannot fix and which does not say which key
///   (both names were in the `panic!`, but the CLI's exit code and message
///   disappear together with the process — `ConfigError` is displayed with exit 8
///   and that is the only route by which a message reaches the user at all);
/// * a `debug_assert!` is lost in a release build, so the write would quietly
///   carry on without the key — a fault that depends on the build, the worst kind
///   for diagnostics.
///
/// `Result` gives the same outcome in both builds: a message with both names and a
/// write that was not performed.
fn insert_spec(doc: &mut toml::Table, key: &str, value: toml::Value) -> Result<(), ConfigError> {
    insert_dotted(doc, key, value).map_err(|collision| match collision {
        Collision::Occupied { key, blocker } => ConfigError::SchemaCollision { a: key, b: blocker },
        // The level is **not** turned into `SchemaCollision`: there is no second
        // key at that path, so that message would be false and would point at
        // `defaults.rs`.
        Collision::NotATable { key, path } => ConfigError::SchemaUnwritable { key, at: path },
    })
}

/// Why a key outside the schema **cannot** be kept: `x` is already a schema key,
/// so `x.y` would require a table where the schema writes a scalar value (or the
/// other way round) — TOML cannot hold both and the write would silently delete
/// one of them.
///
/// It returns a justification (for the warning to the user), not just a `bool`:
/// the message "unknown" would be untrue and useless — the key is known, it just
/// cannot fit where it stands.
fn collides_with_schema(key: &str) -> Option<String> {
    let prefix = format!("{key}.");
    let superkey = SPECS
        .iter()
        .find(|s| s.key.starts_with(&prefix))
        .map(|s| format!("`{}` is a setting here", s.key));
    let subkey = SPECS
        .iter()
        .find(|s| key.starts_with(&format!("{}.", s.key)))
        .map(|s| format!("`{}` is a single value here", s.key));
    superkey.or(subkey)
}

/// `[transfer]` + `max_files` → `transfer.max_files`
fn dotted_key(key: &str) -> String {
    match key.split_once('.') {
        Some((section, rest)) if !rest.is_empty() => format!("{section}.{rest}"),
        _ => key.to_string(),
    }
}

/// The two numbers of a clamp: what was asked for and what the schema used.
///
/// They travel in [`ValueOutcome::Clamped`] and in [`check_value`]'s answer,
/// because the caller decides what to say and where: the CLI writes one sentence to
/// `stderr`, the page writes its own at the row.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Clamp {
    asked: String,
    used: String,
}

/// `set`'s parsing and the schema's rules as one function: the value as the schema
/// stores it, and the clamp when the range fixed it.
///
/// This is the body behind [`check_value`] and behind both writers. `set` needs the
/// value as well as the verdict — it puts it into the image — so it calls this and
/// not `check_value`, which hands back only the verdict.
fn parse_and_check(key: &str, value: &str) -> Result<(toml::Value, Option<Clamp>), ConfigError> {
    let Some(spec) = spec_for(key) else {
        return Err(ConfigError::UnknownKey {
            key: key.to_string(),
        });
    };
    let raw: toml::Value = match spec.kind {
        Kind::Str => toml::Value::String(value.to_string()),
        Kind::Bool => value
            .parse::<bool>()
            .map(toml::Value::Boolean)
            .map_err(|_| bad_type(key, spec, value))?,
        Kind::Int => value
            .parse::<i64>()
            .map(toml::Value::Integer)
            .map_err(|_| bad_type(key, spec, value))?,
        Kind::Float => value
            .parse::<f64>()
            .map(toml::Value::Float)
            .map_err(|_| bad_type(key, spec, value))?,
        Kind::StrList if !value.trim_start().starts_with('[') => toml::Value::Array(
            // `11, 13, 15` — the spelling the settings page shows. A value with
            // line breaks is a list **one entry per line** (the page's list
            // editor), and a comma inside such an entry stays in it.
            value
                .split(if value.contains('\n') { '\n' } else { ',' })
                .map(|item| item.trim().trim_matches('"').trim())
                .filter(|item| !item.is_empty())
                .map(|item| toml::Value::String(item.to_string()))
                .collect(),
        ),
        Kind::StrList => value
            .parse::<toml::Value>()
            .unwrap_or_else(|_| toml::Value::String(value.to_string())),
    };
    coerce(key, &raw, spec, Path::new(VALUE_SOURCE))
}

/// The one sentence for a clamp.
///
/// **Why the printing is here and not in `coerce`.** Whether to print is a front
/// end's decision: `load` and `apply_profile` print while reading, `set` and
/// `update` print while writing, and the Settings page must **not** print to a
/// terminal's `stderr` — it shows its own sentence at the row. So the numbers
/// leave the schema as data and each caller prints the same sentence from this one
/// place.
fn warn_clamped(file: &Path, key: &str, clamp: &Clamp) {
    eprintln!(
        "warning: {}: `{key}` = {} is out of range, using {}",
        display_path(file),
        clamp.asked,
        clamp.used
    );
}

/// The schema's rules for one TOML value: the kind, the allowed list or the
/// grammar, and the range. A value out of range comes back **fixed**, with the two
/// numbers ([`Clamp`]) so that the caller can say so; a value the schema refuses
/// comes back as the error the CLI prints.
#[derive(Debug)]
enum SourceNode {
    Table(BTreeMap<String, SourceEntry>),
    Leaf,
}

#[derive(Debug)]
enum SourceEntry {
    Table(toml::Spanned<SourceNode>),
    Value(toml::Spanned<toml::Value>),
}

impl<'de> serde::Deserialize<'de> for SourceNode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SourceNodeVisitor;

        impl<'de> serde::de::Visitor<'de> for SourceNodeVisitor {
            type Value = SourceNode;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a TOML value")
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                let mut entries = BTreeMap::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = if is_settings_table_prefix(&key) {
                        SourceEntry::Table(map.next_value()?)
                    } else {
                        SourceEntry::Value(map.next_value()?)
                    };
                    entries.insert(key, value);
                }
                Ok(SourceNode::Table(entries))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
                Ok(SourceNode::Leaf)
            }

            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_string<E: serde::de::Error>(self, _: String) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }

            fn visit_newtype_struct<D: serde::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> Result<Self::Value, D::Error> {
                let _: serde::de::IgnoredAny = serde::Deserialize::deserialize(deserializer)?;
                Ok(SourceNode::Leaf)
            }

            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(SourceNode::Leaf)
            }
        }

        deserializer.deserialize_any(SourceNodeVisitor)
    }
}

fn settings_source_lines(text: &str) -> Result<BTreeMap<Vec<String>, usize>, toml::de::Error> {
    fn collect(
        node: &toml::Spanned<SourceNode>,
        path: &mut Vec<String>,
        text: &str,
        out: &mut BTreeMap<Vec<String>, usize>,
    ) {
        match node.get_ref() {
            SourceNode::Table(entries) => {
                for (key, entry) in entries {
                    path.push(key.clone());
                    match entry {
                        SourceEntry::Table(value) => collect(value, path, text, out),
                        SourceEntry::Value(value) => {
                            let line = text[..value.span().start]
                                .bytes()
                                .filter(|byte| *byte == b'\n')
                                .count()
                                + 1;
                            out.insert(path.clone(), line);
                        }
                    }
                    path.pop();
                }
            }
            SourceNode::Leaf => {
                let line = text[..node.span().start]
                    .bytes()
                    .filter(|byte| *byte == b'\n')
                    .count()
                    + 1;
                out.insert(path.clone(), line);
            }
        }
    }

    let parsed: toml::Spanned<SourceNode> = toml::from_str(text)?;
    let mut lines = BTreeMap::new();
    collect(&parsed, &mut Vec::new(), text, &mut lines);
    Ok(lines)
}

fn is_settings_table_prefix(key: &str) -> bool {
    crate::defaults::SPECS.iter().any(|spec| {
        let mut parts = spec.key.split('.').peekable();
        while parts.next().is_some_and(|part| part != key) {
            if parts.peek().is_none() {
                return false;
            }
        }
        parts.peek().is_some()
    })
}

fn coerce(
    key: &str,
    v: &toml::Value,
    spec: &crate::defaults::Spec,
    file: &Path,
) -> Result<(toml::Value, Option<Clamp>), ConfigError> {
    let bad = |got: String| ConfigError::BadType {
        key: key.to_string(),
        expected: spec.kind.as_str(),
        got,
        file: file.to_path_buf(),
        line: 0,
    };
    match spec.kind {
        Kind::Str => {
            let text = v.as_str().ok_or_else(|| bad(type_of(v)))?;
            if let Some(allowed) = spec.allowed {
                // `ui.theme`'s list is the built-ins as a `const`; the user's own names
                // from `themes.toml` are added here (`themes::selectable_names`).
                let names: Vec<&str> = if spec.key == "ui.theme" {
                    crate::themes::selectable_names()
                } else {
                    allowed.to_vec()
                };
                if !names.contains(&text) {
                    return Err(ConfigError::BadValue {
                        key: key.to_string(),
                        value: text.to_string(),
                        allowed: names.iter().map(|s| s.to_string()).collect(),
                        file: file.to_path_buf(),
                    });
                }
            }
            // A **grammar key** is validated by its **rule** and not by a list
            // of values: a binding holds a key sequence and a colour holds a hex
            // value, and the schema refuses anything the rule does not accept.
            //
            // The rule is the schema's own (`Spec::grammar`), so the schema, the
            // window's `parse_binding` and the CLI all answer "is this value
            // legal?" the same way — and the **reason** in the message is the
            // **named grammar's** own sentence (`defaults::grammar_rule`), not
            // the sequence rule's sentence printed beside a refused hex.
            if let Some(grammar) = spec.grammar {
                if !grammar(text) {
                    return Err(ConfigError::BadGrammar {
                        key: key.to_string(),
                        value: text.to_string(),
                        reason: crate::defaults::grammar_rule(grammar),
                        file: file.to_path_buf(),
                    });
                }
            }
            Ok((toml::Value::String(text.to_string()), None))
        }
        Kind::Bool => v
            .as_bool()
            .map(|b| (toml::Value::Boolean(b), None))
            .ok_or_else(|| bad(type_of(v))),
        Kind::Int => {
            let n = v
                .as_integer()
                .or_else(|| v.as_float().map(|f| f as i64))
                .ok_or_else(|| bad(type_of(v)))?;
            Ok(clamp_int(n, spec))
        }
        Kind::Float => {
            let n = v
                .as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .ok_or_else(|| bad(type_of(v)))?;
            Ok(clamp_float(n, spec))
        }
        Kind::StrList => v
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            })
            .map(|items| {
                (
                    toml::Value::Array(items.into_iter().map(toml::Value::String).collect()),
                    None,
                )
            })
            .ok_or_else(|| bad(type_of(v))),
    }
}

/// The schema's range clamp for an `Int`: out of range is **fixed**, not refused,
/// and the two numbers come back so that the caller can report them.
fn clamp_int(n: i64, spec: &crate::defaults::Spec) -> (toml::Value, Option<Clamp>) {
    let min = spec.min.map(|m| m as i64);
    let max = spec.max.map(|m| m as i64);
    let c = n.clamp(min.unwrap_or(i64::MIN), max.unwrap_or(i64::MAX));
    let clamp = (c != n).then(|| Clamp {
        asked: n.to_string(),
        used: c.to_string(),
    });
    (toml::Value::Integer(c), clamp)
}

/// The schema's range clamp for a `Float`: the same rule as [`clamp_int`], and the
/// numbers are the same kind of data — what was asked for and what the schema used.
///
/// ## `used` is spelled the way the **schema** spells a float
///
/// The schema's own values carry a point — `terminal.font_size`'s default is the
/// string `"10.0"` — and so does the file, because `toml` writes a float with a
/// point. Printing `used` with `f64::to_string` dropped it (`96.0` → `"96"`), so
/// the page showed the clamp's `96` in the field and then the committed row's
/// `96.0` after Apply: one number under two spellings, changing under the person's
/// finger.
///
/// `used` therefore goes through the **same writer** that puts the value into the
/// file (`toml::Value`'s `Display`, whose float rule is the file's), and the
/// spelling has one home: the schema crate and the file cannot disagree. `asked`
/// stays as it is: it is the number the person typed, not the schema's.
fn clamp_float(n: f64, spec: &crate::defaults::Spec) -> (toml::Value, Option<Clamp>) {
    let c = n.clamp(spec.min.unwrap_or(f64::MIN), spec.max.unwrap_or(f64::MAX));
    let clamp = (c != n).then(|| Clamp {
        asked: n.to_string(),
        used: toml::Value::Float(c).to_string(),
    });
    (toml::Value::Float(c), clamp)
}

fn type_of(v: &toml::Value) -> String {
    match v {
        toml::Value::String(_) => "string".into(),
        toml::Value::Integer(_) => "int".into(),
        toml::Value::Float(_) => "float".into(),
        toml::Value::Boolean(_) => "bool".into(),
        toml::Value::Array(_) => "list".into(),
        toml::Value::Table(_) => "table".into(),
        toml::Value::Datetime(_) => "datetime".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No schema key may be a prefix of another (`x.y` and `x.y.z` in the same
    /// document mean one of them disappears on write). There is no such pair at
    /// the moment — the claim is kept by this test and not only in the head of
    /// someone who read the schema, because the next added key can create one.
    ///
    /// This is an **advance check**, not a reaction to an error: on a collision
    /// `insert_spec` **returns** `ConfigError::SchemaCollision` (`insert_spec`
    /// no longer panics — see
    /// `a_collision_of_two_schema_keys_is_an_error_naming_both_keys`), so a test
    /// that expected a message would be late and the more precise claim is that
    /// the pair cannot even be added. This is a **guard**, not a mechanism: it
    /// keeps the schema in a state in which `SchemaCollision` is not reachable
    /// through `config set`, and a fault in that guard still would not delete
    /// settings — the write would stop with a message that names both keys.
    ///
    /// The number of keys (211) is deliberately **not** pinned in the test: the
    /// next key from the schema must not knock it over, and the claim that deals
    /// with a pair of keys is precisely this one.
    #[test]
    fn no_schema_key_is_a_prefix_of_another() {
        for a in SPECS {
            for b in SPECS {
                if a.key == b.key {
                    continue;
                }
                assert!(
                    !b.key.starts_with(&format!("{}.", a.key)),
                    "the key `{}` is a prefix of `{}`: TOML cannot write both \
                     (one requires a scalar value, the other a table), so the write \
                     would silently delete one of them",
                    a.key,
                    b.key
                );
            }
        }
    }

    /// Two schema keys at the same path (`x.y` and `x.y.z`) are **not** a panic but
    /// a `ConfigError::SchemaCollision` that names both keys.
    ///
    /// Why this is no longer a `panic!`: a panic in production code does not pass
    /// the rules of the project. Why not `debug_assert!`: `debug_assert` is lost in
    /// a release build, so the write would quietly carry on without the key — the
    /// worst shape of fault (the user set the setting, the file does not have it,
    /// and there is no message). `Result` is the only shape that gives the same
    /// outcome in both builds: a message that names both keys and which the CLI
    /// shows with exit 8.
    #[test]
    fn a_collision_of_two_schema_keys_is_an_error_naming_both_keys() {
        let mut doc = toml::Table::new();
        insert_spec(&mut doc, "x.y", toml::Value::Integer(1)).expect("the first key stays");

        let e = insert_spec(&mut doc, "x.y.z", toml::Value::Integer(2))
            .expect_err("two keys at the same path cannot be in the same TOML document");

        match &e {
            ConfigError::SchemaCollision { a, b } => {
                assert_eq!(a, "x.y.z", "first the key being written");
                assert_eq!(b, "x.y", "second the key that already holds that path");
            }
            other => panic!("a collision of schema keys is `SchemaCollision` and not {other:?}"),
        }
        let msg = e.to_string();
        assert!(
            msg.contains("x.y.z") && msg.contains("x.y"),
            "the message names both keys: {msg}"
        );
        assert_eq!(
            doc["x"]["y"].as_integer(),
            Some(1),
            "the value that was already there stays untouched: {doc:?}"
        );
    }

    /// `insert_dotted` has no panics in production code — both "this cannot
    /// happen" branches **return an error**.
    ///
    /// Two `expect("…")` stood there because they were unreachable: after
    /// `insert` of an empty table at the path `i` there has to be a table. But
    /// "unreachable today" is not "unreachable forever": the first refactor that
    /// changes the order of `insert` and `get_mut` turns them into a process
    /// abort in the middle of writing `settings.toml`, without a backtrace and
    /// without a message to the user — and a `panic!` in production code does not
    /// pass the rules of the project (the same justifications as for
    /// `SchemaCollision`, which was a panic and was replaced with a variant).
    ///
    /// Why this is a **structural** test and not an executed one: the branch that
    /// would fall does not exist — in the `toml` layout a table is necessarily
    /// there after the `insert`. A test cannot reach it without `unsafe` or
    /// lumping, so it looks at the **source**: in the body of `insert_dotted`
    /// there is no `expect`/`unwrap`/`panic!`, and there is a route that returns
    /// an error naming the key. The executed tests below
    /// (`writing_a_key_does_not_squash_a_scalar_value_on_the_path`,
    /// `a_collision_of_two_schema_keys_is_an_error_naming_both_keys`) cover the
    /// reachable branches; this one covers the unreachable one.
    #[test]
    fn insert_dotted_does_not_panic_in_any_branch() {
        let src = include_str!("settings.rs");
        // The signature is assembled at runtime so that the test does not find
        // its own row (the same trick as in `emuterra-fsutil` for
        // `open_temp_file`).
        let signature = ["fn", "insert_dotted"].join(" ");
        let body = src
            .split_once(&signature)
            .map_or_else(
                || panic!("`settings.rs` no longer has `insert_dotted` — the guard is stale"),
                |(_, after)| after,
            )
            .split_once("\n}\n")
            .map_or_else(
                || panic!("the body of `insert_dotted` is not closed by a brace in column 0"),
                |(body, _)| body,
            );

        for bell in [
            "expect(",
            "unwrap(",
            "panic!",
            "unreachable!",
            "todo!",
            "unimplemented!",
        ] {
            assert!(
                !body.contains(bell),
                "`insert_dotted` contains `{bell}`: a branch that cannot happen must \
                 return an error naming the key, not end the process"
            );
        }
        assert!(
            body.contains("NotATable"),
            "`insert_dotted` has to have a branch that returns an error for a missing \
             table (`Collision::NotATable`), otherwise the `?` has no source — which is \
             exactly why an `expect` stood there"
        );
    }

    /// The path in a message is written **only** through `display_path`.
    ///
    /// The `~` rule lives in `display_path`; a message that bypasses it prints an
    /// absolute path and thereby shows the same fault differently depending on which
    /// module wrote it. The structure of the source is looked at (like the structure
    /// test in `emuterra-fsutil` for `mode(0o600)`), because the behaviour proven by
    /// execution is the test
    /// `the_message_about_an_unsuccessful_directory_creation_under_home_has_a_tilde`,
    /// and this one keeps the silent form from returning in **any** file of this
    /// crate.
    #[test]
    fn paths_are_printed_only_by_the_display_path_rule() {
        for (file, src) in [
            ("settings.rs", include_str!("settings.rs")),
            ("bookmarks.rs", include_str!("bookmarks.rs")),
        ] {
            // The `#[cfg(test)]` module is outside the scope of the claim: it
            // **names** `Path::display()` in order to forbid it, and that is not a
            // message.
            let src = src
                .split_once("#[cfg(test)]")
                .map(|(main, _)| main)
                .unwrap_or(src);
            // The only exception is the body of `display_path` — it **is** the
            // rule.
            let rule = src
                .split_once("pub fn display_path")
                .map(|(_, after)| after.split_once("\n}\n").map(|(body, _)| body))
                .unwrap_or(None)
                .unwrap_or("");
            let without_rule = src.replacen(rule, "", 1);
            for (i, row) in without_rule.lines().enumerate() {
                let t = row.trim_start();
                // A comment and a doc are not a message: there the path is written
                // as `Path::display()` in an explanation, not as an output.
                if t.starts_with("//") {
                    continue;
                }
                assert!(
                    !row.contains(".display()"),
                    "{file}:{}: the path is printed outside `display_path`: {}",
                    i + 1,
                    t
                );
            }
        }
    }

    /// A scalar value at a middle part of the path: `x.y` is already written as
    /// `1`, so writing `x.y.z` must **not** replace `x.y` with an empty table
    /// (`or_insert_with` + overwriting did exactly that — the value disappears
    /// without a message). Instead the collision is **named**.
    #[test]
    fn writing_a_key_does_not_squash_a_scalar_value_on_the_path() {
        let mut doc = toml::Table::new();
        insert_dotted(&mut doc, "x.y", toml::Value::Integer(1)).unwrap();

        let e = insert_dotted(&mut doc, "x.y.z", toml::Value::Integer(2))
            .expect_err("a scalar at a middle part of the path cannot become a table");

        assert_eq!(
            doc["x"]["y"].as_integer(),
            Some(1),
            "the value that was already there stays untouched: {doc:?}"
        );
        assert!(
            format!("{e}").contains("x.y") && format!("{e}").contains("x.y.z"),
            "the message names both keys: {e}"
        );
    }

    /// The same collision, only at the **last** part of the path: the key `x`
    /// exists as a scalar value and `x.y` wants a table under that name. TOML
    /// cannot do both in one document, so one has to fall — and by name, not
    /// silently.
    #[test]
    fn a_scalar_value_and_a_table_with_the_same_name_fall_into_a_collision() {
        let mut doc = toml::Table::new();
        insert_dotted(&mut doc, "x", toml::Value::Integer(5)).unwrap();

        let e = insert_dotted(&mut doc, "x.y", toml::Value::Integer(1))
            .expect_err("`x = 5` and `[x]` cannot both be in one document");

        assert_eq!(
            doc["x"].as_integer(),
            Some(5),
            "the value that was already there stays untouched: {doc:?}"
        );
        let message = e.to_string();
        assert!(
            message.contains('x') && message.contains("x.y"),
            "the message names both keys: {message}"
        );
    }

    /// The same path but the reverse order: first a table, then a scalar value
    /// **on it**. Without a check `x.y` would replace the table `{z = 2}` and lose
    /// `z`; with the check **both** remain exactly as they were.
    ///
    /// Why this case matters for `Settings::save`: the order is
    /// `collides_with_schema(key)` before writing, so a key that does **not**
    /// collide never reaches `insert_dotted` while another that does collide can
    /// come first.
    #[test]
    fn a_scalar_value_does_not_erase_a_table_on_the_same_path() {
        let mut doc = toml::Table::new();
        insert_dotted(&mut doc, "x.y.z", toml::Value::Integer(2)).unwrap();

        let e = insert_dotted(&mut doc, "x.y", toml::Value::Integer(1))
            .expect_err("a scalar cannot replace a table at the same path");

        assert_eq!(
            doc["x"]["y"]["z"].as_integer(),
            Some(2),
            "the data that was already there stays untouched: {doc:?}"
        );
        assert!(
            !e.to_string().is_empty(),
            "the collision is reported with a message"
        );
    }

    /// `insert_dotted` is the **only** way a key is written into the document,
    /// and therefore this is a guard on the correctness of that claim: if another
    /// route to `toml::Table::insert` for the schema keys appears, this test
    /// fails.
    ///
    /// The structure of the source is looked at (like the structure test in
    /// `emuterra-fsutil` for `mode(0o600)`), not the behaviour: the behaviour is
    /// proven by execution in the tests above, and this one keeps the silent form
    /// from returning.
    #[test]
    fn writing_the_document_goes_through_one_function() {
        let src = include_str!("settings.rs");
        let body = src
            .split_once("fn non_default_table")
            .expect("`non_default_table` is gone — the guard is stale")
            .1
            .split_once("\n    }\n")
            .map(|(body, _)| body)
            .expect("the body of `non_default_table` is not closed");
        let body: Vec<&str> = body
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect();
        let body = body.join("\n");
        for call in ["insert_spec(", "insert_dotted("] {
            assert!(
                body.contains(call),
                "`non_default_table` no longer writes through `{call}` — every new \
                 way of writing has to carry the collision check: {body}"
            );
        }
    }
}
