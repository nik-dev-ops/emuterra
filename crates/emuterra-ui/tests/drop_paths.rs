//! What is proved here:
//!
//! * the quoting is the **target shell's** — POSIX single quotes for a remote
//!   session and for WSL, PowerShell's literal single quotes, `cmd`'s double
//!   quotes (`quote_path`, `Quoting::for_pane`);
//! * a multi-file drop is **one** write of the whole set, space-separated, and
//!   the twice-named list `winit` sends does not make it twice (`DragFiles`);
//! * **no Enter** — not one `\r` or `\n` in the bytes;
//! * a name with a **control character** is refused and sends **nothing**;
//! * **where** the pointer is decides what the drop means: the terminal
//!   writes, the Files page's remote pane and the SFTP sidebar upload into the
//!   folder under the pointer, the local pane ignores;
//!
//! No host and no network: the bytes land in a recording transport, exactly as
//! in `terminal_drop.rs`.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::cwd::Cwd;
use emuterra_ui::app::TerminalApp;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::drop_upload::{
    folder_under, paths_for_input, DragFiles, DropPlan, DropRegion, Dropped, Quoting,
};
use emuterra_ui::session::Session;
use emuterra_ui::transport::Transport;

/// A transport that keeps every byte the window wrote to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
    incoming: Arc<Mutex<Vec<u8>>>,
    remote: bool,
}

impl Recorder {
    fn new(remote: bool) -> (Recorder, Arc<Mutex<Vec<u8>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        (
            Recorder {
                written: Arc::clone(&written),
                incoming: Arc::new(Mutex::new(Vec::new())),
                remote,
            },
            written,
        )
    }
}

impl Transport for Recorder {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut incoming = self.incoming.lock().expect("the recorder's lock");
        if incoming.is_empty() {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        let count = incoming.len().min(buf.len());
        buf[..count].copy_from_slice(&incoming[..count]);
        incoming.drain(..count);
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        self.remote
    }
}

/// The window, in the mode the test asks for, over a recording transport.
///
/// `action` is `terminal.drop_action`.
fn an_app(action: &str, remote: bool, cwd: Option<&str>) -> (TerminalApp, Arc<Mutex<Vec<u8>>>) {
    let mut settings = Settings::default();
    settings
        .set("terminal.drop_action", action)
        .expect("both words are allowed values");
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let (recorder, written) = Recorder::new(remote);
    let session = Session::from_transport(Box::new(recorder), 80, 24);
    let mut app = TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tree(Vec::new(), "hosts".to_string())
    .with_settings(&settings);
    if let Some(path) = cwd {
        app.active_session_mut()
            .expect("the pane's session")
            .terminal_mut()
            .set_cwd(Some(Cwd {
                host: String::new(),
                path: path.to_string(),
            }));
    }
    (app, written)
}

/// A file on this machine, for the tests to drop.
fn a_file(name: &str, bytes: &[u8]) -> PathBuf {
    let directory = std::env::temp_dir().join("emuterra-drop-paths");
    std::fs::create_dir_all(&directory).expect("the directory is there");
    let path = directory.join(name);
    std::fs::write(&path, bytes).expect("the file is written");
    path
}

/// The bytes the recorder holds, as text.
fn written_text(written: &Arc<Mutex<Vec<u8>>>) -> String {
    let bytes = written.lock().expect("the recorder's lock").clone();
    String::from_utf8_lossy(&bytes).into_owned()
}

// ── the quoting ────────────────────────────────────────────────

/// A **POSIX** shell: single quotes, and an apostrophe is `'\''`.
#[test]
fn posix_quoting_wraps_in_single_quotes_and_escapes_an_apostrophe() {
    assert_eq!(
        Quoting::Posix.quote("/tmp/my file.txt"),
        "'/tmp/my file.txt'",
        "a space needs no escape of its own — the quotes are the escape"
    );
    assert_eq!(
        Quoting::Posix.quote(r"/tmp/it's.txt"),
        r"'/tmp/it'\''s.txt'",
        "the one spelling that leaves a literal apostrophe inside a quoted word"
    );
    for hostile in [
        r"/tmp/$(calc).txt",
        r"/tmp/a;b.txt",
        r"/tmp/a|b.txt",
        "/tmp/a*b.txt",
        "/tmp/a\nb.txt",
        "/tmp/`id`.txt",
    ] {
        let quoted = Quoting::Posix.quote(hostile);
        assert!(
            quoted.starts_with('\'') && quoted.ends_with('\''),
            "{quoted}"
        );
        // Everything the shell would expand stays **inside** the quotes.
        assert!(!quoted.contains("\\'\\'"), "{quoted}");
    }
}

/// **PowerShell**: single quotes, an apostrophe is **doubled** (`''`).
#[test]
fn powershell_quoting_doubles_the_apostrophe() {
    assert_eq!(
        Quoting::PowerShell.quote(r"C:\tmp\my file.txt"),
        "'C:\\tmp\\my file.txt'"
    );
    assert_eq!(
        Quoting::PowerShell.quote(r"C:\tmp\it's.txt"),
        "'C:\\tmp\\it''s.txt'",
        "the language's own escape inside a literal string"
    );
    assert_eq!(
        Quoting::PowerShell.quote(r"C:\tmp\$env:X.txt"),
        r"'C:\tmp\$env:X.txt'",
        "a single-quoted PowerShell string is literal: no expansion at all"
    );
}

/// **cmd**: double quotes — and a Windows name cannot hold one.
#[test]
fn cmd_quoting_wraps_in_double_quotes() {
    assert_eq!(
        Quoting::Cmd.quote(r"C:\tmp\my file.txt"),
        "\"C:\\tmp\\my file.txt\""
    );
    assert_eq!(
        Quoting::Cmd.quote(r"\\server\share\tëst file.txt"),
        "\"\\\\server\\share\\tëst file.txt\"",
        "a diacritic and a space travel whole"
    );
}

/// The quoting is chosen by the **shell that reads the line**.
#[test]
fn the_quoting_follows_the_panes_shell() {
    use std::ffi::OsStr;
    // A **remote** session is POSIX, whatever this machine runs.
    assert_eq!(Quoting::for_pane(true, None), Quoting::Posix);
    assert_eq!(
        Quoting::for_pane(true, Some(OsStr::new("cmd.exe"))),
        Quoting::Posix,
        "the remote program is not this machine's business; the remote shell is POSIX"
    );
    // A **local** pane is decided by its own program.
    for posix in ["bash", "/bin/bash", "bash.exe", "zsh", "fish"] {
        assert_eq!(
            Quoting::for_pane(false, Some(OsStr::new(posix))),
            Quoting::Posix,
            "{posix}"
        );
    }
    for pwsh in ["powershell", "powershell.exe", "pwsh", "pwsh.exe"] {
        assert_eq!(
            Quoting::for_pane(false, Some(OsStr::new(pwsh))),
            Quoting::PowerShell,
            "{pwsh}"
        );
    }
    assert_eq!(
        Quoting::for_pane(false, Some(OsStr::new("cmd.exe"))),
        Quoting::Cmd
    );
    // **WSL** runs a POSIX shell even though it starts from a Windows program.
    assert_eq!(
        Quoting::for_pane(false, Some(OsStr::new("wsl.exe"))),
        Quoting::Posix,
        "the owner's WSL tab is quoted for bash, not for cmd"
    );
    // A program nothing knows falls back to the host platform — one answer,
    // stated rather than guessed.
    let expected = if cfg!(windows) {
        Quoting::Cmd
    } else {
        Quoting::Posix
    };
    assert_eq!(
        Quoting::for_pane(false, Some(OsStr::new("nu.exe"))),
        expected
    );
    assert_eq!(Quoting::for_pane(false, None), expected);
}

// ── the write ─────────────────────────────────────────

/// A drop on the terminal writes the quoted path and **no Enter**.
#[test]
fn a_drop_on_the_terminal_writes_the_quoted_path_and_no_enter() {
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let local = a_file("my report.txt", b"bytes\n");
    app.on_dropped_file_at(local.clone(), DropRegion::Terminal);
    let text = written_text(&written);
    let quoted = Quoting::Posix.quote(&local.to_string_lossy());
    assert!(text.contains(&quoted), "wrote {text:?}, wanted {quoted:?}");
    assert!(
        !text.contains('\n') && !text.contains('\r'),
        "not one Enter: {text:?}"
    );
    assert!(
        !text.contains("\x1b]0") && !text.contains("\x07"),
        "no control sequence of its own beyond the paste bracket"
    );
    assert!(
        app.note.contains("Enter"),
        "the strip says nothing runs: {}",
        app.note
    );
    let _ = std::fs::remove_file(&local);
}

/// Several files of one drag are **one** write, space-separated.
#[test]
fn a_two_file_drop_writes_both_paths_once() {
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let first = a_file("my file.txt", b"one\n");
    let second = a_file("tëst.txt", b"two\n");
    // The drag names both on the way in, as Explorer's does.
    app.drag_hover(first.clone());
    app.drag_hover(second.clone());
    // …and then one `DroppedFile` per file, as `winit` sends them.
    app.on_drag_dropped(first.clone(), DropRegion::Terminal);
    app.on_drag_dropped(second.clone(), DropRegion::Terminal);
    let text = written_text(&written);
    let a = Quoting::Posix.quote(&first.to_string_lossy());
    let b = Quoting::Posix.quote(&second.to_string_lossy());
    assert!(text.contains(&a) && text.contains(&b), "wrote {text:?}");
    assert_eq!(
        text.matches(&a).count(),
        1,
        "the set is written once, not once per file: {text:?}"
    );
    assert!(
        text.contains(&format!("{a} {b}")),
        "space-separated: {text:?}"
    );
    assert!(!text.contains('\n') && !text.contains('\r'), "{text:?}");
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

/// A name with a **control character** is refused, and nothing is sent.
#[test]
fn a_control_character_in_a_name_sends_nothing() {
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    // A name a server could have made: the newline would be a second line.
    let hostile = PathBuf::from("/tmp/a\nb.txt");
    app.on_dropped_file_at(hostile, DropRegion::Terminal);
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "not one byte reached the shell: {:?}",
        written_text(&written)
    );
    assert!(
        app.note.contains("control"),
        "the strip says why nothing happened: {}",
        app.note
    );
}

/// The pure half of the same rule: a set with one bad name writes nothing.
#[test]
fn paths_for_input_refuses_a_control_character() {
    let good = vec![PathBuf::from("/tmp/ok.txt")];
    assert_eq!(
        paths_for_input(&good, Quoting::Posix).as_deref(),
        Some("'/tmp/ok.txt' "),
        "the trailing space is what keeps two drops from gluing into one token"
    );
    let tab = [PathBuf::from("/tmp/a\tb.txt")];
    assert!(
        paths_for_input(&tab, Quoting::Posix).is_none(),
        "a tab is a control character"
    );
    let esc = [PathBuf::from("/tmp/a\u{1b}b.txt")];
    assert!(
        paths_for_input(&esc, Quoting::Posix).is_none(),
        "an ESC is a control character"
    );
    // A space and a diacritic are ordinary and are quoted.
    let ordinary = [PathBuf::from("/tmp/my tëst.txt")];
    assert!(paths_for_input(&ordinary, Quoting::Posix).is_some());
}

/// **Bracketed paste** when the program asked for it, raw bytes when it did
/// not.
#[test]
fn the_write_is_bracketed_only_when_the_program_asked() {
    // Asked for: mode 2004 is on.
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    app.active_session_mut()
        .expect("the pane")
        .terminal_mut()
        .advance(b"\x1b[?2004h");
    let local = a_file("bracket.txt", b"bytes\n");
    app.on_dropped_file_at(local.clone(), DropRegion::Terminal);
    let text = written_text(&written);
    assert!(
        text.starts_with("\x1b[200~") && text.ends_with("\x1b[201~"),
        "the bracket the program asked for: {text:?}"
    );
    let _ = std::fs::remove_file(&local);

    // Not asked for: the path is written with no marker at all.
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let local = a_file("plain.txt", b"bytes\n");
    app.on_dropped_file_at(local.clone(), DropRegion::Terminal);
    let text = written_text(&written);
    assert!(
        !text.contains("\x1b[200~"),
        "a program that did not ask gets the bytes: {text:?}"
    );
    let _ = std::fs::remove_file(&local);
}

// ── the routing ───────────────────────────────────────────────

/// The drag's list is flushed **once**: winit names every file twice.
#[test]
fn the_drag_list_is_flushed_once_and_cancelled_cleanly() {
    let first = PathBuf::from("/tmp/one.txt");
    let second = PathBuf::from("/tmp/two.txt");
    let mut bag = DragFiles::default();
    bag.hover(first.clone());
    bag.hover(second.clone());
    bag.hover(first.clone());
    assert_eq!(
        bag.hovered(),
        &[first.clone(), second.clone()],
        "the entered list is the set, in order, without a repeat"
    );
    assert_eq!(
        bag.drop(first.clone()),
        Some(vec![first.clone(), second.clone()]),
        "the first drop carries the whole drag"
    );
    assert_eq!(
        bag.drop(second.clone()),
        None,
        "the second DroppedFile of the same drag is nothing"
    );
    // A new drag starts with its first hover.
    bag.hover(second.clone());
    assert_eq!(bag.hovered(), std::slice::from_ref(&second));
    // A drag that leaves names nothing.
    let mut bag = DragFiles::default();
    bag.hover(first.clone());
    bag.cancel();
    assert!(bag.hovered().is_empty(), "the drag left");
}

/// The **folder under the pointer**: a row that is a folder, else the pane's
/// current directory.
#[test]
fn the_folder_under_the_pointer_is_the_row_when_it_is_a_folder() {
    assert_eq!(
        folder_under("/srv/log", Some(("reports", true))),
        "/srv/log/reports",
        "the pointer named a directory, so that is where the file goes"
    );
    assert_eq!(
        folder_under("/srv/log", Some(("note.txt", false))),
        "/srv/log",
        "a file row is not a folder"
    );
    assert_eq!(
        folder_under("/srv/log", None),
        "/srv/log",
        "the empty space and the path field mean the folder the pane is in"
    );
    assert_eq!(
        folder_under("/", Some(("srv", true))),
        "/srv",
        "the root joined with a row is the row, not //"
    );
    assert_eq!(folder_under("/srv/log/", None), "/srv/log");
}

/// The **home marker** is a destination a remote list may report.
///
/// The browser starts in the session's home and its own path is then `.` — the
/// protocol's word for it, which `sftp-server` resolves and `~` does not. A
/// drop onto that list is a drop into that home, so the planner takes the
/// marker; what it still refuses is a relative name that is **not** the marker
/// and anything that walks out of the directory.
#[test]
fn a_drop_into_the_lists_home_folder_is_an_upload_and_not_a_refusal() {
    let directory = [PathBuf::from("/tmp/my file.txt")];
    let plan = emuterra_ui::drop_upload::plan_drop(true, Some("."), &directory[0], Dropped::File);
    match plan {
        DropPlan::Upload { remote, .. } => assert_eq!(
            remote, "./my file.txt",
            "the home marker joined with the name is the home's own path"
        ),
        other => panic!("the home marker was refused: {other:?}"),
    }
    let relative =
        emuterra_ui::drop_upload::plan_drop(true, Some("reports"), &directory[0], Dropped::File);
    assert!(
        matches!(relative, DropPlan::Refused { .. }),
        "a relative folder that is not the marker is still refused"
    );
    let escaping = emuterra_ui::drop_upload::plan_drop(
        true,
        Some("/srv/../etc"),
        &directory[0],
        Dropped::File,
    );
    assert!(
        matches!(escaping, DropPlan::Refused { .. }),
        "a directory that walks out of itself is still refused"
    );
}

/// A drop on the Files page's **local** pane is ignored with a sentence, and
/// a drop with **no named region** is the active pane's behaviour.
#[test]
fn the_local_pane_is_ignored_and_no_region_is_the_active_pane() {
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let local = a_file("ignored.txt", b"bytes\n");
    app.on_dropped_file_at(local.clone(), DropRegion::FilesLocal);
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "a local pane has no input line of the server's to write into"
    );
    assert!(!app.note.is_empty(), "the person is told why");
    // The recorder's transport has no SFTP channel, so the upload is answered
    // with the sentence that says so — and the fact the test wants is that the
    // drop went to the **transfer** rules and not to the shell: no path was
    // written, and no byte was sent.
    app.on_dropped_file_at(local.clone(), DropRegion::Other);
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "the fallback is an upload, and no byte to the shell: {:?}",
        written_text(&written)
    );
    assert!(
        !app.note.contains("Enter"),
        "the fallback is not the path write: {}",
        app.note
    );
    let _ = std::fs::remove_file(&local);
}

/// `terminal.drop_action = upload` puts the **** rule back.
#[test]
fn the_upload_mode_writes_no_byte_to_the_shell() {
    let (mut app, written) = an_app("upload", true, Some("/srv/log"));
    let local = a_file("old.txt", b"bytes\n");
    app.on_dropped_file_at(local.clone(), DropRegion::Terminal);
    assert!(
        written.lock().expect("the recorder's lock").is_empty(),
        "the old mode keeps its promise: {:?}",
        written_text(&written)
    );
    let _ = std::fs::remove_file(&local);
}

/// The **default** of the shipped build is the new behaviour — and the setting
/// has one authoritative source.
#[test]
fn the_shipped_default_writes_the_path() {
    let settings = Settings::default();
    assert_eq!(
        settings
            .get("terminal.drop_action")
            .and_then(|value| value.as_str()),
        Some("path"),
        "the default is path, not the old rule"
    );
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let local = a_file("default.txt", b"bytes\n");
    // The door the **window** uses, with no drag list behind it: one file.
    app.on_drag_dropped(local.clone(), DropRegion::Terminal);
    assert!(
        written_text(&written).contains(&Quoting::Posix.quote(&local.to_string_lossy())),
        "a drop writes its path by default"
    );
    let _ = std::fs::remove_file(&local);
}

// ── the preview ────────────────────────────────────

/// The sentence the catalogue says, in the language the window speaks.
fn said(key: &str) -> String {
    emuterra_session::i18n::current().t(key)
}

/// The sentence the catalogue says, with its placeholders filled in.
fn said_with(key: &str, args: &[(&str, &str)]) -> String {
    emuterra_session::i18n::current().t_with(key, args)
}

/// The **preview** of a drag over the terminal says the paths are inserted —
/// and it is read from the very plan the release carries out.
#[test]
fn the_preview_over_the_terminal_says_the_paths_are_inserted() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let first = a_file("preview one.txt", b"one\n");
    let second = a_file("preview two.txt", b"two\n");
    app.drag_hover(first.clone());
    app.drag_hover(second.clone());
    let preview = app
        .drop_preview(DropRegion::Terminal)
        .expect("the drag over the window has a preview");
    assert_eq!(
        preview.text,
        said_with("drop.preview.insert-few", &[("count", "2")])
    );
    assert!(
        preview.text.contains('2'),
        "the preview counts the files of the drag: {}",
        preview.text
    );
    assert_eq!(preview.row, None, "the terminal has no row to mark");
    // The plan the release carries out is the plan the preview was read from.
    let plans = app.drag_plans(&[first.clone(), second.clone()], DropRegion::Terminal);
    match &plans[..] {
        [DropPlan::WritePaths { count, .. }] => assert_eq!(
            *count, 2,
            "the preview counts the paths of the plan it was read from"
        ),
        other => panic!("the terminal writes the paths: {other:?}"),
    }
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

/// **One** file is counted as one — the counted trio's own first row.
#[test]
fn the_preview_counts_one_file_as_one() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("preview only.txt", b"one\n");
    app.drag_hover(only.clone());
    let preview = app
        .drop_preview(DropRegion::Terminal)
        .expect("the drag over the window has a preview");
    assert_eq!(
        preview.text,
        said_with("drop.preview.insert-one", &[("count", "1")])
    );
    let _ = std::fs::remove_file(&only);
}

/// A drop over the **local** pane is refused, and the preview says why
/// **before** the person lets go.
#[test]
fn the_preview_over_the_local_pane_says_why_the_drop_is_refused() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("preview refused.txt", b"one\n");
    app.drag_hover(only.clone());
    let preview = app
        .drop_preview(DropRegion::FilesLocal)
        .expect("the drag over the window has a preview");
    assert_eq!(
        preview.text,
        said("drop.local-pane"),
        "the refusal reason is the preview's own text"
    );
    assert_eq!(preview.row, None, "a local pane has no row to mark");
    // And the plan the release carries out is the refusal itself.
    let plans = app.drag_plans(std::slice::from_ref(&only), DropRegion::FilesLocal);
    assert!(
        matches!(plans[..], [DropPlan::Ignored { .. }]),
        "the local pane refuses: {plans:?}"
    );
    let _ = std::fs::remove_file(&only);
}

/// A drag that **left** takes its preview with it.
#[test]
fn a_cancelled_drag_has_no_preview() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("preview cancelled.txt", b"one\n");
    app.drag_hover(only.clone());
    assert!(
        app.drop_preview(DropRegion::Terminal).is_some(),
        "the drag is over the window"
    );
    app.drag_cancelled();
    assert!(
        app.drop_preview(DropRegion::Terminal).is_none(),
        "the drag left, and its label went with it"
    );
    let _ = std::fs::remove_file(&only);
}

/// The preview of a drop in **upload** mode names the folder the files would
/// go to — the plan's own path, and not a second reading of the facts.
#[test]
fn the_preview_in_upload_mode_names_the_folder_the_files_would_go_to() {
    let (mut app, _written) = an_app("upload", true, Some("/srv/log"));
    let only = a_file("preview upload.txt", b"one\n");
    app.drag_hover(only.clone());
    let preview = app
        .drop_preview(DropRegion::Terminal)
        .expect("the drag over the window has a preview");
    let expected = said_with(
        "drop.preview.upload-one",
        &[("count", "1"), ("target", "TARGET")],
    );
    let head = expected
        .split("TARGET")
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_string();
    assert!(
        preview.text.starts_with(&head),
        "the preview says the files are uploaded: {}",
        preview.text
    );
    assert!(
        preview.text.ends_with("/srv/log"),
        "the preview names the folder of the plan: {}",
        preview.text
    );
    assert!(
        preview.text.contains("/srv/log"),
        "the preview names the folder of the plan: {}",
        preview.text
    );
    let _ = std::fs::remove_file(&only);
}

/// The **release** and the **preview** are one answer: the paths the preview
/// counted are the paths the release writes.
#[test]
fn the_release_does_what_the_preview_said() {
    let (mut app, written) = an_app("path", true, Some("/srv/log"));
    let first = a_file("release one.txt", b"one\n");
    let second = a_file("release two.txt", b"two\n");
    app.drag_hover(first.clone());
    app.drag_hover(second.clone());
    let preview = app
        .drop_preview(DropRegion::Terminal)
        .expect("the drag over the window has a preview");
    // The release.
    app.on_drag_dropped(first.clone(), DropRegion::Terminal);
    let text = written_text(&written);
    let a = Quoting::Posix.quote(&first.to_string_lossy());
    let b = Quoting::Posix.quote(&second.to_string_lossy());
    assert!(
        text.contains(&a) && text.contains(&b),
        "the release wrote the paths the preview counted: {text:?}"
    );
    assert!(
        preview.text.contains('2'),
        "and the preview said how many: {}",
        preview.text
    );
    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

/// The preview is **painted**: the label is drawn beside the pointer, before
/// the drag is released.
#[test]
fn the_preview_is_painted_beside_the_pointer() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("painted preview.txt", b"one\n");
    // The frame is painted first: the region a point names is read from the
    // frame's own hit map, and a window that has never drawn has no map.
    let _ = app.paint_frame((1280, 720));
    // The pointer is somewhere in the window — over the terminal grid.
    app.on_pointer_moved(700.0, 300.0);
    app.drag_hover(only.clone());
    app.refresh_drop_preview();
    let chrome = app.paint_frame((1280, 720));
    let label = chrome
        .labels
        .iter()
        .find(|label| label.text.contains("file path"));
    assert!(
        label.is_some(),
        "the preview is drawn as a label: {:?}",
        chrome
            .labels
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>()
    );
    // The capture the evidence folder carries: the label the frame drew.
    println!(
        "preview label: {}",
        label.map(|label| label.text.as_str()).unwrap_or_default()
    );
    let _ = std::fs::remove_file(&only);
}

/// The preview's label is drawn at the **live** pointer position — the one
/// the platform reports now — and not at the cursor the window remembers.
///
/// `winit` sends no `CursorMoved` during an OLE drag, so the remembered
/// cursor is the place the pointer was **before** the drag began, and
/// `CursorLeft` clears it altogether. The label that says what the release
/// will do has to be drawn beside the pointer that is doing it.
#[test]
fn the_preview_label_is_drawn_at_the_live_pointer() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("live anchor.txt", b"one\n");
    // The frame is painted first: the region a point names is read from the
    // frame's own hit map.
    let _ = app.paint_frame((1280, 720));
    // The pointer was **here** before the drag began.
    app.on_pointer_moved(700.0, 300.0);
    app.drag_hover(only.clone());
    // The pointer is **there** now: the drag moved it.
    assert!(
        app.refresh_drop_preview_at(Some((420.0, 180.0))),
        "the first preview asks for a frame"
    );
    assert_eq!(
        app.drop_preview_anchor(),
        Some((420.0, 180.0)),
        "the label is drawn beside the live pointer, not beside the remembered cursor"
    );
    // The same place again: nothing changed, and the window is not asked for
    // a frame it does not need.
    assert!(
        !app.refresh_drop_preview_at(Some((420.0, 180.0))),
        "an unchanged preview at an unchanged anchor asks for no frame"
    );
    // The pointer **moved**: the label moves with it, and that is a change.
    assert!(
        app.refresh_drop_preview_at(Some((430.0, 190.0))),
        "a moved anchor asks for a frame"
    );
    assert_eq!(
        app.drop_preview_anchor(),
        Some((430.0, 190.0)),
        "the anchor follows the pointer"
    );
    let _ = std::fs::remove_file(&only);
}

/// The label **stays** when the pointer leaves the window: `CursorLeft`
/// clears the remembered cursor, and the drag is still over the window.
#[test]
fn the_preview_label_survives_the_pointer_leaving_the_window() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("cursor left.txt", b"one\n");
    let _ = app.paint_frame((1280, 720));
    app.on_pointer_moved(700.0, 300.0);
    app.drag_hover(only.clone());
    app.refresh_drop_preview_at(Some((500.0, 220.0)));
    // `CursorLeft`: the window's remembered cursor is gone.
    app.cursor = None;
    let chrome = app.paint_frame((1280, 720));
    assert!(
        chrome
            .labels
            .iter()
            .any(|label| label.text.contains("file path")),
        "the label went away with the remembered cursor: {:?}",
        chrome
            .labels
            .iter()
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        app.drop_preview_anchor(),
        Some((500.0, 220.0)),
        "the anchor is the live point, not the cleared cursor"
    );
    let _ = std::fs::remove_file(&only);
}

/// A drag that **left** takes its label and its anchor with it.
#[test]
fn a_drag_that_left_leaves_no_anchor() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let only = a_file("gone.txt", b"one\n");
    let _ = app.paint_frame((1280, 720));
    app.drag_hover(only.clone());
    app.refresh_drop_preview_at(Some((500.0, 220.0)));
    assert!(
        app.drop_preview_anchor().is_some(),
        "the drag has an anchor"
    );
    app.drag_cancelled();
    assert_eq!(
        app.drop_preview_anchor(),
        None,
        "the anchor of a drag that left is still there"
    );
    let _ = std::fs::remove_file(&only);
}

/// A **refused** transfer is kept in the **details**.
///
/// The strip is one line, it ellipsizes, and the next message takes it
/// away: a drop that could not happen left **no** reason anybody could
/// read again.
#[test]
fn a_refused_drop_is_kept_in_the_details() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    // A name a server could have made: the newline would be a second line.
    let hostile = PathBuf::from("/tmp/a\nb.txt");
    app.on_dropped_file_at(hostile, DropRegion::Terminal);
    assert!(
        app.note().contains("control"),
        "the strip says why nothing happened: {}",
        app.note()
    );
    // The strip says the next thing.
    app.say_event("something else happened");
    // The details keep the refusal.
    let notes = app.status_log().notes();
    assert!(
        notes.iter().any(|note| note.text.contains("control")),
        "the refusal is not in the details: {notes:?}"
    );
}

/// **A long note is never lost to the strip's ellipsis**: whichever producer
/// wrote it, the whole sentence is in the details once the window ticks.
#[test]
fn a_long_note_is_kept_whole_in_the_details() {
    let (mut app, _written) = an_app("path", true, Some("/srv/log"));
    let long = "the connection to web-1 (192.0.2.7) failed: Connection failed: No such host \
                is known. (os error 11001) while resolving the address of the host";
    app.note = long.to_string();
    app.tick();
    let notes = app.status_log().notes();
    assert!(
        notes.iter().any(|note| note.text.contains(long)),
        "the whole sentence is in the details: {notes:?}"
    );
    // A short note is chatter and is not kept.
    let before = notes.len();
    app.note = "a short one".to_string();
    app.tick();
    assert_eq!(app.status_log().notes().len(), before);
}
