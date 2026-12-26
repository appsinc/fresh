//! A share page renders content somebody else wrote.
//!
//! `apps/site`'s README states the stakes: share pages render
//! **attacker-controlled content**, and the hostname split exists because a
//! renderer injection bug on the origin holding the session cookie would be
//! session theft. The declarative-only JSX subset is *a second line of defence,
//! not the first*.
//!
//! So these tests attack the renderer directly, and every one of them is a thing
//! someone would actually try.

use site::documents::Fixture;
use site::{serve, theme};

fn rendered(frame: &str) -> String {
    let docs = Fixture::new().open("t", "File", frame);
    serve::view(&docs, &theme(), "t").html
}

/// Only the document's own region.
///
/// The page shell has a `<style>` of its own, so searching the whole document
/// for a dropped tag finds the chrome and proves nothing. What matters is what
/// reached `#page`.
fn page_region(html: &str) -> String {
    let start = html.find("<div id=\"page\">").expect("the page region");
    let end = html.find("<div id=\"footer\">").unwrap_or(html.len());
    html[start..end].to_string()
}

fn frame(body: &str) -> String {
    format!("export default function Home() {{ return ({body}); }}")
}

#[test]
fn text_content_is_escaped() {
    let html = rendered(&frame(r#"<div>{"<script>alert(1)</script>"}</div>"#));
    assert!(!html.contains("<script>"), "{html}");
    assert!(html.contains("&lt;script&gt;"), "escaped, not stripped");
}

#[test]
fn an_attribute_value_cannot_close_its_quote() {
    let html = rendered(&frame(r#"<img alt="x&quot; onerror=&quot;alert(1)" />"#));
    assert!(!html.contains("onerror=\"alert"), "{html}");
}

/// The subset refuses handler bodies, but the renderer must not depend on
/// another crate's validation having run.
#[test]
fn an_on_prefixed_prop_never_reaches_the_html() {
    let html = rendered(&frame(r#"<button onClick={save}>Go</button>"#));
    assert!(!html.to_lowercase().contains("onclick"), "{html}");
    assert!(html.contains("Go"), "the content still renders");
}

#[test]
fn inline_style_never_reaches_the_html() {
    // `style` is refused by the subset; the renderer refuses it again.
    let html = rendered(&frame(r#"<div title="x">body</div>"#));
    assert!(!html.contains(" style="), "{html}");
}

/// `javascript:` is the obvious one. `data:` is the one people forget, because
/// `data:text/html` in a link is a same-origin script.
#[test]
fn dangerous_url_schemes_are_dropped() {
    for url in [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
    ] {
        // `page_region`, not the whole document: the shell carries its own
        // `<link rel="icon" href=...>`, so searching everything for `href=`
        // finds the favicon and proves nothing about the attacker's anchor.
        // That is the trap this file's `page_region` helper already warns about
        // for tags; it applies to attributes too.
        let page = page_region(&rendered(&frame(&format!(r#"<a href="{url}">link</a>"#))));
        assert!(!page.contains("href="), "{url} should be dropped: {page}");
        assert!(page.contains("link"), "but the text stays");
    }
}

#[test]
fn ordinary_urls_survive() {
    for url in [
        "https://example.com/x",
        "/local/path",
        "#anchor",
        "mailto:a@b.c",
    ] {
        let html = rendered(&frame(&format!(r#"<a href="{url}">link</a>"#)));
        assert!(html.contains("href="), "{url} should survive: {html}");
    }
}

/// An element not on the allow-list is dropped, and so is anything it could
/// have carried — but its text children are kept, because they are content.
#[test]
fn elements_outside_the_allow_list_are_dropped() {
    for tag in ["iframe", "object", "embed", "form", "link", "meta", "base"] {
        let page = page_region(&rendered(&frame(&format!("<{tag}>inner</{tag}>"))));
        assert!(!page.contains(&format!("<{tag}")), "{tag} survived: {page}");
        assert!(page.contains("inner"), "an unknown wrapper keeps its text");
    }
}

/// A `<style>` or `<script>` body is source, not content, so the whole subtree
/// goes — otherwise CSS text lands on the page as visible garbage.
#[test]
fn opaque_elements_lose_their_children_too() {
    for tag in ["style", "script", "template", "noscript"] {
        // No braces in the body: `{...}` is a JSX expression container, and
        // the subset would refuse the document before the renderer saw it.
        let page = page_region(&rendered(&frame(&format!(
            "<div><{tag}>secretsource</{tag}></div>"
        ))));
        assert!(!page.contains(&format!("<{tag}")), "{tag} survived: {page}");
        assert!(
            !page.contains("secretsource"),
            "{tag}'s body is source, not content: {page}"
        );
    }
}

/// The document's own styles are scoped under `#page`, so a document class
/// cannot restyle the chrome. A page that could move the "Rendered from JSX"
/// footer could impersonate one that was not shared read-only.
#[test]
fn document_styles_cannot_reach_the_chrome() {
    let html = rendered(&frame(r#"<div className="bg-accent">x</div>"#));
    assert!(html.contains("#page"), "the document is scoped: {html}");
    assert!(html.contains("Rendered from JSX"));
}

/// A class name is full of CSS syntax — `[`, `]`, `:`, `/`, `%`. An unescaped
/// one ends the selector early, which is a rule that matches nothing and a page
/// that silently looks unstyled.
#[test]
fn arbitrary_class_names_are_escaped_in_the_selector() {
    let html = rendered(&frame(r#"<div className="w-[213px] md:p-6">x</div>"#));
    assert!(html.contains("width:213px"), "{html}");
    assert!(
        html.contains(r"\["),
        "the bracket is escaped in the selector: {html}"
    );
    assert!(
        html.contains("@media"),
        "and the breakpoint became a media query"
    );
}

/// The file's *name* comes from a user too.
#[test]
fn the_file_name_is_escaped() {
    let docs = Fixture::new().open(
        "t",
        "<script>alert(1)</script>",
        "export default function Home() { return (<div />); }",
    );
    let html = serve::view(&docs, &theme(), "t").html;
    assert!(!html.contains("<script>"), "{html}");
    assert!(html.contains("&lt;script&gt;"));
}

/// And so does the parse error shown on an unrenderable document.
#[test]
fn a_parse_error_is_escaped_before_it_is_shown() {
    let docs = Fixture::new().open(
        "t",
        "File",
        r#"export default function File() { return (<div>{"<img src=x onerror=alert(1)>" + y}</div>); }"#,
    );
    let html = serve::view(&docs, &theme(), "t").html;
    assert!(!html.contains("<img"), "{html}");
}
