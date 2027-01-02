//! The public Worker. One deploy, two hostnames.
//!
//! - The apex serves the `apps/web` wasm bundle. **Host-only** session cookie.
//! - `view.` renders public share pages as plain HTML from `doc`. No cookie.
//!
//! One app because both parse the document with `doc`; separate deploys would
//! let the share renderer drift onto an older parser than the editor — a share
//! link that renders differently from the file.
//!
//! The hostnames are split for cookie isolation, not deployment (D-031): share
//! pages render attacker-controlled content, and serving them from the hostname
//! holding the session cookie would make any renderer injection bug a session
//! theft.
//!
//! Document data comes from `api` over a service binding, never public HTTPS.
//!
//! **What is in this file is the adapter.** The routing decisions, the renderer
//! and the pages are in `serve`, `render`, `css` and `page`, where they are
//! testable without a Worker runtime.

#![forbid(unsafe_code)]

pub mod css;
pub mod documents;
pub mod form;
pub mod page;
pub mod proto;
pub mod render;
pub mod serve;

pub use documents::{Documents, Fixture, Resolved};
pub use serve::{Host, Reply};

/// The theme a share page renders against.
///
/// Until a document carries its own `theme.css` through the API, this is the
/// token set the product designs against. A document that referenced a token
/// outside it would render unstyled, which the gap report makes visible rather
/// than silent.
#[must_use]
pub fn theme() -> doc::Theme {
    doc::Theme::parse(include_str!("../../../crates/ui/tokens.css"))
}

/// The Worker entry point.
///
/// Thin on purpose: it turns a request into the arguments `serve` takes and
/// turns a [`Reply`] back into a response. Every decision it could get wrong —
/// which hostname, which page, what status — is tested without a runtime.
#[cfg(target_arch = "wasm32")]
#[worker::event(fetch)]
async fn fetch(
    req: worker::Request,
    env: worker::Env,
    _ctx: worker::Context,
) -> worker::Result<worker::Response> {
    let url = req.url()?;
    // The `Host:` header, falling back to the URL. A Worker on a custom domain
    // gets the right hostname either way, but a proxy in front — and
    // `wrangler dev`, which serves everything from localhost — only sets the
    // header. Reading it is also simply what a server conventionally does.
    let host = req
        .headers()
        .get("host")
        .ok()
        .flatten()
        .or_else(|| url.host_str().map(ToString::to_string))
        .unwrap_or_default();

    match Host::of(&host) {
        // The apex is marketing, and marketing is not designed yet. A
        // redirect to the editor is the honest placeholder: it is one line to
        // delete when the landing page ships, where a hand-written holding
        // page is a design nobody approved (0013-design-conventions.md).
        Host::Marketing => worker::Response::redirect_with_status(
            worker::Url::parse("https://app.freshdesign.ai/")?,
            302,
        ),
        // `app.` serves the unified Fresh wasm editor from Cloudflare Workers
        // Static Assets (`ASSETS`). `Host::View` and `Host::Marketing` never
        // reach `ASSETS`.
        Host::App => app(req, &env, &url).await,
        Host::View => view(req, &env, &url).await,
    }
}

#[cfg(target_arch = "wasm32")]
async fn app(
    req: worker::Request,
    env: &worker::Env,
    url: &worker::Url,
) -> worker::Result<worker::Response> {
    let Ok(assets) = env.assets("ASSETS") else {
        return worker::Response::error("Web editor assets not built yet. Run: just web", 503);
    };

    let target_path = serve::app_asset_path(url.path());
    let resp = if target_path == url.path() && url.query().is_none() {
        assets.fetch_request(req).await?
    } else {
        let mut asset_url = url.clone();
        asset_url.set_path(target_path);
        asset_url.set_query(None);
        let method = if req.method() == worker::Method::Head {
            worker::Method::Head
        } else {
            worker::Method::Get
        };
        let mut init = worker::RequestInit::new();
        init.with_method(method);
        let asset_req = worker::Request::new_with_init(asset_url.as_str(), &init)?;
        assets.fetch_request(asset_req).await?
    };

    let headers = resp.headers().clone();
    headers.set("x-content-type-options", "nosniff")?;
    headers.set("referrer-policy", "strict-origin-when-cross-origin")?;
    if target_path == "/index.html" && resp.status_code() == 200 {
        headers.set("content-type", "text/html; charset=utf-8")?;
    }
    if resp.status_code() < 400 {
        headers.set("cache-control", serve::app_cache_control(target_path))?;
    } else {
        headers.set("cache-control", "no-store")?;
    }
    Ok(resp.with_headers(headers))
}

#[cfg(target_arch = "wasm32")]
async fn view(
    mut req: worker::Request,
    env: &worker::Env,
    url: &worker::Url,
) -> worker::Result<worker::Response> {
    let token = url.path().trim_matches('/').to_string();
    if token.is_empty() {
        return respond(&serve::Reply {
            status: 404,
            html: page::not_found(),
            gaps: Vec::new(),
            has_proto: false,
        });
    }

    let docs = documents::Binding::new(env);
    let theme = theme();

    let reply = if req.method() == worker::Method::Post {
        let password = form::field(&req.text().await.unwrap_or_default(), "password");
        serve::from_unlock(docs.unlock(&token, &password).await, &theme)
    } else {
        serve::from_resolved(docs.resolve(&token).await, &theme)
    };
    respond(&reply)
}

/// Build the response, and **never set a cookie**: this is `view.`.
#[cfg(target_arch = "wasm32")]
fn respond(reply: &Reply) -> worker::Result<worker::Response> {
    for gap in &reply.gaps {
        worker::console_warn!("share page gap: {gap}");
    }
    let headers = worker::Headers::new();
    headers.set("content-type", "text/html; charset=utf-8")?;
    // A share page is public and indexable, but a gate is not the page.
    headers.set(
        "cache-control",
        if reply.status == 200 {
            "public, max-age=60"
        } else {
            "no-store"
        },
    )?;
    // Defence in depth behind the renderer's escaping: even if something got
    // through, nothing on this page may execute or be framed.
    headers.set("content-security-policy", &proto::csp(reply.has_proto))?;
    headers.set("x-content-type-options", "nosniff")?;
    headers.set("referrer-policy", "no-referrer")?;
    Ok(worker::Response::from_html(reply.html.clone())?
        .with_status(reply.status)
        .with_headers(headers))
}
