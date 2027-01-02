//! The browser editor shell: Rune compiled to `wasm32`, painting one
//! `<canvas data-rune-canvas>`.
//!
//! The counterpart of `apps/desktop` — **same `client`, different host.** This
//! is a build artifact, not a service: `apps/site` serves the bundle it
//! produces.
//!
//! # Neither shell may fork the other
//!
//! Behaviour in one and not the other is a prop, never a second copy. So
//! nothing here draws a layer row or decides what the tree contains: the view
//! model is [`client::tree::rows`] and the components are `ui::control`'s, both
//! of which the desktop uses for the same screen.
//!
//! What the two shells cannot share yet is the **editor screen itself**, which
//! lives in `apps/desktop/src/screens/` — a binary, so it cannot be imported.
//! Moving it into a library is `apps/desktop`'s call to make, and until then
//! this shell renders the document from the shared parts rather than copying
//! the screen. See the crate README.
//!
//! # The GPU path
//!
//! Rune grades its web GPU path experimental and **a single build already falls
//! back to `CpuPainter` when WebGPU is unavailable** — the retired WebGL2
//! renderer means there is no second variant to build (D-025). The editor
//! degrades rather than breaks, and nothing here has to choose.

#![forbid(unsafe_code)]

mod document;
mod peers;
mod present;
mod present_view;
mod view;

use rune::AppSpec;

/// The shell's state: one document, live.
///
/// The `Editor` is the document (selection, history and command validation
/// attached) and `sync::Link` owns the queue and the socket without a document
/// of its own. Two documents in one app is a divergence a user finds for you.
#[derive(Debug)]
pub struct State {
    pub live: client::Live<Wire>,
    pub presentation: Option<present::Presentation>,
}

/// The transport this build uses.
///
/// A browser gets a real socket. A native build — which exists so the state
/// machine is testable with `cargo test` rather than only in a browser — gets
/// the in-process `Loopback`, the same `Transport` the offline suite uses.
///
/// The machine around it is `client::Live`, shared with `apps/desktop`: the
/// two shells may not fork, and reconnection with a backoff is exactly the
/// kind of behaviour that diverges when they do (D-086).
#[cfg(target_arch = "wasm32")]
pub type Wire = sync::SocketTransport;
#[cfg(not(target_arch = "wasm32"))]
pub type Wire = sync::Loopback;

impl Default for State {
    fn default() -> Self {
        let mut state = Self {
            live: client::Live::new(document::seeded(), wire(), room()),
            presentation: None,
        };
        state.live.set_name(name());
        state.live.connect();
        state
    }
}

/// What this editor calls itself.
///
/// **From the URL, because identity does not exist yet.** `apps/auth` is
/// written and has never run against real infrastructure
/// (`0028-auth-deployment`, blocked four rounds), so there is no signed-in
/// person to take a name from. `?name=Mira` is the honest stand-in: it is
/// obviously provisional, it costs nothing to replace with a real identity,
/// and it lets two tabs be told apart in a screenshot.
///
/// The colour is **not** taken from here. A client that chose its own colour
/// could collide with a peer; the colour comes from the actor the room
/// assigned, which every editor already agrees on.
#[cfg(target_arch = "wasm32")]
fn name() -> String {
    query("name").unwrap_or_else(|| "Editor".to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn name() -> String {
    "Editor".to_string()
}

/// One query parameter from the page's URL.
#[cfg(target_arch = "wasm32")]
fn query(key: &str) -> Option<String> {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .and_then(|q| {
            web_sys::UrlSearchParams::new_with_str(&q)
                .ok()
                .and_then(|p| p.get(key))
        })
}

/// Where the room is.
///
/// `?room=` so two tabs can be pointed at the same development room, or at
/// different ones to watch them *not* converge — which is the control that
/// makes the convergence meaningful.
#[cfg(target_arch = "wasm32")]
fn room() -> String {
    query("room").unwrap_or_else(|| "ws://127.0.0.1:8810".to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn room() -> String {
    "loopback".to_string()
}

#[cfg(target_arch = "wasm32")]
fn wire() -> Wire {
    let url = room();
    // A socket that will not open is the offline state, not a crash: the editor
    // works, edits queue, and the status strip says so.
    Wire::open(&url).unwrap_or_else(|e| {
        web_sys::console::warn_1(&format!("fresh: cannot open {url}: {e}").into());
        Wire::open("ws://127.0.0.1:0").unwrap_or_else(|_| unreachable!("a closed socket"))
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn wire() -> Wire {
    Wire::default()
}

/// Rune's waker as the plain callback `crates/sync` takes.
///
/// `crates/sync` must not depend on a UI framework — it compiles to a Worker
/// as well as a browser — so it takes an `Rc<dyn Fn()>` and this is the one
/// place that knows both types.
#[cfg(target_arch = "wasm32")]
fn alloc_wake(waker: rune::Waker) -> sync::Wake {
    std::rc::Rc::new(move || waker())
}

/// How often the shell looks at its socket.
///
/// **A backstop, not the mechanism.** The socket wakes the host the moment a
/// message lands (see `setup`), so this exists for the work that is not
/// message-driven: expiring a peer who went silent, and retrying a dropped
/// connection. Both are time, not traffic.
///
/// 33ms, not 16: the drain is cheap but a frame is not, and nobody can see the
/// difference between a collaborator's edit arriving in 16ms and in 33ms. It is
/// a ceiling rather than a delay — a tick with nothing to do returns false and
/// the frame is dropped before it paints.
const TICK: core::time::Duration = core::time::Duration::from_millis(33);

fn on_key(s: &mut State, k: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    if let Some(handled) = present::on_key(s, k) {
        return handled;
    }
    view::on_key(s, k, tx)
}

/// The browser entry point.
///
/// `rune::run` is the same call `apps/desktop` makes. That is the point: the
/// host differs, the app does not.
#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    rune::run(AppSpec::<State> {
        on_key: Some(on_key),
        // **The socket wakes the host.** Rune hands `setup` a waker for
        // exactly this: data arriving somewhere that is not a frame. Without
        // it the editor drains its socket only when something *else* causes a
        // frame, so a tab nobody touches never sees a peer move — which was
        // true of this shell until a three-tab run showed it.
        #[cfg(target_arch = "wasm32")]
        setup: Some(|s: &mut State, waker: rune::Waker| {
            s.live.transport_mut().on_message(alloc_wake(waker));
        }),
        // The socket delivers on the browser's event loop, not on ours, so the
        // callback fills a buffer and this is where it is drained. Returning
        // true asks for a redraw, which is how a remote edit appears in a tab
        // nobody is touching.
        //
        // **The wake is what keeps the poll running.** Without it the shell
        // sleeps until local input, and a document that only updates when you
        // touch it is not a collaborative one. `TICK` is therefore the worst
        // case a remote edit waits, and the work it pays for is a `Vec` swap
        // and a clock comparison.
        poll: Some(|s: &mut State, now: f64, tx: &mut rune::Tx| {
            tx.wake_after(TICK);
            s.live.tick(now) > 0
        }),
        ..AppSpec::new("Fresh", (1200.0, 760.0), State::default, view::view)
    });
}
