//! The colour picker: D-31's panel, as the inspector's own popover.
//!
//! **A hex field and the document's variables, not a wheel.** A design tool
//! whose colours come from a `@theme` (0036) is a tool where picking a colour
//! is usually picking a *name*: the swatch list is the common case and the hex
//! field is the escape hatch for when a new value is being chosen. A gradient
//! wheel would be a third way to say the same thing and the only one whose
//! result cannot be written back as a token.
//!
//! The cycle it replaces is still in the code's history for a reason: it was
//! honest about being a stopgap, and this is what it stood in for.

use rune::{El, col, el, row, text};
use ui::control::{body_style, mono_label_style};
use ui::tokens::{Palette, radius, space};
use ui::{c, clear};

use crate::State;

/// How many recent colours the picker keeps.
///
/// Eight, which is one row of swatches at this width. A longer list is a
/// scroll in a popover, and a recents list nobody can see at a glance is a
/// list nobody uses.
pub(crate) const RECENTS: usize = 8;

/// What the picker is choosing for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// The selected node's fill.
    Fill,
    /// The selected node's stroke colour (D-31).
    Stroke,
    /// One of the document's own colour variables.
    Token(String),
    /// The first layer of a shadow family (D-31's Effects swatch).
    Shadow { inset: bool },
    /// One gradient stop: 0 from, 1 via, 2 to.
    Stop(usize),
}

/// The picker, or nothing when it is closed.
pub(crate) fn view(s: &State, p: Palette) -> Option<El> {
    let target = s.picker.clone()?;
    let theme = crate::document::theme(&s.doc.editor);

    let mut swatches = col().key("pick-tokens").w_full().gap(space::S1);
    for (name, value) in crate::document::colour_tokens(&theme, s.active()) {
        let token = name.strip_prefix("--color-").unwrap_or(&name).to_owned();
        let rgba = client::paint::rgba(&value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v * 255.0).round() as u8;
        let chosen = matches!(&target, Target::Token(t) if *t == token);
        swatches = swatches.child(
            row()
                .key(token.clone())
                .w_full()
                .center_y()
                .gap(space::S4)
                .h(28.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .fill(if chosen { c(p.well) } else { clear() })
                .child(
                    el().key("sw")
                        .size(16.0, 16.0)
                        .radius(4.0)
                        .fill(rune::Color::srgb_u8(
                            byte(rgba[0]),
                            byte(rgba[1]),
                            byte(rgba[2]),
                        ))
                        .border(1.0, c(p.line)),
                )
                .child(
                    text(token.clone())
                        .font(body_style())
                        .color(c(p.text))
                        .grow(1.0),
                )
                .child(
                    text(value.to_uppercase())
                        .font(mono_label_style())
                        .color(c(p.text_faint)),
                )
                .on_press(move |st: &mut State| st.pick_token(&token)),
        );
    }

    let panel = col()
        .key("picker")
        .w(248.0)
        .radius(radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(16.0, 40.0, c(p.shadow))
        .clip_rounded(radius::CARD)
        .child(
            row()
                .key("pick-head")
                .w_full()
                .center_y()
                .h(32.0)
                .px(space::S5)
                .child(
                    text(match &target {
                        Target::Fill => "Fill".to_owned(),
                        Target::Stroke => "Stroke".to_owned(),
                        Target::Token(name) => name.clone(),
                        Target::Shadow { inset: false } => "Drop shadow".to_owned(),
                        Target::Shadow { inset: true } => "Inner shadow".to_owned(),
                        Target::Stop(0) => "From stop".to_owned(),
                        Target::Stop(1) => "Via stop".to_owned(),
                        Target::Stop(_) => "To stop".to_owned(),
                    })
                    .font(body_style())
                    .color(c(p.text))
                    .grow(1.0),
                ),
        )
        .child(el().key("pick-rule").w_full().h(1.0).fill(c(p.line)))
        // D-31's tabs: Custom, Tokens, Library. Library waits for shared
        // libraries and says so; the other two are real.
        .child(
            row()
                .key("pick-tabs")
                .w_full()
                .px(space::S3)
                .pt(space::S3)
                .gap(space::S1)
                .child(picker_tab(s, p, 0, "Custom"))
                .child(picker_tab(s, p, 1, "Tokens"))
                .child(
                    picker_tab(s, p, 2, "Library")
                        .help("Shared libraries arrive with team workspaces."),
                ),
        )
        .child(if s.picker_tab == 0 {
            col()
                .key("pick-body")
                .w_full()
                .px(space::S3)
                .py(space::S3)
                .gap(space::S3)
                .child(crate::picker_custom::custom_tab(s, p))
                .children(recents(s, p))
        } else {
            col()
                .key("pick-body")
                .w_full()
                .px(space::S3)
                .py(space::S3)
                .gap(space::S3)
                // **The hex field first.** It is the escape hatch, and putting
                // it under a list of eight means scrolling past the common
                // case to reach the uncommon one.
                .child(ui::control::field_shell(
                    "pick-hex",
                    p,
                    ui::control::input(&s.picker_hex, "RRGGBB", p)
                        .on_edit(|st: &mut State| &mut st.picker_hex)
                        // **The field's own submit, not only the shell's.**
                        // A focused single-line input eats Enter before the
                        // app key handler sees it, so the handler in
                        // `input.rs` is the path for a picker with nothing
                        // focused and this is the path for the common one.
                        .on_submit(|st: &mut State, _| st.commit_hex()),
                ))
                .child(swatches)
                .children(recents(s, p))
        });

    Some(
        panel
            // To the left of the row, over the canvas, which is where D-31
            // draws it: the Custom tab is taller than the space under a low
            // fill row, and the canvas side always has the height. Fit keeps
            // it inside the window when the row sits near an edge.
            .anchored_fit(
                match &target {
                    Target::Stroke => "stroke-row",
                    Target::Shadow { inset: false } => "fx-outer",
                    Target::Shadow { inset: true } => "fx-inner",
                    Target::Stop(_) => "grad-row",
                    _ => "fill-row",
                },
                rune::Side::Left,
                rune::Align::End,
                8.0,
            )
            .modal(true, |st: &mut State| st.close_picker())
            .on_escape(|st: &mut State, _| st.close_picker()),
    )
}

/// One of the picker's three tabs. Library is drawn dim and disabled: the
/// tab exists in the artboard and the honest state today is "not yet".
fn picker_tab(s: &State, p: Palette, index: u8, label: &'static str) -> El {
    let lit = s.picker_tab == index;
    let disabled = index == 2;
    let mut tab = row()
        .key(label)
        .grow(1.0)
        .h(24.0)
        .center()
        .radius(radius::CONTROL)
        .child(text(label).font(body_style()).color(c(if disabled {
            p.text_faint
        } else if lit {
            p.text
        } else {
            p.text_dim
        })));
    if lit {
        tab = tab.fill(c(p.well));
    }
    if !disabled {
        tab = tab.on_press(move |st: &mut State| st.picker_tab = index);
    }
    tab
}

/// The recents row, or nothing until this session has chosen a colour.
///
/// Under the variables rather than above them: a named colour is the common
/// case in a document whose fills resolve through a `@theme` (0036), and the
/// recents are how a value gets reused *before* it earns a name.
fn recents(s: &State, p: Palette) -> Option<El> {
    if s.recent_colours.is_empty() {
        return None;
    }
    let mut swatches = row().key("pick-recent-row").w_full().gap(space::S2);
    for (index, value) in s.recent_colours.iter().enumerate() {
        let rgba = client::paint::rgba(value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v * 255.0).round() as u8;
        let hex = value.clone();
        swatches = swatches.child(
            el().key(format!("recent-{index}"))
                .size(20.0, 20.0)
                .radius(4.0)
                .fill(rune::Color::srgb_u8(
                    byte(rgba[0]),
                    byte(rgba[1]),
                    byte(rgba[2]),
                ))
                .border(1.0, c(p.line))
                .on_press(move |st: &mut State| st.pick_recent(&hex)),
        );
    }
    Some(
        col()
            .key("pick-recents")
            .w_full()
            .gap(space::S2)
            .child(el().key("pick-recent-rule").w_full().h(1.0).fill(c(p.line)))
            .child(
                text("Recent")
                    .font(mono_label_style())
                    .color(c(p.text_faint)),
            )
            .child(swatches),
    )
}

impl State {
    /// Choose a colour from the recents, which is typing it without typing it.
    pub(crate) fn pick_recent(&mut self, value: &str) {
        self.picker_hex.text = value.trim_start_matches('#').to_owned();
        self.commit_hex();
    }

    /// Open the picker for a target.
    pub(crate) fn open_picker(&mut self, target: Target) {
        // Seed the field with what is there, so editing starts from the
        // current value rather than from nothing.
        let theme = crate::document::theme(&self.doc.editor);
        let current = match &target {
            Target::Fill => self.fill_hex(),
            Target::Stroke => self
                .stroke_token()
                .and_then(|token| theme.get(doc::theme::Namespace::Color, &token))
                .map(|value| value.trim_start_matches('#').to_owned()),
            Target::Token(name) => theme
                .get(doc::theme::Namespace::Color, name)
                .map(ToOwned::to_owned),
            Target::Stop(stop) => {
                let library = client::component::library(&self.doc.editor);
                self.doc.editor.selection().key().and_then(|node| {
                    client::gradient::gradient_with(
                        &self.doc.editor,
                        node,
                        doc::Active::light(),
                        &library,
                        &theme,
                    )
                    .and_then(|g| g.stops.get(*stop).copied())
                    .map(|found| {
                        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                        format!(
                            "{:02X}{:02X}{:02X}",
                            byte(found.colour[0]),
                            byte(found.colour[1]),
                            byte(found.colour[2]),
                        )
                    })
                })
            }
            Target::Shadow { inset } => {
                let library = client::component::library(&self.doc.editor);
                let node = self.doc.editor.selection().key();
                node.and_then(|node| {
                    let layers = if *inset {
                        client::shadow::inset_shadows_with(
                            &self.doc.editor,
                            node,
                            doc::Active::light(),
                            &library,
                            &theme,
                        )
                    } else {
                        client::shadow::shadows_with(
                            &self.doc.editor,
                            node,
                            doc::Active::light(),
                            &library,
                            &theme,
                        )
                    };
                    layers.first().map(|layer| {
                        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                        format!(
                            "{:02X}{:02X}{:02X}",
                            byte(layer.colour[0]),
                            byte(layer.colour[1]),
                            byte(layer.colour[2]),
                        )
                    })
                })
            }
        };
        self.picker_hex.text = current
            .unwrap_or_default()
            .trim_start_matches('#')
            .to_owned();
        // **Selected, not just filled**, for the reason the rename dialog
        // selects: somebody who opens the picker to type a hex gets
        // `dc26262563EB` otherwise, which is not a colour and is refused.
        // Selecting keeps both readings: type to replace, click to edit.
        let end = self.picker_hex.text.len();
        self.picker_hex.set_selection(0, end);
        // **Focus is a `Tx` request, not a flag.** The flag only decides how
        // the field *draws*; `Tx::focus` is what puts the keyboard in it, and
        // the frame poll is the first place with a `Tx` in reach. Setting the
        // flag alone is exactly the bug the rename dialog already had: a
        // caret, and every keystroke dropped on the floor.
        self.picker_hex.focused = true;
        self.focus_field = Some("pick-hex");
        // The Custom tab starts on the colour that is there, like the field.
        if let Some(rgba) = client::paint::rgba(&format!("#{}", self.picker_hex.text)) {
            let [h, s, v] = crate::picker_custom::rgb_to_hsv(rgba[0], rgba[1], rgba[2]);
            self.picker_hsva = [h, s, v, rgba[3]];
        }
        self.picker_tab = 0;
        self.eyedropper = false;
        self.picker = Some(target);
    }

    pub(crate) fn close_picker(&mut self) {
        self.picker = None;
        self.eyedropper = false;
        self.focus_field = None;
        self.picker_hex.text.clear();
        self.picker_hex.focused = false;
    }

    /// The selection's resolved fill, as a hex string.
    fn fill_hex(&self) -> Option<String> {
        let node = self.doc.editor.selection().key()?;
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let rgba = client::paint::fill_with(
            &self.doc.editor,
            node,
            self.selection_active(),
            &library,
            &theme,
        );
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Some(format!(
            "{:02X}{:02X}{:02X}",
            byte(rgba[0]),
            byte(rgba[1]),
            byte(rgba[2])
        ))
    }

    /// Choose one of the document's variables.
    pub(crate) fn pick_token(&mut self, token: &str) {
        match self.picker.clone() {
            Some(Target::Fill) => self.set_fill_token(token),
            Some(Target::Stroke) => self.set_stroke_token(token),
            // Picking a token *for* a token is choosing which one to edit.
            Some(Target::Token(_)) => self.picker = Some(Target::Token(token.to_owned())),
            // A shadow takes the token's colour and keeps its own alpha:
            // the two are edited by different controls on purpose.
            Some(Target::Stop(stop)) => {
                let stem = match stop {
                    0 => "from",
                    1 => "via",
                    _ => "to",
                };
                let theme = crate::document::theme(&self.doc.editor);
                if let Some(node) = self.doc.editor.selection().key() {
                    let utility = format!("{stem}-{token}");
                    let value = client::layout::rewrite(
                        &self.doc.editor,
                        node,
                        &[utility.as_str()],
                        &theme,
                    );
                    let command = client::Command::Set {
                        node,
                        key: client::layout::CLASS.into(),
                        value,
                    };
                    if let Ok(applied) = self.doc.run(command) {
                        self.agent.record(&applied.ops);
                        self.edits += 1;
                    }
                }
            }
            Some(Target::Shadow { inset }) => {
                let theme = crate::document::theme(&self.doc.editor);
                if let Some(rgba) = theme
                    .get(doc::theme::Namespace::Color, token)
                    .and_then(client::paint::rgba)
                {
                    let node = self.doc.editor.selection().key();
                    let library = client::component::library(&self.doc.editor);
                    let alpha = node
                        .map(|node| {
                            let layers = if inset {
                                client::shadow::inset_shadows_with(
                                    &self.doc.editor,
                                    node,
                                    doc::Active::light(),
                                    &library,
                                    &theme,
                                )
                            } else {
                                client::shadow::shadows_with(
                                    &self.doc.editor,
                                    node,
                                    doc::Active::light(),
                                    &library,
                                    &theme,
                                )
                            };
                            layers.first().map_or(1.0, |l| l.colour[3])
                        })
                        .unwrap_or(1.0);
                    self.set_shadow_colour(inset, [rgba[0], rgba[1], rgba[2], alpha]);
                }
            }
            None => {}
        }
        if matches!(self.picker, Some(Target::Fill)) {
            self.close_picker();
        }
    }

    /// Point the selection's fill at a variable.
    ///
    /// **A name, not a value.** A fill naming a literal colour cannot follow a
    /// theme change, and the canvas resolves `bg-*` through the document's own
    /// `@theme` or not at all.
    pub(crate) fn set_fill_token(&mut self, token: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let classes =
            client::layout::classes_with(&self.doc.editor, node, self.active(), &library, &theme);
        let mut kept: Vec<String> = classes
            .accepted()
            .iter()
            .map(|class| class.utility.clone())
            .filter(|c| !c.starts_with("bg-"))
            .collect();
        kept.push(format!("bg-{token}"));
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value: kept.join(" "),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Commit whatever the hex field holds.
    ///
    /// **A hex writes the *variable*, not the node.** The node names a token;
    /// typing a colour means that token now has this value, which is what
    /// keeps every other node using it in step. Typing one for a fill whose
    /// class names no token has nowhere to go, so it is refused rather than
    /// silently making the node a one-off.
    pub(crate) fn commit_hex(&mut self) {
        let typed = self
            .picker_hex
            .text
            .trim()
            .trim_start_matches('#')
            .to_owned();
        let Some(value) = normalise_hex(&typed) else {
            return;
        };
        let token = match self.picker.clone() {
            Some(Target::Token(name)) => Some(name),
            Some(Target::Fill) => self.fill_token(),
            Some(Target::Stroke) => self.stroke_token(),
            // A typed hex on a stop or a shadow goes through its own
            // setter, not a variable edit.
            Some(Target::Stop(stop)) => {
                self.set_stop_colour(stop, &value);
                self.remember_colour(&value);
                self.close_picker();
                return;
            }
            Some(Target::Shadow { inset }) => {
                if let Some(rgba) = client::paint::rgba(&format!("#{value}")) {
                    self.set_shadow_colour(inset, rgba);
                }
                self.remember_colour(&value);
                self.close_picker();
                return;
            }
            None => None,
        };
        if let Some(token) = token {
            self.set_token_value(&token, &value);
        }
        self.remember_colour(&value);
        self.close_picker();
    }

    /// Apply the Custom tab's current pick to the target, live.
    ///
    /// Fill and stroke write the arbitrary class (`bg-[#...]`): choosing a
    /// custom value is leaving the token, and `replace_colour` is the road
    /// back. Editing a variable writes the variable, alpha and all.
    pub(crate) fn apply_custom_colour(&mut self) {
        let Some(target) = self.picker.clone() else {
            return;
        };
        let hex = crate::picker_custom::hex_of(self.picker_hsva);
        self.picker_hex.text = hex.clone();
        match target {
            crate::picker::Target::Fill => self.set_custom_class("bg", &hex),
            crate::picker::Target::Stroke => self.set_custom_class("border", &hex),
            crate::picker::Target::Token(name) => {
                self.set_token_value(&name, &format!("#{hex}"));
            }
            crate::picker::Target::Shadow { inset } => {
                let [h, s_, v, a] = self.picker_hsva;
                let [r, g, b] = crate::picker_custom::hsv_to_rgb(h, s_, v);
                self.set_shadow_colour(inset, [r, g, b, a]);
            }
            crate::picker::Target::Stop(stop) => {
                self.set_stop_colour(stop, &hex);
            }
        }
    }

    /// One arbitrary-colour class write, through the same merge every other
    /// edit takes.
    fn set_custom_class(&mut self, stem: &str, hex: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let utility = format!("{stem}-[#{hex}]");
        let value = client::layout::rewrite(&self.doc.editor, node, &[utility.as_str()], &theme);
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.into(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// The eyedropper's sample: the fill under the canvas pointer becomes
    /// the pick. Armed from the picker; one sample, then it disarms, the
    /// way every eyedropper behaves.
    pub(crate) fn sample_under_pointer(&mut self) -> bool {
        if !self.eyedropper {
            return false;
        }
        self.eyedropper = false;
        let Some((x, y)) = self.pointer else {
            return true;
        };
        let (cx, cy) = self.to_canvas(x, y);
        let Some(page) = self.active_page() else {
            return true;
        };
        let Some(node) = crate::document_scene::hit(&self.doc.editor, page, self.active(), cx, cy)
        else {
            return true;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let rgba =
            client::paint::fill_with(&self.doc.editor, node, self.active(), &library, &theme);
        let [h, s, v] = crate::picker_custom::rgb_to_hsv(rgba[0], rgba[1], rgba[2]);
        self.picker_hsva = [h, s, v, rgba[3]];
        self.apply_custom_colour();
        true
    }

    /// Put a colour at the front of the recents, without duplicating it.
    fn remember_colour(&mut self, value: &str) {
        self.recent_colours.retain(|c| c != value);
        self.recent_colours.insert(0, value.to_owned());
        self.recent_colours.truncate(RECENTS);
    }

    /// Point the selection's stroke at a variable: `border` plus the colour.
    pub(crate) fn set_stroke_token(&mut self, token: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let utility = format!("border-{token}");
        let value = client::layout::rewrite(&self.doc.editor, node, &["border", &utility], &theme);
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Which variable the selection's stroke names, if any.
    pub(crate) fn stroke_token(&self) -> Option<String> {
        let node = self.doc.editor.selection().key()?;
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        client::layout::classes_with(&self.doc.editor, node, self.active(), &library, &theme)
            .accepted()
            .iter()
            .rev()
            .filter_map(|class| class.utility.strip_prefix("border-"))
            .find(|token| theme.get(doc::theme::Namespace::Color, token).is_some())
            .map(ToOwned::to_owned)
    }

    /// Take the stroke off entirely.
    /// D-31's minus on the fill row: the bg- family goes, gradient stops
    /// included, and the node paints nothing. The command path, so undo
    /// brings the fill back whole.
    pub(crate) fn remove_fill(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        // Variants included, unlike an edit: an edit authors the base and
        // leaves dark: overrides to the matrix (D-33), but a REMOVE that
        // left dark:bg- behind would show an empty fill row over a node
        // that still paints at night.
        let value = drop_family_everywhere(current, &["bg-", "from-", "via-", "to-"]);
        if value == current {
            return;
        }
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.into(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    pub(crate) fn remove_stroke(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, client::layout::CLASS)
            .unwrap_or_default();
        let value = drop_family_everywhere(current, &["border", "border-"]);
        if value == current {
            return;
        }
        let command = client::Command::Set {
            node,
            key: client::layout::CLASS.to_string(),
            value,
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }

    /// Which variable the selection's fill names, if any.
    fn fill_token(&self) -> Option<String> {
        let node = self.doc.editor.selection().key()?;
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        client::layout::classes_with(&self.doc.editor, node, self.active(), &library, &theme)
            .accepted()
            .iter()
            .filter_map(|class| class.utility.strip_prefix("bg-"))
            .next_back()
            .map(ToOwned::to_owned)
    }

    /// Write a variable's value.
    pub(crate) fn set_token_value(&mut self, token: &str, value: &str) {
        self.set_token_value_ns(doc::theme::Namespace::Color, token, value);
    }

    /// The same, in any namespace.
    pub(crate) fn set_token_value_ns(
        &mut self,
        ns: doc::theme::Namespace,
        token: &str,
        value: &str,
    ) {
        let Some(command) = client::theme::set(&self.doc.editor, ns, token, value) else {
            return;
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
    }
}

/// `#RGB`, `RGB`, `#RRGGBB` or `RRGGBB`, as `#RRGGBB`.
///
/// **Short form expanded rather than rejected.** `#fff` is what a person
/// types, and refusing it to save six lines would be the tool being pedantic
/// about something it can plainly understand.
#[must_use]
/// A class string minus whole families, in every variant: `bg-page` and
/// `dark:bg-page-dark` both go. An exact name in the list (no trailing
/// hyphen) matches the bare utility too, which is how `border` alone goes
/// with `border-ink`.
pub(crate) fn drop_family_everywhere(class: &str, families: &[&str]) -> String {
    class
        .split_whitespace()
        .filter(|part| {
            let body = part.rsplit_once(':').map_or(*part, |(_, tail)| tail);
            !families
                .iter()
                .any(|family| body == family.trim_end_matches('-') || body.starts_with(family))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn normalise_hex(input: &str) -> Option<String> {
    let body = input.trim().trim_start_matches('#');
    if !body.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let expanded = match body.len() {
        3 => body.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => body.to_owned(),
        _ => return None,
    };
    Some(format!("#{}", expanded.to_uppercase()))
}
