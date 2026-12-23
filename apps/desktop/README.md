# apps/desktop

The native binary. macOS at v1; Windows and Linux at v1.1 (D-026).

## What this is

A **thin shell** over [`crates/client`](../../crates/client/): an entry point, a global
allocator, and the native window. Everything else lives in crates.

It also hosts **local MCP** — stdio and localhost HTTP — against the in-memory document.
The tool surface is [`crates/mcp`](../../crates/mcp/), the same crate `apps/api` serves
remotely. There is no second implementation (D-020, D-027).

## Rules

- No app logic here. If you are reaching for state, it belongs in `crates/client`.
- Platform differences go through [`crates/platform`](../../crates/platform/), never
  inline `#[cfg]` scattered through the shell. Windows and Linux are a rollout step rather
  than a port **only** while that holds.
- The three platform-specific areas are the updater, window management, and native menus
  and shortcuts. Anything else differing per platform is a smell.

## Not here

Tauri, Electron, or any webview (D-025). A webview makes "native rendering, no browser,
no GC" false, which is the product thesis rather than a preference.
