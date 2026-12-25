//! `emt docs` — the user guide, offline, from the binary.
//!
//! `build.rs` walks `docs/guide/*.md` and writes the table `PAGES` (slug,
//! Markdown) with one `include_str!` per page, so a new page needs no code
//! change. `README.md` is the topic `index`. Nothing is read at run time and
//! nothing touches the network.
//!
//! * `emt docs` — one line per page: `slug  title`.
//! * `emt docs TOPIC` — the page's Markdown, unchanged.
//! * `emt docs --json` — `[{"slug","title"}]`.
//! * an unknown topic exits 2 with "no such topic" and the closest slugs.

use std::io::Write;

use crate::{Ctx, EXIT_OK, EXIT_USAGE};

include!(concat!(env!("OUT_DIR"), "/guide_pages.rs"));

/// The first `# ` heading of a page (the slug when there is none).
fn title<'a>(slug: &'a str, text: &'a str) -> &'a str {
    let mut in_fence = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
        } else if !in_fence {
            if let Some(h) = line.strip_prefix("# ") {
                return h.trim();
            }
        }
    }
    slug
}

/// The edit distance between two words (insert, delete, replace).
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let next = (row[j + 1] + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ca != cb));
            previous = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// The slugs a typo could have meant: one holds the other, or they are a few
/// edits apart (a third of the longer word, at least two). A slug that merely
/// starts with the same letter is **not** close — `nonesuch` is not
/// `new-session`.
fn closest(wanted: &str) -> Vec<&'static str> {
    let w = wanted.to_lowercase();
    PAGES
        .iter()
        .map(|(s, _)| *s)
        .filter(|s| {
            !w.is_empty()
                && (s.contains(&w)
                    || w.contains(s)
                    || distance(s, &w) <= (s.chars().count().max(w.chars().count()) / 3).max(2))
        })
        .collect()
}

pub fn run(ctx: &Ctx, topic: Option<&str>) -> u8 {
    match topic {
        Some(t) => match PAGES.iter().find(|(s, _)| *s == t) {
            Some((_, text)) => {
                let mut out = std::io::stdout().lock();
                let _ = out.write_all(text.as_bytes());
                let _ = out.flush();
                EXIT_OK
            }
            None => {
                eprintln!(
                    "{}",
                    crate::i18n::t_with("cmd.docs.no-such-topic", &[("topic", t)])
                );
                let near = closest(t);
                if near.is_empty() {
                    eprintln!("{}", crate::i18n::t("cmd.docs.list-hint"));
                } else {
                    eprintln!(
                        "{}",
                        crate::i18n::t_with("cmd.docs.closest", &[("names", &near.join(", "))])
                    );
                }
                EXIT_USAGE
            }
        },
        None if ctx.json => {
            let rows: Vec<serde_json::Value> = PAGES
                .iter()
                .map(|(s, t)| serde_json::json!({"slug": s, "title": title(s, t)}))
                .collect();
            println!("{}", serde_json::to_string(&rows).unwrap_or_default());
            EXIT_OK
        }
        None => {
            let width = PAGES.iter().map(|(s, _)| s.len()).max().unwrap_or(0);
            for (s, t) in PAGES {
                println!("{s:<width$}  {}", title(s, t));
            }
            EXIT_OK
        }
    }
}
