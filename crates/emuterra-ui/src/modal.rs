//! A panel drawn over the grid, with its own keyboard focus, that **returns what
//! happened**.
//!
//! ## Why the outcome is a return value and not a flag
//!
//! The window's simple F12 overlay is `bool` plus `Vec<String>`:
//! visible or not, and what to draw. That is enough to *show* numbers and not
//! enough to *ask for* anything — and the moment a panel has an input, a caller
//! can forget to close it. A keyboard with no way out is the defect this type is
//! built against: [`Modal::key`] returns [`ModalOutcome`] on **every** path, so
//! `Enter` and `Esc` cannot be swallowed, and the test
//! `an_overlay_reports_close_and_submit_rather_than_holding_the_key` is what
//! keeps that true.
//!
//! ## Why it is not a widget tree
//!
//! A tree of widgets would be a second layout engine next to the one that already lays
//! the window out, for a handful of panels.
//!
//! Every modal before this one was **read-only or applied on `Enter`**, and both of those
//! are a keyboard with no way to *answer* a question: the host-key dialog has to be told
//! "yes, this is the new key" and the password prompt has to be handed a string, and
//! neither could ask. So [`ModalOutcome`] gained [`ModalOutcome::Chosen`],
//! [`ModalRow`] gained [`ModalRow::Buttons`], and the window queues what happened —
//! [`ModalResult`] — for whoever opened the panel.
//!
//! Three things that follow from that and are easy to get wrong:
//!
//! * **`Enter` means two different things** and which one is decided by the **focused
//!   row**, never by the panel. A buttons row answers [`ModalOutcome::Chosen`]; anywhere
//!   else with an input it answers [`ModalOutcome::Submit`]. Deciding it from the panel
//!   would make `Modal` know what a settings form is.
//! * **The default button is the caller's**, as `selected`'s initial value: a dialog
//!   whose default is "Connect" is one where a stray `Enter` opens a connection.
//! * **A chosen button carries the values with it** ([`ModalResult::Chosen`]), because a
//!   password dialog's "Connect" is a button press *and* a submission, and a caller that
//!   had to know which of the two happened would have to know the dialog's layout.

use crate::field::{key_for_field, Field, FieldEffect, FieldKey};

/// What a panel is **for**, which is the one thing [`Modal`] cannot work out for itself.
///
/// ## Why this is a field and not a question asked at the call site
///
/// Because "what does `Enter` mean here?" is asked in three places — `Enter`, `Esc` and
/// the submit path — and three `if this_dialog` checks are three answers that can
/// disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModalPurpose {
    /// Something to read. It closes and its result is **dropped**: a panel that says
    /// "these keys are not built yet" has nothing to answer.
    Info,
    /// A question the **window's caller** has to answer — the host-key dialog, the
    /// password prompt. The `u64` is the id the caller opened it under, carried here so
    /// a result cannot be delivered to the wrong question.
    ///
    /// **An id and not a type**, for the reason there is more than one kind of prompt
    /// coming and because the queue in the window is keyed by it.
    Prompt(u64),
    /// The **syntax editor**: a form that is **not** a question.
    ///
    /// It is a purpose of its own because the editor's buttons are **answers**
    /// that the window acts on — *Save* writes a file, *Import* reads one — and
    /// a panel that closed on every press would be a form nobody could use.
    /// Nothing is queued for it: the window handles it where the press happens.
    Editor,
    /// The **host panel**: the values of one host, the password hidden, and the
    /// key in use.
    ///
    /// A purpose of its own for the same reason as the editor: its buttons are
    /// answers the window acts on — *Show* reveals the password for a while,
    /// *Copy* puts it on the clipboard, *Forget* takes it out of the store — and
    /// the panel **stays open** for all of them. A panel that closed on every
    /// press could not show what a button did.
    Host,
    /// A question asking whether a live typed SSH command should become a saved session.
    TypedSshOffer,
    /// The **host manager** and the **import checklist**: the list of every
    /// configured host, and the list of the ones that are not imported yet.
    ///
    /// **One purpose for two panels**, because they are one feature in two
    /// shapes and the window acts on them the same way: the buttons are
    /// answers it acts on — *Import…* opens the checklist, *Details…* opens the
    /// host's panel — and the panel **stays open** for all of them.
    Manager,
    /// The **Connect dialog**: the Quick-connect field's long form — a host, a
    /// port, a user, an auth mode and a "save as bookmark" switch.
    ///
    /// A purpose of its own because its buttons are **answers the window acts
    /// on** — *Connect* connects and *Cancel* closes — and because a panel
    /// that closed on every press could not say *why* a value was refused: the
    /// panel **stays open** when a value is wrong, and the reason goes to the
    /// status strip.
    Connect,
    /// The **rotation dialog**: the five steps of a key rotation, one by one,
    /// as they happen.
    ///
    /// A purpose of its own because the panel is **updated by the worker** and
    /// not by the person: the rotation runs on a thread and reaches the window
    /// through a channel, so the window rebuilds the panel when the channel
    /// says something arrived. A panel that closed on every press could not
    /// show a rotation in progress.
    Rotate,
    /// The **session presets**: the form that saves a host's session settings
    /// as a preset, and the form that creates a new bookmark — the one with
    /// the **Preset** row.
    ///
    /// A purpose of its own because the buttons are **answers the window acts
    /// on**: *Save* writes a preset, *Create* writes a bookmark, and a panel
    /// that closed on every press could not show what the press did.
    Preset,
    /// The **parallel dialog**: the form that names the hosts a command runs
    /// on, and the panel that shows what the run said.
    ///
    /// A purpose of its own because the buttons are **answers the window acts
    /// on** — *Run* starts a run, *Retry* runs the row that failed, *Close*
    /// goes away — and because the panel is **rebuilt by the worker** as the
    /// rows arrive: the panel is updated by something that is not the person,
    /// exactly as the **rotation**'s panel is.
    Parallel,
    /// The **tunnels' form**: the form that makes a tunnel and the two
    /// questions the panel asks before one goes on the network — the expose
    /// confirmation and the port conflict.
    ///
    /// A purpose of its own because the buttons are **answers the window acts
    /// on** — *Add* writes the tunnel, *Expose it* starts a tunnel outside the
    /// loopback, *Use this port* changes the port and starts over — and
    /// because the panel is **rebuilt around the answer**: a question that
    /// closes the panel would throw away the form the person filled in.
    Tunnels,
    /// The **Move to window…** panel: the other windows of the process, by
    /// their first tab's title, and *New window*.
    ///
    /// A purpose of its own because the panel's **list** is the answer: the
    /// window asks for the index that was chosen and moves the pane itself.
    MoveToWindow,
    /// The **close** question: a window with sessions asks before it goes.
    ///
    /// A purpose of its own because the answer is the window's **fate**:
    /// *Close* closes this window and the program's other windows stay.
    CloseConfirm,
    /// An **irreversible deletion**: the person is told what will be gone,
    /// and the answer is the program's permission to delete it.
    ///
    /// A purpose of its own because the rule can only **name** a question it
    /// has a name for: `is_question` says a modal is a question the program
    /// cannot continue without, and a deletion is one of those, so a shared
    /// `Manager` purpose would make an irreversible answer look like a form.
    ///
    /// **No call site opens this yet.** The confirmations that should are in
    /// the modules **F4, F5 and F6** own, and **F7b** is the slice that
    /// re-points them.
    Destructive,
    /// The **updater's panel**: what the update server offers, and the
    /// question the install asks.
    ///
    /// A purpose of its own because the panel is **updated by the worker** and
    /// not by the person: the check runs on a thread and reaches the window
    /// through a channel, so the window rebuilds the panel when the channel
    /// says something arrived. A panel that closed on every press could not
    /// show a check in progress — and the **install asks**, so the panel that
    /// asks is the same panel that shows the offer.
    Updates,
    /// The **server keys** dialog: the keys a server account accepts, the add
    /// form and the removal confirmation, and the folder run.
    ///
    /// A purpose of its own because the panel is **updated by the worker**: the
    /// connection and every edit run on a thread and reach the window through a
    /// channel, and the same panel changes view (table, add form, confirmation).
    RemoteKeys,
}

impl ModalPurpose {
    /// Stable identity of the popup kind for the UI-state help override.
    pub const fn help_kind(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Prompt(_) => "prompt",
            Self::Editor => "editor",
            Self::Host => "host",
            Self::Manager => "manager",
            Self::Connect => "connect",
            Self::Rotate => "rotate",
            Self::Preset => "preset",
            Self::Parallel => "parallel",
            Self::Tunnels => "tunnels",
            Self::MoveToWindow => "move-to-window",
            Self::CloseConfirm => "close-confirm",
            Self::Destructive => "destructive",
            Self::Updates => "updates",
            Self::RemoteKeys => "remote-keys",
            Self::TypedSshOffer => "typed-ssh-offer",
        }
    }

    /// Every purpose, so a test can walk them all.
    ///
    /// ## Why a list beside the enum
    ///
    /// Because Rust cannot enumerate an enum's variants: without this, a
    /// purpose added tomorrow is checked by nothing, and the test that walks
    /// the purposes would pass over it in silence. A purpose missing from here
    /// fails `every_purpose_is_classified` on the count instead of vanishing,
    /// and a purpose that is here but on neither side fails on the side.
    pub const ALL: &'static [ModalPurpose] = &[
        ModalPurpose::Info,
        // The id is not part of the purpose: this entry means "a prompt", and
        // the real id belongs to the call site that opened the question.
        ModalPurpose::Prompt(1),
        ModalPurpose::Editor,
        ModalPurpose::Host,
        ModalPurpose::TypedSshOffer,
        ModalPurpose::Manager,
        ModalPurpose::Connect,
        ModalPurpose::Rotate,
        ModalPurpose::Preset,
        ModalPurpose::Parallel,
        ModalPurpose::Tunnels,
        ModalPurpose::MoveToWindow,
        ModalPurpose::CloseConfirm,
        ModalPurpose::Destructive,
        ModalPurpose::Updates,
        ModalPurpose::RemoteKeys,
    ];

    /// Whether this purpose may be a **modal**.
    ///
    /// ## What this is not
    ///
    /// **Not the window's behaviour yet.** This slice (F7a) writes the rule,
    /// the predicate and the list; **F7b** re-points the call sites, and until
    /// it lands every purpose still opens as a modal. Read this as what *may*
    /// be a modal — the promise — and not as a claim that the dialogs have
    /// already moved.
    pub fn is_question(&self) -> bool {
        matches!(
            self,
            ModalPurpose::Prompt(_)
                | ModalPurpose::CloseConfirm
                | ModalPurpose::Destructive
                | ModalPurpose::Host
                | ModalPurpose::TypedSshOffer
        )
    }
}

/// What a button **is** — the one fact that decides how it is drawn.
///
/// ## Why a role and not a colour
///
/// The forms polish found that every panel's buttons were drawn the same: "Delete", "Cancel" and
/// "Run" read as plain text, the primary action looked like the others, and a destructive action
/// was not marked. The fix is a **vocabulary** — three words the caller chooses and the painter
/// answers — and not a colour the caller picks, because a caller that picks a colour picks it wrong
/// once.
///
/// ## The three roles
///
/// | role | what it is for |
/// |---|---|
/// | [`ButtonRole::Primary`] | the action the dialog **exists for** — *Connect*, *Save*, *Add*, *Rotate*, *Run*, *OK* |
/// | [`ButtonRole::Secondary`] | everything else — *Cancel*, *Back*, *Details…* |
/// | [`ButtonRole::Ghost`] | the quiet one — a toolbar's icon button, a page's own command |
/// | [`ButtonRole::Danger`] | the destructive one — *Delete*, *Remove*, *Forget*, *Overwrite*, *Discard* |
///
/// ## Why the default is `Secondary`
///
/// Because a button that says nothing about itself must still be drawn, and the **safest** drawing
/// of an unremarkable button is the quiet one. A dialog that forgets to name its primary action
/// gets a quiet foot rather than a foot with three accent-coloured buttons in it. What kind of
/// window a panel is: it decides the minimum size, whether a person may resize it, and the
/// template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelKind {
    /// A question a connect worker waits for: host key, password, passphrase.
    Prompt,
    /// A yes/no question: delete, close, install, paste.
    Confirm,
    /// A short form: rename, new folder, chmod, record a macro, key generation.
    SmallForm,
    /// A large form: Edit session, tunnel, macro steps, syntax editor.
    Editor,
    /// A wizard or progress panel: rotate, key batch, sync, updates.
    Wizard,
    /// A manager or list: remote keys, AI activity, host picker.
    Manager,
    /// Something to read: licences, crash report.
    Info,
    /// A quick picker anchored to the window top (stays in-window).
    Palette,
}

impl PanelKind {
    /// Every kind.
    pub const ALL: &'static [PanelKind] = &[
        PanelKind::Prompt,
        PanelKind::Confirm,
        PanelKind::SmallForm,
        PanelKind::Editor,
        PanelKind::Wizard,
        PanelKind::Manager,
        PanelKind::Info,
        PanelKind::Palette,
    ];

    /// The window's minimum **client** size in logical pixels (per [`PanelKind`]).
    pub fn min_size(self) -> (f32, f32) {
        match self {
            PanelKind::Prompt => (480.0, 240.0),
            PanelKind::Confirm => (420.0, 200.0),
            PanelKind::SmallForm => (480.0, 260.0),
            PanelKind::Editor | PanelKind::Wizard => (760.0, 560.0),
            PanelKind::Manager => (640.0, 480.0),
            PanelKind::Info => (560.0, 420.0),
            // A palette is a popup: it has no window of its own.
            PanelKind::Palette => (0.0, 0.0),
        }
    }

    /// Whether a person may resize the window (confirmations and prompts are not).
    pub fn resizable(self) -> bool {
        matches!(
            self,
            PanelKind::Editor | PanelKind::Wizard | PanelKind::Manager | PanelKind::Info
        )
    }
}

/// The kind a panel that names itself (`Modal::with_help_kind`) has, when the
/// size table places it by name rather than by purpose.
fn kind_of_name(name: &str) -> Option<PanelKind> {
    Some(match name {
        "command-palette-modal" | "ai-palette-modal" | "ai-palette-no-profile-modal" => {
            PanelKind::Palette
        }
        "osc52-modal" => PanelKind::Prompt,
        "tree-menu-confirm-modal"
        | "paste-dialog-modal"
        | "clipboard-copy-limit-panel"
        | "file-ops-dialog-delete-panel"
        | "files-transfer-conflict"
        | "edit-files-ask"
        | "edit-files-edit-conflict"
        | "drop-upload-folder-modal"
        | "update-install-confirm"
        | "remote-keys-remove-confirm"
        | "tunnel-question-modal" => PanelKind::Confirm,
        "file-ops-dialog-rename-panel"
        | "file-ops-dialog-new-folder-panel"
        | "file-ops-dialog-new-file-panel"
        | "file-ops-dialog-chmod-panel"
        | "file-ops-dialog-move-panel"
        | "file-ops-dialog-duplicate-panel"
        | "file-ops-dialog-filter-panel"
        | "file-ops-dialog-properties-panel"
        | "keygen-dialog-modal"
        | "tree-menu-name-modal-with-choices"
        | "modals-macros-open-macro-name-dialog"
        | "modals-macros-open-macro-edit"
        | "modals-macros-open-macro-export"
        | "ai-panel-modal"
        | "ai-panel-edit-modal"
        | "host-details-change-password" => PanelKind::SmallForm,
        "syntax-editor-panel" | "macro-steps-modal" => PanelKind::Editor,
        "sync-dialog"
        | "shell-integration-dialog-modal"
        | "import-dialog-modal"
        | "export-dialog-modal"
        | "remote-keys-folder-flow" => PanelKind::Wizard,
        "host-picker-modal" | "mcp-activity-modal" => PanelKind::Manager,
        "crash-panel" | "pages-show-licences" | "diff-view-diff-panel" => PanelKind::Info,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonRole {
    /// The action the panel exists for. Filled with the theme's accent.
    Primary,
    /// An ordinary button: a surface of its own with a hairline border.
    ///
    /// The **default**, and the reason is [`ButtonRole`]'s own: a button that says
    /// nothing about itself is drawn quietly.
    #[default]
    Secondary,
    /// A destructive button. Filled with the theme's danger role.
    ///
    /// "Danger (secondary look with `danger` text; filled `danger` only as the
    /// primary of a destructive confirm)".
    Danger,
    /// A **ghost** button: no fill and no border until the pointer is on it.
    ///
    /// The toolbar's and the icon buttons' look. A ghost button in a foot
    /// would be a button nobody sees, so the foot's buttons are never ghost —
    /// but a page's own commands and a toolbar's are.
    Ghost,
}

impl ButtonRole {
    /// Every role, so a test can walk them all.
    ///
    /// A list beside the enum, for the reason [`ModalPurpose::ALL`] is one: Rust
    /// cannot enumerate an enum's variants, and a role added tomorrow would be
    /// checked by nothing.
    pub const ALL: &'static [ButtonRole] = &[
        ButtonRole::Primary,
        ButtonRole::Secondary,
        ButtonRole::Ghost,
        ButtonRole::Danger,
    ];
}

/// One button of a [`ModalRow::Buttons`] row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalButton {
    /// The **key** the caller gets back — not the label.
    ///
    /// A caller asks "was it `connect`, `cancel` or `retry`?", and a label is text that
    /// may be reworded by a translator, by a test or by the next person to make the
    /// button read "Yes" instead of "OK". The key is the promise; the label is the
    /// drawing.
    pub key: String,
    /// What the person sees.
    pub label: String,
    /// What the button **is** — the painter's whole answer for it.
    ///
    /// [`ButtonRole::Secondary`] unless the caller says otherwise.
    pub role: ButtonRole,
    /// A button in the panel's **foot** is laid out at the row's **right** edge:
    /// the foot of a form (*Cancel · Rotate*), the primary action last. A button
    /// that is not in a foot runs from the left, as every older panel does.
    ///
    /// ## What it is **not**
    ///
    /// It is **not** "drawn with a border at rest" any more: every button is
    /// framed at rest, and this flag says where the button **sits**.
    pub in_foot: bool,
    /// Whether the button **can be pressed**.
    ///
    /// `true` by default: a button that says nothing about itself is
    /// available, and the ones that cannot be pressed are the ones that say
    /// so.
    ///
    /// A disabled button is **drawn** — a person must be able to see that the
    /// action exists and that it is not available yet — and it never has a
    /// hover look, because a control that lights up under the pointer and does
    /// nothing is the defect the disabled look exists to remove.
    pub enabled: bool,
    /// Whether this is the **primary action of a destructive confirm** — the
    /// one case the design system fills with the danger colour.
    pub destructive_primary: bool,
    /// Whether this button is in the foot's **left** group — the whole-window
    /// commands (*Import…*, *Details…*) that stand at the foot's left edge
    /// while the panel's own answers stand at its right.
    ///
    /// The flag says **where the button sits**, and not what it does: a
    /// left-group button is still an ordinary button and never the primary.
    pub foot_left: bool,
    /// Whether this button is the **trailing** button of the row above it —
    /// the *Browse…* at the end of the *Identity file* row.
    ///
    /// The flag says **where the button sits**, and not what it does: the
    /// button is still an ordinary button and still answers by its own key.
    pub trailing: bool,
    /// Whether this is a **compact** inline action button: an action in a form's
    /// value column (*Show*, *Copy*, *Browse...*) takes the narrower
    /// `inline_button_*` tokens so a few of them fit one row. Never below the
    /// control height.
    pub compact: bool,
    /// Whether a 24 px gap stands **before** this button, away from the
    /// action it could destroy.
    pub separated: bool,
}

/// Whether a row of buttons is the panel's **foot**.
///
/// The **last** row of buttons is the foot — and so is a row whose buttons all
/// say they are in a foot, which is how a caller marks a foot that is not the
/// last row.
///
/// ## Why the answer is asked **once**
///
/// Because a foot is painted in the **role order** and every other row is
/// painted in the caller's order, and a row that is sometimes one and sometimes
/// the other would be painted in two orders — and the keyboard would walk a
/// different order than the screen shows.
pub fn row_is_foot(buttons: &[ModalButton], is_foot: bool) -> bool {
    is_foot || (!buttons.is_empty() && buttons.iter().all(|b| b.in_foot))
}

/// The order a **foot**'s buttons are painted in — the stable partition of the
/// roles.
///
/// ## The rule
///
/// The **Primary** one first, then the **destructive primary** (a `Danger`
/// button that is the primary action of a destructive confirm), then the
/// ordinary buttons **in the order the caller gave them**, and the plain
/// **Danger** ones last.
///
/// So the foot reads **primary · Cancel · Apply**, and a destructive **command** stands at the far
/// end, away from the action the panel exists for.
///
/// ## Why the order **changed**
///
/// "**Settings**: footer OK · Cancel · Apply". The old order (ordinary, then danger, then primary)
/// put the primary **rightmost**. "Settings footer order Cancel · Apply · OK (macOS order, wrong on
/// Windows)". Microsoft's own guideline puts the action **first**
/// ([Microsoft](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/bb246415(v=vs.85)),
/// [NN/g](https://www.nngroup.com/articles/ok-cancel-or-cancel-ok/)).
///
/// ## Why the **danger** is **last** and the **destructive primary** is not
///
/// Because they are two different things. The *destructive primary* is the
/// action the panel exists for — *Delete* in a confirm — and it answers the
/// same question the primary answers, so it stands where the primary stands.
/// A plain *danger* button is an **extra command** on the panel (*Reset*,
/// *Forget*, *Uninstall*), and it must not sit next to the action a pointer
/// is about to press.
///
/// ## Why the partition is a **stable** one
///
/// Because the order among the ordinary buttons is the caller's: *Cancel ·
/// Apply* stays that way, and a partition that reordered them would change a
/// dialog's reading for no reason.
///
/// ## What it does **not** change
///
/// The **keys**, the **Enter default** and the **Escape action** are the
/// caller's own and do not move: the partition is a fact about the **paint**,
/// and the button at index `i` of the caller's vector is still that button.
///
/// The returned indices are the caller's own — `order[k]` is the index **into
/// `buttons`** of the button painted in the `k`-th place — so the painter, the
/// hit map and the keyboard all name the same button by the same number.
pub fn button_paint_order(buttons: &[ModalButton]) -> Vec<usize> {
    let mut order = Vec::with_capacity(buttons.len());
    // The foot's **left group** first: the whole-window commands stand at the
    // left edge, and the panel's own answers at the right.
    for (index, button) in buttons.iter().enumerate() {
        if button.foot_left && button.role == ButtonRole::Secondary {
            order.push(index);
        }
    }
    // The **Primary** one next: the action the panel exists for is the
    // leftmost button of the right-aligned group (the Windows order).
    for (index, button) in buttons.iter().enumerate() {
        if button.role == ButtonRole::Primary {
            order.push(index);
        }
    }
    // Then the **destructive primary** — the same answer, in the danger's own
    // colours.
    for (index, button) in buttons.iter().enumerate() {
        if button.role == ButtonRole::Danger && button.destructive_primary {
            order.push(index);
        }
    }
    // Then the ordinary buttons, in the caller's own order, **cancel last**:
    // the way out stands at the right edge, after the secondary commands.
    let is_cancel = |button: &ModalButton| {
        let key = button.key.as_str();
        key == "cancel" || key == "close" || key.ends_with("-cancel") || key.ends_with("-close")
    };
    for (index, button) in buttons.iter().enumerate() {
        if !matches!(button.role, ButtonRole::Primary | ButtonRole::Danger)
            && !button.foot_left
            && !is_cancel(button)
        {
            order.push(index);
        }
    }
    // The plain **danger** commands next, so they stand away from the action
    // the panel exists for, and **cancel last**: the far right of every foot is
    // the answer that changes nothing.
    for (index, button) in buttons.iter().enumerate() {
        if button.role == ButtonRole::Danger && !button.destructive_primary {
            order.push(index);
        }
    }
    for (index, button) in buttons.iter().enumerate() {
        if !matches!(button.role, ButtonRole::Primary | ButtonRole::Danger)
            && !button.foot_left
            && is_cancel(button)
        {
            order.push(index);
        }
    }
    order
}

impl ModalButton {
    /// An ordinary button — [`ButtonRole::Secondary`], and not in a foot.
    pub fn new(key: &str, label: impl Into<String>) -> Self {
        ModalButton {
            key: key.to_string(),
            label: label.into(),
            role: ButtonRole::Secondary,
            in_foot: false,
            enabled: true,
            destructive_primary: false,
            foot_left: false,
            trailing: false,
            compact: false,
            separated: false,
        }
    }

    /// The same button, set off by a 24 px gap from the button before it.
    pub fn separated(mut self) -> Self {
        self.separated = true;
        self
    }

    /// The same button, **not pressable** — drawn in the disabled look.
    ///
    /// The disabled look is the theme's own: the
    /// `disabled_fill` surface, a **one** pixel `divider` rim and the
    /// `disabled_text` colour — and **never** a hover look.
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    /// The same button, in the panel's **foot** — laid out at the row's right edge.
    pub fn in_foot(mut self) -> Self {
        self.in_foot = true;
        self
    }

    /// The same button, in the foot's **left** group — the whole-window
    /// commands that stand at the foot's left edge.
    pub fn in_foot_left(mut self) -> Self {
        self.foot_left = true;
        self
    }

    /// The same button, as a **compact** inline action (see [`ModalButton::compact`]).
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    /// The same button, as the **trailing** button of the row above it — the
    /// *Browse…* at the end of a field's row.
    pub fn trailing(mut self) -> Self {
        self.trailing = true;
        self
    }

    /// The same button, as the panel's **primary** action.
    pub fn primary(mut self) -> Self {
        self.role = ButtonRole::Primary;
        self
    }

    /// The same button, as the panel's **destructive** action.
    pub fn danger(mut self) -> Self {
        self.role = ButtonRole::Danger;
        self
    }

    /// The same button, as the **primary action of a destructive confirm** —
    /// the one case the design system fills with the danger colour.
    pub fn destructive_primary(mut self) -> Self {
        self.role = ButtonRole::Danger;
        self.destructive_primary = true;
        self
    }

    /// The same button, with the role given outright.
    pub fn role(mut self, role: ButtonRole) -> Self {
        self.role = role;
        self
    }
}

/// What a panel did, as **one value** the caller can match on.
///
/// `Info` panels produce nothing worth queueing — see [`ModalPurpose`] — but the type
/// is not specialised per purpose, because a caller that has to ask "is this a prompt or
/// not" *before* it can read the answer is a caller with two code paths through a
/// question the value already answers by existing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalResult {
    /// `Enter` in an input row: the values of every input and choice row, in order.
    Submitted(Vec<(String, String)>),
    /// A button was pressed. **The values come with it**, because a password dialog's
    /// "Connect" is a button press *and* a submission.
    Chosen {
        button: String,
        values: Vec<(String, String)>,
    },
    /// An item of a [`ModalRow::List`] row was **activated**.
    ///
    /// ## Why an answer of its own and not a `Chosen`
    ///
    /// Because a list is not a button bar: the answer is **which item**, and the
    /// index is the only thing that says it. A `Chosen` carries a **key** — the
    /// name of a control — and a list's answer is a key *and* a position, and
    /// flattening the two into a string would be a value nobody could parse back.
    ///
    /// The **key** is the list's own, so a panel with two lists says which one was
    /// activated.
    Activated {
        /// The list's own key — which list was activated.
        key: String,
        /// Which item, by its index in the list.
        index: usize,
    },
    /// `Esc`, or the panel was closed without answering.
    Cancelled,
}

/// One option of a [`ModalRow::Select`] row — a **value** and the **label** a
/// person reads.
///
/// ## Why the two are different
///
/// The value is what a caller gets back and what a settings file holds
/// (`compact`); the label is what the panel draws (`Compact`). A panel that
/// submitted the label would write a value the schema does not know, and a
/// panel that drew the value would show `compact` where `Compact` was meant.
///
/// They are usually the same string, and then the distinction costs nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// What the caller gets back — the machine's word for it.
    pub value: String,
    /// What the person reads.
    pub label: String,
}

/// Why a **select row** could not be built.
///
/// The two reasons the row's own comment names: a select with no options has no
/// value, and a select whose default is not one of its options has no default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectError {
    /// The select has no option to choose from.
    NoOptions {
        /// The row's key.
        key: String,
    },
    /// The default is not one of the select's options.
    DefaultNotAnOption {
        /// The row's key.
        key: String,
        /// The default that was refused.
        default: String,
        /// The options that are there.
        options: String,
    },
}

impl std::fmt::Display for SelectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoOptions { key } => write!(
                f,
                "the select {key:?} has no option to choose from, so it has no value"
            ),
            Self::DefaultNotAnOption {
                key,
                default,
                options,
            } => write!(
                f,
                "the default {default:?} of the select {key:?} is not one of its options \
                 ({options})"
            ),
        }
    }
}

impl std::error::Error for SelectError {}

impl From<SelectError> for String {
    fn from(error: SelectError) -> String {
        error.to_string()
    }
}

impl SelectOption {
    pub fn new(value: &str, label: impl Into<String>) -> Self {
        SelectOption {
            value: value.to_string(),
            label: label.into(),
        }
    }

    /// The text this option is **drawn** as: its label, or its value when the
    /// label is empty.
    ///
    /// One function, because the painter, the projection and the panel's width
    /// must all say the same thing about an option — and three places that each
    /// had their own idea of "what this option looks like" is how a panel ends
    /// up drawn wider than it is measured.
    pub fn display(&self) -> &str {
        if self.label.is_empty() {
            &self.value
        } else {
            &self.label
        }
    }
}

/// One line of a [`ModalRow::List`] row — a **label** and a **detail**.
///
/// ## Why two and not one
///
/// Because the two are read differently: the label is **what the item is** and the
/// detail is **what else is true about it** (`web-1` and `10.0.0.4`). The label is
/// the item's name — the thing the caller gets back — and the detail is the
/// annotation a person reads beside it.
///
/// The detail is **never** the value: a caller that wanted the detail would have to
/// know which half it is, and the row's own [`ModalRow::text`] projection says which
/// is which.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    /// What the item is.
    pub label: String,
    /// What else is true about it. Empty when there is nothing to add.
    pub detail: String,
}

impl ListItem {
    /// An item with a label and a detail.
    pub fn new(label: impl Into<String>, detail: impl Into<String>) -> Self {
        ListItem {
            label: label.into(),
            detail: detail.into(),
        }
    }

    /// An item with a label and nothing beside it.
    pub fn plain(label: impl Into<String>) -> Self {
        ListItem::new(label, "")
    }
}

/// What separates the **cells** of a [`ModalRow::Choice`] label that is a
/// table row. A tab cannot be typed into a label, so it never collides with
/// a cell's own text.
pub const CELL_SEPARATOR: char = '\t';

/// What the panel's **first line** is.
///
/// The kind is **stated by the builder** and not measured by the constructor:
/// the rule turned every first line of 56 characters or more into a muted
/// line, so whether a **question** survived the help toggle depended on the
/// sentence's length — on the language, and on the file name or the macro
/// name inside it.
///
/// ## The two kinds
///
/// * [`FirstRowKind::Intro`] — a sentence-style **intro** line: the rule
///   *"sentence-style intro lines become ONE muted line"* applies, and the
///   line is hidden with the help off.
/// * [`FirstRowKind::Question`] — the **question** the buttons answer, and
///   the sentence that names its subject: it is never a muted line, whatever
///   its length, because a question the toggle can hide is a bare button pair
///   about nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstRowKind {
    /// A sentence-style **intro** line.
    Intro,
    /// The **question** the panel's buttons answer.
    Question,
}

/// The **intro line's** length at which the rule makes it the one
/// muted line under the title.
///
/// The count is a **rule about an intro** and not a rule about a question:
/// the builder says which of the two the panel's first line is
/// ([`FirstRowKind`]), so this number never decides whether a question is
/// read.
const INTRO_LINE_CHARS: usize = 56;

/// How a table column gives way when the table runs out of room:
/// `Fixed` facts never shrink, `End` cells cut at the
/// end (a comment or a path), `Middle` cells keep both ends with a middle
/// ellipsis (a fingerprint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnSqueeze {
    /// Never gives way: the column keeps its natural width.
    #[default]
    Fixed,
    /// Gives way with an ellipsis at the end (comment, path).
    End,
    /// Gives way with an ellipsis in the middle (fingerprint).
    Middle,
}

/// One line of a panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalRow {
    /// A section title. Not focusable: it has nothing to type into.
    Heading(String),
    /// The **legend of a group box** on a form page: the rows after it, up to
    /// the next group (or the foot's buttons row), are drawn inside one etched
    /// frame with this word on its top edge. It is two lines tall (one blank
    /// line of space above the frame, then the legend line) and not
    /// focusable. A sheet or a panel draws it as a plain heading.
    Group(String),
    /// A line of read-only text.
    Text(String),
    /// A **value to compare** (a fingerprint): one line in the monospace face and
    /// the primary text colour, never wrapped or cut.
    Code(String),
    /// A **help line** — the description that stands **under a control**.
    ///
    /// ## Why a row kind and not a `Text`
    ///
    /// The row carries no **key** and names no control: it is drawn **under**
    /// the control **above** it, at that control's x, wrapped to that
    /// control's width. So the rule is the row's **place** and not a second
    /// copy of the control's identity.
    Help(String),
    /// A line of **explanation inside an open expander** (type role: help,
    /// indented under the header's title). [`Modal::new`] turns every `Text`
    /// child of an expander into one, so a disclosure body is never drawn
    /// flush with the panel's edge as if it stood outside its header.
    Nested(String),
    /// The **second line** of a table row: the facts about the row that do not
    /// fit a cell (a key's options and badges). Drawn under the row's cells at
    /// the first cell's x, one line, never focusable; its text may carry tone
    /// runs ([`tone_run`]).
    Detail(String),
    /// A collapsed explanation whose contents are shown on demand.
    Disclosure {
        key: String,
        label: String,
        content: Vec<String>,
        expanded: bool,
    },
    /// A **label and a value**: two columns of one row, the value **read-only**.
    ///
    /// ## Why a row kind and not a `Text`
    ///
    /// Because the two are **two columns**: the label stands in the form's
    /// **label column** and the value in the **control column**, and the value
    /// wraps **under the label** when the panel is too narrow for both.
    ///
    /// A `Text` row is **one** column — the panel's own left edge — so a panel
    /// that had a label and a value to say had to glue them into one sentence
    /// with a newline in the middle, and the newline was drawn as a **visible
    /// mark** where the value began.
    ///
    /// The value is **read-only**: nothing here can be typed into, and the row
    /// is not focusable.
    Labelled {
        /// What the row is **about** — the form's label column.
        label: String,
        /// What the row **says** — the control column, wrapped to its width.
        value: String,
    },
    /// A value the person edits. `key` names it, `label` is what they see.
    Input {
        key: String,
        label: String,
        field: Field,
    },
    /// Bookmark tags as removable chips followed by a text input.
    Tags {
        key: String,
        label: String,
        tags: Vec<String>,
        input: Field,
    },
    /// A value chosen from a **fixed list**.
    ///
    /// ## Why a row and not a widget
    ///
    /// Because a panel is a list of lines and this is one of them: the same
    /// argument [`ModalRow::Buttons`] makes for a button bar. The value is
    /// chosen from a **list** — the **same** list every select in the window
    /// opens ([`crate::chrome::Dropdown`]) — and the painter draws the
    /// drop-down's arrow beside it.
    ///
    /// ## The two fields of an option
    ///
    /// [`SelectOption`]'s **value** is what [`Modal::submit`] reports and what
    /// the painter draws is its **label** — see that type's own doc comment for
    /// why they are two things.
    ///
    /// ## Which of the two is **drawn**
    ///
    /// The **label**, and the value is what is **submitted**. What matters
    /// either way is that the **submitted** value is the value.
    Select {
        /// Names the value, for the caller.
        key: String,
        /// What the person reads beside it.
        label: String,
        /// The choices, in the order they are stepped through.
        options: Vec<SelectOption>,
        /// Which option is chosen.
        selected: usize,
    },
    /// A **list** of items, of which **one** is chosen.
    ///
    /// ## Why a row and not a widget
    ///
    /// The same argument [`ModalRow::Select`] makes: a panel is a list of lines and
    /// this is one of them — but a select is a **fixed** list of a handful of values
    /// stepped with two arrows, and this is a list of **many** things, of which one
    /// is chosen and the rest are read. A select that had fifty options would be a
    /// list wearing a select's clothes.
    ///
    /// ## The row is **taller than one line**
    ///
    /// A list draws [`visible`] items, one per line, and the panel's geometry counts
    /// them as lines and not as rows — see [`ModalRow::lines`]. This is the first row
    /// kind that is not one line tall, and it is why the panel's geometry knows about
    /// lines at all.
    ///
    /// ## The arrows belong to the list
    ///
    /// While the list has the focus, `Up`/`Down` move the **selection inside it** and
    /// the focus does not move. `Tab` leaves the list (see [`Modal::cycle_focus`]),
    /// because a list that kept the arrows would be a trap.
    List {
        /// Names the list, for the caller.
        key: String,
        /// The items, in the order they are read.
        items: Vec<ListItem>,
        /// Which item is chosen.
        selected: usize,
        /// The first item that is **drawn** — the list's own scroll.
        ///
        /// It is the list's and not the panel's: the panel scrolls over rows and this
        /// scrolls over items, and a panel scroll that moved the list's window would
        /// scroll two things with one key.
        scroll: usize,
        /// How many items are drawn at once.
        ///
        /// The row's own number, so that the **painter** and the **panel** cannot
        /// disagree about how many items are on the screen — the "drawn in one place,
        /// pressed in another" defect this repository keeps finding, in its newest
        /// form. It comes from `ui.dialog_list_rows` (see [`ModalRow::list`]).
        visible: usize,
        /// What the row says when it has **no items**.
        ///
        /// The sentence is the **list's own**, from `crate::empty_states`, and
        /// not one sentence for every list in the program. `ModalRow::list`
        /// leaves it empty; a list that can be empty supplies its table row
        /// with [`ModalRow::list_with_empty`].
        empty: String,
    },
    /// The **header** of a table: its cells joined with [`CELL_SEPARATOR`],
    /// drawn above the first row at the same column x positions the
    /// [`ModalRow::Choice`] rows use. A label, not a row: never focusable and
    /// never hit-testable.
    ColumnHeader(String),
    /// A yes/no the person turns on and off.
    ///
    /// A label with [`CELL_SEPARATOR`]s in it is a row of **cells**: the
    /// painter draws them as columns that line up from row to row.
    Choice {
        key: String,
        label: String,
        selected: bool,
    },
    /// A host-picker checkbox that may occupy the right column of a wide popup.
    ChoiceColumn {
        key: String,
        label: String,
        selected: bool,
        right: bool,
        /// The word of a **line** of choices (a class of permissions), on the
        /// line's first box: it stands in the label column, and the boxes
        /// start after it. Empty for the host picker.
        lead: String,
    },
    /// A folder heading with its own text-link action on the right.
    GroupAction {
        key: String,
        heading: String,
        label: String,
        /// Draw the heading in the normal label role (a fact's label, as in
        /// the host-key dialogs) and not as a bold group heading.
        plain: bool,
    },
    /// A **strip of tabs** — the session property sheet's four.
    ///
    /// ## One row, and not four
    ///
    /// Because a strip is **one** control: the window's sessions strip and the
    /// Settings page's category strip are one row on the screen, and a sheet
    /// whose tabs were four `Buttons` rows would draw four of them — and the
    /// `Up`/`Down` walk between them would measure gaps no strip on the window
    /// has. One row keeps the walk intact (`Tab` reaches it, `Down` leaves it)
    /// and the painter keeps it at the strip's own height.
    ///
    /// ## What moves it
    ///
    /// `Left`/`Right`/`Space` step through the tabs — the same three keys a
    /// [`ModalRow::Select`] steps its options with, and they **stop at both
    /// ends** for the same reason the select and the button row stop: a value
    /// that depends on how many times a person pressed an arrow is a value
    /// nobody can predict, and this one **names which tab the sheet shows**.
    /// The chord `Ctrl`+`Tab` reaches the same place from anywhere on the panel,
    /// and it is the window's (`TerminalApp::modal_press`), not this row's — a
    /// chord that meant "next tab" in two places would cycle twice.
    ///
    /// ## The labels are the whole list
    ///
    /// `labels` is every tab, in [`crate::session_sheet::Tab::ALL`]'s order,
    /// whether or not the strip's window shows them all — the same rule the
    /// Settings page's strip keeps: a tab off the edge keeps its entry, because
    /// the strip **scrolls**. `selected` is the index into that list, which is
    /// the tab the sheet shows; the model's `Tab::ALL` **is** the contract this
    /// index rests on.
    ///
    /// ## Why the legend and the counts ride the row
    ///
    /// Because the strip and the box under it are drawn by the chrome, and the
    /// chrome borrows the panel as **rows** — it never sees the model. The
    /// strip's badge is the page's own fact (what the Settings page's tabs
    /// show in the corner) and the box's legend is the tab's own fact, so the
    /// row carries them the way a [`ModalRow::Select`] carries its options and
    /// its `selected`: the row is the control's facts, and whoever draws it
    /// draws what it carries. The legend is the **shown** tab's (`selected`),
    /// because the box is around that tab's fields and only that tab's legend
    /// stands on it.
    Tabs {
        /// The tabs' names, in `Tab::ALL`'s order.
        labels: Vec<String>,
        /// Which tab the sheet shows — the index into `labels`.
        selected: usize,
        /// The group box's legend — the shown tab's own name
        /// (`session_sheet::Tab::group_legend()`).
        legend: String,
        /// The badge each tab carries — the shown tab's field counts per tab,
        /// in `Tab::ALL`'s order, as the Settings page's badges are.
        counts: Vec<usize>,
        /// The panel's rows as **every other tab** would draw them.
        ///
        /// A tabbed dialog keeps **one size** whichever tab is shown (the
        /// Windows property-sheet rule): the panel is centred, so a panel that
        /// grew and shrank with its tab moved the strip under the pointer on
        /// every click. The geometry sizes the panel to the largest of these.
        pages: Vec<Vec<ModalRow>>,
    },
    /// A **link** to another place in the program.
    ///
    /// ## What it is
    ///
    /// A place to go, not a value to write: `key` is the **destination** (the
    /// model's own name for it) and `label` is what the person reads. It is
    /// **focusable** and `Enter` answers it with the destination, the same way
    /// a button answers — so a link a person can see is a link a person can
    /// follow, and a word that looks like a link and does nothing is a word
    /// that lies.
    ///
    /// ## Why a row and not a `Text`
    ///
    /// Because a `Text` row is **read**: it cannot take the focus, so it has
    /// no keyboard path, no pointer target and no node in the a11y tree. The
    /// link is a control; it is drawn like one.
    Link {
        /// The destination, as the model's own name for it.
        key: String,
        /// What the person reads.
        label: String,
    },
    /// A row of buttons, **one focusable row**.
    ///
    /// ## Why one row and not `n` focusable rows
    ///
    /// Because `Modal`'s whole movement model is `Up`/`Down` over *rows*, which is what a
    /// form is and what a button bar is not. A person in a dialog presses `Right` until
    /// they are on "Connect" and then `Enter`; they do not press `Down` twice to cross a
    /// toolbar. Making each button a row would put three `Down`s between the password field
    /// and its own "Connect", and the two keys a form and a button bar have in common
    /// would disagree about what they do.
    ///
    /// `selected` is the **default**, and it is the caller's choice: a dialog whose
    /// default is "Cancel" is one where a stray `Enter` does nothing, which is the right
    /// way round for a question whose wrong answer costs something.
    Buttons {
        buttons: Vec<ModalButton>,
        selected: usize,
    },
    /// A value that is **hidden**, and that may be shown for a while.
    ///
    /// ## Why a row kind and not a text row
    ///
    /// Because a text row has **one** projection, and this row has two: what a
    /// reader is told and what the screen shows. [`ModalRow::text`] — the
    /// projection every test, every copy and every status line is built from —
    /// always says the **hidden** text; the **painter** is the only place the
    /// value appears, and only while the reveal is on.
    ///
    /// The value is a [`emuterra_secrets::Secret`], so a `Debug` of the panel
    /// prints `«redacted»` and there is no way to get the value out of the
    /// panel except by drawing it.
    Secret {
        /// Names the value, for the caller.
        key: String,
        /// What the person reads beside it.
        label: String,
        /// The text that is shown while the value is hidden — the bullets, or
        /// the sentence that says there is nothing to hide.
        hidden: String,
        /// The value, while the reveal is on. `None` = hidden.
        revealed: Option<emuterra_secrets::Secret>,
    },
    /// A line of read-only text drawn in a **status colour**: the folder
    /// checklist's rows — running, done, failed.
    ///
    /// The colour is a [`Tone`], a **theme role** and never a hex, and it is
    /// never the only signal: the text carries the word (`running`, `done`,
    /// `failed`) too, so the projection [`ModalRow::text`] — what a test and a
    /// screen reader read — says the state without the colour.
    Status {
        /// The line, with the state's word in it.
        text: String,
        /// Which role it is drawn in.
        tone: Tone,
    },
    /// A **marker** with no height: the rows after it are the panel's **pinned
    /// footer**. The rows before it scroll; the footer is always
    /// drawn at the panel's bottom, so a dialog's answer buttons cannot be
    /// scrolled off a short window.
    Pin,
    /// An **info bar**: a full-width strip with a tone colour, an icon cell and
    /// a wrapped sentence, for a notice that belongs to the whole panel.
    InfoBar {
        /// The role it is drawn in.
        tone: Tone,
        /// The sentence.
        text: String,
    },
    /// An **expander**: a 48 px header with a chevron, a title and a one-line
    /// summary; open, it shows its `rows` indented below it.
    Expander {
        /// Names the expander for the caller.
        key: String,
        /// The header's title.
        title: String,
        /// The one-line summary shown at the header's right.
        summary: String,
        /// Whether the rows are shown.
        open: bool,
        /// The rows inside.
        rows: Vec<ModalRow>,
    },
    /// A **navigation list**: a column of 36 px items, the selected one with
    /// the accent bar. It stands at the left of a manager's body.
    Nav {
        /// The items' labels.
        items: Vec<String>,
        /// The selected item.
        selected: usize,
    },
    /// A **step indicator** for a wizard: numbered dots joined by a line, the
    /// current one filled, with each step's label below it.
    Steps {
        /// The steps' labels, in order.
        labels: Vec<String>,
        /// The current step.
        current: usize,
    },
}

/// The colour a [`ModalRow::Status`] line is drawn in — a theme **role**.
///
/// The three coloured tones are audited at **text** level on the panel's own
/// `surface-1` in every theme (`emuterra_session::themes::PAIRS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The panel's ordinary body colour — "not done" carries no colour.
    Plain,
    /// `warning` — something is happening.
    Warning,
    /// `success` — done.
    Success,
    /// `danger` — failed.
    Error,
    /// `accent` — worth noticing, and not a state (a table cell's badge).
    Accent,
}

impl Tone {
    /// The marker that starts a run of this tone inside a table cell.
    fn run_mark(self) -> char {
        char::from_u32(RUN_MARK_BASE + self as u32).unwrap_or('\u{E010}')
    }
}

/// The first of the private-use characters that mark a run's tone.
const RUN_MARK_BASE: u32 = 0xE010;
/// The tones a run can have, in the order of their markers.
const RUN_TONES: [Tone; 5] = [
    Tone::Plain,
    Tone::Warning,
    Tone::Success,
    Tone::Error,
    Tone::Accent,
];

/// A piece of a table cell in `tone`: put several one after another to make a
/// cell whose parts have their own colours.
///
/// A cell stays **one string** (the table's label is cells joined with
/// [`CELL_SEPARATOR`]), so the width, the focus text and the accessible name
/// all keep working; a **private-use marker** starts each run, and
/// [`cell_runs`] / [`plain_cell`] read it back. Colour is never the only
/// signal: the run's words are always there.
pub fn tone_run(text: &str, tone: Tone) -> String {
    format!("{}{text}", tone.run_mark())
}

/// The runs of a cell, in order; text before any marker is [`Tone::Plain`].
pub fn cell_runs(cell: &str) -> Vec<(Tone, String)> {
    let mut runs: Vec<(Tone, String)> = Vec::new();
    let mut tone = Tone::Plain;
    let mut current = String::new();
    for c in cell.chars() {
        let marked = (c as u32)
            .checked_sub(RUN_MARK_BASE)
            .and_then(|i| RUN_TONES.get(i as usize));
        match marked {
            Some(next) => {
                if !current.is_empty() {
                    runs.push((tone, std::mem::take(&mut current)));
                }
                tone = *next;
            }
            None => current.push(c),
        }
    }
    if !current.is_empty() {
        runs.push((tone, current));
    }
    runs
}

/// The cell's words without the run markers: what is measured, read aloud and
/// shown in a plain line.
pub fn plain_cell(cell: &str) -> String {
    cell.chars()
        .filter(|c| (*c as u32).wrapping_sub(RUN_MARK_BASE) >= RUN_TONES.len() as u32)
        .collect()
}

impl ModalRow {
    /// A row that offers a **fixed list** of values.
    ///
    /// ## Why the default is refused rather than corrected
    ///
    /// Because a select whose default is not one of its options has **no**
    /// default: the panel would start on the first option whatever the caller
    /// asked for, and a settings form whose "current" value is not the value
    /// in the file is a form that writes a change nobody made. The error
    /// names the value that was refused **and** the values that are there, so
    /// the caller can fix it without reading the panel's source.
    ///
    /// The empty list is refused for the same reason: there is nothing to
    /// choose and nothing to submit.
    // Builds a select row; fails if the options are empty or the default is not among them.
    pub fn select(
        key: &str,
        label: &str,
        options: Vec<SelectOption>,
        default: &str,
    ) -> Result<ModalRow, SelectError> {
        if options.is_empty() {
            return Err(SelectError::NoOptions {
                key: key.to_string(),
            });
        }
        let selected = options
            .iter()
            .position(|o| o.value == default)
            .ok_or_else(|| {
                let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
                SelectError::DefaultNotAnOption {
                    key: key.to_string(),
                    default: default.to_string(),
                    options: values.join(", "),
                }
            })?;
        Ok(ModalRow::Select {
            key: key.to_string(),
            label: label.to_string(),
            options,
            selected,
        })
    }

    /// A **list** of items, of which one is chosen.
    ///
    /// ## The default is the schema's
    ///
    /// How many items a list shows at once is `ui.dialog_list_rows`, and its default
    /// lives in [`emuterra_session::defaults`]. The number is **read from there**
    /// and not written here, so a change of the default changes the row with it.
    ///
    /// A caller that wants a different number — the window, with the person's own
    /// setting — uses [`ModalRow::list_with_rows`].
    pub fn list(key: &str, items: Vec<ListItem>) -> ModalRow {
        ModalRow::list_with_rows(key, items, default_list_rows())
    }

    /// A list that shows `rows` items at once.
    ///
    /// The number is **the row's own**, and not a panel-wide setting the painter
    /// reads: the painter and the panel must agree about how many items are on the
    /// screen, and one number they both hold is the only way they can.
    pub fn list_with_rows(key: &str, items: Vec<ListItem>, rows: usize) -> ModalRow {
        ModalRow::list_with_empty_and_rows(key, items, rows, "")
    }

    /// A list that says **its own** sentence when it has no items.
    ///
    /// The sentence is the list's row of `crate::empty_states`, and it is a
    /// **parameter** so that one list cannot inherit another's sentence by
    /// accident: the only way to have one is to pass it.
    pub fn list_with_empty(key: &str, items: Vec<ListItem>, empty: impl Into<String>) -> ModalRow {
        ModalRow::list_with_empty_and_rows(key, items, default_list_rows(), empty)
    }

    /// The one constructor both public forms use.
    pub fn list_with_empty_and_rows(
        key: &str,
        items: Vec<ListItem>,
        rows: usize,
        empty: impl Into<String>,
    ) -> ModalRow {
        ModalRow::List {
            key: key.to_string(),
            items,
            selected: 0,
            scroll: 0,
            // **Never zero**, and never capped by the item count (B6): a short
            // checklist shows at least the configured rows' height, not a slit.
            visible: rows.max(1),
            empty: empty.into(),
        }
    }

    /// How many **lines** this row occupies in a panel.
    ///
    /// ## Why a row can be more than one line
    ///
    /// Because a list draws one item per line ([`ModalRow::List`]), and the panel's
    /// geometry has to know how tall each row is — otherwise the rows after a list
    /// would be drawn over it. Every other row is one line, and this is the one
    /// function that says so.
    ///
    /// A list of **no** items is one line — the empty sentence's — and a list of
    /// three items is three lines, not eight: the row is as tall as what it has to
    /// show.
    ///
    /// ## Why this cannot answer for a row that **wraps**
    ///
    /// Because a wrapped row is as tall as its text needs, and the text needs a
    /// **width** to be wrapped at — and the row type knows its own text and not the
    /// panel it is in. The panel's geometry asks [`crate::chrome::modal_row_lines`]
    /// instead, and the painter and the scroll ask it through the same function, so
    /// a row cannot be counted at one height and drawn at another.
    pub fn lines(&self) -> usize {
        match self {
            ModalRow::List { items, visible, .. } => (*visible).min(items.len()).max(1),
            ModalRow::Group(_) => 2,
            ModalRow::Pin => 0,
            // A nav list is one line per item; steps are a dot line and a label line.
            ModalRow::Nav { items, .. } => items.len().max(1),
            ModalRow::Steps { .. } => 2,
            _ => 1,
        }
    }

    /// This row as the plain text a reader would see.
    ///
    /// ## Why a projection and not a `Display`
    ///
    /// Because the two questions are different. The painter draws the row (a heading is
    /// `UiStrong`, an input is a `Field` with a caret), and anything that wants to *say*
    /// the panel — the tests, a copy-to-clipboard, a status line — wants the string. A
    /// `Display` on a type whose variants carry three different payloads tends to grow a
    /// second, disagreeing notion of what an input looks like, and this is that second
    /// notion, written once.
    ///
    /// An `Input` is its **value**, not its label: the label says what the setting is
    /// called and the value is what is in the field now, which is the half a person
    /// copying a panel's contents wants.
    pub fn text(&self) -> String {
        match self {
            ModalRow::Heading(t) | ModalRow::Group(t) | ModalRow::Text(t) | ModalRow::Code(t) => {
                t.clone()
            }
            ModalRow::Help(t) | ModalRow::Nested(t) => t.clone(),
            ModalRow::Detail(t) => plain_cell(t),
            ModalRow::Disclosure { label, .. } => label.clone(),
            ModalRow::InfoBar { text, .. } => text.clone(),
            ModalRow::Expander { title, summary, .. } => format!("{title}: {summary}"),
            ModalRow::Nav { items, .. } => items.join(" \u{b7} "),
            ModalRow::Steps { labels, .. } => labels.join(" \u{b7} "),
            // A **labelled** row reads as the pair it is — the label and the
            // value — for the same reason an input's projection is *its value*:
            // a reader wants to know what the panel **says**.
            ModalRow::Labelled { label, value } => {
                if label.is_empty() {
                    value.clone()
                } else {
                    format!("{label}: {value}")
                }
            }
            ModalRow::ColumnHeader(t) => plain_cell(t).replace(CELL_SEPARATOR, "  "),
            ModalRow::Status { text, .. } => text.clone(),
            ModalRow::Pin => String::new(),
            // **`display()` and not `value()`**, and this is the whole reason a masked
            // field is safe: `ModalRow::text` is what `TerminalApp::modal_lines` is built
            // from, what a test asserts on and what anything that *says* a panel reads.
            // A projection built from the value would print a password into a status line
            // the moment somebody added one.
            ModalRow::Input { label, field, .. } if label.is_empty() => field.display(),
            ModalRow::Input { label, field, .. } => format!("{label}: {}", field.display()),
            ModalRow::Tags {
                label, tags, input, ..
            } => {
                let mut values = tags.clone();
                if !input.value().is_empty() {
                    values.push(input.display());
                }
                format!("{label}: {}", values.join(", "))
            }
            // A **select** says the **label** of the option that is chosen, because
            // this projection is for a reader — the same reason an input's
            // projection is its value and not its label. The **value** is what
            // [`Modal::submit`] reports, and the two are different things; see
            // [`SelectOption`].
            ModalRow::Select {
                label,
                options,
                selected,
                ..
            } => {
                let text = options
                    .get(*selected)
                    .map(SelectOption::display)
                    .unwrap_or_default();
                if label.is_empty() {
                    text.to_string()
                } else {
                    format!("{label}: {text}")
                }
            }
            // A **list** says the **chosen** item, for the same reason a select says
            // the chosen option: this projection is for a reader, and what a reader
            // wants to know about a list is which of its items is the one.
            //
            // An **empty** list says the empty sentence — a blank line in a status
            // strip reads as a panel that failed to draw, and the sentence is the
            // one place that says it.
            ModalRow::List {
                items,
                selected,
                empty,
                ..
            } => {
                let Some(item) = items.get(*selected) else {
                    return empty.clone();
                };
                if item.detail.is_empty() {
                    item.label.clone()
                } else {
                    format!("{} — {}", item.label, item.detail)
                }
            }
            ModalRow::ChoiceColumn {
                label, selected, ..
            } if label.is_empty() => selected.to_string(),
            ModalRow::ChoiceColumn {
                label, selected, ..
            } => {
                format!("{}: {selected}", label.replace(CELL_SEPARATOR, "  "))
            }
            ModalRow::GroupAction { heading, label, .. } => format!("{heading} · {label}"),
            ModalRow::Choice {
                label, selected, ..
            } if label.is_empty() => selected.to_string(),
            ModalRow::Choice {
                label, selected, ..
            } => format!(
                "{}: {selected}",
                plain_cell(label).replace(CELL_SEPARATOR, "  ")
            ),
            // **The tabs in one line**, as a strip reads: the names and the one
            // separator — the same joined strip the window's own modal lines have
            // shown since the sheets existed. There is no marker for the active one,
            // because what a reader wants to know about a strip is what the tabs
            // **are**; which one is up is geometry, and the window-level tests
            // read it from the model.
            ModalRow::Tabs { labels, .. } => labels.join(" \u{b7} "),
            // A **link** reads as the place it names: the destination is the
            // model's business, and the person is told where they would go.
            ModalRow::Link { label, .. } => label.clone(),
            // **Labels, not keys**, for the reason `ModalRow::text` is a projection for a
            // reader: "what does this dialog offer" is answered by what it says, and the
            // keys are the caller's business.
            //
            // The **selected** one is wrapped in brackets, so the projection says which is
            // the default without a second field to keep in step - the same reason a
            // folder's host count is not stored in its label (`chrome.rs`).
            ModalRow::Buttons { buttons, selected } => buttons
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if i == *selected {
                        format!("[{}]", b.label)
                    } else {
                        b.label.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join("   "),
            // **The hidden text, always.** The value is never in a projection: this
            // function is what a test reads, what a status line says and what a
            // copy-to-clipboard would take, and a password in any of them is a
            // password in a file somebody keeps.
            ModalRow::Secret { label, hidden, .. } if label.is_empty() => hidden.clone(),
            ModalRow::Secret { label, hidden, .. } => format!("{label}: {hidden}"),
        }
    }

    /// Whether [`Modal::move_focus`] may land here.
    ///
    /// Headings and text are skipped. A focus that lands on a heading looks
    /// like the panel is broken: the caret blinks against a word, and typing
    /// does nothing.
    ///
    /// **Public** because the window's hit map asks the same question — a row
    /// that cannot take the focus is not a target, and a target for a row that
    /// cannot be focused is a click that does nothing.
    pub fn focusable(&self) -> bool {
        matches!(
            self,
            ModalRow::Input { .. }
                | ModalRow::Tags { .. }
                | ModalRow::Select { .. }
                | ModalRow::List { .. }
                | ModalRow::Choice { .. }
                | ModalRow::ChoiceColumn { .. }
                | ModalRow::GroupAction { .. }
                | ModalRow::Tabs { .. }
                | ModalRow::Link { .. }
                | ModalRow::Disclosure { .. }
                | ModalRow::Expander { .. }
                | ModalRow::Buttons { .. }
        )
    }

    /// Whether the keyboard may **stop** here: every [`Self::focusable`] row and the
    /// navigation list.
    ///
    /// The list is not [`Self::focusable`] — a panel's first focus is its first
    /// *control*, and the list is not a target of the generic row hit — but `Tab` and the
    /// arrows reach it, and `Up`, `Down`, `Home` and `End` move its selection.
    pub fn takes_focus(&self) -> bool {
        self.focusable() || matches!(self, ModalRow::Nav { .. })
    }
}

/// What a key did to the panel.
///
/// **No longer `Copy`**, and that is the price of [`ModalOutcome::Chosen`]: a variant
/// that carries the button's key carries a `String`, and a button that is a `&'static str`
/// would be a lifetime on a type the window stores in a queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalOutcome {
    /// Nothing structural happened; the key went to the focused row.
    Keep,
    /// The panel is finished and should go away.
    Close,
    /// The values are wanted. Only a panel **with** a value row can produce
    /// this — see `a_modal_with_no_input_row_cannot_be_submitted`.
    ///
    /// A **select** is a value row: a settings section of booleans and
    /// enumerations has no text field at all, and `Enter` on it has to apply
    /// the values.
    Submit,
    /// `Enter` on a [`ModalRow::Buttons`] row: this button was pressed, and its **key**.
    ///
    /// A key and not an index, for the reason [`ModalButton::key`] is one: the panel is
    /// rebuilt between the press and the answer whenever the answer is a form,
    /// and "the third button of the panel that used to be open" is not an answer.
    Chosen(String),
}

/// What a list row's answer is: **which list**, and **which item**.
///
/// ## Why this is a value and not two strings
///
/// Because the pair is one fact — the activation of *this* item of *that* list —
/// and two strings are two facts that can be crossed: a key of one list with the
/// index of another is an answer nobody can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListActivation {
    /// The list's own key — which list was activated.
    pub key: String,
    /// Which item, by its index in the list.
    pub index: usize,
}

/// The **open list** of a `Select` row.
///
/// The list is the window's **one** list ([`crate::chrome::Dropdown`]) — the
/// same one the Settings page's choices open — and this is the panel's own
/// state of it: which row's list is open, which option is highlighted and how
/// far the list is scrolled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectPopup {
    /// The row whose list is open — the row's index in the **panel's** rows.
    pub row: usize,
    /// The list's own state.
    pub list: crate::chrome::Dropdown,
}

/// The rows of one [`ModalRow::Expander`], kept by the panel.
///
/// An open expander's rows stand in the panel's own row list, right after its
/// header, so they are focused, edited, painted and hit like any other row. A closed
/// one holds them here, edits included.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpanderRows {
    /// The expander's key.
    key: String,
    /// The rows while the expander is closed.
    stored: Vec<ModalRow>,
    /// How many rows follow the header in the panel while it is open; `0` when closed.
    live: usize,
}

/// A panel over the grid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Modal {
    pub title: String,
    pub rows: Vec<ModalRow>,
    /// Which row has the keyboard. Clamped into `rows` by every mutator.
    pub focus: usize,
    /// What this panel is for. [`Modal::new`] gives every panel [`ModalPurpose::Info`].
    pub purpose: ModalPurpose,
    /// An explicit identity of this popup for the remembered help and
    /// disclosure state, or `None` to use the purpose's own.
    ///
    /// Every panel built without a `with_purpose` is `Info`, and `Info` is one
    /// kind: collapsing the disclosure in *Rename* would then also collapse it
    /// in *Sync* and *Keygen*. A panel with its own name here keeps its own
    /// memory. Read it through [`Modal::help_kind`].
    pub help_kind_override: Option<&'static str>,
    /// The list item that was **activated**, waiting for the window to queue it.
    ///
    /// ## Why the panel holds it and not the outcome
    ///
    /// Because `ModalOutcome` is matched **exhaustively** by the window
    /// (`app.rs`), and a new variant there is a change in another file.
    /// The activation is therefore a **fact about the panel**: it happened,
    /// it is here, and the window turns it into
    /// [`ModalResult::Activated`] when it is wired.
    ///
    /// The panel holds **one** activation: a second `Enter` on the same item is the
    /// same answer, not a second one.
    activated: Option<ListActivation>,
    /// Whether the keyboard is on the panel's **close control** (the X in the title bar).
    /// It is a `Tab` stop of its own after the last control, so a keyboard can close any
    /// panel through the same stop a pointer closes it with.
    close_focused: bool,
    /// When a Tags row is active, the focused chip's remove control.
    tag_remove_focus: Option<(usize, usize)>,
    /// The rows of the panel's expanders, by key.
    expanders: Vec<ExpanderRows>,
    /// Whether the panel has a close control to stop on. `true` for a window's panels; a
    /// **page** (the form page) has no X and turns it off.
    close_stop: bool,
    /// The **open list** of a `Select` row — the shared drop-down, when one is
    /// open.
    ///
    /// `None` is the ordinary state, and it is also the state a panel is in
    /// when its select row has no room for a list: the list is the way a
    /// select is operated, and a panel that cannot show one keeps the
    /// stepper.
    pub select_popup: Option<SelectPopup>,
    /// A short status line for the footer's left, right of the help toggle
    /// and before the buttons: progress, a validation hint, the host being asked
    /// about. `None` is the ordinary state; a scroll note, when the panel has one,
    /// stands in the same place and wins.
    pub footer_status: Option<String>,
    /// The row lists of **every** section of a panel with a navigation list (the
    /// shown one included), kept only so the window can be sized for the tallest
    /// section and never resized when the person switches sections. Empty for
    /// every other panel, and stripped from the snapshots after the first.
    pub measure_sections: Vec<Vec<ModalRow>>,
    /// Input row and anchor while a left-button text selection is being dragged.
    pointer_field_drag: Option<(usize, usize)>,
    /// The last click on an input row, used for word and whole-field selection.
    ///
    /// The window's **one** click streak: a panel's input, the Settings page's
    /// fields, the quick-connect row and the path fields all count their clicks
    /// the same way.
    pointer_field_click: crate::field::ClickStreak<usize>,
    /// The widths a person dragged a table's column separators to, in pixels
    /// (`0` = the column's natural width). Empty for every panel with no table.
    ///
    /// Part of the panel and not a process global: a dialog window's table
    /// widths belong to its own snapshot, so two windows cannot share them and
    /// a drag is a change the snapshot carries.
    pub column_widths: Vec<u32>,
    /// The width a person dragged a table dialog's own edge to, in pixels
    /// (`None` = its natural width). The in-window sheet's table dialogs only.
    pub table_width: Option<u32>,
    /// How each table column gives way (B5): fixed facts, comment at the end,
    /// fingerprint in the middle. Empty keeps the default table layout.
    pub table_columns: Vec<ColumnSqueeze>,
    /// The minimum body height in rows for a checklist/list panel (B6), or 0.
    pub min_rows: usize,
    /// The window may be resized although nothing that grows is shown **now**:
    /// the table is still being read, or an earlier step of the window had one.
    pub keeps_resizable: bool,
    /// Whether the person has **chosen** a row of a list (moved its selection
    /// or clicked one) since the panel was built.
    ///
    /// ## Why the panel remembers it
    ///
    /// A picker whose action waits for a row (`Move to window…`,
    /// `Split to a bookmark…`) keeps its primary **disabled** until one is
    /// chosen, and says why in the footer's status. A list always has a
    /// *selected* item — the panel opens with the first one highlighted — so
    /// "has a selection" is not "has a choice": the flag is what tells the two
    /// apart. It is set by [`Modal::list_move`], [`Modal::list_page`],
    /// [`Modal::list_home`], [`Modal::list_end`] and [`Modal::list_click`],
    /// and **not** by [`Modal::list_scroll_to`] (looking at a list is not
    /// choosing a row).
    pub list_touched: bool,
}

/// One place `Tab` can stop: a control, in visual order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// A focusable row that is one control (a field, a check box, a link, a list...).
    Row(usize),
    /// One button of a buttons row: `(row, button)`.
    Button(usize, usize),
    /// The remove control of one tag chip: `(row, tag)`.
    TagRemove(usize, usize),
    /// The close control in the title bar.
    Close,
}

impl Modal {
    /// A panel whose focus starts on the **first focusable** row.
    ///
    /// Not on row 0: in the read-only panels, row 0 is a heading, and
    /// a caret on a heading is the thing [`ModalRow::focusable`] exists to
    /// prevent.
    ///
    /// ## Why a heading that **repeats the title** is not kept
    ///
    /// The heading is **dropped** and not painted over: the row is gone, so
    /// the body starts with the first row that says something, and the panel
    /// is one line shorter.
    ///
    /// The rule is the **same string** and not "the same words": a heading
    /// that says the title in a few more words says something else, and the
    /// panels whose heading carries a name of its own keep it.
    pub fn new(title: impl Into<String>, rows: Vec<ModalRow>) -> Self {
        Self::new_with_first_row(title, rows, FirstRowKind::Intro)
    }

    /// The panel whose **first line** has a **stated** kind.
    ///
    /// ## Why the kind is stated and not counted
    ///
    /// If *"sentence-style intro lines become ONE muted line"* is
    /// applied by the **length** of the sentence, the constructor cannot
    /// tell an **intro** line from a **question**: a question of 56 characters
    /// became a muted line and a question of 55 did not, and the answer
    /// changed with the language and with the file name in the sentence.
    ///
    /// A question that the help toggle can hide is a bare button pair about
    /// nothing, and the line that names the **subject** of a question — the
    /// dragged file, the recording that is saved — is the one line the person
    /// has to read. So the builder says which it is and the constructor
    /// believes it.
    ///
    /// The kind is about the **first line after the dropped heading**: the
    /// heading that repeats the title is gone, and the row that
    /// takes its place is the panel's first line.
    pub fn new_with_first_row(
        title: impl Into<String>,
        rows: Vec<ModalRow>,
        first: FirstRowKind,
    ) -> Self {
        Self::new_with_first_row_groups(title, rows, first, false)
    }

    /// A panel that keeps every [`ModalRow::Group`] it is given, even one that
    /// names a section with a single control (the macro step editor's *Selected
    /// step*, a wait with no content or a text step with no delay).
    pub fn new_keep_groups(title: impl Into<String>, rows: Vec<ModalRow>) -> Self {
        Self::new_with_first_row_groups(title, rows, FirstRowKind::Intro, true)
    }

    fn new_with_first_row_groups(
        title: impl Into<String>,
        rows: Vec<ModalRow>,
        first: FirstRowKind,
        keep_groups: bool,
    ) -> Self {
        let title = title.into();
        let mut rows = rows;
        if let Some(ModalRow::Heading(heading)) = rows.first() {
            if heading.trim().eq_ignore_ascii_case(title.trim()) {
                rows.remove(0);
            }
        }
        let intro = first == FirstRowKind::Intro;
        if let Some(text) = rows.first().and_then(|row| match row {
            ModalRow::Text(text) if intro && text.chars().count() >= INTRO_LINE_CHARS => {
                Some(text.clone())
            }
            _ => None,
        }) {
            rows[0] = ModalRow::Help(text);
        }
        let mut index = 0;
        while index < rows.len() {
            let starts_step = |row: &ModalRow| {
                matches!(row, ModalRow::Text(text)
                if text.trim_start().chars().next().is_some_and(|ch| ch.is_ascii_digit())
                    && text.trim_start().chars().nth(1) == Some('.'))
            };
            if !starts_step(&rows[index]) {
                index += 1;
                continue;
            }
            let start = index;
            while index < rows.len() && starts_step(&rows[index]) {
                index += 1;
            }
            if index - start >= 2 {
                let content = rows
                    .drain(start..index)
                    .map(|row| match row {
                        ModalRow::Text(text) => text,
                        _ => unreachable!("the step predicate selects text rows"),
                    })
                    .collect();
                rows.insert(
                    start,
                    ModalRow::Disclosure {
                        key: "steps".to_string(),
                        label: emuterra_session::tr!("popup.steps-disclosure"),
                        content,
                        expanded: false,
                    },
                );
                index = start + 1;
            }
        }
        // A group title helps only when it names a group of controls. Single
        // controls and read-only blocks read more clearly without a section label.
        if !keep_groups {
            let mut index = 0;
            while index < rows.len() {
                if !matches!(rows[index], ModalRow::Group(_)) {
                    index += 1;
                    continue;
                }
                let end = rows[index + 1..]
                    .iter()
                    .position(|row| matches!(row, ModalRow::Group(_)))
                    .map_or(rows.len(), |offset| index + 1 + offset);
                let controls = rows[index + 1..end]
                    .iter()
                    .enumerate()
                    .filter(|(offset, row)| {
                        // A read-only pair is a field of the section too.
                        (row.focusable() || matches!(row, ModalRow::Labelled { .. }))
                            && !(end == rows.len()
                                && index + 1 + *offset == rows.len() - 1
                                && matches!(row, ModalRow::Buttons { .. }))
                    })
                    .count();
                // A multi-line field (the Edit session's note) keeps its section header: it
                // has no label of its own, so the header is what names it.
                let names_a_note = rows[index + 1..end].iter().any(
                    |row| matches!(row, ModalRow::Input { field, .. } if field.is_multiline()),
                );
                if controls < 2 && !names_a_note {
                    rows.remove(index);
                } else {
                    index = end;
                }
            }
        }
        let expanders = Self::lift_expander_rows(&mut rows);
        let first = rows.iter().position(|r| r.focusable()).unwrap_or(0);
        Modal {
            title,
            rows,
            expanders,
            focus: first,
            purpose: ModalPurpose::Info,
            help_kind_override: None,
            activated: None,
            close_focused: false,
            tag_remove_focus: None,
            close_stop: true,
            select_popup: None,
            footer_status: None,
            measure_sections: Vec::new(),
            pointer_field_drag: None,
            pointer_field_click: crate::field::ClickStreak::default(),
            column_widths: Vec::new(),
            table_width: None,
            table_columns: Vec::new(),
            min_rows: 0,
            keeps_resizable: false,
            list_touched: false,
        }
    }

    /// Moves every expander's rows out of the header: an open one's stand after it in
    /// `rows`, a closed one's are stored.
    fn lift_expander_rows(rows: &mut Vec<ModalRow>) -> Vec<ExpanderRows> {
        let mut out = Vec::new();
        let mut index = 0;
        while index < rows.len() {
            if let ModalRow::Expander {
                key,
                open,
                rows: inner,
                ..
            } = &mut rows[index]
            {
                if !inner.is_empty() {
                    let children: Vec<ModalRow> = std::mem::take(inner)
                        .into_iter()
                        .map(|child| match child {
                            ModalRow::Text(text) => ModalRow::Nested(text),
                            other => other,
                        })
                        .collect();
                    let (key, open) = (key.clone(), *open);
                    if open {
                        let live = children.len();
                        rows.splice(index + 1..index + 1, children);
                        out.push(ExpanderRows {
                            key,
                            stored: Vec::new(),
                            live,
                        });
                        index += live;
                    } else {
                        out.push(ExpanderRows {
                            key,
                            stored: children,
                            live: 0,
                        });
                    }
                }
            }
            index += 1;
        }
        out
    }

    /// Opens or closes the focused expander from the keyboard. In a **prompt** the
    /// header that is closed again hands the keyboard back to the foot, so the next
    /// `Enter` is the prompt's default answer (the details are a look, not the
    /// decision); in every other panel the keyboard stays on the header.
    fn toggle_expander_by_key(&mut self) {
        let row = self.focus;
        self.toggle_expander(row);
        let closed = matches!(
            self.rows.get(row),
            Some(ModalRow::Expander { open: false, .. })
        );
        if closed && matches!(self.purpose, ModalPurpose::Prompt(_)) {
            if let Some(foot) = self
                .rows
                .iter()
                .rposition(|r| matches!(r, ModalRow::Buttons { .. }))
            {
                self.focus = foot;
            }
        }
    }

    /// Opens or closes the expander at `row`, bringing its rows into the panel or taking
    /// them out (with their edits). `false` when the row is not an expander.
    pub fn toggle_expander(&mut self, row: usize) -> bool {
        let Some(ModalRow::Expander { key, open, .. }) = self.rows.get_mut(row) else {
            return false;
        };
        *open = !*open;
        let (key, now_open) = (key.clone(), *open);
        let Some(entry) = self.expanders.iter_mut().find(|e| e.key == key) else {
            return true;
        };
        if now_open {
            let children = std::mem::take(&mut entry.stored);
            entry.live = children.len();
            self.rows.splice(row + 1..row + 1, children);
            if self.focus > row {
                self.focus += entry.live;
            }
        } else {
            let end = (row + 1 + entry.live).min(self.rows.len());
            entry.stored = self.rows.drain(row + 1..end).collect();
            if self.focus > row {
                self.focus = self
                    .focus
                    .saturating_sub(entry.live)
                    .max(row)
                    .min(self.rows.len().saturating_sub(1));
            }
            entry.live = 0;
        }
        self.tag_remove_focus = None;
        self.select_popup = None;
        true
    }

    /// Replaces this panel's rows (and its expanders' rows) with those of `rebuilt`,
    /// keeping the focus where it is, clamped into the new rows.
    pub fn adopt_rows(&mut self, rebuilt: Modal) {
        let focus = self.focus;
        self.rows = rebuilt.rows;
        self.expanders = rebuilt.expanders;
        self.focus = focus.min(self.rows.len().saturating_sub(1));
        self.tag_remove_focus = None;
        self.select_popup = None;
    }

    /// This panel's [`ModalPurpose`], as a builder.
    ///
    /// **Beside `with_focus` and not inside `new`** for the reason the rest of the window
    /// is built this way: the constructor answers "what is a panel" and the purpose is a
    /// property of *this* panel, and a constructor that took it would give every read-only
    /// panel a `Prompt(u64)` argument nobody has an id for.
    pub fn with_purpose(mut self, purpose: ModalPurpose) -> Self {
        self.purpose = purpose;
        self
    }

    /// The same panel with its **own** help / disclosure memory: the
    /// name is the popup kind the person's "hide help" and "collapse" choices
    /// are stored under, so it must be unique to this popup.
    /// Sets how each table column gives way (B5).
    pub fn with_table_columns(mut self, columns: Vec<ColumnSqueeze>) -> Self {
        self.table_columns = columns;
        self
    }

    /// Sets the minimum body height in rows for a checklist/list panel (B6).
    pub fn with_min_rows(mut self, rows: usize) -> Self {
        self.min_rows = rows;
        self
    }

    pub fn with_help_kind(mut self, kind: &'static str) -> Self {
        self.help_kind_override = Some(kind);
        self
    }

    /// Whether the panel's window may be resized.
    ///
    /// **Only where more room helps**: a table, a list or a multi-line field.
    /// A kind that *allows* a resize is not a reason — a window with nothing
    /// that grows gets no maximise button and opens at its natural size.
    /// A window whose table is not on the screen at this moment counts too
    /// ([`Modal::keeps_resizable`]).
    pub fn is_resizable(&self) -> bool {
        self.keeps_resizable || self.has_growing_row()
    }

    /// Whether a row can use more room: a table, a list or a multi-line field.
    ///
    /// The **other sections** of a panel with a navigation list count too: the
    /// *Edit session* window shows one section at a time, and the *Note*
    /// section's multi-line field is a reason the window may be resized even
    /// while another section is shown.
    pub fn has_growing_row(&self) -> bool {
        let grows = |row: &ModalRow| match row {
            ModalRow::List { .. } | ModalRow::ColumnHeader(_) => true,
            // A one-line box does not need more room: only a box of
            // several rows can use a taller window.
            ModalRow::Input { field, .. } => field.is_multiline() && field.rows() > 1,
            _ => false,
        };
        self.rows.iter().any(grows)
            || self
                .measure_sections
                .iter()
                .any(|section| section.iter().any(grows))
    }

    /// The popup kind the remembered help and disclosure state is keyed on:
    /// the panel's own name when it has one, else its purpose's.
    pub fn help_kind(&self) -> &'static str {
        self.help_kind_override
            .unwrap_or_else(|| self.purpose.help_kind())
    }

    /// The kind of window this panel is, from its name when the size table lists it by
    /// name, else from its purpose; an `Info` panel that asks (two or more
    /// buttons) is a `Confirm`.
    pub fn kind(&self) -> PanelKind {
        if let Some(kind) = self.help_kind_override.and_then(kind_of_name) {
            return kind;
        }
        match self.purpose {
            ModalPurpose::Info => {
                if self.button_count() >= 2 {
                    PanelKind::Confirm
                } else {
                    PanelKind::Info
                }
            }
            ModalPurpose::Prompt(_) => PanelKind::Prompt,
            ModalPurpose::Editor
            | ModalPurpose::Host
            | ModalPurpose::Connect
            | ModalPurpose::Tunnels => PanelKind::Editor,
            ModalPurpose::TypedSshOffer
            | ModalPurpose::CloseConfirm
            | ModalPurpose::Destructive => PanelKind::Confirm,
            ModalPurpose::Manager | ModalPurpose::RemoteKeys => PanelKind::Manager,
            ModalPurpose::Rotate | ModalPurpose::Parallel | ModalPurpose::Updates => {
                PanelKind::Wizard
            }
            ModalPurpose::Preset | ModalPurpose::MoveToWindow => PanelKind::SmallForm,
        }
    }

    pub fn with_focus(mut self, i: usize) -> Self {
        self.focus = i.min(self.rows.len().saturating_sub(1));
        self
    }

    pub fn focused(&self) -> Option<&ModalRow> {
        self.rows.get(self.focus)
    }

    /// Whether any row can take the focus at all.
    ///
    /// ## Why the window asks this instead of looking at the rows
    ///
    /// Because `Up`/`Down` mean two different things in two kinds of panel: in a
    /// read-only one they **scroll**, and in a form they **move the caret** —
    /// a caret the panel has scrolled off its own visible page blinks against nothing. The
    /// window asks "is there something to type into" here and answers it with the same
    /// predicate [`ModalRow::focusable`] uses, so a new row kind cannot be focusable in
    /// the movement and not in the question.
    pub fn has_focusable(&self) -> bool {
        self.rows.iter().any(ModalRow::focusable)
    }

    /// What the painter borrows, so the painter does not need the fields.
    pub fn title_and_rows(&self) -> (&str, &[ModalRow]) {
        (&self.title, &self.rows)
    }

    /// The values of every input row, in order.
    ///
    /// A `Choice` contributes `"true"` / `"false"` so a caller has **one** thing
    /// to apply rather than two shapes to handle — a dialog that takes a
    /// checkbox differently from a text field is a dialog with a special case in
    /// the middle of its save.
    pub fn submit(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        // The rows of a **closed** expander are kept aside and still hold values.
        let closed = self.expanders.iter().flat_map(|e| e.stored.iter());
        for row in self.rows.iter().chain(closed) {
            match row {
                ModalRow::Input { key, field, .. } => {
                    out.push((key.clone(), field.value().to_string()))
                }
                ModalRow::Tags {
                    key, tags, input, ..
                } => {
                    let mut values = tags.clone();
                    if !input.value().trim().is_empty() {
                        values.push(input.value().trim().to_string());
                    }
                    out.push((key.clone(), values.join(",")));
                }
                ModalRow::Choice { key, selected, .. }
                | ModalRow::ChoiceColumn { key, selected, .. } => {
                    out.push((key.clone(), selected.to_string()))
                }
                // A **select** contributes the chosen option's **value**, never its
                // label: the value is what a settings file holds and what a command
                // line takes, and a label is text that may be reworded.
                ModalRow::Select {
                    key,
                    options,
                    selected,
                    ..
                } => {
                    if let Some(option) = options.get(*selected) {
                        out.push((key.clone(), option.value.clone()));
                    }
                }
                // A **buttons row contributes nothing**: a button is an answer, not a
                // value, and it arrives as `ModalOutcome::Chosen`. `Heading`, `Text` and
                // `Buttons` are all "no value of your own", which is why this is one arm
                // rather than three.
                //
                // A **secret row contributes nothing** either, and for a stronger
                // reason: a secret is not a value the caller types and it must not
                // become a `String` in a `ModalResult`, where a `Debug` would print
                // it. The panel that owns the secret reads it from the store when
                // the person asks for it.
                ModalRow::Secret { .. } => {}
                _ => {}
            }
        }
        out
    }

    /// Move the focus by `delta`, skipping rows that cannot take it, and stop at
    /// either end rather than wrapping.
    ///
    /// It stops rather than wraps because `Enter` submits: wrapping from the
    /// last field to the first would make a panel a form that submits when a
    /// person tabs past the end, which is the oldest way to lose a setting.
    ///
    /// ## A **list owns the arrows** while it has a focus
    ///
    /// `Up`/`Down`/`PageUp`/`PageDown` move the selection **inside** the list, and
    /// the focus does not move. So a focused list takes `delta` as a movement of
    /// its **selection** and leaves the focus where it is — and `Tab` is what
    /// leaves the list (see [`Modal::cycle_focus`]).
    ///
    /// ## A **row of buttons** owns them when there is nowhere else to go
    ///
    /// A panel whose **only** focusable row is a row of buttons — the AI
    /// panel's four actions, a question with one answer — has no other row for
    /// the arrows to move the focus to: the focus is already on the only row
    /// there is. A person who presses `Down` there means "the next action", and
    /// the platform's convention for a row of buttons is the arrows. A panel
    /// with **another** focusable row keeps the focus movement, so the row
    /// above the buttons is still one `Up` away.
    ///
    /// This is the **only** place the rule can live: the window calls this
    /// function for `Up`/`Down` and knows nothing about lists or buttons, so a
    /// rule kept anywhere else would be a second answer to "what does the arrow
    /// do".
    pub fn move_focus(&mut self, delta: isize) {
        self.close_focused = false;
        // A focused **navigation list** owns `Up` and `Down`: they move its selection
        // and stop at both ends; `Tab` is the way out.
        if let Some(ModalRow::Nav { items, selected }) = self.rows.get_mut(self.focus) {
            let last = items.len().saturating_sub(1);
            *selected = if delta < 0 {
                selected.saturating_sub(1)
            } else {
                (*selected + 1).min(last)
            };
            return;
        }
        if self.focused_list_row().is_some() {
            self.list_move(self.focus, delta);
            return;
        }
        if self.focused_buttons().is_some() && self.focusable_rows() == 1 {
            self.move_button(delta);
            return;
        }
        let n = self.rows.len();
        if n == 0 {
            self.focus = 0;
            return;
        }
        let mut i = self.focus as isize;
        for _ in 0..=n {
            i = (i + delta.signum()).clamp(0, n as isize - 1);
            if self.rows[i as usize].takes_focus() {
                self.focus = i as usize;
                return;
            }
            // At the end and still nothing focusable: stop rather than spin.
            if i == 0 || i == n as isize - 1 {
                self.focus = i.unsigned_abs();
                return;
            }
        }
        self.focus = i.unsigned_abs().min(n - 1);
    }

    /// The **buttons** of the focused row, when the focused row is a buttons row.
    ///
    /// `None` for every other row, and the answer is the panel's own: a row
    /// that is not a row of buttons has no buttons to move.
    fn focused_buttons(&self) -> Option<usize> {
        match self.rows.get(self.focus) {
            Some(ModalRow::Buttons { buttons, .. }) => Some(buttons.len()),
            _ => None,
        }
    }

    /// How many rows of the panel can hold the focus.
    ///
    /// It is the answer to "is there another row for the arrows to move to", and
    /// it is the **panel's** own: the painter and the key handler read the same
    /// rows.
    fn focusable_rows(&self) -> usize {
        self.rows.iter().filter(|row| row.focusable()).count()
    }

    /// Moves the **selected** button of the focused buttons row.
    ///
    /// The selection **stops at both ends**, for the reason [`Modal::move_focus`]
    /// stops: a default that depends on how many times a person pressed an
    /// arrow is a default nobody can predict, and `Enter` on the wrong button
    /// is a wrong answer and not a no-op.
    fn move_button(&mut self, delta: isize) {
        let Some(ModalRow::Buttons { buttons, selected }) = self.rows.get_mut(self.focus) else {
            return;
        };
        if buttons.is_empty() {
            return;
        }
        let last = buttons.len() - 1;
        *selected = (*selected as isize + delta).clamp(0, last as isize) as usize;
    }

    /// Move the focus to the next focusable row, **wrapping** around the panel.
    ///
    /// ## Why it wraps and [`Modal::move_focus`] does not
    ///
    /// Because they are two different keys: the arrows walk a form and stop at its
    /// ends (a form that wrapped would submit itself), while `Tab` walks the
    /// panel's controls and comes back to the first — a panel whose `Tab` stopped
    /// at the end would leave the last control unreachable.
    ///
    /// A **list** is focusable, so `Tab` leaves it — which is how a person gets
    /// out of a list that owns the arrows.
    pub fn cycle_focus(&mut self, delta: isize) -> bool {
        let stops = self.stops();
        let n = stops.len() as isize;
        if n == 0 {
            return false;
        }
        let step = if delta < 0 { -1 } else { 1 };
        // A focus that is on nothing focusable (a heading) starts from "before the first" going
        // forward and "after the last" going back.
        let at = self
            .current_stop()
            .and_then(|c| stops.iter().position(|s| *s == c))
            .map(|i| i as isize);
        let next = match at {
            Some(i) => (i + step).rem_euclid(n),
            None if step > 0 => 0,
            None => n - 1,
        };
        let stop = stops[next as usize];
        self.go_to(stop);
        true
    }

    /// Every place `Tab` stops, in visual order: each focusable row, **each button** of a
    /// buttons row, then the close control. Stepping over whole rows would mean that
    /// on the host-key dialog `Tab` never reaches "Trust and remember" or "Connect once".
    ///
    /// ## The **foot**'s stops are in the **paint order**
    ///
    /// A foot is painted in the **role order** — the ordinary buttons first, then the
    /// **Danger** one, then the **Primary** one — and the keyboard walks what is on the
    /// screen: `Tab` moves **left to right**, so the stop after *Cancel* is *Delete* and
    /// the one after that is the primary.
    ///
    /// The **numbers** are still the caller's own: `Stop::Button(i, j)` names the
    /// button at index `j` of the row's vector, so the **Enter default** and the
    /// **keys** do not move.
    pub fn stops(&self) -> Vec<Stop> {
        let mut out = Vec::new();
        for (i, row) in self.rows.iter().enumerate() {
            if !row.takes_focus() {
                continue;
            }
            match row {
                ModalRow::Tags { tags, .. } => {
                    out.push(Stop::Row(i));
                    out.extend((0..tags.len()).map(|j| Stop::TagRemove(i, j)));
                }
                ModalRow::Buttons { buttons, .. } if !buttons.is_empty() => {
                    // A **foot** is painted in the role order; every other
                    // row keeps the caller's own order.
                    let order = if row_is_foot(buttons, self.rows.len() == i + 1) {
                        button_paint_order(buttons)
                    } else {
                        (0..buttons.len()).collect()
                    };
                    out.extend(order.into_iter().map(|j| Stop::Button(i, j)));
                }
                _ => out.push(Stop::Row(i)),
            }
        }
        if self.close_stop {
            out.push(Stop::Close);
        }
        out
    }

    /// The stop the keyboard is on now.
    pub fn current_stop(&self) -> Option<Stop> {
        if self.close_focused {
            return Some(Stop::Close);
        }
        if let Some((row, tag)) = self.tag_remove_focus {
            if row == self.focus
                && matches!(self.rows.get(row), Some(ModalRow::Tags { tags, .. }) if tag < tags.len())
            {
                return Some(Stop::TagRemove(row, tag));
            }
        }
        match self.rows.get(self.focus)? {
            r if !r.takes_focus() => None,
            ModalRow::Buttons { buttons, selected } if !buttons.is_empty() => {
                Some(Stop::Button(self.focus, (*selected).min(buttons.len() - 1)))
            }
            _ => Some(Stop::Row(self.focus)),
        }
    }

    fn go_to(&mut self, stop: Stop) {
        match stop {
            Stop::Close => {
                self.close_focused = true;
                self.tag_remove_focus = None;
            }
            Stop::Row(i) => {
                self.close_focused = false;
                self.focus = i;
                self.tag_remove_focus = None;
            }
            Stop::Button(i, j) => {
                self.close_focused = false;
                self.focus = i;
                self.tag_remove_focus = None;
                if let Some(ModalRow::Buttons { selected, .. }) = self.rows.get_mut(i) {
                    *selected = j;
                }
            }
            Stop::TagRemove(i, j) => {
                self.close_focused = false;
                self.focus = i;
                self.tag_remove_focus = Some((i, j));
            }
        }
    }

    /// Whether the keyboard is on the close control.
    pub fn close_focused(&self) -> bool {
        self.close_focused
    }

    /// Puts the keyboard on the panel's close control — or takes it off.
    ///
    /// The **setter** is here for the panel that **rebuilds itself**: the
    /// *Host manager* is rebuilt around its filter on every keystroke, and a
    /// rebuild that dropped the close control's focus would send the keyboard
    /// back to the rows — so a `Tab` that had walked onto the `✕` would look
    /// like a `Tab` that does nothing.
    pub fn set_close_focused(&mut self, on: bool) {
        self.close_focused = on;
    }

    /// Turns the close control's `Tab` stop off (a page has no X) or on.
    pub fn set_close_stop(&mut self, on: bool) {
        self.close_stop = on;
        if !on {
            self.close_focused = false;
        }
    }

    /// A click on the row at `row`: put the keyboard on it, and act on it the
    /// way a click on a control acts.
    ///
    /// ## The three rules
    ///
    /// * **A row that cannot take the focus is not a target.** A heading and a
    ///   line of text are read, not pressed, and focusing one would put a
    ///   caret against a word.
    /// * **A `Choice` toggles.** The check box is the control, and a click on
    ///   a check box that only focuses it is a check box that needs a second
    ///   press — and the second press is a keypress, so the mouse would be the
    ///   slower way to do what the space bar does.
    /// * **An `Input` gets the caret where the pointer is.** `caret` is the
    ///   character index the click put the caret at, and the **window** is what
    ///   computes it — it is the window that knows the face and the size, and
    ///   the panel does not.
    ///
    /// `false` for a row that is not there and for a row that cannot take the
    /// focus; the panel is left exactly as it was.
    pub fn focus_row(&mut self, row: usize, caret: Option<usize>) -> bool {
        match self.rows.get(row) {
            Some(r) if r.takes_focus() => {}
            _ => return false,
        }
        self.focus = row;
        self.close_focused = false;
        self.tag_remove_focus = None;
        match self.rows.get_mut(row) {
            Some(ModalRow::Choice { selected, .. })
            | Some(ModalRow::ChoiceColumn { selected, .. }) => {
                *selected = !*selected;
            }
            Some(ModalRow::Input { field, .. }) => {
                if let Some(c) = caret {
                    field.set_caret(c);
                }
            }
            Some(ModalRow::Tags { input, .. }) => {
                if let Some(c) = caret {
                    input.set_caret(c);
                }
            }
            _ => {}
        }
        true
    }

    /// Starts a pointer gesture in a text row: drag, word, or full-field selection.
    ///
    /// The **one** gesture of the window: the click count is the shared
    /// [`crate::field::ClickStreak`] and the three gestures are the shared
    /// [`crate::field::press`], so a panel's input and a field in the Files page
    /// cannot answer "what does a double click do" two ways.
    pub fn field_pointer_press(
        &mut self,
        row: usize,
        caret: usize,
        x: f32,
        now: std::time::Instant,
        double_click_window: std::time::Duration,
    ) -> bool {
        let field = match self.rows.get_mut(row) {
            Some(ModalRow::Input { field, .. }) => field,
            Some(ModalRow::Tags { input, .. }) => input,
            _ => return false,
        };
        let count = self
            .pointer_field_click
            .count(row, x, now, double_click_window);
        let press = crate::field::press(field, caret, count);
        self.pointer_field_drag = match press {
            crate::field::Press::Caret(at) => Some((row, at)),
            _ => None,
        };
        true
    }

    /// The text field that has the keyboard: a value, or the entry of a tags row.
    pub(crate) fn focused_text_field_mut(&mut self) -> Option<&mut Field> {
        if self.close_focused || self.tag_remove_focus.is_some() {
            return None;
        }
        match self.rows.get_mut(self.focus) {
            Some(ModalRow::Input { field, .. }) => Some(field),
            Some(ModalRow::Tags { input, .. }) => Some(input),
            _ => None,
        }
    }

    /// Whether the focused row is a multi-line input.
    pub fn focused_is_multiline(&self) -> bool {
        matches!(self.rows.get(self.focus), Some(ModalRow::Input { field, .. }) if field.is_multiline())
    }

    /// Move the focused multi-line field's caret `delta` **wrapped** lines, measured with
    /// the window's own text widths. `false` when the focused row is not multi-line.
    pub fn multiline_move(
        &mut self,
        delta: isize,
        width_of: &dyn Fn(&str) -> f32,
        width: f32,
    ) -> bool {
        self.multiline_move_by(delta, false, width_of, width)
    }

    /// [`Modal::multiline_move`], extending the selection when `extend` is set.
    pub fn multiline_move_by(
        &mut self,
        delta: isize,
        extend: bool,
        width_of: &dyn Fn(&str) -> f32,
        width: f32,
    ) -> bool {
        match self.rows.get_mut(self.focus) {
            Some(ModalRow::Input { field, .. }) if field.is_multiline() => {
                field.move_line_by(delta, extend, width_of, width);
                true
            }
            _ => false,
        }
    }

    /// Extends the active field's selection during a mouse drag.
    pub fn field_pointer_drag(&mut self, row: usize, caret: usize) -> bool {
        let Some((drag_row, anchor)) = self.pointer_field_drag else {
            return false;
        };
        if row != drag_row {
            return false;
        }
        let field = match self.rows.get_mut(row) {
            Some(ModalRow::Input { field, .. }) => field,
            Some(ModalRow::Tags { input, .. }) => input,
            _ => return false,
        };
        field.select_range(anchor, caret);
        true
    }

    /// Ends a pointer field gesture and clears any stale click streak.
    pub fn field_pointer_release(&mut self) {
        self.pointer_field_drag = None;
    }

    /// The row currently held by a text-selection drag, if any.
    pub fn field_pointer_drag_row(&self) -> Option<usize> {
        self.pointer_field_drag.map(|(row, _)| row)
    }

    /// Whether a click **outside** the panel closes it.
    ///
    /// ## The rule
    ///
    /// A panel that only **shows** something closes when the click misses it;
    /// a panel that **asks** something does not, because the question is still
    /// asked and a person who clicked the wrong place meant to answer it.
    ///
    /// The test is the panel's own **content** and not its purpose alone: a
    /// panel with an input or a buttons row has something to answer with, and
    /// a panel with only text has nothing. The purpose is the second half of
    /// the test, because a `Prompt` is a question even when it has no field.
    ///
    /// ## Why this is the panel's rule and not the window's
    ///
    /// Because it is a fact about **what the panel is**, and the window is
    /// what asks. A window that decided it would have to know every row kind,
    /// and a new row kind would have to be added to two files to keep the
    /// promise.
    pub fn closes_on_outside_click(&self) -> bool {
        self.purpose == ModalPurpose::Info && !self.has_interactive_row()
    }

    /// Whether the panel holds a row a person can **act on**.
    ///
    /// The same predicate [`ModalRow::focusable`] uses, so a row kind that
    /// becomes focusable is interactive here without a second edit.
    pub fn has_interactive_row(&self) -> bool {
        self.rows.iter().any(ModalRow::focusable)
    }

    /// The row of the **focused** list, or `None` when the focus is not on a list.
    ///
    /// Public because the **window** needs it: `PageUp`/`PageDown` inside a list
    /// are the list's own keys, and the window is what tells the panel which row
    /// has them.
    pub fn focused_list_row(&self) -> Option<usize> {
        match self.rows.get(self.focus) {
            Some(ModalRow::List { .. }) => Some(self.focus),
            _ => None,
        }
    }

    /// Move the selection of the list in `row` by `delta` items, and report
    /// whether it moved.
    ///
    /// The selection **stops at the ends** — for the reason [`Modal::move_focus`]
    /// stops: a value that depends on how many times a person pressed an arrow is
    /// a value nobody can predict.
    ///
    /// The list's **scroll** follows the selection, so the chosen item is always
    /// on the screen — see [`ModalRow::List`]'s `scroll` field.
    pub fn list_move(&mut self, row: usize, delta: isize) -> bool {
        let Some(r) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(mut state) = list_state(r) else {
            return false;
        };
        // The person is operating the list: that is a choice, even
        // when the selection was already at the end and does not move.
        self.list_touched = true;
        let moved = state.move_by(delta);
        write_list_state(r, state);
        moved
    }

    /// Moves a list's **scroll** without moving its selection — the wheel's and
    /// the scrollbar thumb's own way.
    ///
    /// The scroll is clamped to the list's own range, and the selection is left
    /// where it is: a person who pulls the bar is looking at the list, not at
    /// the chosen item, and the chosen item comes back into view when the
    /// selection moves again.
    pub fn list_scroll_to(&mut self, row: usize, scroll: usize) -> bool {
        let Some(r) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(mut state) = list_state(r) else {
            return false;
        };
        let max = state.len.saturating_sub(state.window());
        let next = scroll.min(max);
        if next == state.scroll {
            return false;
        }
        state.scroll = next;
        write_list_state(r, state);
        true
    }

    /// Move the selection of the list in `row` by a **page** — `PageUp` and
    /// `PageDown`.
    ///
    /// A page is **what the list shows at once**, and not a fixed number of items:
    /// a page of eight lines in a list of eight items is the whole list, and a page
    /// of three lines moves three items.
    pub fn list_page(&mut self, row: usize, delta: isize) -> bool {
        let Some(r) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(mut state) = list_state(r) else {
            return false;
        };
        self.list_touched = true;
        let page = state.window() as isize;
        let moved = state.move_by(delta * page);
        write_list_state(r, state);
        moved
    }

    /// Choose the **first** item of the list in `row` (`Home`).
    pub fn list_home(&mut self, row: usize) -> bool {
        self.list_move_to(row, 0)
    }

    /// Choose the **last** item of the list in `row` (`End`).
    pub fn list_end(&mut self, row: usize) -> bool {
        let Some(r) = self.rows.get(row) else {
            return false;
        };
        let Some(state) = list_state(r) else {
            return false;
        };
        let last = state.len.saturating_sub(1);
        self.list_move_to(row, last)
    }

    /// Choose the item at `index` of the list in `row`, and report whether the
    /// selection moved.
    fn list_move_to(&mut self, row: usize, index: usize) -> bool {
        let Some(r) = self.rows.get_mut(row) else {
            return false;
        };
        let Some(mut state) = list_state(r) else {
            return false;
        };
        self.list_touched = true;
        let moved = state.move_to(index);
        write_list_state(r, state);
        moved
    }

    /// A click on the item at `index` of the list in `row`.
    ///
    /// ## The rule
    ///
    /// A click **selects** the item, and a **second** click on the item that is
    /// already chosen **activates** it. `double` is the window's own answer to
    /// "were these two clicks fast enough" — `ui.double_click_ms` — and the
    /// **window** is what reads it, because the reader is a property of the
    /// window's input and not of the panel.
    ///
    /// The activation is returned; the caller queues it.
    pub fn list_click(&mut self, row: usize, index: usize, double: bool) -> Option<ListActivation> {
        let (key, activate) = {
            let r = self.rows.get_mut(row)?;
            let mut state = list_state(r)?;
            if index >= state.len {
                return None;
            }
            // A click on a row chooses it, whether or not it activates.
            self.list_touched = true;
            let key = state.key.clone();
            if double && state.selected == index {
                (key, true)
            } else {
                state.move_to(index);
                write_list_state(r, state);
                (key, false)
            }
        };
        if !activate {
            return None;
        }
        let activation = ListActivation { key, index };
        self.activated = Some(activation.clone());
        Some(activation)
    }

    /// Activate the chosen item of the list in `row`, and report the activation.
    ///
    /// `None` for a list with **no items**: there is nothing to activate, and an
    /// activation of nothing is not an answer.
    fn activate_list(&mut self, row: usize) -> Option<ListActivation> {
        let (key, index) = {
            let r = self.rows.get(row)?;
            let state = list_state(r)?;
            if state.len == 0 {
                return None;
            }
            (state.key.clone(), state.selected.min(state.len - 1))
        };
        let activation = ListActivation { key, index };
        self.activated = Some(activation.clone());
        Some(activation)
    }

    /// The activation the panel is holding, if there is one.
    ///
    /// The window reads this and turns it into [`ModalResult::Activated`].
    pub fn activation(&self) -> Option<&ListActivation> {
        self.activated.as_ref()
    }

    /// Take the activation the panel is holding, leaving the panel without one.
    pub fn take_activation(&mut self) -> Option<ListActivation> {
        self.activated.take()
    }

    /// Apply one key, and say what happened.
    pub fn key(&mut self, key: FieldKey) -> ModalOutcome {
        if let Some((row, tag)) = self.tag_remove_focus {
            if matches!(
                key,
                FieldKey::Submit | FieldKey::Char(' ') | FieldKey::Backspace | FieldKey::Delete
            ) {
                if let Some(ModalRow::Tags { tags, .. }) = self.rows.get_mut(row) {
                    if tag < tags.len() {
                        tags.remove(tag);
                    }
                }
                self.tag_remove_focus = None;
                return ModalOutcome::Keep;
            }
            if !matches!(key, FieldKey::Tab | FieldKey::BackTab | FieldKey::Cancel) {
                return ModalOutcome::Keep;
            }
        }
        // A multi-line field: `Enter` is a newline, `Ctrl`+`Enter` is the submit.
        if key == FieldKey::Submit && !self.close_focused {
            if let Some(ModalRow::Input { field, .. }) = self.rows.get_mut(self.focus) {
                if field.is_multiline() {
                    field.insert('\n');
                    return ModalOutcome::Keep;
                }
            }
        }
        let key = if key == FieldKey::SubmitForm {
            FieldKey::Submit
        } else {
            key
        };
        if matches!(key, FieldKey::Up | FieldKey::Down) {
            if let Some(ModalRow::Input { field, .. }) = self.rows.get_mut(self.focus) {
                if field.is_multiline() {
                    let delta = if key == FieldKey::Up { -1 } else { 1 };
                    field.move_line(delta, &|_| 0.0, f32::MAX);
                }
            }
            return ModalOutcome::Keep;
        }
        if key == FieldKey::Submit {
            if let Some(ModalRow::Tags { tags, input, .. }) = self.rows.get_mut(self.focus) {
                Self::add_tag(tags, input);
                return ModalOutcome::Keep;
            }
        }
        // The two structural keys are answered **before** the focused row is
        // looked at, so they work identically on a heading, on a line of text
        // and on an input. A panel where `Esc` only works once the caret is in
        // a field is a panel a person can get stuck in.
        match key {
            // `Tab` and `Shift`+`Tab` move the **focus** among the panel's
            // focusable rows and **wrap**.
            //
            // They are answered **before** the focused row is looked at, for the
            // reason `Esc` and `Enter` are: a panel whose `Tab` works only when
            // the caret happens to be in a field is a panel a person cannot walk
            // through. And the answer is `Keep` — the panel does not close, and
            // the key does not reach the shell behind it, because the window
            // consumes every key a panel does not answer.
            FieldKey::Tab => {
                self.cycle_focus(1);
                return ModalOutcome::Keep;
            }
            FieldKey::BackTab => {
                self.cycle_focus(-1);
                return ModalOutcome::Keep;
            }
            FieldKey::Cancel => return ModalOutcome::Close,
            // The keyboard is on the **close control**: `Enter` and `Space` press it and no
            // other key does anything to a control that is not focused.
            FieldKey::Submit | FieldKey::Char(' ') if self.close_focused => {
                return ModalOutcome::Close;
            }
            _ if self.close_focused => return ModalOutcome::Keep,
            // `Enter` on an expander's header opens or closes it, like `Space`; it is never
            // the panel's answer.
            FieldKey::Submit
                if matches!(self.rows.get(self.focus), Some(ModalRow::Expander { .. })) =>
            {
                self.toggle_expander_by_key();
                return ModalOutcome::Keep;
            }
            // `Enter` on a navigation list is nothing: the selection already shows.
            FieldKey::Submit if matches!(self.rows.get(self.focus), Some(ModalRow::Nav { .. })) => {
                return ModalOutcome::Keep;
            }
            FieldKey::Submit => {
                // A **list** answers `Enter` with an **activation**, not with a
                // submission: the panel does not close and no values are collected
                // — the answer is *which item*, and it is held by the panel until
                // the window queues it.
                //
                // An **empty** list answers nothing at all: there is no item to
                // activate, and an activation of nothing would be an answer nobody
                // could act on.
                if let Some(row) = self.focused_list_row() {
                    self.activate_list(row);
                    return ModalOutcome::Keep;
                }
                if let Some(ModalRow::Disclosure { expanded, .. }) = self.rows.get_mut(self.focus) {
                    *expanded = !*expanded;
                    return ModalOutcome::Keep;
                }
                // **The focused row decides what `Enter` means**, and this is the only
                // place it is decided: a buttons row answers `Chosen`, anything else with
                // a value row answers `Submit`. Deciding it from the panel's purpose would
                // make `Modal` know what a settings form is, and it would make the
                // password dialog - which has *both* an input and a buttons row - a
                // special case in the middle of the rule. A **link** answers `Enter` with
                // its **destination**: the link is a place to go, and `Enter` is how a
                // person says "take me there".
                if let Some(key) = self.focused_link_key() {
                    return ModalOutcome::Chosen(key);
                }
                if let Some(key) = self.focused_button_key() {
                    return ModalOutcome::Chosen(key);
                }
                return if self.has_value_row() {
                    ModalOutcome::Submit
                } else {
                    // Nothing to collect, so there is nothing to submit; `Close`
                    // is the honest answer and stops a caller reporting success
                    // for a change that was never made.
                    ModalOutcome::Close
                };
            }
            _ => {}
        }

        // A **select** opens the **shared list** — the same list every select
        // in the window opens ([`crate::chrome::Dropdown`]). The arrows and
        // `Space` all open it, and the list then owns the keyboard: the arrows
        // move the highlight, `Enter` chooses and `Esc` closes.
        //
        // A value that depends on how many times a person pressed an arrow is
        // a value nobody can predict, and this one is written into a settings
        // file — so the **list** is the way a value is chosen, and the
        // stepper is gone.
        if matches!(self.rows.get(self.focus), Some(ModalRow::Select { .. })) {
            if matches!(key, FieldKey::Left | FieldKey::Right | FieldKey::Char(' ')) {
                let row = self.focus;
                self.open_select_popup(row);
            }
            return ModalOutcome::Keep;
        }

        let Some(row) = self.rows.get_mut(self.focus) else {
            return ModalOutcome::Keep;
        };
        match row {
            ModalRow::Input { field, .. } => {
                apply_to_field(field, key);
                ModalOutcome::Keep
            }
            ModalRow::Tags { tags, input, .. } => {
                match key {
                    FieldKey::Char(',') => Self::add_tag(tags, input),
                    FieldKey::Backspace if input.is_empty() => {
                        tags.pop();
                    }
                    _ => apply_to_field(input, key),
                }
                ModalOutcome::Keep
            }
            ModalRow::Choice { selected, .. } | ModalRow::ChoiceColumn { selected, .. } => {
                // Space and `Enter`-less toggling. `Enter` is `Submit` above, so
                // a choice is turned with space alone — and a person pressing
                // `Enter` on it submits the panel, which is what `Enter` means
                // everywhere else.
                if key == FieldKey::Char(' ') {
                    *selected = !*selected;
                }
                ModalOutcome::Keep
            }
            // A **labelled** row is **read-only**: there is nothing in it to
            // type into, so every key leaves it alone.
            ModalRow::Labelled { .. } => ModalOutcome::Keep,
            // A **select** opens its list above; the arm is here so the match
            // stays exhaustive.
            ModalRow::Select { .. } => ModalOutcome::Keep,
            // A **list** answers `Home` and `End` with the **first** and the **last**
            // item. The arrows are not here: they never reach a panel (`Up`/`Down`
            // are the window's, and it calls [`Modal::move_focus`]), and the rule
            // they follow lives in one place for that reason.
            ModalRow::List {
                items,
                selected,
                scroll,
                visible,
                ..
            } => {
                // `Home`, `End` and a digit **choose** a row, exactly as the
                // arrows do: a picker's foot follows.
                self.list_touched = true;
                match key {
                    FieldKey::Home => {
                        *selected = 0;
                        *scroll = 0;
                    }
                    FieldKey::End => {
                        let last = items.len().saturating_sub(1);
                        *selected = last;
                        *scroll = list_scroll_for(last, *scroll, items.len(), *visible);
                    }
                    // A list whose items carry a **number** in their detail
                    // (the AI palette's 1 to 7) selects the item the digit names.
                    FieldKey::Char(c) if c.is_ascii_digit() => {
                        let digit = c.to_string();
                        if let Some(at) = items.iter().position(|item| item.detail == digit) {
                            *selected = at;
                            *scroll = list_scroll_for(at, *scroll, items.len(), *visible);
                        }
                    }
                    _ => {}
                }
                ModalOutcome::Keep
            }
            // `Left`/`Right` walk the row and **stop at both ends** rather than
            // wrapping, for the reason `move_focus` stops: wrapping would make the
            // default of a dialog depend on how many times a person pressed an arrow,
            // and `Enter` on the wrong button is a wrong answer, not a no-op.
            //
            // Space advances too, which is what a checkbox does and therefore the one
            // key a person reaches for without thinking. It does not wrap either.
            ModalRow::Buttons { buttons, selected } => {
                if buttons.is_empty() {
                    return ModalOutcome::Keep;
                }
                let last = buttons.len() - 1;
                match key {
                    FieldKey::Left => *selected = selected.saturating_sub(1),
                    FieldKey::Right => *selected = (*selected + 1).min(last),
                    FieldKey::Char(' ') => *selected = (*selected + 1).min(last),
                    _ => {}
                }
                ModalOutcome::Keep
            }
            // The sheet's **strip** steps its tabs with the select's own three keys
            // and the select's own rule: they **stop at the ends**, because the tab
            // a person stops on names what the sheet shows, and a strip that
            // wrapped would put the *Basic* tab under a third `Right`. Which tab is
            // up is the model's *after* the window copies what moved — this row
            // answers the key; [`crate::app::TerminalApp`] answers the change.
            ModalRow::Tabs {
                labels, selected, ..
            } => {
                if labels.is_empty() {
                    return ModalOutcome::Keep;
                }
                let last = labels.len() - 1;
                match key {
                    FieldKey::Left => *selected = selected.saturating_sub(1),
                    FieldKey::Right => *selected = (*selected + 1).min(last),
                    FieldKey::Char(' ') => *selected = (*selected + 1).min(last),
                    _ => {}
                }
                ModalOutcome::Keep
            }
            // A **link** answers `Enter` with its **destination**, the same way
            // a button answers with its key: the window acts on the
            // destination, and the person goes where the link says.
            ModalRow::Link { key: dest, .. } | ModalRow::GroupAction { key: dest, .. } => {
                // `Enter` is answered above; `Space` follows it too, and **no other key**
                // does.
                if key == FieldKey::Char(' ') {
                    ModalOutcome::Chosen(dest.clone())
                } else {
                    ModalOutcome::Keep
                }
            }
            ModalRow::Disclosure { expanded, .. } => {
                if key == FieldKey::Char(' ') {
                    *expanded = !*expanded;
                }
                ModalOutcome::Keep
            }
            ModalRow::Expander { .. } => {
                if matches!(key, FieldKey::Char(' ')) {
                    self.toggle_expander_by_key();
                }
                ModalOutcome::Keep
            }
            // A heading or a line of text has the focus only because
            // `move_focus` could not find a focusable row; nothing to do.
            //
            // A **secret** row is not focusable either: it holds a value that
            // is shown or hidden by a **button**, not typed into.
            ModalRow::Heading(_)
            | ModalRow::Group(_)
            | ModalRow::ColumnHeader(_)
            | ModalRow::Text(_)
            | ModalRow::Code(_)
            | ModalRow::Help(_)
            | ModalRow::Nested(_)
            | ModalRow::Detail(_)
            | ModalRow::Secret { .. }
            | ModalRow::Pin
            | ModalRow::InfoBar { .. }
            | ModalRow::Steps { .. }
            | ModalRow::Status { .. } => ModalOutcome::Keep,
            // A navigation list: `Home` and `End` select its first and last item.
            ModalRow::Nav { items, selected } => {
                match key {
                    FieldKey::Home => *selected = 0,
                    FieldKey::End => *selected = items.len().saturating_sub(1),
                    _ => {}
                }
                ModalOutcome::Keep
            }
        }
    }

    fn add_tag(tags: &mut Vec<String>, input: &mut Field) {
        let raw = input.value().trim();
        let Some(tag) = emuterra_session::bookmarks::normalize_tag(raw) else {
            return;
        };
        if !tags.contains(&tag) {
            tags.push(tag);
        }
        input.clear();
    }

    /// Whether the panel holds a **value** row — an input or a select.
    ///
    /// A select is a value row: a settings section of booleans and
    /// enumerations has no text field at all, and `Enter` on it has to apply
    /// the values.
    fn has_value_row(&self) -> bool {
        self.rows
            .iter()
            .any(|r| matches!(r, ModalRow::Input { .. } | ModalRow::Select { .. }))
    }

    /// Step the select in `row` by `delta` — negative steps **back** — and
    /// report whether the selection moved.
    ///
    /// ## Why the panel has a method for it and not only the keyboard
    ///
    /// Because the **mouse** steps a select too (the two arrows beside the
    /// value are targets of their own), and the mouse has no key to press. The
    /// rule is the same either way — the selection stops at the ends — so it
    /// lives here once and the keyboard path and the click path both call it.
    ///
    /// `false` for a row that is not a select, for a row that does not exist,
    /// and for a step that could not move (the selection is already at that
    /// end).
    pub fn select_step(&mut self, row: usize, delta: i32) -> bool {
        let Some(ModalRow::Select {
            options, selected, ..
        }) = self.rows.get_mut(row)
        else {
            return false;
        };
        if options.is_empty() {
            return false;
        }
        let last = options.len() as i32 - 1;
        let next = (*selected as i32 + delta).clamp(0, last);
        if next == *selected as i32 {
            return false;
        }
        *selected = next as usize;
        true
    }

    /// The **options** of the select in `row`, as the shared list's options.
    ///
    /// The list is the window's **one** list ([`crate::chrome::Dropdown`]), so
    /// the options are the shared list's own — the same shape the Settings
    /// page's choices have.
    pub fn select_options(&self, row: usize) -> Vec<crate::chrome::DropdownOption> {
        match self.rows.get(row) {
            Some(ModalRow::Select { options, .. }) => options
                .iter()
                .map(|option| {
                    crate::chrome::DropdownOption::new(option.value.clone(), option.label.clone())
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Opens the **shared list** of the select in `row`.
    ///
    /// `false` when that row is not a select, when it has no options, or when
    /// the list is already open — a list that opened twice would be two lists.
    ///
    /// The list opens on the row's **chosen** option, so the person sees where
    /// the value stands before they move it.
    pub fn open_select_popup(&mut self, row: usize) -> bool {
        if self.select_popup.is_some() {
            return false;
        }
        let Some(ModalRow::Select {
            options, selected, ..
        }) = self.rows.get(row)
        else {
            return false;
        };
        if options.is_empty() {
            return false;
        }
        let selected = (*selected).min(options.len() - 1);
        self.select_popup = Some(SelectPopup {
            row,
            list: crate::chrome::Dropdown::open(selected),
        });
        true
    }

    /// Closes the open list, if there is one.
    pub fn close_select_popup(&mut self) {
        self.select_popup = None;
    }

    /// Chooses the option `index` of the **open** list.
    ///
    /// `false` when no list is open or when the index is not one of its
    /// options. The list closes: a list that stayed open after its option was
    /// chosen would be a list that has already answered.
    pub fn choose_select_option(&mut self, index: usize) -> bool {
        let Some(popup) = self.select_popup.clone() else {
            return false;
        };
        let Some(ModalRow::Select {
            options, selected, ..
        }) = self.rows.get_mut(popup.row)
        else {
            self.select_popup = None;
            return false;
        };
        if index >= options.len() {
            return false;
        }
        *selected = index;
        self.select_popup = None;
        true
    }

    /// The **value** the select in `row` holds, or `None` when that row is not
    /// a select.
    ///
    /// The value and not the label, for the reason [`Modal::submit`] gives.
    pub fn select_value(&self, row: usize) -> Option<&str> {
        match self.rows.get(row) {
            Some(ModalRow::Select {
                options, selected, ..
            }) => options.get(*selected).map(|o| o.value.as_str()),
            _ => None,
        }
    }

    /// The key of the focused buttons row's selected button, or `None` when the
    /// focus is not on a buttons row (or the row has no buttons, which
    /// `focused_button_key` treats as "no answer" rather than as an empty key).
    ///
    /// `Modal::key` calls this for `Enter` and nothing else does, which is the point:
    /// the answer to "which button is the default **right now**" has one owner, so a
    /// second reader cannot read `selected` and forget the `buttons.get`.
    /// The **destination** of the focused link row, if the focus is on one.
    ///
    /// The link's own answer to `Enter`: the row carries the place it names,
    /// and this is where the panel says it out loud.
    pub fn focused_link_key(&self) -> Option<String> {
        match self.rows.get(self.focus) {
            Some(ModalRow::Link { key, .. }) | Some(ModalRow::GroupAction { key, .. }) => {
                Some(key.clone())
            }
            _ => None,
        }
    }

    pub fn focused_button_key(&self) -> Option<String> {
        match self.rows.get(self.focus) {
            Some(ModalRow::Buttons { buttons, selected }) => {
                buttons.get(*selected).map(|b| b.key.clone())
            }
            _ => None,
        }
    }

    /// The panel's **default button** — the one the brackets mark.
    ///
    /// It is the **foot's** selected button: the foot is the panel's answer
    /// row, and the selected index is the button a person would press
    /// without looking for it. `None` when the panel has no foot.
    ///
    /// ## Why the panel needs to be able to say it
    ///
    /// Because `Enter` is the key that presses a dialog's default button, and
    /// a panel whose `Enter` does nothing is a panel a person has to drive
    /// with the mouse. The button is the panel's **own** — the caller put it
    /// there and chose which one it is — so the panel is where the question
    /// is asked.
    pub fn default_button_key(&self) -> Option<String> {
        let last = self.rows.len().checked_sub(1)?;
        let ModalRow::Buttons { buttons, selected } = self.rows.get(last)? else {
            return None;
        };
        buttons.get(*selected).map(|b| b.key.clone())
    }

    /// The index of the **focused button** of the focused buttons row, or `None` when
    /// the focus is not on a buttons row.
    ///
    /// ## Why the index and not the key
    ///
    /// Because the index is what a **rebuild** has to keep: a panel that is rebuilt
    /// around the same rows has the same buttons in the same order, so the index is
    /// the one thing that survives the rebuild. The key would survive it too, but
    /// only because it is looked up in the new row — and a row whose buttons changed
    /// would then answer a different button than the one the keyboard was on.
    pub fn focused_button_index(&self) -> Option<usize> {
        match self.rows.get(self.focus) {
            Some(ModalRow::Buttons { buttons, selected }) => {
                Some((*selected).min(buttons.len().saturating_sub(1)))
            }
            _ => None,
        }
    }

    /// Puts the focus on the button at `index` of the focused buttons row.
    ///
    /// `false` when the focus is not on a buttons row or the index is past its end: a
    /// rebuild that cannot keep the keyboard's place says so instead of putting it
    /// somewhere else.
    pub fn set_focused_button_index(&mut self, index: usize) -> bool {
        let Some(row) = self.rows.get_mut(self.focus) else {
            return false;
        };
        let ModalRow::Buttons { buttons, selected } = row else {
            return false;
        };
        if index >= buttons.len() {
            return false;
        }
        *selected = index;
        true
    }

    /// The `ordinal`-th button of the panel, counting rows in order, as
    /// `(row, index, key)`.
    ///
    /// ## Why the window's hit map asks for this
    ///
    /// A click is a point in the window and a button is `(row, index)`, so the hit map -
    /// which is the **single source of the window's geometry** - numbers the buttons as
    /// one flat list and the panel has to be able to answer "which one is number 3". A
    /// count walked twice is a count that can disagree with itself, and this is that
    /// walk. `None` for a number past the end, so a stale click cannot choose a button
    /// of a panel that has since been rebuilt.
    pub fn button_at(&self, ordinal: usize) -> Option<(usize, usize, String)> {
        let mut n = 0usize;
        for (row, r) in self.rows.iter().enumerate() {
            let ModalRow::Buttons { buttons, .. } = r else {
                continue;
            };
            for (i, b) in buttons.iter().enumerate() {
                if n == ordinal {
                    return Some((row, i, b.key.clone()));
                }
                n += 1;
            }
        }
        None
    }

    /// How many buttons the panel draws, over every row.
    ///
    /// Beside [`Modal::button_at`] and for the same reason: the count is what makes
    /// "number 3" mean something, and it is read from the panel rather than from the
    /// map that asked.
    pub fn button_count(&self) -> usize {
        self.rows
            .iter()
            .map(|r| match r {
                ModalRow::Buttons { buttons, .. } => buttons.len(),
                _ => 0,
            })
            .sum()
    }

    /// A click on button `ordinal`: put the keyboard on it and answer with its key.
    ///
    /// **Choosing on the click** and not merely highlighting it, for the reason a
    /// context menu works: a menu row that highlights and needs a second click is a
    /// menu that behaves differently from every other menu in the window.
    ///
    /// Returns `None` for a number that is not a button, and the panel is left exactly
    /// as it was.
    pub fn choose_button(&mut self, ordinal: usize) -> Option<String> {
        let (row, index, key) = self.button_at(ordinal)?;
        self.close_focused = false;
        if let Some(ModalRow::Buttons { selected, .. }) = self.rows.get_mut(row) {
            *selected = index;
        }
        Some(key)
    }

    /// Clear every masked field in the panel, before it goes away.
    ///
    /// ## Why the panel does it and not the caller
    ///
    /// Because the caller does not know whether there is a masked field: the queue that
    /// receives a password prompt's answer is a `Vec`, and a caller that had to
    /// remember to wipe each field on close would forget on the one dialog where it
    /// matters. This is the same rule as `clear_secure` itself - **best effort**, not a
    /// guarantee, and the doc comment there says why a `String` cannot be un-seen.
    ///
    /// Only masked fields are touched. A form's ordinary fields are the window's
    /// own state and are read again when the panel is rebuilt.
    ///
    /// ## A **revealed** secret is dropped here too
    ///
    /// Because a revealed secret is a value in memory that nothing else will wipe:
    /// the row holds it, the panel holds the row, and the row is dropped when the
    /// panel is. Dropping the `Secret` **zeroizes** its bytes, which is the whole
    /// reason the value is a `Secret` and not a `String` — and this is the place
    /// where that happens for the host panel.
    pub fn clear_masked_fields(&mut self) {
        for row in &mut self.rows {
            match row {
                ModalRow::Input { field, .. } => {
                    if field.is_masked() {
                        field.clear_secure();
                    }
                }
                ModalRow::Secret { revealed, .. } => {
                    *revealed = None;
                }
                _ => {}
            }
        }
    }

    /// Whether any row holds a masked field.
    ///
    /// A predicate rather than a `Vec` of them, because every caller wants the same
    /// thing with it: to decide whether this panel needs wiping at all.
    pub fn has_masked_field(&self) -> bool {
        self.rows.iter().any(|r| match r {
            ModalRow::Input { field, .. } => field.is_masked(),
            _ => false,
        })
    }
}

/// The person's `ui.dialog_list_rows`, once the window has read it; `0` = the
/// schema's default. A dialog is built far from the settings (the builders take
/// none), so the window installs the value here at start and on every write —
/// the builders read the schema's default and the setting did nothing.
static LIST_ROWS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Installs `ui.dialog_list_rows` from `settings` for every list built from now on.
pub fn install_list_rows(settings: &emuterra_session::Settings) {
    let rows = settings.int_or_default("ui.dialog_list_rows").max(1) as usize;
    LIST_ROWS.store(rows, std::sync::atomic::Ordering::Relaxed);
}

/// The rows a list is built with now (for a test).
pub fn list_rows() -> usize {
    default_list_rows()
}

/// How many items a list shows at once, by default.
fn default_list_rows() -> usize {
    let set = LIST_ROWS.load(std::sync::atomic::Ordering::Relaxed);
    let rows = if set > 0 {
        set as i64
    } else {
        emuterra_session::defaults::default_i64("ui.dialog_list_rows")
    };
    if rows < 1 {
        1
    } else {
        rows as usize
    }
}

/// A list row's own numbers, as one value.
///
/// ## Why a struct and not four arguments
///
/// Because they are **one fact** — the state of one list — and four numbers passed
/// separately can be crossed: a `selected` from one list and a `scroll` from another
/// is a list that shows the wrong item. One value has one way to be handed over.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListState {
    /// The list's own key.
    key: String,
    /// How many items the list has.
    len: usize,
    /// How many are shown at once.
    visible: usize,
    /// Which item is chosen.
    selected: usize,
    /// Which item is the first one drawn.
    scroll: usize,
}

impl ListState {
    /// How many items are **on the screen** — the window, or the whole list when
    /// it is shorter than the window.
    fn window(&self) -> usize {
        self.visible.min(self.len).max(1)
    }

    /// Choose the item at `index`, and report whether the selection moved.
    fn move_to(&mut self, index: usize) -> bool {
        if self.len == 0 {
            return false;
        }
        let next = index.min(self.len - 1);
        if next == self.selected {
            return false;
        }
        self.selected = next;
        self.reveal();
        true
    }

    /// Move the selection by `delta` items, and report whether it moved.
    fn move_by(&mut self, delta: isize) -> bool {
        if self.len == 0 {
            return false;
        }
        let last = self.len as isize - 1;
        let next = (self.selected as isize + delta).clamp(0, last);
        if next == self.selected as isize {
            return false;
        }
        self.selected = next as usize;
        self.reveal();
        true
    }

    /// Move the scroll so that the chosen item is **on the screen**.
    ///
    /// The scroll is also clamped so that the window is **full**: a list of a
    /// hundred items scrolled to its last item shows the last `window` items and
    /// not the last item and a few blanks.
    fn reveal(&mut self) {
        self.scroll = list_scroll_for(self.selected, self.scroll, self.len, self.visible);
    }
}

/// The scroll that keeps `selected` on the screen.
///
/// ## One function, because it is one rule
///
/// The painter draws the items from `scroll` and the panel moves `selected`, and
/// the two must not disagree about what is on the screen — a selection that is
/// below the last drawn line is a selection nobody can see.
fn list_scroll_for(selected: usize, scroll: usize, len: usize, visible: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let window = visible.min(len).max(1);
    let max_scroll = len.saturating_sub(window);
    let mut scroll = scroll.min(max_scroll);
    if selected < scroll {
        scroll = selected;
    }
    if selected >= scroll + window {
        scroll = selected + 1 - window;
    }
    scroll.min(max_scroll)
}

/// The numbers of the list in `row`, or `None` for a row that is not a list.
fn list_state(row: &ModalRow) -> Option<ListState> {
    match row {
        ModalRow::List {
            key,
            items,
            selected,
            scroll,
            visible,
            ..
        } => Some(ListState {
            key: key.clone(),
            len: items.len(),
            visible: (*visible).max(1),
            selected: (*selected).min(items.len().saturating_sub(1)),
            scroll: *scroll,
        }),
        _ => None,
    }
}

/// Writes the numbers of a list back into its row.
fn write_list_state(row: &mut ModalRow, state: ListState) {
    if let ModalRow::List {
        selected, scroll, ..
    } = row
    {
        *selected = state.selected;
        *scroll = state.scroll;
    }
}

/// `Field::key` did not exist as a method, so the mapping is applied here rather
/// than duplicated in three callers.
pub(crate) fn apply_to_field(field: &mut Field, key: FieldKey) {
    match key_for_field(key) {
        FieldEffect::Insert(ch) => field.insert(ch),
        FieldEffect::Delete => {
            // `Delete` removes at the caret and `Backspace` before it. The two
            // arrive as one effect, so the caller — which knows the key — is
            // where the distinction is made.
            if key == FieldKey::Delete {
                field.delete();
            } else {
                field.backspace();
            }
        }
        FieldEffect::Move(delta) => {
            if delta < 0 {
                field.left();
            } else {
                field.right();
            }
        }
        FieldEffect::MoveSelect(delta) => {
            if delta < 0 {
                field.select_left();
            } else {
                field.select_right();
            }
        }
        FieldEffect::Home => field.home(),
        FieldEffect::End => field.end(),
        FieldEffect::SelectHome => field.select_home(),
        FieldEffect::SelectEnd => field.select_end(),
        // The clipboard's four are the **window's**: a `Field` is pure and has
        // no clipboard, so the window answers them before a row is reached
        // (see `TerminalApp::field_chord`). `SelectAll` is the field's own and
        // is applied here, because it needs nothing outside the type.
        FieldEffect::SelectAll => field.select_all(),
        FieldEffect::Edit(edit) => field.apply_edit(edit),
        FieldEffect::Copy | FieldEffect::Paste | FieldEffect::Cut => {}
        // `Submit` and `Cancel` are answered by the caller before any row is
        // reached, and `None` has no key of its own; both are listed so this
        // match is total.
        FieldEffect::Submit | FieldEffect::Cancel | FieldEffect::None => {}
    }
}
