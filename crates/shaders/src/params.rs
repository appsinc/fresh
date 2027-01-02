//! Shader parameter types, 256-byte uniform packing, and `data-shader` codec.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::presets::find_preset;
use crate::wgsl::parse_custom_wgsl;

/// Maximum number of `vec4<f32>` uniform slots supported per shader.
pub const MAX_PARAMS: usize = 16;

/// Packed byte size of the uniform block (`16 * 4 * 4 = 256` bytes).
pub const PACKED_BYTES: usize = 256;

/// Document property key used to attach a shader to a node.
pub const PROP_KEY: &str = "prop:shader";

/// JSX attribute name emitted when serializing a node's shader.
pub const ATTR_NAME: &str = "data-shader";

/// Errors produced when decoding shader attributes or parsing custom WGSL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShaderError {
    /// Referenced a built-in preset identifier that does not exist.
    UnknownPreset(String),
    /// Failed to decode a `data-shader` attribute payload.
    Decode(String),
    /// Custom WGSL source failed structural validation at a given 1-based line.
    WgslSyntax {
        /// 1-based source line where the error was detected.
        line: usize,
        /// Human-readable description of the syntax problem.
        message: String,
    },
    /// Declared more than [`MAX_PARAMS`] parameters.
    TooManyParams {
        /// Number of parameters found.
        count: usize,
        /// Maximum allowed parameters.
        max: usize,
    },
    /// A `// @param` pragma could not be parsed at a given 1-based line.
    InvalidParam {
        /// 1-based source line containing the invalid pragma.
        line: usize,
        /// Human-readable explanation of the invalid pragma.
        message: String,
    },
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownPreset(id) => write!(f, "unknown shader preset: '{id}'"),
            Self::Decode(msg) => write!(f, "failed to decode shader spec: {msg}"),
            Self::WgslSyntax { line, message } => {
                write!(f, "WGSL syntax error at line {line}: {message}")
            }
            Self::TooManyParams { count, max } => {
                write!(f, "too many shader parameters: {count} exceeds max {max}")
            }
            Self::InvalidParam { line, message } => {
                write!(f, "invalid @param pragma at line {line}: {message}")
            }
        }
    }
}

impl std::error::Error for ShaderError {}

/// UI and packing kind for a single shader uniform parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamKind {
    /// Straight-alpha RGBA color in `0.0..=1.0`.
    Color,
    /// Scalar floating-point value in `min..=max`.
    Float,
    /// Two-component vector `(x, y)` with each component in `min..=max`.
    Vec2,
    /// Boolean toggle packed as `1.0` or `0.0`.
    Bool,
    /// Discrete index into `choices`, packed as an integer float in `0..choices.len()`.
    Enum,
}

/// Definition and current value of one shader uniform slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderParam {
    /// Stable programmatic identifier (e.g. `"color1"`, `"speed"`).
    pub name: String,
    /// Human-readable label shown in the inspector.
    pub label: String,
    /// Parameter kind controlling packing and UI widget.
    pub kind: ParamKind,
    /// Current raw 4-lane value (`[r,g,b,a]`, `[x,0,0,0]`, or `[x,y,0,0]`).
    pub value: [f32; 4],
    /// Lower bound for scalar and vector components.
    pub min: f32,
    /// Upper bound for scalar and vector components.
    pub max: f32,
    /// UI increment step size.
    pub step: f32,
    /// Option labels for [`ParamKind::Enum`]; empty for all other kinds.
    pub choices: Vec<String>,
}

impl ShaderParam {
    /// Creates a color parameter in `0.0..=1.0` RGBA.
    pub fn color(name: &str, label: &str, rgba: [f32; 4]) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            kind: ParamKind::Color,
            value: rgba,
            min: 0.0,
            max: 1.0,
            step: 0.01,
            choices: Vec::new(),
        }
    }

    /// Creates a bounded floating-point scalar parameter.
    pub fn float(name: &str, label: &str, default: f32, min: f32, max: f32, step: f32) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            kind: ParamKind::Float,
            value: [default, 0.0, 0.0, 0.0],
            min,
            max,
            step,
            choices: Vec::new(),
        }
    }

    /// Creates a bounded 2D vector parameter.
    pub fn vec2(name: &str, label: &str, default: [f32; 2], min: f32, max: f32, step: f32) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            kind: ParamKind::Vec2,
            value: [default[0], default[1], 0.0, 0.0],
            min,
            max,
            step,
            choices: Vec::new(),
        }
    }

    /// Creates a boolean toggle parameter.
    pub fn bool_param(name: &str, label: &str, default: bool) -> Self {
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            kind: ParamKind::Bool,
            value: [if default { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            min: 0.0,
            max: 1.0,
            step: 1.0,
            choices: Vec::new(),
        }
    }

    /// Creates an enumerated choice parameter.
    pub fn enum_param(name: &str, label: &str, default_index: usize, choices: &[&str]) -> Self {
        let max = choices.len().saturating_sub(1) as f32;
        let idx = (default_index as f32).clamp(0.0, max);
        Self {
            name: name.to_owned(),
            label: label.to_owned(),
            kind: ParamKind::Enum,
            value: [idx, 0.0, 0.0, 0.0],
            min: 0.0,
            max,
            step: 1.0,
            choices: choices.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

/// Complete shader configuration attached to a document node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderSpec {
    /// Built-in preset identifier (`"mesh_gradient"` .. `"warp_stripes"`) or `"custom"`.
    pub preset: String,
    /// Whether `time` advances on this shader.
    pub animated: bool,
    /// Global playback speed multiplier (default `1.0`).
    pub speed: f32,
    /// Ordered uniform parameters, packed into `u_params[0..16]`.
    pub params: Vec<ShaderParam>,
    /// Optional custom WGSL fragment source when `preset == "custom"`.
    pub custom_wgsl: Option<String>,
}

impl ShaderSpec {
    /// Instantiates a built-in preset with its default parameters.
    pub fn from_preset(id: &str) -> Option<Self> {
        let preset = find_preset(id)?;
        Some(Self {
            preset: preset.id.to_owned(),
            animated: preset.animated,
            speed: 1.0,
            params: (preset.params)(),
            custom_wgsl: None,
        })
    }

    /// Creates a custom shader specification by parsing `@param` pragmas from WGSL source.
    pub fn from_custom_wgsl(source: &str) -> Result<Self, ShaderError> {
        let parsed = parse_custom_wgsl(source)?;
        Ok(Self {
            preset: "custom".to_owned(),
            animated: true,
            speed: 1.0,
            params: parsed.params,
            custom_wgsl: Some(parsed.source),
        })
    }

    /// Packs parameters into the fixed 256-byte (`[[f32; 4]; 16]`) GPU uniform layout.
    pub fn pack_uniforms(&self) -> [[f32; 4]; MAX_PARAMS] {
        let mut out = [[0.0_f32; 4]; MAX_PARAMS];
        for (slot, param) in out.iter_mut().zip(self.params.iter()) {
            *slot = match param.kind {
                ParamKind::Color => param.value,
                ParamKind::Float | ParamKind::Enum => [param.value[0], 0.0, 0.0, 0.0],
                ParamKind::Bool => [if param.value[0] >= 0.5 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
                ParamKind::Vec2 => [param.value[0], param.value[1], 0.0, 0.0],
            };
        }
        out
    }

    /// Returns the GPU preset dispatch id (`1..=12` for built-ins, `0` for custom/unknown).
    pub fn preset_gpu_id(&self) -> u32 {
        find_preset(&self.preset).map_or(0, |preset| preset.gpu_id)
    }

    /// Looks up a parameter by name.
    pub fn get_param(&self, name: &str) -> Option<&ShaderParam> {
        self.params.iter().find(|p| p.name == name)
    }

    /// Updates a named parameter, clamping scalar components to `min..=max`.
    ///
    /// Returns `true` if the parameter existed and was updated.
    pub fn set_param(&mut self, name: &str, value: [f32; 4]) -> bool {
        let Some(param) = self.params.iter_mut().find(|p| p.name == name) else {
            return false;
        };
        let lo = param.min;
        let hi = if param.max >= lo { param.max } else { lo };
        param.value = match param.kind {
            ParamKind::Color => [
                clamp_finite(value[0], 0.0, 1.0),
                clamp_finite(value[1], 0.0, 1.0),
                clamp_finite(value[2], 0.0, 1.0),
                clamp_finite(value[3], 0.0, 1.0),
            ],
            ParamKind::Float => [clamp_finite(value[0], lo, hi), 0.0, 0.0, 0.0],
            ParamKind::Enum => [clamp_finite(value[0].round(), lo, hi), 0.0, 0.0, 0.0],
            ParamKind::Bool => [
                if value[0].is_finite() && value[0] >= 0.5 {
                    1.0
                } else {
                    0.0
                },
                0.0,
                0.0,
                0.0,
            ],
            ParamKind::Vec2 => [
                clamp_finite(value[0], lo, hi),
                clamp_finite(value[1], lo, hi),
                0.0,
                0.0,
            ],
        };
        true
    }

    /// Encodes this shader spec into a compact deterministic JSON string for `data-shader`.
    ///
    /// Built-in presets with unmodified parameter schemas omit unchanged defaults so a
    /// stock preset serializes to a minimal tag such as `{"p":"mesh_gradient"}`.
    pub fn encode(&self) -> String {
        if self.custom_wgsl.is_none()
            && let Some(default_spec) = Self::from_preset(&self.preset)
            && params_schema_matches(&self.params, &default_spec.params)
        {
            let mut overrides = BTreeMap::new();
            for (cur, def) in self.params.iter().zip(default_spec.params.iter()) {
                if !vec4_bits_eq(cur.value, def.value) {
                    overrides.insert(cur.name.clone(), cur.value);
                }
            }
            let wire = CompactWire {
                p: self.preset.clone(),
                a: (self.animated != default_spec.animated).then_some(self.animated),
                s: (self.speed.to_bits() != default_spec.speed.to_bits()).then_some(self.speed),
                v: overrides,
            };
            if let Ok(json) = serde_json::to_string(&wire) {
                return json;
            }
        }
        serde_json::to_string(self).unwrap_or_else(|_| String::from("{}"))
    }

    /// Decodes a `data-shader` JSON payload produced by [`ShaderSpec::encode`].
    pub fn decode(raw: &str) -> Result<Self, ShaderError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ShaderError::Decode("empty shader attribute".to_owned()));
        }
        let val: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| ShaderError::Decode(e.to_string()))?;
        let obj = val.as_object().ok_or_else(|| {
            ShaderError::Decode("shader payload must be a JSON object".to_owned())
        })?;

        if obj.contains_key("p") {
            let wire: CompactWire =
                serde_json::from_value(val).map_err(|e| ShaderError::Decode(e.to_string()))?;
            let mut spec = Self::from_preset(&wire.p).ok_or(ShaderError::UnknownPreset(wire.p))?;
            if let Some(animated) = wire.a {
                spec.animated = animated;
            }
            if let Some(speed) = wire.s {
                spec.speed = speed;
            }
            for (name, value) in wire.v {
                let Some(param) = spec.params.iter_mut().find(|p| p.name == name) else {
                    return Err(ShaderError::Decode(format!(
                        "unknown parameter '{name}' for preset '{}'",
                        spec.preset
                    )));
                };
                param.value = value;
            }
            return Ok(spec);
        }

        if obj.contains_key("preset") {
            let spec: Self =
                serde_json::from_value(val).map_err(|e| ShaderError::Decode(e.to_string()))?;
            if spec.params.len() > MAX_PARAMS {
                return Err(ShaderError::TooManyParams {
                    count: spec.params.len(),
                    max: MAX_PARAMS,
                });
            }
            return Ok(spec);
        }

        Err(ShaderError::Decode(
            "missing required 'p' or 'preset' field".to_owned(),
        ))
    }
}

#[derive(Serialize, Deserialize)]
struct CompactWire {
    p: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    a: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    s: Option<f32>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    v: BTreeMap<String, [f32; 4]>,
}

fn clamp_finite(x: f32, lo: f32, hi: f32) -> f32 {
    if x.is_finite() { x.clamp(lo, hi) } else { lo }
}

fn vec4_bits_eq(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn params_schema_matches(a: &[ShaderParam], b: &[ShaderParam]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b.iter()).all(|(x, y)| {
        x.name == y.name
            && x.label == y.label
            && x.kind == y.kind
            && x.min.to_bits() == y.min.to_bits()
            && x.max.to_bits() == y.max.to_bits()
            && x.step.to_bits() == y.step.to_bits()
            && x.choices == y.choices
    })
}
