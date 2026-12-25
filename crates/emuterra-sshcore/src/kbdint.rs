//! The design's keyboard-interactive: the **five protections**, in one function.
//!
//! ## Why the protections are one function
//!
//! GHSA-g9g7-5cgw-6v28.
//!
//! Four of the five **end the attempt** and each names itself:
//!
//! | protection | refusal |
//! |---|---|
//! | at most 10 exchanges | [`KbdIntRefusal::TooManyExchanges`] |
//! | at most 8 prompts per exchange | [`KbdIntRefusal::TooManyPrompts`] |
//! | a prompt of at most 1024 characters | [`KbdIntRefusal::PromptTooLong`] |
//! | the whole exchange within the wall clock | [`KbdIntRefusal::Timeout`] |
//!
//! The fifth — *"never answer automatically a prompt that looks like a password
//! prompt when a saved password exists"* — is [`KbdIntRefusal::LooksLikePassword`],
//! and it is **not** a bound: it is the refusal of the **automatic** answer. The
//! exchange continues, the person is asked, and the saved password is offered as a
//! **button** — never typed into the field for them.
//!
//! ## The one place that decides
//!
//! [`kbdint_guard`] is called before **every** exchange, and it is the only
//! place that knows the limits. A second implementation of "is this exchange
//! allowed" would be a second answer to the same question, and the two would
//! disagree exactly when a hostile server is talking.

use std::fmt;
use std::time::{Duration, Instant};

/// One prompt of an exchange, as the server sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KbdIntPrompt {
    /// The text of the prompt. It is shown **literally** and its length is
    /// bounded by `max_prompt_len`.
    pub prompt: String,
    /// Whether the server wants the answer echoed.
    ///
    /// `false` means the answer is a secret: the window masks the field, and
    /// the CLI turns the terminal's echo off.
    pub echo: bool,
}

/// One exchange: what the server asked, in one round trip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KbdIntExchange {
    /// The server's name for the exchange (`""` for most servers).
    pub name: String,
    /// The server's instruction, shown above the fields.
    pub instruction: String,
    /// The prompts, in the order the server sent them.
    pub prompts: Vec<KbdIntPrompt>,
}

impl KbdIntExchange {
    /// The first prompt that **looks like a password prompt**, if there is one.
    pub fn password_shaped_prompt(&self) -> Option<&KbdIntPrompt> {
        self.prompts
            .iter()
            .find(|prompt| looks_like_password(&prompt.prompt))
    }
}

/// The four limits of the design, read from the settings by the caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KbdIntLimits {
    /// At most this many exchanges (10 in the schema).
    pub max_exchanges: u32,
    /// At most this many prompts in one exchange (8 in the schema).
    pub max_prompts: u32,
    /// At most this many characters in one prompt (1024 in the schema).
    pub max_prompt_len: usize,
    /// The whole attempt, wall clock (120 s in the schema).
    pub total_timeout: Duration,
}

/// What the guard remembers between the exchanges.
#[derive(Debug)]
pub struct KbdIntState {
    /// How many exchanges have been answered so far.
    exchanges: u32,
    /// When the attempt began — the wall clock is measured from here and not
    /// from the last exchange, because a server that answers quickly and asks
    /// for ever is exactly the case the bound is for.
    started: Instant,
    /// Whether a **saved password** exists for this host.
    ///
    /// The fact comes from the responder — the only thing that knows the store
    /// — and it is asked **once**, before the first exchange.
    saved_password: bool,
}

impl KbdIntState {
    /// The state of one attempt.
    pub fn new(saved_password: bool) -> Self {
        Self {
            exchanges: 0,
            started: Instant::now(),
            saved_password,
        }
    }

    /// How many exchanges have been answered.
    pub fn exchanges(&self) -> u32 {
        self.exchanges
    }

    /// Whether a saved password exists for this host.
    pub fn saved_password(&self) -> bool {
        self.saved_password
    }

    /// How long the attempt has been running.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }
}

/// Why an exchange was refused.
///
/// Every variant **names itself**: the message a person reads says which
/// protection fired and what the number was, because "the connection failed"
/// sends a reader to the wrong place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KbdIntRefusal {
    /// The server asked for more exchanges than `max_exchanges` allows.
    TooManyExchanges { limit: u32 },
    /// One exchange held more prompts than `max_prompts` allows.
    TooManyPrompts { limit: u32, count: u32 },
    /// One prompt was longer than `max_prompt_len` allows.
    PromptTooLong { limit: usize, len: usize },
    /// The exchange holds a password-shaped prompt and a saved password exists.
    ///
    /// **This refusal does not end the attempt**: it refuses the *automatic*
    /// answer. The person is asked, and the saved password is offered as a
    /// button.
    LooksLikePassword { prompt: String },
    /// The whole attempt took longer than `total_timeout` allows.
    Timeout { limit: Duration },
}

impl fmt::Display for KbdIntRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyExchanges { limit } => write!(
                f,
                "the server asked for more than {limit} keyboard-interactive exchanges"
            ),
            Self::TooManyPrompts { limit, count } => write!(
                f,
                "the server asked for {count} prompts in one exchange, and the limit is {limit}"
            ),
            Self::PromptTooLong { limit, len } => write!(
                f,
                "the server sent a prompt of {len} characters, and the limit is {limit}"
            ),
            Self::LooksLikePassword { prompt } => write!(
                f,
                "the prompt \"{prompt}\" asks for a password, and the saved password is not \
                 used without being asked for"
            ),
            Self::Timeout { limit } => write!(
                f,
                "the keyboard-interactive exchange took longer than {} s",
                limit.as_secs()
            ),
        }
    }
}

impl std::error::Error for KbdIntRefusal {}

/// The five protections of the design, in one function.
///
/// The order is the order of the section, and every check is made **before**
/// the exchange is answered:
///
/// 1. the number of exchanges;
/// 2. the number of prompts in this exchange (rule 2);
/// 3. the length of every prompt (rule 3);
/// 4. the wall clock;
/// 5. the password-shaped prompt (rule 4) — the only one that does **not** end
///    the attempt.
///
/// A successful return counts the exchange, so the eleventh exchange of a
/// server that keeps asking is refused by rule 1.
pub fn kbdint_guard(
    exchange: &KbdIntExchange,
    limits: &KbdIntLimits,
    state: &mut KbdIntState,
) -> Result<(), KbdIntRefusal> {
    if state.exchanges >= limits.max_exchanges {
        return Err(KbdIntRefusal::TooManyExchanges {
            limit: limits.max_exchanges,
        });
    }
    let count = u32::try_from(exchange.prompts.len()).unwrap_or(u32::MAX);
    if count > limits.max_prompts {
        return Err(KbdIntRefusal::TooManyPrompts {
            limit: limits.max_prompts,
            count,
        });
    }
    for prompt in &exchange.prompts {
        let len = prompt.prompt.chars().count();
        if len > limits.max_prompt_len {
            return Err(KbdIntRefusal::PromptTooLong {
                limit: limits.max_prompt_len,
                len,
            });
        }
    }
    if state.elapsed() > limits.total_timeout {
        return Err(KbdIntRefusal::Timeout {
            limit: limits.total_timeout,
        });
    }
    if state.saved_password {
        if let Some(prompt) = exchange.password_shaped_prompt() {
            // The refusal of the **automatic** answer: the exchange continues,
            // the person is asked, and the saved password is offered as a
            // button. The prompt's text is **not** a secret — the server sent
            // it — so it is named in the message.
            return Err(KbdIntRefusal::LooksLikePassword {
                prompt: prompt.prompt.clone(),
            });
        }
    }
    state.exchanges += 1;
    Ok(())
}

/// The words that make a prompt a **password prompt**.
///
/// A list and not a regular expression, because a regular expression here
/// would need a regex engine in a crate that has none on purpose, and because
/// the list is **readable**: a person can see what makes a prompt count.
///
/// The words are matched as **whole words**: "spin" is not "pin", and a
/// prompt that says "spinning" is not asking for a PIN.
///
/// ## Why the list speaks more than one language
///
/// Because the prompt comes from the **server**, not from this program's
/// catalogue: a Serbian program's window can be asked for a password in
/// English, in German or in Serbian, and the guard is the thing that decides
/// whether a password may be **recorded**. A list with only English words was a
/// list that let a Serbian or a German password prompt through into a macro
/// file.
///
/// The rule for the list is the rule for the guard: a **false positive** pauses
/// the recording for one row (annoying, safe), a **false negative** writes a
/// password into a file that is read, copied and backed up (harmful). So the
/// list is generous with the words that mean "secret" in the languages a person
/// is likely to meet, and it does not carry the ones that are too ordinary to
/// be evidence — *"kod"* (Serbian for "code") is not in the list, because a
/// prompt that says only *"Kod:"* is asking for a code and not for a secret.
pub const PASSWORD_PROMPT_WORDS: &[&str] = &[
    "password",
    "passphrase",
    "passcode",
    "otp",
    "pin",
    "secret",
    "token",
    // Serbian (the catalogue's language): *lozinka* is the password,
    // *šifra* the passphrase or the code, *jednokratni* the one-time one.
    "lozinka",
    "lozinke",
    "šifra",
    "jednokratni",
    // German: *Passwort*, *Kennwort*, *Einmalcode*.
    "passwort",
    "kennwort",
    "einmalcode",
    // Spanish: *contraseña*.
    "contraseña",
];

/// The phrases that make a prompt a password prompt.
///
////// Two words are needed for these, and a word list cannot say "only in this
/// position" — which is the same reason the syntax presets have a separate
/// matcher for value words.
pub const PASSWORD_PROMPT_PHRASES: &[&str] = &[
    "verification code",
    "security code",
    "one time code",
    "one time password",
    "two factor code",
    // Serbian: *kod za verifikaciju*, *sigurnosni kod*, *jednokratna lozinka*,
    // *jednokratni kod*, *dvofaktorski kod*.
    "kod za verifikaciju",
    "sigurnosni kod",
    "jednokratna lozinka",
    "jednokratni kod",
    "dvofaktorski kod",
    // German: *Bestätigungscode*, *Sicherheitscode*.
    "bestätigungscode",
    "sicherheitscode",
    // French: *mot de passe* is a phrase and not a word, so it belongs here.
    "mot de passe",
];

/// Whether a prompt's text asks for a **secret**.
///
/// The test is: one of [`PASSWORD_PROMPT_WORDS`] as a whole word, or one of
/// [`PASSWORD_PROMPT_PHRASES`] as a phrase. Both are matched after the text
/// is lowercased and every character that is neither a letter nor a digit is
/// turned into a space — so `Verification-Code:` and `verification code` are
/// the same prompt.
pub fn looks_like_password(text: &str) -> bool {
    let lowered = text.to_lowercase();
    let spaced: String = lowered
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<&str> = spaced.split_whitespace().collect();
    if words
        .iter()
        .any(|word| PASSWORD_PROMPT_WORDS.contains(word))
    {
        return true;
    }
    PASSWORD_PROMPT_PHRASES
        .iter()
        .any(|phrase| spaced.contains(phrase))
}

/// The words that say an answer is **good for one attempt only**.
///
/// Matched as **whole words**, for the reason [`PASSWORD_PROMPT_WORDS`] gives:
/// `"spin"` is not `"pin"`, and a prompt about a spinning wheel asks for
/// nothing.
///
/// `otp`, `pin`, `token` and the two factor abbreviations join them because none
/// of those answers is the host's password. The German compounds (`Einmalcode`,
/// `Bestätigungscode`) are whole words of their own and are listed as such.
pub const ONE_TIME_PROMPT_WORDS: &[&str] = &[
    "otp",
    "pin",
    "token",
    "code",
    "codes",
    "kod",
    "passcode",
    "2fa",
    "mfa",
    "einmalcode",
    "bestätigungscode",
    "sicherheitscode",
];

/// The phrases — and the **stems** a compound word leaves — that say the same.
///
/// These are matched as substrings of the normalised text, because a stem is not
/// a word: Serbian declines `jednokratni` / `jednokratna` / `jednokratnog`, and
/// the one-time meaning survives the declension in the stem alone.
pub const ONE_TIME_PROMPT_STEMS: &[&str] = &[
    "one time",
    "onetime",
    "single use",
    "two factor",
    "twofactor",
    "verification",
    "jednokratn",
    "dvofaktorski",
];

/// Whether a prompt asks for the host's **reusable password**.
///
/// ## Why this is not [`looks_like_password`]
///
/// The two questions are different questions, and the cost of getting them wrong
/// points the other way.
///
/// *"The saved password is not used without being asked for"*. There a **false
/// positive** is the safe half — a prompt that is only a code makes the engine
/// refuse an automatic answer and show the button instead — so the list is
/// deliberately generous with words that mean "secret", `otp` and `verification
/// code` included.
///
/// This function decides what a **store** keeps. There the same false positive
/// is the harm: the exchange's `Verification code:` is parked under
/// `SecretKey::ssh(host, port, user)`, and from then on that expiring number is
/// what the *use the saved password* button answers with and what the next
/// connect offers as this host's password. A **false negative** here costs one
/// more typed password; a false positive costs a credential that is not the
/// host's password at all. So this is the generous list **with the one-time
/// markers taken back out**, and the markers veto the whole prompt: a prompt
/// that says `One-time password:` is asking for a code even though the word
/// `password` is in it.
///
/// ## The languages
///
/// The same rule as [`PASSWORD_PROMPT_WORDS`]: the prompt comes from the
/// **server**, so English, Serbian, German, French and Spanish forms of both
/// halves are matched here, and `tests/kbdint.rs`'
/// `an_otp_only_exchange_is_never_kept_as_the_host_password` walks the pairs.
pub fn asks_for_reusable_password(text: &str) -> bool {
    if !looks_like_password(text) {
        return false;
    }
    let lowered = text.to_lowercase();
    let spaced: String = lowered
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    if spaced
        .split_whitespace()
        .any(|word| ONE_TIME_PROMPT_WORDS.contains(&word))
    {
        return false;
    }
    !ONE_TIME_PROMPT_STEMS
        .iter()
        .any(|stem| spaced.contains(stem))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A prompt in **another language** still asks for a secret.
    ///
    /// The prompt comes from the **server**, so the window's language is not the
    /// prompt's language: a Serbian or a German server asks in its own words, and
    /// a guard that only knew English would let that password into a macro file
    /// — a file that is read, copied and backed up.
    #[test]
    fn a_password_prompt_is_recognised_in_the_languages_a_server_asks_in() {
        for prompt in [
            "Password:",
            "Lozinka:",
            "Lozinka za ponovnu upotrebu:",
            "Jednokratni kod:",
            "Passwort:",
            "Kennwort:",
            "Mot de passe:",
            "Contraseña:",
        ] {
            assert!(
                looks_like_password(prompt),
                "{prompt:?} asks for a secret, and the guard has to see it"
            );
        }
        // And a prompt that asks for nothing secret is not one: the Serbian
        // *"Kod:"* (code) is ordinary, and treating it as a secret would pause
        // every recording that meets one.
        for prompt in ["Username:", "User:", "Kod:"] {
            assert!(
                !looks_like_password(prompt),
                "{prompt:?} is not a secret, and the guard must not say it is"
            );
        }
    }

    fn limits() -> KbdIntLimits {
        KbdIntLimits {
            max_exchanges: 10,
            max_prompts: 8,
            max_prompt_len: 1024,
            total_timeout: Duration::from_secs(120),
        }
    }

    fn exchange(prompts: &[(&str, bool)]) -> KbdIntExchange {
        KbdIntExchange {
            name: String::new(),
            instruction: String::new(),
            prompts: prompts
                .iter()
                .map(|(text, echo)| KbdIntPrompt {
                    prompt: (*text).to_string(),
                    echo: *echo,
                })
                .collect(),
        }
    }

    #[test]
    fn a_password_prompt_is_recognised_by_its_word() {
        assert!(looks_like_password("Password:"));
        assert!(looks_like_password("password"));
        assert!(looks_like_password("Your passphrase:"));
        assert!(looks_like_password("One-time password:"));
    }

    #[test]
    fn a_verification_code_is_a_password_prompt() {
        assert!(looks_like_password("Verification code:"));
        assert!(looks_like_password("verification-code"));
        assert!(looks_like_password("Enter your OTP"));
    }

    /// Both halves are asserted over the same prompt pairs, because the pair is
    /// the finding: `looks_like_password` says "do not answer this one
    /// automatically", and this function says "and never keep this answer under
    /// this host's key". The Serbian forms are in the list because the prompt
    /// comes from the server and not from the window's catalogue.
    #[test]
    fn a_one_time_prompt_is_password_shaped_but_not_reusable() {
        for prompt in [
            "Code:",
            "Verification code:",
            "verification-code",
            "Enter your OTP",
            "OTP:",
            "Kod:",
            "Kod za verifikaciju:",
            "Jednokratni kod:",
            "Jednokratna lozinka:",
            "Dvofaktorski kod:",
            "Einmalcode:",
            "Bestätigungscode:",
            "Two-factor code:",
            "Security code:",
            "Token:",
            "Enter your PIN:",
            "Passcode:",
            "One-time password:",
        ] {
            assert!(
                !asks_for_reusable_password(prompt),
                "{prompt:?} asks for an answer that expires, and it must not be \
                 kept as this host's password"
            );
        }
    }

    /// The other half of the same pair: the host's **password** prompt is still
    /// recognised in every language a server asks in, so a keyboard-interactive
    /// host stops asking again on every connect.
    #[test]
    fn a_password_prompt_is_reusable_in_the_languages_a_server_asks_in() {
        for prompt in [
            "Password:",
            "password",
            "Your passphrase:",
            "root@192.0.2.10's password:",
            "Lozinka:",
            "Lozinka za ponovnu upotrebu:",
            "Šifra:",
            "Passwort:",
            "Kennwort:",
            "Mot de passe:",
            "Contraseña:",
        ] {
            assert!(
                asks_for_reusable_password(prompt),
                "{prompt:?} asks for the host's password, which may be kept"
            );
        }
    }

    /// An answer that is not a secret at all is not reusable either — the lists
    /// agree, and the box is not drawn for a username.
    #[test]
    fn an_ordinary_prompt_is_neither_password_shaped_nor_reusable() {
        for prompt in [
            "Username:",
            "User:",
            "Which host do you want?",
            "The wheel is spinning",
            "",
        ] {
            assert!(!looks_like_password(prompt), "{prompt:?}");
            assert!(!asks_for_reusable_password(prompt), "{prompt:?}");
        }
    }

    #[test]
    fn an_ordinary_prompt_is_not_a_password_prompt() {
        assert!(!looks_like_password("Username:"));
        assert!(!looks_like_password("Which host do you want?"));
        // "spin" is not "pin": the words are matched whole.
        assert!(!looks_like_password("The wheel is spinning"));
        assert!(!looks_like_password(""));
    }

    #[test]
    fn the_eleventh_exchange_is_refused() {
        let mut state = KbdIntState::new(false);
        for _ in 0..10 {
            assert!(kbdint_guard(&exchange(&[("code:", false)]), &limits(), &mut state).is_ok());
        }
        let refusal = kbdint_guard(&exchange(&[("code:", false)]), &limits(), &mut state)
            .expect_err("the eleventh exchange is refused");
        assert_eq!(refusal, KbdIntRefusal::TooManyExchanges { limit: 10 });
        assert!(refusal.to_string().contains("10"), "{refusal}");
    }

    #[test]
    fn nine_prompts_are_refused() {
        let mut state = KbdIntState::new(false);
        let prompts: Vec<(&str, bool)> = (0..9).map(|_| ("code:", false)).collect();
        let refusal = kbdint_guard(&exchange(&prompts), &limits(), &mut state)
            .expect_err("nine prompts are refused");
        assert_eq!(
            refusal,
            KbdIntRefusal::TooManyPrompts { limit: 8, count: 9 }
        );
        assert!(refusal.to_string().contains('9'), "{refusal}");
    }

    #[test]
    fn a_prompt_of_two_thousand_characters_is_refused() {
        let mut state = KbdIntState::new(false);
        let long = "x".repeat(2000);
        let refusal = kbdint_guard(&exchange(&[(long.as_str(), false)]), &limits(), &mut state)
            .expect_err("a long prompt is refused");
        assert_eq!(
            refusal,
            KbdIntRefusal::PromptTooLong {
                limit: 1024,
                len: 2000
            }
        );
        assert!(refusal.to_string().contains("2000"), "{refusal}");
    }

    #[test]
    fn a_password_shaped_prompt_with_a_saved_password_is_refused() {
        let mut state = KbdIntState::new(true);
        let refusal = kbdint_guard(&exchange(&[("Password:", false)]), &limits(), &mut state)
            .expect_err("the automatic answer is refused");
        assert_eq!(
            refusal,
            KbdIntRefusal::LooksLikePassword {
                prompt: "Password:".to_string()
            }
        );
        // **The exchange is not counted**: the refusal is of the automatic
        // answer, and the attempt continues.
        assert_eq!(state.exchanges(), 0);
    }

    #[test]
    fn a_password_shaped_prompt_without_a_saved_password_is_ordinary() {
        let mut state = KbdIntState::new(false);
        assert!(kbdint_guard(&exchange(&[("Password:", false)]), &limits(), &mut state).is_ok());
        assert_eq!(state.exchanges(), 1);
    }

    #[test]
    fn the_wall_clock_is_bounded() {
        let mut state = KbdIntState::new(false);
        let mut limits = limits();
        limits.total_timeout = Duration::ZERO;
        // The state was created before the limit was shortened, so the elapsed
        // time is already over it.
        std::thread::sleep(Duration::from_millis(2));
        let refusal = kbdint_guard(&exchange(&[("code:", false)]), &limits, &mut state)
            .expect_err("the exchange is too slow");
        assert!(
            matches!(refusal, KbdIntRefusal::Timeout { .. }),
            "{refusal}"
        );
    }

    #[test]
    fn the_refusals_all_name_themselves() {
        let refusals = [
            KbdIntRefusal::TooManyExchanges { limit: 10 },
            KbdIntRefusal::TooManyPrompts { limit: 8, count: 9 },
            KbdIntRefusal::PromptTooLong {
                limit: 1024,
                len: 2000,
            },
            KbdIntRefusal::LooksLikePassword {
                prompt: "Password:".to_string(),
            },
            KbdIntRefusal::Timeout {
                limit: Duration::from_secs(120),
            },
        ];
        for refusal in refusals {
            let text = refusal.to_string();
            assert!(!text.is_empty());
            assert!(text.contains(' '), "{text}");
        }
    }
}
