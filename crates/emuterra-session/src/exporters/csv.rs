//! The **CSV** export — one row per host, the columns CSV import reads by
//! default.
//!
//! The header is [`super::TABLE_COLUMNS`] — `name,host,port,user,folder,
//! identity_file,note` — and `password` after them **only** when passwords were
//! asked for. `CsvMapping::guess` maps `name`, `host`, `port`, `user` and
//! `folder` with no mapping step, so a file this writes reads back as the same
//! candidates (`tests/export.rs` proves it through the importer itself).
//!
//! RFC 4180: CRLF line endings, a field quoted when it holds a comma, a quote,
//! a line break or a leading or trailing space, and a quote doubled inside.
//!
//! The tree is a `folder` column with the **full** path (`PROD/db`); an empty
//! folder has no row to sit on, and the summary says how many were lost.

use super::ExportSet;

/// The whole file.
pub fn render(set: &ExportSet, with_passwords: bool) -> String {
    let mut out = String::new();
    push_row(&mut out, &super::table_header(with_passwords));
    for h in &set.hosts {
        push_row(&mut out, &super::table_row(h, with_passwords));
    }
    out
}

fn push_row(out: &mut String, fields: &[String]) {
    let line: Vec<String> = fields.iter().map(|f| quote(f)).collect();
    out.push_str(&line.join(","));
    out.push_str("\r\n");
}

/// One field, quoted when it has to be.
pub fn quote(field: &str) -> String {
    let needs =
        field.contains([',', '"', '\n', '\r']) || field.starts_with(' ') || field.ends_with(' ');
    if needs {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_is_quoted_only_when_it_has_to_be() {
        assert_eq!(quote("web-1"), "web-1");
        assert_eq!(quote("a,b"), "\"a,b\"");
        assert_eq!(quote("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(quote(" x"), "\" x\"");
    }
}
