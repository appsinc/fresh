//! Paper's inline-style export, converted to classes before parsing.
//!
//! The subset refuses `style` outright (E-JSX-012): inline style bypasses the
//! enumerable class vocabulary. An *import* is the one place a style attribute
//! legitimately arrives, so this pass rewrites each one into a `className`
//! **before** `doc` ever sees the text:
//!
//! - a declaration with an exact utility becomes that utility
//!   (`display: flex` → `flex`, `padding: 16px` → `p-[16px]`);
//! - everything else becomes the arbitrary-property spelling
//!   (`[align-self:stretch]`), which the class pass then preserves inert and
//!   flags (D-055), so the report names exactly which declarations had no
//!   utility, and none of them is lost.
//!
//! Rewrites are span edits over the same `oxc` parse `doc` uses, applied
//! back-to-front so earlier spans stay valid. Never a text scan: a brace in
//! a string must not look like syntax.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use crate::paper::module::snippet;
use crate::report::{Disposition, Report};

/// One span replaced by new text.
struct Edit {
    span: Span,
    text: String,
}

/// What kind of `className` attribute an element already carries.
enum ClassAttr {
    None,
    Literal(Span),
    Dynamic,
}

/// Rewrite every `style` attribute in the module into classes.
///
/// Returns the source untouched when it has no style attribute, and `None`
/// when the text does not parse at all; the caller reports that through the
/// module splitter, which produces the better message.
///
/// Dynamic style expressions, unconvertible object entries, and conflicts
/// with a non-literal `className={...}` are recorded on `report` instead of
/// being silently dropped or emitting an empty/duplicate `className`.
pub(crate) fn convert(source: &str, report: &mut Report) -> Option<String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }

    let mut edits: Vec<Edit> = Vec::new();
    for stmt in &parsed.program.body {
        match stmt {
            ast::Statement::FunctionDeclaration(function) => {
                function_body(source, function, report, &mut edits);
            }
            ast::Statement::ExportDefaultDeclaration(decl) => match &decl.declaration {
                ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    function_body(source, function, report, &mut edits);
                }
                other => {
                    if let Some(expr) = other.as_expression() {
                        expression(source, expr, report, &mut edits);
                    }
                }
            },
            ast::Statement::ExportDeclaration(decl) => match &decl.declaration {
                ast::Declaration::FunctionDeclaration(function) => {
                    function_body(source, function, report, &mut edits);
                }
                ast::Declaration::VariableDeclaration(var) => {
                    variable_declaration(source, var, report, &mut edits);
                }
                _ => {}
            },
            ast::Statement::VariableDeclaration(var) => {
                variable_declaration(source, var, report, &mut edits);
            }
            _ => {}
        }
    }
    if edits.is_empty() {
        return Some(source.to_string());
    }

    edits.sort_by_key(|edit| edit.span.start);
    let mut out = String::with_capacity(source.len());
    let mut at = 0usize;
    for edit in edits {
        let start = edit.span.start as usize;
        let end = edit.span.end as usize;
        if start < at {
            continue;
        }
        out.push_str(&source[at..start]);
        out.push_str(&edit.text);
        at = end;
    }
    out.push_str(&source[at..]);
    Some(out)
}

fn variable_declaration(
    source: &str,
    var: &ast::VariableDeclaration<'_>,
    report: &mut Report,
    edits: &mut Vec<Edit>,
) {
    for declarator in &var.declarations {
        if let Some(init) = &declarator.init {
            expression(source, init, report, edits);
        }
    }
}

fn function_body(
    source: &str,
    function: &ast::Function<'_>,
    report: &mut Report,
    edits: &mut Vec<Edit>,
) {
    let Some(body) = &function.body else { return };
    for stmt in &body.statements {
        statement(source, stmt, report, edits);
    }
}

fn statement(source: &str, stmt: &ast::Statement<'_>, report: &mut Report, edits: &mut Vec<Edit>) {
    match stmt {
        ast::Statement::ReturnStatement(ret) => {
            if let Some(argument) = &ret.argument {
                expression(source, argument, report, edits);
            }
        }
        ast::Statement::BlockStatement(block) => {
            for inner in &block.body {
                statement(source, inner, report, edits);
            }
        }
        ast::Statement::IfStatement(if_stmt) => {
            statement(source, &if_stmt.consequent, report, edits);
            if let Some(alternate) = &if_stmt.alternate {
                statement(source, alternate, report, edits);
            }
        }
        ast::Statement::SwitchStatement(switch) => {
            for case in &switch.cases {
                for inner in &case.consequent {
                    statement(source, inner, report, edits);
                }
            }
        }
        ast::Statement::TryStatement(try_stmt) => {
            for inner in &try_stmt.block.body {
                statement(source, inner, report, edits);
            }
            if let Some(handler) = &try_stmt.handler {
                for inner in &handler.body.body {
                    statement(source, inner, report, edits);
                }
            }
            if let Some(finalizer) = &try_stmt.finalizer {
                for inner in &finalizer.body {
                    statement(source, inner, report, edits);
                }
            }
        }
        ast::Statement::ForStatement(f) => statement(source, &f.body, report, edits),
        ast::Statement::ForInStatement(f) => statement(source, &f.body, report, edits),
        ast::Statement::ForOfStatement(f) => statement(source, &f.body, report, edits),
        ast::Statement::WhileStatement(w) => statement(source, &w.body, report, edits),
        ast::Statement::DoWhileStatement(dw) => statement(source, &dw.body, report, edits),
        ast::Statement::LabeledStatement(l) => statement(source, &l.body, report, edits),
        ast::Statement::VariableDeclaration(var) => {
            variable_declaration(source, var, report, edits);
        }
        ast::Statement::FunctionDeclaration(function) => {
            function_body(source, function, report, edits);
        }
        ast::Statement::ExpressionStatement(es) => {
            expression(source, &es.expression, report, edits);
        }
        _ => {}
    }
}

fn expression(
    source: &str,
    expr: &ast::Expression<'_>,
    report: &mut Report,
    edits: &mut Vec<Edit>,
) {
    match expr {
        ast::Expression::JSXElement(element) => jsx_element(source, element, report, edits),
        ast::Expression::JSXFragment(fragment) => {
            children(source, &fragment.children, report, edits);
        }
        ast::Expression::ParenthesizedExpression(inner) => {
            expression(source, &inner.expression, report, edits);
        }
        ast::Expression::ConditionalExpression(cond) => {
            expression(source, &cond.consequent, report, edits);
            expression(source, &cond.alternate, report, edits);
        }
        ast::Expression::LogicalExpression(log) => {
            expression(source, &log.left, report, edits);
            expression(source, &log.right, report, edits);
        }
        ast::Expression::ArrowFunctionExpression(arrow) => match &arrow.body {
            ast::ArrowFunctionBody::FunctionBody(body) => {
                for stmt in &body.statements {
                    statement(source, stmt, report, edits);
                }
            }
            other => {
                if let Some(inner) = other.as_expression() {
                    expression(source, inner, report, edits);
                }
            }
        },
        ast::Expression::FunctionExpression(function) => {
            function_body(source, function, report, edits);
        }
        ast::Expression::CallExpression(call) => {
            for arg in &call.arguments {
                if let Some(inner) = arg.as_expression() {
                    expression(source, inner, report, edits);
                }
            }
        }
        ast::Expression::ArrayExpression(array) => {
            for item in &array.elements {
                if let Some(inner) = item.as_expression() {
                    expression(source, inner, report, edits);
                }
            }
        }
        ast::Expression::SequenceExpression(seq) => {
            for inner in &seq.expressions {
                expression(source, inner, report, edits);
            }
        }
        _ => {}
    }
}

fn jsx_element(
    source: &str,
    element: &ast::JSXElement<'_>,
    report: &mut Report,
    edits: &mut Vec<Edit>,
) {
    let tag = source
        .get(
            element.opening_element.name.span().start as usize
                ..element.opening_element.name.span().end as usize,
        )
        .unwrap_or("element");

    // The element's own style attribute, merged into its className when it
    // has a literal one, reported on conflict when className is dynamic, or
    // standing in for it when it has none.
    let mut class_attr = ClassAttr::None;
    let mut style: Option<(Span, Vec<(String, String)>)> = None;

    for attribute in &element.opening_element.attributes {
        let ast::JSXAttributeItem::Attribute(attribute) = attribute else {
            continue;
        };
        let ast::JSXAttributeName::Identifier(name) = &attribute.name else {
            continue;
        };
        match name.name.as_str() {
            "className" => match &attribute.value {
                Some(ast::JSXAttributeValue::StringLiteral(literal)) => {
                    class_attr = ClassAttr::Literal(literal.span);
                }
                Some(_) => {
                    class_attr = ClassAttr::Dynamic;
                }
                None => {}
            },
            "style" => {
                style = Some((
                    attribute.span,
                    declarations(source, tag, attribute.span, &attribute.value, report),
                ));
            }
            _ => {}
        }

        // Styles can also hide inside attribute values that are elements.
        if let Some(ast::JSXAttributeValue::Element(inner)) = &attribute.value {
            jsx_element(source, inner, report, edits);
        }
        if let Some(ast::JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(inner) = container.expression.as_expression()
        {
            expression(source, inner, report, edits);
        }
    }

    if let Some((span, declarations)) = style {
        let classes = declarations
            .iter()
            .map(|(property, value)| utility(property, value))
            .collect::<Vec<String>>()
            .join(" ");
        match class_attr {
            // `className={expr}` plus `style=...`: preserve the dynamic
            // className, drop the style attribute so neither a duplicate
            // className nor E-JSX-012 reaches `doc`, and report the conflict.
            ClassAttr::Dynamic => {
                let reason = if classes.is_empty() {
                    "cannot merge style into dynamic className={...} expression \
                     without emitting a duplicate className"
                        .to_string()
                } else {
                    format!(
                        "cannot merge style (`{classes}`) into dynamic className={{...}} \
                         expression without emitting a duplicate className"
                    )
                };
                report.push(tag, &snippet(source, span), Disposition::Dropped { reason });
                edits.push(Edit {
                    span,
                    text: String::new(),
                });
            }
            // `className="a b"` plus `style=...`: extend the literal, drop the
            // style attribute. The literal's span includes its quotes.
            ClassAttr::Literal(literal) => {
                if !classes.is_empty() {
                    let existing = source
                        .get(literal.start as usize + 1..literal.end as usize - 1)
                        .unwrap_or_default();
                    let text = if existing.is_empty() {
                        format!("\"{classes}\"")
                    } else {
                        format!("\"{existing} {classes}\"")
                    };
                    edits.push(Edit {
                        span: literal,
                        text,
                    });
                }
                edits.push(Edit {
                    span,
                    text: String::new(),
                });
            }
            ClassAttr::None => {
                let text = if classes.is_empty() {
                    String::new()
                } else {
                    format!("className=\"{classes}\"")
                };
                edits.push(Edit { span, text });
            }
        }
    }

    children(source, &element.children, report, edits);
}

fn children(
    source: &str,
    list: &oxc_allocator::Vec<'_, ast::JSXChild<'_>>,
    report: &mut Report,
    edits: &mut Vec<Edit>,
) {
    for child in list {
        match child {
            ast::JSXChild::Element(element) => jsx_element(source, element, report, edits),
            ast::JSXChild::Fragment(fragment) => {
                children(source, &fragment.children, report, edits);
            }
            ast::JSXChild::ExpressionContainer(container) => {
                if let Some(inner) = container.expression.as_expression() {
                    expression(source, inner, report, edits);
                }
            }
            _ => {}
        }
    }
}

/// The declarations in a style attribute, as `(kebab-property, value)`.
///
/// Two forms arrive: `style="width: 100px"` and `style={{ width: "100px" }}`.
/// React's object form makes a bare number a px length except on the
/// unitless properties, and the conversion honours that. Dynamic expressions,
/// spreads, computed keys, and non-literal property values are reported as
/// dropped rather than silently vanishing.
fn declarations(
    source: &str,
    tag: &str,
    attr_span: Span,
    value: &Option<ast::JSXAttributeValue<'_>>,
    report: &mut Report,
) -> Vec<(String, String)> {
    match value {
        Some(ast::JSXAttributeValue::StringLiteral(literal)) => literal
            .value
            .as_str()
            .unwrap_or_default()
            .split(';')
            .filter_map(|declaration| {
                let (property, value) = declaration.split_once(':')?;
                let (property, value) = (property.trim(), value.trim());
                (!property.is_empty() && !value.is_empty())
                    .then(|| (property.to_ascii_lowercase(), value.to_string()))
            })
            .collect(),
        Some(ast::JSXAttributeValue::ExpressionContainer(container)) => {
            let Some(ast::Expression::ObjectExpression(object)) =
                container.expression.as_expression()
            else {
                report.push(
                    tag,
                    &snippet(source, attr_span),
                    Disposition::Dropped {
                        reason: "dynamic style expression cannot be converted to classes"
                            .to_string(),
                    },
                );
                return Vec::new();
            };
            object
                .properties
                .iter()
                .filter_map(|property| {
                    let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                        report.push(
                            tag,
                            &snippet(source, property.span()),
                            Disposition::Dropped {
                                reason: "spread property in style object cannot be converted \
                                         to classes"
                                    .to_string(),
                            },
                        );
                        return None;
                    };
                    let key_name = p.key.static_name();
                    let Some(static_name) = key_name
                        .as_ref()
                        .and_then(oxc_ast::StaticPropertyName::as_str)
                    else {
                        report.push(
                            tag,
                            &snippet(source, p.span),
                            Disposition::Dropped {
                                reason: "computed style property key cannot be converted \
                                         to classes"
                                    .to_string(),
                            },
                        );
                        return None;
                    };
                    let name = kebab(static_name);
                    let value = match &p.value {
                        ast::Expression::StringLiteral(s) => s.value.as_str()?.to_string(),
                        ast::Expression::NumericLiteral(n) => {
                            format_number(&name, &n.raw_str(), false)
                        }
                        ast::Expression::UnaryExpression(unary) => {
                            match (unary.operator, &unary.argument) {
                                (
                                    ast::UnaryOperator::UnaryNegation,
                                    ast::Expression::NumericLiteral(n),
                                ) => format_number(&name, &n.raw_str(), true),
                                (
                                    ast::UnaryOperator::UnaryPlus,
                                    ast::Expression::NumericLiteral(n),
                                ) => format_number(&name, &n.raw_str(), false),
                                _ => {
                                    report.push(
                                        tag,
                                        &snippet(source, p.span),
                                        Disposition::Dropped {
                                            reason: "dynamic style property value cannot be \
                                                     converted to classes"
                                                .to_string(),
                                        },
                                    );
                                    return None;
                                }
                            }
                        }
                        _ => {
                            report.push(
                                tag,
                                &snippet(source, p.span),
                                Disposition::Dropped {
                                    reason: "dynamic style property value cannot be \
                                             converted to classes"
                                        .to_string(),
                                },
                            );
                            return None;
                        }
                    };
                    Some((name, value))
                })
                .collect()
        }
        _ => {
            report.push(
                tag,
                &snippet(source, attr_span),
                Disposition::Dropped {
                    reason: "style attribute without a static value cannot be converted \
                             to classes"
                        .to_string(),
                },
            );
            Vec::new()
        }
    }
}

fn format_number(name: &str, raw: &str, negative: bool) -> String {
    let prefix = if negative { "-" } else { "" };
    if UNITLESS.contains(&name) {
        format!("{prefix}{raw}")
    } else {
        format!("{prefix}{raw}px")
    }
}

/// Properties React leaves unitless in the object form.
const UNITLESS: &[&str] = &["font-weight", "line-height", "opacity", "z-index", "flex"];

fn kebab(camel: &str) -> String {
    let mut out = String::with_capacity(camel.len() + 4);
    for c in camel.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The exact utility for one declaration, or the arbitrary-property spelling
/// when none exists, which the class pass preserves inert and the report
/// flags, naming the declaration (D-055).
fn utility(property: &str, value: &str) -> String {
    if let Some(class) = exact(property, value) {
        return class;
    }
    // Tailwind's arbitrary-property syntax carries the declaration verbatim,
    // spaces as underscores.
    format!("[{property}:{}]", value.replace(' ', "_"))
}

/// The table of exact conversions. Deliberately small: only a spelling whose
/// meaning is *identical* to the declaration converts; a near miss would be a
/// silent change to the design, which is the one thing an import must not do.
#[allow(clippy::too_many_lines)]
fn exact(property: &str, value: &str) -> Option<String> {
    let length = |v: &str| is_px(v) || is_percent(v);
    match property {
        "display" => match value {
            "flex" => Some("flex".to_string()),
            "inline-flex" => Some("inline-flex".to_string()),
            "grid" => Some("grid".to_string()),
            "block" => Some("block".to_string()),
            "inline-block" => Some("inline-block".to_string()),
            "none" => Some("hidden".to_string()),
            _ => None,
        },
        "flex-direction" => match value {
            "row" => Some("flex-row".to_string()),
            "column" => Some("flex-col".to_string()),
            "row-reverse" => Some("flex-row-reverse".to_string()),
            "column-reverse" => Some("flex-col-reverse".to_string()),
            _ => None,
        },
        "align-items" => match value {
            "flex-start" | "start" => Some("items-start".to_string()),
            "center" => Some("items-center".to_string()),
            "flex-end" | "end" => Some("items-end".to_string()),
            "stretch" => Some("items-stretch".to_string()),
            "baseline" => Some("items-baseline".to_string()),
            _ => None,
        },
        "justify-content" => match value {
            "flex-start" | "start" => Some("justify-start".to_string()),
            "center" => Some("justify-center".to_string()),
            "flex-end" | "end" => Some("justify-end".to_string()),
            "space-between" => Some("justify-between".to_string()),
            "space-around" => Some("justify-around".to_string()),
            "space-evenly" => Some("justify-evenly".to_string()),
            _ => None,
        },
        "gap" => is_px(value).then(|| format!("gap-[{value}]")),
        "row-gap" => is_px(value).then(|| format!("gap-y-[{value}]")),
        "column-gap" => is_px(value).then(|| format!("gap-x-[{value}]")),
        "width" => length(value).then(|| format!("w-[{value}]")),
        "height" => length(value).then(|| format!("h-[{value}]")),
        "min-width" => length(value).then(|| format!("min-w-[{value}]")),
        "min-height" => length(value).then(|| format!("min-h-[{value}]")),
        "max-width" => length(value).then(|| format!("max-w-[{value}]")),
        "max-height" => length(value).then(|| format!("max-h-[{value}]")),
        "padding" => sides(value, "p", false),
        "margin" => sides(value, "m", true),
        "background" | "background-color" => is_hex(value).then(|| format!("bg-[{value}]")),
        "color" => is_hex(value).then(|| format!("text-[{value}]")),
        "border-radius" => is_px(value).then(|| format!("rounded-[{value}]")),
        "font-size" => is_px(value).then(|| format!("text-[{value}]")),
        "font-weight" => weight(value),
        _ => None,
    }
}

/// `padding: 16px`, `padding: 8px 16px`, `padding: 1px 2px 3px 4px`, and
/// signed lengths for `margin`.
fn sides(value: &str, stem: &str, allow_negative: bool) -> Option<String> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    let valid = |part: &str| {
        if allow_negative {
            is_signed_px(part)
        } else {
            is_px(part)
        }
    };
    if !parts.iter().all(|part| valid(part)) {
        return None;
    }
    let class = |s: &str, part: &str| match part.strip_prefix('-') {
        Some(abs) if allow_negative => format!("-{s}-[{abs}]"),
        _ => format!("{s}-[{part}]"),
    };
    match parts.as_slice() {
        [all] => Some(class(stem, all)),
        [vertical, horizontal] => Some(format!(
            "{} {}",
            class(&format!("{stem}x"), horizontal),
            class(&format!("{stem}y"), vertical)
        )),
        [top, right, bottom, left] => Some(format!(
            "{} {} {} {}",
            class(&format!("{stem}t"), top),
            class(&format!("{stem}r"), right),
            class(&format!("{stem}b"), bottom),
            class(&format!("{stem}l"), left)
        )),
        _ => None,
    }
}

fn weight(value: &str) -> Option<String> {
    let name = match value {
        "100" => "thin",
        "200" => "extralight",
        "300" => "light",
        "400" | "normal" => "normal",
        "500" => "medium",
        "600" => "semibold",
        "700" | "bold" => "bold",
        "800" => "extrabold",
        "900" => "black",
        _ => return None,
    };
    Some(format!("font-{name}"))
}

fn is_px(value: &str) -> bool {
    value
        .strip_suffix("px")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn is_signed_px(value: &str) -> bool {
    let value = value.strip_prefix('-').unwrap_or(value);
    is_px(value)
}

fn is_percent(value: &str) -> bool {
    value
        .strip_suffix('%')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn is_hex(value: &str) -> bool {
    value.strip_prefix('#').is_some_and(|hex| {
        matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
    })
}
