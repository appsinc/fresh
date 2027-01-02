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
//! # The instruction is a prompt, not a per-tool recipe
//!
//! The first version listed six harnesses and a line for each: a `claude mcp
//! add` here, a path to a TOML file there, a menu route for a third. Every
//! one of them was a fragment — not one was long enough to paste and run —
//! and keeping six third-party config formats correct forever is a promise
//! we would quietly break the first time one of them changed.
//!
//! **The agent already knows its own configuration.** So the page hands over
//! a prompt: the name, the address, the transport, and an instruction to
//! confirm by calling a tool. One copy, one paste, and the thing that knows
//! how to edit the file is the thing that edits it. The raw address and a
//! JSON snippet stay underneath for somebody who would rather do it by hand.
//!
//! # Local and remote are one surface, and the page says so
//!
//! The same tools, byte for byte, over both (D-020). A harness on this Mac
//! talks to the local server with no token and no network; one anywhere else
//! signs in and talks to the API. Rather than print both and make the reader
//! work out which applies, the page asks where their agent runs and then
//! describes exactly that.

use rune::{El, Tx, col, row, text};
use ui::c;
use ui::control::{label_style, mono_style, ui_style};
use ui::tokens::{Palette, radius, space};

use crate::State;
use crate::settings::{group, heading, note, rule};

/// The harnesses whose marks we show.
///
/// **No instructions attached, deliberately.** They are here to answer "will
/// this work with mine", which a logo answers in a glance and a paragraph
/// does not. The prompt above handles the actual setting up, so nothing here
/// can go stale when one of them changes its config format.
///
/// A mark is not a claim that we have tested it. They speak MCP, and MCP is
/// what we serve; saying more than that would be saying more than we know.
const MARKS: [(&str, &ui::brand_marks::Mark); 7] = [
    ("Claude Code", &ui::brand_marks::CLAUDE),
    ("Codex", &ui::brand_marks::CODEX),
    ("Cursor", &ui::brand_marks::CURSOR),
    ("OpenCode", &ui::brand_marks::OPENCODE),
    ("Grok", &ui::brand_marks::GROK),
    ("Pi", &ui::brand_marks::PI),
    ("VS Code", &ui::brand_marks::VSCODE),
];

pub(crate) fn view(s: &State, p: Palette) -> El {
    let url = address(s);
    col()
        .key("agent")
        .w_full()
        .gap(space::S7)
        .child(heading("ag-h", "Agent", p))
        .child(note(
            "ag-intro",
            "Fresh is an MCP server. Point your agent at it and it can read and change \
             your files and your documents: the same things you can, with the same tools \
             whether it runs on this Mac or in the cloud.",
            p,
        ))
        .child(status(s, p))
        .child(rule("ag-r1", p))
        .child(group(
            "ag-where",
            "Where does your agent run?",
            p,
            vec![picker(s, p), note("ag-where-note", explanation(s), p)],
        ))
        .child(rule("ag-r2", p))
        .child(group(
            "ag-prompt",
            "Paste this to your agent",
            p,
            vec![
                note(
                    "ag-prompt-note",
                    "It will add Fresh itself and then confirm by listing your \
                     workspaces, so you know it worked before you ask it for anything.",
                    p,
                ),
                prompt_block(s, &prompt(s), p),
            ],
        ))
        .child(rule("ag-r3", p))
        .child(group(
            "ag-manual",
            "Or set it up yourself",
            p,
            vec![
                note(
                    "ag-manual-note",
                    "The address, and the shape most clients want.",
                    p,
                ),
                snippet(s, "ag-url", &url, p),
                snippet(s, "ag-json", &json(&url), p),
            ],
        ))
        .child(rule("ag-r4", p))
        .child(group(
            "ag-works",
            "Clients that speak MCP",
            p,
            vec![marks(p)],
        ))
}

/// Which address this page is describing.
///
/// **The remote one is a path, not a host.** `apps/api` serves MCP at `/mcp`;
/// the bare origin is not a route, so an agent pointed at it posts into a 404
/// and reports that Fresh is broken. The page shipped the host alone once.
///
/// The local server answers a POST on any path, so the origin is enough
/// there — and `local_url` is the one place that decides it.
fn address(s: &State) -> String {
    if s.agent_remote {
        format!("{}/mcp", crate::api::base_url().trim_end_matches('/'))
    } else {
        crate::mcp::local_url()
    }
}

fn explanation(s: &State) -> &'static str {
    if s.agent_remote {
        "For an agent that is not on this Mac: CI, a server, a teammate's harness. \
         It signs in with the same browser flow this app used, so there is no key to \
         copy or leak, and it works whether or not Fresh is open."
    } else {
        "No token and no network. The server runs inside this app, so it is only \
         reachable while Fresh is open, and nothing leaves your Mac."
    }
}

/// **The whole instruction, in one paste.**
///
/// Deliberately says *what* rather than *how*: the harness knows its own
/// config and we do not, which is the lesson of the six half-recipes this
/// replaced. The last line is what makes it self-verifying — an agent that
/// reports a workspace has proved the connection, and one that cannot say
/// why it failed.
fn prompt(s: &State) -> String {
    let url = address(s);
    let note = if s.agent_remote {
        "A browser will open once so I can sign in; that is expected."
    } else {
        "No token or credentials are needed."
    };
    format!(
        "Add Fresh as an MCP server for yourself.\n\
         \n\
         name: fresh\n\
         url: {url}\n\
         transport: streamable HTTP\n\
         \n\
         Use whatever mechanism you use for MCP servers: a CLI command, a JSON or \
         TOML config file, whatever is right for you. {note}\n\
         \n\
         Then reload if you need to, call the `list_workspaces` tool, and tell me what \
         it returned. If it did not work, tell me what went wrong rather than guessing."
    )
}

/// The config most clients take, give or take the key they wrap it in.
fn json(url: &str) -> String {
    format!(
        "{{\n  \"mcpServers\": {{\n    \"fresh\": {{\n      \"type\": \"http\",\n      \
         \"url\": \"{url}\"\n    }}\n  }}\n}}"
    )
}

/// Two cells, the current one raised — the shape every segmented choice in
/// the product uses.
fn picker(s: &State, p: Palette) -> El {
    let mut strip = row()
        .key("ag-picker")
        .center_y()
        .gap(space::S1)
        .padding(space::S1)
        .radius(radius::CONTROL)
        .fill(c(p.well));
    for (remote, label, key) in [
        (false, "On this Mac", "ag-local"),
        (true, "Anywhere else", "ag-remote"),
    ] {
        let on = s.agent_remote == remote;
        strip = strip.child(
            row()
                .key(key)
                .role("button")
                .label(label)
                .focusable(true)
                .center()
                .h(26.0)
                .px(space::S5)
                .radius(3.0)
                .fill(if on { c(p.raised) } else { ui::clear() })
                .child(text(label.to_owned()).font(ui_style()).color(c(if on {
                    p.text
                } else {
                    p.text_faint
                })))
                .on_press(move |st: &mut State| st.agent_remote = remote),
        );
    }
    row().key("ag-pickrow").w_full().py(space::S3).child(strip)
}

/// Whether the local server is actually listening.
///
/// **Reports what is true, not what is configured.** The port can be taken by
/// something else, in which case the HTTP transport is off and the stdio one
/// is not — and a page that claimed otherwise would send somebody debugging
/// their harness instead of their port.
fn status(s: &State, p: Palette) -> El {
    let (tone, label, detail) = if s.agent_remote {
        (
            p.accent,
            "Ready",
            "The API is reachable from anywhere, whether or not Fresh is open.".to_owned(),
        )
    } else if s.mcp_http {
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
                 over stdio; the address below will not answer.",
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

fn marks(p: Palette) -> El {
    let mut strip = row().key("ag-marks").w_full().gap(space::S6).flex_wrap();
    for (name, mark) in MARKS {
        strip = strip.child(
            row()
                .key(name)
                .center_y()
                .gap(space::S3)
                .child(
                    row()
                        .key("m")
                        .center()
                        .size(24.0, 24.0)
                        .child(glyph(mark, p)),
                )
                .child(
                    text(name.to_owned())
                        .font(label_style())
                        .color(c(p.text_dim)),
                ),
        );
    }
    col()
        .key("ag-workscol")
        .w_full()
        .gap(space::S4)
        .child(strip)
        .child(note(
            "ag-any",
            // **Not \"tested with\".** We have run Claude Code against this; the
            // rest implement the same protocol and we have no reason to think
            // they do not work, which is a different claim and the honest one.
            "Any client that speaks MCP works. These are the ones people ask about; \
             a logo here means the protocol, not a certification.",
            p,
        ))
}

/// A copy button that says so afterwards.
///
/// **The confirmation is on the button, and it is the same button.** A toast
/// elsewhere makes somebody look away from the thing they clicked to learn
/// whether the click worked. `Tx::motion` eases the swap so the width change
/// reads as the control answering rather than as a flicker.
fn confirming(s: &State, key: &str, value: String, p: Palette) -> El {
    let done = s.copied.as_ref().is_some_and(|(which, _)| which == key);
    let id = key.to_owned();
    ui::control::copy_button(key, done, p).on_press(move |st: &mut State, tx: &mut Tx| {
        tx.copy(value.clone());
        tx.motion(rune::Spring::new(0.22, 0.0));
        st.copied = Some((id.clone(), st.clock));
    })
}

/// A mark at the size the row draws it.
///
/// **A flat mark takes the palette's colour; a coloured one keeps its own**
/// (D-095). Tinting Anthropic's orange would be wrong, and leaving OpenAI's
/// flat black untinted makes it vanish on the dark theme — the same bug, from
/// both ends.
fn glyph(mark: &'static ui::brand_marks::Mark, p: Palette) -> El {
    let drawn = rune::icon(mark.icon, 18.0);
    if mark.mono {
        drawn.color(c(p.text))
    } else {
        drawn
    }
}

/// The prompt itself: a block you read, with the button you actually use.
fn prompt_block(s: &State, body: &str, p: Palette) -> El {
    let copied = body.to_owned();
    col()
        .key("ag-promptbox")
        .w_full()
        .gap(space::S4)
        .px(space::S5)
        .py(space::S5)
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .child(
            text(body.to_owned())
                .font(mono_style())
                .color(c(p.text))
                .wrap(),
        )
        .child(
            row()
                .key("ag-promptact")
                .w_full()
                .child(confirming(s, "ag-copyprompt", copied, p)),
        )
}

/// A value to copy verbatim, in the monospace the product uses for one.
fn snippet(s: &State, key: &str, value: &str, p: Palette) -> El {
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
                .wrap()
                .grow(1.0),
        )
        .child(confirming(s, key, copied, p))
}

#[cfg(test)]
mod tests {
    use super::{json, prompt};

    /// **The prompt carries everything needed to act on it.** The six
    /// one-liners this replaced were fragments — `claude mcp add --transport
    /// http fresh` with no URL in it — and a fragment is worse than nothing,
    /// because somebody pastes it and gets an error instead of a server.
    #[test]
    fn the_prompt_is_complete_on_its_own() {
        let mut s = crate::State::default();
        for remote in [false, true] {
            s.agent_remote = remote;
            let body = prompt(&s);
            assert!(body.contains("fresh"), "no server name: {body}");
            assert!(body.contains("http"), "no address: {body}");
            assert!(
                body.contains("list_workspaces"),
                "nothing to confirm it worked: {body}",
            );
        }
    }

    /// **The remote address is a path.** `apps/api` serves MCP at `/mcp` and
    /// the bare origin is not a route, so an agent pointed at the host alone
    /// posts into a 404 and reports that Fresh is broken. This page shipped
    /// the host alone once.
    #[test]
    fn the_remote_address_names_the_mcp_route() {
        let s = crate::State {
            agent_remote: true,
            ..crate::State::default()
        };
        assert!(
            super::address(&s).ends_with("/mcp"),
            "{}",
            super::address(&s)
        );
        assert!(prompt(&s).contains("/mcp"));
    }

    /// Local and remote are different addresses, and the prompt says which
    /// one — a page that offered the wrong one would fail silently.
    #[test]
    fn each_destination_gets_its_own_address() {
        let mut s = crate::State {
            agent_remote: false,
            ..crate::State::default()
        };
        let local = prompt(&s);
        s.agent_remote = true;
        let remote = prompt(&s);
        assert_ne!(local, remote);
        assert!(local.contains("127.0.0.1"), "{local}");
        assert!(!remote.contains("127.0.0.1"), "{remote}");
    }

    /// The fallback snippet is JSON somebody can paste without editing it.
    #[test]
    fn the_snippet_is_valid_json_naming_the_server() {
        let text = json("http://127.0.0.1:7341");
        let parsed: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(
            parsed["mcpServers"]["fresh"]["url"],
            "http://127.0.0.1:7341"
        );
        assert_eq!(parsed["mcpServers"]["fresh"]["type"], "http");
    }
}
