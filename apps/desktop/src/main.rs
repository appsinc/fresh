//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window. Everything else is
//! `client`. It also hosts local MCP (stdio + localhost HTTP) against the
//! in-memory document, serving the same `mcp` crate `api` serves remotely.
//!
//! No app logic here. Reaching for state means it belongs in `client`.

fn main() {
    println!("canvas desktop — {:?}", platform::Host::current());
}
