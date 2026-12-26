//! What `view.` serves, end to end through the real renderer.
//!
//! These drive `serve::view` and `serve::unlock` — the same functions the Worker
//! calls — against the `Fixture` data source. What is **not** covered is the
//! service-binding call itself, which needs two API routes that do not exist
//! yet; everything above that line is exercised here.

use site::documents::Fixture;
use site::{serve, theme};

const FRAME: &str = r#"export default function Home() {
  return (
    <div className="flex flex-col gap-6 p-8 bg-bg">
      <h1 className="text-title font-semibold text-text">Checkout</h1>
      <p className="text-ui text-text-dim">Order summary</p>
    </div>
  );
}
"#;

fn fixture() -> Fixture {
    Fixture::new().open("opentoken", "Storefront", FRAME).gated(
        "gatedtoken",
        "Private",
        FRAME,
        "hunter2",
    )
}

#[test]
fn an_open_link_renders_the_document() {
    let reply = serve::view(&fixture(), &theme(), "opentoken");
    assert_eq!(reply.status, 200);
    assert!(reply.html.contains("<!doctype html>"));
    assert!(reply.html.contains("Checkout"), "the content is there");
    assert!(reply.html.contains("Storefront"), "and the file name");
    assert!(reply.html.contains("Rendered from JSX"));
}

/// *"No viewer app needed"* — the page must carry no script at all.
#[test]
fn a_share_page_ships_no_javascript() {
    let reply = serve::view(&fixture(), &theme(), "opentoken");
    let lowered = reply.html.to_lowercase();
    assert!(!lowered.contains("<script"), "zero wasm, zero script");
    assert!(!lowered.contains("onload"), "and no handler attributes");
    assert!(!lowered.contains(".wasm"));
}

/// The subset is compiled to real CSS, not shipped as class names and hope.
#[test]
fn the_tailwind_subset_becomes_real_css() {
    let reply = serve::view(&fixture(), &theme(), "opentoken");
    assert!(reply.html.contains("display:flex"), "{}", reply.html);
    assert!(reply.html.contains("flex-direction:column"));
    // `p-8` resolves through the theme's spacing scale rather than a guess.
    assert!(reply.html.contains("padding:24px"), "p-8 is --spacing-8");
    assert!(reply.html.contains("background-color:#141416"), "bg-bg");
    // 20px is `--text-title`, raised with the rest of the scale on
    // 2026-12-26. The literal is deliberate: deriving it from the token would
    // make this assertion agree with itself rather than with the stylesheet.
    assert!(reply.html.contains("font-size:20px"), "text-title");
}

/// A class the emitter cannot express is reported, never silently dropped —
/// the failure D-034 exists to prevent.
#[test]
fn an_unstyled_class_is_reported_rather_than_lost() {
    let frame = r#"export default function Home() {
  return (<div className="flex backdrop-hue-rotate-15" />);
}"#;
    let docs = Fixture::new().open("t", "File", frame);
    let reply = serve::view(&docs, &theme(), "t");
    assert_eq!(reply.status, 200);
    assert!(
        reply
            .gaps
            .iter()
            .any(|g| g.contains("backdrop-hue-rotate-15")),
        "the gap is visible to a developer: {:?}",
        reply.gaps
    );
}

// --- the password gate, D-66 ---------------------------------------------

#[test]
fn a_gated_link_shows_the_gate_and_names_nothing() {
    let reply = serve::view(&fixture(), &theme(), "gatedtoken");
    assert_eq!(reply.status, 401, "not 200: a gate is not the page");
    assert!(reply.html.contains("password protected"));
    assert!(
        !reply.html.contains("Private"),
        "the file is not described until the password is given — the name alone can be sensitive"
    );
    assert!(
        !reply.html.contains("Checkout"),
        "and certainly not its content"
    );
}

#[test]
fn the_right_password_opens_the_document() {
    let reply = serve::unlock(&fixture(), &theme(), "gatedtoken", "hunter2");
    assert_eq!(reply.status, 200);
    assert!(reply.html.contains("Checkout"));
    assert!(reply.html.contains("Private"));
}

#[test]
fn the_wrong_password_says_so_and_still_names_nothing() {
    let reply = serve::unlock(&fixture(), &theme(), "gatedtoken", "guess");
    assert_eq!(reply.status, 401);
    assert!(reply.html.contains("did not work"));
    assert!(!reply.html.contains("Private"));
}

/// A revoked link, an expired one and one that never existed are one answer.
/// Telling them apart tells a stranger that a file is behind the link they have.
#[test]
fn an_unknown_token_is_the_same_answer_as_a_revoked_one() {
    let reply = serve::view(&fixture(), &theme(), "nosuchtoken");
    assert_eq!(reply.status, 404);
    assert!(reply.html.contains("not available"));

    let posted = serve::unlock(&fixture(), &theme(), "nosuchtoken", "anything");
    assert_eq!(posted.status, 404);
    assert_eq!(
        posted.html, reply.html,
        "a password attempt at a bad token reveals nothing a GET would not"
    );
}

/// Never a blank page: a document that will not parse says why.
#[test]
fn an_unparseable_document_explains_itself() {
    let docs = Fixture::new().open(
        "t",
        "Broken",
        "export default function Broken() { return (<div>{a + b}</div>); }",
    );
    let reply = serve::view(&docs, &theme(), "t");
    assert_eq!(reply.status, 200, "the link resolved; the document did not");
    assert!(reply.html.contains("could not be displayed"));
    assert!(reply.html.contains("E-JSX-005"), "and names the rule");
    assert!(reply.html.len() > 200, "not a blank page");
}

// --- the hostname split, D-031 -------------------------------------------

#[test]
fn the_hostname_decides_the_origin_and_only_the_app_may_hold_a_session() {
    assert_eq!(serve::Host::of("view.freshdesign.ai"), serve::Host::View);
    assert_eq!(serve::Host::of("app.freshdesign.ai"), serve::Host::App);
    assert_eq!(serve::Host::of("app.freshdesign.ai:8799"), serve::Host::App);
    assert_eq!(serve::Host::of("freshdesign.ai"), serve::Host::Marketing);
    assert_eq!(
        serve::Host::of("freshdesign.ai:8799"),
        serve::Host::Marketing
    );

    assert!(serve::Host::of("app.freshdesign.ai").may_set_session_cookie());
    assert!(
        !serve::Host::of("view.freshdesign.ai").may_set_session_cookie(),
        "view. renders attacker-controlled content and must never hold the session"
    );
    assert!(
        !serve::Host::of("freshdesign.ai").may_set_session_cookie(),
        "the apex is marketing since the editor moved to app.; a cookie written \
         there would be inherited by every subdomain that follows"
    );
}

/// The gate posts a form and nothing else: no fetch, no JSON, no script.
#[test]
fn the_gate_is_a_plain_form() {
    let reply = serve::view(&fixture(), &theme(), "gatedtoken");
    assert!(reply.html.contains("<form method=\"post\">"));
    assert!(reply.html.contains("type=\"password\""));
    assert!(!reply.html.to_lowercase().contains("fetch("));
}
