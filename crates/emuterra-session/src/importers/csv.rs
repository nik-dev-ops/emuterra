//! A **CSV file** and the column mapping that says what is in it.
//!
//! ## The mapping
//!
//! A CSV has no idea what its columns mean, so the person says: the **host**
//! is in column 2, the **port** in column 3. [`CsvMapping`] is that answer, and
//! it is a **column index** — not a name — because a header row is a
//! convention and a column number is not.
//!
//! [`CsvMapping::guess`] is the starting point: it reads the header row and
//! matches the names it knows (`host`, `hostname`, `ip`, `port`, `user`,
//! `username`, `group`, `folder`, `name`, `alias`, …). A guess is a **guess**:
//! the wizard shows it and the person corrects it.
//!
//! ## The alias
//!
//! The **name** column, when there is one. Without one the alias is the host,
//! and the port is added to it when the port is not 22 — two hosts with the
//! same name on two ports are two hosts.
//!
//! ## The format
//!
//! RFC 4180: fields separated by commas, a field may be quoted with `"`, a
//! quote inside a quoted field is doubled (`""`), and a quoted field may hold
//! commas and newlines. A row with a different number of fields than the
//! header is a **fault** that names the file and the line: a column mapping
//! over rows of different widths is a mapping over nothing.

use super::{ImportError, ImportSource, Imported};
use crate::import::Candidate;
use std::path::PathBuf;

/// Which column is which.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CsvMapping {
    /// The column with the **name** (the alias), if any.
    pub name: Option<usize>,
    /// The column with the **host** — the one that must be there.
    pub host: Option<usize>,
    /// The column with the **port**.
    pub port: Option<usize>,
    /// The column with the **user**.
    pub user: Option<usize>,
    /// The column with the **group**.
    pub group: Option<usize>,
}

/// The five roles a mapping names, and the words the CLI's `--map` uses.
pub const ROLES: [&str; 5] = ["name", "host", "port", "user", "group"];

impl CsvMapping {
    /// The mapping that names **nothing** — the empty answer.
    pub fn empty() -> Self {
        CsvMapping::default()
    }

    /// The column of a role.
    pub fn column(&self, role: &str) -> Option<usize> {
        match role {
            "name" => self.name,
            "host" => self.host,
            "port" => self.port,
            "user" => self.user,
            "group" => self.group,
            _ => None,
        }
    }

    /// The mapping of a header row, by the names the importer knows.
    ///
    /// A **guess**: the wizard shows it and the person corrects it. The names
    /// are matched without regard to case and without regard to spaces and
    /// dashes, so `Host Name`, `host_name` and `HOSTNAME` are one name.
    pub fn guess(header: &[String]) -> Self {
        let mut mapping = CsvMapping::default();
        for (i, raw) in header.iter().enumerate() {
            let name = normalise(raw);
            match name.as_str() {
                "host" | "hostname" | "hostaddress" | "ip" | "ipaddress" | "address" | "server" => {
                    mapping.host.get_or_insert(i);
                }
                "port" | "portnumber" | "sshport" => {
                    mapping.port.get_or_insert(i);
                }
                "user" | "username" | "login" | "loginname" | "account" => {
                    mapping.user.get_or_insert(i);
                }
                "group" | "folder" | "category" | "team" => {
                    mapping.group.get_or_insert(i);
                }
                "name" | "alias" | "session" | "sessionname" | "title" | "label" => {
                    mapping.name.get_or_insert(i);
                }
                _ => {}
            }
        }
        mapping
    }

    /// Reads a mapping out of a `--map` specification.
    ///
    /// The specification is a comma-separated list of `role=column` pairs, and
    /// the column is a **number** (1-based, the way a person counts the
    /// columns of a spreadsheet) or the **header's** name.
    ///
    /// ```
    /// use emuterra_session::importers::csv::CsvMapping;
    /// let header = vec!["name".to_string(), "host".to_string(), "port".to_string()];
    /// let m = CsvMapping::parse("host=host,port=3", &header).unwrap();
    /// assert_eq!(m.host, Some(1));
    /// assert_eq!(m.port, Some(2));
    /// ```
    pub fn parse(spec: &str, header: &[String]) -> Result<CsvMapping, ImportError> {
        let mut mapping = CsvMapping::default();
        for part in spec.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((role, column)) = part.split_once('=') else {
                return Err(ImportError::UnknownFormat {
                    path: PathBuf::new(),
                    message: format!("the mapping `{part}` is not `role=column`"),
                });
            };
            let role = role.trim().to_lowercase();
            if !ROLES.contains(&role.as_str()) {
                return Err(ImportError::UnknownFormat {
                    path: PathBuf::new(),
                    message: format!(
                        "`{role}` is not a role — the roles are: {}",
                        ROLES.join(", ")
                    ),
                });
            }
            let column = column.trim();
            let index = if let Ok(n) = column.parse::<usize>() {
                if n == 0 || n > header.len() {
                    return Err(ImportError::UnknownFormat {
                        path: PathBuf::new(),
                        message: format!(
                            "the column {n} is not in the file — it has {} column{}",
                            header.len(),
                            if header.len() == 1 { "" } else { "s" }
                        ),
                    });
                }
                n - 1
            } else {
                match header
                    .iter()
                    .position(|h| normalise(h) == normalise(column))
                {
                    Some(i) => i,
                    None => {
                        return Err(ImportError::UnknownFormat {
                            path: PathBuf::new(),
                            message: format!("the file has no column named `{column}`"),
                        })
                    }
                }
            };
            match role.as_str() {
                "name" => mapping.name = Some(index),
                "host" => mapping.host = Some(index),
                "port" => mapping.port = Some(index),
                "user" => mapping.user = Some(index),
                "group" => mapping.group = Some(index),
                _ => {}
            }
        }
        Ok(mapping)
    }

    /// The mapping as the `--map` specification that would produce it.
    pub fn to_spec(&self) -> String {
        let mut parts = Vec::new();
        for role in ROLES {
            if let Some(i) = self.column(role) {
                parts.push(format!("{role}={}", i + 1));
            }
        }
        parts.join(",")
    }
}

/// The name of a column, without case, spaces or dashes.
fn normalise(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// The header row of a CSV — the first row's fields.
///
/// An empty file has no header, and an empty header is not an error: the
/// mapping step asks the person for the columns then.
pub fn csv_header(text: &str) -> Vec<String> {
    let rows = parse_rows(text);
    rows.first()
        .map(|(_, fields)| fields.iter().map(|f| f.trim().to_string()).collect())
        .unwrap_or_default()
}

/// The candidates a CSV holds, under a mapping.
///
/// The **file** is not set: this function takes the text and the mapping and
/// knows nothing about where the text came from. The caller that read the
/// file puts the path on the candidates
/// ([`Imported::with_file`](super::Imported::with_file)).
///
/// The **line** of a candidate is the line of the row it came from, counted
/// from 1 — the header is line 1, so the first row of hosts is line 2.
pub fn csv_candidates(text: &str, mapping: &CsvMapping) -> Result<Vec<Candidate>, ImportError> {
    let Some(host_column) = mapping.host else {
        return Err(ImportError::NoHostColumn {
            path: PathBuf::new(),
            message: "the mapping does not say which column holds the host".to_string(),
        });
    };
    let rows = parse_rows(text);
    let Some((_, header)) = rows.first() else {
        return Ok(Vec::new());
    };
    let mut candidates = Vec::new();
    for (line, fields) in rows.iter().skip(1) {
        if fields.len() != header.len() {
            return Err(ImportError::Malformed {
                path: PathBuf::new(),
                line: *line,
                message: format!(
                    "the row has {} field{} and the header has {}",
                    fields.len(),
                    if fields.len() == 1 { "" } else { "s" },
                    header.len()
                ),
            });
        }
        let hostname = fields
            .get(host_column)
            .map(|f| f.trim())
            .unwrap_or_default()
            .to_string();
        if hostname.is_empty() {
            // A row without a host is a row that is not a host — it is not a
            // fault: a spreadsheet has a title row and a note row.
            continue;
        }
        let port = match mapping.port.and_then(|i| fields.get(i)) {
            Some(raw) if !raw.trim().is_empty() => {
                raw.trim()
                    .parse::<u16>()
                    .map_err(|_| ImportError::Malformed {
                        path: PathBuf::new(),
                        line: *line,
                        message: format!("the port `{}` is not a number", raw.trim()),
                    })?
            }
            _ => 22,
        };
        let user = mapping
            .user
            .and_then(|i| fields.get(i))
            .map(|f| f.trim().to_string())
            .unwrap_or_default();
        let group = mapping
            .group
            .and_then(|i| fields.get(i))
            .and_then(|f| super::foreign_folder_path(f.trim()));
        let alias = match mapping.name.and_then(|i| fields.get(i)) {
            Some(raw) if !raw.trim().is_empty() => raw.trim().to_string(),
            _ => {
                if port == 22 {
                    hostname.clone()
                } else {
                    format!("{hostname}:{port}")
                }
            }
        };
        candidates.push(Candidate {
            alias,
            file: PathBuf::new(),
            line: *line,
            group,
            user,
            hostname,
            port,
            imported: false,
            identity_file: None,
            note: String::new(),
        });
    }
    Ok(candidates)
}

/// The candidates of a CSV, as an [`Imported`].
pub fn csv_imported(text: &str, mapping: &CsvMapping) -> Result<Imported, ImportError> {
    let candidates = csv_candidates(text, mapping)?;
    Ok(Imported {
        source: ImportSource::Csv,
        candidates,
        skipped: Vec::new(),
    })
}

/// Reads a CSV into its rows, with the line each row starts on.
fn parse_rows(text: &str) -> Vec<(u32, Vec<String>)> {
    let mut rows: Vec<(u32, Vec<String>)> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut line = 1u32;
    let mut row_line = 1u32;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                if c == '\n' {
                    line += 1;
                }
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => in_quotes = true,
            ',' => fields.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                fields.push(std::mem::take(&mut field));
                rows.push((row_line, std::mem::take(&mut fields)));
                row_line = line + 1;
                line += 1;
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !fields.is_empty() {
        fields.push(field);
        rows.push((row_line, fields));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "name,host,port,user,group\n\
                       web-1,192.0.2.10,2222,root,PROD\n\
                       db-1,192.0.2.11,22,admin,STAGING\n";

    #[test]
    fn the_header_is_the_first_row() {
        assert_eq!(
            csv_header(CSV),
            vec!["name", "host", "port", "user", "group"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn the_guess_finds_the_columns_by_their_names() {
        let mapping = CsvMapping::guess(&csv_header(CSV));
        assert_eq!(mapping.name, Some(0));
        assert_eq!(mapping.host, Some(1));
        assert_eq!(mapping.port, Some(2));
        assert_eq!(mapping.user, Some(3));
        assert_eq!(mapping.group, Some(4));
    }

    #[test]
    fn the_candidates_carry_the_values_of_their_columns() {
        let mapping = CsvMapping::guess(&csv_header(CSV));
        let candidates = csv_candidates(CSV, &mapping).unwrap();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].alias, "web-1");
        assert_eq!(candidates[0].hostname, "192.0.2.10");
        assert_eq!(candidates[0].port, 2222);
        assert_eq!(candidates[0].user, "root");
        assert_eq!(candidates[0].group.as_deref(), Some("PROD"));
        assert_eq!(candidates[0].line, 2, "the header is line 1");
    }

    #[test]
    fn without_a_name_column_the_host_is_the_alias() {
        let mapping = CsvMapping {
            host: Some(0),
            port: Some(1),
            ..CsvMapping::empty()
        };
        let candidates = csv_candidates("host,port\n192.0.2.10,2222\n", &mapping).unwrap();
        assert_eq!(candidates[0].alias, "192.0.2.10:2222");
    }

    #[test]
    fn a_mapping_without_a_host_is_refused() {
        let e = csv_candidates(CSV, &CsvMapping::empty()).unwrap_err();
        assert!(e.to_string().contains("which column holds the host"), "{e}");
    }

    #[test]
    fn a_row_of_a_different_width_names_the_line() {
        let text = "name,host,port\nweb-1,192.0.2.10,22\nweb-2,192.0.2.11\n";
        let mapping = CsvMapping {
            name: Some(0),
            host: Some(1),
            port: Some(2),
            ..CsvMapping::empty()
        };
        let e = csv_candidates(text, &mapping).unwrap_err();
        let text = e.to_string();
        assert!(text.contains(":3"), "{text}");
        assert!(text.contains("2 fields"), "{text}");
    }

    #[test]
    fn a_port_that_is_not_a_number_names_the_line() {
        let text = "host,port\n192.0.2.10,twenty-two\n";
        let mapping = CsvMapping {
            host: Some(0),
            port: Some(1),
            ..CsvMapping::empty()
        };
        let e = csv_candidates(text, &mapping).unwrap_err();
        assert!(e.to_string().contains(":2"), "{e}");
    }

    #[test]
    fn a_quoted_field_may_hold_a_comma_and_a_newline() {
        let text = "name,host\n\"the, host\",\"192.0.2.10\"\n\"two\nlines\",192.0.2.11\n";
        let mapping = CsvMapping {
            name: Some(0),
            host: Some(1),
            ..CsvMapping::empty()
        };
        let candidates = csv_candidates(text, &mapping).unwrap();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[0].alias, "the, host");
        assert_eq!(candidates[1].alias, "two\nlines");
        assert_eq!(candidates[1].line, 3, "the line count follows the newlines");
    }

    #[test]
    fn a_doubled_quote_is_one_quote() {
        let text = "name,host\n\"say \"\"hi\"\"\",192.0.2.10\n";
        let mapping = CsvMapping {
            name: Some(0),
            host: Some(1),
            ..CsvMapping::empty()
        };
        let candidates = csv_candidates(text, &mapping).unwrap();
        assert_eq!(candidates[0].alias, "say \"hi\"");
    }

    #[test]
    fn the_mapping_is_read_out_of_a_specification() {
        let header = csv_header(CSV);
        let mapping = CsvMapping::parse("host=2,port=port", &header).unwrap();
        assert_eq!(mapping.host, Some(1));
        assert_eq!(mapping.port, Some(2));
        assert!(CsvMapping::parse("host=9", &header).is_err());
        assert!(CsvMapping::parse("colour=1", &header).is_err());
        assert!(CsvMapping::parse("host", &header).is_err());
    }

    #[test]
    fn the_specification_is_the_inverse_of_the_mapping() {
        let mapping = CsvMapping::guess(&csv_header(CSV));
        let spec = mapping.to_spec();
        assert_eq!(spec, "name=1,host=2,port=3,user=4,group=5");
        assert_eq!(
            CsvMapping::parse(&spec, &csv_header(CSV)).unwrap(),
            mapping,
            "the specification and the mapping are one thing written twice"
        );
    }
}
