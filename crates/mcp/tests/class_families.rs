//! Phase A's class families, written through the tool surface.
//!
//! One case per family the inspector learned to write (0042): absolute
//! positioning, min/max, self/grow/order, wrap, clip, opacity, radius with
//! corners, rotation. Each runs on both hosts, and each is parsed back
//! through the subset so "the tool stored it" and "the format accepts it"
//! are the same fact. A family an agent cannot write over MCP is a control
//! we have not shipped (D-020).

use mcp::{Host, LogHost, MemoryHost, Request, Server};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_node_experimental);

fn hosts() -> Vec<(&'static str, Box<dyn Host>)> {
    vec![
        ("memory", Box::new(MemoryHost::new(1))),
        ("log", Box::new(LogHost::replay(&[], 1))),
    ]
}

fn call<H: Host>(server: &mut Server<H>, name: &str, args: Value) -> Value {
    let request = Request {
        jsonrpc: "2.0".to_owned(),
        id: Some(json!(1)),
        method: "tools/call".to_owned(),
        params: Some(json!({ "name": name, "arguments": args })),
    };
    let reply = server.handle(&request).expect("a reply");
    assert!(reply.error.is_none(), "{name} errored: {:?}", reply.error);
    reply.result.expect("a result")["structuredContent"].clone()
}

/// Every class family Phase A's controls write, as one agent write each.
const FAMILIES: &[&str] = &[
    "absolute left-[24px] top-[248px]",
    "absolute right-4 bottom-2",
    "absolute inset-x-0 top-0",
    "min-w-[120px] max-w-[640px]",
    "min-h-[40px] max-h-[480px]",
    "self-center grow",
    "grow-0 order-first",
    "order-2",
    "flex-wrap items-baseline",
    "overflow-hidden",
    "opacity-[37%]",
    "opacity-80 rounded-[13px]",
    "rounded-tl-[4px] rounded-br-[12px]",
    "rotate-45",
    "-rotate-12",
    "rotate-[33.5deg]",
    "mix-blend-multiply",
    "mix-blend-screen",
    "mix-blend-plus-lighter",
    "absolute z-10",
    "bg-linear-to-r from-accent to-accent-bright",
    "bg-linear-45 from-accent via-50% to-accent-bright",
    "bg-conic from-accent to-accent-bright bg-blend-overlay",
    "shadow-[8px_12px_32px_-4px_rgb(0_0_0_/_0.55)]",
    "blur-md",
    "blur-[6px] backdrop-blur-sm",
    "backdrop-blur-[12px]",
    "border-2 border-dashed",
    "border-3 border-dotted border-accent",
    // Phase C's typography families (0044 §10): everything the D-18 panel
    // writes, one agent write each.
    "leading-[24px] tracking-tight",
    "leading-tight -tracking-[0.5px]",
    "whitespace-nowrap uppercase",
    "truncate",
    "line-clamp-2 text-justify",
    "underline decoration-accent",
    "line-through align-middle",
    "indent-4 capitalize",
    "tabular-nums oldstyle-nums",
    // Phase D's families (0045): the flip buttons, the List control and
    // the image fill's asset url. Everything those controls write, one
    // agent write each.
    "-scale-x-100",
    "-scale-x-100 -scale-y-100",
    "list-disc list-inside",
    "list-decimal",
    "list-disc list-outside",
    "bg-[url(assets/0123456789abcdef0123456789abcdef.png)] bg-cover",
    "bg-[url(assets/3fa9c1d2e4b5a6978123456789abcdef.webp)] bg-contain bg-center",
    // The image Fit well and Crop grid (0045): the object-fit keywords, the
    // v4 position spellings, and the repeat switch, one agent write each.
    "bg-[url(assets/0123456789abcdef0123456789abcdef.png)] object-cover",
    "bg-[url(assets/0123456789abcdef0123456789abcdef.png)] object-contain",
    "bg-[url(assets/0123456789abcdef0123456789abcdef.png)] object-none object-top-left",
    "bg-[url(assets/0123456789abcdef0123456789abcdef.png)] object-none bg-repeat",
    // Phase E's grid mode (0046, D-054): everything the Grid section and the
    // grid child's row write, one agent write each. Tracks, the one auto-fit
    // template, the place shorthands, spans, explicit lines, and the per-axis
    // gap the shared field serialises.
    "grid grid-cols-3 grid-rows-2",
    "inline-grid grid-cols-2",
    "grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))]",
    "grid place-items-center place-content-stretch",
    "grid grid-cols-4 gap-x-2 gap-y-4",
    "col-span-2 row-span-3",
    "col-span-full",
    "col-start-2 col-end-4 row-start-1 row-end-3",
    "col-start-auto row-span-full",
    "place-self-end",
];

#[test]
fn every_phase_a_family_round_trips_through_set_properties() {
    for family in FAMILIES {
        for (label, host) in hosts() {
            let mut server = Server::new(host);
            let node = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
                .as_u64()
                .expect("an id");
            let class = format!("flex flex-row {family}");
            call(
                &mut server,
                "set_properties",
                json!({ "node": node, "properties": { "class": class } }),
            );

            let stored =
                call(&mut server, "get_node", json!({ "node": node }))["properties"]["class"]
                    .as_str()
                    .expect("a class")
                    .to_owned();
            for token in family.split_whitespace() {
                assert!(
                    stored.contains(token),
                    "{label}: {token} did not survive the write: {stored}",
                );
            }

            // The format's own verdict: every token the tool stored is in
            // the subset. A stored class the parser rejects is a write the
            // canvas will silently ignore, which is worse than an error.
            let theme = doc::theme::Theme::parse(
                r"
@theme {
  --spacing-0: 0px;
  --spacing-2: 8px;
  --spacing-4: 16px;
  --color-accent: #006FEE;
  --color-accent-bright: #338EF7;
  --blur-sm: 8px;
  --blur-md: 12px;
  --leading-tight: 1.25;
  --tracking-tight: -0.025em;
}
",
            );
            let (_, report) = doc::class::parse(&stored, &theme);
            assert!(
                report.rejects().is_empty(),
                "{label}: the subset rejected {:?} out of {stored}",
                report.rejects(),
            );
        }
    }
}

/// D-32 over MCP: `replace_colour` rewrites every use across the named
/// subtrees on both hosts, hover states and arbitrary values included.
#[test]
fn replace_colour_rebinds_across_the_subtree_on_both_hosts() {
    for (label, host) in hosts() {
        let mut server = Server::new(host);
        let frame = call(&mut server, "create_frame", json!({ "parent": 0 }))["node"]
            .as_u64()
            .expect("an id");
        call(
            &mut server,
            "set_properties",
            json!({ "node": frame, "properties": { "class": "flex bg-accent hover:bg-accent" } }),
        );
        let child = call(&mut server, "create_frame", json!({ "parent": frame }))["node"]
            .as_u64()
            .expect("an id");
        call(
            &mut server,
            "set_properties",
            json!({ "node": child, "properties": { "class": "text-accent border-[#17C964]" } }),
        );

        // Token-bound replace spans the subtree, variants included.
        call(
            &mut server,
            "replace_colour",
            json!({ "nodes": frame, "from": { "token": "accent" }, "to": "accent-bright" }),
        );
        let class = |server: &mut Server<_>, node: u64| {
            call(server, "get_node", json!({ "node": node }))["properties"]["class"]
                .as_str()
                .expect("a class")
                .to_owned()
        };
        let frame_class = class(&mut server, frame);
        let child_class = class(&mut server, child);
        assert_eq!(
            frame_class, "flex bg-accent-bright hover:bg-accent-bright",
            "{label}",
        );
        assert!(
            child_class.contains("text-accent-bright"),
            "{label}: {child_class}"
        );

        // Arbitrary-value replace binds to a token.
        call(
            &mut server,
            "replace_colour",
            json!({ "nodes": [frame], "from": { "value": "#17C964" }, "to": "accent" }),
        );
        let child_class = class(&mut server, child);
        assert!(
            child_class.contains("border-accent") && !child_class.contains("#17C964"),
            "{label}: {child_class}",
        );

        // A dry run changes nothing and says what it would do.
        let before = class(&mut server, frame);
        let preview = call(
            &mut server,
            "replace_colour",
            json!({ "nodes": frame, "from": { "token": "accent-bright" }, "to": "accent", "dryRun": true }),
        );
        assert_eq!(preview["dryRun"], json!(true), "{label}");
        assert!(
            preview["changes"].as_array().is_some_and(|c| !c.is_empty()),
            "{label}: previewed nothing",
        );
        assert_eq!(before, class(&mut server, frame), "{label}: applied anyway");
    }
}
