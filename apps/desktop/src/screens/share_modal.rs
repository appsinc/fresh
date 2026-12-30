//! D-51 / D-52 — the share modal, copied from the Paper artboards.
//!
//! One card, two states, both drawn on `05 · Collaboration`: D-51 while the
//! file is invite-only, D-52 once "Anyone with the link" has minted a public
//! link. The link, its settings and the revoke are real; the invite row and
//! the role dropdowns are drawn because the artboard draws them and dimmed
//! because invites are not built (`ui::chrome::unbuilt`).

use rune::{El, Tx, col, el, icon, row, text};
use ui::c;
use ui::chrome::section_header;
use ui::control::{body_style, heading_style, label_style, micro_style, mono_style, status_style};
use ui::tokens::{Palette, radius, space};

/// The modal, or nothing while it is closed.
#[must_use]
pub(crate) fn overlay(s: &crate::State, p: Palette) -> Option<El> {
    if !s.share_open {
        return None;
    }
    let name = s.file.as_ref().map_or("this file", |f| f.name.as_str());
    let public = s.share_link.is_some() || s.share_rx.is_some();

    let mut body = col()
        .key("body")
        .w_full()
        .px(22.0)
        .py(18.0)
        .gap(if public { 14.0 } else { 18.0 });
    if public {
        body = body
            .child(section_header("sh-lh", "LINK ACCESS", p))
            .child(access_row(s, p))
            .child(settings_card(s, p))
            .children(link_well(s, p))
            .child(preview_card(name, p));
    } else {
        body = body
            .child(ui::chrome::unbuilt(invite_row(p)))
            .child(member_rows(s, p))
            .child(rule("sh-div", p))
            .child(
                col()
                    .key("sh-access-group")
                    .w_full()
                    .gap(10.0)
                    .child(section_header("sh-lh", "LINK ACCESS", p))
                    .child(access_row(s, p)),
            );
    }

    let card = col()
        .key("share-card")
        .w(560.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .clip_rounded(radius::MODAL)
        // A press on the card is not a press on the scrim.
        .on_press(|_st: &mut crate::State| {})
        .child(header(name, p))
        .child(body)
        .child(footer(s, p));

    Some(
        col()
            .key("share-overlay")
            .w_full()
            .h_full()
            .center()
            .fill(rune::Color::srgba_u8(0, 0, 0, 140))
            .on_press(|st: &mut crate::State| st.close_share())
            .child(card)
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
    )
}

/// "Share {name}" and the close glyph, over a hairline.
fn header(name: &str, p: Palette) -> El {
    row()
        .key("sh-head")
        .w_full()
        .center_y()
        .pl(22.0)
        .pr(18.0)
        .pt(19.0)
        .pb(17.0)
        .child(
            text(format!("Share {name}"))
                .font(heading_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            row()
                .key("sh-close")
                .role("button")
                .label("Close")
                .focusable(true)
                .center()
                .size(24.0, 24.0)
                .radius(radius::CONTROL)
                .on_press(|st: &mut crate::State| st.close_share())
                .child(icon(&ui::icon::CLOSE, 15.0).color(c(p.text_faint))),
        )
}

/// The email field, the role picker and the Invite button — drawn from the
/// artboard, dimmed until invites exist (Settings → Team owns them).
fn invite_row(p: Palette) -> El {
    row()
        .key("sh-inv")
        .w_full()
        .center_y()
        .gap(space::S4)
        .child(
            row()
                .key("sh-inv-email")
                .center_y()
                .grow(1.0)
                .h(32.0)
                .px(space::S5)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .border(1.0, c(p.line_strong))
                .child(
                    text("Email address")
                        .font(body_style())
                        .color(c(p.text_faint)),
                ),
        )
        .child(drop_shell("sh-inv-role", "Can edit", false, p))
        .child(
            row()
                .key("sh-inv-go")
                .center()
                .h(32.0)
                .px(14.0)
                .radius(radius::CONTROL)
                .fill(c(p.accent))
                .child(
                    text("Invite")
                        .font(ui::control::tab_label_style())
                        .color(c(p.on_accent)),
                ),
        )
}

/// Who has access: the signed-in account, as the artboard's list renders a
/// member. Teammates join this list when invites are built.
fn member_rows(s: &crate::State, p: Palette) -> El {
    let me = &s.workspace.me;
    let name = me.name.clone().unwrap_or_else(|| "You".to_owned());
    let email = me.email.clone().unwrap_or_default();
    let tint = ui::presence::hue(ui::presence::seat(&name));
    col().key("sh-members").w_full().child(
        row()
            .key("sh-me")
            .w_full()
            .center_y()
            .h(42.0)
            .gap(10.0)
            .child(
                row()
                    .key("av")
                    .center()
                    .size(26.0, 26.0)
                    .radius(radius::PILL)
                    .fill(c(tint))
                    .child(
                        text(ui::presence::initials(&name))
                            .font(micro_style())
                            .color(c(ui::presence::INK)),
                    ),
            )
            .child(
                col()
                    .key("who")
                    .gap(space::S1)
                    .grow(1.0)
                    .child(
                        text(format!("{name} (you)"))
                            .font(ui::control::tab_label_style())
                            .color(c(p.text)),
                    )
                    .child(text(email).font(status_style()).color(c(p.text_faint))),
            )
            // The sole owner's role is a fact, not a control; dimmed the way
            // every drawn-but-not-wired control is.
            .child(ui::chrome::unbuilt(
                row()
                    .key("role")
                    .center_y()
                    .gap(5.0)
                    .child(text("Owner").font(body_style()).color(c(p.text_faint)))
                    .child(icon(&ui::icon::CHEVRON, 11.0).color(c(p.text_faint))),
            )),
    )
}

/// The access dropdown and the link-wide role, side by side.
fn access_row(s: &crate::State, p: Palette) -> El {
    let public = s.share_link.is_some() || s.share_rx.is_some();
    let label = if s.share_rx.is_some() {
        "Creating\u{2026}"
    } else if public {
        "Anyone with the link"
    } else {
        "Only invited people"
    };
    row()
        .key("sh-la")
        .w_full()
        .gap(space::S4)
        .child(
            drop_shell("sh-access", label, public, p)
                .grow(1.0)
                .on_press(|_st: &mut crate::State, tx: &mut Tx| {
                    let menu = rune::PopupMenu::picker(
                        [
                            ("invited", "Only invited people"),
                            ("anyone", "Anyone with the link"),
                        ],
                        "",
                    );
                    tx.popup_menu(menu, "sh-access", |st: &mut crate::State, picked, _| {
                        match picked {
                            Some("anyone") => st.set_share_public(true),
                            Some("invited") => st.set_share_public(false),
                            _ => {}
                        }
                    });
                }),
        )
        // What a link grants is view access, always: the dropdown is drawn
        // because the artboard draws it, and dimmed because there is only
        // one answer today.
        .child(ui::chrome::unbuilt(drop_shell("sh-can", "Can view", false, p)))
}

/// D-52's settings, on the well card the artboard draws them on.
fn settings_card(s: &crate::State, p: Palette) -> El {
    let Some(link) = s.share_link.as_ref() else {
        return col().key("sh-set").w_full();
    };
    let busy = s.share_patch_rx.is_some();
    let expiry = s.share_expiry.unwrap_or("Never");
    col()
        .key("sh-set")
        .w_full()
        .px(14.0)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        // The password row from the artboard is deliberately absent rather
        // than dimmed: the API has no password routes yet because the KDF
        // decision belongs to the change that writes the hash, and a drawn
        // control for it would promise a date.
        .child(
            setting_row("sh-expiry", "Expires", p).child(
                drop_shell("sh-exp", expiry, false, p).w(132.0).on_press(
                    |_st: &mut crate::State, tx: &mut Tx| {
                        let menu = rune::PopupMenu::picker(
                            [
                                ("never", "Never"),
                                ("24", "In 24 hours"),
                                ("168", "In 7 days"),
                                ("720", "In 30 days"),
                            ],
                            "",
                        );
                        tx.popup_menu(menu, "sh-exp", |st: &mut crate::State, picked, _| {
                            match picked {
                                Some("never") => st.set_share_expiry(None, "Never"),
                                Some("24") => st.set_share_expiry(Some(24), "In 24 hours"),
                                Some("168") => st.set_share_expiry(Some(168), "In 7 days"),
                                Some("720") => st.set_share_expiry(Some(720), "In 30 days"),
                                _ => {}
                            }
                        });
                    },
                ),
            ),
        )
        .child(rule("sh-r1", p))
        .child(
            setting_row("sh-copying", "Allow copying", p).child(
                ui::control::toggle("sh-copy-t", link.allow_copy, "Allow copying", p).on_press(
                    move |st: &mut crate::State| {
                        if !busy {
                            st.toggle_allow_copy();
                        }
                    },
                ),
            ),
        )
        .child(rule("sh-r2", p))
        .child(
            setting_row("sh-comments", "Show comments", p).child(
                ui::control::toggle("sh-cmt-t", link.show_comments, "Show comments", p).on_press(
                    move |st: &mut crate::State| {
                        if !busy {
                            st.toggle_show_comments();
                        }
                    },
                ),
            ),
        )
}

/// One row of the settings card: a label, then whatever control the caller
/// appends.
fn setting_row(key: &'static str, label: &'static str, p: Palette) -> El {
    row()
        .key(key)
        .w_full()
        .center_y()
        .h(40.0)
        .gap(14.0)
        .child(text(label).font(body_style()).color(c(p.text)).grow(1.0))
}

/// The minted URL on its well, with the copy button.
fn link_well(s: &crate::State, p: Palette) -> Option<El> {
    let link = s.share_link.as_ref()?;
    let shown = link
        .url
        .strip_prefix("https://")
        .unwrap_or(&link.url)
        .to_owned();
    let copied = s.copied.as_ref().is_some_and(|(k, _)| k == "share");
    let copy = link.url.clone();
    Some(
        row()
            .key("sh-link")
            .w_full()
            .center_y()
            .h(38.0)
            .pl(space::S5)
            .pr(10.0)
            .gap(10.0)
            .radius(radius::CONTROL)
            .fill(c(p.well))
            .child(icon(&ui::icon::LINK, 14.0).color(c(p.text_dim)))
            .child(
                text(shown)
                    .font(mono_style())
                    .color(c(p.text_dim))
                    .grow(1.0)
                    .clip_soft(0.0),
            )
            .child(
                row()
                    .key("sh-copy")
                    .role("button")
                    .label("Copy link")
                    .focusable(true)
                    .center()
                    .h(26.0)
                    .px(11.0)
                    .radius(radius::CONTROL)
                    .fill(c(p.accent))
                    .child(
                        text(if copied { "Copied" } else { "Copy link" })
                            .font(label_style())
                            .color(c(p.on_accent)),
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
            ),
    )
}

/// The link-preview card: what the page will unfurl as.
fn preview_card(name: &str, p: Palette) -> El {
    let host = crate::api::view_base_url();
    let host = host.strip_prefix("https://").unwrap_or(&host).to_owned();
    col()
        .key("sh-pv")
        .w_full()
        .gap(9.0)
        .child(section_header("sh-ph", "LINK PREVIEW", p))
        .child(
            row()
                .key("sh-pv-card")
                .w_full()
                .gap(space::S5)
                .padding(11.0)
                .radius(radius::CARD)
                .fill(c(p.panel))
                .border(1.0, c(p.line))
                .child(
                    ui::chrome::artwork_plate("sh-pv-im", p)
                        .size(116.0, 62.0)
                        .padding(9.0)
                        .gap(space::S2)
                        .child(
                            el().key("t")
                                .w(62.0)
                                .h(6.0)
                                .radius(2.0)
                                .fill(rune::Color::srgba_u8(0x2E, 0x2E, 0x33, 255)),
                        )
                        .child(
                            el().key("b")
                                .w_full()
                                .grow(1.0)
                                .radius(3.0)
                                .fill(rune::Color::srgba_u8(0x1C, 0x3A, 0x66, 255)),
                        ),
                )
                .child(
                    col()
                        .key("sh-pv-tx")
                        .gap(space::S2)
                        .grow(1.0)
                        .child(text(host).font(status_style()).color(c(p.text_faint)))
                        .child(
                            text(name.to_owned())
                                .font(ui::control::tab_label_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text("A live design shared from Fresh. Rendered as a real web page.")
                                .font(status_style())
                                .color(c(p.text_faint)),
                        ),
                ),
        )
}

/// The footer strip: the one-line fact, and Preview once there is a page.
fn footer(s: &crate::State, p: Palette) -> El {
    let caption = if s.share_link.is_some() {
        "Preview image is generated when the link is opened."
    } else {
        "Public links render as a real web page."
    };
    let mut f = row()
        .key("sh-foot")
        .w_full()
        .center_y()
        .px(22.0)
        .py(14.0)
        .fill(c(p.panel))
        .child(
            text(caption)
                .font(status_style())
                .color(c(p.text_faint))
                .grow(1.0),
        );
    if let Some(link) = s.share_link.as_ref() {
        let url = link.url.clone();
        f = f.child(
            row()
                .key("sh-preview")
                .role("button")
                .label("Preview")
                .focusable(true)
                .center()
                .h(24.0)
                .px(space::S3)
                .radius(radius::CONTROL)
                .on_press(move |_st: &mut crate::State, tx: &mut Tx| {
                    // Redacted: the token in the URL is the credential.
                    let _ = tx.open_url_redacted(&url);
                })
                .child(text("Preview").font(label_style()).color(c(p.text))),
        );
    }
    f
}

/// A dropdown shell the artboard's way: bordered, 32 high, a chevron. The
/// selected state carries the accent border D-52 gives the access field.
fn drop_shell(key: &'static str, label: &str, selected: bool, p: Palette) -> El {
    let mut d = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .center_y()
        .h(32.0)
        .pl(11.0)
        .pr(10.0)
        .gap(7.0)
        .radius(radius::CONTROL);
    if selected {
        d = d.fill(c(ui::tokens::fixed::ACCENT_WASH)).border(1.5, c(p.accent)).child(
            text(label.to_owned())
                .font(ui::control::tab_label_style())
                .color(c(p.text))
                .grow(1.0),
        );
    } else {
        d = d.border(1.0, c(p.line_strong)).child(
            text(label.to_owned())
                .font(body_style())
                .color(c(p.text_dim))
                .grow(1.0),
        );
    }
    d.child(icon(&ui::icon::CHEVRON, 11.0).color(c(p.text_faint)))
}

/// A 1px hairline.
fn rule(key: &'static str, p: Palette) -> El {
    el().key(key).w_full().h(1.0).fill(c(p.line))
}
