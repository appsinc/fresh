//! The canvas tools: which one is in force, and what each one does.
//!
//! **Four of the nine work, and the other five say so.** D-16 draws nine, and
//! the toolbar draws all nine, because leaving some out would make the product
//! disagree with its own design. What it does not do is let you press one that
//! does nothing: the five that have no behaviour yet are dimmed with
//! `--opacity-disabled` and refuse the press, which is the difference between
//! a control that is not ready and a control that is broken.
//!
//! Each becomes available when its own todo lands. The pen needs a path
//! primitive, image needs an asset pipeline, component needs the library
//! picker (D-26), and comment needs the thread model (D-49).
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

/// What a click on the canvas does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    /// Pick what is under the pointer. The default, and what Escape returns to.
    #[default]
    Select,
    /// Drag to move the view rather than the artwork.
    Hand,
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
            Self::Select | Self::Hand | Self::Frame | Self::Text | Self::Comment
        )
    }

    /// Whether a click with this tool inserts a node.
    pub(crate) const fn inserts(self) -> bool {
        matches!(self, Self::Frame | Self::Text)
    }

    /// The glyph, and whether the tool has more than one shape behind it.
    /// **No carets.** The artboard draws one on five of these, promising a
    /// menu of related shapes behind each. There is no such menu, and a caret
    /// that opens nothing is a control that lies about what it is. They come
    /// back with the menus they stand for.
    const fn glyph(self) -> (&'static rune::Icon, bool) {
        match self {
            Self::Select => (&ui::icon::SELECT, false),
            Self::Hand => (&ui::icon::HAND, false),
            Self::Frame => (&ui::icon::FRAME, false),
            Self::Shape => (&ui::icon::SQUARE, false),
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
    pub(crate) const fn seed(self) -> Option<(&'static str, &'static str, &'static str)> {
        match self {
            Self::Frame => Some(("Frame", "div", "flex flex-col gap-2 p-4 bg-page")),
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
            Self::Frame => Some("F"),
            Self::Text => Some("T"),
            Self::Comment => Some("C"),
            _ => None,
        }
    }

    /// What the cheat sheet calls this tool.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select tool",
            Self::Hand => "Hand tool",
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
pub(crate) fn dock(current: Tool, p: ui::tokens::Palette) -> rune::El {
    let cells = Tool::BAR
        .iter()
        .enumerate()
        .map(|(i, tool)| match tool {
            None => ui::chrome::tool_divider(&format!("div{i}"), p),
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
