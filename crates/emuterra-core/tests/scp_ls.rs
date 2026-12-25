use emuterra_core::scp::ls::{parse_ls, LsFlavour, LsKind, LsReason};
use emuterra_core::scp::{sh_quote, QuoteRefusal};

const GNU: &str = "total 24\n\
drwxr-xr-x  5 root root 4096 1700000000 .\n\
drwxr-xr-x 20 root root 4096 1700000001 ..\n\
drwxr-xr-x  2 web-1 staff 4096 1700000002 src\n\
-rw-r--r--  1 web-1 staff 1234 1700000003 readme.txt\n\
lrwxrwxrwx  1 web-1 staff   11 1700000004 current -> releases/42\n\
-rw-r--r--  1 web-1 staff    5 1700000005 two  spaces  here\n\
-rw-r--r--  1 web-1 staff    5 1700000006 a -> b\n\
-rw-r--r--  1 web-1 staff    5 1700000007 -rf\n\
-rwsr-xr-x  1 root root  100 1700000008 suid\n\
-rwxr-sr-x  1 root root  100 1700000009 sgid\n\
drwxrwxrwt  2 root root 4096 1700000010 tmp\n\
-rw-r--r--  1 root root    1 1700000011  lead\n\
-rw-r--r--  1 root root    1 1700000012 caf\u{e9} \u{65e5}\u{672c}\n\
crw-rw-rw-  1 root root 1, 3 1700000013 null\n";

#[test]
fn gnu_listing() {
    let r = parse_ls(GNU, LsFlavour::GnuEpoch, 2026);
    let e: Vec<_> = r.iter().map(|x| x.as_ref().unwrap()).collect();
    assert_eq!(e.len(), 12);
    assert_eq!(
        (e[0].name.as_str(), e[0].kind, e[0].mode),
        ("src", LsKind::Dir, 0o755)
    );
    assert_eq!(
        (e[1].size, e[1].mtime, e[1].owner.as_str()),
        (1234, 1700000003, "web-1")
    );
    assert_eq!(e[2].kind, LsKind::Symlink);
    assert_eq!(e[2].name, "current");
    assert_eq!(e[2].link_target.as_deref(), Some("releases/42"));
    assert_eq!(e[3].name, "two  spaces  here");
    assert_eq!(e[4].name, "a -> b");
    assert_eq!(e[4].link_target, None);
    assert_eq!(e[5].name, "-rf");
    assert_eq!(e[6].mode, 0o4755);
    assert_eq!(e[7].mode, 0o2755);
    assert_eq!(e[8].mode, 0o1777);
    assert_eq!(e[9].name, " lead");
    assert_eq!(e[10].name, "caf\u{e9} \u{65e5}\u{672c}");
    assert_eq!(
        (e[11].kind, e[11].size, e[11].name.as_str()),
        (LsKind::Other, 0, "null")
    );
    assert!(e.iter().all(|x| !x.approximate_mtime));
}

#[test]
fn symlink_splits_on_last_arrow() {
    let r = parse_ls(
        "lrwxrwxrwx 1 a b 3 1 x -> y -> z\n",
        LsFlavour::GnuEpoch,
        2026,
    );
    let e = r[0].as_ref().unwrap();
    assert_eq!(e.name, "x -> y");
    assert_eq!(e.link_target.as_deref(), Some("z"));
}

const BUSYBOX: &str = "total 8\n\
drwxr-xr-x    2 root     root          4096 Jan  1 00:00 etc\n\
-rw-r--r--    1 root     root           512 Mar  5  2020 old file\n";

#[test]
fn plain_listing() {
    let r = parse_ls(BUSYBOX, LsFlavour::Plain, 2026);
    let a = r[0].as_ref().unwrap();
    assert_eq!(a.name, "etc");
    assert!(a.approximate_mtime);
    assert_eq!(a.mtime, 1767225600);
    let b = r[1].as_ref().unwrap();
    assert_eq!(b.name, "old file");
    assert_eq!(b.mtime, 1583366400);
}

#[test]
fn garbage_lines_error_without_losing_others() {
    let text =
        "hello\n-rw-r--r-- 1 a b notnum 1 x\n-rw-r--r-- 1 a b 1 zz x\n-rw-r--r-- 1 a b 1 5\n\
                -rw-r--r-- 1 a b 1 5 ok\n\u{0}\u{1}\n-qq-r--r-- 1 a b 1 5 n\n";
    let r = parse_ls(text, LsFlavour::GnuEpoch, 2026);
    assert_eq!(r.len(), 7);
    assert_eq!(r[0].as_ref().unwrap_err().reason, LsReason::TooFewFields);
    assert_eq!(r[1].as_ref().unwrap_err().reason, LsReason::BadSize);
    assert_eq!(r[2].as_ref().unwrap_err().reason, LsReason::BadDate);
    assert_eq!(r[3].as_ref().unwrap_err().reason, LsReason::EmptyName);
    assert_eq!(r[4].as_ref().unwrap().name, "ok");
    assert!(r[5].is_err());
    assert_eq!(r[6].as_ref().unwrap_err().reason, LsReason::BadPermissions);
    assert_eq!(r[6].as_ref().unwrap_err().line_no, 7);
}

#[cfg(unix)]
fn corpus() -> Vec<&'static str> {
    vec![
        "plain",
        "with space",
        "it's",
        "\"dq\"",
        "$(touch x)",
        "`id`",
        "a\nb",
        "-rf",
        "*",
        "",
        "'",
        "''",
        "a\\b",
        "\u{e9}\u{65e5}",
        "; rm -rf /",
        "~",
        "!x",
        "a\tb",
    ]
}

#[test]
fn quote_shapes() {
    assert_eq!(sh_quote(b"").unwrap(), "''");
    assert_eq!(sh_quote(b"it's").unwrap(), "'it'\\''s'");
    assert_eq!(sh_quote(b"-rf").unwrap(), "'-rf'");
}

#[test]
fn quote_refusals() {
    assert_eq!(sh_quote(b"a\xffb"), Err(QuoteRefusal::NotUtf8));
    assert_eq!(sh_quote(b"a\0b"), Err(QuoteRefusal::Nul));
}

// Unix-only by nature: it feeds the quoted name to `/bin/sh`, and Windows has no
// POSIX shell at that path (the quoting is for the remote Unix shell).
#[cfg(unix)]
#[test]
fn quote_survives_a_real_shell() {
    for name in corpus() {
        let q = sh_quote(name.as_bytes()).unwrap();
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("printf %s {q}"))
            .output()
            .unwrap();
        assert_eq!(out.stdout, name.as_bytes(), "name {name:?}");
    }
}

/// GNU `--quoting-style=escape` keeps a name with a newline on ONE
/// line, so it cannot forge a second entry; the escapes are undone for the name.
#[test]
fn an_escaped_newline_in_a_name_cannot_forge_an_entry() {
    let listing = concat!(
        "total 8\n",
        r"-rw-r--r--  1 web-1 staff 5 1700000000 x\n-rwxr-xr-x\ 1\ root\ root\ 9\ 1700000001\ forged",
        "\n",
        r"-rw-r--r--  1 web-1 staff 5 1700000002 caf\303\251\ \\\ x",
        "\n",
    );
    let r = parse_ls(listing, LsFlavour::GnuEpoch, 2026);
    let e: Vec<_> = r.iter().map(|x| x.as_ref().unwrap()).collect();
    assert_eq!(e.len(), 2, "one entry per real file: {e:?}");
    assert!(
        e[0].name.starts_with("x\n-rwxr-xr-x 1 root"),
        "{:?}",
        e[0].name
    );
    assert_eq!(e[0].size, 5);
    assert_eq!(e[1].name, "caf\u{e9} \\ x");
}
