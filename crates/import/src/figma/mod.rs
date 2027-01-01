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

mod autolayout;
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
    fn rendered_svgs(
        &mut self,
        key: &str,
        ids: &[String],
    ) -> Result<Vec<(String, String)>, ApiError> {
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

/// Optional post-processing during mapping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    /// Run pure-absolute frames with known bounding boxes through
    /// `doc::autolayout::plan()`. Frames that pass gain inferred flex/band
    /// classes; frames that refuse stay absolute with a report entry.
    pub convert_auto_layout: bool,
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
    let file: Value = serde_json::from_str(file_json)
        .map_err(|_| ApiError::new("the file response was not JSON"))?;
    let mut out = Wants::default();
    let mut stack: Vec<&Value> = alloc::vec![file.get("document").unwrap_or(&Value::Null)];
    while let Some(node) = stack.pop() {
        if value::flag(node, "isMask", false) {
            continue;
        }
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
        ) {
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
    map_file_with(file_json, resources, variables_json, Options::default())
}

/// The pure mapping with explicit [`Options`].
///
/// # Errors
/// Only when the payload is not JSON at all; everything narrower degrades
/// to a report entry, which is the fuzz test's promise.
pub fn map_file_with(
    file_json: &str,
    resources: &Resources,
    variables_json: Option<&str>,
    options: Options,
) -> Result<Prepared, ApiError> {
    let file: Value = serde_json::from_str(file_json)
        .map_err(|_| ApiError::new("the file response was not JSON"))?;
    let mut ctx = map::Ctx {
        resources,
        tokens: tokens::Tokens::new(),
        report: Report::new(),
        styles: tokens::styles(&file),
        style_tokens: BTreeMap::new(),
        variables: BTreeMap::new(),
        components: components::Registry::default(),
        convert_auto_layout: options.convert_auto_layout,
    };
    if let Some(json) = variables_json {
        ctx.variables = tokens::variables(json, &mut ctx.tokens, &mut ctx.report);
    }

    let document = file.get("document").unwrap_or(&Value::Null);
    components::collect(document, &mut ctx);
    let pages = map::pages(document, &mut ctx);

    Ok(Prepared {
        name: value::text(&file, "name")
            .unwrap_or("Figma import")
            .to_string(),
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
/// image, one render, or variables returning 403/unsupported) degrade to
/// report entries.
pub fn import_file(api: &mut impl FigmaApi, key: &str) -> Result<Outcome, ApiError> {
    import_file_with(api, key, Options::default())
}

/// The whole import over a [`FigmaApi`] with explicit [`Options`].
///
/// # Errors
/// When the file itself cannot be fetched or read. Narrower failures (one
/// image, one render, or variables returning 403/unsupported) degrade to
/// report entries.
pub fn import_file_with(
    api: &mut impl FigmaApi,
    key: &str,
    options: Options,
) -> Result<Outcome, ApiError> {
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
    let (variables, variables_error) = match api.variables(key) {
        Ok(json) => (json, None),
        Err(err) => (None, Some(err.message)),
    };

    let mut prepared = map_file_with(&file_json, &resources, variables.as_deref(), options)?;
    if let Some(reason) = variables_error {
        prepared.report.push(
            "variables",
            "variables/local",
            crate::report::Disposition::Dropped {
                reason: alloc::format!(
                    "variables could not be fetched ({reason}); fills keep their literal colours"
                ),
            },
        );
    }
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

    #[test]
    fn wants_skips_mask_nodes_and_their_children() {
        let json = serde_json::json!({
            "document": { "children": [ { "type": "CANVAS", "id": "0:1", "children": [
                {
                    "type": "GROUP",
                    "id": "1:1",
                    "isMask": true,
                    "fills": [{ "type": "IMAGE", "imageRef": "masked-ref" }],
                    "children": [
                        {
                            "type": "RECTANGLE",
                            "id": "1:2",
                            "fills": [{ "type": "IMAGE", "imageRef": "child-ref" }]
                        },
                        { "type": "VECTOR", "id": "1:3" }
                    ]
                },
                {
                    "type": "RECTANGLE",
                    "id": "1:4",
                    "fills": [{ "type": "IMAGE", "imageRef": "visible-ref" }]
                }
            ]}]}
        })
        .to_string();
        let wanted = wants(&json).expect("json");
        assert_eq!(wanted.image_refs, ["visible-ref"]);
        assert!(wanted.vector_ids.is_empty());
    }

    #[test]
    fn import_file_degrades_variables_errors_and_propagates_file_errors() {
        struct Stub {
            file: Result<String, ApiError>,
            vars: Result<Option<String>, ApiError>,
        }
        impl FigmaApi for Stub {
            fn file(&mut self, _key: &str) -> Result<String, ApiError> {
                self.file.clone()
            }
            fn variables(&mut self, _key: &str) -> Result<Option<String>, ApiError> {
                self.vars.clone()
            }
        }

        let mut failing_file = Stub {
            file: Err(ApiError::new("404 not found")),
            vars: Ok(None),
        };
        assert!(import_file(&mut failing_file, "abc").is_err());

        let doc = serde_json::json!({
            "name": "Test",
            "document": { "children": [ { "type": "CANVAS", "id": "0:1", "name": "P", "children": [
                {
                    "type": "RECTANGLE",
                    "id": "1:1",
                    "name": "Box",
                    "absoluteBoundingBox": { "x": 0, "y": 0, "width": 100, "height": 50 },
                    "fills": [{ "type": "SOLID", "color": { "r": 1.0, "g": 0.0, "b": 0.0, "a": 1.0 } }]
                }
            ]}]}
        })
        .to_string();
        let mut forbidden_vars = Stub {
            file: Ok(doc),
            vars: Err(ApiError::new("403 forbidden")),
        };
        let outcome = import_file(&mut forbidden_vars, "abc").expect("degrades cleanly");
        assert_eq!(outcome.prepared.pages.len(), 1);
        assert!(outcome.prepared.report.entries.iter().any(|entry| {
            entry.node == "variables"
                && matches!(
                    &entry.disposition,
                    crate::report::Disposition::Dropped { reason } if reason.contains("403 forbidden")
                )
        }));
    }

    #[test]
    fn audited_paint_and_component_fixes_hold() {
        let json = serde_json::json!({
            "name": "Audit",
            "document": { "children": [ { "type": "CANVAS", "id": "0:1", "name": "P", "children": [
                {
                    "type": "RECTANGLE",
                    "id": "1:1",
                    "name": "ZeroStroke",
                    "absoluteBoundingBox": { "x": 0, "y": 0, "width": 40, "height": 40 },
                    "strokes": [{ "type": "SOLID", "color": { "r": 0.0, "g": 0.0, "b": 0.0, "a": 1.0 } }],
                    "individualStrokeWeights": { "top": 0, "right": 0, "bottom": 0, "left": 0 },
                    "strokeAlign": "OUTSIDE",
                    "strokeDashes": [4, 4]
                },
                {
                    "type": "RECTANGLE",
                    "id": "1:2",
                    "name": "Cropped",
                    "absoluteBoundingBox": { "x": 50, "y": 0, "width": 40, "height": 40 },
                    "fills": [{ "type": "IMAGE", "scaleMode": "CROP", "imageRef": "img-crop" }]
                },
                {
                    "type": "RECTANGLE",
                    "id": "1:3",
                    "name": "StyleA",
                    "styles": { "fill": "S:1" },
                    "absoluteBoundingBox": { "x": 100, "y": 0, "width": 40, "height": 40 },
                    "fills": [{ "type": "SOLID", "color": { "r": 0.1, "g": 0.2, "b": 0.3, "a": 1.0 } }]
                },
                {
                    "type": "RECTANGLE",
                    "id": "1:4",
                    "name": "StyleB",
                    "styles": { "fill": "S:1" },
                    "absoluteBoundingBox": { "x": 150, "y": 0, "width": 40, "height": 40 },
                    "fills": [{ "type": "SOLID", "color": { "r": 0.11, "g": 0.2, "b": 0.3, "a": 1.0 } }]
                },
                {
                    "type": "ELLIPSE",
                    "id": "1:5",
                    "name": "BareEllipse"
                },
                {
                    "type": "COMPONENT",
                    "id": "2:1",
                    "name": "Pill",
                    "absoluteBoundingBox": { "x": 0, "y": 60, "width": 60, "height": 24 },
                    "children": []
                },
                {
                    "type": "INSTANCE",
                    "id": "2:2",
                    "name": "PillInstance",
                    "componentId": "2:1",
                    "absoluteBoundingBox": { "x": 70, "y": 60, "width": 60, "height": 24 },
                    "overrides": [{ "id": "2:2;9:9", "overriddenFields": [] }]
                }
            ]}]},
            "styles": {
                "S:1": { "name": "Brand/Ink", "styleType": "FILL" }
            }
        })
        .to_string();

        let mut resources = Resources::default();
        resources.images.insert(
            "img-crop".to_string(),
            "assets/0123456789abcdef0123456789abcdef.png".to_string(),
        );
        let prepared = map_file(&json, &resources, None).expect("maps");
        let frames = &prepared.pages[0].frames;
        let class_of = |name: &str| {
            frames
                .iter()
                .find(|f| f.props.iter().any(|(k, v)| k == "prop:name" && v == name))
                .and_then(|f| {
                    f.props
                        .iter()
                        .find(|(k, _)| k == "class")
                        .map(|(_, v)| v.as_str())
                })
                .unwrap_or_default()
        };

        let zero_class = class_of("ZeroStroke");
        assert!(!zero_class.contains("border"), "{zero_class}");
        assert!(
            !prepared
                .report
                .entries
                .iter()
                .any(|e| e.node == "1:1" && e.item.contains("strokeAlign")),
            "{:#?}",
            prepared.report.entries
        );
        assert!(
            prepared
                .report
                .entries
                .iter()
                .any(|e| e.node == "1:2" && e.item == "scaleMode=CROP"),
            "{:#?}",
            prepared.report.entries
        );
        assert_eq!(
            prepared
                .tokens
                .iter()
                .filter(|(k, _)| k.starts_with("--color-brand-ink"))
                .count(),
            1,
            "{:?}",
            prepared.tokens
        );
        assert!(class_of("StyleA").contains("bg-brand-ink"));
        assert!(class_of("StyleB").contains("bg-brand-ink"));
        assert_eq!(class_of("BareEllipse"), "rounded-full");
        let inst = frames
            .iter()
            .find(|f| {
                f.props
                    .iter()
                    .any(|(k, v)| k == "prop:name" && v == "PillInstance")
            })
            .expect("instance");
        assert!(inst.props.iter().any(|(k, v)| k == "tag" && v == "Pill"));
    }

    #[test]
    fn variable_alpha_threshold_matches_paint_threshold() {
        let vars = serde_json::json!({
            "meta": {
                "variableCollections": {
                    "VC:1": { "name": "C", "defaultModeId": "m1", "modes": [{ "modeId": "m1" }] }
                },
                "variables": {
                    "V:1": {
                        "name": "AlmostOpaque",
                        "resolvedType": "COLOR",
                        "variableCollectionId": "VC:1",
                        "valuesByMode": { "m1": { "r": 1.0, "g": 0.0, "b": 0.0, "a": 0.9995 } }
                    }
                }
            }
        })
        .to_string();
        let mut tokens = tokens::Tokens::new();
        let mut report = Report::new();
        tokens::variables(&vars, &mut tokens, &mut report);
        assert_eq!(report.dropped(), 0, "{:#?}", report.entries);
    }
}
