//! The text diff, bounded.
//!
//! *"The **text diff** of one file pair (folder diff's view) is a Myers line
//! diff written in `emuterra-transfer` (no package — F6), bounded by
//! `sftp.diff_text_max_kb`; above it the panel says the file is too large to
//! compare as text."*
//!
//! So this module is **pure functions over two texts**: it opens no file, it
//! reads no clock, it spawns no thread and it depends on nothing but the
//! settings schema.
//!
//! ## The rules, and each one is a decision
//!
//! * **A line is a line, and a file without a final newline says so.** GNU
//!   `diff` prints the marker `\ No newline at end of file` under the line
//!   that has no newline, and the marker belongs to **that** line: the file
//!   that *ends* with a newline does not get one. A diff of "a\nb\n" against
//!   "a\nb" is therefore a **change**, not an equality — the two files differ
//!   in their last byte.
//! * **The output is GNU `diff -u`'s format, byte for byte.** Not "like it":
//!   the same. The fixtures in `tests/fixtures/textdiff/` were produced by
//!   the real `diff` on this machine and the command is written in each
//!   fixture's header, so the comparison is a comparison and not a
//!   restatement.
//!
//!   **One difference is known and measured.** Where the minimal diff is
//!   **ambiguous** — the same line occurs twice on each side, so several
//!   alignments of the same length exist — GNU's `diff` and this
//!   implementation may choose **different** ones: GNU applies a *shift*
//!   heuristic after the Myers pass, and this implementation does not. The
//!   diff is **minimal** in both cases. The property that matters —
//!   that a hunk reconstructs both files — is proved by
//!   `every_hunk_reconstructs_both_files`, and the property that the diff is
//!   **minimal** is proved against a brute-force computation of the edit
//!   distance by `the_walk_is_a_minimal_diff`.
//! * **Two changes close enough to share their context are one hunk.** GNU
//!   merges two changes when at most `2 × context` equal lines lie between
//!   them, and the rule is checked against the real `diff` rather than
//!   guessed.
//! * **A file that is not text is not diffed as text.** A `NUL` byte in the
//!   first block (GNU's own rule) or bytes that are not UTF-8 make the pair
//!   **binary**, and the answer is `Binary files … differ` — the same
//!   sentence GNU prints.
//! * **A file above the limit is refused, and the refusal carries its size.**
//!   The bound is `sftp.diff_text_max_kb` and it is read from the schema, so
//!   this module holds **no copy** of the default.
//! * **The walk is bounded, and the bound is in the answer.** Two files whose
//!   lines are very different have a very large edit distance, and the walk's
//!   cost is `O((N + M) · d)` — so the distance `d` is **capped** at
//!   [`MAX_EDIT_DISTANCE`] and a pair above the cap is **refused with a
//!   sentence** ("the two files are too different to compare") instead of being
//!   walked. The bound is on the **edit distance** — a replaced line costs
//!   **two**, one removal and one addition — and the sentence says so and
//!   quotes the number the walk **actually applied** (999 in the odd case, 1000
//!   in the even one). A diff is a tool a person runs on two files they are not
//!   sure about, and the tool that dies on them is the tool nobody trusts.
//!
//! ## Where the numbers come from
//!
//! * `sftp.diff_text_max_kb` — the **only** key this module reads, and its
//!   **first product reader**.
//! * [`BINARY_PROBE_BYTES`] — the size of the first block GNU reads to decide
//!   whether a file is binary.
//! * [`DEFAULT_CONTEXT`] — the number of context lines `diff -u` prints by
//!   default. It is a constant for the same reason.
//! * [`MAX_EDIT_DISTANCE`] — the largest edit distance the walk looks for.
//!   It is a **constant** for the same reason: the rule it implements — *a
//!   comparison that cannot be made in a reasonable time says so* — is ours
//!   and not a preference of the user's.

use emuterra_session::Settings;

/// The size of the first block read to decide whether a file is binary.
pub const BINARY_PROBE_BYTES: usize = 8192;

/// The number of context lines `diff -u` prints by default.
///
/// The same reasoning as [`BINARY_PROBE_BYTES`]: this is the tool's default,
/// not a preference of ours, and the **caller** may ask for another number
/// through [`unified`] and [`diff_lines_with_context`].
pub const DEFAULT_CONTEXT: usize = 3;

/// The largest **edit distance** the walk looks for.
///
/// The bound is on the **edit distance**, and not on the number of changed
/// lines: a deletion costs one and an insertion costs one, so a **replaced**
/// line — one removed and one added — costs **two**. The walk is a D-path
/// search and its cost is `O((N + M) · d)`, so a pair whose lines are very
/// different is a walk that does not end. Above the bound the comparison
/// **gives up and says so** — the refusal carries the number **and names the
/// unit**, because "the two files are too different to compare" and "the
/// process died" are different facts and a person can act on the first one.
///
/// **Why 1000.** A comparison of two files that differ in more than a
/// thousand lines is not a comparison a person reads: it is a list of every
/// line of both files. The number is a **constant** and not a setting:
/// the rule it implements is
/// ours and not a preference of the user's.
///
/// **The walk reaches one less in the odd case.** The two D-path searches
/// meet in the middle, and when the two sides differ in length by an **odd**
/// number they meet at a forward depth of `d` and a reverse depth of `d - 1`
/// — so the largest distance the walk can find there is **999**, and the
/// refusal says **999**. The number in the sentence is the bound the walk
/// **actually applied** (see [`effective_cap`]), and not the constant above.
pub const MAX_EDIT_DISTANCE: usize = 1000;

/// What kind of line a hunk's line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// A line that is in **both** files — the context.
    Context,
    /// A line that is only in the **new** file.
    Added,
    /// A line that is only in the **old** file.
    Removed,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// What kind of line it is.
    pub kind: LineKind,
    /// The text of the line, **without** its terminator.
    pub text: String,
    /// The line was **not** terminated by a newline in the file it came from.
    ///
    /// GNU prints `\ No newline at end of file` under such a line, and the
    /// marker belongs to the line: the file that *ends* with a newline does
    /// not get one.
    pub no_newline: bool,
}

/// One hunk of a diff: a run of changes with the context around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// The number of lines of the **old** file that lie before this hunk.
    ///
    /// The hunk's own position is [`Hunk::a_start`], which is this number
    /// plus one — or this number itself when the hunk holds no old line at
    /// all (GNU prints `@@ -0,0 …` for a hunk at the very beginning).
    pub a_before: usize,
    /// The number of lines of the **new** file that lie before this hunk.
    pub b_before: usize,
    /// How many lines of the **old** file this hunk covers.
    pub a_len: usize,
    /// How many lines of the **new** file this hunk covers.
    pub b_len: usize,
    /// The lines of the hunk, in order.
    pub lines: Vec<DiffLine>,
}

impl Hunk {
    /// The first line of the **old** file this hunk covers, GNU's way.
    ///
    /// It is one-based, and a hunk that covers **no** old line starts at the
    /// number of the old lines before it (GNU prints `-0,0` at the very
    /// beginning of a file).
    pub fn a_start(&self) -> usize {
        if self.a_len == 0 {
            self.a_before
        } else {
            self.a_before + 1
        }
    }

    /// The first line of the **new** file this hunk covers, GNU's way.
    pub fn b_start(&self) -> usize {
        if self.b_len == 0 {
            self.b_before
        } else {
            self.b_before + 1
        }
    }

    /// The lines of the hunk that are **not** context.
    pub fn changes(&self) -> impl Iterator<Item = &DiffLine> {
        self.lines
            .iter()
            .filter(|line| line.kind != LineKind::Context)
    }
}

/// The refusal of a pair whose lines are **too different** to compare.
///
/// The walk's edit distance is above the bound it applied, so the
/// comparison gives up instead of walking for ever — and it says **which**
/// bound it gave up at, in the **unit** it gave up at: the bound is on the
/// **edit distance** (a replaced line costs two), not on the number of
/// changed lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooDifferent {
    /// The bound the edit distance was measured against — the distance the
    /// walk could reach, which is **one less** than the cap when the two
    /// sides differ in length by an odd number.
    pub cap: usize,
}

/// The answer of a comparison of two files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffOutcome {
    /// Both files are text: the hunks of their difference (an empty list
    /// means they are **equal**).
    Text(Vec<Hunk>),
    /// At least one of the two is **not text** — a `NUL` byte in the first
    /// block, or bytes that are not UTF-8.
    Binary,
    /// One of the two is **above the limit**; the size is the offending
    /// file's and the limit is the bound it is above.
    TooLarge {
        /// Which of the two files is too large.
        side: DiffSide,
        /// The size of that file, in bytes.
        size: u64,
        /// The bound, in bytes.
        limit: u64,
    },
    /// The two files' lines are **too different** to compare: their edit
    /// distance is above the bound the walk allows.
    TooDifferent {
        /// The bound the edit distance was measured against — the distance
        /// the walk could reach, in **edits** (a replaced line costs two).
        cap: usize,
    },
}

/// Which of the two files a comparison is talking about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffSide {
    /// The first file — the **old** one.
    Left,
    /// The second file — the **new** one.
    Right,
}

/// The settings the text diff reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffSettings {
    /// The bound above which a file is not compared as text, in bytes.
    pub max_text_bytes: u64,
}

impl DiffSettings {
    /// Reads `sftp.diff_text_max_kb` out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`), so this module holds no second copy of
    /// a default that could drift away from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        let kilobytes = settings.int_or_default("sftp.diff_text_max_kb");
        let kilobytes = u64::try_from(kilobytes).unwrap_or(0);
        Self {
            max_text_bytes: kilobytes.saturating_mul(1024),
        }
    }
}

/// One line of a file, with the fact of its terminator.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SrcLine {
    text: String,
    terminated: bool,
}

/// Whether two lines are the **same** line.
///
/// The terminator is part of the line: "b\n" and "b" are different lines as
/// far as GNU `diff` is concerned, and a diff that called them equal would
/// claim that two files with different bytes are the same.
fn same(a: &SrcLine, b: &SrcLine) -> bool {
    a.terminated == b.terminated && a.text == b.text
}

/// Splits a text into its lines.
///
/// A text that ends with a newline has no empty last line; a text that does
/// not has a last line that says so.
fn split_lines(text: &str) -> Vec<SrcLine> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.find('\n') {
            Some(at) => {
                out.push(SrcLine {
                    text: rest[..at].to_string(),
                    terminated: true,
                });
                rest = &rest[at + 1..];
            }
            None => {
                out.push(SrcLine {
                    text: rest.to_string(),
                    terminated: false,
                });
                rest = "";
            }
        }
    }
    out
}

/// The kind of an operation of the edit script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpKind {
    /// The line is in both files.
    Equal,
    /// The line is only in the old file.
    Delete,
    /// The line is only in the new file.
    Insert,
}

/// One operation of the edit script.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Op {
    kind: OpKind,
    /// The index of the line in the old file (for [`OpKind::Delete`] and
    /// [`OpKind::Equal`]).
    a: usize,
    /// The index of the line in the new file (for [`OpKind::Insert`] and
    /// [`OpKind::Equal`]).
    b: usize,
}

/// The point where the forward and the reverse D-path searches meet.
///
/// It is a point on an **optimal** path, so the two halves it splits the
/// problem into are themselves solved optimally — which is what makes the
/// whole walk minimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Crossing {
    /// The line of the old file the paths meet at.
    x: usize,
    /// The line of the new file the paths meet at.
    y: usize,
}

/// Finds the point where the two D-path searches meet.
///
/// This is Myers' **linear-space** refinement: the forward search (from the
/// start of both files) and the reverse search (from the end of both) run in
/// lockstep, and the first place they meet is the middle of an optimal
/// path. The recursion then splits the problem there and solves the two
/// halves.
///
/// **The memory is one entry per diagonal** — the two vectors below — and
/// **not** a copy of the whole vector for every `d`. That copy is what made
/// two dissimilar files of 138 KB abort the process: the trace grew as `d ×
/// (N + M)` and the allocation failed.
///
/// `None` means the two paths never met inside the bound: the pair's edit
/// distance is **above `cap`**, and the comparison gives up.
fn crossing(a: &[SrcLine], b: &[SrcLine], cap: usize) -> Option<Crossing> {
    let n = a.len() as isize;
    let m = b.len() as isize;
    let delta = n - m;
    let odd = delta % 2 != 0;

    // The two searches meet in the middle: a distance `d` is found at a
    // forward depth of about `d / 2` and a reverse depth of about `d / 2`,
    // so a distance above the cap cannot be found below this depth. The
    // search never needs to go deeper than half the size of the problem
    // either.
    let half = (n as usize + m as usize).div_ceil(2);
    let limit = cap.saturating_add(1) / 2;
    let limit = limit.min(half) as isize;
    let offset = limit + 1;
    let size = (2 * limit + 3) as usize;

    // `vf[k]` is the furthest line of the old file the **forward** path
    // reaches on the diagonal `k`; `vb[k]` is the same for the **reverse**
    // path, in the reversed coordinates.
    let mut vf = vec![0isize; size];
    let mut vb = vec![0isize; size];
    vf[(1 + offset) as usize] = 0;
    vb[(1 + offset) as usize] = 0;

    for d in 0..=limit {
        // ---- the forward path ----
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x = if k == -d || (k != d && vf[index - 1] < vf[index + 1]) {
                vf[index + 1]
            } else {
                vf[index - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < a.len()
                && (y as usize) < b.len()
                && same(&a[x as usize], &b[y as usize])
            {
                x += 1;
                y += 1;
            }
            vf[index] = x;

            // With an odd `delta` the two paths meet at a forward depth of
            // `d` and a reverse depth of `d - 1`.
            if odd && d >= 1 && (k - delta).abs() < d {
                let other = (delta - k + offset) as usize;
                if x + vb[other] >= n {
                    // The reverse path's end, in the forward's coordinates.
                    let rx = n - vb[other];
                    return Some(Crossing {
                        x: rx as usize,
                        y: (rx - k) as usize,
                    });
                }
            }
            k += 2;
        }

        // ---- the reverse path ----
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x = if k == -d || (k != d && vb[index - 1] < vb[index + 1]) {
                vb[index + 1]
            } else {
                vb[index - 1] + 1
            };
            let mut y = x - k;
            while (x as usize) < a.len()
                && (y as usize) < b.len()
                && same(&a[a.len() - 1 - x as usize], &b[b.len() - 1 - y as usize])
            {
                x += 1;
                y += 1;
            }
            vb[index] = x;

            // With an even `delta` the two paths meet at a depth of `d` on
            // both sides.
            if !odd && (k - delta).abs() <= d {
                let other = (delta - k + offset) as usize;
                if x + vf[other] >= n {
                    // The reverse path's end, in the forward's coordinates.
                    let rx = n - x;
                    return Some(Crossing {
                        x: rx as usize,
                        y: (rx - (delta - k)) as usize,
                    });
                }
            }
            k += 2;
        }
    }
    None
}

/// The **effective** bound of the walk at one level: the largest edit
/// distance the two D-path searches can still find there.
///
/// The walk searches to a depth of about `cap / 2` on **each** side, so the
/// distance it can reach is `2 × depth` — and the two paths meet at a forward
/// depth of `d` and a reverse depth of `d - 1` when the two sides differ in
/// length by an **odd** number, which makes the reachable distance **one
/// less** there.
///
/// The number is what the refusal must quote: a walk that gave up at 999
/// must not tell the reader that the limit was 1000.
///
/// The depth is also never deeper than half the size of the problem, and a
/// problem whose depth is bounded by its own size is always solvable within
/// it (its distance is at most `n + m`), so this function only ever returns
/// the **cap's** reach at a level where the walk can actually fail.
fn effective_cap(a_len: usize, b_len: usize, cap: usize) -> usize {
    let half = (a_len + b_len).div_ceil(2);
    let limit = (cap.saturating_add(1) / 2).min(half);
    let reach = limit.saturating_mul(2);
    if (a_len as isize - b_len as isize) % 2 != 0 {
        reach.saturating_sub(1)
    } else {
        reach
    }
}

/// One step of the walk: either a problem to solve or a run of equal lines
/// to write down.
enum Step<'a> {
    /// A pair of line sequences to compare.
    Solve {
        a: &'a [SrcLine],
        b: &'a [SrcLine],
        a_off: usize,
        b_off: usize,
    },
    /// The equal lines of a common suffix, to be written after the middle.
    Emit(Vec<Op>),
}

/// The edit script of two files' lines, with the walk **bounded**.
///
/// `Err` means the pair's edit distance is **above the cap**: the two
/// D-path searches never met inside the bound. The error carries the bound
/// the walk **actually applied** at the level where it gave up — the
/// distance it could reach, which is **one less** than the cap when the two
/// sides differ in length by an odd number.
///
/// The walk is a **stack**, not a recursion: a pair that splits badly would
/// make a recursion as deep as the file is long, and a stack that grows
/// with the file is a stack that overflows.
fn bounded_ops(a: &[SrcLine], b: &[SrcLine], cap: usize) -> Result<Vec<Op>, TooDifferent> {
    let mut ops: Vec<Op> = Vec::new();
    let mut stack: Vec<Step> = vec![Step::Solve {
        a,
        b,
        a_off: 0,
        b_off: 0,
    }];

    while let Some(step) = stack.pop() {
        let (a, b, a_off, b_off) = match step {
            Step::Emit(pending) => {
                ops.extend(pending);
                continue;
            }
            Step::Solve { a, b, a_off, b_off } => (a, b, a_off, b_off),
        };

        // The common prefix and the common suffix cost nothing to find and
        // they shrink the problem the search has to solve — which is the
        // difference between a diff of two large files and a diff of two
        // large files that differ in one line.
        let mut prefix = 0;
        while prefix < a.len() && prefix < b.len() && same(&a[prefix], &b[prefix]) {
            prefix += 1;
        }
        for index in 0..prefix {
            ops.push(Op {
                kind: OpKind::Equal,
                a: a_off + index,
                b: b_off + index,
            });
        }
        let a = &a[prefix..];
        let b = &b[prefix..];
        let a_off = a_off + prefix;
        let b_off = b_off + prefix;

        let mut suffix = 0;
        while suffix < a.len()
            && suffix < b.len()
            && same(&a[a.len() - 1 - suffix], &b[b.len() - 1 - suffix])
        {
            suffix += 1;
        }
        let a_mid = &a[..a.len() - suffix];
        let b_mid = &b[..b.len() - suffix];

        // The equal lines of the suffix come after the middle.
        let tail: Vec<Op> = (0..suffix)
            .map(|index| Op {
                kind: OpKind::Equal,
                a: a_off + a_mid.len() + index,
                b: b_off + b_mid.len() + index,
            })
            .collect();

        if a_mid.is_empty() || b_mid.is_empty() {
            // One side is empty: every line of the other is a change.
            for index in 0..a_mid.len() {
                ops.push(Op {
                    kind: OpKind::Delete,
                    a: a_off + index,
                    b: 0,
                });
            }
            for index in 0..b_mid.len() {
                ops.push(Op {
                    kind: OpKind::Insert,
                    a: 0,
                    b: b_off + index,
                });
            }
            stack.push(Step::Emit(tail));
            continue;
        }

        let Some(crossing) = crossing(a_mid, b_mid, cap) else {
            // The two searches never met inside the bound: the pair's edit
            // distance is above it. The refusal carries the bound this
            // level actually applied — the distance it could reach — and
            // not the constant, because in the odd case the walk gives up
            // one edit lower.
            return Err(TooDifferent {
                cap: effective_cap(a_mid.len(), b_mid.len(), cap),
            });
        };
        // The crossing point must make the problem smaller: it is a point
        // on an optimal path, so it is never the start of both sides.
        //
        // **This cannot happen** — the two paths meet in the middle, and
        // the middle of a pair whose first lines differ is not the start of
        // both — but a walk that does not make progress would go for ever,
        // so the answer here is the one that is always **valid**: every old
        // line is removed and every new line is added. It is the script of
        // a pair with nothing in common, which is what a crossing at the
        // start would say.
        if crossing.x == 0 && crossing.y == 0 {
            for index in 0..a_mid.len() {
                ops.push(Op {
                    kind: OpKind::Delete,
                    a: a_off + index,
                    b: 0,
                });
            }
            for index in 0..b_mid.len() {
                ops.push(Op {
                    kind: OpKind::Insert,
                    a: 0,
                    b: b_off + index,
                });
            }
            stack.push(Step::Emit(tail));
            continue;
        }
        stack.push(Step::Emit(tail));
        stack.push(Step::Solve {
            a: &a_mid[crossing.x..],
            b: &b_mid[crossing.y..],
            a_off: a_off + crossing.x,
            b_off: b_off + crossing.y,
        });
        stack.push(Step::Solve {
            a: &a_mid[..crossing.x],
            b: &b_mid[..crossing.y],
            a_off,
            b_off,
        });
    }

    Ok(ops)
}

/// The hunks of an edit script, with `context` lines around each change.
///
/// Two changes with at most `2 × context` equal lines between them are **one**
/// hunk, which is GNU's rule: the context of the two would overlap or touch,
/// and GNU prints them together.
fn hunks_from_ops(ops: &[Op], a: &[SrcLine], b: &[SrcLine], context: usize) -> Vec<Hunk> {
    let changes: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| op.kind != OpKind::Equal)
        .map(|(index, _)| index)
        .collect();
    if changes.is_empty() {
        return Vec::new();
    }

    let mut clusters: Vec<(usize, usize)> = Vec::new();
    let mut start = changes[0];
    let mut end = changes[0];
    let mut previous = changes[0];
    for &change in &changes[1..] {
        let gap = change - previous - 1;
        if gap <= 2 * context {
            end = change;
        } else {
            clusters.push((start, end));
            start = change;
            end = change;
        }
        previous = change;
    }
    clusters.push((start, end));

    let mut hunks = Vec::with_capacity(clusters.len());
    for (cluster_start, cluster_end) in clusters {
        let mut first = cluster_start;
        let mut leading = 0;
        while first > 0 && ops[first - 1].kind == OpKind::Equal && leading < context {
            first -= 1;
            leading += 1;
        }
        let mut last = cluster_end;
        let mut trailing = 0;
        while last + 1 < ops.len() && ops[last + 1].kind == OpKind::Equal && trailing < context {
            last += 1;
            trailing += 1;
        }

        let a_before = ops[..first]
            .iter()
            .filter(|op| op.kind != OpKind::Insert)
            .count();
        let b_before = ops[..first]
            .iter()
            .filter(|op| op.kind != OpKind::Delete)
            .count();

        let mut lines = Vec::with_capacity(last - first + 1);
        let mut a_len = 0;
        let mut b_len = 0;
        for op in &ops[first..=last] {
            match op.kind {
                OpKind::Equal => {
                    a_len += 1;
                    b_len += 1;
                }
                OpKind::Delete => a_len += 1,
                OpKind::Insert => b_len += 1,
            }
        }

        // Within one **change group** the deletions come **before** the
        // insertions — that is GNU's order, and the edit script does not
        // decide it: the walk reaches a replaced pair in whichever order it
        // walks back, and GNU prints the old lines first.
        let mut index = first;
        while index <= last {
            let op = &ops[index];
            if op.kind == OpKind::Equal {
                let line = &a[op.a];
                lines.push(DiffLine {
                    kind: LineKind::Context,
                    text: line.text.clone(),
                    no_newline: !line.terminated,
                });
                index += 1;
                continue;
            }
            let mut group_end = index;
            while group_end < last && ops[group_end + 1].kind != OpKind::Equal {
                group_end += 1;
            }
            for op in &ops[index..=group_end] {
                if op.kind != OpKind::Delete {
                    continue;
                }
                let line = &a[op.a];
                lines.push(DiffLine {
                    kind: LineKind::Removed,
                    text: line.text.clone(),
                    no_newline: !line.terminated,
                });
            }
            for op in &ops[index..=group_end] {
                if op.kind != OpKind::Insert {
                    continue;
                }
                let line = &b[op.b];
                lines.push(DiffLine {
                    kind: LineKind::Added,
                    text: line.text.clone(),
                    no_newline: !line.terminated,
                });
            }
            index = group_end + 1;
        }

        hunks.push(Hunk {
            a_before,
            b_before,
            a_len,
            b_len,
            lines,
        });
    }
    hunks
}

/// The hunks of two texts, with the default number of context lines.
///
/// This is `diff_lines(a, b)`: two **texts**, no files and no I/O.
/// Two texts that are equal produce **no** hunk at all.
///
/// `Err` means the two texts are **too different** to compare: their edit
/// distance is above [`MAX_EDIT_DISTANCE`], and the walk gives up instead of
/// running for ever.
pub fn diff_lines(a: &str, b: &str) -> Result<Vec<Hunk>, TooDifferent> {
    diff_lines_with_context(a, b, DEFAULT_CONTEXT)
}

/// The hunks of two texts, with `context` lines around each change.
///
/// `Err` means the two texts are **too different** to compare — see
/// [`diff_lines`].
pub fn diff_lines_with_context(
    a: &str,
    b: &str,
    context: usize,
) -> Result<Vec<Hunk>, TooDifferent> {
    let a_lines = split_lines(a);
    let b_lines = split_lines(b);
    let ops = bounded_ops(&a_lines, &b_lines, MAX_EDIT_DISTANCE)?;
    Ok(hunks_from_ops(&ops, &a_lines, &b_lines, context))
}

/// A hunk with **at most** `context` context lines on each side.
///
/// The hunks [`diff_lines`] builds carry [`DEFAULT_CONTEXT`] context lines;
/// a caller that wants fewer (or none) gets them here, and the positions of
/// the hunk are moved with the lines that were dropped — a hunk whose first
/// context line is dropped starts one line later.
fn trimmed(hunk: &Hunk, context: usize) -> Hunk {
    let first_change = hunk
        .lines
        .iter()
        .position(|line| line.kind != LineKind::Context)
        .unwrap_or(0);
    let last_change = hunk
        .lines
        .iter()
        .rposition(|line| line.kind != LineKind::Context)
        .unwrap_or(hunk.lines.len().saturating_sub(1));

    let leading = first_change;
    let trailing = hunk.lines.len() - 1 - last_change;
    let keep_leading = leading.min(context);
    let keep_trailing = trailing.min(context);
    let dropped_leading = leading - keep_leading;
    let dropped_trailing = trailing - keep_trailing;

    if dropped_leading == 0 && dropped_trailing == 0 {
        return hunk.clone();
    }

    let lines: Vec<DiffLine> = hunk
        .lines
        .iter()
        .skip(first_change - keep_leading)
        .take(last_change - first_change + keep_leading + keep_trailing + 1)
        .cloned()
        .collect();

    Hunk {
        a_before: hunk.a_before + dropped_leading,
        b_before: hunk.b_before + dropped_leading,
        a_len: hunk.a_len - dropped_leading - dropped_trailing,
        b_len: hunk.b_len - dropped_leading - dropped_trailing,
        lines,
    }
}

/// The unified output of a diff — GNU `diff -u`'s output, byte for byte.
///
/// The names are the two files' names and the **context** is the number of
/// context lines to show on each side of a change; a hunk that carries more
/// is trimmed. Two texts that are equal produce **no output at all**, which
/// is what GNU prints for two files that are the same.
pub fn unified(a_name: &str, b_name: &str, hunks: &[Hunk], context: usize) -> String {
    if hunks.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    out.push_str("--- ");
    out.push_str(a_name);
    out.push('\n');
    out.push_str("+++ ");
    out.push_str(b_name);
    out.push('\n');
    for hunk in hunks {
        let hunk = trimmed(hunk, context);
        out.push_str("@@ -");
        out.push_str(&range(hunk.a_start(), hunk.a_len));
        out.push_str(" +");
        out.push_str(&range(hunk.b_start(), hunk.b_len));
        out.push_str(" @@\n");
        for line in &hunk.lines {
            let sign = match line.kind {
                LineKind::Context => ' ',
                LineKind::Removed => '-',
                LineKind::Added => '+',
            };
            out.push(sign);
            out.push_str(&line.text);
            out.push('\n');
            if line.no_newline {
                out.push_str("\\ No newline at end of file\n");
            }
        }
    }
    out
}

/// A hunk's range, GNU's way: the count is written out only when it is not
/// one (`@@ -1 +1 @@` for a single line, `@@ -1,3 +1,3 @@` for three).
fn range(start: usize, len: usize) -> String {
    if len == 1 {
        format!("{start}")
    } else {
        format!("{start},{len}")
    }
}

/// Whether the bytes are **not** text — a `NUL` byte in the first block.
///
/// This is GNU's own rule, and it is the reason a binary file is not diffed
/// as text: the "lines" of a binary file are an artefact of the byte stream
/// and a diff of them says nothing.
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_PROBE_BYTES).any(|byte| *byte == 0)
}

/// The comparison of two **files**, under the schema's bound.
///
/// The order of the two rules is a decision: the **size** is checked before
/// the **nature** of the file, because a file above the bound is not read at
/// all and its content cannot be judged — and a bound is a fact about the
/// person's machine, while "this is binary" is a fact about the file.
pub fn diff_bytes(a: &[u8], b: &[u8], settings: &DiffSettings) -> DiffOutcome {
    let limit = settings.max_text_bytes;
    if a.len() as u64 > limit {
        return DiffOutcome::TooLarge {
            side: DiffSide::Left,
            size: a.len() as u64,
            limit,
        };
    }
    if b.len() as u64 > limit {
        return DiffOutcome::TooLarge {
            side: DiffSide::Right,
            size: b.len() as u64,
            limit,
        };
    }
    if is_binary(a) || is_binary(b) {
        return DiffOutcome::Binary;
    }
    let (Ok(a_text), Ok(b_text)) = (std::str::from_utf8(a), std::str::from_utf8(b)) else {
        return DiffOutcome::Binary;
    };
    match diff_lines(a_text, b_text) {
        Ok(hunks) => DiffOutcome::Text(hunks),
        Err(TooDifferent { cap }) => DiffOutcome::TooDifferent { cap },
    }
}

/// The sentence GNU prints for two binary files that differ.
pub fn binary_note(a_name: &str, b_name: &str) -> String {
    format!("Binary files {a_name} and {b_name} differ")
}

/// The sentence for a file that is above the bound.
///
/// The size is in the sentence, because "the file is too large" without a
/// number sends the reader looking for the bound and the bound is a setting
/// they may not know.
pub fn too_large_note(size: u64, limit: u64) -> String {
    format!(
        "the file is too large to compare as text ({} bytes, the limit is {} bytes)",
        size, limit
    )
}

/// The sentence for two files whose lines are **too different** to compare.
///
/// The bound is in the sentence: a comparison that gives up says **what it
/// gave up at**, because "the two files are too different to compare" and
/// "the process died" are different facts and only the first one can be
/// acted on.
///
/// **The number is an edit distance, and the sentence says so.** A deletion
/// costs one and an insertion costs one, so a **replaced** line costs
/// **two**: a pair of five hundred replaced lines has a distance of a
/// thousand and a thousand changed lines' worth of difference is *not* what
/// the bound allows. A sentence that quoted the number of changed lines
/// would tell the reader that the tolerance is twice what it is.
///
/// `cap` is the bound the walk **actually applied** — the distance it could
/// reach — and not the constant: the walk gives up one edit lower when the
/// two sides differ in length by an odd number.
pub fn too_different_note(cap: usize) -> String {
    format!(
        "the two files are too different to compare (the limit is {cap} edit steps; a replaced line counts as two)"
    )
}
