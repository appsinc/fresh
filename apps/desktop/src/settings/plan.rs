//! Plan & billing: what the workspace is on, and the two ways to change it.
//!
//! # Paying happens in a browser, on Stripe's own page
//!
//! Both buttons open a Stripe-hosted URL. That is not a shortcut — a card
//! form in a native app puts the whole product inside PCI scope for no
//! benefit, and Stripe's portal already carries invoices, tax ids, card
//! changes and cancellation. Four screens we do not have to build, and a
//! card number we never hold.
//!
//! # Seats are counted, never typed
//!
//! The quantity on the subscription is the member count (D-049). Nobody buys
//! "five seats" and then wonders why the sixth person cannot be added — the
//! bill follows the team, and this screen says so in a sentence rather than
//! offering a number to get wrong.

use rune::{El, col, row, text};
use ui::c;
use ui::control::{Emphasis, button, label_style, title_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::settings::{group, heading, note, rule};
use crate::team::Billing;

pub(crate) fn view(s: &State, p: Palette) -> El {
    let mut page =
        col()
            .key("plan")
            .w_full()
            .gap(space::S7)
            .child(heading("pl-h", "Plan & billing", p));

    let Some(billing) = s.billing.as_ref() else {
        // **Says it is loading rather than drawing a free plan.** A screen
        // that shows "Free" while the answer is in flight tells a paying
        // customer their subscription is gone.
        return page.child(note("pl-loading", "Reading your plan…", p));
    };

    page = page.child(card(billing, p));

    if let Some(reason) = billing.read_only.as_ref() {
        page = page.child(warning(reason, p));
    }

    page = page
        .child(rule("pl-r1", p))
        .child(group(
            "pl-seats",
            "Seats",
            p,
            vec![
                seats(billing, p),
                note(
                    "pl-seats-note",
                    "A seat is a person who can edit. Viewers are free. Adding somebody \
                     changes the bill at your next invoice, prorated — there is no \
                     number to buy in advance.",
                    p,
                ),
            ],
        ))
        .child(rule("pl-r2", p))
        .child(group("pl-actions", "Billing", p, actions(billing, p)));

    page
}

/// The plan itself, as a panel rather than a row — it is the answer the
/// person came for.
fn card(b: &Billing, p: Palette) -> El {
    let paid = b.status == "active" || b.status == "trialing";
    let (name, blurb) = if paid {
        (
            "Team",
            "Everyone in this workspace can edit together, with unlimited files.",
        )
    } else {
        (
            "Free",
            "Local and personal use, unlimited, including MCP. Paid is for working \
             with other people.",
        )
    };

    row()
        .key("pl-card")
        .w_full()
        .center_y()
        .gap(space::S5)
        .padding(space::S6)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            col()
                .key("pl-what")
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S2)
                .child(
                    row()
                        .key("pl-name")
                        .center_y()
                        .gap(space::S4)
                        .child(text(name.to_owned()).font(title_style()).color(c(p.text)))
                        .child(chip(&b.status, p)),
                )
                .child(
                    text(blurb.to_owned())
                        .font(label_style())
                        .color(c(p.text_dim))
                        .wrap(),
                ),
        )
        .child(price(b, p))
}

/// The status, in the product's words rather than Stripe's.
fn chip(status: &str, p: Palette) -> El {
    let (label, tone) = match status {
        "active" => ("Active", p.accept),
        "trialing" => ("Trial", p.accept),
        "past_due" => ("Payment failed", p.reject),
        "canceled" => ("Cancelled", p.text_faint),
        _ => ("Free", p.text_faint),
    };
    row()
        .key("pl-chip")
        .center()
        .h(20.0)
        .px(space::S3)
        .radius(radius::PILL)
        .fill(c(p.panel))
        .border(1.0, c(tone))
        .child(text(label.to_owned()).font(label_style()).color(c(tone)))
}

/// Per seat, per month — from Stripe, so the screen and the invoice cannot
/// disagree. Absent when the price could not be read, rather than guessed.
fn price(b: &Billing, p: Palette) -> El {
    let Some(amount) = b.unit_amount else {
        return rune::el().key("pl-noprice");
    };
    let currency = b.currency.as_deref().unwrap_or("usd");
    col()
        .key("pl-price")
        .center()
        .gap(2.0)
        .child(
            text(money(amount, currency))
                .font(title_style())
                .color(c(p.text)),
        )
        .child(
            text("per seat / month".to_owned())
                .font(label_style())
                .color(c(p.text_faint)),
        )
}

fn seats(b: &Billing, p: Palette) -> El {
    let monthly = b.unit_amount.map(|unit| {
        money(
            unit * u64::from(b.seats),
            b.currency.as_deref().unwrap_or("usd"),
        )
    });
    row()
        .key("pl-seatrow")
        .w_full()
        .center_y()
        .gap(space::S5)
        .py(space::S3)
        .child(
            col()
                .key("pl-seatcount")
                .grow(1.0)
                .gap(2.0)
                .child(
                    text(match b.seats {
                        1 => "1 seat in use".to_owned(),
                        n => format!("{n} seats in use"),
                    })
                    .font(ui_style())
                    .color(c(p.text)),
                )
                .child(
                    text(monthly.map_or_else(
                        || "Counted from the people who can edit".to_owned(),
                        |total| format!("{total} a month at today's count"),
                    ))
                    .font(label_style())
                    .color(c(p.text_faint)),
                ),
        )
}

fn actions(b: &Billing, p: Palette) -> Vec<El> {
    if !b.can_manage {
        return vec![note(
            "pl-noperm",
            "Only the workspace owner can change the plan or see invoices.",
            p,
        )];
    }

    let paid = b.status == "active" || b.status == "trialing" || b.status == "past_due";
    let mut rows = Vec::new();
    rows.push(
        row()
            .key("pl-buttons")
            .w_full()
            .center_y()
            .gap(space::S4)
            .py(space::S3)
            .child(if paid {
                button("pl-portal", "Manage billing", Emphasis::Secondary, p)
                    .on_press(|st: &mut State| st.billing_link("portal"))
            } else {
                button("pl-upgrade", "Upgrade to Team", Emphasis::Primary, p)
                    .on_press(|st: &mut State| st.billing_link("checkout"))
            }),
    );
    rows.push(note(
        "pl-browser",
        if paid {
            "Opens Stripe in your browser, where your card, your invoices and \
             cancelling all live."
        } else {
            "Opens Stripe in your browser. Your card details go to Stripe and never \
             through Fresh."
        },
        p,
    ));
    rows
}

/// A payment that failed, said plainly and with what happens next.
fn warning(reason: &str, p: Palette) -> El {
    row()
        .key("pl-warn")
        .w_full()
        .center_y()
        .gap(space::S4)
        .padding(space::S5)
        .radius(radius::CARD)
        .border(1.0, c(p.reject))
        .child(rune::icon(&ui::icon::WARNING, 14.0).color(c(p.reject)))
        .child(
            text(reason.to_owned())
                .font(label_style())
                .color(c(p.text))
                .wrap()
                .grow(1.0),
        )
}

/// Minor units as money.
///
/// Only the currencies Stripe bills us in get a symbol; anything else prints
/// its ISO code, which is correct everywhere and wrong nowhere.
fn money(minor: u64, currency: &str) -> String {
    let major = minor / 100;
    let cents = minor % 100;
    let symbol = match currency {
        "usd" => "$",
        "eur" => "€",
        "gbp" => "£",
        other => return format!("{major}.{cents:02} {}", other.to_uppercase()),
    };
    if cents == 0 {
        format!("{symbol}{major}")
    } else {
        format!("{symbol}{major}.{cents:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::money;

    /// A round price shows no decimals, an odd one shows both — and a
    /// currency we do not know prints its code rather than a wrong symbol.
    #[test]
    fn money_reads_the_way_a_price_should() {
        assert_eq!(money(1200, "usd"), "$12");
        assert_eq!(money(1250, "usd"), "$12.50");
        assert_eq!(money(1205, "eur"), "€12.05");
        assert_eq!(money(900, "gbp"), "£9");
        assert_eq!(money(1234, "sek"), "12.34 SEK");
    }

    /// Zero is a real price — a free plan Stripe still prices — and must not
    /// render as an empty string.
    #[test]
    fn zero_is_a_price() {
        assert_eq!(money(0, "usd"), "$0");
    }
}
