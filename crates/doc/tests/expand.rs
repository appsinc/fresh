//! Component expansion, one test per rule.
//!
//! `docs/specs/0004-document-format.md` specifies the stage; these pin the
//! implementation to it, so a row changed in one and not the other fails here.

use doc::Theme;
use doc::jsx::expand::{self, Library, Rule, expand, memo_key};
use doc::jsx::{Node, Tree, parse_frame, print_frame};

// The same suite on every target the crate claims, so there is one suite rather
// than two that drift.
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

const THEME: &str = r"
@theme {
  --color-accent: #006FEE;
  --color-panel: #1C1C1F;
  --color-on-accent: #FFFFFF;
  --spacing-1: 2px;
  --spacing-2: 4px;
  --spacing-4: 8px;
  --spacing-6: 16px;
  --radius-card: 8px;
  --text-ui: 11px;
}
";

fn theme() -> Theme {
    Theme::parse(THEME)
}

fn component(name: &str, source: &str) -> Tree {
    parse_frame(source, name).unwrap_or_else(|e| panic!("{name} must parse: {e}"))
}

/// A button with a variant, a text prop, a boolean and a named slot.
fn button() -> Tree {
    component(
        "Button",
        r#"export const props = {
  variant: { type: "variant", values: ["primary", "ghost"], default: "primary" },
  label: { type: "text", default: "Button" },
  icon: { type: "instance" },
  loading: { type: "boolean", default: false },
};

const button = cva("inline-flex gap-2", {
  variants: {
    variant: { primary: "bg-accent text-on-accent", ghost: "bg-transparent" },
  },
  defaultVariants: { variant: "primary" },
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
    )
}

fn frame(body: &str) -> Tree {
    component(
        "Home",
        &format!("export default function Home() {{\n  return (\n{body}\n  );\n}}\n"),
    )
}

fn library(trees: impl IntoIterator<Item = Tree>) -> Library {
    trees.into_iter().collect()
}

/// Every text node in the expanded tree, in document order.
fn texts(node: &Node) -> Vec<String> {
    let mut out = Vec::new();
    walk(node, &mut |n| {
        if n.is_text()
            && let Some(text) = n.get("text")
        {
            out.push(text.to_string());
        }
    });
    out
}

fn walk(node: &Node, f: &mut impl FnMut(&Node)) {
    f(node);
    for child in node.children() {
        walk(child, f);
    }
}

fn find(node: &Node, tag: &str) -> Option<Node> {
    if node.tag() == tag {
        return Some(node.clone());
    }
    node.children().iter().find_map(|c| find(c, tag))
}

// --- the happy path ---------------------------------------------------------

#[test]
fn an_instance_becomes_what_the_component_renders() {
    let home = frame(r#"    <div><Button label="Save" /></div>"#);
    let out = expand(&home, &library([button()]), &theme());

    assert!(out.failures.is_empty(), "{:?}", out.failures);
    // The instance is gone, replaced by the component's own markup.
    assert!(find(&out.root, "Button").is_none(), "the instance survived");
    assert!(
        find(&out.root, "button").is_some(),
        "the body did not render"
    );
    assert_eq!(texts(&out.root), ["Save"]);
}

#[test]
fn an_omitted_prop_takes_its_declared_default() {
    let home = frame(r"    <div><Button /></div>");
    let out = expand(&home, &library([button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);
    assert_eq!(texts(&out.root), ["Button"], "the default label");
}

#[test]
fn a_variant_selects_its_classes_through_cva() {
    let home = frame(r#"    <div><Button variant="ghost" /></div>"#);
    let out = expand(&home, &library([button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);

    let rendered = find(&out.root, "button").expect("button");
    let class = rendered.get("class").unwrap_or_default();
    assert!(class.contains("bg-transparent"), "got {class:?}");
    assert!(
        !class.contains("bg-accent"),
        "the default leaked: {class:?}"
    );
    assert!(
        class.contains("inline-flex"),
        "the base is missing: {class:?}"
    );
}

#[test]
fn defaultvariants_apply_when_the_instance_says_nothing() {
    let home = frame(r"    <div><Button /></div>");
    let out = expand(&home, &library([button()]), &theme());
    let class = find(&out.root, "button")
        .unwrap()
        .get("class")
        .unwrap_or_default()
        .to_string();
    assert!(class.contains("bg-accent"), "got {class:?}");
}

#[test]
fn the_default_slot_receives_the_children() {
    let card = component(
        "Card",
        r#"export const props = { children: { type: "instance" } };

export default function Card({ children }) {
  return (
    <div className="p-4">{children}</div>
  );
}
"#,
    );
    let home = frame(r"    <div><Card><span>inside</span></Card></div>");
    let out = expand(&home, &library([card]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);
    assert_eq!(texts(&out.root), ["inside"]);
    assert!(find(&out.root, "span").is_some(), "the child did not land");
}

#[test]
fn a_named_slot_receives_its_element() {
    let home = frame(r#"    <div><Button icon={<svg />} label="Go" /></div>"#);
    let out = expand(&home, &library([button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);
    assert!(find(&out.root, "svg").is_some(), "the slot did not fill");
    assert_eq!(texts(&out.root), ["Go"]);
}

#[test]
fn an_unfilled_slot_renders_nothing_and_is_not_an_error() {
    // `icon` has no default and the instance supplies none. The spec says an
    // unfilled slot is empty, not a failure.
    let home = frame(r"    <div><Button /></div>");
    let out = expand(&home, &library([button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);
    assert!(find(&out.root, "svg").is_none());
}

#[test]
fn components_nest() {
    let card = component(
        "Card",
        r#"export const props = { children: { type: "instance" } };

export default function Card({ children }) {
  return (
    <div className="p-4">{children}</div>
  );
}
"#,
    );
    let home = frame(r#"    <Card><Button label="Deep" /></Card>"#);
    let out = expand(&home, &library([card, button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);
    assert_eq!(texts(&out.root), ["Deep"]);
    assert!(find(&out.root, "button").is_some());
}

// --- class conflict ---------------------------------------------------------

#[test]
fn an_instance_classname_overrides_the_components_own() {
    // The sentence from `0004-document-format.md`, end to end.
    let base = component(
        "Box",
        r#"export default function Box() {
  return (
    <div className="p-4 flex" />
  );
}
"#,
    );
    let home = frame(r#"    <Box className="p-6" />"#);
    let out = expand(&home, &library([base]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);

    let class = find(&out.root, "div")
        .unwrap()
        .get("class")
        .unwrap_or_default()
        .to_string();
    assert!(class.contains("p-6"), "got {class:?}");
    assert!(
        !class.contains("p-4"),
        "the base padding survived: {class:?}"
    );
    assert!(
        class.contains("flex"),
        "an unrelated class was dropped: {class:?}"
    );
}

// --- failures ---------------------------------------------------------------

#[test]
fn an_unknown_component_fails_only_its_own_instance() {
    let home = frame(r#"    <div><Missing /><Button label="Fine" /></div>"#);
    let out = expand(&home, &library([button()]), &theme());

    assert_eq!(out.failures.len(), 1);
    assert_eq!(out.failures[0].rule, Rule::UnknownComponent);
    assert_eq!(out.failures[0].component, "Missing");
    // The sibling still expanded, which is the whole point.
    assert_eq!(texts(&out.root), ["Fine"]);
    // And the failure is in the tree, where the canvas can draw it.
    let failed = find(&out.root, "Missing").expect("the node stays in place");
    assert!(failed.get(expand::FAILURE_KEY).is_some());
}

#[test]
fn a_prop_that_is_not_declared_is_refused() {
    let home = frame(r#"    <Button nonsense="x" />"#);
    let out = expand(&home, &library([button()]), &theme());
    assert_eq!(out.failures.len(), 1);
    assert_eq!(out.failures[0].rule, Rule::UndeclaredProp);
    assert_eq!(out.failures[0].detail, "nonsense");
}

#[test]
fn a_variant_value_outside_its_list_is_refused() {
    let home = frame(r#"    <Button variant="neon" />"#);
    let out = expand(&home, &library([button()]), &theme());
    assert_eq!(out.failures.len(), 1);
    assert_eq!(out.failures[0].rule, Rule::BadValue);
    assert!(
        out.failures[0].detail.contains("neon"),
        "{:?}",
        out.failures[0]
    );
}

#[test]
fn a_slot_the_component_never_reads_is_refused() {
    let home = frame(r"    <Button footer={<span />} />");
    let out = expand(&home, &library([button()]), &theme());
    assert_eq!(out.failures.len(), 1);
    assert_eq!(out.failures[0].rule, Rule::UnknownSlot);
    assert_eq!(out.failures[0].detail, "footer");
}

#[test]
fn a_cycle_is_named_rather_than_a_hang() {
    // A contains B, B contains A. Without the stack this never returns.
    let a = component(
        "Alpha",
        r"export default function Alpha() {
  return (
    <div><Beta /></div>
  );
}
",
    );
    let b = component(
        "Beta",
        r"export default function Beta() {
  return (
    <div><Alpha /></div>
  );
}
",
    );
    let home = frame(r"    <Alpha />");
    let out = expand(&home, &library([a, b]), &theme());

    assert!(!out.failures.is_empty());
    let cycle = out
        .failures
        .iter()
        .find(|f| f.rule == Rule::Cycle)
        .expect("a cycle must be reported as one");
    // The path is in the message, because "there is a cycle" is not fixable and
    // "Alpha → Beta → Alpha" is.
    assert!(cycle.detail.contains("Alpha"), "{cycle:?}");
    assert!(cycle.detail.contains("Beta"), "{cycle:?}");
}

#[test]
fn a_component_that_contains_itself_is_a_cycle() {
    let recursive = component(
        "Loop",
        r"export default function Loop() {
  return (
    <div><Loop /></div>
  );
}
",
    );
    let home = frame(r"    <Loop />");
    let out = expand(&home, &library([recursive]), &theme());
    assert!(out.failures.iter().any(|f| f.rule == Rule::Cycle));
}

#[test]
fn error_codes_are_distinct_and_shaped_as_the_spec_says() {
    let rules = [
        Rule::UnknownComponent,
        Rule::UndeclaredProp,
        Rule::BadValue,
        Rule::UnknownSlot,
        Rule::Cycle,
        Rule::TooDeep,
        Rule::UnknownVariantTable,
    ];
    let mut codes: Vec<String> = rules.iter().map(|r| r.code()).collect();
    let before = codes.len();
    codes.sort();
    codes.dedup();
    assert_eq!(codes.len(), before, "two rules share a code");
    for code in &codes {
        assert!(code.starts_with("E-EXP-"), "{code}");
        assert_eq!(code.len(), "E-EXP-000".len(), "{code}");
    }
    for rule in rules {
        assert!(
            rule.message().ends_with('.'),
            "{rule:?} reads as a sentence"
        );
    }
}

// --- expansion is a view ----------------------------------------------------

#[test]
fn expanding_does_not_change_the_authored_tree() {
    // The guarantee the CRDT depends on. If expansion could reach the authored
    // tree, a round trip would stop being one and an edit would land on a node
    // that only ever existed in a render.
    let home = frame(r#"    <div><Button label="Save" variant="ghost" /></div>"#);
    let before = print_frame(&home);
    let snapshot = home.clone();

    let out = expand(&home, &library([button()]), &theme());
    assert!(out.failures.is_empty(), "{:?}", out.failures);

    assert_eq!(home, snapshot, "the tree changed");
    assert_eq!(print_frame(&home), before, "the serialisation changed");
}

#[test]
fn the_component_library_is_untouched_by_expansion() {
    let original = button();
    let lib = library([original.clone()]);
    let home = frame(r#"    <Button label="x" />"#);
    let _ = expand(&home, &lib, &theme());
    assert_eq!(lib.get("Button"), Some(&original));
}

// --- the memo key -----------------------------------------------------------

#[test]
fn the_memo_key_separates_instances_that_expand_differently() {
    let a = parse_frame(
        "export default function Home() {\n  return (\n    <Button label=\"A\" />\n  );\n}\n",
        "Home",
    )
    .unwrap();
    let b = parse_frame(
        "export default function Home() {\n  return (\n    <Button label=\"B\" />\n  );\n}\n",
        "Home",
    )
    .unwrap();
    assert_ne!(
        memo_key("Button", &a.root),
        memo_key("Button", &b.root),
        "different props must not share a cache entry"
    );
}

#[test]
fn the_memo_key_matches_for_instances_that_expand_the_same() {
    let a = parse_frame(
        "export default function Home() {\n  return (\n    <Button label=\"A\" />\n  );\n}\n",
        "Home",
    )
    .unwrap();
    let b = a.clone();
    assert_eq!(memo_key("Button", &a.root), memo_key("Button", &b.root));
}

#[test]
fn the_memo_key_sees_slot_content() {
    // Same literal props, different children. A key that ignored the children
    // would serve one instance the other's expansion.
    let a = parse_frame(
        "export default function Home() {\n  return (\n    <Card><span>one</span></Card>\n  );\n}\n",
        "Home",
    )
    .unwrap();
    let b = parse_frame(
        "export default function Home() {\n  return (\n    <Card><span>two</span></Card>\n  );\n}\n",
        "Home",
    )
    .unwrap();
    assert_ne!(memo_key("Card", &a.root), memo_key("Card", &b.root));
}

// --- bounds -----------------------------------------------------------------

#[test]
fn deep_nesting_is_bounded_rather_than_unbounded() {
    // A chain longer than MAX_DEPTH. Each link is a distinct component, so the
    // cycle check cannot catch it — only the depth bound can.
    let mut trees = Vec::new();
    let depth = expand::MAX_DEPTH + 5;
    for i in 0..depth {
        let name = format!("C{i}");
        let body = if i + 1 < depth {
            format!("<div><C{} /></div>", i + 1)
        } else {
            "<div />".to_string()
        };
        trees.push(component(
            &name,
            &format!("export default function {name}() {{\n  return (\n    {body}\n  );\n}}\n"),
        ));
    }
    let home = frame(r"    <C0 />");
    let out = expand(&home, &library(trees), &theme());
    assert!(
        out.failures.iter().any(|f| f.rule == Rule::TooDeep),
        "a chain past the bound must report it: {:?}",
        out.failures
    );
}
