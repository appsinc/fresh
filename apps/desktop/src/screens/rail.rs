//! The editor's left rail: the file header, the three panel tabs, the pages
//! list, the layer tree and the components library.
//!
//! Split from `editor.rs` at the 800-line cap. The seam is a real one: this
//! file is the whole of what the 240-point column on the left draws, and what
//! stays behind is the canvas, the inspector and the window around them.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{rail, rail_header, section_row};
use ui::control::{Layer, body_style, page_row};
use ui::tokens::{Palette, radius, space};

use super::editor::layer_kind;

pub(super) fn left_rail(
    p: Palette,
    rows: &[client::tree::Row],
    collapsed: &std::collections::HashSet<crdt::NodeId>,
    folded: &std::collections::HashSet<crate::Section>,
    file: &str,
) -> El {
    let field = rune::TextEdit::default();
    let theme = doc::theme::Theme::default();
    left_rail_renaming(&Rail {
        p,
        rows,
        collapsed,
        folded,
        file,
        renaming: None,
        pages: &[],
        tab: crate::RailTab::Design,
        components: &[],
        search: &field,
        document_theme: &theme,
        find: None,
    })
}

/// Everything the rail draws from.
///
/// **One argument rather than eleven**, which is the shape `live` already
/// takes and for the same reason: a caller that swapped two of them would get
/// no complaint from the compiler.
pub(crate) struct Rail<'a> {
    pub p: Palette,
    pub rows: &'a [client::tree::Row],
    pub collapsed: &'a std::collections::HashSet<crdt::NodeId>,
    pub folded: &'a std::collections::HashSet<crate::Section>,
    pub file: &'a str,
    pub renaming: Option<(crdt::NodeId, &'a rune::TextEdit)>,
    pub pages: &'a [PageRow],
    pub tab: crate::RailTab,
    pub components: &'a [Component],
    pub search: &'a rune::TextEdit,
    pub document_theme: &'a doc::theme::Theme,
    /// The in-file search field, when it is open (D-28).
    pub find: Option<&'a rune::TextEdit>,
}

/// One component, as the library card needs it.
///
/// The parsed tree comes along because the card draws a thumbnail from it,
/// and parsing once per frame per card in the view would be the view doing
/// work the state can do.
pub(crate) struct Component {
    pub name: String,
    /// How many instances of it the document holds.
    pub uses: usize,
    /// Its tree, when the source parses.
    pub tree: Option<doc::jsx::Tree>,
}

/// One row of the pages list.
///
/// A name and an id rather than a node, because `crates/ui` draws it and the
/// rail that builds it is the only thing that should be reading a document.
pub(crate) struct PageRow {
    pub node: crdt::NodeId,
    pub name: String,
    pub active: bool,
}

/// [`left_rail`], with one row's name being edited in place.
pub(super) fn left_rail_renaming(v: &Rail<'_>) -> El {
    left_rail_with(v, Vec::new(), Vec::new())
}

/// [`left_rail_renaming`], with the Theme panel's rows already built.
///
/// Built by the caller because the panel reads half the `State` — the theme,
/// the mode, the open token, two fields, usage counts — and the rail only
/// holds what it draws. An empty list is the Design and Components tabs' case.
pub(super) fn left_rail_with(v: &Rail<'_>, theme_body: Vec<El>, search_body: Vec<El>) -> El {
    let Rail {
        p,
        rows,
        collapsed,
        folded,
        file,
        renaming,
        pages,
        tab,
        components,
        search,
        document_theme,
        find,
    } = *v;
    let mut layers = col().key("layers").w_full().px(space::S2);
    for (i, row) in rows.iter().enumerate() {
        // Only an expandable row gets a fold control; a leaf keeps the spacer
        // that holds its glyph in the same lane as its siblings'.
        let node = row.expandable.then_some(row.node);
        // The row being renamed draws a field where its name is, and nothing
        // else about it changes: the indent, the glyph lane and the height
        // stay put, so the row does not jump under the pointer that started
        // the edit.
        let field = renaming
            .filter(|(target, _)| *target == row.node)
            .map(|(_, edit)| {
                ui::control::field_shell(
                    "rename",
                    p,
                    ui::control::input(edit, "Name", p)
                        .on_edit(|st: &mut crate::State| &mut st.rename_field)
                        .on_submit(|st: &mut crate::State, _| st.commit_rename()),
                )
                .h(20.0)
            });
        let editing = field.is_some();
        // **The eye and the lock, where D-24's rows imply them.** Drawn when
        // the state is on, or when the row is selected — a control on every
        // row is sixty glyphs of noise, and one on none is a state you can
        // see but not change.
        let target = row.node;
        let mut trailing: Vec<El> = Vec::new();
        if row.locked || row.selected {
            trailing.push(
                rune::el()
                    .key("lk")
                    .center()
                    .size(18.0, 18.0)
                    .child(rune::icon(&ui::icon::LOCK, 11.0).color(c(if row.locked {
                        p.text
                    } else {
                        p.text_faint
                    })))
                    .on_press(move |st: &mut crate::State| st.toggle_locked(target)),
            );
        }
        if row.hidden || row.selected {
            trailing.push(
                rune::el()
                    .key("eye")
                    .center()
                    .size(18.0, 18.0)
                    .child(
                        rune::icon(
                            if row.hidden {
                                &ui::icon::HIDE
                            } else {
                                &ui::icon::SHOW
                            },
                            11.0,
                        )
                        .color(c(if row.hidden {
                            p.text
                        } else {
                            p.text_faint
                        })),
                    )
                    .on_press(move |st: &mut crate::State| st.toggle_hidden(target)),
            );
        }
        layers = layers.child(
            ui::control::layer_row_named(
                &format!("l{i}"),
                &Layer {
                    label: row.label.as_str(),
                    depth: row.depth,
                    kind: layer_kind(row.kind),
                    selected: row.selected,
                    // Every tree is fully walked, so an expandable row is an
                    // open one. Collapsing is D-24's, and a triangle that
                    // pointed right while its children were plainly listed
                    // under it would be a control lying about its own state.
                    open: row.expandable.then(|| !collapsed.contains(&row.node)),
                    count: None,
                },
                node.map(|node| {
                    ui::chrome::fold_control(!collapsed.contains(&node), p)
                        .on_press(move |st: &mut crate::State| st.toggle_layer(node))
                }),
                field,
                p,
            )
            .children(trailing)
            // The layers panel is a way to select, not only a way to look.
            // This is the one interaction the shell itself implies.
            // The row selects; its triangle folds. Two controls in one row,
            // which is why the triangle carries its own handler rather than
            // the row deciding from where the press landed.
            //
            // A press while this row is being renamed would steal the keyboard
            // back from the field it just opened.
            .on_press(move |st: &mut crate::State| {
                if !editing {
                    st.select_visible(i);
                }
            })
            // **Double-click renames**, which is where every tree in every
            // editor puts it.
            .on_double_press(move |st: &mut crate::State| st.rename_visible(i))
            // **Right-click is D-58's menu**, on the row the pointer is over.
            .on_secondary_press_local(
                move |st: &mut crate::State, e: rune::PointerEvent, tx: &mut rune::Tx| {
                    crate::context_menu::layer_secondary(st, target, &e, tx);
                },
            ),
        );
    }

    rail(
        p,
        vec![
            rail_header("file", file, p).on_press(|st: &mut crate::State| st.toggle_rail()),
            // The three panels the rail can show. Design and Components are
            // real; Theme is D-27, and is dimmed rather than opening an empty
            // panel.
            row().key("rail-tabs-row").w_full().child(
                ui::chrome::rail_tab_strip(
                    "rail-tabs",
                    vec![
                        ui::chrome::rail_tab("Design", tab == crate::RailTab::Design, p)
                            .on_press(|st: &mut crate::State| st.rail_tab = crate::RailTab::Design),
                        ui::chrome::rail_tab("Components", tab == crate::RailTab::Components, p)
                            .on_press(|st: &mut crate::State| {
                                st.rail_tab = crate::RailTab::Components;
                            }),
                        ui::chrome::rail_tab("Theme", tab == crate::RailTab::Theme, p).on_press(
                            |st: &mut crate::State| {
                                st.rail_tab = crate::RailTab::Theme;
                            },
                        ),
                    ],
                    p,
                )
                .grow(1.0),
            ),
        ],
    )
    .children(if tab == crate::RailTab::Theme {
        theme_body
    } else if tab == crate::RailTab::Components {
        vec![
            // **D-26's library, as the artboard draws it**: a search field,
            // a section header carrying the count, and a wrapping grid of
            // 106-point cards. The artboard's other two sections -- FROM YOUR
            // REPO and SHARED LIBRARY -- are left out rather than faked: v1
            // has neither a repo link nor shared libraries, and a section
            // header over nothing is the dead control this pass removes.
            row().key("cmp-search-row").w_full().px(space::S3).child(
                ui::control::field_shell(
                    "cmp-search",
                    p,
                    ui::control::input(search, "Search components", p)
                        .on_edit(|st: &mut crate::State| &mut st.component_filter),
                )
                .h(28.0),
            ),
            section_row(
                "cmp-h",
                "This file",
                Some(&ui::icon::INSTANCE),
                None,
                Some(
                    text(components.len().to_string())
                        .font(ui::control::micro_mono_style())
                        .color(c(p.text_faint)),
                ),
                p,
            ),
            if components.is_empty() {
                // **Not an empty box.** A panel with nothing in it and nothing
                // saying why is the same dead end as a dimmed tab.
                col()
                    .key("cmp-empty")
                    .w_full()
                    .px(space::S5)
                    .py(space::S4)
                    .child(
                        text(
                            "Select a layer and press \u{2318}K to make it a component.".to_owned(),
                        )
                        .font(body_style())
                        .color(c(p.text_faint))
                        .wrap(),
                    )
            } else {
                let mut grid = row()
                    .key("cmp-grid")
                    .w_full()
                    .flex_wrap()
                    .gap(space::S2)
                    // **Two cards to a row, which is what 106 + 4 + 106 needs
                    // out of the rail's 224.** The artboard's own 6 points of
                    // inset left 212 and fitted one, which is the whole grid
                    // reading as a list.
                    .px(space::S1)
                    .pb(space::S4);
                for (index, component) in components.iter().enumerate() {
                    let (name, uses, tree) = (&component.name, component.uses, &component.tree);
                    let placed = name.clone();
                    grid = grid.child(
                        col()
                            .key(format!("cmp{index}"))
                            .w(106.0)
                            .gap(5.0)
                            .px(5.0)
                            .py(5.0)
                            .radius(radius::CONTROL)
                            // A transparent border, so selecting one can draw
                            // an accent edge without the card changing size.
                            .border(1.0, ui::clear())
                            .child(match tree {
                                Some(tree) => {
                                    super::component_preview::plate(tree, document_theme, p)
                                }
                                None => super::component_preview::blank(p),
                            })
                            .child(
                                row()
                                    .key("cmp-name")
                                    .w_full()
                                    .center_y()
                                    .gap(space::S2)
                                    // **Clipped, not wrapped.** A long name
                                    // pushed the count out of the card and
                                    // into the one beside it; a card that
                                    // changes height with its name turns the
                                    // grid into a staircase.
                                    .clip_soft(0.0)
                                    .child(
                                        text(name.clone())
                                            .font(body_style())
                                            .color(c(p.text))
                                            .grow(1.0)
                                            .clip_soft(0.0),
                                    )
                                    .child(
                                        text(format!("\u{00D7}{uses}"))
                                            .font(ui::control::micro_mono_style())
                                            .color(c(p.text_faint)),
                                    ),
                            )
                            .on_press(move |st: &mut crate::State| st.place_component(&placed)),
                    );
                }
                grid
            },
        ]
    } else {
        // **Search replaces the panel, not a layer over it** (D-28): while
        // the field holds a term, the results are what the Design tab shows,
        // and clearing the field is the way back.
        let mut sections: Vec<El> = Vec::new();
        if let Some(find) = find {
            sections.push(
                row().key("find-row").w_full().px(space::S3).child(
                    ui::control::field_shell(
                        "find-shell",
                        p,
                        ui::control::input(find, "Search in file", p)
                            .on_edit(|st: &mut crate::State| &mut st.find_field)
                            .on_submit(|st: &mut crate::State, _| st.choose_first_hit()),
                    )
                    .h(28.0)
                    .child(
                        ui::control::icon_cell("find-x", &ui::icon::CLOSE, false, p)
                            .on_press(|st: &mut crate::State| st.clear_search()),
                    ),
                ),
            );
        }
        if search_body.is_empty() {
            sections.extend(design_sections(p, folded, pages, layers));
        } else {
            sections.extend(search_body);
        }
        sections
    })
}

/// The Design tab's own sections: pages, the rule, the layer tree.
fn design_sections(
    p: Palette,
    folded: &std::collections::HashSet<crate::Section>,
    pages: &[PageRow],
    layers: El,
) -> Vec<El> {
    vec![
        section_row(
            "pages-h",
            "Pages",
            Some(&ui::icon::PAGE),
            Some(!folded.contains(&crate::Section::Pages)),
            // **The only way to make one.** A section header with an `+`
            // is where every tool with pages puts it, and the alternative
            // was a list you could look at and not add to.
            Some(
                ui::control::icon_cell("pg-add", &ui::icon::ADD, false, p)
                    .on_press(|st: &mut crate::State| st.new_page()),
            ),
            p,
        )
        .on_press(|st: &mut crate::State| st.toggle_section(crate::Section::Pages)),
        // **The document's pages** (D-100), one row each. A page is a
        // node under the root, so this list is the document rather than a
        // picture of one: the row that is lit is the page the layer tree
        // below it is showing.
        if folded.contains(&crate::Section::Pages) {
            col().key("pages")
        } else {
            let mut list = col().key("pages").w_full().px(space::S2);
            for (index, page) in pages.iter().enumerate() {
                let node = page.node;
                list = list.child(
                    page_row(&format!("pg{index}"), &page.name, page.active, p)
                        .on_press(move |st: &mut crate::State| st.choose_page(node))
                        .on_double_press(move |st: &mut crate::State| st.begin_rename(node)),
                );
            }
            // **The artboard's own affordance.** D-25 draws a `+ New page`
            // row under the list as well as the `+` on the header: one is
            // where you look when the list is the thing you are reading,
            // and the other is where you look when the section is.
            list.child(
                row()
                    .key("pg-new")
                    .w_full()
                    .center_y()
                    .gap(space::S3)
                    .h(24.0)
                    .pl(9.0)
                    .pr(space::S4)
                    .radius(radius::CONTROL)
                    .child(rune::icon(&ui::icon::ADD, 12.0).color(c(p.text_faint)))
                    .child(
                        text("New page".to_owned())
                            .font(body_style())
                            .color(c(p.text_dim))
                            .grow(1.0),
                    )
                    .on_press(|st: &mut crate::State| st.new_page()),
            )
        },
        el().key("rule").w_full().h(1.0).fill(c(p.line)),
        section_row(
            "layers-h",
            "Layers",
            Some(&ui::icon::LAYERS),
            Some(!folded.contains(&crate::Section::Layers)),
            None,
            p,
        )
        .on_press(|st: &mut crate::State| st.toggle_section(crate::Section::Layers)),
        if folded.contains(&crate::Section::Layers) {
            col().key("layers-folded")
        } else {
            layers
        },
    ]
}
