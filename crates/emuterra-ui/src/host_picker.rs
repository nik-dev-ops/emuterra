//! The **host picker** — a checklist of every saved host, grouped by folder.
//!
//! ## What this file is
//!
//! A **reusable** panel: the *Run on many hosts* form's **Hosts** field gets a
//! *Choose…* button, and the button opens this panel — a checklist of every
//! host the program knows, **grouped by folder**, with a **filter** and a
//! **select all** for every group. The hosts the person ticks **fill the
//! field**, and the field is still a field: typing into it still works.
//!
//! ## Why the panel and not a list of the host's own
//!
//! Because the host's own list is the **sidebar**, and the sidebar is not
//! reachable from a form that has the keyboard: the form is a **pop-up**, and
//! a pop-up has the keyboard. The picker is the way to name the hosts **from
//! inside the form**.
//!
//! ## The model and the rows
//!
//! One model ([`HostPicker`]) and one builder ([`HostPicker::modal`]), and the
//! window asks the model the two questions it has: *which hosts are ticked*
//! and *what does the panel look like now*.

use emuterra_session::tr;

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalRow};

/// The panel's title.
pub const TITLE: &str = "host-picker.title";
/// The label of the filter field.
pub const FILTER_LABEL: &str = "host-picker.filter";
/// The button that ticks every host of a group.
pub const SELECT_ALL: &str = "host-picker.select-all";
/// The button that unticks every host of a group.
pub const SELECT_NONE: &str = "host-picker.select-none";
/// The *Cancel* button.
pub const CANCEL: &str = "cancel";
/// The button that takes the ticked hosts back to the form.
pub const USE: &str = "host-picker.use";
/// The key of the filter field.
pub const FILTER_FIELD: &str = "host-picker-filter";
/// The prefix of a host's check box.
pub const HOST_PREFIX: &str = "host-picker-host-";
/// The prefix of a group's button.
pub const GROUP_PREFIX: &str = "host-picker-group-";

/// One host the picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerHost {
    /// The alias — what the person reads.
    pub alias: String,
    /// The folder path the host is in (`PROD/EU`), empty when it is in none.
    pub folder: String,
    /// The bookmark tags the picker can filter by.
    pub tags: Vec<String>,
}

impl PickerHost {
    /// The host, from the window's own facts.
    pub fn new(alias: impl Into<String>, folder: impl Into<String>) -> Self {
        Self {
            alias: alias.into(),
            folder: folder.into(),
            tags: Vec::new(),
        }
    }
}

/// The **host picker** — the model behind the panel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HostPicker {
    /// Every host the program knows, in the order it knows them.
    hosts: Vec<PickerHost>,
    /// The filter's text.
    filter: String,
    /// The aliases that are ticked.
    checked: Vec<String>,
}

impl HostPicker {
    /// The picker, over the hosts it is given.
    pub fn new(hosts: Vec<PickerHost>) -> Self {
        Self {
            hosts,
            filter: String::new(),
            checked: Vec::new(),
        }
    }

    /// The hosts the picker offers.
    pub fn hosts(&self) -> &[PickerHost] {
        &self.hosts
    }

    /// The aliases that are ticked, in the order the hosts were given.
    pub fn checked(&self) -> Vec<String> {
        self.hosts
            .iter()
            .filter(|host| self.checked.contains(&host.alias))
            .map(|host| host.alias.clone())
            .collect()
    }

    /// Takes the filter's value from the panel's own values.
    ///
    /// The **filter** is a live field: every keystroke narrows the list, and
    /// the panel is rebuilt around it — the same rule the *Host manager*'s
    /// filter follows.
    pub fn apply(&mut self, values: &[(String, String)]) {
        for (key, value) in values {
            if key == FILTER_FIELD {
                self.filter = value.clone();
            }
        }
    }

    /// Copies the panel's **check boxes** into the model.
    ///
    /// The check boxes are the **panel's** rows — the same rule the *import
    /// checklist* follows — and the copy is made **before**
    /// the panel is rebuilt around the filter, so a tick is not lost.
    pub fn sync_checked(&mut self, rows: &[crate::modal::ModalRow]) {
        let mut checked = Vec::new();
        for row in rows {
            let (key, selected) = match row {
                crate::modal::ModalRow::Choice { key, selected, .. }
                | crate::modal::ModalRow::ChoiceColumn { key, selected, .. } => (key, selected),
                _ => continue,
            };
            if !selected {
                continue;
            }
            if let Some(alias) = key.strip_prefix(HOST_PREFIX) {
                checked.push(alias.to_string());
            }
        }
        self.checked = checked;
    }

    /// Ticks a host — or unticks it, if it is ticked.
    pub fn toggle_host(&mut self, alias: &str) -> bool {
        if !self.hosts.iter().any(|host| host.alias == alias) {
            return false;
        }
        if let Some(at) = self.checked.iter().position(|a| a == alias) {
            self.checked.remove(at);
        } else {
            self.checked.push(alias.to_string());
        }
        true
    }

    /// Ticks the host of a **check box** — the key names the host.
    pub fn toggle_host_by_key(&mut self, key: &str) -> bool {
        let Some(alias) = key.strip_prefix(HOST_PREFIX) else {
            return false;
        };
        self.toggle_host(alias)
    }

    /// Ticks every host of a group — or unticks them all, if they are all
    /// ticked.
    ///
    /// The key names the group's **index**, and the index is the picker's own
    /// grouping: the window asks the model, and the model and the panel cannot
    /// disagree about which group is which.
    pub fn toggle_group_by_key(&mut self, key: &str) -> bool {
        let Some(index) = key.strip_prefix(GROUP_PREFIX) else {
            return false;
        };
        let Ok(index) = index.parse::<usize>() else {
            return false;
        };
        let groups = self.groups();
        let Some((_, hosts)) = groups.get(index) else {
            return false;
        };
        // The group's **aliases**, copied out: the ticks change the model's
        // own list, and the list the groups were built from borrows it.
        let aliases: Vec<String> = hosts.iter().map(|host| host.alias.clone()).collect();
        let all = aliases.iter().all(|alias| self.checked.contains(alias));
        for alias in aliases {
            if all {
                if let Some(at) = self.checked.iter().position(|a| *a == alias) {
                    self.checked.remove(at);
                }
            } else if !self.checked.contains(&alias) {
                self.checked.push(alias);
            }
        }
        true
    }

    /// The panel the window draws.
    pub fn modal(&self) -> Modal {
        let mut rows = vec![ModalRow::Input {
            key: FILTER_FIELD.to_string(),
            label: tr!(FILTER_LABEL),
            field: Field::with_text(&self.filter),
        }];
        for (index, (folder, hosts)) in self.groups().iter().enumerate() {
            let all = hosts.iter().all(|host| self.checked.contains(&host.alias));
            rows.push(ModalRow::GroupAction {
                key: format!("{GROUP_PREFIX}{index}"),
                heading: group_label(folder),
                label: if all {
                    tr!(SELECT_NONE)
                } else {
                    tr!(SELECT_ALL)
                },
                plain: false,
            });
            for (column, host) in hosts.iter().enumerate() {
                rows.push(ModalRow::ChoiceColumn {
                    key: format!("{HOST_PREFIX}{}", host.alias),
                    label: host.alias.clone(),
                    selected: self.checked.contains(&host.alias),
                    right: column % 2 == 1,
                    lead: String::new(),
                });
            }
        }
        rows.push(ModalRow::Buttons {
            buttons: vec![
                ModalButton::new(CANCEL, tr!("button-cancel")),
                // **Use these hosts** is the action the panel exists for.
                if self.checked.is_empty() {
                    ModalButton::new(USE, tr!(USE)).primary().disabled()
                } else {
                    ModalButton::new(USE, tr!(USE)).primary()
                },
            ],
            selected: 1,
        });
        let mut modal = Modal::new(tr!(TITLE), rows).with_help_kind("host-picker-modal");
        // How many hosts are ticked is the footer's status.
        modal.footer_status = Some(if self.checked.is_empty() {
            tr!("host-picker.tick-to-use")
        } else {
            tr!(
                "host-picker.footer-status",
                "ticked" => &self.checked.len().to_string(),
                "total" => &self.hosts.len().to_string()
            )
        });
        modal
    }

    /// The **groups** the panel shows: the folder path and the hosts in it,
    /// in the order the hosts were given.
    ///
    /// The hosts of no folder are one group of their own, and they come
    /// **last**: a person reads the folders first.
    ///
    /// The **rule** is [`crate::host_groups::group_by_folder`]'s — the host
    /// manager groups the same hosts the same way, and two rules would be two
    /// answers to "which folder is this host in".
    fn groups(&self) -> Vec<(String, Vec<&PickerHost>)> {
        let items: Vec<(String, &PickerHost)> = self
            .hosts
            .iter()
            .filter(|host| self.matches(host))
            .map(|host| (host.folder.clone(), host))
            .collect();
        crate::host_groups::group_by_folder(items)
    }

    /// Whether the host passes the filter.
    fn matches(&self, host: &PickerHost) -> bool {
        let mut plain = Vec::new();
        for part in self.filter.split_whitespace() {
            if let Some(tag) = part.strip_prefix("tag:") {
                if tag.is_empty()
                    || !host
                        .tags
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(tag))
                {
                    return false;
                }
            } else {
                plain.push(part);
            }
        }
        let filter = plain.join(" ").to_lowercase();
        filter.is_empty()
            || host.alias.to_lowercase().contains(&filter)
            || host.folder.to_lowercase().contains(&filter)
    }
}

/// The **heading** of a group — the folder's path, or the words for the hosts
/// that are in no folder.
///
/// The words are [`crate::host_groups`]'s, so the picker and the host manager
/// call the folder of no folder the same thing.
fn group_label(folder: &str) -> String {
    crate::host_groups::folder_name(folder)
}

#[cfg(test)]
mod tag_filter_tests {
    use super::*;

    #[test]
    fn host_picker_requires_every_tag_filter_term() {
        let host = |alias: &str, tags: &[&str]| {
            let mut host = PickerHost::new(alias, "PROD");
            host.tags = tags.iter().map(|tag| (*tag).to_string()).collect();
            host
        };
        let picker = HostPicker::new(vec![
            host("web-1", &["prod", "eu"]),
            host("web-2", &["prod"]),
        ]);
        let mut picker = picker;
        picker.apply(&[(FILTER_FIELD.into(), "tag:prod tag:eu".into())]);
        let aliases: Vec<_> = picker
            .groups()
            .into_iter()
            .flat_map(|(_, hosts)| hosts.into_iter().map(|host| host.alias.as_str()))
            .collect();
        assert_eq!(aliases, ["web-1"]);
    }
}
