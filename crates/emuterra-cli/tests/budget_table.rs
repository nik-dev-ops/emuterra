//! The budget table and the settings schema must not drift apart.
//!
//! `docs/budgets.md` is read by `ci/quality-gate.py`. Some of its bounds are
//! derived from a settings key whose default lives in the schema:
//!
//! | row | key | added |
//! |---|---|---|
//! | `cli_binary_size` | `log.max_binary_mb` | nothing |
//! | `gui_transfer_1gib_rss` | `transfer.max_memory_mb` | 8 |
//! | `cli_get_1gib_rss` | `transfer.max_memory_mb` | 15 |
//!
//! The rest of the file checks that the table is well formed.

use std::path::{Path, PathBuf};

/// The repo root: `crates/emuterra-cli` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits in <repo>/crates/<name>, so the root is two levels up")
        .to_path_buf()
}

/// One row of the table, as the twelve cells the contract defines.
#[derive(Debug, Clone)]
struct Row {
    id: String,
    scope: String,
    metric: String,
    unit: String,
    compare: String,
    limit: f64,
    tol_pct: String,
    tol_basis: String,
    rule: String,
    source: String,
    measured: String,
    measured_on: String,
}

/// The rows of `docs/budgets.md`'s table.
fn rows() -> Vec<Row> {
    let path = repo_root().join("docs").join("budgets.md");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = trimmed
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().trim_matches('`').to_string())
            .collect();
        // The header and the separator are not rows.
        if cells.len() != 12 || cells[0] == "id" || cells[1] == "---" {
            continue;
        }
        if cells.iter().all(|c| c.chars().all(|ch| ch == '-')) {
            continue;
        }
        let limit = cells[5].parse::<f64>().unwrap_or_else(|e| {
            panic!(
                "the row {:?} has a limit of {:?}, which is not a number: {e}",
                cells[0], cells[5]
            )
        });
        out.push(Row {
            id: cells[0].clone(),
            scope: cells[1].clone(),
            metric: cells[2].clone(),
            unit: cells[3].clone(),
            compare: cells[4].clone(),
            limit,
            tol_pct: cells[6].clone(),
            tol_basis: cells[7].clone(),
            rule: cells[8].clone(),
            source: cells[9].clone(),
            measured: cells[10].clone(),
            measured_on: cells[11].clone(),
        });
    }
    assert!(
        !out.is_empty(),
        "docs/budgets.md holds no rows: the table is the contract and an empty one \
         is a contract that says nothing"
    );
    out
}

/// The row with this id.
fn row(id: &str) -> Row {
    rows()
        .into_iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("docs/budgets.md has no row named {id:?}"))
}

/// The schema's default for a key, as a number.
fn schema_default(key: &str) -> f64 {
    let spec = emuterra_session::defaults::spec_for(key)
        .unwrap_or_else(|| panic!("the schema has no key named {key:?}"));
    spec.default.parse::<f64>().unwrap_or_else(|e| {
        panic!(
            "the schema's default for {key:?} is {:?}, which is not a number: {e}",
            spec.default
        )
    })
}

/// The rows whose bound is derived from a settings key: the row, the key and
/// what is added to the key's default.
const DERIVED: &[(&str, &str, f64)] = &[
    ("cli_binary_size", "log.max_binary_mb", 0.0),
    ("gui_transfer_1gib_rss", "transfer.max_memory_mb", 8.0),
    ("cli_get_1gib_rss", "transfer.max_memory_mb", 15.0),
];

/// The schema's bounds and the table's bounds are the same numbers.
#[test]
fn the_bounds_that_come_from_the_schema_are_the_schema_s_own() {
    for (id, key, added) in DERIVED {
        let expected = schema_default(key) + added;
        let bound = row(id).limit;
        assert!(
            (bound - expected).abs() < f64::EPSILON,
            "the row {id:?} has a bound of {bound}, and the schema's {key:?} is \
             {expected}: the table and the schema have drifted apart"
        );
    }
}

/// Every derived row is **in the table**. A row that was deleted must not make
/// this file pass vacuously.
#[test]
fn every_derived_row_is_in_the_table() {
    for (id, ..) in DERIVED {
        let found = rows().into_iter().any(|r| r.id == *id);
        assert!(found, "the row {id:?} is gone from docs/budgets.md");
    }
}

/// Every row says where its number comes from.
#[test]
fn every_row_names_the_source_of_its_number() {
    for r in rows() {
        assert!(
            !r.source.is_empty() && r.source != "-",
            "the row {:?} has no source",
            r.id
        );
    }
}

/// A row that was measured says **when**, and a row that was not says
/// nothing about a date.
#[test]
fn a_measured_row_says_when_it_was_measured() {
    for r in rows() {
        if r.measured == "-" {
            assert_eq!(
                r.measured_on, "-",
                "the row {:?} was not measured and yet carries the date {:?}",
                r.id, r.measured_on
            );
        } else {
            let parts: Vec<&str> = r.measured_on.split('-').collect();
            assert_eq!(
                parts.len(),
                3,
                "the row {:?} was measured and carries the date {:?}, which is not \
                 YYYY-MM-DD",
                r.id,
                r.measured_on
            );
        }
    }
}

/// The table's ids are **unique**: two rows with one name are two contracts
/// for one metric, and the gate would read one of them.
#[test]
fn the_ids_are_unique() {
    let mut seen = std::collections::BTreeSet::new();
    for r in rows() {
        assert!(
            seen.insert(r.id.clone()),
            "the row {:?} appears twice in docs/budgets.md",
            r.id
        );
    }
}

/// Every row carries a unit and a direction: "30" without them means three
/// different things, and the gate compares the number against the bound.
#[test]
fn every_row_carries_a_unit_and_a_direction() {
    for r in rows() {
        assert!(
            !r.unit.is_empty() && (r.compare == "<" || r.compare == ">"),
            "the row {:?} has the unit {:?} and the direction {:?}",
            r.id,
            r.unit,
            r.compare
        );
    }
}

/// Every row is in a scope and carries a rule the gate knows: a rule the gate
/// does not read is a row whose number nothing compares.
#[test]
fn every_row_carries_a_scope_and_a_rule_the_gate_knows() {
    const SCOPES: [&str; 3] = ["gui", "cli", "bench"];
    const RULES: [&str; 6] = ["criterion", "rss", "fd", "startup", "binary", "-"];
    for r in rows() {
        assert!(
            SCOPES.contains(&r.scope.as_str()),
            "the row {:?} has the scope {:?}",
            r.id,
            r.scope
        );
        assert!(
            RULES.contains(&r.rule.as_str()),
            "the row {:?} has the rule {:?}, which ci/quality-gate.py does not read",
            r.id,
            r.rule
        );
        assert!(!r.metric.is_empty(), "the row {:?} has no metric", r.id);
    }
}

/// The tolerance and its basis say the same thing: a tolerance without a
/// basis has nothing to be relative to.
#[test]
fn the_tolerance_and_its_basis_agree() {
    for r in rows() {
        let tolerance_is_a_number = r.tol_pct.parse::<f64>().is_ok();
        if r.tol_pct == "-" {
            assert_eq!(
                r.tol_basis, "-",
                "the row {:?} has no tolerance and yet names the basis {:?}",
                r.id, r.tol_basis
            );
        } else {
            assert!(
                tolerance_is_a_number,
                "the row {:?} has the tolerance {:?}, which is neither a number nor `-`",
                r.id, r.tol_pct
            );
            assert!(
                r.tol_basis == "baseline" || r.tol_basis == "limit",
                "the row {:?} has the basis {:?}",
                r.id,
                r.tol_basis
            );
        }
    }
}

/// The rows of a **parallel run** name their host count — in the id, in the
/// metric and in the number that was measured — and the **gate** reads that
/// count out of the id.
///
/// So the three must agree: a row whose id says `45` and whose metric says
/// `50` would be a row the gate reads with the wrong number, and a
/// measurement over 50 hosts would be accepted as this row's number.
#[test]
fn the_rows_of_the_parallel_run_name_the_hosts_they_are_about() {
    for id in ["cli_run_45_hosts", "cli_run_45_hosts_rss"] {
        let r = row(id);
        let hosts: u32 = id
            .trim_start_matches("cli_run_")
            .split('_')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("the id {id:?} does not name a number of hosts"));
        assert!(
            r.metric.contains(&format!("{hosts} hosts")),
            "the row {id:?} is about {hosts} hosts, and its metric {:?} does not say so",
            r.metric
        );
        assert_ne!(r.measured, "-", "the row {id:?} was not measured");
        assert_ne!(
            r.measured_on, "-",
            "the row {id:?} was measured and yet carries no date"
        );
    }
}
