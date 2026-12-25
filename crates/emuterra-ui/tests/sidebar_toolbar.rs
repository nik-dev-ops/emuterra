//! The sidebar toolbar's groups: which fit, which fold into *More*, and
//! what the status line and the quoting say.

use emuterra_ui::chrome::{plan_toolbar, SFTP_TOOLS, SFTP_TOOL_GROUPS};

fn sizes() -> Vec<usize> {
    SFTP_TOOL_GROUPS.iter().map(|g| g.len()).collect()
}

#[test]
fn the_groups_hold_every_button_once_in_the_order_of_the_table() {
    let flat: Vec<_> = SFTP_TOOL_GROUPS
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect();
    assert_eq!(flat, SFTP_TOOLS.to_vec());
    assert_eq!(SFTP_TOOL_GROUPS.len(), 6);
}

#[test]
fn a_wide_sidebar_shows_every_group_and_no_more_button() {
    let plan = plan_toolbar(0.0, 1000.0, 28.0, 4.0, 1.0, &sizes());
    assert_eq!(plan.shown_groups, 6);
    assert!(plan.more_x.is_none());
    assert!(plan.tool_x.iter().all(Option::is_some));
    assert_eq!(plan.separator_x.len(), 5);
}

#[test]
fn a_narrow_sidebar_folds_the_trailing_groups_into_more() {
    let plan = plan_toolbar(0.0, 200.0, 28.0, 4.0, 1.0, &sizes());
    assert!(plan.shown_groups < 6 && plan.shown_groups >= 1);
    let more = plan.more_x.expect("a More button");
    // The first buttons are shown, the last are folded, and nothing is wider
    // than the room: the More button is the last thing on the strip.
    assert!(plan.tool_x[0].is_some());
    assert!(plan.tool_x.last().is_some_and(Option::is_none));
    assert!(more + 28.0 <= 200.0 + 0.01);
    for x in plan.tool_x.iter().flatten() {
        assert!(x + 28.0 <= more);
    }
}

#[test]
fn the_first_group_always_stays_even_when_nothing_fits() {
    let plan = plan_toolbar(0.0, 10.0, 28.0, 4.0, 1.0, &sizes());
    assert_eq!(plan.shown_groups, 1);
    assert!(plan.tool_x[0].is_some() && plan.tool_x[1].is_some());
}

#[test]
fn a_button_is_28_px_apart_by_the_slot_and_the_gap() {
    let plan = plan_toolbar(10.0, 1000.0, 28.0, 4.0, 1.0, &sizes());
    let (a, b) = (plan.tool_x[0].unwrap(), plan.tool_x[1].unwrap());
    assert!((b - a - 32.0).abs() < 0.01, "slot plus the 4 px gap");
    // Across a group boundary: a gap, a separator and a gap.
    let (c, d) = (plan.tool_x[1].unwrap(), plan.tool_x[2].unwrap());
    assert!((d - c - (28.0 + 4.0 + 1.0 + 4.0)).abs() < 0.01);
}
