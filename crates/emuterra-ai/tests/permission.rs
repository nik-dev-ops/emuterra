//! The **permission model** — as tests.
//!
//! The gate is **one pure function**, so every rule here is a case of a table
//! and not an integration test: no network, no window, no host, no clock.
//!
//! The claims this file owns:
//!
//! - the **matrix** of three levels × thirteen tools, one assertion each;
//! - a tool in `ai.mcp.deny` is **refused** and **never asked about**;
//! - a host outside `ai.mcp.allow_hosts` is **refused**;
//! - `auto` is **off by default** and **warns at start-up**;
//! - `Execute` **asks under every level**;
//! - an `Ask` with **nobody to ask** is a **refusal**, not an `Allow` and not
//!   a hang.

use std::fs;

use emuterra_ai::command_rules::Verdict;
use emuterra_ai::permission::{
    decide, decide_target_verdict, decide_with_asker, exec_decision, host_override, AskAnswer,
    AskRequest, Asker, Decision, ExecDecision, Permission, PermissionSettings, ResolvedHost, Tool,
    ToolClass, AUTO_ALL_DESTRUCTIVE_WARNING, AUTO_ALL_WARNING, AUTO_SAFE_CLASSES, AUTO_WARNING,
    NO_ONE_TO_ASK, TOOL_CLASSES,
};
use emuterra_session::defaults;
use emuterra_session::settings::Settings;

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The **thirteen** tools, in order, with their
/// classes — **written out here**, so the test does not read the crate's
/// own table and call it a proof.
const TOOLS: &[(Tool, ToolClass)] = &[
    (Tool::ListSessions, ToolClass::Meta),
    (Tool::ListTunnels, ToolClass::Meta),
    (Tool::ListHosts, ToolClass::Read),
    (Tool::ReadOutput, ToolClass::Read),
    (Tool::SearchOutput, ToolClass::Read),
    (Tool::WaitOutput, ToolClass::Read),
    (Tool::ReadScreen, ToolClass::Read),
    (Tool::ListFiles, ToolClass::Read),
    (Tool::OpenSession, ToolClass::Change),
    (Tool::CloseSession, ToolClass::Change),
    (Tool::DownloadFile, ToolClass::Change),
    (Tool::UploadFile, ToolClass::Change),
    (Tool::ExplainOutput, ToolClass::Egress),
    (Tool::SendInput, ToolClass::Execute),
    (Tool::SendKey, ToolClass::Execute),
    (Tool::RunCommand, ToolClass::Execute),
    (Tool::RunInSession, ToolClass::Execute),
];

/// What the matrix expects — **written out**, one row per (level, tool).
///
/// The expectation is a table and not a second implementation of the rule:
/// an expectation built out of the rule is an expectation that cannot fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    Allow,
    Ask,
}

const MATRIX: &[(Permission, Tool, Expected)] = &[
    // ask — Meta is allowed; everything else asks.
    (Permission::Ask, Tool::ListSessions, Expected::Allow),
    (Permission::Ask, Tool::ListTunnels, Expected::Allow),
    (Permission::Ask, Tool::ListHosts, Expected::Ask),
    (Permission::Ask, Tool::ReadOutput, Expected::Ask),
    (Permission::Ask, Tool::SearchOutput, Expected::Ask),
    (Permission::Ask, Tool::WaitOutput, Expected::Ask),
    (Permission::Ask, Tool::ReadScreen, Expected::Ask),
    (Permission::Ask, Tool::ListFiles, Expected::Ask),
    (Permission::Ask, Tool::OpenSession, Expected::Ask),
    (Permission::Ask, Tool::CloseSession, Expected::Ask),
    (Permission::Ask, Tool::DownloadFile, Expected::Ask),
    (Permission::Ask, Tool::UploadFile, Expected::Ask),
    (Permission::Ask, Tool::ExplainOutput, Expected::Ask),
    (Permission::Ask, Tool::SendInput, Expected::Ask),
    (Permission::Ask, Tool::SendKey, Expected::Ask),
    (Permission::Ask, Tool::RunCommand, Expected::Ask),
    (Permission::Ask, Tool::RunInSession, Expected::Ask),
    // auto-safe — Meta and Read are allowed; the rest asks.
    (Permission::AutoSafe, Tool::ListSessions, Expected::Allow),
    (Permission::AutoSafe, Tool::ListTunnels, Expected::Allow),
    (Permission::AutoSafe, Tool::ListHosts, Expected::Allow),
    (Permission::AutoSafe, Tool::ReadOutput, Expected::Allow),
    (Permission::AutoSafe, Tool::SearchOutput, Expected::Allow),
    (Permission::AutoSafe, Tool::WaitOutput, Expected::Allow),
    (Permission::AutoSafe, Tool::ReadScreen, Expected::Allow),
    (Permission::AutoSafe, Tool::ListFiles, Expected::Allow),
    (Permission::AutoSafe, Tool::OpenSession, Expected::Ask),
    (Permission::AutoSafe, Tool::CloseSession, Expected::Ask),
    (Permission::AutoSafe, Tool::DownloadFile, Expected::Ask),
    (Permission::AutoSafe, Tool::UploadFile, Expected::Ask),
    (Permission::AutoSafe, Tool::ExplainOutput, Expected::Ask),
    (Permission::AutoSafe, Tool::SendInput, Expected::Ask),
    (Permission::AutoSafe, Tool::SendKey, Expected::Ask),
    (Permission::AutoSafe, Tool::RunCommand, Expected::Ask),
    (Permission::AutoSafe, Tool::RunInSession, Expected::Ask),
    // auto — everything but Execute is allowed; Execute asks.
    (Permission::Auto, Tool::ListSessions, Expected::Allow),
    (Permission::Auto, Tool::ListTunnels, Expected::Allow),
    (Permission::Auto, Tool::ListHosts, Expected::Allow),
    (Permission::Auto, Tool::ReadOutput, Expected::Allow),
    (Permission::Auto, Tool::SearchOutput, Expected::Allow),
    (Permission::Auto, Tool::WaitOutput, Expected::Allow),
    (Permission::Auto, Tool::ReadScreen, Expected::Allow),
    (Permission::Auto, Tool::ListFiles, Expected::Allow),
    (Permission::Auto, Tool::OpenSession, Expected::Allow),
    (Permission::Auto, Tool::CloseSession, Expected::Allow),
    (Permission::Auto, Tool::DownloadFile, Expected::Allow),
    (Permission::Auto, Tool::UploadFile, Expected::Allow),
    (Permission::Auto, Tool::ExplainOutput, Expected::Allow),
    (Permission::Auto, Tool::SendInput, Expected::Ask),
    (Permission::Auto, Tool::SendKey, Expected::Ask),
    (Permission::Auto, Tool::RunCommand, Expected::Ask),
    (Permission::Auto, Tool::RunInSession, Expected::Ask),
];

/// The settings of a person who wrote nothing — the schema's own defaults.
fn default_settings() -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    fs::write(&path, "").expect("an empty settings file");
    Settings::load(&path).expect("the empty file is a settings file")
}

/// The settings of a person who wrote the three keys.
fn settings_with(permission: &str, deny: &[&str], allow_hosts: &[&str]) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    let deny = deny
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let hosts = allow_hosts
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let text = format!(
        "ai.permission = \"{permission}\"\nai.mcp.deny = [{deny}]\nai.mcp.allow_hosts = [{hosts}]\n"
    );
    fs::write(&path, text).expect("the settings file");
    Settings::load(&path).expect("the file is a settings file")
}

/// An asker that **counts** how many times it was asked and answers with a
/// fixed answer.
///
/// The count is the instrument: a rule that cannot be counted is a claim.
struct RecordingAsker {
    answer: AskAnswer,
    asked: std::cell::RefCell<Vec<AskRequest>>,
}

impl RecordingAsker {
    fn new(answer: AskAnswer) -> RecordingAsker {
        RecordingAsker {
            answer,
            asked: std::cell::RefCell::new(Vec::new()),
        }
    }

    fn asked(&self) -> usize {
        self.asked.borrow().len()
    }
}

impl Asker for RecordingAsker {
    fn ask(&self, request: &AskRequest) -> AskAnswer {
        self.asked.borrow_mut().push(request.clone());
        self.answer
    }
}

// ---------------------------------------------------------------------------
// The matrix
// ---------------------------------------------------------------------------

/// The **matrix** of the level and the tool — one assertion for each of the
/// three levels × thirteen tools.
#[test]
fn the_matrix_of_permission_and_tool() {
    assert_eq!(
        MATRIX.len(),
        3 * TOOLS.len(),
        "the table covers the three older levels and every tool"
    );
    for (level, tool, expected) in MATRIX {
        let decision = decide(*level, *tool, None, &[], &[]);
        let want = match expected {
            Expected::Allow => Decision::Allow,
            Expected::Ask => Decision::Ask,
        };
        assert_eq!(
            decision,
            want,
            "the level {} and the tool {}",
            level.as_str(),
            tool.name()
        );
    }
}

/// The table of the crate and the table of the test are the **same** table.
#[test]
fn the_class_of_every_tool_is_the_one_the_spec_names() {
    assert_eq!(
        TOOL_CLASSES.len(),
        TOOLS.len(),
        "the crate's table holds the same number of tools"
    );
    for (tool, class) in TOOLS {
        assert_eq!(tool.class(), *class, "the class of {}", tool.name());
    }
}

/// The **names** of the thirteen tools are the ones the design names.
#[test]
fn the_tools_are_the_ones_the_spec_names() {
    let names: Vec<&str> = TOOLS.iter().map(|(tool, _)| tool.name()).collect();
    assert_eq!(
        names,
        vec![
            "list_sessions",
            "list_tunnels",
            "list_hosts",
            "read_output",
            "search_output",
            "wait_output",
            "read_screen",
            "list_files",
            "open_session",
            "close_session",
            "download_file",
            "upload_file",
            "explain_output",
            "send_input",
            "send_key",
            "run_command",
            "run_in_session",
        ]
    );
    for (tool, _) in TOOLS {
        assert_eq!(
            Tool::from_name(tool.name()),
            Some(*tool),
            "the tool of the name {}",
            tool.name()
        );
    }
    assert_eq!(
        Tool::from_name("no_such_tool"),
        None,
        "a name this build does not know is not a tool"
    );
}

// ---------------------------------------------------------------------------
// The deny rule
// ---------------------------------------------------------------------------

/// A tool in `ai.mcp.deny` is **refused** — and it is **never asked about**.
///
/// The second half is the rule: a question about a tool the person has
/// turned off is a question about something that cannot happen, and a
/// question that a client can answer for itself is not a question.
#[test]
fn a_denied_tool_is_refused_and_not_asked() {
    let deny = vec!["send_input".to_string()];
    let asker = RecordingAsker::new(AskAnswer::Allow);

    let decision = decide(Permission::Ask, Tool::SendInput, None, &deny, &[]);
    assert!(
        decision.is_refusal(),
        "a denied tool is refused, and not asked about: {decision:?}"
    );
    let reason = decision.reason().expect("a refusal carries a reason");
    assert!(
        reason.contains("send_input") && reason.contains("ai.mcp.deny"),
        "the reason names the tool and the key: {reason}"
    );

    // And with a person there to answer, the question is still not put.
    let decision = decide_with_asker(
        Permission::Ask,
        Tool::SendInput,
        None,
        &deny,
        &[],
        Some(&asker),
    );
    assert!(
        decision.is_refusal(),
        "the denial is not a question: {decision:?}"
    );
    assert_eq!(asker.asked(), 0, "the person was asked nothing");
}

/// The deny list is read **by name**, and a name that is not a tool changes
/// nothing.
#[test]
fn the_deny_list_holds_the_names_of_the_tools() {
    let deny = vec!["no_such_tool".to_string()];
    let decision = decide(Permission::Auto, Tool::SendInput, None, &deny, &[]);
    assert_eq!(
        decision,
        Decision::Ask,
        "a name that is not a tool denies nothing"
    );
}

// ---------------------------------------------------------------------------
// The host rule
// ---------------------------------------------------------------------------

/// A host outside a **non-empty** `ai.mcp.allow_hosts` is refused.
#[test]
fn a_host_outside_the_allow_list_is_refused() {
    let allow_hosts = vec!["web-1".to_string()];

    let decision = decide(
        Permission::Auto,
        Tool::OpenSession,
        Some("db-1"),
        &[],
        &allow_hosts,
    );
    assert!(
        decision.is_refusal(),
        "a host outside the list is refused: {decision:?}"
    );
    let reason = decision.reason().expect("a refusal carries a reason");
    assert!(
        reason.contains("db-1") && reason.contains("ai.mcp.allow_hosts"),
        "the reason names the host and the key: {reason}"
    );

    // The host **in** the list is not refused by the rule.
    let decision = decide(
        Permission::Auto,
        Tool::OpenSession,
        Some("web-1"),
        &[],
        &allow_hosts,
    );
    assert_eq!(
        decision,
        Decision::Allow,
        "the host in the list is not refused"
    );
}

/// An **empty** list allows every host — the key's own words are "empty =
/// all".
#[test]
fn an_empty_allow_list_allows_every_host() {
    let decision = decide(Permission::Auto, Tool::OpenSession, Some("db-1"), &[], &[]);
    assert_eq!(decision, Decision::Allow, "no list, no restriction");
}

// ---------------------------------------------------------------------------
// The levels
// ---------------------------------------------------------------------------

/// `auto` is **off by default** — the schema's default is `ask`.
#[test]
fn the_auto_level_is_off_by_default() {
    assert_eq!(
        defaults::default_str("ai.permission"),
        "ask",
        "the schema's own default is the level that asks"
    );
    let settings = PermissionSettings::from_settings(&default_settings());
    assert_eq!(
        settings.permission,
        Permission::Ask,
        "a settings file that says nothing asks"
    );
    assert!(
        settings.startup_warnings().is_empty(),
        "the default level warns about nothing"
    );
}

/// `auto` **warns at start-up** — the design's "writes a warning to the
/// status strip and the log at start-up".
#[test]
fn the_auto_level_warns_at_start() {
    let settings = PermissionSettings::from_settings(&settings_with("auto", &[], &[]));
    assert_eq!(settings.permission, Permission::Auto, "the level is auto");

    let warnings = settings.startup_warnings();
    assert_eq!(warnings.len(), 1, "there is one warning: {warnings:?}");
    assert_eq!(warnings[0], AUTO_WARNING, "the warning is the one");
    assert!(
        warnings[0].contains("auto") && warnings[0].contains("ai.permission"),
        "the warning names the level and the key: {}",
        warnings[0]
    );

    // The other two levels warn about nothing.
    for level in ["ask", "auto-safe"] {
        let settings = PermissionSettings::from_settings(&settings_with(level, &[], &[]));
        assert!(
            settings.startup_warnings().is_empty(),
            "the level {level} warns about nothing"
        );
    }
}

/// `Execute` **asks under every level**.
///
/// A command is never executed without a person's click, and `auto` does not
/// change that: the level can widen what a tool may do, and it can never
/// widen what may *run*.
#[test]
fn execute_asks_under_every_level() {
    for level in Permission::ALL {
        for tool in [Tool::SendInput, Tool::RunCommand] {
            let decision = decide(level, tool, None, &[], &[]);
            assert_eq!(
                decision,
                Decision::Ask,
                "the level {} and the tool {}",
                level.as_str(),
                tool.name()
            );
        }
    }
}

/// The `auto-safe` level allows the **read-only** classes and nothing that
/// writes.
#[test]
fn the_auto_safe_level_allows_the_read_only_classes() {
    assert_eq!(
        AUTO_SAFE_CLASSES,
        &[ToolClass::Meta, ToolClass::Read],
        "the read-only set is Meta and Read"
    );
    for (tool, class) in TOOLS {
        let decision = decide(Permission::AutoSafe, *tool, None, &[], &[]);
        let want = if AUTO_SAFE_CLASSES.contains(class) {
            Decision::Allow
        } else {
            Decision::Ask
        };
        assert_eq!(decision, want, "the tool {}", tool.name());
    }
}

// ---------------------------------------------------------------------------
// The question
// ---------------------------------------------------------------------------

/// An `Ask` with **nobody to ask** is a **refusal**.
#[test]
fn an_ask_with_nobody_to_ask_is_a_refusal() {
    let decision = decide_with_asker(
        Permission::Ask,
        Tool::ReadOutput,
        Some("web-1"),
        &[],
        &[],
        None,
    );
    assert!(
        decision.is_refusal(),
        "nobody to ask is a refusal: {decision:?}"
    );
    assert_eq!(
        decision.reason(),
        Some(NO_ONE_TO_ASK),
        "the refusal carries its sentence"
    );
    assert!(
        NO_ONE_TO_ASK.starts_with("refused:"),
        "the sentence says what it is: {NO_ONE_TO_ASK}"
    );
}

/// A person who says yes lets the tool act; a person who says no does not.
#[test]
fn the_person_says_yes_or_no() {
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let decision = decide_with_asker(
        Permission::Ask,
        Tool::ReadOutput,
        Some("web-1"),
        &[],
        &[],
        Some(&asker),
    );
    assert_eq!(decision, Decision::Allow, "the person said yes");
    assert_eq!(asker.asked(), 1, "the person was asked once");
    let request = asker.asked.borrow()[0].clone();
    assert_eq!(
        request.tool,
        Tool::ReadOutput,
        "the question names the tool"
    );
    assert_eq!(request.class, ToolClass::Read, "and its class");
    assert_eq!(
        request.host.as_deref(),
        Some("web-1"),
        "and the host the call acts on"
    );

    let asker = RecordingAsker::new(AskAnswer::Refuse);
    let decision = decide_with_asker(
        Permission::Ask,
        Tool::ReadOutput,
        Some("web-1"),
        &[],
        &[],
        Some(&asker),
    );
    assert!(decision.is_refusal(), "the person said no");
    assert_eq!(asker.asked(), 1, "the person was asked once");
}

/// A tool that is **allowed** is not put to a person at all.
#[test]
fn an_allowed_tool_is_not_asked() {
    let asker = RecordingAsker::new(AskAnswer::Allow);
    let decision = decide_with_asker(
        Permission::Ask,
        Tool::ListSessions,
        None,
        &[],
        &[],
        Some(&asker),
    );
    assert_eq!(decision, Decision::Allow, "the tool may act");
    assert_eq!(asker.asked(), 0, "and nobody was asked");
}

// ---------------------------------------------------------------------------
// The settings
// ---------------------------------------------------------------------------

/// The three keys are read out of the **schema** — their first readers.
#[test]
fn the_permission_settings_are_read_from_the_schema() {
    let settings = settings_with("auto-safe", &["run_command"], &["web-1", "db-1"]);
    let gate = PermissionSettings::from_settings(&settings);

    assert_eq!(gate.permission, Permission::AutoSafe, "the level");
    assert_eq!(gate.deny, vec!["run_command".to_string()], "the deny list");
    assert_eq!(
        gate.allow_hosts,
        vec!["web-1".to_string(), "db-1".to_string()],
        "the allow list"
    );

    // And the gate they build answers with them.
    assert!(
        gate.decide(Tool::RunCommand, Some("web-1")).is_refusal(),
        "the denied tool is refused"
    );
    assert!(
        gate.decide(Tool::OpenSession, Some("db-9")).is_refusal(),
        "the host outside the list is refused"
    );
}

/// A word the schema does not name is the **default** level.
#[test]
fn an_unknown_level_is_the_default_level() {
    let settings = settings_with("whatever", &[], &[]);
    let gate = PermissionSettings::from_settings(&settings);
    assert_eq!(
        gate.permission,
        Permission::Ask,
        "a level nobody recognises must not be the one that lets the assistant act"
    );
}

/// The three levels are the **schema's own** words — the module's list and
/// the schema's list cannot drift apart.
#[test]
fn the_permission_levels_are_the_schema_s_own_words() {
    let spec = defaults::spec_for("ai.permission").expect("the key is in the schema");
    let allowed = spec.allowed.expect("the key is an enum");
    let ours: Vec<&str> = Permission::ALL.iter().map(|level| level.as_str()).collect();
    assert_eq!(ours, allowed.to_vec(), "the levels and the schema's list");
    for level in Permission::ALL {
        assert_eq!(
            Permission::from_name(level.as_str()),
            Some(level),
            "the level of its own word"
        );
    }
}

// ---------------------------------------------------------------------------
// The command levels
// ---------------------------------------------------------------------------

fn verdicts() -> Vec<Verdict> {
    vec![
        Verdict::Safe,
        Verdict::Destructive("rm".into()),
        Verdict::Unknown("x".into()),
        Verdict::Denied("DROP DATABASE".into()),
    ]
}

/// Level x class x verdict -> Allow / Ask / Refuse, all six levels.
#[test]
fn the_level_class_verdict_table() {
    #[derive(Debug, PartialEq)]
    enum E {
        Allow,
        Ask,
        Refuse,
    }
    use E::{Allow, Ask, Refuse};
    // (level, [safe, destructive, unknown, denied]) for an Execute tool.
    let execute: [(Permission, [E; 4]); 6] = [
        (Permission::Ask, [Ask, Ask, Ask, Ask]),
        (Permission::AutoSafe, [Ask, Ask, Ask, Ask]),
        (Permission::Auto, [Ask, Ask, Ask, Ask]),
        (Permission::AutoNonDestructive, [Allow, Ask, Ask, Refuse]),
        (Permission::AutoAll, [Allow, Allow, Allow, Refuse]),
        (Permission::AutoAllDestructive, [Allow, Allow, Allow, Allow]),
    ];
    for (level, row) in execute {
        for tool in [Tool::SendInput, Tool::RunCommand, Tool::RunInSession] {
            for (verdict, want) in verdicts().iter().zip(row.iter()) {
                let got = decide_target_verdict(
                    level,
                    tool,
                    ResolvedHost::Host("web1"),
                    &[],
                    &[],
                    Some(verdict),
                );
                let got = match got {
                    Decision::Allow => Allow,
                    Decision::Ask => Ask,
                    Decision::Refuse { .. } => Refuse,
                };
                assert_eq!(&got, want, "{} {} {verdict:?}", level.as_str(), tool.name());
            }
        }
    }
    // Meta/Read/Change/Egress: the verdict is irrelevant; the levels from
    // auto upward allow Change and Egress, ask-level asks.
    for level in Permission::ALL {
        for (tool, class) in TOOLS {
            if *class == ToolClass::Execute {
                continue;
            }
            for verdict in verdicts() {
                let with = decide_target_verdict(
                    level,
                    *tool,
                    ResolvedHost::Host("web1"),
                    &[],
                    &[],
                    Some(&verdict),
                );
                // An upload of a script is the one non-Execute tool the
                // verdict moves, and only under the command levels.
                if *tool == Tool::UploadFile && level.classifies_commands() {
                    continue;
                }
                assert_eq!(
                    with,
                    decide(level, *tool, Some("web1"), &[], &[]),
                    "{} {}",
                    level.as_str(),
                    tool.name()
                );
            }
        }
    }
}

#[test]
fn a_denied_script_upload_is_refused_under_command_levels() {
    let denied = Verdict::Denied("DROP DATABASE".into());
    let up = |level| {
        decide_target_verdict(
            level,
            Tool::UploadFile,
            ResolvedHost::Host("web1"),
            &[],
            &[],
            Some(&denied),
        )
    };
    assert!(up(Permission::AutoAll).is_refusal());
    assert!(up(Permission::AutoNonDestructive).is_refusal());
    assert_eq!(up(Permission::AutoAllDestructive), Decision::Allow);
    assert_eq!(up(Permission::Auto), Decision::Allow);
}

#[test]
fn the_deny_list_of_tools_and_hosts_applies_on_every_level() {
    for level in Permission::ALL {
        let d = decide_target_verdict(
            level,
            Tool::RunCommand,
            ResolvedHost::Host("web1"),
            &["run_command".to_string()],
            &[],
            Some(&Verdict::Safe),
        );
        assert!(d.is_refusal(), "{}", level.as_str());
        let d = decide_target_verdict(
            level,
            Tool::RunCommand,
            ResolvedHost::Host("web1"),
            &[],
            &["db1".to_string()],
            Some(&Verdict::Safe),
        );
        assert!(d.is_refusal(), "{}", level.as_str());
    }
}

#[test]
fn exec_decision_carries_the_reason() {
    assert_eq!(
        exec_decision(
            Permission::AutoNonDestructive,
            &Verdict::Destructive("rm".into())
        ),
        ExecDecision::Ask {
            reason: Some("Destructive: rm".into())
        }
    );
    assert_eq!(
        exec_decision(Permission::AutoAll, &Verdict::Denied("mkfs".into())),
        ExecDecision::Refuse {
            reason: "refused by the rule `mkfs` (ai.mcp.rules.deny)".into()
        }
    );
}

#[test]
fn the_new_levels_warn_at_start_up() {
    for (level, expect) in [
        ("auto-nondestructive", None),
        ("auto-all", Some(AUTO_ALL_WARNING)),
        ("auto-all-destructive", Some(AUTO_ALL_DESTRUCTIVE_WARNING)),
    ] {
        let gate = PermissionSettings::from_settings(&settings_with(level, &[], &[]));
        assert_eq!(gate.permission.as_str(), level);
        let warnings = gate.startup_warnings();
        match expect {
            None => assert!(warnings.is_empty(), "{level}"),
            Some(w) => assert_eq!(warnings, vec![w.to_string()], "{level}"),
        }
    }
    assert!(AUTO_ALL_DESTRUCTIVE_WARNING.contains("EVERY"));
}

#[test]
fn the_host_override_picks_the_most_specific_entry() {
    let entries: Vec<String> = [
        "Prod=ask",
        "Prod/Web=auto-nondestructive",
        "web1=auto-all",
        "bogus=whatever",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // The host alias beats every folder.
    assert_eq!(
        host_override(&entries, Some("web1"), Some("Prod/Web")),
        Some(Permission::AutoAll)
    );
    // The deepest folder wins.
    assert_eq!(
        host_override(&entries, Some("web2"), Some("Prod/Web/Eu")),
        Some(Permission::AutoNonDestructive)
    );
    assert_eq!(
        host_override(&entries, Some("db1"), Some("Prod/Db")),
        Some(Permission::Ask)
    );
    // No match and an unknown level: no override.
    assert_eq!(host_override(&entries, Some("bogus"), Some("Dev")), None);
    assert_eq!(host_override(&entries, Some("x"), None), None);
    // "Product" is not inside "Prod".
    assert_eq!(host_override(&entries, Some("x"), Some("Product")), None);

    let gate = PermissionSettings {
        permission: Permission::Ask,
        deny: vec![],
        allow_hosts: vec![],
        host_permission: entries,
        grants: Vec::new(),
    };
    assert_eq!(
        gate.effective_permission(Some("web1"), None),
        Permission::AutoAll
    );
    assert_eq!(
        gate.effective_permission(Some("zzz"), None),
        Permission::Ask
    );
    // The override decides the call.
    let d = gate.decide_target_verdict(
        Tool::RunCommand,
        ResolvedHost::Host("web1"),
        None,
        Some(&Verdict::Unknown("x".into())),
    );
    assert_eq!(d, Decision::Allow);
}
