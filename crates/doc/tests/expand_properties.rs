#![cfg(not(target_arch = "wasm32"))]
//! The properties expansion has to hold for any document, not just the ones
//! somebody thought to write a test for.
//!
//! Three of them, and each exists because the opposite is a real failure mode:
//!
//! 1. **Expansion never changes the authored tree.** The CRDT owns that tree. If
//!    expansion could reach it, an edit would land on a node that only ever
//!    existed in a render, and a round trip would stop being one.
//! 2. **Expansion always terminates.** Cycles and depth are bounded by name and
//!    by count, and a document that wedges the editor is worse than one that
//!    reports an error.
//! 3. **Expansion never panics**, on any tree, including ones referring to
//!    components that do not exist.
//!
//! **Native only, deliberately** — `proptest` forks and writes a persistence
//! file, neither of which exists on `wasm32`. What is missing there is the
//! generator, not coverage: `tests/expand.rs` runs the same code on both.

use doc::Theme;
use doc::jsx::expand::{Library, Rule, expand};
use doc::jsx::{Tree, parse_frame, print_frame};
use proptest::prelude::*;

const THEME_SRC: &str = r"
@theme {
  --color-accent: #006FEE;
  --color-panel: #1C1C1F;
  --spacing-2: 4px;
  --spacing-4: 8px;
  --spacing-6: 16px;
  --radius-card: 8px;
  --text-ui: 11px;
}
";

const ELEMENTS: &[&str] = &["div", "span", "section", "button"];
/// Deliberately includes names the library will not have, so the generator
/// exercises the failure path as often as the happy one.
const COMPONENTS: &[&str] = &["Button", "Card", "Missing", "Alpha"];
const CLASSES: &[&str] = &["flex", "p-4", "p-4 flex gap-2", "bg-accent", ""];
const LABELS: &[&str] = &["Save", "Cancel", "CANVAS", ""];

fn theme() -> Theme {
    Theme::parse(THEME_SRC)
}

/// The library the generated frames resolve against. `Alpha` and `Beta` form a
/// cycle on purpose: a generator that only ever produced resolvable documents
/// would never reach the code that has to terminate.
fn library() -> Library {
    let sources: &[(&str, &str)] = &[
        (
            "Button",
            r#"export const props = {
  variant: { type: "variant", values: ["primary", "ghost"], default: "primary" },
  label: { type: "text", default: "Button" },
  children: { type: "instance" },
};

const button = cva("inline-flex gap-2", {
  variants: { variant: { primary: "bg-accent", ghost: "bg-transparent" } },
  defaultVariants: { variant: "primary" },
});

export default function Button({ variant = "primary", label = "Button", children }) {
  return (
    <button className={button({ variant })}>
      {children}
      <span className="text-ui">{label}</span>
    </button>
  );
}
"#,
        ),
        (
            "Card",
            r#"export const props = { children: { type: "instance" } };

export default function Card({ children }) {
  return (
    <div className="p-4 bg-panel">{children}</div>
  );
}
"#,
        ),
        (
            "Alpha",
            r"export default function Alpha() {
  return (
    <div><Beta /></div>
  );
}
",
        ),
        (
            "Beta",
            r"export default function Beta() {
  return (
    <div><Alpha /></div>
  );
}
",
        ),
    ];
    sources
        .iter()
        .map(|(name, src)| parse_frame(src, name).unwrap_or_else(|e| panic!("{name}: {e}")))
        .collect()
}

fn attribute() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::sample::select(CLASSES).prop_map(|c| if c.is_empty() {
            String::new()
        } else {
            format!(" className=\"{c}\"")
        }),
        prop::sample::select(LABELS).prop_map(|l| if l.is_empty() {
            String::new()
        } else {
            format!(" label=\"{l}\"")
        }),
        Just(" variant=\"ghost\"".to_string()),
        // A prop no component declares — the generator must reach the refusal.
        Just(" nonsense=\"1\"".to_string()),
        Just(String::new()),
    ]
}

fn leaf() -> impl Strategy<Value = String> {
    prop_oneof![
        (prop::sample::select(ELEMENTS), attribute())
            .prop_map(|(tag, attr)| format!("<{tag}{attr} />")),
        (prop::sample::select(COMPONENTS), attribute())
            .prop_map(|(tag, attr)| format!("<{tag}{attr} />")),
        prop::sample::select(LABELS).prop_map(|t| if t.is_empty() {
            "<br />".to_string()
        } else {
            t.to_string()
        }),
    ]
}

/// A frame body: nested elements and instances, bounded so the generator
/// terminates while still producing real nesting.
fn body() -> impl Strategy<Value = String> {
    leaf().prop_recursive(4, 24, 3, |inner| {
        (
            prop::sample::select(ELEMENTS),
            attribute(),
            prop::collection::vec(inner.clone(), 0..3),
        )
            .prop_map(|(tag, attr, children)| {
                if children.is_empty() {
                    format!("<{tag}{attr} />")
                } else {
                    format!("<{tag}{attr}>{}</{tag}>", children.join(""))
                }
            })
    })
}

fn frame(body: &str) -> Option<Tree> {
    parse_frame(
        &format!(
            "export default function Home() {{\n  return (\n    <div>{body}</div>\n  );\n}}\n"
        ),
        "Home",
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The guarantee the CRDT depends on.
    #[test]
    fn expansion_never_changes_the_authored_tree(body in body()) {
        let Some(tree) = frame(&body) else { return Ok(()) };
        let before = tree.clone();
        let printed = print_frame(&tree);

        let _ = expand(&tree, &library(), &theme());

        prop_assert_eq!(&tree, &before, "the authored tree changed");
        prop_assert_eq!(print_frame(&tree), printed, "the serialisation changed");
    }

    /// Terminates, and never panics. A cycle in the library is reachable from
    /// the generator, so this covers it rather than hoping.
    #[test]
    fn expansion_terminates_on_any_document(body in body()) {
        let Some(tree) = frame(&body) else { return Ok(()) };
        let out = expand(&tree, &library(), &theme());
        // Reaching this line at all is what proves it terminated. The assertion
        // is a real invariant rather than a stand-in: every reported failure
        // has to name the component it is about, or the canvas has nothing to
        // draw the error against.
        for failure in &out.failures {
            prop_assert!(!failure.component.is_empty(), "{failure:?}");
        }
    }

    /// A cycle is always reported as a cycle rather than as a depth bound.
    ///
    /// Both terminate, so a cycle quietly reported as "too deep" would still
    /// pass the test above while telling the author the wrong thing.
    #[test]
    fn a_cycle_is_reported_as_a_cycle(depth in 0usize..4) {
        let mut body = "<Alpha />".to_string();
        for _ in 0..depth {
            body = format!("<div>{body}</div>");
        }
        let Some(tree) = frame(&body) else { return Ok(()) };
        let out = expand(&tree, &library(), &theme());
        prop_assert!(
            out.failures.iter().any(|f| f.rule == Rule::Cycle),
            "expected a cycle, got {:?}",
            out.failures
        );
    }

    /// Expanding twice gives the same answer. Expansion is a pure function of
    /// the tree and the library, and a cache keyed on `memo_key` is only sound
    /// if that holds.
    #[test]
    fn expansion_is_deterministic(body in body()) {
        let Some(tree) = frame(&body) else { return Ok(()) };
        let first = expand(&tree, &library(), &theme());
        let second = expand(&tree, &library(), &theme());
        prop_assert_eq!(first.root, second.root);
        prop_assert_eq!(first.failures, second.failures);
    }

    /// Arbitrary bytes as a frame: the parser refuses them, and nothing
    /// downstream is reached with a half-built tree.
    #[test]
    fn arbitrary_input_never_panics(src in ".{0,400}") {
        if let Ok(tree) = parse_frame(&src, "Home") {
            let _ = expand(&tree, &library(), &theme());
        }
    }
}
