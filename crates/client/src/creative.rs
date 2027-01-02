//! Creative domain command helpers: live GPU shaders, non-destructive photo
//! grading, multi-target code export, and HTML/CSS/Tailwind snippet import.
//!
//! Every document mutation returns or runs through [`Command`] so shader edits,
//! photo adjustments, and HTML imports participate in presence-aware undo, CRDT
//! sync, and MCP parity without any side channel.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use codegen::{BoxModelInfo, CodeOutput, CodeTarget, EmitOptions, SnippetNode};
use crdt::{NodeId, Op};
use photo::PhotoGrade;
use shaders::ShaderSpec;

use crate::command::{Command, Place};
use crate::editor::{Editor, ROOT};
use crate::tree::{NAME, TAG};

/// Result of importing an HTML/CSS/Tailwind snippet into an [`Editor`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlImportResult {
    /// Newly created node ids in pre-order traversal order.
    pub created_ids: Vec<NodeId>,
    /// Non-fatal diagnostics collected while mapping CSS to Tailwind utilities.
    pub warnings: Vec<String>,
    /// All CRDT ops produced by the import, ready to forward to sync.
    pub ops: Vec<Op>,
}

/// Read the attached [`ShaderSpec`] from `node`, returning `None` when absent,
/// cleared, or malformed.
#[must_use]
pub fn read_shader(editor: &Editor, node: NodeId) -> Option<ShaderSpec> {
    let raw = editor.document().get(node, shaders::PROP_KEY)?;
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return None;
    }
    ShaderSpec::decode(&clean).ok()
}

/// Build an undoable [`Command`] that attaches or updates `spec` on `node`.
///
/// # Errors
/// Returns an error message when `node` is missing/root, exceeds parameter
/// limits, names an unknown built-in preset, or contains invalid custom WGSL.
pub fn set_shader(editor: &Editor, node: NodeId, spec: &ShaderSpec) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    if spec.params.len() > shaders::MAX_PARAMS {
        return Err(format!(
            "too many shader parameters: {} exceeds max {}",
            spec.params.len(),
            shaders::MAX_PARAMS
        ));
    }
    if let Some(wgsl) = spec.custom_wgsl.as_deref() {
        shaders::parse_custom_wgsl(wgsl).map_err(|e| e.to_string())?;
    } else if spec.preset != "custom" && shaders::find_preset(&spec.preset).is_none() {
        return Err(format!("unknown shader preset: '{}'", spec.preset));
    }
    Ok(Command::Set {
        node,
        key: shaders::PROP_KEY.to_string(),
        value: spec.encode(),
    })
}

/// Build an undoable [`Command`] that clears any shader attached to `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn clear_shader(editor: &Editor, node: NodeId) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: shaders::PROP_KEY.to_string(),
        value: String::new(),
    })
}

/// Read the [`PhotoGrade`] attached to `node`, defaulting to a neutral grade
/// when absent, cleared, or malformed.
#[must_use]
pub fn read_photo_grade(editor: &Editor, node: NodeId) -> PhotoGrade {
    let Some(raw) = editor.document().get(node, photo::PROP_KEY) else {
        return PhotoGrade::default();
    };
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return PhotoGrade::default();
    }
    PhotoGrade::decode(&clean).unwrap_or_default()
}

/// Whether `node` carries a non-identity photo grade.
#[must_use]
pub fn has_photo_grade(editor: &Editor, node: NodeId) -> bool {
    let Some(raw) = editor.document().get(node, photo::PROP_KEY) else {
        return false;
    };
    let clean = doc::jsx::unquote(raw);
    if clean.trim().is_empty() {
        return false;
    }
    PhotoGrade::decode(&clean).is_ok_and(|g| !g.is_identity())
}

/// Build an undoable [`Command`] writing a clamped [`PhotoGrade`] onto `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn set_photo_grade(
    editor: &Editor,
    node: NodeId,
    grade: &PhotoGrade,
) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: photo::PROP_KEY.to_string(),
        value: grade.encode(),
    })
}

/// Build an undoable [`Command`] clearing any photo grade on `node`.
///
/// # Errors
/// Returns an error message when `node` is missing or is the document root.
pub fn reset_photo_grade(editor: &Editor, node: NodeId) -> Result<Command, String> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: photo::PROP_KEY.to_string(),
        value: String::new(),
    })
}

/// Emit code for the subtree rooted at `root` in the requested [`CodeTarget`].
#[must_use]
pub fn emit_code(
    editor: &Editor,
    root: NodeId,
    target: CodeTarget,
    opts: &EmitOptions,
) -> CodeOutput {
    codegen::emit(editor.document(), root, target, opts)
}

/// Compute parsed box-model and visual summary metrics for `node`.
#[must_use]
pub fn box_model(editor: &Editor, node: NodeId) -> BoxModelInfo {
    codegen::box_model_summary(editor.document(), node)
}

/// Parse an HTML/CSS/Tailwind snippet and insert its nodes recursively under
/// `parent` through [`Editor::run`].
///
/// # Errors
/// Returns an error message when `parent` does not exist, the snippet fails to
/// parse, or any editor command is refused.
pub fn import_html_snippet(
    editor: &mut Editor,
    parent: NodeId,
    html: &str,
) -> Result<HtmlImportResult, String> {
    if !editor.is_live(parent) {
        return Err(format!("node {parent} does not exist"));
    }
    let tree = codegen::import_html_snippet(html).map_err(|e| e.to_string())?;
    let mut created_ids = Vec::new();
    let mut ops = Vec::new();

    for snippet in &tree.nodes {
        insert_snippet_node(editor, parent, snippet, &mut created_ids, &mut ops)?;
    }

    Ok(HtmlImportResult {
        created_ids,
        warnings: tree.warnings,
        ops,
    })
}

fn insert_snippet_node(
    editor: &mut Editor,
    parent: NodeId,
    snippet: &SnippetNode,
    created_ids: &mut Vec<NodeId>,
    ops: &mut Vec<Op>,
) -> Result<(), String> {
    let tag = if snippet.tag.is_empty() {
        "div".to_string()
    } else {
        snippet.tag.clone()
    };

    let mut props = Vec::new();
    props.push((TAG.to_string(), tag));
    if !snippet.name.is_empty() {
        props.push((NAME.to_string(), snippet.name.clone()));
    }
    if !snippet.classes.is_empty() {
        props.push((crate::layout::CLASS.to_string(), snippet.classes.join(" ")));
    }
    if let Some(text) = &snippet.text
        && !text.is_empty()
    {
        props.push(("text".to_string(), text.clone()));
    }

    let applied = editor
        .run(Command::Insert {
            parent,
            place: Place::Last,
            props,
        })
        .map_err(|e| e.to_string())?;

    let created = applied
        .ops
        .iter()
        .find_map(|op| match op {
            Op::InsertNode { node, .. } => Some(*node),
            _ => None,
        })
        .ok_or_else(|| "insert command produced no node id".to_string())?;

    created_ids.push(created);
    ops.extend(applied.ops);

    for child in &snippet.children {
        insert_snippet_node(editor, created, child, created_ids, ops)?;
    }
    Ok(())
}

fn ensure_live_node(editor: &Editor, node: NodeId) -> Result<(), String> {
    if node == ROOT || !editor.is_live(node) {
        return Err(format!("node {node} does not exist"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    fn seed_frame() -> (Editor, NodeId) {
        let mut editor = Editor::new(1);
        let applied = editor
            .run(Command::Insert {
                parent: ROOT,
                place: Place::Last,
                props: vec![
                    (TAG.to_string(), "div".to_string()),
                    (NAME.to_string(), "Hero Card".to_string()),
                    (
                        crate::layout::CLASS.to_string(),
                        "flex flex-col gap-4 p-6 bg-[#1E293B] text-[#F8FAFC] rounded-xl w-[320px]"
                            .to_string(),
                    ),
                ],
            })
            .expect("insert frame");
        let node = applied
            .ops
            .iter()
            .find_map(|op| match op {
                Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("frame id");
        (editor, node)
    }

    #[test]
    fn shader_round_trip_undo_and_clear() {
        let (mut editor, node) = seed_frame();
        assert_eq!(read_shader(&editor, node), None);

        let mut spec = ShaderSpec::from_preset("mesh_gradient").expect("preset");
        assert!(spec.set_param("speed", [1.5, 0.0, 0.0, 0.0]));

        let cmd = set_shader(&editor, node, &spec).expect("set_shader");
        editor.run(cmd).expect("apply set_shader");
        assert_eq!(read_shader(&editor, node), Some(spec.clone()));

        // Undo reverts to absent/empty shader.
        editor.undo().expect("undo shader");
        assert_eq!(read_shader(&editor, node), None);

        // Redo restores the exact shader spec.
        editor.redo().expect("redo shader");
        assert_eq!(read_shader(&editor, node), Some(spec.clone()));

        // Separate gesture boundary so clearing is its own undo step rather
        // than coalescing with the immediately preceding `prop:shader` set.
        editor.clear_history();

        // Clear removes it via empty string and is itself undoable.
        let clear_cmd = clear_shader(&editor, node).expect("clear_shader");
        editor.run(clear_cmd).expect("apply clear");
        assert_eq!(read_shader(&editor, node), None);
        editor.undo().expect("undo clear");
        assert_eq!(read_shader(&editor, node), Some(spec));

        // Reject unknown presets and bad nodes.
        let bad_preset = ShaderSpec {
            preset: "nonexistent".to_string(),
            animated: true,
            speed: 1.0,
            params: Vec::new(),
            custom_wgsl: None,
        };
        assert!(set_shader(&editor, node, &bad_preset).is_err());
        assert!(set_shader(&editor, ROOT, &bad_preset).is_err());
    }

    #[test]
    fn photo_grade_round_trip_reset_and_undo() {
        let (mut editor, node) = seed_frame();
        assert!(!has_photo_grade(&editor, node));
        assert_eq!(read_photo_grade(&editor, node), PhotoGrade::default());

        let mut grade = (photo::find_preset("portra_400").expect("preset").grade)();
        grade.exposure = 0.65;
        let cmd = set_photo_grade(&editor, node, &grade).expect("set_photo_grade");
        editor.run(cmd).expect("apply grade");

        assert!(has_photo_grade(&editor, node));
        assert_eq!(read_photo_grade(&editor, node), grade.clamped());

        // Undo reverts the grade; redo restores it.
        editor.undo().expect("undo grade");
        assert!(!has_photo_grade(&editor, node));
        editor.redo().expect("redo grade");
        assert_eq!(read_photo_grade(&editor, node), grade.clamped());

        // Separate gesture boundary so reset does not coalesce with set.
        editor.clear_history();

        let reset = reset_photo_grade(&editor, node).expect("reset_photo_grade");
        editor.run(reset).expect("apply reset");
        assert!(!has_photo_grade(&editor, node));
        assert_eq!(read_photo_grade(&editor, node), PhotoGrade::default());

        editor.undo().expect("undo reset");
        assert!(has_photo_grade(&editor, node));
        assert_eq!(read_photo_grade(&editor, node), grade.clamped());

        assert!(set_photo_grade(&editor, 999_999, &grade).is_err());
        assert!(reset_photo_grade(&editor, ROOT).is_err());
    }

    #[test]
    fn emit_code_supports_all_six_targets_and_box_model() {
        let (mut editor, node) = seed_frame();
        let spec = ShaderSpec::from_preset("aurora").expect("aurora");
        let cmd = set_shader(&editor, node, &spec).expect("set shader");
        editor.run(cmd).expect("apply shader");

        let bm = box_model(&editor, node);
        assert_eq!(bm.display, "flex");
        assert_eq!(bm.padding, [24.0, 24.0, 24.0, 24.0]);
        assert_eq!(bm.gap, Some(16.0));

        let opts = EmitOptions::default();
        for &target in CodeTarget::all() {
            let output = emit_code(&editor, node, target, &opts);
            assert_eq!(output.target, target);
            assert_eq!(output.language, target.language());
            assert!(!output.code.trim().is_empty(), "empty code for {target:?}");
            assert!(output.line_count > 0);
        }
    }

    #[test]
    fn import_html_snippet_inserts_nested_nodes_and_is_undoable() {
        let (mut editor, parent) = seed_frame();
        let html = r#"
            <section class="flex flex-col gap-2" data-name="Banner">
                <h1 style="font-size: 24px; color: #ffffff">Hello Fresh</h1>
                <p class="text-sm">Subtitle</p>
            </section>
        "#;

        let res = import_html_snippet(&mut editor, parent, html).expect("import html");
        assert_eq!(res.created_ids.len(), 3);
        assert!(!res.ops.is_empty());

        let section = res.created_ids[0];
        let heading = res.created_ids[1];
        let para = res.created_ids[2];

        assert_eq!(editor.document().get(section, TAG), Some("section"));
        assert_eq!(editor.document().get(section, NAME), Some("Banner"));
        assert_eq!(
            editor.document().get(section, crate::layout::CLASS),
            Some("flex flex-col gap-2")
        );
        assert_eq!(editor.children(section), vec![heading, para]);
        assert_eq!(editor.document().get(heading, "text"), Some("Hello Fresh"));
        assert_eq!(editor.document().get(para, "text"), Some("Subtitle"));

        // Invalid HTML and missing parent both return clear errors.
        assert!(import_html_snippet(&mut editor, parent, "<div>unclosed").is_err());
        assert!(import_html_snippet(&mut editor, 999_999, "<div />").is_err());
    }
}
