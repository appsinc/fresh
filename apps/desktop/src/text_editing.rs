//! D-18: editing text where it stands.
//!
//! The editor is a real `rune` text input pinned over the GPU canvas at the
//! node's window rect, styled by the node's own resolved run and scaled by
//! the zoom, so what you type sits exactly where the glyphs paint. Every
//! change lands in the document as a content op on the frame it happened,
//! which is what makes a keystroke visible to an agent mount and a peer in
//! the same breath (D-020).

use rune::{El, text};
use ui::c;
use ui::tokens::Palette;

/// D-18's editing blue: the same `--color-select` the selection ring and
/// the peer cursors use, which the Palette deliberately does not carry
/// because it never flips with the theme.
fn selection_blue() -> rune::Color {
    rune::Color::srgb_u8(0x0D, 0x99, 0xFF)
}

use crate::State;

impl State {
    /// Start editing a text node in place: seed the field with the
    /// document's content, select it all, and ask for the keyboard.
    pub(crate) fn begin_text_edit(&mut self, node: crdt::NodeId) {
        let content = self
            .doc
            .editor
            .document()
            .get(node, doc::jsx::node::key::TEXT)
            .unwrap_or_default()
            .to_owned();
        self.text_field = rune::TextEdit::new(content.clone());
        let end = content.len();
        self.text_field.set_selection(0, end);
        self.text_field.focused = true;
        self.focus_field = Some("text-edit");
        self.text_editing = Some(node);
        self.doc.editor.selection_mut().select(node);
    }

    /// The double-click's half: begin on the text node under the pointer,
    /// or do nothing so the click stays a plain selection.
    pub(crate) fn edit_text_under_pointer(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        let (cx, cy) = self.to_canvas(x, y);
        let Some(page) = self.active_page() else {
            return;
        };
        let Some(node) = crate::document_scene::hit(&self.doc.editor, page, self.active(), cx, cy)
        else {
            return;
        };
        let is_text = self
            .doc
            .editor
            .document()
            .get(node, client::tree::TAG)
            .is_some_and(|tag| tag == doc::jsx::TEXT_TAG);
        if is_text {
            self.begin_text_edit(node);
        }
    }

    /// Write the field's text into the document when it moved. Runs every
    /// frame while editing, so the op exists the moment the keystroke does;
    /// consecutive writes coalesce in the history like any typed run.
    pub(crate) fn sync_text_edit(&mut self) -> bool {
        let Some(node) = self.text_editing else {
            return false;
        };
        let current = self
            .doc
            .editor
            .document()
            .get(node, doc::jsx::node::key::TEXT)
            .unwrap_or_default();
        if current == self.text_field.text {
            return false;
        }
        let command = client::Command::Set {
            node,
            key: doc::jsx::node::key::TEXT.to_string(),
            value: self.text_field.text.clone(),
        };
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
        }
        true
    }

    /// Stop editing. The content is already in the document (the sync runs
    /// per frame); what ends here is the overlay and the focus. A node left
    /// empty is removed outright: an invisible zero-height text layer is a
    /// trap, not a layer.
    pub(crate) fn end_text_edit(&mut self) {
        self.sync_text_edit();
        let Some(node) = self.text_editing.take() else {
            return;
        };
        self.text_field.focused = false;
        // An empty set reads back as absent in this CRDT (D-035), so None
        // and "" are the same emptiness here.
        if self
            .doc
            .editor
            .document()
            .get(node, doc::jsx::node::key::TEXT)
            .is_none_or(str::is_empty)
        {
            if let Ok(applied) = self.doc.run(client::Command::Remove { nodes: vec![node] }) {
                self.agent.record(&applied.ops);
                self.edits += 1;
            }
            self.doc.editor.selection_mut().clear();
        }
    }

    /// The edited node's window rect, through the same surface transform a
    /// peer cursor takes: `None` while the canvas is unmeasured or nothing
    /// is being edited.
    pub(crate) fn text_edit_rect(&self) -> Option<(f32, f32, f32, f32)> {
        let node = self.text_editing?;
        let [sx, sy, sw, sh] = self.doc.surface();
        if sw <= 0.0 || sh <= 0.0 {
            return None;
        }
        let page = self.active_page()?;
        let rect = crate::document_scene::rects(&self.doc.editor, page, self.active())
            .into_iter()
            .find(|r| r.node == node)?;
        let inset = crate::document_scene::INSET;
        let zoom = self.view.zoom;
        Some((
            sx + (rect.x + inset - self.view.pan[0]) * zoom,
            sy + (rect.y + inset - self.view.pan[1]) * zoom,
            rect.w * zoom,
            rect.h * zoom,
        ))
    }
}

/// The in-place editor, pinned at the node's window rect, or nothing.
///
/// Font, size and colour come from the node's resolved run scaled by the
/// zoom, so the field's glyphs land on the canvas's: editing is the same
/// text, not a dialog about it.
pub(crate) fn overlay(s: &State, p: Palette) -> Option<El> {
    let (x, y, w, h) = s.text_edit_rect()?;
    let run = s.selected_text_run()?;
    let zoom = s.view.zoom;
    let colour = {
        let theme = crate::document::theme(&s.doc.editor);
        let library = client::component::library(&s.doc.editor);
        let node = s.text_editing?;
        client::paint::text_colour(&s.doc.editor, node, s.active(), &library, &theme)
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let weight = match run.face {
        typeset::Face::Regular | typeset::Face::Mono => 400.0,
        typeset::Face::Medium => 500.0,
        typeset::Face::Semibold => 600.0,
    };
    let mut style = rune::TextStyle::new(run.size * zoom, weight);
    if run.face == typeset::Face::Mono {
        style = style.mono();
    }

    let field = rune::text_input(&s.text_field, style)
        .key("text-edit")
        .color(rune::Color::srgba_u8(
            byte(colour[0]),
            byte(colour[1]),
            byte(colour[2]),
            255,
        ))
        .on_edit(|st: &mut State| &mut st.text_field)
        .on_escape(|st: &mut State, _| st.end_text_edit());

    // The artboard's dashed bounds, drawn just outside the node so the box
    // reads as "this is being edited" rather than as a border the design
    // suddenly grew.
    let chip = selection_chip(s, p, w);
    Some(
        rune::col()
            .key("text-edit-wrap")
            .pin(Some(x - 2.0), Some(y - 2.0), None, None)
            .child(
                rune::col()
                    .key("text-edit-box")
                    .w(w + 4.0)
                    .min_h(h + 4.0)
                    .px(2.0)
                    .py(2.0)
                    .border(1.0, selection_blue())
                    .border_dash(4.0, 3.0)
                    .child(field),
            )
            .children(chip),
    )
}

/// D-18's "8 of 23 chars selected" chip, under the box, only while a
/// selection exists.
fn selection_chip(s: &State, _p: Palette, _w: f32) -> Option<El> {
    let (anchor, focus) = (s.text_field.anchor, s.text_field.focus);
    if anchor == focus {
        return None;
    }
    let (lo, hi) = (anchor.min(focus), anchor.max(focus));
    let picked = s
        .text_field
        .text
        .get(lo..hi)
        .map_or(0, |span| span.chars().count());
    let total = s.text_field.text.chars().count();
    Some(
        rune::row()
            .key("text-edit-chip")
            .px(6.0)
            .py(2.0)
            .radius(3.0)
            .fill(selection_blue())
            .child(
                text(format!("{picked} of {total} chars selected"))
                    .font(ui::control::mono_label_style())
                    .color(rune::Color::srgb_u8(255, 255, 255)),
            ),
    )
}

/// D-18's floating text toolbar, pinned above the edited node: family,
/// weight and size menus, the three aligns, and the colour swatch. Every
/// control writes through the same `set_type` seam the Typography panel
/// uses, so the two can never disagree about what an edit means.
pub(crate) fn toolbar(s: &State, p: Palette) -> Option<El> {
    let (x, y, _w, _h) = s.text_edit_rect()?;
    let run = s.selected_text_run()?;
    let node = s.text_editing?;
    let theme = crate::document::theme(&s.doc.editor);
    let library = client::component::library(&s.doc.editor);
    let ink = client::paint::text_colour(&s.doc.editor, node, s.active(), &library, &theme);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;

    let family_word = match run.face {
        typeset::Face::Mono => "JetBrains Mono",
        _ => "Inter",
    };
    let weight_word = match run.face {
        typeset::Face::Medium => "Medium",
        typeset::Face::Semibold => "Semibold",
        _ => "Regular",
    };
    let menu_well = |key: &'static str, word: String, width: f32| {
        rune::row()
            .key(key)
            .w(width)
            .h(24.0)
            .center_y()
            .px(6.0)
            .gap(4.0)
            .radius(ui::tokens::radius::CONTROL)
            .fill(c(p.well))
            .child(
                text(word)
                    .font(ui::control::body_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .child(rune::icon(&ui::icon::CHEVRON, 8.0).color(c(p.text_faint)))
    };
    let align_cell =
        |key: &'static str, icon: &'static rune::Icon, on: bool, utility: &'static str| {
            let mut cell = rune::row()
                .key(key)
                .center()
                .size(24.0, 24.0)
                .radius(ui::tokens::radius::CONTROL)
                .child(rune::icon(icon, 12.0).color(c(if on { p.text } else { p.text_dim })))
                .on_press(move |st: &mut State| st.set_type(utility));
            if on {
                cell = cell.fill(c(p.well));
            }
            cell
        };

    let bar = rune::row()
        .key("text-toolbar")
        .h(32.0)
        .center_y()
        .gap(4.0)
        .px(6.0)
        .radius(ui::tokens::radius::CARD)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(12.0, 24.0, c(p.shadow))
        .child(
            menu_well("tt-family", family_word.to_owned(), 110.0).on_press(
                move |_st: &mut State, tx: &mut rune::Tx| {
                    let menu = rune::PopupMenu::picker(
                        crate::typography::FAMILIES.iter().map(|(v, l)| (*v, *l)),
                        if family_word == "Inter" {
                            "sans"
                        } else {
                            "mono"
                        },
                    );
                    tx.popup_menu(menu, "tt-family", |st: &mut State, picked, _| {
                        if let Some(value) = picked {
                            let utility = format!("font-{value}");
                            st.set_type(&utility);
                        }
                    });
                },
            ),
        )
        .child(
            menu_well("tt-weight", weight_word.to_owned(), 92.0).on_press(
                move |_st: &mut State, tx: &mut rune::Tx| {
                    let menu = rune::PopupMenu::picker(
                        crate::typography::WEIGHTS.iter().map(|(v, l)| (*v, *l)),
                        match weight_word {
                            "Medium" => "medium",
                            "Semibold" => "semibold",
                            _ => "normal",
                        },
                    );
                    tx.popup_menu(menu, "tt-weight", |st: &mut State, picked, _| {
                        if let Some(value) = picked {
                            let utility = format!("font-{value}");
                            st.set_type(&utility);
                        }
                    });
                },
            ),
        )
        .child(
            menu_well("tt-size", format!("{}", run.size.round() as i32), 56.0).on_press(
                move |_st: &mut State, tx: &mut rune::Tx| {
                    let menu = rune::PopupMenu::picker(
                        crate::typography::SIZES.iter().map(|v| (*v, *v)),
                        "",
                    );
                    tx.popup_menu(menu, "tt-size", |st: &mut State, picked, _| {
                        if let Some(value) = picked {
                            let utility = format!("text-{value}");
                            st.set_type(&utility);
                        }
                    });
                },
            ),
        )
        .child(align_cell(
            "tt-left",
            &ui::icon::ALIGN_LEFT,
            run.align == client::layout::TextAlign::Left,
            "text-left",
        ))
        .child(align_cell(
            "tt-centre",
            &ui::icon::ALIGN_CENTER,
            run.align == client::layout::TextAlign::Center,
            "text-center",
        ))
        .child(align_cell(
            "tt-right",
            &ui::icon::ALIGN_RIGHT,
            run.align == client::layout::TextAlign::Right,
            "text-right",
        ))
        .child(
            rune::el()
                .key("tt-ink")
                .size(16.0, 16.0)
                .radius(3.0)
                .fill(rune::Color::srgba_u8(
                    byte(ink[0]),
                    byte(ink[1]),
                    byte(ink[2]),
                    255,
                ))
                .border(1.0, c(p.line))
                .on_press(|st: &mut State| {
                    st.open_picker(crate::picker::Target::Fill);
                }),
        );

    // Above the node, clamped to the window top so a node at the top edge
    // keeps its toolbar reachable.
    Some(bar.pin(Some(x), Some((y - 40.0).max(8.0)), None, None))
}
