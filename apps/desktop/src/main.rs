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
mod document_scene;
mod frame;
mod home;
mod input;
mod inspector;
mod keys;
mod listing;
mod live;
mod manage;
mod mcp;
mod mcp_workspace;
mod menus;
mod optimistic;
mod rail;
mod scenes;
mod screens;
mod session;
mod settings;
mod signin;
mod splash;
mod team;
mod theme;
mod tools;

pub(crate) use input::{navigate, on_key};

use rune::{App, AppSpec, Cx, El, col, row};
use sync::NativeSocket;
use ui::c;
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
    /// D-61: the account, reached from the rail.
    Settings,
    /// D-14: members and seats, reached from the rail's invite card.
    Invite,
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
    /// **What is drawn**: the snapshot with our unconfirmed changes laid over
    /// it. Derived — assign `server` or `pending` and call `refold`, never
    /// this (D-093).
    workspace: api::Workspace,
    /// The last thing the API said.
    server: api::Workspace,
    /// What we have done since, oldest first.
    pending: Vec<optimistic::Pending>,
    /// Names the request that will settle the next change.
    seq: u64,
    /// How many server snapshots have landed, for retiring confirmed changes.
    snapshots: u64,
    /// Requests in flight, each carrying the change it will settle.
    ///
    /// A list, not the single slot the old `task_rx` was: an optimistic UI
    /// invites a burst — rename, move, delete, one after another — and a
    /// single slot would drop every answer but the last.
    flights: Vec<Flight>,
    /// The project the dashboard is filtered to, if any.
    project: Option<String>,
    /// Which of the product's two surfaces is showing (D-086).
    place: Place,
    /// The landing, and the dashboard fetch, in flight.
    landing_rx: Option<std::sync::mpsc::Receiver<Result<api::Landing, api::ApiError>>>,
    workspace_rx: Option<std::sync::mpsc::Receiver<Result<api::Workspace, api::ApiError>>>,
    /// What to tell the person when the API would not answer.
    trouble: Option<String>,
    /// The dashboard's own work, in flight (D-088). One channel rather than
    /// one per action — see `manage.rs`.
    task_rx: Option<std::sync::mpsc::Receiver<Result<manage::Task, api::ApiError>>>,
    /// Whether a dashboard action is waiting on the server.
    busy: bool,
    /// Files in the trash, once Archive has been opened.
    archive: Vec<api::FileRow>,
    /// The search term and what it matched. `None` means not searching, which
    /// is a different state from searching and finding nothing.
    found: Option<(String, Vec<api::FileRow>)>,
    /// Every workspace this person belongs to (D-089).
    memberships: Vec<auth::Membership>,
    /// The one overlay that is open, if any.
    menu: Option<manage::Menu>,
    /// Whether the rail still shows the invite card. The artboard gives it a
    /// dismiss, and a card that cannot be put away nags for the life of the
    /// account.
    invite_card: bool,
    /// Who else is in the workspace, for the invite sheet.
    members: Vec<team::Member>,
    /// Which section of Settings is showing.
    settings_tab: settings::Tab,
    /// The keyboard reference, which floats over whatever is behind it.
    shortcuts_open: bool,
    /// The address being typed into the invite field.
    invite_draft: rune::TextEdit,
    /// The role the next invitation carries.
    invite_role: String,
    /// Invitations sent and not yet accepted.
    invitations: Vec<team::Invitation>,
    /// Whether this caller may change the team, from the server.
    ///
    /// **`None` until the server has said.** It used to default to "cannot",
    /// which is indistinguishable on screen from a workspace you really
    /// cannot administer — so a section that had simply not loaded told the
    /// owner they were not allowed to invite anybody.
    team_permission: Option<team::TeamPermission>,
    /// The plan, once Plan & billing has been opened.
    billing: Option<team::Billing>,
    /// The workspace's live channel (D-098).
    ///
    /// **Idle until sign-in**, rather than an `Option` every caller unwraps.
    /// A dashboard with no feed is not broken, it is merely back to the
    /// manual refresh it had before this existed.
    feed: sync::WorkspaceFeed,
    /// The frame clock, in seconds since the app started.
    ///
    /// Parked here by `poll` because a handler has no other way to know what
    /// time it is, and a confirmation that fades needs to know when it
    /// started. Distinct from `now`, which is Unix seconds for the `Edited`
    /// column and far too coarse to animate against.
    clock: f64,
    /// Which copy button was last pressed, and when — see `ui::COPIED_FOR`.
    copied: Option<(String, f64)>,
    /// When the document last went from having work in flight to having none.
    ///
    /// **The acknowledgement, not the edit.** Stamping this when a command is
    /// applied would date the moment the change existed locally, which is the
    /// moment it was least safe; the status bar is there to say when the work
    /// became somebody else's problem to lose.
    saved_at: Option<f64>,
    /// Whether the document had work in flight on the previous frame, which is
    /// the only way to notice the edge where it stops having any.
    was_syncing: bool,
    /// Whether the Agent page is describing a remote agent rather than one
    /// on this Mac. The two need different addresses and different words.
    agent_remote: bool,
    /// Whether local MCP's HTTP transport actually bound its port.
    ///
    /// **Observed, not assumed.** The port can be taken by something else, in
    /// which case stdio still works and HTTP does not — and the Agent page
    /// has to say which, or it sends somebody debugging their harness
    /// instead of their port.
    mcp_http: bool,
    /// Now, in Unix seconds, for the `Edited` column.
    ///
    /// **Stamped when the workspace arrives, not read per frame.** A capture
    /// whose text changes with the clock is a capture that can never be
    /// diffed, and a scene sets this to a fixed value for the same reason.
    now: u64,
    /// Which list the dashboard is showing.
    shelf: manage::Shelf,
    /// Which column the list is ordered by, and which way.
    sort: manage::Sort,
    sort_desc: bool,
    /// Which list shape the dashboard is drawn in — D-07's toggle.
    list: bool,
    /// The file the selection bar is describing, if any.
    ///
    /// An id rather than the row, so a rename or a move cannot leave the bar
    /// describing a file as it was two requests ago.
    selection: Option<String>,
    /// What is being typed, and what will happen when it is.
    prompt: Option<manage::Prompt>,
    /// What the prompt's field holds.
    ///
    /// **Rune's, not ours.** It used to be a `String` this shell appended to
    /// from the key handler, which meant no caret, no selection, no paste and
    /// — because nothing on screen was focusable — no space either: the space
    /// bar went to whatever Rune had focused and pressed it. A `TextEdit` is
    /// the model Rune's own input edits, so all of that is the framework's
    /// problem again.
    prompt_field: rune::TextEdit,
    /// A field to put the keyboard in on the next frame, by element key.
    ///
    /// **Focus is a `Tx` request, not a flag.** Setting `TextEdit::focused`
    /// looked like it should do it and quietly did nothing — the dialog
    /// opened with no caret and swallowed every keystroke. `Tx::focus` is the
    /// documented way, and the only hook with a `Tx` in reach of every caller
    /// of `ask` is the frame poll, so the request is parked here and spent
    /// there.
    focus_field: Option<&'static str>,
    /// What the workspace switcher's own filter holds.
    workspace_filter: rune::TextEdit,
    /// The term the live search last ran for, so [`poll`] can notice the field
    /// changed. Rune edits `field` directly and has no change hook.
    searched: String,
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
    /// Which canvas tool is in force.
    tool: crate::tools::Tool,
    /// The canvas slot's size in points, for fitting a frame to the view.
    ///
    /// Seeded with the slot a 1440 x 900 window gives, and corrected by the
    /// pointer handler, which carries the element's real size. A stale value
    /// only ever makes a fit slightly off, never wrong.
    canvas_slot: (f32, f32),
    /// Where the pointer is inside the canvas slot, in layout points.
    ///
    /// Written by a handler that marks itself `live_only`, so tracking the
    /// mouse does not rebuild the element tree sixty times a second.
    pointer: Option<(f32, f32)>,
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
            server: api::Workspace::default(),
            pending: Vec::new(),
            seq: 0,
            snapshots: 0,
            flights: Vec::new(),
            project: None,
            place: Place::Editor,
            landing_rx: None,
            workspace_rx: None,
            trouble: None,
            saved_at: None,
            was_syncing: false,
            task_rx: None,
            busy: false,
            archive: Vec::new(),
            found: None,
            memberships: Vec::new(),
            menu: None,
            invite_card: true,
            members: Vec::new(),
            settings_tab: settings::Tab::default(),
            shortcuts_open: false,
            invite_draft: rune::TextEdit::default(),
            invite_role: "member".to_owned(),
            invitations: Vec::new(),
            team_permission: None,
            billing: None,
            feed: sync::WorkspaceFeed::idle(),
            clock: 0.0,
            copied: None,
            agent_remote: false,
            mcp_http: false,
            now: 0,
            shelf: manage::Shelf::Files,
            sort: manage::Sort::Edited,
            sort_desc: true,
            list: false,
            selection: None,
            prompt: None,
            prompt_field: rune::TextEdit::default(),
            focus_field: None,
            workspace_filter: rune::TextEdit::default(),
            searched: String::new(),
            agent,
            field: 0,
            mode_dark: false,
            edits: 0,
            canvas: false,
            view: canvas::View::default(),
            tool: crate::tools::Tool::default(),
            canvas_slot: (936.0, 834.0),
            pointer: None,
        }
    }
}

impl State {
    /// The variants in force for the document.
    /// Select whatever is under the pointer on the canvas.
    ///
    /// **The pointer position comes from the last move, not from the press.**
    /// Rune's press handler carries no coordinates, and a click is always
    /// preceded by a move over the same element, so the two agree. A press with
    /// no move before it (a synthetic one in a test) selects nothing rather
    /// than selecting whatever was last hovered, which is why the field is
    /// cleared when the pointer leaves.
    /// Choose a tool. Refuses the ones that do not work yet.
    ///
    /// Refusing in one place rather than at each call site is what keeps the
    /// toolbar, the keyboard and any future command palette agreeing about
    /// which tools are real.
    pub(crate) fn choose_tool(&mut self, tool: crate::tools::Tool) {
        if tool.available() {
            self.tool = tool;
        }
    }

    /// What a press on the canvas does, which is whatever the tool says.
    pub(crate) fn press_canvas(&mut self) {
        if self.tool.inserts() {
            self.insert_here();
        } else {
            self.select_at_pointer();
        }
    }

    /// Create the first frame, at one of D-21's sizes.
    ///
    /// A size rather than a drag, because the empty state is reached before
    /// anybody has drawn anything and a drag on a blank canvas has no
    /// reference to size against.
    pub(crate) fn insert_frame(&mut self, w: f32, h: f32) {
        // **A new file has no `@theme`, so it has no colours.** Every `bg-*`
        // resolves through the document's own variables, and a frame created
        // before the theme exists came out `000000` at 0% -- an invisible
        // rectangle you can select and cannot see. The first frame brings the
        // document's defaults with it.
        if client::theme::of(&self.doc.editor).tokens().is_empty() {
            if let Ok(applied) = self
                .doc
                .run(client::theme::create(crate::document::NEW_FILE_TOKENS))
            {
                self.agent.record(&applied.ops);
            }
        }
        let parent = crate::document::page(&self.doc.editor).unwrap_or(client::ROOT);
        let props = vec![
            (client::tree::NAME.to_string(), "Frame".to_owned()),
            (client::tree::TAG.to_string(), "div".to_owned()),
            (
                client::layout::CLASS.to_string(),
                // Arbitrary lengths, which `0004-tailwind-subset.md` accepts
                // because a static one is a deterministic lookup (D-022).
                format!(
                    "flex flex-col w-[{}px] h-[{}px] bg-page",
                    w as i64, h as i64
                ),
            ),
        ];
        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            if let Some(node) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            self.agent.record(&applied.ops);
            self.edits += 1;
            self.fit_to(w, h);
        }
    }

    /// Zoom and pan so a `w` x `h` frame sits centred in the canvas slot.
    ///
    /// **Because a 1440-wide frame does not fit a 936-wide slot.** Created at
    /// 100% you see its top-left corner and nothing else, which reads as the
    /// frame having been put somewhere wrong rather than as the viewport being
    /// too small for it.
    fn fit_to(&mut self, w: f32, h: f32) {
        let (sw, sh) = self.canvas_slot;
        let inset = crate::document_scene::INSET;
        // A margin so the frame does not touch the slot's edges, and a cap at
        // 100%: zooming *in* on a small frame is not fitting, it is magnifying.
        let zoom = ((sw - inset * 2.0) / w)
            .min((sh - inset * 2.0) / h)
            .min(1.0);
        let zoom = if zoom.is_finite() && zoom > 0.01 {
            zoom
        } else {
            1.0
        };
        self.view.zoom = zoom;
        // The frame is laid out at `inset` from the page origin, so centring it
        // means panning to where its centre sits minus half the slot.
        self.view.pan = [
            inset + w / 2.0 - sw / (2.0 * zoom),
            inset + h / 2.0 - sh / (2.0 * zoom),
        ];
    }

    /// Insert the current tool's node, and select it.
    ///
    /// **Into the selection when it can hold children, otherwise beside it.**
    /// A new frame dropped at the page root whenever anything was selected
    /// would be technically correct and useless: the thing you had selected is
    /// almost always the thing you meant to add to.
    #[cfg(test)]
    pub(crate) fn insert_here_for_test(&mut self) {
        self.insert_here();
    }

    fn insert_here(&mut self) {
        let Some((name, tag, class)) = self.tool.seed() else {
            return;
        };
        // **An empty document has no page, and that is where every file
        // starts.** This used to return here, which meant the one state every
        // real file opens in was the one state where no tool could create
        // anything: pick Text on a new file, click the canvas, nothing. The
        // root is always there, so a document with nothing in it inserts into
        // it and the result becomes the page.
        let fallback = crate::document::page(&self.doc.editor).unwrap_or(client::ROOT);
        let parent = self
            .doc
            .editor
            .selection()
            .key()
            .filter(|node| {
                // A text layer takes no children, so inserting into one would
                // make a tree the subset cannot serialise.
                client::tree::Kind::from_tag(
                    self.doc
                        .editor
                        .document()
                        .get(*node, client::tree::TAG)
                        .unwrap_or_default(),
                ) == client::tree::Kind::Frame
            })
            .unwrap_or(fallback);
        let mut props = vec![
            (client::tree::NAME.to_string(), name.to_string()),
            (client::tree::TAG.to_string(), tag.to_string()),
            (client::layout::CLASS.to_string(), class.to_string()),
        ];
        if let Some(text) = self.tool.placeholder() {
            props.push((doc::jsx::node::key::TEXT.to_string(), text.to_string()));
        }
        if let Ok(applied) = self.doc.run(client::Command::Insert {
            parent,
            place: client::Place::Last,
            props,
        }) {
            if let Some(node) = applied.ops.iter().find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            }) {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            // Back to Select, like every editor: a tool that stayed armed
            // would put a second frame inside the first on the next click.
            self.tool = crate::tools::Tool::Select;
        }
    }

    pub(crate) fn select_at_pointer(&mut self) {
        let Some((x, y)) = self.pointer else { return };
        // Element-local points to canvas space: undo the zoom, then the pan.
        let canvas_x = x / self.view.zoom + self.view.pan[0];
        let canvas_y = y / self.view.zoom + self.view.pan[1];
        match crate::document_scene::hit(&self.doc.editor, self.active(), canvas_x, canvas_y) {
            Some(node) => {
                self.doc.editor.selection_mut().select(node);
                self.field = 0;
            }
            // Clicking the empty canvas clears the selection, which is what
            // every editor does and what makes D-15 reachable by mouse.
            None => self.doc.editor.selection_mut().clear(),
        }
    }

    /// Select the nth row of the layers tree.
    ///
    /// By index rather than by [`crdt::NodeId`] because the panel is drawn
    /// from `tree::rows` and the handler has to close over something `'static`
    /// and because the index is what the row *is*, so a click cannot select
    /// a node that is not on screen.
    pub(crate) fn select_nth(&mut self, index: usize) {
        let rows = client::tree::rows(&self.doc.editor);
        if let Some(row) = rows.get(index) {
            self.doc.editor.selection_mut().select(row.node);
            // The inspector's focused field belongs to the old selection; a
            // new node has its own rows and keeping the index would land the
            // caret on whatever happened to sit at that position.
            self.field = 0;
        }
    }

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

    /// The editor with its local MCP transports running.
    ///
    /// The constructor `main` passes to Rune. Separate from `default` so that
    /// starting a listener is something the application does, not something
    /// constructing the state does — which keeps the sockets out of every test
    /// without a `cfg!(test)` anywhere near the production path.
    fn serving() -> Self {
        let mut state = Self::default();
        state.mcp_http = mcp::serve(&state.agent);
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
            document_scene::scene(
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

/// The smallest window we let a person make.
///
/// **Derived, not chosen.** The height is the tab bar plus the rail's docked
/// foot (`container::RAIL_DOCK` — the invite card, the account row and the
/// footer link) plus room for the search field and a nav row or two above it.
/// Below this the account block — the only way to reach Settings or sign out
/// — would have to be clipped, and `chrome::rail_docked` exists precisely so
/// that cannot happen quietly. The width is the rail plus enough content
/// column to show a file row with its date.
const FLOOR: (f32, f32) = (
    ui::tokens::container::RAIL + 360.0,
    36.0 + ui::tokens::container::RAIL_DOCK + 140.0,
);

/// The size every screen was drawn at, from `docs/specs/0013-design-conventions.md`.
///
/// A capture at any other size cannot be compared to its artboard: the rail and
/// the inspector are fixed pixel widths, so a narrower window does not scale the
/// layout down, it takes the difference out of the canvas.
const STAGE_W: f32 = 1440.0;
const STAGE_H: f32 = 900.0;

// **There is no caption strip, and the window is exactly the artboard.**
//
// There was one: a 22px line naming the screen, stacked above a 1440 × 900
// stage, which made the window 922 tall. That was correct for the gallery and
// wrong for the product, because the live editor fills its window rather than
// sitting on a stage, so a live capture came out 1440 × 922 and could not be
// laid over a 1440 × 900 artboard without someone doing arithmetic in their
// head and getting it right every time.
//
// What the caption bought was a screenshot that names itself in a pull
// request. The file name already does that. What it cost was the one
// guarantee worth having: that a capture and its artboard are the same
// rectangle.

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
    // Settings and the invite sheet are destinations *inside* the dashboard,
    // reached from its rail and keeping its chrome, so the dashboard draws
    // them. Leaving this as `Dashboard` alone sent both scenes to the gallery,
    // which rendered D-01 and produced two byte-identical captures of a screen
    // nobody had asked for.
    if matches!(s.place, Place::Dashboard | Place::Settings | Place::Invite) {
        return home::view(s, p);
    }
    if s.live {
        return live::live_view(s, p, dark);
    }

    col()
        .key("gallery")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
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
    col()
        .key("canvas-screen")
        .w_full()
        .h_full()
        .fill(c(p.canvas))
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

/// A request in flight, and the optimistic change waiting on it.
pub(crate) struct Flight {
    pub(crate) seq: u64,
    pub(crate) change: optimistic::Change,
    pub(crate) rx: std::sync::mpsc::Receiver<Result<(), api::ApiError>>,
}

/// Run `job` off the UI thread and wake the shell when it answers.
pub(crate) fn spawn<T: Send + 'static>(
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

fn main() {
    // `App::new(..).compositor(..)` rather than `rune::run(..)`: the compositor is
    // how our own GPU draw gets into Rune's pass, and `rune::run` has no seam for
    // one. Everything else about the spec is unchanged.
    App::new(AppSpec::<State> {
        min_size: Some(FLOOR),
        scenes: scenes::SCENES,
        on_key: Some(on_key),
        setup: Some(frame::setup),
        poll: Some(frame::poll),
        // Exactly the size every artboard is drawn at, so a capture of any
        // screen can be laid straight over the artboard it came from.
        ..AppSpec::new("Fresh", (STAGE_W, STAGE_H), State::serving, view)
    })
    .compositor(canvas_host::CanvasCompositor::new())
    .run();
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "manage_tests.rs"]
mod manage_tests;

#[cfg(test)]
#[path = "optimistic_tests.rs"]
mod optimistic_tests;
