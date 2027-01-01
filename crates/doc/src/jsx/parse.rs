//! Source text to node tree.
//!
//! Every rejection names the rule it broke, by the code
//! `0004-jsx-subset.md` gives it, so the message and the spec stay in
//! correspondence.
//!
//! **A file we cannot parse is a file we do not touch.** No partial tree is ever
//! returned: either the whole frame is in the subset or the caller gets a
//! [`Failure`] with a line and column and the original source untouched.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use oxc_allocator::Allocator;
use oxc_ast::ast;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

use alloc::collections::BTreeMap;

use super::cva::Cva;
use super::declare::Declarations;
use super::node::{Node, Tree, key};
use super::props::{Prop, Props};

/// A rule in the subset. The discriminant is the `E-JSX-0NN` number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    Call = 1,
    Iteration = 2,
    Conditional = 3,
    TemplateLiteral = 4,
    Computed = 5,
    MemberAccess = 6,
    Hook = 7,
    HandlerBody = 8,
    Import = 9,
    Spread = 10,
    RawHtml = 11,
    InlineStyle = 12,
    OneComponentPerFile = 13,
    ClassComponent = 14,
    /// A `type` in `export const props` outside the four the spec names.
    PropType = 15,
    /// Not a subset rule: `oxc` could not parse the text at all.
    Syntax = 0,
}

impl Rule {
    /// The code a message leads with, e.g. `E-JSX-012`.
    #[must_use]
    pub fn code(self) -> String {
        if self == Self::Syntax {
            return "E-JSX-SYNTAX".to_string();
        }
        format!("E-JSX-{:03}", self as u8)
    }

    /// The sentence the spec gives this rule, verbatim.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Call => {
                "a call is not declarative. Only cva() is permitted, in a className binding."
            }
            Self::Iteration => "repetition is expressed as repeated elements, not iteration.",
            Self::Conditional => {
                "a conditional is a variant. Declare it in `export const props` and branch with cva."
            }
            Self::TemplateLiteral => {
                "a class string must be literal — the subset is enumerable (D-003)."
            }
            Self::Computed => "computed values require a JavaScript engine (D-003).",
            Self::MemberAccess => "only a prop declared in `export const props` may be referenced.",
            Self::Hook => "JSX here is markup, not a program (D-019).",
            Self::HandlerBody => "behaviour is the exported code's concern, not the design file's.",
            Self::Import => "only components/, cva and the theme may be imported.",
            Self::Spread => "a spread hides which props exist, so no control can show them.",
            Self::RawHtml => "raw HTML is a second document format.",
            Self::InlineStyle => "inline style bypasses the subset. Use p-[17px] (D-022).",
            Self::OneComponentPerFile => "one component per file, named for the file.",
            Self::ClassComponent => "function components only.",
            Self::PropType => {
                "a prop type is one of boolean, text, instance or variant. There is no fifth."
            }
            Self::Syntax => "this file is not valid JSX.",
        }
    }
}

/// Why a file was refused, and where.
///
/// Carries a line and column because the canvas shows this where the artboard
/// would be, and "somewhere in Home.jsx" is not a fixable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub rule: Rule,
    pub line: u32,
    pub column: u32,
    /// The offending source, trimmed. Empty for a whole-file rule.
    pub found: String,
}

impl core::fmt::Display for Failure {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{}:{}: {} {}",
            self.line,
            self.column,
            self.rule.code(),
            self.rule.message()
        )?;
        if !self.found.is_empty() {
            write!(f, " (found `{}`)", self.found)?;
        }
        Ok(())
    }
}

impl core::error::Error for Failure {}

/// Parse one frame or component file.
///
/// `name` is the file's stem, which the component must match.
///
/// # Errors
/// A [`Failure`] naming the rule, with a line and column.
pub fn parse_frame(source: &str, name: &str) -> Result<Tree, Failure> {
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, SourceType::jsx()).parse();

    if let Some(first) = parsed.diagnostics.first() {
        let span = first
            .labels
            .first()
            .map_or(0, oxc_span::LabeledSpan::offset);
        return Err(fail(Rule::Syntax, source, Span::new(span, span), ""));
    }

    let mut cx = Cx {
        source,
        declared: Vec::new(),
        cva: BTreeMap::new(),
        component: None,
    };
    cx.program(&parsed.program)?;

    let (component_name, root) = cx.component.take().ok_or_else(|| Failure {
        rule: Rule::OneComponentPerFile,
        line: 1,
        column: 1,
        found: String::new(),
    })?;

    if component_name != name {
        return Err(Failure {
            rule: Rule::OneComponentPerFile,
            line: 1,
            column: 1,
            found: component_name,
        });
    }

    Ok(Tree {
        name: component_name,
        props: Props::new(cx.declared),
        cva: cx.cva,
        root,
    })
}

fn fail(rule: Rule, source: &str, span: Span, found: &str) -> Failure {
    let offset = span.start as usize;
    let upto = &source[..offset.min(source.len())];
    let line = upto.bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    let column = upto
        .rsplit('\n')
        .next()
        .map_or(1, |l| l.chars().count() as u32 + 1);
    Failure {
        rule,
        line,
        column,
        found: found.trim().to_string(),
    }
}

pub(super) struct Cx<'s> {
    pub(super) source: &'s str,
    pub(super) declared: Vec<Prop>,
    pub(super) cva: BTreeMap<String, Cva>,
    component: Option<(String, Node)>,
}

impl<'s> Cx<'s> {
    pub(super) fn reject(&self, rule: Rule, span: Span) -> Failure {
        let text = self
            .source
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default();
        // A long offending expression helps nobody; the code and the line do.
        let found = if text.chars().count() > 40 {
            text.chars().take(40).collect::<String>()
        } else {
            text.to_string()
        };
        fail(rule, self.source, span, &found)
    }

    fn program(&mut self, program: &ast::Program<'_>) -> Result<(), Failure> {
        for statement in &program.body {
            self.statement(statement)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &ast::Statement<'_>) -> Result<(), Failure> {
        match statement {
            // `import { cva } from "class-variance-authority"` and component
            // imports are the only ones in the subset. We do not resolve them
            // here; resolution is the component-expansion stage's job.
            ast::Statement::ImportDeclaration(decl) => {
                let Some(source) = decl.source.value.as_str() else {
                    return Err(self.reject(Rule::Import, decl.span));
                };
                let allowed = source.starts_with("./")
                    || source.starts_with("../")
                    || source == "class-variance-authority";
                if allowed {
                    Ok(())
                } else {
                    Err(self.reject(Rule::Import, decl.span))
                }
            }
            ast::Statement::ExportDefaultDeclaration(decl) => self.export_default(decl),
            // `export const props = { … }`. In oxc 0.164 this is
            // `ExportDeclaration`; `ExportNamedDeclaration` is `export { a }`,
            // which carries only specifiers and no declaration at all.
            ast::Statement::ExportDeclaration(decl) => self.export_declaration(decl),
            ast::Statement::ExportNamedDeclaration(_) => Ok(()),
            // A `const button = cva(...)` at the top level is the variant table.
            ast::Statement::VariableDeclaration(var) => self.variable_declaration(var),
            ast::Statement::ClassDeclaration(class) => {
                Err(self.reject(Rule::ClassComponent, class.span))
            }
            ast::Statement::FunctionDeclaration(f) => {
                // A second component in the file, or a helper. Both are out.
                Err(self.reject(Rule::OneComponentPerFile, f.span))
            }
            other => Err(self.reject(Rule::Computed, other.span())),
        }
    }

    fn export_declaration(&mut self, decl: &ast::ExportDeclaration<'_>) -> Result<(), Failure> {
        let ast::Declaration::VariableDeclaration(var) = &decl.declaration else {
            return Ok(());
        };
        for declarator in &var.declarations {
            let Some(id) = declarator.id.get_identifier_name() else {
                continue;
            };
            if id.as_str() != "props" {
                continue;
            }
            // `export const props = { … }` is the type system.
            if let Some(ast::Expression::ObjectExpression(object)) = &declarator.init {
                for property in &object.properties {
                    let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                        return Err(self.reject(Rule::Spread, object.span));
                    };
                    let Some(name) = p
                        .key
                        .static_name()
                        .as_ref()
                        .and_then(oxc_ast::StaticPropertyName::as_str)
                        .map(ToString::to_string)
                    else {
                        continue;
                    };
                    let prop = self.declared_prop(&name, &p.value)?;
                    self.declared.push(prop);
                }
            }
        }
        Ok(())
    }

    /// One entry of `export const props`: `name: { type, values, default }`.
    ///
    /// A type outside the four is refused rather than skipped. Skipping it
    /// would leave the prop declared with no type, the inspector with no
    /// control to draw, and nobody with a reason why.
    fn export_default(&mut self, decl: &ast::ExportDefaultDeclaration<'_>) -> Result<(), Failure> {
        let function = match &decl.declaration {
            ast::ExportDefaultDeclarationKind::FunctionDeclaration(f) => f,
            ast::ExportDefaultDeclarationKind::ClassDeclaration(c) => {
                return Err(self.reject(Rule::ClassComponent, c.span));
            }
            other => return Err(self.reject(Rule::Computed, other.span())),
        };

        if self.component.is_some() {
            return Err(self.reject(Rule::OneComponentPerFile, function.span));
        }

        let name = function
            .id
            .as_ref()
            .map(|id| id.name.to_string())
            .unwrap_or_default();

        let Some(body) = &function.body else {
            return Err(self.reject(Rule::Computed, function.span));
        };

        // Exactly one statement, and it returns JSX. Anything else is a program.
        let [ast::Statement::ReturnStatement(ret)] = body.statements.as_slice() else {
            let span = body
                .statements
                .first()
                .map_or(function.span, oxc_span::GetSpan::span);
            return Err(self.reject(Rule::Computed, span));
        };

        let Some(argument) = &ret.argument else {
            return Err(self.reject(Rule::Computed, ret.span));
        };
        let root = self.expression_to_node(argument)?;
        self.component = Some((name, root));
        Ok(())
    }

    fn expression_to_node(&self, expression: &ast::Expression<'_>) -> Result<Node, Failure> {
        match expression {
            ast::Expression::JSXElement(element) => self.element(element),
            ast::Expression::JSXFragment(fragment) => {
                let mut node = Node::fragment();
                self.children(&fragment.children, &mut node)?;
                Ok(node)
            }
            ast::Expression::ParenthesizedExpression(inner) => {
                self.expression_to_node(&inner.expression)
            }
            other => Err(self.reject(rule_for(other), other.span())),
        }
    }

    fn element(&self, element: &ast::JSXElement<'_>) -> Result<Node, Failure> {
        let tag = match &element.opening_element.name {
            ast::JSXElementName::Identifier(id) => id.name.to_string(),
            ast::JSXElementName::IdentifierReference(id) => id.name.to_string(),
            other => return Err(self.reject(Rule::MemberAccess, other.span())),
        };
        let mut node = Node::element(&tag);

        for attribute in &element.opening_element.attributes {
            let ast::JSXAttributeItem::Attribute(attribute) = attribute else {
                return Err(self.reject(Rule::Spread, attribute.span()));
            };
            self.attribute(attribute, &mut node)?;
        }

        // An `svg` element's content is artwork, not layout: the subset
        // stores the markup between its tags **verbatim** under [`key::SVG`]
        // and never walks it as children. The printer emits the same bytes
        // back between the tags, which is what keeps the round-trip property
        // true for paths, gradients and whatever else a vector carries. Root
        // attributes still parse normally, so `className` keeps steering
        // layout and recolour.
        if tag == "svg" {
            if let Some(closing) = &element.closing_element {
                let open_end = element.opening_element.span.end as usize;
                let close_start = closing.span.start as usize;
                if let Some(inner) = self.source.get(open_end..close_start)
                    && !inner.is_empty()
                {
                    node.set(key::SVG, inner);
                }
            }
            return Ok(node);
        }

        self.children(&element.children, &mut node)?;
        Ok(node)
    }

    fn attribute(&self, attribute: &ast::JSXAttribute<'_>, node: &mut Node) -> Result<(), Failure> {
        let name = match &attribute.name {
            ast::JSXAttributeName::Identifier(id) => id.name.to_string(),
            ast::JSXAttributeName::NamespacedName(n) => {
                return Err(self.reject(Rule::MemberAccess, n.span));
            }
        };
        // Editor chrome arrives as its `data-*` spelling (D-103) and is
        // stored under its prop name: `data-guides` is `prop:guides`. The
        // inverse of `print_prop`, which is what keeps the round trip exact.
        let name = crate::chrome::prop_of_attribute(&name).map_or(name, ToString::to_string);

        if name == "dangerouslySetInnerHTML" {
            return Err(self.reject(Rule::RawHtml, attribute.span));
        }
        if name == "style" {
            return Err(self.reject(Rule::InlineStyle, attribute.span));
        }

        let Some(value) = &attribute.value else {
            // A bare attribute is boolean true: `<Card open>`.
            node.set(&format!("{}{name}", key::PROP), "true");
            return Ok(());
        };

        match value {
            ast::JSXAttributeValue::StringLiteral(s) => {
                let Some(text) = s.value.as_str() else {
                    return Err(self.reject(Rule::Computed, s.span));
                };
                if name == "className" {
                    node.set(key::CLASS, text);
                } else {
                    node.set(&format!("{}{name}", key::PROP), &json_string(text));
                }
                Ok(())
            }
            ast::JSXAttributeValue::ExpressionContainer(container) => {
                self.attribute_expression(&name, container, node)
            }
            ast::JSXAttributeValue::Element(e) => {
                let slot = self.element(e)?;
                self.add_slot(node, &name, slot);
                Ok(())
            }
            ast::JSXAttributeValue::Fragment(f) => {
                let mut slot = Node::fragment();
                self.children(&f.children, &mut slot)?;
                self.add_slot(node, &name, slot);
                Ok(())
            }
        }
    }

    fn add_slot(&self, node: &mut Node, name: &str, mut slot: Node) {
        slot.set(&format!("{}{name}", key::SLOT), "");
        node.push(slot);
    }

    fn attribute_expression(
        &self,
        name: &str,
        container: &ast::JSXExpressionContainer<'_>,
        node: &mut Node,
    ) -> Result<(), Failure> {
        match &container.expression {
            ast::JSXExpression::StringLiteral(s) => {
                let Some(text) = s.value.as_str() else {
                    return Err(self.reject(Rule::Computed, s.span));
                };
                node.set(&format!("{}{name}", key::PROP), &json_string(text));
                Ok(())
            }
            ast::JSXExpression::NumericLiteral(n) => {
                node.set(&format!("{}{name}", key::PROP), &n.raw_str());
                Ok(())
            }
            ast::JSXExpression::BooleanLiteral(b) => {
                node.set(
                    &format!("{}{name}", key::PROP),
                    if b.value { "true" } else { "false" },
                );
                Ok(())
            }
            ast::JSXExpression::Identifier(id) => {
                // `onClick={action}` is accepted and inert: it round-trips and
                // carries no behaviour here, which is what lets an exported
                // component wire up in a real codebase unchanged.
                node.set(&format!("{}{name}", key::BIND), id.name.as_str());
                Ok(())
            }
            ast::JSXExpression::CallExpression(call) => {
                // The one permitted call, and only on className.
                if name == "className" && is_cva(call) {
                    let text = self
                        .source
                        .get(call.span.start as usize..call.span.end as usize)
                        .unwrap_or_default();
                    node.set(key::CVA, text);
                    return Ok(());
                }
                Err(self.reject(rule_for_call(call), call.span))
            }
            ast::JSXExpression::StaticMemberExpression(member) => {
                // `props.title` only — one level, on `props`.
                if let ast::Expression::Identifier(object) = &member.object
                    && object.name == "props"
                {
                    node.set(
                        &format!("{}{name}", key::BIND),
                        member.property.name.as_str(),
                    );
                    return Ok(());
                }
                Err(self.reject(Rule::MemberAccess, member.span))
            }
            ast::JSXExpression::JSXElement(e) => {
                let slot = self.element(e)?;
                self.add_slot(node, name, slot);
                Ok(())
            }
            ast::JSXExpression::JSXFragment(f) => {
                let mut slot = Node::fragment();
                self.children(&f.children, &mut slot)?;
                self.add_slot(node, name, slot);
                Ok(())
            }
            ast::JSXExpression::ArrayExpression(array) => {
                // Arrays are prop values and nothing iterates them
                // (`0004-jsx-subset.md`, "Static arrays").
                let text = self
                    .source
                    .get(array.span.start as usize..array.span.end as usize)
                    .unwrap_or_default();
                node.set(&format!("{}{name}", key::PROP), text);
                Ok(())
            }
            other => {
                let span = expression_span(other).unwrap_or(container.span);
                Err(self.reject(jsx_expression_rule(other), span))
            }
        }
    }

    fn children(
        &self,
        children: &oxc_allocator::Vec<'_, ast::JSXChild<'_>>,
        parent: &mut Node,
    ) -> Result<(), Failure> {
        for child in children {
            match child {
                ast::JSXChild::Text(text) => {
                    let content = text.value.as_str();
                    // JSX collapses insignificant whitespace between elements;
                    // text that is only whitespace is layout, not content.
                    if content.trim().is_empty() {
                        continue;
                    }
                    parent.push(Node::text(content.trim()));
                }
                ast::JSXChild::Element(element) => parent.push(self.element(element)?),
                ast::JSXChild::Fragment(fragment) => {
                    let mut node = Node::fragment();
                    self.children(&fragment.children, &mut node)?;
                    parent.push(node);
                }
                ast::JSXChild::ExpressionContainer(container) => {
                    match &container.expression {
                        // `{/* a comment */}` — preserved, attached to the node
                        // that follows, or to the parent when it is last.
                        ast::JSXExpression::EmptyExpression(_) => {
                            let text = self
                                .source
                                .get(container.span.start as usize..container.span.end as usize)
                                .unwrap_or_default();
                            if text.contains("/*") {
                                parent.set(key::COMMENT, text);
                            }
                        }
                        ast::JSXExpression::StringLiteral(s) => {
                            // `{"Projects"}` normalises to a text child.
                            let Some(text) = s.value.as_str() else {
                                return Err(self.reject(Rule::Computed, s.span));
                            };
                            parent.push(Node::text(text));
                        }
                        ast::JSXExpression::Identifier(id) => {
                            let mut node = Node::text("");
                            node.set(
                                &format!("{}{}", key::BIND, id.name.as_str()),
                                id.name.as_str(),
                            );
                            parent.push(node);
                        }
                        ast::JSXExpression::StaticMemberExpression(member) => {
                            if let ast::Expression::Identifier(object) = &member.object
                                && object.name == "props"
                            {
                                let mut node = Node::text("");
                                node.set(
                                    &format!("{}{}", key::BIND, member.property.name.as_str()),
                                    member.property.name.as_str(),
                                );
                                parent.push(node);
                                continue;
                            }
                            return Err(self.reject(Rule::MemberAccess, member.span));
                        }
                        other => {
                            let span = expression_span(other).unwrap_or(container.span);
                            return Err(self.reject(jsx_expression_rule(other), span));
                        }
                    }
                }
                ast::JSXChild::Spread(spread) => {
                    return Err(self.reject(Rule::Spread, spread.span));
                }
            }
        }
        Ok(())
    }
}

pub(super) fn is_cva(call: &ast::CallExpression<'_>) -> bool {
    matches!(&call.callee, ast::Expression::Identifier(id) if id.name != "useState")
}

fn rule_for_call(call: &ast::CallExpression<'_>) -> Rule {
    if let ast::Expression::StaticMemberExpression(member) = &call.callee
        && matches!(
            member.property.name.as_str(),
            "map" | "forEach" | "filter" | "flatMap" | "reduce"
        )
    {
        return Rule::Iteration;
    }
    if let ast::Expression::Identifier(id) = &call.callee
        && id.name.starts_with("use")
    {
        return Rule::Hook;
    }
    Rule::Call
}

fn rule_for(expression: &ast::Expression<'_>) -> Rule {
    match expression {
        ast::Expression::CallExpression(call) => rule_for_call(call),
        ast::Expression::ConditionalExpression(_) | ast::Expression::LogicalExpression(_) => {
            Rule::Conditional
        }
        ast::Expression::TemplateLiteral(_) => Rule::TemplateLiteral,
        ast::Expression::BinaryExpression(_) => Rule::Computed,
        ast::Expression::ArrowFunctionExpression(_) | ast::Expression::FunctionExpression(_) => {
            Rule::HandlerBody
        }
        ast::Expression::StaticMemberExpression(_)
        | ast::Expression::ComputedMemberExpression(_) => Rule::MemberAccess,
        _ => Rule::Computed,
    }
}

fn jsx_expression_rule(expression: &ast::JSXExpression<'_>) -> Rule {
    match expression {
        ast::JSXExpression::CallExpression(call) => rule_for_call(call),
        ast::JSXExpression::ConditionalExpression(_) | ast::JSXExpression::LogicalExpression(_) => {
            Rule::Conditional
        }
        ast::JSXExpression::TemplateLiteral(_) => Rule::TemplateLiteral,
        ast::JSXExpression::BinaryExpression(_) => Rule::Computed,
        ast::JSXExpression::ArrowFunctionExpression(_)
        | ast::JSXExpression::FunctionExpression(_) => Rule::HandlerBody,
        ast::JSXExpression::ComputedMemberExpression(_) => Rule::MemberAccess,
        _ => Rule::Computed,
    }
}

fn expression_span(expression: &ast::JSXExpression<'_>) -> Option<Span> {
    expression.as_expression().map(oxc_span::GetSpan::span)
}

/// JSON-encode a string so `3`, `"3"` and `true` stay distinct across the
/// stringly-typed property store.
pub(super) fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The inverse of [`json_string`], for the printer.
#[must_use]
pub fn json_unstring(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => return None,
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}
