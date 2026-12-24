//! Loading frames, and what happens when one will not parse.
//!
//! **Never a silent partial load, and never a lost file**
//! (`0004-jsx-subset.md`).
//!
//! Two guarantees, and the second is enforced by the type system rather than by
//! care:
//!
//! 1. **Per-frame isolation.** A frame that fails does not block the document.
//!    Every other frame opens.
//! 2. **We never rewrite a file we could not parse.** [`print_frame`] takes a
//!    [`Tree`], and a `Tree` can only come from a successful parse — so there is
//!    no way to serialise over a file we did not understand. Not a rule someone
//!    has to remember.
//!
//! No filesystem here: the caller supplies the bytes.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::ids::{Ids, Reconciliation};
use super::node::Tree;
use super::parse::{Failure, parse_frame};

/// One frame, loaded or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Loaded {
        tree: Tree,
        ids: Ids,
        /// What meeting the sidecar did. Reported, never silent (D-056).
        reconciliation: Reconciliation,
    },
    /// The frame could not be loaded. **The source is kept**, so the canvas can
    /// show the failure where the artboard would be and the JSX code panel can
    /// still open it to be fixed in place.
    Failed {
        name: String,
        failure: Failure,
        source: String,
    },
}

impl Frame {
    #[must_use]
    pub const fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded { .. })
    }

    #[must_use]
    pub fn tree(&self) -> Option<&Tree> {
        match self {
            Self::Loaded { tree, .. } => Some(tree),
            Self::Failed { .. } => None,
        }
    }
}

/// Load one frame, reconciling its sidecar.
///
/// `sidecar` is the contents of `frames/<name>.ids.json`, or `None` when there
/// is not one yet — which is not an error, it is a new file.
#[must_use]
pub fn load_frame(name: &str, source: &str, sidecar: Option<&str>) -> Frame {
    match parse_frame(source, name) {
        Ok(tree) => {
            let mut ids = sidecar.map_or_else(Ids::new, Ids::from_json);
            let reconciliation = ids.reconcile(&tree);
            Frame::Loaded {
                tree,
                ids,
                reconciliation,
            }
        }
        Err(failure) => Frame::Failed {
            name: name.to_string(),
            failure,
            source: source.to_string(),
        },
    }
}

/// Load a whole document's frames.
///
/// One broken frame never stops the others — that is the isolation guarantee,
/// and it is why this returns a `Vec<Frame>` rather than a `Result`.
#[must_use]
pub fn load_document(frames: &[(&str, &str, Option<&str>)]) -> Vec<Frame> {
    frames
        .iter()
        .map(|(name, source, sidecar)| load_frame(name, source, *sidecar))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    const GOOD: &str = "export default function Home() { return (<div className=\"flex\" />); }";
    const BROKEN: &str = "export default function Broken() { return (<div>{a + b}</div>); }";
    // A component must be named for its file, so a third frame needs its own
    // source rather than `GOOD` under another name.
    const SETTINGS: &str = "export default function Settings() { return (<section />); }";

    #[test]
    fn a_frame_loads_and_gets_identities() {
        let frame = load_frame("Home", GOOD, None);
        let Frame::Loaded {
            ids,
            reconciliation,
            ..
        } = &frame
        else {
            panic!("should load");
        };
        assert_eq!(ids.len(), 1);
        assert_eq!(reconciliation.minted, 1);
        assert!(reconciliation.is_clean(), "a new file is not a desync");
    }

    /// The guarantee: one bad frame does not cost you the document.
    #[test]
    fn one_broken_frame_does_not_block_the_others() {
        let frames = load_document(&[
            ("Home", GOOD, None),
            ("Broken", BROKEN, None),
            ("Settings", SETTINGS, None),
        ]);
        assert_eq!(frames.len(), 3);
        assert!(frames[0].is_loaded());
        assert!(!frames[1].is_loaded());
        assert!(frames[2].is_loaded(), "the frame after the failure opened");
    }

    /// A file we could not parse is a file we keep, intact, so it can be fixed
    /// in the tool rather than in another application.
    #[test]
    fn a_failed_frame_keeps_its_source_and_says_why() {
        let Frame::Failed {
            failure, source, ..
        } = load_frame("Broken", BROKEN, None)
        else {
            panic!("should fail");
        };
        assert_eq!(source, BROKEN, "the bytes are untouched");
        assert!(failure.line >= 1 && failure.column >= 1, "and locatable");
        assert!(failure.to_string().contains("E-JSX-005"));
    }

    /// Not a test of behaviour but of the API's shape: there is no way to
    /// serialise a frame that failed, because `print_frame` needs a `Tree` and a
    /// failure does not produce one.
    #[test]
    fn a_failed_frame_offers_no_tree_to_print() {
        let frame = load_frame("Broken", BROKEN, None);
        assert!(frame.tree().is_none());
    }

    #[test]
    fn a_reused_sidecar_keeps_identities_across_a_load() {
        let first = load_frame("Home", GOOD, None);
        let Frame::Loaded { ids, .. } = &first else {
            panic!("should load")
        };
        let json = ids.to_json();
        let root = ids.get("root");

        let second = load_frame("Home", GOOD, Some(&json));
        let Frame::Loaded {
            ids,
            reconciliation,
            ..
        } = &second
        else {
            panic!("should load")
        };
        assert_eq!(reconciliation.kept, 1, "the id was reused");
        assert_eq!(ids.get("root"), root);
    }
}
