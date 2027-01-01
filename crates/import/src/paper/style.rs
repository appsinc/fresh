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
//!   flags (D-055) — so the report names exactly which declarations had no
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
use oxc_span::{SourceType, Span};

/// One span replaced by new text.
struct Edit {
    span: Span,
    text: String,
}

/// Rewrite every `style` attribute in the module into classes.
///
/// Returns the source untouched when it has no style attribute, and `None`
/// when the text does not parse at all — the caller reports that through the
/// module splitter, which produces the better message.
#[must_use]
pub(crate) fn convert(source: &str) -> Option<String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::jsx()).parse();
    if !parsed.diagnostics.is_empty() {
        return None;
    }

    let mut edits: Vec<Edit> = Vec::new();
    for statement in &parsed.program.body {
        match statement {
            ast::Statement::FunctionDeclaration(function) => {
                function_body(source, function, &mut edits);
            }
            ast::Statement::ExportDefaultDeclaration(decl) => {
                if let ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &decl.declaration
                {
                    function_body(source, function, &mut edits);
                }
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

fn function_body(source: &str, function: &ast::Function<'_>, edits: &mut Vec<Edit>) {
    let Some(body) = &function.body else { return };
    for statement in &body.statements {
        if let ast::Statement::ReturnStatement(ret) = statement
            && let Some(argument) = &ret.argument
        {
            expression(source, argument, edits);
        }
    }
}

fn expression(source: &str, expr: &ast::Expression<'_>, edits: &mut Vec<Edit>) {
    match expr {
        ast::Expression::JSXElement(element) => jsx_element(source, element, edits),
        ast::Expression::JSXFragment(fragment) => children(source, &fragment.children, edits),
        ast::Expression::ParenthesizedExpression(inner) => {
            expression(source, &inner.expression, edits);
        }
        _ => {}
    }
}

fn jsx_element(source: &str, element: &ast::JSXElement<'_>, edits: &mut Vec<Edit>) {
    // The element's own style attribute, merged into its className when it
    // has one, or standing in for it when it does not.
    let mut class_literal: Option<Span> = None;
    let mut style: Option<(Span, Vec<(String, String)>)> = None;

    for attribute in &element.opening_element.attributes {
        let ast::JSXAttributeItem::Attribute(attribute) = attribute else {
            continue;
        };
        let ast::JSXAttributeName::Identifier(name) = &attribute.name else {
            continue;
        };
        match name.name.as_str() {
            "className" => {
                if let Some(ast::JSXAttributeValue::StringLiteral(literal)) = &attribute.value {
                    class_literal = Some(literal.span);
                }
            }
            "style" => {
                style = Some((attribute.span, declarations(&attribute.value)));
            }
            _ => {}
        }

        // Styles can also hide inside attribute values that are elements.
        if let Some(ast::JSXAttributeValue::Element(inner)) = &attribute.value {
            jsx_element(source, inner, edits);
        }
        if let Some(ast::JSXAttributeValue::ExpressionContainer(container)) = &attribute.value
            && let Some(inner) = container.expression.as_expression()
        {
            expression(source, inner, edits);
        }
    }

    if let Some((span, declarations)) = style {
        let classes: Vec<String> = declarations
            .iter()
            .map(|(property, value)| utility(property, value))
            .collect();
        let classes = classes.join(" ");
        match class_literal {
            // `className="a b"` plus `style=…`: extend the literal, drop the
            // style attribute. The literal's span includes its quotes.
            Some(literal) => {
                let existing = source
                    .get(literal.start as usize + 1..literal.end as usize - 1)
                    .unwrap_or_default();
                edits.push(Edit {
                    span: literal,
                    text: format!("\"{existing} {classes}\""),
                });
                edits.push(Edit {
                    span,
                    text: String::new(),
                });
            }
            None => edits.push(Edit {
                span,
                text: format!("className=\"{classes}\""),
            }),
        }
    }

    children(source, &element.children, edits);
}

fn children(source: &str, list: &oxc_allocator::Vec<'_, ast::JSXChild<'_>>, edits: &mut Vec<Edit>) {
    for child in list {
        match child {
            ast::JSXChild::Element(element) => jsx_element(source, element, edits),
            ast::JSXChild::Fragment(fragment) => children(source, &fragment.children, edits),
            ast::JSXChild::ExpressionContainer(container) => {
                if let Some(inner) = container.expression.as_expression() {
                    expression(source, inner, edits);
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
/// unitless properties, and the conversion honours that.
fn declarations(value: &Option<ast::JSXAttributeValue<'_>>) -> Vec<(String, String)> {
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
                return Vec::new();
            };
            object
                .properties
                .iter()
                .filter_map(|property| {
                    let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                        return None;
                    };
                    let name = kebab(
                        p.key
                            .static_name()
                            .as_ref()
                            .and_then(oxc_ast::StaticPropertyName::as_str)?,
                    );
                    let value = match &p.value {
                        ast::Expression::StringLiteral(s) => s.value.as_str()?.to_string(),
                        ast::Expression::NumericLiteral(n) => {
                            if UNITLESS.contains(&name.as_str()) {
                                n.raw_str().to_string()
                            } else {
                                format!("{}px", n.raw_str())
                            }
                        }
                        _ => return None,
                    };
                    Some((name, value))
                })
                .collect()
        }
        _ => Vec::new(),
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
/// when none exists — which the class pass preserves inert and the report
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
        "padding" => sides(value, "p"),
        "margin" => sides(value, "m"),
        "background" | "background-color" => is_hex(value).then(|| format!("bg-[{value}]")),
        "color" => is_hex(value).then(|| format!("text-[{value}]")),
        "border-radius" => is_px(value).then(|| format!("rounded-[{value}]")),
        "font-size" => is_px(value).then(|| format!("text-[{value}]")),
        "font-weight" => weight(value),
        _ => None,
    }
}

/// `padding: 16px`, `padding: 8px 16px`, `padding: 1px 2px 3px 4px`.
fn sides(value: &str, stem: &str) -> Option<String> {
    let parts: Vec<&str> = value.split_whitespace().collect();
    if !parts.iter().all(|part| is_px(part)) {
        return None;
    }
    match parts.as_slice() {
        [all] => Some(format!("{stem}-[{all}]")),
        [vertical, horizontal] => Some(format!("{stem}x-[{horizontal}] {stem}y-[{vertical}]")),
        [top, right, bottom, left] => Some(format!(
            "{stem}t-[{top}] {stem}r-[{right}] {stem}b-[{bottom}] {stem}l-[{left}]"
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
