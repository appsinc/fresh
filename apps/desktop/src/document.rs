//! The document D-16 is drawn from.
//!
//! A fixture still — nothing opens a file yet — but a fixture of the right
//! *kind*: a real [`Editor`] holding a real document, built by running real
//! commands. Nothing here reaches into the `Document`, because nothing can
//! (`crates/client`). If a layer in the design cannot be expressed as a command,
//! that is the command set being wrong and this is where it shows.
//!
//! What it replaces was a `&[(&str, u8, bool)]` constant: labels, indents and a
//! hardcoded selected flag, with no node behind any of it. The inspector sat
//! next to it printing a different layer's name, and nothing could have noticed.
//!
//! The content is D-16's artboard (`0013-v1-screens.md`), layer for layer.

use canvas::{Node, Scene};
use client::layout::{CLASS, Space};
use client::tree::{Kind, NAME, TAG};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::layout::{Align, Axis, Sizing};
use doc::theme::Theme;

/// The actor this shell edits as.
///
/// 1 rather than 0 deliberately: `crates/sync` applies optimistically as actor
/// 0 and the room assigns from 1 (D-062), so a local editor that called itself
/// 0 would be permanently outranked on every tie-break.
const ACTOR: u32 = 1;

/// One layer in the seed, with the depth it sits at.
struct Seed {
    depth: u8,
    name: &'static str,
    kind: Kind,
    /// The layer's `className` — which *is* its layout (0034). Every frame here
    /// is auto layout, because D-033 makes that what a frame is.
    class: &'static str,
}

/// The document's own theme.
///
/// Not `crates/ui/tokens.css`: that is the editor's chrome, and artwork does not
/// follow the app theme. A real file carries its own `@theme`, so the seed does
/// too — and a document whose spacing came from our UI would lay out differently
/// on a different build of the editor.
#[must_use]
pub(crate) fn theme() -> Theme {
    Theme::parse(
        r"
@theme {
  --spacing-0: 0px;
  --spacing-1: 4px;
  --spacing-2: 8px;
  --spacing-3: 12px;
  --spacing-4: 16px;
  --spacing-5: 20px;
  --spacing-6: 24px;
  --spacing-8: 32px;
  --spacing-10: 40px;
  --spacing-12: 48px;
  --spacing-16: 64px;
  --spacing-20: 80px;
  --spacing-24: 96px;
  --color-page: #FFFFFF;
  --color-panel: #F4F4F5;
  --color-line: #E4E4E7;
  --color-ink: #27272A;
  --color-muted: #A1A1AA;
  --color-brand: #2563EB;
}
",
    )
}

/// The box the seeded page is laid out into — D-16's desktop artboard.
pub(crate) const PAGE: (f32, f32) = (560.0, 640.0);

/// D-16's layer tree, exactly as the artboard draws it.
///
/// Ten rows. The fixture this replaces had nine and omitted `Button · Primary`
/// — the one row the artboard marks selected.
const LAYERS: &[Seed] = &[
    Seed {
        depth: 0,
        name: "Checkout page",
        kind: Kind::Frame,
        class: "flex flex-col gap-5 p-6 w-full bg-page",
    },
    Seed {
        depth: 1,
        name: "Header",
        kind: Kind::Frame,
        class: "flex flex-row items-center justify-between w-full h-10",
    },
    Seed {
        depth: 2,
        name: "Logo",
        kind: Kind::Text,
        class: "w-20 h-5 bg-ink",
    },
    Seed {
        depth: 2,
        name: "Nav",
        kind: Kind::Frame,
        class: "flex flex-row gap-3 h-5 w-24 bg-muted",
    },
    Seed {
        depth: 1,
        name: "Order summary",
        kind: Kind::Frame,
        class: "flex flex-col gap-3 p-5 w-full bg-panel",
    },
    Seed {
        depth: 2,
        name: "Heading",
        kind: Kind::Text,
        class: "w-24 h-6 bg-ink",
    },
    Seed {
        depth: 2,
        name: "LineItem",
        kind: Kind::Instance,
        class: "flex flex-row items-center justify-between w-full h-8 bg-line",
    },
    Seed {
        depth: 2,
        name: "Totals",
        kind: Kind::Frame,
        class: "flex flex-row items-center justify-between w-full h-6 bg-line",
    },
    Seed {
        depth: 1,
        name: "Button · Primary",
        kind: Kind::Instance,
        class: "flex flex-row items-center justify-center w-full h-10 bg-brand",
    },
    Seed {
        depth: 1,
        name: "Trust badges",
        kind: Kind::Frame,
        class: "flex flex-row gap-2 w-full h-5 bg-muted",
    },
];

/// The layer the artboard shows selected.
const SELECTED: &str = "Button · Primary";

/// Properties the inspector reads. Authored like any others, so editing one is
/// a `Set` and undoing it is free.
/// Properties beyond layout that the inspector shows.
///
/// Layout is **not** here: it is the class string (0034). What is left is the
/// handful of fields that are genuinely separate properties, and `prop:fill`
/// stays until Fill lands properly as parity §5.
const PROPS: &[(&str, &str)] = &[
    ("prop:x", "0"),
    ("prop:y", "0"),
    ("prop:opacity", "100%"),
    ("prop:radius", "8"),
];

/// The seeded editor, with the artboard's layer selected.
#[must_use]
pub(crate) fn seeded() -> Editor {
    build(true)
}

/// The same document with nothing selected — D-15.
#[must_use]
pub(crate) fn seeded_unselected() -> Editor {
    build(false)
}

fn build(select: bool) -> Editor {
    let mut editor = Editor::new(ACTOR);

    // `stack[d]` is the node currently open at depth `d`, so a seed row attaches
    // to whatever is above it. A flat list with depths is how the design file
    // reads, and turning it into a tree here keeps the table readable.
    let mut stack: Vec<NodeId> = Vec::new();
    let mut selected = None;

    for layer in LAYERS {
        let depth = usize::from(layer.depth);
        stack.truncate(depth);
        let parent = stack.last().copied().unwrap_or(ROOT);

        let mut props = vec![
            (NAME.to_string(), layer.name.to_string()),
            (TAG.to_string(), layer.kind.tag().to_string()),
            (CLASS.to_string(), layer.class.to_string()),
        ];
        if layer.name == SELECTED {
            props.extend(
                PROPS
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string())),
            );
        }

        let applied = editor
            .run(Command::Insert {
                parent,
                place: Place::Last,
                props,
            })
            // The seed is a constant and the command set is closed: a refusal
            // here means one of the two changed under the other, which is a
            // bug to fix rather than a case to handle.
            .expect("the seed must be expressible as commands");

        let node = applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("an insert produces an InsertNode");

        if layer.name == SELECTED {
            selected = Some(node);
        }
        stack.push(node);
    }

    if let Some(node) = selected
        && select
    {
        editor.selection_mut().select(node);
    }

    // The seed is setup, not something the user did. Leaving it on the stack
    // would let one undo delete the document.
    editor.clear_history();
    editor
}

/// D-29's AUTO LAYOUT rows for a node, read from its class string.
///
/// `0013-v1-screens.md` D-29 is *"Inspector — layout & auto layout"* and draws
/// exactly these six: Direction, Gap, Padding, Align, Width, Height. The values
/// are the node's real layout, so the panel cannot disagree with the canvas —
/// both read the same class string.
///
/// **Figma's words, not Tailwind's** (D-022). The designer reads `Horizontal`
/// and `16`; the file carries `flex-row` and `p-4`.
#[must_use]
pub(crate) fn layout_fields(editor: &Editor, node: NodeId) -> Vec<(&'static str, String)> {
    let theme = theme();
    let parent = client::layout::parent_axis(editor, node, &theme);
    let layout = client::layout::layout_of(editor, node, parent, &theme);
    if !layout.flex {
        // An honest empty state. A frame that is not auto layout has no
        // direction or gap, and showing zeroes would invent values it does not
        // have.
        return vec![("Layout", "None".to_string())];
    }
    vec![
        ("Direction", direction_word(layout.axis).to_string()),
        ("Gap", number(layout.gap.0)),
        ("Padding", number(layout.padding[0])),
        ("Align", align_word(layout.align).to_string()),
        ("Width", sizing_word(layout.width)),
        ("Height", sizing_word(layout.height)),
    ]
}

/// The other inspector rows — the ones that are genuinely properties.
#[must_use]
pub(crate) fn inspector_fields(
    editor: &Editor,
    node: NodeId,
) -> Vec<(&'static str, &'static str, String)> {
    const ROWS: &[(&str, &str)] = &[
        ("prop:x", "X"),
        ("prop:y", "Y"),
        ("prop:opacity", "Opacity"),
        ("prop:radius", "Radius"),
    ];
    ROWS.iter()
        .map(|(key, label)| {
            let value = editor
                .document()
                .get(node, key)
                .unwrap_or("\u{2014}")
                .to_string();
            (*key, *label, value)
        })
        .collect()
}

const fn direction_word(axis: Axis) -> &'static str {
    match axis {
        Axis::Row => "Horizontal",
        Axis::RowReverse => "Horizontal reversed",
        Axis::Column => "Vertical",
        Axis::ColumnReverse => "Vertical reversed",
    }
}

const fn align_word(align: Align) -> &'static str {
    match align {
        Align::Start => "Start",
        Align::Center => "Centre",
        Align::End => "End",
        Align::Stretch => "Stretch",
        Align::Baseline => "Baseline",
    }
}

fn sizing_word(sizing: Sizing) -> String {
    match sizing {
        Sizing::Hug => "Hug".to_string(),
        Sizing::Fill => "Fill".to_string(),
        Sizing::Fixed(px) => number(px),
    }
}

/// `16` rather than `16.0` — the inspector is read by people.
fn number(value: f32) -> String {
    let text = format!("{value}");
    match text.strip_suffix(".0") {
        Some(trimmed) => trimmed.to_string(),
        None => text,
    }
}

/// The seeded document as a canvas scene.
///
/// This is the whole pipeline in one function: the document's class strings are
/// read as layout, `rune-layout` solves them, and the rectangles that come back
/// become GPU instances. Nothing between the inspector and the pixels is faked,
/// which is what makes a reflow in a screenshot evidence rather than a claim.
///
/// Canvas content is **not Rune elements** (D-005) — these are instances in one
/// Rune element owning a custom draw.
#[must_use]
pub(crate) fn scene(editor: &Editor) -> Scene {
    let theme = theme();
    let mut scene = Scene::new();
    let Some(page) = editor.children(ROOT).first().copied() else {
        return scene;
    };

    // The page sits inset from the slot's corner so it reads as artwork on a
    // canvas rather than as a panel bolted to the edge.
    const INSET: f32 = 48.0;

    for rect in client::layout::solve(editor, page, Space::Fixed(PAGE.0, PAGE.1), &theme) {
        let selected = editor.selection().contains(rect.node);
        scene.push(Node {
            rect: [rect.x + INSET, rect.y + INSET, rect.w, rect.h],
            radius: 4.0,
            fill: fill_of(editor, rect.node, &theme),
            // The selected node gets a ring, which is the only thing on the
            // canvas that follows the *editor* rather than the artwork.
            border_width: if selected { 2.0 } else { 0.0 },
            border: SELECTION_RING,
        });
    }
    scene
}

/// The accent ring drawn around the selected node.
///
/// A literal because artwork does not follow the app theme, and this is drawn
/// into the artwork's own space. It is the editor's accent at both themes.
const SELECTION_RING: [f32; 4] = [0.145, 0.388, 0.922, 1.0];

/// A node's fill, from its `bg-*` class.
///
/// Fill proper is parity §5 and belongs beside `Layout` in `crates/doc` when it
/// lands. This reads the one utility the seed uses so the canvas shows a design
/// rather than ten identical grey boxes — deliberately small, and deliberately
/// here rather than in `doc`, so it is obvious it is not the real thing yet.
fn fill_of(editor: &Editor, node: NodeId, theme: &Theme) -> [f32; 4] {
    const TRANSPARENT: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
    let class = editor
        .document()
        .get(node, client::layout::CLASS)
        .unwrap_or_default();
    let Some(token) = class
        .split_whitespace()
        .find_map(|utility| utility.strip_prefix("bg-"))
    else {
        return TRANSPARENT;
    };
    theme
        .get(doc::theme::Namespace::Color, token)
        .and_then(rgba)
        .unwrap_or(TRANSPARENT)
}

/// `#RRGGBB` to straight RGBA in 0..=1.
fn rgba(hex: &str) -> Option<[f32; 4]> {
    let hex = hex.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let channel = |at: usize| {
        u8::from_str_radix(hex.get(at..at + 2)?, 16)
            .ok()
            .map(|v| f32::from(v) / 255.0)
    };
    Some([channel(0)?, channel(2)?, channel(4)?, 1.0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use client::tree;

    #[test]
    fn the_seed_matches_the_artboards_layer_tree() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        assert_eq!(
            rows.len(),
            LAYERS.len(),
            "ten layers, as the artboard draws"
        );
        for (row, seed) in rows.iter().zip(LAYERS) {
            assert_eq!(row.label, seed.name);
            assert_eq!(row.depth, seed.depth, "{}", seed.name);
            assert_eq!(row.kind, seed.kind, "{}", seed.name);
        }
    }

    #[test]
    fn the_artboards_selected_layer_is_the_selected_one() {
        // The fixture this replaces selected `Order summary` while the
        // inspector printed `Button · Primary`. A document cannot disagree
        // with itself that way.
        let editor = seeded();
        let rows = tree::rows(&editor);
        let selected: Vec<_> = rows.iter().filter(|r| r.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].label, SELECTED);
        assert_eq!(editor.selection().len(), 1);
    }

    #[test]
    fn the_seed_leaves_nothing_to_undo() {
        // Otherwise the first undo a user presses deletes the document.
        assert!(!seeded().history().can_undo());
    }

    #[test]
    fn the_selected_node_carries_the_inspectors_properties() {
        let editor = seeded();
        let node = editor.selection().key().expect("a selection");
        let fields = inspector_fields(&editor, node);
        assert_eq!(fields.len(), 4);
        assert!(
            fields.iter().all(|(_, _, value)| value != "—"),
            "every field the artboard shows must have a value: {fields:?}"
        );
    }

    #[test]
    fn a_node_without_properties_shows_a_placeholder_rather_than_blank() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        let plain = rows.iter().find(|r| r.label == "Nav").expect("Nav");
        let fields = inspector_fields(&editor, plain.node);
        assert!(fields.iter().all(|(_, _, value)| value == "—"));
    }
}
