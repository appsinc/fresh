//! D-51 — the share modal, live.
//!
//! The static twin is `collab::share_modal`. What is real is real: the link
//! is minted by the deployed route and renders at `view.` as an actual web
//! page. What is not built yet is drawn dimmed with its reason — the invite
//! row (Settings → Team owns invites) and D-52's access dropdowns (the API
//! has no update routes for a link yet).

use rune::{El, Tx, col, row, text};
use ui::c;
use ui::chrome::section_header;
use ui::control::{Emphasis, button, field_static, label_style, title_style};
use ui::tokens::{Palette, radius, space};

/// The modal, or nothing while it is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.share_open {
        return None;
    }
    let name = s.file.as_ref().map_or("this file", |f| f.name.as_str());

    let link_row: El = match (&s.share_link, s.share_rx.is_some()) {
        (Some(url), _) => {
            let copied = s.copied.as_ref().is_some_and(|(k, _)| k == "share");
            let copy = url.clone();
            row()
                .key("sh-link")
                .w_full()
                .center_y()
                .gap(space::S3)
                .child(
                    text(url.clone())
                        .font(label_style())
                        .color(c(p.text_dim))
                        .grow(1.0)
                        .clip_soft(0.0),
                )
                .child(
                    button(
                        "sh-copy",
                        if copied { "Copied" } else { "Copy link" },
                        Emphasis::Secondary,
                        p,
                    )
                    .on_press(move |st: &mut crate::State, tx: &mut Tx| {
                        tx.copy(copy.clone());
                        st.copied = Some(("share".to_owned(), st.clock));
                        st.toast(
                            crate::toast::Tone::Accent,
                            "Link copied",
                            "Anyone with it can view this file.",
                        );
                    }),
                )
        }
        (None, true) => row().key("sh-link").w_full().child(
            text("Creating\u{2026}")
                .font(label_style())
                .color(c(p.text_faint)),
        ),
        (None, false) => row().key("sh-link").w_full().child(
            button("sh-create", "Create public link", Emphasis::Primary, p)
                .on_press(|st: &mut crate::State| st.create_share_link()),
        ),
    };

    let card = col()
        .key("share-card")
        .w(420.0)
        .padding(space::S6)
        .gap(space::S4)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .child(
            text(format!("Share {name}"))
                .font(title_style())
                .color(c(p.text)),
        )
        // Invites live in Settings → Team; a second email flow here would
        // be a different feature wearing this one's clothes.
        .child(ui::chrome::unbuilt(
            row()
                .key("sh-inv")
                .w_full()
                .gap(space::S3)
                .center_y()
                .child(field_static("sh-e", "", "Email address", false, p))
                .child(button("sh-i", "Invite", Emphasis::Primary, p)),
        ))
        .child(section_header("sh-lh", "LINK ACCESS", p))
        // D-52's dropdowns wait on API update routes for a link.
        .child(ui::chrome::unbuilt(
            row()
                .key("sh-la")
                .w_full()
                .gap(space::S3)
                .child(field_static("sh-l1", "Anyone with the link", "", false, p))
                .child(field_static("sh-l2", "Can view", "", false, p)),
        ))
        .child(link_row)
        .child(
            text("Public links render as a real web page.")
                .font(label_style())
                .color(c(p.text_faint)),
        );

    Some(
        col()
            .key("share-overlay")
            .w_full()
            .h_full()
            .center()
            .on_press(|st: &mut crate::State| st.close_share())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}
