//! **An explicit identity file that is not there stays fatal**.
//!
//! OpenSSH has two rules for `IdentityFile`, and the difference is where the
//! path came from: a path the **config** names and the disk does not have is a
//! warning, and the connect goes on; a path somebody **asked** for — `-i PATH`
//! — is an instruction, and an instruction that cannot be carried out is a
//! failure. This file holds the second half down at the core's own door,
//! [`expand_identity_files`], because the window's permissive path (the first
//! half) is tested through [`emuterra_ui::connect::open_with_known_hosts`] in
//! `crates/emuterra-ui/tests/bookmark_connect.rs`.
//!
//! No server is needed: the refusal happens before a socket exists, which is
//! the point of the test.

use std::path::PathBuf;

use emuterra_core::connect::{expand_identity_files, ConnectError};

/// A path that is deliberately not on this machine.
///
/// The test's own directory plus a name nothing creates.
fn a_path_that_is_not_there() -> PathBuf {
    std::env::temp_dir()
        .join(format!(
            "emuterra-identity-files-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ))
        .join("id_ed25519_that_is_not_here")
}

#[test]
fn an_explicit_identity_that_is_missing_is_refused_with_its_path() {
    let missing = a_path_that_is_not_there();
    assert!(!missing.exists(), "the fixture's path must not exist");

    let said = expand_identity_files(&[missing.to_string_lossy().into_owned()])
        .expect_err("an explicit identity that is not there is fatal");
    assert_eq!(
        said,
        ConnectError::IdentityMissing(missing.clone()),
        "the error carries the path itself, not a generic sentence"
    );
    assert!(
        said.to_string().contains(&missing.display().to_string()),
        "the sentence names the file a person has to fix: {said}"
    );
}

#[test]
fn an_identity_that_is_there_is_expanded_and_accepted() {
    let dir = std::env::temp_dir().join(format!(
        "emuterra-identity-files-present-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).expect("the test's directory");
    let present = dir.join("id_ed25519");
    std::fs::write(&present, b"not a key, only a file that is there").expect("the file is written");

    let keys = expand_identity_files(&[present.to_string_lossy().into_owned()])
        .expect("an identity that exists is accepted");
    assert_eq!(keys, vec![present]);

    let _ = std::fs::remove_dir_all(&dir);
}
