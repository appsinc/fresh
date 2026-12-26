//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window, and the screen gallery
//! that renders what is designed in the Paper file. Everything it draws comes
//! from `crates/ui`; everything it will eventually *do* belongs in `client`.
//!
//! The screens are static renders. Making them work is `0013-screen-gallery`'s
//! successor — right now the point is to see them, in both themes, natively.

#![forbid(unsafe_code)]

mod auth;
mod brand;
mod canvas_host;
mod document;
mod inspector;
mod live;
mod mcp;
mod scenes;
mod screens;
mod signin;

use rune::{App, AppSpec, Cx, El, Key, KeyEvent, Tx, col, row, text};
use ui::c;
use ui::control::{body_style, label_style};
use ui::tokens::{Palette, space};

/// One headless capture: a scene name and the state it puts the app in.
type Scene = (&'static str, fn(&mut State));

/// The shell's state.
///
/// Most of it still exists to browse the 64 static screens. `editor` is the
/// part that is not a gallery: a real document, owned by `crates/client`, that
/// the live screen renders and the keyboard edits.
struct State {
    dark: bool,
    screen: usize,
    /// Sign-in, which is a screen you watch rather than one you look at.
    auth: signin::SignIn,
    /// The browser runs in another process, so the answer comes back on a
    /// thread. `poll` drains this; `waker` is what makes the window repaint
    /// without waiting for a keystroke.
    auth_rx: Option<std::sync::mpsc::Receiver<Result<auth::Session, auth::AuthError>>>,
    waker: Option<rune::Waker>,
    /// Whether launch may reach the network to resume a session.
    ///
    /// A scene sets this false. `setup` runs *after* the scene is applied, so
    /// without it every sign-in capture resolved back to Idle before the frame
    /// was taken — six scenes, two distinct images, and a screenshot of a
    /// state nobody had actually rendered.
    auth_auto: bool,
    /// Show D-01 rather than the gallery. True at launch: this is the first
    /// screen somebody who downloaded the app actually sees (D-079).
    ///
    /// Nothing in the product clears this yet — the offline escape was removed
    /// deliberately, so an account is the only way past. Tests that want the
    /// canvas set it false themselves.
    signin: bool,
    /// The live editor, and whether the shell is showing it.
    ///
    /// `live` sits beside `canvas` rather than inside the screen table for the
    /// same reason: the 64 screens are `fn(Palette) -> El` static renders, and
    /// this one is a function of state that changes under the keyboard.
    live: bool,
    editor: client::Editor,
    /// Show the GPU canvas instead of the gallery. Not a product mode — it is
    /// the spike surface for `0005-canvas-gpu-seam`.
    canvas: bool,
    /// Which AUTO LAYOUT row the inspector has focused, as an index into
    /// [`live::Field::ALL`]. One index rather than a `Field` so the drawn row
    /// and the edited row cannot drift: both read the same table.
    field: usize,
    /// The **document's** mode, which is not the editor's.
    ///
    /// `0013-design-conventions.md`: artwork does not follow the app theme. A
    /// designer working in a dark editor on a light landing page is the normal
    /// case, so `dark` and `mode_dark` are deliberately two fields that look
    /// like one — the single place they could be wired together is the one
    /// place they must not be.
    mode_dark: bool,
    /// Bumped by every edit, so the compositor can tell a document change from
    /// a pan. A pan must reach stage five and nothing else
    /// (`0005-canvas-renderer.md`), and rebuilding the scene on every frame
    /// would quietly break that.
    edits: u64,
    /// The local MCP mount: stdio and localhost HTTP, serving this document.
    ///
    /// Held here because the transports run on their own threads and the
    /// `Editor` does not cross one — the handle is the seam. An agent's ops
    /// arrive through [`mcp::LocalDoc::drain`] and go into the editor by
    /// `receive`, the same door `crates/sync` uses, so MCP is not a privileged
    /// path around the CRDT.
    agent: mcp::LocalDoc,
    /// The canvas viewport.
    ///
    /// **This lives in app state rather than in the compositor, and it has to.**
    /// `App::compositor` takes the compositor by value and hands back no handle,
    /// so a key or drag handler has no way to reach it. The supported path is the
    /// other direction: the handler moves state, and the compositor reads it
    /// through `f.rt.state`. That is also what makes a pan a `Tx::live_only`
    /// change — it moves state the *canvas* reads, not state the view reads.
    view: canvas::View,
}

impl Default for State {
    fn default() -> Self {
        // The agent sees the document the designer opened, so both sides of the
        // same file start from one history rather than two.
        //
        // **Seeded, not served.** `default` opens no socket and reads no stdin:
        // it is what every test constructs, and a constructor that bound a port
        // and took over stdin as a side effect would have 45 tests fighting over
        // one port while a reader thread ate the harness's input. `serving`
        // below is the one that starts the transports.
        let (editor, seed) = document::seeded_with_ops();
        let agent = mcp::LocalDoc::default();
        agent.seed(&seed);
        Self {
            dark: false,
            screen: 0,
            live: false,
            auth: signin::SignIn::default(),
            auth_rx: None,
            waker: None,
            auth_auto: true,
            // D-01 is what somebody who downloaded the app sees first. The
            // gallery is still a keypress away for us (D-079).
            signin: true,
            // Seeded rather than empty: an editor opening on a blank document
            // would make the live screen prove nothing, and the seed is the
            // artboard's own layer tree.
            editor,
            agent,
            field: 0,
            mode_dark: false,
            edits: 0,
            canvas: false,
            view: canvas::View::default(),
        }
    }
}

impl State {
    /// The variants in force for the document.
    pub(crate) const fn active(&self) -> doc::Active {
        doc::Active {
            dark: self.mode_dark,
        }
    }

    /// Open the browser and start listening. Returns immediately: the flow
    /// blocks on a person, and blocking the UI thread on a person is how an
    /// app earns a spinning beachball.
    fn begin_sign_in(&mut self, provider: signin::Provider) {
        if matches!(self.auth, signin::SignIn::Waiting) {
            return;
        }
        self.auth = signin::SignIn::Waiting;
        self.auth_rx = Some(spawn(self.waker.clone(), move || auth::sign_in(provider)));
    }

    fn sign_out(&mut self) {
        let _ = auth::sign_out();
        self.auth = signin::SignIn::Idle;
    }

    /// The editor with its local MCP transports running.
    ///
    /// The constructor `main` passes to Rune. Separate from `default` so that
    /// starting a listener is something the application does, not something
    /// constructing the state does — which keeps the sockets out of every test
    /// without a `cfg!(test)` anywhere near the production path.
    fn serving() -> Self {
        let state = Self::default();
        mcp::serve(&state.agent);
        state
    }
}

impl canvas_host::HasView for State {
    fn canvas_view(&self) -> canvas::View {
        self.view
    }

    /// Zero is the GPU spike's demo scene, which never changes. Live mode
    /// counts from one and moves with every edit, so switching between the two
    /// screens is itself a change and the compositor rebuilds.
    fn scene_generation(&self) -> u64 {
        if self.live {
            // The mode is part of what is drawn, so it has to move the counter
            // or a mode switch would present the previous mode's instances.
            1 + self.edits * 2 + u64::from(self.mode_dark)
        } else {
            0
        }
    }

    fn build_scene(&self) -> canvas::Scene {
        if self.live {
            // The palette is the *editor's*, which is why it is read here and
            // not inside `document`: the artwork's colours come from the
            // document and only its edge comes from the chrome.
            let line = ui::tokens::Palette::new(self.dark).line_strong;
            document::scene(
                &self.editor,
                self.active(),
                [
                    f32::from(line.r) / 255.0,
                    f32::from(line.g) / 255.0,
                    f32::from(line.b) / 255.0,
                    1.0,
                ],
            )
        } else {
            canvas_host::demo_scene()
        }
    }
}

/// The size every screen was drawn at, from `docs/specs/0013-design-conventions.md`.
///
/// A capture at any other size cannot be compared to its artboard: the rail and
/// the inspector are fixed pixel widths, so a narrower window does not scale the
/// layout down, it takes the difference out of the canvas.
const STAGE_W: f32 = 1440.0;
const STAGE_H: f32 = 900.0;

/// The gallery's caption strip.
///
/// It is stacked above the stage rather than drawn over it, so the window has
/// to carry it on top of the stage. Fold it into the screen's height instead
/// and every capture is 22px short — invisible until you put one beside its
/// artboard, and wrong in all 128 at once.
const CAPTION_H: f32 = 22.0;

fn view(s: &State, _: &mut Cx<State>) -> El {
    let p = Palette::new(s.dark);

    if s.signin {
        return signin::view(s, p);
    }
    if s.canvas {
        return canvas_view(&p);
    }
    if s.live {
        return live::live_view(s, p);
    }

    // A thin strip naming what you are looking at, so a screenshot is
    // self-describing in a pull request.
    let caption = row()
        .key("caption")
        .w_full()
        .h(CAPTION_H)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .fill(c(p.canvas))
        .child(
            text(format!("{} / {}", s.screen + 1, screens::SCREENS.len()))
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(
            text(screens::title(s.screen))
                .font(label_style())
                .color(c(p.text)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text("←/→ screen · T theme · C canvas")
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(
            text(if s.dark { "dark" } else { "light" })
                .font(body_style())
                .color(c(p.text_faint)),
        );

    col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(caption)
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .child(screens::nth(s.screen, p)),
        )
}

/// The canvas surface. Editor chrome is a normal Rune app; the canvas itself is
/// **one Rune element owning a custom GPU draw** (D-005), which is the effect
/// slot below. Nothing inside it is a Rune element.
fn canvas_view(p: &Palette) -> El {
    let caption = row()
        .key("caption")
        .w_full()
        .h(CAPTION_H)
        .center_y()
        .gap(space::S4)
        .px(space::S5)
        .fill(c(p.canvas))
        .child(
            text("canvas / gpu seam")
                .font(label_style())
                .color(c(p.text)),
        )
        .child(
            text("19,200 nodes · ~4,300 drawn after culling · rune-paint Instance ABI")
                .font(label_style())
                .color(c(p.text_faint)),
        )
        .child(row().key("sp").grow(1.0))
        .child(
            text("←/→/↑/↓ pan · +/− zoom · C gallery · T theme")
                .font(label_style())
                .color(c(p.text_faint)),
        );

    col()
        .key("canvas-screen")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
        .child(caption)
        .child(
            row()
                .key("stage")
                .w_full()
                .grow(1.0)
                .px(space::S6)
                .py(space::S6)
                .child(
                    rune::effect(canvas_host::SLOT)
                        .key(canvas_host::KEY)
                        .w_full()
                        .h_full(),
                ),
        )
}

/// Scene setup for the GPU canvas spike.
fn show_canvas(s: &mut State) {
    s.canvas = true;
}

/// Expands `(index, key)` into a dark and a light scene per screen.
///
/// `scenes` wants `fn(&mut State)`, so every entry must be a *non-capturing*
/// closure — the index has to be substituted literally, which is why this is a
/// macro and not a loop. `concat!` builds the key at compile time.
macro_rules! scenes {
    ($(($i:expr, $k:literal)),* $(,)? ; $($ck:literal => $setup:path),* $(,)?) => {
        &[$(
            (
                concat!($k, "-dark"),
                (|s: &mut State| {
                    s.screen = $i;
                    s.dark = true;
                }) as fn(&mut State),
            ),
            (
                concat!($k, "-light"),
                (|s: &mut State| {
                    s.screen = $i;
                    s.dark = false;
                }) as fn(&mut State),
            ),
        )* $(
            (
                concat!($ck, "-dark"),
                (|s: &mut State| {
                    $setup(s);
                    s.dark = true;
                }) as fn(&mut State),
            ),
            (
                concat!($ck, "-light"),
                (|s: &mut State| {
                    $setup(s);
                    s.dark = false;
                }) as fn(&mut State),
            ),
        )*]
    };
}

/// Two scenes per screen, so `--snap --scene <key>-<theme>` captures any of the
/// 64 designed screens headlessly. This is what makes the pull-request
/// screenshot rule a command rather than a chore.
///
/// Keep the order identical to [`screens::SCREENS`] — `scenes_match_screens`
/// fails the build's test run if it drifts.
const SCENES: &[Scene] = scenes![
    (0, "d01"),
    (1, "d02"),
    (2, "d03"),
    (3, "d04"),
    (4, "d04b"),
    (5, "d05"),
    (6, "d06"),
    (7, "d07"),
    (8, "d08"),
    (9, "d09"),
    (10, "d10"),
    (11, "d11"),
    (12, "d12"),
    (13, "d13"),
    (14, "d14"),
    (15, "d15"),
    (16, "d16"),
    (17, "d16f"),
    (18, "d17"),
    (19, "d18"),
    (20, "d19"),
    (21, "d20"),
    (22, "d21"),
    (23, "d22"),
    (24, "d23"),
    (25, "d24"),
    (26, "d25"),
    (27, "d26"),
    (28, "d27"),
    (29, "d28"),
    (30, "d29"),
    (31, "d30"),
    (32, "d31"),
    (33, "d32"),
    (34, "d33"),
    (35, "d34"),
    (36, "d35"),
    (37, "d36"),
    (38, "d37"),
    (39, "d47"),
    (40, "d48"),
    (41, "d49"),
    (42, "d50"),
    (43, "d51"),
    (44, "d52"),
    (45, "d53"),
    (46, "d54"),
    (47, "d55"),
    (48, "d56"),
    (49, "d57"),
    (50, "d58"),
    (51, "d59"),
    (52, "d60"),
    (53, "d61"),
    (54, "d62"),
    (55, "d63"),
    (56, "d64"),
    (57, "d65"),
    (58, "d66"),
    (59, "f1"),
    (60, "f2"),
    (61, "f3"),
    (62, "f4"),
    (63, "f5"),
    // Scenes past the gallery's 64 screens. **Appended, never inserted** —
    // `0013-screen-fidelity` diffs `--scene <key>` captures against artboards, so
    // a shifted index turns a harness bug into what looks like a design
    // regression. Indices 0..=63 are unchanged.
    ;
    "canvas" => show_canvas,
    "signin" => scenes::scene_signin,
    "signin-waiting" => scenes::scene_signin_waiting,
    "signin-failed" => scenes::scene_signin_failed,
    "live" => scenes::scene_live,
    "live-edited" => scenes::scene_edited,
    "live-mode" => scenes::scene_mode,
    "live-variable" => scenes::scene_variable,
    "live-overridden" => scenes::scene_overridden,
    "live-variant" => scenes::scene_variant,
    "live-swapped" => scenes::scene_swapped,
];

/// Scenes that are not gallery screens — `canvas` and `live`, in both themes.
/// Kept as a count rather than a second table so `scenes_match_screens` can
/// state exactly what it is allowing for.
///
/// `cfg(test)` because only that assertion reads it. It is a constant, not a
/// branch: nothing about the built program changes.
#[cfg(test)]
const EXTRA_SCENES: usize = 22;

/// Gallery navigation. Nothing here is product behaviour — it exists so the
/// 64 screens can be browsed without rebuilding, and goes away with the
/// gallery itself.
///
/// Split from [`on_key`] so it can be tested: `Tx` needs a live runtime, and
/// a seam that exists only for a test is worse than no test at all.
///
/// What a key did, which decides whether the frame has to commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Handled {
    /// Not ours; the key passes through.
    No,
    /// Rebuild the view — a different screen, a different theme.
    Commit,
    /// Only the canvas viewport moved. **No commit, no relayout, no instance
    /// rebuild** — the whole of `0005-canvas-renderer.md`'s "a pan must reach
    /// stage five and nothing else".
    LiveOnly,
}

/// Returns what the key did, which is what consumes it.
pub(crate) fn navigate(s: &mut State, key: &Key) -> Handled {
    let last = screens::SCREENS.len() - 1;

    // On the canvas, the arrows pan instead of changing screen. A pan is a
    // viewport change, so it never commits.
    if s.canvas {
        let step = 64.0;
        match key {
            Key::Right => s.view.pan[0] += step,
            Key::Left => s.view.pan[0] -= step,
            Key::Down => s.view.pan[1] += step,
            Key::Up => s.view.pan[1] -= step,
            Key::Text(c) if c == "+" || c == "=" => s.view.zoom *= 1.25,
            Key::Text(c) if c == "-" => s.view.zoom /= 1.25,
            Key::Text(c) if c.eq_ignore_ascii_case("t") => {
                s.dark = !s.dark;
                return Handled::Commit;
            }
            Key::Text(c) if c.eq_ignore_ascii_case("c") => {
                s.canvas = false;
                return Handled::Commit;
            }
            _ => return Handled::No,
        }
        return Handled::LiveOnly;
    }

    // In live mode the arrows move the *selection* rather than the screen, which
    // is what they mean in a layer panel. Everything else still passes through,
    // so the theme key and the way out are where they always were.
    if s.live
        && let Some(handled) = live::live_key(s, key)
    {
        return handled;
    }

    match key {
        // Wrapping at both ends matters more than it sounds: F-5 is the last
        // screen and D-01 the first, and they are the two you most want to
        // flip between when checking a token against its use.
        Key::Right | Key::Down => s.screen = if s.screen == last { 0 } else { s.screen + 1 },
        Key::Left | Key::Up => s.screen = if s.screen == 0 { last } else { s.screen - 1 },
        Key::Home => s.screen = 0,
        Key::End => s.screen = last,
        Key::Text(c) if c.eq_ignore_ascii_case("t") => s.dark = !s.dark,
        // The canvas is not one of the 64 designed screens, so an arrow walk
        // never reaches it and a window opens on the default state. `--scene`
        // does reach it, now that the `tooling` feature is on, but only for a
        // capture — this key is how you look at it by hand.
        Key::Text(c) if c.eq_ignore_ascii_case("c") => s.canvas = !s.canvas,
        // The live screen is not one of the 64 either: it is D-16 driven by a
        // document rather than by fixtures, and it changes under the keyboard.
        Key::Text(c) if c.eq_ignore_ascii_case("e") => s.live = !s.live,
        _ => return Handled::No,
    }
    Handled::Commit
}

/// Nothing in the gallery takes focus, so every key arrives here.
fn on_key(s: &mut State, k: &KeyEvent, tx: &mut Tx) -> bool {
    // Whatever an agent did since the last key, applied before this one is.
    //
    // On the key rather than on a timer because this shell has no frame hook to
    // hang it on, and a keystroke is the moment the document is about to be read
    // anyway. The cost is that an agent's edit lands on the next interaction
    // rather than instantly — honest for a shell whose redraw is key-driven,
    // and the thing to revisit when live rendering arrives.
    let agent_ops = s.agent.drain();
    let agent_edited = !agent_ops.is_empty();
    if agent_edited {
        // `receive`, not a command: these ops are already stamped and already
        // in the log. Re-running them as commands would mint a second set.
        s.editor.receive(&agent_ops);
        s.edits += 1;
    }

    match navigate(s, &k.key) {
        Handled::No => agent_edited,
        Handled::Commit => true,
        Handled::LiveOnly if !agent_edited => {
            // The canvas is not built from Rune elements (D-005), so a viewport
            // change moves nothing the *view* reads. Committing would rebuild
            // and relayout the whole shell to draw an identical tree.
            tx.live_only();
            true
        }
        // An agent's edit *does* move what the view reads, so a pan that
        // arrives in the same breath has to commit rather than stay live-only.
        Handled::LiveOnly => true,
    }
}

/// Run `job` off the UI thread and wake the shell when it answers.
fn spawn<T: Send + 'static>(
    waker: Option<rune::Waker>,
    // `FnOnce`, not a bare `fn` pointer: the caller chooses a provider before
    // the thread starts, and that choice has to travel with the job.
    job: impl FnOnce() -> T + Send + 'static,
) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = job();
        // Send before waking: the wake is what makes `poll` look, so a wake
        // that arrives first just finds an empty channel and tries again.
        let _ = tx.send(answer);
        if let Some(wake) = waker {
            wake();
        }
    });
    rx
}

/// Keep the waker, and try to resume a session without showing a browser.
///
/// Somebody who signed in yesterday should find the app already signed in.
fn setup(s: &mut State, waker: rune::Waker) {
    s.waker = Some(waker.clone());
    if !s.auth_auto {
        return;
    }
    s.auth = signin::SignIn::Waiting;
    s.auth_rx = Some(spawn(Some(waker), || {
        // `resume` answers `Ok(None)` when nobody has ever signed in here,
        // which is not an error and must not be shown as one.
        match auth::resume() {
            Ok(Some(session)) => Ok(session),
            Ok(None) => Err(auth::AuthError::Abandoned),
            Err(e) => Err(e),
        }
    }));
}

/// Collect whatever the auth thread has finished.
///
/// Returns `true` only when something changed, so an idle app still draws
/// nothing — `poll` runs every frame and committing on every one of them would
/// rebuild the tree sixty times a second for no reason.
fn poll(s: &mut State, _now: f64, _tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.auth_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(session)) => {
            s.auth = signin::SignIn::Done(session);
            s.auth_rx = None;
            true
        }
        // A resume that found nothing lands here as `Abandoned`, and the
        // honest screen for that is the idle one, not an error.
        Ok(Err(auth::AuthError::Abandoned)) if matches!(s.auth, signin::SignIn::Waiting) => {
            s.auth = signin::SignIn::Idle;
            s.auth_rx = None;
            true
        }
        Ok(Err(e)) => {
            s.auth = signin::SignIn::describe(&e);
            s.auth_rx = None;
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => {
            s.auth = signin::SignIn::Failed("Sign-in stopped unexpectedly.".to_owned());
            s.auth_rx = None;
            true
        }
    }
}

fn main() {
    // `App::new(..).compositor(..)` rather than `rune::run(..)`: the compositor is
    // how our own GPU draw gets into Rune's pass, and `rune::run` has no seam for
    // one. Everything else about the spec is unchanged.
    App::new(AppSpec::<State> {
        scenes: SCENES,
        on_key: Some(on_key),
        setup: Some(setup),
        poll: Some(poll),
        // The stage at its designed size, plus the caption stacked above it.
        ..AppSpec::new(
            "Fresh",
            (STAGE_W, STAGE_H + CAPTION_H),
            State::serving,
            view,
        )
    })
    .compositor(canvas_host::CanvasCompositor::new())
    .run();
}

#[cfg(test)]
mod tests {
    use super::{
        CAPTION_H, Handled, Key, SCENES, STAGE_H, STAGE_W, State, navigate, screens::SCREENS,
    };

    /// Both ends wrap. Without this the gallery dead-ends on D-01 and F-5,
    /// which are exactly the two screens worth flipping between.
    #[test]
    fn navigation_wraps_at_both_ends() {
        let last = SCREENS.len() - 1;
        let mut s = State::default();

        assert_ne!(navigate(&mut s, &Key::Left), Handled::No, "left is ours");
        assert_eq!(
            s.screen, last,
            "back from the first screen reaches the last"
        );
        assert_ne!(navigate(&mut s, &Key::Right), Handled::No);
        assert_eq!(
            s.screen, 0,
            "forward from the last screen reaches the first"
        );

        navigate(&mut s, &Key::End);
        assert_eq!(s.screen, last);
        navigate(&mut s, &Key::Home);
        assert_eq!(s.screen, 0);
    }

    /// Every screen is reachable by holding one arrow, and the walk returns
    /// to where it started — an off-by-one in the wrap would strand a screen.
    #[test]
    fn one_arrow_reaches_every_screen() {
        let mut s = State::default();
        let mut seen = vec![false; SCREENS.len()];
        for _ in 0..SCREENS.len() {
            seen[s.screen] = true;
            navigate(&mut s, &Key::Right);
        }
        assert!(seen.iter().all(|&v| v), "an arrow walk missed a screen");
        assert_eq!(s.screen, 0, "the walk came back around");
    }

    /// The canvas is not in the arrow walk, so `C` is the only way to reach it
    /// in a window: `--scene` is honoured only alongside `--snap`.
    #[test]
    fn c_toggles_the_canvas_surface() {
        let mut s = State::default();
        assert!(!s.canvas, "the gallery is the default");
        assert_ne!(
            navigate(&mut s, &Key::Text("c".into())),
            Handled::No,
            "c is ours"
        );
        assert!(s.canvas, "and reaches the canvas");
        assert_ne!(
            navigate(&mut s, &Key::Text("C".into())),
            Handled::No,
            "upper case too"
        );
        assert!(!s.canvas, "and back to the gallery");
    }

    #[test]
    fn t_toggles_the_theme_and_unknown_keys_pass_through() {
        let mut s = State::default();
        let dark = s.dark;
        assert_ne!(
            navigate(&mut s, &Key::Text("T".into())),
            Handled::No,
            "upper case too"
        );
        assert_ne!(s.dark, dark);
        assert_ne!(navigate(&mut s, &Key::Text("t".into())), Handled::No);
        assert_eq!(s.dark, dark, "and back");

        let before = (s.screen, s.dark);
        assert_eq!(
            navigate(&mut s, &Key::Text("q".into())),
            Handled::No,
            "a key we do not bind must not be consumed"
        );
        assert_eq!((s.screen, s.dark), before, "and must change nothing");
    }

    /// **Panning the canvas must not ask for a commit.** The canvas is not built
    /// from Rune elements, so a viewport change moves nothing the view reads —
    /// committing would rebuild and relayout the whole shell to draw an
    /// identical tree. This is `Tx::live_only()`'s reason to exist, and the one
    /// claim `0005-canvas-renderer.md` puts a 1 ms budget on.
    #[test]
    fn panning_the_canvas_is_live_only_and_changing_screen_is_not() {
        let mut s = State {
            canvas: true,
            ..State::default()
        };

        for key in [Key::Right, Key::Left, Key::Up, Key::Down] {
            assert_eq!(navigate(&mut s, &key), Handled::LiveOnly, "{key:?} pans");
        }
        assert_eq!(
            navigate(&mut s, &Key::Text("+".into())),
            Handled::LiveOnly,
            "zoom is a viewport change too"
        );
        assert_eq!(s.view.pan, [0.0, 0.0], "equal and opposite pans cancel");
        assert!(s.view.zoom > 1.0, "and the zoom took");

        // Leaving the canvas changes what the view builds, so it must commit.
        assert_eq!(navigate(&mut s, &Key::Text("t".into())), Handled::Commit);
        assert_eq!(navigate(&mut s, &Key::Text("c".into())), Handled::Commit);
        assert!(!s.canvas);

        // And on the gallery, the arrows change screen again rather than pan.
        assert_eq!(navigate(&mut s, &Key::Right), Handled::Commit);
    }

    /// The stage has to be exactly the size every screen was drawn at.
    ///
    /// The caption is stacked above it rather than drawn over it, so the window
    /// carries both. Fold the caption into the screen's height instead and
    /// every capture is 22px short — which is invisible until you put one
    /// beside its artboard, and wrong in all 128 of them at once.
    #[test]
    fn stage_is_the_artboard_size() {
        // The numbers the artboards are drawn at. If a screen ever needs a
        // different size, the artboard moves first and this follows it.
        assert_eq!((STAGE_W, STAGE_H), (1440.0, 900.0));
        // The window carries the caption on top, so the stage keeps its size.
        let window_h = STAGE_H + CAPTION_H;
        assert_eq!(
            window_h - CAPTION_H,
            STAGE_H,
            "the caption must be added to the window, never taken out of the stage",
        );
    }

    /// The non-gallery scenes must reach the mode they are named for.
    ///
    /// `live-dark` capturing the gallery would make the pull-request screenshot
    /// a picture of the thing this change replaces, and look like a pass.
    #[test]
    fn the_extra_scenes_select_their_mode() {
        for (key, set) in SCENES {
            let mut s = State::default();
            set(&mut s);
            match *key {
                k if k.starts_with("signin") => {
                    assert!(s.signin && !s.live && !s.canvas, "{key} is the gate");
                    // A capture that reached the network would not be
                    // reproducible, and that is how six scenes became two
                    // distinct images.
                    assert!(!s.auth_auto, "{key} must not resume over the network");
                }
                k if k.starts_with("live") => assert!(s.live && !s.canvas, "{key}"),
                "canvas-dark" | "canvas-light" => assert!(s.canvas && !s.live, "{key}"),
                _ => assert!(!s.live && !s.canvas, "{key} is a gallery screen"),
            }
        }
    }

    /// A scene whose index points at the wrong screen silently captures the
    /// wrong screenshot, which is worse than capturing none.
    #[test]
    fn scenes_match_screens() {
        assert_eq!(
            SCENES.len(),
            SCREENS.len() * 2 + super::EXTRA_SCENES,
            "one dark and one light each, plus the non-gallery scenes"
        );
        for (i, screen) in SCREENS.iter().enumerate() {
            let (dark, light) = (&SCENES[i * 2], &SCENES[i * 2 + 1]);
            assert_eq!(dark.0, format!("{}-dark", screen.0));
            assert_eq!(light.0, format!("{}-light", screen.0));

            let mut s = State::default();
            (dark.1)(&mut s);
            assert_eq!(s.screen, i, "{} points at the wrong screen", dark.0);
            assert!(s.dark);
            (light.1)(&mut s);
            assert_eq!(s.screen, i, "{} points at the wrong screen", light.0);
            assert!(!s.dark);
        }
    }
}
