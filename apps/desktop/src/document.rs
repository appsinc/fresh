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

use client::layout::CLASS;
use client::tree::{NAME, TAG};
use client::{Command, Editor, Place};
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
/// What a brand-new file's `@theme` holds.
///
/// **Deliberately four tokens, not forty.** A new document should be able to
/// draw something the moment it exists, and nothing more: a page to put frames
/// on, ink to write with, a line to separate things, and a muted grey. The
/// rest is the designer's to add, and a file pre-filled with a palette nobody
/// chose is a file that starts by arguing with them.
pub(crate) const NEW_FILE_TOKENS: &[(Namespace, &str, &str)] = &[
    (Namespace::Color, "page", "#FFFFFF"),
    (Namespace::Color, "ink", "#18181B"),
    (Namespace::Color, "line", "#E4E4E7"),
    (Namespace::Color, "muted", "#A1A1AA"),
    // The type scale, Tailwind's own numbers. Without these every `text-*`
    // and `font-*` class is rejected by the subset — a theme resolves them or
    // nothing does — and the canvas drew all text at 16/regular.
    (Namespace::Text, "xs", "12px"),
    (Namespace::Text, "sm", "14px"),
    (Namespace::Text, "base", "16px"),
    (Namespace::Text, "lg", "18px"),
    (Namespace::Text, "xl", "20px"),
    (Namespace::Text, "2xl", "24px"),
    (Namespace::Text, "3xl", "30px"),
    (Namespace::Text, "4xl", "36px"),
    (Namespace::FontWeight, "normal", "400"),
    (Namespace::FontWeight, "medium", "500"),
    (Namespace::FontWeight, "semibold", "600"),
    (Namespace::FontWeight, "bold", "700"),
    (Namespace::Font, "sans", "\"Inter\""),
    (Namespace::Font, "mono", "\"JetBrains Mono\""),
    // The radius scale, for the same reason as the type scale: a `rounded-md`
    // in a fresh file resolves through the theme or not at all.
    (Namespace::Radius, "xs", "2px"),
    (Namespace::Radius, "sm", "4px"),
    (Namespace::Radius, "md", "6px"),
    (Namespace::Radius, "lg", "8px"),
    (Namespace::Radius, "xl", "12px"),
    (Namespace::Radius, "2xl", "16px"),
    (Namespace::Radius, "3xl", "24px"),
    // The shadow scale, Tailwind v4's own values. Without these every
    // `shadow-*` and `inset-shadow-*` token class is rejected by the subset,
    // exactly as `rounded-*` was before the radius scale above landed.
    (Namespace::Shadow, "2xs", "0 1px rgb(0 0 0 / 0.05)"),
    (Namespace::Shadow, "xs", "0 1px 2px 0 rgb(0 0 0 / 0.05)"),
    (
        Namespace::Shadow,
        "sm",
        "0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "md",
        "0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "lg",
        "0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "xl",
        "0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "2xl",
        "0 25px 50px -12px rgb(0 0 0 / 0.25)",
    ),
    (
        Namespace::InsetShadow,
        "2xs",
        "inset 0 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "xs",
        "inset 0 1px 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "sm",
        "inset 0 2px 4px rgb(0 0 0 / 0.05)",
    ),
];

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
    // The radius scale, Tailwind's own numbers. Without these every
    // `rounded-*` token class is rejected by the subset, exactly as `text-*`
    // was before the type scale above landed.
    (Namespace::Radius, "xs", "2px"),
    (Namespace::Radius, "sm", "4px"),
    (Namespace::Radius, "md", "6px"),
    (Namespace::Radius, "lg", "8px"),
    (Namespace::Radius, "xl", "12px"),
    (Namespace::Radius, "2xl", "16px"),
    (Namespace::Radius, "3xl", "24px"),
    // The type scale, Tailwind's own numbers. Without these every `text-*`
    // and `font-*` class is rejected by the subset — a theme resolves them or
    // nothing does — and the canvas drew all text at 16/regular.
    (Namespace::Text, "xs", "12px"),
    (Namespace::Text, "sm", "14px"),
    (Namespace::Text, "base", "16px"),
    (Namespace::Text, "lg", "18px"),
    (Namespace::Text, "xl", "20px"),
    (Namespace::Text, "2xl", "24px"),
    (Namespace::Text, "3xl", "30px"),
    (Namespace::Text, "4xl", "36px"),
    (Namespace::FontWeight, "normal", "400"),
    (Namespace::FontWeight, "medium", "500"),
    (Namespace::FontWeight, "semibold", "600"),
    (Namespace::FontWeight, "bold", "700"),
    (Namespace::Font, "sans", "\"Inter\""),
    (Namespace::Font, "mono", "\"JetBrains Mono\""),
    // The shadow scale, Tailwind v4's own values. Without these every
    // `shadow-*` and `inset-shadow-*` token class is rejected by the subset,
    // exactly as `rounded-*` was before the radius scale above landed.
    (Namespace::Shadow, "2xs", "0 1px rgb(0 0 0 / 0.05)"),
    (Namespace::Shadow, "xs", "0 1px 2px 0 rgb(0 0 0 / 0.05)"),
    (
        Namespace::Shadow,
        "sm",
        "0 1px 3px 0 rgb(0 0 0 / 0.1), 0 1px 2px -1px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "md",
        "0 4px 6px -1px rgb(0 0 0 / 0.1), 0 2px 4px -2px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "lg",
        "0 10px 15px -3px rgb(0 0 0 / 0.1), 0 4px 6px -4px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "xl",
        "0 20px 25px -5px rgb(0 0 0 / 0.1), 0 8px 10px -6px rgb(0 0 0 / 0.1)",
    ),
    (
        Namespace::Shadow,
        "2xl",
        "0 25px 50px -12px rgb(0 0 0 / 0.25)",
    ),
    (
        Namespace::InsetShadow,
        "2xs",
        "inset 0 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "xs",
        "inset 0 1px 1px rgb(0 0 0 / 0.05)",
    ),
    (
        Namespace::InsetShadow,
        "sm",
        "inset 0 2px 4px rgb(0 0 0 / 0.05)",
    ),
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

    // The page the layers go in (D-100). A fixture without one is a document
    // shaped unlike every real file, which is how six defects reached a
    // person's hands through a green suite.
    let page = editor
        .run(client::page::create(client::page::UNTITLED))
        .expect("a page must be expressible as a command")
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .expect("the insert makes a node");

    // `stack[d]` is the node currently open at depth `d`, so a seed row attaches
    // to whatever is above it. A flat list with depths is how the design file
    // reads, and turning it into a tree here keeps the table readable.
    let mut stack: Vec<NodeId> = Vec::new();
    let mut selected = None;

    for layer in LAYERS {
        let depth = usize::from(layer.depth);
        stack.truncate(depth);
        let parent = stack.last().copied().unwrap_or(page);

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

/// The word the blend dropdown shows, resolved the way the canvas draws.
pub(crate) fn blend_word(editor: &Editor, node: NodeId) -> &'static str {
    let theme = theme(editor);
    let library = client::component::library(editor);
    match client::paint::blend_with(editor, node, Active::light(), &library, &theme) {
        client::paint::Blend::Normal => "Normal",
        client::paint::Blend::Multiply => "Multiply",
        client::paint::Blend::Screen => "Screen",
        client::paint::Blend::Plus => "Plus lighter",
    }
}

/// A node's four corner radii, resolved the way the canvas paints them.
pub(crate) fn radii_of(editor: &Editor, node: NodeId) -> client::radius::Radii {
    let theme = theme(editor);
    let library = client::component::library(editor);
    client::radius::radii_with(editor, node, Active::light(), &library, &theme)
}

/// The Appearance pair, read out of the node's resolved classes.
///
/// Returns display strings: opacity as a bare percentage, radius in pixels,
/// with the defaults (100, 0) when the classes say nothing. Resolved through
/// the same class string the canvas paints from, so the field cannot
/// disagree with the pixels.
#[must_use]
pub(crate) fn appearance_of(editor: &Editor, node: NodeId) -> (f32, f32) {
    let theme = theme(editor);
    let library = client::component::library(editor);
    let classes = client::component::classes(editor, node, &library, &theme);
    let mut opacity = 100.0f32;
    let mut radius = 0.0f32;
    for token in classes.split_whitespace() {
        // Base classes only: a `dark:` or `md:` value is another state's
        // answer, and the field edits the base (D-33).
        if token.contains(':') {
            continue;
        }
        if let Some(value) = token.strip_prefix("opacity-") {
            if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix("%]")) {
                if let Ok(pct) = inner.parse::<f32>() {
                    opacity = pct;
                }
            } else if let Ok(pct) = value.parse::<f32>() {
                opacity = pct;
            }
        }
        if token == "rounded-none" {
            radius = 0.0;
        } else if let Some(value) = token.strip_prefix("rounded-") {
            if let Some(inner) = value.strip_prefix('[').and_then(|v| v.strip_suffix("px]")) {
                if let Ok(px) = inner.parse::<f32>() {
                    radius = px;
                }
            } else if value == "full" {
                radius = 9999.0;
            } else if let Some(px) = theme
                .get(doc::theme::Namespace::Radius, value)
                .and_then(doc::layout::px)
            {
                radius = px;
            }
        } else if token == "rounded" {
            radius = 4.0;
        }
    }
    (opacity, radius)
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

/// The page a new layer goes into, and the node the canvas lays out.
///
/// **The document's first `#page`** (D-100), falling back to its first layer
/// for a document that has not been through `client::page::ensure` yet. The
/// fallback is not decoration: a document arrives over the socket before
/// anything has had a chance to migrate it, and a canvas that drew nothing
/// until a command round-tripped would flash empty on every open.
#[must_use]
pub(crate) fn page(editor: &Editor) -> Option<NodeId> {
    client::page::all(editor)
        .first()
        .copied()
        .or_else(|| client::tree::rows(editor).first().map(|row| row.node))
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
/// The next value for any colour variable, for clicking its swatch.
///
/// **A ring rather than a picker.** A real colour picker is its own screen
/// (D-31) and a swatch that opened nothing was one of the controls that looked
/// live and was not. Cycling is a small, honest edit: it changes the document,
/// it undoes, and an agent sees the same op.
#[must_use]
pub(crate) fn next_value(theme: &Theme, token: &str, active: Active) -> String {
    const RING: &[&str] = &[
        "#2563EB", "#DC2626", "#16A34A", "#9333EA", "#18181B", "#FFFFFF", "#A1A1AA", "#E4E4E7",
    ];
    let current = theme.get(Namespace::Color, token).unwrap_or_default();
    let at = RING
        .iter()
        .position(|v| v.eq_ignore_ascii_case(current))
        .unwrap_or(0);
    let _ = active;
    RING[(at + 1) % RING.len()].to_string()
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
    fn the_appearance_reader_resolves_the_classes_the_canvas_paints() {
        // The panel reads resolved classes now, not node properties: the
        // seed's selection carries real values the moment it has classes.
        let editor = seeded();
        let node = editor.selection().key().expect("a selection");
        let (opacity, _radius) = appearance_of(&editor, node);
        assert_eq!(opacity, 100.0, "no opacity class means full");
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
    fn the_page_is_a_page_node_and_not_the_first_child() {
        // `children(ROOT)[0]` is the theme. Anything reading the page by index
        // silently got the theme instead, which is why `page` exists -- and
        // since D-100 the answer is a `#page` node rather than a layer.
        let editor = seeded();
        let page = page(&editor).expect("a page");
        assert_eq!(
            editor.document().get(page, tree::TAG),
            Some(client::page::TAG_VALUE),
        );
        assert_ne!(Some(page), client::theme::node(&editor));
        assert_eq!(
            editor.document().get(editor.children(page)[0], tree::NAME),
            Some(LAYERS[0].name),
            "and the first layer is inside it",
        );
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
        // The first *layer*, not the page: a `#page` carries no class of its
        // own (D-100), so it paints nothing in either mode.
        let page = editor.children(page(&editor).expect("a page"))[0];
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
