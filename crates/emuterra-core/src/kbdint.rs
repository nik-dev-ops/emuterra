//! The design's keyboard-interactive, in the GUI-free layer.
//!
//! ## Why this is in `emuterra-core` and not in the window
//!
//! Because the flow is **one rule** and the window and the command line have to obey it: the
//! window asks a person through its prompt bridge, the CLI asks on the
//! terminal, and the rule — *"the saved password is offered as a button and
//! never typed in for the person"* — is the same in both. A rule that lived in
//! the window would be a rule the CLI does not have.
//!
//! ## The three facts this module holds
//!
//! | — | What | Where |
//! |---|---|---|
//! | rule 1–3 | the four limits | [`KbdIntLimits::from_settings`] |
//! | rule 4 | the saved password is **offered**, never filled in | [`KbdIntSource::respond`] |
//! | rule 5 | `KbdInteractiveDevices` is ignored | the config's business — see `sshconf` |
//!
//! ## The saved password and the person
//!
//! That is why [`KbdIntAnswer`] carries a `use_saved` flag and not the value: the value is
//! fetched here, from the store, at the moment the person asked for it.

use std::sync::Arc;
use std::time::Duration;

use emuterra_secrets::{Secret, SecretKey, SecretStore};
use emuterra_sshcore::{
    asks_for_reusable_password, BoxFuture, KbdIntLimits, KbdIntRequest, KbdIntResponder,
    KbdIntResponse,
};

use crate::password::SessionCache;

/// One prompt, as the person sees it.
///
/// The same shape as `emuterra_sshcore`'s prompt and with the same two facts:
/// the **text** and whether the answer is **echoed** (`false` means the field
/// is masked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KbdIntPrompt {
    pub prompt: String,
    pub echo: bool,
}

/// The question the design asks.
///
/// Every fact comes from the request, and nothing is recomputed: a panel that
/// worked out the host itself could disagree with the connect about which
/// host it is talking to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KbdIntQuestion {
    /// The host the exchange is for.
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The server's own name for the exchange.
    pub name: String,
    /// The server's instruction, shown above the fields.
    pub instruction: String,
    /// The prompts, in the order the server sent them.
    pub prompts: Vec<KbdIntPrompt>,
    /// Whether the **saved password** may be offered as a button.
    pub saved_password_offered: bool,
    /// Whether **remembering the answer** may be offered at all.
    ///
    /// An answer to `Code:` is a one-time code, and a one-time code kept in a store
    /// is a secret whose value expired the moment it was typed — and possibly a
    /// second factor somebody else is now locked out of.
    pub remember_offered: bool,
    /// Whether the choice starts **on**.
    pub remember_default: bool,
    /// Where a remembered answer would go — the store's own name, **never** a path
    /// to a secret, and the same sentence the password panel prints under its
    /// choice.
    pub stored_where: String,
    /// The design's "the host key was confirmed only just now in that session", and
    /// with it the rule that the answer is **not** written down. the design asks for
    /// a warning in the dialogue, and the warning belongs in the question rather
    /// than in the drawing, so that the two cannot disagree about the rule.
    pub host_key_just_accepted: bool,
}

/// The answer to a keyboard-interactive question.
///
/// `Debug` is written by hand: a derived one would print the answers — a
/// one-time code, a password — into a test failure.
#[derive(Clone, PartialEq, Eq)]
pub enum KbdIntAnswer {
    /// The answers, one per prompt, and whether the person pressed the
    /// "use the saved password" button.
    Given {
        answers: Vec<Secret>,
        use_saved: bool,
        /// Whether the answer to the exchange's **password-shaped** prompt may be
        /// remembered.
        ///
        /// It is read with [`KbdIntQuestion::remember_offered`]: an asker that has
        /// no choice to draw answers `false`, and `false` is also what a policy of
        /// `never` means.
        remember: bool,
    },
    /// Nobody answered: `Esc`, the window closing, or the panel dismissed.
    Cancelled,
}

impl std::fmt::Debug for KbdIntAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KbdIntAnswer::Given {
                answers,
                use_saved,
                remember,
            } => f
                .debug_struct("Given")
                .field("answers", &"«redacted»")
                .field("count", &answers.len())
                .field("use_saved", use_saved)
                .field("remember", remember)
                .finish(),
            KbdIntAnswer::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// Who is asked for the answers, and how the answer comes back.
///
/// A plain `&self` method returning a plain answer, for the same reason
/// [`crate::password::PasswordAsker`] is one: the question is asked **from the
/// connect thread**, and the answer has to arrive before the authentication
/// can finish.
pub trait KbdIntAsker: Send + Sync {
    fn ask(&self, question: &KbdIntQuestion) -> KbdIntAnswer;
}

/// The design's four limits, read out of the settings.
///
/// The numbers live in the schema (`crates/emuterra-session/src/defaults/`)
/// and are read **here**, once: a limit written out in a second place would be
/// right on the day it was written and wrong the day somebody changed the key.
pub fn limits_from_settings(settings: &emuterra_session::Settings) -> KbdIntLimits {
    KbdIntLimits {
        max_exchanges: settings.int_or_default("ssh.kbdint.max_exchanges").max(0) as u32,
        max_prompts: settings.int_or_default("ssh.kbdint.max_prompts").max(0) as u32,
        max_prompt_len: settings.int_or_default("ssh.kbdint.max_prompt_len").max(0) as usize,
        total_timeout: Duration::from_secs(
            settings.int_or_default("ssh.kbdint.total_timeout_s").max(0) as u64,
        ),
    }
}

/// The design's settings, as the caller read them.
///
/// The two facts that are **not** the question: the four limits and the switch
/// that says the saved password may be offered at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KbdIntOptions {
    /// The four limits of the design.
    pub limits: KbdIntLimits,
    /// Whether the saved password may be offered as a button
    /// (`ssh.kbdint.reuse_saved_password`).
    pub reuse_saved_password: bool,
}

impl KbdIntOptions {
    /// The options the **schema** asks for — the defaults, read out of the one
    /// place the numbers live.
    ///
    /// It is what a **test** and the example use, and it is deliberately not a
    /// set of constants written out here: a second copy of the schema's
    /// numbers is the defect `schema_defaults_are_not_copied.rs` exists to
    /// catch.
    pub fn from_defaults() -> Self {
        let settings = emuterra_session::Settings::default();
        Self {
            limits: limits_from_settings(&settings),
            reuse_saved_password: settings.bool_or_default("ssh.kbdint.reuse_saved_password"),
        }
    }
}

/// The design's persistence, handed to the responder.
///
/// So the responder is handed the **same outcome handle** the password path of the
/// same hop writes through, and one park, one commit and one refusal do both
/// methods.
#[derive(Clone)]
pub struct KbdIntPersistence {
    /// The design's policy for this profile and host (`ssh.save_passwords` folded
    /// in).
    pub policy: crate::password::PasswordPolicy,
    /// The outcome of the hop this exchange belongs to.
    ///
    /// `None` is a connect that remembers nothing — a caller with no store behind
    /// it, or a test. It is not a policy of `never`: the panel says nothing about
    /// remembering, and nothing is written.
    pub outcome: Option<crate::password::PasswordOutcome>,
}

/// The responder: the `sshcore` seam over the store, the cache and the person.
///
/// ## What it knows and what it does not
///
/// It knows the **host** (it was built for one connect) and it can therefore
/// say whether a saved password exists. It does **not** hold a password: the
/// value is fetched from the store at the moment the person pressed the
/// button, and it lives in the answer for as long as the answer does.
pub struct KbdIntSource {
    store: Arc<dyn SecretStore>,
    cache: Arc<SessionCache>,
    asker: Arc<dyn KbdIntAsker>,
    limits: KbdIntLimits,
    /// Whether the saved password may be offered at all
    /// (`ssh.kbdint.reuse_saved_password`).
    reuse_saved_password: bool,
    /// The design's policy and the handle that writes the answer down once
    /// the hop connected.
    persistence: KbdIntPersistence,
    host: String,
    port: u16,
    user: String,
    /// The host's name as the person wrote it, when a form can have left a
    /// password for it.
    given_for: Option<String>,
}

impl std::fmt::Debug for KbdIntSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KbdIntSource")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .field("limits", &self.limits)
            .field("reuse_saved_password", &self.reuse_saved_password)
            .field("policy", &self.persistence.policy)
            .finish()
    }
}

impl KbdIntSource {
    /// The responder for one host.
    ///
    /// The two are asked for rather than defaulted because a responder that silently
    /// remembered nothing is exactly the defect this closes: a host that
    /// authenticates by keyboard-interactive was asked for its password on every
    /// single connect, whatever the person ticked.
    #[allow(clippy::too_many_arguments)] // the seam's own five plus this host's identity
    pub fn new(
        store: Arc<dyn SecretStore>,
        cache: Arc<SessionCache>,
        asker: Arc<dyn KbdIntAsker>,
        options: KbdIntOptions,
        persistence: KbdIntPersistence,
        host: &str,
        port: u16,
        user: &str,
    ) -> Self {
        Self {
            store,
            cache,
            asker,
            limits: options.limits,
            reuse_saved_password: options.reuse_saved_password,
            persistence,
            host: host.to_string(),
            port,
            user: user.to_string(),
            given_for: None,
        }
    }

    /// Lets the source answer with a password typed into the New session form
    /// for the host `alias` ([`SessionCache::give`]).
    pub fn with_given_for(mut self, alias: &str) -> Self {
        self.given_for = Some(alias.to_string());
        self
    }

    /// The password from the form, when the server asks for that and nothing
    /// else. A question beside it is the person's to answer.
    fn given_password(&self, prompts: &[emuterra_sshcore::KbdIntPrompt]) -> Option<Secret> {
        let [prompt] = prompts else { return None };
        if prompt.echo || !asks_for_reusable_password(&prompt.prompt) {
            return None;
        }
        let outcome = self.persistence.outcome.as_ref()?;
        outcome.take_given(
            self.given_for.as_deref()?,
            &self.key(),
            self.port,
            &self.user,
        )
    }

    /// The key the saved password of this host is stored under.
    fn key(&self) -> SecretKey {
        SecretKey::ssh(&self.host, self.port, &self.user)
    }

    /// The saved password of this host, if there is one.
    ///
    /// The **session cache** first, and the store after it. A store that
    /// cannot be read is not a reason to fail: the person can still type the
    /// answer.
    fn saved_password(&self) -> Option<Secret> {
        if !self.reuse_saved_password {
            return None;
        }
        let key = self.key();
        if let Some(secret) = self.cache.get(&key) {
            return Some(secret);
        }
        match self.store.get(&key) {
            Ok(Some(secret)) => Some(secret),
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(
                    key = %key.user,
                    error = %error,
                    "the credential store could not be read for a keyboard-interactive answer"
                );
                None
            }
        }
    }

    /// The index of the prompt the saved password answers.
    ///
    /// Only a prompt that asks for a **reusable password** qualifies
    /// (`asks_for_reusable_password`, the same strict test that decides where an
    /// answer may be parked). A one-time-code prompt never receives the saved
    /// password, and when no prompt is a reusable password the saved password
    /// answers nothing at all: there is no fallback to prompt 0.
    fn saved_password_index(prompts: &[emuterra_sshcore::KbdIntPrompt]) -> Option<usize> {
        prompts
            .iter()
            .position(|prompt| asks_for_reusable_password(&prompt.prompt))
    }
}

impl KbdIntResponder for KbdIntSource {
    fn limits(&self) -> KbdIntLimits {
        self.limits
    }

    fn saved_password_available(&self) -> bool {
        self.saved_password().is_some()
    }

    fn respond(&mut self, request: KbdIntRequest<'_>) -> BoxFuture<'_, KbdIntResponse> {
        if let Some(given) = self.given_password(request.prompts) {
            let answer = emuterra_sshcore::Secret::new(given.expose());
            return Box::pin(async move { KbdIntResponse::Answers(vec![answer]) });
        }
        // `looks_like_password` is deliberately generous: rule 4 asks "may this
        // prompt be answered without asking the person", and a prompt that says
        // `Verification code:` must answer *no*. `asks_for_reusable_password` asks the
        // other question — "is this answer the host's password, in a store, under this
        // host's key" — and takes the one-time prompts back out. Both the slot where an
        // answer is parked and `saved_password_index` (the slot a saved password fills)
        // use this strict test: on the generous test alone an OTP-only exchange
        // (`OTP:`, `Code:`, `Verification code:`, Serbian `Kod za verifikaciju:`) parked
        // its expiring code as the host's reusable password, and a `Verification code:`
        // + `Password:` exchange parked **the code**, because the generous test matched
        // the code prompt first.
        let password_index = request
            .prompts
            .iter()
            .position(|prompt| asks_for_reusable_password(&prompt.prompt));
        let host_key_just_accepted = self
            .persistence
            .outcome
            .as_ref()
            .is_some_and(crate::password::PasswordOutcome::host_key_just_accepted);
        let question = KbdIntQuestion {
            host: request.host.to_string(),
            port: request.port,
            user: request.user.to_string(),
            name: request.name.to_string(),
            instruction: request.instruction.to_string(),
            prompts: request
                .prompts
                .iter()
                .map(|prompt| KbdIntPrompt {
                    prompt: prompt.prompt.clone(),
                    echo: prompt.echo,
                })
                .collect(),
            saved_password_offered: request.saved_password_offered,
            remember_offered: self.persistence.policy.offers_remember() && password_index.is_some(),
            remember_default: self.persistence.policy.remembers_by_default(),
            stored_where: self.store.display_name().to_string(),
            host_key_just_accepted,
        };
        let answer = self.asker.ask(&question);
        match answer {
            KbdIntAnswer::Cancelled => Box::pin(async { KbdIntResponse::Cancelled }),
            KbdIntAnswer::Given {
                answers,
                use_saved,
                remember,
            } => {
                let mut answers = answers;
                if use_saved {
                    // The **saved** password answers the reusable-password
                    // prompt, and only because the person pressed the button.
                    if let Some(index) = Self::saved_password_index(request.prompts) {
                        if let Some(saved) = self.saved_password() {
                            if let Some(slot) = answers.get_mut(index) {
                                *slot = saved;
                            }
                        }
                    }
                }
                // Only two things keep an answer out of the slot: it came **out of
                // the store** already (the person pressed the button), and there is
                // no password-shaped prompt to park at.
                if let (Some(outcome), Some(index)) = (&self.persistence.outcome, password_index) {
                    if !use_saved {
                        if let Some(answer) = answers.get(index) {
                            if !answer.expose().is_empty() {
                                outcome.park(&self.key(), answer, remember);
                            }
                        }
                    }
                }
                let sent: Vec<emuterra_sshcore::Secret> = answers
                    .into_iter()
                    .map(|answer| emuterra_sshcore::Secret::new(answer.expose()))
                    .collect();
                Box::pin(async move { KbdIntResponse::Answers(sent) })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::password::PasswordPolicy;

    const SECRET: &str = "MARKER-SECRET-123";

    fn limits() -> KbdIntLimits {
        KbdIntLimits {
            max_exchanges: 10,
            max_prompts: 8,
            max_prompt_len: 1024,
            total_timeout: Duration::from_secs(120),
        }
    }

    struct Fixed {
        answer: KbdIntAnswer,
        asked: std::sync::Mutex<Vec<KbdIntQuestion>>,
    }

    impl KbdIntAsker for Fixed {
        fn ask(&self, question: &KbdIntQuestion) -> KbdIntAnswer {
            self.asked
                .lock()
                .expect("the lock of the questions")
                .push(question.clone());
            self.answer.clone()
        }
    }

    fn source(asker: Arc<dyn KbdIntAsker>, store: Arc<dyn SecretStore>) -> KbdIntSource {
        source_with(asker, store, true)
    }

    /// The same source, with `ssh.kbdint.reuse_saved_password` as it is given.
    ///
    /// [`persisting`] is the other half.
    fn source_with(
        asker: Arc<dyn KbdIntAsker>,
        store: Arc<dyn SecretStore>,
        reuse_saved_password: bool,
    ) -> KbdIntSource {
        KbdIntSource::new(
            store,
            Arc::new(SessionCache::new(Duration::from_secs(900))),
            asker,
            KbdIntOptions {
                limits: limits(),
                reuse_saved_password,
            },
            KbdIntPersistence {
                policy: crate::password::PasswordPolicy::Never,
                outcome: None,
            },
            "192.0.2.82",
            22,
            "root",
        )
    }

    /// A source that **does** carry the design's half: the policy as it is given, and
    /// the outcome handle of a hop whose host key answers `key_just_accepted`.
    ///
    /// The handle comes from [`crate::password::KeyringPasswordSource::new`] — the
    /// one place that builds it — so the test parks and commits through the same
    /// rules the connect does, and the store the responder writes to is the store the
    /// assertion reads.
    #[allow(clippy::type_complexity)] // the seam's source, its handle and its cache
    fn persisting(
        asker: Arc<dyn KbdIntAsker>,
        store: Arc<dyn SecretStore>,
        policy: crate::password::PasswordPolicy,
        key_just_accepted: bool,
    ) -> (
        KbdIntSource,
        crate::password::PasswordOutcome,
        Arc<SessionCache>,
    ) {
        let cache = Arc::new(SessionCache::new(Duration::from_secs(900)));
        let (_, outcome) = crate::password::KeyringPasswordSource::new(
            Arc::clone(&store),
            policy,
            Arc::clone(&cache),
            Arc::new(NeverAsks),
            Arc::new(move || key_just_accepted),
        );
        let source = KbdIntSource::new(
            store,
            Arc::clone(&cache),
            asker,
            KbdIntOptions {
                limits: limits(),
                reuse_saved_password: true,
            },
            KbdIntPersistence {
                policy,
                outcome: Some(outcome.clone()),
            },
            "192.0.2.82",
            22,
            "root",
        );
        (source, outcome, cache)
    }

    /// A password asker that refuses: the password source here exists only to build
    /// the outcome handle, and these tests never ask it for a password.
    struct NeverAsks;

    impl crate::password::PasswordAsker for NeverAsks {
        fn ask(
            &self,
            _question: &crate::password::PasswordQuestion,
        ) -> crate::password::PasswordAnswer {
            crate::password::PasswordAnswer::Cancelled
        }
    }

    /// The exchange the persistence tests use: one password-shaped prompt.
    fn password_prompts() -> Vec<emuterra_sshcore::KbdIntPrompt> {
        vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Password:".to_string(),
            echo: false,
        }]
    }

    /// The one request the tests answer.
    fn request(prompts: &[emuterra_sshcore::KbdIntPrompt]) -> KbdIntRequest<'_> {
        KbdIntRequest {
            host: "192.0.2.82",
            port: 22,
            user: "root",
            name: "",
            instruction: "",
            prompts,
            saved_password_offered: false,
        }
    }

    #[tokio::test]
    async fn the_setting_off_removes_the_offer() {
        // `ssh.kbdint.reuse_saved_password = false` is the person's decision
        // that the saved password must **not** be offered — so the offer is
        // gone even though the store holds one.
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        store
            .set(
                &SecretKey::ssh("192.0.2.82", 22, "root"),
                &Secret::new(SECRET),
            )
            .expect("the password is stored");
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("typed")],
                use_saved: true,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source_with(asker, store, false);
        assert!(
            !source.saved_password_available(),
            "the offer is still there with the setting off"
        );
        let prompts = vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Password:".to_string(),
            echo: false,
        }];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: false,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(answers[0].expose(), "typed");
                assert!(
                    !answers[0].expose().contains(SECRET),
                    "the saved password went into the exchange with the setting off"
                );
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[tokio::test]
    async fn the_answers_are_sent_in_the_order_of_the_prompts() {
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("one"), Secret::new("two")],
                use_saved: false,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(
            asker.clone(),
            Arc::new(emuterra_secrets::MemoryStore::new()),
        );
        let prompts = vec![
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Code:".to_string(),
                echo: false,
            },
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Name:".to_string(),
                echo: true,
            },
        ];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: false,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(answers.len(), 2);
                assert_eq!(answers[0].expose(), "one");
                assert_eq!(answers[1].expose(), "two");
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
        let asked = asker.asked.lock().expect("the lock of the questions");
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].host, "192.0.2.82");
        assert_eq!(asked[0].prompts.len(), 2);
        assert!(!asked[0].prompts[0].echo);
        assert!(asked[0].prompts[1].echo);
    }

    #[tokio::test]
    async fn the_saved_password_answers_the_password_shaped_prompt() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        store
            .set(
                &SecretKey::ssh("192.0.2.82", 22, "root"),
                &Secret::new(SECRET),
            )
            .expect("the password is stored");
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("typed"), Secret::new("123456")],
                use_saved: true,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(asker, store);
        assert!(source.saved_password_available());
        let prompts = vec![
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Password:".to_string(),
                echo: false,
            },
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Verification code:".to_string(),
                echo: false,
            },
        ];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: true,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(answers[0].expose(), SECRET);
                assert_eq!(answers[1].expose(), "123456");
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[tokio::test]
    async fn a_code_first_exchange_uses_the_saved_password_in_the_password_field() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        store
            .set(
                &SecretKey::ssh("192.0.2.82", 22, "root"),
                &Secret::new(SECRET),
            )
            .expect("the password is stored");
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("123456"), Secret::new("")],
                use_saved: true,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(asker, store);
        let prompts = ["Verification code:", "Password:"];
        let prompts: Vec<emuterra_sshcore::KbdIntPrompt> = prompts
            .iter()
            .map(|prompt| emuterra_sshcore::KbdIntPrompt {
                prompt: (*prompt).to_string(),
                echo: false,
            })
            .collect();
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: true,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(
                    answers[0].expose(),
                    "123456",
                    "the code stays in the code field"
                );
                assert_eq!(
                    answers[1].expose(),
                    SECRET,
                    "the password answers `Password:`"
                );
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[tokio::test]
    async fn a_code_only_prompt_is_not_answered_with_the_saved_password() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        store
            .set(
                &SecretKey::ssh("192.0.2.82", 22, "root"),
                &Secret::new(SECRET),
            )
            .expect("the password is stored");
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("654321")],
                use_saved: true,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(asker, store);
        let prompts = vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Verification code:".to_string(),
            echo: false,
        }];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: true,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(answers[0].expose(), "654321");
                assert_ne!(answers[0].expose(), SECRET);
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[tokio::test]
    async fn without_the_button_the_saved_password_is_not_used() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        store
            .set(
                &SecretKey::ssh("192.0.2.82", 22, "root"),
                &Secret::new(SECRET),
            )
            .expect("the password is stored");
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("typed")],
                use_saved: false,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(asker, store);
        let prompts = vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Password:".to_string(),
            echo: false,
        }];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: true,
            })
            .await;
        match response {
            KbdIntResponse::Answers(answers) => {
                assert_eq!(answers[0].expose(), "typed");
                assert!(!answers[0].expose().contains(SECRET));
            }
            KbdIntResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[tokio::test]
    async fn a_cancelled_answer_ends_the_exchange() {
        // A window that closed (or a person who pressed *Cancel*) answers
        // with a cancel, and the cancel has to reach the engine as a
        // **cancel** — a refusal of the exchange, not a refusal of the
        // whole connect with a made-up reason.
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Cancelled,
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let mut source = source(asker, Arc::new(emuterra_secrets::MemoryStore::new()));
        let prompts = vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Verification code:".to_string(),
            echo: false,
        }];
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.82",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &prompts,
                saved_password_offered: false,
            })
            .await;
        assert!(
            matches!(response, KbdIntResponse::Cancelled),
            "the cancel did not reach the engine: {response:?}"
        );
    }

    #[test]
    fn the_answer_never_prints_the_secrets() {
        let answer = KbdIntAnswer::Given {
            answers: vec![Secret::new(SECRET)],
            use_saved: false,
            remember: true,
        };
        let text = format!("{answer:?}");
        assert!(
            !text.contains(SECRET),
            "the answer went through Debug: {text}"
        );
        assert!(text.contains("«redacted»"), "{text}");
    }

    // For a host that authenticates by **keyboard-interactive** that was not an edge
    // case: the responder read the store and **never wrote it**, in the store or in
    // the session cache, whatever the policy or the person said.

    #[tokio::test]
    async fn a_remembered_answer_is_written_only_after_the_hop_connected() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET)],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, _cache) = persisting(
            asker,
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let key = SecretKey::ssh("192.0.2.82", 22, "root");

        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        assert_eq!(
            store.get(&key).expect("the store reads"),
            None,
            "the answer was written before the connect succeeded — it is \
             written **after**, and a wrong answer stored is a wrong answer sent for ever"
        );

        outcome.connected();
        assert_eq!(
            store
                .get(&key)
                .expect("the store reads")
                .expect("the answer is stored")
                .expose(),
            SECRET,
            "the remembered keyboard-interactive answer never reached the store under the \
             resolved host's own key"
        );
    }

    #[tokio::test]
    async fn a_password_from_the_form_answers_the_password_prompt_and_no_other() {
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Cancelled,
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let (source, outcome, cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            true,
        );
        let mut source = source.with_given_for("web-1");
        let outcome = outcome.with_key_confirmed(Arc::new(|| true));
        source.persistence.outcome = Some(outcome.clone());
        cache.give("web-1", 22, "root", Secret::new(SECRET));

        let code = [emuterra_sshcore::KbdIntPrompt {
            prompt: "Verification code:".to_string(),
            echo: false,
        }];
        let answer = source.respond(request(&code)).await;
        assert!(matches!(answer, KbdIntResponse::Cancelled), "{answer:?}");

        let prompts = password_prompts();
        match source.respond(request(&prompts)).await {
            KbdIntResponse::Answers(answers) => assert_eq!(answers[0].expose(), SECRET),
            other => panic!("the form's password was not used: {other:?}"),
        }
        assert_eq!(asker.asked.lock().expect("the lock").len(), 1, "the code");

        outcome.connected();
        let saved = store.get(&SecretKey::ssh("192.0.2.82", 22, "root"));
        assert!(saved.expect("the store reads").is_some());

        // The server asks again: that password was wrong, so the person answers.
        let again = source.respond(request(&prompts)).await;
        assert!(matches!(again, KbdIntResponse::Cancelled), "{again:?}");
    }

    #[tokio::test]
    async fn a_failed_hop_throws_the_answer_away_and_stores_nothing() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET)],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, _cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        outcome.failed();
        assert_eq!(
            store
                .get(&SecretKey::ssh("192.0.2.82", 22, "root"))
                .expect("the store reads"),
            None,
            "a hop that did not connect stored the answer anyway"
        );
    }

    #[tokio::test]
    async fn a_declined_answer_is_kept_for_the_session_and_written_to_nobody() {
        // The session cache is what holds it, and it is what makes the next
        // exchange's panel able to **offer** the saved password as a button.
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET)],
                use_saved: false,
                remember: false,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, _cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        outcome.connected();
        assert_eq!(
            store
                .get(&SecretKey::ssh("192.0.2.82", 22, "root"))
                .expect("the store reads"),
            None,
            "a declined answer was written to the store"
        );
        assert!(
            source.saved_password_available(),
            "and it is not held for the session either, so the next exchange asks it again"
        );
    }

    #[tokio::test]
    async fn the_host_key_just_accepted_rule_refuses_a_keyboard_interactive_answer_too() {
        // The rule is the outcome's, so the exchange that parks through the same
        // handle is refused by the same rule — and the **question** carries the
        // fact, which is what turns a silent refusal into a warning.
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET)],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, _cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            true,
        );
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        {
            let asked = asker.asked.lock().expect("the lock of the questions");
            assert!(
                asked[0].host_key_just_accepted,
                "the question does not say what the outcome is about to refuse: {:?}",
                asked[0]
            );
        }
        outcome.connected();
        assert_eq!(
            store
                .get(&SecretKey::ssh("192.0.2.82", 22, "root"))
                .expect("the store reads"),
            None,
            "a password was stored for a host whose key was confirmed in this session"
        );
    }

    #[tokio::test]
    async fn an_exchange_that_asks_for_no_secret_offers_no_choice_and_parks_nothing() {
        // `Kod:` is the word the engine's own list leaves out **on purpose**
        // (`emuterra-sshcore`'s `PASSWORD_PROMPT_WORDS`.
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new("654321")],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let prompts = vec![emuterra_sshcore::KbdIntPrompt {
            prompt: "Kod:".to_string(),
            echo: false,
        }];
        let (mut source, outcome, _cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        source.respond(request(&prompts)).await;
        let asked = asker.asked.lock().expect("the lock of the questions");
        assert!(
            !asked[0].remember_offered,
            "the panel offers to remember an answer that is not a secret: {:?}",
            asked[0]
        );
        drop(asked);
        outcome.connected();
        assert!(
            store.list().expect("the store reads").is_empty(),
            "the answer to a non-secret prompt was written to the store anyway"
        );
    }

    #[tokio::test]
    async fn a_two_factor_exchange_remembers_the_password_and_never_the_code() {
        // `Password:` then `Verification code:` — the shape a real 2FA host sends.
        // Both prompts are secret-shaped to the engine (rule 4 is generous with
        // codes on purpose), and **one** of them is this host's password: the one the
        // "use the saved password" button would answer. The same index is what is
        // parked, so the code the person typed is not written over the password it
        // belongs to — and the next exchange's button does not send an expired code.
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET), Secret::new("654321")],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let prompts = vec![
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Password:".to_string(),
                echo: false,
            },
            emuterra_sshcore::KbdIntPrompt {
                prompt: "Verification code:".to_string(),
                echo: false,
            },
        ];
        let (mut source, outcome, _cache) = persisting(
            asker,
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        source.respond(request(&prompts)).await;
        outcome.connected();
        let key = SecretKey::ssh("192.0.2.82", 22, "root");
        let stored = store.get(&key).expect("the store reads");
        assert_eq!(
            stored.map(|secret| secret.expose().to_string()),
            Some(SECRET.to_string()),
            "the host's stored secret is not the password the person typed"
        );
    }

    /// The prompts of one exchange, from their text — every prompt of an exchange the
    /// person has to answer is echoed off, which is what `echo: false` means.
    fn prompts_of(texts: &[&str]) -> Vec<emuterra_sshcore::KbdIntPrompt> {
        texts
            .iter()
            .map(|text| emuterra_sshcore::KbdIntPrompt {
                prompt: (*text).to_string(),
                echo: false,
            })
            .collect()
    }

    /// An asker that answers a **different** exchange each time it is asked: the shape
    /// of a host that refuses the first password and asks again.
    struct Retrying {
        answers: std::sync::Mutex<std::collections::VecDeque<KbdIntAnswer>>,
    }

    impl KbdIntAsker for Retrying {
        fn ask(&self, _question: &KbdIntQuestion) -> KbdIntAnswer {
            self.answers
                .lock()
                .expect("the lock of the answers")
                .pop_front()
                .unwrap_or(KbdIntAnswer::Cancelled)
        }
    }

    /// Reading that same generous list as permission to **keep** the answer wrote an
    /// expiring number under `SecretKey::ssh(host, port, user)`, and from then on the
    /// *use the saved password* button offered that number as this host's password and
    /// the next connect filled the code field with it.
    ///
    /// The answer says `remember: true` **even though the panel must not offer the
    /// box**: an asker that is not the window's own panel must not be able to put a
    /// code in a store, so the rule is proved at the seam and not at the drawing.
    #[tokio::test]
    async fn an_otp_only_exchange_is_never_kept_as_the_host_password() {
        for text in [
            "Code:",
            "Verification code:",
            "OTP:",
            "Enter your OTP",
            "Kod:",
            "Kod za verifikaciju:",
            "Jednokratni kod:",
            "Jednokratna lozinka:",
            "Dvofaktorski kod:",
            "Bestätigungscode:",
            "Two-factor code:",
            "Security code:",
        ] {
            let store = Arc::new(emuterra_secrets::MemoryStore::new());
            let asker = Arc::new(Fixed {
                answer: KbdIntAnswer::Given {
                    answers: vec![Secret::new("654321")],
                    use_saved: false,
                    remember: true,
                },
                asked: std::sync::Mutex::new(Vec::new()),
            });
            let (mut source, outcome, cache) = persisting(
                asker.clone(),
                Arc::clone(&store) as Arc<dyn SecretStore>,
                PasswordPolicy::Always,
                false,
            );
            let prompts = prompts_of(&[text]);
            source.respond(request(&prompts)).await;
            assert!(
                !asker.asked.lock().expect("the lock of the questions")[0].remember_offered,
                "{text:?} asks for a code, and the panel is told to offer a box for it"
            );
            outcome.connected();
            let key = SecretKey::ssh("192.0.2.82", 22, "root");
            assert!(
                store.get(&key).expect("the store reads").is_none(),
                "{text:?}: the one-time code was **stored** as this host's password"
            );
            assert!(
                cache.get(&key).is_none(),
                "{text:?}: the one-time code was **cached** as this host's password, so the \
                 next exchange offers it back as a saved password"
            );
            assert!(
                !source.saved_password_available(),
                "{text:?}: the exchange left a reusable secret behind for the button"
            );
        }
    }

    /// `Password:` then `Verification code:` parked the password already (the generous
    /// list matches the first prompt, which happens to be the password). The same
    /// exchange with the code asked **first** parked the **code**, because
    /// `looks_like_password` matched prompt 0. The password the person typed one row
    /// below it never reached the store, so the host kept asking for it.
    #[tokio::test]
    async fn a_code_first_two_factor_exchange_keeps_the_password_and_not_the_code() {
        const CODE: &str = "CODE-654321";
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(CODE), Secret::new(SECRET)],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, cache) = persisting(
            asker,
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let prompts = prompts_of(&["Verification code:", "Password:"]);
        source.respond(request(&prompts)).await;
        outcome.connected();
        let key = SecretKey::ssh("192.0.2.82", 22, "root");
        let stored = store.get(&key).expect("the store reads");
        assert_eq!(
            stored.map(|secret| secret.expose().to_string()),
            Some(SECRET.to_string()),
            "the code was stored where the host's password belongs"
        );
        assert_eq!(
            cache.get(&key).map(|secret| secret.expose().to_string()),
            Some(SECRET.to_string()),
            "the session holds something else than the answer that connected"
        );
        assert!(
            !store
                .list()
                .expect("the store reads")
                .iter()
                .any(|candidate| candidate == &key && {
                    let secret = store.get(candidate).expect("the store reads");
                    secret.is_some_and(|secret| secret.expose() == CODE)
                }),
            "the expired code is in the store under this host's key"
        );
    }

    /// **Retries, and a last attempt that is refused.**
    #[tokio::test]
    async fn a_retry_that_ends_in_a_refusal_keeps_no_answer_at_all() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Retrying {
            answers: std::sync::Mutex::new(std::collections::VecDeque::from([
                KbdIntAnswer::Given {
                    answers: vec![Secret::new("wrong-once")],
                    use_saved: false,
                    remember: true,
                },
                KbdIntAnswer::Given {
                    answers: vec![Secret::new("wrong-twice")],
                    use_saved: false,
                    remember: true,
                },
            ])),
        });
        let (mut source, outcome, cache) = persisting(
            asker,
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let key = SecretKey::ssh("192.0.2.82", 22, "root");
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        outcome.failed();
        source.respond(request(&prompts)).await;
        outcome.failed();
        assert!(
            store.get(&key).expect("the store reads").is_none(),
            "a refused hop wrote the answer to the store"
        );
        assert!(
            cache.get(&key).is_none(),
            "a refused hop left the answer in the session cache"
        );
        assert!(
            !source.saved_password_available(),
            "and the next connect would offer a password that never worked"
        );
    }

    /// **A retry that connects** keeps the answer that opened the session, and not the
    /// one the host refused: the pending slot is **replaced** by the next exchange
    /// because there is exactly one decision per connect.
    #[tokio::test]
    async fn a_retry_that_connects_stores_the_answer_that_connected() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Retrying {
            answers: std::sync::Mutex::new(std::collections::VecDeque::from([
                KbdIntAnswer::Given {
                    answers: vec![Secret::new("wrong-once")],
                    use_saved: false,
                    remember: true,
                },
                KbdIntAnswer::Given {
                    answers: vec![Secret::new(SECRET)],
                    use_saved: false,
                    remember: true,
                },
            ])),
        });
        let (mut source, outcome, cache) = persisting(
            asker,
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Always,
            false,
        );
        let key = SecretKey::ssh("192.0.2.82", 22, "root");
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        outcome.failed();
        source.respond(request(&prompts)).await;
        outcome.connected();
        for (where_the_answer_lives, secret) in [
            ("the store", store.get(&key).expect("the store reads")),
            ("the session cache", cache.get(&key)),
        ] {
            assert_eq!(
                secret.map(|secret| secret.expose().to_string()),
                Some(SECRET.to_string()),
                "{where_the_answer_lives} holds something other than the answer that \
                 connected, and the refused one is the sort that gets sent again"
            );
        }
    }

    /// **`ssh.save_passwords = never`** takes the box away and writes nobody — but it
    /// still keeps the answer for this session, because "never store" is a decision
    /// about the **disk** and not a decision to ask the person again.
    ///
    /// The answer says `remember: true`, which the panel of a `never` policy never
    /// sends: the policy is enforced at the commit and not only in the drawing.
    #[tokio::test]
    async fn a_policy_of_never_keeps_the_answer_for_the_session_and_writes_nobody() {
        let store = Arc::new(emuterra_secrets::MemoryStore::new());
        let asker = Arc::new(Fixed {
            answer: KbdIntAnswer::Given {
                answers: vec![Secret::new(SECRET)],
                use_saved: false,
                remember: true,
            },
            asked: std::sync::Mutex::new(Vec::new()),
        });
        let (mut source, outcome, cache) = persisting(
            asker.clone(),
            Arc::clone(&store) as Arc<dyn SecretStore>,
            PasswordPolicy::Never,
            false,
        );
        let prompts = password_prompts();
        source.respond(request(&prompts)).await;
        assert!(
            !asker.asked.lock().expect("the lock of the questions")[0].remember_offered,
            "a policy of never still offers the box"
        );
        outcome.connected();
        let key = SecretKey::ssh("192.0.2.82", 22, "root");
        assert!(
            store.get(&key).expect("the store reads").is_none(),
            "the store was written under a policy of never"
        );
        assert_eq!(
            cache.get(&key).map(|secret| secret.expose().to_string()),
            Some(SECRET.to_string()),
            "the session forgot an answer it was promised to keep"
        );
    }

    #[tokio::test]
    async fn the_policy_and_the_store_travel_with_the_question() {
        // The panel draws what the rule says, and invents nothing: `ask` starts the
        // choice **off**, `never` takes the box away, and the line under it is the
        // store's own name.
        for (policy, offered, default) in [
            (PasswordPolicy::Always, true, true),
            (PasswordPolicy::Ask, true, false),
            (PasswordPolicy::Never, false, false),
        ] {
            let asker = Arc::new(Fixed {
                answer: KbdIntAnswer::Given {
                    answers: vec![Secret::new(SECRET)],
                    use_saved: false,
                    remember: default,
                },
                asked: std::sync::Mutex::new(Vec::new()),
            });
            let store = Arc::new(emuterra_secrets::MemoryStore::new());
            let (mut source, _outcome, _cache) =
                persisting(asker.clone(), store as Arc<dyn SecretStore>, policy, false);
            let prompts = password_prompts();
            source.respond(request(&prompts)).await;
            let asked = asker.asked.lock().expect("the lock of the questions");
            assert_eq!(
                (asked[0].remember_offered, asked[0].remember_default),
                (offered, default),
                "{policy:?} is not the policy the question says"
            );
            assert!(
                !asked[0].stored_where.is_empty(),
                "the question does not say where the answer would go"
            );
        }
    }

    #[test]
    fn the_limits_come_from_the_settings() {
        let settings = emuterra_session::Settings::default();
        let limits = limits_from_settings(&settings);
        assert_eq!(limits.max_exchanges, 10);
        assert_eq!(limits.max_prompts, 8);
        assert_eq!(limits.max_prompt_len, 1024);
        assert_eq!(limits.total_timeout, Duration::from_secs(120));
    }
}
