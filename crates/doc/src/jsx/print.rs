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

/// Two spaces, as the spec says.
const INDENT: &str = "  ";

/// Serialise a whole file.
#[must_use]
pub fn print_frame(tree: &Tree) -> String {
    let mut out = String::new();

    if !tree.declared.is_empty() {
        out.push_str("export const props = {\n");
        for name in &tree.declared {
            out.push_str(&format!("{INDENT}{name}: {{}},\n"));
        }
        out.push_str("};\n\n");
    }

    out.push_str(&format!("export default function {}() {{\n", tree.name));
    out.push_str(&format!("{INDENT}return (\n"));
    print_node(&tree.root, 2, &mut out);
    out.push_str(&format!("{INDENT});\n"));
    out.push_str("}\n");
    out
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
