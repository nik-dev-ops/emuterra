use super::*;

/// One row, from the `Spec` that owns every fact it carries.
pub(super) fn row_for(spec: &Spec, settings: &Settings, show_technical: bool) -> PageRow {
    let label = label_for(spec.key);
    PageRow {
        key: spec.key,
        label: if show_technical {
            format!("{label} ({})", spec.key)
        } else {
            label
        },
        doc: description_for(spec.key),
        default: default_value(spec),
        current: current_value(settings, spec),
        pending: None,
        widget: widget_for(spec),
        choices: choices_of(spec.key),
        message: None,
        shown: None,
    }
}

/// The widget `spec` is drawn with — the **one** answer to "what is drawn here".
///
/// A bool is a checkbox, a string the schema constrains with `allowed` is a
/// combo, and everything else is a field; a list is a field because the schema
/// has no list editor. The branch is on the schema's own [`Spec`], never on the
/// value in the file.
pub(super) fn widget_for(spec: &Spec) -> PageWidget {
    match spec.kind {
        Kind::Bool => PageWidget::CheckBox,
        Kind::Str if spec.allowed.is_some() => PageWidget::Combo,
        Kind::Str if is_font_key(spec.key) => PageWidget::FontSelect,
        Kind::Int | Kind::Float | Kind::Str | Kind::StrList => PageWidget::Field,
    }
}

/// What joins a list's entries on the page: a line break for the lists the page
/// edits one entry per line ([`list_editor_rows`]), a comma for the short ones.
fn list_separator(key: &str) -> &'static str {
    if list_editor_rows(key).is_some() {
        "\n"
    } else {
        ", "
    }
}

/// The value `settings` holds for `spec`, in the spelling the schema writes that
/// kind with — **the one** projection of a setting's value.
///
/// ## Why this is the home
///
/// The dialog's `shown_value` was a second copy of this match and both were
/// live, so a rule changed in one would have the dialog and the page spell one
/// value two ways. These rules are write-relevant — a list's value is the TOML
/// array [`Settings::set`] parses — so the dialog now calls this function, and
/// this module is the home because it is the page that survives the dialog.
///
/// ## Why the typed getters and not a match on the `toml::Value`
///
/// [`Settings::get_str`]'s own doc says the knowledge of which `Value` variant a
/// key holds belongs to the crate that defines the keys — and the [`Spec`] is
/// that table. The branch is therefore on `Spec::kind`, the same branch the
/// writer takes, rather than on what happens to be in the file.
///
/// ## Why a float keeps its point
///
/// `terminal.font_size`'s default is written `10.0`, and a row that said `10`
/// beside a default line that said `10.0` would spell one number two ways. A
/// list is the TOML array the schema parses, because `Settings::set` reads a
/// list's value as TOML: a row that showed `a, b` would be a row the schema
/// refuses when it is applied back.
pub fn current_value(settings: &Settings, spec: &Spec) -> String {
    match spec.kind {
        Kind::Bool => settings.bool_or_default(spec.key).to_string(),
        Kind::Int => settings
            .get_int(spec.key)
            .map(|value| value.to_string())
            .unwrap_or_default(),
        Kind::Float => settings.get_num(spec.key).map(number).unwrap_or_default(),
        Kind::Str => settings.get_str(spec.key).unwrap_or_default().to_string(),
        Kind::StrList => settings
            .get(spec.key)
            .and_then(|value| value.as_array())
            .map(|items| {
                let items: Vec<String> = items
                    .iter()
                    .filter_map(|item| item.as_str())
                    .map(str::to_string)
                    .collect();
                items.join(list_separator(spec.key))
            })
            .unwrap_or_default(),
    }
}

/// The schema's default for `spec` as the page prints it: a list is `11, 13, 15`
/// (the shared `Settings::set` accepts that spelling as well as the TOML array).
pub fn default_value(spec: &Spec) -> String {
    match spec.kind {
        Kind::StrList => spec
            .default
            .parse::<toml::Value>()
            .ok()
            .and_then(|v| {
                v.as_array().map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(list_separator(spec.key))
                })
            })
            .unwrap_or_else(|| spec.default.to_string()),
        _ => spec.default.to_string(),
    }
}

/// A float as the page prints it: `10.0` and not `10`.
///
/// ## Why the point is the only thing added
///
/// A fixed `{:.1}` is where this went wrong first, and the defect is worth
/// keeping: `ui.ui_scale` has a range of `0.5 ..= 4.0`, and a person who set
/// `1.25` through the panel would have had `1.3` written to the file — the panel
/// **rounding the very value it was asked to change**. So the only formatting is
/// Rust's shortest round-tripping form, and `.0` is appended when that form has
/// no point in it.
pub(super) fn number(value: f32) -> String {
    let text = format!("{value}");
    if text.contains(['.', 'e', 'E']) {
        text
    } else {
        format!("{text}.0")
    }
}

// ---------------------------------------------------------------------------
// The layout
// ---------------------------------------------------------------------------
