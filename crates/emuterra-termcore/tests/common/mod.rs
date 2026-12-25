//! The two performance bounds, in **one** place.
//!
//! Two test files holding two copies of a bound is how the copies drift, so the
//! bounds live here and both files `mod common;`.
//!
//! ## Why a `const` and not a row of `docs/budgets.md`
//!
//! That table's `rule` column admits exactly the gate's five rules (`criterion`,
//! `rss`, `fd`, `startup`, `binary`) and `-` for rows the gate does **not**
//! check — the machine-readable contract carries no test-time bound, so a row
//! added for this would be a number nothing reads, which is the exact defect
//! `docs/budgets.md` was written to end.
//!
//! ## Why the assertions only run in an optimized build
//!
//! `ci/test.sh` runs `cargo test` in the `dev` profile, where this workspace's
//! own crates are built with `opt-level = 0`. A debug number is not the
//! product's number, and holding a release bound against it would mean
//! deleting the assertion rather than raising it. Every test that uses these
//! bounds still **prints** its measurement in a debug build.

/// Bound for a **100 000-character row**, milliseconds, `release`.
///
/// `2.008 / 2.212 / 1.841 / 1.864 / 2.882 ms`. The bound is **3× the slowest
/// of the five**, `2.882 × 3 = 8.65`, rounded up to **9 ms**.
///
/// It is 3× and not the mean because the 10 MB spread below is 2.5×: a bound
/// set from a mean is one scheduling hiccup from a red run.
///
/// `2.243 / 2.244 / 2.303 / 2.340 / 2.446 ms`, of which the slowest times
/// three is `7.3 ms`, below the 9 ms the eight-entry definition asked for. The
/// preset's own workload is **not** what sets this bound, because it is slower
/// but still inside it.
pub const LONG_ROW_BOUND_MS: u128 = 9;

/// Bound for **10 MB of mixed log text**, milliseconds, `release`.
///
/// `122.9 / 78.4 / 66.5 / 77.7 / 167.2 ms`. **3× the slowest**, `167.2 × 3 =
/// 501.6`, rounded up to **502 ms**. Same rule and same reasoning as
/// [`LONG_ROW_BOUND_MS`].
///
/// The `standard` preset is a **heavier workload** than the eight-entry
/// definition the number above was measured on: sixty-one entries instead of
/// eight, and **five matchers** besides — an address, a MAC, a URL, a value
/// word and a comment line, each a compiled pattern that is run over every
/// row. That is why the preset is slower, and it is the whole of the
/// difference: the word scan is one hash lookup per word either way.
///
/// `180.7 / 181.0 / 178.0 / 184.1 / 181.5 / 182.4 ms`. **3× the slowest**,
/// `184.1 × 3 = 552.4`, rounded up to **553 ms**.
///
/// The bound is now the one the heavier workload asks for.
pub const TEN_MB_BOUND_MS: u128 = 553;
