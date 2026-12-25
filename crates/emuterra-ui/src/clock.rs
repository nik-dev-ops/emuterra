//! The date and the time on the status strip.
//!
//! ## Why this is not a dependency
//!
//! The status strip shows a date and a clock, and that is the entire requirement.
//! A date-and-time crate would be the normal answer and it is the wrong one here
//! for two reasons: the project takes no dependency that a system library could
//! satisfy (there is none involved, but the rule is about keeping the tree
//! auditable), and the conversion below is **about fifteen lines of arithmetic
//! with a name and a test**, which is cheaper to review than a transitive tree.
//!
//! ## The conversion
//!
//! [`civil_from_days`] is Howard Hinnant's `civil_from_days`, which turns a count
//! of days since 1970-01-01 into a year, month and day. It is exact for the whole
//! range `time_t` can hold and needs no lookup table, no leap-year rule of its own
//! and no timezone database.
//!
//! ## Local time, and **where the zone comes from**
//!
//! The bar shows the time **on this machine**, so the module has to know which zone
//! that is. It is tempting to say that *"there is no portable way to ask the kernel
//! for the local zone in safe Rust"*. **That premise is false**, and the cost of
//! believing it is a bar that is
//! two hours out on every machine that has never exported a non-standard variable:
//!
//! ```text
//! Windows capture taken at 16:10:40 local (Europe/Budapest):  the bar said 14:10:40
//! ```
//!
//! `from_unix` added [`utc_offset_seconds`], which read the environment variables
//! `UTC` and `GMT` — names no operating system sets — and returned **zero** when they
//! were unset. Zero is not "the zone is unknown": it is the offset, so the failure was
//! invisible. A bar two hours out looks exactly like a bar in the right zone if the
//! reader does not know which zone they are in.
//!
//! The zone is therefore resolved in this order, and **every step that produces
//! nothing leaves `known: false` rather than a number**:
//!
//!  1. **`UTC` / `GMT`** — the override that was always documented, and is still
//!     honoured because it is the one thing a person can change without restarting.
//!     Read on every call; it is two environment lookups.
//!  2. **unix:** the `TZ` environment variable, then `/etc/localtime`. `TZ` is three
//!     different things — an absolute path (`TZ=/etc/zoneinfo/Europe/Budapest`, the
//!     leading `:` being an implementation-defined extension), a zone name
//!     (`TZ=Europe/Budapest`), or a **POSIX rule** (`TZ=CET-1CEST,M3.5.0,M10.5.0/3`).
//!     Which one it is cannot be decided by the punctuation alone, because a POSIX
//!     rule contains a `/` too (`M10.5.0/3`), so the rule is parsed first and the name
//!     is tried only when the rule does not parse.
//!  3. **windows:** one call, `SystemTimeToTzSpecificLocalTime`, which converts a UTC
//!     instant into this machine's local one. Windows has no zoneinfo directory and
//!     no `TZ`; the zone is a registry value, and this is the only way to read it
//!     without guessing at it.
//!  4. Nothing found → `ZoneOffset { seconds: 0, known: false }`, and
//!     [`Stamp::time`] prints **` UTC`** so that the bar names what it could not do
//!     instead of being quietly wrong.
//!
//! ## Why the paths are not in the schema
//!
//! A setting called `ui.zoneinfo_dir`  <!-- named-keys: absent --> would be one that is
//! right exactly once and wrong everywhere else.
//!
//! ## Why the file is read once
//!
//! The status bar asks for the time **once per frame**. Re-reading and re-parsing a
//! zone file sixty times a second would be the single most expensive thing in this
//! module, and the zone does not change under a running process — so the parsed table
//! lives in a `OnceLock` and a frame costs an atomic load and a search. The one thing
//! that is **not** cached is the `UTC` / `GMT` override, which is the documented way to
//! change the answer.

/// A civil date and time, to the minute. The status strip does not show seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub seconds: u32,
    /// Whether [`offset_at`] actually found a zone. The bar says so when it did not.
    pub zone_known: bool,
}

impl Stamp {
    /// ``, which is what the usual first status segment shows.
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `08:31:04` — with the seconds other clients shows, because they are there.
    ///
    /// **` UTC` is appended when the zone was not found.** The bar is 8 characters
    /// wider in that case and that is the whole cost: the alternative is a clock that
    /// is confidently two hours out with nothing on the screen to explain it, which is
    /// the exact failure the rest of this file exists to remove. A zone that **was**
    /// found is not named — nobody needs `16:10:40 CEST` when their own system tray
    /// already says CEST.
    pub fn time(&self) -> String {
        let clock = format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.seconds);
        if self.zone_known {
            clock
        } else {
            format!("{clock} UTC")
        }
    }
}

/// The offset from UTC in seconds, and **whether anything said what it was**.
///
/// The second field is the one that was missing and the one that matters: an offset of
/// zero is a real answer for London in January and a wrong one for Budapest in July,
/// and nothing downstream could tell the two apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneOffset {
    pub seconds: i64,
    pub known: bool,
}

/// Days from 1970-01-01 to a civil date (Hinnant).
///
/// Public because it is the part that can be wrong, and a function that can be
/// wrong should be testable on its own.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    // Shift the epoch to 0000-03-01 so that the leap day is the last day of the
    // "year", and a 400- and a 100-year rule become one expression.
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The current local date and time, or `None` if the clock cannot be read.
///
/// `None` rather than a default: a status strip showing the epoch because
/// `SystemTime::now` failed would be a lie, and the caller can leave the segments
/// empty instead.
pub fn now() -> Option<Stamp> {
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as i64;
    Some(from_unix(unix))
}

/// [`Stamp`] from a count of seconds since 1970-01-01 UTC, in this machine's zone.
///
/// This is what the bar calls. The zone is [`offset_at`], and the whole defect was
/// that it was not.
pub fn from_unix(unix: i64) -> Stamp {
    from_unix_with(unix, offset_at(unix))
}

/// [`Stamp`] from a count of seconds since the epoch, **with the zone stated**.
///
/// The split is the point: the calendar is a function of the instant and the offset
/// alone, and the offset is the only part that depends on the machine. A caller that
/// states the zone — a test, or anything that wants UTC — gets the same answer
/// everywhere, and the calendar tests do not become tests about `TZ`.
pub fn from_unix_with(unix: i64, zone: ZoneOffset) -> Stamp {
    let local = unix + zone.seconds;
    // Division that floors, so a time before the epoch is still correct: `-1 / 86400`
    // is 0 in Rust, which would put 1969-12-31 23:59:59 on the 1st.
    let days = local.div_euclid(86_400);
    let secs_of_day = local.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    Stamp {
        year,
        month,
        day,
        hour: (secs_of_day / 3600) as u32,
        minute: ((secs_of_day % 3600) / 60) as u32,
        seconds: (secs_of_day % 60) as u32,
        zone_known: zone.known,
    }
}

/// The zone's offset from UTC at `unix`, and whether anything said what it was.
///
/// The resolution order is in the module comment. Every step that finds nothing leaves
/// `known: false`, and that is the difference between "this machine is in UTC" and
/// "nothing on this machine said".
pub fn offset_at(unix: i64) -> ZoneOffset {
    // Step 1 — the documented override, read on every call. It is cheap and it is the
    // only lever a person has without restarting the process.
    if let Some(seconds) = utc_override() {
        return ZoneOffset {
            seconds,
            known: true,
        };
    }
    // Steps 2 and 3 — one platform each. `unix` is passed in rather than read here so
    // that a caller can ask about any instant; the only per-frame caller asks about
    // "now" and passes the same value it used for the calendar.
    match platform::offset_at(unix) {
        Some(seconds) => ZoneOffset {
            seconds,
            known: true,
        },
        None => ZoneOffset {
            seconds: 0,
            known: false,
        },
    }
}

/// The offset from UTC in seconds, read from `UTC`/`GMT`, **or zero when unset**.
///
/// `UTC=+1` and `UTC=-05:30` are both understood, because those are the two forms in
/// the wild. **A zero from this function does not mean the machine is in UTC** — it
/// means nobody exported anything, which is the case on every Windows machine and on
/// every Linux machine that has not been told otherwise. That is what
/// [`utc_override`] is for: it returns `None` instead of a misleading number, and
/// [`offset_at`] is what the clock uses.
pub fn utc_offset_seconds() -> i64 {
    utc_override().unwrap_or(0)
}

/// Parses `+1`, `-05:30`, `+0130` into seconds.
pub fn parse_utc_offset(raw: &str) -> Option<i64> {
    let raw = raw.trim();
    let (sign, rest) = match raw.as_bytes().first() {
        Some(b'+') => (1i64, &raw[1..]),
        Some(b'-') => (-1i64, &raw[1..]),
        // No sign means the value is not an offset; refusing is better than
        // guessing that a bare "5" means "+05:00".
        _ => return None,
    };
    let rest = rest.trim();
    let (h, m, s) = match rest.split_once(':') {
        Some((h, m)) => (h, m, "0"),
        None => match rest.len() {
            // `+0130` and `+530` — hours and minutes with no separator. The three
            // digit form is `+530` = +05:30, so the hour is one digit there.
            //
            // **A one-digit hour is the common case and it is easy to forget.**
            // Accepting only 2 and 4 digits would make `UTC=+1`
            // return `None` and the clock silently fall back to UTC — which is
            // how a whole hour disappears on a machine that exports the most
            // ordinary offset there is.
            3 => (&rest[..1], &rest[1..], "0"),
            4 => (&rest[..2], &rest[2..], "0"),
            1 | 2 => (rest, "0", "0"),
            _ => return None,
        },
    };
    let hours: i64 = h.trim().parse().ok()?;
    let minutes: i64 = m.trim().parse().ok()?;
    let seconds: i64 = s.trim().parse().ok()?;
    if !(0..=23).contains(&hours) || !(0..=59).contains(&minutes) || !(0..=59).contains(&seconds) {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// The `UTC` / `GMT` environment override, or `None` when nobody exported one.
fn utc_override() -> Option<i64> {
    for key in ["UTC", "GMT"] {
        if let Ok(raw) = std::env::var(key) {
            if let Some(seconds) = parse_utc_offset(&raw) {
                return Some(seconds);
            }
        }
    }
    None
}

// --------------------------------------------------------------------------------------
// The two places the zone can be found, one per platform.
// --------------------------------------------------------------------------------------

#[cfg(unix)]
mod platform {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;

    use super::{PosixTz, Tzif};

    /// Where the zone files live.
    const ZONEINFO: &str = "/usr/share/zoneinfo";
    /// The symlink every unix keeps pointing at its own zone. On this machine
    /// `/etc/localtime -> /usr/share/zoneinfo/Europe/Budapest`.
    const LOCALTIME: &str = "/etc/localtime";

    /// The zone, read and parsed **once per process**.
    ///
    /// The bar asks once per frame, and the zone does not change under a running
    /// process. This is the whole reason the status strip costs an atomic load rather
    /// than a `read` of a 2 KB file sixty times a second.
    static ZONE: OnceLock<Option<Zone>> = OnceLock::new();

    /// Where a zone came from, parsed once.
    ///
    /// A `Zone` is either a **TZif file** — what `/etc/localtime` is on every unix — or
    /// a **POSIX rule**, which is what a TZif file's footer holds and what `TZ=` usually
    /// holds. Both answer the same question at one instant, which is why they are one
    /// enum and not two functions the caller has to choose between.
    #[derive(Debug)]
    enum Zone {
        Tzif(Tzif),
        Posix(PosixTz),
    }

    impl Zone {
        fn offset_at(&self, unix: i64) -> Option<i64> {
            match self {
                Zone::Tzif(table) => table.offset_at(unix),
                Zone::Posix(rules) => rules.offset_at(unix),
            }
        }
    }

    pub(super) fn offset_at(unix: i64) -> Option<i64> {
        ZONE.get_or_init(load).as_ref()?.offset_at(unix)
    }

    fn load() -> Option<Zone> {
        if let Ok(raw) = std::env::var("TZ") {
            if let Some(zone) = zone_from_tz(&raw) {
                return Some(zone);
            }
        }
        zone_from_file(Path::new(LOCALTIME))
    }

    /// `TZ` is one of three different things and the punctuation does not say which,
    /// because a POSIX rule contains a `/` as well (`M10.5.0/3`).
    ///
    ///  - an absolute path, optionally behind the implementation-defined leading `:`;
    ///  - a zone name, which is a path under [`ZONEINFO`];
    ///  - a POSIX rule, which is **tried first** for everything that is not an absolute
    ///    path, because a name never parses as a rule and a rule often looks like a
    ///    name.
    fn zone_from_tz(raw: &str) -> Option<Zone> {
        // glibc's own convention: `TZ=:Europe/Budapest` is the same zone, and the
        // colon is stripped rather than looked for as a path that cannot exist.
        let spec = raw.strip_prefix(':').unwrap_or(raw);
        if spec.is_empty() {
            // POSIX: an empty `TZ` means UTC. `posix_offset_at("")` is `None` — an
            // empty *rule* is not a rule — so this case is answered here, where the
            // environment's meaning is known.
            return Some(Zone::Posix(PosixTz {
                std: 0,
                dst: None,
                start: None,
                end: None,
            }));
        }
        if spec.starts_with('/') {
            return zone_from_file(Path::new(spec));
        }
        if let Some(rules) = PosixTz::parse(spec) {
            return Some(Zone::Posix(rules));
        }
        zone_from_name(spec)
    }

    /// `Europe/Budapest`, and the bare `Budapest`.
    fn zone_from_name(name: &str) -> Option<Zone> {
        // A `TZ` is an untrusted string and this is a path built out of it. `..` is
        // refused rather than normalised, because a zone name has no reason to contain
        // one and a file outside the zoneinfo directory is not a zone.
        if name.split('/').any(|part| part == "..") {
            return None;
        }
        zone_from_file(&zoneinfo_path(name))
    }

    fn zoneinfo_path(name: &str) -> PathBuf {
        let mut path = PathBuf::from(ZONEINFO);
        path.push(name);
        path
    }

    fn zone_from_file(path: &Path) -> Option<Zone> {
        let bytes = std::fs::read(path).ok()?;
        Some(Zone::Tzif(Tzif::parse(&bytes)?))
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;

    use super::{civil_from_days, days_from_civil};

    /// The offset from UTC in seconds at `unix`, by **asking Windows**.
    ///
    /// Windows has no zoneinfo directory and no `TZ`: the zone is a value in the
    /// registry, and the only way to read it without guessing is the one call below.
    /// Nothing is read from disk and nothing is cached, so a person who changes their
    /// time zone sees it on the next frame — which is the same reason the `UTC` /
    /// `GMT` override is re-read every call.
    pub(super) fn offset_at(unix: i64) -> Option<i64> {
        let days = unix.div_euclid(86_400);
        let seconds = unix.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        // A SYSTEMTIME's year is a `u16` on the Gregorian calendar and the calendar
        // arithmetic here is exact across the whole `i64` range, so a year that does
        // not fit is refused rather than truncated. A truncated year is a silently
        // wrong answer, which is the failure this module exists to remove.
        if !(1..=9999).contains(&year) {
            return None;
        }
        let utc = SYSTEMTIME {
            wYear: year as u16,
            wMonth: month as u16,
            // 1970-01-01 was a Thursday, which is 4 counting Sunday as 0.
            wDayOfWeek: ((days.rem_euclid(7) + 4) % 7) as u16,
            wDay: day as u16,
            wHour: (seconds / 3600) as u16,
            wMinute: ((seconds % 3600) / 60) as u16,
            wSecond: (seconds % 60) as u16,
            // Sub-second precision is not part of a UNIX timestamp and it cancels in
            // the subtraction below anyway.
            wMilliseconds: 0,
        };
        let mut local = utc;
        // SAFETY: a null `lptimezoneinformation` is the documented way to ask for the
        // zone this machine is in. Both pointers address live, fully initialised
        // locals of the exact type the signature names, and `local` is the same 16
        // bytes the API writes through `lplocaltime`.
        let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) };
        if ok == 0 {
            return None;
        }
        seconds_from_systemtime(&local)?.checked_sub(seconds_from_systemtime(&utc)?)
    }

    fn seconds_from_systemtime(stamp: &SYSTEMTIME) -> Option<i64> {
        if stamp.wYear == 0 || !(1..=12).contains(&stamp.wMonth) || stamp.wDay == 0 {
            return None;
        }
        let day = days_from_civil(
            i64::from(stamp.wYear),
            u32::from(stamp.wMonth),
            u32::from(stamp.wDay),
        );
        Some(
            day * 86_400
                + i64::from(stamp.wHour) * 3600
                + i64::from(stamp.wMinute) * 60
                + i64::from(stamp.wSecond),
        )
    }
}

#[cfg(not(any(unix, windows)))]
mod platform {
    pub(super) fn offset_at(_unix: i64) -> Option<i64> {
        // Neither platform's convention applies, so the honest answer is "not found"
        // and the bar prints ` UTC`.
        None
    }
}

// --------------------------------------------------------------------------------------
// The zone itself: a parsed TZif file, or a parsed POSIX rule.
// --------------------------------------------------------------------------------------

/// A parsed TZif file (RFC 8536).
///
/// ## What is kept and what is thrown away
///
/// The transition table and the footer's rule, and **nothing else**: the
/// designations, the leap seconds and the standard/wall indicators are all read past.
/// The abbreviation is not displayed and the leap seconds are not part of a UNIX
/// timestamp, and a zone file that is wrong about them is still right about the hour.
#[derive(Debug)]
struct Tzif {
    /// `(transition instant, offset in seconds east of UTC)`, strictly ascending.
    transitions: Vec<(i64, i64)>,
    /// The offset **before** the first transition.
    before_first: i64,
    /// The footer's rule — the specification of everything after the last transition.
    footer: Option<PosixTz>,
}

impl Tzif {
    fn offset_at(&self, unix: i64) -> Option<i64> {
        match self.transitions.last() {
            // **No transitions at all**: RFC 8536 §3.2 — the footer, or, when the
            // footer is empty and therefore carries no information, time type 0.
            None => self.after_last(unix).or(Some(self.before_first)),
            // **At or after the last transition**: the footer is the only
            // specification of local time there, and an empty footer says nothing.
            // `None` is the honest answer; the alternative is freezing the zone at the
            // last tabulated offset, which is right until the table runs out and then
            // is wrong by whatever the next rule change was.
            Some((last, _)) if unix >= *last => self.after_last(unix),
            // **Before the first transition**: the first standard time type. RFC 8536
            // words this as "the first time type (time type 0)", and for every
            // file `zic` writes the two are the same type — the standard ones are
            // written first. The first *standard* type is used here because it is the
            // rule that survives a file whose type 0 is a daylight type, which is the
            // one shape in which the two readings differ.
            Some(_) if unix < self.transitions[0].0 => Some(self.before_first),
            // **Inside the table**: the last transition at or before this instant. The
            // index is at least 1, because `unix` is not before the first transition.
            Some(_) => {
                let index = self.transitions.partition_point(|(at, _)| *at <= unix);
                Some(self.transitions[index - 1].1)
            }
        }
    }

    fn after_last(&self, unix: i64) -> Option<i64> {
        self.footer.as_ref()?.offset_at(unix)
    }

    /// Reads a version 1, 2, 3 or 4 file. Anything else is `None`.
    ///
    /// ## Why the version 1 block is walked and not indexed
    ///
    /// Its length is only in the counts, so it cannot be skipped by arithmetic — it
    /// has to be walked to be got past, which is the same walk that reads the version 2
    /// block, so the code is one function called twice rather than two functions. The
    /// v1 answers are then **thrown away**: RFC 8536 §4 says a reader "SHOULD ignore
    /// the version 1 header and data block except for the purpose of skipping over
    /// them", because its 32-bit times cannot express anything past 2038.
    fn parse(bytes: &[u8]) -> Option<Tzif> {
        if bytes.get(..4)? != b"TZif" {
            return None;
        }
        let version = *bytes.get(4)?;
        if version == 0 {
            let block = Block::read(bytes, 0, 4)?;
            return Some(Tzif {
                transitions: block.transitions,
                before_first: block.before_first,
                // No footer in a version 1 file: there was no room for one, which is
                // why every instant past the last transition answers `None`.
                footer: None,
            });
        }
        if !matches!(version, b'2' | b'3' | b'4') {
            return None;
        }
        // The version 1 block, walked for its length only. Its `end` is the first byte
        // **of the version 2 header**.
        let v2_at = Block::read(bytes, 0, 4)?.end;
        let v2 = Block::read(bytes, v2_at, 8)?;
        Some(Tzif {
            transitions: v2.transitions,
            before_first: v2.before_first,
            footer: footer(bytes, v2.end),
        })
    }
}

/// One data block: the header's counts, then the elements in RFC 8536 §3.2's order.
struct Block {
    transitions: Vec<(i64, i64)>,
    before_first: i64,
    /// The first byte **after** the block, which is where the next header or the
    /// footer begins.
    end: usize,
}

impl Block {
    /// `at` is the first byte of the **header**, and the block follows its 44 octets.
    fn read(bytes: &[u8], at: usize, time_size: usize) -> Option<Block> {
        if bytes.get(at..at + 4)? != b"TZif" {
            return None;
        }
        let counts = Counts::read(bytes, at)?;
        // **Every count is bounded by the file's own length before it is used as a
        // size.** A count is a four-octet unsigned number in a file a person may have
        // truncated, and `count * 8` on a count of 4 294 967 295 is 34 billion: this is
        // the arithmetic that turns a malformed file into a panic, and RFC 8536 §6
        // names it: "all counts should be checked when processing TZif objects".
        if counts.max() > bytes.len() {
            return None;
        }
        let mut pos = at.checked_add(44)?;
        let times = pos;
        pos = pos.checked_add(counts.timecnt.checked_mul(time_size)?)?;
        let types = pos;
        pos = pos.checked_add(counts.timecnt)?;
        let ttinfos = pos;
        pos = pos.checked_add(counts.typecnt.checked_mul(6)?)?;
        pos = pos.checked_add(counts.charcnt)?;
        pos = pos.checked_add(counts.leapcnt.checked_mul(time_size + 4)?)?;
        pos = pos.checked_add(counts.isstdcnt)?;
        pos = pos.checked_add(counts.isutcnt)?;
        if pos > bytes.len() {
            return None;
        }
        // Time type 0 must exist (RFC 8536 §3.1), and every transition's index must
        // be in range — a type index is a single octet read straight out of the file.
        if counts.typecnt == 0 {
            return None;
        }
        let mut offsets = Vec::with_capacity(counts.typecnt);
        let mut daylight = Vec::with_capacity(counts.typecnt);
        for index in 0..counts.typecnt {
            let at = ttinfos.checked_add(index.checked_mul(6)?)?;
            offsets.push(i64::from(be_i32(bytes, at)?));
            daylight.push(*bytes.get(at.checked_add(4)?)? == 1);
        }
        let mut transitions = Vec::with_capacity(counts.timecnt);
        for index in 0..counts.timecnt {
            let at = times.checked_add(index.checked_mul(time_size)?)?;
            let when = if time_size == 4 {
                i64::from(be_i32(bytes, at)?)
            } else {
                be_i64(bytes, at)?
            };
            let which = usize::from(*bytes.get(types.checked_add(index)?)?);
            transitions.push((when, *offsets.get(which)?));
        }
        let before_first = offsets
            .iter()
            .zip(daylight.iter())
            .find(|(_, is_dst)| !**is_dst)
            .map_or(offsets[0], |(offset, _)| *offset);
        Some(Block {
            transitions,
            before_first,
            end: pos,
        })
    }
}

/// The six counts of a TZif header (RFC 8536 §3.1).
struct Counts {
    isutcnt: usize,
    isstdcnt: usize,
    leapcnt: usize,
    timecnt: usize,
    typecnt: usize,
    charcnt: usize,
}

impl Counts {
    fn read(bytes: &[u8], at: usize) -> Option<Counts> {
        Some(Counts {
            isutcnt: be_u32(bytes, at.checked_add(20)?)? as usize,
            isstdcnt: be_u32(bytes, at.checked_add(24)?)? as usize,
            leapcnt: be_u32(bytes, at.checked_add(28)?)? as usize,
            timecnt: be_u32(bytes, at.checked_add(32)?)? as usize,
            typecnt: be_u32(bytes, at.checked_add(36)?)? as usize,
            charcnt: be_u32(bytes, at.checked_add(40)?)? as usize,
        })
    }

    fn max(&self) -> usize {
        self.isutcnt
            .max(self.isstdcnt)
            .max(self.leapcnt)
            .max(self.timecnt)
            .max(self.typecnt)
            .max(self.charcnt)
    }
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes([four[0], four[1], four[2], four[3]]))
}

fn be_i32(bytes: &[u8], at: usize) -> Option<i32> {
    let four = bytes.get(at..at.checked_add(4)?)?;
    Some(i32::from_be_bytes([four[0], four[1], four[2], four[3]]))
}

fn be_i64(bytes: &[u8], at: usize) -> Option<i64> {
    let eight = bytes.get(at..at.checked_add(8)?)?;
    let mut wide = [0u8; 8];
    wide.copy_from_slice(eight);
    Some(i64::from_be_bytes(wide))
}

/// The footer: `\n`, a POSIX TZ string, `\n` (RFC 8536 §3.3).
///
/// **An empty TZ string means "not available"**, not "UTC", and returns `None` — which
/// is also what a file truncated inside its footer returns, because the closing
/// newline is missing. That is the reason a half-read zone file answers nothing rather
/// than something.
fn footer(bytes: &[u8], at: usize) -> Option<PosixTz> {
    let rest = bytes.get(at..)?;
    if rest.len() < 2 || rest.first()? != &b'\n' || rest.last()? != &b'\n' {
        return None;
    }
    let inner = rest.get(1..rest.len() - 1)?;
    let text = std::str::from_utf8(inner).ok()?;
    if text.is_empty() {
        return None;
    }
    PosixTz::parse(text)
}

/// The offset from UTC in seconds at `unix`, from a TZif file's bytes.
///
/// Public because it is the only way to check this against a zone file without the
/// machine's own zone being involved, and the tests do exactly that.
pub fn tzif_offset_at(bytes: &[u8], unix: i64) -> Option<i64> {
    Tzif::parse(bytes)?.offset_at(unix)
}

// --------------------------------------------------------------------------------------
// A POSIX TZ string: `std offset [dst [offset] [,start[/time],end[/time]]]`.
// --------------------------------------------------------------------------------------

/// A parsed POSIX rule. All the offsets in it are **seconds east of UTC**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PosixTz {
    std: i64,
    dst: Option<i64>,
    start: Option<Rule>,
    end: Option<Rule>,
}

impl PosixTz {
    /// ## The three rules this has to get right
    ///
    ///  - **The sign is inverted.** What a POSIX offset says is how much to add to the
    ///    *local* time to arrive at UTC, so `CET-1` is east of Greenwich and `EST5` is
    ///    west. Every implementation that treats it as "the offset from UTC" is wrong
    ///    by twice its own offset.
    ///  - **The two transition times are in different zones.** The one that *starts*
    ///    daylight saving time is given in **standard** time and the one that ends it
    ///    in **daylight** time. Using standard time for both puts the end of summer an
    ///    hour late, and the bug shows up as a clock that is right for seven months.
    ///  - **The southern hemisphere wraps.** With DST starting in October and ending
    ///    in April the interval crosses new year, so "start < instant < end" inside one
    ///    year is never true and the answer is standard time all year — the opposite
    ///    of the truth. Three candidate years are tried instead.
    fn offset_at(&self, unix: i64) -> Option<i64> {
        let Some(dst) = self.dst else {
            return Some(self.std);
        };
        let (Some(start), Some(end)) = (self.start, self.end) else {
            // A zone that names its daylight saving time and gives no rule for when it
            // applies is a zone where it never applies. This is not `None`: the zone
            // is perfectly well specified, it just never uses the second offset.
            return Some(self.std);
        };
        let year = civil_from_days(unix.div_euclid(86_400)).0;
        for candidate in [year - 1, year, year + 1] {
            let from = self.instant(start, candidate, self.std);
            let to_this_year = self.instant(end, candidate, dst);
            // `to_this_year < from` is the southern hemisphere: this year's interval
            // started last October and does not end until next April.
            let to = if from > to_this_year {
                self.instant(end, candidate + 1, dst)
            } else {
                to_this_year
            };
            if unix >= from && unix < to {
                return Some(dst);
            }
        }
        Some(self.std)
    }

    /// The UTC instant at which the rule fires in `year`, given the zone the rule's
    /// time is written in.
    fn instant(&self, rule: Rule, year: i64, zone_offset: i64) -> i64 {
        rule.instant(year) - zone_offset
    }

    fn parse(tz: &str) -> Option<PosixTz> {
        let mut cursor = Cursor::new(tz);
        let _std_name = parse_name(&mut cursor)?;
        let std = parse_offset(&mut cursor)?;
        if cursor.done() {
            return Some(PosixTz {
                std,
                dst: None,
                start: None,
                end: None,
            });
        }
        let _dst_name = parse_name(&mut cursor)?;
        // The daylight offset is optional, and the only thing that can follow a name is
        // a sign or a digit — which is what makes this decidable without lookahead.
        let dst = if cursor.starts_offset() {
            parse_offset(&mut cursor)?
        } else {
            // POSIX: "if not specified, daylight saving time is one hour ahead".
            std + 3600
        };
        if !cursor.eat(b',') {
            return cursor.finished(PosixTz {
                std,
                dst: Some(dst),
                start: None,
                end: None,
            });
        }
        let start = Rule::parse(&mut cursor)?;
        if !cursor.eat(b',') {
            // One rule is not a pair, and a trailing comma is not a rule.
            return None;
        }
        let end = Rule::parse(&mut cursor)?;
        cursor.finished(PosixTz {
            std,
            dst: Some(dst),
            start: Some(start),
            end: Some(end),
        })
    }
}

/// The offset from UTC in seconds at `unix`, from a POSIX `TZ` string.
///
/// Public because it is the format `TZ=` usually holds and the format a TZif footer
/// holds, so a test can pin the rule parser without a file anywhere.
pub fn posix_offset_at(tz: &str, unix: i64) -> Option<i64> {
    PosixTz::parse(tz)?.offset_at(unix)
}

/// When a rule fires inside a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rule {
    day: DaySpec,
    /// Seconds into the day, counted from the rule's own day's local midnight. **May
    /// be negative or past 86 400**: `/ -2` is 22:00 the day before, and the `/24`
    /// that `America/Santiago` ships is midnight of the next day.
    at: i64,
}

/// The three day forms POSIX 8.3.2 defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DaySpec {
    /// `Mm.w.d` — month, week (1..5, where **5 is the last** such weekday), weekday
    /// with 0 = Sunday.
    MonthWeekDay { month: u32, week: u32, weekday: u32 },
    /// `Jn` — 1..365, **never counting 29 February**.
    Julian(u32),
    /// `n` — 0..365, counting 29 February.
    Zero(u32),
}

impl Rule {
    fn parse(cursor: &mut Cursor<'_>) -> Option<Rule> {
        let day = match cursor.peek()? {
            b'M' => {
                cursor.advance();
                let month = cursor.number(2)?;
                if cursor.eat(b'.') {
                    let week = cursor.number(1)?;
                    if !cursor.eat(b'.') {
                        return None;
                    }
                    let weekday = cursor.number(1)?;
                    if !(1..=12).contains(&month) || !(1..=5).contains(&week) || weekday > 6 {
                        return None;
                    }
                    DaySpec::MonthWeekDay {
                        month: month as u32,
                        week: week as u32,
                        weekday: weekday as u32,
                    }
                } else {
                    // `M3` on its own is not a rule.
                    return None;
                }
            }
            b'J' => {
                cursor.advance();
                let day = cursor.number(3)?;
                if !(1..=365).contains(&day) {
                    return None;
                }
                DaySpec::Julian(day as u32)
            }
            _ => {
                let day = cursor.number(3)?;
                if day > 365 {
                    return None;
                }
                DaySpec::Zero(day as u32)
            }
        };
        // The transition time is optional and defaults to 02:00. A second `/` is not
        // a second time.
        let at = if cursor.eat(b'/') {
            parse_rule_time(cursor)?
        } else {
            2 * 3600
        };
        Some(Rule { day, at })
    }

    /// The UTC instant of local midnight on the rule's day, in `year`.
    ///
    /// The day is resolved first and `at` is added afterwards, because `/ -2` and
    /// `/24` both reach outside the day the rule names.
    fn instant(&self, year: i64) -> i64 {
        let first_of_january = days_from_civil(year, 1, 1);
        let day = match self.day {
            DaySpec::MonthWeekDay {
                month,
                week,
                weekday,
            } => {
                let first = days_from_civil(year, month, 1);
                // 1970-01-01 was a Thursday, which is 4 counting Sunday as 0.
                let first_weekday = (first.rem_euclid(7) + 4) % 7;
                let mut offset = (i64::from(weekday) - first_weekday).rem_euclid(7);
                offset += i64::from(week - 1) * 7;
                // Week 5 means "the last such weekday in the month", which is
                // whatever is left after stepping back a week at a time.
                let length = days_in_month(year, month);
                while offset >= length {
                    offset -= 7;
                }
                first + offset
            }
            // `Jn` is 1..365 **without** 29 February, which is exactly "the first of
            // January plus n - 1 days" — in a leap year that lands on 1 March for
            // J60, as POSIX requires.
            DaySpec::Julian(n) => first_of_january + i64::from(n) - 1,
            // `n` is 0..365 **with** 29 February.
            DaySpec::Zero(n) => first_of_january + i64::from(n),
        };
        day * 86_400 + self.at
    }
}

/// `[-]hh[:mm[:ss]]`, default 02:00 when there is no `/` at all.
///
/// The hours range is RFC 8536 §3.3.1's `-167..=167` and **not** POSIX's unsigned
/// `0..24`, because real footers ship both ends of it: `America/Santiago` ends its
/// summer at `/24` and `<-03>3<-02>,M3.5.0/-2,M10.5.0/-1` starts it at `/ -2`. A
/// parser that refuses those does not read the files the system's own zone is in.
fn parse_rule_time(cursor: &mut Cursor<'_>) -> Option<i64> {
    let sign = if cursor.eat(b'-') { -1 } else { 1 };
    let hours = cursor.number(3)?;
    let minutes = if cursor.eat(b':') {
        cursor.number(2)?
    } else {
        0
    };
    let seconds = if cursor.eat(b':') {
        cursor.number(2)?
    } else {
        0
    };
    if hours > 167 || minutes > 59 || seconds > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// `[+|-]hh[:mm[:ss]]`, and the answer is **seconds east of UTC**.
///
/// The sign is the POSIX one and it is the single most common thing to get wrong: the
/// string says what to add to the local time to reach UTC, so `CET-1` is **+1 hour
/// east** and `EST5` is 5 hours west.
fn parse_offset(cursor: &mut Cursor<'_>) -> Option<i64> {
    let sign = if cursor.eat(b'+') {
        1
    } else if cursor.eat(b'-') {
        -1
    } else {
        1
    };
    let hours = cursor.number(2)?;
    let minutes = if cursor.eat(b':') {
        cursor.number(2)?
    } else {
        0
    };
    let seconds = if cursor.eat(b':') {
        cursor.number(2)?
    } else {
        0
    };
    // POSIX caps an offset's hours at 24. Nothing in the wild is further, and a
    // two-digit number that is not in range is a rule that was never valid.
    if hours > 24 || minutes > 59 || seconds > 59 {
        return None;
    }
    // POSIX states the offset as what to add to local time to get UTC, so east of
    // Greenwich is the negation of it.
    Some(-sign * (hours * 3600 + minutes * 60 + seconds))
}

/// A zone abbreviation: three or more letters, or anything at all inside `<` `>`.
///
/// The quoted form is not decoration — `Asia/Kolkata` is written `<+0530>` because its
/// abbreviation is not alphabetic, and a parser that only accepts letters cannot read
/// it.
fn parse_name<'a>(cursor: &mut Cursor<'a>) -> Option<&'a str> {
    let bytes = cursor.bytes;
    let start = cursor.at;
    if bytes.get(start) == Some(&b'<') {
        let end = bytes[start + 1..].iter().position(|b| *b == b'>')? + start + 1;
        cursor.at = end + 1;
        return cursor.text(start + 1, end);
    }
    let mut end = start;
    while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
        end += 1;
    }
    // POSIX: three or more alphabetic characters.
    if end - start < 3 {
        return None;
    }
    cursor.at = end;
    cursor.text(start, end)
}

/// A byte cursor over the TZ string. Everything is a byte: the format is ASCII
/// (RFC 8536 §3.1) and a character boundary inside a UTF-8 string cannot matter here.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Cursor<'a> {
        Cursor {
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn advance(&mut self) {
        self.at += 1;
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    /// The next byte can only begin an offset if it is a sign or a digit; nothing else
    /// can follow an abbreviation, so this is what decides whether the optional
    /// daylight offset is there.
    fn starts_offset(&self) -> bool {
        matches!(self.peek(), Some(b'+' | b'-' | b'0'..=b'9'))
    }

    /// One to `max_digits` decimal digits, as a number. No digits is `None`.
    fn number(&mut self, max_digits: usize) -> Option<i64> {
        let start = self.at;
        while self.at < self.bytes.len() && self.at - start < max_digits {
            if !self.bytes[self.at].is_ascii_digit() {
                break;
            }
            self.at += 1;
        }
        if self.at == start {
            return None;
        }
        std::str::from_utf8(self.bytes.get(start..self.at)?)
            .ok()?
            .parse()
            .ok()
    }

    fn text(&self, from: usize, to: usize) -> Option<&'a str> {
        std::str::from_utf8(self.bytes.get(from..to)?).ok()
    }

    /// `Some(value)` only if the whole string has been consumed. Trailing rubbish is
    /// what makes `CET-1CEST,M3.5.0,M10.5.0/3/4` invalid rather than "close enough".
    fn finished<T>(&self, value: T) -> Option<T> {
        if self.done() {
            Some(value)
        } else {
            None
        }
    }
}

/// Days from 1970-01-01 to a civil date (Hinnant's inverse of [`civil_from_days`]).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u32; // [0, 399]
    let mp = if m > 2 { m - 3 } else { m + 9 }; // [0, 11]
    let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
    let doe = i64::from(yoe * 365 + yoe / 4 - yoe / 100 + doy);
    era * 146_097 + doe - 719_468
}

fn days_in_month(year: i64, month: u32) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}
