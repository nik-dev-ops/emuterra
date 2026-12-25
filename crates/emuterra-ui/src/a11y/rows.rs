use super::*;

/// The role a dialog row has.
///
/// ## Why the row's **kind** decides it
///
/// Because a screen reader announces the role before the name, and "heading"
/// and "text field" and "check box" are what a person needs to hear. A row
/// that is a heading and is announced as a text field is a dialog nobody can
/// fill in.
pub(super) fn row_role(row: &ModalRow) -> Role {
    match row {
        ModalRow::Heading(_) | ModalRow::Group(_) => Role::Heading,
        ModalRow::ColumnHeader(_) => Role::ColumnHeader,
        ModalRow::Text(_)
        | ModalRow::Code(_)
        | ModalRow::Help(_)
        | ModalRow::Nested(_)
        | ModalRow::Detail(_)
        | ModalRow::Labelled { .. }
        | ModalRow::Status { .. }
        | ModalRow::InfoBar { .. }
        | ModalRow::Nav { .. }
        | ModalRow::Steps { .. }
        | ModalRow::Expander { .. }
        | ModalRow::Pin => Role::Label,
        ModalRow::Input { .. } => Role::TextInput,
        ModalRow::Tags { .. } => Role::TextInput,
        ModalRow::Secret { .. } => Role::PasswordInput,
        ModalRow::Select { .. } => Role::ComboBox,
        ModalRow::List { .. } => Role::ListBox,
        ModalRow::Choice { .. } | ModalRow::ChoiceColumn { .. } => Role::CheckBox,
        // The sheet's strip: one **tab list**, whose tabs the tree hangs under it
        // as `Tab` nodes — see [`Builder::build_dialog`].
        ModalRow::Tabs { .. } => Role::TabList,
        // A **link**: the role that says "this goes somewhere", so a screen
        // reader announces it as a link and not as a line of text.
        ModalRow::Link { .. } | ModalRow::GroupAction { .. } => Role::Link,
        ModalRow::Disclosure { .. } => Role::Button,
        ModalRow::Buttons { .. } => Role::Group,
    }
}

/// The name a dialog row has.
///
/// ## Why every row is named
///
/// A node without a name is read as "text field" and nothing else, and a
/// dialog whose fields cannot be told apart is a dialog nobody can fill in.
/// The name is the row's **label** where it has one, and its own text where it
/// does not.
pub(super) fn row_name(row: &ModalRow) -> String {
    match row {
        ModalRow::Heading(text)
        | ModalRow::Group(text)
        | ModalRow::Text(text)
        | ModalRow::Code(text) => text.clone(),
        ModalRow::Help(text) | ModalRow::Nested(text) => text.clone(),
        ModalRow::Detail(text) => crate::modal::plain_cell(text),
        ModalRow::Disclosure { label, .. } => label.trim_start_matches(['▸', '▾', ' ']).to_string(),
        // A **labelled** row is named by its **label** — the column a person
        // reads to know what the row is about — and by what it says when it
        // has none, the same fallback a label-less input or secret carries.
        // The pair's other half travels as the node's own value (see
        // [`Builder::row_value`]).
        ModalRow::Labelled { label, value } => {
            if label.is_empty() {
                value.clone()
            } else {
                label.clone()
            }
        }
        ModalRow::Status { text, .. } => text.clone(),
        ModalRow::Pin => String::new(),
        ModalRow::InfoBar { text, .. } => text.clone(),
        ModalRow::Expander { title, .. } => title.clone(),
        ModalRow::Nav { .. } | ModalRow::Steps { .. } => String::new(),
        ModalRow::ColumnHeader(text) => text.replace(crate::modal::CELL_SEPARATOR, ", "),
        // The unit that stands **beside** a popup's number field keeps its
        // meaning **in the name**: the screen reads the label and the unit as
        // two pieces, and a reader hears the one sentence the label carried
        // alone before — *Timeout* and *ms* read as `Timeout (ms)`.
        ModalRow::Input {
            key, label, field, ..
        } => {
            let name = if label.is_empty() {
                field.display()
            } else {
                label.clone()
            };
            match crate::control_width::dialog_unit_label(key) {
                Some(unit) if !label.is_empty() => format!("{name} ({unit})"),
                _ => name,
            }
        }
        ModalRow::Tags { label, .. } => label.clone(),
        ModalRow::Secret { label, hidden, .. } => {
            if label.is_empty() {
                hidden.clone()
            } else {
                label.clone()
            }
        }
        ModalRow::Select { label, .. } => label.clone(),
        // The list's `key` is an identifier the code finds the row by
        // (`shells`, `parallel-preview`), not words a screen reader should say; the
        // dialog's own title and rows carry the meaning, so the list says what it is.
        ModalRow::List { .. } => emuterra_session::tr!("a11y.list"),
        ModalRow::Choice { label, .. } | ModalRow::ChoiceColumn { label, .. } => {
            crate::modal::plain_cell(label)
        }
        // The strip's row: the list's own name — the same naming the sidebar's
        // tabs ("Sidebar") and the page's categories ("Categories") carry. What
        // each tab is called is the `Tab` nodes' business, one row below.
        ModalRow::Tabs { .. } => emuterra_session::tr!("a11y.tabs"),
        // A **link** is named by what it says — the place it names — and not
        // by its destination, which is the model's own name for the place.
        ModalRow::Link { label, .. } => label.clone(),
        ModalRow::GroupAction { heading, label, .. } => format!("{heading}: {label}"),
        ModalRow::Buttons { .. } => emuterra_session::tr!("a11y.buttons"),
    }
}
