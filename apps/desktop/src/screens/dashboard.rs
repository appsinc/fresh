//! Dashboard screens. All of them are the rail plus a content column, which is
//! why `0013-v1-screens.md` describes them as differences from D-06.

use rune::{El, col, el, row, text};
use ui::c;
use ui::chrome::{rail, section_header, tab, tab_bar};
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

pub(crate) fn card(key: impl Into<String>, name: &str, meta: &str, accent: bool, p: Palette) -> El {
    // Artwork does not follow the app theme — a thumbnail is the user's design.
    let ink = |r: u8, g: u8, b: u8| rune::Color::srgba_u8(r, g, b, 255);
    let thumb = ui::chrome::artwork_plate("th", p)
        .w_full()
        .h(104.0)
        .gap(space::S3)
        .padding(space::S5)
        .child(
            el().key("b1")
                .size(70.0, 8.0)
                .radius(3.0)
                .fill(ink(0x2A, 0x2A, 0x2E)),
        )
        .child(
            el().key("b2")
                .size(44.0, 6.0)
                .radius(3.0)
                .fill(ink(0x23, 0x23, 0x27)),
        )
        .child(el().key("b3").size(96.0, 36.0).radius(4.0).fill(if accent {
            ink(0x1C, 0x3A, 0x66)
        } else {
            ink(0x1E, 0x1E, 0x21)
        }));

    col()
        .key(key.into())
        .w(184.0)
        .gap(space::S3)
        .padding(space::S4)
        .radius(radius::CARD)
        .fill(c(p.panel))
        .border(1.0, c(p.line))
        .child(thumb)
        .child(text(name.to_owned()).font(ui_style()).color(c(p.text)))
        .child(
            text(meta.to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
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
        .child(tab_bar(p, vec![tab("t0", "Dashboard", true, p)]))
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
