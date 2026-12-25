//! The pure parser of `ls -la` output.
//!
//! One result per line, so one bad line never loses the others. The name is
//! everything after the date field, taken from the line by position (the
//! tokenizer keeps the remainder verbatim), so runs of spaces in a name survive.

/// Which command produced the listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LsFlavour {
    /// `LC_ALL=C ls -la --time-style=+%s --quoting-style=escape -- <dir>`:
    /// `perms links owner group size EPOCH name`, the name C-escaped (`\n`, `\ `,
    /// `\303\251`), so a name with a newline cannot forge a second line.
    GnuEpoch,
    /// BusyBox / BSD `ls -la`: `Mon DD HH:MM` or `Mon DD  YYYY`, best effort.
    Plain,
}

/// The kind from the first permission character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LsKind {
    File,
    Dir,
    Symlink,
    Other,
}

/// One parsed entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LsEntry {
    pub kind: LsKind,
    /// The nine permission bits plus setuid (0o4000), setgid (0o2000), sticky (0o1000).
    pub mode: u32,
    pub size: u64,
    pub owner: String,
    pub group: String,
    /// Seconds since the epoch.
    pub mtime: i64,
    /// True when the date was parsed from a `Plain` listing.
    pub approximate_mtime: bool,
    pub name: String,
    pub link_target: Option<String>,
}

/// Why a line could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LsReason {
    /// Fewer fields than the format needs.
    TooFewFields,
    /// The permission field is not ten characters of `ls` syntax.
    BadPermissions,
    /// The size field is not a number.
    BadSize,
    /// The date field(s) cannot be read.
    BadDate,
    /// There is no name after the date.
    EmptyName,
}

/// A line that could not be read; never a guessed name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LsLineError {
    /// 1-based line number in the output.
    pub line_no: usize,
    pub reason: LsReason,
}

/// Parse a whole listing. `current_year` is used only by `Plain` dates without a
/// year. `total N` lines, blank lines, `.` and `..` yield no result.
pub fn parse_ls(
    output: &str,
    flavour: LsFlavour,
    current_year: i32,
) -> Vec<Result<LsEntry, LsLineError>> {
    let mut results = Vec::new();
    for (index, raw) in output.lines().enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() || line.starts_with("total ") {
            continue;
        }
        match parse_line(line, flavour, current_year) {
            Ok(Some(entry)) => results.push(Ok(entry)),
            Ok(None) => {}
            Err(reason) => results.push(Err(LsLineError {
                line_no: index + 1,
                reason,
            })),
        }
    }
    results
}

/// The next whitespace-delimited field and the rest of the line right after it.
fn field(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start_matches([' ', '\t']);
    if s.is_empty() {
        return None;
    }
    let end = s.find([' ', '\t']).unwrap_or(s.len());
    Some((s.get(..end)?, s.get(end..)?))
}

fn parse_line(
    line: &str,
    flavour: LsFlavour,
    current_year: i32,
) -> Result<Option<LsEntry>, LsReason> {
    let (perms, rest) = field(line).ok_or(LsReason::TooFewFields)?;
    let (_links, rest) = field(rest).ok_or(LsReason::TooFewFields)?;
    let (owner, rest) = field(rest).ok_or(LsReason::TooFewFields)?;
    let (group, rest) = field(rest).ok_or(LsReason::TooFewFields)?;
    let (size_field, mut rest) = field(rest).ok_or(LsReason::TooFewFields)?;

    let pchars: Vec<char> = perms.chars().collect();
    if pchars.len() < 10 {
        return Err(LsReason::BadPermissions);
    }
    let kind = match pchars.first() {
        Some('-') => LsKind::File,
        Some('d') => LsKind::Dir,
        Some('l') => LsKind::Symlink,
        Some('c' | 'b' | 'p' | 's' | 'D' | 'P') => LsKind::Other,
        _ => return Err(LsReason::BadPermissions),
    };
    let mode = parse_mode(&pchars).ok_or(LsReason::BadPermissions)?;

    let size = if matches!(pchars.first(), Some('c' | 'b')) || size_field.ends_with(',') {
        // Device files print `major, minor` instead of a size.
        if size_field.ends_with(',') {
            let (_minor, r) = field(rest).ok_or(LsReason::TooFewFields)?;
            rest = r;
        }
        0
    } else {
        size_field.parse::<u64>().map_err(|_| LsReason::BadSize)?
    };

    let (mtime, approximate, rest) = match flavour {
        LsFlavour::GnuEpoch => {
            let (epoch, r) = field(rest).ok_or(LsReason::TooFewFields)?;
            (
                epoch.parse::<i64>().map_err(|_| LsReason::BadDate)?,
                false,
                r,
            )
        }
        LsFlavour::Plain => {
            let (mon, r) = field(rest).ok_or(LsReason::TooFewFields)?;
            let (day, r) = field(r).ok_or(LsReason::TooFewFields)?;
            let (last, r) = field(r).ok_or(LsReason::TooFewFields)?;
            (
                plain_mtime(mon, day, last, current_year).ok_or(LsReason::BadDate)?,
                true,
                r,
            )
        }
    };

    // Exactly one separator follows the date; the rest is the name, verbatim.
    let full = rest.strip_prefix(' ').unwrap_or(rest);
    if full.is_empty() {
        return Err(LsReason::EmptyName);
    }
    let (name, link_target) = match kind {
        LsKind::Symlink => match full.rsplit_once(" -> ") {
            Some((n, t)) if !n.is_empty() => (n, Some(t.to_string())),
            _ => (full, None),
        },
        _ => (full, None),
    };
    let (name, link_target) = if flavour == LsFlavour::GnuEpoch {
        (unescape_gnu(name), link_target.map(|t| unescape_gnu(&t)))
    } else {
        (name.to_string(), link_target)
    };
    if name == "." || name == ".." {
        return Ok(None);
    }
    Ok(Some(LsEntry {
        kind,
        mode,
        size,
        owner: owner.to_string(),
        group: group.to_string(),
        mtime,
        approximate_mtime: approximate,
        name,
        link_target,
    }))
}

/// Undoes GNU `ls --quoting-style=escape`: `\n`, `\t`, `\`, `\ ` and the octal
/// `\NNN` of a byte (a non-ASCII byte under `LC_ALL=C`). The bytes are read as
/// UTF-8, lossily. An escape this does not know stays as written.
fn unescape_gnu(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' || i + 1 >= bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        let next = bytes[i + 1];
        let simple = match next {
            b'n' => Some(b'\n'),
            b't' => Some(b'\t'),
            b'r' => Some(b'\r'),
            b'a' => Some(7),
            b'b' => Some(8),
            b'f' => Some(12),
            b'v' => Some(11),
            b'\\' | b' ' | b'"' | b'\'' => Some(next),
            _ => None,
        };
        if let Some(byte) = simple {
            out.push(byte);
            i += 2;
        } else if (b'0'..=b'7').contains(&next) {
            let digits = bytes[i + 1..]
                .iter()
                .take(3)
                .take_while(|b| (b'0'..=b'7').contains(*b))
                .count();
            let value = bytes[i + 1..i + 1 + digits]
                .iter()
                .fold(0u32, |acc, b| acc * 8 + u32::from(b - b'0'));
            out.push((value & 0xFF) as u8);
            i += 1 + digits;
        } else {
            out.push(b'\\');
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_mode(p: &[char]) -> Option<u32> {
    let mut mode = 0u32;
    for (i, ch) in p.iter().enumerate().skip(1).take(9) {
        let bit = 1u32 << (9 - i);
        let special = match i {
            3 => 0o4000,
            6 => 0o2000,
            9 => 0o1000,
            _ => 0,
        };
        let expected = ['r', 'w', 'x'][(i - 1) % 3];
        match *ch {
            '-' => {}
            c if c == expected => mode |= bit,
            's' | 't' if special != 0 && expected == 'x' => mode |= bit | special,
            'S' | 'T' if special != 0 && expected == 'x' => mode |= special,
            _ => return None,
        }
    }
    Some(mode)
}

fn plain_mtime(mon: &str, day: &str, last: &str, current_year: i32) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|m| *m == mon)? as i64 + 1;
    let day: i64 = day.parse().ok().filter(|d| (1..=31).contains(d))?;
    let (year, hour, minute) = if let Some((h, m)) = last.split_once(':') {
        let h: i64 = h.parse().ok().filter(|h| (0..24).contains(h))?;
        let m: i64 = m.parse().ok().filter(|m| (0..60).contains(m))?;
        (i64::from(current_year), h, m)
    } else {
        let y: i64 = last.parse().ok().filter(|y| (1970..=9999).contains(y))?;
        (y, 0, 0)
    };
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60)
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
