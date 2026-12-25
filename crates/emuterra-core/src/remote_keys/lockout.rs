//! Lock-out protection (spec section 4.3), **pure**: a removal is refused, not
//! just warned about, when it could leave the person outside their own account.
//!
//! The rules, for an edit that leaves `remaining` keys in the account:
//!
//! * the account is **not** the one we are connected as: an empty result is a
//!   [`Warning`] (that account may use a password), never a refusal;
//! * the account **is** the one we are connected as and nothing would remain:
//!   refused with [`Refusal::LastKey`], unless the person said they have another
//!   way in (`allow_empty`, `--allow-empty`);
//! * the removal takes a key this session may have authenticated with: another
//!   key that is **on this machine** must remain, and a **second connection**
//!   made with that other key must succeed **before** anything is written —
//!   the rotation's "verify before remove" rule.
//!
//! The session's key is not known exactly (the connection tried the host's
//! identity files in turn), so `possible_session_keys` lists every local key
//! the host could have used and the rule applies if the edit removes any of them.

/// Why a removal is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No key would be left in the account we are connected as.
    LastKey,
    /// The key of this connection would go and no other key of this machine
    /// would still work.
    SessionKeyNoAlternative,
    /// The second connection with the remaining key did not authenticate. The
    /// detail is text from the connect and is shown sanitised.
    SecondConnectionFailed(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::LastKey => f.write_str(
                "this would remove the last key of the account you are connected as; \
                 confirm that you have another way in (--allow-empty) to do it",
            ),
            Refusal::SessionKeyNoAlternative => f.write_str(
                "this is the key you are connected with and no other key of yours would still work",
            ),
            Refusal::SecondConnectionFailed(detail) => write!(
                f,
                "a second connection with the key that stays did not work, so the edit was not \
                 made: {detail}"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// A consequence the person must be told about, which does not stop the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// Another account would have no key left: it may use a password.
    OtherAccountMayUsePassword,
}

/// What the check needs to know.
#[derive(Clone, Debug, Default)]
pub struct LockoutContext {
    /// The account edited is the account this connection is logged in as.
    pub connected_as_target: bool,
    /// Fingerprints of the local keys this connection may have used.
    pub possible_session_keys: Vec<String>,
    /// Fingerprints of every key on this machine (vault and `~/.ssh`).
    pub local_keys: Vec<String>,
    /// Keys the account accepts in its **other** authorized-keys files.
    pub keys_elsewhere: Vec<String>,
    /// The person confirmed they have another way in.
    pub allow_empty: bool,
}

/// Proves that a key works by logging in with **only** that key.
pub trait SecondConnection {
    /// Connects with the local key of this fingerprint and nothing else.
    fn verify(&mut self, fingerprint: &str) -> Result<(), String>;
}

/// A [`SecondConnection`] for callers that cannot open one: it always fails, so
/// a removal of the session's key is refused rather than assumed safe.
pub struct NoSecondConnection;

impl SecondConnection for NoSecondConnection {
    fn verify(&mut self, _fingerprint: &str) -> Result<(), String> {
        Err("no second connection is available".to_string())
    }
}

/// Decides whether removing `removed` and keeping `remaining` (this file's
/// keys after the edit) is allowed.
pub fn check(
    context: &LockoutContext,
    removed: &[String],
    remaining: &[String],
    second: &mut dyn SecondConnection,
) -> Result<Vec<Warning>, Refusal> {
    let mut left: Vec<&String> = remaining
        .iter()
        .chain(context.keys_elsewhere.iter())
        .collect();
    left.sort();
    left.dedup();
    if removed.is_empty() {
        return Ok(Vec::new());
    }
    if !context.connected_as_target {
        return Ok(if left.is_empty() {
            vec![Warning::OtherAccountMayUsePassword]
        } else {
            Vec::new()
        });
    }
    if left.is_empty() {
        return if context.allow_empty {
            Ok(Vec::new())
        } else {
            Err(Refusal::LastKey)
        };
    }
    let takes_session_key = removed
        .iter()
        .any(|fp| context.possible_session_keys.contains(fp));
    if takes_session_key {
        let Some(other) = left.iter().find(|fp| context.local_keys.contains(**fp)) else {
            return Err(Refusal::SessionKeyNoAlternative);
        };
        second
            .verify(other)
            .map_err(Refusal::SecondConnectionFailed)?;
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        result: Result<(), String>,
        asked: Vec<String>,
    }

    impl SecondConnection for Fake {
        fn verify(&mut self, fingerprint: &str) -> Result<(), String> {
            self.asked.push(fingerprint.to_string());
            self.result.clone()
        }
    }

    fn ok() -> Fake {
        Fake {
            result: Ok(()),
            asked: Vec::new(),
        }
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn own() -> LockoutContext {
        LockoutContext {
            connected_as_target: true,
            possible_session_keys: s(&["A"]),
            local_keys: s(&["A", "B"]),
            ..Default::default()
        }
    }

    #[test]
    fn the_last_key_of_the_connected_account_is_refused_unless_confirmed() {
        let mut second = ok();
        assert_eq!(
            check(&own(), &s(&["X"]), &[], &mut second),
            Err(Refusal::LastKey)
        );
        let confirmed = LockoutContext {
            allow_empty: true,
            ..own()
        };
        assert_eq!(check(&confirmed, &s(&["X"]), &[], &mut second), Ok(vec![]));
    }

    #[test]
    fn keys_in_another_file_of_the_account_count_as_remaining() {
        let context = LockoutContext {
            keys_elsewhere: s(&["Z"]),
            ..own()
        };
        assert_eq!(check(&context, &s(&["X"]), &[], &mut ok()), Ok(vec![]));
    }

    #[test]
    fn another_account_left_empty_is_a_warning_not_a_refusal() {
        let context = LockoutContext {
            connected_as_target: false,
            ..own()
        };
        assert_eq!(
            check(&context, &s(&["X"]), &[], &mut ok()),
            Ok(vec![Warning::OtherAccountMayUsePassword])
        );
    }

    #[test]
    fn removing_the_session_key_needs_another_local_key_and_a_second_connection() {
        let mut second = ok();
        assert_eq!(
            check(&own(), &s(&["A"]), &s(&["B"]), &mut second),
            Ok(vec![])
        );
        assert_eq!(second.asked, vec!["B".to_string()]);
    }

    #[test]
    fn removing_the_session_key_with_only_foreign_keys_left_is_refused() {
        let mut second = ok();
        assert_eq!(
            check(&own(), &s(&["A"]), &s(&["Q"]), &mut second),
            Err(Refusal::SessionKeyNoAlternative)
        );
        assert!(second.asked.is_empty());
    }

    #[test]
    fn a_failed_second_connection_refuses_the_removal() {
        let mut second = Fake {
            result: Err("denied".into()),
            asked: Vec::new(),
        };
        assert_eq!(
            check(&own(), &s(&["A"]), &s(&["B"]), &mut second),
            Err(Refusal::SecondConnectionFailed("denied".into()))
        );
        assert_eq!(
            check(&own(), &s(&["A"]), &s(&["B"]), &mut NoSecondConnection),
            Err(Refusal::SecondConnectionFailed(
                "no second connection is available".into()
            ))
        );
    }

    #[test]
    fn removing_another_key_needs_no_second_connection() {
        let mut second = ok();
        assert_eq!(
            check(&own(), &s(&["X"]), &s(&["A"]), &mut second),
            Ok(vec![])
        );
        assert!(second.asked.is_empty());
    }
}
