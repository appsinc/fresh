//! Value pins for the inference engine, on hand-computed fixtures.
//!
//! Every number in here was worked out on paper first. The client's own
//! suite re-solves the converted frames through the real engine; this file
//! pins the *inference* (axis, gap, padding, alignment, bands, drift) so a
//! regression names the rule it broke rather than a pixel.

use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use super::{Item, Member, Plan, Refuse, plan};
use crate::theme::Theme;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

fn child(id: u64, x: f32, y: f32, w: f32, h: f32) -> Item {
    Item {
        id,
        x,
        y,
        w,
        h,
        absolute: true,
        children: Vec::new(),
    }
}

fn frame(id: u64, x: f32, y: f32, w: f32, h: f32, children: Vec<Item>) -> Item {
    Item {
        id,
        x,
        y,
        w,
        h,
        absolute: false,
        children,
    }
}

fn planned(root: &Item) -> Plan {
    plan(root, &Theme::default()).expect("the fixture converts")
}

fn utilities(plan: &Plan, frame: u64) -> Vec<&str> {
    plan.frames
        .iter()
        .find(|f| f.frame == frame)
        .expect("the frame was planned")
        .utilities
        .iter()
        .map(String::as_str)
        .collect()
}

#[test]
fn a_clean_row_reads_as_a_row() {
    // Three 40x32 chips at y 112 in a 320x56 frame at (100, 100): rel x 16,
    // 68, 120, so the gaps are 12 and 12, the left pad 16, the right pad
    // 320 - 160 = 160, and both vertical pads 12.
    let root = frame(
        1,
        100.0,
        100.0,
        320.0,
        56.0,
        vec![
            child(11, 116.0, 112.0, 40.0, 32.0),
            child(12, 168.0, 112.0, 40.0, 32.0),
            child(13, 220.0, 112.0, 40.0, 32.0),
        ],
    );
    let plan = planned(&root);
    assert_eq!(
        utilities(&plan, 1),
        [
            "flex",
            "flex-row",
            "gap-[12px]",
            "py-[12px]",
            "pl-[16px]",
            "pr-[160px]",
            "items-start"
        ],
    );
    assert_eq!(
        plan.frames[0].order,
        vec![Member::Node(11), Member::Node(12), Member::Node(13)],
    );
    assert_eq!(plan.frames[0].strip, vec![11, 12, 13]);
    assert!(plan.bands.is_empty());
    assert_eq!(plan.drift, 0.0, "a clean row re-solves exactly");
    // The ghosts are the boxes as they stand: nothing moves.
    assert_eq!(plan.ghosts[0], [116.0, 112.0, 40.0, 32.0]);
}

#[test]
fn a_clean_column_reads_as_a_column() {
    let root = frame(
        1,
        0.0,
        0.0,
        120.0,
        200.0,
        vec![
            child(11, 20.0, 10.0, 80.0, 30.0),
            child(12, 20.0, 50.0, 80.0, 30.0),
            child(13, 20.0, 90.0, 80.0, 30.0),
        ],
    );
    let plan = planned(&root);
    assert_eq!(
        utilities(&plan, 1),
        [
            "flex",
            "flex-col",
            "gap-[10px]",
            "pt-[10px]",
            "pb-[80px]",
            "px-[20px]",
            "items-start"
        ],
    );
    assert_eq!(plan.drift, 0.0);
}

#[test]
fn jittered_gaps_plan_with_the_median_and_carry_the_jitter_as_drift() {
    // Gaps of 10 and 12: the median is 11, so the middle box is predicted
    // 1px late and the last lands exactly. Drift 1, well inside the limit.
    let root = frame(
        1,
        0.0,
        0.0,
        142.0,
        40.0,
        vec![
            child(11, 0.0, 0.0, 40.0, 40.0),
            child(12, 50.0, 0.0, 40.0, 40.0),
            child(13, 102.0, 0.0, 40.0, 40.0),
        ],
    );
    let plan = planned(&root);
    assert!(utilities(&plan, 1).contains(&"gap-[11px]"));
    assert_eq!(plan.drift, 1.0);
    // The middle ghost is where flex will put it, not where it was.
    assert_eq!(plan.ghosts[1], [51.0, 0.0, 40.0, 40.0]);
}

#[test]
fn a_centred_column_reads_items_center() {
    // Widths 60, 100, 80 all centred in a 200-wide frame: only `center`
    // explains every x at once.
    let root = frame(
        1,
        0.0,
        0.0,
        200.0,
        150.0,
        vec![
            child(11, 70.0, 10.0, 60.0, 30.0),
            child(12, 50.0, 50.0, 100.0, 30.0),
            child(13, 60.0, 90.0, 80.0, 30.0),
        ],
    );
    let plan = planned(&root);
    assert_eq!(
        utilities(&plan, 1),
        [
            "flex",
            "flex-col",
            "gap-[10px]",
            "pt-[10px]",
            "pb-[30px]",
            "px-[50px]",
            "items-center"
        ],
    );
    assert_eq!(plan.drift, 0.0);
}

#[test]
fn a_row_of_cards_converts_the_cards_too() {
    // Three 100-square cards 10 apart, each holding an absolute header and
    // body: the root becomes a row and every card becomes a column.
    let card = |id: u64, x: f32| Item {
        children: vec![
            child(id * 10 + 1, x + 8.0, 18.0, 84.0, 20.0),
            child(id * 10 + 2, x + 8.0, 46.0, 84.0, 56.0),
        ],
        ..child(id, x, 10.0, 100.0, 100.0)
    };
    let root = frame(
        1,
        0.0,
        0.0,
        340.0,
        120.0,
        vec![card(2, 10.0), card(3, 120.0), card(4, 230.0)],
    );
    let plan = planned(&root);
    assert_eq!(plan.frames.len(), 4, "the root and all three cards");
    assert_eq!(
        utilities(&plan, 1),
        ["flex", "flex-row", "gap-[10px]", "p-[10px]", "items-start"],
    );
    // Every card is the same column: header over body, 8px everywhere.
    for card in [2, 3, 4] {
        assert_eq!(
            utilities(&plan, card),
            ["flex", "flex-col", "gap-[8px]", "p-[8px]", "items-start"],
        );
    }
    assert_eq!(plan.drift, 0.0);
    assert!(plan.skipped.is_empty());
}

#[test]
fn children_that_cluster_into_bands_get_wrapped() {
    // Four 40x20 chips on a 2x2 grid: no single axis explains them, but two
    // rows stacked in a column do, so each row becomes a wrapper band.
    let root = frame(
        1,
        0.0,
        0.0,
        200.0,
        100.0,
        vec![
            child(11, 10.0, 10.0, 40.0, 20.0),
            child(12, 60.0, 10.0, 40.0, 20.0),
            child(13, 10.0, 50.0, 40.0, 20.0),
            child(14, 60.0, 50.0, 40.0, 20.0),
        ],
    );
    let plan = planned(&root);
    assert_eq!(
        utilities(&plan, 1),
        [
            "flex",
            "flex-col",
            "gap-[20px]",
            "pt-[10px]",
            "pb-[30px]",
            "pl-[10px]",
            "pr-[100px]",
            "items-start"
        ],
    );
    assert_eq!(plan.frames[0].order, vec![Member::Band(0), Member::Band(1)],);
    assert_eq!(plan.bands.len(), 2);
    for band in &plan.bands {
        assert_eq!(band.name, "Row");
        assert_eq!(band.class, "flex flex-row gap-[10px] items-start");
    }
    assert_eq!(plan.bands[0].members, vec![11, 12]);
    assert_eq!(plan.bands[1].members, vec![13, 14]);
    assert_eq!(plan.drift, 0.0);
}

#[test]
fn an_overlapping_collage_refuses() {
    let root = frame(
        1,
        0.0,
        0.0,
        120.0,
        120.0,
        vec![
            child(11, 0.0, 0.0, 60.0, 60.0),
            child(12, 30.0, 30.0, 60.0, 60.0),
        ],
    );
    assert_eq!(plan(&root, &Theme::default()), Err(Refuse::Overlap));
}

#[test]
fn irregular_gaps_refuse_with_the_drift_number() {
    // Gaps of 10 and 20: the median 15 predicts the middle box 5px away,
    // which is above the stated limit: refused, with the number.
    let root = frame(
        1,
        0.0,
        0.0,
        150.0,
        40.0,
        vec![
            child(11, 0.0, 0.0, 40.0, 40.0),
            child(12, 50.0, 0.0, 40.0, 40.0),
            child(13, 110.0, 0.0, 40.0, 40.0),
        ],
    );
    let refusal = plan(&root, &Theme::default()).expect_err("too irregular");
    assert_eq!(refusal, Refuse::Drift(5.0));
    assert_eq!(
        refusal.to_string(),
        "converting would move content 5.0px, above the 2px limit",
    );
}

#[test]
fn a_single_child_converts_with_its_edges_as_padding() {
    let root = frame(
        1,
        0.0,
        0.0,
        100.0,
        100.0,
        vec![child(11, 30.0, 40.0, 20.0, 10.0)],
    );
    let plan = planned(&root);
    assert_eq!(
        utilities(&plan, 1),
        [
            "flex",
            "flex-row",
            "pt-[40px]",
            "pb-[50px]",
            "pl-[30px]",
            "pr-[50px]",
            "items-start"
        ],
    );
    assert_eq!(plan.drift, 0.0);
}

#[test]
fn an_empty_frame_refuses() {
    let root = frame(1, 0.0, 0.0, 100.0, 100.0, Vec::new());
    assert_eq!(plan(&root, &Theme::default()), Err(Refuse::Empty));
}

#[test]
fn a_frame_with_children_already_in_flow_refuses() {
    let mut in_flow = child(12, 0.0, 40.0, 40.0, 40.0);
    in_flow.absolute = false;
    let root = frame(
        1,
        0.0,
        0.0,
        100.0,
        100.0,
        vec![child(11, 0.0, 0.0, 40.0, 40.0), in_flow],
    );
    assert_eq!(plan(&root, &Theme::default()), Err(Refuse::Mixed));
}

#[test]
fn a_nested_frame_that_refuses_is_skipped_not_fatal() {
    // The card's own children collage, so the card stays absolute inside,
    // but the row around it still converts.
    let collage = Item {
        children: vec![
            child(21, 15.0, 15.0, 60.0, 60.0),
            child(22, 40.0, 40.0, 60.0, 60.0),
        ],
        ..child(2, 10.0, 10.0, 100.0, 100.0)
    };
    let root = frame(
        1,
        0.0,
        0.0,
        230.0,
        120.0,
        vec![collage, child(3, 120.0, 10.0, 100.0, 100.0)],
    );
    let plan = planned(&root);
    assert_eq!(plan.frames.len(), 1, "only the root converted");
    assert_eq!(plan.skipped, vec![2]);
}

#[test]
fn a_nested_frame_exceeding_max_drift_is_skipped_and_rolled_back() {
    // Nested card has two banded rows whose inner gaps are 10 and 20 (median
    // 15, drift 5.0px > MAX_DRIFT). The root row is exact and must succeed,
    // with the nested card listed in `skipped` and no leaked bands or ghosts.
    let drifted = Item {
        children: vec![
            child(21, 20.0, 20.0, 40.0, 20.0),
            child(22, 70.0, 20.0, 40.0, 20.0),
            child(23, 130.0, 20.0, 40.0, 20.0),
            child(24, 20.0, 60.0, 40.0, 20.0),
            child(25, 70.0, 60.0, 40.0, 20.0),
            child(26, 130.0, 60.0, 40.0, 20.0),
        ],
        ..child(2, 10.0, 10.0, 180.0, 100.0)
    };
    let root = frame(
        1,
        0.0,
        0.0,
        320.0,
        120.0,
        vec![drifted, child(3, 200.0, 10.0, 110.0, 100.0)],
    );
    let plan = planned(&root);
    assert_eq!(plan.frames.len(), 1, "only the root converted");
    assert_eq!(plan.skipped, vec![2], "drifted nested frame skipped");
    assert!(plan.bands.is_empty(), "rolled back nested bands");
    assert_eq!(plan.ghosts.len(), 2, "only the root children have ghosts");
    assert_eq!(plan.drift, 0.0, "root drift unaffected by skipped child");
}
