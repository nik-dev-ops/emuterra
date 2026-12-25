//! Running a transfer plan over SCP.
//!
//! The engine's chunk-driven `Backend` does not fit SCP (one ordered stream per
//! file, no offsets), so in SCP mode the window's queue worker and the CLI's
//! `put`/`get` branch **once** on the mode and run the plan here: [`plan`]
//! walks folders (the local tree, or the remote one through [`ScpFiles`]) into
//! single-file [`ScpJob`]s, and [`run_job`] sends or fetches one file through
//! [`ScpBackend`] and checks its **size** afterwards.
//!
//! What SCP cannot do is said, not skipped: [`VERIFY_NOTE`] is the sentence for
//! the verification levels beyond the size, and [`ScpBackend::resume`] refuses.

use std::path::{Path, PathBuf};

use emuterra_sshcore::sync_session::SessionChannels;

use super::{ScpBackend, ScpFiles};
use crate::sftp::{DirectoryLister, RemoteEntryKind, RemoteFiles};
use crate::transfer::{Direction, QueuedTransfer};

/// The sentence for a verification level SCP cannot honour.
pub const VERIFY_NOTE: &str = "SCP checks the size only: the other verification levels need SFTP";

/// How deep a folder is followed.
const MAX_DEPTH: usize = 64;
/// Most entries one recursive SCP walk may plan.
const MAX_ENTRIES: usize = 1_000_000;
/// Longest one recursive SCP walk may take.
const MAX_WALK: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// One file to move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScpJob {
    /// The name a row shows.
    pub name: String,
    /// The path on this machine.
    pub local: PathBuf,
    /// The path on the server.
    pub remote: String,
    /// The size the source had when the plan was made.
    pub size: u64,
}

/// What a plan became: single-file jobs, and the transfers that never became
/// any (their index in the plan and the reason).
#[derive(Debug, Clone, Default)]
pub struct ScpPlan {
    /// The files, in plan order.
    pub jobs: Vec<ScpJob>,
    /// The refused transfers.
    pub refusals: Vec<(usize, String)>,
}

fn join_remote(dir: &str, leaf: &str) -> String {
    if dir.ends_with('/') {
        format!("{dir}{leaf}")
    } else {
        format!("{dir}/{leaf}")
    }
}

fn leaf_of(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

/// A server's name is usable as a local component only when the one shared
/// rule (`emuterra_sshfs::local_name_problem`) accepts it; a backslash and
/// control characters are refused on every platform.
fn safe_name(name: &str) -> bool {
    safe_name_for(name, emuterra_sshfs::NameTarget::ThisMachine)
}

fn safe_name_for(name: &str, target: emuterra_sshfs::NameTarget) -> bool {
    !name.contains('\\')
        && !name.chars().any(char::is_control)
        && emuterra_sshfs::local_name_problem(name.as_bytes(), target).is_none()
}

fn ensure_remote_dir(files: &mut ScpFiles, path: &str) -> Result<(), String> {
    match files.stat(path) {
        Ok(entry) if entry.kind == RemoteEntryKind::Directory => Ok(()),
        _ => files
            .mkdir(path)
            .map_err(|fault| format!("{path}: {}", fault.sentence())),
    }
}

/// Expands the plan into single-file jobs. Folders are created on the
/// destination side as they are walked.
pub fn plan(
    channels: &SessionChannels,
    direction: Direction,
    transfers: &[QueuedTransfer],
) -> ScpPlan {
    let mut files = ScpFiles::over(channels.clone());
    let mut out = ScpPlan::default();
    for (index, transfer) in transfers.iter().enumerate() {
        let result = match direction {
            Direction::Upload => plan_upload(&mut files, transfer, &mut out.jobs),
            Direction::Download => plan_download(
                &mut files,
                transfer,
                index,
                &mut out.jobs,
                &mut out.refusals,
            ),
        };
        if let Err(reason) = result {
            out.refusals.push((index, reason));
        }
    }
    out
}

fn plan_upload(
    files: &mut ScpFiles,
    transfer: &QueuedTransfer,
    jobs: &mut Vec<ScpJob>,
) -> Result<(), String> {
    let root = PathBuf::from(&transfer.source);
    let meta = std::fs::metadata(&root)
        .map_err(|error| format!("{} could not be read: {error}", transfer.source))?;
    if !transfer.is_folder {
        if !meta.is_file() {
            return Err(format!("{} is not a file", transfer.source));
        }
        jobs.push(ScpJob {
            name: leaf_of(&transfer.source),
            local: root,
            remote: transfer.destination.clone(),
            size: meta.len(),
        });
        return Ok(());
    }
    if !meta.is_dir() {
        return Err(format!("{} is not a folder", transfer.source));
    }
    ensure_remote_dir(files, &transfer.destination)?;
    let mut stack = vec![(root, transfer.destination.clone(), 0usize)];
    while let Some((dir, remote, depth)) = stack.pop() {
        if depth >= MAX_DEPTH {
            return Err(format!(
                "{} is deeper than {MAX_DEPTH} levels",
                dir.display()
            ));
        }
        let mut names: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
            .map_err(|error| format!("{} could not be read: {error}", dir.display()))?
            .filter_map(Result::ok)
            .filter_map(|entry| Some((entry.file_name().to_str()?.to_string(), entry.path())))
            .collect();
        names.sort();
        for (name, path) in names {
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            // A link is not copied: one side of it is followed and the other
            // is not, and a tree that followed it may loop.
            if meta.file_type().is_symlink() {
                continue;
            }
            let target = join_remote(&remote, &name);
            if meta.is_dir() {
                ensure_remote_dir(files, &target)?;
                stack.push((path, target, depth + 1));
            } else if meta.is_file() {
                jobs.push(ScpJob {
                    name: name.clone(),
                    local: path,
                    remote: target,
                    size: meta.len(),
                });
            }
        }
    }
    Ok(())
}

fn plan_download(
    files: &mut ScpFiles,
    transfer: &QueuedTransfer,
    index: usize,
    jobs: &mut Vec<ScpJob>,
    refusals: &mut Vec<(usize, String)>,
) -> Result<(), String> {
    let entry = files.stat(&transfer.source).map_err(|fault| {
        format!(
            "{} could not be read on the server: {}",
            transfer.source,
            fault.sentence()
        )
    })?;
    let local = PathBuf::from(&transfer.destination);
    if !(transfer.is_folder || entry.kind == RemoteEntryKind::Directory) {
        let root = local.parent().unwrap_or_else(|| Path::new(""));
        if let Err(error) = emuterra_fsutil::check_no_link_below(root, &local) {
            refusals.push((
                index,
                format!("{} was not copied: {error}", local.display()),
            ));
            return Ok(());
        }
        jobs.push(ScpJob {
            name: leaf_of(&transfer.source),
            local,
            remote: transfer.source.clone(),
            size: entry.size,
        });
        return Ok(());
    }
    std::fs::create_dir_all(&local)
        .map_err(|error| format!("{} could not be created: {error}", local.display()))?;
    let root = local.clone();
    let mut stack = vec![(transfer.source.clone(), local, 0usize)];
    let started = std::time::Instant::now();
    let mut seen = 0usize;
    while let Some((remote, local, depth)) = stack.pop() {
        if seen >= MAX_ENTRIES || started.elapsed() >= MAX_WALK {
            return Err(format!(
                "{} is too large to walk: more than {MAX_ENTRIES} entries or {} minutes",
                transfer.source,
                MAX_WALK.as_secs() / 60
            ));
        }
        if depth >= MAX_DEPTH {
            return Err(format!("{remote} is deeper than {MAX_DEPTH} levels"));
        }
        let listing = files
            .list(&remote)
            .map_err(|fault| format!("{remote}: {}", fault.sentence()))?;
        seen = seen.saturating_add(listing.entries.len());
        for child in listing.entries {
            // The server's name is data, not a path: one with a separator or a
            // dot name is refused and never joined onto a local path.
            if !safe_name(&child.name) {
                continue;
            }
            let from = join_remote(&remote, &child.name);
            let to = local.join(&child.name);
            if let Err(error) = emuterra_fsutil::check_no_link_below(&root, &to) {
                refusals.push((index, format!("{} was not copied: {error}", to.display())));
                continue;
            }
            match child.kind {
                RemoteEntryKind::Directory => {
                    if let Err(error) = std::fs::create_dir_all(&to) {
                        refusals.push((
                            index,
                            format!("{} could not be created: {error}", to.display()),
                        ));
                        continue;
                    }
                    stack.push((from, to, depth + 1));
                }
                RemoteEntryKind::File => jobs.push(ScpJob {
                    name: child.name,
                    local: to,
                    remote: from,
                    size: child.size,
                }),
                RemoteEntryKind::Symlink | RemoteEntryKind::Other => {}
            }
        }
    }
    Ok(())
}

/// Moves one file and checks its size on the other side.
pub fn run_job(
    backend: &mut ScpBackend,
    channels: &SessionChannels,
    direction: Direction,
    job: &ScpJob,
    transfer_id: &str,
) -> Result<(), String> {
    match direction {
        Direction::Upload => {
            backend
                .scp_upload(&job.local, &job.remote, transfer_id)
                .map_err(|fault| fault.sentence())?;
            let mut files = ScpFiles::over(channels.clone());
            let seen = files
                .stat(&job.remote)
                .map_err(|fault| format!("the size could not be checked: {}", fault.sentence()))?;
            if seen.size != job.size {
                return Err(format!(
                    "the server holds {} bytes and {} were sent",
                    seen.size, job.size
                ));
            }
        }
        Direction::Download => {
            backend
                .scp_download(&job.remote, &job.local, transfer_id)
                .map_err(|fault| fault.sentence())?;
            let got = local_len(&job.local)?;
            if job.size != 0 && got != job.size {
                return Err(format!(
                    "{got} bytes arrived and the server listed {}",
                    job.size
                ));
            }
        }
    }
    Ok(())
}

fn local_len(path: &Path) -> Result<u64, String> {
    std::fs::metadata(path)
        .map(|meta| meta.len())
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod name_tests {
    use super::safe_name_for;
    use emuterra_sshfs::NameTarget::Windows;

    /// An SCP download never joins a Windows-hostile server name.
    #[test]
    fn hostile_server_names_are_refused() {
        for name in [
            "C:evil.txt",
            "a:b",
            "NUL",
            "CON.txt",
            "name.",
            "a\\b",
            "..",
            "",
        ] {
            assert!(!safe_name_for(name, Windows), "{name}");
        }
        assert!(safe_name_for("report.txt", Windows));
    }
}
