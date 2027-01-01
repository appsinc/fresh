//! One test per rule in `docs/specs/0004-jsx-subset.md`.
//!
//! The spec lists 14 rejections with the error each produces. These pin the
//! compiler to that list, so a row changed in one and not the other fails here.

use doc::jsx::{Rule, parse_frame, print_frame};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

/// Wrap a return expression in the one component form the subset accepts.
fn frame(body: &str) -> String {
    format!("export default function Home() {{\n  return (\n{body}\n  );\n}}\n")
}

fn rejected(body: &str) -> Rule {
    let source = frame(body);
    parse_frame(&source, "Home")
        .expect_err("should be refused")
        .rule
}

#[test]
fn a_plain_frame_parses() {
    let source = frame(r#"    <div className="flex flex-col gap-6 p-8 bg-bg" />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    assert_eq!(tree.name, "Home");
    assert_eq!(tree.root.tag(), "div");
    assert_eq!(
        tree.root.get("class"),
        Some("flex flex-col gap-6 p-8 bg-bg")
    );
}

#[test]
fn children_and_text_become_nodes() {
    let source = frame("    <div>\n      <h1>Projects</h1>\n    </div>");
    let tree = parse_frame(&source, "Home").expect("in the subset");
    assert_eq!(tree.root.children().len(), 1);
    let h1 = &tree.root.children()[0];
    assert_eq!(h1.tag(), "h1");
    assert!(h1.children()[0].is_text());
    assert_eq!(h1.children()[0].get("text"), Some("Projects"));
}

/// `prop:` values are JSON-encoded so the three stay distinct through a
/// stringly-typed store.
#[test]
fn literal_props_keep_their_type() {
    let source = frame(r#"    <Card title="CANVAS" count={3} open={true} />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    let card = &tree.root;
    assert_eq!(card.get("prop:title"), Some("\"CANVAS\""));
    assert_eq!(card.get("prop:count"), Some("3"));
    assert_eq!(card.get("prop:open"), Some("true"));
    assert!(card.is_component(), "a capitalised tag is a component");
}

#[test]
fn a_prop_reference_is_a_binding_not_a_value() {
    let source = frame(r#"    <Card title={title} subtitle={props.subtitle} />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    assert_eq!(tree.root.get("bind:title"), Some("title"));
    assert_eq!(tree.root.get("bind:subtitle"), Some("subtitle"));
}

/// Accepted and inert: it round-trips and carries no behaviour, which is what
/// lets an exported component wire up unchanged in a real codebase.
#[test]
fn a_bare_handler_identifier_is_accepted() {
    let source = frame(r#"    <button onClick={save} />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    assert_eq!(tree.root.get("bind:onClick"), Some("save"));
}

#[test]
fn the_absolute_escape_hatch_is_just_a_class_string() {
    // D-033: an absolute child inside a flow parent must be cheap to express,
    // because that is what the one-gesture escape hatch serialises to.
    let source = frame(
        "    <div className=\"flex flex-col gap-4\">\n      <div className=\"absolute left-[615px] top-[180px] w-[190px]\" />\n    </div>",
    );
    let tree = parse_frame(&source, "Home").expect("in the subset");
    let child = &tree.root.children()[0];
    assert!(child.get("class").unwrap().starts_with("absolute left-"));
}

/// An `svg` element's markup is stored verbatim, not walked as children:
/// the paths are artwork the subset does not model, and byte identity is
/// what keeps the round-trip true for them.
#[test]
fn an_svg_subtree_is_stored_verbatim_and_round_trips() {
    let source = frame(
        "    <div className=\"flex\">\n      <svg className=\"w-[24px] h-[24px]\" viewBox=\"0 0 24 24\" fill=\"none\" stroke-width=\"2\"><path d=\"M5 12h14\"/><path d=\"M12 5v14\"/></svg>\n    </div>",
    );
    let tree = parse_frame(&source, "Home").expect("in the subset");
    let svg = &tree.root.children()[0];
    assert_eq!(svg.tag(), "svg");
    assert_eq!(svg.children().len(), 0, "the paths are not nodes");
    assert_eq!(
        svg.get("svg"),
        Some(r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#),
        "the markup between the tags, byte for byte",
    );
    assert_eq!(svg.get("class"), Some("w-[24px] h-[24px]"));
    assert_eq!(svg.get("prop:stroke-width"), Some("\"2\""));

    // Parse -> serialise -> parse is identical, and the print is idempotent.
    let printed = print_frame(&tree);
    let again = parse_frame(&printed, "Home").expect("our output parses");
    assert_eq!(tree, again);
    assert_eq!(printed, print_frame(&again));
}

/// A childless `<svg />` stays a plain node: nothing to capture, nothing
/// stored, and the slot tests elsewhere keep passing.
#[test]
fn a_childless_svg_stays_a_plain_node() {
    let source = frame(r#"    <svg className="w-[16px]" />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    assert_eq!(tree.root.get("svg"), None);
    let printed = print_frame(&tree);
    assert!(
        printed.contains("<svg className=\"w-[16px]\" />"),
        "{printed}"
    );
}

// --- the 14 rejections ----------------------------------------------------

#[test]
fn e001_a_call_is_not_declarative() {
    assert_eq!(rejected("    <div>{formatDate(d)}</div>"), Rule::Call);
}

#[test]
fn e002_iteration_is_refused() {
    assert_eq!(
        rejected("    <div>{items.map(i => <Row />)}</div>"),
        Rule::Iteration
    );
}

#[test]
fn e003_a_conditional_is_a_variant() {
    assert_eq!(
        rejected("    <div>{open ? <A /> : <B />}</div>"),
        Rule::Conditional
    );
    assert_eq!(rejected("    <div>{x && <A />}</div>"), Rule::Conditional);
}

#[test]
fn e004_a_class_string_must_be_literal() {
    assert_eq!(
        rejected("    <div className={`p-${n}`} />"),
        Rule::TemplateLiteral
    );
}

#[test]
fn e005_computed_values_are_refused() {
    assert_eq!(rejected("    <div>{a + b}</div>"), Rule::Computed);
}

#[test]
fn e006_member_access_beyond_props_is_refused() {
    assert_eq!(
        rejected("    <div>{user.profile.name}</div>"),
        Rule::MemberAccess
    );
}

#[test]
fn e008_an_inline_handler_body_is_refused() {
    assert_eq!(
        rejected("    <button onClick={() => save()} />"),
        Rule::HandlerBody
    );
}

#[test]
fn e010_a_spread_hides_which_props_exist() {
    assert_eq!(rejected("    <Card {...rest} />"), Rule::Spread);
}

#[test]
fn e011_raw_html_is_a_second_document_format() {
    assert_eq!(
        rejected(r#"    <div dangerouslySetInnerHTML={html} />"#),
        Rule::RawHtml
    );
}

/// The most tempting hole: valid JSX, reached for constantly, and it would
/// reintroduce the CSS engine through the one door the Tailwind subset does not
/// guard.
#[test]
fn e012_inline_style_is_refused() {
    assert_eq!(
        rejected("    <div style={{ padding: 17 }} />"),
        Rule::InlineStyle
    );
}

#[test]
fn e014_a_class_component_is_refused() {
    let source = "export default class Home extends Component {}\n";
    assert_eq!(
        parse_frame(source, "Home").expect_err("refused").rule,
        Rule::ClassComponent
    );
}

#[test]
fn e013_one_component_per_file() {
    let source = concat!(
        "function Helper() { return (<div />); }\n",
        "export default function Home() { return (<div />); }\n"
    );
    assert_eq!(
        parse_frame(source, "Home").expect_err("refused").rule,
        Rule::OneComponentPerFile
    );
}

#[test]
fn e013_the_component_must_match_the_file_name() {
    let source = frame("    <div />");
    assert_eq!(
        parse_frame(&source, "Settings").expect_err("refused").rule,
        Rule::OneComponentPerFile
    );
}

#[test]
fn e009_an_arbitrary_import_is_refused() {
    let source = format!("import {{ x }} from \"lodash\";\n{}", frame("    <div />"));
    assert_eq!(
        parse_frame(&source, "Home").expect_err("refused").rule,
        Rule::Import
    );
}

#[test]
fn component_and_cva_imports_are_allowed() {
    let source = format!(
        "import {{ cva }} from \"class-variance-authority\";\nimport Card from \"./Card\";\n{}",
        frame("    <div />")
    );
    assert!(parse_frame(&source, "Home").is_ok());
}

// --- errors name the rule, and the place ---------------------------------

#[test]
fn an_error_carries_a_code_a_line_and_a_column() {
    let source = frame("    <div>{a + b}</div>");
    let failure = parse_frame(&source, "Home").expect_err("refused");
    assert_eq!(failure.rule.code(), "E-JSX-005");
    assert_eq!(failure.line, 3, "the line the expression is on");
    assert!(failure.column > 1);
    let rendered = failure.to_string();
    assert!(rendered.contains("E-JSX-005"), "{rendered}");
    assert!(rendered.contains("JavaScript engine"), "{rendered}");
}

/// Not a subset rule — the text is not JSX at all. It must still be a clean
/// error rather than a panic.
#[test]
fn unparseable_text_is_a_failure_not_a_panic() {
    let failure = parse_frame("export default function Home( {{{", "Home").expect_err("refused");
    assert_eq!(failure.rule, Rule::Syntax);
    assert!(failure.to_string().contains("E-JSX-SYNTAX"));
}

// --- the declared props block --------------------------------------------

#[test]
fn export_const_props_is_the_type_system() {
    let source = concat!(
        "export const props = {\n",
        "  variant: { type: \"variant\", values: [\"primary\"] },\n",
        "  label: { type: \"text\" },\n",
        "};\n",
        "export default function Button() { return (<button />); }\n"
    );
    let tree = parse_frame(source, "Button").expect("in the subset");
    assert_eq!(tree.declared(), ["variant", "label"]);

    // The names were all this kept until expansion needed more. The types and
    // the values are the type system; dropping them left the inspector with no
    // control to draw and `print_frame` writing `variant: {}` over the author's
    // declaration.
    let variant = tree.props.get("variant").expect("declared");
    assert_eq!(
        variant.ty,
        doc::jsx::PropType::Variant {
            values: alloc_vec(["primary"])
        }
    );
    assert_eq!(tree.props.get("label").map(|p| p.ty.name()), Some("text"));
}

fn alloc_vec<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.iter().map(ToString::to_string).collect()
}

#[test]
fn a_prop_type_outside_the_four_is_refused() {
    // The spec is explicit that there are four and no fifth. Skipping an
    // unknown one would leave the prop declared with no type and nobody able to
    // tell why its control is missing.
    let source = concat!(
        "export const props = {\n",
        "  count: { type: \"number\" },\n",
        "};\n",
        "export default function Button() { return (<button />); }\n"
    );
    let failure = parse_frame(source, "Button").expect_err("not in the subset");
    assert_eq!(failure.rule.code(), "E-JSX-015");
}

#[test]
fn a_declaration_with_no_type_is_read_as_text() {
    // `name: {}` is what this crate's own printer used to emit for every prop.
    // Refusing it now would make every file we have already written unreadable.
    let source = concat!(
        "export const props = { label: {} };\n",
        "export default function Button() { return (<button />); }\n"
    );
    let tree = parse_frame(source, "Button").expect("in the subset");
    assert_eq!(tree.props.get("label").map(|p| p.ty.name()), Some("text"));
}

#[test]
fn a_cva_table_is_read_from_the_top_level() {
    let source = concat!(
        "const button = cva(\"flex\", {\n",
        "  variants: { variant: { primary: \"bg-accent\" } },\n",
        "  defaultVariants: { variant: \"primary\" },\n",
        "});\n",
        "export default function Button() { return (<button className={button({ variant })} />); }\n"
    );
    let tree = parse_frame(source, "Button").expect("in the subset");
    let table = tree.cva.get("button").expect("the table is read");
    assert_eq!(table.base, "flex");
    assert_eq!(
        table
            .variants
            .get("variant")
            .and_then(|v| v.get("primary"))
            .map(String::as_str),
        Some("bg-accent")
    );
    assert_eq!(
        table.defaults.get("variant").map(String::as_str),
        Some("primary")
    );
}

// --- printing -------------------------------------------------------------

#[test]
fn a_parsed_frame_prints_back() {
    let source = frame(r#"    <div className="flex gap-4" />"#);
    let tree = parse_frame(&source, "Home").expect("in the subset");
    let printed = print_frame(&tree);
    assert!(printed.contains("export default function Home()"));
    assert!(printed.contains(r#"<div className="flex gap-4" />"#));
}

// --- editor chrome (D-103) --------------------------------------------------

#[test]
fn chrome_data_attributes_store_as_props_and_print_back() {
    let source = frame(concat!(
        r#"    <div className="flex" data-guides="v204 h128 v396" "#,
        r#"data-layout-grid="cols:12 gutter:24 margin:32 color:#FF00001A" />"#
    ));
    let tree = parse_frame(&source, "Home").expect("in the subset");
    // Stored under the prop names D-103 fixes, not the data spelling.
    assert_eq!(tree.root.get("prop:guides"), Some("\"v204 h128 v396\""));
    assert_eq!(
        tree.root.get("prop:layout-grid"),
        Some("\"cols:12 gutter:24 margin:32 color:#FF00001A\"")
    );
    // And printed back as the data spelling, byte-stably.
    let printed = print_frame(&tree);
    assert!(printed.contains(r#"data-guides="v204 h128 v396""#));
    assert!(printed.contains(r#"data-layout-grid="cols:12 gutter:24 margin:32 color:#FF00001A""#));
    let again = parse_frame(&printed, "Home").expect("round trips");
    assert_eq!(again.root, tree.root);
}
