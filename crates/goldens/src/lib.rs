//! Rendering the exact path offscreen, and comparing it with a real browser.
//!
//! **Why this exists.** `crates/canvas` had no test directory at all, against
//! an `AGENTS.md` rule requiring golden images pixel-diffed against real
//! Chrome. The cost of not having it is already recorded: the shader de-gammaed
//! every fill for a week, so `#2563EB` reached the screen as `#0420D5`, with
//! passing tests and a human-reviewed screenshot of that exact canvas. The
//! reviewer saw blue rounded rectangles, which is what they expected.
//!
//! A pixel diff against the browser is the reference that review cannot be:
//! *"a screenshot with nothing known-good in it is evidence that something is
//! there and no evidence that it is right."*
//!
//! **Why a crate rather than `crates/canvas/tests/`** — see `Cargo.toml`.
//! Briefly: building a pipeline needs `rune::gpu::register_wgsl_compiler()`,
//! and `crates/canvas` may not depend on `rune` (D-006).

pub mod cases;
pub mod chrome;
pub mod image;
pub mod offscreen;
pub mod scene;
pub mod test_image;
pub mod typo;
