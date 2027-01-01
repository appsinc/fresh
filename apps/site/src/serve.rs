//! Routing, independent of the Worker runtime.
//!
//! The decisions live here as pure functions so the hostname split and the
//! cookie rule are **testable without a network**. The Worker in `lib.rs` is the
//! adapter; this is the behaviour.

use doc::Theme;

use crate::documents::{Documents, GateError, Resolved};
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
        Resolved::Open { name, source } => render(&name, &source, theme),
    }
}

/// `POST view./:token` — the gate's form, once the attempt has been made.
#[must_use]
pub fn from_unlock(outcome: Result<Resolved, GateError>, theme: &Theme) -> Reply {
    match outcome {
        Err(GateError::NotFound) => Reply::page(404, page::not_found()),
        Err(GateError::Wrong) => Reply::page(401, page::gate(true)),
        Ok(Resolved::Open { name, source }) => render(&name, &source, theme),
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
fn render(name: &str, source: &str, theme: &Theme) -> Reply {
    // The frame's component is named for its file; a share page has no file
    // name to match against, so the document's own name is used.
    let stem = component_name(source);
    match doc::jsx::parse_frame(source, &stem) {
        Ok(tree) => {
            let rendered = page::share(name, &tree, theme);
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
        // **Never a blank page.** A share link that renders nothing is
        // indistinguishable from a broken server to the person holding it.
        Err(failure) => Reply::page(200, page::unrenderable(name, &failure.to_string())),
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
