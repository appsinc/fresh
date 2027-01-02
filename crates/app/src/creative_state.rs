//! Unified multi-mode creative editor state and live document actions.
//!
//! Coordinates the 6 top-bar editor modes (`Design`, `Vector`, `Photo`,
//! `Shaders`, `Motion`, `Code`) and routes every shader, photo grade, and
//! HTML/CSS import mutation through `client::creative` commands so undo,
//! CRDT sync, and MCP parity stay intact.

use crate::State;

/// Top-level creative workspace mode in the live editor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum EditorMode {
    #[default]
    Design,
    Vector,
    Photo,
    Shaders,
    Motion,
    Code,
}

impl EditorMode {
    /// All six editor modes in top-bar display order.
    #[must_use]
    pub(crate) const fn all() -> &'static [Self] {
        &[
            Self::Design,
            Self::Vector,
            Self::Photo,
            Self::Shaders,
            Self::Motion,
            Self::Code,
        ]
    }

    /// Human-readable tab label shown in the top mode bar.
    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Design => "Design",
            Self::Vector => "Vector",
            Self::Photo => "Photo",
            Self::Shaders => "Shaders",
            Self::Motion => "Motion",
            Self::Code => "Code",
        }
    }

    /// Stable Rune element key for this mode segment.
    #[must_use]
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Design => "mode-design",
            Self::Vector => "mode-vector",
            Self::Photo => "mode-photo",
            Self::Shaders => "mode-shaders",
            Self::Motion => "mode-motion",
            Self::Code => "mode-code",
        }
    }
}

/// Curated vibrant sRGB color swatches cycled when clicking a shader color chip.
const SHADER_SWATCHES: &[[f32; 4]] = &[
    [0.145, 0.388, 0.922, 1.0], // cobalt blue
    [0.086, 0.898, 0.620, 1.0], // aurora mint
    [0.545, 0.361, 0.965, 1.0], // electric violet
    [0.957, 0.247, 0.369, 1.0], // coral rose
    [0.980, 0.569, 0.149, 1.0], // solar amber
    [0.055, 0.647, 0.914, 1.0], // cyan sky
    [0.976, 0.800, 0.180, 1.0], // warm gold
    [0.051, 0.071, 0.129, 1.0], // midnight ink
];

/// State owned by the unified creative modes (Shaders, Photo, Code).
pub(crate) struct CreativeState {
    pub mode: EditorMode,
    pub shader_playing: bool,
    pub shader_custom_open: bool,
    pub shader_wgsl: rune::TextEdit,
    pub shader_error: Option<String>,
    pub code_target: codegen::CodeTarget,
    pub html_import_open: bool,
    pub html_import_text: rune::TextEdit,
    pub html_import_status: Option<String>,
    pub copied_code_at: Option<f64>,
}

impl Default for CreativeState {
    fn default() -> Self {
        Self {
            mode: EditorMode::Design,
            shader_playing: true,
            shader_custom_open: false,
            shader_wgsl: rune::TextEdit::default(),
            shader_error: None,
            code_target: codegen::CodeTarget::ReactTailwind,
            html_import_open: false,
            html_import_text: rune::TextEdit::default(),
            html_import_status: None,
            copied_code_at: None,
        }
    }
}

impl State {
    /// Switch the active top-bar editor mode.
    pub(crate) fn set_editor_mode(&mut self, mode: EditorMode) {
        self.creative.mode = mode;
        self.edits += 1;
    }

    /// Run a creative command against the document and mirror its ops to MCP.
    fn run_creative_command(&mut self, command: client::Command) -> bool {
        if let Ok(applied) = self.doc.run(command) {
            self.agent.record(&applied.ops);
            self.edits += 1;
            true
        } else {
            false
        }
    }

    /// Apply a built-in GPU shader preset by id to the selected node.
    pub(crate) fn apply_shader_preset(&mut self, preset_id: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(spec) = shaders::ShaderSpec::from_preset(preset_id) else {
            return;
        };
        match client::creative::set_shader(&self.doc.editor, node, &spec) {
            Ok(cmd) => {
                self.creative.shader_error = None;
                self.run_creative_command(cmd);
            }
            Err(err) => {
                self.creative.shader_error = Some(err);
                self.edits += 1;
            }
        }
    }

    /// Nudge a Float or Vec2.x parameter on the selected node's shader.
    pub(crate) fn nudge_shader_param(&mut self, param_name: &str, delta: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut spec) = client::creative::read_shader(&self.doc.editor, node) else {
            return;
        };
        let Some(param) = spec.get_param(param_name).cloned() else {
            return;
        };
        let mut next = param.value;
        next[0] = (next[0] + delta).clamp(param.min, param.max);
        if spec.set_param(param_name, next)
            && let Ok(cmd) = client::creative::set_shader(&self.doc.editor, node, &spec)
        {
            self.creative.shader_error = None;
            self.run_creative_command(cmd);
        }
    }

    /// Toggle a Bool parameter (`0.0 <-> 1.0`) on the selected node's shader.
    pub(crate) fn toggle_shader_bool(&mut self, param_name: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut spec) = client::creative::read_shader(&self.doc.editor, node) else {
            return;
        };
        let Some(param) = spec.get_param(param_name).cloned() else {
            return;
        };
        let toggled = if param.value[0] >= 0.5 { 0.0 } else { 1.0 };
        if spec.set_param(param_name, [toggled, 0.0, 0.0, 0.0])
            && let Ok(cmd) = client::creative::set_shader(&self.doc.editor, node, &spec)
        {
            self.creative.shader_error = None;
            self.run_creative_command(cmd);
        }
    }

    /// Cycle an Enum parameter on the selected node's shader.
    pub(crate) fn cycle_shader_enum(&mut self, param_name: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut spec) = client::creative::read_shader(&self.doc.editor, node) else {
            return;
        };
        let Some(param) = spec.get_param(param_name).cloned() else {
            return;
        };
        if param.choices.is_empty() {
            return;
        }
        let current = (param.value[0].round() as usize) % param.choices.len();
        let next = (current + 1) % param.choices.len();
        if spec.set_param(param_name, [next as f32, 0.0, 0.0, 0.0])
            && let Ok(cmd) = client::creative::set_shader(&self.doc.editor, node, &spec)
        {
            self.creative.shader_error = None;
            self.run_creative_command(cmd);
        }
    }

    /// Cycle a Color parameter through curated vibrant sRGB swatches.
    pub(crate) fn cycle_shader_color(&mut self, param_name: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(mut spec) = client::creative::read_shader(&self.doc.editor, node) else {
            return;
        };
        let Some(param) = spec.get_param(param_name).cloned() else {
            return;
        };
        let cur = param.value;
        let closest = SHADER_SWATCHES
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let da =
                    (a[0] - cur[0]).powi(2) + (a[1] - cur[1]).powi(2) + (a[2] - cur[2]).powi(2);
                let db =
                    (b[0] - cur[0]).powi(2) + (b[1] - cur[1]).powi(2) + (b[2] - cur[2]).powi(2);
                da.total_cmp(&db)
            })
            .map_or(0, |(idx, _)| idx);
        let next = SHADER_SWATCHES[(closest + 1) % SHADER_SWATCHES.len()];
        if spec.set_param(param_name, next)
            && let Ok(cmd) = client::creative::set_shader(&self.doc.editor, node, &spec)
        {
            self.creative.shader_error = None;
            self.run_creative_command(cmd);
        }
    }

    /// Toggle the custom WGSL drawer and seed starter source if empty.
    pub(crate) fn toggle_shader_custom(&mut self) {
        self.creative.shader_custom_open = !self.creative.shader_custom_open;
        if self.creative.shader_custom_open && self.creative.shader_wgsl.text.trim().is_empty() {
            let starter = self
                .doc
                .editor
                .selection()
                .key()
                .and_then(|node| client::creative::read_shader(&self.doc.editor, node))
                .and_then(|spec| {
                    spec.custom_wgsl.or_else(|| {
                        shaders::find_preset(&spec.preset).map(|p| p.starter_wgsl.to_owned())
                    })
                })
                .or_else(|| {
                    shaders::find_preset("mesh_gradient").map(|p| p.starter_wgsl.to_owned())
                })
                .unwrap_or_default();
            self.creative.shader_wgsl = rune::TextEdit::new(starter);
        }
        self.edits += 1;
    }

    /// Validate custom WGSL source and attach it to the selected node.
    pub(crate) fn apply_custom_shader_wgsl(&mut self) {
        let source = self.creative.shader_wgsl.text.clone();
        if let Err(err) = shaders::parse_custom_wgsl(&source) {
            self.creative.shader_error = Some(err.to_string());
            self.edits += 1;
            return;
        }
        let Some(node) = self.doc.editor.selection().key() else {
            self.creative.shader_error = Some("Select a layer before applying WGSL.".to_owned());
            self.edits += 1;
            return;
        };
        let spec = match shaders::ShaderSpec::from_custom_wgsl(&source) {
            Ok(spec) => spec,
            Err(err) => {
                self.creative.shader_error = Some(err.to_string());
                self.edits += 1;
                return;
            }
        };
        match client::creative::set_shader(&self.doc.editor, node, &spec) {
            Ok(cmd) => {
                self.creative.shader_error = None;
                self.run_creative_command(cmd);
            }
            Err(err) => {
                self.creative.shader_error = Some(err);
                self.edits += 1;
            }
        }
    }

    /// Clear any GPU shader fill on the selected node.
    pub(crate) fn clear_node_shader(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        if let Ok(cmd) = client::creative::clear_shader(&self.doc.editor, node) {
            self.creative.shader_error = None;
            self.run_creative_command(cmd);
        }
    }

    /// Play or pause live shader clock animation.
    pub(crate) fn toggle_shader_playing(&mut self) {
        self.creative.shader_playing = !self.creative.shader_playing;
        self.edits += 1;
    }

    /// Apply a built-in non-destructive film/editorial photo preset to the selected node.
    pub(crate) fn apply_photo_preset(&mut self, preset_id: &str) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let Some(preset) = photo::find_preset(preset_id) else {
            return;
        };
        let grade = (preset.grade)();
        if let Ok(cmd) = client::creative::set_photo_grade(&self.doc.editor, node, &grade) {
            self.run_creative_command(cmd);
        }
    }

    /// Adjust one named numeric field on the selected node's photo grade.
    pub(crate) fn nudge_photo_field(&mut self, field: &str, delta: f32) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grade = client::creative::read_photo_grade(&self.doc.editor, node);
        match field {
            "exposure" => grade.exposure += delta,
            "contrast" => grade.contrast += delta,
            "highlights" => grade.highlights += delta,
            "shadows" => grade.shadows += delta,
            "whites" => grade.whites += delta,
            "blacks" => grade.blacks += delta,
            "temperature" => grade.temperature += delta,
            "tint" => grade.tint += delta,
            "vibrance" => grade.vibrance += delta,
            "saturation" => grade.saturation += delta,
            "hue" => grade.hue += delta,
            "clarity" => grade.clarity += delta,
            "sharpen" => grade.sharpen += delta,
            "vignette" => grade.vignette += delta,
            "grain" => grade.grain += delta,
            "fade" => grade.fade += delta,
            "split_balance" => grade.split_balance += delta,
            "straighten" => {
                let crop = grade.crop.get_or_insert_with(photo::CropRect::full);
                crop.angle_deg += delta;
            }
            _ => return,
        }
        let clamped = grade.clamped();
        if let Ok(cmd) = client::creative::set_photo_grade(&self.doc.editor, node, &clamped) {
            self.run_creative_command(cmd);
        }
    }

    /// Toggle the before/after split comparator between `None` and `Some(0.5)`.
    pub(crate) fn toggle_photo_before_after(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grade = client::creative::read_photo_grade(&self.doc.editor, node);
        grade.before_after = if grade.before_after.is_some() {
            None
        } else {
            Some(0.5)
        };
        let clamped = grade.clamped();
        if let Ok(cmd) = client::creative::set_photo_grade(&self.doc.editor, node, &clamped) {
            self.run_creative_command(cmd);
        }
    }

    /// Set the non-destructive crop aspect ratio preset on the selected node.
    pub(crate) fn set_photo_crop_aspect(&mut self, aspect: photo::AspectPreset) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        let mut grade = client::creative::read_photo_grade(&self.doc.editor, node);
        let angle = grade.crop.map_or(0.0, |c| c.angle_deg);
        let mut crop = photo::CropRect::fit_aspect(aspect, 1600.0, 1000.0);
        crop.angle_deg = angle;
        grade.crop = Some(crop);
        let clamped = grade.clamped();
        if let Ok(cmd) = client::creative::set_photo_grade(&self.doc.editor, node, &clamped) {
            self.run_creative_command(cmd);
        }
    }

    /// Reset all photo grading adjustments on the selected node back to neutral.
    pub(crate) fn reset_node_photo_grade(&mut self) {
        let Some(node) = self.doc.editor.selection().key() else {
            return;
        };
        if let Ok(cmd) = client::creative::reset_photo_grade(&self.doc.editor, node) {
            self.run_creative_command(cmd);
        }
    }

    /// Switch the active Code Mode output target.
    pub(crate) fn set_code_target(&mut self, target: codegen::CodeTarget) {
        self.creative.code_target = target;
        self.edits += 1;
    }

    /// Compute code output for the selected node, falling back to the active page.
    #[must_use]
    pub(crate) fn generated_code(&self) -> Option<codegen::CodeOutput> {
        let root = self
            .doc
            .editor
            .selection()
            .key()
            .or_else(|| self.active_page())?;
        Some(client::creative::emit_code(
            &self.doc.editor,
            root,
            self.creative.code_target,
            &codegen::EmitOptions::default(),
        ))
    }

    /// Record a copy of generated code (for headless/scripted calls without a `Tx`).
    pub(crate) fn copy_generated_code(&mut self) -> Option<String> {
        let output = self.generated_code()?;
        self.copied = Some(("code".to_owned(), self.clock));
        self.creative.copied_code_at = Some(self.clock);
        self.toast(
            crate::toast::Tone::Accent,
            format!("Copied {}", output.target.label()),
            format!(
                "{} line{} ready",
                output.line_count,
                if output.line_count == 1 { "" } else { "s" }
            ),
        );
        Some(output.code)
    }

    /// Copy generated code onto the OS clipboard via `Tx::copy`.
    pub(crate) fn copy_generated_code_tx(&mut self, tx: &mut rune::Tx) {
        if let Some(code) = self.copy_generated_code() {
            tx.copy(code);
        }
    }

    /// Parse the HTML/CSS/Tailwind snippet in the Code panel and insert layers into the document.
    pub(crate) fn import_html_from_panel(&mut self) {
        let Some(parent) = self
            .doc
            .editor
            .selection()
            .key()
            .or_else(|| self.active_page())
        else {
            self.creative.html_import_status = Some("No target container available.".to_owned());
            self.edits += 1;
            return;
        };
        let snippet = self.creative.html_import_text.text.clone();
        if snippet.trim().is_empty() {
            self.creative.html_import_status =
                Some("Paste an HTML or Tailwind snippet first.".to_owned());
            self.edits += 1;
            return;
        }
        match client::creative::import_html_snippet(&mut self.doc.editor, parent, &snippet) {
            Ok(res) => {
                self.agent.record(&res.ops);
                if let Some(&first) = res.created_ids.first() {
                    self.doc.editor.selection_mut().select(first);
                }
                let count = res.created_ids.len();
                let mut msg = format!(
                    "Inserted {count} layer{}.",
                    if count == 1 { "" } else { "s" }
                );
                if !res.warnings.is_empty() {
                    msg.push_str(&format!(" {} note(s).", res.warnings.len()));
                }
                self.creative.html_import_status = Some(msg);
                self.edits += 1;
            }
            Err(err) => {
                self.creative.html_import_status = Some(format!("Import error: {err}"));
                self.edits += 1;
            }
        }
    }

    /// Whether any live node on the active page carries an animated GPU shader.
    #[must_use]
    pub(crate) fn has_animated_shaders(&self) -> bool {
        let Some(page) = self.active_page() else {
            return false;
        };
        let mut stack = vec![page];
        while let Some(node) = stack.pop() {
            if client::creative::read_shader(&self.doc.editor, node)
                .is_some_and(|spec| spec.animated)
            {
                return true;
            }
            stack.extend(self.doc.editor.children(node));
        }
        false
    }
}
