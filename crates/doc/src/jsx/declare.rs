//! Reading the two declarations that are not markup.
//!
//! `export const props` is the type system (D-019 rules out TypeScript) and
//! `const button = cva(…)` is the variant table. Both are plain data in the
//! source, both need the AST to read, and neither has anything to do with
//! turning JSX elements into nodes — which is what `parse.rs` is about.
//!
//! Split out when `parse.rs` crossed the 800-line cap. The cap is the reason;
//! the seam was already there.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use oxc_ast::ast;
use oxc_span::GetSpan;

use super::cva::{Compound, Cva};
use super::parse::{Cx, Failure, Rule, is_cva, json_string};
use super::props::{Prop, PropType};

/// The declaration readers, on the parser's context.
///
/// A trait rather than free functions so each one can still call
/// `self.reject(..)` and produce a failure with a line and a column.
pub(super) trait Declarations {
    fn declared_prop(&self, name: &str, value: &ast::Expression<'_>) -> Result<Prop, Failure>;
    fn variable_declaration(&mut self, var: &ast::VariableDeclaration<'_>) -> Result<(), Failure>;
    fn cva_table(&self, call: &ast::CallExpression<'_>) -> Result<Cva, Failure>;
    fn cva_options(
        &self,
        object: &ast::ObjectExpression<'_>,
        table: &mut Cva,
    ) -> Result<(), Failure>;
    fn string_map(
        &self,
        object: &ast::ObjectExpression<'_>,
    ) -> Result<BTreeMap<String, String>, Failure>;
}

impl Declarations for Cx<'_> {
    fn declared_prop(&self, name: &str, value: &ast::Expression<'_>) -> Result<Prop, Failure> {
        let ast::Expression::ObjectExpression(object) = value else {
            return Err(self.reject(Rule::Computed, value.span()));
        };

        let mut ty: Option<PropType> = None;
        let mut values: Vec<String> = Vec::new();
        let mut default: Option<String> = None;

        for property in &object.properties {
            let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                return Err(self.reject(Rule::Spread, object.span));
            };
            let Some(key) = p
                .key
                .static_name()
                .as_ref()
                .and_then(oxc_ast::StaticPropertyName::as_str)
                .map(ToString::to_string)
            else {
                continue;
            };
            match key.as_str() {
                "type" => {
                    let text = string_literal(&p.value)
                        .ok_or_else(|| self.reject(Rule::PropType, p.value.span()))?;
                    ty = Some(
                        PropType::from_name(&text)
                            .ok_or_else(|| self.reject(Rule::PropType, p.value.span()))?,
                    );
                }
                "values" => {
                    let ast::Expression::ArrayExpression(array) = &p.value else {
                        return Err(self.reject(Rule::Computed, p.value.span()));
                    };
                    for element in &array.elements {
                        let ast::ArrayExpressionElement::SpreadElement(_) = element else {
                            let Some(expression) = element.as_expression() else {
                                return Err(self.reject(Rule::Computed, array.span));
                            };
                            let text = string_literal(expression)
                                .ok_or_else(|| self.reject(Rule::Computed, expression.span()))?;
                            values.push(text);
                            continue;
                        };
                        return Err(self.reject(Rule::Spread, array.span));
                    }
                }
                "default" => {
                    default = Some(
                        json_literal(&p.value)
                            .ok_or_else(|| self.reject(Rule::Computed, p.value.span()))?,
                    );
                }
                // An unknown key in a declaration is not a subset violation —
                // the four the spec names are what we read, and a tool may add
                // its own. It round-trips because it is never dropped from the
                // source we print.
                _ => {}
            }
        }

        let ty = match ty {
            Some(PropType::Variant { .. }) => PropType::Variant { values },
            Some(other) => other,
            // No `type` key at all. `{}` is what the old printer emitted for
            // every prop, so refusing it would make every file this crate has
            // already written unreadable. Treat it as text, which is the widest
            // of the four and the one that loses nothing.
            None => PropType::Text,
        };

        Ok(Prop {
            name: name.to_string(),
            ty,
            default,
        })
    }

    /// `const button = cva("base", { … })` at the top level.
    ///
    /// Not an export: the table is private to the file and only the component
    /// below it refers to it.
    fn variable_declaration(&mut self, var: &ast::VariableDeclaration<'_>) -> Result<(), Failure> {
        for declarator in &var.declarations {
            let Some(id) = declarator.id.get_identifier_name() else {
                continue;
            };
            let Some(ast::Expression::CallExpression(call)) = &declarator.init else {
                continue;
            };
            if !is_cva(call) {
                // Some other call at the top level. `Rule::Call` is the
                // existing code for "a call is not declarative".
                return Err(self.reject(Rule::Call, call.span));
            }
            self.cva.insert(id.to_string(), self.cva_table(call)?);
        }
        Ok(())
    }

    fn cva_table(&self, call: &ast::CallExpression<'_>) -> Result<Cva, Failure> {
        let mut table = Cva::default();
        let mut args = call.arguments.iter();

        if let Some(first) = args.next() {
            let Some(expression) = first.as_expression() else {
                return Err(self.reject(Rule::Spread, call.span));
            };
            // cva(base, …) — the base may be omitted, in which case the first
            // argument is the options object.
            if let Some(text) = string_literal(expression) {
                table.base = text;
            } else if let ast::Expression::ObjectExpression(object) = expression {
                self.cva_options(object, &mut table)?;
                return Ok(table);
            } else {
                return Err(self.reject(Rule::Computed, expression.span()));
            }
        }

        if let Some(second) = args.next() {
            let Some(ast::Expression::ObjectExpression(object)) = second.as_expression() else {
                return Err(self.reject(Rule::Computed, call.span));
            };
            self.cva_options(object, &mut table)?;
        }
        Ok(table)
    }

    fn cva_options(
        &self,
        object: &ast::ObjectExpression<'_>,
        table: &mut Cva,
    ) -> Result<(), Failure> {
        for property in &object.properties {
            let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                return Err(self.reject(Rule::Spread, object.span));
            };
            let Some(key) = p
                .key
                .static_name()
                .as_ref()
                .and_then(oxc_ast::StaticPropertyName::as_str)
                .map(ToString::to_string)
            else {
                continue;
            };
            match key.as_str() {
                "variants" => {
                    let ast::Expression::ObjectExpression(variants) = &p.value else {
                        return Err(self.reject(Rule::Computed, p.value.span()));
                    };
                    for entry in &variants.properties {
                        let ast::ObjectPropertyKind::ObjectProperty(v) = entry else {
                            return Err(self.reject(Rule::Spread, variants.span));
                        };
                        let Some(name) = v
                            .key
                            .static_name()
                            .as_ref()
                            .and_then(oxc_ast::StaticPropertyName::as_str)
                            .map(ToString::to_string)
                        else {
                            continue;
                        };
                        let ast::Expression::ObjectExpression(values) = &v.value else {
                            return Err(self.reject(Rule::Computed, v.value.span()));
                        };
                        table.variants.insert(name, self.string_map(values)?);
                    }
                }
                "defaultVariants" => {
                    let ast::Expression::ObjectExpression(defaults) = &p.value else {
                        return Err(self.reject(Rule::Computed, p.value.span()));
                    };
                    table.defaults = self.string_map(defaults)?;
                }
                "compoundVariants" => {
                    let ast::Expression::ArrayExpression(array) = &p.value else {
                        return Err(self.reject(Rule::Computed, p.value.span()));
                    };
                    for element in &array.elements {
                        let Some(ast::Expression::ObjectExpression(entry)) =
                            element.as_expression()
                        else {
                            return Err(self.reject(Rule::Computed, array.span));
                        };
                        let mut map = self.string_map(entry)?;
                        // `class` is the classes; everything else is a condition.
                        let class = map
                            .remove("class")
                            .or_else(|| map.remove("className"))
                            .unwrap_or_default();
                        table.compound.push(Compound { when: map, class });
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// An object literal whose every value is a string.
    fn string_map(
        &self,
        object: &ast::ObjectExpression<'_>,
    ) -> Result<BTreeMap<String, String>, Failure> {
        let mut out = BTreeMap::new();
        for property in &object.properties {
            let ast::ObjectPropertyKind::ObjectProperty(p) = property else {
                return Err(self.reject(Rule::Spread, object.span));
            };
            let Some(key) = p
                .key
                .static_name()
                .as_ref()
                .and_then(oxc_ast::StaticPropertyName::as_str)
                .map(ToString::to_string)
            else {
                continue;
            };
            let value = string_literal(&p.value)
                .ok_or_else(|| self.reject(Rule::Computed, p.value.span()))?;
            out.insert(key, value);
        }
        Ok(out)
    }
}

/// A string literal's value, or `None` if the expression is not one.
fn string_literal(expression: &ast::Expression<'_>) -> Option<String> {
    match expression {
        ast::Expression::StringLiteral(literal) => literal.value.as_str().map(ToString::to_string),
        _ => None,
    }
}

/// A literal default from `export const props`, JSON-encoded.
///
/// Encoded rather than kept raw because the CRDT store is stringly-typed, and
/// `3`, `"3"` and `true` have to stay distinguishable through it
/// (`0004-jsx-subset.md`, "Property keys"). A non-literal is `None` — a default
/// that needs evaluating is not a default we can apply without a JavaScript
/// engine (D-003).
fn json_literal(expression: &ast::Expression<'_>) -> Option<String> {
    match expression {
        ast::Expression::StringLiteral(literal) => literal.value.as_str().map(json_string),
        ast::Expression::BooleanLiteral(literal) => {
            Some(if literal.value { "true" } else { "false" }.to_string())
        }
        ast::Expression::NumericLiteral(literal) => Some(literal.raw_str().to_string()),
        ast::Expression::NullLiteral(_) => Some("null".to_string()),
        _ => None,
    }
}
