//! The public Worker. One deploy, two hostnames.
//!
//! - The apex serves the `apps/web` wasm bundle. **Host-only** session cookie.
//! - `view.` renders public share pages as plain HTML from `doc`. No cookie.
//!
//! One app because both parse the document with `doc`; separate deploys would
//! let the share renderer drift onto an older parser than the editor — a share
//! link that renders differently from the file.
//!
//! The hostnames are split for cookie isolation, not deployment (D-031): share
//! pages render attacker-controlled content, and serving them from the hostname
//! holding the session cookie would make any renderer injection bug a session
//! theft.
//!
//! Document data comes from `api` over a service binding, never public HTTPS.

#![forbid(unsafe_code)]
