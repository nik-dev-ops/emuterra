//! Structural guard: the home directory in this crate must **not** be read by
//! hand, except in **one** place.
//!
//! Why this is a test and not a manual check: `HOME` **does not exist on
//! Windows** (there it is `USERPROFILE`, and for network profiles `HOMEDRIVE` +
//! `HOMEPATH`), while on Unix it is always present. Therefore reading `HOME` by
//! hand is **invisible to every test this project has ever run** — it went
//! through the whole M0, two reviews and CI. Proof that it was a bug: the real
//! Windows binary left out a host from `config.d/` with exit **0** — `hosts` does
//! not warn, and `validate` reports the path `//.ssh/config.d/*`, which does not
//! exist on any platform.
//!
//! The test does not ask "is it correct on Windows" (that cannot be done on
//! Linux), but whether **manual** reading of the environment exists where it must
//! not. The claim is on the **symbol** (`var_os("HOME")`), not on a class of
//! characters that would pass by accident.
//!
//! Why `tests/home.rs` is not on the list: that file reads `HOME` **as a claim
//! about the contract** ("`home_dir()` returns exactly what `HOME` says") and as a
//! precondition of the test ("the subprocess must be started without it"), never
//! as a source of a value for production code. The exception is deliberate and is
//! therefore written down here.

/// Sources that earlier read the environment by hand, **without comments**.
///
/// `include_str!` reads a file at **compile time**, so a change of the source
/// cannot happen while the test stays green — that is the difference from a
/// `grep`, which cannot be claimed to have actually run.
fn sources() -> Vec<(&'static str, String)> {
    [
        ("src/resolve.rs", include_str!("../src/resolve.rs")),
        ("src/include.rs", include_str!("../src/include.rs")),
        (
            "tests/real_config.rs",
            include_str!("../tests/real_config.rs"),
        ),
    ]
    .into_iter()
    .map(|(name, text)| (name, without_comments(text)))
    .collect()
}

/// A source without `//` comments.
///
/// Necessary because the old bug is **described** in comments (with the name of
/// the old variable), so a check of the raw text would trip over the evidence.
/// This cannot hide a real violation of the rule: `var_os("HOME")` would be code
/// only if a `//` stood before it on the same line, and then it would be a
/// comment.
fn without_comments(source: &str) -> String {
    source
        .lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn no_source_reads_the_home_variable_by_hand() {
    for (name, code) in sources() {
        assert!(
            !code.contains(r#"var_os("HOME")"#),
            "{name} reads `HOME` by hand: on Windows that variable does not exist, so `~` \
             and `%d` give `/`; call `emuterra_sshconf::home_dir()`"
        );
        assert!(
            !code.contains(r#"var("HOME")"#),
            "{name} reads `HOME` by hand via `var`: call `emuterra_sshconf::home_dir()`"
        );
    }
}

/// Not two implementations. `ResolveOpts::default()` is one place, `TokenCtx` the
/// other; if they differ, `Include ~/.ssh/…` and the token `%d` see different
/// homes.
#[test]
fn both_places_use_the_same_shared_function() {
    for (name, code) in sources().into_iter().take(2) {
        assert!(
            code.contains("crate::home::home_dir()"),
            "{name} must call the shared `crate::home::home_dir()`, not its own copy"
        );
    }
}

/// `home_dir()` must be the **only** definition: a second definition is a second
/// source of the same answer — the same class this crate already has (`RealUid`
/// in two modules, `FileLock` in the wrong crate).
#[test]
fn home_has_one_definition_in_this_crate() {
    let all = [
        ("src/resolve.rs", include_str!("../src/resolve.rs")),
        ("src/include.rs", include_str!("../src/include.rs")),
        ("src/lib.rs", include_str!("../src/lib.rs")),
        ("src/defaults.rs", include_str!("../src/defaults.rs")),
        ("src/parser.rs", include_str!("../src/parser.rs")),
        ("src/lexer.rs", include_str!("../src/lexer.rs")),
        ("src/algo.rs", include_str!("../src/algo.rs")),
        ("src/diagnostics.rs", include_str!("../src/diagnostics.rs")),
        ("src/home.rs", include_str!("../src/home.rs")),
    ];
    let definitions: Vec<&str> = all
        .iter()
        .filter(|(_, text)| without_comments(text).contains("fn home_dir"))
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(
        definitions,
        ["src/home.rs"],
        "`home_dir` must be defined only in `src/home.rs`"
    );
}
