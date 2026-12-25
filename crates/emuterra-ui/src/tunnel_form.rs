//! The **tunnels' form** and the **questions** the panel asks.
//!
//! ## What this file is
//!
//! *Add a tunnel…* is the window's half of the tunnels: a form that names a
//! tunnel — its kind, its name, the host it rides, the address it binds, its
//! ports and whether it starts with the session — and the two questions the
//! panel asks before a tunnel goes on the network:
//!
//! * the **expose confirmation** — a bind outside the loopback is a service on
//!   the network, and the person has to say so;
//! * the **port conflict** — a port that is taken is a question with three
//!   answers (change the port, pick a free one, refuse).
//!
//! The **model** of the panel is [`crate::tunnel_panel`] — the rows, the
//! duplicate, the reorder and the two questions — and this file is the
//! **wiring** around it: the form's own values, the panel the window draws and
//! the answers the window acts on.
//!
//! ## The three rules this file keeps
//!
//! 1. **The warning is not the confirmation**. Turning
//!    `tunnels.expose_bind_warning` off removes the **sentence**; the
//!    **question** stays. A setting nobody meant to touch must not expose a
//!    tunnel to the network.
//! 2. **The port conflict is asked before the tunnel is written.** A tunnel
//!    whose port is taken is a tunnel that cannot be started, and a person who
//!    is asked *after* the file was written has to undo the writing by hand.
//! 3. **The form writes through the store**, and never through a file of its
//!    own: the window and `emt tunnel add` write the **same** file, in the
//!    same shape.
//!
//! ## No number is written here
//!
//! Every count and every address comes from `settings.toml` through the schema:
//! the form's default bind (`tunnels.default_bind`) and whether the exposure is
//! warned about (`tunnels.expose_bind_warning`) are read by the **caller** and
//! handed over — the window owns no settings of its own.

use std::net::TcpListener;

use emuterra_session::bookmarks::TunnelSpec as StoredTunnel;
use emuterra_session::tr;
use emuterra_tunnels::{TunnelId, TunnelKind, TunnelSpec};

use crate::field::Field;
use crate::modal::{Modal, ModalButton, ModalPurpose, ModalRow, SelectOption};
use crate::tunnel_panel::{expose_question, PortConflict, Question};

/// Why the tunnel form was refused.
///
/// Each variant is **one** rule of the form, and `Display` prints the form's
/// own sentence, from the same i18n key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelFormError {
    /// The tunnel has no name.
    NoName,
    /// The tunnel has no host.
    NoSession,
    /// The tunnel has no port.
    NoPort,
    /// The port is not a number.
    BadPort {
        /// What the field said.
        port: String,
    },
    /// The port is 0.
    ZeroPort,
    /// The tunnel has no target host.
    NoTarget,
    /// The tunnel has no target port.
    NoTargetPort,
}

impl std::fmt::Display for TunnelFormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoName => f.write_str(&tr!("tunnel-form.no-name")),
            Self::NoSession => f.write_str(&tr!("tunnel-form.no-session")),
            Self::NoPort => f.write_str(&tr!("tunnel-form.no-port")),
            Self::BadPort { port } => {
                f.write_str(&tr!("tunnel-form.bad-port", "port" => port.as_str()))
            }
            Self::ZeroPort => f.write_str(&tr!("tunnel-form.zero-port")),
            Self::NoTarget => f.write_str(&tr!("tunnel-form.no-target")),
            Self::NoTargetPort => f.write_str(&tr!("tunnel-form.no-target-port")),
        }
    }
}

impl std::error::Error for TunnelFormError {}

impl From<TunnelFormError> for String {
    fn from(error: TunnelFormError) -> String {
        error.to_string()
    }
}

/// The panel's title.
pub const TITLE: &str = "tunnel-form.title";

/// The **loopback address** the form binds a local tunnel to.
///
/// A name and not a sentence: the address is the same in every language, and
/// the form never says it in a sentence.
const LOCAL_ADDRESS: &str = "127.0.0.1";
/// The label of the row that names the kind.
pub const KIND_LABEL: &str = "tunnel-form.kind";
/// The label of the row that carries the name.
pub const NAME_LABEL: &str = "tunnel-form.name";
/// The label of the row that carries the host the tunnel rides.
pub const SESSION_LABEL: &str = "tunnel-form.session";
/// The label of the row that carries the bind.
pub const BIND_LABEL: &str = "tunnel-form.bind";
/// The label of the row that carries the local port.
pub const PORT_LABEL: &str = "tunnel-form.port";
/// The label of the row that carries the target's host.
pub const TARGET_HOST_LABEL: &str = "tunnel-form.target-host";
/// The label of the row that carries the target's port.
pub const TARGET_PORT_LABEL: &str = "tunnel-form.target-port";
/// The label of the row that carries the autostart switch.
pub const AUTOSTART_LABEL: &str = "tunnel-form.autostart";

/// The label of the **local** kind (`-L`).
pub const KIND_LOCAL: &str = "tunnel-form.kind-local";
/// The label of the **remote** kind (`-R`).
pub const KIND_REMOTE: &str = "tunnel-form.kind-remote";
/// The label of the **SOCKS5** kind (`-D`).
pub const KIND_DYNAMIC: &str = "tunnel-form.kind-dynamic";

/// The title of the **expose confirmation**.
pub const EXPOSE_TITLE: &str = "tunnel-form.expose-title";
/// The title of the **port conflict**.
pub const CONFLICT_TITLE: &str = "tunnel-form.conflict-title";
/// The sentence of the **port conflict**.
pub const CONFLICT: &str = "tunnel-form.conflict";
/// The button that says *Expose it*.
pub const EXPOSE_CONFIRM: &str = "tunnel-form.expose-confirm";
/// The button that says *Use this port*.
pub const CHANGE_PORT: &str = "tunnel-form.change-port";
/// The button that says *Pick a free port*.
pub const PICK_FREE: &str = "tunnel-form.pick-free";
/// The button that says *Cancel*.
pub const CANCEL_LABEL: &str = "tunnel-form.cancel";
/// The button that says *Add*.
pub const ADD_LABEL: &str = "tunnel-form.add";
/// The button that says *Save* (the form of an **edit**).
pub const SAVE_LABEL: &str = "tunnel-form.save";
/// The title of the form of an **edit**.
pub const EDIT_TITLE: &str = "tunnel-form.edit-title";
/// The title of the **delete** question.
pub const DELETE_TITLE: &str = "tunnel-form.delete-title";
/// The button that says *Delete*.
pub const DELETE_LABEL: &str = "tunnel-form.delete";
/// The title of the **restart** question.
pub const RESTART_TITLE: &str = "tunnel-form.restart-title";
/// The button that says *Restart it*.
pub const RESTART_LABEL: &str = "tunnel-form.restart";

/// The *Add* button's key.
pub const ADD: &str = "add";
/// The *Cancel* button's key.
pub const CANCEL: &str = "cancel";
/// The *Expose it* button's key.
pub const CONFIRM: &str = "confirm";
/// The *Delete* button's key.
pub const DELETE_CONFIRM_KEY: &str = "delete-confirm";
/// The *Restart it* button's key.
pub const RESTART_CONFIRM_KEY: &str = "restart-confirm";
/// The *Use this port* button's key.
pub const CHANGE_PORT_KEY: &str = "change-port";
/// The *Pick a free port* button's key.
pub const PICK_FREE_KEY: &str = "pick-free";

/// The key of the row that names the kind.
pub const KIND_FIELD: &str = "tunnel-kind";
/// The key of the row that carries the name.
pub const NAME_FIELD: &str = "tunnel-name";
/// The key of the row that carries the host the tunnel rides.
pub const SESSION_FIELD: &str = "tunnel-session";
/// The key of the row that carries the bind.
pub const BIND_FIELD: &str = "tunnel-bind";
/// The key of the row that carries the local port.
pub const PORT_FIELD: &str = "tunnel-port";
/// The key of the row that carries the target's host.
pub const TARGET_HOST_FIELD: &str = "tunnel-target-host";
/// The key of the row that carries the target's port.
pub const TARGET_PORT_FIELD: &str = "tunnel-target-port";
/// The key of the row that carries the autostart switch.
pub const AUTOSTART_FIELD: &str = "tunnel-autostart";

/// The key of the **host** in an ad-hoc tunnel's entry.
///
/// The stored tunnel (`bookmarks::TunnelSpec`) is the shape a **bookmark**
/// uses, and a bookmark's host is the bookmark itself — so the host of a
/// tunnel that stands on its own has to be written down. The same key the
/// command line writes (`emt tunnel add`), so the two write the same
/// file.
pub const HOST_KEY: &str = "host";

/// The form the window fills in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TunnelForm {
    /// Which kind of tunnel this is.
    kind: TunnelKind,
    /// The name the person gave it.
    name: String,
    /// The host it rides — the alias of the session.
    session: String,
    /// The address it binds.
    bind: String,
    /// The local port, as the person typed it.
    port: String,
    /// The host on the far side, as the person typed it.
    target_host: String,
    /// The port on the far side, as the person typed it.
    target_port: String,
    /// Whether it is raised when the session opens.
    autostart: bool,
    /// Whether the form **edits** a tunnel that is already stored (its button
    /// says *Save* and its title says so).
    editing: bool,
}

impl TunnelForm {
    /// A form over a default bind.
    ///
    /// The bind is the schema's own (`tunnels.default_bind`) — read by the
    /// caller and handed over, because the window owns no settings.
    pub fn new(default_bind: &str) -> Self {
        Self {
            kind: TunnelKind::Local,
            name: String::new(),
            session: String::new(),
            bind: default_bind.to_string(),
            port: String::new(),
            target_host: String::new(),
            target_port: String::new(),
            autostart: false,
            editing: false,
        }
    }

    /// A form **prefilled** with a stored tunnel, for *Edit…* (the stored shape
    /// is the one `emt tunnel add` writes, so the form shows what the file
    /// holds). Saving it replaces the entry.
    pub fn editing(stored: &StoredTunnel, default_bind: &str) -> Self {
        let kind = kind_of(&stored.kind).unwrap_or(TunnelKind::Local);
        let session = stored
            .passthrough
            .get(HOST_KEY)
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let dynamic = kind == TunnelKind::Dynamic;
        Self {
            kind,
            name: stored.name.clone(),
            session,
            bind: if stored.bind.is_empty() {
                default_bind.to_string()
            } else {
                stored.bind.clone()
            },
            port: stored.local_port.to_string(),
            target_host: if dynamic {
                String::new()
            } else {
                stored.remote_host.clone()
            },
            target_port: if dynamic {
                String::new()
            } else {
                stored.remote_port.to_string()
            },
            autostart: stored.autostart,
            editing: true,
        }
    }

    /// Whether the form edits a stored tunnel.
    pub fn is_editing(&self) -> bool {
        self.editing
    }

    /// The kind the form names.
    pub fn kind(&self) -> TunnelKind {
        self.kind
    }

    /// The name the form carries.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The host the form carries.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// The bind the form carries.
    pub fn bind(&self) -> &str {
        &self.bind
    }

    /// The local port the form carries, when it is a number.
    pub fn port(&self) -> Option<u16> {
        self.port.trim().parse::<u16>().ok()
    }

    /// The local port the form carries — and the refusal when it is not one.
    fn the_port(&self) -> Result<u16, TunnelFormError> {
        let text = self.port.trim();
        if text.is_empty() {
            return Err(TunnelFormError::NoPort);
        }
        let port: u16 = text.parse().map_err(|_| TunnelFormError::BadPort {
            port: text.to_string(),
        })?;
        if port == 0 {
            return Err(TunnelFormError::ZeroPort);
        }
        Ok(port)
    }

    /// Puts a port into the form.
    ///
    /// The port is **the form's own** and not a local of the caller: the
    /// conflict question changes it and the form is what is written.
    pub fn set_port(&mut self, port: u16) {
        self.port = port.to_string();
    }

    /// Takes the panel's values and applies them.
    ///
    /// The values are the panel's own ([`Modal::submit`]), so the window does
    /// not have to know which row holds what.
    pub fn apply(&mut self, values: &[(String, String)]) {
        for (key, value) in values {
            match key.as_str() {
                KIND_FIELD => {
                    if let Some(kind) = kind_of(value) {
                        self.kind = kind;
                    }
                }
                NAME_FIELD => self.name = value.clone(),
                SESSION_FIELD => self.session = value.clone(),
                BIND_FIELD => self.bind = value.clone(),
                PORT_FIELD => self.port = value.clone(),
                TARGET_HOST_FIELD => self.target_host = value.clone(),
                TARGET_PORT_FIELD => self.target_port = value.clone(),
                AUTOSTART_FIELD => self.autostart = value == "true",
                _ => {}
            }
        }
    }

    /// Whether the form describes a tunnel the program can run.
    ///
    /// The **same** test as [`TunnelForm::spec`] — and not a second one: a
    /// button that is enabled exactly when the form is complete, and a
    /// complete test that is not the one the form uses, is a button that
    /// lights up and then refuses.
    ///
    /// It is what makes the form's **Add** button disabled while the form is
    /// empty: the disabled look is the theme's own — the `disabled_fill`
    /// surface, a **one** pixel `divider` rim and the `disabled_text` colour
    ///.
    pub fn is_complete(&self) -> bool {
        self.spec().is_ok()
    }

    /// The tunnel the form describes — the **model's** own spec.
    ///
    /// The refusals are the model's: an empty name, an empty host, a port that
    /// is not a number and a `-L` or a `-R` without a target are all things
    /// the program cannot run.
    pub fn spec(&self) -> Result<TunnelSpec, TunnelFormError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(TunnelFormError::NoName);
        }
        let session = self.session.trim();
        if session.is_empty() {
            return Err(TunnelFormError::NoSession);
        }
        let port = self.the_port()?;
        let mut spec = TunnelSpec::new(name, self.kind, session)
            .with_bind(self.bind.trim())
            .with_port(port)
            .with_autostart(self.autostart);
        if self.kind != TunnelKind::Dynamic {
            let target_host = self.target_host.trim();
            if target_host.is_empty() {
                return Err(TunnelFormError::NoTarget);
            }
            let target_port = self.target_port()?;
            spec = spec.with_target(target_host, target_port);
        }
        Ok(spec)
    }

    /// The tunnel the form describes — the **stored** shape.
    ///
    /// The same tunnel in the shape the file holds: the kind's own word, the
    /// port the listener uses and the host the traffic goes to.
    pub fn stored(&self) -> Result<StoredTunnel, TunnelFormError> {
        let spec = self.spec()?;
        let mut passthrough = std::collections::BTreeMap::new();
        passthrough.insert(
            HOST_KEY.to_string(),
            toml::Value::String(spec.session.clone()),
        );
        Ok(StoredTunnel {
            name: spec.name.clone(),
            kind: spec.kind.as_str().to_string(),
            bind: spec.bind.clone(),
            local_port: spec.port,
            remote_host: spec.target_host.clone().unwrap_or_default(),
            remote_port: spec.target_port.unwrap_or_default(),
            autostart: spec.autostart,
            label: String::new(),
            exit_on_failure: false,
            gateway_ports: false,
            socks_user: String::new(),
            passthrough,
        })
    }

    /// The far side's port — and the refusal when it is not one.
    fn target_port(&self) -> Result<u16, TunnelFormError> {
        let text = self.target_port.trim();
        if text.is_empty() {
            return Err(TunnelFormError::NoTargetPort);
        }
        let port: u16 = text.parse().map_err(|_| TunnelFormError::BadPort {
            port: text.to_string(),
        })?;
        if port == 0 {
            return Err(TunnelFormError::ZeroPort);
        }
        Ok(port)
    }

    /// The panel the window draws.
    pub fn modal(&self) -> Modal {
        let kind_row = ModalRow::select(
            KIND_FIELD,
            &tr!(KIND_LABEL),
            vec![
                SelectOption::new("local", tr!(KIND_LOCAL)),
                SelectOption::new("remote", tr!(KIND_REMOTE)),
                SelectOption::new("dynamic", tr!(KIND_DYNAMIC)),
            ],
            self.kind.as_str(),
        )
        .unwrap_or_else(|_| ModalRow::Text(tr!(KIND_LABEL)));
        let mut rows = vec![
            ModalRow::Heading(tr!("tunnel-form.section-tunnel")),
            kind_row,
            ModalRow::Input {
                key: NAME_FIELD.to_string(),
                label: tr!(NAME_LABEL),
                field: Field::with_text(&self.name),
            },
            ModalRow::Input {
                key: SESSION_FIELD.to_string(),
                label: tr!(SESSION_LABEL),
                field: Field::with_text(&self.session),
            },
            ModalRow::Heading(tr!("tunnel-form.section-local")),
            ModalRow::Input {
                key: BIND_FIELD.to_string(),
                label: tr!(BIND_LABEL),
                field: Field::with_text(&self.bind),
            },
            ModalRow::Input {
                key: PORT_FIELD.to_string(),
                label: tr!(PORT_LABEL),
                field: Field::with_text(&self.port),
            },
        ];
        // The **target** rows are the `-L` and the `-R` tunnel's own: a SOCKS5
        // proxy names its own target, so a row for it would be a field that
        // does nothing.
        if self.kind != TunnelKind::Dynamic {
            rows.push(ModalRow::Heading(tr!("tunnel-form.section-target")));
            rows.push(ModalRow::Input {
                key: TARGET_HOST_FIELD.to_string(),
                label: tr!(TARGET_HOST_LABEL),
                field: Field::with_text(&self.target_host),
            });
            rows.push(ModalRow::Input {
                key: TARGET_PORT_FIELD.to_string(),
                label: tr!(TARGET_PORT_LABEL),
                field: Field::with_text(&self.target_port),
            });
        }
        rows.push(ModalRow::Choice {
            key: AUTOSTART_FIELD.to_string(),
            label: tr!(AUTOSTART_LABEL),
            selected: self.autostart,
        });
        // The button's label is an `if` of two literal `tr!` calls: the parity
        // test reads the buttons the window draws from the constructor's text.
        let title = if self.editing {
            tr!(EDIT_TITLE)
        } else {
            tr!(TITLE)
        };
        rows.push(ModalRow::Buttons {
            buttons: vec![
                // The foot's **order** is the window's one rule: the **primary** first,
                // then the secondary actions, right-aligned — `button_paint_order`, the
                // Windows order.
                ModalButton::new(CANCEL, tr!(CANCEL_LABEL)),
                // **Add** and **Save** are the same button with two words, and
                // both are the form's primary action.
                //
                // It is **disabled** while the form does not describe a tunnel
                // the program can run: a button that lights up and then
                // refuses is the defect the disabled look removes.
                {
                    let add = ModalButton::new(
                        ADD,
                        if self.editing {
                            tr!(SAVE_LABEL)
                        } else {
                            tr!(ADD_LABEL)
                        },
                    )
                    .primary();
                    if self.is_complete() {
                        add
                    } else {
                        add.disabled()
                    }
                },
            ],
            selected: 1,
        });
        let mut modal = Modal::new(title, rows).with_purpose(ModalPurpose::Tunnels);
        self.apply_status(&mut modal);
        modal
    }

    /// Keeps the foot and the primary button in step with the form: a form
    /// that does not describe a tunnel yet disables Add/Save and says which
    /// field is missing in the foot's status.
    pub fn apply_status(&self, modal: &mut Modal) {
        let refusal = self.spec().err();
        let complete = refusal.is_none();
        modal.footer_status = refusal.map(|why| why.to_string());
        for row in &mut modal.rows {
            if let ModalRow::Buttons { buttons, .. } = row {
                for button in buttons.iter_mut() {
                    if button.key == ADD {
                        button.enabled = complete;
                    }
                }
            }
        }
    }
}

/// Where the window writes the tunnels it makes.
///
/// The window owns **no** file: the paths are the **caller's** — the binary,
/// which knows where the person's configuration lives — and the window writes
/// where it is told.
#[derive(Debug, Clone)]
pub struct TunnelStorePaths {
    /// The tunnels file — `tunnels.toml`, beside the bookmarks.
    pub tunnels_file: std::path::PathBuf,
    /// The settings file, whose lock policy the store reads.
    pub settings_file: std::path::PathBuf,
}

impl TunnelStorePaths {
    /// The store over those two paths.
    pub fn store(&self) -> emuterra_session::tunnels_file::TunnelStore {
        emuterra_session::tunnels_file::TunnelStore::with_settings(
            self.tunnels_file.clone(),
            self.settings_file.clone(),
        )
    }
}

/// The kind a value names.
fn kind_of(value: &str) -> Option<TunnelKind> {
    match value {
        "local" => Some(TunnelKind::Local),
        "remote" => Some(TunnelKind::Remote),
        "dynamic" => Some(TunnelKind::Dynamic),
        _ => None,
    }
}

/// What the panel is asking the person.
///
/// The two questions are **different questions**: one is about the address the
/// tunnel would listen on and the other about the port it would use — and the
/// answers are different too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelQuestion {
    /// A bind outside the loopback.
    Expose {
        /// The tunnel that would be started.
        id: TunnelId,
        /// The address that would be exposed.
        bind: String,
        /// The **sentence** that says what the exposure means.
        ///
        /// It is the tunnels crate's own (`exposure_warning`), so the panel
        /// and the refusal in `bind_ok` cannot say two different things about
        /// one bind — and it is **empty** when `tunnels.expose_bind_warning`
        /// is off. The **question** is asked either way: the warning is a
        /// sentence and the confirmation is an answer.
        sentence: String,
    },
    /// A port that is taken.
    PortTaken {
        /// The conflict — the port, the address and the free port the program
        /// found.
        conflict: PortConflict,
    },
    /// *Delete…* on a tunnel row: the entry leaves `tunnels.toml` (the same
    /// store function `emt tunnel rm` calls), and a running tunnel is
    /// stopped first.
    Delete {
        /// The tunnel's id in the running manager.
        id: TunnelId,
        /// Its name — the key of the stored entry.
        name: String,
        /// Whether it is up now.
        running: bool,
    },
    /// *Save* on the edit of a **running** tunnel: the new spec replaces the old
    /// one and the tunnel is restarted with it — after this confirmation.
    Restart {
        /// The name of the tunnel being edited.
        name: String,
    },
}

impl TunnelQuestion {
    /// The panel the window draws for this question.
    pub fn modal(&self) -> Modal {
        match self {
            TunnelQuestion::Delete { name, running, .. } => Modal::new_with_first_row(
                tr!(DELETE_TITLE, "name" => name),
                vec![
                    ModalRow::Text(if *running {
                        tr!("tunnel-form.delete-running")
                    } else {
                        tr!("tunnel-form.delete-text")
                    }),
                    ModalRow::Buttons {
                        buttons: vec![
                            ModalButton::new(CANCEL, tr!(CANCEL_LABEL)),
                            // **Delete** throws the tunnel away, so it wears
                            // the danger fill — and it is **not** the
                            // default.
                            ModalButton::new(DELETE_CONFIRM_KEY, tr!(DELETE_LABEL))
                                .destructive_primary(),
                        ],
                        // **Cancel is the default**: a stray `Enter` must not
                        // delete anything.
                        selected: 0,
                    },
                ],
                crate::modal::FirstRowKind::Question,
            )
            .with_purpose(ModalPurpose::Tunnels)
            .with_help_kind("tunnel-question-modal"),
            TunnelQuestion::Restart { name } => Modal::new(
                tr!(RESTART_TITLE),
                vec![
                    ModalRow::Text(tr!("tunnel-form.restart-text", "name" => name)),
                    ModalRow::Buttons {
                        buttons: vec![
                            ModalButton::new(CANCEL, tr!(CANCEL_LABEL)),
                            // **Restart** is the action the panel exists
                            // for.
                            ModalButton::new(RESTART_CONFIRM_KEY, tr!(RESTART_LABEL)).primary(),
                        ],
                        selected: 1,
                    },
                ],
            )
            .with_purpose(ModalPurpose::Tunnels)
            .with_help_kind("tunnel-question-modal"),
            TunnelQuestion::Expose { sentence, .. } => {
                Modal::new(
                    tr!(EXPOSE_TITLE),
                    vec![
                        ModalRow::Text(sentence.clone()),
                        ModalRow::Buttons {
                            buttons: vec![
                                ModalButton::new(CANCEL, tr!(CANCEL_LABEL)),
                                // **Expose it** is the action the panel exists
                                // for.
                                ModalButton::new(CONFIRM, tr!(EXPOSE_CONFIRM)).primary(),
                            ],
                            // **Cancel is the default**, and it is the
                            // **first** button of the foot — the index is
                            // **0**: the answer that keeps the tunnel on this
                            // machine is the one a stray `Enter` must not
                            // give.
                            selected: 0,
                        },
                    ],
                )
                .with_purpose(ModalPurpose::Tunnels)
                .with_help_kind("tunnel-question-modal")
            }
            TunnelQuestion::PortTaken { conflict } => {
                Modal::new(
                    tr!(CONFLICT_TITLE),
                    vec![
                        ModalRow::Text(tr!(
                            CONFLICT,
                            "port" => &conflict.port.to_string(),
                            "bind" => &conflict.bind.clone(),
                        )),
                        ModalRow::Buttons {
                            buttons: vec![
                                ModalButton::new(CANCEL, tr!(CANCEL_LABEL)),
                                ModalButton::new(PICK_FREE_KEY, tr!(PICK_FREE)),
                                // **Use this port** is the action the panel
                                // exists for — it changes the port and
                                // starts over.
                                ModalButton::new(
                                    CHANGE_PORT_KEY,
                                    tr!(CHANGE_PORT, "port" => &conflict.free_port.to_string()),
                                )
                                .primary(),
                            ],
                            // **Cancel is the default**, and it is the
                            // **first** button of the foot — the index is
                            // **0**: *Use this port* and *Pick a free port*
                            // both go on with the tunnel, and a stray
                            // `Enter` must not start one of them.
                            selected: 0,
                        },
                    ],
                )
                .with_purpose(ModalPurpose::Tunnels)
                .with_help_kind("tunnel-question-modal")
            }
        }
    }
}

/// Whether the port is free **now**.
///
/// The check is made on the **loopback**: a bind outside it would open the
/// port to the network for the length of the check, and a tunnel that is
/// bound to every interface holds the loopback's port too.
///
/// A **remote** tunnel (`-R`) is never in conflict: its port is the
/// **server's**, and the program cannot see it.
pub fn port_is_free(kind: TunnelKind, bind: &str, port: u16) -> bool {
    if kind == TunnelKind::Remote || port == 0 {
        return true;
    }
    let address = if emuterra_tunnels::is_loopback(bind) {
        bind.trim()
    } else {
        LOCAL_ADDRESS
    };
    match TcpListener::bind((address, port)) {
        Ok(listener) => {
            drop(listener);
            true
        }
        Err(_) => false,
    }
}

/// A free port on the loopback.
///
/// The port is found by **binding** one and letting the operating system
/// choose it — a search over a range would be a guess, and a guess that is
/// wrong is a tunnel that cannot start.
pub fn a_free_port() -> Option<u16> {
    let listener = TcpListener::bind((LOCAL_ADDRESS, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    drop(listener);
    Some(port)
}

/// The conflict a port that is taken makes.
pub fn the_conflict(kind: TunnelKind, bind: &str, port: u16) -> Option<PortConflict> {
    if port_is_free(kind, bind, port) {
        return None;
    }
    Some(PortConflict {
        bind: bind.to_string(),
        port,
        free_port: a_free_port().unwrap_or(port),
    })
}

/// The expose question for a bind — the panel model's own.
pub fn the_expose_question(bind: &str, warning_enabled: bool) -> Question {
    expose_question(bind, warning_enabled)
}
