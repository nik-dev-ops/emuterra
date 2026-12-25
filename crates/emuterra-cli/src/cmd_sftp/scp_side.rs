//! `emt sftp` over **SCP** (`--scp`, `sftp.mode`, a bookmark's pin): the
//! same commands as the SFTP session where SCP can do them, through
//! [`ScpFiles`] (exec commands on the session's own connection) and the
//! one-by-one SCP transfers. `ln`, `readlink` and `df` need SFTP and say so.

use std::path::PathBuf;

use emuterra_core::scp::ScpFiles;
use emuterra_core::sftp::{DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles};
use emuterra_core::transfer::{Direction, QueuedTransfer};

use super::{mode_string, one_argument, Fault};
use crate::cmd_transfer::{self, Progress, ScpConn};
use crate::Ctx;

/// The session the SCP commands run in.
pub(super) struct ScpSession {
    pub conn: ScpConn,
    pub files: cmd_transfer::Files,
    pub alias: String,
    pub remote_dir: String,
    pub local_dir: PathBuf,
    pub sink: Progress,
}

fn remote(session: &ScpSession, argument: &str) -> String {
    if argument.starts_with('/') {
        argument.to_string()
    } else if argument.is_empty() {
        session.remote_dir.clone()
    } else {
        format!("{}/{}", session.remote_dir.trim_end_matches('/'), argument)
    }
}

fn files_of(session: &ScpSession) -> ScpFiles {
    ScpFiles::over(session.conn.channels.clone())
}

/// Whether a remote path is a **folder** that is there already.
///
/// A path that ends in `/` says so by itself; the rest is asked of the
/// server. A path that is not there is not a folder — the upload makes it.
fn remote_is_directory(session: &ScpSession, path: &str) -> bool {
    if path.ends_with('/') {
        return true;
    }
    let mut files = files_of(session);
    files
        .stat(path)
        .is_ok_and(|entry| entry.kind == RemoteEntryKind::Directory)
}

fn fault(error: emuterra_core::sftp::SftpFault) -> Fault {
    Fault::Remote(error.sentence())
}

fn kind_of(entry: &RemoteEntry) -> &'static str {
    match entry.kind {
        RemoteEntryKind::Directory => "directory",
        RemoteEntryKind::File => "file",
        RemoteEntryKind::Symlink => "symlink",
        RemoteEntryKind::Other => "other",
    }
}

/// The server's working directory, as `pwd` prints it.
pub(super) fn server_cwd(channels: &emuterra_core::transfer::SessionChannels) -> String {
    channels
        .run_bytes("pwd", &[])
        .ok()
        .filter(|out| out.status == 0)
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|text| text.starts_with('/'))
        .unwrap_or_else(|| "/".to_string())
}

pub(super) fn run(ctx: &Ctx, session: &mut ScpSession, words: &[String]) -> Result<String, Fault> {
    let args = &words[1..];
    match words[0].as_str() {
        "ls" => ls(ctx, session, args),
        "cd" => cd(session, args),
        "lcd" => lcd(session, args),
        "pwd" => pwd(ctx, session),
        "get" => get(ctx, session, args),
        "put" => put(ctx, session, args),
        "mkdir" => {
            let path = remote(session, &one_argument(args, "mkdir", "PATH")?);
            files_of(session).mkdir(&path).map_err(fault)?;
            Ok(format!("✓ {path}\n"))
        }
        "touch" => {
            let path = remote(session, &one_argument(args, "touch", "PATH")?);
            files_of(session).create_file(&path).map_err(fault)?;
            Ok(format!("✓ {path}\n"))
        }
        "rm" => {
            let path = remote(session, &one_argument(args, "rm", "PATH")?);
            files_of(session).remove(&path, false).map_err(fault)?;
            Ok(format!("✓ {path}\n"))
        }
        "rmdir" => {
            let path = remote(session, &one_argument(args, "rmdir", "PATH")?);
            files_of(session).remove(&path, true).map_err(fault)?;
            Ok(format!("✓ {path}\n"))
        }
        "mv" => {
            if args.len() != 2 {
                return Err(Fault::Usage(format!(
                    "{}\n  {}\n",
                    crate::i18n::t("cmd.sftp.mv-needs-two"),
                    crate::i18n::t("cmd.sftp.mv-usage")
                )));
            }
            let (old, new) = (remote(session, &args[0]), remote(session, &args[1]));
            files_of(session).rename(&old, &new).map_err(fault)?;
            Ok(format!(
                "{}\n",
                crate::i18n::t_with("cmd.sftp.moved", &[("old", &old), ("new", &new)])
            ))
        }
        "cp" => cp(session, args),
        "chmod" => chmod(session, args),
        "stat" => stat(ctx, session, args),
        "compare" => {
            let (local, remote_arg) = super::compare::two_arguments(args)?;
            let show_hidden = session.files.settings.bool_or_default("sftp.hidden_files");
            let path = remote(session, &remote_arg);
            let listing = files_of(session).list(&path).map_err(fault)?;
            let items: Vec<super::compare::RemoteItem> = listing
                .entries
                .iter()
                .map(|entry| super::compare::RemoteItem {
                    name: entry.name.clone(),
                    is_dir: entry.kind == RemoteEntryKind::Directory,
                    size: entry.size,
                    mtime: entry.modified.unwrap_or(0),
                })
                .collect();
            super::compare::report(
                ctx,
                &local_path_of(session, &local),
                &path,
                &items,
                show_hidden,
            )
        }
        "ln" | "readlink" | "df" => Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with("cmd.sftp.scp-needs-sftp", &[("command", words[0].as_str())])
        ))),
        "help" => Ok(super::help()),
        other => Err(Fault::Usage(format!(
            "{}\n{}",
            crate::i18n::t_with("cmd.sftp.unknown-command", &[("command", other)]),
            super::help()
        ))),
    }
}

fn ls(ctx: &Ctx, session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    let mut show_hidden = session.files.settings.bool_or_default("sftp.hidden_files");
    let mut long = false;
    let mut target = String::new();
    for argument in args {
        match argument.as_str() {
            "-a" | "-A" => show_hidden = true,
            "-l" => long = true,
            other if other.starts_with('-') && other.len() > 1 => {
                return Err(Fault::Usage(format!(
                    "{}\n  {}\n",
                    crate::i18n::t_with("cmd.sftp.ls-option", &[("option", other)]),
                    crate::i18n::t("cmd.sftp.ls-options-hint")
                )))
            }
            other => target = other.to_string(),
        }
    }
    let path = remote(session, &target);
    let listing = files_of(session).list(&path).map_err(fault)?;
    let visible: Vec<&RemoteEntry> = listing
        .entries
        .iter()
        .filter(|entry| show_hidden || !entry.name.starts_with('.'))
        .collect();
    if ctx.json {
        let rows: Vec<serde_json::Value> = visible
            .iter()
            .map(|entry| {
                let permissions = entry.permissions.unwrap_or(0);
                serde_json::json!({
                    "name": entry.name,
                    "size": entry.size,
                    "permissions": permissions,
                    "mode": mode_string(permissions),
                    "uid": entry.uid,
                    "gid": entry.gid,
                    "mtime": entry.modified,
                    "type": kind_of(entry),
                })
            })
            .collect();
        let document = serde_json::json!({"command": "ls", "path": path, "entries": rows});
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    let mut text = String::new();
    for entry in visible {
        if long {
            text.push_str(&format!(
                "{} {:>10} {}\n",
                mode_string(entry.permissions.unwrap_or(0)),
                entry.size,
                entry.name
            ));
        } else {
            text.push_str(&format!("{}\n", entry.name));
        }
    }
    Ok(text)
}

fn cd(session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    let path = remote(session, &one_argument(args, "cd", "PATH")?);
    let entry = files_of(session).stat(&path).map_err(fault)?;
    if entry.kind != RemoteEntryKind::Directory {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with("cmd.sftp.not-a-directory", &[("path", &path)])
        )));
    }
    let quoted = emuterra_core::scp::sh_quote(path.as_bytes()).map_err(|_| {
        Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with("cmd.sftp.cannot-send-to-shell", &[("path", &path)])
        ))
    })?;
    let canonical = session
        .conn
        .channels
        .run_bytes(&format!("cd -- {quoted} && pwd"), &[])
        .ok()
        .filter(|out| out.status == 0)
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|text| text.starts_with('/'))
        .unwrap_or(path);
    session.remote_dir = canonical;
    Ok(String::new())
}

fn lcd(session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    let argument = one_argument(args, "lcd", "PATH")?;
    let path = local_path_of(session, &argument);
    if !path.is_dir() {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t_with(
                "cmd.sftp.not-a-directory",
                &[("path", &path.display().to_string())]
            )
        )));
    }
    session.local_dir = path;
    Ok(String::new())
}

fn local_path_of(session: &ScpSession, argument: &str) -> PathBuf {
    let path = std::path::Path::new(argument);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        session.local_dir.join(path)
    }
}

fn pwd(ctx: &Ctx, session: &ScpSession) -> Result<String, Fault> {
    if ctx.json {
        let document = serde_json::json!({"command": "pwd", "path": session.remote_dir});
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    Ok(format!("{}\n", session.remote_dir))
}

fn cp(session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    if args.len() != 2 {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t("cmd.sftp.scp-cp-one-file")
        )));
    }
    let source = remote(session, &args[0]);
    let mut destination = remote(session, &args[1]);
    let mut files = files_of(session);
    let src = files.stat(&source).map_err(fault)?;
    if src.kind == RemoteEntryKind::Directory {
        return Err(Fault::Usage(format!(
            "{}\n",
            crate::i18n::t("cmd.sftp.scp-cp-not-folders")
        )));
    }
    if let Ok(target) = files.stat(&destination) {
        if target.kind == RemoteEntryKind::Directory {
            destination = format!("{}/{}", destination.trim_end_matches('/'), src.name);
        } else {
            return Err(Fault::Usage(format!(
                "{}\n",
                crate::i18n::t_with(
                    "cmd.sftp.destination-there",
                    &[("destination", &destination)]
                )
            )));
        }
    }
    files.copy_file(&source, &destination).map_err(fault)?;
    Ok(format!(
        "{}\n",
        crate::i18n::t_with(
            "cmd.sftp.copied-with-way",
            &[
                ("source", &source),
                ("destination", &destination),
                ("bytes", &src.size.to_string()),
                ("how", &crate::i18n::t("cmd.sftp.copied-on-server")),
            ]
        )
    ))
}

fn chmod(session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    if args.len() != 2 {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.chmod-needs-two"),
            crate::i18n::t("cmd.sftp.chmod-usage")
        )));
    }
    let path = remote(session, &args[1]);
    let mut files = files_of(session);
    let entry = files.stat(&path).map_err(fault)?;
    let current = entry.permissions.unwrap_or(0);
    let is_directory = entry.kind == RemoteEntryKind::Directory;
    let wanted = super::parse_mode(&args[0], current & 0o7777, is_directory)? & 0o7777;
    files.set_permissions(&path, wanted).map_err(fault)?;
    Ok(format!(
        "{}\n",
        crate::i18n::t_with(
            "cmd.sftp.chmod-done",
            &[
                ("path", &path),
                ("mode", &mode_string((current & 0o170_000) | wanted),),
            ]
        )
    ))
}

fn stat(ctx: &Ctx, session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    let path = remote(session, &one_argument(args, "stat", "PATH")?);
    let entry = files_of(session).stat(&path).map_err(fault)?;
    let permissions = entry.permissions.unwrap_or(0);
    if ctx.json {
        let document = serde_json::json!({
            "command": "stat",
            "path": path,
            "size": entry.size,
            "permissions": permissions,
            "mode": mode_string(permissions),
            "uid": entry.uid,
            "gid": entry.gid,
            "mtime": entry.modified,
            "type": kind_of(&entry),
        });
        return Ok(serde_json::to_string_pretty(&document).unwrap_or_default() + "\n");
    }
    Ok(format!(
        "  path:  {path}\n  type:  {}\n  mode:  {}\n  size:  {}\n  mtime: {}\n",
        kind_of(&entry),
        mode_string(permissions),
        entry.size,
        entry.modified.unwrap_or(0)
    ))
}

fn level_of(session: &ScpSession) -> emuterra_transfer::verify::Verify {
    emuterra_transfer::verify::Verifier::from_settings(&session.files.settings).level()
}

fn get(ctx: &Ctx, session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    if args.is_empty() {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.get-needs-file"),
            crate::i18n::t("cmd.sftp.get-usage")
        )));
    }
    let path = remote(session, &args[0]);
    let entry = files_of(session).stat(&path).map_err(fault)?;
    let name = cmd_transfer::remote_name(&path);
    let destination = match args.get(1) {
        Some(argument) => local_path_of(session, argument),
        None => session.local_dir.clone(),
    };
    let local = if entry.kind == RemoteEntryKind::Directory {
        cmd_transfer::tree_root(&destination, &path)
    } else if let Some(argument) = args.get(1) {
        cmd_transfer::file_destination(&destination, argument, &name)
    } else {
        destination.join(&name)
    };
    let plan = [QueuedTransfer {
        source: path,
        destination: local.to_string_lossy().into_owned(),
        is_folder: entry.kind == RemoteEntryKind::Directory,
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    }];
    let report = cmd_transfer::scp_report(
        &session.conn,
        Direction::Download,
        &plan,
        level_of(session),
        &session.sink,
    );
    Ok(super::summary(ctx, "get", &session.alias, &report))
}

fn put(ctx: &Ctx, session: &mut ScpSession, args: &[String]) -> Result<String, Fault> {
    if args.is_empty() {
        return Err(Fault::Usage(format!(
            "{}\n  {}\n",
            crate::i18n::t("cmd.sftp.put-needs-file"),
            crate::i18n::t("cmd.sftp.put-usage")
        )));
    }
    let local = local_path_of(session, &args[0]);
    let metadata = std::fs::metadata(&local).map_err(|error| {
        Fault::NotFound(crate::i18n::t_with(
            "cmd.sftp.local-unreadable",
            &[
                ("path", &local.display().to_string()),
                ("error", &error.to_string()),
            ],
        ))
    })?;
    let name = local
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| local.to_string_lossy().into_owned());
    let destination = match args.get(1) {
        Some(argument) => {
            let path = remote(session, argument);
            if metadata.is_dir() {
                // The **merge** rule: a folder copied into a folder that
                // is there already lands under its own name — unless the
                // destination's own name is the folder's name, and then the two
                // sets of contents are merged into the one folder.
                if remote_is_directory(session, &path) {
                    emuterra_core::copy::tree_destination(&path, &name)
                        .unwrap_or_else(|_| path.clone())
                } else {
                    path
                }
            } else if remote_is_directory(session, &path) {
                // A **file** into a folder that is there already keeps its own
                // name: the folder is the destination, not the file's name.
                cmd_transfer::remote_join(&path, &name)
            } else {
                path
            }
        }
        None => format!("{}/{}", session.remote_dir.trim_end_matches('/'), name),
    };
    let plan = [QueuedTransfer {
        source: local.to_string_lossy().into_owned(),
        destination,
        is_folder: metadata.is_dir(),
        conflict: emuterra_core::transfer::ConflictRule::Overwrite,
    }];
    let report = cmd_transfer::scp_report(
        &session.conn,
        Direction::Upload,
        &plan,
        level_of(session),
        &session.sink,
    );
    Ok(super::summary(ctx, "put", &session.alias, &report))
}
