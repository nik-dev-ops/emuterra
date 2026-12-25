//! ## Why these tests exist at all
//!
//! The application can already draw a sidebar — `chrome::TreeRow`, `with_tree`,
//! scrolling, collapsing, hit-testing — and every constructor builds it with **one
//! hard-coded row**. The hosts that would fill it are in `~/.ssh/config`, and the
//! groups are written in that file as comments. **The parser threw those comments
//! away**: `HostHints` collects the *indented* ones, and
//! `real_config.rs::hash_hints_from_comments_are_captured` asserts that a column-0
//! comment "belongs to the file, not to the host" — which is right, and means the
//! information was available nowhere. `resolve.rs` had no `Comment` handling at all.
//!
//! So these tests are the first thing that has ever asked for that information.
//!
//! ## Why the rule is "shouted", and not "any label"
//!
//! Measured against **all eleven** column-0 comments in this machine's real config:
//!
//! ```text
//! ~/.ssh/config.d/acme:1      # PROD           -> group
//! ~/.ssh/config.d/acme:269    # STITCHING      -> group
//! ~/.ssh/config.d/acme:347    #DEV             -> group   (no space — the real file)
//! ~/.ssh/config.d/acme:377    #TEST            -> group   (no space)
//! ~/.ssh/config.d/acme:394    # INFRASTRUCTURE -> group
//! ~/.ssh/config.d/acme:396    ## STORAGE       -> subgroup
//! ~/.ssh/config.d/acme:398    ## NETWORK       -> subgroup
//! ~/.ssh/config.d/legacy:1    # legacy.example.com — CentOS 5, OpenSSH 4.3
//!                              (legacy algorithms required)     -> not a group
//! ~/.ssh/config.d/legacy:17   # same host after the move to the
//!                              198.51.100.0/24 VLAN            -> not a group
//! ~/.ssh/config.d/infra:1    # backup servers -> not a group
//! ~/.ssh/config.d/k8s-nodes:1 # k3s nodes      -> not a group
//! ```
//!
//! Seven admitted, four rejected, on the real file. Case is the only feature of
//! these eleven that separates a folder name from a sentence — and an earlier
//! version of the rule ("1–32 characters of letters and spaces") admitted
//! *"some prose about the server"*, which is 28 characters and is prose.
//!
//! ## The known boundary, asserted rather than hidden
//!
//! `# Prod` in title case is **not** a group. A user who writes it gets ungrouped
//! rows and no warning.

use emuterra_sshconf::{IncludeLoader, ResolveOpts};
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn write(dir: &Path, rel: &str, content: &str) -> PathBuf {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().expect("every fixture has a parent")).unwrap();
    std::fs::write(&p, content).unwrap();
    p
}

fn scratch() -> (TempDir, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let ssh = d.path().join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    (d, ssh)
}

fn opts(ssh: &Path) -> ResolveOpts {
    ResolveOpts::new(ssh)
}

/// Scan and report, which is what a tree is built from: `resolve_with` is the
/// one-alias path and it does not report the blocks.
fn scanned(ssh: &Path) -> emuterra_sshconf::ScanReport {
    IncludeLoader::parse(&ssh.join("config"))
        .0
        .scan_all(&opts(ssh))
}

/// The group of the host whose patterns contain `alias`.
fn group_of(ssh: &Path, alias: &str) -> Option<Vec<String>> {
    scanned(ssh)
        .hosts
        .iter()
        .find(|h| h.patterns.iter().any(|p| p == alias))
        .and_then(|h| h.group.as_ref().map(|g| g.0.clone()))
}

#[test]
fn a_column_zero_comment_opens_a_group_and_an_indented_one_does_not() {
    let (_d, ssh) = scratch();
    write(
        &ssh,
        "config",
        "# PROD\nHost web\n  HostName web.example\n  # an indented note about web\nHost db\n  HostName db.example\n",
    );

    assert_eq!(
        group_of(&ssh, "web").as_deref(),
        Some(&["PROD".to_string()][..]),
        "a column-0 comment opens a group"
    );
    assert_eq!(
        group_of(&ssh, "db").as_deref(),
        Some(&["PROD".to_string()][..]),
        "the group runs until the next header"
    );

    // The indented note stays with its host and opens nothing. This is the half
    // `real_config.rs::hash_hints_from_comments_are_captured` already pins, and
    // it must keep holding: an indented comment is a hint, a column-0 one is
    // the file's structure.
    let report = scanned(&ssh);
    let web = report
        .hosts
        .iter()
        .find(|h| h.patterns.iter().any(|p| p == "web"))
        .expect("web exists");
    assert_eq!(
        web.hints.notes,
        vec!["an indented note about web".to_string()],
        "an indented comment is still a host hint"
    );
    assert_eq!(
        web.group.as_ref().map(|g| g.0.clone()),
        Some(vec!["PROD".to_string()]),
        "the indented note does not add a group level"
    );
}

#[test]
fn the_group_rule_accepts_dev_and_test_without_a_space() {
    let (_d, ssh) = scratch();
    // The real file writes `#DEV` and `#TEST` with **no space after the hash**.
    // A rule that requires `# ` sees four groups where the file has six, and
    // silently drops the two names most likely to be needed.
    write(
        &ssh,
        "config",
        "#DEV\nHost k3s-1\n  HostName 10.0.0.1\n#TEST\nHost t1\n  HostName 10.0.0.2\n",
    );
    assert_eq!(
        group_of(&ssh, "k3s-1").as_deref(),
        Some(&["DEV".to_string()][..])
    );
    assert_eq!(
        group_of(&ssh, "t1").as_deref(),
        Some(&["TEST".to_string()][..])
    );
}

#[test]
fn a_double_hash_opens_a_subgroup() {
    let (_d, ssh) = scratch();
    // `## STORAGE` and `## NETWORK` in `~/.ssh/config.d/acme` nest under
    // `# INFRASTRUCTURE`.
    write(
        &ssh,
        "config",
        "# INFRASTRUCTURE\nHost gw\n  HostName gw.example\n## STORAGE\nHost nas1\n  HostName nas1.example\n",
    );
    assert_eq!(
        group_of(&ssh, "gw").as_deref(),
        Some(&["INFRASTRUCTURE".to_string()][..])
    );
    assert_eq!(
        group_of(&ssh, "nas1").as_deref(),
        Some(&["INFRASTRUCTURE".to_string(), "STORAGE".to_string()][..]),
        "`##` nests one level deeper than the `#` above it"
    );
}

#[test]
fn prose_and_separator_comments_open_nothing() {
    let (_d, ssh) = scratch();
    // Every string here is either one of the four real lowercase comments or the
    // shape that broke the first rule. Written out rather than generated so a
    // change to the rule cannot quietly shrink the list.
    let ignored = [
        // Lowercase prose: the real comments from `infra`, `k8s-nodes` and
        // `legacy`, and the shape that broke the first draft of the rule.
        "some prose about the server",
        "backup servers",
        "k3s nodes",
        "fix me",
        "====",
        "TODO: repair the staging keys",
        "legacy.example.com — CentOS 5, OpenSSH 4.3 (legacy algorithms required)",
        "same host after the move to the 198.51.100.0/24 VLAN",
        // **Shouted, and too long.** The two entries above already carry 28 and 69
        // characters, but both are rejected by the *character set* (a colon, an em
        // dash, a comma), so with the length cap deleted they stayed rejected and
        // the cap itself was untested. These two are shouted, so only the cap can
        // reject them.
        //
        // The second was 84 characters while it still carried the real company
        // domain, and is 69 now that the domain is `legacy.example.com` — the figure
        // moved with the string, because a length that no longer describes the line
        // above it is the kind of number this repository exists to stop.
        "PRODUCTION AND STAGING CLUSTERS AND MORE WORDS HERE",
        "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z 0 1",
        // **Shouted, and with no letter at all.** The allowed characters are the
        // uppercase letters, digits, space, `-`, `_` and `.`, so a digits-only
        // comment passes the character check and only the "at least one letter"
        // clause can reject it. Without this entry that clause was untested: a
        // mutation deleting it left every test green.
        "1234",
        "2024 03",
    ];
    let mut cfg = String::new();
    for (i, text) in ignored.iter().enumerate() {
        cfg.push_str(&format!("# {text}\nHost h{i}\n  HostName h{i}.example\n"));
    }
    write(&ssh, "config", &cfg);

    for (i, text) in ignored.iter().enumerate() {
        assert_eq!(
            group_of(&ssh, &format!("h{i}")),
            None,
            "`{text}` is a sentence, not a shouted label, so it opens no group"
        );
    }
}

#[test]
fn a_host_before_any_header_is_ungrouped() {
    let (_d, ssh) = scratch();
    // A config with no comments at all is the **first run** of every user who has
    // one, and it must produce ungrouped rows rather than an empty sidebar.
    write(
        &ssh,
        "config",
        "Host plain\n  HostName plain.example\n# PROD\nHost prod\n  HostName prod.example\n",
    );
    assert_eq!(
        group_of(&ssh, "plain"),
        None,
        "a host above the first header has no group, and that is not an error"
    );
    assert_eq!(
        group_of(&ssh, "prod").as_deref(),
        Some(&["PROD".to_string()][..])
    );
}

#[test]
fn a_group_does_not_leak_across_an_include() {
    let (_d, ssh) = scratch();
    // The real config is exactly this shape: `~/.ssh/config` has NO comments and
    // one `Include ~/.ssh/config.d/*`, and the groups are inside the included
    // files. A header in one included file must not swallow the next file's hosts
    // when that file has no header of its own.
    write(&ssh, "config", "Include conf-a\nInclude conf-b\n");
    write(&ssh, "conf-a", "# PROD\nHost a1\n  HostName a1.example\n");
    write(
        &ssh,
        "conf-b",
        "Host b1\n  HostName b1.example\nHost b2\n  HostName b2.example\n",
    );

    assert_eq!(
        group_of(&ssh, "a1").as_deref(),
        Some(&["PROD".to_string()][..])
    );
    assert_eq!(
        group_of(&ssh, "b1"),
        None,
        "`conf-b` declares no group, so `conf-a`'s header must not reach into it"
    );
    assert_eq!(group_of(&ssh, "b2"), None);
}

#[test]
fn a_group_does_not_leak_out_of_an_include() {
    let (_d, ssh) = scratch();
    // The other direction: a header **before** an `Include` still covers the hosts
    // after it in the *same* file. `Include` inlines another file; a header's scope
    // is the file that contains it, and "the file" includes what comes after.
    write(
        &ssh,
        "config",
        "# PROD\nInclude conf-a\nHost after\n  HostName after.example\n",
    );
    write(&ssh, "conf-a", "Host inside\n  HostName inside.example\n");

    assert_eq!(
        group_of(&ssh, "inside"),
        None,
        "the included file's hosts are the included file's business"
    );
    assert_eq!(
        group_of(&ssh, "after").as_deref(),
        Some(&["PROD".to_string()][..]),
        "the header still covers what follows the Include in its own file"
    );
}
