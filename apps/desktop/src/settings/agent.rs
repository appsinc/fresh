//! Agent: how to point a harness at this app.
//!
//! # What this screen is for
//!
//! v1 ships **no in-app agent chat** (D-024). The agent lives in the person's
//! own harness and reaches us over MCP, so the entire product surface for
//! "use an agent" is: tell them the address, and show them it connected.
//! That makes this page load-bearing rather than documentation — it is the
//! only place the connection exists in the UI at all.
//!
//! # Local and remote are one surface, and the page says so
//!
//! The same tools, byte for byte, over both (D-020). A harness on this Mac
//! talks to the local server with no token and no network; one anywhere else
//! talks to the API with a token. Both get the whole surface — documents and
//! the workspace (D-094) — which is why the page offers one set of
//! instructions with a choice of address rather than two products.
//!
//! # The marks are not icons
//!
//! Each harness is labelled with its own mark, in its own colours, from
//! `ui::brand_marks` (D-095). They are exempt from D-090's neutral chrome for
//! the same reason the Fresh mark is: a logo drained to grey is not that
//! logo.

use rune::{El, Tx, col, row, text};
use ui::c;
use ui::control::{Emphasis, button, label_style, mono_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::settings::{group, heading, note, rule};

/// A harness, its mark, and where its config lives.
struct Harness {
    key: &'static str,
    name: &'static str,
    mark: &'static ui::brand_marks::Mark,
    /// What the person does, in their own tool, in one line.
    how: &'static str,
}

/// The harnesses we name.
///
/// Chosen because each one's MCP support is something a person can act on
/// today, and each has a mark we can show. **Anything speaking MCP works** —
/// the last row says so, because a list that looks exhaustive makes somebody
/// with a different tool conclude we do not support them.
const HARNESSES: [Harness; 6] = [
    Harness {
        key: "h-claude",
        name: "Claude Code",
        mark: &ui::brand_marks::CLAUDE,
        how: "claude mcp add --transport http fresh",
    },
    Harness {
        key: "h-codex",
        name: "Codex",
        mark: &ui::brand_marks::OPENAI,
        how: "Add to ~/.codex/config.toml under [mcp_servers.fresh]",
    },
    Harness {
        key: "h-cursor",
        name: "Cursor",
        mark: &ui::brand_marks::CURSOR,
        how: "Settings → MCP → Add server, or .cursor/mcp.json",
    },
    Harness {
        key: "h-opencode",
        name: "OpenCode",
        mark: &ui::brand_marks::OPENCODE,
        how: "Add to opencode.json under \"mcp\"",
    },
    Harness {
        key: "h-grok",
        name: "Grok",
        mark: &ui::brand_marks::GROK,
        how: "Add the URL as an MCP server in the Grok app",
    },
    Harness {
        key: "h-vscode",
        name: "VS Code",
        mark: &ui::brand_marks::VSCODE,
        how: "Add to .vscode/mcp.json under \"servers\"",
    },
];

pub(crate) fn view(s: &State, p: Palette) -> El {
    col()
        .key("agent")
        .w_full()
        .gap(space::S7)
        .child(heading("ag-h", "Agent", p))
        .child(note(
            "ag-intro",
            "Fresh is an MCP server. Point your agent at it and it can read and change \
             your files and your documents — the same things you can, with the same \
             tools whether it runs on this Mac or in the cloud.",
            p,
        ))
        .child(status(s, p))
        .child(rule("ag-r1", p))
        .child(group(
            "ag-local",
            "On this Mac",
            p,
            vec![
                note(
                    "ag-local-note",
                    "No token and no network. The server runs inside this app, so it is \
                     only reachable while Fresh is open.",
                    p,
                ),
                snippet("ag-local-url", &crate::mcp::local_url(), p),
            ],
        ))
        .child(rule("ag-r2", p))
        .child(group(
            "ag-remote",
            "Anywhere else",
            p,
            vec![
                note(
                    "ag-remote-note",
                    "For an agent that is not on this Mac — CI, a server, a teammate's \
                     harness. It signs in with the same OAuth flow this app used, so \
                     there is no key to copy or leak.",
                    p,
                ),
                snippet("ag-remote-url", &crate::api::base_url(), p),
            ],
        ))
        .child(rule("ag-r3", p))
        .child(group("ag-harnesses", "Your harness", p, harnesses(p)))
}

/// Whether the local server is actually listening, and on what.
///
/// **Reports what is true, not what is configured.** The port can be taken by
/// something else, in which case the HTTP transport is off and the stdio one
/// is not — and a page that claimed otherwise would send somebody debugging
/// their harness instead of their port.
fn status(s: &State, p: Palette) -> El {
    let (tone, label, detail) = if s.mcp_http {
        (
            p.accept,
            "Connected",
            "The local server is listening. Agents on this Mac can reach it now.".to_owned(),
        )
    } else {
        (
            p.caution,
            "Port in use",
            format!(
                "Something else is using port {}. Agents on this Mac can still connect \
                 over stdio; the HTTP address below will not answer.",
                crate::mcp::PORT
            ),
        )
    };

    row()
        .key("ag-status")
        .w_full()
        .center_y()
        .gap(space::S5)
        .padding(space::S6)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            rune::el()
                .key("dot")
                .size(8.0, 8.0)
                .radius(4.0)
                .fill(c(tone)),
        )
        .child(
            col()
                .key("ag-stext")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(label.to_owned()).font(ui_style()).color(c(p.text)))
                .child(text(detail).font(label_style()).color(c(p.text_dim)).wrap()),
        )
}

fn harnesses(p: Palette) -> Vec<El> {
    let mut rows: Vec<El> = HARNESSES.iter().map(|h| harness(h, p)).collect();
    rows.push(note(
        "ag-any",
        "Any client that speaks MCP works — these are only the ones we have written \
         the line for.",
        p,
    ));
    rows
}

fn harness(h: &Harness, p: Palette) -> El {
    row()
        .key(h.key)
        .w_full()
        .center_y()
        .gap(space::S5)
        .py(space::S4)
        .child(
            // A fixed lane whatever the mark's own aspect, so the names line
            // up — the same rule the rail's icon lane follows.
            row()
                .key("mark")
                .center()
                .size(28.0, 28.0)
                .radius(radius::CONTROL)
                .fill(c(p.well))
                .child(glyph(h.mark, p)),
        )
        .child(
            col()
                .key("t")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(h.name.to_owned()).font(ui_style()).color(c(p.text)))
                .child(
                    text(h.how.to_owned())
                        .font(label_style())
                        .color(c(p.text_faint))
                        .wrap(),
                ),
        )
}

/// A mark at the size the row draws it.
///
/// **A flat mark takes the palette's colour; a coloured one keeps its own**
/// (D-095). Tinting Anthropic's orange would be wrong, and leaving OpenAI's
/// flat black untinted makes it vanish on the dark theme — the same bug,
/// from both ends.
fn glyph(mark: &'static ui::brand_marks::Mark, p: Palette) -> El {
    let drawn = rune::icon(mark.icon, 18.0);
    if mark.mono {
        drawn.color(c(p.text))
    } else {
        drawn
    }
}

/// An address, in the monospace the rest of the product uses for one, with
/// the button that puts it on the clipboard.
fn snippet(key: &str, value: &str, p: Palette) -> El {
    let copied = value.to_owned();
    row()
        .key(key)
        .w_full()
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .py(space::S4)
        .radius(radius::CONTROL)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            text(value.to_owned())
                .font(mono_style())
                .color(c(p.text))
                .grow(1.0),
        )
        .child(
            // `Tx` rather than `State`: the clipboard is the runtime's, and
            // routing it through our own state would be a second copy of
            // something Rune already owns.
            button("copy", "Copy", Emphasis::Ghost, p)
                .on_press(move |_st: &mut State, tx: &mut Tx| tx.copy(copied.clone())),
        )
}
