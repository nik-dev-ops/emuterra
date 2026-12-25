//! The **mode** of a file — the one rule the command line and the window
//! share.
//!
//! ## Why this is in the GUI-free layer
//!
//! Because the **same** rule must answer in two places: `emt sftp chmod
//! MODE PATH` and the window's permission editor.
//!
//! So the rule lives **here**, and the command line and the window both call
//! [`parse_mode`]. The command line's own copy was removed when this module
//! was written.
//!
//! ## The two forms
//!
//! * **octal** — `644`, `0755` — read as a number in **base eight**: a mode is
//!   a number in base eight, and `chmod 755` means `rwxr-xr-x` and not
//!   `rwxrwxrwx`;
//! * **symbolic** — `u+x`, `go-w`, `a=rwx`, `ug=rw` — applied to the
//!   permissions that are there now, with `chmod(1)`'s rules: a `who` may
//!   name **more than one** class and each of them is applied to **its own**
//!   class, `=` **sets** the classes it names (and leaves the others empty),
//!   and the `X` of `chmod(1)` sets the execute bit only where it makes sense.
//!
//! ## The bits
//!
//! The **type** bits (`S_IFMT` and the four kinds) are the protocol's: a mode
//! that carries them is the whole mode of a thing, and the permission bits are
//! the low **twelve** (`0o7777`).

/// The permission bits of a mode — the low twelve.
///
/// The **type** bits are not here: they are the file's kind and not its
/// permissions, and a rule that mixed the two would turn a directory into a
/// file when it changed its permissions.
pub const PERMISSION_BITS: u32 = 0o7777;

/// Why a mode could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeError {
    /// The sentence the person reads.
    pub message: String,
}

impl std::fmt::Display for ModeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModeError {}

/// The new permissions of a `chmod`.
///
/// **Octal** — `644`, `0755` — is read as **octal**: a mode is a number in
/// base eight, and `chmod 755` means `rwxr-xr-x` and not `rwxrwxrwx`.
///
/// **Symbolic** — `u+x`, `go-w`, `a=rwx`, `u+rw,go+r` — is applied to the
/// permissions that are there now.
///
/// `current` is the **permission** bits of the file (the type bits are not
/// part of it), and `is_directory` is what the `X` of `chmod(1)` asks about.
pub fn parse_mode(spec: &str, current: u32, is_directory: bool) -> Result<u32, ModeError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(ModeError {
            message: "`chmod` needs a mode\n".to_string(),
        });
    }
    if trimmed.chars().all(|character| character.is_ascii_digit()) {
        // **Octal**: the digits are a number in base eight.
        return match u32::from_str_radix(trimmed, 8) {
            Ok(value) if value <= PERMISSION_BITS => Ok(value),
            _ => Err(ModeError {
                message: format!(
                    "`{trimmed}` is not a mode\n  the octal mode is three or four digits, \
                     each at most 7\n"
                ),
            }),
        };
    }
    let mut permissions = current & PERMISSION_BITS;
    for clause in trimmed.split(',') {
        permissions = apply_clause(permissions, clause.trim(), is_directory)?;
    }
    Ok(permissions)
}

/// One clause of a symbolic mode.
fn apply_clause(current: u32, clause: &str, is_directory: bool) -> Result<u32, ModeError> {
    let characters: Vec<char> = clause.chars().collect();
    let mut index = 0;
    let mut who = String::new();
    while index < characters.len() && "ugoa".contains(characters[index]) {
        who.push(characters[index]);
        index += 1;
    }
    if who.is_empty() {
        who.push('a');
    }
    let operator = match characters.get(index) {
        Some(character) => *character,
        None => {
            return Err(ModeError {
                message: format!("`{clause}` is not a mode\n  the operator is +, - or =\n"),
            })
        }
    };
    index += 1;
    if !matches!(operator, '+' | '-' | '=') {
        return Err(ModeError {
            message: format!("`{clause}` is not a mode\n  the operator is +, - or =\n"),
        });
    }
    let mut wanted = 0u32;
    let mut execute_only = false;
    for character in &characters[index..] {
        match character {
            'r' => wanted |= 0o444,
            'w' => wanted |= 0o222,
            'x' => wanted |= 0o111,
            'X' => {
                execute_only = true;
                wanted |= 0o111;
            }
            other => {
                return Err(ModeError {
                    message: format!(
                        "`{other}` is not a permission\n  the permissions are r, w and x\n"
                    ),
                })
            }
        }
    }
    if wanted == 0 {
        return Err(ModeError {
            message: format!("`{clause}` names no permission\n  the permissions are r, w and x\n"),
        });
    }
    // The **mask** is the classes the `who` names — and **only** those.
    //
    // A `who` may name **more than one** class (`ug`, `go`, `uo`, `aou`),
    // and each of them is applied to **its own** class: `chmod ug=rw` gives
    // the user and the group the read and the write bits and leaves the
    // other alone, and `chmod go-w` takes the **group's** and the **other's**
    // write bits away and never the user's.
    //
    // The mask of one class is the three bits of that class, and the wanted
    // permissions are the same bits in every class (`r` is `0o444`, `w` is
    // `0o222`, `x` is `0o111`), so masking the wanted bits with the mask of
    // the named classes is the same thing as applying them class by class.
    let mut mask = 0u32;
    for class in who.chars() {
        mask |= match class {
            'u' => 0o700,
            'g' => 0o070,
            'o' => 0o007,
            // `a` is **all three** classes — and it is the only letter that
            // is not a class of its own.
            'a' => 0o777,
            _ => 0,
        };
    }
    let mut wanted = wanted & mask;
    if execute_only && !is_directory && current & 0o111 == 0 {
        // The `X` of `chmod(1)`: the execute bit is set only where it makes
        // sense — on a directory, or on a file that already has it.
        wanted &= !0o111;
    }
    let mut permissions = current & PERMISSION_BITS;
    match operator {
        '+' => permissions |= wanted,
        '-' => permissions &= !wanted,
        '=' => {
            // `=` **sets** the classes it names: the bits of every class are
            // cleared and the named classes get the wanted ones. The classes
            // that were not named are left empty — `chmod ug=rw` on a `0644`
            // file gives `0660`, and not `0664`.
            permissions &= !0o777;
            permissions |= wanted;
        }
        _ => unreachable!("the operator is one of +, - and ="),
    }
    Ok(permissions)
}

/// The mode of a thing, as the letters `ls -l` prints.
///
/// The **kind** letter comes first (`d`, `l`, `-`), and the nine permission
/// letters follow in the order user, group, other.
pub fn mode_string(permissions: u32) -> String {
    let kind = match permissions & 0o170_000 {
        0o040_000 => 'd',
        0o120_000 => 'l',
        0o140_000 => 's',
        0o010_000 => 'p',
        0o060_000 => 'b',
        0o020_000 => 'c',
        _ => '-',
    };
    let mut text = String::with_capacity(10);
    text.push(kind);
    for shift in [6, 3, 0] {
        let bits = (permissions >> shift) & 0o7;
        text.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        text.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        text.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    text
}

/// The permission bits of a mode, as the octal digits a person types.
///
/// Three digits (`644`) and **not** four: the fourth digit of a mode is the
/// setuid, setgid and sticky bits, and the window's editor has **no box** for
/// them — so the field shows the three it can change, and the extra bits are
/// carried over untouched by the panel that applies the mode.
pub fn octal_string(permissions: u32) -> String {
    format!("{:03o}", permissions & 0o777)
}

/// The permissions of an octal field — three or four digits, each at most 7.
///
/// `None` when the text is not a mode: a panel that guessed would write a
/// mode nobody asked for.
pub fn octal_permissions(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value = u32::from_str_radix(trimmed, 8).ok()?;
    if value > PERMISSION_BITS {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_octal_form_is_base_eight() {
        assert_eq!(parse_mode("755", 0o644, false).expect("the mode"), 0o755);
        assert_eq!(parse_mode("0644", 0o644, false).expect("the mode"), 0o644);
    }

    #[test]
    fn a_multi_letter_who_touches_its_own_classes() {
        // `ug=rw` on a `0644` file gives `0660` — and not `0666`.
        assert_eq!(parse_mode("ug=rw", 0o644, false).expect("the mode"), 0o660);
        // `go-w` never takes the **user's** write bit.
        assert_eq!(parse_mode("go-w", 0o644, false).expect("the mode"), 0o644);
    }

    #[test]
    fn the_execute_bit_of_the_capital_x_follows_the_kind() {
        // The `X` of `chmod(1)`: the execute bit is set on a directory, and on
        // a file that already has it.
        assert_eq!(parse_mode("a+X", 0o644, true).expect("the mode"), 0o755);
        assert_eq!(parse_mode("a+X", 0o644, false).expect("the mode"), 0o644);
        assert_eq!(parse_mode("a+X", 0o744, false).expect("the mode"), 0o755);
    }

    #[test]
    fn a_text_that_is_not_a_mode_is_refused() {
        assert!(parse_mode("", 0o644, false).is_err());
        assert!(parse_mode("888", 0o644, false).is_err());
        assert!(parse_mode("rwx", 0o644, false).is_err());
    }

    #[test]
    fn the_octal_field_reads_three_digits() {
        assert_eq!(octal_string(0o644), "644");
        assert_eq!(octal_permissions("644"), Some(0o644));
        assert_eq!(octal_permissions(" 644 "), Some(0o644));
        assert_eq!(octal_permissions("888"), None);
        assert_eq!(octal_permissions("rw-"), None);
    }
}
