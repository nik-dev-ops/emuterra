//! A password that is never displayed, and the seam for secrets.
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use zeroize::{Zeroize, Zeroizing};

/// The future returned from the seam towards the secret store. An own alias
/// instead of an `async_trait` dependency: the crate has no given dev dependency
/// besides `russh` and `tokio`, and a trait has to be *object safe* so that the
/// core (which knows `emuterra-secrets`) can hold it as a `dyn PasswordSource`.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A password that is never printed.
///
/// It deliberately does not implement `Deref<Target = str>`: `Deref` would make
/// `format!("{pw}")` compile, and that is exactly the mistake we want to be
/// impossible. The only exit is an explicit `expose()`.
#[derive(Clone, PartialEq, Eq)]
pub struct Password<'a> {
    value: &'a str,
}

impl<'a> Password<'a> {
    pub fn new(value: &'a str) -> Self {
        Self { value }
    }

    /// The only way in which the value leaves this type.
    pub fn expose(&self) -> &'a str {
        self.value
    }

    /// A copy that zeroizes when it is dropped, for a call that needs an own
    /// `String` across an `await`.
    pub fn zeroizing(&self) -> Zeroizing<String> {
        Zeroizing::new(self.value.to_string())
    }

    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }
}

impl fmt::Debug for Password<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

impl fmt::Display for Password<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

/// An **owned** secret.
///
/// [`Password`] borrows, because a password is read out of the source and
/// lives there. A keyboard-interactive answer is **made** by the responder and
/// has to be owned: the exchange carries one answer per prompt, and the answers
/// are handed to the server as `String`s.
///
/// `Debug` and `Display` are `«redacted»`, for the same reason [`Password`]'s
/// are: a derived one would print a one-time code into a test failure. The
/// owned string is zeroized when the secret is dropped or cleared.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (self.expose().as_bytes(), other.expose().as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut diff = 0u8;
        for (x, y) in a.iter().zip(b) {
            diff |= x ^ y;
        }
        std::hint::black_box(diff) == 0
    }
}

impl Eq for Secret {}

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// The only way in which the value leaves this type.
    pub fn expose(&self) -> &str {
        self.0.as_str()
    }

    /// A copy that zeroizes when it is dropped, for a call that needs an own
    /// `String` across an `await`.
    pub fn zeroizing(&self) -> Zeroizing<String> {
        Zeroizing::new(self.expose().to_string())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Erases the bytes from memory immediately.
    pub fn zeroize_now(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("«redacted»")
    }
}

/// Who requests the password and under which conditions.
#[derive(Clone, Copy, Debug)]
pub struct PasswordRequest<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    /// How many attempts are left.
    pub attempts_left: u8,
    /// The text the server sent as the prompt. This is **not** a password: the
    /// server sends it before authentication and we only show it to the user
    /// literally.
    pub prompt: &'a str,
}

/// The reply of the seam: a password or a cancellation.
#[derive(Debug)]
pub enum PasswordResponse<'a> {
    Provided(Password<'a>),
    Cancelled,
}

/// The seam towards `emuterra-secrets`.
///
/// `sshcore` **does not know** the secret store: the implementation is given by
/// the core (`emuterra-core` / GUI), which also knows `secrets::get`.
pub trait PasswordSource: Send {
    fn request(&mut self, request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>>;
}

/// A seam that always refuses — for profiles without a password and for tests
/// that do not want to touch the store.
pub struct NoPassword;

impl PasswordSource for NoPassword {
    fn request(&mut self, _request: PasswordRequest<'_>) -> BoxFuture<'_, PasswordResponse<'_>> {
        Box::pin(async { PasswordResponse::Cancelled })
    }
}

// ---------------------------------------------------------------------------
// Passphrases
// ---------------------------------------------------------------------------

/// The question about the passphrase of an encrypted key.
///
/// Every fact comes from the **request**: which file, which key (its
/// fingerprint), and how many attempts are left. Nothing is recomputed here,
/// so a panel cannot disagree with the engine about which key it is opening.
#[derive(Clone, Copy, Debug)]
pub struct PassphraseRequest<'a> {
    /// The key file, as the person should see it.
    pub path: &'a str,
    /// The key's `SHA256:` fingerprint — **not** its path.
    ///
    /// The fingerprint and not the path, because a key that is **moved** is the
    /// same key: a passphrase stored under the path would be lost by a `mv`,
    /// and one stored under the fingerprint follows the key.
    pub fingerprint: &'a str,
    /// How many attempts are left.
    pub attempts_left: u8,
}

/// The answer to a [`PassphraseRequest`].
pub enum PassphraseResponse {
    /// The person typed a passphrase.
    Provided(Secret),
    /// Nobody answered.
    Cancelled,
}

impl fmt::Debug for PassphraseResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // **`«redacted»` and not the secret**, for the same reason
            // `KbdIntResponse` writes its own: a derived one would print a
            // passphrase into a test failure or a `tracing` record.
            PassphraseResponse::Provided(_) => f
                .debug_struct("Provided")
                .field("passphrase", &"«redacted»")
                .finish(),
            PassphraseResponse::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// The seam towards whoever knows the passphrase of an encrypted key.
///
/// It sits **beside** [`PasswordSource`] and not inside it: the two ask
/// different questions, and a passphrase is not a password — it opens a
/// **file**, and the file is named in the request.
pub trait PassphraseSource: Send {
    fn request(&mut self, request: PassphraseRequest<'_>) -> BoxFuture<'_, PassphraseResponse>;

    /// Told that the key was **opened** — that the passphrase was right.
    ///
    /// ## Why it is here and not inside `request`
    ///
    /// Because a passphrase is only worth remembering **after** it worked, and
    /// the engine is the only thing that knows that: it is the one that
    /// decrypted the key. A source that stored the passphrase as soon as it
    /// was typed would keep a wrong passphrase under the fingerprint of a key
    /// it does not open — and the next attempt would use it and fail.
    ///
    /// The default is **nothing**: a source that does not remember anything
    /// (a test, the CLI without a store) has nothing to say.
    fn accepted(&mut self, _fingerprint: &str) {}
}

/// A seam that always refuses — for a profile without encrypted keys and for
/// tests that do not want to touch the store.
pub struct NoPassphrase;

impl PassphraseSource for NoPassphrase {
    fn request(&mut self, _request: PassphraseRequest<'_>) -> BoxFuture<'_, PassphraseResponse> {
        Box::pin(async { PassphraseResponse::Cancelled })
    }
}

// ---------------------------------------------------------------------------
// Keyboard-interactive
// ---------------------------------------------------------------------------

/// The exchange the server sent, as the responder sees it.
///
/// Every fact comes from the **request**: the host, the port, the user, the
/// server's own name and instruction and the prompts. Nothing is recomputed
/// here, so a panel cannot disagree with the protocol about what it was asked.
#[derive(Clone, Copy, Debug)]
pub struct KbdIntRequest<'a> {
    pub host: &'a str,
    pub port: u16,
    pub user: &'a str,
    /// The server's name for the exchange.
    pub name: &'a str,
    /// The server's instruction, shown above the fields.
    pub instruction: &'a str,
    /// The prompts, in the order the server sent them.
    pub prompts: &'a [crate::kbdint::KbdIntPrompt],
    /// Whether a **saved password** may be offered as a button.
    ///
    /// It is offered, and the person presses the button. This flag says the
    /// offer is allowed at all — `ssh.kbdint.reuse_saved_password = false`
    /// takes it away.
    pub saved_password_offered: bool,
}

/// The answers to one exchange.
///
/// `Debug` is written by hand: a derived one would print the answers — a
/// one-time code, a password — into a test failure or a `tracing` record.
pub enum KbdIntResponse {
    /// One answer per prompt, in the order of the prompts.
    Answers(Vec<Secret>),
    /// Nobody answered: the panel was dismissed, the window closed, or the
    /// person pressed `Esc`.
    Cancelled,
}

impl fmt::Debug for KbdIntResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // **`«redacted»` and not the secrets**, so the word appears whatever
            // a later change does to `Secret`'s own `Debug`.
            KbdIntResponse::Answers(answers) => f
                .debug_struct("Answers")
                .field("count", &answers.len())
                .field("values", &"«redacted»")
                .finish(),
            KbdIntResponse::Cancelled => f.write_str("Cancelled"),
        }
    }
}

/// The seam towards whoever answers a keyboard-interactive exchange.
///
/// It sits **beside** [`PasswordSource`] and not inside it: the two ask
/// different questions, and the answer to a keyboard-interactive exchange is
/// a **list** of answers, not one password.
///
/// ## Why the limits are asked of the responder
///
/// A second path to the limits would be a second answer to "how many
/// exchanges may this attempt have", and the two would disagree exactly when
/// a hostile server is talking.
pub trait KbdIntResponder: Send {
    /// The design's four limits, read from the settings.
    fn limits(&self) -> crate::kbdint::KbdIntLimits;

    /// Whether a **saved password** exists for this host.
    fn saved_password_available(&self) -> bool;

    /// The answers to `request`.
    fn respond(&mut self, request: KbdIntRequest<'_>) -> BoxFuture<'_, KbdIntResponse>;
}

/// A seam that always refuses — for a host that has no keyboard-interactive
/// method and for tests that do not want to touch the store.
///
/// The limits are **an argument** and not the schema's values: this crate must
/// not depend on `emuterra-session`, and a number written out here would be a
/// second source of the same default.
pub struct NoKbdInt {
    limits: crate::kbdint::KbdIntLimits,
}

impl NoKbdInt {
    pub fn new(limits: crate::kbdint::KbdIntLimits) -> Self {
        Self { limits }
    }
}

impl KbdIntResponder for NoKbdInt {
    fn limits(&self) -> crate::kbdint::KbdIntLimits {
        self.limits
    }

    fn saved_password_available(&self) -> bool {
        false
    }

    fn respond(&mut self, _request: KbdIntRequest<'_>) -> BoxFuture<'_, KbdIntResponse> {
        Box::pin(async { KbdIntResponse::Cancelled })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "MARKER-SECRET-123";

    #[tokio::test]
    async fn the_passphrase_seam_refuses_when_there_is_nobody() {
        let mut source = NoPassphrase;
        let response = source
            .request(PassphraseRequest {
                path: "/home/user/.ssh/id_ed25519",
                fingerprint: "SHA256:abc",
                attempts_left: 1,
            })
            .await;
        assert!(matches!(response, PassphraseResponse::Cancelled));
    }

    #[test]
    fn a_passphrase_is_never_printed() {
        let response = PassphraseResponse::Provided(Secret::new(SECRET));
        let text = format!("{response:?}");
        assert!(
            !text.contains(SECRET),
            "the passphrase went through Debug: {text}"
        );
        assert!(text.contains("«redacted»"), "{text}");
    }

    #[test]
    fn debug_and_display_are_always_redacted() {
        let pw = Password::new(SECRET);
        assert_eq!(format!("{pw:?}"), "«redacted»");
        assert_eq!(format!("{pw}"), "«redacted»");
        assert_eq!(
            format!("{pw:?} {pw} {pw:?}"),
            "«redacted» «redacted» «redacted»"
        );
    }

    #[test]
    fn expose_is_the_only_exit() {
        let pw = Password::new(SECRET);
        assert_eq!(pw.expose(), SECRET);
        assert!(!pw.is_empty());
        assert!(Password::new("").is_empty());
    }

    #[test]
    fn a_password_does_not_leak_through_other_forms() {
        // #[derive(Debug)] on a struct that holds a Password has to print
        // «redacted», not the value.
        #[derive(Debug)]
        #[allow(
            dead_code,
            reason = "the fields exist to be printed by Debug, never read by hand"
        )]
        struct Wrapper<'a> {
            label: &'static str,
            password: Password<'a>,
        }
        let wrapped = Wrapper {
            label: "root@host",
            password: Password::new(SECRET),
        };
        let text = format!("{wrapped:?}");
        assert!(
            !text.contains(SECRET),
            "the secret went through Debug: {text}"
        );
        assert!(text.contains("«redacted»"));
    }

    #[test]
    fn a_response_with_a_password_does_not_leak_it_either() {
        let pw = Password::new(SECRET);
        let response = PasswordResponse::Provided(pw);
        assert!(!format!("{response:?}").contains(SECRET));
    }

    #[tokio::test]
    async fn the_seam_refuses_when_there_is_no_password() {
        let mut source = NoPassword;
        let response = source
            .request(PasswordRequest {
                host: "192.0.2.1",
                port: 22,
                user: "root",
                attempts_left: 1,
                prompt: "Password:",
            })
            .await;
        assert!(matches!(response, PasswordResponse::Cancelled));
    }

    #[tokio::test]
    async fn the_seam_returns_what_it_is_given() {
        struct Fixed;
        impl PasswordSource for Fixed {
            fn request(
                &mut self,
                _request: PasswordRequest<'_>,
            ) -> BoxFuture<'_, PasswordResponse<'_>> {
                Box::pin(async { PasswordResponse::Provided(Password::new("correct-password")) })
            }
        }
        let mut source = Fixed;
        let response = source
            .request(PasswordRequest {
                host: "192.0.2.1",
                port: 22,
                user: "root",
                attempts_left: 1,
                prompt: "Password:",
            })
            .await;
        match response {
            PasswordResponse::Provided(pw) => assert_eq!(pw.expose(), "correct-password"),
            PasswordResponse::Cancelled => panic!("the seam refused"),
        }
    }

    #[test]
    fn an_owned_secret_is_never_printed() {
        let secret = Secret::new(SECRET);
        assert_eq!(format!("{secret:?}"), "«redacted»");
        assert_eq!(format!("{secret}"), "«redacted»");
        assert_eq!(secret.expose(), SECRET);
        assert!(!secret.is_empty());
        assert!(Secret::new("").is_empty());
    }

    #[test]
    fn secret_zeroize_now_clears_its_bytes() {
        let mut secret = Secret::new(SECRET);
        assert_eq!(secret.expose(), SECRET);
        secret.zeroize_now();
        assert!(secret.is_empty(), "zeroize_now leaves no bytes");
        assert_eq!(secret.expose(), "");
        assert_eq!(format!("{secret:?}"), "«redacted»");
    }

    #[test]
    fn the_auth_copies_are_zeroizing() {
        let source = include_str!("engine.rs");
        assert!(
            !source.contains("expose().to_string()"),
            "an authentication copy must go through zeroizing(), not a plain String"
        );
        assert!(
            source.contains("zeroizing()"),
            "the authentication copies are held in Zeroizing strings"
        );
    }

    #[test]
    fn the_answers_are_never_printed() {
        let response = KbdIntResponse::Answers(vec![Secret::new(SECRET)]);
        let text = format!("{response:?}");
        assert!(
            !text.contains(SECRET),
            "the answer went through Debug: {text}"
        );
        assert!(text.contains("«redacted»"), "{text}");
    }

    #[tokio::test]
    async fn the_keyboard_interactive_seam_refuses_when_there_is_nobody() {
        let mut source = NoKbdInt::new(crate::kbdint::KbdIntLimits {
            max_exchanges: 10,
            max_prompts: 8,
            max_prompt_len: 1024,
            total_timeout: std::time::Duration::from_secs(120),
        });
        assert!(!source.saved_password_available());
        let response = source
            .respond(KbdIntRequest {
                host: "192.0.2.1",
                port: 22,
                user: "root",
                name: "",
                instruction: "",
                prompts: &[],
                saved_password_offered: false,
            })
            .await;
        assert!(matches!(response, KbdIntResponse::Cancelled));
    }
}
