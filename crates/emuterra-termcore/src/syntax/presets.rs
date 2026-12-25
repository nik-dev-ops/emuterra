//! The five built-in presets, and the `.msyn` reader that loads them.
//!
//!
//! ## The lists are **measured**, not transcribed
//!
//! The test that holds the files to those tables is `tests/preset_probe.rs`.
//!
//! They live inside its binary, they are its own work, and they are not copied here. What
//! is written here is **our own** definition of the same categories — the same words, in
//! the same slots, matched by our own engine ([`super::Highlighter`]) and our own
//! **matchers** ([`super::Matcher`]).
//!
//! ## The files
//!
//! Two reasons for a file rather than Rust code:
//!
//! * **The word lists are the *content*, and content belongs in data.** A
//!   preset is a table of a few hundred words; a table of a few hundred words
//!   in Rust code is a table nobody can diff.
//!
//! `EmuterraMatchers=` is **ours**. It lists the built-in matchers a definition wants —
//! the nineteen of [`Matcher::ALL`]: `Ipv4`, `Mac`, `Url`, `ShellVar`, `Option`,
//! `CommentLine`, `CiscoInterface`, `ValueWord`, `BracketedNumber`, `BlueSymbols`,
//! `LinkState`, `CiscoPortName`, `TableStatus`, `ShellKeyword`, `ShellExpansion`,
//! `LogMarkers`, `BangComment`, `ConfigDescription` and `ModuleUse`.
//!
//! A matcher may carry its own slot: `EmuterraMatchers=Url:Underline`. Without
//! one, the slot is the matcher's documented default ([`Matcher::default_slot`]).
//!
//! ## The writer
//!
//! [`write_msyn`] writes a definition back out in the **same** format, and the two halves
//! are checked against each other: `parse_msyn(write_msyn(def))` is `def`.
//!
//! ## What the reader is **not**
//!
//! It does not know about the eight **user** definitions' **files** — those are
//! [`super::custom`]'s, because a path is not a format.

use super::{Matcher, Slot, SyntaxDef, SyntaxError};

/// The name that means **no highlighting at all**, and the sentence it is
/// shown under.
///
/// A **name** and not an empty string, because the name is what the setting
/// holds, what the submenu shows and what `emt show` prints — and an
/// empty string in a settings file is a value nothing can validate.
pub const NONE_NAME: &str = "none";

/// The label of the "no highlighting" row.
pub const NONE_LABEL: &str = "None";

/// The five built-in presets, in the order the usual combo shows them, with the
/// **label** each one is shown under.
///
/// The **order** is the one a person picks from, not an alphabetical one:
/// *Standard keywords*, *Unix shell script*, *Cisco*, *Perl*, *SQL*.
///
/// The **name** is the setting value (`terminal.syntax` holds `standard`) and
/// the **label** is the sentence a person reads ("Standard keywords"). They
/// are different things — a name is a key and a label is prose — so they are
/// two columns of **one** table.
///
/// ## Why one table
///
/// Because the window's right-click submenu and `emt syntax ls` show the
/// **same** definitions, and two places that spelled the label out separately
/// were two places that could show one definition under two names. The
/// submenu said "Standard keywords" and the listing said "standard", and a
/// person who read both would not know they were the same thing.
pub const PRESETS: [(&str, &str); 5] = [
    ("standard", "Standard keywords"),
    ("unix-shell", "Unix shell script"),
    ("cisco", "Cisco (network configuration)"),
    ("perl", "Perl syntax"),
    ("sql", "SQL syntax"),
];

/// The five built-in presets' **names**, in the order they are picked from.
///
/// Read out of [`PRESETS`] with a `const fn`, so a preset cannot be added to
/// the table and missed in this list — the same arrangement
/// `themes.rs` uses for its theme names.
pub const PRESET_NAMES: [&str; 5] = preset_names();

/// [`PRESET_NAMES`], read out of [`PRESETS`].
const fn preset_names() -> [&'static str; 5] {
    let mut names = [""; 5];
    let mut i = 0;
    while i < PRESETS.len() {
        names[i] = PRESETS[i].0;
        i += 1;
    }
    names
}

/// The **label** of a built-in preset — the sentence a person reads — or
/// `None` when there is no such preset.
///
/// The label of a **user** definition is its own `Name=`; see
/// [`super::custom::label`].
pub fn label(name: &str) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, label)| *label)
}

/// The `standard` preset — the usual *Standard keywords* template.
const STANDARD: &str = include_str!("../../../../assets/syntax/standard.msyn");
/// The `unix-shell` preset — *Unix shell script*: `standard` plus the shell's
/// own words.
const UNIX_SHELL: &str = include_str!("../../../../assets/syntax/unix-shell.msyn");
/// The `cisco` preset — *Cisco (network configuration)*.
const CISCO: &str = include_str!("../../../../assets/syntax/cisco.msyn");
/// The `perl` preset — *Perl syntax*.
const PERL: &str = include_str!("../../../../assets/syntax/perl.msyn");
/// The `sql` preset — *SQL syntax*.
const SQL: &str = include_str!("../../../../assets/syntax/sql.msyn");

/// The built-in definition called `name`, or `None` when there is no such one.
///
/// The name is **exact** — `preset("STANDARD")` is `None` — because the name is a
/// **setting value** <!-- named-keys: absent --> and a setting value is compared
/// exactly, like every other one in this project.
///
/// ## A broken built-in file is a broken program
///
/// The five files are compiled into the binary, so a file that does not parse
/// is a fault that was found at **build** time and not at run time. The
/// alternative — returning `None` — would turn a typo in a shipped word list
/// into a preset that silently does nothing, and "the highlighting does
/// nothing" is the one symptom a person cannot diagnose.
pub fn preset(name: &str) -> Option<SyntaxDef> {
    let text = match name {
        "standard" => STANDARD,
        "unix-shell" => UNIX_SHELL,
        "cisco" => CISCO,
        "perl" => PERL,
        "sql" => SQL,
        _ => return None,
    };
    match parse_msyn(text) {
        Ok(def) => Some(def),
        Err(e) => panic!("the built-in preset `{name}` does not parse: {e}"),
    }
}

/// The order is the order the slots are written in a file, and it is the
/// order the file's own keys are read in — but the order of the *lists* is
/// not the order of precedence: that is the overlap rule in
/// [`super::Highlighter`].
const SLOT_KEYS: [(&str, Slot); 8] = [
    ("Underline", Slot::Underline),
    ("Red", Slot::Red),
    ("Green", Slot::Green),
    ("Yellow", Slot::Yellow),
    ("Blue", Slot::Blue),
    ("Magenta", Slot::Magenta),
    ("Cyan", Slot::Cyan),
    ("Blinking", Slot::Blinking),
];

/// Read a `.msyn` file into a definition.
///
/// The reader is **tolerant** where a file is allowed to be odd and **strict**
/// where a file that is odd would be read as something else:
///
/// * **CRLF** is accepted, and a final line without a newline is accepted —
///   a file written on Windows is a file, not a fault.
/// * **Blank lines** and lines starting with `#` are comments and are
///   skipped.
/// * [`parse_msyn_reporting`] is the one that **reports** it, because a silent drop is
///   how a definition "does nothing" and looks like a fault in the engine.
/// * A **switch** is a switch: `1/0`, `true/false`, `yes/no`, `on/off`, and
///   nothing else. `UseRegex=maybe` is refused rather than read as false,
///   because "false" would turn every entry in the file into a pattern and
///   break it in a way nothing reports.
/// * An **unknown matcher name** in `EmuterraMatchers=` is an **error**: that
///   key is ours, so a typo in it is a defect in the file and not a future
///   version.
pub fn parse_msyn(text: &str) -> Result<SyntaxDef, SyntaxError> {
    parse_msyn_reporting(text).map(|(def, _unknown)| def)
}

/// [`parse_msyn`], plus the **unknown keys** the file held.
pub fn parse_msyn_reporting(text: &str) -> Result<(SyntaxDef, Vec<String>), SyntaxError> {
    let mut def = SyntaxDef::new("");
    let mut name: Option<String> = None;
    let mut unknown: Vec<String> = Vec::new();

    for (index, raw) in text.lines().enumerate() {
        // CRLF: the `\r` is the **last** character of the line, and a file
        // written on Windows has one on every line.
        let line = raw.strip_suffix('\r').unwrap_or(raw).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(SyntaxError {
                slot: None,
                key: None,
                entry: line.to_string(),
                message: format!(
                    "line {} is not `Key=Value`; a `.msyn` file is one key per line",
                    index + 1
                ),
            });
        };
        let key = key.trim();
        let value = value.trim();
        match key.to_ascii_lowercase().as_str() {
            "name" => name = Some(value.to_string()),
            "useregex" => def.regex = parse_switch("UseRegex", value)?,
            "casesensitive" => def.case_sensitive = parse_switch("CaseSensitive", value)?,
            "emuterramatchers" => def.matchers = parse_matchers_list(value)?,
            _ => {
                if let Some((_, slot)) = SLOT_KEYS.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))
                {
                    for entry in value.split(',') {
                        let entry = entry.trim();
                        // An empty list is an empty slot, not nine empty
                        // entries: the compiler refuses an empty entry, and a
                        // file that ends a line with a comma is a file whose
                        // last slot is empty, not a file with a fault.
                        if entry.is_empty() {
                            continue;
                        }
                        def.add(*slot, entry);
                    }
                } else {
                    unknown.push(key.to_string());
                }
            }
        }
    }

    let Some(name) = name else {
        return Err(SyntaxError {
            slot: None,
            key: Some("Name".to_string()),
            entry: String::new(),
            message: "a definition has no `Name`; a name is what a combo shows and what an \
                      imported file is called"
                .to_string(),
        });
    };
    def.name = name;
    Ok((def, unknown))
}

/// A **switch**: `1/0`, `true/false`, `yes/no`, `on/off` — case-insensitively.
///
/// Anything else is refused. A switch read as `false` when it says something
/// else is the worst kind of fault: the file loads, the program runs, and the
/// behaviour is wrong in a way nothing reports.
fn parse_switch(key: &str, value: &str) -> Result<bool, SyntaxError> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(SyntaxError {
            slot: None,
            key: Some(key.to_string()),
            entry: other.to_string(),
            message: "a switch is 1/0, true/false, yes/no or on/off".to_string(),
        }),
    }
}

/// The `EmuterraMatchers=` key: a comma list of matcher names, each of which
/// may carry its own slot (`Url:Underline`).
///
/// The slot is **ours to give**: the key is ours, and a definition that wants
/// a URL in Cyan rather than Underline is a definition a person wrote.
///
/// ## Why it is **public**
///
/// Because the **editor** has to put the list back into a row and read it out
/// again: the editor's `Matchers` row is this list, and a second parser beside
/// this one would be a second answer to "what does `EmuterraMatchers=` mean" —
/// and the answer would be the one that loses the slot.
pub fn parse_matchers_list(value: &str) -> Result<Vec<(Slot, Matcher)>, SyntaxError> {
    let mut out = Vec::new();
    for item in value.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let (name, slot) = match item.split_once(':') {
            Some((name, slot)) => {
                let name = name.trim();
                let slot = slot.trim();
                let Some(slot) = Slot::parse(slot) else {
                    return Err(SyntaxError {
                        slot: None,
                        key: Some("EmuterraMatchers".to_string()),
                        entry: item.to_string(),
                        message: format!("`{slot}` is not a slot; the eight are {}", SLOT_NAMES),
                    });
                };
                (name, Some(slot))
            }
            None => (item, None),
        };
        let Some(matcher) = Matcher::parse(name) else {
            return Err(SyntaxError {
                slot: None,
                key: Some("EmuterraMatchers".to_string()),
                entry: name.to_string(),
                message: format!("not one of the eight built-in matchers: {}", MATCHER_NAMES),
            });
        };
        out.push((slot.unwrap_or_else(|| matcher.default_slot()), matcher));
    }
    Ok(out)
}

/// The matcher list, as the file writes it: `Name:Slot` for each matcher.
///
/// The **inverse** of [`parse_matchers_list`], and the same rule the writer
/// uses, so a list read from a file and written back is **the same list**.
///
/// The **slot** is written out even when it is the matcher's own default, so
/// the file says what it means rather than what the reader would have to
/// assume.
pub fn write_matchers_list(matchers: &[(Slot, Matcher)]) -> String {
    matchers
        .iter()
        .map(|(slot, matcher)| format!("{}:{}", matcher.name(), slot.name()))
        .collect::<Vec<_>>()
        .join(",")
}

/// The eight slot names, for an error message.
const SLOT_NAMES: &str = "Underline, Red, Green, Yellow, Blue, Magenta, Cyan, Blinking";

/// Write a definition as a `.msyn` file — the **exact** inverse of
/// [`parse_msyn`].
///
/// ## The keys
///
/// `Name`, `UseRegex`, the eight slots, `CaseSensitive`.
///
/// Two decisions, and both are about the file being read by the program it was
/// written for:
///
/// * **No comment lines.**
/// * Ours comes after all of them.
///
/// ## The slots are always written, even when they are empty
///
/// `Red=` is a line, and so is `Red` absent. The first says "this slot is
/// empty", the second says "this file does not say", and a file that reads
/// back the same has to say the first.
///
/// ## A comma is refused
///
/// The lists are **comma-separated**, so an entry may not contain one — and an
/// entry in **regex mode** may well want to (`\\d{1,3}`). The writer refuses
/// such an entry rather than writing a file that reads back as two entries:
/// the message names the slot and quotes the entry, because "the file did not
/// round-trip" sends a reader nowhere.
pub fn write_msyn(def: &SyntaxDef) -> Result<String, SyntaxError> {
    let mut out = String::new();
    out.push_str("Name=");
    out.push_str(&def.name);
    out.push('\n');
    out.push_str(&format!("UseRegex={}\n", if def.regex { 1 } else { 0 }));

    for (key, slot) in SLOT_KEYS {
        let entries = &def.slots[slot.index()];
        for entry in entries {
            if entry.contains(',') {
                return Err(SyntaxError {
                    slot: Some(slot),
                    key: Some(key.to_string()),
                    entry: entry.clone(),
                    message: "an entry may not contain a comma: the lists are comma-separated, \
                              so this one would be read back as two entries"
                        .to_string(),
                });
            }
        }
        out.push_str(key);
        out.push('=');
        out.push_str(&entries.join(","));
        out.push('\n');
    }

    out.push_str(&format!(
        "CaseSensitive={}\n",
        if def.case_sensitive { 1 } else { 0 }
    ));

    if !def.matchers.is_empty() {
        out.push_str("EmuterraMatchers=");
        out.push_str(&write_matchers_list(&def.matchers));
        out.push('\n');
    }

    Ok(out)
}

/// The eight **user** definitions' names live in [`super::custom`], beside the
/// files they are read from — a name is not a preset.
///
/// The eight matcher names, for an error message.
const MATCHER_NAMES: &str = "Ipv4, Mac, Url, ShellVar, Option, CommentLine, CiscoInterface, \
                            ValueWord, BracketedNumber, BlueSymbols, LinkState, CiscoPortName, \
                            TableStatus, ShellKeyword, ShellExpansion, LogMarkers, BangComment, \
                            ConfigDescription, ModuleUse";
