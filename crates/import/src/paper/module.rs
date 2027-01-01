//! Slicing a Paper export module into the files `doc` accepts.
//!
//! Paper's `export_jsx` emits **one module**: the components a page uses as
//! plain functions, their `cva` tables as top-level `const`s, and the page
//! itself as the default export. Our format is one component per file
//! (`0004-jsx-subset.md`, E-JSX-013), so the importer cuts the module along
//! its top-level declarations and hands each component to
//! [`doc::jsx::parse_frame`] as the single-component file it expects.
//!
//! The cut is by **span**, through the same `oxc` parse `doc` uses, never by
//! scanning text: a brace in a class string must not end a function.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_parser::Parser;
use oxc_span::SourceType;

use crate::report::{Disposition, Report};

/// A destructured parameter: its name and its JSON-encoded literal default.
type Param = (String, Option<String>);
/// A function cut out of the module: name, source text, parameters.
type Cut = (String, String, Vec<Param>);

/// One component sliced out of the module, ready for `parse_frame`.
pub(crate) struct Piece {
    /// The component's name, which `parse_frame` checks the source against.
    pub name: String,
    /// A single-component file: the `cva` consts it uses, any `export const
    /// props` that preceded it, and the function as a default export.
    pub source: String,
    /// The function's destructured parameters: `(name, JSON-encoded default)`.
    /// What `export const props` is synthesised from for a helper component.
    pub params: Vec<Param>,
}

/// The module, cut.
pub(crate) struct Module {
    /// The default export: the page.
    pub page: Piece,
    /// Every other top-level function: the components the page uses.
    pub helpers: Vec<Piece>,
}

/// Cut a module into components, reporting every statement that cannot come.
///
/// # Errors
/// A sentence with a line and column when the text is not valid JSX at all,
/// or when no default export exists to be the page. No partial module is
/// returned: a file we cannot parse is a file we do not touch.
pub(crate) fn split(source: &str, report: &mut Report) -> Result<Module, String> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::tsx()).parse();
    if let Some(first) = parsed.diagnostics.first() {
        let offset = first
            .labels
            .first()
            .map_or(0, oxc_span::LabeledSpan::offset);
        let (line, column) = line_column(source, offset as usize);
        return Err(format!("{line}:{column}: this is not valid JSX"));
    }

    let mut tables: Vec<(String, String)> = Vec::new();
    let mut functions: Vec<Cut> = Vec::new();
    let mut page: Option<Cut> = None;
    let mut pending_props: Option<String> = None;

    for statement in &parsed.program.body {
        match statement {
            ast::Statement::ImportDeclaration(decl) => {
                let from = decl.source.value.as_str().unwrap_or_default();
                // The two imports our own files carry mean nothing once the
                // module is cut (each piece stands alone); anything else is
                // a dependency we cannot bring.
                if !(from.starts_with('.') || from == "class-variance-authority") {
                    report.push(
                        "module",
                        &snippet(source, decl.span),
                        Disposition::Dropped {
                            reason: format!(
                                "an import from `{from}` names code outside this file, \
                                 which an import cannot bring"
                            ),
                        },
                    );
                }
            }
            ast::Statement::VariableDeclaration(var) => {
                collect_variable_declaration(
                    source,
                    var,
                    None,
                    &mut tables,
                    &mut pending_props,
                    report,
                );
            }
            ast::Statement::ExportDeclaration(decl) => match &decl.declaration {
                ast::Declaration::FunctionDeclaration(function) => {
                    if let Some((name, body, params)) = read_function(source, function, false) {
                        let body = attach_props(&mut pending_props, body);
                        functions.push((name, body, params));
                    }
                }
                ast::Declaration::VariableDeclaration(var) => {
                    collect_variable_declaration(
                        source,
                        var,
                        Some(decl.span),
                        &mut tables,
                        &mut pending_props,
                        report,
                    );
                }
                ast::Declaration::TSTypeAliasDeclaration(_)
                | ast::Declaration::TSInterfaceDeclaration(_) => {
                    report.push(
                        "module",
                        &snippet(source, decl.span),
                        Disposition::Dropped {
                            reason: "a type declaration carries no runtime UI and is \
                                     dropped during import"
                                .to_string(),
                        },
                    );
                }
                _ => {
                    report.push(
                        "module",
                        &snippet(source, decl.span),
                        Disposition::Dropped {
                            reason: "only exported functions, cva() tables, and `props` \
                                     are carried from a module"
                                .to_string(),
                        },
                    );
                }
            },
            ast::Statement::FunctionDeclaration(function) => {
                if let Some((name, body, params)) = read_function(source, function, false) {
                    let body = attach_props(&mut pending_props, body);
                    functions.push((name, body, params));
                }
            }
            ast::Statement::ExportDefaultDeclaration(decl) => {
                if let ast::ExportDefaultDeclarationKind::FunctionDeclaration(function) =
                    &decl.declaration
                    && let Some((name, _, params)) = read_function(source, function, true)
                {
                    let body = attach_props(&mut pending_props, text(source, decl.span));
                    page = Some((name, body, params));
                } else {
                    report.push(
                        "module",
                        &snippet(source, decl.span),
                        Disposition::Dropped {
                            reason: "only a function can be the page's default export".to_string(),
                        },
                    );
                }
            }
            other => {
                let span = oxc_span::GetSpan::span(other);
                report.push(
                    "module",
                    &snippet(source, span),
                    Disposition::Dropped {
                        reason: "a top-level statement that declares nothing is a program, \
                                 and the design file is not one (D-019)"
                            .to_string(),
                    },
                );
            }
        }
    }

    let Some((page_name, page_body, page_params)) = page else {
        return Err("no default export: a Paper export ends in \
                    `export default function …`"
            .to_string());
    };

    let assemble = |body: &str| -> String {
        let mut out = String::new();
        for (table, decl) in &tables {
            if calls_table(body, table) {
                out.push_str(decl);
                out.push_str("\n\n");
            }
        }
        out.push_str(body);
        out.push('\n');
        out
    };

    let helpers = functions
        .into_iter()
        .map(|(name, body, params)| Piece {
            source: assemble(&format!("export default {body}")),
            name,
            params,
        })
        .collect();

    Ok(Module {
        page: Piece {
            source: assemble(&page_body),
            name: page_name,
            params: page_params,
        },
        helpers,
    })
}

/// A function's name, source text and destructured parameters.
///
/// `None` only for an anonymous function, which cannot be a component: our
/// format names the component for the file.
fn read_function(source: &str, function: &ast::Function<'_>, nameless_ok: bool) -> Option<Cut> {
    let name = match &function.id {
        Some(id) => id.name.to_string(),
        None if nameless_ok => "Imported".to_string(),
        None => return None,
    };
    let params = function
        .params
        .items
        .first()
        .map(|param| destructured(&param.pattern))
        .unwrap_or_default();
    Some((name, text(source, function.span), params))
}

/// The names and literal defaults in `({ variant = "primary", count = 3 })`.
fn destructured(pattern: &ast::BindingPattern<'_>) -> Vec<Param> {
    let ast::BindingPattern::ObjectPattern(object) = pattern else {
        return Vec::new();
    };
    object
        .properties
        .iter()
        .filter_map(|property| {
            let name = property
                .key
                .static_name()
                .as_ref()
                .and_then(oxc_ast::StaticPropertyName::as_str)?
                .to_string();
            let default = match &property.value {
                ast::BindingPattern::AssignmentPattern(assign) => json_default(&assign.right),
                _ => None,
            };
            Some((name, default))
        })
        .collect()
}

/// Route a top-level (or exported) `const` declaration: `export const props`
/// attaches to the next component, `cva(...)` joins `tables`, anything else
/// is reported as dropped.
fn collect_variable_declaration(
    source: &str,
    var: &ast::VariableDeclaration<'_>,
    export_span: Option<oxc_span::Span>,
    tables: &mut Vec<(String, String)>,
    pending_props: &mut Option<String>,
    report: &mut Report,
) {
    let single = var.declarations.len() == 1;
    for declarator in &var.declarations {
        let Some(name) = declarator.id.get_identifier_name() else {
            continue;
        };
        if export_span.is_some() && name.as_str() == "props" {
            let props_text = if single {
                text(source, export_span.unwrap_or(var.span))
            } else {
                format!(
                    "export {} {};",
                    var.kind.as_str(),
                    text(source, declarator.span)
                )
            };
            *pending_props = Some(props_text);
        } else if matches!(&declarator.init, Some(ast::Expression::CallExpression(call))
            if call.callee.is_specific_id("cva"))
        {
            let decl_text = if single {
                text(source, var.span)
            } else {
                format!("{} {};", var.kind.as_str(), text(source, declarator.span))
            };
            tables.push((name.to_string(), decl_text));
        } else {
            report.push(
                "module",
                &snippet(source, export_span.unwrap_or(var.span)),
                Disposition::Dropped {
                    reason: "a top-level value that is not a cva() table is a \
                             program, and the design file is not one (D-019)"
                        .to_string(),
                },
            );
        }
    }
}

/// Identifier-safe check for whether `body` calls `table(...)`, so `card`
/// does not match `discard(` or `obj.card(`.
fn calls_table(body: &str, table: &str) -> bool {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut search_from = 0usize;
    while let Some(rel) = body[search_from..].find(table) {
        let start = search_from + rel;
        let end = start + table.len();
        let before_ok = body[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_ident(c) && c != '.');
        let after_ok = body[end..].trim_start().starts_with('(');
        if before_ok && after_ok {
            return true;
        }
        let step = body[start..].chars().next().map_or(1, char::len_utf8);
        search_from = start + step;
    }
    false
}

/// A literal default, JSON-encoded the way `export const props` carries it.
fn json_default(expression: &ast::Expression<'_>) -> Option<String> {
    match expression {
        ast::Expression::StringLiteral(literal) => literal
            .value
            .as_str()
            .map(|text| serde_json::Value::from(text).to_string()),
        ast::Expression::BooleanLiteral(literal) => {
            Some(if literal.value { "true" } else { "false" }.to_string())
        }
        ast::Expression::NumericLiteral(literal) => Some(literal.raw_str().to_string()),
        ast::Expression::UnaryExpression(unary) => match (unary.operator, &unary.argument) {
            (ast::UnaryOperator::UnaryNegation, ast::Expression::NumericLiteral(literal)) => {
                Some(format!("-{}", literal.raw_str()))
            }
            (ast::UnaryOperator::UnaryPlus, ast::Expression::NumericLiteral(literal)) => {
                Some(literal.raw_str().to_string())
            }
            _ => None,
        },
        _ => None,
    }
}

fn attach_props(pending: &mut Option<String>, body: String) -> String {
    match pending.take() {
        Some(props) => format!("{props}\n\n{body}"),
        None => body,
    }
}

fn text(source: &str, span: oxc_span::Span) -> String {
    source
        .get(span.start as usize..span.end as usize)
        .unwrap_or_default()
        .to_string()
}

/// The first 40 characters of a span, for a report item.
pub(crate) fn snippet(source: &str, span: oxc_span::Span) -> String {
    text(source, span).chars().take(40).collect()
}

/// Line and column of a byte offset, 1-based, the way `doc`'s failures count.
pub(crate) fn line_column(source: &str, offset: usize) -> (u32, u32) {
    let upto = &source[..offset.min(source.len())];
    let line = upto.bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    let column = upto
        .rsplit('\n')
        .next()
        .map_or(1, |l| l.chars().count() as u32 + 1);
    (line, column)
}
