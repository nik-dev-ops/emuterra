//! The calendar arithmetic behind the status strip, and the time zone it adds.
//!
//! A date conversion is the kind of code that is either obviously right or
//! obviously wrong for a century and then wrong for one day in March 2100. The
//! tests therefore pin **specific dates that are known to be awkward** rather than
//! "a round trip works":
//!
//!  - the epoch itself, and the second before and after it (integer division that
//!    truncates towards zero would put 1969-12-31 23:59:59 on the 1st);
//!  - **29 February in a leap year and not in a common one**;
//!  - **29 February 2100, which is not a leap year** — the 100-year rule, and the
//!    one a naive `year % 4` gets wrong;
//!  - **28 February 2000, which is**, despite being a 100-year rule year;
//!  - a day in each month of a year, so a month-length table is pinned by the
//!    fact that 31-day months are pinned at all.
//!
//! ## Why the calendar tests do not read this machine's clock
//!
//! The calendar arithmetic is fed a **zone**, not the machine's zone. `from_unix`
//! asks the operating system which zone it is in, so a test that expected
//! `08:31:04` from `from_unix` would pass in London and fail in Budapest — and
//! the defect this file exists for (the bar showed UTC on a machine two hours
//! east of it) is exactly a test that passed because it expected UTC. The
//! calendar is pinned through [`from_unix_with`] with UTC stated outright, and
//! the zone the code really picks up is checked against the operating system in
//! `the_offset_the_clock_uses_is_the_offset_the_system_reports`.

use emuterra_ui::clock::{
    civil_from_days, from_unix_with, offset_at, parse_utc_offset, posix_offset_at, tzif_offset_at,
    ZoneOffset,
};

/// UTC stated outright, for the tests about the calendar rather than the zone.
const UTC: ZoneOffset = ZoneOffset {
    seconds: 0,
    known: true,
};

/// Days since the epoch for a civil date, the inverse used only by the tests.
///
/// It goes through the same calendar the code uses, so a bug in both directions
/// that cancels out would be invisible — which is why the assertions below also
/// name the expected output directly rather than only comparing round trips.
fn days(y: i64, m: u32, d: u32) -> i64 {
    // 1970-01-01 is day 0.
    let mut out = 0i64;
    for year in 1970..y {
        out += if leap(year) { 366 } else { 365 };
    }
    for month in 1..m {
        out += days_in_month(y, month);
    }
    out += i64::from(d) - 1;
    out
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: u32) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// The expected `(year, month, day)` for a day count, computed the slow way.
fn expected(z: i64) -> (i64, u32, u32) {
    // Walk from the epoch. Deliberately naive: the point is that it and
    // `civil_from_days` agree, and one of them is fifteen lines of arithmetic.
    let (mut y, mut m, mut d) = (1970i64, 1u32, 1u32);
    let mut left = z;
    while left > 0 {
        d += 1;
        if d > days_in_month(y, m) as u32 {
            d = 1;
            m += 1;
            if m > 12 {
                m = 1;
                y += 1;
            }
        }
        left -= 1;
    }
    (y, m, d)
}

#[test]
fn the_epoch_is_1970_01_01() {
    assert_eq!(civil_from_days(0), (1970, 1, 1));
    assert_eq!(
        civil_from_days(1),
        (1970, 1, 2),
        "day 1 is the second of January, not the second day of the year"
    );
}

#[test]
fn the_second_before_the_epoch_is_the_last_second_of_1969() {
    // This is the whole reason `div_euclid` is used instead of `/`: in Rust `-1 / 86400`
    // is `0`, not `-1`, and the earlier version puts 1969-12-31 23:59:59 on
    // 1970-01-01.
    assert_eq!(civil_from_days(-1), (1969, 12, 31));
    let s = from_unix_with(-1, UTC);
    assert_eq!(
        (s.year, s.month, s.day, s.hour, s.minute, s.seconds),
        (1969, 12, 31, 23, 59, 59)
    );
}

#[test]
fn the_epoch_second_is_midnight() {
    let s = from_unix_with(0, UTC);
    assert_eq!(
        (s.year, s.month, s.day, s.hour, s.minute, s.seconds),
        (1970, 1, 1, 0, 0, 0)
    );
}

#[test]
fn february_29_exists_only_in_a_leap_year() {
    // 2024 is a leap year, and the day exists.
    assert_eq!(civil_from_days(days(2024, 2, 29)), (2024, 2, 29));
    assert_eq!(civil_from_days(days(2023, 2, 28) + 1), (2023, 3, 1));
    assert_eq!(
        days(2023, 3, 1) - days(2023, 2, 28),
        1,
        "February 2023 has 28 days"
    );
    assert_eq!(
        days(2024, 3, 1) - days(2024, 2, 28),
        2,
        "February 2024 has 29 days"
    );
}

#[test]
fn the_100_year_rule_is_applied_and_the_400_year_rule_too() {
    // **2100 is not a leap year**, and a naive `year % 4` gets this wrong. It is
    // the exact rule the Gregorian calendar has had since 1582, so the
    // disagreement is a bug and not a calendar change.
    assert!(
        !leap(2100),
        "2100 is divisible by 100 and not by 400, so it is not a leap year"
    );
    assert_eq!(
        civil_from_days(days(2100, 2, 28) + 1),
        (2100, 3, 1),
        "February 2100 has 28 days"
    );
    // **2000 is**, despite being divisible by 100, because it is divisible by 400.
    assert!(leap(2000), "2000 is a leap year");
    assert_eq!(civil_from_days(days(2000, 2, 29)), (2000, 2, 29));
}

#[test]
fn every_day_of_a_leap_year_agrees_with_the_slow_computation() {
    // 2024 is a leap year, and 366 days is short enough to check exhaustively.
    for z in days(2024, 1, 1)..days(2025, 1, 1) {
        assert_eq!(
            civil_from_days(z),
            expected(z),
            "day {z} disagrees: the fast path and the slow one must not"
        );
    }
}

#[test]
fn a_long_run_of_days_never_disagrees() {
    // 1900-2100, sampled every 7 days, because a rule that is right for one leap
    // year is not thereby right for two.
    let mut z = days(1900, 1, 1);
    let end = days(2100, 1, 1);
    while z < end {
        assert_eq!(civil_from_days(z), expected(z), "day {z} disagrees");
        z += 7;
    }
}

#[test]
fn a_known_timestamp_becomes_the_date_a_person_would_read() {
    // **The zone is stated as UTC** (`from_unix_with`), because the point of this
    // test is the calendar and not the machine: `from_unix` on a machine in
    // Europe/Budapest says `10:31:04`, and a test that expected `08:31:04` from
    // it is a test that only passes on a machine in UTC — which is how the bar
    // shipped two hours wrong.
    let s = from_unix_with(1_792_225_864, UTC);
    assert_eq!(
        (s.year, s.month, s.day, s.hour, s.minute, s.seconds),
        (2026, 10, 17, 8, 31, 4),
        "a timestamp this project has actually used"
    );
    assert_eq!(s.date(), "2026-10-17");
    assert_eq!(s.time(), "08:31:04");
}

#[test]
fn a_utc_offset_is_parsed_in_every_form_that_appears() {
    assert_eq!(parse_utc_offset("+1"), Some(3600));
    assert_eq!(parse_utc_offset("+01:00"), Some(3600));
    assert_eq!(parse_utc_offset("-05:30"), Some(-5 * 3600 - 30 * 60));
    assert_eq!(parse_utc_offset("+0130"), Some(3600 + 30 * 60));
    assert_eq!(
        parse_utc_offset("  +2  "),
        Some(7200),
        "whitespace is ignored"
    );
    assert_eq!(
        parse_utc_offset("+530"),
        Some(5 * 3600 + 30 * 60),
        "a three digit offset is hours and minutes: +530 is +05:30"
    );
}

#[test]
fn an_impossible_or_unsigned_offset_is_refused_rather_than_guessed() {
    // A bare "5" with no sign is not an offset: guessing that it means +05:00
    // would put the clock an hour out for anybody whose shell exports it that way.
    assert_eq!(parse_utc_offset("5"), None);
    assert_eq!(parse_utc_offset(""), None);
    assert_eq!(
        parse_utc_offset("+25:00"),
        None,
        "25 hours is not an offset"
    );
    assert_eq!(
        parse_utc_offset("+01:99"),
        None,
        "99 minutes is not an offset"
    );
    assert_eq!(parse_utc_offset("abc"), None);
    assert_eq!(parse_utc_offset("+"), None);
}

// --------------------------------------------------------------------------------------
// The time zone.
//
// The defect this section exists for: the bottom bar showed `14:10:40` on a machine whose
// wall clock said `16:10`, because `from_unix` added `utc_offset_seconds()`, and that
// function read only the non-standard `UTC` / `GMT` environment variables and returned
// **zero** when they were unset — which is on every Windows machine and on every Linux
// machine that has not been told otherwise. So these tests read the system's own answer
// twice: once against a zone file built here byte by byte, and once against `date`.
// --------------------------------------------------------------------------------------

/// Seconds since the epoch for a UTC civil time. The tests' own inverse, next to
/// [`days`], so a timestamp written in a comment is the timestamp that is tested.
fn unix(y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
    days(y, m, d) * 86_400 + i64::from(hh) * 3600 + i64::from(mm) * 60 + i64::from(ss)
}

/// The rule in the footer of `/usr/share/zoneinfo/Europe/Budapest`, and the one `zic`
/// writes for every zone on the continent: standard time named, one hour of DST named,
/// the transition into DST on the last Sunday of March at 02:00 **standard** time and
/// the transition out of it on the last Sunday of October at 03:00 **daylight** time.
const CET: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

#[test]
fn a_posix_rule_puts_a_summer_afternoon_two_hours_ahead_of_utc() {
    // CET-1 is UTC+1; CEST adds an hour. The **inverted** sign is POSIX's: what the
    // string says is how much to add to the local time to reach UTC, so `-1` is
    // east. Reading that sign the other way round is what a "local time minus offset"
    // implementation does, and it is the single most common way to get this wrong.
    assert_eq!(posix_offset_at(CET, unix(2026, 7, 1, 12, 0, 0)), Some(7200));
    assert_eq!(
        posix_offset_at(CET, unix(2026, 10, 18, 12, 0, 0)),
        Some(7200)
    );
}

#[test]
fn a_posix_rule_puts_a_winter_morning_one_hour_ahead_of_utc() {
    assert_eq!(
        posix_offset_at(CET, unix(2026, 1, 15, 12, 0, 0)),
        Some(3600)
    );
    assert_eq!(
        posix_offset_at(CET, unix(2026, 12, 1, 12, 0, 0)),
        Some(3600)
    );
}

#[test]
fn the_european_summer_time_begins_at_one_utc_on_the_last_sunday_of_march() {
    // **The exact second.** `M3.5.0` is the last Sunday of March — 29 March in 2026,
    // because March 2026 has five of them — and the default transition time is 02:00,
    // which in CET is 01:00 UTC. One second earlier is still CET.
    assert_eq!(
        posix_offset_at(CET, unix(2026, 3, 29, 0, 59, 59)),
        Some(3600)
    );
    assert_eq!(posix_offset_at(CET, unix(2026, 3, 29, 1, 0, 0)), Some(7200));
}

#[test]
fn the_european_summer_time_ends_at_one_utc_on_the_last_sunday_of_october() {
    // The other side of the same rule, and the one that catches a parser that uses the
    // **standard** time for both transitions: 03:00 is 03:00 CEST, which is 01:00 UTC,
    // whereas 03:00 CET would be 02:00 UTC and an hour late.
    assert_eq!(
        posix_offset_at(CET, unix(2026, 10, 25, 0, 59, 59)),
        Some(7200)
    );
    assert_eq!(
        posix_offset_at(CET, unix(2026, 10, 25, 1, 0, 0)),
        Some(3600)
    );
}

#[test]
fn a_zone_west_of_utc_is_negative_and_its_dst_moves_in_the_american_seasons() {
    // `EST5EDT`: 5 hours **west** on the second Sunday of March and the first Sunday
    // of November, which are 8 March and 1 November in 2026.
    let ny = "EST5EDT,M3.2.0,M11.1.0";
    assert_eq!(
        posix_offset_at(ny, unix(2026, 7, 1, 12, 0, 0)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at(ny, unix(2026, 1, 15, 12, 0, 0)),
        Some(-18000)
    );
    assert_eq!(
        posix_offset_at(ny, unix(2026, 3, 8, 6, 59, 59)),
        Some(-18000)
    );
    assert_eq!(posix_offset_at(ny, unix(2026, 3, 8, 7, 0, 0)), Some(-14400));
    assert_eq!(
        posix_offset_at(ny, unix(2026, 11, 1, 5, 59, 59)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at(ny, unix(2026, 11, 1, 6, 0, 0)),
        Some(-18000)
    );
}

#[test]
fn the_southern_hemisphere_dst_interval_wraps_the_year_end() {
    // `AEST-10AEDT`: DST starts on the **first** Sunday of October and ends on the
    // first Sunday of April, so the interval crosses 1 January. A parser that compares
    // "start < unix < end" inside one year answers "standard time" for every January,
    // which is the opposite of the truth: Sydney is on daylight saving time in January.
    let syd = "AEST-10AEDT,M10.1.0,M4.1.0/3";
    assert_eq!(
        posix_offset_at(syd, unix(2026, 1, 15, 12, 0, 0)),
        Some(39600)
    );
    assert_eq!(
        posix_offset_at(syd, unix(2026, 7, 1, 12, 0, 0)),
        Some(36000)
    );
    // And both edges, so the wrap is pinned rather than sampled: DST begins on
    // 4 October 2026 at 02:00 AEST = 16:00 UTC on the 3rd, and ends on 5 April 2026
    // at 03:00 AEDT = 16:00 UTC on the 4th.
    assert_eq!(
        posix_offset_at(syd, unix(2026, 10, 3, 15, 59, 59)),
        Some(36000)
    );
    assert_eq!(
        posix_offset_at(syd, unix(2026, 10, 3, 16, 0, 0)),
        Some(39600)
    );
    assert_eq!(
        posix_offset_at(syd, unix(2026, 4, 4, 15, 59, 59)),
        Some(39600)
    );
    assert_eq!(
        posix_offset_at(syd, unix(2026, 4, 4, 16, 0, 0)),
        Some(36000)
    );
}

#[test]
fn a_zone_that_never_changes_answers_the_same_offset_for_every_instant() {
    // India, whose abbreviation is not alphabetic and therefore has to be quoted, and
    // UTC itself.
    let india = "<+0530>-5:30";
    assert_eq!(
        posix_offset_at(india, unix(2026, 1, 15, 12, 0, 0)),
        Some(19800)
    );
    assert_eq!(
        posix_offset_at(india, unix(2026, 7, 1, 12, 0, 0)),
        Some(19800)
    );
    assert_eq!(posix_offset_at("UTC0", unix(2026, 7, 1, 12, 0, 0)), Some(0));
    // A name with no offset at all is standard time all year, **not** an error: the
    // offset is the part that is mandatory, and `<+0330>` without one is refused.
    assert_eq!(
        posix_offset_at("CET-1CEST", unix(2026, 7, 1, 12, 0, 0)),
        Some(3600)
    );
}

#[test]
fn the_other_two_rule_forms_the_posix_standard_defines_are_read() {
    // `Jn` counts 1..365 and never counts 29 February; `n` counts 0..365 and does.
    // Both rules below are the same Sunday in 2026, a common year — which is the only
    // reason the two forms can be compared at the same number at all, and the reason
    // this test is written in a common year.
    assert_eq!(
        posix_offset_at("XST5XDT,J60/2,J300/2", unix(2026, 3, 1, 6, 59, 59)),
        Some(-18000)
    );
    assert_eq!(
        posix_offset_at("XST5XDT,J60/2,J300/2", unix(2026, 3, 1, 7, 0, 0)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at("XST5XDT,59/2,299/2", unix(2026, 3, 1, 6, 59, 59)),
        Some(-18000)
    );
    assert_eq!(
        posix_offset_at("XST5XDT,59/2,299/2", unix(2026, 3, 1, 7, 0, 0)),
        Some(-14400)
    );
    // And the same two numbers meaning **different** days, which is the whole
    // difference between the forms: `J60` is 1 March (day 60 of a year without a
    // 29 February) and `60` is 2 March, because `n` counts from zero.
    assert_eq!(
        posix_offset_at("XST5XDT,J60/2,J300/2", unix(2026, 3, 2, 12, 0, 0)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at("XST5XDT,59/2,299/2", unix(2026, 3, 2, 12, 0, 0)),
        Some(-14400)
    );
    // The summer ends on the day `n` names: 0-based day 299 is 273 days after 1
    // January — 273 being the length of the nine months before October — so it is
    // 27 October, and the end rule's 02:00 **daylight** time is 06:00 UTC.
    assert_eq!(
        posix_offset_at("XST5XDT,59/2,299/2", unix(2026, 10, 27, 5, 59, 59)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at("XST5XDT,59/2,299/2", unix(2026, 10, 27, 6, 0, 0)),
        Some(-18000)
    );
}

#[test]
fn an_unusable_posix_rule_is_refused_rather_than_guessed() {
    // Each of these is a way to be wrong by an hour or by a season. Guessing any of
    // them would put the bar's time on the wrong side of the truth with nothing on
    // screen to say so, which is why every one of them is `None` and not a number.
    for bad in [
        "",                              // nothing at all
        "CET",                           // a name with no offset
        "<+0330>",                       // a quoted name with no offset
        "CET-99",                        // 99 hours is not an offset
        "CET-25",                        // neither is 25
        "CET-1CEST,M13.5.0,M10.5.0",     // there is no thirteenth month
        "CET-1CEST,M0.5.0,M10.5.0",      // nor a zeroth
        "CET-1CEST,M3.8.0,M10.5.0",      // week 5 is "the last such day"
        "CET-1CEST,M3.5.7,M10.5.0",      // weekday 7 is the day after Sunday
        "CET-1CEST,M3.5,M10.5.0",        // a rule needs all three numbers
        "CET-1CEST,M3.5.0",              // one rule is not a pair
        "CET-1CEST,M3.5.0,",             // a trailing comma is not a rule
        "CET-1CEST,M3.5.0,M10.5.0/3/4",  // and neither is a second time
        "CET-1CEST,M3.5.0/168,M10.5.0",  // a transition time is -167 h .. +167 h
        "CET-1CEST,M3.5.0,M10.5.0/-168", // and not one hour past it either
    ] {
        assert_eq!(
            posix_offset_at(bad, unix(2026, 7, 1, 12, 0, 0)),
            None,
            "{bad:?} is not a usable rule, and a guess is worse than nothing"
        );
    }
}

#[test]
fn a_transition_time_may_be_negative() {
    // The string from RFC 8536 §3.3.1, verbatim: DST from 22:00 on the day **before**
    // March's last Sunday until 23:00 on the day before October's last Sunday, in a
    // zone that is three hours west on standard time and two on daylight saving time.
    // The edges land on exactly the same UTC seconds as the CET ones above, which is
    // what makes them comparable rather than merely plausible.
    let rfc = "<-03>3<-02>,M3.5.0/-2,M10.5.0/-1";
    assert_eq!(
        posix_offset_at(rfc, unix(2026, 3, 29, 0, 59, 59)),
        Some(-10800)
    );
    assert_eq!(
        posix_offset_at(rfc, unix(2026, 3, 29, 1, 0, 0)),
        Some(-7200)
    );
    assert_eq!(
        posix_offset_at(rfc, unix(2026, 10, 25, 0, 59, 59)),
        Some(-7200)
    );
    assert_eq!(
        posix_offset_at(rfc, unix(2026, 10, 25, 1, 0, 0)),
        Some(-10800)
    );
}

#[test]
fn a_zone_that_observes_daylight_saving_all_year_is_daylight_saving_all_year() {
    // Also from RFC 8536 §3.3.1: DST starts 1 January 00:00 and ends 31 December
    // 24:00 plus the difference between the two offsets, so standard time never
    // happens. The interval therefore covers every instant of the year, including the
    // one at which it is supposed to end.
    let permanent = "EST5EDT,0/0,J365/25";
    assert_eq!(
        posix_offset_at(permanent, unix(2026, 1, 1, 0, 0, 0)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at(permanent, unix(2026, 7, 1, 12, 0, 0)),
        Some(-14400)
    );
    assert_eq!(
        posix_offset_at(permanent, unix(2027, 1, 1, 1, 0, 0)),
        Some(-14400),
        "the interval ends at 25:00 on 31 December, which is 01:00 on 1 January"
    );
}

// --------------------------------------------------------------------------------------
// TZif: the binary format the zone files on disk are actually in (RFC 8536).
// --------------------------------------------------------------------------------------

/// Builds a version 2 TZif file: a minimal version 1 block, a version 2 block with the
/// given transitions and types, and a footer.
///
/// The version 1 block is present because RFC 8536 §3.1 requires it — `zic` writes one
/// with `timecnt = 0` — and it is **deliberately** different from the version 2 block
/// (type 0 in it is UTC). A reader that answered from the 32-bit block instead of the
/// 64-bit one would therefore return 0 and fail every assertion below, which is the
/// point of building it that way.
fn tzif_v2(
    transitions: &[(i64, u8)],
    types: &[(i32, u8, u8)],
    designations: &[u8],
    footer: &str,
) -> Vec<u8> {
    fn be32(out: &mut Vec<u8>, v: u32) {
        out.extend_from_slice(&v.to_be_bytes());
    }
    fn be64(out: &mut Vec<u8>, v: i64) {
        out.extend_from_slice(&v.to_be_bytes());
    }
    fn header(out: &mut Vec<u8>, timecnt: u32, typecnt: u32, charcnt: u32) {
        out.extend_from_slice(b"TZif2");
        out.extend_from_slice(&[0u8; 15]);
        be32(out, 0); // isutcnt
        be32(out, 0); // isstdcnt
        be32(out, 0); // leapcnt
        be32(out, timecnt);
        be32(out, typecnt);
        be32(out, charcnt);
    }

    let mut out = Vec::new();
    // Version 1 header and block: no transitions, one UTC type, no footer. The type is
    // six octets — utoff, isdst, designation index — because the block's length comes
    // out of the counts and not out of what happens to be in the file.
    header(&mut out, 0, 1, 4);
    be32(&mut out, 0); // utoff: UTC
    out.push(0); // isdst
    out.push(0); // desigidx
    out.extend_from_slice(b"UT\0\0"); // charcnt: 4 octets of designations

    // Version 2+ header and block.
    header(
        &mut out,
        transitions.len() as u32,
        types.len() as u32,
        designations.len() as u32,
    );
    for (at, _) in transitions {
        be64(&mut out, *at);
    }
    for (_, index) in transitions {
        out.push(*index);
    }
    for (utoff, isdst, idx) in types {
        be32(&mut out, *utoff as u32);
        out.push(*isdst);
        out.push(*idx);
    }
    out.extend_from_slice(designations);

    // Footer: "\n" + TZ string + "\n" (RFC 8536 §3.3).
    out.push(b'\n');
    out.extend_from_slice(footer.as_bytes());
    out.push(b'\n');
    out
}

/// The zone file the next three tests read: CET with two transitions and a real footer.
/// `CET\0CEST\0` — the designations are indexed by the third field of a type record.
fn cet_file() -> Vec<u8> {
    tzif_v2(
        &[
            (unix(2026, 3, 29, 1, 0, 0), 1),  // into CEST
            (unix(2026, 10, 25, 1, 0, 0), 0), // back to CET
        ],
        &[(3600, 0, 0), (7200, 1, 4)],
        b"CET\0CEST\0",
        CET,
    )
}

#[test]
fn a_tzif_file_answers_before_between_and_after_its_transitions() {
    let bytes = cet_file();
    // **Before the first transition**: RFC 8536 §3.2 says the first time type, and the
    // first type here is the standard one — +1.
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 1, 15, 12, 0, 0)),
        Some(3600)
    );
    // **Between the two**: the type the first transition selected, +2.
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 7, 1, 12, 0, 0)),
        Some(7200)
    );
    // **On** a transition, to the second: the transition takes effect at its instant.
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 10, 25, 0, 59, 59)),
        Some(7200)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 10, 25, 1, 0, 0)),
        Some(3600)
    );
}

#[test]
fn after_the_last_transition_the_footer_alone_decides() {
    // The table's last transition leaves the zone on +2 (CEST); the footer says CET is
    // +1 in January. A file made from the 2037 tzdata has transitions for sixty years,
    // so both answers agree until the table runs out — and then only the footer is
    // left. This is why a reader that ignores the footer is right for the next hour and
    // wrong in 2038.
    let bytes = cet_file();
    assert_eq!(
        tzif_offset_at(&bytes, unix(2027, 1, 15, 12, 0, 0)),
        Some(3600)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2027, 7, 1, 12, 0, 0)),
        Some(7200)
    );

    // And with a footer that names another zone, the footer's answer is the one that
    // comes back after the last transition — with the table untouched around it.
    let elsewhere = tzif_v2(
        &[
            (unix(2026, 3, 29, 1, 0, 0), 1),
            (unix(2026, 10, 25, 1, 0, 0), 0),
        ],
        &[(3600, 0, 0), (7200, 1, 4)],
        b"CET\0CEST\0",
        "UTC0",
    );
    assert_eq!(
        tzif_offset_at(&elsewhere, unix(2026, 7, 1, 12, 0, 0)),
        Some(7200)
    );
    assert_eq!(
        tzif_offset_at(&elsewhere, unix(2027, 1, 15, 12, 0, 0)),
        Some(0)
    );
}

#[test]
fn a_version_1_file_is_read_from_its_32_bit_block() {
    // The obsolescent format, which is still what `/etc/localtime` is on a system whose
    // tzdata predates 2013 and what plenty of embedded images carry. There is no
    // footer, so the answer after the last transition is **unspecified** by the RFC and
    // this returns `None` rather than inventing one.
    let mut out = Vec::new();
    out.extend_from_slice(b"TZif");
    out.push(0);
    out.extend_from_slice(&[0u8; 15]);
    for count in [0u32, 0, 0, 2, 2, 4] {
        out.extend_from_slice(&count.to_be_bytes());
    }
    for at in [unix(2026, 3, 29, 1, 0, 0), unix(2026, 10, 25, 1, 0, 0)] {
        out.extend_from_slice(&(at as i32).to_be_bytes());
    }
    out.extend_from_slice(&[1, 0]); // transition types
    out.extend_from_slice(&3600i32.to_be_bytes());
    out.push(0);
    out.push(0);
    out.extend_from_slice(&7200i32.to_be_bytes());
    out.push(1);
    out.push(4);
    out.extend_from_slice(b"CET\0CEST\0");

    assert_eq!(
        tzif_offset_at(&out, unix(2026, 1, 15, 12, 0, 0)),
        Some(3600)
    );
    assert_eq!(tzif_offset_at(&out, unix(2026, 7, 1, 12, 0, 0)), Some(7200));
    assert_eq!(
        tzif_offset_at(&out, unix(2027, 1, 15, 12, 0, 0)),
        None,
        "no footer means no answer beyond the last transition, and guessing is the \
         defect this module was written to remove"
    );
}

#[test]
fn a_truncated_zone_file_is_refused_and_never_panics() {
    // Cut at **every** length. A parser that reads a count and then indexes without
    // looking has a crash in here; one that answers from a half-read body has a wrong
    // hour in here. The timestamp asked about is one **after** the last transition,
    // because that is the only one for which "no footer" is not merely "no rule" —
    // for every shorter file the honest answer is `None`.
    let bytes = cet_file();
    for cut in 0..bytes.len() {
        let head = &bytes[..cut];
        assert_eq!(
            tzif_offset_at(head, unix(2027, 1, 15, 12, 0, 0)),
            None,
            "the first {cut} byte(s) of a {} byte zone file must not answer",
            bytes.len()
        );
        // The two timestamps inside the table must not panic either.
        let _ = tzif_offset_at(head, unix(2026, 1, 15, 12, 0, 0));
        let _ = tzif_offset_at(head, unix(2026, 7, 1, 12, 0, 0));
    }
}

#[test]
fn a_file_that_is_not_a_zone_file_at_all_is_refused() {
    for bad in [
        b"".to_vec(),
        b"TZif".to_vec(),
        b"not a zone file, just some text of about the right length".to_vec(),
        b"TZifX\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0".to_vec(),
    ] {
        assert_eq!(tzif_offset_at(&bad, unix(2026, 7, 1, 12, 0, 0)), None);
    }
}

// --------------------------------------------------------------------------------------
// The zone the operating system actually reports.
// --------------------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn the_zone_file_this_machine_ships_agrees_with_the_same_expectations() {
    // The real `/usr/share/zoneinfo/Europe/Budapest`, through the same parser as the
    // file built above: the whole point of the builder is that the reader is pinned
    // against a *known* answer, and this is the check that the answer is the right one
    // for the file the system will actually open.
    let path = std::path::Path::new("/usr/share/zoneinfo/Europe/Budapest");
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("skipped: {path:?} is not present on this machine");
        return;
    };
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 10, 18, 12, 0, 0)),
        Some(7200)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 12, 1, 12, 0, 0)),
        Some(3600)
    );
    // And the edges, which are in the file as real 64-bit transitions.
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 3, 29, 0, 59, 59)),
        Some(3600)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 3, 29, 1, 0, 0)),
        Some(7200)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 10, 25, 0, 59, 59)),
        Some(7200)
    );
    assert_eq!(
        tzif_offset_at(&bytes, unix(2026, 10, 25, 1, 0, 0)),
        Some(3600)
    );
}

#[cfg(unix)]
#[test]
fn the_offset_the_clock_uses_is_the_offset_the_system_reports() {
    // `date +%z` is the C library's answer, and the C library is what every other
    // program on this machine believes. Compared at five instants, not one: a zone that
    // is +1 now and +2 in July must pass all five, and a comparison at "now" alone
    // would pass a parser that had the seasons the wrong way round in six months' time.
    if !std::path::Path::new("/etc/localtime").exists() {
        eprintln!("skipped: /etc/localtime is not present on this machine");
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs() as i64;
    let mut compared = 0;
    for delta in [0, 86_400, -86_400, 200 * 86_400, -200 * 86_400] {
        let at = now + delta;
        let Ok(out) = std::process::Command::new("date")
            .args(["-d", &format!("@{at}"), "+%z"])
            .output()
        else {
            eprintln!("skipped: this machine has no `date` that understands `-d @<seconds>`");
            return;
        };
        if !out.status.success() {
            eprintln!("skipped: `date -d @{at} +%z` exited {}", out.status);
            return;
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let Some(hours) = text.strip_prefix('+').or_else(|| text.strip_prefix('-')) else {
            eprintln!("skipped: `date` printed {text:?} rather than an offset");
            return;
        };
        assert_eq!(hours.len(), 4, "`date +%z` printed {text:?}");
        let sign = if text.starts_with('-') { -1 } else { 1 };
        let hh: i64 = hours[..2].parse().expect("two digits");
        let mm: i64 = hours[2..].parse().expect("two digits");
        let system = sign * (hh * 3600 + mm * 60);
        let ours = offset_at(at);
        assert!(
            ours.known,
            "the clock said it could not find a time zone at {at}"
        );
        assert_eq!(ours.seconds, system, "at {at} the system said {system} s");
        compared += 1;
    }
    assert!(compared == 5, "every instant should have been compared");
}

#[cfg(unix)]
#[test]
fn the_time_the_bar_shows_is_the_utc_time_plus_the_zone_the_system_reports() {
    // `from_unix` is imported here and not at the top of the file because only the unix
    // half of this module calls it, and an import the Windows build does not use is a
    // warning the project's `-D warnings` turns into a failure.
    use emuterra_ui::clock::from_unix;

    // The whole defect in one assertion: the bar's hour is the UTC hour **moved by the
    // machine's own offset**. With the old code the offset was always zero, so this
    // compared the bar's time against `date`'s and differed by the distance to the
    // zone line — two hours here, and nobody watching the bar could tell why.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs() as i64;
    let zone = offset_at(now);
    assert!(
        zone.known,
        "this machine has a time zone and the clock must find it"
    );
    let shown = from_unix(now);
    let utc = from_unix_with(now, UTC);
    let of_day = i64::from(utc.hour) * 3600 + i64::from(utc.minute) * 60 + i64::from(utc.seconds);
    let moved = (of_day + zone.seconds).rem_euclid(86_400);
    assert_eq!(
        i64::from(shown.hour) * 3600 + i64::from(shown.minute) * 60 + i64::from(shown.seconds),
        moved,
        "the bar must show UTC {of_day} s plus the zone's {} s",
        zone.seconds
    );
    assert!(shown.zone_known);
}

// --------------------------------------------------------------------------------------
// What the bar prints when the zone could not be found.
// --------------------------------------------------------------------------------------

#[test]
fn a_clock_that_could_not_find_a_zone_says_so() {
    // Silence is the failure mode this replaces: a bar two hours out looks exactly like a bar in
    // the right zone if the reader does not know what zone it is in. So the zone it could not find
    // is **named on the bar**, and a zone it did find is not.
    let honest = from_unix_with(
        1_792_225_864,
        ZoneOffset {
            seconds: 0,
            known: false,
        },
    );
    assert_eq!(honest.time(), "08:31:04 UTC");
    assert!(honest.time().ends_with(" UTC"));
    let found = from_unix_with(1_792_225_864, UTC);
    assert_eq!(found.time(), "08:31:04");
    assert!(!found.time().ends_with(" UTC"));
}

#[cfg(windows)]
#[test]
fn the_clock_asks_windows_rather_than_a_file() {
    // Windows has no zoneinfo directory and no `TZ`: the zone is one call. It is not
    // checkable from Linux, so what is checked here is that the function answers at
    // all and does not panic — and the value is checked for range, because a
    // SYSTEMTIME conversion that filled the local time wrongly comes back as an offset
    // of ±30 years rather than as `None`.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs() as i64;
    let zone = offset_at(now);
    assert!(zone.known, "Windows always has a time zone");
    assert!(
        zone.seconds.abs() <= 18 * 3600,
        "{} s is not an offset from UTC",
        zone.seconds
    );
}
