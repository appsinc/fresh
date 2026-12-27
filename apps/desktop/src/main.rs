//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window, and the screen gallery
//! that renders what is designed in the Paper file. Everything it draws comes
//! from `crates/ui`; everything it will eventually *do* belongs in `client`.
//!
//! The screens are static renders. Making them work is `0013-screen-gallery`'s
//! successor — right now the point is to see them, in both themes, natively.

#![forbid(unsafe_code)]

mod api;
mod auth;
mod brand;
mod canvas_host;
mod document;
mod home;
mod inspector;
mod live;
mod mcp;
mod scenes;
mod screens;
mod signin;
mod splash;
mod theme;

use rune::{App, AppSpec, Cx, El, Key, KeyEvent, Tx, col, row, text};
use sync::NativeSocket;
use ui::c;
use ui::control::{body_style, label_style};
use ui::tokens::{Palette, space};

/// One headless capture: a scene name and the state it puts the app in.
type Scene = (&'static str, fn(&mut State));

/// Where the person is, once they are signed in (D-086).
///
/// **Sign-in lands in `Editor`, not in `Dashboard`.** A design tool whose first
/// screen is file management has asked for admin before showing anything; the
/// dashboard is a destination, reachable from the editor, rather than the gate
/// every launch passes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    /// The canvas, on the file that was opened.
    Editor,
    /// D-06: the workspace, its projects and its files.
    Dashboard,
}

/// The shell's state.
///
/// Most of it still exists to browse the 64 static screens. `editor` is the
/// part that is not a gallery: a real document, owned by `crates/client`, that
/// the live screen renders and the keyboard edits.
struct State {
    /// What appearance was asked for. `System` follows macOS.
    theme: theme::Theme,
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
    /// The launch animation, and whether this process plays one.
    ///
    /// **Off in `default`, on in [`State::serving`]** — the same seam the local
    /// MCP transports use, and for the same reason. `default` is what 45 tests
    /// and all 128 gallery scenes construct, and a constructor that started an
    /// animation as a side effect would put a half-drawn logo in front of every
    /// one of them. Playing a splash is something the *application* does.
    splash_on: bool,
    splash: splash::Splash,
    /// The live editor, and whether the shell is showing it.
    ///
    /// `live` sits beside `canvas` rather than inside the screen table for the
    /// same reason: the 64 screens are `fn(Palette) -> El` static renders, and
    /// this one is a function of state that changes under the keyboard.
    live: bool,
    /// The document, and the link it is edited over.
    ///
    /// **One `Live`, whether or not there is a server.** A launch with no
    /// account holds `NativeSocket::offline` and edits locally; opening a file
    /// replaces the transport with a socket to that document's Durable Object.
    /// The editor above it does not know the difference, which is what
    /// local-first means in code rather than in a sentence.
    doc: client::Live<NativeSocket>,
    /// Who we are talking to, once there is a token to talk with.
    api: Option<api::Api>,
    /// The file that is open, when one is.
    file: Option<api::FileRow>,
    /// What the dashboard draws. Empty until it has been fetched.
    workspace: api::Workspace,
    /// The project the dashboard is filtered to, if any.
    project: Option<String>,
    /// Which of the product's two surfaces is showing (D-086).
    place: Place,
    /// The landing, and the dashboard fetch, in flight.
    landing_rx: Option<std::sync::mpsc::Receiver<Result<api::Landing, api::ApiError>>>,
    workspace_rx: Option<std::sync::mpsc::Receiver<Result<api::Workspace, api::ApiError>>>,
    /// What to tell the person when the API would not answer.
    trouble: Option<String>,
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
            theme: theme::Theme::System,
            screen: 0,
            live: false,
            auth: signin::SignIn::default(),
            auth_rx: None,
            waker: None,
            auth_auto: true,
            // D-01 is what somebody who downloaded the app sees first. The
            // gallery is still a keypress away for us (D-079).
            signin: true,
            splash_on: false,
            splash: splash::Splash::default(),
            // Seeded rather than empty: an editor opening on a blank document
            // would make the live screen prove nothing, and the seed is the
            // artboard's own layer tree.
            // Offline until a file is opened: the same state as a dropped
            // network, handled by the same queue.
            doc: client::Live::new(editor, NativeSocket::offline(), "offline"),
            api: None,
            file: None,
            workspace: api::Workspace::default(),
            project: None,
            place: Place::Editor,
            landing_rx: None,
            workspace_rx: None,
            trouble: None,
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
        self.api = None;
        self.file = None;
        self.workspace = api::Workspace::default();
        self.trouble = None;
        self.signin = true;
        // Back to a local document. The socket goes with the session: a room
        // still being read by an editor nobody is signed into would be a token
        // outliving its sign-out.
        let (editor, seed) = document::seeded_with_ops();
        self.agent.reset(&seed);
        self.doc = client::Live::new(editor, NativeSocket::offline(), "offline");
    }

    /// Signed in. Ask where to land, and what the dashboard will need.
    ///
    /// Two requests rather than one: the landing is what the person is waiting
    /// for and the workspace is what they will want *next*, so the file opens
    /// without waiting on a list it does not need.
    fn signed_in(&mut self, session: &auth::Session) {
        let api = api::Api::new(session.access_token.clone());
        self.trouble = None;
        self.landing_rx = Some(spawn(self.waker.clone(), {
            let api = api.clone();
            move || api.start()
        }));
        self.workspace_rx = Some(spawn(self.waker.clone(), {
            let api = api.clone();
            move || api.workspace()
        }));
        self.api = Some(api);
    }

    /// Ask again for what the dashboard draws.
    ///
    /// Called after opening, because a file that was just created is not in
    /// the list that was fetched before it existed — and a dashboard missing
    /// the file you are looking at is the kind of wrong that costs trust in
    /// everything else on the screen.
    fn refresh(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        self.workspace_rx = Some(spawn(self.waker.clone(), move || api.workspace()));
    }

    /// Make a file and open it.
    ///
    /// The server names it (D-086), so this sends no name — and it lands in
    /// whichever project the dashboard is showing, because that is where the
    /// person is looking.
    fn new_file(&mut self) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let project = self.project.clone();
        self.landing_rx = Some(spawn(self.waker.clone(), move || {
            api.create_file(project.as_deref())
                .map(|file| api::Landing {
                    file,
                    created: true,
                })
        }));
    }

    /// Open a file: a socket to its Durable Object, and an empty document for
    /// the room to fill.
    ///
    /// **Empty, not seeded.** What is in the file is whatever the room says is
    /// in it; opening on a local fixture would show the person a document that
    /// is about to be replaced, and for one frame they would be looking at
    /// somebody else's artwork.
    fn open(&mut self, file: api::FileRow) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let url = api.document_url(&file.id);
        let mut socket = NativeSocket::connect(&url, Some(api.token()));
        // Without this the room's messages sit in the inbox until something
        // else causes a frame — a document that updates only when you touch it
        // (`handoff.md`), which reads as a broken network and is not one.
        if let Some(waker) = self.waker.clone() {
            socket.on_message(std::sync::Arc::new(move || waker()));
        }

        // The room assigns the actor; `LOCAL_ACTOR` is what an optimistic
        // local edit carries until it does (D-062).
        let mut doc = client::Live::new(client::Editor::new(sync::LOCAL_ACTOR), socket, url);
        doc.set_name(
            self.workspace
                .me
                .name
                .clone()
                .unwrap_or_else(|| "Editor".to_owned()),
        );
        doc.connect();

        // The agent sees the document the designer opened, and nothing of the
        // one they left.
        self.agent.reset(&[]);
        self.doc = doc;
        self.file = Some(file);
        self.refresh();
        self.signin = false;
        self.live = true;
        self.place = Place::Editor;
        self.edits += 1;
    }

    /// The editor with its local MCP transports running.
    ///
    /// The constructor `main` passes to Rune. Separate from `default` so that
    /// starting a listener is something the application does, not something
    /// constructing the state does — which keeps the sockets out of every test
    /// without a `cfg!(test)` anywhere near the production path.
    fn serving() -> Self {
        let mut state = Self::default();
        mcp::serve(&state.agent);
        // The one process that is a person launching the app is the one process
        // that plays the launch animation.
        state.splash_on = true;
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

    fn build_scene(&self, dark: bool) -> canvas::Scene {
        if self.live {
            // The palette is the *editor's*, which is why it is read here and
            // not inside `document`: the artwork's colours come from the
            // document and only its edge comes from the chrome.
            let line = ui::tokens::Palette::new(dark).line_strong;
            document::scene(
                &self.doc.editor,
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

fn view(s: &State, cx: &mut Cx<State>) -> El {
    // **The OS preference is read here, every frame, rather than cached.**
    // macOS can change appearance while the window is open; a value copied
    // into state at launch is right once and then quietly wrong.
    let dark = s.theme.is_dark(cx.system_dark());
    let p = Palette::new(dark);

    // In front of everything, including the gate: the splash is what covers the
    // launch work that decides whether the gate is even needed.
    if s.splash_on && !s.splash.done() {
        return splash::view(&s.splash, &s.auth, p, dark);
    }
    if s.signin {
        return signin::view(s, p);
    }
    if s.canvas {
        return canvas_view(&p);
    }
    if matches!(s.place, Place::Dashboard) {
        return home::view(s, p);
    }
    if s.live {
        return live::live_view(s, p, dark);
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
            text(s.theme.caption(dark))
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
pub(crate) fn show_canvas(s: &mut State) {
    s.canvas = true;
}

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
                s.theme = s.theme.next();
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

    // The way between the product's two surfaces (D-086). Before the live
    // branch below, so it works from the editor as well as from the gallery —
    // and only when signed in, because a dashboard with no workspace behind it
    // is an empty screen pretending to be a product.
    if s.api.is_some()
        && let Key::Text(ch) = key
        && ch.eq_ignore_ascii_case("d")
    {
        home::toggle(s);
        return Handled::Commit;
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
        Key::Text(c) if c.eq_ignore_ascii_case("t") => s.theme = s.theme.next(),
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
        s.doc.incorporate(&agent_ops);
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
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    use std::sync::mpsc::TryRecvError;

    // The splash first, because it is the only thing on screen while it runs
    // and it has to keep drawing whether or not the auth thread has anything
    // to say.
    let animating = splash::poll(s, now, tx);

    // The document, every frame: a message that arrived on the socket thread
    // is only in the document once this runs, and a reconnect only happens
    // because a tick noticed the socket had gone.
    let mut changed = s.doc.tick(now) > 0;
    if changed {
        // A collaborator's op is an edit to the same document an agent reads
        // over local MCP, so the mount hears about it too (D-020).
        let arrived = s.doc.drain_arrived();
        s.agent.record(&arrived);
        s.edits += 1;
    }
    changed |= landing(s);
    changed |= workspace(s);

    let Some(rx) = s.auth_rx.as_ref() else {
        return animating || changed;
    };
    match rx.try_recv() {
        Ok(Ok(session)) => {
            s.signed_in(&session);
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
        Err(TryRecvError::Empty) => animating || changed,
        Err(TryRecvError::Disconnected) => {
            s.auth = signin::SignIn::Failed("Sign-in stopped unexpectedly.".to_owned());
            s.auth_rx = None;
            true
        }
    }
}

/// Collect the landing, and open what it names (D-086).
fn landing(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.landing_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(landing)) => {
            s.landing_rx = None;
            s.open(landing.file);
            true
        }
        Ok(Err(e)) => {
            // **Local-first: this is not a wall.** The editor stays on the
            // local document and says what went wrong, rather than leaving
            // somebody looking at a sign-in screen that has already succeeded.
            s.landing_rx = None;
            s.trouble = Some(e.to_string());
            s.signin = false;
            s.live = true;
            true
        }
        Err(TryRecvError::Empty) => false,
        Err(TryRecvError::Disconnected) => {
            s.landing_rx = None;
            s.trouble = Some("Opening your file stopped unexpectedly.".to_owned());
            true
        }
    }
}

/// Collect what the dashboard draws.
fn workspace(s: &mut State) -> bool {
    use std::sync::mpsc::TryRecvError;

    let Some(rx) = s.workspace_rx.as_ref() else {
        return false;
    };
    match rx.try_recv() {
        Ok(Ok(workspace)) => {
            // The editor announces the person by name once there is one.
            if let Some(name) = workspace.me.name.clone() {
                s.doc.set_name(name);
            }
            s.workspace = workspace;
            s.workspace_rx = None;
            true
        }
        // A dashboard nobody has asked for yet: worth a line in the log and
        // not worth a screen. The landing above is the one being waited on.
        Ok(Err(_)) | Err(TryRecvError::Disconnected) => {
            s.workspace_rx = None;
            false
        }
        Err(TryRecvError::Empty) => false,
    }
}

fn main() {
    // `App::new(..).compositor(..)` rather than `rune::run(..)`: the compositor is
    // how our own GPU draw gets into Rune's pass, and `rune::run` has no seam for
    // one. Everything else about the spec is unchanged.
    App::new(AppSpec::<State> {
        scenes: scenes::SCENES,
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
#[path = "shell_tests.rs"]
mod tests;
