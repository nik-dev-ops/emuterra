//! The **tunnels file** — `tunnels.toml` — as tests.
//!
//! The claims here are about **bytes and permissions**, not about a model:
//! a file the person can read, a file the program does not destroy, and a
//! file that is written the way every other file of the program is written.

use std::path::{Path, PathBuf};

use emuterra_session::bookmarks::{Bookmark, BookmarkStore, TunnelSpec};
use emuterra_session::tunnels_file::{TunnelStore, TunnelsFileError, FILE_NAME, SCHEMA};

/// A store over a temporary directory, with an **explicit** settings path.
///
/// `TunnelStore::new` would read the real developer's `settings.toml`, so the
/// lock policy would depend on what the user has on the machine.
fn store(dir: &Path) -> TunnelStore {
    TunnelStore::with_settings(dir.join(FILE_NAME), dir.join("settings.toml"))
}

/// A tunnel of the file's own shape.
fn tunnel(name: &str, kind: &str, local_port: u16) -> TunnelSpec {
    TunnelSpec {
        name: name.to_string(),
        kind: kind.to_string(),
        bind: "127.0.0.1".to_string(),
        local_port,
        remote_host: "localhost".to_string(),
        remote_port: 5432,
        autostart: false,
        label: name.to_string(),
        exit_on_failure: false,
        gateway_ports: false,
        socks_user: String::new(),
        passthrough: Default::default(),
    }
}

/// A `bookmarks.toml` as the design writes it, **with** the tunnel the
/// plan's example carries — the fixture the claim about "a file that already
/// has tunnels" is asked on.
///
/// The doubled `#` is because of `color = "#d08770"`: a single one would
/// terminate the raw string at the `#` after the quote.
const BOOKMARKS_WITH_A_TUNNEL: &str = r##"
schema = 3

[meta]
source = "manual"

[[bookmark]]
name = "legacy box (old ciphers)"
group = "legacy"
alias = "legacy-1"
hostname = "192.0.2.82"
port = 22
user = "root"
auth = { mode = "password", remember = true }
legacy_algorithms = true
note = "acme ticket #4821 — old ciphers."
tags = ["legacy", "acme"]
color = "#d08770"
pinned = true
order = 10
updated_at = "2026-10-15T20:11:00Z"

[[bookmark.tunnels]]
name = "postgres"
kind = "local"
bind = "127.0.0.1"
local_port = 15432
remote_host = "localhost"
remote_port = 5432
autostart = true
label = "postgres"
keepalive = true
"##;

#[test]
fn a_store_writes_the_file_and_reads_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());

    // A file that is not there is **no tunnels**, and not a fault.
    assert!(store.tunnels().unwrap().is_empty());

    store
        .save_tunnel(tunnel("postgres", "local", 15432))
        .unwrap();
    store.save_tunnel(tunnel("socks", "dynamic", 1080)).unwrap();

    let tunnels = store.tunnels().unwrap();
    assert_eq!(tunnels.len(), 2, "both tunnels are in the file");
    assert_eq!(tunnels[0].name, "postgres");
    assert_eq!(tunnels[0].kind, "local");
    assert_eq!(tunnels[0].local_port, 15432);
    assert_eq!(tunnels[1].name, "socks");

    // The file itself is a TOML document with the version mark and the
    // `[[tunnel]]` tables.
    let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(
        text.contains(&format!("schema = {SCHEMA}")),
        "the file carries the version mark: {text}"
    );
    assert!(
        text.contains("[[tunnel]]"),
        "the tunnels are tables: {text}"
    );

    // A tunnel of the same name is **replaced**, and not added beside it.
    let mut changed = tunnel("postgres", "local", 15432);
    changed.remote_port = 6432;
    store.save_tunnel(changed).unwrap();
    let tunnels = store.tunnels().unwrap();
    assert_eq!(tunnels.len(), 2, "the tunnel was replaced, not added");
    assert_eq!(tunnels[0].remote_port, 6432);

    // And it can be taken away again.
    store.remove_tunnel("socks").unwrap();
    let tunnels = store.tunnels().unwrap();
    assert_eq!(tunnels.len(), 1);
    assert_eq!(tunnels[0].name, "postgres");
}

#[test]
fn a_file_that_does_not_parse_is_set_aside_and_never_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, "schema = 1\n\n[[tunnel]]\nname = \"broken\n").unwrap();

    let store = store(dir.path());
    let error = store.tunnels().unwrap_err();

    // The error names the file's **new** name.
    let TunnelsFileError::Parse {
        path: set_aside,
        detail,
    } = &error
    else {
        panic!("a file that does not parse is a parse error: {error:?}");
    };
    assert!(
        !detail.is_empty(),
        "the error says what the parser said: {error}"
    );
    assert!(
        set_aside
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("tunnels.toml.bad-"),
        "the file is set aside under a name that says so: {}",
        set_aside.display()
    );

    // The bytes are **not** deleted: they are in the file under the new name.
    assert!(!path.exists(), "the broken file is not where it was");
    assert!(set_aside.exists(), "the bytes are still there");
    let kept = std::fs::read_to_string(set_aside).unwrap();
    assert!(
        kept.contains("name = \"broken"),
        "the set-aside file holds the bytes that were there: {kept}"
    );
}

#[test]
fn the_file_is_written_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    store
        .save_tunnel(tunnel("postgres", "local", 15432))
        .unwrap();

    let path: PathBuf = dir.path().join(FILE_NAME);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the tunnels file is owner-only, and not {mode:o}"
        );
    }
    #[cfg(not(unix))]
    {
        // Windows has no Unix mode: the permissions of a file are the
        // **ACL** of its directory, and there is no `chmod` to read. The
        // claim is therefore **not checked on this platform**, and it is said
        // here rather than passed silently.
        eprintln!(
            "skipped: the owner-only mode is a Unix permission and this platform has no mode to read"
        );
        assert!(path.exists());
    }
}

#[test]
fn a_newer_schema_is_refused_with_its_number() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, "schema = 99\n\n[[tunnel]]\nname = \"a\"\n").unwrap();

    let store = store(dir.path());
    let error = store.tunnels().unwrap_err();

    let TunnelsFileError::Schema { found, path: file } = &error else {
        panic!("a file of another schema is refused: {error:?}");
    };
    assert_eq!(*found, 99, "the error carries the schema it found");
    assert_eq!(file, &path, "the error names the file");
    assert!(
        path.exists(),
        "a file of another schema is **left where it is**: it may be newer than this build"
    );
    assert!(
        error.to_string().contains("99"),
        "the message carries the number: {error}"
    );
}

#[test]
fn an_existing_bookmark_with_tunnels_still_parses() {
    let dir = tempfile::tempdir().unwrap();
    let bookmarks = dir.path().join("bookmarks.toml");
    std::fs::write(&bookmarks, BOOKMARKS_WITH_A_TUNNEL).unwrap();

    let store = BookmarkStore::with_settings(bookmarks.clone(), dir.path().join("settings.toml"));
    let loaded = store.load().unwrap();
    assert_eq!(loaded.len(), 1, "the bookmark is there");
    assert_eq!(loaded[0].tunnels.len(), 1, "the tunnel is there");
    let t = &loaded[0].tunnels[0];
    assert_eq!(t.name, "postgres");
    assert_eq!(t.kind, "local");
    assert_eq!(t.bind, "127.0.0.1");
    assert_eq!(t.local_port, 15432);
    assert_eq!(t.remote_host, "localhost");
    assert_eq!(t.remote_port, 5432);
    assert!(t.autostart);
    assert_eq!(t.label, "postgres");
    // The three new fields are their defaults, not an error.
    assert!(!t.exit_on_failure);
    assert!(!t.gateway_ports);
    assert_eq!(t.socks_user, "");
    // A key this build does not know is **kept**.
    assert_eq!(
        t.passthrough.get("keepalive").and_then(|v| v.as_bool()),
        Some(true),
        "the key the file has and this build does not know is kept"
    );

    // And the same file, **through a save**, still holds the same tunnel.
    let mut bookmark = loaded[0].clone();
    bookmark.note = "touched".to_string();
    store.upsert(bookmark).unwrap();

    let again = store.load().unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].tunnels.len(), 1, "the tunnel survived the save");
    assert_eq!(
        again[0].tunnels[0], loaded[0].tunnels[0],
        "the tunnel is the same"
    );
    let text = std::fs::read_to_string(&bookmarks).unwrap();
    assert!(
        text.contains("keepalive = true"),
        "the unknown key was not deleted by the save: {text}"
    );
}

#[test]
fn the_tunnels_file_and_a_bookmarks_tunnel_are_the_same_shape() {
    // The two files are deserialised into the **same** type, so a tunnel
    // means the same thing whether it rides a bookmark or stands on its own.
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let spec = tunnel("postgres", "local", 15432);
    store.save_tunnel(spec.clone()).unwrap();

    let from_file = store.tunnel("postgres").unwrap().unwrap();
    assert_eq!(
        from_file, spec,
        "the tunnel that came out of the file is the one that went in"
    );

    // And the same type is what a bookmark carries.
    let bookmark = Bookmark {
        name: "web-1".to_string(),
        tunnels: vec![spec],
        ..Bookmark::default()
    };
    assert_eq!(bookmark.tunnels[0], from_file);
}

/// The **order** of the tunnels is the file's order — and the file keeps it.
#[test]
fn the_order_of_the_tunnels_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    store.save_tunnel(tunnel("one", "local", 8080)).unwrap();
    store.save_tunnel(tunnel("two", "local", 8081)).unwrap();
    store.save_tunnel(tunnel("three", "local", 8082)).unwrap();

    let names = |store: &TunnelStore| -> Vec<String> {
        store
            .tunnels()
            .unwrap()
            .iter()
            .map(|t| t.name.clone())
            .collect::<Vec<String>>()
    };
    assert_eq!(names(&store), vec!["one", "two", "three"]);

    // The order a person arranged is written back, and it is read back.
    store
        .save_order(&["three".to_string(), "one".to_string(), "two".to_string()])
        .unwrap();
    assert_eq!(names(&store), vec!["three", "one", "two"]);

    // A name the file does not hold is **ignored**: the order is the file's,
    // and a name that is not there is not a tunnel.
    store
        .save_order(&[
            "two".to_string(),
            "nowhere".to_string(),
            "three".to_string(),
            "one".to_string(),
        ])
        .unwrap();
    assert_eq!(names(&store), vec!["two", "three", "one"]);

    // A tunnel the order does not name keeps its place after the ones it
    // does — it is not dropped by a reorder.
    store.save_tunnel(tunnel("four", "local", 8083)).unwrap();
    store
        .save_order(&["four".to_string(), "one".to_string()])
        .unwrap();
    assert_eq!(names(&store), vec!["four", "one", "two", "three"]);
}
