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
        (Some(link), _) => {
            let url = &link.url;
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
        // Who the link admits is the link itself: anyone holding it, read
        // only. Role dropdowns belong to invites, which live in Settings →
        // Team — so these are a statement, not a control.
        .child(ui::chrome::unbuilt(
            row()
                .key("sh-la")
                .w_full()
                .gap(space::S3)
                .child(field_static("sh-l1", "Anyone with the link", "", false, p))
                .child(field_static("sh-l2", "Can view", "", false, p)),
        ))
        .child(link_row)
        .children(settings_rows(s, p))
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

/// D-52's two live settings, shown once there is a link to set them on.
///
/// The password row is deliberately absent rather than dimmed: the API has
/// no password routes yet because the KDF decision belongs to the change
/// that writes the hash, and a visible control for it would promise a date.
fn settings_rows(s: &crate::State, p: Palette) -> Option<El> {
    let link = s.share_link.as_ref()?;
    let busy = s.share_patch_rx.is_some();
    let expiry = s.share_expiry.unwrap_or("Never");
    Some(
        rune::col()
            .key("sh-set")
            .w_full()
            .gap(space::S3)
            .child(
                row()
                    .key("sh-copying")
                    .w_full()
                    .h(32.0)
                    .center_y()
                    .child(
                        text("Allow copying from the page")
                            .font(ui::control::body_style())
                            .color(c(p.text))
                            .grow(1.0),
                    )
                    .child(
                        ui::control::toggle("sh-copy-t", link.allow_copy, "Allow copying", p)
                            .on_press(move |st: &mut crate::State| {
                                if !busy {
                                    st.toggle_allow_copy();
                                }
                            }),
                    ),
            )
            .child(
                row()
                    .key("sh-expiry")
                    .w_full()
                    .h(32.0)
                    .center_y()
                    .child(
                        text("Expires")
                            .font(ui::control::body_style())
                            .color(c(p.text))
                            .grow(1.0),
                    )
                    .child(
                        ui::control::num_field(
                            "sh-exp",
                            &ui::control::NumField {
                                value: expiry,
                                dropdown: true,
                                ..ui::control::NumField::default()
                            },
                            p,
                        )
                        .on_press(|_st: &mut crate::State, tx: &mut Tx| {
                            let menu = rune::PopupMenu::picker(
                                [
                                    ("never", "Never"),
                                    ("1", "In 1 hour"),
                                    ("24", "In 24 hours"),
                                    ("168", "In 7 days"),
                                ],
                                "",
                            );
                            tx.popup_menu(menu, "sh-exp", |st: &mut crate::State, picked, _| {
                                match picked {
                                    Some("never") => st.set_share_expiry(None, "Never"),
                                    Some("1") => st.set_share_expiry(Some(1), "In 1 hour"),
                                    Some("24") => st.set_share_expiry(Some(24), "In 24 hours"),
                                    Some("168") => st.set_share_expiry(Some(168), "In 7 days"),
                                    _ => {}
                                }
                            });
                        }),
                    ),
            ),
    )
}
