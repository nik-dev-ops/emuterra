//! `Host db-1 db-2` is two hosts that share the block's values. It listed only
//! `db-1`, and with the hostname `db-1`, port 22 and user `default`, because
//! the resolver demanded that **every** pattern of the line match instead of
//! any one.

use std::process::Output;

fn run(dir: &std::path::Path, args: &[&str]) -> Output {
    crate::test_profile::cli()
        .args(args)
        .arg("--ssh-config")
        .arg(dir.join("config"))
        .arg("--bookmarks")
        .arg(dir.join("bookmarks.toml"))
        .arg("--config")
        .arg(dir.join("settings.toml"))
        .env("NO_COLOR", "1")
        .output()
        .expect("emuterra starts")
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("config"),
        "Host db-1 db-2 *.glob !db-3\n  HostName 192.0.2.22\n  Port 2200\n  User ops\n",
    )
    .unwrap();
    dir
}

#[test]
fn every_alias_of_a_host_line_is_listed_with_the_blocks_values() {
    let dir = fixture();
    let o = run(dir.path(), &["hosts", "--json"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&o.stdout).unwrap();
    let aliases: Vec<&str> = rows.iter().map(|r| r["alias"].as_str().unwrap()).collect();
    assert_eq!(aliases, ["db-1", "db-2"], "{rows:?}");
    for row in &rows {
        assert_eq!(row["hostname"], "192.0.2.22", "{row}");
        assert_eq!(row["port"], 2200, "{row}");
        assert_eq!(row["user"], "ops", "{row}");
    }
}

#[test]
fn show_resolves_each_alias_of_a_host_line() {
    let dir = fixture();
    for alias in ["db-1", "db-2"] {
        let o = run(dir.path(), &["show", alias]);
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(
            o.status.success(),
            "{alias}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(out.contains("192.0.2.22"), "{alias}: {out}");
        assert!(out.contains("2200"), "{alias}: {out}");
    }
}
