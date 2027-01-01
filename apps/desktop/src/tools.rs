//! The canvas tools: which one is in force, and what each one does.
//!
//! **Seven of the nine work, and the other two say so.** D-16 draws nine, and
//! the toolbar draws all nine, because leaving some out would make the product
//! disagree with its own design. What it does not do is let you press one that
//! does nothing: the two that have no behaviour yet are dimmed with
//! `--opacity-disabled` and refuse the press, which is the difference between
//! a control that is not ready and a control that is broken.
//!
//! Each becomes available when its own todo lands. The pen needs a path
//! primitive, and component needs the library picker (D-26).
//!
//! **Shape works now** (0045): rectangle, ellipse and line, picked from the
//! caret menu and inserted through the same `insert_here` as every tool.
//!
//! **Image works now** (0045): arming it and pressing the canvas opens the
//! native file dialog, and the chosen bytes go through [`crate::assets`] into
//! the same `bg-[url(assets/<name>)]` fill an agent's `place_image` writes.
//! The seed is dynamic (the class carries the asset's own name and size), so
//! it inserts through [`crate::State::insert_image_bytes`] rather than
//! through a `seed` literal.
//!
//! **Text works now.** It was held back while the canvas could not draw it:
//! there was no text measurement and `canvas::Node` carried rect, radius, fill
//! and border and nothing else, so a text layer laid out at zero height and
//! drew as nothing. `crates/typeset` measures and rasterizes, the atlas packs,
//! and the scene emits glyph quads through the same instance buffer as every
//! box, so the tool creates something you can see.
//!
//! **No keyboard shortcuts here yet, deliberately.** Figma's letters are `V`,
//! `H`, `F`, `T`, and every one of those is already bound in live mode to a
//! keyboard shim standing in for an inspector control: `v` cycles a colour
//! variable, `t` flips the chrome theme, `a` converts to auto layout. Wiring
//! two of the four would leave a map where `f` picks the frame tool and `v`
//! changes a colour, which is worse than a map with no tool keys at all.
//! Taking the letters back is D-60's job, with the cheat sheet that explains
//! them.

use ui::chrome::ToolCell;

/// Which primitive the Shape tool draws (0045).
///
/// Three, deliberately: polygon and star wait for the vector story (D-023
/// tier 3), and the menu does not promise them. Each seed is a `div` the
/// subset already carries, so a shape is an ordinary node from its first
/// moment: same inspector, same serialisation, nothing special-cased.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ShapeKind {
    #[default]
    Rectangle,
    Ellipse,
    Line,
}

impl ShapeKind {
    /// The caret menu's entries, `(id, label)`, in the order drawn.
    pub(crate) const MENU: [(&'static str, &'static str); 3] = [
        ("rectangle", "Rectangle"),
        ("ellipse", "Ellipse"),
        ("line", "Line"),
    ];

    /// The menu id this kind answers to.
    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
        }
    }

    pub(crate) fn from_id(id: &str) -> Option<Self> {
        match id {
            "rectangle" => Some(Self::Rectangle),
            "ellipse" => Some(Self::Ellipse),
            "line" => Some(Self::Line),
            _ => None,
        }
    }

    /// The toolbar glyph while this kind is armed, the way Figma's shape
    /// cell wears whichever shape was last picked.
    pub(crate) const fn icon(self) -> &'static rune::Icon {
        match self {
            Self::Rectangle => &ui::icon::SQUARE,
            Self::Ellipse => &ui::icon::CIRCLE,
            Self::Line => &ui::icon::LINE,
        }
    }

    /// What a node this kind inserts is called, tagged, and classed.
    ///
    /// `#D9D9D9` is a literal, not a token, because a shape is artwork and
    /// artwork does not follow the app theme (D-022); it is the grey every
    /// designer already knows as "a new shape". The line is a 1px-high div
    /// at the rectangle's width: with no drag gesture yet, the three seeds
    /// share one footprint so a click means the same size whichever shape
    /// is armed.
    pub(crate) const fn seed(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Rectangle => ("Rectangle", "div", "w-[100px] h-[100px] bg-[#D9D9D9]"),
            Self::Ellipse => (
                "Ellipse",
                "div",
                "w-[100px] h-[100px] rounded-full bg-[#D9D9D9]",
            ),
            Self::Line => ("Line", "div", "w-[100px] h-[1px] bg-[#D9D9D9]"),
        }
    }
}

/// What a click on the canvas does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    /// Pick what is under the pointer. The default, and what Escape returns to.
    #[default]
    Select,
    /// Drag to move the view rather than the artwork.
    Hand,
    /// Drag a selection corner to scale the selection proportionally,
    /// lengths written as classes (0046). Reached by its letter alone:
    /// Figma keeps scale off the toolbar too (it lives under the move
    /// tool's menu), and D-16's dock draws nine cells, not ten.
    Scale,
    /// Click to insert a frame into the selection.
    Frame,
    Shape,
    Pen,
    /// Click to insert a text layer.
    Text,
    Image,
    Component,
    Comment,
}

impl Tool {
    /// Every tool, in the order D-16's toolbar draws them. `None` is a divider.
    pub(crate) const BAR: &'static [Option<Self>] = &[
        Some(Self::Select),
        Some(Self::Hand),
        None,
        Some(Self::Frame),
        Some(Self::Shape),
        Some(Self::Pen),
        Some(Self::Text),
        Some(Self::Image),
        Some(Self::Component),
        None,
        Some(Self::Comment),
    ];

    /// Whether this tool does anything yet.
    pub(crate) const fn available(self) -> bool {
        matches!(
            self,
            Self::Select
                | Self::Hand
                | Self::Scale
                | Self::Frame
                | Self::Shape
                | Self::Text
                | Self::Image
                | Self::Comment
        )
    }

    /// Whether a click with this tool inserts a node.
    pub(crate) const fn inserts(self) -> bool {
        matches!(self, Self::Frame | Self::Shape | Self::Text)
    }

    /// Every tool a bare letter arms: the dock's, plus Scale, which has no
    /// dock cell. The cheat sheet and the key tests read this, so a letter
    /// cannot be advertised without a tool behind it or vice versa.
    pub(crate) const LETTERED: &'static [Self] = &[
        Self::Select,
        Self::Hand,
        Self::Scale,
        Self::Frame,
        Self::Shape,
        Self::Text,
        Self::Image,
        Self::Comment,
    ];

    /// The glyph, and whether the tool has more than one shape behind it.
    /// **One caret, on Shape, because its menu now exists** (0045). The
    /// artboard draws one on five of these, promising a menu of related
    /// shapes behind each; a caret that opens nothing is a control that lies
    /// about what it is, so the other four stay caret-less until their menus
    /// are real.
    const fn glyph(self) -> (&'static rune::Icon, bool) {
        match self {
            Self::Select => (&ui::icon::SELECT, false),
            // Scale has no dock cell (it is not in `BAR`), so this glyph is
            // never drawn; the arm exists because the match must be total.
            Self::Scale => (&ui::icon::SELECT, false),
            Self::Hand => (&ui::icon::HAND, false),
            Self::Frame => (&ui::icon::FRAME, false),
            Self::Shape => (&ui::icon::SQUARE, true),
            Self::Pen => (&ui::icon::PEN, false),
            Self::Text => (&ui::icon::TYPE, false),
            Self::Image => (&ui::icon::IMAGE, false),
            Self::Component => (&ui::icon::COMPONENT, false),
            Self::Comment => (&ui::icon::COMMENT, false),
        }
    }

    /// What a node this tool inserts is called, tagged, and classed.
    ///
    /// The class is the node's layout (0034), so a frame arrives as auto
    /// layout: D-033 makes that what a frame *is*, and one that arrived
    /// without it would be a frame the inspector has nothing to say about.
    pub(crate) const fn seed(
        self,
        shape: ShapeKind,
    ) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::Frame => Some(("Frame", "div", "flex flex-col gap-2 p-4 bg-page")),
            // The Shape tool defers to whichever primitive is armed.
            Self::Shape => Some(shape.seed()),
            // **`#text`, not `span`.** `Kind::from_tag` reads this exact tag
            // and anything else falls through to `Frame`, so the layer came
            // out carrying the frame glyph in the rail while calling itself
            // Text, and the inspector called it a frame too.
            Self::Text => Some(("Text", doc::jsx::TEXT_TAG, "text-ink")),
            _ => None,
        }
    }

    /// The text a new text layer starts with.
    ///
    /// **Not empty.** A `#text` node with no content lays out at zero height,
    /// so the tool appeared to do nothing: the layer was in the rail and there
    /// was nothing on the canvas to see or click. A placeholder word is what
    /// every editor does, and it is immediately replaceable.
    pub(crate) const fn placeholder(self) -> Option<&'static str> {
        match self {
            Self::Text => Some("Text"),
            _ => None,
        }
    }

    /// The bare letter that picks this tool, for the cheat sheet.
    ///
    /// **One table, read by the handler and the sheet**, so a tool key cannot
    /// be advertised as something it does not do.
    pub(crate) const fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::Select => Some("V"),
            Self::Hand => Some("H"),
            Self::Scale => Some("K"),
            Self::Frame => Some("F"),
            Self::Shape => Some("R"),
            Self::Text => Some("T"),
            Self::Image => Some("I"),
            Self::Comment => Some("C"),
            _ => None,
        }
    }

    /// What the cheat sheet calls this tool.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select tool",
            Self::Hand => "Hand tool",
            Self::Scale => "Scale tool",
            Self::Frame => "Frame tool",
            Self::Shape => "Shape tool",
            Self::Pen => "Pen tool",
            Self::Text => "Text tool",
            Self::Image => "Image tool",
            Self::Component => "Component tool",
            Self::Comment => "Comment tool",
        }
    }

    /// This tool's cell, for [`ui::chrome::toolbar`].
    pub(crate) const fn cell(self, active: bool) -> ToolCell {
        let (icon, caret) = self.glyph();
        ToolCell {
            icon,
            caret,
            active,
            available: self.available(),
        }
    }
}

/// The whole dock, with `current` lit and every available tool pressable.
///
/// **The handler and the dimmed state come from the same `available`.** Two
/// places deciding which tools are real is how a control ends up looking
/// disabled and still acting, or looking live and doing nothing.
pub(crate) fn dock(current: Tool, shape: ShapeKind, p: ui::tokens::Palette) -> rune::El {
    let cells = Tool::BAR
        .iter()
        .enumerate()
        .map(|(i, tool)| match tool {
            None => ui::chrome::tool_divider(&format!("div{i}"), p),
            Some(Tool::Shape) => shape_cell(i, current, shape, p),
            Some(tool) => {
                let tool = *tool;
                let cell =
                    ui::chrome::tool_cell(&format!("tool{i}"), &tool.cell(tool == current), p);
                if tool.available() {
                    cell.on_press(move |st: &mut crate::State| st.choose_tool(tool))
                } else {
                    cell
                }
            }
        })
        .collect();
    ui::chrome::toolbar(p, cells)
}

/// The Shape tool's cell: the armed primitive's glyph, pressed to arm the
/// tool, with the caret as its own press target opening the shape menu. Two
/// controls in one row, the same shape as the layer rows' fold triangle.
fn shape_cell(i: usize, current: Tool, shape: ShapeKind, p: ui::tokens::Palette) -> rune::El {
    let cell = ToolCell {
        icon: shape.icon(),
        caret: true,
        active: current == Tool::Shape,
        available: true,
    };
    // 32 tall so the caret's hit area is the cell's own height: an 8px glyph
    // alone would be a target nobody could mean to press.
    let caret = rune::el()
        .key("shape-caret")
        .center()
        .size(14.0, 32.0)
        .child(ui::chrome::tool_caret(&cell, p))
        .on_press(move |st: &mut crate::State, tx: &mut rune::Tx| open_shape_menu(st, tx));
    ui::chrome::tool_cell_with_caret(&format!("tool{i}"), &cell, caret, p)
        .on_press(|st: &mut crate::State| st.choose_tool(Tool::Shape))
}

/// The caret's menu: a native popup like every other menu (D-57's reasoning:
/// dismissal, keyboard walking and edge flipping come from the OS), listing
/// the three primitives with the armed one checked.
fn open_shape_menu(st: &mut crate::State, tx: &mut rune::Tx) {
    let current = st.shape.id();
    let menu = rune::PopupMenu::picker(ShapeKind::MENU, current);
    tx.popup_menu(menu, "shape-caret", |st: &mut crate::State, picked, _| {
        if let Some(kind) = picked.and_then(ShapeKind::from_id) {
            st.choose_shape(kind);
        }
    });
}

impl crate::State {
    /// Arm one primitive: the menu's pick, and what a future `R`/`O`/`L`
    /// would call. Arms the Shape tool with it, because picking a shape and
    /// not arming it would be a menu that answers and changes nothing.
    pub(crate) fn choose_shape(&mut self, kind: ShapeKind) {
        self.shape = kind;
        self.choose_tool(Tool::Shape);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state with an empty file open and a frame to insert into.
    fn fixture() -> crate::State {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(600.0, 400.0);
        s
    }

    fn class_of(s: &crate::State, node: crdt::NodeId) -> String {
        s.doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default()
            .to_owned()
    }

    /// Each primitive inserts its own shape: a filled rect, a `rounded-full`
    /// ellipse, a 1px line; and every seed survives the subset's parser,
    /// because a stored class the canvas ignores is worse than an error.
    #[test]
    fn each_shape_kind_inserts_its_own_class_shape() {
        for (kind, name, must_have) in [
            (ShapeKind::Rectangle, "Rectangle", "h-[100px]"),
            (ShapeKind::Ellipse, "Ellipse", "rounded-full"),
            (ShapeKind::Line, "Line", "h-[1px]"),
        ] {
            let mut s = fixture();
            s.choose_shape(kind);
            assert_eq!(s.tool, Tool::Shape, "picking a shape arms the tool");
            s.insert_here();
            let node = s.doc.editor.selection().key().expect("the new shape");
            let class = class_of(&s, node);
            assert!(class.contains(must_have), "{name}: {class}");
            assert!(class.contains("bg-[#D9D9D9]"), "{name} has ink: {class}");
            assert_eq!(
                s.doc
                    .editor
                    .document()
                    .get(node, client::tree::NAME)
                    .unwrap_or_default(),
                name,
            );
            let theme = crate::document::theme(&s.doc.editor);
            let (_, report) = doc::class::parse(&class, &theme);
            assert!(
                report.rejects().is_empty(),
                "{name}: the subset rejected {:?}",
                report.rejects(),
            );
            assert_eq!(s.tool, Tool::Select, "the tool disarms after inserting");
        }
    }

    /// The three seeds share one width, so a click means one size whichever
    /// primitive is armed.
    #[test]
    fn the_shape_seeds_share_one_footprint() {
        for kind in [ShapeKind::Rectangle, ShapeKind::Ellipse, ShapeKind::Line] {
            let (_, _, class) = kind.seed();
            assert!(class.contains("w-[100px]"), "{kind:?}: {class}");
        }
    }

    /// The caret mounts on the Shape cell, exactly once, and nowhere else:
    /// the no-dead-caret rule, honoured now that there is a menu behind it.
    #[test]
    fn the_shape_caret_mounts_exactly_once() {
        fn count(e: &rune::El, key: &str) -> usize {
            usize::from(e.key.as_deref() == Some(key))
                + e.children
                    .iter()
                    .map(|child| count(child, key))
                    .sum::<usize>()
        }
        let s = fixture();
        let view = crate::live::live_view(&s, ui::tokens::Palette::DARK, true);
        assert_eq!(count(&view, "shape-caret"), 1, "the caret is mounted once");
    }

    /// The menu's ids resolve, nothing beyond the three is promised, and the
    /// cell's glyph follows the armed primitive.
    #[test]
    fn the_menu_offers_exactly_the_three_primitives() {
        for (id, _) in ShapeKind::MENU {
            assert!(ShapeKind::from_id(id).is_some(), "{id} resolves");
        }
        assert_eq!(ShapeKind::from_id("polygon"), None, "nothing promised");
        assert_eq!(ShapeKind::Ellipse.icon().name, ui::icon::CIRCLE.name);
        assert_eq!(ShapeKind::Line.icon().name, ui::icon::LINE.name);
    }
}
