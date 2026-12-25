//! `emt licenses` — **where the third-party notices are**.
//!
//! ## What the command answers
//!
//! Two facts, and nothing else: **where the notices file is** and **how many
//! entries it holds**. A customer receives `THIRD-PARTY-NOTICES.txt` beside
//! the program (the installer puts it there, `packaging/windows/emuterra.nsi`
//! and `ci/package-linux.sh`), and the command says where that file is on
//! this machine.
//!
//! ## Why the file is **counted** and not printed
//!
//! Because the file is long — five hundred crates and their licence texts —
//! and a person who wants to read it wants to **open** it. The count is the
//! fact that says whether the file is the one the build shipped: a file with
//! three entries in it is a file from another program, and a file that cannot
//! be found is a packaging fault the person can report.
//!
//! ## Where the file is looked for
//!
//! [`emuterra_session::paths::find_notices`] answers that, and **only** it: the
//! path the person named (`--notices`), then **beside this program** — where
//! the installer puts it — then **in the current directory**, where it is in a
//! checkout. The file is never searched for in the whole disk: a program that
//! walks the disk to find a file is a program that reads the machine's
//! directory layout for no reason.
//!
//! The finder is the **session crate's** and not this module's, because the
//! window's *Help → Licences* panel answers the same question: the command line
//! depends on the UI crate and not the other way round, so a finder that lived
//! here could not be reached from the page.

use std::path::Path;

use emuterra_session::paths::find_notices;

use crate::{Ctx, Output, EXIT_NOT_FOUND, EXIT_OK};

/// The finder's own vocabulary — the file's name and the shape of its answer.
///
/// Re-exports and not copies: both live with the finder
/// ([`emuterra_session::paths`]), because the window's *Help → Licences* panel
/// asks the same question and a second literal or a second struct would be a
/// second answer to it. The command's own test builds its fixture from this
/// name, which is why this module still names it.
pub use emuterra_session::paths::{Notices, NOTICES_NAME};

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, path: Option<&Path>) -> u8 {
    output(ctx, path).print()
}

/// The command's output **without** printing it — the shape a test reads.
pub fn output(ctx: &Ctx, path: Option<&Path>) -> Output {
    let found = match find_notices(path) {
        Ok(found) => found,
        Err(reason) => {
            return Output::fault(
                format!("✗ {reason}\n  the file is installed beside the program\n"),
                EXIT_NOT_FOUND,
            )
        }
    };
    // The **full** path: found in the current directory the finder answers the
    // bare file name, and a bare name tells nobody where to look.
    //
    // `std::path::absolute` and not `fs::canonicalize`: the latter answers a
    // **verbatim** path on Windows (`\\?\C:\…`), which is a path the person
    // cannot type, and it resolves symlinks, which is a different path from the
    // one the file was found at. The absolute path is the one that answers the
    // question the command asks — "where is the file".
    let full = std::path::absolute(&found.path).unwrap_or_else(|_| found.path.clone());
    if ctx.json {
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::json!({
                    "path": full.display().to_string(),
                    "crates": found.crates,
                    "assets": found.assets,
                    "total": found.total(),
                }))
                .unwrap_or_default()
            ),
            EXIT_OK,
        );
    }
    Output::data(
        format!(
            "{}\n  {} crates, {} assets — {} entries in all\n",
            emuterra_session::display_path(&full),
            found.crates,
            found.assets,
            found.total()
        ),
        EXIT_OK,
    )
}
