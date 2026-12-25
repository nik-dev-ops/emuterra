//! The goal is not "to pass". The goal is to **fail on something we did not
//! predict**, and therefore every panic here is a finding, not a tester error.
//!
//! ## Why the fuzzer must NOT read a real filesystem
//!
//! `Include` resolves paths, and `Include /etc/shadow` is legitimately
//! syntactically valid text. If the fuzzer could walk a real disk, the input
//! could read any file and **write it into the crash dump** — and the rule of
//! the project is that a secret never reaches `/tmp` (the executable proof is
//! in `crates/emuterra-secrets/tests/no_leak.rs`).
//!
//! That is why `ssh_dir` always points at a **temporary directory that this
//! target creates itself**, and not at `$HOME`. The corpus is a real
//! `~/.ssh/config`, but the paths inside it are not absolute on the user's disk.
//!
//! ## Three input points, because the parser is not the most interesting part
//!
//! 1. **Parsing**: an arbitrary byte sequence. Catches lexer and parser panics.
//! 2. **Token expansion**: `%h`, `%d`, `%r` with a context that does **not**
//!    come from the environment. Catches infinite loops and panics on a
//!    trailing `%`.
//! 3. **Resolution**: included files from the temporary tree. Catches cycles,
//!    depth overflow and wrong `../` arithmetic.

#![no_main]

use libfuzzer_sys::fuzz_target;
use std::path::PathBuf;

/// `TokenCtx` is built by hand, not from the environment: the environment is
/// something the fuzzer must not change, because the input would then depend
/// on the machine it runs on.
fn ctx(ssh_dir: PathBuf) -> emuterra_sshconf::TokenCtx {
    emuterra_sshconf::TokenCtx {
        home: ssh_dir,
        local_user: "root".to_string(),
        local_host: "fuzzbox.local".to_string(),
        local_host_short: "fuzzbox".to_string(),
        uid: 0,
        alias: "fuzz".to_string(),
        host: "fuzz.example".to_string(),
        user: Some("root".to_string()),
        port: Some(22),
        depth: 0,
    }
}

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        // Random bytes are not UTF-8: that is not a fault, but it is not an
        // input that means anything either. The parser rejects them higher up
        // anyway.
        return;
    };

    // 1. parsing
    let _ = emuterra_sshconf::parse(text, &PathBuf::from("fuzz.conf"));

    let dir = tempfile::tempdir().expect("temporary directory");
    let ssh_dir = dir.path().to_path_buf();

    // 2. token expansion on the same text
    let c = ctx(ssh_dir.clone());
    let _ = emuterra_sshconf::include::expand_tokens(text, &c);

    // 3. resolution of the included files — only inside the temporary tree
    let cfg_path = ssh_dir.join("config");
    if std::fs::write(&cfg_path, text).is_ok() {
        let (parsed, _errs) = emuterra_sshconf::IncludeLoader::parse(&cfg_path);
        let opts = emuterra_sshconf::ResolveOpts::new(&ssh_dir);
        let _ = parsed.scan_all(&opts);
        for alias in ["fuzz", "fuzz.example", "*"] {
            let _ = emuterra_sshconf::resolve_with(&parsed, alias, &opts);
        }
    }
});
