//! The syntax highlighter.
//!
//! ## What this is
//!
//! *error* and *failed* in red, *ok* and *success* in green, a `192.0.2.82` in magenta, and it does
//! it **to a program's own output**, without touching what the program coloured itself. This module
//! is the engine for that.
//!
//! ## The three rules that make it safe to ship
//!
//! 1. **The grid is never modified**. [`highlight`] takes `&Snapshot` and returns `Vec<Vec<Span>>`;
//!    the renderer reads them as a *colour override* for the frame. Copy, search and the scrollback
//!    therefore see the real text and the real colours, because they never see this at all.
//!    `tests/syntax.rs::highlight_changes_nothing_in_the_snapshot` is the proof, including with
//!    `overrides_colors` on.
//! 2. **Only cells the program left in the default foreground are coloured.**
//!    `ls --color`, `git diff` and `grep --color` chose their colours
//!    deliberately. A span that *crosses* a coloured cell is **split** at the
//!    boundary, not dropped: dropping the whole span would mean one coloured
//!    word in the middle of a phrase cancels the phrase, which is not what
//!    "a program's own colours win" says.
//! 3. **Never across a wrapped line** (Decision 4). Each row is matched alone,
//!    so a word split by the wrap is matched in neither row. A highlighter that
//!    joined the rows would colour the tail of one row with a head from another.
//!
//! ## The word rule
//!
//! An entry matches as a **whole word**, where the word characters are
//! **letters, `_` and `-`** — and **digits are not**. That single decision
//! produces every case that matters:
//!
//! | text | matches `error`? | why |
//! |---|---|---|
//! | `error` | yes | the word |
//! | `errors`, `terrors` | no | the word is `errors` / `terrors` |
//! | `re-error`, `error_code` | no | `-` and `_` are word characters, so these are one word |
//! | `token` (entry `ok`) | no | the word is `token` |
//! | `error2`, `2error` | **yes** | a digit is not a word character, so the word really is `error` |
//!
//! The last row is the one a reader argues with, so it is stated twice: here and
//! in `tests/syntax.rs::the_word_rule_is_letters_underscore_and_dash_but_not_digits`,
//! which asserts it against every other row of the table.
//!
//! ## The overlap rule
//!
//! Candidates from every slot are collected, then resolved by, in order:
//!
//! 1. the **earlier start**,
//! 2. then the **longer** match,
//! 3. then the **lower slot index**.
//!
//! That is the whole rule: a leftmost-longest rule with a tie-break, which is
//! what a reader expects when two definitions both claim a word — the leftmost
//! claim wins, a longer claim beats a shorter one on the same spot, and a
//! definition listed earlier wins an exact tie.
//!
//! ## Why plain mode never touches a regular expression
//!
//! An earlier version compiled the multi-word entries into one pattern with
//! `(?<![\p{Alphabetic}_-])` and `(?![\p{Alphabetic}_-])` around each of them, and
//! it did not compile: **the `regex` crate supports no look-around at all**, so
//! the error was `look-around, including look-ahead and look-behind, is not
//! supported`. Consuming the neighbours instead would have cost a byte of every
//! match and every offset.
//!
//! So the multi-word entries are matched by the **same single pass** that
//! matches the single-word ones: the scan already knows where every maximal word
//! is, so `could not` is two consecutive words one **space** apart. One pass,
//! no look-around, and the two halves cannot disagree about where a word begins
//! because they are the same loop. `regex` is then used for exactly what it is
//! for: a definition whose entries *are* patterns.
//!
//! ## Columns, not bytes
//!
//! A [`Span`] is in **cell columns**, `end` exclusive — the grid's own
//! coordinate, not `str`'s. The mapping is the display width of the text before
//! the match: a wide CJK glyph is two columns, a combining mark is **zero** and
//! therefore belongs to its base's cell.
//!
//! The text is [`SnapshotLine::text`], and that is **the whole row, padded with
//! spaces to the grid's width** — not "the characters that were written". It
//! matters twice: a blank row is a row of spaces rather than an empty string
//! (so [`RowCache`] tests `trim().is_empty()` and not `is_empty()`), and the
//! padding is at the end, where it adds no column before any match.
//!
//! Computing columns from the string is what lets [`highlight`] run on that text
//! without threading the cell list through every layer, and the two agree
//! because the grid got its own widths from the same `unicode-width` tables.
//!
//! ## What is **not** here
//!
//! * **No `terminal.syntax` key** (named-keys: absent).
//! * **No writing.**

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;

use regex::Regex;
use unicode_width::UnicodeWidthStr;

use crate::snapshot::{Snapshot, SnapshotLine};

pub mod custom;
pub mod presets;

/// The order is not cosmetic: it is the tie-break in the overlap rule, so
/// changing it changes which definition wins a word both of them claim.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Slot {
    Underline,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    Blinking,
}

impl Slot {
    /// **The one list**: a preset that indexes the array by hand has a second
    /// list, and a second list is what puts "core dump" in the Cyan slot.
    pub const ALL: [Slot; 8] = [
        Slot::Underline,
        Slot::Red,
        Slot::Green,
        Slot::Yellow,
        Slot::Blue,
        Slot::Magenta,
        Slot::Cyan,
        Slot::Blinking,
    ];

    /// The index into [`SyntaxDef::slots`], and the tie-break of the overlap rule.
    pub const fn index(self) -> usize {
        match self {
            Slot::Underline => 0,
            Slot::Red => 1,
            Slot::Green => 2,
            Slot::Yellow => 3,
            Slot::Blue => 4,
            Slot::Magenta => 5,
            Slot::Cyan => 6,
            Slot::Blinking => 7,
        }
    }

    /// The inverse of [`Slot::index`].
    pub const fn from_index(i: usize) -> Option<Slot> {
        match i {
            0 => Some(Slot::Underline),
            1 => Some(Slot::Red),
            2 => Some(Slot::Green),
            3 => Some(Slot::Yellow),
            4 => Some(Slot::Blue),
            5 => Some(Slot::Magenta),
            6 => Some(Slot::Cyan),
            7 => Some(Slot::Blinking),
            _ => None,
        }
    }

    /// The name as it is written in a `.msyn` file and in the settings page.
    pub const fn name(self) -> &'static str {
        match self {
            Slot::Underline => "Underline",
            Slot::Red => "Red",
            Slot::Green => "Green",
            Slot::Yellow => "Yellow",
            Slot::Blue => "Blue",
            Slot::Magenta => "Magenta",
            Slot::Cyan => "Cyan",
            Slot::Blinking => "Blinking",
        }
    }

    /// Case-insensitively, because a hand-written `.msyn` file says `Red` and a
    /// person typing one says `red`.
    pub fn parse(text: &str) -> Option<Slot> {
        Slot::ALL
            .into_iter()
            .find(|s| s.name().eq_ignore_ascii_case(text))
    }
}

/// The `¨` marker the usual own templates use, and what it means.
///
/// ## The marker
///
/// A `¨` at the **start** of an entry pins it to the **start of the
/// row**; a `¨` at the **end** pins it to the **end of the row**. Both at
/// once means the row is exactly the entry.
///
/// The marker is **kept in the entry** by the reader and interpreted by the
/// engine, so a definition that carries one survives a round-trip through a
/// `.msyn` file byte for byte — and the writer writes the entry back as it
/// was.
///
/// ## Why the row and not the word
///
/// A row is padded with spaces to the grid's width, so "the end of the row"
/// is the end of the **text**, not the end of the padded string. A definition
/// that said "the last word" and meant "the last word of a hundred empty
/// columns" would never match anything.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anchor {
    /// The entry stands at the **start** of the row.
    Start,
    /// The entry stands at the **end** of the row.
    End,
    /// The row **is** the entry.
    Both,
}

impl Anchor {
    /// Does an entry at `[from, to)` satisfy this anchor?
    ///
    /// `row_end` is the end of the row's **text** — the position before the
    /// padding — and it is computed **once per row** by the caller, because
    /// `trim_end` on a hundred-thousand-character row is not free and the scan
    /// asks this question once per word.
    pub fn holds(self, from: usize, to: usize, row_end: usize) -> bool {
        match self {
            Anchor::Start => from == 0,
            Anchor::End => to == row_end,
            Anchor::Both => from == 0 && to == row_end,
        }
    }
}

/// The marker character itself — `U+00A8` DIAERESIS.
pub const ANCHOR_MARKER: char = '\u{00A8}';

/// Split an entry into its anchor and its body, or say that it has none.
///
/// The body is the entry with **every** leading and trailing marker removed,
/// so `¨foo¨` is the word `foo` anchored at both ends. An entry that is
/// nothing but markers has an **empty** body, and the caller refuses it: an
/// empty entry would match nowhere (plain mode) or everywhere (regex mode).
fn split_anchor(entry: &str) -> Option<(Anchor, &str)> {
    let starts = entry.starts_with(ANCHOR_MARKER);
    let ends = entry.len() > ANCHOR_MARKER.len_utf8() && entry.ends_with(ANCHOR_MARKER);
    if !starts && !ends {
        return None;
    }
    let body = entry
        .trim_start_matches(ANCHOR_MARKER)
        .trim_end_matches(ANCHOR_MARKER);
    let anchor = match (starts, ends) {
        (true, true) => Anchor::Both,
        (true, false) => Anchor::Start,
        (false, true) => Anchor::End,
        // `starts` is false here, so `ends` is true — the guard above rules out
        // the case where neither holds.
        (false, false) => Anchor::Start,
    };
    Some((anchor, body))
}

/// A definition: a name, eight lists of entries, two switches and a list of
/// **matchers**.
///
/// This is the **data**, not the compiled form.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SyntaxDef {
    pub name: String,
    /// One list per [`Slot`], indexed by [`Slot::index`].
    pub slots: [Vec<String>; 8],
    /// `true` = every entry is a regular expression; `false` = plain whole-word
    /// matching.
    pub regex: bool,
    /// `false` (the default) = matching ignores case. Only meaningful in plain
    /// mode; a regular expression carries its own `(?i)` if it wants one.
    pub case_sensitive: bool,
    /// The built-in matchers, applied **whatever [`Self::regex`] is** — they are
    /// the engine's own knowledge about what an address, a URL or a shell
    /// variable *is*, and a definition is data about which words are errors.
    ///
    /// The [`Slot`] is the one the definition's `.msyn` file or [`Matcher::ALL`]
    /// table gave the matcher, so `Url` is Underline in `standard` and Cyan in a
    /// definition a person wrote. [`Matcher::ValueWord`] is the exception and
    /// chooses its own.
    pub matchers: Vec<(Slot, Matcher)>,
}

impl SyntaxDef {
    /// An empty definition in plain, case-insensitive mode, with no matcher.
    pub fn new(name: &str) -> SyntaxDef {
        SyntaxDef {
            name: name.to_string(),
            slots: Default::default(),
            regex: false,
            case_sensitive: false,
            matchers: Vec::new(),
        }
    }

    /// Append one entry to one slot. The builder is a convenience; the array is
    /// public so a preset can write it out literally and read like a table.
    pub fn add(&mut self, slot: Slot, entry: &str) -> &mut Self {
        self.slots[slot.index()].push(entry.to_string());
        self
    }

    /// How many entries there are in total — empty entries are still counted,
    /// because [`Highlighter::new`] is where they are refused.
    pub fn entry_count(&self) -> usize {
        self.slots.iter().map(Vec::len).sum()
    }
}

/// Eight **matchers**: the engine's own knowledge about the shapes a whole-word
/// list cannot express.
///
/// ## Why they exist at all
///
/// A plain-mode definition is a list of words, matched as whole words where letters, `_`
/// and `-` are word characters. Regex mode could express all three, but then every entry
/// in the definition would have to be a pattern.
///
/// So a definition carries **both**: its word lists, and the matchers below,
/// which the engine applies whatever [`SyntaxDef::regex`] says. They are ours,
/// hand-written, and each one has its own doc and its own table of cases in
/// `tests/presets.rs`.
///
/// ## Every one of them is a **look-behind problem** the `regex` crate cannot
/// solve
///
/// `regex` supports **no look-around at all**, so "an option is `-x` after
/// whitespace" cannot be written as `(?<=\s)-x`. Each matcher therefore
/// **consumes** the character it needs on the left (`[ \t]` before `-x`, `^`
/// before a comment's `#`) or checks the two neighbours in code afterwards
/// ([`CompiledMatcher::claim`]). The pattern and the boundary check are one
/// answer between them, never two: the regex finds candidates and the check
/// says which candidates are real.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Matcher {
    /// Four dotted groups of one to three digits, the first `1..=254`, and
    /// not glued to a letter, digit, `_` or `-` on either side.
    ///
    /// `1.2.3.4.5` colours `1.2.3.4` and leaves `.5`. The **first** octet rule
    /// is also observed and is kept: `255.255.255.252`, `255.255.255.0`,
    /// `0.0.0.255` and `0.0.0.0` are not coloured, so a netmask or a wildcard
    /// mask is not taken for a host.
    ///
    /// A `.` directly in front of the candidate still refuses it (so the tail
    /// of `1.2.3.4.5.6.7.8` is not a second address); a `.` after it does not.
    /// The pattern finds candidates of the right *shape* — the regex crate has
    /// no numeric ranges — and [`CompiledMatcher::claim`] checks the first
    /// octet and the two neighbours.
    Ipv4,
    /// Six groups of two hexadecimal digits, `:`-separated or `-`separated.
    ///
    /// Both separators because a Linux `ip link` prints one and a Cisco
    /// `show interfaces` prints the other, and a `brd ff:ff:ff:ff:ff:ff` is a
    /// MAC address too. A longer run is rejected by the neighbour check, so
    /// `00:00:5E:00:53:01:02` matches nothing.
    Mac,
    /// `http://` and `https://`, up to the next whitespace.
    ///
    /// **The punctuation of the sentence is part of it.** `see http://x/y).` underlines
    /// `http://x/y).`.
    Url,
    /// `$NAME` and `${NAME}` — the two spellings a shell script uses — **and
    /// `$?`**, the exit status.
    ///
    /// **Not** `$1`: a positional parameter is a digit after the `$` and the
    /// word rule's digit exclusion applies here too, so `$1` in a shell
    /// transcript is left alone.
    ///
    /// `$?` is coloured like the other variables in every template that colours
    /// variables at all — yellow in *Standard keywords* and *Unix shell script*,
    /// **cyan** in *Perl syntax*.
    ShellVar,
    /// `-x` and `--long-name`, **after whitespace**.
    ///
    /// The whitespace is the whole point: `e-mail` in a log line and the `-` in
    /// `100-200` are not options.
    Option,
    /// A `#` at the start of a row after optional whitespace — the **whole**
    /// comment, from the `#` to the end of the text.
    ///
    /// Not to the end of the *grid*: a row is padded with spaces, and a span
    /// over the padding is a span a `.expected` file cannot state and a reader
    /// cannot check. And a shell prompt ends in `#` too — `operator@web-1:~$`
    /// — which is **not** a comment, because the `#` is not preceded only by
    /// whitespace. That is the whole answer, and it needs no extra rule.
    CommentLine,
    /// A Cisco interface: the abbreviations (`Fa0/1`, `Gi1/0/24`, `Te1/1`,
    /// `Eth0/0`, `Po1`, `Lo0`, `Se0/0/1`) and the spelled-out names
    /// (`FastEthernet0/0`, `GigabitEthernet0/0`, `Serial0/0/1`), plus the two
    /// kinds that carry no slot number at all (`Vlan10`, `Port-channel1`).
    CiscoInterface,
    /// The **value** words: `true`, `yes`, `ok` green, `false`, `no`, `ko` red.
    ///
    /// A word of the set (case-insensitively, whole word by the plain mode's
    /// word rule) is coloured when **either**
    ///
    /// 1. it is **preceded** — after optional blanks — by one of
    ///    `= > " ' : . , ; ( { [` **and followed** — after optional blanks — by
    ///    the end of the row, a blank, or one of `] = > " ' : . , ; ) }`; the
    ///    value of `status: no`, `Enabled=yes`, `x = false`, and the `No` of
    ///    `'nope': No such file`; **or**
    /// 2. it is followed by **at least four blanks, or by nothing but blanks to
    ///    the end of the row** — the last column of a table.
    ///
    /// Everything else is prose: `no such file`, `w ok w`, and an `ok` that
    /// starts a row and is followed by ` = true`.
    ///
    /// The earlier rule — a label character in front of the separator, and the
    /// row's last column — was written from assumptions; the probe refuted both
    /// halves.
    ValueWord,
    /// `[1]`, `[21104]`, `[203.0.113.5]` — a **bracketed number or dotted
    /// quad with nothing else inside**, brackets included, in **Blue**.
    ///
    /// A bracket with a space inside (`[    0.000000]`, `[ 1024.118340]`, `[214
    /// B/214.7 kB 93%]`) or with a word in it (`[Y/n]`) is not coloured, and
    /// neither is a number with a fractional part (`[12345.678]`) — that one was
    /// not observed and is left alone.
    BracketedNumber,
    /// The Blue slot's symbols, which a word list cannot hold because none of
    /// them is made of word characters: `/dev/null`, `||`, `&&`, and an ANSI
    /// escape **printed literally** (`\033[31m`, `\e[0m`, `\x1b[1m`).
    ///
    /// The `/dev/null` entry in a Blue word list never matched anything — a path is
    /// not a word — and `null` inside it would have been Magenta; this span starts
    /// earlier, so it wins.
    BlueSymbols,
    /// `up` and `down` after `is`, **on a row that also says
    /// `line protocol is`** — a Cisco `show interfaces` status line.
    ///
    /// The narrowest rule that gives both is a row that carries the `line
    /// protocol is` phrase. The `up`/`down` choice of slot is the matcher's
    /// own, as [`Matcher::ValueWord`]'s is.
    LinkState,
    /// A Cisco interface name **as the usual Standard keywords preset colours
    /// it**: `GigabitEthernet0/0`, `FastEthernet0/1`, `TenGigabitEthernet1/0/1`,
    /// `Vlan10`, with an optional leading `interface ` that is part of the span.
    /// `GigabitEthernet0/0`, `FastEthernet0/1`, `TenGigabitEthernet1/0/1`,
    /// `Vlan10`, with an optional leading `interface ` that is part of the span.
    ///
    /// `GigabitEthernet0/0` and `Vlan10` are magenta (and `interface
    /// GigabitEthernet0/0` is **one** magenta span, the word `interface`
    /// included), but `Loopback0` is not coloured and neither is `eth0` in `ip
    /// addr`. That is why this is not [`Matcher::CiscoInterface`], whose
    /// abbreviations (`eth0`, `lo0`, `Loopback0`) are right for the Cisco preset
    /// and wrong here. `FastEthernet` and `TenGigabitEthernet` were **not
    /// observed**; they are the same family as the measured name and are included
    /// on that reasoning.
    CiscoPortName,
    /// `up` and `active` green, `down` and `inactive` red — **only in a table
    /// column**: followed by at least four blanks, or by nothing but blanks to
    /// the end of the row.
    ///
    /// `link is up`, `Setting up base-files`, `state DOWN`, `Active: active
    /// (running)` are plain, while `up` / `active` followed by a column of
    /// spaces are green and `down` / `inactive` red, case-insensitively. A row
    /// ending in `state UP` is coloured (the window pads the row with blanks).
    TableStatus,
    /// The shell's control words in **magenta**, but only where a command can
    /// begin: at the start of a row, or after `;`, `|`, `&`, `$` or `>` (blanks
    /// allowed between).
    ///
    /// `if`, `then`, `else`, `elif`, `fi`, `case`, `esac`, `for`, `foreach`, `while`,
    /// `done`, `continue`, `return`, `shift`, `eval`, `exit`, `read`, `endif` are
    /// magenta after a `| ` and plain after a word or after `x: `. `;`, `&`, `$` and
    /// `>` as prefixes and the row start come from the owner's reading of the same
    /// measurement and were not in the probe lines themselves.
    ShellKeyword,
    /// Shell expansions: `$(...)` and `` `...` `` in red, `$?` in yellow.
    ///
    /// The slot is the matcher's own.
    ShellExpansion,
    /// Four log markers a word list cannot hold: `last login:` and `last failed login:` (cyan, the
    /// colon included), `caught signal N` (yellow), the X.Org `(EE)` and `(ni)` (red) and `(II)`
    /// and `(!!)` (cyan). The slot is the matcher's own.
    LogMarkers,
    /// A row whose first non-blank character is `!` — a Cisco comment, or just the
    /// `!` that separates sections — green, to the end of the text.
    BangComment,
    /// The word `description` — a Cisco configuration keyword, cyan — unless it
    /// is directly followed by `:`: **observed** in the same preset,
    /// `description uplink` is cyan while the `Description:` label of
    /// `show interfaces` is not.
    ConfigDescription,
    /// The Perl `use` of a module — `use strict` — in the slot the definition
    /// gave it.
    ///
    /// The probe puts the token in five contexts and only the **sentence** one (`
    /// w use w | …`) is coloured, because that is the only one where a word
    /// character follows `use `; the value context ends in `use |`, the upper-case
    /// one in `USE |`, the embedded one in `auseb` and the column one in `use
    /// end`.
    ///
    /// The rule is therefore "`use`, one blank, a word character", and **not**
    /// "`use` followed by any blanks": `use    end` (four blanks) is **not**
    /// coloured, which is what rules out `use\s+\w+`.
    ///
    /// The span is the word `use` alone. The probe's region is the word, so the
    /// module name's own colour was **not** observed and is not guessed at.
    ModuleUse,
}

impl Matcher {
    /// Every matcher, in the order [`Matcher::name`] writes them. **The one
    /// list**: the `.msyn` key is parsed through [`Matcher::parse`] and
    /// [`tests/presets.rs`] asserts the table through [`Matcher::ALL`], so a
    /// matcher added to one and missed in the other fails a test.
    pub const ALL: [Matcher; 19] = [
        Matcher::Ipv4,
        Matcher::Mac,
        Matcher::Url,
        Matcher::ShellVar,
        Matcher::Option,
        Matcher::CommentLine,
        Matcher::CiscoInterface,
        Matcher::ValueWord,
        Matcher::BracketedNumber,
        Matcher::BlueSymbols,
        Matcher::LinkState,
        Matcher::CiscoPortName,
        Matcher::TableStatus,
        Matcher::ShellKeyword,
        Matcher::ShellExpansion,
        Matcher::LogMarkers,
        Matcher::BangComment,
        Matcher::ConfigDescription,
        Matcher::ModuleUse,
    ];

    /// The name as it is written in the `EmuterraMatchers=` key of a `.msyn`
    /// file.
    pub const fn name(self) -> &'static str {
        match self {
            Matcher::Ipv4 => "Ipv4",
            Matcher::Mac => "Mac",
            Matcher::Url => "Url",
            Matcher::ShellVar => "ShellVar",
            Matcher::Option => "Option",
            Matcher::CommentLine => "CommentLine",
            Matcher::CiscoInterface => "CiscoInterface",
            Matcher::ValueWord => "ValueWord",
            Matcher::BracketedNumber => "BracketedNumber",
            Matcher::BlueSymbols => "BlueSymbols",
            Matcher::LinkState => "LinkState",
            Matcher::CiscoPortName => "CiscoPortName",
            Matcher::TableStatus => "TableStatus",
            Matcher::ShellKeyword => "ShellKeyword",
            Matcher::ShellExpansion => "ShellExpansion",
            Matcher::LogMarkers => "LogMarkers",
            Matcher::BangComment => "BangComment",
            Matcher::ConfigDescription => "ConfigDescription",
            Matcher::ModuleUse => "ModuleUse",
        }
    }

    /// Case-insensitively, because a hand-written file says `ipv4` as easily as
    /// `Ipv4` and a person typing one is not going to remember.
    pub fn parse(text: &str) -> Option<Matcher> {
        Matcher::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(text))
    }

    /// The slot this matcher lands in **when a definition does not say
    /// otherwise** — the `EmuterraMatchers=` key carries names, not pairs, and
    /// this is where a name becomes a `(Slot, Matcher)`.
    ///
    /// [`Matcher::ValueWord`] answers [`Slot::Green`] because it is the one
    /// matcher that **chooses** its own slot at match time: `true` green and
    /// `false` red is a rule of reading, not of a file, and a definition that
    /// made it Cyan would be unreadable.
    pub const fn default_slot(self) -> Slot {
        match self {
            Matcher::Ipv4 | Matcher::Mac | Matcher::CiscoInterface | Matcher::CiscoPortName => {
                Slot::Magenta
            }
            Matcher::BracketedNumber | Matcher::BlueSymbols => Slot::Blue,
            // Own slots, chosen at match time like `ValueWord`'s.
            Matcher::LinkState => Slot::Green,
            Matcher::TableStatus => Slot::Green,
            Matcher::ShellKeyword => Slot::Magenta,
            Matcher::ShellExpansion => Slot::Red,
            Matcher::LogMarkers => Slot::Cyan,
            Matcher::BangComment => Slot::Green,
            Matcher::ConfigDescription => Slot::Cyan,
            Matcher::Url => Slot::Underline,
            Matcher::ShellVar => Slot::Yellow,
            Matcher::Option => Slot::Cyan,
            Matcher::CommentLine => Slot::Green,
            Matcher::ValueWord => Slot::Green,
            Matcher::ModuleUse => Slot::Red,
        }
    }

    /// The candidate pattern. It finds **candidates**; the neighbour and
    /// range checks are [`CompiledMatcher::claim`]'s, because `regex` has
    /// neither look-behind nor numeric ranges.
    ///
    /// `CommentLine` matches its **indentation group 1** and its `#` group 2,
    /// so the span can start at the `#` rather than at the column zero the
    /// `^` anchor implies.
    ///
    /// **The pattern carries no `(?i)` flag**: the case rule is the definition's, and
    /// [`Matcher::pattern_for`] adds the flag.
    fn pattern(self) -> &'static str {
        match self {
            // `[0-9]`, not `\d`: `\d` matches Arabic-Indic digits under the
            // crate's Unicode rules, and an address is ASCII.
            Matcher::Ipv4 => r"[0-9]{1,3}(?:\.[0-9]{1,3}){3}",
            Matcher::Mac => {
                r"[0-9A-Fa-f]{2}(?::[0-9A-Fa-f]{2}){5}|[0-9A-Fa-f]{2}(?:-[0-9A-Fa-f]{2}){5}"
            }
            // The case-sensitive pattern; the flag is added by `pattern_for`.
            Matcher::Url => crate::url::URL_PATTERN_CASE_SENSITIVE,
            // `${…}` first: the leftmost-first rule would otherwise stop at
            // `$NAME` inside `${NAME}` — it cannot, `$` is not a name
            // character, but the order is written down rather than assumed.
            //
            // `$?` is here too.
            Matcher::ShellVar => r"\$\{[A-Za-z_][A-Za-z0-9_]*\}|\$[A-Za-z_][A-Za-z0-9_]*|\$\?",
            Matcher::Option => {
                "[ \t](?:--[A-Za-z0-9][-A-Za-z0-9_=./:]*|-[A-Za-z][-A-Za-z0-9_=./:]*)"
            }
            Matcher::CommentLine => r"(^[ \t]*)(#)",
            Matcher::CiscoInterface => {
                // The list is therefore the measured one and not the family
                // list the *Standard keywords* preset uses
                // ([`Matcher::CiscoPortName`], which does colour `Fa0/1`).
                r"\b(?:fast|gigabit|tengigabit)ethernet[0-9]+/[0-9]+(?:/[0-9]+)*\b|\bgi[0-9]+/[0-9]+(?:/[0-9]+)*\b|\bvlan[0-9]+\b"
            }
            Matcher::ValueWord => r"(?:true|yes|ok|false|no|ko)",
            Matcher::BracketedNumber => r"\[(?:[0-9]+(?:,[0-9]+)*|[0-9]{1,3}(?:\.[0-9]{1,3}){3})\]",
            Matcher::BlueSymbols => r"/dev/null|\|\||&&|\\(?:033|e|x1b)\[[0-9;]*m",
            // Group 1 is the `up`/`down`.
            Matcher::LinkState => r"\bis[ ]+(?:administratively[ ]+)?(up|down)",
            Matcher::CiscoPortName => {
                r"(?:\binterface[ \t]+)?\b(?:(?:fast|gigabit|tengigabit)ethernet[0-9]+/[0-9]+(?:/[0-9]+)*|(?:fa|gi)[0-9]+/[0-9]+(?:/[0-9]+)*|dot11radio[0-9]+|bvi[0-9]+|vlan[0-9]+)\b"
            }
            Matcher::TableStatus => r"up|active|down|inactive",
            Matcher::ShellKeyword => {
                r"case|continue|done|elif|else|endif|esac|eval|exit|fi|foreach|for|if|read|return|shift|then|while"
            }
            Matcher::ShellExpansion => r"\$\([^)]*\)|`[^`]*`|\$\?",
            Matcher::LogMarkers => {
                r"last (?:failed )?login:|caught signal [0-9]+|\(EE\)|\(ni\)|\(II\)|\(!!\)"
            }
            Matcher::BangComment => r"^[ \t]*!",
            Matcher::ConfigDescription => r"description",
            Matcher::ModuleUse => r"\buse[ \t]\w",
        }
    }

    /// The pattern **with the case rule applied**.
    ///
    /// The `(?i)` flag is added here and not written into [`Matcher::pattern`], so a
    /// definition's `CaseSensitive` switch reaches the **matchers** as well as the
    /// word lists.
    ///
    /// [`Matcher::ValueWord`] is the exception and always gets the flag: a
    /// value word is a value in every definition, and `Enabled=True` is a
    /// value whether the definition says its words are case-sensitive or not.
    fn pattern_for(self, case_sensitive: bool) -> String {
        let base = self.pattern();
        if self.always_case_insensitive() || !case_sensitive {
            format!("(?i){base}")
        } else {
            base.to_string()
        }
    }

    /// Is this matcher **always** matched case-insensitively, whatever the
    /// definition says?
    ///
    /// Only [`Matcher::ValueWord`] is: `true` is a value and `True` is a
    /// value too, and a definition that made `True` a different word from
    /// `true` would colour half of a configuration's values.
    fn always_case_insensitive(self) -> bool {
        matches!(self, Matcher::ValueWord)
    }
}

/// A matcher's pattern, compiled once, beside the slot the definition gave it.
#[derive(Clone, Debug)]
struct CompiledMatcher {
    matcher: Matcher,
    slot: Slot,
    re: Regex,
    /// The **definition's** case rule, so a matcher can be as
    /// case-sensitive as the definition that asked for it.
    case_sensitive: bool,
}

impl CompiledMatcher {
    /// The byte ranges this matcher claims in `text`, in the shape
    /// [`Highlighter::spans_for_text`] gathers: `(start, end, slot)`.
    ///
    /// Everything that `regex` cannot say is said here — the octet ranges, the
    /// neighbours on both sides, and whether a candidate is in **value
    /// position**.
    fn claim(&self, text: &str) -> Vec<(usize, usize, Slot)> {
        let mut out = Vec::new();
        match self.matcher {
            Matcher::Ipv4 => {
                for m in self.re.find_iter(text) {
                    let s = m.start();
                    let e = m.end();
                    // Left: not glued to a longer dotted number or a word.
                    // Right: not glued to a word, but a `.` is allowed — the
                    // address in `1.2.3.4.5` is observed coloured.
                    if !neighbours_are(text, s, e, |b| {
                        !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    }) {
                        continue;
                    }
                    if s > 0 && text.as_bytes()[s - 1] == b'.' {
                        continue;
                    }
                    if is_ipv4(&text[s..e]) {
                        out.push((s, e, self.slot));
                    }
                }
            }
            Matcher::Mac => {
                for m in self.re.find_iter(text) {
                    let s = m.start();
                    let e = m.end();
                    // A MAC is hex and separators, so the neighbours have to be
                    // outside that alphabet: `00:00:5E:00:53:01:02` is seven
                    // groups and is not an address.
                    if neighbours_are(text, s, e, |b| {
                        !(b.is_ascii_alphanumeric() || b == b':' || b == b'-')
                    }) {
                        out.push((s, e, self.slot));
                    }
                }
            }
            Matcher::Url => {
                // **The URL rules live in [`crate::url`]**, and the matcher calls
                // them: the underlined text and the text a `Ctrl`+click opens have
                // to be the same string, and two implementations of "what is a
                // URL" are two answers waiting to disagree.
                for (s, e) in crate::url::ranges_with(text, self.case_sensitive) {
                    out.push((s, e, self.slot));
                }
            }
            Matcher::ShellVar => {
                for m in self.re.find_iter(text) {
                    out.push((m.start(), m.end(), self.slot));
                }
            }
            Matcher::Option => {
                for m in self.re.find_iter(text) {
                    // The pattern **consumes** the whitespace on the left,
                    // because `regex` has no look-behind; the span must not.
                    // A space and a tab are both one byte, so dropping one byte
                    // is dropping exactly that character.
                    let s = m.start() + 1;
                    out.push((s, m.end(), self.slot));
                }
            }
            Matcher::CommentLine => {
                // One match per row at most — the `^` anchor is the row start.
                for c in self.re.captures_iter(text) {
                    let Some(hash) = c.get(2) else { continue };
                    let end = text.trim_end().len();
                    if end > hash.start() {
                        out.push((hash.start(), end, self.slot));
                    }
                }
            }
            Matcher::CiscoInterface => {
                for m in self.re.find_iter(text) {
                    out.push((m.start(), m.end(), self.slot));
                }
            }
            Matcher::ValueWord => {
                for m in self.re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    // The **word rule**, the plain mode's: `regex` has no
                    // look-around, so the two neighbours are checked here.
                    if !is_a_whole_word(text, s, e) {
                        continue;
                    }
                    let value_position =
                        follows_value_separator(text, s) && is_value_terminator(text, e);
                    if !(value_position || ends_a_column(text, e)) {
                        continue;
                    }
                    let slot = if is_true_word(&text[s..e]) {
                        Slot::Green
                    } else {
                        Slot::Red
                    };
                    out.push((s, e, slot));
                }
            }
            Matcher::BracketedNumber | Matcher::BlueSymbols | Matcher::CiscoPortName => {
                for m in self.re.find_iter(text) {
                    out.push((m.start(), m.end(), self.slot));
                }
            }
            Matcher::LinkState => {
                // The row guard is evaluated lazily and once: nearly every row
                // has no `is up`, and those rows never pay for it.
                let mut guard: Option<bool> = None;
                for c in self.re.captures_iter(text) {
                    let Some(w) = c.get(1) else { continue };
                    if !is_a_whole_word(text, w.start(), w.end()) {
                        continue;
                    }
                    let on_status_row = *guard.get_or_insert_with(|| {
                        text.to_ascii_lowercase().contains("line protocol is")
                    });
                    if !on_status_row {
                        break;
                    }
                    let slot = if w.as_str().eq_ignore_ascii_case("up") {
                        Slot::Green
                    } else {
                        Slot::Red
                    };
                    out.push((w.start(), w.end(), slot));
                }
            }
            Matcher::TableStatus => {
                for m in self.re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    if !is_a_whole_word(text, s, e) || !ends_a_column(text, e) {
                        continue;
                    }
                    let w = &text[s..e];
                    let slot = if w.eq_ignore_ascii_case("up") || w.eq_ignore_ascii_case("active") {
                        Slot::Green
                    } else {
                        Slot::Red
                    };
                    out.push((s, e, slot));
                }
            }
            Matcher::ShellKeyword => {
                for m in self.re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    if is_a_whole_word(text, s, e) && begins_a_command(text, s) {
                        out.push((s, e, self.slot));
                    }
                }
            }
            Matcher::ShellExpansion => {
                for m in self.re.find_iter(text) {
                    let slot = if m.as_str() == "$?" {
                        Slot::Yellow
                    } else {
                        Slot::Red
                    };
                    out.push((m.start(), m.end(), slot));
                }
            }
            Matcher::LogMarkers => {
                for m in self.re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    let w = m.as_str();
                    let glued = |i: usize, left: bool| {
                        let b = if left {
                            i.checked_sub(1).map(|k| text.as_bytes()[k])
                        } else {
                            text.as_bytes().get(i).copied()
                        };
                        b.is_some_and(|b| b.is_ascii_alphanumeric())
                    };
                    if glued(s, true) || (w.starts_with('(') && glued(e, false)) {
                        continue;
                    }
                    let slot = match w.to_ascii_lowercase().as_str() {
                        "(ee)" | "(ni)" => Slot::Red,
                        w if w.starts_with("caught") => Slot::Yellow,
                        _ => Slot::Cyan,
                    };
                    out.push((s, e, slot));
                }
            }
            Matcher::BangComment => {
                if let Some(m) = self.re.find(text) {
                    let end = text.trim_end().len();
                    out.push((m.end() - 1, end, self.slot));
                }
            }
            Matcher::ConfigDescription => {
                for m in self.re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    if is_a_whole_word(text, s, e) && text.as_bytes().get(e) != Some(&b':') {
                        out.push((s, e, self.slot));
                    }
                }
            }
            Matcher::ModuleUse => {
                for m in self.re.find_iter(text) {
                    // The span is the **word** `use`, not the module name after
                    // it: the probe's region is the word, so the module name's
                    // own colour was not observed and is not guessed at.
                    out.push((m.start(), m.start() + 3, self.slot));
                }
            }
        }
        out
    }
}

/// The `true` half of [`Matcher::ValueWord`]. Lower-case, because the words are
/// compared case-insensitively — a definition may be case-sensitive and a
/// **value word** may not be: `Enabled=True` is a value in every definition.
const VALUE_TRUE_WORDS: [&str; 3] = ["true", "yes", "ok"];

/// Is this word one of the `true` half? Case-insensitively, and without
/// allocating: a 10 MB log asks this question once per candidate.
fn is_true_word(word: &str) -> bool {
    VALUE_TRUE_WORDS
        .iter()
        .any(|t| t.eq_ignore_ascii_case(word))
}

/// Is `text[start..end]` a **whole word** by the plain mode's word rule?
///
/// Letters, `_` and `-` are word characters; **digits are not**. So `ok2` and
/// `2ok` do hold an `ok`, and `token` and `took` do not.
///
/// The check is in code because `regex` has no look-around, and it is the
/// **same** rule the word lists use, so `error2` and `2error` behave here as
/// they do there.
fn is_a_whole_word(text: &str, start: usize, end: usize) -> bool {
    if let Some(c) = text[..start].chars().next_back() {
        if is_word_char(c) {
            return false;
        }
    }
    if let Some(c) = text[end..].chars().next() {
        if is_word_char(c) {
            return false;
        }
    }
    true
}

/// A word character, by the plain mode's rule: letters, `_` and `-`. Digits
/// are **not** word characters, which is the whole of `error2` → `error`.
fn is_word_char(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '-'
}

/// Is the word at `start` **preceded** — after optional blanks — by one of
/// `= > " ' : . , ; ( { [`?
fn follows_value_separator(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let mut i = start;
    while i > 0 && matches!(bytes[i - 1], b' ' | b'\t') {
        i -= 1;
    }
    i > 0
        && matches!(
            bytes[i - 1],
            b'=' | b'>' | b'"' | b'\'' | b':' | b'.' | b',' | b';' | b'(' | b'{' | b'['
        )
}

/// What may follow a value word in value position: the end of the row, a
/// blank, or one of `] = > " ' : . , ; ) }`.
fn is_value_terminator(text: &str, end: usize) -> bool {
    match text.as_bytes().get(end) {
        None => true,
        Some(b) => matches!(
            b,
            b' ' | b'\t'
                | b']'
                | b'='
                | b'>'
                | b'"'
                | b'\''
                | b':'
                | b'.'
                | b','
                | b';'
                | b')'
                | b'}'
        ),
    }
}

/// Does a table column end at `end`: four or more blanks follow, or nothing but
/// blanks up to the end of the row (a grid row is padded with them)?
fn ends_a_column(text: &str, end: usize) -> bool {
    let rest = &text.as_bytes()[end..];
    let blanks = rest.iter().take_while(|b| **b == b' ').count();
    blanks >= 4 || blanks == rest.len()
}

/// May a command begin at `start`: at the start of the row, or after `;`, `|`,
/// `&`, `$` or `>` with blanks between?
fn begins_a_command(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let mut i = start;
    while i > 0 && matches!(bytes[i - 1], b' ' | b'\t') {
        i -= 1;
    }
    i == 0 || matches!(bytes[i - 1], b';' | b'|' | b'&' | b'$' | b'>')
}

/// Four groups of one to three digits, the first `1..=254`. The later groups
/// are **not** range-checked.
fn is_ipv4(candidate: &str) -> bool {
    let mut parts = candidate.split('.');
    for i in 0..4 {
        let Some(part) = parts.next() else {
            return false;
        };
        let Ok(n) = part.parse::<u32>() else {
            return false;
        };
        if part.len() > 3 {
            return false;
        }
        if i == 0 && !(1..=254).contains(&n) {
            return false;
        }
    }
    parts.next().is_none()
}

/// Both neighbours satisfy `ok` (a missing neighbour does), the alphabet spelled out at each call site.
fn neighbours_are(text: &str, start: usize, end: usize, ok: impl Fn(u8) -> bool) -> bool {
    let bytes = text.as_bytes();
    if start > 0 && !ok(bytes[start - 1]) {
        return false;
    }
    if end < bytes.len() && !ok(bytes[end]) {
        return false;
    }
    true
}

/// A compiled definition. **Immutable**: one per definition, built once, used
/// for every row of every frame.
///
/// ## Why the two modes look different
///
/// * **Plain mode** is a hash set of single words, an index of multi-word
///   phrases by their word count, and **one pass** over the row that knows where
///   every maximal word is. It is O(text), not O(entries × text), which is the
///   difference between a 10 MB log and a 10 MB log times two hundred entries.
/// * **Regex mode** is one compiled pattern per slot, because an entry in regex
///   mode *is* a pattern and `regex` is the thing that knows how to scan for one.
/// * **Matchers** run in **both** modes, and they are the only thing a
///   definition carries that is not one of its own words.
#[derive(Clone, Debug)]
pub struct Highlighter {
    name: String,
    case_sensitive: bool,
    /// Plain mode only: one word → the **lowest** slot index that lists it.
    words: HashMap<String, Slot>,
    /// Plain mode only: the **anchored** words.
    ///
    /// A word may be in **both** maps: `error` in one slot and `¨error` in
    /// another are two different rules, and the overlap rule below decides
    /// between them like it decides between any other two.
    anchored: HashMap<String, (Slot, Anchor)>,
    /// Plain mode only: the multi-word entries, grouped by **word count**, so
    /// the scan can ask "does a three-word phrase end here?" without walking a
    /// flat list. The entry's own words are already folded.
    ///
    /// The **anchor** is the fourth field because a phrase may carry one too
    /// (`¨could not`), and `None` is the entry that carries none.
    phrases: Vec<(usize, Vec<String>, Slot, Option<Anchor>)>,
    /// How many words the longest phrase has — the window the scan keeps.
    max_phrase_words: usize,
    /// Regex mode only: per slot, the compiled entries.
    patterns: Vec<Vec<Regex>>,
    /// Applied in **both** modes.
    matchers: Vec<CompiledMatcher>,
    entries: usize,
}

impl Highlighter {
    /// Compile a definition, or say which entry is wrong.
    ///
    /// The error names the **slot** and quotes the **entry**, because the
    /// alternative — a definition that silently matches nothing — is invisible
    /// in every way a person can notice from a terminal window.
    pub fn new(def: &SyntaxDef) -> Result<Highlighter, SyntaxError> {
        let mut words: HashMap<String, Slot> = HashMap::new();
        let mut anchored: HashMap<String, (Slot, Anchor)> = HashMap::new();
        let mut phrases: Vec<(usize, Vec<String>, Slot, Option<Anchor>)> = Vec::new();
        let mut patterns: Vec<Vec<Regex>> = vec![Vec::new(); Slot::ALL.len()];
        let mut entries = 0usize;

        for slot in Slot::ALL {
            for raw in &def.slots[slot.index()] {
                entries += 1;
                if raw.trim().is_empty() {
                    return Err(SyntaxError {
                        slot: Some(slot),
                        key: None,
                        entry: raw.clone(),
                        message: "an empty entry would match nowhere (plain mode) or everywhere \
                             (regex mode); it is refused rather than ignored"
                            .to_string(),
                    });
                }
                let (anchor, body) = match split_anchor(raw) {
                    Some((_anchor, body)) if body.trim().is_empty() => {
                        return Err(SyntaxError {
                            slot: Some(slot),
                            key: None,
                            entry: raw.clone(),
                            message: "the `¨` marker needs an entry beside it; a marker on its \
                                     own would match nothing"
                                .to_string(),
                        });
                    }
                    Some((anchor, body)) => (Some(anchor), body),
                    None => (None, raw.as_str()),
                };
                if def.regex {
                    patterns[slot.index()].push(Regex::new(body).map_err(|e| SyntaxError {
                        slot: Some(slot),
                        key: None,
                        entry: raw.clone(),
                        message: e.to_string(),
                    })?);
                    continue;
                }
                // The entry's own runs of whitespace are one space: a `.msyn`
                // file written on Windows may carry more, and "match with single
                // spaces" is about the text, not about how the entry was typed.
                let entry = body.split_whitespace().collect::<Vec<_>>().join(" ");
                if entry.contains(' ') {
                    let parts: Vec<String> = entry
                        .split(' ')
                        .map(|w| fold(w, def.case_sensitive))
                        .collect();
                    phrases.push((parts.len(), parts, slot, anchor));
                } else if let Some(anchor) = anchor {
                    anchored
                        .entry(fold(&entry, def.case_sensitive))
                        .or_insert((slot, anchor));
                } else {
                    // `or_insert`, not `insert`: the lowest slot index wins the
                    // tie, which is the third clause of the overlap rule.
                    words
                        .entry(fold(&entry, def.case_sensitive))
                        .or_insert(slot);
                }
            }
        }

        let max_phrase_words = phrases.iter().map(|(n, _, _, _)| *n).max().unwrap_or(0);
        // Shortest first, so the scan tries the tightest window first; the
        // overlap rule re-sorts the candidates afterwards anyway, so this is an
        // order of work and not an order of precedence.
        phrases.sort_by_key(|(n, parts, slot, _)| (*n, parts.clone(), slot.index()));

        let mut matchers = Vec::with_capacity(def.matchers.len());
        for (slot, matcher) in &def.matchers {
            let re =
                Regex::new(&matcher.pattern_for(def.case_sensitive)).map_err(|e| SyntaxError {
                    slot: Some(*slot),
                    key: None,
                    entry: matcher.name().to_string(),
                    message: format!("the built-in matcher does not compile: {e}"),
                })?;
            matchers.push(CompiledMatcher {
                matcher: *matcher,
                slot: *slot,
                re,
                case_sensitive: def.case_sensitive,
            });
        }

        Ok(Highlighter {
            name: def.name.clone(),
            case_sensitive: def.case_sensitive,
            words,
            anchored,
            phrases,
            max_phrase_words,
            patterns,
            matchers,
            entries,
        })
    }

    /// The definition's name, for a status bar or the settings page.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// How many entries the definition had, for a dialog's count.
    pub fn entry_count(&self) -> usize {
        self.entries
    }

    /// Whether this definition is in regex mode — a caller's "these are patterns"
    /// label, and what the settings page shows.
    pub fn is_regex(&self) -> bool {
        self.patterns.iter().any(|p| !p.is_empty())
    }

    /// The spans of **one row's text**, in cell columns.
    ///
    /// Pure: no cache, no grid, no options. [`highlight`] is the rule-heavy
    /// half; this is the matching half, and it is separable so a caller can
    /// match text that never came from a screen (a search preview, a test).
    pub fn spans_for_text(&self, text: &str) -> Vec<Span> {
        if text.is_empty() || (self.entries == 0 && self.matchers.is_empty()) {
            return Vec::new();
        }
        // Candidates are gathered as **byte** ranges and converted to columns
        // once, after every source has run: the conversion is a prefix-width
        // walk, so doing it per source would walk the row three times.
        let mut raw: Vec<(usize, usize, Slot)> = Vec::new();

        if self.is_regex() {
            for slot in Slot::ALL {
                for re in &self.patterns[slot.index()] {
                    raw.extend(re.find_iter(text).map(|m| (m.start(), m.end(), slot)));
                }
            }
        } else {
            self.scan_words(text, &mut raw);
        }

        // The **matchers**, in both modes. They are gathered into the same
        // list, so the overlap rule below decides between a word and a
        // matcher exactly as it decides between two words: an IP inside a URL
        // is the URL, because the URL starts earlier.
        for matcher in &self.matchers {
            raw.extend(matcher.claim(text));
        }

        if raw.is_empty() {
            return Vec::new();
        }
        // The overlap rule, as one sort: earlier start, then longer, then the
        // lower slot index. The greedy sweep below then keeps a candidate only
        // if it starts at or after the end of the last one kept.
        raw.sort_unstable_by_key(|&(s, e, slot)| (s, std::cmp::Reverse(e - s), slot.index()));

        // Byte range → cell column, in **one** forward pass.
        //
        // An earlier version asked `UnicodeWidthStr::width(&text[..s])` per span, which is
        // O(text) per span and therefore O(text × spans) per row: a 180 000-character row
        // took **5.76 s** in `release`, and the 10 MB test did not notice because its rows
        // are short. The candidates are sorted by start, so walking `text` once and carrying
        // the column forward is the same answer in O(text) — and "a long line must not stall
        // the window" is exactly the claim a quadratic prefix walk makes false.
        let mut out: Vec<Span> = Vec::with_capacity(raw.len());
        let mut at = 0usize;
        let mut col = 0usize;
        let mut covered_to = 0usize;
        for (s, e, slot) in raw {
            if s < covered_to {
                continue;
            }
            col += UnicodeWidthStr::width(&text[at..s]);
            let start_col = col;
            col += UnicodeWidthStr::width(&text[s..e]);
            at = e;
            out.push(Span {
                start: start_col,
                end: col,
                slot,
            });
            covered_to = e;
        }
        out
    }

    /// One pass over the row: one hash lookup per **maximal word**, and one
    /// phrase check per maximal word.
    ///
    /// Maximality is the word rule: a word cannot be found inside a longer one,
    /// because a maximal run has no interior to find it in. And digits being
    /// outside the class is the whole of `error2` → `error` + `2`.
    ///
    /// `window` is the byte range of the last `max_phrase_words` words, which is
    /// all a phrase can reach back to. It is the **only** allocation this scan
    /// makes, and it is sized once per row rather than per word.
    fn scan_words(&self, text: &str, out: &mut Vec<(usize, usize, Slot)>) {
        let mut window: Vec<(usize, usize)> = Vec::with_capacity(self.max_phrase_words);
        let mut start: Option<usize> = None;
        let mut at = 0usize;
        // The end of the row's **text**, once: the anchor's "the end of the
        // row" is the end of what was written, not the end of the padding the
        // grid added. Computed here rather than per word, because `trim_end`
        // on a long row is not free and the scan asks once per word.
        let row_end = text.trim_end().len();
        for c in text.chars() {
            if c.is_alphabetic() || c == '_' || c == '-' {
                start.get_or_insert(at);
            } else if let Some(s) = start.take() {
                self.on_word(text, s, at, row_end, &mut window, out);
            }
            at += c.len_utf8();
        }
        if let Some(s) = start {
            self.on_word(text, s, text.len(), row_end, &mut window, out);
        }
    }

    /// One maximal word, at `[from, to)`. A single-word entry, then every phrase
    /// that could end here.
    fn on_word(
        &self,
        text: &str,
        from: usize,
        to: usize,
        row_end: usize,
        window: &mut Vec<(usize, usize)>,
        out: &mut Vec<(usize, usize, Slot)>,
    ) {
        let key = self.key_of(&text[from..to]);
        if let Some(slot) = self.words.get(key.as_ref()) {
            out.push((from, to, *slot));
        }
        // The **anchored** word: the same word, pinned to the start or the end
        // of the row. It is a second rule, not a replacement, so both can hold
        // — and the overlap rule decides between them.
        //
        // The `is_empty` guard is the **whole** of the cost this feature adds
        // to the hot path: a definition with no `¨` entry — which is every
        // built-in preset — answers the question with one comparison, and a
        // 10 MB log is two million words.
        if !self.anchored.is_empty() {
            if let Some((slot, anchor)) = self.anchored.get(key.as_ref()) {
                if anchor.holds(from, to, row_end) {
                    out.push((from, to, *slot));
                }
            }
        }
        window.push((from, to));
        if window.len() > self.max_phrase_words {
            window.remove(0);
        }
        if self.max_phrase_words == 0 {
            return;
        }
        let words_in_text = window.len();
        for (n, parts, slot, anchor) in &self.phrases {
            if *n > words_in_text {
                continue;
            }
            let first = words_in_text - n;
            let mut ok = true;
            for (i, want) in parts.iter().enumerate() {
                let (ws, we) = window[first + i];
                // **Single spaces**, exactly: the gap between two words has to
                // be one space byte. A tab, a newline or two spaces is not the
                // entry.
                if i > 0 {
                    let prev_end = window[first + i - 1].1;
                    if text.as_bytes().get(prev_end) != Some(&b' ') || ws != prev_end + 1 {
                        ok = false;
                        break;
                    }
                }
                if !same_word(&text[ws..we], want, self.case_sensitive) {
                    ok = false;
                    break;
                }
            }
            if ok {
                // The anchor of a phrase is checked against the **whole
                // phrase**, not against its last word: `¨could not` is at the
                // start of the row when the phrase starts there.
                let start = window[first].0;
                let anchored = match anchor {
                    None => true,
                    Some(a) => a.holds(start, to, row_end),
                };
                if anchored {
                    out.push((start, to, *slot));
                }
            }
        }
    }

    /// The map key for one scanned word — borrowed whenever the fold is the
    /// identity, which for ASCII that is already lower case is every word of
    /// ordinary output. A row of 20 000 words therefore allocates nothing at
    /// all, which is the difference between a bound of tens of milliseconds and
    /// a bound of hundreds for a 10 MB log.
    fn key_of<'a>(&self, word: &'a str) -> Cow<'a, str> {
        if self.case_sensitive || (word.is_ascii() && !word.bytes().any(|b| b.is_ascii_uppercase()))
        {
            Cow::Borrowed(word)
        } else {
            Cow::Owned(word.to_lowercase())
        }
    }
}

impl fmt::Display for Highlighter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "syntax definition `{}` ({} entries)",
            self.name, self.entries
        )
    }
}

/// The case fold a definition matches with — `to_lowercase` unless the
/// definition is case-sensitive, in which case the string is its own key.
fn fold(s: &str, case_sensitive: bool) -> String {
    if case_sensitive {
        s.to_string()
    } else {
        s.to_lowercase()
    }
}

/// Equality under the definition's case rule, without allocating for the ASCII
/// case — the one a 10 MB log hits twenty thousand times per megabyte.
fn same_word(a: &str, b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        return a == b;
    }
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.to_lowercase() == b
}

/// A matched run of cells: `start..end` in **cell columns**, `end` exclusive.
///
/// `Copy` because there is one per cell in a paint loop and a clone per cell is
/// an allocation the frame cannot afford.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub slot: Slot,
}

/// Why a definition did not compile. It names the slot and quotes the entry,
/// because "invalid regex" without either of those sends a person to the wrong
/// file.
///
/// The **`slot`** is `None` when the error is not about a slot at all — a
/// `.msyn` file's `UseRegex=maybe` is a fault of the **file**, and a message
/// that named a slot would send the reader looking for one. The **`key`** is
/// the `.msyn` key the trouble came from — `UseRegex`, `CaseSensitive`,
/// `EmuterraMatchers` — and it is `None` for a definition built in code. It is
/// there because a file's keys are what a person edits: "entry \"maybe\""
/// sends them looking for an entry, and "key CaseSensitive" sends them to the
/// line.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SyntaxError {
    /// The slot the error is about, when it is about one.
    pub slot: Option<Slot>,
    /// The `.msyn` key the error came from, when it came from a file.
    pub key: Option<String>,
    /// The entry, the switch's value or the matcher's name.
    pub entry: String,
    pub message: String,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.slot, &self.key) {
            (Some(slot), Some(key)) => write!(
                f,
                "syntax definition, slot {}, key {}: entry {:?}: {}",
                slot.name(),
                key,
                self.entry,
                self.message
            ),
            (Some(slot), None) => write!(
                f,
                "syntax definition, slot {}: entry {:?}: {}",
                slot.name(),
                self.entry,
                self.message
            ),
            (None, Some(key)) => write!(
                f,
                "syntax definition, key {}: entry {:?}: {}",
                key, self.entry, self.message
            ),
            (None, None) => write!(
                f,
                "syntax definition: entry {:?}: {}",
                self.entry, self.message
            ),
        }
    }
}

impl std::error::Error for SyntaxError {}

/// The three switches of Decision 4, all of them settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HighlightOptions {
    /// `terminal.syntax_on_alt_screen`: highlight `vim`/`htop`/`less`.
    pub on_alt_screen: bool,
    /// `terminal.syntax_overrides_colors`: repaint cells the program coloured.
    pub overrides_colors: bool,
    /// `terminal.syntax_skip_first_line`: leave the first visible row alone.
    pub skip_first_line: bool,
}

impl Default for HighlightOptions {
    fn default() -> Self {
        HighlightOptions {
            on_alt_screen: false,
            overrides_colors: false,
            skip_first_line: true,
        }
    }
}

/// Per-row spans, and nothing else: **the renderer** turns them into a colour
/// override, and the grid never sees them.
pub type RowSpans = Vec<Span>;

/// The damage invalidation: one cache per pane, keyed by row index, holding the
/// row's text hash beside its spans.
///
/// ## What is cached, and what is not
///
/// The cached spans are the ones [`Highlighter::spans_for_text`] returned —
/// **before** the default-foreground filter. That is deliberate: the filter
/// reads the cells' colours, a program may repaint the *same characters* in a
/// colour, and a cache keyed on the text alone would then answer the previous
/// question forever. Filtering per frame is cheap (one pass over the spans) and
/// makes the answer right; caching the filtered answer would be cheap and wrong.
///
/// The hash is never persisted and never compared to another process's, so it is
/// `DefaultHasher` and not a fixed-seed hasher: a stable hash across runs buys
/// nothing here, and a slower one costs a little on every row.
#[derive(Default, Debug)]
pub struct RowCache {
    rows: HashMap<usize, (u64, RowSpans)>,
    computed: u64,
    reused: u64,
}

/// What a [`RowCache`] did, so a test can ask "was this row recomputed?" without
/// timing anything.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct CacheStats {
    /// Rows whose spans were computed.
    pub computed: u64,
    /// Rows answered from the cache.
    pub reused: u64,
}

impl RowCache {
    pub fn new() -> RowCache {
        RowCache::default()
    }

    /// Forget everything, counters included — for a caller that reuses a cache
    /// across panes. A counter that outlives what it counted is a number nobody
    /// can read.
    pub fn clear(&mut self) {
        self.rows.clear();
        self.computed = 0;
        self.reused = 0;
    }

    pub fn stats(&self) -> CacheStats {
        CacheStats {
            computed: self.computed,
            reused: self.reused,
        }
    }

    /// How many rows are cached — the number a resize has to bring back down.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The spans of one row, computing them only if the text changed.
    ///
    /// The caller has already decided the row is eligible (not the skipped
    /// first line, not the alternate screen), because a row that is not eligible
    /// must not be computed **at all** — that is the whole point of the switches.
    ///
    /// An **all-blank** row is not counted either: [`SnapshotLine::text`] is
    /// the whole row, so a blank row is a row of spaces rather than an empty
    /// string, and there is nothing in it to match. The check is `trim().is_empty()`
    /// and **not** a trim of the text handed on — leading spaces are columns, and
    /// trimming them would move every span in the row one column to the left.
    /// A row that used to have text and no longer does is therefore not in the
    /// map, and when text comes back the hash differs and it is computed again.
    fn spans_for_row(&mut self, row: usize, text: &str, hl: &Highlighter) -> RowSpans {
        if text.trim().is_empty() {
            return Vec::new();
        }
        let hash = hash_of(text);
        if let Some((h, spans)) = self.rows.get(&row) {
            if *h == hash {
                self.reused += 1;
                return spans.clone();
            }
        }
        let spans = hl.spans_for_text(text);
        self.rows.insert(row, (hash, spans.clone()));
        self.computed += 1;
        spans
    }

    /// Drop the rows a resize left behind. Without this the cache grows every
    /// time a window is made taller and never gives the rows back.
    fn truncate(&mut self, rows: usize) {
        self.rows.retain(|row, _| *row < rows);
    }
}

fn hash_of(text: &str) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// The spans of a whole screen, one vector per row.
pub fn highlight(
    snapshot: &Snapshot,
    alt_screen: bool,
    hl: &Highlighter,
    opts: &HighlightOptions,
    cache: &mut RowCache,
) -> Vec<Vec<Span>> {
    let rows = snapshot.lines.len();
    // Nothing is matched, so a full-screen program costs one pass over the rows
    // and no scanning at all.
    if alt_screen && !opts.on_alt_screen {
        cache.truncate(rows);
        return vec![Vec::new(); rows];
    }

    let mut out: Vec<Vec<Span>> = Vec::with_capacity(rows);
    for (row, line) in snapshot.lines.iter().enumerate() {
        if row == 0 && opts.skip_first_line {
            out.push(Vec::new());
            continue;
        }
        let spans = cache.spans_for_row(row, &line.text(), hl);
        out.push(match opts.overrides_colors {
            true => spans,
            false => keep_default_foreground(spans, line),
        });
    }
    cache.truncate(rows);
    out
}

/// Keep only the columns whose cell foreground is
/// [`crate::Color::Default`], **splitting** a span at every boundary rather than
/// dropping it whole.
fn keep_default_foreground(spans: Vec<Span>, line: &SnapshotLine) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for s in spans {
        let end = s.end.min(line.cells.len());
        if s.start >= end {
            continue;
        }
        let mut open: Option<usize> = None;
        for col in s.start..end {
            let keep = line.cells[col].fg.is_default();
            match (open, keep) {
                (None, true) => open = Some(col),
                (Some(_), true) => {}
                (Some(a), false) => {
                    out.push(Span {
                        start: a,
                        end: col,
                        slot: s.slot,
                    });
                    open = None;
                }
                (None, false) => {}
            }
        }
        if let Some(a) = open {
            out.push(Span {
                start: a,
                end,
                slot: s.slot,
            });
        }
    }
    out
}
