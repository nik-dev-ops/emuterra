//! `ScpFiles`: the remote side of the browser over **exec commands**.
//! Each operation is one exec channel on the session's own
//! connection; every path reaches the shell through [`sh_quote`].

use emuterra_sshcore::sync_session::SessionChannels;

use super::ls::{parse_ls, LsEntry, LsFlavour, LsKind};
use super::quote_path as quote;
use crate::sftp::{
    CopyWay, DirectoryLister, RemoteEntry, RemoteEntryKind, RemoteFiles, RemoteListing, SftpFault,
};

/// What one command printed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: u32,
}

/// Runs one command on the server. The seam of the tests.
pub trait ExecRunner: Send {
    fn run(&mut self, command: &str) -> Result<ExecOutput, SftpFault>;
}

/// The runner over the session's real connection.
pub struct ConnectionRunner {
    channels: SessionChannels,
}

impl ConnectionRunner {
    pub fn new(channels: SessionChannels) -> Self {
        Self { channels }
    }
}

impl ExecRunner for ConnectionRunner {
    fn run(&mut self, command: &str) -> Result<ExecOutput, SftpFault> {
        self.channels
            .run_bytes(command, &[])
            .map(|out| ExecOutput {
                stdout: out.stdout,
                stderr: out.stderr,
                status: out.status,
            })
            .map_err(|error| SftpFault::Other(format!("the command could not run: {error}")))
    }
}

/// The SCP-mode implementation of [`DirectoryLister`] and [`RemoteFiles`].
pub struct ScpFiles<R: ExecRunner = ConnectionRunner> {
    runner: R,
    flavour: LsFlavour,
    skipped: usize,
}

impl ScpFiles<ConnectionRunner> {
    /// Over the exec channels of an open session.
    pub fn over(channels: SessionChannels) -> Self {
        Self::with_runner(ConnectionRunner::new(channels))
    }
}

fn year_now() -> i32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Civil year from days since the epoch (Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    if mp >= 10 {
        year += 1;
    }
    year as i32
}

fn entry_of(entry: LsEntry) -> RemoteEntry {
    let (kind, type_bits) = match entry.kind {
        LsKind::Dir => (RemoteEntryKind::Directory, 0o040_000),
        LsKind::File => (RemoteEntryKind::File, 0o100_000),
        LsKind::Symlink => (RemoteEntryKind::Symlink, 0o120_000),
        LsKind::Other => (RemoteEntryKind::Other, 0),
    };
    RemoteEntry {
        name: entry.name,
        kind,
        size: entry.size,
        modified: Some(entry.mtime),
        uid: None,
        gid: None,
        permissions: Some(type_bits | entry.mode),
        target: entry.link_target,
    }
}

impl<R: ExecRunner> ScpFiles<R> {
    /// Over any runner (tests use a scripted one).
    pub fn with_runner(runner: R) -> Self {
        Self {
            runner,
            flavour: LsFlavour::GnuEpoch,
            skipped: 0,
        }
    }

    /// The flavour of `ls` the session settled on.
    pub fn flavour(&self) -> LsFlavour {
        self.flavour
    }

    /// How many lines of the last listing the parser refused.
    pub fn skipped_lines(&self) -> usize {
        self.skipped
    }

    fn checked(&mut self, command: &str) -> Result<ExecOutput, SftpFault> {
        let out = self.runner.run(command)?;
        if out.status != 0 {
            let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(SftpFault::Refused(text));
        }
        Ok(out)
    }

    /// Runs `ls` with `flags` over `quoted`, with the one-time flavour fallback.
    fn ls(&mut self, flags: &str, quoted: &str) -> Result<(ExecOutput, LsFlavour), SftpFault> {
        if self.flavour == LsFlavour::GnuEpoch {
            let out = self.runner.run(&format!(
                "LC_ALL=C ls {flags} --time-style=+%s --quoting-style=escape -- {quoted}"
            ))?;
            let stderr = String::from_utf8_lossy(&out.stderr);
            let unrecognised = out.status != 0
                && (stderr.contains("time-style") || stderr.contains("quoting-style"));
            if !unrecognised {
                return self.finish(out, LsFlavour::GnuEpoch);
            }
            self.flavour = LsFlavour::Plain;
        }
        let out = self
            .runner
            .run(&format!("LC_ALL=C ls {flags} -- {quoted}"))?;
        self.finish(out, LsFlavour::Plain)
    }

    fn finish(
        &mut self,
        out: ExecOutput,
        flavour: LsFlavour,
    ) -> Result<(ExecOutput, LsFlavour), SftpFault> {
        if out.status != 0 {
            let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(SftpFault::Refused(text));
        }
        Ok((out, flavour))
    }
}

impl<R: ExecRunner> DirectoryLister for ScpFiles<R> {
    fn list(&mut self, path: &str) -> Result<RemoteListing, SftpFault> {
        let quoted = quote(path)?;
        let (out, flavour) = self.ls("-la", &quoted)?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut entries = Vec::new();
        self.skipped = 0;
        for line in parse_ls(&text, flavour, year_now()) {
            match line {
                Ok(entry) => entries.push(entry_of(entry)),
                Err(_) => self.skipped += 1,
            }
        }
        Ok(RemoteListing {
            entries,
            truncated: false,
        })
    }
}

impl<R: ExecRunner> RemoteFiles for ScpFiles<R> {
    fn mkdir(&mut self, path: &str) -> Result<(), SftpFault> {
        let p = quote(path)?;
        self.checked(&format!("mkdir -- {p}")).map(|_| ())
    }

    fn create_file(&mut self, path: &str) -> Result<(), SftpFault> {
        let p = quote(path)?;
        // `set -C` (noclobber) makes the redirection refuse a name that is taken.
        self.checked(&format!("set -C; : > {p}")).map(|_| ())
    }

    fn rename(&mut self, old: &str, new: &str) -> Result<(), SftpFault> {
        let (a, b) = (quote(old)?, quote(new)?);
        self.checked(&format!("mv -f -- {a} {b}")).map(|_| ())
    }

    fn remove(&mut self, path: &str, is_directory: bool) -> Result<(), SftpFault> {
        let p = quote(path)?;
        let command = if is_directory {
            format!("rmdir -- {p}")
        } else {
            format!("rm -f -- {p}")
        };
        self.checked(&command).map(|_| ())
    }

    fn set_permissions(&mut self, path: &str, permissions: u32) -> Result<(), SftpFault> {
        let p = quote(path)?;
        self.checked(&format!("chmod {:o} -- {p}", permissions & 0o7777))
            .map(|_| ())
    }

    fn stat(&mut self, path: &str) -> Result<RemoteEntry, SftpFault> {
        let quoted = quote(path)?;
        let (out, flavour) = self.ls("-ladL", &quoted)?;
        let text = String::from_utf8_lossy(&out.stdout);
        // `ls -d` of `.` is skipped by the parser; a stat names a real path.
        let parsed = parse_ls(&text, flavour, year_now())
            .into_iter()
            .find_map(Result::ok)
            .ok_or_else(|| SftpFault::Other("the listing of the file could not be read".into()))?;
        let mut entry = entry_of(parsed);
        let last = entry.name.rsplit('/').next().unwrap_or("").to_string();
        if !last.is_empty() {
            entry.name = last;
        }
        Ok(entry)
    }

    fn copy_file(&mut self, src: &str, dst: &str) -> Result<CopyWay, SftpFault> {
        let (a, b) = (quote(src)?, quote(dst)?);
        self.checked(&format!("cp -p -- {a} {b}"))?;
        Ok(CopyWay::OnServer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scripted {
        replies: Vec<ExecOutput>,
        seen: Vec<String>,
    }

    impl ExecRunner for Scripted {
        fn run(&mut self, command: &str) -> Result<ExecOutput, SftpFault> {
            self.seen.push(command.to_string());
            Ok(self.replies.remove(0))
        }
    }

    fn reply(status: u32, stdout: &str, stderr: &str) -> ExecOutput {
        ExecOutput {
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
            status,
        }
    }

    #[test]
    fn time_style_fallback_is_remembered() {
        let plain = "total 0\n-rw-r--r-- 1 root root 5 Jan  2 12:00 a.txt\n";
        let mut files = ScpFiles::with_runner(Scripted {
            replies: vec![
                reply(1, "", "ls: unrecognized option '--time-style=+%s'"),
                reply(0, plain, ""),
                reply(0, plain, ""),
            ],
            seen: Vec::new(),
        });
        let first = files.list("/d").unwrap();
        assert_eq!(first.entries.len(), 1);
        assert_eq!(files.flavour(), LsFlavour::Plain);
        files.list("/d").unwrap();
        let seen = &files.runner.seen;
        assert_eq!(seen.len(), 3);
        assert!(seen[0].contains("--time-style"));
        assert!(!seen[1].contains("--time-style"));
        assert!(!seen[2].contains("--time-style"));
    }

    #[test]
    fn an_unquotable_path_runs_nothing() {
        let mut files = ScpFiles::with_runner(Scripted {
            replies: vec![],
            seen: Vec::new(),
        });
        assert!(matches!(files.mkdir("a\0b"), Err(SftpFault::Other(_))));
        assert!(files.runner.seen.is_empty());
    }
}
