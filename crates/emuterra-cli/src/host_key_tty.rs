//! The host key, asked **on the terminal**.
//!
//! ## Why the CLI has its own decider
//!
//! Because the question is asked **from the connect thread** and the answer
//! has to arrive before the key exchange can finish — and the CLI has no
//! window to ask in. It has a **terminal**, and OpenSSH's own words:
//!
//! ```text
//! The authenticity of host 'example.com (93.184.216.34)' can't be established.
//! ED25519 key fingerprint is SHA256:….
//! Are you sure you want to continue connecting (yes/no/[fingerprint])?
//! ```
//!
//! ## A pipe is not a terminal
//!
//! Without a terminal there is **nobody** to answer, and the answer is
//! **Cancel** — the refusal, with the reason on **stderr**.
//!
//! ## The reader is a seam
//!
//! The bytes come from a reader the caller chose and the "is this a terminal"
//! is an argument, because a test cannot arrange the real standard input: the
//! test process's stdin is not a terminal, and a test that only proved the
//! refusal would never prove the reading.

use std::io::Read;
use std::sync::{Arc, Mutex};

use emuterra_core::host_key::{
    ChangedDecision, ChangedRequest, HostKeyDecider, UnknownDecision, UnknownRequest,
};

/// The `ssh.host_key_changed` policy a settings file holds.
///
/// The **same** rule the window follows (`emuterra_session::host_key_audit`):
/// the default asks, and `accept-and-log` accepts the new key and writes the
/// change to the audit log.
pub fn changed_key_policy(
    settings: &emuterra_session::Settings,
) -> emuterra_session::host_key_audit::ChangedKeyPolicy {
    emuterra_session::host_key_audit::ChangedKeyPolicy::parse(
        settings.str_or_default("ssh.host_key_changed"),
    )
}

/// The hosts `ssh.accept_and_log_hosts` opts in to `accept-and-log`.
pub fn changed_key_opt_in_hosts(settings: &emuterra_session::Settings) -> Vec<String> {
    emuterra_session::host_key_audit::parse_opt_in_hosts(
        settings.str_or_default("ssh.accept_and_log_hosts"),
    )
}

/// Where the question goes — **stderr**, because it is a message.
///
/// It is a closure and not a `println!` because a library that prints is a
/// library that cannot be tested, and because the question must not land on
/// **stdout**: stdout is data, and a script that reads the command's output
/// must not find a question in it.
pub type Note = Arc<Mutex<dyn FnMut(String) + Send>>;

/// A decider that asks **on the terminal**.
pub struct TtyDecider {
    /// Where the answer comes from.
    input: Mutex<Box<dyn Read + Send>>,
    /// Whether that place is a terminal.
    is_terminal: bool,
    /// Where the question goes.
    note: Note,
    /// `ssh.host_key_changed` — what to do when a host's key **changed**.
    ///
    /// The default asks, exactly as the window's decider does; `accept-and-log`
    /// accepts the new key and writes the change to the **audit log** and
    /// nothing else. The rule is the **same** one the window follows
    /// (`emuterra_session::host_key_audit`), because the setting is one
    /// setting and the window and the command line cannot mean two things by it.
    policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    /// `ssh.accept_and_log_hosts`: `accept-and-log` applies to these hosts only.
    opt_in_hosts: Vec<String>,
    /// Where the accepted change is written.
    audit: emuterra_session::host_key_audit::HostKeyAuditWriter,
}

impl std::fmt::Debug for TtyDecider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TtyDecider")
            .field("terminal", &self.is_terminal)
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl TtyDecider {
    /// The decider the **product** uses: the real standard input, and the real
    /// answer to "is it a terminal".
    pub fn from_stdin() -> Self {
        Self::new(
            Box::new(std::io::stdin()),
            crate::store::stdin_is_a_terminal(),
            Arc::new(Mutex::new(|line: String| {
                eprint!("{line}");
            })),
        )
    }

    /// A decider over a reader the caller chose.
    pub fn new(input: Box<dyn Read + Send>, is_terminal: bool, note: Note) -> Self {
        Self {
            input: Mutex::new(input),
            is_terminal,
            note,
            policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
            opt_in_hosts: Vec::new(),
            audit: emuterra_session::host_key_audit::HostKeyAuditWriter::new(
                emuterra_session::paths::Paths::resolve().host_key_audit_file(),
            ),
        }
    }

    /// The decider with the `ssh.host_key_changed` policy in force.
    ///
    /// The **same** policy the window uses: `accept-and-log` accepts the
    /// changed key, connects, and writes the change to the audit log — the
    /// GUI↔CLI parity rule.
    pub fn with_policy(
        mut self,
        policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
    ) -> Self {
        self.policy = policy;
        self
    }

    /// The hosts `accept-and-log` is allowed for (`ssh.accept_and_log_hosts`).
    pub fn with_opt_in_hosts(mut self, hosts: Vec<String>) -> Self {
        self.opt_in_hosts = hosts;
        self
    }

    /// The decider with the policy **and** a writer of its own — the test's door.
    pub fn with_audit(
        mut self,
        policy: emuterra_session::host_key_audit::ChangedKeyPolicy,
        audit: emuterra_session::host_key_audit::HostKeyAuditWriter,
    ) -> Self {
        self.policy = policy;
        self.audit = audit;
        self
    }

    /// Says something on **stderr**.
    fn say(&self, line: &str) {
        if let Ok(mut note) = self.note.lock() {
            note(line.to_string());
        }
    }

    /// Asks the question and reads the answer.
    ///
    /// `None` when there is **nobody** to ask: the place is not a terminal, or
    /// the answer could not be read. Both are refusals, and both say why.
    fn ask(&self, question: &str) -> Option<String> {
        if !self.is_terminal {
            self.say(
                "✗ there is no terminal to ask the host key question on\n  \
                 a pipe cannot answer it; the host key is not trusted and the \
                 connection is refused\n",
            );
            return None;
        }
        self.say(question);
        let mut input = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut answer = String::new();
        let mut byte = [0u8; 1];
        loop {
            match input.read(&mut byte) {
                Ok(0) => break,
                Ok(_) => {
                    if byte[0] == b'\n' {
                        break;
                    }
                    answer.push(byte[0] as char);
                }
                Err(error) => {
                    self.say(&format!("✗ the answer could not be read: {error}\n"));
                    return None;
                }
            }
        }
        let answer = answer.trim().to_string();
        if answer.is_empty() {
            self.say("✗ there was no answer, and the host key is not trusted\n");
            return None;
        }
        Some(answer)
    }

    /// Whether the answer is a "yes".
    ///
    /// OpenSSH accepts `yes` and `y`; anything else is a "no", because a
    /// question about a key that cannot be compared is not answered by a word
    /// nobody meant.
    fn is_yes(answer: &str) -> bool {
        matches!(answer.to_ascii_lowercase().as_str(), "yes" | "y")
    }
}

impl HostKeyDecider for TtyDecider {
    /// The host **no file knows**.
    ///
    /// "yes" trusts the key — and **remembers** it when there is somewhere to
    /// remember it, which is what OpenSSH does and what `can_store` says.
    fn unknown(&self, request: &UnknownRequest) -> UnknownDecision {
        let question = format!(
            "The authenticity of host '{host} ({host})' can't be established.\n\
             {algorithm} key fingerprint is {fingerprint}.\n\
             Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
            host = request.host,
            algorithm = request.algorithm,
            fingerprint = request.fingerprint_sha256,
        );
        let Some(answer) = self.ask(&question) else {
            return UnknownDecision::Cancel;
        };
        if !Self::is_yes(&answer) {
            return UnknownDecision::Cancel;
        }
        if request.can_store {
            UnknownDecision::TrustAndSave
        } else {
            // There is nowhere to remember the key — so it is trusted **for
            // this session** and the person is told so by the verifier's own
            // warning. A "yes" that cannot be written down is not a "yes" that
            // is thrown away.
            UnknownDecision::ConnectOnce
        }
    }

    /// The host that **changed**.
    ///
    /// Both keys are named: the one the server offered and the one that is
    /// recorded, with the file and the line it is recorded on. A person
    /// comparing two fingerprints needs to see **both**, and the file is where
    /// the recorded one is.
    fn changed(&self, request: &ChangedRequest) -> ChangedDecision {
        // The **accept and log** path: the change is written down, and only
        // then is it accepted. A log that cannot be written falls back to the
        // question — the safe answer.
        if emuterra_session::host_key_audit::accept_changed_key(
            self.policy,
            &self.opt_in_hosts,
            &self.audit,
            &request.host,
            request.port,
            &request.recorded_fingerprint_sha256,
            &request.fingerprint_sha256,
        ) {
            return ChangedDecision::AcceptAndLog;
        }
        let warning = format!(
            "✗ HOST KEY CHANGED for {host} ({host}:{port}) — this can be an attack\n  \
             stored key  {recorded} ({file}:{line})\n  \
             offered key {offered}\n",
            host = request.host,
            port = request.port,
            offered = request.fingerprint_sha256,
            file = request.recorded_file.display(),
            line = request.recorded_line,
            recorded = request.recorded_fingerprint_sha256,
        );
        if !self.is_terminal {
            // Nobody to ask — and a changed key is never "not trusted yet": say
            // what it is, loudly, and refuse. No "add" is suggested.
            self.say(&warning);
            return ChangedDecision::Cancel;
        }
        let question = format!(
            "WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!\n\
             SOMEONE COULD BE EAVESDROPPING ON YOU RIGHT NOW (man-in-the-middle attack)!\n\
             {warning}\
             Are you sure you want to continue connecting (yes/no/[fingerprint])? ",
        );
        let Some(answer) = self.ask(&question) else {
            return ChangedDecision::Cancel;
        };
        if !Self::is_yes(&answer) {
            return ChangedDecision::Cancel;
        }
        ChangedDecision::Replace
    }
}
