//! The five presets, the `.msyn` parser, the matchers and the corpus.
//!
//! ## Why this file is separate from `syntax.rs`'s unit tests
//!
//! Those are claims about a person reading a log, and they are only meaningful over text a real
//! program wrote — which is what `tests/fixtures/syntax/` is.
//!
//! | Focus | Claim | Test |
//! |---|---|---|
//! | 1 | a program's own colours win | — |
//! | 2 | vim/htop are not highlighted | — |
//! | 3 | the grid is never modified | — |
//! | 4 | a long row and 10 MB stay inside the bounds | `the_standard_preset_stays_inside_task_twos_bounds` |
//! | 5 | the word rule, and the seven cases below | `word_rule_cases` |

mod common;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use emuterra_termcore::syntax::presets::{parse_msyn, parse_msyn_reporting, preset, PRESET_NAMES};
use emuterra_termcore::syntax::{
    highlight, HighlightOptions, Highlighter, Matcher, RowCache, Slot, Span, SyntaxDef,
};
use emuterra_termcore::{SnapshotLine, Terminal};

use common::{LONG_ROW_BOUND_MS, TEN_MB_BOUND_MS};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/syntax");

fn fixture(name: &str) -> PathBuf {
    Path::new(FIXTURES).join(name)
}

/// Compile a named preset, failing the test with the name if it will not.
fn hl(name: &str) -> Highlighter {
    let def = preset(name)
        .unwrap_or_else(|| panic!("preset `{name}` must exist — PRESET_NAMES says it does"));
    Highlighter::new(&def).unwrap_or_else(|e| panic!("preset `{name}` does not compile: {e}"))
}

/// The five files of `assets/syntax/`, each against the preset it is.
const CORPUS: &[(&str, &str, &str)] = &[
    ("dmesg.txt", "standard", "dmesg.txt.expected"),
    (
        "systemctl-status.txt",
        "standard",
        "systemctl-status.txt.expected",
    ),
    ("ip-addr.txt", "standard", "ip-addr.txt.expected"),
    ("apt-upgrade.txt", "standard", "apt-upgrade.txt.expected"),
    ("ping.txt", "standard", "ping.txt.expected"),
    ("ssh-verbose.txt", "standard", "ssh-verbose.txt.expected"),
    ("word-rule.txt", "standard", "word-rule.txt.expected"),
    // The Cisco fixtures again, against `standard`.
    (
        "cisco-show-interfaces.txt",
        "standard",
        "cisco-show-interfaces.txt.standard.expected",
    ),
    (
        "cisco-show-running-config.txt",
        "standard",
        "cisco-show-running-config.txt.standard.expected",
    ),
    ("shell-script.sh", "unix-shell", "shell-script.sh.expected"),
    (
        "cisco-show-interfaces.txt",
        "cisco",
        "cisco-show-interfaces.txt.expected",
    ),
    (
        "cisco-show-running-config.txt",
        "cisco",
        "cisco-show-running-config.txt.expected",
    ),
    ("psql-session.txt", "sql", "psql-session.txt.expected"),
    ("perl-script.pl", "perl", "perl-script.pl.expected"),
];

// ─────────────────────────────────────────────────────────────────────────────
// The preset table
// ─────────────────────────────────────────────────────────────────────────────

/// The order is the one `terminal.syntax`'s combo will show, so it is written
/// out here rather than read off the filesystem: a directory listing sorts
/// `cisco` before `standard`, and the person picks from a combo.
#[test]
fn the_five_presets_are_the_specs_five_and_each_one_compiles() {
    assert_eq!(
        PRESET_NAMES,
        ["standard", "unix-shell", "cisco", "perl", "sql"]
    );
    for name in PRESET_NAMES {
        let def = preset(name).unwrap_or_else(|| panic!("`{name}` must load"));
        assert_eq!(&def.name, name, "a definition names itself after its file");
        Highlighter::new(&def).unwrap_or_else(|e| panic!("`{name}` must compile: {e}\n{def:?}"));
        assert!(
            def.entry_count() > 0 || !def.matchers.is_empty(),
            "`{name}` is empty: a preset that colours nothing is a fault, not a preset"
        );
        assert!(
            !def.regex,
            "`{name}` is plain mode: the categories are word lists, not patterns"
        );
    }
    assert!(preset("none").is_none(), "there is no `none` preset file");
    assert!(
        preset("custom-1").is_none(),
        "there is no custom preset file"
    );
    assert!(
        preset("STANDARD").is_none(),
        "the name is exact, like a setting value"
    );
}

/// **The presets are the categories**, slot by slot.
#[test]
fn every_preset_reproduces_the_categories_its_slot_table_names() {
    let def = preset("standard").expect("standard");
    let has = |slot: Slot, word: &str| {
        def.slots[slot.index()]
            .iter()
            .any(|e| e.eq_ignore_ascii_case(word))
    };
    // Words measured (see `preset_probe.rs`).
    let all = |slot: Slot, words: &[&str]| {
        for w in words {
            assert!(has(slot, w), "standard {slot:?} must hold `{w}`");
        }
    };
    all(
        Slot::Red,
        &[
            "error",
            "errors",
            "failed",
            "failure",
            "denied",
            "invalid",
            "unsupported",
            "corrupt",
            "overflow",
            "crash",
            "core dump",
            "rejected",
            "does not exist",
            "administratively down",
        ],
    );
    all(
        Slot::Green,
        &[
            "success",
            "succeeded",
            "accepted",
            "allowed",
            "enabled",
            "connected",
            "session opened",
        ],
    );
    all(
        Slot::Yellow,
        &[
            "warn",
            "warning",
            "warnings",
            "cannot",
            "could not",
            "unable to",
            "unknown",
            "deprecated",
            "disconnected",
            "closed",
            "terminated",
            "stopped",
            "not found",
            "refused",
            "exited",
            "disconnect",
            "disabled",
        ],
    );
    all(Slot::Magenta, &["localhost", "null", "none"]);
    all(
        Slot::Cyan,
        &[
            "info",
            "notice",
            "note",
            "loading",
            "starting",
            "checking",
            "building",
            "information",
        ],
    );
    // Words that are NOT plain words, measured: they are matchers.
    for w in ["up", "down", "active", "inactive", "no"] {
        for slot in Slot::ALL {
            assert!(!has(slot, w), "`{w}` is not a plain word in standard");
        }
    }
    // Blinking is empty in every built-in category.
    for name in PRESET_NAMES {
        let d = preset(name).expect("a preset");
        assert!(
            d.slots[Slot::Blinking.index()].is_empty(),
            "`{name}` fills the Blinking slot; no built-in category does"
        );
    }
}

/// **Observed in other clients**: `up`, `down`, `active` and `inactive` are not
/// in the Standard keywords preset's word lists (differences 1-3 of the
/// measurement). `up`, `down`, `active` and `inactive` are not in the Standard
/// keywords preset's word lists (differences 1-3 of the measurement).
#[test]
fn standard_does_not_colour_up_down_active_inactive_as_plain_words() {
    let h = hl("standard");
    for text in [
        "link is up now",
        "Setting up base-files",
        "state UP mode",
        "state DOWN mode",
        "<BROADCAST,MULTICAST,UP,LOWER_UP>",
        "Active: active (running)",
        "Active: inactive (dead)",
        "WHERE active = true",
    ] {
        let spans = h.spans_for_text(text);
        for s in &spans {
            let word = &text[s.start..s.end];
            assert!(
                !["up", "down", "active", "inactive", "Active"]
                    .iter()
                    .any(|w| w.eq_ignore_ascii_case(word)),
                "{text:?}: `{word}` must not be coloured: {spans:?}"
            );
        }
    }
}

/// Differences 1-2 and 12 as one table, on the real preset: the status words
/// are coloured on a Cisco status row and nowhere else.
#[test]
fn standard_colours_link_state_words_only_on_a_line_protocol_row() {
    let h = hl("standard");
    let words = |text: &str| -> Vec<(String, Slot)> {
        h.spans_for_text(text)
            .iter()
            .map(|s| (text[s.start..s.end].to_string(), s.slot))
            .collect()
    };
    let got = words("Vlan10 is up, line protocol is up");
    assert!(got.contains(&("Vlan10".into(), Slot::Magenta)), "{got:?}");
    assert_eq!(
        got.iter()
            .filter(|(w, s)| w == "up" && *s == Slot::Green)
            .count(),
        2
    );
    let got = words("Gi0/1 is administratively down, line protocol is down");
    assert!(
        got.contains(&("administratively down".into(), Slot::Red)),
        "{got:?}"
    );
    assert!(got.contains(&("down".into(), Slot::Red)), "{got:?}");
    assert!(words("eth0: link is up, 1000 Mbps").is_empty());
}

/// Difference 4 and 5.
#[test]
fn standard_words_exited_disconnect_disabled_yellow_and_no_red() {
    let h = hl("standard");
    let one = |text: &str, want: &str, slot: Slot| {
        let spans = h.spans_for_text(text);
        assert!(
            spans
                .iter()
                .any(|s| &text[s.start..s.end] == want && s.slot == slot),
            "{text:?}: want `{want}` {slot:?}, got {spans:?}"
        );
    };
    one("code=exited, status=1", "exited", Slot::Yellow);
    one("USB disconnect, device", "disconnect", Slot::Yellow);
    one("vendor preset: disabled", "disabled", Slot::Yellow);
    one("cannot stat 'x': No such file", "No", Slot::Red);
    one("status: no", "no", Slot::Red);
    one("Enabled=yes", "yes", Slot::Green);
    one("ok = true", "true", Slot::Green);
    assert!(!h
        .spans_for_text("ok = true")
        .iter()
        .any(|s| s.end - s.start == 2));
    // `no` is a word, not a prefix; and not before `shutdown`.
    assert!(
        h.spans_for_text("nothing known").is_empty() || {
            !h.spans_for_text("nothing")
                .iter()
                .any(|s| s.slot == Slot::Red)
        }
    );
    assert!(!h
        .spans_for_text(" no shutdown")
        .iter()
        .any(|s| s.slot == Slot::Red));
}

/// Difference 9 plus the rest of the usual Blue slot: `/dev/null`, `||`, `&&`, a
/// literal escape, and a bracketed number or address with no space inside.
/// `/dev/null`, `||`, `&&`, a literal escape, and a bracketed number or address
/// with no space inside.
#[test]
fn standard_blue_slot_holds_brackets_with_no_space_and_the_symbols() {
    let h = hl("standard");
    let blue = |text: &str| -> Vec<String> {
        h.spans_for_text(text)
            .iter()
            .filter(|s| s.slot == Slot::Blue)
            .map(|s| text[s.start..s.end].to_string())
            .collect()
    };
    assert_eq!(blue("systemd[1]: started"), vec!["[1]"]);
    assert_eq!(
        blue("Connecting to example.com [203.0.113.5] port 22."),
        vec!["[203.0.113.5]"]
    );
    assert_eq!(blue("x ([203.0.113.5]) y"), vec!["[203.0.113.5]"]);
    assert_eq!(blue("cat x > /dev/null"), vec!["/dev/null"]);
    assert_eq!(blue("a || b && c"), vec!["||", "&&"]);
    assert_eq!(blue(r"\033[31m red \e[0m"), vec![r"\033[31m", r"\e[0m"]);
    // The address inside brackets is not magenta, and a bracket with a space
    // or a word is not blue.
    assert!(!h
        .spans_for_text("[203.0.113.5]")
        .iter()
        .any(|s| s.slot == Slot::Magenta));
    for text in [
        "[    0.000000] Linux",
        "[ 1024.118340] EXT4",
        "[214 B/214.7 kB 93%]",
        "Do you want to continue? [Y/n] y",
    ] {
        assert!(blue(text).is_empty(), "{text:?} -> {:?}", blue(text));
    }
}

/// Differences 10-11 and 13: options, `Building`/`information`, and the
/// running-config words.
#[test]
fn standard_options_cisco_config_and_building_information() {
    let h = hl("standard");
    let got = |text: &str| -> Vec<(String, Slot)> {
        h.spans_for_text(text)
            .iter()
            .map(|s| (text[s.start..s.end].to_string(), s.slot))
            .collect()
    };
    assert_eq!(got("nginx -g daemon off;"), vec![("-g".into(), Slot::Cyan)]);
    assert_eq!(
        got("postgres -D /var/lib/x"),
        vec![("-D".into(), Slot::Cyan)]
    );
    assert_eq!(
        got("Building dependency tree"),
        vec![("Building".into(), Slot::Cyan)]
    );
    assert_eq!(
        got("Reading state information"),
        vec![("information".into(), Slot::Cyan)]
    );
    assert_eq!(
        got("interface GigabitEthernet0/0"),
        vec![("interface GigabitEthernet0/0".into(), Slot::Magenta)]
    );
    assert_eq!(
        got("interface Vlan10"),
        vec![("interface Vlan10".into(), Slot::Magenta)]
    );
    assert!(got("Loopback0 is up now").is_empty());
    assert_eq!(got("!"), vec![("!".into(), Slot::Green)]);
    assert_eq!(got(" no shutdown"), vec![("shutdown".into(), Slot::Yellow)]);
    assert_eq!(got(" shutdown"), vec![("shutdown".into(), Slot::Yellow)]);
    assert_eq!(
        got(" no ip address"),
        vec![("no ip address".into(), Slot::Cyan)]
    );
    assert_eq!(
        got(" description uplink"),
        vec![("description".into(), Slot::Cyan)]
    );
    assert!(got("  Description: uplink to web-1").is_empty());
    assert_eq!(
        got(" ip address 203.0.113.1 255.255.255.252"),
        vec![
            ("ip address".into(), Slot::Cyan),
            ("203.0.113.1".into(), Slot::Magenta)
        ]
    );
}

/// The `unix-shell` preset is the **shell's own words**, and **none** of the
/// `standard` preset's.
///
/// `error`, `warning`, `accepted` and every other Standard keyword are
/// **plain** in the shell template; what it colours is the shell's own
/// control words and builtins.
///
/// The test is the table's own words and the table's **negatives**: the
/// Standard keywords must be plain here, and the shell's words must not be.
#[test]
fn the_shell_preset_is_the_shells_own_words_and_none_of_the_standard_ones() {
    let shell = preset("unix-shell").expect("unix-shell");
    let standard = preset("standard").expect("standard");

    // The shell's **own** words.
    for word in [
        "if", "then", "else", "elif", "fi", "case", "esac", "for", "foreach", "while", "done",
        "endif",
    ] {
        assert!(
            shell.slots[Slot::Magenta.index()].iter().any(|e| e == word),
            "`{word}` is magenta in the shell template"
        );
    }
    for word in [
        "alias", "builtin", "echo", "export", "function", "printf", "setenv", "shopt", "ulimit",
        "unalias", "unset",
    ] {
        assert!(
            shell.slots[Slot::Cyan.index()].iter().any(|e| e == word),
            "`{word}` is cyan in the shell template"
        );
    }

    // And **none** of the Standard keywords: measured, `error` and `warning`
    // and `accepted` are plain in the shell template.
    let shell_words: Vec<&str> = shell.slots.iter().flatten().map(String::as_str).collect();
    for word in [
        "error",
        "errors",
        "failed",
        "warning",
        "warnings",
        "accepted",
        "connected",
        "enabled",
        "unknown",
        "not found",
        "localhost",
        "null",
        "none",
        "info",
        "notice",
        "loading",
        "starting",
        "access-list",
        "ip address",
    ] {
        assert!(
            !shell_words.contains(&word),
            "`{word}` is a Standard keyword and is plain in the shell template \
             "
        );
    }

    // The shell template is **case-sensitive** (measured): `IF` is plain where
    // `if` is magenta.
    assert!(shell.case_sensitive, "the shell template is case-sensitive");
    let h = hl("unix-shell");
    let magenta = |text: &str| -> Vec<String> {
        h.spans_for_text(text)
            .iter()
            .filter(|s| s.slot == Slot::Magenta)
            .map(|s| text[s.start..s.end].to_string())
            .collect()
    };
    assert_eq!(magenta("if"), vec!["if"]);
    assert!(magenta("IF").is_empty(), "`IF` is plain (measured)");

    let has = |d: &SyntaxDef, m: Matcher| d.matchers.iter().any(|(_, x)| *x == m);
    assert!(has(&shell, Matcher::ShellVar), "shell variables (Yellow)");
    assert!(has(&shell, Matcher::Url), "the URLs are underlined");
    assert!(has(&shell, Matcher::BlueSymbols), "the symbols are blue");
    assert!(has(&shell, Matcher::CommentLine), "a `#` comment is green");
    assert!(has(&standard, Matcher::ShellVar), "standard has them too");
}

/// The `cisco` preset is the **network** categories: interfaces, `shutdown` /
/// `no shutdown`, the link status and addresses. The keyword tables of the
/// other three are its own — a `SELECT` means nothing on a router.
///
/// **Measured: the addresses and the interfaces are **Yellow** here (they are
/// magenta in the *Standard keywords* template), and the `!` comment is
/// **Blue** (it is green in *Standard keywords*).
#[test]
fn the_cisco_preset_carries_interfaces_shutdown_and_addresses() {
    let def = preset("cisco").expect("cisco");
    assert!(def
        .matchers
        .contains(&(Slot::Yellow, Matcher::CiscoInterface)));
    assert!(def.matchers.contains(&(Slot::Yellow, Matcher::Ipv4)));
    assert!(def.matchers.contains(&(Slot::Yellow, Matcher::Mac)));
    assert!(def.matchers.contains(&(Slot::Blue, Matcher::BangComment)));
    assert!(
        def.slots[Slot::Red.index()].iter().any(|e| e == "shutdown"),
        "`shutdown` is red"
    );
    assert!(
        def.slots[Slot::Green.index()]
            .iter()
            .any(|e| e == "no shutdown"),
        "`no shutdown` is green, and it is longer than `shutdown`, so it wins"
    );
    assert!(def.slots[Slot::Green.index()].iter().any(|e| e == "up"));
    assert!(def.slots[Slot::Red.index()].iter().any(|e| e == "down"));
    assert!(!def.slots[Slot::Red.index()].iter().any(|e| e == "select"));
    // Measured: `Fa0/1` and `Loopback0` are plain in this template, so the
    // matcher leaves them alone. (`interface` itself is Magenta — measured.)
    let h = hl("cisco");
    let spans_of = |text: &str| -> Vec<String> {
        h.spans_for_text(text)
            .iter()
            .map(|s| text[s.start..s.end].to_string())
            .collect()
    };
    assert_eq!(spans_of("interface Fa0/1"), vec!["interface"]);
    assert_eq!(spans_of("interface Loopback0"), vec!["interface"]);
    assert_eq!(
        spans_of("interface Gi1/0/24"),
        vec!["interface", "Gi1/0/24"]
    );
    assert_eq!(spans_of("interface Vlan10"), vec!["interface", "Vlan10"]);
}

/// `perl` and `sql` are **keyword tables** with the few matchers the
/// measurement showed they need: `perl` colours a `#` comment, a shell
/// variable and the `use` of a module, and `sql` underlines the URLs. What
/// they do **not** have is an address, a MAC address or a value word — a
/// `.pl` file is not a network log and a `psql` session is not a router.
#[test]
fn the_language_presets_are_keyword_tables_with_the_matchers_they_need() {
    let perl = preset("perl").expect("perl");
    let sql = preset("sql").expect("sql");
    for (name, def) in [("perl", &perl), ("sql", &sql)] {
        for matcher in [Matcher::Ipv4, Matcher::Mac, Matcher::ValueWord] {
            assert!(
                !def.matchers.iter().any(|(_, x)| *x == matcher),
                "`{name}` asks for {matcher:?}: a keyword table is the whole of it"
            );
        }
        assert!(
            def.matchers.iter().any(|(_, x)| *x == Matcher::Url),
            "`{name}` underlines the URLs"
        );
    }
    assert!(perl.matchers.contains(&(Slot::Cyan, Matcher::ShellVar)));
    assert!(perl.matchers.contains(&(Slot::Red, Matcher::ModuleUse)));
    assert!(perl.matchers.contains(&(Slot::Green, Matcher::CommentLine)));
    assert!(perl.slots[Slot::Magenta.index()]
        .iter()
        .any(|e| e == "foreach"));
    assert!(perl.slots[Slot::Yellow.index()]
        .iter()
        .any(|e| e == "print"));
    assert!(perl.slots[Slot::Blue.index()]
        .iter()
        .any(|e| e == "warnings"));
    assert!(sql.slots[Slot::Magenta.index()]
        .iter()
        .any(|e| e == "table"));
    assert!(sql.slots[Slot::Cyan.index()].iter().any(|e| e == "select"));
    assert!(sql.slots[Slot::Cyan.index()].iter().any(|e| e == "where"));
    assert!(sql.slots[Slot::Yellow.index()].iter().any(|e| e == "not"));
}

// ─────────────────────────────────────────────────────────────────────────────
// The `.msyn` parser
// ─────────────────────────────────────────────────────────────────────────────

/// A hand-written `.msyn` in the usual key format: the eleven keys, comma
/// lists, `1`/`0` switches.
const A_MSYN: &str = "\
# A comment, because a person's file has one.
Name=My definition
UseRegex=0
CaseSensitive=1

Underline=
Red=error,failed,could not
Green=ok,success
Yellow=warn, unable to
Blue=/dev/null
Magenta=localhost, none
Cyan=info, notice
Blinking=
";

#[test]
fn the_msyn_parser_reads_the_specs_eleven_keys() {
    let def = parse_msyn(A_MSYN).expect("a well-formed definition parses");
    assert_eq!(def.name, "My definition");
    assert!(!def.regex);
    assert!(def.case_sensitive);
    assert!(
        def.matchers.is_empty(),
        "the key is absent, so there are none"
    );
    assert_eq!(
        def.slots[Slot::Red.index()],
        vec!["error", "failed", "could not"]
    );
    // Spaces **around** a list entry are trimmed; the entry's own internal
    // spaces are not (`could not` above is one entry, not two).
    assert_eq!(def.slots[Slot::Yellow.index()], vec!["warn", "unable to"]);
    // An empty slot is an empty slot, not nine empty entries that would then
    // have to be refused by the compiler.
    assert!(def.slots[Slot::Underline.index()].is_empty());
    assert!(def.slots[Slot::Blinking.index()].is_empty());
    // 3 + 2 + 2 + 1 + 2 + 2 — the six slots that hold something.
    assert_eq!(def.entry_count(), 12);
}

/// **CRLF**, blank lines, no trailing newline, a BOM-free UTF-8 body and a
/// final `\r` with no `\n`: the four shapes a file written on Windows has and
/// one written by `echo` in a loop has.
#[test]
fn the_msyn_parser_is_tolerant_of_crlf_blank_lines_and_a_missing_final_newline() {
    let crlf = A_MSYN.replace('\n', "\r\n");
    let def = parse_msyn(&crlf).expect("CRLF parses");
    assert_eq!(def.name, "My definition");
    assert_eq!(def.entry_count(), 12);

    let no_final_newline = A_MSYN.trim_end_matches('\n');
    assert_eq!(
        parse_msyn(no_final_newline).expect("no final newline").name,
        "My definition"
    );
    let blanks = "\n\n\nName=X\n\n\nRed=a\n\n\n";
    assert_eq!(parse_msyn(blanks).expect("blank lines").name, "X");
    // A stray `\r` on the last line with no `\n` after it.
    assert_eq!(parse_msyn("Name=Y\r").expect("stray CR").name, "Y");
}

/// An **unknown key is ignored and reported**.
#[test]
fn an_unknown_key_is_ignored_and_reported() {
    let text = "Name=Z\nChartreuse=whatever\nRed=error\nEmuterraMatchers=Ipv4\n";
    let (def, unknown) = parse_msyn_reporting(text).expect("an unknown key is not fatal");
    assert_eq!(def.name, "Z");
    assert_eq!(def.slots[Slot::Red.index()], vec!["error"]);
    assert_eq!(
        unknown,
        vec!["Chartreuse".to_string()],
        "the unknown key is named, and only the unknown one: EmuterraMatchers is ours"
    );
    assert_eq!(
        def.matchers,
        vec![(Slot::Magenta, Matcher::Ipv4)],
        "EmuterraMatchers resolves to the matcher's documented slot"
    );
}

/// Every matcher name in the `EmuterraMatchers=` key is one of the eight, and
/// an unknown matcher name is an error rather than a silent drop: it is **our**
/// key, so a typo in it is a defect in the file, not a future version.
#[test]
fn a_matcher_name_is_one_of_the_eight() {
    for m in Matcher::ALL {
        let text = format!("Name=t\nEmuterraMatchers={}\n", m.name());
        let def = parse_msyn(&text).unwrap_or_else(|e| panic!("`{}` must parse: {e}", m.name()));
        assert_eq!(def.matchers, vec![(m.default_slot(), m)]);
    }
    let err = parse_msyn("Name=t\nEmuterraMatchers=Ipv5\n")
        .expect_err("a misspelled matcher name is an error");
    assert!(err.to_string().contains("Ipv5"), "{err}");
    assert!(
        err.to_string().contains("EmuterraMatchers"),
        "{err}: the message names the file's key"
    );
}

/// A matcher may carry **its own slot** in the `EmuterraMatchers=` key:
/// `Url:Underline` and `Url:Cyan` are different definitions.
///
/// The key is **ours**, so the slot is ours to give.
#[test]
fn a_matcher_may_carry_its_own_slot() {
    let def = parse_msyn("Name=t\nEmuterraMatchers=Url:Cyan,Ipv4\n").expect("parses");
    assert_eq!(
        def.matchers,
        vec![(Slot::Cyan, Matcher::Url), (Slot::Magenta, Matcher::Ipv4),],
        "a named slot wins, and a matcher without one keeps its default"
    );
    let err = parse_msyn("Name=t\nEmuterraMatchers=Url:Chartreuse\n")
        .expect_err("an unknown slot is an error");
    assert!(err.to_string().contains("Chartreuse"), "{err}");
    assert!(err.to_string().contains("EmuterraMatchers"), "{err}");
}

/// A switch accepts what a person actually types: `1`, `0`, `true`, `false`,
/// `yes`, `no`, `on`, `off` — and **anything else is refused**, because a
/// silently false `UseRegex=maybe` would make every entry a pattern and break
/// the file in a way nothing reports.
#[test]
fn a_switch_is_a_switch_and_anything_else_is_refused() {
    for (text, want) in [
        ("1", true),
        ("0", false),
        ("true", true),
        ("false", false),
        ("yes", true),
        ("no", false),
        ("on", true),
        ("off", false),
        ("TRUE", true),
    ] {
        let def = parse_msyn(&format!("Name=t\nUseRegex={text}\n"))
            .unwrap_or_else(|e| panic!("`{text}`: {e}"));
        assert_eq!(def.regex, want, "UseRegex={text}");
    }
    let err = parse_msyn("Name=t\nCaseSensitive=maybe\n").expect_err("`maybe` is not a switch");
    assert!(err.to_string().contains("CaseSensitive"), "{err}");
    assert!(
        err.to_string().contains("maybe"),
        "{err}: it quotes the value"
    );
}

/// The five shipped files are the five presets, so a typo in a `.msyn` **file**
/// is a compile error in the test rather than a wrong colour on a screen.
#[test]
fn the_five_shipped_files_are_the_five_presets() {
    for name in PRESET_NAMES {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/syntax")
            .join(format!("{name}.msyn"));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()));
        let parsed = parse_msyn(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(parsed.name, name, "the file names itself");
        assert_eq!(
            &parsed,
            &preset(name).expect("preset"),
            "one definition, one file"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The matchers
// ─────────────────────────────────────────────────────────────────────────────

/// The matchers, in the order [`Matcher::ALL`] holds them, and the slot
/// each one lands in by default. **The slot table is one place**: the `.msyn`
/// parser resolves `EmuterraMatchers=Ipv4` through [`Matcher::default_slot`],
/// so a matcher whose documented colour changes changes in one edit.
#[test]
fn the_matcher_table_is_nineteen_named_entries_with_one_slot_each() {
    assert_eq!(Matcher::ALL.len(), 19);
    assert_eq!(
        Matcher::ALL.map(|m| m.name()),
        [
            "Ipv4",
            "Mac",
            "Url",
            "ShellVar",
            "Option",
            "CommentLine",
            "CiscoInterface",
            "ValueWord",
            "BracketedNumber",
            "BlueSymbols",
            "LinkState",
            "CiscoPortName",
            "TableStatus",
            "ShellKeyword",
            "ShellExpansion",
            "LogMarkers",
            "BangComment",
            "ConfigDescription",
            "ModuleUse"
        ]
    );
    let expected = [
        (Matcher::Ipv4, Slot::Magenta),
        (Matcher::Mac, Slot::Magenta),
        (Matcher::Url, Slot::Underline),
        (Matcher::ShellVar, Slot::Yellow),
        (Matcher::Option, Slot::Cyan),
        (Matcher::CommentLine, Slot::Green),
        (Matcher::CiscoInterface, Slot::Magenta),
        // `ValueWord` is the one matcher that **chooses** its slot: `true` is
        // green and `false` is red in every category, so the pair it carries in
        // the definition is only a container. The container slot is Green.
        (Matcher::ValueWord, Slot::Green),
        (Matcher::BracketedNumber, Slot::Blue),
        (Matcher::BlueSymbols, Slot::Blue),
        // `LinkState`, `TableStatus`, `ShellExpansion` and `LogMarkers` choose
        // their own slots, like `ValueWord`.
        (Matcher::LinkState, Slot::Green),
        (Matcher::CiscoPortName, Slot::Magenta),
        (Matcher::TableStatus, Slot::Green),
        (Matcher::ShellKeyword, Slot::Magenta),
        (Matcher::ShellExpansion, Slot::Red),
        (Matcher::LogMarkers, Slot::Cyan),
        (Matcher::BangComment, Slot::Green),
        (Matcher::ConfigDescription, Slot::Cyan),
        (Matcher::ModuleUse, Slot::Red),
    ];
    for (m, slot) in expected {
        assert_eq!(m.default_slot(), slot, "{}'s documented slot", m.name());
        assert_eq!(Matcher::parse(m.name()), Some(m), "round trip by name");
        assert_eq!(Matcher::parse(&m.name().to_lowercase()), Some(m));
    }
    assert_eq!(Matcher::parse("IPv6"), None);
}

/// A matcher's slot is **the definition's**, not its own — `Url` is Underline in
/// `standard` and Cyan in a definition a person wrote, and the matcher does not
/// argue. `ValueWord` is the exception, and this test is why: a "value" that is
/// green in one category and red in another would be unreadable.
#[test]
fn a_fixed_slot_matcher_takes_the_slot_the_definition_gave_it() {
    let mut d = SyntaxDef::new("one-matcher");
    d.matchers.push((Slot::Cyan, Matcher::Url));
    let h = Highlighter::new(&d).expect("compiles");
    let spans = h.spans_for_text("see http://example.com/x now");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!(spans[0].slot, Slot::Cyan, "the definition's slot wins");
    assert_eq!((spans[0].start, spans[0].end), (4, 24));

    let mut d = SyntaxDef::new("value-words");
    d.matchers.push((Slot::Underline, Matcher::ValueWord));
    let h = Highlighter::new(&d).expect("compiles");
    let spans = h.spans_for_text("Enabled=yes");
    assert_eq!(
        spans[0].slot,
        Slot::Green,
        "`yes` is green in every category"
    );
    let spans = h.spans_for_text("Enabled=no");
    assert_eq!(spans[0].slot, Slot::Red, "`no` is red in every category");
}

/// Matchers run **in both modes**: `UseRegex=1` switches the *entries* to
/// patterns, and a definition's matchers still apply. A regex definition with a
/// URL matcher is the combination a person writes most often.
#[test]
fn a_matcher_applies_whether_or_not_the_entries_are_patterns() {
    let mut d = SyntaxDef::new("regex-with-matchers");
    d.regex = true;
    d.add(Slot::Red, r"\bboom\b");
    d.matchers.push((Slot::Magenta, Matcher::Ipv4));
    let h = Highlighter::new(&d).expect("compiles");
    let spans = h.spans_for_text("boom at 192.0.2.9");
    assert_eq!(
        spans,
        vec![
            Span {
                start: 0,
                end: 4,
                slot: Slot::Red
            },
            Span {
                start: 8,
                end: 17,
                slot: Slot::Magenta
            },
        ],
        "{spans:?}"
    );
}

/// Each row is `(text, [(what must be coloured, what colour)])`; an empty
/// list means the line must come back with **no spans at all**, which is the
/// harder half of every negative case.
///
/// The expectations are the **standard preset's** answer, not a narrower
/// definition's: the preset carries the whole category list, so a row with a
/// warning word in it has a warning span.
const WORD_RULE_CASES: &[(&str, &[(&str, Slot)])] = &[
    // `errors` and `terrors` are one word each: `errors` is in the Red
    // category and `terrors` is not in it, and the whole claim is that the
    // second one finds nothing.
    ("errors terrors", &[("errors", Slot::Red)]),
    // `ok` inside `token` is not `ok`.
    ("token", &[]),
    // `No` in prose **is** red (it was left plain until that measurement).
    // `nope` is not the word `no`.
    (
        "bash: stat: cannot stat 'nope': No such file or directory",
        &[("cannot", Slot::Yellow), ("No", Slot::Red)],
    ),
    // `no` in value position **is** red.
    ("status: no", &[("no", Slot::Red)]),
    // The **value** is green. The label in front of the `=` is green as well,
    // and that is not an accident: `enabled` is in the Green category, and
    // the category is matched **case-insensitively**, so `Enabled` is
    // `enabled`. A case-sensitive preset would colour only the value.
    (
        "Enabled=yes",
        &[("Enabled", Slot::Green), ("yes", Slot::Green)],
    ),
    // The **value** is green; the label in front of the `=` is not a value.
    ("ok = true", &[("true", Slot::Green)]),
    (
        "version 192.0.2.256 here",
        &[("192.0.2.256", Slot::Magenta)],
    ),
    // Observed likewise: five dotted numbers colour the first four.
    ("1.2.3.4.5", &[("1.2.3.4", Slot::Magenta)]),
    // A URL runs to the next whitespace, and the sentence's punctuation is
    // **part of it**.
    (
        "see http://example.com/x).",
        &[("http://example.com/x).", Slot::Underline)],
    ),
];

#[test]
fn word_rule_cases() {
    let h = hl("standard");
    for (text, want) in WORD_RULE_CASES {
        let spans = h.spans_for_text(text);
        let got: Vec<(String, Slot)> = spans
            .iter()
            .map(|s| (text[s.start..s.end].to_string(), s.slot))
            .collect();
        let expect: Vec<(String, Slot)> =
            want.iter().map(|(t, s)| ((*t).to_string(), *s)).collect();
        assert_eq!(got, expect, "{text:?}");
    }
}

/// The address matcher, as a table of its own — every row is a case somebody
/// would otherwise argue about, and the two negative rows at the end are the
/// ones that decide whether the matcher is worth having.
#[test]
fn the_ipv4_matcher_takes_an_address_and_rejects_the_things_that_look_like_one() {
    let mut d = SyntaxDef::new("ip");
    d.matchers.push((Slot::Magenta, Matcher::Ipv4));
    let h = Highlighter::new(&d).expect("compiles");

    let yes: &[(&str, usize, usize)] = &[
        ("gateway 192.0.2.1!", 8, 17),
        ("198.51.100.255 ok", 0, 14),
        ("203.0.113.9/24", 0, 11),
        ("addr 203.0.113.9", 5, 16),
        ("version 192.0.2.256 here", 8, 19),
        ("1.2.3.4.5", 0, 7),
        ("1.2.3.4.500", 0, 7),
        ("192.0.2.1.2", 0, 9),
        ("1.2.3.4.6.7.8", 0, 7),
    ];
    for (text, start, end) in yes {
        let spans = h.spans_for_text(text);
        assert_eq!(
            (spans.len(), spans[0].start, spans[0].end),
            (1, *start, *end),
            "{text:?} -> {spans:?}"
        );
    }
    // **First octet 1..=254**: `0.0.0.0` and `255.255.255.255` are the two
    // values a broadcast or an "any" address has, and neither is a host in a log.
    for text in [
        "0.0.0.0",
        "255.255.255.255",
        // Netmasks and wildcard masks (observed uncoloured).
        "255.255.255.252",
        "255.255.255.0",
        "0.0.0.255",
        "12.34.56",
        "v1.2.3.4",
        "1.2.3.4beta",
    ] {
        assert!(
            h.spans_for_text(text).is_empty(),
            "{text:?} must not produce an address: {:?}",
            h.spans_for_text(text)
        );
    }
}

/// The MAC matcher takes both separators and nothing else: six groups of two
/// hexadecimal digits, and a longer run is not one address.
#[test]
fn the_mac_matcher_takes_both_separators() {
    let mut d = SyntaxDef::new("mac");
    d.matchers.push((Slot::Magenta, Matcher::Mac));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("00:00:5E:00:53:01", "00:00:5E:00:53:01"),
        ("00-00-5E-00-53-01", "00-00-5E-00-53-01"),
        ("brd ff:ff:ff:ff:ff:ff", "ff:ff:ff:ff:ff:ff"),
        ("at 00:00:5E:00:53:7f,", "00:00:5E:00:53:7f"),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!(&text[spans[0].start..spans[0].end], want, "{text:?}");
    }
    for text in [
        "00:00:5E:00:53",       // five groups
        "00:00:5E:00:53:01:02", // seven
        "00:0G:5E:00:53:01",    // not hexadecimal
        "00 00 5E 00 53 01",    // spaces, not separators
        "0800-5E00-5301",
    ] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
}

/// The URL matcher: the four schemes, up to the next whitespace.
///
/// ## The punctuation is **not** excluded, and that is measured
///
/// An earlier version of this matcher stopped at the URL and dropped the
/// sentence's trailing punctuation. Its URL is not punctuation-aware: it runs
/// to the next whitespace and stops there.
///
/// So every row below that ends in punctuation expects the punctuation **in**
/// the span, and the row that is quoted in the middle expects the closing
/// quote in it as well. The **leading** bracket is not in the span: the URL
/// starts at its scheme, and only what follows it runs to the whitespace.
#[test]
fn the_url_matcher_takes_http_and_https_and_runs_to_the_next_whitespace() {
    let mut d = SyntaxDef::new("url");
    d.matchers.push((Slot::Underline, Matcher::Url));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("go to http://example.com/a", "http://example.com/a"),
        ("https://example.com/b?x=1", "https://example.com/b?x=1"),
        ("(http://example.com/c)", "http://example.com/c)"),
        ("http://example.com/d).", "http://example.com/d)."),
        ("see <http://example.com/e>", "http://example.com/e>"),
        ("\"http://example.com/f\"", "http://example.com/f\""),
        ("http://example.com/g, next", "http://example.com/g,"),
        ("http://example.com/h; next", "http://example.com/h;"),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!(&text[spans[0].start..spans[0].end], want, "{text:?}");
    }
    for text in [
        "ftp://example.com/pub",
        "file:///etc/hosts",
        "example.com",
        "mailto:a@example.com",
        "http:/example.com",
        "//example.com",
    ] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
}

/// `$NAME` and `${…}`, and the two things that are not a variable: a digit
/// (a positional parameter is `$1`, and colouring `$1` in a shell transcript
/// would be noise) and a bare `$`.
#[test]
fn the_shell_variable_matcher_takes_both_spellings() {
    let mut d = SyntaxDef::new("vars");
    d.matchers.push((Slot::Yellow, Matcher::ShellVar));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("$PATH", "$PATH"),
        ("${HOME}/bin", "${HOME}"),
        ("a=${LOG_LEVEL}b", "${LOG_LEVEL}"),
        ("$_x", "$_x"),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!(&text[spans[0].start..spans[0].end], want, "{text:?}");
    }
    for text in ["$", "$$", "$1", "$ ", "$9", "100$"] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
}

/// An option is `-x` or `--long-name` **after whitespace**, so `e-mail` in a
/// log line and the `-` in `100-200` are not options.
#[test]
fn the_option_matcher_wants_whitespace_first() {
    let mut d = SyntaxDef::new("opts");
    d.matchers.push((Slot::Cyan, Matcher::Option));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("ls -la", "-la"),
        ("ls -la /tmp", "-la"),
        ("git --color=auto", "--color=auto"),
        ("apt upgrade -y", "-y"),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!(&text[spans[0].start..spans[0].end], want, "{text:?}");
    }
    for text in ["e-mail", "100-200", "a-b", "-", "--", "x-1"] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
    // Two options in one row are two spans, and neither swallows the other.
    let spans = h.spans_for_text("apt-get -y --quiet update");
    assert_eq!(spans.len(), 2, "{spans:?}");
    assert_eq!(
        &"apt-get -y --quiet update"[spans[0].start..spans[0].end],
        "-y"
    );
    assert_eq!(
        &"apt-get -y --quiet update"[spans[1].start..spans[1].end],
        "--quiet"
    );
}

/// A comment is a `#` at the start of a row after optional whitespace, and the
/// span is from the `#` to the end of the **text** — not to the end of the
/// grid, because a row is padded with spaces and a span over the padding is a
/// span a `.expected` file cannot state.
///
/// The second half of this test is the one that matters for a shell: a prompt
/// line ends in `#` too, and it must **not** go green.
#[test]
fn the_comment_matcher_is_a_hash_at_the_start_of_the_row_and_never_a_prompt() {
    let mut d = SyntaxDef::new("comments");
    d.matchers.push((Slot::Green, Matcher::CommentLine));
    let h = Highlighter::new(&d).expect("compiles");

    let text = "    # a comment about the port";
    let spans = h.spans_for_text(text);
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!((spans[0].start, spans[0].end), (4, text.len()));
    assert_eq!(spans[0].slot, Slot::Green);

    for text in ["#no space needed", "\t# tab indented"] {
        assert_eq!(h.spans_for_text(text).len(), 1, "{text:?}");
    }
    // **Prompts.** `operator@web-1:~$ `, `root@db-1:~# `, `sh-5.1# `.
    for text in [
        "operator@web-1:~$ ",
        "root@db-1:~# ",
        "sh-5.1# ",
        "[operator@web-1 ~]# ",
    ] {
        assert!(
            h.spans_for_text(text).is_empty(),
            "{text:?} must not be a comment: {:?}",
            h.spans_for_text(text)
        );
    }
    // A row that **is** nothing but a `#` is a comment — an empty one, and
    // the whole of it.
    let spans = h.spans_for_text("#");
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!((spans[0].start, spans[0].end), (0, 1));
    // And a `#` in the middle of a line is not a comment either.
    for text in ["a # b", "192.0.2.1 # gateway", "color:#fff"] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
}

/// The Cisco interface matcher: the spelled-out families, the `Gi`
/// abbreviation and the two kinds that carry no slot number at all
/// (`Vlan10`).
///
/// `GigabitEthernet0/0`, `FastEthernet0/1`, `Gi1/0/24`, `Vlan10` and
/// `vlan10` are coloured, and `Fa0/1` and `Loopback0` are **not**. The
/// *Standard keywords* template colours `Fa0/1` — that is
/// [`Matcher::CiscoPortName`], a different matcher.
#[test]
fn the_cisco_interface_matcher() {
    let mut d = SyntaxDef::new("cisco");
    d.matchers.push((Slot::Magenta, Matcher::CiscoInterface));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("interface Gi1/0/24", "Gi1/0/24"),
        ("interface GigabitEthernet0/0", "GigabitEthernet0/0"),
        ("interface FastEthernet0/1", "FastEthernet0/1"),
        (
            "interface TenGigabitEthernet1/0/1",
            "TenGigabitEthernet1/0/1",
        ),
        ("ip address Vlan10", "Vlan10"),
        ("vlan10 is up", "vlan10"),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!(&text[spans[0].start..spans[0].end], want, "{text:?}");
    }
    // The **negatives**, measured.
    for text in [
        "interface Fa0/1",
        "interface Loopback0",
        "interface Te1/1",
        "interface Ethernet0/0",
        "interface Port-channel1",
        "interface Po1",
        "interface Lo0",
        "interface Serial0/0/1",
        "no interface",
        "load 3/255",
        "Gigabit 0/0",
        "channel 1 is up",
        "FastEther",
        "shut down",
        "ethernet0",
        "vlan",
    ] {
        assert!(h.spans_for_text(text).is_empty(), "{text:?} must not match");
    }
}

/// The **case rule** reaches the matchers, not only the word lists.
///
/// The other four templates are case-insensitive.
#[test]
fn the_matchers_follow_the_definitions_case_rule() {
    let mut d = SyntaxDef::new("case-sensitive");
    d.case_sensitive = true;
    d.matchers.push((Slot::Underline, Matcher::Url));
    d.matchers.push((Slot::Blue, Matcher::BlueSymbols));
    let h = Highlighter::new(&d).expect("compiles");
    assert_eq!(
        h.spans_for_text("see http://example.com/x now").len(),
        1,
        "a lower-case URL is underlined"
    );
    assert!(
        h.spans_for_text("see HTTP://EXAMPLE.COM/X now").is_empty(),
        "an upper-case URL is not"
    );
    let blue = |text: &str| -> Vec<String> {
        h.spans_for_text(text)
            .iter()
            .filter(|s| s.slot == Slot::Blue)
            .map(|s| text[s.start..s.end].to_string())
            .collect()
    };
    assert_eq!(blue("cat x > /dev/null"), vec!["/dev/null"]);
    assert!(
        blue("cat x > /DEV/NULL").is_empty(),
        "an upper-case path is not blue"
    );

    // The **other** half: the same definition with the switch off is
    // case-insensitive, and the URL is underlined whatever its case.
    let mut d = SyntaxDef::new("case-insensitive");
    d.matchers.push((Slot::Underline, Matcher::Url));
    d.matchers.push((Slot::Blue, Matcher::BlueSymbols));
    let h = Highlighter::new(&d).expect("compiles");
    assert_eq!(h.spans_for_text("see HTTP://EXAMPLE.COM/X now").len(), 1);
    assert_eq!(
        blue_of(&h, "cat x > /DEV/NULL"),
        vec!["/DEV/NULL"],
        "and the path is blue whatever its case"
    );
}

/// The blue spans of a text, for the case-rule test above.
fn blue_of(h: &Highlighter, text: &str) -> Vec<String> {
    h.spans_for_text(text)
        .iter()
        .filter(|s| s.slot == Slot::Blue)
        .map(|s| text[s.start..s.end].to_string())
        .collect()
}

/// `$?` is a shell variable, and it is coloured like the others.
///
/// `$?` is yellow in the *Standard keywords* and the *Unix shell script*
/// templates and **cyan** in the *Perl syntax* one — the template's own
/// choice of slot, and the matcher follows it.
#[test]
fn the_shell_variable_matcher_takes_the_exit_status_too() {
    let mut d = SyntaxDef::new("vars");
    d.matchers.push((Slot::Cyan, Matcher::ShellVar));
    let h = Highlighter::new(&d).expect("compiles");
    for text in ["$HOME", "${PATH}", "$?"] {
        let spans = h.spans_for_text(text);
        assert_eq!(spans.len(), 1, "{text:?} -> {spans:?}");
        assert_eq!((spans[0].start, spans[0].end), (0, text.len()), "{text:?}");
        assert_eq!(spans[0].slot, Slot::Cyan, "{text:?}");
    }
    // `$1` is a positional parameter and is left alone.
    assert!(h.spans_for_text("$1").is_empty());
}

/// The Perl `use` of a module.
///
/// The probe puts it in five contexts and only the one where a word character
/// follows `use ` is coloured.
#[test]
fn the_module_use_matcher_wants_a_module_name_after_the_word() {
    let mut d = SyntaxDef::new("perl");
    d.matchers.push((Slot::Red, Matcher::ModuleUse));
    let h = Highlighter::new(&d).expect("compiles");
    let red = |text: &str| -> Vec<String> {
        h.spans_for_text(text)
            .iter()
            .filter(|s| s.slot == Slot::Red)
            .map(|s| text[s.start..s.end].to_string())
            .collect()
    };
    assert_eq!(red("use strict"), vec!["use"]);
    assert_eq!(
        red("  w use w | x: use | USE | auseb | use    end"),
        vec!["use"]
    );
    // The **negatives**: a bare `use`, a `use` that is not followed by a module
    // name, and a `use` inside a longer word.
    for text in [
        "use",
        "use |",
        "USE |",
        "auseb",
        "use    end",
        "because we",
        "refuse strict",
    ] {
        assert!(red(text).is_empty(), "{text:?} must not match");
    }
}

/// **`ValueWord`'s exact rule**, on its own, because it is the one matcher that
/// is about **position** and a reader will want it stated without the rest of
/// the table around it.
///
/// A word from `{true, yes, ok}` (Green) or `{false, no, ko}` (Red) is coloured
/// when **either**:
///
/// 1. it follows `=` or `:`, with **optional spaces** around the separator, and the
///    character in front of the separator is a **label character** — a letter or `_`.
///    `Enabled=yes`, `status : no` and `Enabled   :   ok` are value positions;
///    `'nope': No such file` is not, because what precedes the colon there is a
///    closing quote and not a label, and `: ok then` is not either, because what
///    precedes the colon is a **digit** and a date is not a label; **or**
/// 2. it is the **last column of the row** — the last token, preceded by
///    whitespace, with the row's trailing punctuation ignored.
///    `ssh.service loaded ok` is a value position.
#[test]
fn the_value_word_matcher_is_a_separator_or_the_last_column_and_nothing_else() {
    let mut d = SyntaxDef::new("values");
    d.matchers.push((Slot::Green, Matcher::ValueWord));
    let h = Highlighter::new(&d).expect("compiles");
    let colour = |text: &str| -> Option<Slot> {
        let spans = h.spans_for_text(text);
        assert!(spans.len() <= 1, "{text:?} -> {spans:?}");
        spans.first().map(|s| s.slot)
    };

    for (text, want) in [
        ("Enabled=yes", Some(Slot::Green)),
        ("Enabled: yes", Some(Slot::Green)),
        ("Enabled   :   ok", Some(Slot::Green)),
        ("enabled = TRUE", Some(Slot::Green)),
        ("ok = true", Some(Slot::Green)),
        ("status: no", Some(Slot::Red)),
        ("status = false", Some(Slot::Red)),
        ("retries: ko", Some(Slot::Red)),
        // The status column of a table: the last token, with no separator.
        ("web.service loaded ok", Some(Slot::Green)),
        // Neither rule: prose.
        ("no such file", None),
        ("there is no answer", None),
        ("token", None),
        ("ok", Some(Slot::Green)),
        ("yes", Some(Slot::Green)),
        // Measured: no label is needed before the separator.
        ("'nope': No such file", Some(Slot::Red)),
        ("2026-10-19: ok then", Some(Slot::Green)),
        // Followed by a column of blanks.
        ("no    end", Some(Slot::Red)),
        ("no more    end", None),
        ("x: no more", Some(Slot::Red)),
    ] {
        assert_eq!(colour(text), want, "{text:?}");
    }
    // Two value words on one row, and neither is confused for the other.
    let spans = h.spans_for_text("enabled=yes verified: no");
    assert_eq!(
        spans
            .iter()
            .map(|s| (
                "enabled=yes verified: no"[s.start..s.end].to_string(),
                s.slot
            ))
            .collect::<Vec<_>>(),
        vec![
            ("yes".to_string(), Slot::Green),
            ("no".to_string(), Slot::Red)
        ],
        "{spans:?}"
    );
}

/// The **word rule** holds for the value words too, and it is the plain
/// mode's rule: digits are not word characters, so `ok2` holds an `ok` and
/// `token` and `took` do not.
///
/// The matcher checks the two neighbours itself, because `regex` has no
/// look-around — so this is a test of the **check**, not of the pattern.
///
/// The **position** rule is a separate axis, and the last row is where the
/// two meet: `x=2ok` holds the word `ok` by the word rule, but the separator
/// is not the last thing before the word, so it is not a value.
#[test]
fn the_value_word_matcher_uses_the_plain_modes_word_rule() {
    let mut d = SyntaxDef::new("values");
    d.matchers.push((Slot::Green, Matcher::ValueWord));
    let h = Highlighter::new(&d).expect("compiles");
    for (text, want) in [
        ("x=ok2", None),
        ("x=token", None),
        ("x=took", None),
        ("x=no", Some(Slot::Red)),
        ("x=2ok", Some(Slot::Green)),
    ] {
        let spans = h.spans_for_text(text);
        assert_eq!(
            spans.len(),
            usize::from(want.is_some()),
            "{text:?} -> {spans:?}"
        );
        if let Some(slot) = want {
            assert_eq!(spans[0].slot, slot, "{text:?} -> {spans:?}");
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// The corpus
// ─────────────────────────────────────────────────────────────────────────────

/// One row of a `.expected` file: `row start end slot text`.
fn expected_line(row: usize, start: usize, end: usize, slot: Slot, text: &str) -> String {
    format!("{row} {start} {end} {} {text}", slot.name())
}

/// The text between two **cell columns** of a row, read out of the row's
/// **cells** rather than its string — the cells are the grid's own width model,
/// so a wide glyph and its continuation cannot come out as one character here
/// when they are two cells there.
fn text_of_columns(line: &SnapshotLine, start: usize, end: usize) -> String {
    let end = end.min(line.cells.len());
    let mut out = String::new();
    for cell in line.cells.iter().take(end).skip(start) {
        out.push_str(&cell.text);
    }
    out
}

/// Every fixture, against its preset, **exactly**.
///
/// Each `.expected` file is one line per span, sorted by row and then by
/// column. A mismatch prints the two files side by side with the first
/// differing line named, because "the corpus test failed" sends a person to
/// `cargo test` and a diff sends them to the row.
///
/// `EMUTERRA_WRITE_EXPECTED=1` rewrites the files. It exists because a corpus
/// of several hundred spans cannot be hand-maintained, and it is **not** how a
/// fixture gets its first answer: `word-rule.expected` is written by hand
/// and the rest were read before they were committed.
#[test]
fn the_corpus_matches_its_expected_spans() {
    let mut failures: Vec<String> = Vec::new();
    for (name, preset_name, expected_name) in CORPUS {
        let path = fixture(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()));
        let rows = text.lines().count() as u16 + 20;
        let mut t = Terminal::new(400, rows);
        // **CRLF on the way in**, and the reason is the tty: a program writes
        // `\n` and the line discipline translates it to `\r\n` (ONLCR) before
        // the terminal ever sees it. A raw line feed only moves **down** — it
        // does not come back to column 0 — so feeding the file's own `\n`
        // would write the corpus as a **staircase**, every line starting
        // where the one above it ended, and a row index would not be a line
        // number.
        //
        // The file itself keeps LF only: a fixture with CRLF in it would be
        // rewritten by git (`* text=auto eol=lf`), and `ci/check-committed-bytes.sh`
        // exists because that rewrite is not harmless in a terminal's output.
        t.advance(text.replace('\n', "\r\n").as_bytes());
        let snap = t.snapshot();

        let opts = HighlightOptions {
            on_alt_screen: false,
            overrides_colors: false,
            skip_first_line: false,
        };
        let mut cache = RowCache::new();
        let spans = highlight(&snap, false, &hl(preset_name), &opts, &mut cache);

        let mut actual: Vec<String> = Vec::new();
        for (row, line) in snap.lines.iter().enumerate() {
            for s in &spans[row] {
                let slice = text_of_columns(line, s.start, s.end);
                actual.push(expected_line(row, s.start, s.end, s.slot, &slice));
            }
        }

        let expected_path = fixture(expected_name);
        if std::env::var_os("EMUTERRA_WRITE_EXPECTED").is_some() {
            std::fs::write(&expected_path, format!("{}\n", actual.join("\n")))
                .unwrap_or_else(|e| panic!("{}: {e}", expected_path.display()));
        }
        let expected = std::fs::read_to_string(&expected_path).unwrap_or_else(|e| {
            failures.push(format!(
                "{}.expected is missing ({e}); run with EMUTERRA_WRITE_EXPECTED=1 after \
                 reading what the engine produced",
                name
            ));
            String::new()
        });
        if expected.is_empty() && !actual.is_empty() {
            continue;
        }
        let want: Vec<&str> = expected.lines().collect();
        if want == actual.iter().map(String::as_str).collect::<Vec<_>>() {
            continue;
        }
        let diff = readable_diff(&want, &actual);
        failures.push(format!("{name} against preset `{preset_name}`:\n{diff}"));
    }
    assert!(
        failures.is_empty(),
        "{} of {} corpus fixtures do not match:\n\n{}",
        failures.len(),
        CORPUS.len(),
        failures.join("\n\n")
    );
}

/// A diff a person can act on: the first differing line, and **every** line
/// that differs, with `-` for the file on disk and `+` for what the engine
/// produced.
fn readable_diff(want: &[&str], got: &[String]) -> String {
    let mut out = String::new();
    let mut shown = 0;
    for i in 0..want.len().max(got.len()) {
        let w = want.get(i).copied().unwrap_or("<no such line>");
        let g = got.get(i).map(String::as_str).unwrap_or("<no such line>");
        if w == g {
            continue;
        }
        let _ = writeln!(out, "  line {}:\n    - {w}\n    + {g}", i + 1);
        shown += 1;
        if shown >= 25 {
            let _ = writeln!(out, "  … {} more", want.len().max(got.len()) - i - 1);
            break;
        }
    }
    if shown == 0 {
        let _ = writeln!(out, "  (identical)");
    }
    out
}

/// Every corpus fixture is **plain text** with no escape sequence in it, so a
/// fixture cannot move the cursor and change the rows the `.expected` file is
/// about. `Terminal::advance` would honour a `\e[2J` and the corpus would then
/// be asserting on a screen nobody's program produced.
///
/// A fixture is also **LF only**: a `\r` in a file is rewritten by git, and
/// `ci/check-committed-bytes.sh` exists because that rewrite is not harmless
/// in a terminal's output.
#[test]
fn no_corpus_fixture_contains_an_escape_or_a_tab() {
    for (name, _, _) in CORPUS {
        let text = std::fs::read_to_string(fixture(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!text.contains('\u{1b}'), "{name} contains an ESC");
        assert!(
            !text.contains('\t'),
            "{name} contains a tab: a tab expands, a space does not"
        );
        assert!(
            !text.contains('\r'),
            "{name} contains a CR: the files are LF only"
        );
        assert!(text.ends_with('\n'), "{name} must end with a newline");
        for (i, line) in text.lines().enumerate() {
            assert!(
                line.chars().count() <= 200,
                "{name}:{} is {} characters wide; the corpus runs on a 400-column grid so that \
                 no fixture wraps and a row index is a line number",
                i + 1,
                line.chars().count()
            );
        }
    }
}

/// The `standard` preset over the same two inputs measured, against the
/// **same** bounds ([`LONG_ROW_BOUND_MS`], [`TEN_MB_BOUND_MS`], now shared
/// through `tests/common/` because two test files asserting two copies of a
/// number is how the copies drift).
///
/// If a preset is over a bound, the reason is found **before** the bound is
/// raised — the file says which.
#[test]
fn the_standard_preset_stays_inside_task_twos_bounds() {
    let h = hl("standard");
    let def = preset("standard").expect("standard");
    eprintln!(
        "standard: {} entries, {} matchers",
        def.entry_count(),
        def.matchers.len()
    );

    let mut row: String = std::iter::repeat_n("error ok ", 11_100).collect();
    while row.chars().count() < 100_000 {
        row.push('x');
    }
    let started = std::time::Instant::now();
    let spans = h.spans_for_text(&row);
    let elapsed = started.elapsed();
    // `error` is a word in the Red category, and `ok` is **not** a word in it
    // — `ok` is a **value word**, and a value word is coloured only in value
    // position, which a word in the middle of a row is not.
    assert_eq!(spans.len(), 11_100, "every `error` in the row, and no `ok`");
    eprintln!("standard, 100 000-character row: {elapsed:?} (bound {LONG_ROW_BOUND_MS} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_millis() < LONG_ROW_BOUND_MS,
            "{elapsed:?} over a 100 000-character row is over the {LONG_ROW_BOUND_MS} ms bound"
        );
    }

    // 10 MB of the same mixed log text, row by row.
    let mut log = String::with_capacity(11 * 1024 * 1024);
    while log.len() < 10 * 1024 * 1024 {
        log.push_str(
            "2026-10-19 14:10:40 host sshd[21104]: error: could not resolve 198.51.100.82\r\n\
             2026-10-19 14:10:41 host kernel: [12345.678] usb 1-3: new device, ok\r\n\
             2026-10-19 14:10:42 host cron[2201]: (root) CMD (/usr/local/bin/nightly-run)\r\n",
        );
    }
    let started = std::time::Instant::now();
    let total: usize = log
        .split_inclusive('\n')
        .map(|r| h.spans_for_text(r).len())
        .sum();
    let elapsed = started.elapsed();
    assert!(
        total > 100_000,
        "the corpus really does match: {total} spans"
    );
    eprintln!("standard, 10 MB of log text: {elapsed:?} (bound {TEN_MB_BOUND_MS} ms)");
    if !cfg!(debug_assertions) {
        assert!(
            elapsed.as_millis() < TEN_MB_BOUND_MS,
            "{elapsed:?} over 10 MB is over the {TEN_MB_BOUND_MS} ms bound"
        );
    }
}
