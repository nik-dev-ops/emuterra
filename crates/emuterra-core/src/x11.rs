//! `ssh.x11_forwarding` — what the program does with the X11 display.
//!
//! ## Why this module exists
//!
//! Because the setting was a **promise without a reader**: the schema named
//! it, the Settings page showed it, the generated reference described it —
//! "Whether the X11 display is forwarded to the remote host" — and nothing in
//! the program read it. A person who turned it on got a session with no X11
//! and nothing that said so.
//!
//! ## The rule this module follows
//!
//! **A setting that cannot be honoured is said, not silent.** So the answer
//! this module gives is one of three:
//!
//! * **not asked** — the setting is off; nothing is said and nothing is done;
//! * **forwarded** — an X server is configured and the display is carried to
//!   the remote host;
//! * **not forwarded, and here is why** — the sentence the program shows.
//!
//! The third is the one that matters: the setting is read, the situation is
//! examined, and the person is told what the program did or did not do. A
//! silent no is the defect this module exists to end.

use emuterra_session::Settings;

/// What the program does with the X11 display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum X11Forwarding {
    /// The setting is **off**. Nothing is said and nothing is done.
    NotAsked,
    /// The setting is **on** and the display is carried to the remote host.
    Forwarded,
    /// The setting is **on** and the display is **not** carried — and this is
    /// the sentence that says why.
    ///
    /// The sentence is a fact about **this** machine and **this** build, and
    /// it names the reason: "no X server is configured" and "this build does
    /// not carry the X11 channel" are two different facts, and a person who
    /// reads one of them knows what to do next.
    NotForwarded(String),
}

/// The X11 display this machine has, if it has one.
///
/// ## Why it is the **environment** and not the settings
///
/// Because the X server is a fact about the machine, not a preference: the
/// `DISPLAY` variable is what the X client libraries read, and a program that
/// asked the settings where the display is would be asking the wrong file.
///
/// On **Windows** there is no X server in the program: the platform has no
/// `DISPLAY`, no X11 socket and no X client library, so the answer is `None`
/// — and the sentence that follows says exactly that.
pub fn x11_display() -> Option<String> {
    #[cfg(windows)]
    {
        // Windows has no X11 client: the display is not configured, and the
        // sentence that follows names the platform rather than a variable
        // that does not exist there.
        None
    }
    #[cfg(not(windows))]
    {
        std::env::var("DISPLAY")
            .ok()
            .filter(|value| !value.trim().is_empty())
    }
}

/// What the settings ask for, and what the program does about it.
///
/// The setting is `ssh.x11_forwarding`; the sentence is the program's own and
/// it is **not** translated here — the front end that shows it puts it in its
/// own catalogue.
pub fn x11_forwarding(settings: &Settings) -> X11Forwarding {
    if !settings.bool_or_default("ssh.x11_forwarding") {
        return X11Forwarding::NotAsked;
    }
    match x11_display() {
        Some(display) => X11Forwarding::NotForwarded(format!(
            "X11 forwarding was asked for and the display `{display}` is configured, but this \
             build does not carry the X11 channel to the remote host; the session continues \
             without it"
        )),
        None => X11Forwarding::NotForwarded(
            "X11 forwarding was asked for, but no X server is configured on this machine \
             (DISPLAY is not set); the session continues without it"
                .to_string(),
        ),
    }
}

/// The sentence the program shows, if it has one.
///
/// `None` when the setting is off — nothing is said about a thing nobody
/// asked for.
pub fn x11_note(settings: &Settings) -> Option<String> {
    match x11_forwarding(settings) {
        X11Forwarding::NotAsked => None,
        X11Forwarding::Forwarded => None,
        X11Forwarding::NotForwarded(reason) => Some(reason),
    }
}
