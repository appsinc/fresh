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
use client::tree::{NAME, TAG};
use client::{Command, Editor, Place, ROOT};
use crdt::{NodeId, Op};
use doc::layout::{Align, Axis, Sizing};
use doc::resolve::Active;
use doc::theme::{Namespace, Theme};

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
    /// The real JSX tag: a lowercase host element, or a capitalised component
    /// name for an instance. `client::tree::Kind` is derived from it, the same
    /// rule `doc::jsx::Node::is_component` uses.
    tag: &'static str,
    /// The layer's `className` — which *is* its layout (0034). Every frame here
    /// is auto layout, because D-033 makes that what a frame is.
    class: &'static str,
}

/// The document's own variables.
///
/// Not `crates/ui/tokens.css`: that is the editor's chrome, and artwork does
/// not follow the app theme. A real file carries its own `@theme`, so the seed
/// does too — and a document whose colours came from our UI would be a
/// different document on a different build of the editor.
///
/// **Paired by mode rather than by suffix.** `--color-page` is white and the
/// page carries `dark:bg-ink` for the other mode, because `0004-tailwind-subset.md`
/// fixes mode as the `dark:` variant. The `-lt` suffix in `crates/ui/tokens.css`
/// is our chrome's convention and belongs to the editor, not to documents.
pub(crate) const TOKENS: &[(Namespace, &str, &str)] = &[
    (Namespace::Color, "page", "#FFFFFF"),
    (Namespace::Color, "panel", "#F4F4F5"),
    (Namespace::Color, "line", "#E4E4E7"),
    (Namespace::Color, "ink", "#18181B"),
    (Namespace::Color, "muted", "#A1A1AA"),
    (Namespace::Color, "brand", "#2563EB"),
    // The dark mode of the same design. One file, two modes — which is the
    // whole argument for variables over two files that drift.
    (Namespace::Color, "page-dark", "#111113"),
    (Namespace::Color, "panel-dark", "#1C1C1F"),
    (Namespace::Color, "line-dark", "#2A2A2F"),
    (Namespace::Color, "ink-dark", "#F4F4F5"),
    (Namespace::Color, "muted-dark", "#71717A"),
    (Namespace::Color, "brand-dark", "#3B82F6"),
    (Namespace::Spacing, "0", "0px"),
    (Namespace::Spacing, "1", "4px"),
    (Namespace::Spacing, "2", "8px"),
    (Namespace::Spacing, "3", "12px"),
    (Namespace::Spacing, "4", "16px"),
    (Namespace::Spacing, "5", "20px"),
    (Namespace::Spacing, "6", "24px"),
    (Namespace::Spacing, "8", "32px"),
    (Namespace::Spacing, "10", "40px"),
    (Namespace::Spacing, "12", "48px"),
    (Namespace::Spacing, "16", "64px"),
    (Namespace::Spacing, "20", "80px"),
    (Namespace::Spacing, "24", "96px"),
];

/// The seeded document's theme, read back out of the document.
///
/// Through the node rather than from [`TOKENS`], so every reader sees what the
/// document actually holds — including after an edit. A helper that returned
/// the constant would show the panel one thing and paint the canvas another,
/// which is the defect class this whole track exists to remove.
#[must_use]
pub(crate) fn theme(editor: &Editor) -> Theme {
    client::theme::of(editor)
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
        tag: "div",
        class: "flex flex-col gap-5 p-6 w-full bg-page dark:bg-page-dark",
    },
    Seed {
        depth: 1,
        name: "Header",
        tag: "div",
        class: "flex flex-row items-center justify-between w-full h-10",
    },
    Seed {
        depth: 2,
        name: "Logo",
        tag: doc::jsx::TEXT_TAG,
        class: "w-20 h-5 bg-ink dark:bg-ink-dark",
    },
    Seed {
        depth: 2,
        name: "Nav",
        tag: "div",
        class: "flex flex-row gap-3 h-5 w-24 bg-muted dark:bg-muted-dark",
    },
    Seed {
        depth: 1,
        name: "Order summary",
        tag: "div",
        class: "flex flex-col gap-3 p-5 w-full bg-panel dark:bg-panel-dark",
    },
    Seed {
        depth: 2,
        name: "Heading",
        tag: doc::jsx::TEXT_TAG,
        class: "w-24 h-6 bg-ink dark:bg-ink-dark",
    },
    Seed {
        depth: 2,
        name: "LineItem",
        tag: "LineItem",
        // Empty: everything this layer renders comes from its component. An
        // instance's class is overrides and nothing else (0038).
        class: "",
    },
    Seed {
        depth: 2,
        name: "Totals",
        tag: "div",
        class: "flex flex-row items-center justify-between w-full h-6 bg-line dark:bg-line-dark",
    },
    Seed {
        depth: 1,
        name: "Button · Primary",
        tag: "Button",
        class: "",
    },
    Seed {
        depth: 1,
        name: "Trust badges",
        tag: "div",
        class: "flex flex-row gap-2 w-full h-5 bg-muted dark:bg-muted-dark",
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

/// The seed and its ops, for the local MCP mount.
#[must_use]
pub(crate) fn seeded_with_ops() -> (Editor, Vec<Op>) {
    build_with_ops(true)
}

fn build(select: bool) -> Editor {
    build_with_ops(select).0
}

/// The seed, plus the ops that produced it.
///
/// **Added for the local MCP mount** (`crate::mcp`), which replays an op log
/// rather than holding a `Document` — the same shape the Durable Object uses, so
/// that local and remote derive their state through identical code. `Document`
/// cannot hand its ops back, and reconstructing them here would mint new stamps
/// for writes that already happened, so they are captured where they are made.
fn build_with_ops(select: bool) -> (Editor, Vec<Op>) {
    let mut seed_ops: Vec<Op> = Vec::new();
    let mut editor = Editor::new(ACTOR);

    // The theme first, because everything else resolves against it.
    editor
        .run(client::theme::create(TOKENS))
        .expect("the theme must be expressible as a command");
    for (name, source) in COMPONENTS {
        editor
            .run(client::component::declare(name, source))
            .expect("a component must be expressible as a command");
    }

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
            (TAG.to_string(), layer.tag.to_string()),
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
        seed_ops.extend(applied.ops.iter().cloned());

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
    (editor, seed_ops)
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
pub(crate) fn layout_fields(
    editor: &Editor,
    node: NodeId,
    active: Active,
) -> Vec<(&'static str, String)> {
    let theme = theme(editor);
    let library = client::component::library(editor);
    let parent = client::layout::parent_axis(editor, node, &theme);
    // Through the library: an instance's layout is mostly its component's, and
    // reading it without one shows a panel full of zeroes for a button that is
    // plainly 40 pixels tall on the canvas beside it.
    let layout = client::layout::layout_of_with(editor, node, parent, active, &library, &theme);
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

/// What an inspector row shows when the node does not set that property.
///
/// A word rather than a dash: the product writes no em-dashes anywhere a
/// person reads (`AGENTS.md`), and "not set" is what the blank actually
/// means, which a glyph leaves the reader to infer.
pub(crate) const EMPTY: &str = "Not set";

/// The other inspector rows: the ones that are genuinely properties.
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
                .unwrap_or(EMPTY)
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

/// The inset between the canvas slot's corner and the page's.
///
/// Shared by [`scene`] and [`hit`] because they have to agree: a hit test that
/// used a different inset would select the node 48 points away from the one
/// under the pointer, which looks like a selection bug and is an arithmetic
/// one.
pub(crate) const INSET: f32 = 48.0;

/// Which node is under a point, in canvas space.
///
/// **The last containing rect wins.** `solve_with` returns parents before
/// children, so the deepest node under the pointer is the last one that
/// contains it. Taking the first would select the page every time, since the
/// page contains everything.
#[must_use]
pub(crate) fn hit(editor: &Editor, active: Active, x: f32, y: f32) -> Option<NodeId> {
    let page = page(editor)?;
    let theme = theme(editor);
    let library = client::component::library(editor);
    client::layout::solve_with(
        editor,
        page,
        Space::Fixed(PAGE.0, PAGE.1),
        active,
        &library,
        &theme,
    )
    .into_iter()
    .rfind(|rect| {
        let (left, top) = (rect.x + INSET, rect.y + INSET);
        x >= left && x <= left + rect.w && y >= top && y <= top + rect.h
    })
    .map(|rect| rect.node)
}

/// The selected node's solved size, for the status bar's readout.
///
/// **Solved, not declared.** A node whose width is `Fill` has no width of its
/// own, and a readout that printed the class string would say `Fill` where the
/// person can plainly see a number of pixels on the canvas. This runs the same
/// layout the canvas runs, so the two cannot disagree.
#[must_use]
pub(crate) fn selected_size(editor: &Editor, active: Active) -> Option<(f32, f32)> {
    let node = editor.selection().key()?;
    let page = page(editor)?;
    let theme = theme(editor);
    let library = client::component::library(editor);
    client::layout::solve_with(
        editor,
        page,
        Space::Fixed(PAGE.0, PAGE.1),
        active,
        &library,
        &theme,
    )
    .into_iter()
    .find(|rect| rect.node == node)
    .map(|rect| (rect.w, rect.h))
}

/// Which breakpoint a width falls into, from `--breakpoint-*`.
///
/// A **readout** rather than a control: `doc::resolve` does not apply
/// breakpoint variants yet (that is D-35), so what the chips report is the
/// breakpoint the selection is already sitting at, not one you can pick. A lit
/// chip you cannot change is honest; a chip that accepts a click and changes
/// nothing is not.
#[must_use]
pub(crate) fn breakpoint_of(width: f32) -> usize {
    if width >= 1440.0 {
        2
    } else if width >= 768.0 {
        1
    } else {
        0
    }
}

/// The seeded document as a canvas scene, in the mode in force.
///
/// The whole pipeline in one function: the document's class strings are
/// resolved against the mode, read as layout, solved by `rune-layout`, and the
/// rectangles that come back become GPU instances with colours the document's
/// own variables supply. Nothing between the token panel and the pixels is
/// faked, which is what makes a mode switch in a screenshot evidence rather
/// than a claim.
///
/// Canvas content is **not Rune elements** (D-005) — these are instances in one
/// Rune element owning a custom draw.
#[must_use]
pub(crate) fn scene(editor: &Editor, active: Active, chrome_line: [f32; 4]) -> Scene {
    let theme = theme(editor);
    let mut scene = Scene::new();
    let Some(page) = page(editor) else {
        return scene;
    };

    let library = client::component::library(editor);
    for rect in client::layout::solve_with(
        editor,
        page,
        Space::Fixed(PAGE.0, PAGE.1),
        active,
        &library,
        &theme,
    ) {
        let selected = editor.selection().contains(rect.node);
        // **The page gets an edge from the chrome, not from the artwork.**
        // `AGENTS.md` records this one: a dark page on a dark canvas is within
        // a shade of it, so an unbordered plate has no edge and the design
        // reads as bars floating on nothing. The fill is the document's and
        // does not flip with the app theme; the edge is the editor's and does,
        // exactly like the selection ring beside it.
        let edge = rect.node == page && !selected;
        scene.push(Node {
            rect: [rect.x + INSET, rect.y + INSET, rect.w, rect.h],
            radius: 4.0,
            fill: client::paint::fill_with(editor, rect.node, active, &library, &theme),
            // The selected node gets a ring, which is the only thing on the
            // canvas that follows the *editor* rather than the artwork.
            border_width: if selected {
                2.0
            } else if edge {
                1.0
            } else {
                0.0
            },
            border: if selected {
                SELECTION_RING
            } else {
                chrome_line
            },
        });
        if selected {
            handles(&mut scene, rect.x + INSET, rect.y + INSET, rect.w, rect.h);
        }
    }
    scene
}

/// A selection handle's side, in canvas units.
///
/// Small enough to sit on the ring rather than swallow it, big enough to be a
/// pointer target. Figma's is 7 at 100%; this matches it.
const HANDLE: f32 = 7.0;

/// The eight handles around a selection.
///
/// **Centred on the corners, not inside them.** A handle drawn inside its
/// corner reads as a decoration sitting near the selection; one centred on the
/// corner reads as something you can take hold of, which is the whole point of
/// drawing it. They are scene nodes rather than chrome because they have to
/// move with the artwork at the artwork's zoom.
fn handles(scene: &mut Scene, x: f32, y: f32, w: f32, h: f32) {
    let half = HANDLE / 2.0;
    let (midx, midy) = (x + w / 2.0, y + h / 2.0);
    for (cx, cy) in [
        (x, y),
        (midx, y),
        (x + w, y),
        (x + w, midy),
        (x + w, y + h),
        (midx, y + h),
        (x, y + h),
        (x, midy),
    ] {
        scene.push(Node {
            rect: [cx - half, cy - half, HANDLE, HANDLE],
            // Barely rounded: a square handle on a rounded ring looks like a
            // mistake, and a round one reads as a rotation grip.
            radius: 1.5,
            fill: HANDLE_FILL,
            border_width: 1.0,
            border: SELECTION_RING,
        });
    }
}

/// A handle's body. White in both modes, like the ring's companion in every
/// editor: it has to read against the artwork, which does not follow the app
/// theme (`0013-design-conventions.md`).
const HANDLE_FILL: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The accent ring drawn around the selected node.
///
/// A literal because artwork does not follow the app theme, and this is drawn
/// into the artwork's own space. It is the editor's accent at both themes.
const SELECTION_RING: [f32; 4] = [0.145, 0.388, 0.922, 1.0];

/// The components the seeded document defines.
///
/// Real JSX, parsed by `crates/doc` like any other component — not a fixture
/// shaped to be convenient. If one of these stops parsing, the instance draws
/// as an error, which is the behaviour a user gets and so is the behaviour the
/// seed should get.
pub(crate) const COMPONENTS: &[(&str, &str)] = &[
    (
        "Button",
        r#"export const props = {
  variant: { type: "variant", values: ["primary", "ghost"], default: "primary" },
  size: { type: "variant", values: ["sm", "md"], default: "md" },
};

const button = cva("flex flex-row items-center justify-center w-full", {
  variants: {
    variant: {
      primary: "bg-brand dark:bg-brand-dark",
      ghost: "bg-panel dark:bg-panel-dark",
    },
    size: { sm: "h-8", md: "h-10" },
  },
  defaultVariants: { variant: "primary", size: "md" },
});

export default function Button({ variant = "primary", size = "md" }) {
  return <div className={button({ variant, size })} />;
}
"#,
    ),
    (
        "LineItem",
        r#"export const props = {
  tone: { type: "variant", values: ["plain", "strong"], default: "plain" },
};

const item = cva("flex flex-row items-center justify-between w-full h-8", {
  variants: {
    tone: {
      plain: "bg-line dark:bg-line-dark",
      strong: "bg-muted dark:bg-muted-dark",
    },
  },
  defaultVariants: { tone: "plain" },
});

export default function LineItem({ tone = "plain" }) {
  return <div className={item({ tone })} />;
}
"#,
    ),
];

/// The page — the document's first **layer**.
///
/// Not `children(ROOT)[0]`: the theme node is inserted first and is a child of
/// the root too, so that index is the theme. `tree::rows` already filters it
/// out, which makes this the one place the question is answered and the reason
/// it is a function rather than an index anyone can retype.
#[must_use]
pub(crate) fn page(editor: &Editor) -> Option<NodeId> {
    client::tree::rows(editor).first().map(|row| row.node)
}

/// The colour variables the token panel lists, in the mode in force.
///
/// In dark mode the `-dark` twins are shown and the light ones hidden, so the
/// panel lists *the variables this mode uses* rather than every variable in the
/// file. A list that showed both would be twice as long and half as useful, and
/// the designer is looking at one mode at a time.
#[must_use]
pub(crate) fn colour_tokens(theme: &Theme, active: Active) -> Vec<(String, String)> {
    theme
        .tokens()
        .into_iter()
        .filter(|(ns, token, _)| *ns == Namespace::Color && token.ends_with("-dark") == active.dark)
        .map(|(ns, token, value)| (Theme::property(ns, token), value.to_string()))
        .collect()
}

/// The brand colour variable for the mode in force.
///
/// One token rather than a focus ring over all of them: the keyboard loop
/// exists to prove a *variable edit* reaches the canvas, and a second focus
/// model beside the inspector's would be two things to keep in step for no
/// extra evidence. Picking a variable is a mouse affordance (D-27).
#[must_use]
pub(crate) fn brand_token(theme: &Theme, active: Active) -> Option<(Namespace, String, String)> {
    let token = if active.dark { "brand-dark" } else { "brand" };
    theme
        .get(Namespace::Color, token)
        .map(|value| (Namespace::Color, token.to_string(), value.to_string()))
}

/// The next value `V` cycles the brand colour to.
///
/// A short ring of real brand colours rather than a random walk, so the key is
/// repeatable and a capture of it is reproducible.
#[must_use]
pub(crate) fn next_brand(theme: &Theme, active: Active) -> String {
    const RING: &[&str] = &["#2563EB", "#DC2626", "#16A34A", "#9333EA"];
    const RING_DARK: &[&str] = &["#3B82F6", "#EF4444", "#22C55E", "#A855F7"];
    let ring = if active.dark { RING_DARK } else { RING };
    let current = brand_token(theme, active).map(|(_, _, value)| value);
    let at = current
        .and_then(|value| ring.iter().position(|v| *v == value))
        .unwrap_or(0);
    ring[(at + 1) % ring.len()].to_string()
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
            assert_eq!(
                row.kind,
                client::tree::Kind::from_tag(seed.tag),
                "{}",
                seed.name
            );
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
            fields.iter().all(|(_, _, value)| value != EMPTY),
            "every field the artboard shows must have a value: {fields:?}"
        );
    }

    #[test]
    fn a_node_without_properties_shows_a_placeholder_rather_than_blank() {
        let editor = seeded();
        let rows = tree::rows(&editor);
        let plain = rows.iter().find(|r| r.label == "Nav").expect("Nav");
        let fields = inspector_fields(&editor, plain.node);
        assert!(fields.iter().all(|(_, _, value)| value == EMPTY));
    }
    #[test]
    fn the_seed_carries_its_own_theme_and_the_tree_does_not_show_it() {
        // The theme is a node so that editing a variable is a command. It is
        // not a layer, and the artboard draws ten.
        let editor = seeded();
        assert!(client::theme::node(&editor).is_some(), "a theme node");
        assert_eq!(tree::rows(&editor).len(), LAYERS.len());
    }

    #[test]
    fn the_page_is_the_first_layer_and_not_the_first_child() {
        // `children(ROOT)[0]` is the theme now. Anything reading the page by
        // index silently got the theme instead, which is why `page` exists.
        let editor = seeded();
        let page = page(&editor).expect("a page");
        assert_eq!(
            editor.document().get(page, tree::NAME),
            Some(LAYERS[0].name)
        );
        assert_ne!(Some(page), client::theme::node(&editor));
    }

    #[test]
    fn every_token_the_seed_uses_resolves_in_both_modes() {
        // A `bg-*` naming a token the theme does not carry paints transparent,
        // which on a white page is invisible rather than obviously broken.
        let editor = seeded();
        let theme = theme(&editor);
        let library = client::component::library(&editor);
        for active in [Active::light(), Active::dark()] {
            for row in tree::rows(&editor) {
                let fill = client::paint::fill_with(&editor, row.node, active, &library, &theme);
                let has_bg =
                    client::component::classes(&editor, row.node, &library, &theme).contains("bg-");
                if has_bg {
                    assert_ne!(
                        fill,
                        client::paint::NONE,
                        "{} resolves to nothing (dark: {})",
                        row.label,
                        active.dark
                    );
                }
            }
        }
    }

    #[test]
    fn the_mode_changes_what_the_page_paints() {
        let editor = seeded();
        let theme = theme(&editor);
        let page = page(&editor).expect("a page");
        let library = client::component::library(&editor);
        assert_ne!(
            client::paint::fill_with(&editor, page, Active::light(), &library, &theme),
            client::paint::fill_with(&editor, page, Active::dark(), &library, &theme),
        );
    }

    #[test]
    fn the_token_panel_lists_the_modes_own_variables() {
        let editor = seeded();
        let theme = theme(&editor);
        let light = colour_tokens(&theme, Active::light());
        let dark = colour_tokens(&theme, Active::dark());
        assert!(!light.is_empty() && !dark.is_empty());
        assert_eq!(light.len(), dark.len(), "every colour is paired");
        assert!(light.iter().all(|(name, _)| !name.ends_with("-dark")));
        assert!(dark.iter().all(|(name, _)| name.ends_with("-dark")));
    }
}
