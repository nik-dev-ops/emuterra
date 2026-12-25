//! What an agent may do without a question: open hosts only, no side door to
//! another host, and answers a person can have remembered.

use std::sync::Mutex;

use emuterra_ai::command_rules::{connects_elsewhere, rule_to_remember, Kind, RuleSet, Uploads};
use emuterra_ai::mcp::tools::{Approval, Bridge, BridgeError, SessionHost};
use emuterra_ai::mcp::McpServer;
use emuterra_ai::permission::{AskAnswer, AskRequest, Asker, Permission, PermissionSettings};
use emuterra_session::settings::Settings;
use serde_json::{json, Value};

/// A window with one connected session (`3`, on `web-1`). It records what ran
/// and what was asked, and it answers every question the same way.
struct Window {
    answer: Result<Option<bool>, ()>,
    ran: Mutex<Vec<String>>,
    asked: Mutex<Vec<(String, String, String)>>,
    saved: Mutex<Vec<String>>,
    output: String,
}

impl Window {
    fn answering(answer: Result<Option<bool>, ()>) -> Window {
        Window {
            answer,
            ran: Mutex::default(),
            asked: Mutex::default(),
            saved: Mutex::default(),
            output: "done".to_string(),
        }
    }

    fn did(&self, what: String) -> Result<String, BridgeError> {
        self.ran.lock().unwrap().push(what);
        Ok(self.output.clone())
    }

    fn questions(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    fn last_question(&self) -> (String, String, String) {
        self.asked.lock().unwrap().last().cloned().unwrap()
    }
}

impl Bridge for Window {
    fn host_is_open(&self, host: &str) -> bool {
        host == "web-1"
    }
    fn session_host(&self, session: &str) -> SessionHost {
        match session {
            "3" => SessionHost::Remote("web-1".to_string()),
            "4" => SessionHost::Remote("db-1".to_string()),
            _ => SessionHost::Unknown,
        }
    }
    fn confirms_before_acting(&self) -> bool {
        true
    }
    fn confirm_and_remember(
        &self,
        tool: &str,
        _text: &str,
        _host: &str,
        reason: &str,
        rule: &str,
    ) -> Result<Option<bool>, BridgeError> {
        self.asked
            .lock()
            .unwrap()
            .push((tool.to_string(), reason.to_string(), rule.to_string()));
        self.answer.map_err(|()| BridgeError::Refused {
            reason: "the person refused to allow it".to_string(),
        })
    }
    fn confirm_with_reason(
        &self,
        tool: &str,
        text: &str,
        host: &str,
        reason: &str,
    ) -> Result<(), BridgeError> {
        self.confirm_and_remember(tool, text, host, reason, "")
            .map(|_| ())
    }
    fn remember_always(&self, host: &str, rule: &str) -> Result<(), BridgeError> {
        self.saved.lock().unwrap().push(format!("{host}={rule}"));
        Ok(())
    }
    fn list_sessions(&self) -> Result<String, BridgeError> {
        self.did("list_sessions".into())
    }
    fn list_hosts(&self) -> Result<String, BridgeError> {
        self.did("list_hosts".into())
    }
    fn list_tunnels(&self) -> Result<String, BridgeError> {
        self.did("list_tunnels".into())
    }
    fn download_file(&self, _: &str, _: &str, _: &str) -> Result<String, BridgeError> {
        self.did("download_file".into())
    }
    fn upload_file(&self, _: &str, _: &str, _: &str) -> Result<String, BridgeError> {
        self.did("upload_file".into())
    }
    fn run_command(&self, host: &str, command: &str) -> Result<String, BridgeError> {
        if command == "unreachable" {
            return Err(BridgeError::Refused {
                reason: "the connection failed".to_string(),
            });
        }
        self.did(format!("run_command {host} {command}"))
    }
    fn run_in_session(&self, s: &str, c: &str, _: Option<u64>) -> Result<String, BridgeError> {
        self.did(format!("run_in_session {s} {c}"))
    }
    fn read_output(&self, _: &str, _: i64) -> Result<String, BridgeError> {
        self.did("read_output".into())
    }
    fn search_output(&self, _: &str, _: &str) -> Result<String, BridgeError> {
        self.did("search_output".into())
    }
    fn wait_output(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<u64>,
        _: Option<u64>,
    ) -> Result<String, BridgeError> {
        self.did("wait_output".into())
    }
    fn list_files(&self, _: &str, _: &str) -> Result<String, BridgeError> {
        self.did("list_files".into())
    }
    fn open_session(&self, host: &str) -> Result<String, BridgeError> {
        self.did(format!("open_session {host}"))
    }
    fn close_session(&self, _: &str) -> Result<String, BridgeError> {
        self.did("close_session".into())
    }
    /// The window's shape: the bridge asks, unless the call is pre-approved.
    fn send_input_with(
        &self,
        session: &str,
        text: &str,
        approval: &Approval,
    ) -> Result<String, BridgeError> {
        if !approval.pre_approved {
            self.confirm_with_reason("send_input", text, session, &approval.reason)?;
        }
        self.send_input(session, text)
    }
    fn send_key(&self, _: &str, key: &str) -> Result<String, BridgeError> {
        self.did(format!("send_key {key}"))
    }
    fn send_input(&self, _: &str, text: &str) -> Result<String, BridgeError> {
        self.did(format!("send_input {text}"))
    }
}

impl Asker for Window {
    fn ask(&self, request: &AskRequest) -> AskAnswer {
        match self.confirm_and_remember(request.tool.name(), "", "", &request.reason, &request.rule)
        {
            Ok(Some(always)) => AskAnswer::AllowAndRemember { always },
            Ok(None) => AskAnswer::Allow,
            Err(_) => AskAnswer::Refuse,
        }
    }
}

fn gate(level: &str, grants: &[&str]) -> PermissionSettings {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        format!(
            "ai.permission = \"{level}\"\nai.mcp.grants = {}\n",
            json!(grants)
        ),
    )
    .unwrap();
    PermissionSettings::from_settings(&Settings::load(&path).unwrap())
}

fn call(server: &McpServer<'_>, name: &str, arguments: Value) -> (bool, String) {
    let frame = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    });
    let answer: Value = serde_json::from_str(&server.handle(&frame.to_string()).unwrap()).unwrap();
    let ok = !answer["result"]["isError"].as_bool().unwrap_or(false);
    let text = answer["result"]["content"][0]["text"].as_str();
    (ok, text.unwrap_or_default().to_string())
}

/// **A host that is not open is asked about at every level**, and a refusal
/// connects nothing. The question cannot be remembered.
#[test]
fn a_new_host_is_asked_about_at_every_level() {
    for level in Permission::ALL {
        for (tool, arguments) in [
            ("open_session", json!({ "host": "db-1" })),
            ("run_command", json!({ "host": "db-1", "command": "ls" })),
        ] {
            let window = Window::answering(Err(()));
            let gate = gate(level.as_str(), &["db-1=ls", "db-1=tool:open_session"]);
            let server = McpServer::new(gate, &window).with_asker(&window);
            let (ok, _) = call(&server, tool, arguments);
            assert!(!ok, "{tool} at {level:?} was not refused");
            assert_eq!(window.questions(), 1, "{tool} at {level:?}");
            assert!(window.ran.lock().unwrap().is_empty(), "{tool} at {level:?}");
            let (_, reason, rule) = window.last_question();
            assert!(reason.contains("New host"), "{reason}");
            assert_eq!(rule, "", "a new host cannot be remembered");
        }
    }
}

/// Another session on a host that is open needs no question, at any level.
#[test]
fn another_session_on_an_open_host_is_not_asked_about() {
    for level in Permission::ALL {
        let window = Window::answering(Err(()));
        let server = McpServer::new(gate(level.as_str(), &[]), &window).with_asker(&window);
        let (ok, text) = call(&server, "open_session", json!({ "host": "web-1" }));
        assert!(ok, "{level:?}: {text}");
        assert_eq!(window.questions(), 0, "{level:?}");
    }
}

/// `ssh` typed into an open session is a new connection too.
#[test]
fn a_command_that_connects_onwards_is_asked_about_at_every_level() {
    for level in Permission::ALL {
        for (tool, key) in [("run_in_session", "command"), ("send_input", "text")] {
            let window = Window::answering(Err(()));
            let server =
                McpServer::new(gate(level.as_str(), &["web-1=ssh"]), &window).with_asker(&window);
            let (ok, _) = call(
                &server,
                tool,
                json!({ "session": "3", key: "ssh db-1 uptime" }),
            );
            assert!(!ok, "{tool} at {level:?}");
            assert_eq!(window.questions(), 1, "{tool} at {level:?}");
            assert!(window.last_question().1.contains("another host: ssh"));
            assert!(window.ran.lock().unwrap().is_empty());
        }
    }
}

#[test]
fn a_connection_is_found_wherever_the_shell_would_run_it() {
    let found = |text: &str| connects_elsewhere(text, &Kind::Shell, &Uploads::default());
    for text in [
        "ssh db-1",
        "sudo -u deploy ssh db-1",
        "/usr/bin/ssh db-1",
        "bash -c 'ssh db-1 ls'",
        "ls; scp a db-1:/tmp",
        "tar c . | ssh db-1 tar x",
        "echo $(ssh db-1 cat /etc/hostname)",
        "nohup rsync -a . db-1:/srv &",
        "echo db-1 | xargs -n1 telnet",
    ] {
        assert!(found(text).is_some(), "{text}");
    }
    for text in [
        "ls ~/.ssh",
        "systemctl status ssh",
        "grep ssh /etc/services",
        "ssh-keygen -l -f key.pub",
        "echo 'ssh db-1'",
    ] {
        assert_eq!(found(text), None, "{text}");
    }
}

/// "For this session" ends the questions about the same rule on the same
/// host, and about nothing else.
#[test]
fn an_answer_for_the_session_covers_the_same_rule_on_the_same_host() {
    let window = Window::answering(Ok(Some(false)));
    let server = McpServer::new(gate("ask", &[]), &window).with_asker(&window);
    let run = |session: &str, command: &str| {
        let before = window.questions();
        call(
            &server,
            "run_in_session",
            json!({ "session": session, "command": command }),
        );
        window.questions() - before
    };
    assert_eq!(run("3", "cargo test"), 1);
    assert_eq!(window.last_question().2, "cargo test");
    assert_eq!(run("3", "cargo test --all"), 0, "the same rule");
    assert_eq!(run("3", "cargo publish"), 1, "another subcommand");
    assert_eq!(run("4", "cargo test"), 1, "another host");
    assert_eq!(
        run("3", "cargo test && rm -rf build"),
        1,
        "a second command"
    );
    assert_eq!(run("3", "cargo test > /etc/motd"), 1, "a redirection");
    assert_eq!(run("3", "cargo test $(ssh db-1 ls)"), 1, "a new connection");
    assert!(window.saved.lock().unwrap().is_empty());
}

/// "Always" is written as `host=rule`, and the written entry is enough for a
/// server that starts later. Once is once.
#[test]
fn an_answer_for_always_is_saved_and_a_single_yes_is_not() {
    let window = Window::answering(Ok(Some(true)));
    let server = McpServer::new(gate("ask", &[]), &window).with_asker(&window);
    call(
        &server,
        "read_output",
        json!({ "session": "3", "lines": 5 }),
    );
    assert_eq!(
        *window.saved.lock().unwrap(),
        ["web-1=tool:read_output".to_string()]
    );

    let later = Window::answering(Err(()));
    let saved = gate("ask", &["web-1=tool:read_output", "web-1=cargo test"]);
    let server = McpServer::new(saved, &later).with_asker(&later);
    assert!(
        call(
            &server,
            "read_output",
            json!({ "session": "3", "lines": 5 })
        )
        .0
    );
    assert!(
        call(
            &server,
            "run_in_session",
            json!({ "session": "3", "command": "cargo test" })
        )
        .0
    );
    assert_eq!(later.questions(), 0);
    assert!(
        !call(
            &server,
            "read_output",
            json!({ "session": "4", "lines": 5 })
        )
        .0
    );

    let once = Window::answering(Ok(None));
    let server = McpServer::new(gate("ask", &[]), &once).with_asker(&once);
    for _ in 0..2 {
        call(
            &server,
            "read_output",
            json!({ "session": "3", "lines": 5 }),
        );
    }
    assert_eq!(once.questions(), 2);
}

/// A rule is offered only when it is narrow enough to mean something.
#[test]
fn only_a_narrow_rule_is_offered() {
    let rules = RuleSet::defaults();
    let rule = |text: &str| rule_to_remember(text, &rules);
    assert_eq!(rule("cargo test --all").as_deref(), Some("cargo test"));
    assert_eq!(rule("ls -la /srv").as_deref(), Some("ls"));
    assert_eq!(rule("npm run build").as_deref(), Some("npm run build"));
    for text in [
        "rm file",
        "reboot",
        "sudo ls",
        "bash x.sh",
        "python3 x.py",
        "docker exec web sh",
        "docker run image",
        "./deploy.sh",
        "A=1 ls",
        "ls | wc",
        "ls > x",
        "ssh db-1",
        "",
    ] {
        assert_eq!(rule(text), None, "{text}");
    }
}

/// Credentials in the terminal's output do not reach the agent, and the
/// answer is still JSON.
#[test]
fn output_is_masked_and_stays_json() {
    let mut window = Window::answering(Ok(None));
    window.output = json!({ "text": "user=app\npassword=hunter2\nready", "n": 3 }).to_string();
    let server = McpServer::new(gate("auto-safe", &[]), &window).with_asker(&window);
    let (ok, text) = call(
        &server,
        "read_output",
        json!({ "session": "3", "lines": 5 }),
    );
    assert!(ok);
    assert!(!text.contains("hunter2"), "{text}");
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["n"], 3);
    assert!(value["text"].as_str().unwrap().contains("ready"));
}

/// A key is asked about like text. Enter runs what is typed, so it is never
/// remembered and never runs by itself where only safe commands do.
#[test]
fn a_key_asks_and_enter_is_never_remembered() {
    let press = |level: &str, key: &str| {
        let window = Window::answering(Ok(None));
        let server = McpServer::new(gate(level, &[]), &window).with_asker(&window);
        let (ok, _) = call(&server, "send_key", json!({ "session": "3", "key": key }));
        assert!(ok);
        (window.questions() > 0).then(|| window.last_question().2)
    };
    assert_eq!(press("ask", "ctrl+c").as_deref(), Some("tool:send_key"));
    for enter in ["enter", "ctrl+m", "ctrl+j", "alt+enter"] {
        assert_eq!(press("ask", enter).as_deref(), Some(""), "{enter}");
        assert_eq!(press("auto-nondestructive", enter).as_deref(), Some(""));
    }
    assert_eq!(press("auto-nondestructive", "ctrl+c"), None);
}

/// The log says what was **decided**: a call that was allowed and then failed
/// is not written as a refusal, and a person's *Refuse* is.
#[test]
fn a_failed_call_is_not_logged_as_refused() {
    struct Clock;
    impl emuterra_ai::mcp::Clock for Clock {
        fn now(&self) -> String {
            "2026-01-01T00:00:00Z".to_string()
        }
    }
    let logged = |answer, tool: &str, arguments| {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("audit.jsonl");
        let writer = emuterra_ai::audit::AuditWriter::new(&path, true);
        let window = Window::answering(answer);
        let server = McpServer::new(gate("ask", &[]), &window)
            .with_asker(&window)
            .with_audit(&writer, &Clock);
        let (ok, _) = call(&server, tool, arguments);
        assert!(!ok, "the call did not work");
        std::fs::read_to_string(&path).expect("the log")
    };
    let failed = json!({ "host": "web-1", "command": "unreachable" });
    let line = logged(Ok(None), "run_command", failed.clone());
    assert!(line.contains("allowed after approval"), "{line}");
    assert!(line.contains("failed"), "{line}");
    let line = logged(Err(()), "run_command", failed);
    assert!(line.contains("refused"), "{line}");
    let line = logged(
        Err(()),
        "send_input",
        json!({ "session": "3", "text": "ls" }),
    );
    assert!(line.contains("refused"), "{line}");
}
