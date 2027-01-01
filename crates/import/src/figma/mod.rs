//! The Figma importer: REST API JSON in, document nodes and a report out
//! (0047, D-102: the REST API, never `.fig` parsing).
//!
//! This crate owns no I/O. [`FigmaApi`] is the seam the embedder implements:
//! the desktop with a blocking client and the keychain token, the Worker
//! with `fetch` and an env binding, the tests with recorded fixtures. The
//! pipeline is pure either way:
//!
//! 1. [`wants`] reads the file JSON and lists what else the import needs:
//!    image fill references and vector node ids.
//! 2. The embedder fetches those (or does not; everything degrades to a
//!    report entry) and names image bytes through `doc::assets::name_for`.
//! 3. [`map_file`] turns the JSON into [`Prepared`]: pages of nodes,
//!    component definitions, theme tokens, and the report.
//!
//! [`import_file`] drives all three over a [`FigmaApi`] for embedders that
//! can block; an async embedder calls the stages itself.

mod classes;
mod components;
mod map;
mod paint;
mod text;
mod tokens;
mod value;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::report::Report;

/// What the embedder fetches for the mapper.
///
/// Implementations live in the apps; fixtures implement it from recorded
/// JSON. Every method is fallible because every one is a network call
/// somewhere, and the defaults are the honest degraded answers.
pub trait FigmaApi {
    /// `GET /v1/files/:key`: the file document JSON.
    ///
    /// # Errors
    /// Whatever the transport cannot reach or the API refused.
    fn file(&mut self, key: &str) -> Result<String, ApiError>;

    /// The bytes behind image fills: `GET /v1/files/:key/images` gives the
    /// URL per `imageRef`, and the embedder downloads each.
    ///
    /// # Errors
    /// Whatever the transport cannot reach; a single missing image should
    /// be omitted from the result instead, and lands in the report.
    fn image_fills(&mut self, key: &str, refs: &[String]) -> Result<Vec<Image>, ApiError> {
        let _ = (key, refs);
        Ok(Vec::new())
    }

    /// Rendered SVG per vector node id: `GET /v1/images/:key?format=svg`.
    ///
    /// # Errors
    /// As [`FigmaApi::image_fills`]; a node the API would not render should
    /// be omitted, and arrives as a labelled placeholder.
    fn rendered_svgs(&mut self, key: &str, ids: &[String]) -> Result<Vec<(String, String)>, ApiError> {
        let _ = (key, ids);
        Ok(Vec::new())
    }

    /// `GET /v1/files/:key/variables/local`, where the plan allows it.
    /// `None` is a real answer: variables stay unresolved and fills fall
    /// back to their literal colours.
    ///
    /// # Errors
    /// As [`FigmaApi::file`].
    fn variables(&mut self, key: &str) -> Result<Option<String>, ApiError> {
        let _ = key;
        Ok(None)
    }
}

/// Why the embedder could not supply what the import needed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub message: String,
}

impl ApiError {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl core::fmt::Display for ApiError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// One downloaded image fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The `imageRef` the file JSON names.
    pub reference: String,
    pub bytes: Vec<u8>,
    /// `image/png` and kin; decides the asset's extension.
    pub content_type: String,
}

/// What else a file needs fetching before it can map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wants {
    /// Every `imageRef` behind an image fill, deduplicated.
    pub image_refs: Vec<String>,
    /// Every vector node worth rendering as SVG, in tree order.
    pub vector_ids: Vec<String>,
}

/// What the embedder resolved: image references to stored asset names, and
/// vector node ids to their rendered SVG markup. Anything missing maps to a
/// report entry rather than an error.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resources {
    pub images: BTreeMap<String, String>,
    pub svgs: BTreeMap<String, String>,
}

/// One node on the wire: the exact property bag and children a document
/// node carries, serialisable so a transport can hand a mapped import to
/// the tool that writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireNode {
    pub props: Vec<(String, String)>,
    pub children: Vec<WireNode>,
}

impl WireNode {
    #[must_use]
    pub fn from_node(node: &doc::jsx::Node) -> Self {
        Self {
            props: node
                .props()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            children: node.children().iter().map(Self::from_node).collect(),
        }
    }

    #[must_use]
    pub fn to_node(&self) -> doc::jsx::Node {
        let mut out = doc::jsx::Node::default();
        for (key, value) in &self.props {
            out.set(key, value);
        }
        for child in &self.children {
            out.push(child.to_node());
        }
        out
    }
}

/// One Figma page, mapped: its name and its top-level frames.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub name: String,
    pub frames: Vec<WireNode>,
}

/// One component definition: the name instances reference, and the printed
/// JSX frame a `#component` node stores as `prop:source`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Component {
    pub name: String,
    pub source: String,
}

/// A mapped import, ready to write into a document: everything but the
/// asset bytes, which ride separately in [`Outcome::assets`] because a
/// transport stores them out of band.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prepared {
    /// The Figma file's own name.
    pub name: String,
    pub pages: Vec<Page>,
    pub components: Vec<Component>,
    /// `--color-brand` to `#0D99FF`: the tokens the import adds.
    pub tokens: Vec<(String, String)>,
    pub report: Report,
}

/// One image asset the embedder stores: the content-addressed name the
/// mapped classes already reference, and the bytes behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Everything an import produced.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub prepared: Prepared,
    pub assets: Vec<Asset>,
}

/// The file key inside a figma.com URL (`/file/KEY/…`, `/design/KEY/…`), or
/// the input itself when it already looks like a key.
#[must_use]
pub fn file_key(input: &str) -> Option<String> {
    let input = input.trim();
    for marker in ["/file/", "/design/"] {
        if let Some(at) = input.find(marker) {
            let rest = &input[at + marker.len()..];
            let key: String = rest
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            return (!key.is_empty()).then_some(key);
        }
    }
    (!input.is_empty()
        && !input.contains("://")
        && input.chars().all(|c| c.is_ascii_alphanumeric()))
    .then(|| input.to_string())
}

/// What the file JSON needs fetched before mapping.
///
/// # Errors
/// When the payload is not JSON at all.
pub fn wants(file_json: &str) -> Result<Wants, ApiError> {
    let file: Value =
        serde_json::from_str(file_json).map_err(|_| ApiError::new("the file response was not JSON"))?;
    let mut out = Wants::default();
    let mut stack: Vec<&Value> = alloc::vec![file.get("document").unwrap_or(&Value::Null)];
    while let Some(node) = stack.pop() {
        for fill in value::items(node, "fills") {
            if value::text(fill, "type") == Some("IMAGE")
                && let Some(reference) = value::text(fill, "imageRef")
                && !out.image_refs.iter().any(|r| r == reference)
            {
                out.image_refs.push(reference.to_string());
            }
        }
        if matches!(
            value::text(node, "type"),
            Some("VECTOR" | "LINE" | "STAR" | "REGULAR_POLYGON" | "POLYGON" | "BOOLEAN_OPERATION")
        ) && !value::flag(node, "isMask", false)
        {
            out.vector_ids.push(value::id(node).to_string());
        }
        for child in value::items(node, "children") {
            stack.push(child);
        }
    }
    Ok(out)
}

/// The pure mapping: file JSON plus resolved resources into [`Prepared`].
///
/// # Errors
/// Only when the payload is not JSON at all; everything narrower degrades
/// to a report entry, which is the fuzz test's promise.
pub fn map_file(
    file_json: &str,
    resources: &Resources,
    variables_json: Option<&str>,
) -> Result<Prepared, ApiError> {
    let file: Value =
        serde_json::from_str(file_json).map_err(|_| ApiError::new("the file response was not JSON"))?;
    let mut ctx = map::Ctx {
        resources,
        tokens: tokens::Tokens::new(),
        report: Report::new(),
        styles: tokens::styles(&file),
        variables: BTreeMap::new(),
        components: components::Registry::default(),
    };
    if let Some(json) = variables_json {
        ctx.variables = tokens::variables(json, &mut ctx.tokens, &mut ctx.report);
    }

    let document = file.get("document").unwrap_or(&Value::Null);
    components::collect(document, &mut ctx);
    let pages = map::pages(document, &mut ctx);

    Ok(Prepared {
        name: value::text(&file, "name").unwrap_or("Figma import").to_string(),
        pages: pages
            .into_iter()
            .map(|(name, frames)| Page {
                name,
                frames: frames.iter().map(WireNode::from_node).collect(),
            })
            .collect(),
        components: ctx.components.list,
        tokens: ctx.tokens.list,
        report: ctx.report,
    })
}

/// The whole import over a [`FigmaApi`]: fetch, resolve, map.
///
/// # Errors
/// When the file itself cannot be fetched or read. Narrower failures (one
/// image, one render) degrade to report entries.
pub fn import_file(api: &mut impl FigmaApi, key: &str) -> Result<Outcome, ApiError> {
    let file_json = api.file(key)?;
    let wanted = wants(&file_json)?;

    let mut resources = Resources::default();
    let mut assets: Vec<Asset> = Vec::new();
    if !wanted.image_refs.is_empty() {
        for image in api.image_fills(key, &wanted.image_refs)? {
            let Some(name) = doc::assets::name_for(&image.bytes, &image.content_type) else {
                // No name means a type the pipeline refuses; the mapper
                // reports the missing reference.
                continue;
            };
            resources.images.insert(image.reference, name.clone());
            if !assets.iter().any(|a| a.name == name) {
                assets.push(Asset {
                    name,
                    content_type: image.content_type,
                    bytes: image.bytes,
                });
            }
        }
    }
    if !wanted.vector_ids.is_empty() {
        for (id, source) in api.rendered_svgs(key, &wanted.vector_ids)? {
            resources.svgs.insert(id, source);
        }
    }
    let variables = api.variables(key)?;

    let prepared = map_file(&file_json, &resources, variables.as_deref())?;
    Ok(Outcome { prepared, assets })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_file_key_reads_out_of_both_url_shapes_and_a_bare_key() {
        for url in [
            "https://www.figma.com/file/AbC123xyz/My-File?node-id=1-2",
            "https://www.figma.com/design/AbC123xyz/My-File",
            "AbC123xyz",
        ] {
            assert_eq!(file_key(url).as_deref(), Some("AbC123xyz"), "{url}");
        }
        assert_eq!(file_key("https://example.com/whatever"), None);
        assert_eq!(file_key(""), None);
    }

    #[test]
    fn a_wire_node_round_trips() {
        let mut node = doc::jsx::Node::element("div");
        node.set("class", "flex");
        node.push(doc::jsx::Node::text("hi"));
        let wire = WireNode::from_node(&node);
        assert_eq!(wire.to_node(), node);
    }

    #[test]
    fn wants_finds_images_and_vectors_once_each() {
        let json = serde_json::json!({
            "document": { "children": [ { "type": "CANVAS", "id": "0:1", "children": [
                { "type": "RECTANGLE", "id": "1:1",
                  "fills": [{ "type": "IMAGE", "imageRef": "abc" }] },
                { "type": "RECTANGLE", "id": "1:2",
                  "fills": [{ "type": "IMAGE", "imageRef": "abc" }] },
                { "type": "VECTOR", "id": "1:3" },
            ]}]}
        })
        .to_string();
        let wanted = wants(&json).expect("json");
        assert_eq!(wanted.image_refs, ["abc"]);
        assert_eq!(wanted.vector_ids, ["1:3"]);
        assert!(wants("not json").is_err());
    }
}
