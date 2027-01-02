//! Dashboard screens. All of them are the rail plus a content column, which is
//! why `0013-v1-screens.md` describes them as differences from D-06.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{TabKind, rail, section_header, tab, tab_bar};
use ui::control::{Emphasis, body_style, button, label_style, title_style, tree_row, ui_style};
use ui::tokens::{Palette, radius, space};

const FILES: &[(&str, &str)] = &[
    ("Checkout flow", "Edited 2 hours ago"),
    ("Design system", "Edited 5 hours ago"),
    ("Marketing site", "Edited yesterday"),
    ("Mobile onboarding", "Edited 3 days ago"),
    ("Admin dashboard", "Edited 12 days ago"),
    ("Pricing page", "Edited 22 days ago"),
];

/// The rail, with the person and the workspace it is actually for.
///
/// The names are parameters because the live dashboard draws this with what
/// `/me` returned and the gallery draws it with the artboard's sample. One
/// rail, two sets of words — a second copy would be the fork that drifts the
/// first time the design changes.
pub(crate) fn side_for(p: Palette, active: &str, person: &str, workspace: &str) -> El {
    let item = |k: &'static str, label: &'static str| tree_row(k, label, 0, label == active, p);
    rail_for(
        p,
        person,
        workspace,
        col()
            .key("nav2")
            .w_full()
            .px(space::S3)
            .gap(1.0)
            .child(item("n2", "Files"))
            .child(item("n3", "Archive"))
            .child(item("n4", "Settings")),
    )
}

/// The rail, with whatever belongs under the workspace's name.
///
/// The live dashboard puts the person's projects there and the gallery puts
/// the artboard's sample sections. Everything above — the account chip, the
/// nav, the rule — is the same rail in both, which is the point of it being
/// one function.
pub(crate) fn rail_for(p: Palette, person: &str, workspace: &str, under: El) -> El {
    let item = |k: &'static str, label: &'static str| tree_row(k, label, 0, false, p);
    rail(
        p,
        vec![
            row()
                .key("acct")
                .w_full()
                .h(36.0)
                .center_y()
                .gap(space::S4)
                .px(space::S5)
                .child(
                    row()
                        .key("av")
                        .center()
                        .size(24.0, 24.0)
                        .radius(12.0)
                        .fill(c(p.accent))
                        .child(
                            text(initials(person))
                                .font(label_style())
                                .color(c(p.on_accent)),
                        ),
                )
                .child(text(person.to_owned()).font(body_style()).color(c(p.text))),
            col()
                .key("nav")
                .w_full()
                .px(space::S3)
                .gap(1.0)
                .child(item("n0", "Recents"))
                .child(item("n1", "Learn")),
            el().key("rule").w_full().h(1.0).fill(c(p.line)),
            section_header("team-h", workspace, p),
            under,
        ],
    )
}

pub(crate) fn header(p: Palette, title: &str) -> El {
    row()
        .key("hdr")
        .w_full()
        .h(56.0)
        .center_y()
        .gap(space::S5)
        .px(space::S8)
        .child(text(title.to_owned()).font(title_style()).color(c(p.text)))
        .child(row().key("sp").grow(1.0))
        .child(
            button("import", "Import", Emphasis::Secondary, p)
                .on_press(|st: &mut crate::State| st.open_import()),
        )
        .child(button("new", "New file", Emphasis::Primary, p))
}

/// One or two letters for the avatar, from whatever the provider gave us.
pub(crate) fn initials(person: &str) -> String {
    let mut words = person.split_whitespace();
    match (words.next(), words.next()) {
        (Some(a), Some(b)) => format!(
            "{}{}",
            a.chars().next().unwrap_or('?'),
            b.chars().next().unwrap_or('?')
        )
        .to_uppercase(),
        (Some(a), None) => a.chars().take(2).collect::<String>().to_uppercase(),
        _ => "?".to_owned(),
    }
}

/// How wide a file card is, and the lane the grid wraps on.
pub(crate) const CARD: f32 = 268.0;

/// A file, as a card.
///
/// # Why the name is above the thumbnail
///
/// It was below, which is how a photo grid is laid out — and a file browser
/// is not a photo grid. You scan these by **name**, and a name that sits
/// under its picture makes every row read bottom-up: picture, name, picture,
/// name. Title first puts the thing you are looking for on a straight line
/// down the left of the grid.
///
/// # And why there is no border
///
/// A 1px line around every card, times twenty cards, is a lot of lines. The
/// plate is a soft fill instead: it separates from the page without drawing
/// a box, which is the difference between a surface and a container.
pub(crate) fn card(
    key: impl Into<String>,
    name: &str,
    meta: &str,
    _accent: bool,
    p: Palette,
) -> El {
    col()
        .key(key.into())
        .w(CARD)
        .gap(space::S5)
        .padding(space::S5)
        .radius(radius::PANEL)
        .fill(c(p.panel))
        .child(
            col()
                .key("t")
                .w_full()
                .gap(space::S1)
                .px(space::S1)
                .child(text(name.to_owned()).font(ui_style()).color(c(p.text)))
                .child(
                    text(meta.to_owned())
                        .font(label_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(preview(p))
}

/// Where a file's preview will go.
///
/// **Empty, and deliberately so.** It used to draw three grey bars on every
/// card, which made every file in the workspace look like it contained the
/// same wireframe — a picture of a document nobody had made. We do not render
/// previews yet, and a card that admits it is better than twenty identical
/// lies. When there is a real render it goes here.
///
/// It is also the one part of a card that follows the theme. The artwork ink
/// in `ui::chrome` is for a canvas showing the user's drawing, where not
/// following the theme is the point; an empty slot is not artwork, and a
/// near-black rectangle on a white page reads as a hole.
fn preview(p: Palette) -> El {
    el().key("th")
        .w_full()
        .h(148.0)
        .radius(radius::CARD)
        .fill(c(p.well))
}

/// A project, as a card in the file area.
///
/// Short and wide rather than square: a folder has no thumbnail to show, and
/// a square one would claim as much of the grid as a file that does.
pub(crate) fn folder_card(key: impl Into<String>, name: &str, p: Palette) -> El {
    row()
        .key(key.into())
        .w(CARD)
        .h(48.0)
        .center_y()
        .gap(space::S5)
        .px(space::S5)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .child(
            row()
                .key("ic")
                .center()
                .size(16.0, 16.0)
                .child(rune::icon(&ui::icon::FOLDER, 16.0).color(c(p.text_dim))),
        )
        .child(
            text(name.to_owned())
                .font(ui_style())
                .color(c(p.text))
                .grow(1.0),
        )
}

pub(crate) fn frame(p: Palette, content: El, active: &str) -> El {
    frame_for(p, content, active, "Puru Dahal", "PURU'S WORKSPACE")
}

/// The dashboard's chrome, around whatever content it was given.
pub(crate) fn frame_for(
    p: Palette,
    content: El,
    active: &str,
    person: &str,
    workspace: &str,
) -> El {
    col()
        .key("dash")
        .w_full()
        .h_full()
        .fill(c(p.bg))
        .child(tab_bar(
            p,
            vec![tab("t0", "Dashboard", TabKind::Dashboard, true, p)],
        ))
        .child(
            row()
                .key("body")
                .w_full()
                .grow(1.0)
                .child(side_for(p, active, person, workspace))
                .child(content),
        )
}

/// **D-06** — the card grid.
pub(super) fn recents(p: Palette) -> El {
    // Width-capped so `wrap` has something to wrap against; without a bound the
    // row runs off the edge and the last card is clipped.
    let mut grid = row()
        .key("grid")
        .w(620.0)
        .gap(space::S6)
        .flex_wrap()
        .padding(space::S8);
    for (i, (name, meta)) in FILES.iter().enumerate() {
        grid = grid.child(card(format!("c{i}"), name, meta, i % 3 == 0, p));
    }
    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Recents"))
            .child(grid),
        "Recents",
    )
}

/// **D-07** — the same data as a table.
pub(super) fn list_view(p: Palette) -> El {
    let head = row()
        .key("th")
        .w_full()
        .h(30.0)
        .center_y()
        .gap(space::S6)
        .px(space::S8)
        .child(
            text("Name")
                .font(label_style())
                .color(c(p.text_faint))
                .w(240.0),
        )
        .child(text("Edited").font(label_style()).color(c(p.text_faint)));

    let mut rows = col().key("rows").w_full();
    for (i, (name, meta)) in FILES.iter().enumerate() {
        rows = rows.child(
            row()
                .key(Box::leak(format!("r{i}").into_boxed_str()))
                .w_full()
                .h(40.0)
                .center_y()
                .gap(space::S6)
                .px(space::S8)
                .fill(if i % 2 == 1 { c(p.panel) } else { ui::clear() })
                .child(
                    row()
                        .key("n")
                        .center_y()
                        .gap(space::S4)
                        .w(240.0)
                        .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
                        .child(text(*name).font(body_style()).color(c(p.text))),
                )
                .child(text(*meta).font(body_style()).color(c(p.text_faint))),
        );
    }

    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Recents"))
            .child(head)
            .child(rows),
        "Recents",
    )
}

/// **D-13** — empty. No import affordance: D-037 dropped it.
pub(super) fn empty(p: Palette) -> El {
    let body = col()
        .key("empty")
        .w_full()
        .grow(1.0)
        .center()
        .gap(space::S5)
        .child(
            row()
                .key("ic")
                .center()
                .size(56.0, 56.0)
                .radius(radius::PANEL)
                .fill(c(p.well))
                .child(rune::icon(&ui::icon::FRAME, 26.0).color(c(p.text_faint))),
        )
        .child(
            text("Nothing here yet")
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("Start a new file. Everything you make is saved as JSX on this Mac.")
                .font(body_style())
                .color(c(p.text_faint)),
        )
        .child(button("new2", "New file", Emphasis::Primary, p));

    frame(
        p,
        col()
            .key("content")
            .grow(1.0)
            .child(header(p, "Files"))
            .child(body),
        "Files",
    )
}
