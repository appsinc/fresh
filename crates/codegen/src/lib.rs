//! Portable multi-target code emitter (React + Tailwind v4, HTML + CSS,
//! HTML + Tailwind, SwiftUI, W3C DTCG Tokens, WGSL) and HTML/CSS/Tailwind
//! reverse importer.
//!
//! Compiles cleanly to native, browser wasm, and Workers wasm with zero
//! platform or UI runtime dependencies.

#![forbid(unsafe_code)]

extern crate alloc;

mod css_map;
mod doc_util;
mod from_html;
mod html_css;
mod palette;
mod react;
mod style;
mod swiftui;
mod tokens;

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

pub use from_html::{CodegenError, SnippetNode, SnippetTree, import_html_snippet};

/// Supported code export targets for Fresh's Code Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodeTarget {
    ReactTailwind,
    HtmlCss,
    HtmlTailwind,
    SwiftUI,
    TokensDtcg,
    Wgsl,
}

impl CodeTarget {
    /// Every supported export target in UI display order.
    #[must_use]
    pub const fn all() -> &'static [CodeTarget] {
        &[
            Self::ReactTailwind,
            Self::HtmlCss,
            Self::HtmlTailwind,
            Self::SwiftUI,
            Self::TokensDtcg,
            Self::Wgsl,
        ]
    }

    /// Human-readable label shown in the Code Mode target selector.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::ReactTailwind => "React + Tailwind",
            Self::HtmlCss => "HTML + CSS",
            Self::HtmlTailwind => "HTML + Tailwind",
            Self::SwiftUI => "SwiftUI",
            Self::TokensDtcg => "Design Tokens (DTCG)",
            Self::Wgsl => "WGSL Shader",
        }
    }

    /// Syntax highlighting language identifier.
    #[must_use]
    pub const fn language(&self) -> &'static str {
        match self {
            Self::ReactTailwind => "tsx",
            Self::HtmlCss | Self::HtmlTailwind => "html",
            Self::SwiftUI => "swift",
            Self::TokensDtcg => "json",
            Self::Wgsl => "wgsl",
        }
    }

    /// File extension (without leading dot) for exporting this target.
    #[must_use]
    pub const fn extension(&self) -> &'static str {
        match self {
            Self::ReactTailwind => "tsx",
            Self::HtmlCss | Self::HtmlTailwind => "html",
            Self::SwiftUI => "swift",
            Self::TokensDtcg => "tokens.json",
            Self::Wgsl => "wgsl",
        }
    }

    /// Parse a target identifier from CLI, UI, or MCP input (case-insensitive).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "react" | "react-tailwind" | "react_tailwind" | "reacttailwind" | "tsx" | "jsx" => {
                Some(Self::ReactTailwind)
            }
            "html-css" | "html_css" | "htmlcss" | "html" | "css" => Some(Self::HtmlCss),
            "html-tailwind" | "html_tailwind" | "htmltailwind" | "tailwind" => {
                Some(Self::HtmlTailwind)
            }
            "swiftui" | "swift-ui" | "swift_ui" | "swift" => Some(Self::SwiftUI),
            "tokens" | "tokens-dtcg" | "tokens_dtcg" | "tokensdtcg" | "dtcg" | "json" => {
                Some(Self::TokensDtcg)
            }
            "wgsl" | "shader" => Some(Self::Wgsl),
            _ => None,
        }
    }
}

/// Options controlling code emission budgets and naming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmitOptions {
    pub max_bytes: usize,
    pub max_depth: usize,
    pub component_name: Option<String>,
}

impl Default for EmitOptions {
    fn default() -> Self {
        Self {
            max_bytes: 64 * 1024,
            max_depth: 32,
            component_name: None,
        }
    }
}

/// Generated code artifact with metadata and diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeOutput {
    pub target: CodeTarget,
    pub language: String,
    pub code: String,
    pub line_count: usize,
    pub warnings: Vec<String>,
    pub truncated: bool,
}

/// Parsed layout and visual box-model metrics for the Code panel inspector.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BoxModelInfo {
    pub width: Option<String>,
    pub height: Option<String>,
    /// `[top, right, bottom, left]` padding in pixels.
    pub padding: [f32; 4],
    /// `[top, right, bottom, left]` margin in pixels.
    pub margin: [f32; 4],
    pub gap: Option<f32>,
    pub display: String,
    pub direction: Option<String>,
    pub border_width: f32,
    pub border_color: Option<String>,
    /// `[top-left, top-right, bottom-right, bottom-left]` corner radius in pixels.
    pub radius: [f32; 4],
    pub background: Option<String>,
    pub color: Option<String>,
    pub font_size: Option<f32>,
    pub font_weight: Option<u16>,
}

/// Emit code for `root` in `doc` targeting `target`.
#[must_use]
pub fn emit(
    doc: &crdt::Document,
    root: crdt::NodeId,
    target: CodeTarget,
    opts: &EmitOptions,
) -> CodeOutput {
    match target {
        CodeTarget::ReactTailwind => react::emit(doc, root, opts),
        CodeTarget::HtmlCss => html_css::emit_html_css(doc, root, opts),
        CodeTarget::HtmlTailwind => html_css::emit_html_tailwind(doc, root, opts),
        CodeTarget::SwiftUI => swiftui::emit(doc, root, opts),
        CodeTarget::TokensDtcg => tokens::emit_tokens_dtcg(doc, root, opts),
        CodeTarget::Wgsl => tokens::emit_wgsl(doc, root, opts),
    }
}

/// Extract parsed box-model and visual summary information for a single node.
#[must_use]
pub fn box_model_summary(doc: &crdt::Document, node: crdt::NodeId) -> BoxModelInfo {
    let theme = style::extract_theme(doc);
    let class_str = doc.get(node, "class").unwrap_or("");
    style::ParsedStyle::from_class_str(class_str, &theme).to_box_model()
}
