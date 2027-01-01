//! Figma variables and styles as `@theme` tokens.
//!
//! Colour and number variables arrive as `--color-*` and `--spacing-*`
//! tokens; named fill styles arrive as `--color-*` the first time a node
//! wearing one resolves to a concrete paint (the REST file document names a
//! style but never carries its value, so the value comes from the node).
//! Only the **default mode** of a variable collection arrives: modes are
//! `0036-variables-and-modes.md`'s depth work, and the other modes are
//! dropped with a reason that names it.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use doc::theme::{Namespace, Theme};
use serde_json::Value;

use crate::report::{Disposition, Report};

use super::classes::{OPAQUE_ALPHA, alpha, hex, num, slug};
use super::value;

/// The theme the import is building, and the names already taken.
pub(super) struct Tokens {
    pub theme: Theme,
    /// `--color-brand: #0D99FF` pairs, in creation order: what `Prepared`
    /// carries to the document.
    pub list: Vec<(String, String)>,
    taken: BTreeMap<(Namespace, String), String>,
}

impl Tokens {
    pub(super) fn new() -> Self {
        Self {
            theme: Theme::default(),
            list: Vec::new(),
            taken: BTreeMap::new(),
        }
    }

    /// Add a token, deduplicating by name: the same name with the same value
    /// is reused, the same name with a different value gets a numbered
    /// sibling rather than clobbering (0047's conflict rule, applied within
    /// one import).
    pub(super) fn add(&mut self, ns: Namespace, wanted: &str, value: &str) -> String {
        let base = slug(wanted);
        let mut name = base.clone();
        let mut n = 1usize;
        loop {
            match self.taken.get(&(ns, name.clone())) {
                Some(existing) if existing == value => return name,
                Some(_) => {
                    n += 1;
                    name = alloc::format!("{base}-{n}");
                }
                None => break,
            }
        }
        self.taken.insert((ns, name.clone()), value.to_string());
        self.theme.set(ns, &name, value);
        self.list
            .push((Theme::property(ns, &name), value.to_string()));
        name
    }
}

/// Style metadata from the file's top-level `styles` dict: id to
/// `(name, styleType)`.
pub(super) fn styles(file: &Value) -> BTreeMap<String, (String, String)> {
    let mut out = BTreeMap::new();
    if let Some(dict) = file.get("styles").and_then(Value::as_object) {
        for (id, style) in dict {
            let name = value::text(style, "name").unwrap_or("style").to_string();
            let kind = value::text(style, "styleType").unwrap_or("").to_string();
            out.insert(id.clone(), (name, kind));
        }
    }
    out
}

/// The variables endpoint's payload into tokens: variable id to
/// `(namespace, token name)` for the nodes that bind one.
pub(super) fn variables(
    json: &str,
    tokens: &mut Tokens,
    report: &mut Report,
) -> BTreeMap<String, (Namespace, String)> {
    let mut bound = BTreeMap::new();
    let Ok(parsed) = serde_json::from_str::<Value>(json) else {
        report.push(
            "variables",
            "variables payload",
            Disposition::Dropped {
                reason: "the variables response was not JSON".to_string(),
            },
        );
        return bound;
    };
    let meta = parsed.get("meta").unwrap_or(&Value::Null);

    // Default mode per collection, and one dropped entry per extra mode:
    // modes are 0036's variables-and-modes depth work.
    let mut default_mode: BTreeMap<String, String> = BTreeMap::new();
    if let Some(collections) = meta.get("variableCollections").and_then(Value::as_object) {
        for (id, collection) in collections {
            if let Some(mode) = value::text(collection, "defaultModeId") {
                default_mode.insert(id.clone(), mode.to_string());
            }
            let modes = value::items(collection, "modes");
            if modes.len() > 1 {
                report.push(
                    id,
                    value::name(collection),
                    Disposition::Dropped {
                        reason: alloc::format!(
                            "only the default mode arrives: variable modes are \
                             0036-variables-and-modes work, and {} other mode(s) \
                             were dropped",
                            modes.len() - 1
                        ),
                    },
                );
            }
        }
    }

    let Some(vars) = meta.get("variables").and_then(Value::as_object) else {
        return bound;
    };
    for (id, var) in vars {
        let name = value::name(var);
        let collection = value::text(var, "variableCollectionId").unwrap_or("");
        let mode = default_mode.get(collection);
        let val = mode
            .and_then(|mode| var.get("valuesByMode").and_then(|v| v.get(mode)))
            .unwrap_or(&Value::Null);
        match value::text(var, "resolvedType") {
            Some("COLOR") => {
                if let Some(hex) = hex(val) {
                    if alpha(val) < OPAQUE_ALPHA {
                        report.push(
                            id,
                            name,
                            Disposition::Dropped {
                                reason: "the colour variable's alpha does not survive: \
                                         theme colours are opaque hex"
                                    .to_string(),
                            },
                        );
                    }
                    let token = tokens.add(Namespace::Color, name, &hex);
                    bound.insert(id.clone(), (Namespace::Color, token));
                } else {
                    dropped_alias(id, name, report);
                }
            }
            Some("FLOAT") => {
                if let Some(n) = val.as_f64() {
                    let token =
                        tokens.add(Namespace::Spacing, name, &alloc::format!("{}px", num(n)));
                    bound.insert(id.clone(), (Namespace::Spacing, token));
                } else {
                    dropped_alias(id, name, report);
                }
            }
            other => {
                report.push(
                    id,
                    name,
                    Disposition::Dropped {
                        reason: alloc::format!(
                            "a {} variable has no theme namespace to land in: \
                             the subset's tokens carry colours and lengths",
                            other.unwrap_or("typeless")
                        ),
                    },
                );
            }
        }
    }
    bound
}

fn dropped_alias(id: &str, name: &str, report: &mut Report) {
    report.push(
        id,
        name,
        Disposition::Dropped {
            reason: "the variable's default-mode value is an alias or missing, \
                     and alias chains do not resolve in this import"
                .to_string(),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_name_collision_with_a_different_value_gets_a_sibling() {
        let mut tokens = Tokens::new();
        assert_eq!(tokens.add(Namespace::Color, "Brand", "#111111"), "brand");
        assert_eq!(tokens.add(Namespace::Color, "brand", "#111111"), "brand");
        assert_eq!(tokens.add(Namespace::Color, "Brand", "#222222"), "brand-2");
        assert_eq!(tokens.list.len(), 2);
        assert_eq!(tokens.list[0].0, "--color-brand");
    }

    #[test]
    fn variables_take_the_default_mode_and_report_the_rest() {
        let payload = json!({
            "meta": {
                "variableCollections": {
                    "VC:1": {
                        "name": "Theme",
                        "defaultModeId": "1:0",
                        "modes": [
                            { "modeId": "1:0", "name": "Light" },
                            { "modeId": "1:1", "name": "Dark" },
                        ],
                    },
                },
                "variables": {
                    "V:1": {
                        "name": "Accent",
                        "resolvedType": "COLOR",
                        "variableCollectionId": "VC:1",
                        "valuesByMode": {
                            "1:0": { "r": 0.0, "g": 0.435294, "b": 0.933333, "a": 1.0 },
                            "1:1": { "r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0 },
                        },
                    },
                    "V:2": {
                        "name": "Gap/Large",
                        "resolvedType": "FLOAT",
                        "variableCollectionId": "VC:1",
                        "valuesByMode": { "1:0": 24.0 },
                    },
                    "V:3": {
                        "name": "Label",
                        "resolvedType": "STRING",
                        "variableCollectionId": "VC:1",
                        "valuesByMode": { "1:0": "hello" },
                    },
                },
            },
        });
        let mut tokens = Tokens::new();
        let mut report = Report::new();
        let bound = variables(&payload.to_string(), &mut tokens, &mut report);
        assert_eq!(
            bound.get("V:1"),
            Some(&(Namespace::Color, "accent".to_string()))
        );
        assert_eq!(
            bound.get("V:2"),
            Some(&(Namespace::Spacing, "gap-large".to_string()))
        );
        assert_eq!(bound.get("V:3"), None);
        assert_eq!(
            tokens.theme.get(Namespace::Color, "accent"),
            Some("#006FEE")
        );
        assert_eq!(
            tokens.theme.get(Namespace::Spacing, "gap-large"),
            Some("24px")
        );
        // One drop for the second mode, one for the string variable.
        assert_eq!(report.dropped(), 2);
    }

    #[test]
    fn garbage_variables_report_rather_than_panic() {
        let mut tokens = Tokens::new();
        let mut report = Report::new();
        let bound = variables("not json", &mut tokens, &mut report);
        assert!(bound.is_empty());
        assert_eq!(report.dropped(), 1);
    }
}
