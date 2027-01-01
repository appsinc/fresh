//! Node tree back to source text.
//!
//! The round-trip guarantee lives here: parse → serialise → parse is identical,
//! and **a second serialise of the same tree is byte-identical to the first.**
//! Idempotence is the testable half — a printer that is merely "stable enough"
//! shows up as a git diff on a file nobody edited.
//!
//! What the source is permitted to differ by is fixed in `0004-jsx-subset.md`
//! and implemented here: our indentation, double quotes, self-closing childless
//! elements, and attributes in declaration order then alphabetical.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::node::{Node, Tree, key};
use super::parse::json_unstring;
use super::props::PropType;

/// Two spaces, as the spec says.
const INDENT: &str = "  ";

/// Serialise a whole file.
#[must_use]
pub fn print_frame(tree: &Tree) -> String {
    let mut out = String::new();

    print_props(tree, &mut out);
    print_cva(tree, &mut out);

    out.push_str(&format!(
        "export default function {}({}) {{\n",
        tree.name,
        destructured(tree)
    ));
    out.push_str(&format!("{INDENT}return (\n"));
    print_node(&tree.root, 2, &mut out);
    out.push_str(&format!("{INDENT});\n"));
    out.push_str("}\n");
    out
}

/// Serialise one element subtree, bare: no component wrapper, no imports.
///
/// The JSX panel (D-37) shows the selection as source, and a selection is an
/// element, not a file. Same printer underneath, so what the panel shows is
/// byte-for-byte what the file would carry.
#[must_use]
pub fn print_element(node: &Node) -> String {
    let mut out = String::new();
    print_node(node, 0, &mut out);
    out
}

/// The destructured props parameter, rebuilt from the declarations.
///
/// Omitting it was not cosmetic. The body refers to props by bare name —
/// `{label}` — so a signature of `()` leaves those identifiers bound to nothing
/// and the printed file is broken JavaScript. It round-tripped through *our*
/// parser because the tree never held the parameter, which is exactly the kind
/// of loss a tree-level property test cannot see.
fn destructured(tree: &Tree) -> String {
    if tree.props.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = tree
        .props
        .iter()
        .map(|prop| match &prop.default {
            Some(default) => format!("{} = {default}", prop.name),
            None => prop.name.clone(),
        })
        .collect();
    format!("{{ {} }}", parts.join(", "))
}

/// `export const props = { … }`, with the types, the values and the defaults.
///
/// This used to print `name: {}` for every prop. That round-tripped — the tree
/// only held names, so parsing the reduced form gave the same tree back — while
/// deleting the component's type system from the file. The property test was
/// green the whole time, because it tests tree stability and this was a loss of
/// *file* fidelity.
fn print_props(tree: &Tree, out: &mut String) {
    if tree.props.is_empty() {
        return;
    }
    out.push_str("export const props = {\n");
    for prop in tree.props.iter() {
        out.push_str(&format!(
            "{INDENT}{}: {{ type: \"{}\"",
            prop.name,
            prop.ty.name()
        ));
        if let PropType::Variant { values } = &prop.ty
            && !values.is_empty()
        {
            let list: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
            out.push_str(&format!(", values: [{}]", list.join(", ")));
        }
        if let Some(default) = &prop.default {
            out.push_str(&format!(", default: {default}"));
        }
        out.push_str(" },\n");
    }
    out.push_str("};\n\n");
}

/// The `cva()` tables, one `const` each.
///
/// Printed before the component because that is where they are declared and a
/// `const` has to precede its use.
fn print_cva(tree: &Tree, out: &mut String) {
    for (name, table) in &tree.cva {
        out.push_str(&format!("const {name} = cva(\"{}\", {{\n", table.base));
        if !table.variants.is_empty() {
            out.push_str(&format!("{INDENT}variants: {{\n"));
            for (variant, values) in &table.variants {
                out.push_str(&format!("{}{variant}: {{\n", INDENT.repeat(2)));
                for (value, classes) in values {
                    out.push_str(&format!("{}{value}: \"{classes}\",\n", INDENT.repeat(3)));
                }
                out.push_str(&format!("{}}},\n", INDENT.repeat(2)));
            }
            out.push_str(&format!("{INDENT}}},\n"));
        }
        if !table.defaults.is_empty() {
            let pairs: Vec<String> = table
                .defaults
                .iter()
                .map(|(k, v)| format!("{k}: \"{v}\""))
                .collect();
            out.push_str(&format!(
                "{INDENT}defaultVariants: {{ {} }},\n",
                pairs.join(", ")
            ));
        }
        if !table.compound.is_empty() {
            out.push_str(&format!("{INDENT}compoundVariants: [\n"));
            for entry in &table.compound {
                let mut pairs: Vec<String> = entry
                    .when
                    .iter()
                    .map(|(k, v)| format!("{k}: \"{v}\""))
                    .collect();
                pairs.push(format!("class: \"{}\"", entry.class));
                out.push_str(&format!(
                    "{}{{ {} }},\n",
                    INDENT.repeat(2),
                    pairs.join(", ")
                ));
            }
            out.push_str(&format!("{INDENT}],\n"));
        }
        out.push_str("});\n\n");
    }
}

fn print_node(node: &Node, depth: usize, out: &mut String) {
    let pad = INDENT.repeat(depth);

    if let Some(comment) = node.get(key::COMMENT) {
        out.push_str(&format!("{pad}{comment}\n"));
    }

    if node.is_text() {
        // A bound text node prints its binding, not its (empty) content.
        if let Some((name, _)) = node.prefixed(key::BIND).next() {
            out.push_str(&format!("{pad}{{{name}}}\n"));
        } else {
            out.push_str(&format!(
                "{pad}{}\n",
                node.get(key::TEXT).unwrap_or_default()
            ));
        }
        return;
    }

    let (open, close) = if node.is_fragment() {
        ("<>", "</>")
    } else {
        ("", "")
    };

    if node.is_fragment() {
        out.push_str(&format!("{pad}{open}\n"));
        for child in node.children() {
            print_node(child, depth + 1, out);
        }
        out.push_str(&format!("{pad}{close}\n"));
        return;
    }

    let tag = node.tag();
    let attributes = attributes_of(node);

    // Slot children are attributes, not children, so they do not count here.
    let children: Vec<&Node> = node
        .children()
        .iter()
        .filter(|c| c.prefixed(key::SLOT).next().is_none())
        .collect();

    let inline = attributes.join(" ");
    let head = if inline.is_empty() {
        format!("{pad}<{tag}")
    } else {
        format!("{pad}<{tag} {inline}")
    };

    // An svg node's markup is stored verbatim (`key::SVG`), so it prints
    // verbatim between the tags: the parser captured exactly these bytes,
    // and emitting them unchanged is what makes the round-trip byte-stable
    // for content the subset does not model.
    if let Some(inner) = node.get(key::SVG) {
        out.push_str(&format!("{head}>{inner}</{tag}>\n"));
        return;
    }

    if children.is_empty() {
        out.push_str(&format!("{head} />\n"));
        return;
    }

    out.push_str(&format!("{head}>\n"));
    for child in children {
        print_node(child, depth + 1, out);
    }
    out.push_str(&format!("{pad}</{tag}>\n"));
}

/// Attributes in canonical order: `className` first because it is what a reader
/// scans for, then everything else alphabetically. Deterministic either way,
/// which is what the round-trip guarantee needs.
fn attributes_of(node: &Node) -> Vec<String> {
    let mut out = Vec::new();

    if let Some(cva) = node.get(key::CVA) {
        out.push(format!("className={{{cva}}}"));
    } else if let Some(class) = node.get(key::CLASS) {
        out.push(format!("className=\"{class}\""));
    }

    let mut rest: Vec<String> = Vec::new();
    for (name, value) in node.prefixed(key::PROP) {
        rest.push(print_prop(name, value));
    }
    for (name, value) in node.prefixed(key::BIND) {
        rest.push(format!("{name}={{{value}}}"));
    }
    // Named slots are children carrying a `slot:` marker.
    for child in node.children() {
        if let Some((name, _)) = child.prefixed(key::SLOT).next() {
            let mut inner = String::new();
            print_node(child, 0, &mut inner);
            rest.push(format!("{name}={{{}}}", inner.trim()));
        }
    }
    rest.sort();
    out.extend(rest);
    out
}

fn print_prop(name: &str, value: &str) -> String {
    // Editor chrome prints as its `data-*` spelling (D-103): `prop:guides`
    // becomes `data-guides="..."`, which is valid JSX a browser ignores.
    let name = crate::chrome::data_attribute(name).unwrap_or(name);
    // A JSON string prints as a quoted attribute; everything else keeps its
    // literal form inside braces, which is what preserves `3` vs `"3"` vs `true`.
    json_unstring(value).map_or_else(
        || format!("{name}={{{value}}}"),
        |text| format!("{name}=\"{text}\""),
    )
}

/// The canonical spelling of a tree. Equivalent to [`print_frame`]; named so a
/// test reads as what it is checking.
#[must_use]
pub fn canonical(tree: &Tree) -> String {
    print_frame(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_childless_element_self_closes() {
        let mut root = Node::element("div");
        root.set(key::CLASS, "flex");
        let tree = Tree::new("Home", root);
        assert!(print_frame(&tree).contains("<div className=\"flex\" />"));
    }

    #[test]
    fn printing_is_idempotent() {
        let mut root = Node::element("div");
        root.set(key::CLASS, "flex gap-4");
        root.push(Node::text("Projects"));
        let tree = Tree::new("Home", root);
        let once = print_frame(&tree);
        let twice = print_frame(&Tree::new("Home", tree.root.clone()));
        assert_eq!(once, twice);
    }
}
