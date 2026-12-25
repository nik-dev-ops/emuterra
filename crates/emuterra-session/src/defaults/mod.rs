//! Settings schema — the **only** place in the code where default values live.
//! `Settings::dump_schema()` generates the documentation from this table, so a
//! key cannot be added without a description.
//!
//! Format: `(dotted.key, type, default value, range, description)`.
//! The range is `[min, max]` for numbers; for other types it is irrelevant and
//! is written as `-`.

/// The `bookmarks.toml` format version.
///
/// **This is not the settings schema** — `SETTINGS_SCHEMA_VERSION` below is.
/// The two are separate because the two files migrate on their own schedule,
/// and a reader that wants the number a `settings.toml` carries must ask for
/// that one: the version line of the program did, when the settings schema went
/// to 2 while this stayed at 1, and `emt --version` printed the bookmarks
/// number under a field called `schema`.
pub const SCHEMA_VERSION: u32 = 1;
/// The `settings.toml` format version. Settings may migrate independently of
/// other session files when a setting is retired.
pub const SETTINGS_SCHEMA_VERSION: u32 = 3;

/// The names `terminal.syntax` accepts: `none`, the five built-in presets and
/// the eight **user** definitions.
///
/// ## Why the list is written **here** and not read out of `emuterra-termcore`
///
/// The presets themselves live in `emuterra-termcore` (`syntax::presets`), and
/// `PRESET_NAMES` is the one list of them. It would be nicer to read that list
/// from here — but `emuterra-session` does **not** depend on `emuterra-termcore`
/// today, and adding that edge would put the terminal engine (`vte`, `regex`,
/// `unicode-width`) into the **CLI's** closure, which is budgeted and measured
/// (`docs/budgets.md`'s `cli_binary_size` row). The dependency direction is the
/// one that decides it: the schema is the lower layer and the terminal engine
/// sits above it, so a list of names is the one thing that has to be written
/// twice.
///
/// It is written twice **and checked**: `crates/emuterra-termcore/tests/preset_names.rs`
/// reads this file and asserts that the list here and `PRESET_NAMES` are the
/// same, so a sixth preset that is added in one place and missed in the other
/// fails a test rather than being a name the settings accept and nothing
/// implements.
///
/// ## The eight `custom-…` names
///
/// They are the **user** definitions: one `.msyn` file each, in a `syntax/`
/// directory beside `settings.toml` (`Paths::syntax_dir`). The schema accepts
/// the name whether or not the file is there — a schema cannot look at the
/// disk — and the window says what is missing rather than colouring nothing
/// in silence.
pub const SYNTAX_NAMES: [&str; 14] = [
    "none",
    "standard",
    "unix-shell",
    "cisco",
    "perl",
    "sql",
    "custom-1",
    "custom-2",
    "custom-3",
    "custom-4",
    "custom-5",
    "custom-6",
    "custom-7",
    "custom-8",
];

/// The definition `terminal.syntax` uses when the file says nothing.
pub const DEFAULT_SYNTAX: &str = "standard";

/// The values `terminal.url_open_modifier` accepts.
///
/// **`ctrl` and `none`**, and **not** a third "no modifier" value: the
/// modifier a URL needs is a *safety* choice, and a plain click is a
/// **selection** — so "open on a plain click" is not on the list. A person who
/// wants URLs never opened says `none`, and a person who wants them opened
/// with a modifier of their own gets `ctrl` today and a third value when
/// there is one.
pub const URL_OPEN_MODIFIERS: [&str; 2] = ["ctrl", "none"];

/// Type of a setting value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Str,
    /// List of strings (`["a", "b"]`)
    StrList,
}

impl Kind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bool => "bool",
            Self::Int => "int",
            Self::Float => "float",
            Self::Str => "string",
            Self::StrList => "list",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub key: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    /// Lower bound for `Int`/`Float`; `None` = no lower bound.
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// For string keys that are an **enum**: the allowed values. `None` means
    /// free text (a path, a font name, a message) — never a secret.
    pub allowed: Option<&'static [&'static str]>,
    /// For string keys that hold a **key sequence**: the grammar that decides
    /// whether a value is one.
    ///
    /// ## Why a grammar and not an `allowed` list
    ///
    /// The thirty-six binding keys used to be constrained enums whose lists
    /// held **one to twelve** values, so `emt config set
    /// terminal.quit_key ctrl+shift+q` was **refused** — and a *Keybindings
    /// dialog* that recorded a key would refuse every sequence a person
    /// actually presses. The value set is roughly six hundred sequences, so a
    /// list is not a table anybody can write.
    ///
    /// A grammar is a **rule** (`keybinds::is_sequence`), and it is the **one**
    /// grammar: the schema runs it, the window's `parse_binding` delegates to
    /// it, and the CLI asks it. `None` means the key's value is free text.
    pub grammar: Option<fn(&str) -> bool>,
    pub doc: &'static str,
}

/// The renderers `ui.renderer` accepts, and the **only** list of them.
///
/// Read by the schema's `allowed` and by the code that picks a renderer, so the
/// two cannot disagree — the same arrangement `ALL_THEME_NAMES` has for
/// `ui.theme`, and for the same reason: a name the schema accepts and the
/// program does not know is a setting that validates and does nothing.
pub const RENDERER_CHOICES: &[&str] = &["auto", "gpu", "cpu"];

/// The platform list `terminal.font_fallback` starts with: the families a character
/// the terminal face lacks is looked up in, after the bundled JetBrains Mono.
#[cfg(windows)]
pub const FONT_FALLBACK_DEFAULT: &str =
    "Segoe UI Symbol, Segoe UI Emoji, Cascadia Mono, Cascadia Code";
/// The platform list `terminal.font_fallback` starts with.
#[cfg(not(windows))]
pub const FONT_FALLBACK_DEFAULT: &str = "DejaVu Sans Mono, Noto Sans Symbols 2, Noto Sans Mono";

// The "when does a write apply" metadata lives in `crate::applies`, outside
// this directory: tests in other crates read these files as the schema's text,
// and a list of key names here would be read as a key's spec.
pub use crate::applies::{
    applies, applies_note, Applies, APPLIES_AFTER_RESTART, APPLIES_TO_NEW_SESSIONS,
};

const fn b(key: &'static str, default: &'static str, doc: &'static str) -> Spec {
    Spec {
        key,
        kind: Kind::Bool,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: None,
        doc,
    }
}

const fn i(
    key: &'static str,
    default: &'static str,
    min: Option<f64>,
    max: Option<f64>,
    doc: &'static str,
) -> Spec {
    Spec {
        key,
        kind: Kind::Int,
        default,
        min,
        max,
        allowed: None,
        grammar: None,
        doc,
    }
}

const fn f(
    key: &'static str,
    default: &'static str,
    min: Option<f64>,
    max: Option<f64>,
    doc: &'static str,
) -> Spec {
    Spec {
        key,
        kind: Kind::Float,
        default,
        min,
        max,
        allowed: None,
        grammar: None,
        doc,
    }
}

const fn s(key: &'static str, default: &'static str, doc: &'static str) -> Spec {
    Spec {
        key,
        kind: Kind::Str,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: None,
        doc,
    }
}

/// **Colour key**: a string that holds a hex colour, validated by the
/// **grammar**.
///
/// ## Why the grammar is named here and not written out
///
/// For the same reason [`k`] is: the rule is `colour::is_colour` — one function,
/// beside the one parser it reuses — and this constructor only points at it.
///
/// The grammar accepts `""` because `""` **is** a value: for
/// `terminal.foreground`, `terminal.background` and `terminal.cursor_color` it
/// is the schema's own spelling of "the palette's colour", and for a chrome role
/// an unreadable override yields the theme's role anyway.
const fn s_colour(key: &'static str, default: &'static str, doc: &'static str) -> Spec {
    Spec {
        key,
        kind: Kind::Str,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: Some(crate::colour::is_colour),
        doc,
    }
}

/// The rule a **grammar** is, in words — the sentence that names it in a
/// refusal ([`crate::settings::ConfigError::BadGrammar`]) and in the schema
/// dump.
///
/// ## Why this exists
///
/// Both places used to print [`crate::keybinds::SEQUENCE_RULE`] for **any**
/// grammar, because the sequence rule was the only grammar the schema had.
/// The colour keys are the second one, and a binding's sentence beside a refused
/// hex is the second answer the plan refuses to ship (*name the **colour**
/// rule, not the sequence rule*). The comparison is by **function pointer**
/// because a rule *is* its function and its address is its identity — the same
/// arrangement by which the schema runs it. A new grammar adds an arm here, and
/// its keys' dump sentences move in the same commit.
pub fn grammar_rule(grammar: fn(&str) -> bool) -> &'static str {
    if std::ptr::fn_addr_eq(grammar, crate::colour::is_colour as fn(&str) -> bool) {
        crate::colour::COLOUR_RULE
    } else {
        // The sequence rule and the one sequence rule with an exclusion
        // (`invert_sequence`): both are spelled by `keybinds::SEQUENCE_RULE`.
        crate::keybinds::SEQUENCE_RULE
    }
}

/// Enum key: a string, but only one of the allowed values.
const fn e(
    key: &'static str,
    default: &'static str,
    allowed: &'static [&'static str],
    doc: &'static str,
) -> Spec {
    Spec {
        key,
        kind: Kind::Str,
        default,
        min: None,
        max: None,
        allowed: Some(allowed),
        grammar: None,
        doc,
    }
}

/// **Binding key**: a string that holds a key sequence, validated by the
/// **grammar** and not by a list of values.
///
/// ## Why the grammar is named here and not written out
///
/// The rule is `keybinds::is_sequence` — one function, in the module that
/// holds the table of the actions — and this constructor only points at it.
/// A second copy of the rule (a list of the sequences the author thought of)
/// could drift from the grammar.
const fn k(key: &'static str, default: &'static str, doc: &'static str) -> Spec {
    Spec {
        key,
        kind: Kind::Str,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: Some(crate::keybinds::is_sequence),
        doc,
    }
}

/// **Binding key** whose **rule** is the grammar's own plus one exclusion.
///
/// ## Why a rule of its own and not a list of values
///
/// Because the excluded value is **one sequence** and the key still holds a
/// sequence — a list would say "these and no others", and the key holds every
/// sequence the grammar holds. So the rule is the grammar (`is_sequence`) and
/// the one exclusion, and the exclusion is `keybinds::is_reserved_global` —
/// the same function the `global` row names, so the two cannot drift.
const fn k_with(
    key: &'static str,
    default: &'static str,
    grammar: fn(&str) -> bool,
    doc: &'static str,
) -> Spec {
    Spec {
        key,
        kind: Kind::Str,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: Some(grammar),
        doc,
    }
}

/// The **invert key's** rule: a sequence, and **not** a chord a `global`
/// action owns.
///
/// The palette is `global`, `global` overlaps `files`
/// (`keybinds::Context::overlaps`), and a chord two features may both be
/// given is a chord nobody can rebind. So the palette's chord is not the
/// invert key's to take.
fn invert_sequence(text: &str) -> bool {
    crate::keybinds::is_sequence(text) && !crate::keybinds::is_reserved_global(text)
}

const fn l(key: &'static str, default: &'static str, doc: &'static str) -> Spec {
    Spec {
        key,
        kind: Kind::StrList,
        default,
        min: None,
        max: None,
        allowed: None,
        grammar: None,
        doc,
    }
}

mod specs_a;
mod specs_b;
mod specs_c;
mod specs_d;

const PARTS: &[&[Spec]] = &[
    specs_a::PART_1,
    specs_b::PART_2,
    specs_c::PART_3,
    specs_d::PART_4,
];

/// How many specs the parts hold together.
const fn total_len() -> usize {
    let mut total = 0;
    let mut part = 0;
    while part < PARTS.len() {
        total += PARTS[part].len();
        part += 1;
    }
    total
}

/// The parts laid end to end, in table order.
const fn join_parts<const N: usize>() -> [Spec; N] {
    let mut out = [PARTS[0][0]; N];
    let mut at = 0;
    let mut part = 0;
    while part < PARTS.len() {
        let mut row = 0;
        while row < PARTS[part].len() {
            out[at] = PARTS[part][row];
            at += 1;
            row += 1;
        }
        part += 1;
    }
    out
}

static ALL_SPECS: [Spec; total_len()] = join_parts();

/// The whole settings surface. You add a key here and it automatically
/// becomes validated, visible in `emt config list` and documented.
pub const SPECS: &[Spec] = &ALL_SPECS;

/// Return the definition of a dotted key.
pub fn spec_for(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.key == key)
}

// =========================================================================== Reading a
// default out of the schema
// ===========================================================================
//
// ## Why these exist
//
// Every fallback written beside a settings read — `s.get_num("ui.tree_row_height")
// .unwrap_or(20.0)` — is a **second copy** of a value whose only home is the `SPECS`
// table above. It is right on the day it is written and wrong the day somebody changes
// the default, and nothing reports that, because the two places are not connected by
// anything. Measured: **nine** such copies had drifted, the largest being four window
// bands that were each two pixels short.
//
// ## Why they **panic**, and why that is the safe direction
//
// A key that is not in the schema is a **programming error**, not a runtime condition:
// every caller passes a literal, the table is compiled in, and a missing key means the
// table and the caller were changed out of step. The alternative — a silent fallback —
// would reintroduce exactly the copy this exists to remove, one level down, where no
// test can see it. So the message names the key, because "no such settings key" with no
// key in it is a sentence nobody can act on.
//
// ## Why `f64` and not `f32`
//
// The GUI computes in `f32`, and the value in the table is text. Parsing once into the
// caller's type would need four parsers; parsing into `f64` and narrowing is one
// conversion, and every default in the table is exactly representable at window sizes.

/// The schema's default for `key` as written in the table.
///
/// Panics with the key name when the key is not in the schema — see above.
pub fn default_str(key: &str) -> &'static str {
    spec_for(key)
        .unwrap_or_else(|| panic!("\"{key}\" is not a settings key: check defaults.rs"))
        .default
}

/// The schema's default for `key`, parsed as a number.
///
/// Panics when the key is unknown, or when its default is not a number — the second is
/// the same programming error seen from the other side.
pub fn default_f64(key: &str) -> f64 {
    let raw = default_str(key);
    raw.parse::<f64>().unwrap_or_else(|_| {
        panic!("\"{key}\" defaults to \"{raw}\", which is not a number: check defaults.rs")
    })
}

/// The schema's default for `key`, parsed as an integer. Panics as [`default_f64`] does.
pub fn default_i64(key: &str) -> i64 {
    let raw = default_str(key);
    raw.parse::<i64>().unwrap_or_else(|_| {
        panic!("\"{key}\" defaults to \"{raw}\", which is not an integer: check defaults.rs")
    })
}

/// The schema's default for `key` as a boolean. Panics as [`default_f64`] does.
pub fn default_bool(key: &str) -> bool {
    let raw = default_str(key);
    raw.parse::<bool>().unwrap_or_else(|_| {
        panic!("\"{key}\" defaults to \"{raw}\", which is not true or false: check defaults.rs")
    })
}

/// The schema's default for `key` as a **list of strings**.
///
/// A list key's default is written as a TOML array (`["a", "b"]`), because that
/// is the form the file holds and the form `Settings::load` parses — a default
/// written as `a,b` would be a *string* and the key would come back empty.
///
/// Panics when the key is unknown, or when its default is not a list — the
/// second is the same programming error seen from the other side.
pub fn default_list(key: &str) -> Vec<String> {
    let raw = default_str(key);
    let value: toml::Value = raw.parse().unwrap_or_else(|_| {
        panic!("\"{key}\" defaults to \"{raw}\", which is not a TOML value: check defaults.rs")
    });
    let items = value.as_array().unwrap_or_else(|| {
        panic!("\"{key}\" defaults to \"{raw}\", which is not a list: check defaults.rs")
    });
    items
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}
