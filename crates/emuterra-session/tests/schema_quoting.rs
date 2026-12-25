//! The quoting rule of the schema's descriptions.
//!
//! `docs/guide/settings-reference.md` is **generated** from the descriptions in `defaults.rs`
//! and `python3 docs/guide/gen-settings-reference.py --check` (in `ci/test.sh` and the push
//! gate) fails when it differs from them. The page used to be edited by hand — turning the
//! schema's `"auto"` into `` `auto` `` — and so was stale after every regeneration. The rule is
//! now one: **a description writes a literal in double quotes and never in backticks**; the
//! generator prints it unchanged. This test is the other half of the rule.

use emuterra_session::defaults::SPECS;

#[test]
fn no_description_uses_backticks_for_a_literal() {
    let offenders: Vec<&str> = SPECS
        .iter()
        .filter(|spec| spec.doc.contains('`'))
        .map(|spec| spec.key)
        .collect();
    assert!(
        offenders.is_empty(),
        "descriptions with a backtick (write the literal in double quotes): {offenders:?}"
    );
}
