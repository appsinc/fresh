//! The Paper importer: a Paper JSX export becomes subset documents, with
//! every class and token accounted for (0047, D-102).
//!
//! # What arrives
//!
//! Paper's `export_jsx` emits one module: the components a page uses as
//! plain functions (Tailwind mode binds their classes through `cva`), and
//! the page as the default export. Its token export is an `@theme` block of
//! CSS custom properties; a person importing "the whole file" pastes both,
//! and [`import`] accepts the concatenation. The other export mode carries
//! `style` attributes instead of classes; those are converted where an exact
//! utility exists and preserved inert as arbitrary properties where not
//! ([`style`]).
//!
//! # What comes out
//!
//! One [`Tree`] for the page, one printed component file per helper (our
//! canonical format, `export const props` synthesised from the function's
//! parameters and its `cva` tables), the theme tokens to add, and the
//! [`Report`]. Nothing is applied here: this crate owns no document and no
//! I/O, so the desktop lowers the result through `client::Command` and MCP
//! lowers it through ops: one importer, two hands.

mod classes;
mod module;
mod style;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::Theme;
use doc::jsx::{PropType, Props, Tree, parse_frame, print_frame};
use doc::theme::Namespace;

use crate::report::{Disposition, Report};

/// One component that arrived, in our file format, ready to declare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Component {
    pub name: String,
    /// The single-component file `doc::jsx::parse_frame` accepts.
    pub source: String,
}

/// Everything one import produced. The caller writes it; the report says
/// what happened to every part of it.
#[derive(Debug, Clone)]
pub struct Import {
    /// The page, classes canonicalised, ready to become a `#page` subtree.
    pub page: Tree,
    pub components: Vec<Component>,
    /// Tokens to add to the document's theme. Additions only: a conflict
    /// arrived suffixed (`report.token_conflicts` names each one).
    pub tokens: Vec<(Namespace, String, String)>,
    pub report: Report,
}

/// Why an import produced nothing at all.
///
/// Per-part failure is not this: a component that will not parse is dropped
/// *into the report* and the rest arrives. This is for the cases where there
/// is no rest: text that is not JSX, or no page to import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub message: String,
}

impl core::fmt::Display for Refused {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl core::error::Error for Refused {}

/// Import a Paper export against the document's current theme.
///
/// # Errors
/// [`Refused`] when the text is not a Paper export at all; see its docs for
/// where the line sits between refusing and reporting.
pub fn import(source: &str, ours: &Theme) -> Result<Import, Refused> {
    let mut report = Report::new();

    // Tokens first: a conflict changes how every imported class spells
    // itself, so the merge must exist before any class is read.
    let (css, jsx) = classes::split_theme(source, &mut report);
    let tokens = classes::merge(ours, &css, &mut report);

    // Inline-style mode: converted before `doc` sees the text, because the
    // subset refuses `style` outright (E-JSX-012). A parse failure here is
    // reported by the splitter below, which produces the better message.
    let jsx = style::convert(&jsx, &mut report).unwrap_or(jsx);

    let module = module::split(&jsx, &mut report).map_err(|message| Refused { message })?;

    let mut components = Vec::new();
    for piece in module.helpers {
        match parse_frame(&piece.source, &piece.name) {
            Ok(mut tree) => {
                synthesise_props(&mut tree, &piece.params);
                let tree = classes::rewrite(&tree, &tokens, &mut report);
                components.push(Component {
                    source: print_frame(&tree),
                    name: piece.name,
                });
            }
            Err(failure) => {
                report.push(
                    &piece.name,
                    "component",
                    Disposition::Dropped {
                        reason: format!("the component did not parse: {failure}"),
                    },
                );
            }
        }
    }

    let page = match parse_frame(&module.page.source, &module.page.name) {
        Ok(mut tree) => {
            synthesise_props(&mut tree, &module.page.params);
            classes::rewrite(&tree, &tokens, &mut report)
        }
        Err(failure) => {
            return Err(Refused {
                message: format!("the page did not parse: {failure}"),
            });
        }
    };

    Ok(Import {
        page,
        components,
        tokens: tokens.additions,
        report,
    })
}

/// `export const props`, synthesised from what Paper gives us instead.
///
/// A Paper component declares its surface as destructured parameters and a
/// `cva` table; ours declares it as data, so the inspector can draw a
/// control from it. The translation: a parameter a table drives is a
/// variant with the table's values; `children` is an instance (a slot); a
/// boolean default makes a boolean; everything else is text, the widest of
/// the four. Defaults come from the parameter, or the table's
/// `defaultVariants` when the parameter names none.
fn synthesise_props(tree: &mut Tree, params: &[(String, Option<String>)]) {
    if params.is_empty() || !tree.props.is_empty() {
        return;
    }
    let declared = params
        .iter()
        .map(|(name, default)| {
            let variant_values: Option<Vec<String>> = tree
                .cva
                .values()
                .find_map(|table| table.variants.get(name))
                .map(|values| values.keys().cloned().collect());
            let table_default = || {
                tree.cva
                    .values()
                    .find_map(|table| table.defaults.get(name))
                    .map(|value| serde_json::Value::from(value.as_str()).to_string())
            };
            let (ty, default) = match variant_values {
                Some(values) => (
                    PropType::Variant { values },
                    default.clone().or_else(table_default),
                ),
                None if name == "children" => (PropType::Instance, None),
                None if matches!(default.as_deref(), Some("true" | "false")) => {
                    (PropType::Boolean, default.clone())
                }
                None => (PropType::Text, default.clone()),
            };
            doc::jsx::Prop {
                name: name.clone(),
                ty,
                default,
            }
        })
        .collect();
    tree.props = Props::new(declared);
}
