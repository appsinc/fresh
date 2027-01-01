//! Shared helpers for the Figma fixture suites.
#![allow(
    dead_code,
    reason = "each suite uses its own slice of the shared helpers"
)]

use import::figma::{ApiError, FigmaApi, Image, Prepared, WireNode};

/// The four recorded REST documents, plus local variables.
pub(crate) const AUTO_LAYOUT: &str = include_str!("../fixtures/auto-layout.json");
pub(crate) const ABSOLUTE_EFFECTS: &str = include_str!("../fixtures/absolute-effects.json");
pub(crate) const COMPONENTS: &str = include_str!("../fixtures/components.json");
pub(crate) const IMAGES_VECTORS: &str = include_str!("../fixtures/images-vectors.json");
pub(crate) const VARIABLES: &str = include_str!("../fixtures/variables-local.json");

/// A recorded API: the file JSON plus whatever the test supplies for the
/// other endpoints.
#[derive(Default)]
pub(crate) struct FixtureApi {
    pub(crate) file_json: String,
    pub(crate) images: Vec<Image>,
    pub(crate) svgs: Vec<(String, String)>,
    pub(crate) variables: Option<String>,
}

impl FigmaApi for FixtureApi {
    fn file(&mut self, _key: &str) -> Result<String, ApiError> {
        Ok(self.file_json.clone())
    }

    fn image_fills(&mut self, _key: &str, refs: &[String]) -> Result<Vec<Image>, ApiError> {
        Ok(self
            .images
            .iter()
            .filter(|image| refs.contains(&image.reference))
            .cloned()
            .collect())
    }

    fn rendered_svgs(
        &mut self,
        _key: &str,
        ids: &[String],
    ) -> Result<Vec<(String, String)>, ApiError> {
        Ok(self
            .svgs
            .iter()
            .filter(|(id, _)| ids.contains(id))
            .cloned()
            .collect())
    }

    fn variables(&mut self, _key: &str) -> Result<Option<String>, ApiError> {
        Ok(self.variables.clone())
    }
}

/// The node wearing this layer name, anywhere in the prepared pages.
pub(crate) fn by_name<'a>(prepared: &'a Prepared, name: &str) -> &'a WireNode {
    fn find<'a>(node: &'a WireNode, name: &str) -> Option<&'a WireNode> {
        if node
            .props
            .iter()
            .any(|(k, v)| k == "prop:name" && v == name)
        {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, name))
    }
    prepared
        .pages
        .iter()
        .flat_map(|page| &page.frames)
        .find_map(|frame| find(frame, name))
        .unwrap_or_else(|| panic!("no node named {name:?}"))
}

/// One node property.
pub(crate) fn prop<'a>(node: &'a WireNode, key: &str) -> Option<&'a str> {
    node.props
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// The node's class tokens, sorted, so a test asserts the set rather than
/// the canonical order (which is `doc::class`'s concern, not the mapper's).
pub(crate) fn classes(node: &WireNode) -> Vec<String> {
    let mut out: Vec<String> = prop(node, "class")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    out.sort();
    out
}

/// Assert a node's exact class set.
pub(crate) fn assert_classes(node: &WireNode, expected: &[&str]) {
    let mut wanted: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
    wanted.sort();
    assert_eq!(classes(node), wanted, "for {:?}", prop(node, "prop:name"));
}

/// Every class across the prepared pages parses clean against the theme the
/// import built: the gate means a reject can never land on a node, and this
/// asserts the fixtures never even needed it.
pub(crate) fn assert_all_classes_parse(prepared: &Prepared) {
    let mut css = String::from("@theme {\n");
    for (name, value) in &prepared.tokens {
        css.push_str(&format!("  {name}: {value};\n"));
    }
    css.push_str("}\n");
    let theme = doc::theme::Theme::parse(&css);
    fn walk(node: &WireNode, theme: &doc::theme::Theme) {
        if let Some(class) = node
            .props
            .iter()
            .find(|(k, _)| k == "class")
            .map(|(_, v)| v)
        {
            let (_, report) = doc::class::parse(class, theme);
            assert!(
                report.rejects().is_empty(),
                "rejected: {:?} in {class:?}",
                report.rejects()
            );
        }
        for child in &node.children {
            walk(child, theme);
        }
    }
    for page in &prepared.pages {
        for frame in &page.frames {
            walk(frame, &theme);
        }
    }
}
