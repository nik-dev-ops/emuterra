//! The pane tree, as tests.
//!
//! The claims, one test each:
//!
//! | Test | The claim |
//! |---|---|
//! | `closing_a_pane_gives_its_space_to_its_sibling` | a close gives the space to the sibling and the answer is the pane that takes the focus |
//! | `no_close_leaves_an_empty_leaf` | a tree never holds an empty pane and never holds none |
//! | `the_last_leaf_cannot_be_closed` | the last pane of a tab cannot be closed |
//! | `either_half_can_be_cut_again` | the chain's limit is gone |
//! | `a_quad_is_four_leaves_that_tile_the_band` | the 2×2 layout tiles the band, with no overlap |
//! | `focus_cycle_visits_every_pane_once_in_reading_order` | the cycle is the **screen's** order, not the tree's |
//! | `swap_exchanges_two_leaves_and_keeps_the_ratios` | a swap moves the panes and not the cuts |
//! | `leaf_at_finds_the_pane_under_a_point_and_none_on_a_divider` | a point on a seam belongs to no pane |

use emuterra_ui::chrome::Band;
use emuterra_ui::pane_tree::{PaneId, PaneNode};
use emuterra_ui::split::{halves, Split, SplitAxis};

/// The band the layout hands the panes in every test here — the **capture's**
/// terminal band, so the numbers are about a window somebody has looked at rather
/// than about a round number.
const BAND: Band = Band {
    x: 354.0,
    y: 122.0,
    w: 456.0,
    h: 491.0,
};

fn pane(n: u64) -> PaneId {
    PaneId(n)
}

/// The rectangle of a pane, or `None` when the tree does not hold it.
fn rect_of(tree: &PaneNode, id: PaneId, band: Band) -> Option<Band> {
    tree.rects(band)
        .into_iter()
        .find(|(pane, _)| *pane == id)
        .map(|(_, rect)| rect)
}

/// The area of two rectangles' **overlap**, which is zero for two that share an
/// edge.
fn overlap(a: Band, b: Band) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    if w <= 0.0 || h <= 0.0 {
        0.0
    } else {
        w * h
    }
}

#[test]
fn closing_a_pane_gives_its_space_to_its_sibling() {
    // One pane, cut side by side, and the right half cut again:
    //   (1 | (2 over 3))
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));
    assert!(tree.split_leaf(pane(2), SplitAxis::Horizontal, pane(3)));

    let left_before = rect_of(&tree, pane(1), BAND).expect("pane 1 is there");
    let right_before = rect_of(&tree, pane(2), BAND).expect("pane 2 is there");

    // Close the **first** half of the root cut.
    let focus = tree.close_leaf(pane(1));
    assert_eq!(focus, Some(pane(2)), "the sibling takes the focus");

    assert!(!tree.contains(pane(1)), "the closed pane is gone");
    assert!(tree.contains(pane(2)) && tree.contains(pane(3)));

    // The sibling's subtree takes the parent's place: the whole band.
    let two = rect_of(&tree, pane(2), BAND).expect("pane 2 is there");
    let three = rect_of(&tree, pane(3), BAND).expect("pane 3 is there");
    let (top, bottom) = halves(BAND, &Split::at_ratio(SplitAxis::Horizontal, 0.5));
    assert!((two.w - top.w).abs() < 0.001 && (two.h - top.h).abs() < 0.001);
    assert!((three.w - bottom.w).abs() < 0.001 && (three.h - bottom.h).abs() < 0.001);

    // And the space the closed pane had is the sibling's: the two halves of the
    // root cut covered the band, and the sibling's two panes now cover it.
    assert!(
        overlap(left_before, right_before) < 0.001,
        "the two halves of the cut overlapped"
    );
    let area = two.w * two.h + three.w * three.h;
    assert!(
        (area - BAND.w * BAND.h).abs() < 1.0,
        "the sibling's panes cover {area} of {}",
        BAND.w * BAND.h
    );
}

#[test]
fn no_close_leaves_an_empty_leaf() {
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));
    assert!(tree.split_leaf(pane(2), SplitAxis::Horizontal, pane(3)));
    assert!(tree.split_leaf(pane(3), SplitAxis::Vertical, pane(4)));

    let mut closed = Vec::new();
    for victim in [pane(1), pane(2), pane(3)] {
        closed.push(victim);
        let _ = tree.close_leaf(victim);
        assert!(
            tree.leaf_count() >= 1,
            "closing {closed:?} left the tree with no pane at all"
        );
        for leaf in tree.leaves() {
            assert!(
                !closed.contains(&leaf),
                "the closed pane {leaf} is still in the tree"
            );
            assert!(
                (1..=4).contains(&leaf.get()),
                "the tree holds a pane that was never opened: {leaf}"
            );
        }
    }
    assert_eq!(tree.leaf_count(), 1, "only one pane is left");
}

#[test]
fn the_last_leaf_cannot_be_closed() {
    let mut tree = PaneNode::leaf(pane(1));
    assert_eq!(tree.close_leaf(pane(1)), None, "the last pane stays");
    assert_eq!(tree.leaf_count(), 1);
    assert!(tree.contains(pane(1)), "the pane is still there");

    // A pane the tree does not hold is refused, and changes nothing.
    let mut two = PaneNode::leaf(pane(1));
    assert!(two.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));
    assert_eq!(two.close_leaf(pane(9)), None);
    assert_eq!(two.leaf_count(), 2);
}

#[test]
fn either_half_can_be_cut_again() {
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));

    // The chain could cut only the **second** half of a cut. The tree cuts
    // either half, and both of them.
    assert!(
        tree.split_leaf(pane(1), SplitAxis::Horizontal, pane(3)),
        "the first half of a cut cannot be cut again"
    );
    assert!(
        tree.split_leaf(pane(2), SplitAxis::Horizontal, pane(4)),
        "the second half of a cut cannot be cut again"
    );
    assert_eq!(tree.leaf_count(), 4);
    assert_eq!(tree.leaves().len(), 4);
}

#[test]
fn a_quad_is_four_leaves_that_tile_the_band() {
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.quad(pane(1), [pane(2), pane(3), pane(4)]));
    assert_eq!(tree.leaf_count(), 4);

    let rects = tree.rects(BAND);
    assert_eq!(rects.len(), 4);

    // The union is the band: the four rectangles cover every pixel of it.
    let area: f32 = rects.iter().map(|(_, r)| r.w * r.h).sum();
    assert!(
        (area - BAND.w * BAND.h).abs() < 1.0,
        "the four panes cover {area} of {}",
        BAND.w * BAND.h
    );

    // And they do not overlap.
    for i in 0..rects.len() {
        for j in (i + 1)..rects.len() {
            assert!(
                overlap(rects[i].1, rects[j].1) < 0.001,
                "the panes {:?} and {:?} overlap",
                rects[i].0,
                rects[j].0
            );
        }
    }

    // The reading order is the screen's: top left, top right, bottom left, bottom
    // right.
    assert_eq!(
        tree.leaves_in_reading_order(BAND),
        vec![pane(1), pane(2), pane(3), pane(4)]
    );

    // A quad needs three panes that are not in the tree yet.
    assert!(
        !tree.quad(pane(1), [pane(2), pane(9), pane(10)]),
        "a quad that puts a pane in the tree twice was accepted"
    );
    assert!(!tree.quad(pane(9), [pane(5), pane(6), pane(7)]));
}

#[test]
fn focus_cycle_visits_every_pane_once_in_reading_order() {
    // (1 over 3) | 2 — the tree's order is 1, 3, 2 and the screen's is 1, 2, 3.
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));
    assert!(tree.split_leaf(pane(1), SplitAxis::Horizontal, pane(3)));

    assert_eq!(
        tree.leaves(),
        vec![pane(1), pane(3), pane(2)],
        "the tree's own order"
    );
    let order = tree.leaves_in_reading_order(BAND);
    assert_eq!(order, vec![pane(1), pane(2), pane(3)], "the screen's order");

    // The cycle visits every pane exactly once and comes back round.
    let mut visited = Vec::new();
    let mut current = pane(1);
    for _ in 0..order.len() {
        visited.push(current);
        current = tree.next(current, BAND).expect("the cycle goes on");
    }
    assert_eq!(visited, order, "the cycle is the reading order");
    assert_eq!(current, pane(1), "the cycle comes back round");
    assert_eq!(tree.next(current, BAND), Some(pane(2)));

    // And backwards it is the other way round.
    assert_eq!(tree.prev(pane(1), BAND), Some(pane(3)));
}

#[test]
fn swap_exchanges_two_leaves_and_keeps_the_ratios() {
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));
    assert!(tree.split_leaf(pane(2), SplitAxis::Horizontal, pane(3)));

    let before = tree.dividers(BAND);
    let order_before = tree.leaves_in_reading_order(BAND);
    assert_eq!(order_before, vec![pane(1), pane(2), pane(3)]);

    assert!(tree.swap(pane(1), true, BAND));

    let after = tree.dividers(BAND);
    assert_eq!(
        before.len(),
        after.len(),
        "a swap does not add or remove a cut"
    );
    for (a, b) in before.iter().zip(after.iter()) {
        assert_eq!(a.axis, b.axis, "a swap does not turn a cut");
        assert!(
            (a.at - b.at).abs() < 0.001,
            "a swap moved the divider from {} to {}",
            a.at,
            b.at
        );
    }

    assert_eq!(
        tree.leaves_in_reading_order(BAND),
        vec![pane(2), pane(1), pane(3)],
        "the two panes trade places"
    );

    // And backwards it exchanges the pane with the one **before** it.
    assert!(tree.swap(pane(1), false, BAND));
    assert_eq!(
        tree.leaves_in_reading_order(BAND),
        vec![pane(1), pane(2), pane(3)]
    );
}

#[test]
fn leaf_at_finds_the_pane_under_a_point_and_none_on_a_divider() {
    let mut tree = PaneNode::leaf(pane(1));
    assert!(tree.split_leaf(pane(1), SplitAxis::Vertical, pane(2)));

    let left = rect_of(&tree, pane(1), BAND).expect("pane 1 is there");
    let right = rect_of(&tree, pane(2), BAND).expect("pane 2 is there");

    assert_eq!(
        tree.leaf_at((left.x + 4.0, left.y + 4.0), BAND),
        Some(pane(1)),
        "a point in the left half is the left pane"
    );
    assert_eq!(
        tree.leaf_at((right.x + 4.0, right.y + 4.0), BAND),
        Some(pane(2)),
        "a point in the right half is the right pane"
    );

    // The seam belongs to no pane: a click there is a drag of the divider.
    let seam = left.x + left.w;
    assert_eq!(
        tree.leaf_at((seam, left.y + 10.0), BAND),
        None,
        "the point on the seam belongs to a pane"
    );

    // Outside the band is outside every pane.
    assert_eq!(tree.leaf_at((BAND.x - 10.0, BAND.y + 10.0), BAND), None);
    assert_eq!(tree.leaf_at((BAND.x + 10.0, BAND.y - 10.0), BAND), None);

    // And the same for a stacked cut.
    let mut stacked = PaneNode::leaf(pane(1));
    assert!(stacked.split_leaf(pane(1), SplitAxis::Horizontal, pane(2)));
    let top = rect_of(&stacked, pane(1), BAND).expect("pane 1 is there");
    let seam = top.y + top.h;
    assert_eq!(
        stacked.leaf_at((top.x + 10.0, seam), BAND),
        None,
        "the point on the horizontal seam belongs to a pane"
    );
}
