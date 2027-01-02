//! The 10,000-layer document, and what opening it costs (0046's scale proof).
//!
//! This is the **document half** of the scale proof. `canvas::file::file_of`
//! covers the renderer: a flat scene the GPU draws. What it cannot cover is
//! everything above the scene: a real [`Editor`] holding a real tree built by
//! running real commands, classes resolved against a real theme, `rune-layout`
//! solving the page, and `document_scene::scene` flattening it. That pipeline
//! is what "open a 10k file" actually runs, so that is what is measured here.
//!
//! **What the numbers are.** `0005-canvas-renderer.md` budgets "Open a
//! 10k-node file" at 400 ms *with visible frames only laid out*. This flatten
//! lays out the whole page: the lazy half of that budget does not exist yet.
//! So the numbers print as MEASUREMENT with the machine and profile beside
//! them, and the assertion is a sanity cap, not the 400 ms budget: capping a
//! debug build on a CI runner at a release budget would fail every honest run,
//! and relabelling the budget to fit would be worse.
//!
//! The generator is deterministic: no clock, no entropy, the same commands in
//! the same order every run, so two builds produce identical op logs and a
//! regression is a regression rather than fixture noise.

use client::layout::CLASS;
use client::tree::{NAME, TAG};
use client::{Command, Editor, Place};
use crdt::{NodeId, Op};
use doc::resolve::Active;

/// A local actor for the generator, distinct from the replay actor below so
/// the replay test cannot accidentally measure self-echo suppression.
const ACTOR: u32 = 7;
const REPLAY_ACTOR: u32 = 8;

/// Layers per top-level frame: the shape the todo names, ~40 frames of ~250.
const FRAME_LAYERS: usize = 250;

/// Deterministic text for the text layers, so shaping has real strings.
const STRINGS: &[&str] = &[
    "Order summary",
    "Continue to payment",
    "Subtotal",
    "$1,284.00",
    "All systems operational",
    "Edit shipping address",
    "Invite your team",
    "Search components",
];

/// One row of the repeating frame pattern: depth, tag, class, and whether it
/// carries text content.
struct Pattern {
    depth: usize,
    tag: &'static str,
    class: &'static str,
    text: bool,
}

/// The ten-row cycle a section's content repeats: rows, cards, bars, text.
/// Classes come from the seed's proven vocabulary (`document.rs`), because a
/// generator that invented classes would measure the refusal path.
const CYCLE: &[Pattern] = &[
    Pattern {
        depth: 3,
        tag: "div",
        class: "flex flex-row items-center justify-between w-full h-10",
        text: false,
    },
    Pattern {
        depth: 4,
        tag: doc::jsx::TEXT_TAG,
        class: "w-24 h-6",
        text: true,
    },
    Pattern {
        depth: 4,
        tag: "div",
        class: "flex flex-col gap-3 p-5 w-full bg-panel dark:bg-panel-dark",
        text: false,
    },
    Pattern {
        depth: 5,
        tag: doc::jsx::TEXT_TAG,
        class: "w-40 h-5",
        text: true,
    },
    Pattern {
        depth: 5,
        tag: "div",
        class: "flex flex-row gap-2 w-full h-5 bg-muted dark:bg-muted-dark",
        text: false,
    },
    Pattern {
        depth: 4,
        tag: doc::jsx::TEXT_TAG,
        class: "w-20 h-5",
        text: true,
    },
    Pattern {
        depth: 4,
        tag: "div",
        class: "flex flex-row items-center justify-between w-full h-6 bg-line dark:bg-line-dark",
        text: false,
    },
    Pattern {
        depth: 4,
        tag: doc::jsx::TEXT_TAG,
        class: "w-24 h-6",
        text: true,
    },
    Pattern {
        depth: 4,
        tag: "div",
        class: "w-20 h-5 bg-ink dark:bg-ink-dark",
        text: false,
    },
    Pattern {
        depth: 4,
        tag: doc::jsx::TEXT_TAG,
        class: "w-40 h-5",
        text: true,
    },
];

/// The 10k document: theme, one page, then `layers` element rows under it,
/// as ~40 top-level frames of [`FRAME_LAYERS`] with sections nested inside.
/// Returns the editor, the ops that built the content (the shape a Durable
/// Object replays), and the page.
fn scale_document(layers: usize) -> (Editor, Vec<Op>, NodeId) {
    let mut ops: Vec<Op> = Vec::new();
    let mut editor = Editor::new(ACTOR);
    editor
        .run(client::theme::create(crate::document::TOKENS))
        .expect("the theme is expressible as a command");
    let page = editor
        .run(client::page::create("Scale"))
        .expect("a page is expressible as a command")
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("the insert makes a node");

    let mut made = 0usize;
    let mut frame = 0usize;
    // `stack[d]` is the node open at depth `d + 1`, the same shape the seed
    // uses: a row attaches to whatever is above it.
    let mut stack: Vec<NodeId> = Vec::new();
    while made < layers {
        let budget = FRAME_LAYERS.min(layers - made);
        for n in 0..budget {
            let (depth, tag, class, text) = if n == 0 {
                (
                    1,
                    "div",
                    "flex flex-col gap-5 p-6 w-full bg-page dark:bg-page-dark",
                    false,
                )
            } else if n % 83 == 1 {
                // A new section band: three per full frame.
                (
                    2,
                    "div",
                    "flex flex-col gap-3 p-5 w-full bg-panel dark:bg-panel-dark",
                    false,
                )
            } else {
                let p = &CYCLE[(n - 2) % CYCLE.len()];
                (p.depth, p.tag, p.class, p.text)
            };
            stack.truncate(depth - 1);
            let parent = stack.last().copied().unwrap_or(page);
            let index = made + n;
            let mut props = vec![
                (NAME.to_string(), format!("Layer {index}")),
                (TAG.to_string(), tag.to_string()),
                (CLASS.to_string(), class.to_string()),
            ];
            if text {
                props.push((
                    doc::jsx::node::key::TEXT.to_string(),
                    STRINGS[index % STRINGS.len()].to_string(),
                ));
            }
            let applied = editor
                .run(Command::Insert {
                    parent,
                    place: Place::Last,
                    props,
                })
                .expect("the generator uses only proven classes and tags");
            ops.extend(applied.ops.iter().cloned());
            let node = applied
                .ops
                .iter()
                .find_map(|op| match op {
                    Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
                .expect("an insert produces an InsertNode");
            stack.push(node);
        }
        made += budget;
        frame += 1;
        stack.clear();
    }
    assert_eq!(made, layers);
    assert!(frame >= layers / FRAME_LAYERS);
    editor.clear_history();
    (editor, ops, page)
}

/// How many element rows the page actually holds, by the same walk the layer
/// rail uses: the apparatus check that 10,000 means 10,000.
fn rows_under(editor: &Editor, page: NodeId) -> usize {
    client::tree::rows_of(editor, page).len()
}

#[test]
fn the_10k_document_is_the_size_it_says_and_deterministic() {
    let (editor, ops, page) = scale_document(1_000);
    assert_eq!(rows_under(&editor, page), 1_000);
    // Deterministic: the same commands mint the same ids and the same ops,
    // which is what makes the open measurement comparable across runs.
    let (_, again, _) = scale_document(1_000);
    assert_eq!(ops, again, "two builds must be op-for-op identical");
}

#[test]
fn the_10k_document_has_the_mix_it_claims() {
    let (editor, _, page) = scale_document(10_000);
    let rows = client::tree::rows_of(&editor, page);
    assert_eq!(rows.len(), 10_000);
    // `Row::depth` counts from 0 at the page's children, so the top-level
    // frames are depth 0 and the generator's depth 4 is a row depth of 3.
    let frames = rows.iter().filter(|r| r.depth == 0).count();
    assert_eq!(frames, 40, "10,000 over 250-layer frames is 40 frames");
    let text = rows
        .iter()
        .filter(|r| matches!(r.kind, client::Kind::Text))
        .count();
    assert!(
        text > 3_000,
        "a product page is heavy with text layers: {text}"
    );
    let deep = rows.iter().filter(|r| r.depth >= 3).count();
    assert!(
        deep > 2_000,
        "the tree really nests: {deep} rows at the cycle's deep levels"
    );
}

/// **Open cost, measured.** Two phases of a real open, timed separately so a
/// regression names its stage:
///
/// - **replay**: a fresh editor receives the 10k op log, the shape both a
///   Durable Object catch-up and a local file open take;
/// - **flatten**: classes resolve, `rune-layout` solves the page, text
///   shapes, and the scene is built, via the same `document_scene::scene`
///   the canvas calls.
///
/// Prints MEASUREMENT lines; asserts a sanity cap only (module docs say why
/// the 400 ms budget is not asserted here).
#[test]
fn opening_the_10k_document_is_measured_not_assumed() {
    let (editor, ops, page) = scale_document(10_000);
    assert_eq!(rows_under(&editor, page), 10_000);

    // Replay, with its own apparatus check on the first run.
    let mut replayed = Editor::new(REPLAY_ACTOR);
    replayed.receive(ops.iter());
    assert_eq!(
        rows_under(&replayed, page),
        10_000,
        "the op log reproduces the document"
    );
    let mut replay_samples = Vec::new();
    for _ in 0..5 {
        let start = std::time::Instant::now();
        let mut fresh = Editor::new(REPLAY_ACTOR);
        fresh.receive(ops.iter());
        std::hint::black_box(&fresh);
        replay_samples.push(start.elapsed());
    }

    // Flatten and first scene build, through the canvas's own entry point.
    let mut atlas = typeset::atlas::Atlas::new();
    let build = |atlas: &mut typeset::atlas::Atlas| {
        crate::document_scene::scene(
            &editor,
            page,
            Active::default(),
            [0.0, 0.0, 0.0, 1.0],
            atlas,
            crate::document_scene::Overlay::default(),
        )
    };
    let first = build(&mut atlas);
    assert!(
        first.len() >= 10_000,
        "the flatten emits at least one instance per layer: {}",
        first.len()
    );
    assert!(
        first.nodes().iter().any(|n| n.glyph.is_some()),
        "the text layers really shaped: no glyph reached the scene"
    );
    // Three samples: a debug flatten of 10k layers costs tens of seconds, so
    // this is the one test where more samples would price the suite out of
    // CI. The probe that sized this (1k/2k/4k, three runs each) showed run
    // variance within a few percent, so three is enough to catch a class
    // regression, which is what the cap is for.
    let mut flatten_samples = Vec::new();
    for _ in 0..3 {
        let start = std::time::Instant::now();
        std::hint::black_box(build(&mut atlas));
        flatten_samples.push(start.elapsed());
    }

    let replay = canvas::bench::Percentiles::of(&mut replay_samples);
    let flatten = canvas::bench::Percentiles::of(&mut flatten_samples);
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!(
        "MEASUREMENT ({} {} {profile}): open the 10k document\n\
         replay 10k ops into a fresh editor ({} samples): p50 {:?} p95 {:?} worst {:?}\n\
         flatten + first scene build ({} samples):        p50 {:?} p95 {:?} worst {:?}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        replay.samples,
        replay.p50,
        replay.p95,
        replay.worst,
        flatten.samples,
        flatten.p50,
        flatten.p95,
        flatten.worst,
    );
    // Sanity caps only, debug-aware and sized from measurement: an M2 Max
    // debug run measured replay p50 ~136 ms and flatten p50 ~23 s (the
    // flatten emits ~85k instances: every text layer shapes into glyph
    // quads). The caps sit roughly 5x over those with CI-runner headroom, so
    // they trip on a class regression (the accidental O(n^2) a 10k file
    // exists to catch) and not on a slow runner.
    let debug = cfg!(debug_assertions);
    let replay_cap = std::time::Duration::from_millis(if debug { 5_000 } else { 1_000 });
    let flatten_cap = std::time::Duration::from_millis(if debug { 120_000 } else { 12_000 });
    assert!(
        replay.p95 < replay_cap,
        "replaying the 10k op log took p95 {:?} against the {replay_cap:?} sanity cap",
        replay.p95
    );
    assert!(
        flatten.p95 < flatten_cap,
        "flattening the 10k document took p95 {:?} against the {flatten_cap:?} sanity cap",
        flatten.p95
    );
}

/// The photon scene really is the 10k file. `just bench-photon` drives
/// `--scene scale-dark` on a visible window; headless, this is the proof that
/// what that window draws is the same deterministic file every other half of
/// the scale proof measures, and that it cannot present the demo grid's
/// instances (the generations differ).
#[test]
fn the_scale_scene_draws_the_10k_file() {
    use crate::canvas_host::HasView;
    let (_, set) = crate::scenes::SCENES
        .iter()
        .find(|(key, _)| *key == "scale-dark")
        .expect("the scale scene is registered");
    let mut s = crate::State::default();
    set(&mut s);
    assert!(s.canvas, "the scale scene is the canvas surface");
    assert!(s.scale_file, "the scale scene draws the file");
    let scene = s.build_scene(true);
    assert_eq!(scene.len(), 10_000, "the window draws the 10k file");
    assert_ne!(
        s.scene_generation(),
        crate::State::default().scene_generation(),
        "the scale scene and the demo grid must not share a generation"
    );
}
