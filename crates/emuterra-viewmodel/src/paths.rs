//! The pure path and name rules of the Files page.
//!
//! They have no I/O and no drawing.

/// A name that may become a path component.
///
/// A name is **data**: a separator or a `..` is refused here and never
/// reaches the file system or the server — the rule of `emuterra_core::copy`,
/// which the pane's own copy follows.
pub fn refuse_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("the name is empty".to_string());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| matches!(c, '\0' | '\n' | '\r'))
    {
        return Err(format!("“{name}” cannot be a name"));
    }
    Ok(trimmed.to_string())
}

/// The remote child's path: `directory` and `name` joined with one `/`.
pub fn remote_join(directory: &str, name: &str) -> String {
    if directory.ends_with('/') {
        format!("{directory}{name}")
    } else {
        format!("{directory}/{name}")
    }
}

/// The last component of a path, in either spelling.
pub fn name_of(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
}

/// The folder above a remote path; `/` is the nearest directory above
/// everything the client can name (the home `.` and a relative path have no
/// parent it can spell). The transfer crate owns the rule.
pub fn remote_parent(path: &str) -> String {
    String::from_utf8_lossy(&emuterra_transfer::dircache::parent_or_root(
        path.as_bytes(),
    ))
    .into_owned()
}

/// The path the person typed, in the protocol's words.
///
/// A `~` in the field means the home folder and the server will not know that,
/// so `~` becomes `.` and `~/name` becomes `./name` — the same folder in the
/// spelling the server does answer.
pub fn remote_path_as_typed(path: &str) -> String {
    if path == "~" {
        return ".".to_string();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("./{rest}");
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_a_separator_or_dots_is_refused() {
        for bad in ["", "  ", ".", "..", "a/b", "a\\b", "a\nb", "a\0b"] {
            assert!(refuse_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(refuse_name("  ok.txt "), Ok("ok.txt".to_string()));
    }

    #[test]
    fn joining_and_splitting_remote_paths() {
        assert_eq!(remote_join("/a", "b"), "/a/b");
        assert_eq!(remote_join("/a/", "b"), "/a/b");
        assert_eq!(name_of("/a/b/"), "b");
        assert_eq!(name_of("C:\\x\\y.txt"), "y.txt");
        for (path, parent) in [
            ("/var/log", "/var"),
            ("/var/log/", "/var"),
            ("/var", "/"),
            ("/", "/"),
            ("srv", "/"),
            ("", "/"),
            (".", "/"),
        ] {
            assert_eq!(remote_parent(path), parent, "{path:?}");
        }
    }

    #[test]
    fn a_tilde_becomes_the_servers_own_spelling() {
        assert_eq!(remote_path_as_typed("~"), ".");
        assert_eq!(remote_path_as_typed("~/x"), "./x");
        assert_eq!(remote_path_as_typed("/x"), "/x");
    }
}
