//! The layout pass: a document in, absolute rectangles out.
//!
//! `0034-auto-layout.md` is normative. Two decisions it records shape this file.
//!
//! **We drive a layout engine; we never write one.** `rune-layout` is a
//! zero-dependency, `forbid(unsafe_code)` flexbox/grid/block solver. The exact
//! render path is pixel-diffed against real Chrome (`0005-canvas-renderer.md`),
//! so an approximation of flexbox fails that diff in ways that look like
//! renderer bugs — and the roadmap's claim that *the design is not a picture of
//! the layout, it is the layout* is only true if one engine produces both.
//!
//! **Layout is a view over the document**, exactly like [`crate::tree::rows`].
//! It lives here rather than in `crates/canvas` because both shells need it
//! identically and a copy in each would drift, and because it keeps the renderer
//! free of any document type — the GPU path stays testable without a document at
//! all.
//!
//! The constraint that follows from the first decision is worth stating: our
//! model may only express what the engine can solve. A control we cannot lower
//! to a `LayoutStyle` does not ship.

use alloc::string::String;
use alloc::vec::Vec;

use crdt::NodeId;
use doc::class::parse;
use doc::layout::{Align, Axis, Justify, Layout, Sizing, Wrap};
use doc::resolve::{Active, resolved_list};
use doc::theme::Theme;
use rune_layout::prelude::*;

use crate::editor::Editor;

/// The property carrying a node's `className`.
///
/// Spelled the same as `doc::jsx::node::key::CLASS`, because it is the same key:
/// the CRDT node and the document node are one bag of string properties, and a
/// second spelling would be a second format.
pub const CLASS: &str = "class";

/// A laid-out node, in canvas space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub node: NodeId,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The variants in force where this node sits (D-35): a frame is its own
    /// viewport, so a node inside a 768-wide frame resolves `md:` and a node
    /// inside a 390-wide one does not. Carried on the rect because paint runs
    /// long after the solve, and recomputing it there would be a second
    /// opinion about the same fact.
    pub active: Active,
}

/// What space a frame is being laid out into.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Space {
    /// A known box — an artboard, or a viewport.
    Fixed(f32, f32),
    /// Unbounded, so every frame hugs. What an inspector means by "Hug".
    Content,
}

impl Space {
    fn available(self) -> Size<AvailableSpace> {
        match self {
            Self::Fixed(w, h) => Size {
                width: AvailableSpace::Definite(w),
                height: AvailableSpace::Definite(h),
            },
            Self::Content => Size::MAX_CONTENT,
        }
    }
}

/// Lay out `root` and its descendants, returning absolute rectangles.
///
/// Rectangles come back in document order — the same order [`crate::tree::rows`]
/// produces — so a caller holding both can zip them without a lookup.
///
/// **The engine reports a box relative to its parent**, which is what CSS means
/// by a layout box. Canvas space is absolute, so offsets are accumulated on the
/// way out. Forgetting that is the classic way to get a tree that looks right
/// one level deep and collapses on the second.
#[must_use]
pub fn solve(
    editor: &Editor,
    root: NodeId,
    space: Space,
    active: Active,
    theme: &Theme,
) -> Vec<Rect> {
    solve_with(
        editor,
        root,
        space,
        active,
        &doc::jsx::Library::new(),
        theme,
    )
}

/// [`solve`], resolving instances against a library.
#[must_use]
pub fn solve_with(
    editor: &Editor,
    root: NodeId,
    space: Space,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Vec<Rect> {
    // A root that is not in the document lays out to nothing. It is reachable:
    // a collaborator can remove the frame the viewport was showing between one
    // frame and the next, and inventing a zero-sized box for it would draw a
    // node that no longer exists.
    if !editor.is_live(root) {
        return Vec::new();
    }

    let mut nodes = Vec::new();
    flatten(
        editor,
        root,
        usize::MAX,
        Axis::Row,
        active,
        library,
        theme,
        &mut nodes,
    );
    if nodes.is_empty() {
        return Vec::new();
    }

    // The text each node is, resolved once, parallel to `nodes`. Built before
    // the store because `sync_node` needs to know which nodes are measured
    // leaves, and the measure callback cannot reach the document.
    let runs: Vec<Option<TextRun>> = nodes
        .iter()
        .map(|flat| {
            let classes = classes_with(editor, flat.node, flat.active, library, theme);
            text_run(editor, flat.node, &classes, theme)
        })
        .collect();

    let mut store = LayoutStore::new();
    store.begin_commit();

    // Post-order: a parent's `sync_node` needs its children's slots, so the
    // children have to exist first. `flatten` emits pre-order, so this walks it
    // backwards and the parent of every node is already behind us.
    let mut slots: Vec<Option<SlotId>> = alloc::vec![None; nodes.len()];
    let mut dirty: Vec<bool> = alloc::vec![false; nodes.len()];
    for index in (0..nodes.len()).rev() {
        let mark = store.begin_children();
        let mut children_dirty = false;
        for (child, slot) in nodes.iter().zip(&slots) {
            if child.parent == index
                && let Some(slot) = *slot
            {
                store.push_child(slot);
            }
        }
        for (child, child_dirty) in nodes.iter().zip(&dirty) {
            if child.parent == index {
                children_dirty |= *child_dirty;
            }
        }
        let mut node_style = style(&nodes[index].layout, nodes[index].parent_axis);
        if index == 0 {
            anchor_root(&mut node_style, &nodes[0].layout, space);
        }
        // **A measure key marks this node as a measured leaf.** Without it the
        // store never calls the measure callback and a text node lays out at
        // zero whatever the callback would have said.
        let measure = runs[index]
            .is_some()
            .then(|| u64::try_from(index).unwrap_or(u64::MAX));
        let (slot, was_dirty) = store.sync_node(
            nodes[index].node,
            u32::try_from(index).unwrap_or(u32::MAX),
            node_style,
            measure,
            false,
            mark,
            children_dirty,
        );
        slots[index] = Some(slot);
        dirty[index] = was_dirty;
    }
    store.finish_flatten();

    let Some(root_slot) = slots[0] else {
        return Vec::new();
    };
    store.compute_layout(root_slot, space.available(), |input, context, st| {
        let run = context.and_then(|at| runs.get(at)).and_then(Option::as_ref);
        rune_layout::compute_leaf_layout(input, st, |_, _| {
            run.and_then(|run| typeset::measure(&run.text, run.face, run.size))
                .map_or(Size::ZERO, |e| Size {
                    width: e.width,
                    height: e.height,
                })
        })
    });

    let mut out: Vec<Rect> = Vec::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let Some(slot) = slots[index] else { continue };
        let box_layout = store.layout(slot);
        // The parent is always earlier in pre-order, so its absolute origin is
        // already in `out` by the time we need it.
        // The root's parent is `usize::MAX`, which no index reaches, so the
        // same lookup handles it without a branch.
        let (ox, oy) = out
            .get(node.parent)
            .map_or((0.0, 0.0), |parent: &Rect| (parent.x, parent.y));
        out.push(Rect {
            node: node.node,
            x: ox + box_layout.x,
            y: oy + box_layout.y,
            w: box_layout.w,
            h: box_layout.h,
            active: node.active,
        });
    }
    out
}

/// Give the root a definite size, so percentages below it have something to
/// resolve against.
///
/// **A percentage needs a definite containing block.** The root has no parent,
/// so `Fill` lowered to `percent(1.0)` resolves to `auto` — and then every
/// `w-full` beneath it inherits an indefinite width and collapses to its own
/// content, which for a frame with no children is **zero**. That is what put
/// `Button · Primary` on the canvas as a 0×40 rectangle: present, laid out, and
/// invisible.
///
/// [`Space::Fixed`] is an artboard, and an artboard *is* the containing block.
/// So a root that fills takes the artboard's size. A root that hugs still hugs,
/// and a root with a length keeps it — neither needs a containing block.
fn anchor_root(style: &mut LayoutStyle, layout: &Layout, space: Space) {
    let Space::Fixed(width, height) = space else {
        return;
    };
    if matches!(layout.width, Sizing::Fill) {
        style.set_width(length(width));
    }
    if matches!(layout.height, Sizing::Fill) {
        style.set_height(length(height));
    }
}

/// What a `#text` node needs measuring with.
///
/// Carried beside the flattened nodes rather than looked up inside the measure
/// callback, because the callback runs under the layout store and cannot reach
/// the document.
#[derive(Debug, Clone)]
pub struct TextRun {
    pub text: String,
    pub face: typeset::Face,
    pub size: f32,
    pub align: TextAlign,
}

/// Where a run sits in its box. `text-left` is the default and the absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// The text a node is, if it is a text node at all.
///
/// **The size and face come from the class string**, like everything else
/// about a node's layout: `text-sm` and `font-medium` are what the document
/// says, so measuring with anything else would lay out one way here and
/// another way in a browser, which is the gap this product exists to close.
pub(crate) fn text_run(
    editor: &Editor,
    node: NodeId,
    classes: &doc::class::ClassList,
    theme: &Theme,
) -> Option<TextRun> {
    if editor.document().get(node, crate::tree::TAG)? != doc::jsx::node::TEXT_TAG {
        return None;
    }
    let text = editor
        .document()
        .get(node, doc::jsx::node::key::TEXT)
        .unwrap_or_default()
        .to_owned();
    let mut size = DEFAULT_TEXT_SIZE;
    let mut weight = 400u16;
    let mut mono = false;
    let mut align = TextAlign::default();
    for class in classes.accepted() {
        if let Some(step) = class.utility.strip_prefix("text-") {
            // **The theme is the scale**, not a table here: `--text-xl: 20px`
            // is what `text-xl` means in this document, and a hardcoded copy
            // of Tailwind's numbers would be wrong the moment a designer
            // retyped one in the Theme panel.
            if let Some(found) = theme.get(doc::Namespace::Text, step).and_then(px) {
                size = found;
            }
            match step {
                "center" => align = TextAlign::Center,
                "right" => align = TextAlign::Right,
                "left" => align = TextAlign::Left,
                _ => {}
            }
        } else if let Some(step) = class.utility.strip_prefix("font-") {
            // A family first: `--font-mono` names a monospace face. Then a
            // weight, from the theme or a bare hundred.
            if let Some(family) = theme.get(doc::Namespace::Font, step) {
                mono = family.to_lowercase().contains("mono");
            } else if let Some(found) = theme
                .get(doc::Namespace::FontWeight, step)
                .and_then(|v| v.trim().parse::<u16>().ok())
                .or_else(|| step.parse::<u16>().ok())
            {
                weight = found;
            }
        }
    }
    Some(TextRun {
        text,
        face: if mono {
            typeset::Face::Mono
        } else {
            typeset::Face::from_weight(weight)
        },
        size,
        align,
    })
}

/// `20px` to `20.0`, or nothing for a value this renderer cannot read.
fn px(value: &str) -> Option<f32> {
    value.trim().strip_suffix("px")?.trim().parse().ok()
}

/// Tailwind's type scale, as the subset fixes it.
/// What a text node is set at when its class string says nothing.
const DEFAULT_TEXT_SIZE: f32 = 16.0;

/// One node, flattened with its parent's index and its resolved layout.
struct Flat {
    node: NodeId,
    /// Index into the same vector. `usize::MAX` for the root.
    parent: usize,
    layout: Layout,
    /// The containing frame's axis. Carried rather than looked up because
    /// `Fill` lowers differently along it and across it, and a `style()` that
    /// could not see it got that wrong in a way only the render showed.
    parent_axis: Axis,
    /// The variants in force here: the enclosing frame's breakpoint rides
    /// down the subtree (D-35).
    active: Active,
}

fn flatten(
    editor: &Editor,
    node: NodeId,
    parent: usize,
    parent_axis: Axis,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
    out: &mut Vec<Flat>,
) {
    // **A top-level frame is its own viewport (D-35).** Its width decides
    // which breakpoint variants are in force for it and everything inside it,
    // exactly as a browser window's width does. The width is read at the
    // incoming breakpoint, because a frame's own size cannot depend on the
    // breakpoint that size produces.
    let active = if parent == 0 {
        let base = classes_with(editor, node, active, library, theme);
        match Layout::read(&base, parent_axis, theme).width {
            doc::layout::Sizing::Fixed(width) => Active {
                breakpoint: doc::resolve::Breakpoint::at_width(width),
                ..active
            },
            _ => active,
        }
    } else {
        active
    };
    let classes = classes_with(editor, node, active, library, theme);
    // **`hidden` is `display: none`**: the node and its whole subtree leave
    // the flow, siblings close over the gap, and — because the hit test runs
    // this same solve — it stops being clickable too. The root is exempt: a
    // hidden page would be a document that renders as nothing with no way to
    // click it back.
    if parent != usize::MAX
        && classes
            .accepted()
            .iter()
            .any(|class| class.utility == "hidden" && class.variants.is_empty())
    {
        return;
    }
    let layout = Layout::read(&classes, parent_axis, theme);
    let axis = layout.axis;
    let index = out.len();
    out.push(Flat {
        node,
        parent,
        layout,
        parent_axis,
        active,
    });
    for child in editor.children(node) {
        flatten(editor, child, index, axis, active, library, theme, out);
    }
}

/// A node's layout, read from its class string.
///
/// Parsed on every pass. `0034` names the cost and accepts it: a parse is a few
/// hundred nanoseconds against a budget measured in milliseconds, and the
/// alternative — caching layout beside the class — is the second writable source
/// of truth the whole design exists to avoid.
#[must_use]
pub fn layout_of(
    editor: &Editor,
    node: NodeId,
    parent_axis: Axis,
    active: Active,
    theme: &Theme,
) -> Layout {
    Layout::read(&classes_of(editor, node, active, theme), parent_axis, theme)
}

/// [`layout_of`], resolving an instance against a library.
///
/// An instance's layout is mostly its *component's* — an instance whose class
/// is empty still has a direction and a height. Reading it without the library
/// reports a frame that is not auto layout at all, which is both wrong and the
/// kind of wrong that shows up as an inspector full of zeroes.
#[must_use]
pub fn layout_of_with(
    editor: &Editor,
    node: NodeId,
    parent_axis: Axis,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Layout {
    Layout::read(
        &classes_with(editor, node, active, library, theme),
        parent_axis,
        theme,
    )
}

/// A node's classes, with the variants in force already applied.
///
/// Everything that reads a node's appearance goes through here, so a mode can
/// change *any* utility rather than only a colour — `dark:flex-col` is as valid
/// as `dark:bg-ink`, and a resolver wired in only at the paint step would
/// silently make modes a colour feature.
#[must_use]
pub fn classes_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    theme: &Theme,
) -> doc::class::ClassList {
    classes_with(editor, node, active, &doc::jsx::Library::new(), theme)
}

/// The same, resolving instances against a library.
///
/// Two entry points rather than one with an `Option`, because the common
/// caller has no library and the one that does always has it. An instance is
/// the only node whose classes are not simply its own, and composing them is
/// `component::classes` — read-time, so an instance's own `class` stays
/// overrides and nothing else (`0038-variants-and-components.md`).
#[must_use]
pub fn classes_with(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> doc::class::ClassList {
    let class = crate::component::classes(editor, node, library, theme);
    let (classes, _) = parse(&class, theme);
    resolved_list(&classes, &active)
}

/// Lower a [`Layout`] to the engine's style.
///
/// Every arm here is a claim that our model and CSS agree. Where they cannot,
/// the model is what gives way — see the module docs.
fn style(layout: &Layout, parent: Axis) -> LayoutStyle {
    let direction = match layout.axis {
        Axis::Row => FlexDirection::Row,
        Axis::RowReverse => FlexDirection::RowReverse,
        Axis::Column => FlexDirection::Column,
        Axis::ColumnReverse => FlexDirection::ColumnReverse,
    };
    let mut style = LayoutStyle::rune_base(direction);

    if !layout.flex {
        // Not a flex container. The engine's block solver is the honest
        // fallback; a frame that is not auto layout still stacks its children.
        style.set_display(Display::Block);
    }

    style.set_flex_wrap(match layout.wrap {
        Wrap::None => FlexWrap::NoWrap,
        Wrap::Wrap => FlexWrap::Wrap,
        Wrap::Reverse => FlexWrap::WrapReverse,
    });
    style.set_gap(layout.gap.0, layout.gap.1);

    let [top, right, bottom, left] = layout.padding;
    style.set_pad_top(top);
    style.set_pad_right(right);
    style.set_pad_bottom(bottom);
    style.set_pad_left(left);

    style.set_align_items(match layout.align {
        Align::Start => AlignItems::START,
        Align::Center => AlignItems::CENTER,
        Align::End => AlignItems::END,
        Align::Stretch => AlignItems::STRETCH,
        Align::Baseline => AlignItems::BASELINE,
    });
    style.set_justify_content(match layout.justify {
        Justify::Start => JustifyContent::START,
        Justify::Center => JustifyContent::CENTER,
        Justify::End => JustifyContent::END,
        Justify::Between => JustifyContent::SPACE_BETWEEN,
    });

    // **`Fill` is not one thing.** Along the parent's main axis it is
    // `flex-grow`, because the engine resolves growth against free space it has
    // already computed and a percentage of a hugging parent would be circular.
    // *Across* that axis it is `100%`, which is what `w-full` means.
    //
    // Lowering both to `grow` compiles, passes every unit test that does not
    // look at a second axis, and puts a `w-full` child of a column in charge of
    // the whole column's height — which is how it was found: by looking at the
    // render, where the page stopped after its first two children.
    let mut grows = false;
    let horizontal = parent.is_horizontal();
    match layout.width {
        Sizing::Fixed(px) => style.set_width(length(px)),
        Sizing::Fill if horizontal => grows = true,
        Sizing::Fill => style.set_width(percent(1.0)),
        Sizing::Hug => {}
    }
    match layout.height {
        Sizing::Fixed(px) => style.set_height(length(px)),
        Sizing::Fill if horizontal => style.set_height(percent(1.0)),
        Sizing::Fill => grows = true,
        Sizing::Hug => {}
    }
    // An explicit `grow` / `grow-0` wins over what sizing implied: the person
    // (or the import) stated it. Folded into the flag rather than a second
    // `set_grow` call, because `set_grow` also zeroes the flex basis; calling
    // it with 0.0 would shrink a fixed-width child to nothing.
    match layout.grow {
        Some(true) => grows = true,
        Some(false) => grows = false,
        None => {}
    }
    if grows {
        style.set_grow(1.0);
    }

    if let Some(align) = layout.align_self {
        style.set_align_self(Some(match align {
            Align::Start => AlignItems::START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::END,
            Align::Stretch => AlignItems::STRETCH,
            Align::Baseline => AlignItems::BASELINE,
        }));
    }
    if let Some(order) = layout.order {
        style.set_order(order);
    }

    if let Some(px) = layout.min_width {
        style.set_min_width(length(px));
    }
    if let Some(px) = layout.min_height {
        style.set_min_height(length(px));
    }
    if let Some(px) = layout.max_width {
        style.set_max_width(length(px));
    }
    if let Some(px) = layout.max_height {
        style.set_max_height(length(px));
    }

    // `absolute` takes the node out of flow; its insets place it against the
    // parent's padding box, which is the CSS the class compiles to.
    if layout.absolute {
        style.set_position_absolute();
        let [top, right, bottom, left] = layout.inset;
        let auto = rune_layout::LengthPercentageAuto::AUTO;
        let side = |v: Option<f32>| v.map_or(auto, length);
        style.set_inset(rune_layout::Rect {
            top: side(top),
            right: side(right),
            bottom: side(bottom),
            left: side(left),
        });
    }
    style
}

/// The class string a layout change produces for a node.
///
/// Returns the whole `className`, because that is what a [`crate::Command::Set`]
/// carries. The merge is `doc`'s — `gap-4` → `gap-6` replaces, `p-6` survives —
/// and nothing here does string surgery on a class list.
#[must_use]
pub fn rewrite(editor: &Editor, node: NodeId, utilities: &[&str], theme: &Theme) -> String {
    let class = editor.document().get(node, CLASS).unwrap_or_default();
    let (classes, _) = parse(class, theme);
    doc::layout::apply(&classes, utilities, theme).text()
}

/// One edit the inspector can make.
///
/// Enumerable on purpose: every variant lowers to utilities that
/// `0004-tailwind-subset.md` §3 already accepts, so a control that cannot be
/// written here is a control that cannot be serialised, and that is a design
/// problem to settle rather than a case to special-case later.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    Direction(Axis),
    Wrap(Wrap),
    /// Both axes. A per-axis gap is `gap-x`/`gap-y` and is the same shape.
    Gap(f32),
    /// All four sides.
    Padding(f32),
    Align(Align),
    Justify(Justify),
    Size(doc::layout::Dim, Sizing),
    /// Appearance, through the same pipe: a field edit is a class write
    /// whatever section it lives in.
    Opacity(f32),
    Radius(f32),
}

/// The command that applies `change` to `node`.
///
/// A layout edit is a [`crate::Command::Set`] on `class` and nothing more. There
/// is no layout-mutation path beside the command set, so undo, sync and MCP all
/// see the same edit — which is the property that makes "all edits go through
/// commands" worth having.
#[must_use]
pub fn change(editor: &Editor, node: NodeId, change: Change, theme: &Theme) -> crate::Command {
    // Edits are authored against the **base** layout, not the resolved one: a
    // designer changing the gap while previewing dark mode is editing the gap,
    // not creating a `dark:` override. Authoring a variant is the variant
    // matrix's job (D-33), and doing it implicitly here would write overrides
    // nobody asked for.
    let parent = parent_axis(editor, node, theme);
    let utility = match change {
        Change::Direction(axis) => axis.utility().into(),
        Change::Wrap(wrap) => wrap.utility().into(),
        Change::Gap(px) => doc::layout::spacing_utility("gap", px, theme),
        Change::Padding(px) => doc::layout::spacing_utility("p", px, theme),
        Change::Align(align) => align.utility().into(),
        Change::Justify(justify) => justify.utility().into(),
        Change::Size(dim, sizing) => doc::layout::sizing_utility(dim, sizing, parent, theme),
        // Absence is the reset: full opacity and a square corner are the
        // class not being there, and `rewrite` removes the family when the
        // utility names its default.
        Change::Opacity(percent) => {
            doc::layout::opacity_utility(percent).unwrap_or_else(|| "opacity-100".to_string())
        }
        Change::Radius(px) => {
            doc::layout::radius_utility(px, theme).unwrap_or_else(|| "rounded-none".to_string())
        }
    };
    crate::Command::Set {
        node,
        key: CLASS.into(),
        value: rewrite(editor, node, &[utility.as_str()], theme),
    }
}

/// The axis of `node`'s parent — what `Fill` and `flex-1` are measured against.
#[must_use]
pub fn parent_axis(editor: &Editor, node: NodeId, theme: &Theme) -> Axis {
    editor
        .document()
        .placement(node)
        .map_or(Axis::Row, |(parent, _)| {
            layout_of_with(
                editor,
                parent,
                Axis::Row,
                Active::light(),
                &crate::component::library(editor),
                theme,
            )
            .axis
        })
}

/// Convert a frame to auto layout.
///
/// `0010-roadmap.md` calls this the most-used command in Figma's equivalent, and
/// it is what imported and pasted content needs.
///
/// It adds `flex` and a direction **and nothing else**. Gap and padding are not
/// guessed: that is the layout inference D-033 and D-037 both declined, and a
/// conversion that invented a 12px gap because the children happened to sit 12px
/// apart would be a tool making up design decisions.
///
/// Returns `None` when the frame already is auto layout, so a caller can leave
/// the control disabled rather than pushing a no-op onto the undo stack.
#[must_use]
pub fn to_auto_layout(editor: &Editor, node: NodeId, theme: &Theme) -> Option<crate::Command> {
    // Through the library: an instance inherits its component's layout, and
    // offering to "convert" a button that is already a flex row would push a
    // no-op onto the undo stack and overwrite nothing visible.
    if layout_of_with(
        editor,
        node,
        parent_axis(editor, node, theme),
        Active::light(),
        &crate::component::library(editor),
        theme,
    )
    .flex
    {
        return None;
    }
    let axis = infer_axis(editor, node, theme);
    Some(crate::Command::Set {
        node,
        key: CLASS.into(),
        value: rewrite(editor, node, &["flex", axis.utility()], theme),
    })
}

/// Which way the children already run.
///
/// Measured from the layout they have *now*, not from a stored position: a
/// block frame stacks its children down the page, so the honest reading of
/// "convert this" is usually a column. Fewer than two children has no
/// arrangement to read, so it takes CSS's default rather than inventing one.
fn infer_axis(editor: &Editor, node: NodeId, theme: &Theme) -> Axis {
    let rects = solve(editor, node, Space::Content, Active::light(), theme);
    let children: Vec<&Rect> = editor
        .children(node)
        .iter()
        .filter_map(|child| rects.iter().find(|r| r.node == *child))
        .collect();
    let (Some(first), Some(last)) = (children.first(), children.last()) else {
        return Axis::Row;
    };
    if children.len() < 2 {
        return Axis::Row;
    }
    let spread_x = (last.x - first.x).abs();
    let spread_y = (last.y - first.y).abs();
    if spread_x > spread_y {
        Axis::Row
    } else {
        Axis::Column
    }
}

/// The text one node is, resolved through its component and theme.
///
/// The renderer's entry point: the solve builds these for every node, and this
/// answers for one without re-running it.
#[must_use]
pub fn text_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &Theme,
) -> Option<TextRun> {
    let classes = classes_with(editor, node, active, library, theme);
    text_run(editor, node, &classes, theme)
}
