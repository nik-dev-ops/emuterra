//! **Remote Desktop Manager** — an `.rdm` file or its JSON export.
//!
//! ## The two shapes
//!
//! RDM writes its connections as an XML document (the `.rdm` file) and exports
//! them as JSON. Both are read, and the reader decides which by the first
//! character of the file — a `{` or a `[` is JSON, anything else is XML. The
//! decision is made **once**, here, so the two readers cannot disagree about
//! what a file is.
//!
//! ## The connection's fields
//!
//! | RDM | where it goes |
//! |---|---|
//! | `Name` | the alias |
//! | `Host` | the host |
//! | `Port` | the port (22 when the field is absent) |
//! | `UserName` | the user |
//! | `Group` | the group — the **leaf** of RDM's folder path |
//! | `Protocol` | a connection that is not SSH is **skipped**, with the reason |
//! | `IdentityFile` | the bookmark's own `IdentityFile` |
//! | `Description` | the **note** |
//!
//! A field is looked up **without regard to case**, because RDM has spelled
//! `UserName` and `Username` over the years and a reader that insists on one
//! of them loses a host.
//!
//! ## The XML
//!
//! The reader looks for the elements named `Connection` **wherever** they are,
//! and reads their children. RDM's own file has them under one root, and an
//! export from another version of RDM may have them under another; the
//! connection is the connection wherever it is.

use super::{ImportError, ImportSource, Imported, Skipped};
use crate::import::Candidate;
use std::path::Path;

/// The fields of one connection, in the order the file gives them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Record {
    fields: Vec<(String, String)>,
}

impl Record {
    /// The value of a field, whatever the file spells it.
    fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Reads the connections of an RDM file — XML or JSON.
pub fn rdm_candidates(text: &str, path: &Path) -> Result<Imported, ImportError> {
    let trimmed = text.trim_start();
    let records = if trimmed.starts_with('{') || trimmed.starts_with('[') {
        rdm_json_records(text, path)?
    } else {
        rdm_xml_records(text, path)?
    };

    let mut imported = Imported::empty(ImportSource::Rdm);
    for record in records {
        let protocol = record
            .get("Protocol")
            .map(|p| p.trim())
            .filter(|p| !p.is_empty())
            .unwrap_or("SSH");
        if !protocol.to_lowercase().contains("ssh") {
            imported.skipped.push(Skipped {
                name: record.get("Name").unwrap_or("").to_string(),
                reason: format!("not an SSH connection (the protocol is `{protocol}`)"),
            });
            continue;
        }
        let Some(hostname) = record
            .get("Host")
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
        else {
            imported.skipped.push(Skipped {
                name: record.get("Name").unwrap_or("").to_string(),
                reason: "the connection names no host".to_string(),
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
        let alias = record
            .get("Name")
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                if port == 22 {
                    hostname.to_string()
                } else {
                    format!("{hostname}:{port}")
                }
            });
        let group = record
            .get("Group")
            .and_then(|g| super::foreign_folder_path(g.trim()));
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
            group,
            user: record
                .get("UserName")
                .or_else(|| record.get("Username"))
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

/// The connections of an XML document.
fn rdm_xml_records(text: &str, path: &Path) -> Result<Vec<Record>, ImportError> {
    let doc = roxmltree::Document::parse(text).map_err(|e| ImportError::Malformed {
        path: path.to_path_buf(),
        line: e.pos().row,
        message: format!("this is not an XML document: {e}"),
    })?;
    let mut out = Vec::new();
    for node in doc.descendants() {
        if !node.is_element() || !node.tag_name().name().eq_ignore_ascii_case("Connection") {
            continue;
        }
        let mut fields = Vec::new();
        for child in node.children().filter(|c| c.is_element()) {
            let value = child.text().unwrap_or_default().trim().to_string();
            fields.push((child.tag_name().name().to_string(), value));
        }
        out.push(Record { fields });
    }
    Ok(out)
}

/// The connections of a JSON export.
fn rdm_json_records(text: &str, path: &Path) -> Result<Vec<Record>, ImportError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| ImportError::Malformed {
            path: path.to_path_buf(),
            line: e.line() as u32,
            message: format!("this is not a JSON document: {e}"),
        })?;
    let list = match &value {
        serde_json::Value::Array(items) => items.clone(),
        serde_json::Value::Object(map) => {
            // The export's own shape is `{"Connections": [ … ]}`; a file that
            // holds the list under another name is still a list of
            // connections, and the reader takes the first array of objects it
            // finds.
            let mut found = Vec::new();
            for v in map.values() {
                if let serde_json::Value::Array(items) = v {
                    if items
                        .iter()
                        .any(|i| i.is_object() && i.get("Host").is_some())
                    {
                        found = items.clone();
                        break;
                    }
                }
            }
            found
        }
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for item in list {
        let serde_json::Value::Object(map) = item else {
            continue;
        };
        let mut fields = Vec::new();
        for (k, v) in &map {
            let text = match v {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            fields.push((k.clone(), text));
        }
        out.push(Record { fields });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<ArrayOfConnection xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <Connection>
    <ID>1</ID>
    <Name>web-1</Name>
    <Group>PROD\web</Group>
    <Host>192.0.2.10</Host>
    <Port>2222</Port>
    <UserName>root</UserName>
    <Protocol>SSH</Protocol>
    <Description>the web server</Description>
  </Connection>
  <Connection>
    <Name>rdp-1</Name>
    <Host>192.0.2.20</Host>
    <Protocol>RDP</Protocol>
  </Connection>
</ArrayOfConnection>"#;

    const JSON: &str = r#"{"Connections":[
      {"Name":"db-1","Host":"192.0.2.11","Port":22,"UserName":"admin","Group":"STAGING","Protocol":"SSH"}
    ]}"#;

    #[test]
    fn an_xml_connection_becomes_a_candidate() {
        let imported = rdm_candidates(XML, Path::new("/tmp/hosts.rdm")).unwrap();
        assert_eq!(imported.candidates.len(), 1);
        let c = &imported.candidates[0];
        assert_eq!(c.alias, "web-1");
        assert_eq!(c.hostname, "192.0.2.10");
        assert_eq!(c.port, 2222);
        assert_eq!(c.user, "root");
        assert_eq!(
            c.group.as_deref(),
            Some("PROD/web"),
            "the **whole** folder path, not only its leaf — a folder is named by its \
             full path"
        );
        assert_eq!(c.note, "the web server");
    }

    #[test]
    fn a_connection_that_is_not_ssh_is_skipped_with_the_reason() {
        let imported = rdm_candidates(XML, Path::new("/tmp/hosts.rdm")).unwrap();
        assert_eq!(imported.skipped.len(), 1);
        assert_eq!(imported.skipped[0].name, "rdp-1");
        assert!(
            imported.skipped[0].reason.contains("RDP"),
            "{}",
            imported.skipped[0].reason
        );
    }

    #[test]
    fn a_json_export_is_read_the_same_way() {
        let imported = rdm_candidates(JSON, Path::new("/tmp/hosts.json")).unwrap();
        assert_eq!(imported.candidates.len(), 1);
        assert_eq!(imported.candidates[0].alias, "db-1");
        assert_eq!(imported.candidates[0].port, 22);
        assert_eq!(imported.candidates[0].user, "admin");
        assert_eq!(imported.candidates[0].group.as_deref(), Some("STAGING"));
    }

    #[test]
    fn a_file_that_is_neither_names_the_file_and_the_line() {
        let e = rdm_candidates("<not xml", Path::new("/tmp/hosts.rdm")).unwrap_err();
        let text = e.to_string();
        assert!(text.contains("hosts.rdm"), "{text}");
        assert!(text.contains("not an XML document"), "{text}");
    }

    #[test]
    fn a_json_file_that_is_broken_names_the_line() {
        let e = rdm_candidates("{\"Connections\": [", Path::new("/tmp/hosts.json")).unwrap_err();
        assert!(e.to_string().contains("hosts.json:"), "{e}");
    }

    #[test]
    fn a_field_is_found_whatever_its_spelling() {
        let record = Record {
            fields: vec![
                ("Username".to_string(), "root".to_string()),
                ("hostname".to_string(), "192.0.2.10".to_string()),
            ],
        };
        assert_eq!(record.get("UserName"), Some("root"));
        assert_eq!(record.get("HostName"), Some("192.0.2.10"));
        assert_eq!(record.get("Port"), None);
    }

    #[test]
    fn the_path_is_on_every_candidate() {
        let imported = rdm_candidates(XML, &PathBuf::from("/tmp/hosts.rdm")).unwrap();
        assert_eq!(imported.candidates[0].file, PathBuf::from("/tmp/hosts.rdm"));
    }
}
