//! Comprehensive test suite for `crates/codegen`:
//! all 6 targets, byte-budget truncation, max-depth capping, box-model extraction,
//! `@theme` resolution, and HTML/CSS/Tailwind reverse snippet import.

use codegen::{
    CodeTarget, CodegenError, EmitOptions, box_model_summary, emit, import_html_snippet,
};
use crdt::{Document, FracIndex, NodeId, Op, Stamp};

struct DocBuilder {
    doc: Document,
    next_id: NodeId,
    lamport: u64,
}

impl DocBuilder {
    fn new() -> Self {
        Self {
            doc: Document::new(),
            next_id: 1,
            lamport: 1,
        }
    }

    fn next_stamp(&mut self) -> Stamp {
        let s = Stamp::new(self.lamport, 1);
        self.lamport += 1;
        s
    }

    fn add_node(&mut self, parent: NodeId, props: &[(&str, &str)]) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        let kids = self.doc.children(parent);
        let last = kids
            .last()
            .and_then(|k| self.doc.placement(*k).map(|(_, idx)| idx));
        let index = FracIndex::between(last.as_ref(), None);
        let stamp = self.next_stamp();
        self.doc.apply(&Op::InsertNode {
            node: id,
            parent,
            index,
            stamp,
        });
        for (k, v) in props {
            let s = self.next_stamp();
            self.doc.apply(&Op::SetProperty {
                node: id,
                key: (*k).to_string(),
                value: (*v).to_string(),
                stamp: s,
            });
        }
        id
    }

    fn add_default_theme(&mut self) -> NodeId {
        self.add_node(
            0,
            &[
                ("tag", "#theme"),
                ("--color-accent", "#2563EB"),
                ("--color-surface", "#0F172A"),
                ("--color-ink", "#F8FAFC"),
                ("--spacing-4", "16px"),
                ("--spacing-6", "24px"),
                ("--radius-xl", "12px"),
                ("--font-sans", "Inter, sans-serif"),
                ("--font-weight-bold", "700"),
                ("--text-2xl", "24px"),
                ("--shadow-md", "0 4px 12px 0 rgba(0, 0, 0, 0.2)"),
            ],
        )
    }
}

fn build_sample_card() -> (Document, NodeId) {
    let mut b = DocBuilder::new();
    b.add_default_theme();
    let card = b.add_node(
        0,
        &[
            ("tag", "div"),
            ("prop:name", "Hero Section"),
            (
                "class",
                "flex flex-col gap-4 p-6 w-[420px] bg-surface rounded-xl border border-accent shadow-md md:flex-row hover:opacity-90",
            ),
            ("prop:shader", r#"{"preset":"aurora","params":{"speed":1.5,"intensity":0.8}}"#),
        ],
    );
    b.add_node(
        card,
        &[
            ("tag", "#text"),
            ("prop:name", "Hero Title"),
            ("class", "text-2xl font-bold text-ink tracking-tight"),
            ("text", "Design at native speed"),
        ],
    );
    let btn = b.add_node(
        card,
        &[
            ("tag", "div"),
            ("prop:name", "Primary CTA Button"),
            (
                "class",
                "inline-flex items-center justify-center px-4 py-2 bg-accent text-white rounded-lg",
            ),
        ],
    );
    b.add_node(btn, &[("tag", "#text"), ("text", "Get Started")]);
    b.add_node(
        card,
        &[
            ("tag", "div"),
            ("prop:name", "Hero Photo"),
            ("prop:src", "\"/assets/hero.png\""),
            ("prop:alt", "\"Studio canvas preview\""),
            ("prop:photo", r#"{"preset":"kodak_gold","exposure":0.25}"#),
            ("class", "w-full h-[200px] rounded-lg overflow-hidden"),
        ],
    );
    (b.doc, card)
}

#[test]
fn target_metadata_and_parsing() {
    assert_eq!(CodeTarget::all().len(), 6);
    for target in CodeTarget::all() {
        assert!(!target.label().is_empty());
        assert!(!target.language().is_empty());
        assert!(!target.extension().is_empty());
    }
    assert_eq!(CodeTarget::parse("react"), Some(CodeTarget::ReactTailwind));
    assert_eq!(CodeTarget::parse("TSX"), Some(CodeTarget::ReactTailwind));
    assert_eq!(CodeTarget::parse("html-css"), Some(CodeTarget::HtmlCss));
    assert_eq!(
        CodeTarget::parse("html_tailwind"),
        Some(CodeTarget::HtmlTailwind)
    );
    assert_eq!(CodeTarget::parse("SwiftUI"), Some(CodeTarget::SwiftUI));
    assert_eq!(CodeTarget::parse("dtcg"), Some(CodeTarget::TokensDtcg));
    assert_eq!(CodeTarget::parse("wgsl"), Some(CodeTarget::Wgsl));
    assert_eq!(CodeTarget::parse("unknown"), None);
}

#[test]
fn react_tailwind_emits_semantic_tsx_and_comments() {
    let (doc, card) = build_sample_card();
    let out = emit(
        &doc,
        card,
        CodeTarget::ReactTailwind,
        &EmitOptions::default(),
    );

    assert_eq!(out.target, CodeTarget::ReactTailwind);
    assert_eq!(out.language, "tsx");
    assert!(!out.truncated);
    assert!(out.code.contains("export function HeroSection()"));
    assert!(
        out.code
            .contains("<section className=\"flex flex-col gap-4 p-6")
    );
    assert!(out.code.contains("md:flex-row hover:opacity-90"));
    assert!(
        out.code
            .contains("{/* Shader fill: preset 'aurora' attached */}")
    );
    assert!(out.code.contains(
        "<h1 className=\"text-2xl font-bold text-ink tracking-tight\">Design at native speed</h1>"
    ));
    assert!(
        out.code
            .contains("<button className=\"inline-flex items-center justify-center")
    );
    assert!(out.code.contains("type=\"button\""));
    assert!(
        out.code
            .contains("{/* Photo grade: preset 'kodak_gold' attached */}")
    );
    assert!(
        out.code
            .contains("<img className=\"w-full h-[200px] rounded-lg overflow-hidden\"")
    );
    assert!(out.code.contains("alt=\"Studio canvas preview\""));
    assert!(out.line_count > 5);
}

#[test]
fn html_css_translates_all_major_css_properties_and_variants() {
    let mut b = DocBuilder::new();
    b.add_default_theme();
    let box_node = b.add_node(
        0,
        &[
            ("tag", "div"),
            ("prop:name", "Glass Card"),
            (
                "class",
                "relative flex flex-col justify-between items-center gap-4 w-[320px] h-[180px] \
                 p-6 m-4 bg-linear-to-r from-accent to-[#9333EA] text-ink font-bold text-2xl \
                 leading-tight tracking-wide text-center border-2 border-accent rounded-xl \
                 shadow-md opacity-95 blur-sm backdrop-blur-md rotate-6 overflow-hidden inset-0 \
                 hover:opacity-100 md:grid md:grid-cols-3",
            ),
        ],
    );

    let out = emit(
        &b.doc,
        box_node,
        CodeTarget::HtmlCss,
        &EmitOptions::default(),
    );
    assert_eq!(out.language, "html");
    assert!(!out.truncated);
    assert!(out.code.contains("<style>"));
    assert!(out.code.contains(".glass-card {"));
    assert!(out.code.contains("display: flex;"));
    assert!(out.code.contains("flex-direction: column;"));
    assert!(out.code.contains("justify-content: space-between;"));
    assert!(out.code.contains("align-items: center;"));
    assert!(out.code.contains("gap: 16px;"));
    assert!(out.code.contains("width: 320px;"));
    assert!(out.code.contains("height: 180px;"));
    assert!(out.code.contains("padding: 24px;"));
    assert!(out.code.contains("margin: 16px;"));
    assert!(
        out.code
            .contains("background-image: linear-gradient(to right, #2563EB, #9333EA);")
    );
    assert!(out.code.contains("color: #F8FAFC;"));
    assert!(out.code.contains("font-size: 24px;"));
    assert!(out.code.contains("font-weight: 700;"));
    assert!(out.code.contains("line-height: 1.25;"));
    assert!(out.code.contains("letter-spacing: 0.025em;"));
    assert!(out.code.contains("text-align: center;"));
    assert!(out.code.contains("border: 2px solid #2563EB;"));
    assert!(out.code.contains("border-radius: 12px;"));
    assert!(
        out.code
            .contains("box-shadow: 0 4px 12px 0 rgba(0, 0, 0, 0.2);")
    );
    assert!(out.code.contains("opacity: 0.95;"));
    assert!(out.code.contains("filter: blur(8px);"));
    assert!(out.code.contains("backdrop-filter: blur(12px);"));
    assert!(out.code.contains("transform: rotate(6deg);"));
    assert!(out.code.contains("overflow: hidden;"));
    assert!(out.code.contains("position: relative;"));
    assert!(out.code.contains("inset: 0;"));
    assert!(out.code.contains(".glass-card:hover {"));
    assert!(out.code.contains("@media (min-width: 768px) {"));
    assert!(
        out.code
            .contains("grid-template-columns: repeat(3, minmax(0, 1fr));")
    );
}

#[test]
fn html_tailwind_preserves_classes_and_semantic_tags() {
    let (doc, card) = build_sample_card();
    let out = emit(
        &doc,
        card,
        CodeTarget::HtmlTailwind,
        &EmitOptions::default(),
    );

    assert_eq!(out.target, CodeTarget::HtmlTailwind);
    assert_eq!(out.language, "html");
    assert!(
        out.code
            .contains("<section class=\"flex flex-col gap-4 p-6")
    );
    assert!(out.code.contains("<!-- Shader fill attached -->"));
    assert!(out.code.contains("<button class=\"inline-flex"));
    assert!(out.code.contains("alt=\"Studio canvas preview\""));
    assert!(!out.code.contains("<style>"));
}

#[test]
fn swiftui_emits_stacks_grid_zstack_and_modifiers() {
    let mut b = DocBuilder::new();
    b.add_default_theme();
    let root = b.add_node(
        0,
        &[
            ("tag", "div"),
            ("prop:name", "Dashboard Panel"),
            (
                "class",
                "flex flex-col gap-4 p-6 w-[360px] bg-surface rounded-xl border-2 border-accent shadow-md opacity-90 rotate-3 blur-xs",
            ),
        ],
    );
    let row = b.add_node(
        root,
        &[
            ("tag", "div"),
            ("class", "flex flex-row items-center gap-2"),
        ],
    );
    b.add_node(
        row,
        &[
            ("tag", "#text"),
            ("class", "text-2xl font-bold text-ink"),
            ("text", "Overview"),
        ],
    );
    let grid = b.add_node(root, &[("tag", "div"), ("class", "grid grid-cols-3 gap-4")]);
    b.add_node(
        grid,
        &[("tag", "div"), ("class", "h-12 bg-accent rounded-lg")],
    );
    b.add_node(
        grid,
        &[
            ("tag", "div"),
            (
                "class",
                "h-12 bg-linear-to-r from-accent to-[#EC4899] rounded-full",
            ),
        ],
    );
    let overlay_wrap = b.add_node(root, &[("tag", "div"), ("class", "relative w-full h-16")]);
    b.add_node(
        overlay_wrap,
        &[("tag", "div"), ("class", "absolute inset-0 bg-black/50")],
    );

    let out = emit(&b.doc, root, CodeTarget::SwiftUI, &EmitOptions::default());
    assert_eq!(out.language, "swift");
    assert!(!out.truncated);
    assert!(out.code.contains("import SwiftUI"));
    assert!(out.code.contains("struct DashboardPanelView: View"));
    assert!(
        out.code
            .contains("VStack(alignment: .leading, spacing: 16)")
    );
    assert!(out.code.contains("HStack(alignment: .center, spacing: 8)"));
    assert!(out.code.contains("LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 16), count: 3), spacing: 16)"));
    assert!(out.code.contains("ZStack(alignment: .topLeading)"));
    assert!(out.code.contains("Text(\"Overview\")"));
    assert!(out.code.contains(".font(.system(size: 24, weight: .bold))"));
    assert!(
        out.code
            .contains(".foregroundStyle(Color(hex: \"#F8FAFC\"))")
    );
    assert!(out.code.contains(".padding(24)"));
    assert!(out.code.contains(".frame(width: 360)"));
    assert!(out.code.contains(".background(Color(hex: \"#0F172A\"))"));
    assert!(out.code.contains("LinearGradient(colors:"));
    assert!(
        out.code
            .contains(".clipShape(RoundedRectangle(cornerRadius: 12))")
    );
    assert!(out.code.contains(
        ".overlay(RoundedRectangle(cornerRadius: 12).stroke(Color(hex: \"#2563EB\"), lineWidth: 2))"
    ));
    assert!(out.code.contains(".shadow(color:"));
    assert!(out.code.contains(".opacity(0.9)"));
    assert!(out.code.contains(".rotationEffect(.degrees(3))"));
    assert!(out.code.contains(".blur(radius: 4)"));
    assert!(out.code.contains("private extension Color"));
}

#[test]
fn tokens_dtcg_emits_theme_and_fallback_palette() {
    // 1. With @theme node
    let (doc, card) = build_sample_card();
    let out = emit(&doc, card, CodeTarget::TokensDtcg, &EmitOptions::default());
    assert_eq!(out.language, "json");
    let parsed: serde_json::Value = serde_json::from_str(&out.code).expect("valid DTCG json");
    assert_eq!(parsed["color"]["accent"]["$type"], "color");
    assert_eq!(parsed["color"]["accent"]["$value"], "#2563EB");
    assert_eq!(parsed["spacing"]["4"]["$type"], "dimension");
    assert_eq!(parsed["spacing"]["4"]["$value"], "16px");
    assert_eq!(parsed["fontFamily"]["sans"]["$type"], "fontFamily");
    assert_eq!(parsed["fontWeight"]["bold"]["$type"], "fontWeight");
    assert_eq!(parsed["fontWeight"]["bold"]["$value"], 700);
    assert_eq!(parsed["shadow"]["md"]["$type"], "shadow");

    // 2. Fallback without @theme node
    let mut b = DocBuilder::new();
    let n = b.add_node(
        0,
        &[
            ("tag", "div"),
            ("class", "bg-[#112233] text-white border-[#FF0088]"),
        ],
    );
    let fb = emit(&b.doc, n, CodeTarget::TokensDtcg, &EmitOptions::default());
    assert!(!fb.warnings.is_empty());
    let fb_json: serde_json::Value = serde_json::from_str(&fb.code).expect("valid fallback json");
    let colors = fb_json["color"].as_object().expect("color object");
    assert_eq!(colors.len(), 3);
}

#[test]
fn wgsl_emits_custom_preset_and_starter_template() {
    // 1. Preset JSON in prop:shader
    let (doc, card) = build_sample_card();
    let out = emit(&doc, card, CodeTarget::Wgsl, &EmitOptions::default());
    assert_eq!(out.language, "wgsl");
    assert!(out.warnings.is_empty());
    assert!(out.code.contains("preset: aurora"));
    assert!(out.code.contains("u_params: array<vec4<f32>, 16>"));
    assert!(out.code.contains("@fragment"));
    assert!(out.code.contains("speed = 1.5"));

    // 2. Custom WGSL source in prop:shader
    let mut b = DocBuilder::new();
    let custom = b.add_node(
        0,
        &[
            ("tag", "div"),
            ("prop:name", "Plasma Canvas"),
            (
                "prop:shader",
                "@fragment\nfn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {\n    return vec4<f32>(uv, 0.5, 1.0);\n}",
            ),
        ],
    );
    let custom_out = emit(&b.doc, custom, CodeTarget::Wgsl, &EmitOptions::default());
    assert!(custom_out.warnings.is_empty());
    assert!(custom_out.code.contains("Plasma Canvas"));
    assert!(custom_out.code.contains("return vec4<f32>(uv, 0.5, 1.0);"));

    // 3. No shader attached -> starter WGSL template using primary color
    let mut b2 = DocBuilder::new();
    let plain = b2.add_node(
        0,
        &[
            ("tag", "div"),
            ("prop:name", "Accent Box"),
            ("class", "bg-[#FF8000]"),
        ],
    );
    let starter = emit(&b2.doc, plain, CodeTarget::Wgsl, &EmitOptions::default());
    assert!(!starter.warnings.is_empty());
    assert!(starter.code.contains("#FF8000"));
    assert!(
        starter
            .code
            .contains("vec4<f32>(1.000, 0.502, 0.000, 1.000)")
    );
}

#[test]
fn byte_budget_truncation_and_max_depth() {
    let (doc, card) = build_sample_card();

    let tiny = EmitOptions {
        max_bytes: 120,
        max_depth: 32,
        component_name: Some("TinyCard".to_string()),
    };
    let out = emit(&doc, card, CodeTarget::ReactTailwind, &tiny);
    assert!(out.truncated);
    assert!(out.code.len() <= 120);
    assert!(out.warnings.iter().any(|w| w.contains("truncated")));

    let shallow = EmitOptions {
        max_bytes: 64 * 1024,
        max_depth: 1,
        component_name: None,
    };
    let shallow_out = emit(&doc, card, CodeTarget::ReactTailwind, &shallow);
    assert!(shallow_out.code.contains("max depth reached"));
    assert!(shallow_out.warnings.iter().any(|w| w.contains("max depth")));
}

#[test]
fn box_model_summary_extracts_all_metrics() {
    let mut b = DocBuilder::new();
    b.add_default_theme();
    let n = b.add_node(
        0,
        &[
            ("tag", "div"),
            (
                "class",
                "flex flex-col gap-4 w-[300px] h-16 pt-2 pr-4 pb-6 pl-8 m-4 \
                 border-2 border-accent rounded-xl bg-surface text-ink text-2xl font-bold",
            ),
        ],
    );
    let info = box_model_summary(&b.doc, n);
    assert_eq!(info.width.as_deref(), Some("300px"));
    assert_eq!(info.height.as_deref(), Some("64px"));
    assert_eq!(info.padding, [8.0, 16.0, 24.0, 32.0]);
    assert_eq!(info.margin, [16.0, 16.0, 16.0, 16.0]);
    assert_eq!(info.gap, Some(16.0));
    assert_eq!(info.display, "flex");
    assert_eq!(info.direction.as_deref(), Some("column"));
    assert_eq!(info.border_width, 2.0);
    assert_eq!(info.border_color.as_deref(), Some("#2563EB"));
    assert_eq!(info.radius, [12.0, 12.0, 12.0, 12.0]);
    assert_eq!(info.background.as_deref(), Some("#0F172A"));
    assert_eq!(info.color.as_deref(), Some("#F8FAFC"));
    assert_eq!(info.font_size, Some(24.0));
    assert_eq!(info.font_weight, Some(700));
}

#[test]
fn import_html_snippet_maps_style_blocks_inline_styles_and_tailwind() {
    let snippet = r#"
        <style>
          .card {
            display: flex;
            flex-direction: column;
            gap: 16px;
            padding: 24px;
            background-color: #0F172A;
            border-radius: 12px;
          }
          .title {
            font-size: 24px;
            font-weight: 700;
            color: #ffffff;
          }
        </style>
        <section class="card shadow-md" data-name="Promo Card">
          <h1 className="title tracking-tight">Hello World</h1>
          <button style="padding: 8px 16px; background-color: #2563EB; border-radius: 8px; opacity: 0.9; custom-prop: foo">
            Launch
          </button>
          <img src="/logo.png" alt="Logo" />
        </section>
    "#;

    let tree = import_html_snippet(snippet).expect("snippet should parse");
    assert_eq!(tree.nodes.len(), 1);
    let root = &tree.nodes[0];
    assert_eq!(root.name, "Promo Card");
    assert_eq!(root.tag, "section");
    assert!(root.classes.contains(&"flex".to_string()));
    assert!(root.classes.contains(&"flex-col".to_string()));
    assert!(root.classes.contains(&"gap-4".to_string()));
    assert!(root.classes.contains(&"p-6".to_string()));
    assert!(root.classes.contains(&"bg-[#0F172A]".to_string()));
    assert!(root.classes.contains(&"rounded-xl".to_string()));
    assert!(root.classes.contains(&"shadow-md".to_string()));

    assert_eq!(root.children.len(), 3);
    let h1 = &root.children[0];
    assert_eq!(h1.tag, "h1");
    assert_eq!(h1.text.as_deref(), Some("Hello World"));
    assert!(h1.classes.contains(&"text-2xl".to_string()));
    assert!(h1.classes.contains(&"font-bold".to_string()));
    assert!(h1.classes.contains(&"text-white".to_string()));
    assert!(h1.classes.contains(&"tracking-tight".to_string()));

    let btn = &root.children[1];
    assert_eq!(btn.tag, "button");
    assert_eq!(btn.text.as_deref(), Some("Launch"));
    assert!(btn.classes.contains(&"py-2".to_string()));
    assert!(btn.classes.contains(&"px-4".to_string()));
    assert!(btn.classes.contains(&"bg-[#2563EB]".to_string()));
    assert!(btn.classes.contains(&"rounded-lg".to_string()));
    assert!(btn.classes.contains(&"opacity-90".to_string()));

    let img = &root.children[2];
    assert_eq!(img.tag, "img");
    assert!(img.children.is_empty());

    assert!(tree.warnings.iter().any(|w| w.contains("custom-prop")));
}

#[test]
fn import_html_snippet_reports_errors_cleanly() {
    assert_eq!(import_html_snippet("   "), Err(CodegenError::EmptyInput));
    assert_eq!(
        import_html_snippet("<div><span>hi</div>"),
        Err(CodegenError::UnexpectedClosingTag {
            tag: "div".to_string()
        })
    );
    assert_eq!(
        import_html_snippet("<div><p>oops"),
        Err(CodegenError::UnclosedTag {
            tag: "p".to_string()
        })
    );
}

#[test]
fn semantic_page_wrapper_and_jsx_escaping() {
    let mut b = DocBuilder::new();
    b.add_default_theme();
    let page = b.add_node(0, &[("tag", "#page"), ("prop:name", "Landing Page")]);
    let header = b.add_node(
        page,
        &[
            ("tag", "div"),
            ("prop:name", "Top Header"),
            (
                "class",
                "flex flex-row items-center justify-between px-6 py-4",
            ),
        ],
    );
    b.add_node(
        header,
        &[
            ("tag", "div"),
            ("prop:name", "Primary Navigation"),
            ("class", "flex gap-4"),
        ],
    );
    let main = b.add_node(
        page,
        &[
            ("tag", "div"),
            ("prop:name", "Main Content"),
            ("class", "flex flex-col gap-6"),
        ],
    );
    b.add_node(
        main,
        &[
            ("tag", "#text"),
            ("class", "text-base text-ink"),
            ("text", "Price: {a} < {b}"),
        ],
    );

    let out = emit(
        &b.doc,
        page,
        CodeTarget::ReactTailwind,
        &EmitOptions::default(),
    );
    assert!(out.code.contains("export function LandingPage()"));
    assert!(out.code.contains("<>"));
    assert!(
        out.code.contains(
            "<header className=\"flex flex-row items-center justify-between px-6 py-4\">"
        )
    );
    assert!(out.code.contains("<nav className=\"flex gap-4\" />"));
    assert!(
        out.code
            .contains("<main className=\"flex flex-col gap-6\">")
    );
    assert!(out.code.contains("Price: {'{'}a{'}'} &lt; {'{'}b{'}'}"));
}
