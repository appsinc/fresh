//! The pages `view.` serves.
//!
//! Server-rendered HTML only — *"no viewer app needed"*
//! (`0007-cloudflare.md`). **Zero wasm, indexable, works on an old phone.**
//! "No framework" is not "no JS", but none of these pages needs any, so none
//! has any: the password gate is a form, and a form posts without help.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use doc::Theme;

use crate::css;
use crate::proto;
use crate::render::{self, escape};

/// The chrome every public page shares.
///
/// The document's own styles are scoped under `#page`, so a document class can
/// never restyle the chrome around it — a share page whose content could move
/// the "Rendered from JSX" footer would be a page that could impersonate one.
fn shell(title: &str, head: &str, body: &str) -> String {
    format!(
        "<!doctype html>\
<html lang=\"en\">\
<head>\
<meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<link rel=\"icon\" href=\"https://cdn.freshdesign.ai/web/favicon.svg\" type=\"image/svg+xml\">\
<link rel=\"alternate icon\" href=\"https://cdn.freshdesign.ai/web/favicon.ico\" sizes=\"any\">\
<link rel=\"apple-touch-icon\" href=\"https://cdn.freshdesign.ai/web/apple-touch-icon.png\">\
<title>{title}</title>\
<style>\
*,*::before,*::after{{box-sizing:border-box}}\
body{{margin:0;background:#0D0D0E;color:#ECEDEE;\
font-family:Inter,ui-sans-serif,system-ui,sans-serif}}\
#chrome{{display:flex;align-items:center;gap:8px;height:36px;padding:0 16px;\
border-bottom:1px solid #FFFFFF14;font-size:11px;color:#A1A1AA}}\
#chrome strong{{color:#ECEDEE;font-weight:600}}\
#page{{min-height:60vh}}\
#footer{{padding:16px;font-size:11px;color:#71717A;border-top:1px solid #FFFFFF14}}\
#gate{{max-width:320px;margin:12vh auto;padding:0 16px;text-align:center}}\
#gate input{{width:100%;padding:8px 10px;margin:12px 0;border-radius:4px;\
border:1px solid #3A3A40;background:#141416;color:#ECEDEE;font-size:13px}}\
#gate button{{width:100%;padding:8px 10px;border:0;border-radius:4px;\
background:#34D399;color:#022C22;font-size:13px;font-weight:600;cursor:pointer}}\
#gate .why{{color:#A1A1AA;font-size:11px}}\
#gate .wrong{{color:#F54180;font-size:11px;margin-top:8px}}\
</style>{head}</head>\
<body>{body}</body></html>"
    )
}

/// A rendered document.
#[derive(Debug, PartialEq, Eq)]
pub struct SharePage {
    pub html: String,
    /// Classes the subset accepted that the CSS emitter cannot express yet.
    /// Surfaced so a styling gap is visible rather than guessed at.
    pub unsupported: BTreeSet<String>,
    /// Classes the subset itself refuses, preserved inert in the document
    /// (D-055) and therefore unstyled here as well.
    pub inert: BTreeSet<String>,
    /// Tags dropped by the renderer's allow-list.
    pub dropped: BTreeSet<String>,
    /// True when the page contains valid prototype interactions and ships the
    /// Play mode toggle and fixed player script.
    pub has_proto: bool,
}

/// One parsed frame ready for multi-frame share-page rendering.
#[derive(Debug)]
pub struct FrameInput<'a> {
    pub id: u64,
    pub tree: &'a doc::jsx::Tree,
    pub ids: &'a BTreeMap<String, u64>,
}

/// Render a parsed document as a public page.
#[must_use]
pub fn share(name: &str, tree: &doc::jsx::Tree, theme: &Theme) -> SharePage {
    let rendered = render::render(tree);
    assemble_share(
        name,
        rendered.html,
        &rendered.classes,
        rendered.dropped,
        rendered.has_interactions,
        theme,
    )
}

/// Render one or more parsed frames with trusted CRDT node-id maps.
///
/// Each frame is wrapped in a `[data-proto-frame]` container carrying its
/// trusted `data-node-id` so Play mode can switch frames (`navigate:<id>`) and
/// open frame overlays (`overlay:<id>`). When the document carries prototype
/// interactions, frame 0 starts visible and sibling frames start `hidden`.
#[must_use]
pub fn share_frames(name: &str, frames: &[FrameInput<'_>], theme: &Theme) -> SharePage {
    let mut classes = BTreeSet::new();
    let mut dropped = BTreeSet::new();
    let mut has_proto = false;
    let mut rendered_frames = Vec::with_capacity(frames.len());

    for frame in frames {
        // The wrapper owns the frame root's `data-node-id`, so omit `"root"`
        // from the inner element to avoid duplicate ids in the DOM.
        let child_ids: BTreeMap<String, u64> = frame
            .ids
            .iter()
            .filter(|(path, _)| path.as_str() != "root")
            .map(|(path, id)| (path.clone(), *id))
            .collect();
        let rendered = render::render_with_ids(frame.tree, Some(&child_ids));
        classes.extend(rendered.classes);
        dropped.extend(rendered.dropped);
        has_proto |= rendered.has_interactions;
        rendered_frames.push((frame.id, rendered.html));
    }

    let mut page_html = String::new();
    for (idx, (frame_id, html)) in rendered_frames.iter().enumerate() {
        let hidden = if has_proto && idx > 0 { " hidden" } else { "" };
        if *frame_id > 0 {
            let _ = write!(
                page_html,
                "<div data-proto-frame=\"{frame_id}\" data-node-id=\"{frame_id}\"{hidden}>{html}</div>"
            );
        } else {
            let _ = write!(page_html, "<div data-proto-frame{hidden}>{html}</div>");
        }
    }

    assemble_share(name, page_html, &classes, dropped, has_proto, theme)
}

fn assemble_share(
    name: &str,
    page_html: String,
    classes: &BTreeSet<String>,
    dropped: BTreeSet<String>,
    has_proto: bool,
    theme: &Theme,
) -> SharePage {
    let sheet = css::stylesheet(classes, theme);

    let (proto_css, proto_bar, proto_script) = if has_proto {
        (proto::styles(), proto::chrome_bar(), proto::script_tag())
    } else {
        ("", "", String::new())
    };

    let head = format!(
        "<style>#page{{all:initial}}#page *{{box-sizing:border-box}}{}{proto_css}</style>",
        sheet.css
    );
    let body = format!(
        "<div id=\"chrome\"><strong>{}</strong><span>read-only</span>{proto_bar}</div>\
<div id=\"page\">{page_html}</div>\
<div id=\"footer\">Rendered from JSX</div>{proto_script}",
        escape(name),
    );

    SharePage {
        html: shell(&escape(name), &head, &body),
        unsupported: sheet.unsupported,
        inert: sheet.inert,
        dropped,
        has_proto,
    }
}

/// D-66 — the password gate.
///
/// **The file is not described until the password is given**: no name, no
/// thumbnail, no owner. `apps/api` already refuses to describe it, and this
/// page must not undo that by putting the name in the title.
#[must_use]
pub fn gate(wrong: bool) -> String {
    let message = if wrong {
        "<p class=\"wrong\">That password did not work.</p>"
    } else {
        ""
    };
    let body = format!(
        "<div id=\"gate\">\
<h1 style=\"font-size:16px;margin:0 0 4px\">This link is password protected</h1>\
<p class=\"why\">Ask whoever shared it for the password.</p>\
<form method=\"post\">\
<input type=\"password\" name=\"password\" aria-label=\"Password\" autofocus required>\
<button type=\"submit\">Open</button>\
</form>{message}</div>"
    );
    shell("Password required", "", &body)
}

/// A link that does not resolve.
///
/// A revoked link, an expired one and one that never existed are the same page,
/// for the same reason `apps/api` gives them the same status: telling them apart
/// tells a stranger that a file is behind the link they have.
#[must_use]
pub fn not_found() -> String {
    shell(
        "Not found",
        "",
        "<div id=\"gate\"><h1 style=\"font-size:16px;margin:0 0 4px\">This link is not available</h1>\
<p class=\"why\">It may have been revoked, or it may never have existed.</p></div>",
    )
}

/// A document that will not parse.
///
/// **Never a blank page.** `0007-share-pages` asks for this explicitly: a share
/// link that silently renders nothing is indistinguishable from a broken server,
/// and the person holding the link cannot tell which.
#[must_use]
pub fn unrenderable(name: &str, why: &str) -> String {
    let body = format!(
        "<div id=\"chrome\"><strong>{}</strong><span>read-only</span></div>\
<div id=\"gate\"><h1 style=\"font-size:16px;margin:0 0 4px\">This file could not be displayed</h1>\
<p class=\"why\">{}</p></div>\
<div id=\"footer\">Rendered from JSX</div>",
        escape(name),
        escape(why)
    );
    shell(&escape(name), "", &body)
}
