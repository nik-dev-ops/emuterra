//! **A host in a few lines** — what the sidebar's tooltip says about a host:
//! its name, the alias it stands on, the host name, the port, the user and how
//! it signs in.
//!
//! The values are the ones the connect path uses: the layered values of the
//! host browser (bookmark over ssh config over defaults) and, for the sign-in,
//! the bookmark's own key, then its auth mode, then the ssh config's
//! resolution. **No secret is read**: a key is named by its path as written,
//! never opened, and a password is only said to be the method.

use crate::bookmarks::Bookmark;
use crate::hosts::{Attribute, HostEntry, SidebarSource};
use emuterra_sshconf::resolve::AuthPolicy;
use std::path::Path;

/// How the host signs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthSummary {
    /// A password.
    Password,
    /// A private key, by its path as written.
    Key(String),
    /// Another method, by the name the bookmark or the config gives it.
    Other(String),
}

/// What the tooltip lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostSummary {
    /// The bookmark's name (the row's label).
    pub name: String,
    /// The ssh config alias the bookmark stands on, when it names one.
    pub alias: Option<String>,
    /// The host name in force.
    pub hostname: String,
    /// The port in force.
    pub port: String,
    /// The user in force.
    pub user: String,
    /// How it signs in.
    pub auth: AuthSummary,
    /// The bookmark's free-text note (empty when there is none).
    pub note: String,
}

/// The summary of a browser row and the bookmark behind it.
pub fn summarize(entry: &HostEntry, bookmark: Option<&Bookmark>) -> HostSummary {
    let value = |a: Attribute| entry.layers.effective(a).unwrap_or_default().to_string();
    let resolved = entry.resolved.as_ref();
    let auth = if let Some(file) = bookmark
        .and_then(|b| b.identity_file.as_deref())
        .filter(|f| !f.trim().is_empty())
    {
        AuthSummary::Key(file.to_string())
    } else if let Some(mode) = bookmark
        .map(|b| b.auth.mode.trim())
        .filter(|m| !m.is_empty() && *m != "ask" && *m != "auto")
    {
        match mode {
            "password" => AuthSummary::Password,
            other => match resolved.and_then(|r| r.identity_files.first()) {
                Some(f) if other == "key" => AuthSummary::Key(f.clone()),
                _ => AuthSummary::Other(other.to_string()),
            },
        }
    } else {
        match resolved {
            Some(r) if r.auth == AuthPolicy::PasswordOnly => AuthSummary::Password,
            Some(r) if !r.identity_files.is_empty() => {
                AuthSummary::Key(r.identity_files[0].clone())
            }
            _ => AuthSummary::Password,
        }
    };
    HostSummary {
        name: entry.alias.clone(),
        alias: bookmark
            .and_then(|b| b.alias.clone())
            .filter(|a| !a.trim().is_empty() && *a != entry.alias),
        hostname: value(Attribute::Hostname),
        port: value(Attribute::Port),
        user: value(Attribute::User),
        auth,
        note: bookmark.map(|b| b.note.clone()).unwrap_or_default(),
    }
}

/// The summary of the host called `name`, read from the files the sidebar is
/// built from. `None` when no row has that name.
pub fn summary_for(
    ssh_config: &Path,
    bookmarks: &Path,
    source: SidebarSource,
    name: &str,
) -> Option<HostSummary> {
    let browser = crate::hosts::host_browser(ssh_config, bookmarks, source);
    let entry = browser
        .groups
        .iter()
        .flat_map(|g| g.hosts.iter())
        .find(|h| h.alias == name)?;
    let store = crate::bookmarks::BookmarkStore::with_settings(
        bookmarks.to_path_buf(),
        ssh_config
            .parent()
            .unwrap_or(Path::new("."))
            .join("settings.toml"),
    );
    let bookmark = store
        .load()
        .ok()
        .and_then(|all| all.into_iter().find(|b| b.name == name));
    Some(summarize(entry, bookmark.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hosts::{Layer, Source};

    fn entry() -> HostEntry {
        let mut e = HostEntry {
            alias: "web-1".into(),
            ..HostEntry::default()
        };
        e.layers.hostname = vec![Layer {
            source: Source::Bookmark,
            value: "192.0.2.10".into(),
        }];
        e.layers.port = vec![Layer {
            source: Source::Default,
            value: "22".into(),
        }];
        e.layers.user = vec![Layer {
            source: Source::Bookmark,
            value: "deploy".into(),
        }];
        e
    }

    #[test]
    fn a_bookmark_key_is_named_by_its_path_as_written() {
        let b = Bookmark {
            name: "web-1".into(),
            alias: Some("web".into()),
            identity_file: Some("~/.ssh/id_example".into()),
            ..Bookmark::default()
        };
        let s = summarize(&entry(), Some(&b));
        assert_eq!(s.auth, AuthSummary::Key("~/.ssh/id_example".into()));
        assert_eq!(s.alias.as_deref(), Some("web"));
        assert_eq!(
            (s.hostname.as_str(), s.port.as_str(), s.user.as_str()),
            ("192.0.2.10", "22", "deploy")
        );
    }

    #[test]
    fn a_password_bookmark_says_password_and_no_alias_is_none() {
        let mut b = Bookmark {
            name: "web-1".into(),
            ..Bookmark::default()
        };
        b.auth.mode = "password".into();
        let s = summarize(&entry(), Some(&b));
        assert_eq!(s.auth, AuthSummary::Password);
        assert_eq!(s.alias, None);
    }

    #[test]
    fn the_summary_carries_the_bookmarks_note() {
        let b = Bookmark {
            name: "web-1".into(),
            note: "owner: ops\nrenew in March".into(),
            ..Bookmark::default()
        };
        assert_eq!(
            summarize(&entry(), Some(&b)).note,
            "owner: ops\nrenew in March"
        );
        assert_eq!(summarize(&entry(), None).note, "");
    }
}
