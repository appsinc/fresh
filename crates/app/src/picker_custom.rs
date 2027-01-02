//! The picker's Custom tab (D-31): the SV square, the hue and alpha rails,
//! the eyedropper and the hex row.
//!
//! Colour math lives here too, tested, because an SV square that disagrees
//! with its own hex field is the exact class of quiet defect the picker
//! exists to prevent.

use rune::{El, col, el, row, text};
use ui::c;
use ui::tokens::{Palette, radius, space};

use crate::State;

/// The artboard's THEME TOKENS strip under the custom controls: the first
/// row of the document's colours as swatches with their names, one press
/// from rebinding to a variable without leaving the tab.
fn token_strip(s: &State, p: Palette) -> Option<El> {
    let theme = crate::document::theme(&s.doc.editor);
    let tokens: Vec<(String, String)> = crate::document::colour_tokens(&theme, s.active())
        .into_iter()
        .take(7)
        .map(|(name, value)| {
            (
                name.strip_prefix("--color-").unwrap_or(&name).to_owned(),
                value,
            )
        })
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let mut strip = row().key("pk-tokens").w_full().gap(space::S2);
    for (token, value) in tokens {
        let rgba = client::paint::rgba(&value).unwrap_or(client::paint::NONE);
        let byte = |v: f32| (v * 255.0).round() as u8;
        let press = token.clone();
        strip = strip.child(
            col()
                .key(token.clone())
                .grow(1.0)
                .center()
                .gap(space::S1)
                .child(
                    el().key("sw")
                        .size(22.0, 22.0)
                        .radius(radius::CONTROL)
                        .fill(rune::Color::srgb_u8(
                            byte(rgba[0]),
                            byte(rgba[1]),
                            byte(rgba[2]),
                        ))
                        .border(1.0, c(p.line)),
                )
                .child(
                    text(token.clone())
                        .font(ui::control::label_style())
                        .color(c(p.text_faint)),
                )
                .on_press(move |st: &mut State| st.pick_token(&press)),
        );
    }
    Some(
        col()
            .key("pk-token-block")
            .w_full()
            .gap(space::S3)
            .child(
                text("THEME TOKENS")
                    .font(ui::control::caps_style())
                    .color(c(p.text_faint)),
            )
            .child(strip),
    )
}

/// HSV (all 0..=1) to RGB, the standard sextant walk.
pub(crate) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i as u32 % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// RGB to HSV (all 0..=1). A grey keeps hue 0 rather than NaN.
pub(crate) fn rgb_to_hsv(r: f32, g: f32, b: f32) -> [f32; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= f32::EPSILON {
        0.0
    } else if (max - r).abs() <= f32::EPSILON {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() <= f32::EPSILON {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max <= f32::EPSILON { 0.0 } else { d / max };
    [h, s, max]
}

/// The current pick as bytes.
pub(crate) fn rgba_bytes(hsva: [f32; 4]) -> [u8; 4] {
    let [r, g, b] = hsv_to_rgb(hsva[0], hsva[1], hsva[2]);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b), byte(hsva[3])]
}

/// The current pick as the hex the class will carry: six digits opaque,
/// eight once alpha leaves 100%, because `#RRGGBBFF` is noise.
pub(crate) fn hex_of(hsva: [f32; 4]) -> String {
    let [r, g, b, a] = rgba_bytes(hsva);
    if a == 255 {
        format!("{r:02X}{g:02X}{b:02X}")
    } else {
        format!("{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// The Custom tab: square, rails, and the eyedropper and hex row.
pub(crate) fn custom_tab(s: &State, p: Palette) -> El {
    let hsva = s.picker_hsva;
    let hue_rgb = hsv_to_rgb(hsva[0], 1.0, 1.0);
    let hue_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let hue = rune::Color::srgb_u8(
        hue_byte(hue_rgb[0]),
        hue_byte(hue_rgb[1]),
        hue_byte(hue_rgb[2]),
    );
    let [r, g, b, _] = rgba_bytes(hsva);
    let opaque = rune::Color::srgb_u8(r, g, b);

    // The square: the hue underneath, white fading out left to right, black
    // fading in top to bottom. CSS's own construction of an SV plane, which
    // is what makes the corner values exact: (0,0) white, (1,0) pure hue,
    // (x,1) black.
    let square = el()
        .key("pk-sv")
        .w_full()
        .h(150.0)
        .radius(radius::CONTROL)
        .fill(hue)
        .child(
            el().key("pk-sv-white")
                .w_full()
                .h_full()
                .linear_gradient(
                    core::f32::consts::FRAC_PI_2,
                    [
                        (0.0, rune::Color::WHITE),
                        (1.0, rune::Color::srgba_u8(255, 255, 255, 0)),
                    ],
                )
                .child(el().key("pk-sv-black").w_full().h_full().linear_gradient(
                    core::f32::consts::PI,
                    [
                        (0.0, rune::Color::srgba_u8(0, 0, 0, 0)),
                        (1.0, rune::Color::srgb_u8(0, 0, 0)),
                    ],
                )),
        )
        .on_drag(|st: &mut State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
            let s_ = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
            let v = 1.0 - (d.y / d.h.max(1.0)).clamp(0.0, 1.0);
            st.picker_hsva[1] = s_;
            st.picker_hsva[2] = v;
            st.apply_custom_colour();
        });

    // Rails: hue as six sextants, alpha as the pick fading out.
    let hue_rail = el()
        .key("pk-hue")
        .w_full()
        .h(12.0)
        .radius(radius::PILL)
        .linear_gradient(
            core::f32::consts::FRAC_PI_2,
            [
                (0.0, rune::Color::srgb_u8(255, 0, 0)),
                (1.0 / 6.0, rune::Color::srgb_u8(255, 255, 0)),
                (2.0 / 6.0, rune::Color::srgb_u8(0, 255, 0)),
                (3.0 / 6.0, rune::Color::srgb_u8(0, 255, 255)),
                (4.0 / 6.0, rune::Color::srgb_u8(0, 0, 255)),
                (5.0 / 6.0, rune::Color::srgb_u8(255, 0, 255)),
                (1.0, rune::Color::srgb_u8(255, 0, 0)),
            ],
        )
        .on_drag(|st: &mut State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
            st.picker_hsva[0] = (d.x / d.w.max(1.0)).clamp(0.0, 0.9999);
            st.apply_custom_colour();
        });
    let alpha_rail = el()
        .key("pk-alpha")
        .w_full()
        .h(12.0)
        .radius(radius::PILL)
        .fill(c(p.well))
        .child(el().key("pk-alpha-ramp").w_full().h_full().linear_gradient(
            core::f32::consts::FRAC_PI_2,
            [(0.0, rune::Color::srgba_u8(r, g, b, 0)), (1.0, opaque)],
        ))
        .on_drag(|st: &mut State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
            st.picker_hsva[3] = (d.x / d.w.max(1.0)).clamp(0.0, 1.0);
            st.apply_custom_colour();
        });

    let hex = hex_of(hsva);
    let alpha_label = format!("{}%", (hsva[3] * 100.0).round() as i32);
    let mut dropper = row()
        .key("pk-drop")
        .center()
        .size(28.0, 24.0)
        .radius(radius::CONTROL)
        .fill(c(if s.eyedropper { p.accent } else { p.well }))
        .child(
            rune::icon(&ui::icon::EYEDROPPER, 13.0).color(c(if s.eyedropper {
                p.on_accent
            } else {
                p.text_dim
            })),
        )
        .on_press(|st: &mut State| st.eyedropper = !st.eyedropper)
        .help("Pick a colour from the canvas");
    if s.eyedropper {
        dropper = dropper.border(1.0, c(p.accent));
    }

    col()
        .key("pk-custom")
        .w_full()
        .gap(space::S3)
        .child(square)
        .child(hue_rail)
        .child(alpha_rail)
        .child(
            row()
                .key("pk-hex-row")
                .w_full()
                .gap(space::S2)
                .child(dropper)
                .child(
                    row()
                        .key("pk-hex-well")
                        .grow(1.0)
                        .h(24.0)
                        .center_y()
                        .px(space::S3)
                        .gap(space::S3)
                        .radius(radius::CONTROL)
                        .fill(c(p.well))
                        .child(
                            text("HEX")
                                .font(ui::control::label_style())
                                .color(c(p.text_faint)),
                        )
                        .child(
                            text(hex)
                                .font(ui::control::mono_label_style())
                                .color(c(p.text))
                                .grow(1.0),
                        ),
                )
                .child(
                    row()
                        .key("pk-a-well")
                        .w(52.0)
                        .h(24.0)
                        .center_y()
                        .px(space::S3)
                        .radius(radius::CONTROL)
                        .fill(c(p.well))
                        .child(
                            text(alpha_label)
                                .font(ui::control::mono_label_style())
                                .color(c(p.text))
                                .grow(1.0),
                        )
                        .on_drag(|st: &mut State, d: &mut rune::Drag, _tx: &mut rune::Tx| {
                            if d.phase == rune::Phase::Down {
                                d.data = st.picker_hsva[3] * 100.0;
                            }
                            if d.phase == rune::Phase::Move {
                                st.picker_hsva[3] = ((d.data + d.dx) / 100.0).clamp(0.0, 1.0);
                                st.apply_custom_colour();
                            }
                        }),
                ),
        )
        .children(token_strip(s, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The square's corners are exact, and the round trip holds to a byte.
    #[test]
    fn hsv_round_trips_within_a_byte() {
        assert_eq!(rgba_bytes([0.0, 1.0, 1.0, 1.0]), [255, 0, 0, 255]);
        assert_eq!(rgba_bytes([0.0, 0.0, 1.0, 1.0]), [255, 255, 255, 255]);
        assert_eq!(rgba_bytes([0.5, 0.0, 0.0, 1.0]), [0, 0, 0, 255]);
        for (r, g, b) in [(37, 99, 235), (23, 201, 100), (245, 165, 36)] {
            let [h, s, v] = rgb_to_hsv(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
            let [r2, g2, b2, _] = rgba_bytes([h, s, v, 1.0]);
            assert!(
                (i32::from(r2) - r).abs() <= 1
                    && (i32::from(g2) - g).abs() <= 1
                    && (i32::from(b2) - b).abs() <= 1,
                "({r},{g},{b}) came back ({r2},{g2},{b2})",
            );
        }
    }

    /// Eight digits only once alpha leaves 100%: `#RRGGBBFF` is noise.
    #[test]
    fn hex_grows_digits_only_with_alpha() {
        assert_eq!(hex_of([0.0, 1.0, 1.0, 1.0]), "FF0000");
        assert_eq!(hex_of([0.0, 1.0, 1.0, 0.5]), "FF000080");
    }
}
