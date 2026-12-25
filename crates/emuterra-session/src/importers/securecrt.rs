//! **SecureCRT** — a `.ini` session file or its XML export.
//!
//! ## The two shapes
//!
//! SecureCRT keeps one session in one **ini** file and exports the whole
//! session folder as **XML**. Both are read, and the reader decides which by
//! the first character of the file — a `<` is XML, anything else is an ini.
//!
//! ## The ini
//!
//! Sections in `[brackets]`, `key=value` lines, `;` comments. A setting that
//! appears in **two** sections is looked up by **section**, in the order the
//! importer asks for it: SecureCRT writes `Port` in both `[Connection]` and
//! `[SSH2]`, and the section that is about SSH is the one that counts.
//!
//! ## The fields
//!
//! | SecureCRT | where it goes |
//! |---|---|
//! | `Name` (or the file's own name) | the alias |
//! | `Hostname` | the host |
//! | `Port` | the port (22 when the setting is absent) |
//! | `Username` | the user |
//! | `Folder` | the group |
//! | `Protocol` | a session that is not SSH is **skipped**, with the reason |
//! | `IdentityFile` | the bookmark's own `IdentityFile` |
//! | `Description` | the **note** |

use super::{ImportError, ImportSource, Imported, Skipped};
use crate::import::Candidate;
use std::path::Path;

/// Reads the sessions of a SecureCRT file — an ini or an XML export.
pub fn securecrt_candidates(text: &str, path: &Path) -> Result<Imported, ImportError> {
    let trimmed = text.trim_start();
    let records = if trimmed.starts_with('<') {
        securecrt_xml_records(text, path)?
    } else {
        vec![securecrt_ini_record(text, path)?]
    };

    let mut imported = Imported::empty(ImportSource::SecureCrt);
    for record in records {
        let protocol = record
            .get("Protocol")
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .unwrap_or("SSH2");
        if !protocol.to_uppercase().contains("SSH") {
            imported.skipped.push(Skipped {
                name: record.name.clone(),
                reason: format!("not an SSH session (the protocol is `{protocol}`)"),
            });
            continue;
        }
        let Some(hostname) = record
            .get("Hostname")
            .or_else(|| record.get("Host"))
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
        else {
            imported.skipped.push(Skipped {
                name: record.name.clone(),
                reason: "the session names no host".to_string(),
            });
            continue;
        };
        let port = match record
            .get("Port")
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
        {
            Some(p) => p.parse::<u16>().map_err(|_| ImportError::Malformed {
                path: path.to_path_buf(),
                line: 0,
                message: format!("the port `{p}` is not a number"),
            })?,
            None => 22,
        };
        let alias = if record.name.trim().is_empty() {
            if port == 22 {
                hostname.to_string()
            } else {
                format!("{hostname}:{port}")
            }
        } else {
            record.name.trim().to_string()
        };
        let mut notes = Vec::new();
        if let Some(description) = record
            .get("Description")
            .map(|d| d.trim())
            .filter(|d| !d.is_empty())
        {
            notes.push(description.to_string());
        }
        imported.candidates.push(Candidate {
            alias,
            file: path.to_path_buf(),
            line: 0,
            group: record
                .get("Folder")
                .and_then(|f| super::foreign_folder_path(f.trim())),
            user: record
                .get("Username")
                .or_else(|| record.get("UserName"))
                .map(|u| u.trim().to_string())
                .unwrap_or_default(),
            hostname: hostname.to_string(),
            port,
            imported: false,
            identity_file: record
                .get("IdentityFile")
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty()),
            note: super::join_notes(&notes),
        });
    }
    Ok(imported)
}

/// One session's settings, wherever they came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Record {
    /// The session's name, as the file spells it.
    name: String,
    /// The settings, by name — the first spelling of a name wins, and a
    /// lookup is without regard to case.
    fields: Vec<(String, String)>,
}

impl Record {
    /// The value of a setting, whatever the file spells it.
    fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// The settings of an ini file, by section.
#[derive(Debug, Clone, Default)]
struct Ini {
    sections: Vec<(String, Vec<(String, String)>)>,
}

impl Ini {
    /// The value of a setting in the first of the sections that has it.
    fn get(&self, sections: &[&str], key: &str) -> Option<&str> {
        for section in sections {
            let Some((_, entries)) = self
                .sections
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(section))
            else {
                continue;
            };
            if let Some((_, value)) = entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
                return Some(value.as_str());
            }
        }
        None
    }
}

/// Reads an ini session file into a record.
fn securecrt_ini_record(text: &str, path: &Path) -> Result<Record, ImportError> {
    let mut ini = Ini::default();
    let mut section = String::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let Some(name) = rest.strip_suffix(']') else {
                return Err(ImportError::Malformed {
                    path: path.to_path_buf(),
                    line: (n + 1) as u32,
                    message: format!("the section `{}` is not closed with `]`", line),
                });
            };
            section = name.trim().to_string();
            ini.sections.push((section.clone(), Vec::new()));
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(ImportError::Malformed {
                path: path.to_path_buf(),
                line: (n + 1) as u32,
                message: format!("the line is not a `key=value` line: `{line}`"),
            });
        };
        if !ini.sections.iter().any(|(name, _)| *name == section) {
            ini.sections.push((section.clone(), Vec::new()));
        }
        if let Some((_, entries)) = ini.sections.iter_mut().find(|(name, _)| *name == section) {
            entries.push((key.trim().to_string(), value.trim().to_string()));
        }
    }

    // The name of the session is its own setting; when it has none, the file's
    // own name is it — SecureCRT names the file after the session.
    let name = ini
        .get(&["Session2", "Session"], "Name")
        .map(str::to_string)
        .or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_string)
        })
        .unwrap_or_default();

    let mut fields = Vec::new();
    for (sections, key) in [
        (["SSH2"], "Hostname"),
        (["SSH2"], "Host"),
        (["Connection"], "Hostname"),
        (["SSH2"], "Port"),
        (["Connection"], "Port"),
        (["SSH2"], "Username"),
        (["SSH2"], "UserName"),
        (["Connection"], "Username"),
        (["Session2"], "Folder"),
        (["Connection"], "Folder"),
        (["SSH2"], "IdentityFile"),
        (["SSH2"], "PublicKeyFile"),
        (["SSH2"], "Description"),
        (["Connection"], "Description"),
        (["Connection"], "Protocol"),
        (["SSH2"], "Protocol"),
    ] {
        if let Some(value) = ini.get(&sections, key) {
            fields.push((key.to_string(), value.to_string()));
        }
    }
    Ok(Record { name, fields })
}

/// Reads an XML export into records — one per `<Session>`.
fn securecrt_xml_records(text: &str, path: &Path) -> Result<Vec<Record>, ImportError> {
    let doc = roxmltree::Document::parse(text).map_err(|e| ImportError::Malformed {
        path: path.to_path_buf(),
        line: e.pos().row,
        message: format!("this is not an XML document: {e}"),
    })?;
    let mut out = Vec::new();
    for node in doc.descendants() {
        if !node.is_element() || !node.tag_name().name().eq_ignore_ascii_case("Session") {
            continue;
        }
        let mut fields = Vec::new();
        let mut name = String::new();
        for child in node.descendants().filter(|c| c.is_element()) {
            let tag = child.tag_name().name().to_string();
            let value = child.text().unwrap_or_default().trim().to_string();
            if tag.eq_ignore_ascii_case("Name") && name.is_empty() {
                name = value.clone();
            }
            fields.push((tag, value));
        }
        out.push(Record { name, fields });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const INI: &str = "[Connection]\n\
                      Port=2222\n\
                      Protocol=SSH2\n\
                      \n\
                      [SSH2]\n\
                      Hostname=192.0.2.10\n\
                      Port=2222\n\
                      Username=root\n\
                      IdentityFile=/home/you/.ssh/id_ed25519\n\
                      \n\
                      [Session2]\n\
                      Name=web-1\n\
                      Folder=PROD\n";

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Sessions>
  <Session>
    <Name>db-1</Name>
    <Folder>STAGING</Folder>
    <Connection>
      <Protocol>SSH2</Protocol>
      <Host>192.0.2.11</Host>
      <Port>22</Port>
      <Username>admin</Username>
      <Description>the database</Description>
    </Connection>
  </Session>
  <Session>
    <Name>rdp-1</Name>
    <Connection>
      <Protocol>RDP</Protocol>
    </Connection>
  </Session>
</Sessions>"#;

    #[test]
    fn an_ini_session_becomes_a_candidate() {
        let imported = securecrt_candidates(INI, Path::new("/tmp/web-1.ini")).unwrap();
        assert_eq!(imported.candidates.len(), 1);
        let c = &imported.candidates[0];
        assert_eq!(c.alias, "web-1");
        assert_eq!(c.hostname, "192.0.2.10");
        assert_eq!(c.port, 2222);
        assert_eq!(c.user, "root");
        assert_eq!(c.group.as_deref(), Some("PROD"));
        assert_eq!(
            c.identity_file.as_deref(),
            Some("/home/you/.ssh/id_ed25519")
        );
    }

    #[test]
    fn a_session_without_a_name_is_named_after_its_file() {
        let ini = "[SSH2]\nHostname=192.0.2.10\n";
        let imported = securecrt_candidates(ini, Path::new("/tmp/web-2.ini")).unwrap();
        assert_eq!(imported.candidates[0].alias, "web-2");
    }

    #[test]
    fn a_session_that_is_not_ssh_is_skipped_with_the_reason() {
        let ini = "[Connection]\nProtocol=Telnet\n[SSH2]\nHostname=192.0.2.10\n";
        let imported = securecrt_candidates(ini, Path::new("/tmp/web-1.ini")).unwrap();
        assert!(imported.candidates.is_empty());
        assert_eq!(imported.skipped.len(), 1);
        assert!(
            imported.skipped[0].reason.contains("Telnet"),
            "{}",
            imported.skipped[0].reason
        );
    }

    #[test]
    fn an_xml_export_is_read_the_same_way() {
        let imported = securecrt_candidates(XML, Path::new("/tmp/sessions.xml")).unwrap();
        assert_eq!(imported.candidates.len(), 1);
        let c = &imported.candidates[0];
        assert_eq!(c.alias, "db-1");
        assert_eq!(c.hostname, "192.0.2.11");
        assert_eq!(c.port, 22);
        assert_eq!(c.user, "admin");
        assert_eq!(c.group.as_deref(), Some("STAGING"));
        assert_eq!(c.note, "the database");
    }

    #[test]
    fn a_session_that_is_not_ssh_is_skipped_in_the_xml_too() {
        let imported = securecrt_candidates(XML, Path::new("/tmp/sessions.xml")).unwrap();
        assert_eq!(imported.skipped.len(), 1);
        assert_eq!(imported.skipped[0].name, "rdp-1");
    }

    #[test]
    fn a_line_that_is_not_a_setting_names_the_file_and_the_line() {
        let ini = "[SSH2]\nHostname=192.0.2.10\nthis is not a setting\n";
        let e = securecrt_candidates(ini, Path::new("/tmp/web-1.ini")).unwrap_err();
        let text = e.to_string();
        assert!(text.contains("web-1.ini:3"), "{text}");
    }

    #[test]
    fn a_section_that_is_not_closed_names_the_line() {
        let ini = "[SSH2\nHostname=192.0.2.10\n";
        let e = securecrt_candidates(ini, Path::new("/tmp/web-1.ini")).unwrap_err();
        assert!(e.to_string().contains("web-1.ini:1"), "{e}");
    }

    #[test]
    fn the_path_is_on_every_candidate() {
        let imported = securecrt_candidates(INI, &PathBuf::from("/tmp/web-1.ini")).unwrap();
        assert_eq!(imported.candidates[0].file, PathBuf::from("/tmp/web-1.ini"));
    }
}
