#![cfg(not(target_arch = "wasm32"))]
//! The JSX round-trip property test.
//!
//! `AGENTS.md` names this as the deliverable rather than a check on it: *"parse →
//! serialise → parse must be identical"*, plus *"fuzz the parser: malformed input
//! errors, never panics."*
//!
//! **Native only, deliberately.** `proptest` forks a process and writes a
//! failure-persistence file, neither of which exists on `wasm32`. What is missing
//! is the generator harness, not coverage of the code under test — `tests/jsx.rs`
//! exercises the same `parse_frame` on wasm32.

use doc::jsx::{parse_frame, print_frame};
use proptest::prelude::*;

/// Fragments that are all inside the subset, so a generated frame is valid by
/// construction and the property is about round-tripping rather than parsing.
const ELEMENTS: &[&str] = &["div", "span", "section", "h1", "p", "button"];
const COMPONENTS: &[&str] = &["Card", "ProjectCard", "Button"];
const CLASSES: &[&str] = &[
    "flex",
    "flex flex-col gap-4",
    "p-6 bg-bg text-ui",
    "absolute left-[615px] top-[180px]",
    "grid grid-cols-3 gap-6",
];
const TEXTS: &[&str] = &["Projects", "CANVAS", "Log in", "Design is code."];

fn attribute() -> impl Strategy<Value = String> {
    prop_oneof![
        proptest::sample::select(CLASSES).prop_map(|c| format!("className=\"{c}\"")),
        Just("count={3}".to_string()),
        Just("open={true}".to_string()),
        Just("title=\"CANVAS\"".to_string()),
        Just("label={label}".to_string()),
        Just("onClick={save}".to_string()),
        // Editor chrome (D-103): guides on a page, layout grids on a frame.
        // Both are data attributes in source and `prop:` keys in the tree,
        // so the generator has to prove the mapping survives the round trip.
        Just("data-guides=\"v204 h128 v396\"".to_string()),
        Just("data-layout-grid=\"cols:12 gutter:24 margin:32 color:#FF00001A\"".to_string()),
        Just(String::new()),
    ]
}

/// Verbatim svg bodies: stored under the node's `svg` key, never walked.
const SVGS: &[&str] = &[
    r#"<path d="M5 12h14"/>"#,
    r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#,
    r##"<circle cx="12" cy="12" r="9" fill="#17C964"/>"##,
];

/// A leaf: a self-closing element, one with a text child, or an svg whose
/// markup rides verbatim.
fn leaf() -> impl Strategy<Value = String> {
    let plain = (
        prop_oneof![
            proptest::sample::select(ELEMENTS),
            proptest::sample::select(COMPONENTS)
        ],
        attribute(),
        prop_oneof![proptest::sample::select(TEXTS).prop_map(Some), Just(None)],
    )
        .prop_map(|(tag, attr, text)| {
            let head = if attr.is_empty() {
                format!("<{tag}")
            } else {
                format!("<{tag} {attr}")
            };
            match text {
                Some(t) => format!("{head}>{t}</{tag}>"),
                None => format!("{head} />"),
            }
        });
    let svg = (attribute(), proptest::sample::select(SVGS)).prop_map(|(attr, body)| {
        let head = if attr.is_empty() {
            "<svg".to_string()
        } else {
            format!("<svg {attr}")
        };
        format!("{head} viewBox=\"0 0 24 24\">{body}</svg>")
    });
    prop_oneof![3 => plain, 1 => svg]
}

/// A tree: a root element wrapping up to four leaves.
fn frame_source() -> impl Strategy<Value = String> {
    (
        proptest::sample::select(ELEMENTS),
        attribute(),
        proptest::collection::vec(leaf(), 0..4),
    )
        .prop_map(|(tag, attr, children)| {
            let head = if attr.is_empty() {
                format!("<{tag}")
            } else {
                format!("<{tag} {attr}")
            };
            let body = if children.is_empty() {
                format!("{head} />")
            } else {
                format!("{head}>{}</{tag}>", children.join(""))
            };
            format!("export default function Home() {{ return ({body}); }}")
        })
}

proptest! {
    /// **Parse → serialise → parse is identical**, structurally. The second parse
    /// must produce the same tree, which is the guarantee the CRDT and the merge
    /// driver both rest on.
    #[test]
    fn parse_print_parse_is_identical(source in frame_source()) {
        let once = parse_frame(&source, "Home").expect("generated frames are in the subset");
        let printed = print_frame(&once);
        let twice = parse_frame(&printed, "Home")
            .unwrap_or_else(|e| panic!("our own output must parse: {e}\n{printed}"));
        prop_assert_eq!(&once, &twice);
    }

    /// **Serialisation is idempotent.** A printer that is merely "stable enough"
    /// shows up as a git diff on a file nobody edited.
    #[test]
    fn printing_is_idempotent(source in frame_source()) {
        let tree = parse_frame(&source, "Home").expect("in the subset");
        let first = print_frame(&tree);
        let second = print_frame(&parse_frame(&first, "Home").expect("our output parses"));
        prop_assert_eq!(first, second);
    }

    /// **Nothing in the tree is lost.** Node count survives the round trip, which
    /// catches a printer that silently drops a child.
    #[test]
    fn the_node_count_survives(source in frame_source()) {
        let once = parse_frame(&source, "Home").expect("in the subset");
        let twice = parse_frame(&print_frame(&once), "Home").expect("our output parses");
        prop_assert_eq!(once.root.len(), twice.root.len());
    }

    /// **Malformed input errors, never panics.** Arbitrary bytes, because the
    /// parser is what an agent and an importer both point at untrusted text.
    #[test]
    fn arbitrary_input_never_panics(source in ".{0,200}") {
        // The only contract is that it returns.
        let _ = parse_frame(&source, "Home");
    }

    /// The same, against text that looks like JSX but is damaged — the case a
    /// plain random string almost never generates.
    #[test]
    fn damaged_jsx_never_panics(cut in 0usize..120) {
        let source = "export default function Home() { return (<div className=\"flex\"><span>hi</span></div>); }";
        let truncated: String = source.chars().take(cut).collect();
        let _ = parse_frame(&truncated, "Home");
    }
}

// --- file fidelity ----------------------------------------------------------
//
// The property above is about the *tree*: parse → print → parse is identical.
// It passed for months while `print_frame` was deleting the type system and the
// props parameter from every component file it wrote, because the tree did not
// hold either — so the reduced output parsed back to the same reduced tree.
//
// These are about the *file*. A round trip has to preserve what the author
// wrote, not merely what we happened to keep.

/// Components, as a reader would write them.
const COMPONENT_SOURCES: &[&str] = &[
    r#"export const props = {
  variant: { type: "variant", values: ["primary", "ghost"], default: "primary" },
  label: { type: "text", default: "Button" },
  icon: { type: "instance" },
  loading: { type: "boolean", default: false },
};

const button = cva("inline-flex items-center gap-2", {
  variants: {
    variant: { primary: "bg-accent text-on-accent", ghost: "bg-transparent" },
    size: { sm: "h-8", lg: "h-12" },
  },
  defaultVariants: { variant: "primary", size: "sm" },
  compoundVariants: [{ variant: "ghost", size: "lg", class: "px-6" }],
});

export default function Button({ variant = "primary", label = "Button", icon, loading = false }) {
  return (
    <button className={button({ variant })}>
      {icon}
      <span className="text-ui">{label}</span>
    </button>
  );
}
"#,
    r#"export const props = {
  title: { type: "text", default: "Untitled" },
  children: { type: "instance" },
};

export default function Card({ title = "Untitled", children }) {
  return (
    <div className="flex flex-col gap-4 p-6">
      <h2 className="text-title">{title}</h2>
      {children}
    </div>
  );
}
"#,
];

#[test]
fn a_components_declared_types_survive_a_round_trip() {
    for source in COMPONENT_SOURCES {
        let name = if source.contains("function Button") {
            "Button"
        } else {
            "Card"
        };
        let tree = parse_frame(source, name).unwrap_or_else(|e| panic!("{name}: {e}"));
        let printed = print_frame(&tree);

        // Every declared type has to come back. Printing `name: {}` is what the
        // printer used to do, and it reads as a legal file while having deleted
        // the component's whole type system.
        for prop in tree.props.iter() {
            assert!(
                printed.contains(&format!("{}: {{ type:", prop.name)),
                "{name}: prop `{}` lost its type:\n{printed}",
                prop.name
            );
        }

        let again = parse_frame(&printed, name).expect("the printed file must parse");
        assert_eq!(again.props, tree.props, "{name}: the types changed");
        assert_eq!(again.cva, tree.cva, "{name}: the variant table changed");
    }
}

#[test]
fn the_props_parameter_survives_so_the_file_is_still_valid_javascript() {
    for source in COMPONENT_SOURCES {
        let name = if source.contains("function Button") {
            "Button"
        } else {
            "Card"
        };
        let tree = parse_frame(source, name).unwrap();
        let printed = print_frame(&tree);

        // The body refers to props by bare name. A signature of `()` leaves
        // those identifiers bound to nothing — the file parses as JSX and is
        // broken as a program.
        for prop in tree.props.iter() {
            let referenced = tree_mentions(&tree, &prop.name);
            if referenced {
                assert!(
                    printed.contains(&format!("function {name}(")) && printed.contains(&prop.name),
                    "{name}: `{}` is used in the body but not bound in the signature:\n{printed}",
                    prop.name
                );
            }
        }
        assert!(
            !printed.contains(&format!("function {name}()")),
            "{name}: the destructured parameter was dropped:\n{printed}"
        );
    }
}

/// Whether the body refers to a prop by name anywhere.
fn tree_mentions(tree: &doc::jsx::Tree, name: &str) -> bool {
    fn walk(node: &doc::jsx::Node, name: &str) -> bool {
        node.prefixed("bind:").any(|(_, v)| v == name)
            || node.children().iter().any(|c| walk(c, name))
    }
    walk(&tree.root, name)
}

#[test]
fn a_cva_table_survives_a_round_trip() {
    let source = COMPONENT_SOURCES[0];
    let tree = parse_frame(source, "Button").unwrap();
    assert!(!tree.cva.is_empty(), "the table must be read at all");

    let printed = print_frame(&tree);
    assert!(
        printed.contains("cva("),
        "the table was not written:\n{printed}"
    );
    assert!(
        printed.contains("compoundVariants"),
        "compounds lost:\n{printed}"
    );

    let again = parse_frame(&printed, "Button").expect("reparse");
    assert_eq!(again.cva, tree.cva);
    // And a second print is byte-identical, so a file nobody edited does not
    // show up as a diff.
    assert_eq!(print_frame(&again), printed);
}
