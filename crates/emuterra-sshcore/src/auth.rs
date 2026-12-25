//! The order of authentication: a state machine from the design, without a
//! network.
use std::num::NonZeroU8;
use std::path::PathBuf;

/// The kind of authentication (`PreferredAuthentications`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AuthMethodKind {
    PublicKey,
    Password,
    KeyboardInteractive,
}

impl AuthMethodKind {
    /// The name of the method as SSH sends it.
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::PublicKey => "publickey",
            Self::Password => "password",
            Self::KeyboardInteractive => "keyboard-interactive",
        }
    }
}

/// One authentication attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthStep {
    /// A public key from disk.
    PublicKeyFile(PathBuf),
    /// A signature with a key from the SSH agent.
    PublicKeyAgent,
    /// A password. `attempts_left` is the number of attempts that
    /// `NumberOfPasswordPrompts` leaves for this method.
    Password { attempts_left: u8 },
    /// The design: the keyboard-interactive exchange.
    ///
    /// **One step, many exchanges.**
    KeyboardInteractive,
}

/// Everything that goes into the decision, without a single secret.
#[derive(Clone, Debug)]
pub struct AuthPlanInput<'a> {
    /// The order from `PreferredAuthentications`. Empty means "an empty plan" —
    /// the crate does not guess a default order, because that would be a second
    /// source of a default value.
    ///
    /// **Owned and not borrowed**, and the reason is the lifetime: the plan is
    /// built inside a connect, and the order is a list the caller built — a
    /// borrowed slice would tie its lifetime to the caller's stack frame
    /// and force every caller to keep the list alive across the whole
    /// connection. A `Vec` of three elements is not a cost.
    pub preferred: Vec<AuthMethodKind>,
    /// `PubkeyAuthentication`: on a legacy OpenSSH 4.3 server it is `no`.
    pub publickey_allowed: bool,
    /// The `IdentityFile` entries from the config.
    pub identity_files: &'a [PathBuf],
    /// `IdentitiesOnly yes`: we do not scan `~/.ssh` and we do not offer the agent.
    pub identities_only: bool,
    /// Whether the SSH agent is available.
    pub agent_available: bool,
    /// `max_auth_tries`: after that many failures we stop.
    pub max_attempts: NonZeroU8,
    /// `NumberOfPasswordPrompts`.
    pub password_prompts: NonZeroU8,
    /// The `~/.ssh/id_*` the caller knows exist (the scan is the editor's
    /// decision, not this crate's).
    pub default_identity_files: &'a [PathBuf],
}

/// The plan of attempts, already limited by the number of attempts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthPlan {
    pub steps: Vec<AuthStep>,
    pub max_attempts: u8,
    pub password_prompts: u8,
}

impl AuthPlan {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    /// The number of attempts with a password — after this
    /// `NumberOfPasswordPrompts` is exhausted.
    pub fn password_attempts(&self) -> usize {
        self.steps
            .iter()
            .filter(|step| matches!(step, AuthStep::Password { .. }))
            .count()
    }

    /// The kinds of method the plan offers at all; `None` for `none` means the
    /// server accepts the connection without proof (the replica of
    /// `authentications` from `AuthResult`).
    pub fn methods(&self) -> Vec<AuthMethodKind> {
        let mut kinds: Vec<AuthMethodKind> = Vec::new();
        for step in &self.steps {
            let kind = match step {
                AuthStep::PublicKeyFile(_) | AuthStep::PublicKeyAgent => AuthMethodKind::PublicKey,
                AuthStep::Password { .. } => AuthMethodKind::Password,
                AuthStep::KeyboardInteractive => AuthMethodKind::KeyboardInteractive,
            };
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        kinds
    }
}

/// The default order when the config says nothing: all three methods, the
/// public key first and the keyboard-interactive method **before** the
/// password.
///
/// ## Why the keyboard-interactive method is before the password
///
/// `ssh(1)` documents the order of the methods it supports as **public key,
/// keyboard-interactive, and password** — and the order is not a detail: on a
/// two-factor server that uses the keyboard-interactive method, a password
/// attempt **first** burns one of the `NumberOfPasswordPrompts` the config
/// allows, and a server that counts the wrong passwords can lock the account
/// before the challenge is asked. The order changed; the client's own order
/// lives in `emuterra_core::connect` and is built from the same list.
pub const DEFAULT_AUTH_ORDER: &[AuthMethodKind] = &[
    AuthMethodKind::PublicKey,
    AuthMethodKind::KeyboardInteractive,
    AuthMethodKind::Password,
];

/// Computes the plan of attempts according to the rules of the design.
///
/// The order follows `PreferredAuthentications`, and every rule is a consequence
/// of an item of the plan:
/// 1. `PubkeyAuthentication no` drops every key (your legacy CentOS 5 host);
/// 2. `IdentitiesOnly yes` offers only the listed `IdentityFile` entries;
/// 3. otherwise the `~/.ssh` scan first, then `IdentityFile`, then the agent;
/// 5. `max_auth_tries` (`NumberOfPasswordPrompts` is a separate number for the
///    password) shortens the plan, because OpenSSH counts every attempt into the
///    total.
pub fn plan(input: &AuthPlanInput<'_>) -> AuthPlan {
    let mut steps: Vec<AuthStep> = Vec::new();
    let mut password_left = input.password_prompts.get();
    for kind in &input.preferred {
        match kind {
            AuthMethodKind::PublicKey => {
                if !input.publickey_allowed {
                    continue;
                }
                if input.identities_only {
                    for path in input.identity_files {
                        push_unique(&mut steps, AuthStep::PublicKeyFile(path.clone()));
                    }
                } else {
                    for path in input
                        .default_identity_files
                        .iter()
                        .chain(input.identity_files.iter())
                    {
                        push_unique(&mut steps, AuthStep::PublicKeyFile(path.clone()));
                    }
                    if input.agent_available {
                        push_unique(&mut steps, AuthStep::PublicKeyAgent);
                    }
                }
            }
            AuthMethodKind::Password => {
                // Every attempt is a separate step; `attempts_left` is what is
                // left, so the UI knows whether it has a third way to offer.
                while password_left > 0 {
                    steps.push(AuthStep::Password {
                        attempts_left: password_left,
                    });
                    password_left -= 1;
                }
            }
            // The step is added only once, whatever the order says — a list
            // with the method twice would be a list asking for the same
            // exchange twice.
            AuthMethodKind::KeyboardInteractive => {
                push_unique(&mut steps, AuthStep::KeyboardInteractive);
            }
        }
    }
    // The **keyboard-interactive** step does not spend the attempt budget.
    //
    // The exchange is **one** request on the wire, and it is the one that
    // answers the question the server actually asked, so it is kept whatever
    // the budget says. The order of the steps is not changed by this: the
    // kept steps stay in the order the config gave.
    let mut kept: Vec<AuthStep> = Vec::with_capacity(steps.len());
    let mut attempts = 0usize;
    for step in steps {
        if step == AuthStep::KeyboardInteractive {
            kept.push(step);
            continue;
        }
        if attempts < usize::from(input.max_attempts.get()) {
            kept.push(step);
            attempts += 1;
        }
    }
    steps = kept;
    AuthPlan {
        steps,
        max_attempts: input.max_attempts.get(),
        password_prompts: input.password_prompts.get(),
    }
}

/// Adds a step only if it is not already there (`IdentityFile` can appear twice
/// in the config, and the `~/.ssh` scan and `IdentityFile` can overlap).
fn push_unique(steps: &mut Vec<AuthStep>, step: AuthStep) {
    if !steps.contains(&step) {
        steps.push(step);
    }
}

#[cfg(test)]
// Every test sets three to five fields of the Fixture in a row; writing them all
// in the initializer would make the test unreadable, and the warning is exactly
// about the fact that we do not do that otherwise. We silence it on the module
// on purpose, not on the crate.
#[allow(
    clippy::field_reassign_with_default,
    reason = "every test fills three to five fields after ::default(), which the initializer would only obscure"
)]
mod tests {
    use super::*;

    fn f(name: &str) -> PathBuf {
        PathBuf::from(name)
    }

    struct Fixture {
        preferred: Vec<AuthMethodKind>,
        publickey_allowed: bool,
        identity_files: Vec<PathBuf>,
        identities_only: bool,
        agent_available: bool,
        default_identity_files: Vec<PathBuf>,
    }

    impl Default for Fixture {
        fn default() -> Self {
            Self {
                preferred: DEFAULT_AUTH_ORDER.to_vec(),
                publickey_allowed: true,
                identity_files: Vec::new(),
                identities_only: false,
                agent_available: false,
                default_identity_files: Vec::new(),
            }
        }
    }

    impl Fixture {
        fn plan(&self) -> AuthPlan {
            plan(&AuthPlanInput {
                preferred: self.preferred.clone(),
                publickey_allowed: self.publickey_allowed,
                identity_files: &self.identity_files,
                identities_only: self.identities_only,
                agent_available: self.agent_available,
                max_attempts: NonZeroU8::new(3).expect("three is not zero"),
                password_prompts: NonZeroU8::new(1).expect("one is not zero"),
                default_identity_files: &self.default_identity_files,
            })
        }
    }

    #[test]
    fn a_legacy_host_plan_is_only_a_password() {
        // `PreferredAuthentications password`, `PubkeyAuthentication no`,
        // `NumberOfPasswordPrompts 1`.
        let mut fixture = Fixture::default();
        fixture.preferred = vec![AuthMethodKind::Password];
        fixture.publickey_allowed = false;
        fixture.agent_available = true;
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_rsa")];
        fixture.identity_files = vec![f("/home/u/.ssh/posidon")];
        let plan = fixture.plan();
        assert_eq!(plan.steps, vec![AuthStep::Password { attempts_left: 1 }]);
        assert_eq!(plan.password_attempts(), 1);
    }

    #[test]
    fn pubkey_no_excludes_the_key_but_not_the_password() {
        let mut fixture = Fixture::default();
        fixture.publickey_allowed = false;
        fixture.agent_available = true;
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        // **No public key** among the methods — the claim of this test. The
        // list of methods is not written out, because the default order also
        // holds the keyboard-interactive method, and a test that enumerated
        // the whole list would fail every time a method is added.
        assert!(
            plan.methods()
                .iter()
                .all(|kind| *kind != AuthMethodKind::PublicKey),
            "a public key must not be offered: {:?}",
            plan.steps
        );
        assert!(
            plan.steps
                .contains(&AuthStep::Password { attempts_left: 1 }),
            "the password must still be offered: {:?}",
            plan.steps
        );
        assert!(!plan
            .steps
            .iter()
            .any(|s| matches!(s, AuthStep::PublicKeyFile(_))));
    }

    #[test]
    fn identities_only_offers_only_the_listed_keys() {
        let mut fixture = Fixture::default();
        fixture.identity_files = vec![f("/home/u/.ssh/posidon")];
        fixture.identities_only = true;
        fixture.agent_available = true;
        fixture.default_identity_files =
            vec![f("/home/u/.ssh/id_ed25519"), f("/home/u/.ssh/id_rsa")];
        let plan = fixture.plan();
        assert!(plan
            .steps
            .contains(&AuthStep::PublicKeyFile(f("/home/u/.ssh/posidon"))));
        assert!(!plan
            .steps
            .iter()
            .any(|s| matches!(s, AuthStep::PublicKeyAgent)));
        for step in &plan.steps {
            if let AuthStep::PublicKeyFile(path) = step {
                assert_eq!(path, &PathBuf::from("/home/u/.ssh/posidon"));
            }
        }
    }

    #[test]
    fn without_identities_only_the_keys_from_the_scan_come_before_the_agent() {
        let mut fixture = Fixture::default();
        fixture.identity_files = vec![f("/home/u/.ssh/posidon")];
        fixture.agent_available = true;
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        let agent_at = plan
            .steps
            .iter()
            .position(|s| *s == AuthStep::PublicKeyAgent)
            .expect("the agent is offered");
        let files: Vec<&PathBuf> = plan
            .steps
            .iter()
            .filter_map(|s| match s {
                AuthStep::PublicKeyFile(p) => Some(p),
                _ => None,
            })
            .collect();
        let last_file_at = plan
            .steps
            .iter()
            .rposition(|s| matches!(s, AuthStep::PublicKeyFile(_)))
            .expect("there are keys from disk");
        assert!(
            last_file_at < agent_at,
            "the keys from disk before the agent"
        );
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn the_agent_is_not_offered_when_there_is_none() {
        let mut fixture = Fixture::default();
        fixture.agent_available = false;
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        assert!(!plan
            .steps
            .iter()
            .any(|s| matches!(s, AuthStep::PublicKeyAgent)));
    }

    #[test]
    fn the_order_follows_the_config() {
        let mut fixture = Fixture::default();
        fixture.preferred = vec![AuthMethodKind::Password, AuthMethodKind::PublicKey];
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        let password_at = plan
            .steps
            .iter()
            .position(|s| matches!(s, AuthStep::Password { .. }))
            .expect("there is a step with a password");
        let key_at = plan
            .steps
            .iter()
            .position(|s| matches!(s, AuthStep::PublicKeyFile(_)))
            .expect("there is a step with a key");
        assert!(
            password_at < key_at,
            "the order from the config is not respected"
        );
    }

    #[test]
    fn the_number_of_attempts_limits_the_plan() {
        let mut fixture = Fixture::default();
        fixture.default_identity_files = vec![
            f("/home/u/.ssh/id_ed25519"),
            f("/home/u/.ssh/id_ecdsa"),
            f("/home/u/.ssh/id_rsa"),
            f("/home/u/.ssh/id_dsa"),
        ];
        let plan = fixture.plan();
        assert_eq!(plan.max_attempts, 3);
        // The **attempts** are the steps that spend the budget. The
        // keyboard-interactive step is not one of them (it is a single
        // request, and the method that answers a two-factor question must
        // not be cut away with the keys), so it is counted apart.
        let attempts = plan
            .steps
            .iter()
            .filter(|step| **step != AuthStep::KeyboardInteractive)
            .count();
        assert!(
            attempts <= 3,
            "the plan is longer than max_auth_tries: {:?}",
            plan.steps
        );
    }

    #[test]
    fn the_keyboard_interactive_step_survives_the_truncation() {
        // A config that offers four keys fills the whole budget of three
        // attempts — and the method that answers the two-factor question is
        // still in the plan.
        let mut fixture = Fixture::default();
        fixture.default_identity_files = vec![
            f("/home/u/.ssh/id_ed25519"),
            f("/home/u/.ssh/id_ecdsa"),
            f("/home/u/.ssh/id_rsa"),
            f("/home/u/.ssh/id_dsa"),
        ];
        let plan = fixture.plan();
        assert!(
            plan.steps.contains(&AuthStep::KeyboardInteractive),
            "the keyboard-interactive method was cut away: {:?}",
            plan.steps
        );
    }

    #[test]
    fn the_keyboard_interactive_step_keeps_its_place_in_the_order() {
        // The order the config gave is not changed by the survival of the
        // step: a config that names the method first keeps it first.
        let mut fixture = Fixture::default();
        fixture.preferred = vec![
            AuthMethodKind::KeyboardInteractive,
            AuthMethodKind::PublicKey,
        ];
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        assert_eq!(plan.steps.first(), Some(&AuthStep::KeyboardInteractive));
    }

    #[test]
    fn an_empty_order_gives_an_empty_plan() {
        let mut fixture = Fixture::default();
        fixture.preferred = Vec::new();
        fixture.default_identity_files = vec![f("/home/u/.ssh/id_ed25519")];
        let plan = fixture.plan();
        assert!(
            plan.is_empty(),
            "the crate does not guess the order: {:?}",
            plan.steps
        );
    }

    #[test]
    fn the_method_names_go_on_the_wire() {
        assert_eq!(AuthMethodKind::PublicKey.wire_name(), "publickey");
        assert_eq!(AuthMethodKind::Password.wire_name(), "password");
        assert_eq!(
            AuthMethodKind::KeyboardInteractive.wire_name(),
            "keyboard-interactive"
        );
    }

    #[test]
    fn the_keyboard_interactive_method_is_one_step() {
        let mut fixture = Fixture::default();
        fixture.preferred = vec![
            AuthMethodKind::KeyboardInteractive,
            AuthMethodKind::KeyboardInteractive,
        ];
        let plan = fixture.plan();
        assert_eq!(plan.steps, vec![AuthStep::KeyboardInteractive]);
        assert!(plan
            .methods()
            .contains(&AuthMethodKind::KeyboardInteractive));
    }
}
