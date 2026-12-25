//! The **decision** — what the program does with a manifest it has read.
//!
//! The decision is a **pure function** of three facts: the version that is
//! running, the manifest, and the channel the program is on. It reads no
//! clock, opens no file and asks nobody, so the same three facts always give
//! the same answer.
//!
//! The order of the four rules is the rule, and it is not the order they are
//! written in here:
//!
//! 1. a manifest of **another channel** is ignored — a `beta` manifest on a
//!    `stable` program is not an offer, it is somebody else's business;
//! 2. a manifest of the **same version** is up to date;
//! 3. a manifest of an **older version** is a downgrade and is refused. The
//!    **rollback** — which installs an older version on purpose — is a later
//!    task's business, and it comes through the **named** seam
//!    ([`decide_rollback`]), not around this function;
//! 4. a manifest whose **minimum version** is newer than the program running
//!    is refused, because the new build would not start on this one. A
//!    manifest that carries **no** minimum version carries no constraint, so
//!    the running program may take it.
//! 5. a manifest that carries **no artefact** for the target the program
//!    asked for is refused: an offer with nothing behind it is not an
//!    offer.
//!
//! ## The channel rule runs **one way**
//!
//! **A stable program never takes a beta build; a beta program always takes
//! a stable one.** The rule is not symmetric, and the asymmetry is the
//! product's: a person who opts into the beta channel is asking for the
//! **newer** builds, and a stable release is always an option for them —
//! while a stable program that took a beta build would be running software
//! the person did not ask for.
//!
//! So the check is *"the manifest is a beta one and the program is not"*,
//! and the refusal names **both** channels. And the offer itself says which
//! channel the **program** is on and which the **manifest** is
//! ([`Decision::Update`]), so a front end never has to guess which of the
//! two it is looking at.

use crate::manifest::{Channel, Manifest, Version};
use std::fmt;

/// What the program does with a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The manifest offers a newer build of this program: install it.
    Update {
        /// The version on offer.
        version: Version,
        /// The channel the **program** is on.
        running: Channel,
        /// The channel the **manifest** belongs to.
        ///
        /// The two are not always the same: a program on the beta channel
        /// takes a stable manifest, and a front end has to be able to say
        /// so.
        offered: Channel,
    },
    /// The manifest offers the version that is running: there is nothing to do.
    UpToDate,
    /// The manifest offers an **older** build: refused.
    Downgrade {
        /// The version that is running.
        current: Version,
        /// The version on offer.
        offered: Version,
    },
    /// The manifest belongs to **another channel**: ignored.
    OtherChannel {
        /// The channel the program is on.
        running: Channel,
        /// The channel the manifest belongs to.
        offered: Channel,
    },
    /// The manifest's build needs a **newer program** than the one running:
    /// refused, because the build would not start.
    NeedsNewerProgram {
        /// The version that is running.
        current: Version,
        /// The oldest program the offered build starts on.
        required: Version,
    },
    /// The manifest offers a build, but **nothing to install**: it carries no
    /// artefact for this target.
    ///
    /// An offer with nothing behind it is not an offer — the window would
    /// say "version 1.3.0 is available" and then have nothing to fetch.
    NoArtefact {
        /// The version on offer.
        version: Version,
        /// The target the program asked for.
        target: String,
    },
    /// The manifest offers an **older** build and the rollback is allowed.
    ///
    /// This is the **seam** the rollback comes through: a
    /// rollback installs an older version **on purpose**, and the rule that
    /// keeps a person from being downgraded has to have a named way round
    /// it — a caller that reaches around [`decide`] to install an older
    /// build is a caller that has gone past the one rule that is there.
    Rollback {
        /// The version that is running.
        current: Version,
        /// The version on offer — the previous one.
        offered: Version,
        /// The channel the manifest belongs to.
        channel: Channel,
    },
}

impl Decision {
    /// Whether the decision is a refusal.
    ///
    /// The three refusals are the three facts a person has to be told about,
    /// and a front end that asks "is this a refusal?" must not have to know
    /// which ones there are.
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Decision::Downgrade { .. }
                | Decision::OtherChannel { .. }
                | Decision::NeedsNewerProgram { .. }
                | Decision::NoArtefact { .. }
        )
    }

    /// The sentence the status strip shows.
    pub fn reason(&self) -> String {
        match self {
            Decision::Update {
                version,
                running,
                offered,
            } => {
                if running == offered {
                    format!("version {version} is available")
                } else {
                    format!("version {version} is available on the {offered} channel")
                }
            }
            Decision::UpToDate => "this is the newest version".to_string(),
            Decision::Downgrade { current, offered } => {
                format!("version {offered} is older than the running {current}")
            }
            Decision::OtherChannel { running, offered } => {
                format!("the manifest belongs to the {offered} channel, not to {running}")
            }
            Decision::NeedsNewerProgram { current, required } => {
                format!("the offered build needs emt {required} and this is {current}")
            }
            Decision::NoArtefact { version, target } => {
                format!("the manifest offers version {version} but no {target} build to install")
            }
            Decision::Rollback {
                current,
                offered,
                channel,
            } => {
                format!(
                    "version {offered} is the previous version — a rollback from {current} \
                     is allowed on the {channel} channel"
                )
            }
        }
    }
}

impl fmt::Display for Decision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason())
    }
}

/// What the program does with a manifest it has read.
///
/// The **target** is the name of the artefact the program needs — the
/// target triple, in the manifest's own vocabulary. It is an argument and
/// not a lookup inside the function, so that "there is an update" and
/// "there is something to install" are **one answer**: a manifest that
/// carries no artefact for this target is refused, and not offered.
pub fn decide(current: &Version, manifest: &Manifest, channel: Channel, target: &str) -> Decision {
    // A **beta** manifest is ignored on a program that is not on the beta
    // channel. A **stable** manifest is taken by both — the rule runs one
    // way, and the header says why.
    if manifest.channel == Channel::Beta && channel != Channel::Beta {
        return Decision::OtherChannel {
            running: channel,
            offered: manifest.channel,
        };
    }
    if manifest.version == *current {
        return Decision::UpToDate;
    }
    if manifest.version < *current {
        return Decision::Downgrade {
            current: current.clone(),
            offered: manifest.version.clone(),
        };
    }
    if let Some(required) = &manifest.minimum_version {
        if required > current {
            return Decision::NeedsNewerProgram {
                current: current.clone(),
                required: required.clone(),
            };
        }
    }
    if manifest.artefact(target).is_none() {
        return Decision::NoArtefact {
            version: manifest.version.clone(),
            target: target.to_string(),
        };
    }
    Decision::Update {
        version: manifest.version.clone(),
        running: channel,
        offered: manifest.channel,
    }
}

/// What the program does with a manifest it has read, when the program is
/// **rolling back** on purpose.
///
/// The rollback installs an **older** version, which the ordinary
/// [`decide`] refuses as a downgrade. The exception is a **named** one:
/// this function is the only way to ask for it, so the rule that keeps a
/// person from being downgraded cannot be walked past by a caller that
/// "knows better" — it has to come here, where the answer is named
/// ([`Decision::Rollback`]).
///
/// This is the **seam** a rollback comes through, so that it does not
/// have to change the shape of [`decide`].
///
/// Everything else is the ordinary rule: a manifest of another channel is
/// still another channel, and a manifest that offers the **same** version is
/// still up to date.
pub fn decide_rollback(
    current: &Version,
    manifest: &Manifest,
    channel: Channel,
    target: &str,
) -> Decision {
    let same_channel = manifest.channel == Channel::Stable || channel == Channel::Beta;
    if same_channel && manifest.version < *current && manifest.artefact(target).is_some() {
        return Decision::Rollback {
            current: current.clone(),
            offered: manifest.version.clone(),
            channel: manifest.channel,
        };
    }
    decide(current, manifest, channel, target)
}
