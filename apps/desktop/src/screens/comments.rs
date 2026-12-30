//! D-49 / D-50 — the comment pins, the thread popover, and the sidebar,
//! copied from the Paper artboards.
//!
//! One divergence, recorded: the artboard's pin is a teardrop (three round
//! corners, one squared). Rune's radius is uniform and there is no clip
//! builder (the trap table), so the pin ships as a circle until there is.

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::control::{micro_style, status_style, tab_label_style, ui_style};
use ui::tokens::{Palette, fixed, leading, radius, space, text as size};

use crate::comments::{Filter, Thread, ago};

/// Every visible thread's pin, placed over the canvas in window points.
#[must_use]
pub(crate) fn pins(s: &crate::State, p: Palette) -> Vec<El> {
    if !s.live || s.place != crate::Place::Editor || s.comments.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for thread in s.threads(Filter::All) {
        let Some((x, y)) = s.pin_at(&thread) else {
            continue;
        };
        let root = thread.root.id.clone();
        out.push(
            pin_badge(
                &format!("pin-{}", thread.root.id),
                thread.number,
                thread.root.resolved,
                26.0,
                p,
            )
            .on_press(move |st: &mut crate::State| st.show_thread(&root))
            .pin(Some(x - 13.0), Some(y - 13.0), None, None),
        );
    }
    out
}

/// The numbered amber badge, at either of the artboard's two sizes.
fn pin_badge(key: &str, number: usize, resolved: bool, diameter: f32, p: Palette) -> El {
    let badge = row()
        .key(key)
        .role("button")
        .label("Comment thread")
        .focusable(true)
        .center()
        .size(diameter, diameter)
        .radius(diameter / 2.0)
        .fill(c(if resolved {
            p.text_faint
        } else {
            fixed::COMMENT
        }))
        .border(2.0, c(p.canvas))
        .child(
            text(number.to_string())
                .font(micro_style())
                .color(c(ui::presence::INK)),
        );
    if resolved { badge.opacity(0.55) } else { badge }
}

/// D-49's popover: the open thread, or the composer for a new one.
#[must_use]
pub(crate) fn thread_popover(s: &crate::State, p: Palette) -> Option<El> {
    if !s.live || s.place != crate::Place::Editor {
        return None;
    }
    let now = s.now;
    if let Some(root) = s.open_thread.as_ref() {
        let thread = s.thread(root)?;
        let mut body = col().key("cmt-body").w_full().padding(14.0).gap(15.0);
        body = body.child(comment_row("c-root", thread.root, now, p));
        for (index, reply) in thread.replies.iter().enumerate() {
            body = body.child(comment_row(&format!("c-{index}"), reply, now, p));
        }
        let resolve_id = thread.root.id.clone();
        let header = row()
            .key("cmt-head")
            .w_full()
            .center_y()
            .pl(14.0)
            .pr(11.0)
            .py(11.0)
            .gap(space::S4)
            .child(
                text(format!("Thread {}", thread.number))
                    .font(tab_label_style())
                    .color(c(p.text)),
            )
            .child(status_chip(thread.root.resolved, p))
            .child(el().key("sp").grow(1.0))
            .child(
                row()
                    .key("cmt-close")
                    .role("button")
                    .label("Close")
                    .focusable(true)
                    .center()
                    .size(20.0, 20.0)
                    .on_press(|st: &mut crate::State| {
                        st.open_thread = None;
                        st.edits += 1;
                    })
                    .child(icon(&ui::icon::CLOSE, 12.0).color(c(p.text_faint))),
            );
        let footer = row()
            .key("cmt-foot")
            .w_full()
            .center_y()
            .pl(14.0)
            .pr(11.0)
            .py(10.0)
            .gap(9.0)
            .fill(c(p.panel))
            .child(my_avatar(s, p))
            .child(composer(s, "Reply\u{2026}", p))
            .children((!thread.root.resolved).then(|| {
                row()
                    .key("cmt-resolve")
                    .role("button")
                    .label("Resolve")
                    .focusable(true)
                    .center()
                    .h(24.0)
                    .px(10.0)
                    .radius(radius::CONTROL)
                    .border(1.0, c(p.line_strong))
                    .on_press(move |st: &mut crate::State| st.resolve_thread(&resolve_id))
                    .child(text("Resolve").font(micro_style()).color(c(p.text)))
            }));
        return Some(shell(
            p,
            header,
            Some(body),
            footer,
            anchor(s, Some(&thread)),
        ));
    }

    if s.composing.is_some() {
        let header = row()
            .key("cmt-head")
            .w_full()
            .center_y()
            .pl(14.0)
            .pr(11.0)
            .py(11.0)
            .child(
                text("New comment")
                    .font(tab_label_style())
                    .color(c(p.text))
                    .grow(1.0),
            )
            .child(
                row()
                    .key("cmt-close")
                    .role("button")
                    .label("Close")
                    .focusable(true)
                    .center()
                    .size(20.0, 20.0)
                    .on_press(|st: &mut crate::State| {
                        st.composing = None;
                        st.edits += 1;
                    })
                    .child(icon(&ui::icon::CLOSE, 12.0).color(c(p.text_faint))),
            );
        let footer = row()
            .key("cmt-foot")
            .w_full()
            .center_y()
            .pl(14.0)
            .pr(11.0)
            .py(10.0)
            .gap(9.0)
            .fill(c(p.panel))
            .child(my_avatar(s, p))
            .child(composer(s, "Say something\u{2026}", p))
            .child(
                row()
                    .key("cmt-post")
                    .role("button")
                    .label("Comment")
                    .focusable(true)
                    .center()
                    .h(24.0)
                    .px(10.0)
                    .radius(radius::CONTROL)
                    .fill(c(p.accent))
                    .on_press(|st: &mut crate::State| st.post_comment())
                    .child(text("Comment").font(micro_style()).color(c(p.on_accent))),
            );
        return Some(shell(p, header, None, footer, anchor(s, None)));
    }
    None
}

/// Where the popover hangs: under its pin, or under the selection for a
/// thread still being written, or centred when neither is on screen.
fn anchor(s: &crate::State, thread: Option<&Thread<'_>>) -> Option<(f32, f32)> {
    let at = match thread {
        Some(thread) => s.pin_at(thread),
        None => None,
    };
    at.map(|(x, y)| (x + 12.0, y + 34.0))
}

/// The popover's card: header, the thread, the composer.
fn shell(p: Palette, header: El, body: Option<El>, footer: El, at: Option<(f32, f32)>) -> El {
    let mut card = col()
        .key("cmt-pop")
        .w(320.0)
        .radius(radius::PANEL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::PANEL)
        .box_shadows_slice(&[rune::Shadow::core_animation(
            0.0,
            18.0,
            44.0,
            rune::Color::srgba_u8(0, 0, 0, 128),
        )])
        .child(header)
        .child(el().key("r1").w_full().h(1.0).fill(c(p.line)));
    if let Some(body) = body {
        card = card.child(body);
    }
    card = card
        .child(el().key("r2").w_full().h(1.0).fill(c(p.line)))
        .child(footer);
    match at {
        Some((x, y)) => card.pin(Some(x), Some(y), None, None),
        // No pin on screen: the centre of the window, the way a modal sits.
        None => rune::col()
            .key("cmt-pop-center")
            .w_full()
            .h_full()
            .center()
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    }
}

/// One comment: avatar, name, age, the agent's chip, the body.
fn comment_row(key: &str, comment: &crate::api::CommentRow, now: u64, p: Palette) -> El {
    let mut meta = row().key("meta").center_y().gap(7.0).child(
        text(comment.author.clone())
            .font(tab_label_style())
            .color(c(p.text)),
    );
    if comment.via_agent {
        meta = meta.child(
            row()
                .key("via")
                .center()
                .h(15.0)
                .px(5.0)
                .radius(3.0)
                .fill(c(fixed::AGENT_DIM))
                .child(text("via MCP").font(micro_style()).color(c(p.agent))),
        );
    }
    meta = meta.child(
        text(ago(comment.created_at, now))
            .font(micro_regular())
            .color(c(p.text_faint)),
    );
    row()
        .key(key)
        .w_full()
        .gap(9.0)
        .child(avatar_for(comment, 22.0, p))
        .child(
            col().key("txt").gap(space::S2).grow(1.0).child(meta).child(
                text(comment.body.clone())
                    .font(body_lh18())
                    .color(c(p.text_dim))
                    .wrap(),
            ),
        )
}

/// D-50: the sidebar that takes the inspector's slot while comments are up.
#[must_use]
pub(crate) fn sidebar(s: &crate::State, p: Palette) -> El {
    let threads = s.threads(s.comment_filter);
    let now = s.now;

    let seg = |key: &'static str, filter: Filter, current: Filter| {
        let on = filter == current;
        row()
            .key(key)
            .center()
            .h(24.0)
            .px(10.0)
            .radius(radius::CONTROL)
            .fill(if on { c(p.raised) } else { ui::clear() })
            .child(
                text(filter.label().to_owned())
                    .font(tab_label_style())
                    .color(c(if on { p.text } else { p.text_faint })),
            )
            .on_press(move |st: &mut crate::State| {
                st.comment_filter = filter;
                st.edits += 1;
            })
    };

    let mut list = col()
        .key("cmt-list")
        .w_full()
        .px(10.0)
        .pb(space::S5)
        .gap(space::S4);
    if threads.is_empty() {
        list = list.child(
            text(match s.comment_filter {
                Filter::Open => "No open threads. Press C and click anything to start one.",
                Filter::Resolved => "Nothing resolved yet.",
                Filter::All => "No comments yet. Press C and click anything to start one.",
            })
            .font(status_style())
            .color(c(p.text_faint))
            .wrap(),
        );
    }
    for thread in &threads {
        list = list.child(thread_card(s, thread, now, p));
    }

    col()
        .key("comments-panel")
        .w(ui::tokens::container::INSPECTOR)
        .h_full()
        .fill(c(p.panel))
        .child(
            row()
                .key("cmt-top")
                .w_full()
                .h(40.0)
                .center_y()
                .pl(space::S5)
                .pr(10.0)
                .child(text("Comments").font(ui_style()).color(c(p.text)).grow(1.0))
                .child(
                    row()
                        .key("cmt-x")
                        .role("button")
                        .label("Close")
                        .focusable(true)
                        .center()
                        .size(22.0, 22.0)
                        .on_press(|st: &mut crate::State| st.close_comments())
                        .child(icon(&ui::icon::CLOSE, 14.0).color(c(p.text_faint))),
                ),
        )
        .child(el().key("r").w_full().h(1.0).fill(c(p.line)))
        .child(
            row()
                .key("cmt-filters")
                .w_full()
                .center_y()
                .pl(9.0)
                .pr(10.0)
                .py(9.0)
                .gap(space::S1)
                .child(seg("f-open", Filter::Open, s.comment_filter))
                .child(seg("f-res", Filter::Resolved, s.comment_filter))
                .child(seg("f-all", Filter::All, s.comment_filter))
                .child(el().key("sp").grow(1.0))
                // One order exists (newest conversations float by number),
                // so the artboard's sort control waits dimmed beside it.
                .child(ui::chrome::unbuilt(
                    row()
                        .key("cmt-sort")
                        .center_y()
                        .gap(space::S2)
                        .child(text("Newest").font(micro_regular()).color(c(p.text_faint)))
                        .child(icon(&ui::icon::CHEVRON, 9.0).color(c(p.text_faint))),
                )),
        )
        .child(
            col()
                .key("cmt-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .child(list),
        )
}

/// One sidebar card: plate, pin, author, age, body, participants, count.
fn thread_card(s: &crate::State, thread: &Thread<'_>, now: u64, p: Palette) -> El {
    let active = s.open_thread.as_deref() == Some(thread.root.id.as_str());
    let root_id = thread.root.id.clone();
    let replies = thread.replies.len();
    let faded = thread.root.resolved;

    // The artboard's participant stack: root author first, then repliers,
    // each drawn once.
    let mut seen: Vec<&str> = Vec::new();
    let mut stack = row().key("people").center_y();
    for comment in std::iter::once(&thread.root).chain(thread.replies.iter()) {
        if seen.contains(&comment.author.as_str()) {
            continue;
        }
        seen.push(&comment.author);
        stack = stack.child(avatar_for(comment, 18.0, p).key(format!("pp-{}", seen.len())));
    }

    let tail = if faded {
        format!(
            "{replies} {} \u{b7} resolved",
            if replies == 1 { "reply" } else { "replies" }
        )
    } else {
        format!(
            "{replies} {}",
            if replies == 1 { "reply" } else { "replies" }
        )
    };

    col()
        .key(format!("th-{}", thread.root.id))
        .w_full()
        .padding(11.0)
        .gap(10.0)
        .radius(radius::CARD)
        .fill(if active { c(p.raised) } else { c(p.panel) })
        .border(1.0, if active { c(fixed::COMMENT) } else { c(p.line) })
        .on_press(move |st: &mut crate::State| st.show_thread(&root_id))
        .child(
            row()
                .key("top")
                .w_full()
                .gap(10.0)
                .child(
                    // The artboard's little plate standing for where the
                    // pin lives. Abstract on purpose: a live thumbnail is
                    // renderer work this card does not need to wait for.
                    col()
                        .key("plate")
                        .size(54.0, 40.0)
                        .padding(space::S3)
                        .gap(3.0)
                        .radius(4.0)
                        .fill(rune::Color::srgba_u8(0x16, 0x16, 0x18, 255))
                        .border(1.0, c(p.line))
                        .child(
                            el().key("a")
                                .w(32.0)
                                .h(4.0)
                                .radius(2.0)
                                .fill(rune::Color::srgba_u8(0x2E, 0x2E, 0x33, 255)),
                        )
                        .child(
                            el().key("b")
                                .w_full()
                                .grow(1.0)
                                .radius(2.0)
                                .fill(rune::Color::srgba_u8(0x1C, 0x3A, 0x66, 255)),
                        ),
                )
                .child(
                    col()
                        .key("txt")
                        .gap(3.0)
                        .grow(1.0)
                        .child(
                            row()
                                .key("meta")
                                .center_y()
                                .gap(space::S3)
                                .child(pin_badge("pin", thread.number, faded, 16.0, p))
                                .child(
                                    text(thread.root.author.clone())
                                        .font(tab_label_style())
                                        .color(c(p.text)),
                                )
                                .child(
                                    text(ago(thread.root.created_at, now))
                                        .font(micro_regular())
                                        .color(c(p.text_faint)),
                                ),
                        )
                        .child(
                            text(thread.root.body.clone())
                                .font(label_lh17())
                                .color(c(if faded { p.text_faint } else { p.text_dim }))
                                .wrap(),
                        ),
                ),
        )
        .child(
            row()
                .key("foot")
                .w_full()
                .center_y()
                .child(stack.grow(1.0))
                .child(text(tail).font(micro_regular()).color(c(p.text_faint))),
        )
}

/// The status chip: Open in caution, Resolved in accept.
fn status_chip(resolved: bool, p: Palette) -> El {
    let (label, tone, wash) = if resolved {
        ("Resolved", p.accept, fixed::ACCEPT_DIM)
    } else {
        ("Open", p.caution, fixed::CAUTION_DIM)
    };
    row()
        .key("chip")
        .center()
        .h(17.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(wash))
        .child(text(label).font(micro_style()).color(c(tone)))
}

/// A comment author's avatar: the agent squares off in its colour, people
/// keep the presence palette by name.
fn avatar_for(comment: &crate::api::CommentRow, diameter: f32, p: Palette) -> El {
    if comment.via_agent {
        return row()
            .key("av")
            .center()
            .size(diameter, diameter)
            .radius(6.0)
            .fill(c(p.agent))
            .child(text("AG").font(micro_style()).color(c(p.on_accent)));
    }
    let tint = ui::presence::hue(ui::presence::seat(&comment.author));
    row()
        .key("av")
        .center()
        .size(diameter, diameter)
        .radius(diameter / 2.0)
        .fill(c(tint))
        .child(
            text(ui::presence::initials(&comment.author))
                .font(micro_style())
                .color(c(ui::presence::INK)),
        )
}

/// The signed-in person's avatar for the composer row.
fn my_avatar(s: &crate::State, p: Palette) -> El {
    let name = s
        .workspace
        .me
        .name
        .clone()
        .unwrap_or_else(|| "You".to_owned());
    let tint = ui::presence::hue(ui::presence::seat(&name));
    let _ = p;
    row()
        .key("me")
        .center()
        .size(22.0, 22.0)
        .radius(11.0)
        .fill(c(tint))
        .child(
            text(ui::presence::initials(&name))
                .font(micro_style())
                .color(c(ui::presence::INK)),
        )
}

/// The shared composer input; Enter posts.
fn composer(s: &crate::State, placeholder: &str, p: Palette) -> El {
    row().key("cmt-shell").grow(1.0).center_y().child(
        ui::control::input(&s.comment_field, placeholder, p)
            .grow(1.0)
            .on_edit(|st: &mut crate::State| &mut st.comment_field)
            .on_submit(|st: &mut crate::State, _tx: &mut Tx| st.post_comment()),
    )
}

/// Body text at the artboard's 18px leading.
fn body_lh18() -> rune::TextStyle {
    rune::TextStyle::new(size::BODY, 400.0).lh(leading::UI + 4.0)
}

/// Card body text at the artboard's tighter leading.
fn label_lh17() -> rune::TextStyle {
    rune::TextStyle::new(size::LABEL, 400.0).lh(leading::LABEL + 3.0)
}

/// Micro at regular weight.
fn micro_regular() -> rune::TextStyle {
    rune::TextStyle::new(size::MICRO, 400.0).lh(leading::MICRO)
}
