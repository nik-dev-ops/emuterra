//! The **JSON** export — a documented schema, stable for scripts.
//!
//! ```json
//! {
//!   "format": "emuterra-sessions",
//!   "version": 1,
//!   "passwords": false,
//!   "folders": [
//!     { "name": "PROD", "path": "PROD", "identity_file": null, "generate_key": false,
//!       "folders": [ … ], "hosts": [ … ] }
//!   ],
//!   "hosts": [ … the hosts in no folder … ]
//! }
//! ```
//!
//! A host is `name`, `hostname`, `port`, `user`, `alias`, `identity_file`,
//! `note`, `tags` — and `password` **only** when the export was asked for
//! passwords (a string, or `null` for a host the store has none for). The
//! tree is **nested**: a folder holds its sub-folders and its hosts, in order,
//! and an empty folder is an object with two empty arrays.

use super::{ExportHost, ExportSet};
use serde_json::{json, Map, Value};

/// The format marker.
pub const FORMAT: &str = "emuterra-sessions";
/// The schema's version.
pub const VERSION: u32 = 1;

/// The document, pretty-printed, with a final newline.
pub fn render(set: &ExportSet, with_passwords: bool) -> Vec<u8> {
    let doc = json!({
        "format": FORMAT,
        "version": VERSION,
        "passwords": with_passwords,
        "folders": folders_under(set, None, with_passwords),
        "hosts": hosts_in(set, None, with_passwords),
    });
    let mut text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    text.push('\n');
    text.into_bytes()
}

fn folders_under(set: &ExportSet, parent: Option<&str>, with_passwords: bool) -> Vec<Value> {
    set.children_of(parent)
        .map(|f| {
            json!({
                "name": super::leaf_of(&f.path),
                "path": f.path,
                "identity_file": f.identity_file,
                "generate_key": f.generate,
                "folders": folders_under(set, Some(&f.path), with_passwords),
                "hosts": hosts_in(set, Some(&f.path), with_passwords),
            })
        })
        .collect()
}

fn hosts_in(set: &ExportSet, folder: Option<&str>, with_passwords: bool) -> Vec<Value> {
    set.hosts_in(folder)
        .map(|h| host(h, with_passwords))
        .collect()
}

fn host(h: &ExportHost, with_passwords: bool) -> Value {
    let mut m = Map::new();
    m.insert("name".into(), json!(h.name()));
    m.insert("hostname".into(), json!(h.hostname));
    m.insert("port".into(), json!(h.port));
    m.insert("user".into(), json!(h.user));
    m.insert("alias".into(), json!(h.bookmark.alias));
    m.insert("identity_file".into(), json!(h.bookmark.identity_file));
    m.insert("note".into(), json!(h.bookmark.note));
    m.insert("tags".into(), json!(h.bookmark.tags));
    if with_passwords {
        m.insert(
            "password".into(),
            h.password
                .as_ref()
                .map(|p| Value::String(p.expose().to_string()))
                .unwrap_or(Value::Null),
        );
    }
    Value::Object(m)
}
