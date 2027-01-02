//! The file list itself: the grid, the table, and what is shown when there
//! is nothing in either.
//!
//! Split out of `home.rs` when that file passed the 800-line cap. Nothing
//! here changed in the move — `home` still decides *which* of these to draw
//! and owns everything around them.

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{Emphasis, body_style, button, label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::manage::{Shelf, Sort};
use crate::screens::dashboard;
use crate::{State, api};

/// The files, as cards that open.
pub(crate) fn grid(s: &State, files: &[&api::FileRow], p: Palette) -> El {
    let mut grid = row().key("grid").w_full().gap(space::S6).flex_wrap();
    for (i, file) in files.iter().enumerate() {
        let id = file.id.clone();
        let chosen = s.selection.as_deref() == Some(file.id.as_str());
        // **Selection is chrome, and goes on the card — never in the thumbnail.**
        // `card`'s fourth argument tints a block *inside* the artwork plate; it
        // is there to vary the fixtures, and using it for selection drew the
        // app's state into the user's drawing, which is the one place it must
        // never appear (`0013-design-conventions.md`).
        // The artboard's caption is when, not where: "Edited 2 hours ago".
        let caption = if file.updated_at == 0 {
            "New file".to_owned()
        } else {
            format!("Edited {}", edited(file.updated_at, s.now))
        };
        let mut cell = dashboard::card(format!("f{i}"), &file.name, &caption, false, p);
        if chosen {
            cell = cell.border(1.0, c(p.accent));
        }
        let menu_id = file.id.clone();
        let open_id = file.id.clone();
        grid = grid.child(
            // **Single press chooses, double press opens.** A card could be
            // selected and never opened: the grid had no path into a file at
            // all, so the only way in was the tab, and a double click on the
            // thing you want to open did nothing. Selection stays on the
            // single press because D-06b's selection bar depends on it.
            cell.on_press(move |st: &mut State| st.choose(&id))
                .on_double_press(move |st: &mut State| {
                    if let Some(file) = st.file_by_id(&open_id) {
                        st.activate(&file);
                    }
                })
                .on_secondary_press(move |st: &mut State, at, _| {
                    st.open_context(crate::menus::row_menu(
                        st,
                        &menu_id,
                        crate::menus::at(at.x, at.y),
                    ));
                }),
        );
    }
    grid
}

/// **D-07** — the same files as a table, ported from the artboard.
///
/// Four lanes at the widths the design gives them: `Name` 420, `Edited` 180,
/// `Shared with` filling, and a 14px trailing cell for the row menu. Rows are
/// 44 high with a `line` rule under each and a `line-strong` rule under the
/// head. Those numbers are the artboard's, read with `get_jsx`.
pub(crate) fn table(s: &State, files: &[&api::FileRow], p: Palette) -> El {
    let head = row()
        .key("th")
        .w_full()
        .h(34.0)
        .center_y()
        .gap(space::S6)
        .px(space::S6)
        .child(sort_header("h-name", "Name", Sort::Name, NAME_LANE, s, p))
        .child(sort_header(
            "h-edited",
            "Edited",
            Sort::Edited,
            EDITED_LANE,
            s,
            p,
        ))
        .child(
            text("Shared with".to_owned())
                .font(label_style())
                .color(c(p.text_faint))
                .grow(1.0),
        )
        .child(el().key("h-menu").w(14.0));

    let mut rows = col()
        .key("rows")
        .w_full()
        .child(head)
        .child(el().key("head-rule").w_full().h(1.0).fill(c(p.line_strong)));

    for (i, file) in files.iter().enumerate() {
        let id = file.id.clone();
        let chosen = s.selection.as_deref() == Some(file.id.as_str());
        let open = (*file).clone();
        let menu_id = file.id.clone();
        rows = rows
            .child(
                row()
                    .key(format!("r{i}"))
                    .w_full()
                    .h(44.0)
                    .center_y()
                    .gap(space::S6)
                    .px(space::S6)
                    .fill(if chosen { c(p.raised) } else { ui::clear() })
                    .child(
                        row()
                            .key("n")
                            .center_y()
                            .gap(10.0)
                            .w(NAME_LANE)
                            .child(rune::icon(&ui::icon::FRAME, 14.0).color(c(p.text_dim)))
                            .child(text(file.name.clone()).font(ui_style()).color(c(p.text))),
                    )
                    .child(
                        text(edited(file.updated_at, s.now))
                            .font(body_style())
                            .color(c(p.text_faint))
                            .w(EDITED_LANE),
                    )
                    .child(shared_with(s, p))
                    // **The same menu the right-click opens.** It used to
                    // select the row and nothing else, which is a control
                    // shaped like a menu that is not one — the dead control
                    // D-088 forbids, wearing the most suggestive glyph we
                    // have.
                    .child(
                        row()
                            .key(format!("more-{}", file.id))
                            .role("button")
                            .label("Actions")
                            .focusable(true)
                            .center()
                            .size(22.0, 22.0)
                            .radius(radius::CONTROL)
                            .child(rune::icon(&ui::icon::MORE, 14.0).color(c(p.text_faint)))
                            .on_press(move |st: &mut State| {
                                let where_ = crate::manage::At::Beside(format!("more-{id}"));
                                st.open_context(crate::menus::row_menu(st, &id, where_));
                            }),
                    )
                    .on_press(move |st: &mut State| st.activate(&open))
                    .on_secondary_press(move |st: &mut State, at, _| {
                        st.open_context(crate::menus::row_menu(
                            st,
                            &menu_id,
                            crate::menus::at(at.x, at.y),
                        ));
                    }),
            )
            .child(el().key(format!("rule{i}")).w_full().h(1.0).fill(c(p.line)));
    }
    rows
}

/// One column head, which is also the control that orders by it.
///
/// The sorted column is lit and carries the chevron; the other is `text_faint`
/// and carries nothing. That is the artboard's treatment of `Edited`, now
/// applied to whichever column is doing the sorting — the chevron was drawn
/// and dead until this.
fn sort_header(key: &str, label: &str, column: Sort, width: f32, s: &State, p: Palette) -> El {
    let on = s.sort == column;
    let mut head = row().key(key).center_y().gap(5.0).w(width).child(
        text(label.to_owned())
            .font(label_style())
            .color(c(if on { p.text } else { p.text_faint })),
    );
    if on {
        // The chevron points the way the values run: down for newest-first and
        // Z-to-A, up for the reverse.
        let glyph = if s.sort_desc {
            &ui::icon::CHEVRON
        } else {
            &ui::icon::CHEVRON_UP
        };
        head = head.child(rune::icon(glyph, 9.0).color(c(p.text)));
    }
    head.on_press(move |st: &mut State| st.sort_by(column))
}

/// Who can see this file: everyone in the workspace.
///
/// **Not an approximation.** A file owned by a workspace is readable by every
/// member of it, so the people who can see this row are exactly that list. A
/// per-file ACL would be a different product, and inventing one here to fill
/// the lane would be a drawing of collaborators who do not exist.
///
/// Overlapped by a third with a ring in the page ground, as the artboard draws
/// them, and capped at three with a `+n` — four avatars in this lane is a
/// smear rather than information.
fn shared_with(s: &State, p: Palette) -> El {
    let mut lane = row().key("shared").center_y().grow(1.0);
    for (i, member) in s.members.iter().take(3).enumerate() {
        lane = lane.child(
            row()
                .key(format!("sh{i}"))
                .center()
                .size(22.0, 22.0)
                .radius(radius::PILL)
                // **A presence hue, not a neutral.** `raised` is `#FFFFFF` in
                // the light theme and so is the page, so neutral avatars were
                // invisible there — two initials floating with no circle. The
                // chrome went neutral; a collaborator's identity did not
                // (D-090 names presence as one of the things it leaves alone).
                .fill(c(ui::presence::hue(ui::presence::seat(&member.name))))
                // **Adjacent, not overlapped.** The artboard's row has no gap
                // and no negative margin; the 1.5px ring in the page ground is
                // what separates them. An overlap I invented clipped the first
                // set of initials behind the second.
                .border(1.5, c(p.bg))
                .child(
                    text(dashboard::initials(&member.name))
                        .font(ui::control::micro_style())
                        .color(c(ui::presence::INK)),
                ),
        );
    }
    if s.members.len() > 3 {
        lane = lane.child(
            text(format!("+{}", s.members.len() - 3))
                .font(label_style())
                .color(c(p.text_faint))
                .ml(space::S3),
        );
    }
    lane
}

/// The `Name` lane, from the artboard.
const NAME_LANE: f32 = 420.0;
/// The `Edited` lane, likewise.
const EDITED_LANE: f32 = 180.0;

/// `2 hours ago`, from two Unix timestamps.
///
/// Written here rather than taken from a crate because `apps/desktop` carries
/// no date dependency and this is the only place that needs one. It rounds
/// down and stops at weeks: a design file edited four months ago does not need
/// to know it was seventeen weeks.
fn edited(updated_at: u64, now: u64) -> String {
    if updated_at == 0 {
        // A server too old to send a time. The word, not a dash the reader
        // has to interpret (AGENTS.md, Writing).
        return "Never".to_owned();
    }
    let seconds = now.saturating_sub(updated_at);
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match seconds {
        0..=59 => "just now".to_owned(),
        60..=3_599 => plural(seconds / 60, "minute"),
        3_600..=86_399 => plural(seconds / 3_600, "hour"),
        86_400..=172_799 => "yesterday".to_owned(),
        172_800..=604_799 => plural(seconds / 86_400, "day"),
        _ => plural(seconds / 604_800, "week"),
    }
}

/// **D-13**, and it says *which* nothing.
///
/// An empty project, an empty trash and a search that found nothing are three
/// situations, and one message for all three explains none of them.
pub(crate) fn empty(s: &State, p: Palette) -> El {
    let (title, body) = match (s.shelf, s.found.as_ref()) {
        (Shelf::Archive, _) => (
            "Nothing in the archive",
            "Files you delete land here, and can be restored.",
        ),
        (_, Some(_)) => (
            "No files match",
            "Try part of a name. Search looks across the whole workspace.",
        ),
        _ => (
            "Nothing here yet",
            "Start a new file. Everything in it is saved as JSX.",
        ),
    };

    let mut panel = col()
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
        .child(text(title.to_owned()).font(title_style()).color(c(p.text)))
        .child(
            text(body.to_owned())
                .font(body_style())
                .color(c(p.text_faint)),
        );

    if s.shelf == Shelf::Files && s.found.is_none() {
        panel = panel.child(
            button("new2", "New file", Emphasis::Primary, p)
                .on_press(|st: &mut State| st.new_file()),
        );
    }
    panel
}
