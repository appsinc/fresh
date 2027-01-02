//! Routing, independent of the Worker runtime.
//!
//! The decisions live here as pure functions so the hostname split and the
//! cookie rule are **testable without a network**. The Worker in `lib.rs` is the
//! adapter; this is the behaviour.

use doc::Theme;

use crate::documents::{Documents, FrameSource, GateError, Resolved};
use crate::page;

/// Which hostname a request arrived on.
///
/// The split is **cookie isolation, not deployment** (D-031). `view.` renders
/// attacker-controlled content, so it must never be the origin that holds the
/// session cookie — and since the rename the app is the apex (D-061), which
/// makes the rule *more* load-bearing rather than less: writing
/// `domain=fresh.new` on an apex is the ordinary-looking way to configure a
/// cookie, where naming a parent domain from a subdomain had to be deliberate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Host {
    /// The apex: marketing. **Never a cookie**, and never the editor.
    ///
    /// D-061 put the editor here because `.new` registry policy obliged the
    /// apex to open a create flow. On `.ai` that obligation does not exist, so
    /// the apex is free for a landing page and the editor moved to `app.`
    Marketing,
    /// `app.`: the wasm editor, and the only origin allowed a session cookie.
    App,
    /// `view.`: public share pages. **Never a cookie.**
    View,
}

impl Host {
    /// Classify a `Host:` header.
    #[must_use]
    pub fn of(host: &str) -> Self {
        let host = host.split(':').next().unwrap_or(host);
        if host.starts_with("view.") {
            Self::View
        } else if host.starts_with("app.") {
            Self::App
        } else {
            Self::Marketing
        }
    }

    /// Whether a session cookie may be set on this origin.
    #[must_use]
    pub const fn may_set_session_cookie(self) -> bool {
        matches!(self, Self::App)
    }
}

/// Map an incoming `app.freshdesign.ai` path to the static asset path in
/// `ASSETS`.
///
/// The root path and any extensionless SPA route (including OAuth callbacks
/// like `/?code=...&state=...`) serve `/index.html`. Files with an extension
/// (such as `/dist/web.js` or `/dist/web_bg.wasm`) are served directly.
#[must_use]
pub fn app_asset_path(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/index.html";
    }
    let last = trimmed.rsplit('/').next().unwrap_or("");
    if last.contains('.') && !last.starts_with('.') && !last.ends_with('.') {
        path
    } else {
        "/index.html"
    }
}

/// Cache policy for static assets served on `app.freshdesign.ai`.
///
/// Only content-hashed bundles under `/dist/<hex-hash>/...` are immutable;
/// `/index.html` and any unhashed asset always revalidate so a deploy can never
/// mix a stale `web.js` with a fresh `web_bg.wasm`.
#[must_use]
pub fn app_cache_control(asset_path: &str) -> &'static str {
    if let Some(rest) = asset_path.strip_prefix("/dist/")
        && let Some((segment, _)) = rest.split_once('/')
        && segment.len() >= 8
        && segment.bytes().all(|b| b.is_ascii_hexdigit())
    {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache, must-revalidate"
    }
}

/// What the Worker should send back.
#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub html: String,
    /// Reported upward rather than dropped: a styling or element gap on a
    /// public page is a real defect and must be visible to a developer.
    pub gaps: Vec<String>,
    /// True when the page ships the fixed prototype player script and requires
    /// its SHA-256 hash in the Content-Security-Policy header.
    pub has_proto: bool,
}

impl Reply {
    fn page(status: u16, html: String) -> Self {
        Self {
            status,
            html,
            gaps: Vec::new(),
            has_proto: false,
        }
    }
}

/// `GET view./:token`, once the data is in hand.
///
/// Pure and synchronous on purpose. Fetching is the Worker's job; **every
/// decision that could be wrong — which page, which status, what the gate
/// discloses — is decided here, where a test needs no runtime.**
#[must_use]
pub fn from_resolved(resolved: Resolved, theme: &Theme) -> Reply {
    match resolved {
        Resolved::NotFound => Reply::page(404, page::not_found()),
        // 401 rather than 200: the resource exists and needs credentials, and
        // a crawler should not index a gate as though it were the page.
        Resolved::PasswordRequired => Reply::page(401, page::gate(false)),
        Resolved::Open {
            name,
            source,
            frames,
        } => render(&name, &source, &frames, theme),
    }
}

/// `POST view./:token` - the gate's form, once the attempt has been made.
#[must_use]
pub fn from_unlock(outcome: Result<Resolved, GateError>, theme: &Theme) -> Reply {
    match outcome {
        Err(GateError::NotFound) => Reply::page(404, page::not_found()),
        Err(GateError::Wrong) => Reply::page(401, page::gate(true)),
        Ok(Resolved::Open {
            name,
            source,
            frames,
        }) => render(&name, &source, &frames, theme),
        Ok(Resolved::PasswordRequired) => Reply::page(401, page::gate(true)),
        Ok(Resolved::NotFound) => Reply::page(404, page::not_found()),
    }
}

/// `GET view./:token` against a synchronous source. Used by the tests.
pub fn view(docs: &impl Documents, theme: &Theme, token: &str) -> Reply {
    from_resolved(docs.resolve(token), theme)
}

/// `POST view./:token` against a synchronous source. Used by the tests.
pub fn unlock(docs: &impl Documents, theme: &Theme, token: &str, password: &str) -> Reply {
    from_unlock(docs.unlock(token, password), theme)
}

/// Parse and render, or say why not.
fn render(name: &str, source: &str, frames: &[FrameSource], theme: &Theme) -> Reply {
    let rendered = if frames.is_empty() {
        // The frame's component is named for its file; a share page has no file
        // name to match against, so the document's own name is used.
        let stem = component_name(source);
        match doc::jsx::parse_frame(source, &stem) {
            Ok(tree) => page::share(name, &tree, theme),
            // **Never a blank page.** A share link that renders nothing is
            // indistinguishable from a broken server to the person holding it.
            Err(failure) => {
                return Reply::page(200, page::unrenderable(name, &failure.to_string()));
            }
        }
    } else {
        let mut parsed = Vec::with_capacity(frames.len());
        for frame in frames {
            let stem = component_name(&frame.source);
            match doc::jsx::parse_frame(&frame.source, &stem) {
                Ok(tree) => parsed.push((frame, tree)),
                Err(failure) => {
                    return Reply::page(200, page::unrenderable(name, &failure.to_string()));
                }
            }
        }
        let inputs: Vec<page::FrameInput<'_>> = parsed
            .iter()
            .map(|(frame, tree)| page::FrameInput {
                id: frame.id,
                tree,
                ids: &frame.ids,
            })
            .collect();
        page::share_frames(name, &inputs, theme)
    };

    // Three distinct causes, named separately, because the fix for
    // each is different: widen the emitter, widen the subset, or widen
    // the allow-list.
    let mut gaps: Vec<String> = rendered
        .unsupported
        .iter()
        .map(|c| format!("accepted but not yet emitted as CSS: {c}"))
        .collect();
    gaps.extend(
        rendered
            .inert
            .iter()
            .map(|c| format!("outside the Tailwind subset, so unstyled: {c}")),
    );
    gaps.extend(rendered.dropped.iter().map(|t| format!("dropped tag: {t}")));
    Reply {
        status: 200,
        html: rendered.html,
        gaps,
        has_proto: rendered.has_proto,
    }
}

/// The exported component's name, so `parse_frame`'s file-name rule is met.
///
/// `crates/doc` requires the component to be named for its file (E-JSX-013).
/// A share page has no filename, so the name is taken from the source itself —
/// which is not a weakening: the rule exists to keep a *repository* coherent,
/// and there is no repository here.
fn component_name(source: &str) -> String {
    source
        .split("export default function ")
        .nth(1)
        .and_then(|rest| rest.split('(').next())
        .map(|name| name.trim().to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::documents::Fixture;

    fn sample_proto_frames() -> Vec<FrameSource> {
        vec![
            FrameSource {
                id: 2,
                name: "Home".to_string(),
                source: r#"export default function Frame() {
  return (
    <section className="p-8 bg-bg">
      <button data-interactions="trigger:click action:navigate:5 transition:dissolve">
        Open Details
      </button>
      <button data-interactions="trigger:click action:overlay:9 pos:top">
        Open Modal
      </button>
    </section>
  );
}"#
                .to_string(),
                ids: BTreeMap::from([
                    ("root".to_string(), 2),
                    ("0".to_string(), 3),
                    ("0.0".to_string(), 4),
                    ("1".to_string(), 8),
                ]),
            },
            FrameSource {
                id: 5,
                name: "Details".to_string(),
                source: r#"export default function Frame() {
  return (
    <section className="p-8">
      <h1>Details</h1>
      <button data-interactions="trigger:click action:back">Back</button>
    </section>
  );
}"#
                .to_string(),
                ids: BTreeMap::from([
                    ("root".to_string(), 5),
                    ("0".to_string(), 6),
                    ("1".to_string(), 7),
                ]),
            },
            FrameSource {
                id: 9,
                name: "Modal".to_string(),
                source: r#"export default function Frame() {
  return (
    <div className="p-4">
      <button data-interactions="trigger:click action:close">Dismiss</button>
    </div>
  );
}"#
                .to_string(),
                ids: BTreeMap::from([("root".to_string(), 9), ("0".to_string(), 10)]),
            },
        ]
    }

    #[test]
    fn multi_frame_prototype_renders_first_visible_and_siblings_hidden_with_trusted_ids() {
        let docs = Fixture::new().open_frames("tok", "Flow", sample_proto_frames());
        let reply = view(&docs, &crate::theme(), "tok");
        assert_eq!(reply.status, 200);
        assert!(reply.has_proto);
        assert!(reply.html.contains("id=\"proto-toggle\""));
        assert!(reply.html.contains("<script>"));
        assert!(
            reply
                .html
                .contains("<div data-proto-frame=\"2\" data-node-id=\"2\">"),
            "first frame must be visible with trusted data-node-id: {}",
            reply.html
        );
        assert!(
            reply
                .html
                .contains("<div data-proto-frame=\"5\" data-node-id=\"5\" hidden>"),
            "sibling target frame must start hidden with trusted data-node-id: {}",
            reply.html
        );
        assert!(
            reply
                .html
                .contains("<div data-proto-frame=\"9\" data-node-id=\"9\" hidden>"),
            "overlay frame must start hidden with trusted data-node-id: {}",
            reply.html
        );
        assert!(
            reply
                .html
                .contains("<button data-node-id=\"3\" data-interactions=\"trigger:click action:navigate:5 transition:dissolve\">"),
            "child button carries trusted id and interaction: {}",
            reply.html
        );
        assert!(
            reply
                .html
                .contains("<button data-node-id=\"8\" data-interactions=\"trigger:click action:overlay:9 pos:top\">"),
            "overlay trigger carries trusted id and interaction: {}",
            reply.html
        );
        // Frame root id must not be duplicated on the inner root element.
        assert_eq!(reply.html.matches("data-node-id=\"2\"").count(), 1);
        assert_eq!(reply.html.matches("data-node-id=\"5\"").count(), 1);
        assert_eq!(reply.html.matches("data-node-id=\"9\"").count(), 1);
    }

    #[test]
    fn multi_frame_share_without_interactions_stays_static_and_shows_all_frames() {
        let frames = vec![
            FrameSource {
                id: 2,
                name: "A".to_string(),
                source: "export default function Frame() { return (<div>Frame A</div>); }"
                    .to_string(),
                ids: BTreeMap::from([("root".to_string(), 2)]),
            },
            FrameSource {
                id: 3,
                name: "B".to_string(),
                source: "export default function Frame() { return (<div>Frame B</div>); }"
                    .to_string(),
                ids: BTreeMap::from([("root".to_string(), 3)]),
            },
        ];
        let docs = Fixture::new().open_frames("static", "Static", frames);
        let reply = view(&docs, &crate::theme(), "static");
        assert_eq!(reply.status, 200);
        assert!(!reply.has_proto);
        assert!(!reply.html.contains("id=\"proto-toggle\""));
        assert!(!reply.html.to_lowercase().contains("<script"));
        assert!(
            reply
                .html
                .contains("<div data-proto-frame=\"2\" data-node-id=\"2\">")
        );
        assert!(
            reply
                .html
                .contains("<div data-proto-frame=\"3\" data-node-id=\"3\">")
        );
        assert!(
            !reply.html.contains(" hidden>"),
            "static multi-frame shares must not hide frames without Play mode"
        );
    }

    #[test]
    fn untrusted_data_node_id_cannot_spoof_multi_frame_targets() {
        let frames = vec![FrameSource {
            id: 2,
            name: "Home".to_string(),
            source: r#"export default function Frame() {
  return (
    <section data-node-id="999">
      <button data-node-id="555" data-interactions="trigger:click action:navigate:5">Go</button>
    </section>
  );
}"#
            .to_string(),
            ids: BTreeMap::from([("root".to_string(), 2), ("0".to_string(), 3)]),
        }];
        let docs = Fixture::new().open_frames("spoof", "Spoof", frames);
        let reply = view(&docs, &crate::theme(), "spoof");
        assert!(reply.has_proto);
        assert!(reply.html.contains("data-node-id=\"2\""));
        assert!(reply.html.contains("data-node-id=\"3\""));
        assert!(!reply.html.contains("data-node-id=\"999\""));
        assert!(!reply.html.contains("data-node-id=\"555\""));
    }

    #[test]
    fn gated_multi_frame_prototype_unlocks_with_all_frames() {
        let docs = Fixture::new().gated_frames("sec", "LockedFlow", sample_proto_frames(), "open");
        let locked = view(&docs, &crate::theme(), "sec");
        assert_eq!(locked.status, 401);
        assert!(!locked.has_proto);
        assert!(!locked.html.contains("data-proto-frame"));

        let opened = unlock(&docs, &crate::theme(), "sec", "open");
        assert_eq!(opened.status, 200);
        assert!(opened.has_proto);
        assert!(opened.html.contains("data-proto-frame=\"2\""));
        assert!(opened.html.contains("data-proto-frame=\"5\""));
    }

    #[test]
    fn app_asset_path_routes_spa_paths_to_index_and_keeps_files() {
        assert_eq!(app_asset_path("/"), "/index.html");
        assert_eq!(app_asset_path(""), "/index.html");
        assert_eq!(app_asset_path("/index.html"), "/index.html");
        assert_eq!(app_asset_path("/dashboard"), "/index.html");
        assert_eq!(app_asset_path("/invite/abc123"), "/index.html");
        assert_eq!(app_asset_path("/v1.2/editor"), "/index.html");
        assert_eq!(app_asset_path("/.hidden"), "/index.html");
        assert_eq!(app_asset_path("/dist/web.js"), "/dist/web.js");
        assert_eq!(app_asset_path("/dist/web_bg.wasm"), "/dist/web_bg.wasm");
        assert_eq!(app_asset_path("/favicon.ico"), "/favicon.ico");
    }

    #[test]
    fn app_cache_control_sets_immutable_only_for_content_hashed_dist_assets() {
        assert_eq!(
            app_cache_control("/dist/a1b2c3d4e5f6/web.js"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(
            app_cache_control("/dist/a1b2c3d4e5f6/web_bg.wasm"),
            "public, max-age=31536000, immutable"
        );
        assert_eq!(
            app_cache_control("/dist/a1b2c3d4e5f6/snippets/foo/bar.js"),
            "public, max-age=31536000, immutable"
        );
        // Unhashed paths must never be marked immutable so deploys never mix
        // a cached web.js with a newly deployed web_bg.wasm.
        assert_eq!(
            app_cache_control("/dist/web.js"),
            "no-cache, must-revalidate"
        );
        assert_eq!(
            app_cache_control("/index.html"),
            "no-cache, must-revalidate"
        );
        assert_eq!(
            app_cache_control("/favicon.ico"),
            "no-cache, must-revalidate"
        );
    }
}
