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
        Just(String::new()),
    ]
}

/// A leaf: either a self-closing element or one with a text child.
fn leaf() -> impl Strategy<Value = String> {
    (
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
        })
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
