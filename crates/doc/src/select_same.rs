//! Select same: the one definition of "same" (0046).
//!
//! The editor's context menu and the `select_same` MCP tool both answer
//! "which nodes share this trait", and D-020 says they must answer it the
//! same way. The comparison lives here, in the crate both can reach: the
//! callers resolve a node's utilities however their side resolves classes
//! and hand them in, and everything that could drift (which families, how
//! sets compare, what each criterion refuses) is this module's alone.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// One trait a scan can match on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Criterion {
    /// The `bg-*` classes agree as a set, token or arbitrary value alike.
    /// A node with no fill matches the other unfilled nodes, which is what
    /// Figma's own menu does.
    Fill,
    /// The `border*` classes agree as a set: colour, width, style and sides
    /// together, because a stroke is all of those at once.
    Stroke,
    /// Text nodes whose `font-*` classes (and `italic`) agree: family and
    /// weight, not size, matching the "same font" a type audit means. Two
    /// text nodes with no font classes share the default face, so they
    /// match.
    Font,
    /// Instances of the same component, by tag, which for an instance *is*
    /// the component's name.
    Component,
    /// `prop:name` equality, exact.
    Name,
}

impl Criterion {
    /// Every criterion, with the id and label the menu and the tool share.
    pub const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::Fill, "fill", "Same fill"),
        (Self::Stroke, "stroke", "Same stroke"),
        (Self::Font, "font", "Same font"),
        (Self::Component, "component", "Same component"),
        (Self::Name, "name", "Same name"),
    ];

    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(_, name, _)| *name == id)
            .map(|(criterion, _, _)| *criterion)
    }
}

/// What a caller knows about one node, resolved its own way.
#[derive(Debug, Clone, Copy, Default)]
pub struct Facts<'a> {
    pub tag: Option<&'a str>,
    pub name: Option<&'a str>,
    /// The node's class utilities, as the caller resolves them.
    pub utilities: &'a [String],
    /// Whether the tag names a component the document declares.
    pub is_instance: bool,
    /// Whether the node is a text node.
    pub is_text: bool,
}

/// The comparable fact a node offers for one criterion, or `None` when the
/// criterion does not apply to it: same font on a frame, same component on
/// a plain node. Two nodes match when their signatures are equal.
#[must_use]
pub fn signature(criterion: Criterion, facts: &Facts<'_>) -> Option<String> {
    match criterion {
        Criterion::Fill => Some(family(facts.utilities, |u| u.starts_with("bg-"))),
        Criterion::Stroke => Some(family(facts.utilities, |u| {
            u == "border" || u.starts_with("border-")
        })),
        Criterion::Font => {
            if !facts.is_text {
                return None;
            }
            Some(family(facts.utilities, |u| {
                u == "italic" || u.starts_with("font-")
            }))
        }
        Criterion::Component => {
            if !facts.is_instance {
                return None;
            }
            facts.tag.map(ToString::to_string)
        }
        Criterion::Name => facts.name.map(ToString::to_string),
    }
}

/// One family's utilities, sorted and joined: equal sets compare equal
/// whatever order the class string keeps them in.
fn family(utilities: &[String], keep: impl Fn(&str) -> bool) -> String {
    let mut kept: Vec<&str> = utilities
        .iter()
        .map(String::as_str)
        .filter(|u| keep(u))
        .collect();
    kept.sort_unstable();
    kept.join(" ")
}

#[cfg(test)]
mod tests {
    use super::{Criterion, Facts, signature};
    use alloc::string::ToString;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn a_family_signature_ignores_class_order() {
        let a = vec!["flex".to_string(), "bg-accent".to_string()];
        let b = vec!["bg-accent".to_string(), "flex".to_string()];
        let fa = Facts {
            utilities: &a,
            ..Facts::default()
        };
        let fb = Facts {
            utilities: &b,
            ..Facts::default()
        };
        assert_eq!(
            signature(Criterion::Fill, &fa),
            signature(Criterion::Fill, &fb),
        );
    }

    #[test]
    fn font_refuses_a_frame_and_matches_default_faces() {
        let none: [alloc::string::String; 0] = [];
        let frame = Facts {
            utilities: &none,
            ..Facts::default()
        };
        assert_eq!(signature(Criterion::Font, &frame), None);
        let text = Facts {
            is_text: true,
            utilities: &none,
            ..Facts::default()
        };
        assert_eq!(
            signature(Criterion::Font, &text),
            Some(alloc::string::String::new()),
            "two default faces are the same font",
        );
    }

    #[test]
    fn component_is_the_tag_and_only_on_an_instance() {
        let facts = Facts {
            tag: Some("Button"),
            is_instance: true,
            ..Facts::default()
        };
        assert_eq!(
            signature(Criterion::Component, &facts),
            Some("Button".to_string()),
        );
        let plain = Facts {
            tag: Some("div"),
            ..Facts::default()
        };
        assert_eq!(signature(Criterion::Component, &plain), None);
    }

    #[test]
    fn every_criterion_id_resolves() {
        for (criterion, id, _) in Criterion::ALL {
            assert_eq!(Criterion::from_id(id), Some(criterion));
        }
        assert_eq!(Criterion::from_id("nonsense"), None);
    }
}
