//! Hosts from **other programs** — PuTTY, Remote Desktop Manager, SecureCRT and
//! a CSV wizard.
//!
//! ## What an importer produces
//!
//! [`Imported`] — the **candidates** and the **skipped** ones. A candidate is
//! the *same* [`Candidate`] the ssh config's import produces, because the
//! checklist is the same panel: an import from another program is a **choice of
//! hosts**, never a silent bulk import.
//!
//! ## Why the values are copied here and not by the config's import
//!
//! The config's import writes a **pointer**: the bookmark carries the alias and
//! the config keeps the values it sets. A host that lives in PuTTY has **no
//! config to point at**, so its bookmark carries the values the importer read.
//! That difference is the reason the two imports are two functions and not one
//! with a flag — and the reason [`crate::import::import_external`] exists
//! beside [`crate::import::import`].
//!
//! ## What is read and what is only noted
//!
//! A bookmark has a field for a host, a port, a user, a group, a private key
//! and a note. Everything else an external program knows — a proxy, a host
//! certificate authority, a Teleport cluster — is carried in the **note**, and
//! the importers say so in the field's own documentation. A field that is read
//! and dropped would be a field the person believes was imported.
//!
//! ## The error
//!
//! [`ImportError`] is **typed** and names the **file** and, where the format
//! has lines, the **line**. A malformed export is a fact about a file, not a
//! panic: the file is somebody else's and it may be odd.

pub mod csv;
pub mod putty;
pub mod rdm;
pub mod securecrt;

use crate::import::Candidate;
use std::fmt;
use std::path::{Path, PathBuf};

/// A folder path **from another program**, in **our** form.
///
/// The **full** path, with `/` as the separator: `PROD\web`, `PROD/web` and
/// `PROD / web` are all the folder `PROD/web`, and a folder is named by its
/// **whole** path — two sub-folders called `C` under different parents are
/// two folders, and a folder that keeps only the last part of its path is
/// not a folder at all.
///
/// `None` for a path with no segment: an empty group is **no** group, and a
/// group of `""` would be a folder whose name is the empty string.
pub fn foreign_folder_path(raw: &str) -> Option<String> {
    let segments: Vec<&str> = raw
        .split(['\\', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

/// A session's name and the folder it is in, when the name carries the folder
/// as a **prefix**.
///
/// This is **our own convention**, used by the PuTTY round trip: PuTTY has no
/// folders, so `emt export --format putty` writes the folder as a prefix
/// of the session's name (`PROD/db/web-1`), and the importer reads that prefix
/// back as the folder. PuTTY itself does not nest sessions — it shows the
/// whole name — so a real PuTTY file whose session is called `a/b` is read as
/// the session `b` in the folder `a`, which is the one reading that lets an
/// exported file come back as it went out.
///
/// The split is at the **last** separator, because the folder is the part
/// that may be nested and the session's own name is the part that is not.
///
/// `None` for a name with no `/` in it: a session with no prefix is in no
/// folder.
pub fn split_folder_prefix(name: &str) -> Option<(String, String)> {
    let (folder, leaf) = name.rsplit_once('/')?;
    let folder = foreign_folder_path(folder)?;
    let leaf = leaf.trim();
    if leaf.is_empty() {
        None
    } else {
        Some((folder, leaf.to_string()))
    }
}

/// The programs a host list can come from.
///
/// The names are the ones the command line uses (`emt import --from
/// putty`), and they are the ones the schema's `allowed` lists would hold if
/// this ever became a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportSource {
    /// PuTTY — the registry on Windows, `~/.putty/sessions` elsewhere.
    Putty,
    /// Remote Desktop Manager — an `.rdm` file or its JSON export.
    Rdm,
    /// SecureCRT — a `.ini` session or its XML export.
    SecureCrt,
    /// A CSV file, with a column mapping.
    Csv,
    /// **Emuterra's own** native export — the `.emtexport` file.
    ///
    /// It is the way **out** and the way **back in**: the file carries the
    /// bookmarks, the folder tree and — when the export was asked for them —
    /// the passwords, and the import rebuilds exactly that tree.
    Emuterra,
}

impl ImportSource {
    /// Every source, in the order the wizard lists them.
    pub const ALL: &'static [ImportSource] = &[
        ImportSource::Putty,
        ImportSource::Rdm,
        ImportSource::SecureCrt,
        ImportSource::Csv,
        ImportSource::Emuterra,
    ];

    /// The name the command line uses.
    pub fn name(self) -> &'static str {
        match self {
            ImportSource::Putty => "putty",
            ImportSource::Rdm => "rdm",
            ImportSource::SecureCrt => "securecrt",
            ImportSource::Csv => "csv",
            ImportSource::Emuterra => "emuterra",
        }
    }

    /// The name the **person** reads.
    pub fn label(self) -> &'static str {
        match self {
            ImportSource::Putty => "PuTTY",
            ImportSource::Rdm => "Remote Desktop Manager",
            ImportSource::SecureCrt => "SecureCRT",
            ImportSource::Csv => "CSV file",
            ImportSource::Emuterra => "Emuterra export",
        }
    }

    /// The source a name stands for, or `None` when the name is not one.
    pub fn parse(name: &str) -> Option<ImportSource> {
        ImportSource::ALL
            .iter()
            .copied()
            .find(|s| s.name().eq_ignore_ascii_case(name))
    }
}

/// A session of the source that is **not** an SSH host, and why.
///
/// The reason is not decoration: a file with eleven RDP sessions and two SSH
/// ones must say what happened to the eleven, or the two look like the whole
/// file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The session's name, as the source spells it.
    pub name: String,
    /// Why it was not a candidate — one sentence.
    pub reason: String,
}

/// What an importer read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// Where the hosts came from.
    pub source: ImportSource,
    /// The hosts a person may import.
    pub candidates: Vec<Candidate>,
    /// The sessions that are **not** SSH hosts.
    pub skipped: Vec<Skipped>,
}

impl Imported {
    /// An empty result — no host and nothing skipped.
    pub fn empty(source: ImportSource) -> Self {
        Imported {
            source,
            candidates: Vec::new(),
            skipped: Vec::new(),
        }
    }

    /// Puts the **file** the hosts came from on every candidate.
    ///
    /// The parsers take the **text** and know nothing about where it came
    /// from, so the caller that read the file is the one that knows the path —
    /// and the candidate's `origin()` is that path and the line.
    pub fn with_file(mut self, path: &Path) -> Self {
        for c in &mut self.candidates {
            c.file = path.to_path_buf();
        }
        self
    }
}

/// A fault of an import — **typed**, and naming the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The file could not be read.
    Io {
        path: PathBuf,
        /// The `io::Error`'s message as a `String`, so the type stays `Eq`.
        error: String,
    },
    /// The file is not what it claims to be.
    ///
    /// The **line** is the line of the file where the reading gave up, and it
    /// is `0` for a fault that has no line (a file that is not XML at all).
    Malformed {
        path: PathBuf,
        line: u32,
        message: String,
    },
    /// The source does not know what to do with the file.
    UnknownFormat { path: PathBuf, message: String },
    /// The mapping does not name the column the host is in.
    NoHostColumn { path: PathBuf, message: String },
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Io { path, error } => {
                write!(f, "{}: cannot be read: {error}", crate::display_path(path))
            }
            ImportError::Malformed {
                path,
                line,
                message,
            } => {
                if *line == 0 {
                    write!(f, "{}: {message}", crate::display_path(path))
                } else {
                    write!(f, "{}:{line}: {message}", crate::display_path(path))
                }
            }
            ImportError::UnknownFormat { path, message } => {
                write!(f, "{}: {message}", crate::display_path(path))
            }
            ImportError::NoHostColumn { path, message } => {
                write!(f, "{}: {message}", crate::display_path(path))
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// Reads a file into text, or fails with a typed error.
pub fn read_to_string(path: &Path) -> Result<String, ImportError> {
    std::fs::read_to_string(path).map_err(|e| ImportError::Io {
        path: path.to_path_buf(),
        error: e.to_string(),
    })
}

/// Joins the notes into the one line a bookmark carries.
pub fn join_notes(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.trim().is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("; ")
}

/// Reads the hosts of a file, from the program the file came from.
///
/// The one place the four importers are called from, so that the command line
/// and the window ask the **same** question and get the same answer.
pub fn candidates_from(
    source: ImportSource,
    path: Option<&Path>,
    mapping: Option<&csv::CsvMapping>,
) -> Result<Imported, ImportError> {
    match source {
        ImportSource::Putty => {
            let store = putty::store_for(path)?;
            putty::putty_candidates(store.as_ref())
        }
        ImportSource::Rdm => {
            let path = path.ok_or_else(|| ImportError::UnknownFormat {
                path: PathBuf::new(),
                message: "the RDM import needs the path of the .rdm file or of the JSON \
                          export"
                    .to_string(),
            })?;
            let text = read_to_string(path)?;
            rdm::rdm_candidates(&text, path)
        }
        ImportSource::SecureCrt => {
            let path = path.ok_or_else(|| ImportError::UnknownFormat {
                path: PathBuf::new(),
                message: "the SecureCRT import needs the path of the session file or of \
                          the XML export"
                    .to_string(),
            })?;
            let text = read_to_string(path)?;
            securecrt::securecrt_candidates(&text, path)
        }
        ImportSource::Csv => {
            let path = path.ok_or_else(|| ImportError::UnknownFormat {
                path: PathBuf::new(),
                message: "the CSV import needs the path of the file".to_string(),
            })?;
            let text = read_to_string(path)?;
            let mapping = mapping
                .cloned()
                .unwrap_or_else(|| csv::CsvMapping::guess(&csv::csv_header(&text)));
            let mut imported = csv::csv_imported(&text, &mapping)?;
            imported.source = ImportSource::Csv;
            Ok(imported.with_file(path))
        }
        ImportSource::Emuterra => Err(ImportError::UnknownFormat {
            path: path.map(Path::to_path_buf).unwrap_or_default(),
            message: "the Emuterra export is not read as a list of candidates — it is \
                      read as a whole tree, by `emt import --from emuterra`"
                .to_string(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_names_round_trip() {
        for s in ImportSource::ALL {
            assert_eq!(ImportSource::parse(s.name()), Some(*s));
        }
        assert_eq!(ImportSource::parse("PUTTY"), Some(ImportSource::Putty));
        assert_eq!(
            ImportSource::parse("securecrt"),
            Some(ImportSource::SecureCrt)
        );
        assert_eq!(ImportSource::parse("unknown-app"), None);
    }

    #[test]
    fn a_malformed_file_names_the_file_and_the_line() {
        let e = ImportError::Malformed {
            path: PathBuf::from("/tmp/hosts.csv"),
            line: 7,
            message: "the row has three fields and the mapping names four".to_string(),
        };
        let text = e.to_string();
        assert!(text.contains("hosts.csv:7"), "{text}");
        assert!(text.contains("three fields"), "{text}");
    }

    #[test]
    fn a_fault_without_a_line_names_only_the_file() {
        let e = ImportError::Malformed {
            path: PathBuf::from("/tmp/hosts.rdm"),
            line: 0,
            message: "this is not an RDM export".to_string(),
        };
        assert!(e.to_string().contains("hosts.rdm:"), "{}", e);
        assert!(!e.to_string().contains("hosts.rdm:0"), "{}", e);
    }
}
