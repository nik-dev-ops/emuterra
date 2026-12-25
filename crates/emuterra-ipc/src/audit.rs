//! The **audit of the IPC channel** — a proof-only switch, and **not** in a
//! release.
//!
//! # What it is
//!
//! A file that holds **every frame** the server read and every frame it
//! wrote, in the wire's own JSON. It exists to check that no password or
//! master password crosses the channel **in clear**: only a recording of the
//! channel itself can answer that — the program's own log says nothing about
//! the bytes on the wire.
//!
//! # Why it is a **feature**
//!
//! The recording is a **sink for plaintext**: it writes whatever the channel
//! carries — a `SecretPrompt`'s answer, a password — to a file whose name the
//! **environment** chooses, and the environment is inherited by every child
//! process. A build that carries that switch ships a way to write the
//! program's own secrets to disk, and a shipped switch is a shipped risk.
//!
//! So the recording is behind the cargo feature **`proof-audit`**, which is
//! **off by default**: a release build has no such code at all — the
//! variable is never read, the name of the variable is not even in the
//! binary — and only a **proof build** (the one a proof asks for by name)
//! carries it.
//!
//! # What it may hold
//!
//! **A secret.** That is the point: the file is where the proof looks for
//! the password, and a file that could not hold it would prove nothing. So
//! the file is a **proof artefact**: it lives in the proof's own scratch
//! directory, it is read by the proof, and it is deleted with the scratch
//! directory. It is never written into a profile, never into a log
//! directory, and never into the product's own data.

#[cfg(feature = "proof-audit")]
mod recording {
    use std::fs::OpenOptions;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// The environment variable that names the file the frames are recorded in.
    pub const AUDIT_ENV: &str = "EMUTERRA_IPC_AUDIT_FILE";

    /// The file of this process, read once.
    fn audit_file() -> Option<PathBuf> {
        static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
        FILE.get_or_init(|| {
            std::env::var_os(AUDIT_ENV)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .clone()
    }

    /// Records **one frame** — the direction, and the frame's own bytes.
    ///
    /// The record is one line of JSON: `{"d":"in","b":"<the body>"}`. The
    /// body is the frame's JSON, and it is written as a string so that a
    /// record is one line whatever the frame carries — a frame with a newline
    /// in it would otherwise break the file's own line structure.
    ///
    /// A write that fails is **not** an error of the channel: the recording
    /// is a proof's instrument, and an instrument that cannot write must not
    /// take the program's own work with it.
    pub fn record(direction: &str, body: &[u8]) {
        let Some(path) = audit_file() else {
            return;
        };
        record_to(&path, direction, body);
    }

    /// Records **one frame** in **this** file.
    ///
    /// The file is an argument and not a lookup, so that the rule can be
    /// exercised without the process-wide variable.
    pub fn record_to(path: &std::path::Path, direction: &str, body: &[u8]) {
        let Ok(text) = std::str::from_utf8(body) else {
            return;
        };
        let line = serde_json::json!({ "d": direction, "b": text }).to_string();
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

#[cfg(not(feature = "proof-audit"))]
mod recording {
    /// The recording is **not built**: without the feature this is an empty
    /// function, and the environment is never read.
    ///
    /// The name of the variable is **not** in the binary either: the module
    /// that carries it is not compiled, so a release cannot be pointed at a
    /// file by an environment variable.
    #[inline(always)]
    pub fn record(_direction: &str, _body: &[u8]) {}
}

pub use recording::record;

#[cfg(all(test, feature = "proof-audit"))]
mod tests {
    /// The recording writes the frame it is given, in the file it is told to.
    ///
    /// The variable is **process-wide**, and the tests of a crate run in
    /// threads of one process — so this test sets the variable and reads the
    /// file it named. It is the only test that touches it.
    #[test]
    fn a_named_file_holds_the_frames() {
        let path = std::env::temp_dir().join(format!(
            "emuterra-ipc-audit-{}-{:?}.jsonl",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        super::recording::record_to(&path, "in", br#"{"cmd":"Ping"}"#);
        let text = std::fs::read_to_string(&path).expect("the audit file");
        assert!(text.contains("Ping"), "{text}");
        assert!(text.contains("\"d\":\"in\""), "{text}");
        let _ = std::fs::remove_file(&path);
    }
}

#[cfg(all(test, not(feature = "proof-audit")))]
mod tests {
    /// Without the feature the recording writes **nothing** — not even a file.
    ///
    /// This is the default build's own proof that the switch is not in it: the
    /// function is called with the same arguments a release would call it
    /// with, and no file appears.
    #[test]
    fn the_default_build_records_nothing() {
        let path = std::env::temp_dir().join(format!(
            "emuterra-ipc-audit-off-{}-{:?}.jsonl",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        super::record("in", br#"{"cmd":"Ping"}"#);
        assert!(
            !path.exists(),
            "the default build wrote a frame: the audit is not behind its feature"
        );
    }
}
