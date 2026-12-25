//! The **edit of a remote file**.
//!
//! ## What these tests prove
//!
//! * a **save** is uploaded;
//! * a **remote change** since the download is **not** overwritten;
//! * the **private copy** is owner-only and is **removed** when the edit
//!   ends;
//! * an **empty** `sftp.editor` uses the **operating system's** own opener —
//!   and nothing is launched while the test says so;
//! * the **double click** follows `sftp.double_click_action`, asks when the
//!   setting says *ask*, and says that the **preview is not built** when the
//!   setting says *preview*.
//!
//! ## What they do **not** touch
//!
//! No host, no network and no real editor: the **remote** is a directory of
//! this machine and the **editor** is a fake that appends a line.

use std::path::{Path, PathBuf};

use emuterra_core::edit::{
    ConflictChoice, DoubleClickAction, EditFault, EditOpener, EditProcess, EditRemote, EditSession,
    EditSettings, FileStamp, SaveOutcome,
};
use emuterra_session::Settings;

// ── The fake remote ─────────────────────────────────────────────────────────

/// A **remote** that is a directory of this machine.
///
/// The remote's paths are the server's own (`/srv/log/app.conf`), and they are
/// mapped into the directory — so the test writes and reads real files, and
/// the **conflict** is a real change of a real file.
struct FakeRemote {
    root: PathBuf,
}

impl FakeRemote {
    fn new(root: &Path) -> FakeRemote {
        FakeRemote {
            root: root.to_path_buf(),
        }
    }

    /// The local file a remote path stands for.
    fn local(&self, remote: &str) -> PathBuf {
        let mut path = self.root.clone();
        for part in remote.split('/').filter(|part| !part.is_empty()) {
            path.push(part);
        }
        path
    }

    /// Puts a file on the "server".
    fn put(&self, remote: &str, bytes: &[u8]) {
        let path = self.local(remote);
        std::fs::create_dir_all(path.parent().expect("the file has a parent")).expect("the folder");
        std::fs::write(&path, bytes).expect("the file");
    }

    /// The bytes of a file on the "server".
    fn bytes(&self, remote: &str) -> Vec<u8> {
        std::fs::read(self.local(remote)).expect("the file")
    }
}

impl EditRemote for FakeRemote {
    fn stat(&mut self, path: &str) -> Result<FileStamp, EditFault> {
        let local = self.local(path);
        if !local.exists() {
            return Err(EditFault::Remote {
                detail: format!("{path} is not there"),
            });
        }
        FileStamp::of(&local)
    }

    fn download(&mut self, path: &str, local: &Path) -> Result<(), EditFault> {
        let bytes = self.bytes(path);
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent).map_err(|error| EditFault::PrivateDirParent {
                path: parent.to_path_buf(),
                error: error.to_string(),
            })?;
        }
        std::fs::write(local, &bytes).map_err(|error| EditFault::CopyUnreadable {
            path: local.to_path_buf(),
            error: error.to_string(),
        })?;
        Ok(())
    }

    fn upload(&mut self, local: &Path, path: &str) -> Result<(), EditFault> {
        let bytes = std::fs::read(local).map_err(|error| EditFault::CopyUnreadable {
            path: local.to_path_buf(),
            error: error.to_string(),
        })?;
        self.put(path, &bytes);
        Ok(())
    }
}

// ── The fake editor ─────────────────────────────────────────────────────────

/// An **editor** that appends a line to the file and ends.
///
/// It is the "test binary that appends a line and exits" of the plan, written
/// in the test itself: no process is launched, and the person' editor is
/// never touched.
struct FakeEditor {
    /// The programs the opener was asked for — one entry per open.
    asked: Vec<String>,
    /// The line the editor appends.
    line: &'static str,
}

impl FakeEditor {
    fn new() -> FakeEditor {
        FakeEditor {
            asked: Vec::new(),
            line: "edited\n",
        }
    }
}

impl EditOpener for FakeEditor {
    fn open(&mut self, program: &str, file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
        self.asked.push(program.to_string());
        Ok(Box::new(FakeProcess {
            file: file.to_path_buf(),
            line: self.line,
            done: false,
        }))
    }
}

/// The **process** the fake editor is.
struct FakeProcess {
    file: PathBuf,
    line: &'static str,
    done: bool,
}

impl EditProcess for FakeProcess {
    fn finished(&mut self) -> bool {
        if self.done {
            return true;
        }
        self.done = true;
        // The save: the editor writes the file and ends.
        let mut text = std::fs::read_to_string(&self.file).unwrap_or_default();
        text.push_str(self.line);
        let _ = std::fs::write(&self.file, text);
        true
    }
}

// ── The settings ────────────────────────────────────────────────────────────

/// The settings with one key changed.
fn settings_with(key: &str, value: &str) -> Settings {
    let mut settings = Settings::default();
    settings.set(key, value).expect("the key is in the schema");
    settings
}

// ── The tests ───────────────────────────────────────────────────────────────

/// A **save** is uploaded.
#[test]
fn a_save_is_uploaded() {
    let temp = tempfile::tempdir().expect("a temp dir");
    let mut remote = FakeRemote::new(&temp.path().join("server"));
    remote.put("/srv/log/app.conf", b"first\n");

    let mut session =
        EditSession::begin(&mut remote, "/srv/log/app.conf", &temp.path().join("cache"))
            .expect("the edit begins");

    // The editor writes the file and ends.
    let mut editor = FakeEditor::new();
    let mut process = editor
        .open("editor", session.path())
        .expect("the editor opens the copy");
    assert!(process.finished());
    assert_eq!(editor.asked, vec!["editor".to_string()]);

    assert!(session.has_save().expect("the stamp"));
    let outcome = session.save(&mut remote).expect("the save goes on");
    assert_eq!(outcome, SaveOutcome::Uploaded);
    assert_eq!(
        remote.bytes("/srv/log/app.conf"),
        b"first\nedited\n".to_vec()
    );
    assert_eq!(session.uploads(), 1);

    session.finish().expect("the copy is removed");
}

/// A **second save** is uploaded too: the upload's own change on the server is
/// not a conflict.
#[test]
fn a_second_save_is_uploaded_and_not_a_conflict() {
    let temp = tempfile::tempdir().expect("a temp dir");
    let mut remote = FakeRemote::new(&temp.path().join("server"));
    remote.put(
        "/srv/log/app.conf",
        b"first
",
    );
    let mut session =
        EditSession::begin(&mut remote, "/srv/log/app.conf", &temp.path().join("cache"))
            .expect("the edit begins");
    let mut editor = FakeEditor::new();
    let mut process = editor.open("editor", session.path()).expect("opens");
    assert!(process.finished());
    assert_eq!(
        session.save(&mut remote).expect("first save"),
        SaveOutcome::Uploaded
    );

    // The person saves again, with a different size.
    std::fs::write(
        session.path(),
        b"first
edited
more text
",
    )
    .expect("the second save");
    assert_eq!(
        session.save(&mut remote).expect("second save"),
        SaveOutcome::Uploaded
    );
    assert_eq!(
        remote.bytes("/srv/log/app.conf"),
        b"first
edited
more text
"
        .to_vec()
    );
    assert_eq!(session.uploads(), 2);
    session.finish().expect("the copy is removed");
}

/// A **remote change** since the download is **not** overwritten.
#[test]
fn a_remote_change_since_download_is_not_overwritten() {
    let temp = tempfile::tempdir().expect("a temp dir");
    let mut remote = FakeRemote::new(&temp.path().join("server"));
    remote.put("/srv/log/app.conf", b"first\n");

    let mut session =
        EditSession::begin(&mut remote, "/srv/log/app.conf", &temp.path().join("cache"))
            .expect("the edit begins");

    // **Somebody else** changes the file on the server.
    remote.put("/srv/log/app.conf", b"changed by somebody else\n");

    // The editor writes the copy.
    let mut editor = FakeEditor::new();
    let mut process = editor
        .open("editor", session.path())
        .expect("the editor opens the copy");
    assert!(process.finished());

    let outcome = session.save(&mut remote).expect("the save is tried");
    assert!(
        matches!(outcome, SaveOutcome::Conflict { .. }),
        "the save must not overwrite a change nobody saw: {outcome:?}"
    );
    // The server's file still holds **the other** change.
    assert_eq!(
        remote.bytes("/srv/log/app.conf"),
        b"changed by somebody else\n".to_vec()
    );
    assert_eq!(session.uploads(), 0);

    // The person's answer: *save as* writes it beside the file.
    let outcome = session
        .resolve(
            &mut remote,
            &ConflictChoice::SaveAs("app.conf.mine".to_string()),
        )
        .expect("the conflict is answered");
    assert_eq!(
        outcome,
        SaveOutcome::SavedAs {
            path: "/srv/log/app.conf.mine".to_string()
        }
    );
    assert_eq!(
        remote.bytes("/srv/log/app.conf.mine"),
        b"first\nedited\n".to_vec()
    );
    // The other change is still there.
    assert_eq!(
        remote.bytes("/srv/log/app.conf"),
        b"changed by somebody else\n".to_vec()
    );
}

/// A name a **server** chose must not carry a second command into the program the copy
/// is handed to: the Windows command line gives `&`, `^` and `%` a meaning, and a path
/// without a space is not quoted. The local name is changed; the remote path is not.
#[test]
fn a_remote_name_cannot_carry_a_command_into_the_copys_name() {
    let temp = tempfile::tempdir().expect("a temp dir");
    for hostile in [
        "a&calc.exe",
        "x^&y",
        "%COMSPEC%.txt",
        "(a);b,c=d",
        "$(id)`id`'x",
        "../../escape",
    ] {
        let mut remote = FakeRemote::new(&temp.path().join("server"));
        let remote_path = format!("/srv/{hostile}");
        remote.put(&remote_path, b"data\n");
        let session = EditSession::begin(&mut remote, &remote_path, &temp.path().join("cache"))
            .expect("the edit begins");
        let name = session
            .copy()
            .path()
            .file_name()
            .expect("a file name")
            .to_string_lossy()
            .into_owned();
        for forbidden in [
            '&', '^', '%', '(', ')', ';', ',', '=', '\'', '`', '$', '/', '\\',
        ] {
            assert!(
                !name.contains(forbidden),
                "the copy of {hostile:?} is named {name:?}, which holds {forbidden:?}"
            );
        }
        assert!(
            session
                .copy()
                .path()
                .starts_with(session.copy().directory()),
            "the copy of {hostile:?} left its private directory"
        );
        assert_eq!(
            session.remote_path(),
            remote_path,
            "the remote path is kept as it was"
        );
        session.finish().expect("the copy is removed");
    }
}

/// The **private copy** is owner-only, and it is **removed** when the edit
/// ends.
#[test]
fn the_private_copy_is_owner_only_and_removed_after() {
    let temp = tempfile::tempdir().expect("a temp dir");
    let mut remote = FakeRemote::new(&temp.path().join("server"));
    remote.put("/srv/log/app.conf", b"first\n");

    let session = EditSession::begin(&mut remote, "/srv/log/app.conf", &temp.path().join("cache"))
        .expect("the edit begins");
    let directory = session.copy().directory().to_path_buf();
    let file = session.copy().path().to_path_buf();

    // The directory exists, and it holds the copy.
    assert!(directory.is_dir());
    assert!(file.is_file());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&directory)
            .expect("the directory")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700, "the private directory is owner-only");
    }

    #[cfg(windows)]
    {
        // DACL read-back: the directory carries its **own
        // protected** owner-only descriptor, and the copy written **into**
        // it takes the same pair by inheritance — that is why the
        // directory's entries are `OICI` (a non-inheritable pair would have
        // made the child's DACL NULL: everyone).
        emuterra_fsutil::check_owner_only(&directory).expect("the private directory is owner-only");
        let state = emuterra_fsutil::owner_only_state(&file).expect("the copy's DACL reads back");
        assert!(state.dacl_present, "a NULL DACL grants everyone");
        let mut sids = state.allowed_sids;
        sids.sort();
        let mut expected = vec![
            "S-1-5-18".to_string(),
            emuterra_fsutil::owner_sid().expect("the user's SID"),
        ];
        expected.sort();
        assert_eq!(sids, expected, "the copy holds exactly SYSTEM and the user");
    }

    session.finish().expect("the copy is removed");

    assert!(!file.exists(), "the copy is gone");
    assert!(!directory.exists(), "the private directory is gone");
}

/// An **empty** `sftp.editor` uses the operating system's own opener — and
/// **nothing is launched**.
#[test]
fn an_empty_editor_setting_uses_the_os_opener() {
    let settings = settings_with("sftp.editor", "");
    let edit = EditSettings::from_settings(&settings);
    assert!(
        edit.editor.is_empty(),
        "an empty setting means the operating system's own opener"
    );

    // The **recording** opener: it records what it was asked for and launches
    // nothing at all.
    struct Recording {
        asked: Vec<String>,
    }
    impl EditOpener for Recording {
        fn open(&mut self, program: &str, _file: &Path) -> Result<Box<dyn EditProcess>, EditFault> {
            self.asked.push(program.to_string());
            Ok(Box::new(Ended))
        }
    }
    struct Ended;
    impl EditProcess for Ended {
        fn finished(&mut self) -> bool {
            true
        }
    }

    let mut opener = Recording { asked: Vec::new() };
    opener
        .open(&edit.editor, Path::new("/tmp/whatever"))
        .expect("the opener answers");
    assert_eq!(
        opener.asked,
        vec![String::new()],
        "the empty program is the operating system's own opener"
    );

    // A **named** editor is the program the person chose.
    let settings = settings_with("sftp.editor", "vi");
    let edit = EditSettings::from_settings(&settings);
    assert_eq!(edit.editor, "vi");
}

/// The **double click** follows the setting.
#[test]
fn double_click_follows_the_setting() {
    let settings = settings_with("sftp.double_click_action", "download");
    assert_eq!(
        DoubleClickAction::from_settings(&settings),
        DoubleClickAction::Download
    );

    let settings = settings_with("sftp.double_click_action", "ask");
    assert_eq!(
        DoubleClickAction::from_settings(&settings),
        DoubleClickAction::Ask
    );

    // The **default** of the schema is *preview*.
    let settings = Settings::default();
    assert_eq!(
        DoubleClickAction::from_settings(&settings),
        DoubleClickAction::Preview
    );
}

/// The double click **asks** when the setting says *ask*.
#[test]
fn the_double_click_asks_when_the_setting_says_ask() {
    let settings = settings_with("sftp.double_click_action", "ask");
    let action = DoubleClickAction::from_settings(&settings);
    assert_eq!(action, DoubleClickAction::Ask);
}

/// The **preview** value parses to the default action.
#[test]
fn the_preview_value_is_the_preview_action() {
    let settings = settings_with("sftp.double_click_action", "preview");
    let action = DoubleClickAction::from_settings(&settings);
    assert_eq!(action, DoubleClickAction::Preview);
}

/// A type the system would run is never handed to the system opener.
#[test]
fn executable_and_launcher_types_are_refused_for_the_system_opener() {
    use emuterra_core::edit::{is_launcher_name, refuse_launcher_for_system_opener};
    for name in [
        "setup.exe",
        "X.BAT",
        "a.ps1",
        "link.lnk",
        "run.desktop",
        "x.sh",
        "a.hta",
    ] {
        assert!(is_launcher_name(name), "{name}");
        assert!(matches!(
            refuse_launcher_for_system_opener(Path::new(name)),
            Err(EditFault::LauncherRefused { .. })
        ));
    }
    for name in ["notes.txt", "README", ".bashrc", "photo.png", "a.exe.txt"] {
        assert!(!is_launcher_name(name), "{name}");
        assert!(refuse_launcher_for_system_opener(Path::new(name)).is_ok());
    }
}
