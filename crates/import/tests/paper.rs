//! The Paper importer, over the two fixtures the todo requires: a
//! Tailwind-mode page with components, variants, tokens and out-of-subset
//! classes, and an inline-style export. The assertions are the report's
//! exact counts, round-trip stability, and idempotent re-import.

use doc::Theme;
use doc::jsx::{parse_frame, print_frame};
use import::paper::{Import, import};
use import::{Disposition, Entry};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

const ORDERS: &str = include_str!("fixtures/orders.jsx");
const INLINE: &str = include_str!("fixtures/inline.jsx");

/// The document the Tailwind fixture lands in: it already has an `accent`
/// with a different value (the conflict) and a `surface` with the same one
/// (not a conflict).
fn ours() -> Theme {
    Theme::parse(
        r"
@theme {
  --color-accent: #2563EB;
  --color-surface: #FFFFFF;
}
",
    )
}

/// A new-file theme for the inline fixture: the weight scale the style
/// conversion's `font-semibold` needs, nothing else.
fn weights() -> Theme {
    Theme::parse(
        r"
@theme {
  --font-weight-medium: 500;
  --font-weight-semibold: 600;
}
",
    )
}

fn items(entries: &[Entry], matches: impl Fn(&Disposition) -> bool) -> Vec<String> {
    entries
        .iter()
        .filter(|e| matches(&e.disposition))
        .map(|e| e.item.clone())
        .collect()
}

#[test]
fn orders_arrives_with_every_class_accounted_for() {
    let result = import(ORDERS, &ours()).expect("the fixture imports");

    assert_eq!(result.page.name, "Orders");
    assert!(
        result.page.root.len() >= 100,
        "a real-world page: got {} nodes",
        result.page.root.len()
    );

    let names: Vec<&str> = result.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Button", "Badge", "Avatar"]);

    // The one conflict: same name, different value, theirs suffixed.
    assert_eq!(
        result.report.token_conflicts,
        [(
            "accent".to_owned(),
            "#2563EB".to_owned(),
            "#006FEE".to_owned(),
            "accent-paper".to_owned(),
        )]
    );
    // Every other token arrives under its own name; `surface` is already
    // here with the same value, so nothing is written for it.
    assert_eq!(result.tokens.len(), 9, "{:?}", result.tokens);
    assert!(
        result
            .tokens
            .iter()
            .any(|(_, name, value)| name == "accent-paper" && value == "#006FEE")
    );
    assert!(result.tokens.iter().all(|(_, name, _)| name != "accent"));

    // The conflict followed into every class that referenced their token.
    let button = &result.components[0].source;
    assert!(
        button.contains("bg-accent-paper"),
        "the cva table follows the rename:\n{button}"
    );
    let printed = print_frame(&result.page);
    assert!(
        printed.contains("from-accent-paper"),
        "a gradient stop follows the rename:\n{printed}"
    );

    // The one permitted normalisation, per spelling, where it happened.
    let mut normalised = items(&result.report.entries, |d| {
        matches!(d, Disposition::Normalised { .. })
    });
    normalised.sort();
    assert_eq!(
        normalised,
        [
            "bg-gradient-to-r",
            "flex-shrink-0",
            "overflow-ellipsis",
            "rounded-sm",
            "shadow-sm",
            "shadow-sm",
            "shadow-sm",
        ]
    );

    // Outside the subset: preserved inert and flagged, exactly these.
    let mut inert = items(&result.report.entries, |d| matches!(d, Disposition::Inert));
    inert.sort();
    assert_eq!(
        inert,
        [
            "[font-variant-numeric:tabular-nums]",
            "animate-pulse",
            "cursor-pointer",
            "cursor-pointer",
            "cursor-pointer",
            "cursor-pointer",
            "divide-y",
            "space-y-2",
        ]
    );

    // Dropped, each with its reason: the foreign import, the data const,
    // and the token line no namespace owns.
    let dropped: Vec<(String, String)> = result
        .report
        .entries
        .iter()
        .filter_map(|e| match &e.disposition {
            Disposition::Dropped { reason } => Some((e.item.clone(), reason.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(dropped.len(), 3, "{dropped:?}");
    // Order: the theme merges first, then the module is cut.
    assert!(dropped[0].0.contains("banana"), "{dropped:?}");
    assert!(dropped[1].0.contains("framer-motion"), "{dropped:?}");
    assert!(dropped[2].0.contains("SHIPPING"), "{dropped:?}");

    // The headline is derived, so pinning the counts pins the whole report.
    assert_eq!(result.report.normalised(), 7);
    assert_eq!(result.report.inert(), 8);
    assert_eq!(result.report.dropped(), 3);
    assert_eq!(result.report.mapped(), 251, "{}", result.report.headline());
}

#[test]
fn the_imported_page_round_trips_byte_stably() {
    let result = import(ORDERS, &ours()).expect("the fixture imports");

    // The page: parse(print(page)) is the same tree, and printing that tree
    // again is the same text.
    let printed = print_frame(&result.page);
    let reparsed = parse_frame(&printed, "Orders").expect("our own print parses");
    assert_eq!(reparsed, result.page);
    assert_eq!(print_frame(&reparsed), printed);

    // Every component: its source is already our canonical file.
    for component in &result.components {
        let tree = parse_frame(&component.source, &component.name).expect("components parse");
        assert_eq!(
            print_frame(&tree),
            component.source,
            "printing {} is idempotent",
            component.name
        );
    }
}

/// Importing what an import produced changes nothing: same trees, same
/// component files, no new renames, drops or conflicts.
#[test]
fn re_import_is_idempotent() {
    let first = import(ORDERS, &ours()).expect("the fixture imports");

    // The document after the first import carries the merged theme.
    let mut merged = ours();
    for (ns, name, value) in &first.tokens {
        merged.set(*ns, name, value);
    }

    let second = import(&as_module(&first), &merged).expect("our own output imports");

    assert_eq!(second.page, first.page, "the page tree is a fixed point");
    assert_eq!(second.components, first.components);
    assert_eq!(second.report.normalised(), 0, "nothing left to rename");
    assert_eq!(second.report.dropped(), 0, "nothing left to drop");
    assert!(second.report.token_conflicts.is_empty());
    assert!(second.tokens.is_empty(), "every token is already here");
    assert_eq!(
        second.report.inert(),
        first.report.inert(),
        "inert classes are preserved, not shed"
    );
}

/// What the first import produced, reassembled as the module a Paper
/// re-export would be: helpers as plain functions (their `export const
/// props` dropped, to be re-synthesised from the signature and the table),
/// the page as the default export, the tokens as a theme block.
fn as_module(result: &Import) -> String {
    let mut module = String::from("@theme {\n");
    for (ns, name, value) in &result.tokens {
        module.push_str(&format!("  --{}-{name}: {value};\n", ns.prefix()));
    }
    module.push_str("}\n\n");
    for component in &result.components {
        let source = component.source.as_str();
        let source = match source.find("};\n\n") {
            Some(at) if source.starts_with("export const props") => &source[at + 4..],
            _ => source,
        };
        module.push_str(&source.replacen("export default function", "function", 1));
        module.push('\n');
    }
    module.push_str(&print_frame(&result.page));
    module
}

#[test]
fn inline_styles_convert_where_an_exact_utility_exists() {
    let result = import(INLINE, &weights()).expect("the fixture imports");

    let printed = print_frame(&result.page);
    for expected in [
        "flex-col",
        "w-[360px]",
        "p-[20px]",
        "gap-[12px]",
        "bg-[#FFFFFF]",
        "rounded-[12px]",
        "h-[36px]",
        "px-[12px]",
        "py-[0px]",
        "text-[14px]",
        "font-semibold",
        "text-[#111113]",
        "justify-between",
        "inline-flex",
    ] {
        assert!(
            printed.contains(expected),
            "missing `{expected}`:\n{printed}"
        );
    }

    // No exact utility: preserved inert as the declaration itself, flagged,
    // and the report says which (D-055).
    let mut inert = items(&result.report.entries, |d| matches!(d, Disposition::Inert));
    inert.sort();
    assert_eq!(
        inert,
        [
            "[box-shadow:0_4px_12px_rgba(0,0,0,0.08)]",
            "[cursor:pointer]",
            "[letter-spacing:0.01em]",
        ]
    );
    for class in &inert {
        assert!(printed.contains(class), "{class} stays on the node");
    }

    assert_eq!(result.report.dropped(), 0);
    assert_eq!(result.report.normalised(), 0);

    // The conversion's output round-trips like anything else.
    let reparsed = parse_frame(&printed, "InviteCard").expect("the converted page parses");
    assert_eq!(reparsed, result.page);
}

#[test]
fn text_that_is_not_jsx_is_refused_with_a_place() {
    let refused = import("this is }{ not jsx", &Theme::default()).unwrap_err();
    assert!(refused.message.contains(':'), "{}", refused.message);

    let no_page = import("function Card() { return (<div />); }", &Theme::default()).unwrap_err();
    assert!(
        no_page.message.contains("default export"),
        "{}",
        no_page.message
    );
}

/// A helper that breaks the subset is dropped into the report; the page
/// still arrives.
#[test]
fn a_broken_component_is_dropped_not_fatal() {
    let source = r#"
function Card({ items }) {
  return (<div>{items.map((i) => (<span>{i}</span>))}</div>);
}

export default function Page() {
  return (<div className="flex"><Card /></div>);
}
"#;
    let result = import(source, &Theme::default()).expect("the page still imports");
    assert!(result.components.is_empty());
    assert_eq!(result.report.dropped(), 1);
    let Disposition::Dropped { reason } = &result.report.entries[0].disposition else {
        panic!("the drop is an entry");
    };
    assert!(reason.contains("Card") || result.report.entries[0].node == "Card");
}

#[test]
fn style_and_dynamic_classname_reports_conflict_without_duplicate() {
    let source = r#"
const box = cva("flex", {
  variants: {
    variant: {
      plain: "bg-[#FFFFFF]",
    },
  },
  defaultVariants: { variant: "plain" },
});

export default function Page({ variant = "plain" }) {
  return (
    <div className={box({ variant })} style={{ display: "flex", padding: 8 }}>
      <span>Hello</span>
    </div>
  );
}
"#;
    let result = import(source, &Theme::default()).expect("conflict does not break parse");
    let printed = print_frame(&result.page);
    assert!(
        printed.contains("box(") || result.page.cva.contains_key("box"),
        "dynamic className cva preserved:\n{printed}"
    );
    let dropped: Vec<&Entry> = result
        .report
        .entries
        .iter()
        .filter(|e| matches!(e.disposition, Disposition::Dropped { .. }))
        .collect();
    assert_eq!(dropped.len(), 1, "{:?}", result.report.entries);
    let Disposition::Dropped { reason } = &dropped[0].disposition else {
        unreachable!();
    };
    assert!(reason.contains("className"), "{reason}");
}

#[test]
fn dynamic_styles_are_dropped_instead_of_emitting_empty_classname() {
    let source = r#"
export default function Page() {
  return (
    <div>
      <div style={dynStyle} />
      <div style={{ color: theme.fg }} />
      <div style={{ display: "flex", ...base, [k]: 1, color: theme.fg }} />
    </div>
  );
}
"#;
    let result = import(source, &Theme::default()).expect("dynamic styles do not break import");
    let printed = print_frame(&result.page);
    assert!(
        !printed.contains("className=\"\""),
        "must not emit empty className:\n{printed}"
    );
    assert!(
        printed.contains("flex"),
        "static declaration converted:\n{printed}"
    );
    assert_eq!(
        result.report.dropped(),
        5,
        "expected 5 dropped style entries: {:?}",
        result.report.entries
    );
}

#[test]
fn negative_numeric_style_literals_convert_or_stay_inert() {
    let source = r#"
export default function Page() {
  return (
    <div style={{ margin: -8 }}>
      <span style={{ margin: "-4px 12px" }}>A</span>
      <span style={{ padding: -8 }}>B</span>
      <span style={{ zIndex: -1 }}>C</span>
    </div>
  );
}
"#;
    let result = import(source, &Theme::default()).expect("negative styles import");
    let printed = print_frame(&result.page);
    assert!(printed.contains("-m-[8px]"), "{printed}");
    assert!(printed.contains("-my-[4px]"), "{printed}");
    assert!(printed.contains("mx-[12px]"), "{printed}");
    let inert = items(&result.report.entries, |d| matches!(d, Disposition::Inert));
    assert!(inert.contains(&"[padding:-8px]".to_owned()), "{inert:?}");
    assert!(inert.contains(&"[z-index:-1]".to_owned()), "{inert:?}");
    assert_eq!(result.report.dropped(), 0, "{:?}", result.report.entries);

    let reparsed = parse_frame(&printed, "Page").expect("round-trips");
    assert_eq!(reparsed, result.page);
}

#[test]
fn style_walker_covers_named_exports_arrows_and_nested_returns() {
    let source = r#"
const Helper = () => (<div style={arrowStyle} />);

export function Pill() {
  return (<span style={{ padding: 4 }}>P</span>);
}

export function Badge({ flag = true }) {
  if (flag) {
    return (<span style={ifStyle}>A</span>);
  } else {
    return (<span style={elseStyle}>B</span>);
  }
}

export default function Page() {
  return (<div style={{ display: "flex" }}><Pill /></div>);
}
"#;
    let result = import(source, &Theme::default()).expect("page imports");
    let pill = result
        .components
        .iter()
        .find(|c| c.name == "Pill")
        .expect("exported Pill imports");
    assert!(
        pill.source.contains("p-[4px]"),
        "export function style converted:\n{}",
        pill.source
    );
    let dropped_items: Vec<&str> = result
        .report
        .entries
        .iter()
        .filter(|e| matches!(e.disposition, Disposition::Dropped { .. }))
        .map(|e| e.item.as_str())
        .collect();
    for expected in ["arrowStyle", "ifStyle", "elseStyle"] {
        assert!(
            dropped_items.iter().any(|item| item.contains(expected)),
            "missing `{expected}` in {dropped_items:?}"
        );
    }
}

#[test]
fn module_routes_exports_cva_boundaries_and_negative_defaults() {
    let source = r#"
export const badge = cva("inline-flex", {
  variants: {
    tone: {
      info: "flex",
    },
  },
  defaultVariants: { tone: "info" },
});

const card = cva("flex");

export function Badge({ tone = "info" }) {
  return (<span className={badge({ tone })}>ok</span>);
}

export default function Page({ offset = -3 }) {
  return (
    <div className="flex">
      <span>discard(this)</span>
      <Badge />
    </div>
  );
}
"#;
    let result = import(source, &Theme::default()).expect("module imports");
    assert_eq!(result.components.len(), 1);
    assert_eq!(result.components[0].name, "Badge");
    assert!(
        result.components[0].source.contains("const badge = cva("),
        "exported cva routed into helper:\n{}",
        result.components[0].source
    );
    assert!(
        !result.components[0].source.contains("export const badge"),
        "export keyword stripped on cva table:\n{}",
        result.components[0].source
    );
    assert!(
        !result.page.cva.contains_key("card"),
        "discard( must not match card cva table"
    );
    assert_eq!(result.page.props.len(), 1);
    let offset = result.page.props.get("offset").expect("offset prop");
    assert_eq!(offset.default.as_deref(), Some("-3"));
    assert_eq!(result.report.dropped(), 0, "{:?}", result.report.entries);
}

#[test]
fn export_type_is_dropped_not_prepended_as_props() {
    let source = r#"
export type Tone = "info" | "warn";

export function Badge() {
  return (<span className="flex">ok</span>);
}

export default function Page() {
  return (<div className="flex"><Badge /></div>);
}
"#;
    let result = import(source, &Theme::default()).expect("export type does not poison next fn");
    assert_eq!(result.components.len(), 1);
    assert_eq!(result.components[0].name, "Badge");
    assert!(
        !result.components[0].source.contains("export type"),
        "{}",
        result.components[0].source
    );
    assert!(
        result
            .report
            .entries
            .iter()
            .any(|e| matches!(e.disposition, Disposition::Dropped { .. })
                && e.item.contains("export type")),
        "{:?}",
        result.report.entries
    );
}

#[test]
fn split_theme_skips_comments_and_strings_and_reports_unclosed_block() {
    let source = r#"
/* @theme { --color-fake-block: #111111; } */
// @theme { --color-fake-line: #222222; }
@theme {
  --color-real: #123456;
}
const fakeStr = "@theme { --color-fake-str: #333333; }";
export default function Page() {
  return (
    <div title="@theme { --color-fake-attr: #444444; }" className="flex">
      <span>ok</span>
    </div>
  );
}
"#;
    let result = import(source, &Theme::default()).expect("imports cleanly");
    assert_eq!(result.tokens.len(), 1, "{:?}", result.tokens);
    assert_eq!(result.tokens[0].1, "real");
    assert_eq!(result.tokens[0].2, "#123456");
    let printed = print_frame(&result.page);
    assert!(
        printed.contains("@theme { --color-fake-attr: #444444; }"),
        "attribute string kept intact:\n{printed}"
    );

    let unclosed = r#"
export default function Page() {
  return (<div className="flex" />);
}
@theme { --color-broken: #000000;
"#;
    let result = import(unclosed, &Theme::default()).expect("unclosed @theme does not poison JSX");
    assert!(result.tokens.is_empty(), "{:?}", result.tokens);
    assert!(
        result
            .report
            .entries
            .iter()
            .any(|e| matches!(&e.disposition, Disposition::Dropped { reason } if reason.contains("unclosed"))),
        "{:?}",
        result.report.entries
    );
}
