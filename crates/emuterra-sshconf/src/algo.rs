#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgoMode {
    /// A value without a prefix — **replace** the default list.
    Replace,
    /// `+name` — add to the default list.
    Append,
    /// `-name` — remove from the default list.
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlgoList {
    pub entries: Vec<(String, AlgoMode)>,
}

impl AlgoList {
    /// Parses the value of the directive.
    ///
    /// `+`/`-` is a property of the **whole value**, not of an individual element
    /// (`ssh_config(5)`): `Ciphers +3des-cbc,aes128-cbc` means "the default list
    /// plus these two" and not "add the first, then replace it with the other".
    /// The separators are a comma and whitespace. An algorithm name does not
    /// begin with `+`/`-`, so the prefix is always the first character of the
    /// first word.
    pub fn parse(value: &str) -> Self {
        let tokens: Vec<&str> = value
            .split([',', ' ', '\t'])
            .filter(|t| !t.is_empty())
            .collect();
        let Some(first) = tokens.first() else {
            return Self {
                entries: Vec::new(),
            };
        };
        let (mode, stripped_first) = match first.as_bytes()[0] {
            b'+' => (AlgoMode::Append, &first[1..]),
            b'-' => (AlgoMode::Remove, &first[1..]),
            _ => (AlgoMode::Replace, *first),
        };
        // The prefix belongs to the whole value; we tolerate it on every
        // continuation too (`+a +b` == `+a,b`), so we strip it from all of
        // them.
        let entries = tokens
            .iter()
            .map(|t| {
                let name = if std::ptr::eq(*t, *first) {
                    stripped_first
                } else {
                    t.trim_start_matches(['+', '-'])
                };
                (name.to_string(), mode)
            })
            .filter(|(n, _)| !n.is_empty())
            .collect();
        Self { entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Applies the list to the safe default values. An empty value means "keep
    /// the default", not "the list is empty".
    pub fn materialize(&self, defaults: &[&str]) -> Vec<String> {
        if self.entries.is_empty() {
            return defaults.iter().map(|s| s.to_string()).collect();
        }
        let mode = self
            .entries
            .first()
            .map(|(_, m)| *m)
            .unwrap_or(AlgoMode::Replace);
        match mode {
            AlgoMode::Replace => self.entries.iter().map(|(n, _)| n.clone()).collect(),
            AlgoMode::Append => {
                let mut out: Vec<String> = defaults.iter().map(|s| s.to_string()).collect();
                for (name, _) in &self.entries {
                    if !out.iter().any(|x| x == name) {
                        out.push(name.clone());
                    }
                }
                out
            }
            AlgoMode::Remove => {
                let mut out: Vec<String> = defaults.iter().map(|s| s.to_string()).collect();
                for (name, _) in &self.entries {
                    out.retain(|x| x != name);
                }
                out
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULTS: &[&str] = &["aes256-gcm@openssh.com", "aes128-ctr", "3des-cbc"];

    #[test]
    fn plus_prefix_appends_to_defaults() {
        let l = AlgoList::parse("+3des-cbc");
        assert_eq!(
            l.materialize(DEFAULTS),
            ["aes256-gcm@openssh.com", "aes128-ctr", "3des-cbc"]
        );
    }

    #[test]
    fn minus_prefix_removes_from_defaults() {
        assert_eq!(
            AlgoList::parse("-3des-cbc").materialize(DEFAULTS),
            ["aes256-gcm@openssh.com", "aes128-ctr"]
        );
    }

    #[test]
    fn plain_value_replaces_defaults() {
        assert_eq!(
            AlgoList::parse("cbc,aes256-cbc").materialize(DEFAULTS),
            ["cbc", "aes256-cbc"]
        );
    }

    #[test]
    fn empty_list_keeps_defaults() {
        assert!(AlgoList::parse("").is_empty());
        assert_eq!(AlgoList::parse("").materialize(DEFAULTS), DEFAULTS.to_vec());
    }

    #[test]
    fn comma_and_space_separators_both_work() {
        assert_eq!(AlgoList::parse("+a,b").materialize(&[]), ["a", "b"]);
        assert_eq!(AlgoList::parse("+a b").materialize(&[]), ["a", "b"]);
    }

    #[test]
    fn prefix_applies_to_whole_value_not_per_element() {
        // `+b,a` = default + b + a; and not "add b, then replace it with a"
        assert_eq!(AlgoList::parse("+b,a").materialize(&["x"]), ["x", "b", "a"]);
    }

    #[test]
    fn minus_prefix_removes_every_listed_item() {
        assert_eq!(
            AlgoList::parse("-3des-cbc,aes128-ctr").materialize(DEFAULTS),
            ["aes256-gcm@openssh.com"]
        );
    }

    #[test]
    fn prefix_on_later_elements_is_tolerated_like_openssh() {
        // `+a +b` is an invalid notation for ssh_config, but we treat it as
        // `+a,b` instead of dropping the second element or panicking
        assert_eq!(
            AlgoList::parse("+a +b").materialize(&["x"]),
            ["x", "a", "b"]
        );
    }

    #[test]
    fn duplicate_entries_are_added_once() {
        assert_eq!(AlgoList::parse("+x,+x").materialize(&["y"]), ["y", "x"]);
    }

    #[test]
    fn bare_plus_yields_nothing() {
        assert_eq!(AlgoList::parse("+").materialize(&["y"]), ["y"]);
    }
}
