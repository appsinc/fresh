//! An svg node's pixels: source plus resolved paint, rasterised once (0045).
//!
//! The canvas draws an svg node the way it draws an image fill: a textured
//! quad whose key names an entry in the renderer's atlas. The entry is this
//! module's: the node's markup is reassembled into a document
//! (`doc::jsx::svg::assemble`), recoloured from its `fill-*`/`stroke-*`
//! classes, rasterised through `rune-svg` at double density, and registered
//! with the asset store under a name hashed from **(source, resolved fill,
//! resolved stroke)**: so a recolour is a new texture and an unchanged
//! node costs a string compare per scan, never a raster.
//!
//! # How the recolour reaches the pixels
//!
//! Two routes, by what the source says:
//!
//! - **`currentColor` sources** (every icon library's convention): the
//!   resolved fill becomes `SvgOptions::current_color`, which is exactly
//!   what the CSS `color` property would do. When only a `stroke-*` class
//!   is set, that colour drives `current_color` instead, because a stroked
//!   icon says `stroke="currentColor"`. When both classes are set, fill
//!   wins the one slot: stated limit, one `currentColor` per raster.
//! - **Explicit-paint sources**: the resolved colours are injected as root
//!   `fill=`/`stroke=` attributes. Children with no paint of their own
//!   inherit the root's; children with explicit paints keep them, which is
//!   the stated limit of the naive injection.
//!
//! With no `fill-*` class at all, `currentColor` resolves to the document's
//! `ink` token, or the near-black `client::paint::text_colour` falls back
//! to: the same "ink, not nothing" stance text takes.

use client::Editor;
use crdt::NodeId;
use doc::resolve::Active;

/// One raster the scan owes the atlas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Job {
    /// The atlas name: `svg/<hash>.svg`, hashed over the assembled source
    /// and the resolved `currentColor`. Never enters a class string or the
    /// cache, so it cannot collide with a content-addressed asset.
    pub name: String,
    /// The complete recoloured document the rasteriser takes.
    pub source: String,
    /// What `currentColor` resolves to, straight RGBA8.
    pub current: [u8; 4],
}

/// The job an svg node owes, or `None` for any other node.
#[must_use]
pub(crate) fn job(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
) -> Option<Job> {
    let props = editor.document().properties(node);
    if !props.iter().any(|(k, v)| k == "tag" && v == "svg") {
        return None;
    }

    let paints = client::svg::paints_with(editor, node, active, library, theme);
    // "Ink, not nothing": the same fallback text paints with.
    let current_rgba = paints
        .fill
        .or(paints.stroke)
        .or_else(|| {
            theme
                .get(doc::theme::Namespace::Color, "ink")
                .and_then(client::paint::rgba)
        })
        .unwrap_or([0.1, 0.1, 0.11, 1.0]);
    let current = bytes(current_rgba);

    // The naive injection, only for sources that never say `currentColor`:
    // injecting a root fill over `fill="none" stroke="currentColor"` would
    // paint shapes the icon deliberately leaves hollow.
    let plain = doc::jsx::svg::assemble(&props, None, None)?;
    let (fill, stroke) = if plain.contains("currentColor") {
        (None, None)
    } else {
        (paints.fill.map(hex), paints.stroke.map(hex))
    };
    let source = doc::jsx::svg::assemble(&props, fill.as_deref(), stroke.as_deref())?;

    // Content-addressed like a real asset, hashed over everything that
    // changes the pixels; the `svg/` prefix keeps the domains apart.
    let mut hashed = source.clone().into_bytes();
    hashed.extend_from_slice(&current);
    let name = doc::assets::name_for(&hashed, "image/svg+xml")?;
    Some(Job {
        name: format!("svg/{name}"),
        source,
        current,
    })
}

/// The node's quad, keyed to the raster [`job`] names: what both flattens
/// push so the canvas and the export draw the same pixels. `Fill` fit, since
/// the raster was made at the node's own aspect.
#[must_use]
pub(crate) fn fill_of(
    editor: &Editor,
    node: NodeId,
    active: Active,
    library: &doc::jsx::Library,
    theme: &doc::Theme,
    opacity: f32,
) -> Option<canvas::ImageFill> {
    let job = job(editor, node, active, library, theme)?;
    Some(canvas::ImageFill {
        key: canvas::ImageKey::of(&job.name),
        fit: canvas::Fit::Fill,
        position: [0.5, 0.5],
        tile: false,
        opacity,
    })
}

/// A resolved colour as the attribute a root override writes.
fn hex(rgba: client::paint::Rgba) -> String {
    let [r, g, b, _] = bytes(rgba);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Straight RGBA8 from the resolved 0..=1 channels.
fn bytes(rgba: client::paint::Rgba) -> [u8; 4] {
    let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        channel(rgba[0]),
        channel(rgba[1]),
        channel(rgba[2]),
        channel(rgba[3]),
    ]
}

/// Every raster the open document owes: one [`Job`] per svg node, in id
/// order so the scan is deterministic.
#[must_use]
pub(crate) fn jobs(editor: &Editor, active: Active) -> Vec<Job> {
    let theme = crate::document::theme(editor);
    let library = client::component::library(editor);
    editor
        .document()
        .nodes()
        .into_iter()
        .filter_map(|node| job(editor, node, active, &library, &theme))
        .collect()
}

#[cfg(test)]
mod tests {
    const CURRENT: &str =
        r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M5 12h14"/></svg>"#;
    const PLAIN: &str = r#"<svg viewBox="0 0 24 24"><path d="M5 12h14"/></svg>"#;

    fn pasted(markup: &str, class: &str) -> (crate::State, crdt::NodeId) {
        let mut s = crate::live::fixture::empty_file();
        s.insert_frame(200.0, 100.0);
        let svg = doc::jsx::svg::read(markup).expect("reads");
        s.insert_svg(&svg);
        let node = s.doc.editor.selection().key().expect("selected");
        if !class.is_empty() {
            let current = s
                .doc
                .editor
                .document()
                .get(node, "class")
                .unwrap_or_default()
                .to_owned();
            s.doc
                .run(client::Command::Set {
                    node,
                    key: client::layout::CLASS.to_string(),
                    value: format!("{current} {class}"),
                })
                .expect("a class write");
        }
        (s, node)
    }

    fn job_for(s: &crate::State, node: crdt::NodeId) -> super::Job {
        let theme = crate::document::theme(&s.doc.editor);
        let library = client::component::library(&s.doc.editor);
        super::job(&s.doc.editor, node, s.active(), &library, &theme).expect("an svg job")
    }

    /// A currentColor source recolours through the option, not injection:
    /// the root keeps `fill="none"` so hollow shapes stay hollow.
    #[test]
    fn current_color_sources_recolour_through_the_option() {
        let (s, node) = pasted(CURRENT, "fill-[#17C964]");
        let job = job_for(&s, node);
        assert_eq!(job.current, [0x17, 0xC9, 0x64, 0xFF]);
        assert!(job.source.contains("fill=\"none\""), "{}", job.source);
        assert!(!job.source.contains("fill=\"#17C964\""), "{}", job.source);
    }

    /// A source with no currentColor gets the naive root injection.
    #[test]
    fn plain_sources_get_the_root_attribute_injection() {
        let (s, node) = pasted(PLAIN, "fill-[#17C964] stroke-[#0D99FF]");
        let job = job_for(&s, node);
        assert!(job.source.contains("fill=\"#17C964\""), "{}", job.source);
        assert!(job.source.contains("stroke=\"#0D99FF\""), "{}", job.source);
    }

    /// No fill class: currentColor falls back to the document ink, the
    /// same stance text takes, so a pasted icon is visible, not black on
    /// black or transparent.
    #[test]
    fn the_default_ink_is_the_documents() {
        let (s, node) = pasted(CURRENT, "");
        let job = job_for(&s, node);
        let theme = crate::document::theme(&s.doc.editor);
        let expected = theme
            .get(doc::theme::Namespace::Color, "ink")
            .and_then(client::paint::rgba)
            .map_or([26, 26, 28, 255], |c| {
                [
                    (c[0] * 255.0).round() as u8,
                    (c[1] * 255.0).round() as u8,
                    (c[2] * 255.0).round() as u8,
                    255,
                ]
            });
        assert_eq!(job.current, expected);
    }

    /// The name moves exactly when the pixels would: a recolour is a new
    /// raster, an unchanged node is the same name twice.
    #[test]
    fn the_name_is_content_addressed_over_source_and_paint() {
        let (s, node) = pasted(CURRENT, "");
        let first = job_for(&s, node);
        assert_eq!(first, job_for(&s, node), "same node, same name");
        assert!(first.name.starts_with("svg/"), "{}", first.name);

        let (recoloured, node2) = pasted(CURRENT, "fill-[#17C964]");
        assert_ne!(
            first.name,
            job_for(&recoloured, node2).name,
            "a recolour is a different raster",
        );
    }

    /// Both flattens key the quad to the job's name, so the canvas and the
    /// export draw the pixels the scan registered.
    #[test]
    fn the_flatten_keys_the_quad_to_the_raster() {
        let (s, node) = pasted(CURRENT, "fill-[#17C964]");
        let theme = crate::document::theme(&s.doc.editor);
        let library = client::component::library(&s.doc.editor);
        let fill =
            super::fill_of(&s.doc.editor, node, s.active(), &library, &theme, 1.0).expect("a quad");
        let job = job_for(&s, node);
        assert_eq!(fill.key, canvas::ImageKey::of(&job.name));
        assert_eq!(fill.fit, canvas::Fit::Fill);

        // And the document scan finds exactly this one job.
        assert_eq!(super::jobs(&s.doc.editor, s.active()), vec![job]);
    }
}
