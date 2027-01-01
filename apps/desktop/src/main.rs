//! The native editor shell. macOS at v1; Windows and Linux at v1.1 (D-026).
//!
//! A thin shell: entry point, allocator, native window, and the screen gallery
//! that renders what is designed in the Paper file. Everything it draws comes
//! from `crates/ui`; everything it will eventually *do* belongs in `client`.
//!
//! The screens are static renders; the point is to see them, in both themes.

#![forbid(unsafe_code)]

mod align;
mod api;
mod assets;
mod auth;
mod brand;
mod breakpoint;
mod canvas_host;
#[path = "canvas_view.rs"]
mod canvas_view;
mod chrome_scene;
mod comments;
mod context_menu;
mod document;
mod document_scene;
mod edit;
mod effects;
mod export;
mod field_edit;
mod frame;
mod glyph_scene;
mod gradient;
mod guides;
mod hit;
mod home;
mod image_decode;
mod images;
mod input;
mod inspector;
mod keys;
mod layers;
mod layout_grid;
mod listing;
mod live;
mod live_scenes;
mod manage;
mod mcp;
mod mcp_workspace;
mod menu_bar;
mod menus;
mod optimistic;
mod pages;
mod palette;
mod picker;
mod picker_custom;
mod position;
mod presence;
mod rail;
mod rotate;
mod scenes;
mod screens;
mod search;
mod select;
mod session;
mod settings;
mod shadow_scene;
mod share;
mod shell_view;
mod signin;
mod snap;
mod splash;
mod stacking;
mod svg_paste;
mod svg_raster;
mod team;
mod text_editing;
mod theme;
mod theme_panel;
mod toast;
mod tokens;
mod tools;
mod typography;

pub(crate) use frame::spawn;
pub(crate) use input::{navigate, on_key};
pub(crate) use rail::{RailTab, Section};
pub(crate) use session::Place;

use rune::{App, AppSpec};
use sync::NativeSocket;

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
    /// The local asset cache and its upload queue (0045). `default` gets a
    /// store with no directory, so no test writes into the real cache;
    /// `serving` points it at the machine's own.
    assets: assets::Assets,
    /// The edit count the asset scan last ran at. `u64::MAX` forces the
    /// first frame of a live editor to scan.
    assets_scanned: u64,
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
    flights: Vec<optimistic::Flight>,
    /// The project the dashboard is filtered to, if any.
    project: Option<String>,
    /// Which of the product's two surfaces is showing (D-086).
    place: Place,
    /// D-36: the interaction state the canvas previews.
    preview: doc::resolve::Preview,
    /// What is being typed into the focused inspector field, when a number
    /// is mid-entry. `None` is the resting state the nudge keys live in.
    /// Beside it, whether D-29's padding diamond is open by hand: it also
    /// opens itself whenever the four sides differ.
    field_entry: Option<String>,
    padding_unlinked: bool,
    corners_unlinked: bool,
    /// D-32: which Selection colours row is chosen, with its replace row up.
    colour_row: Option<usize>,
    /// The picker's Custom tab state: hue, saturation, value, alpha in
    /// 0..=1, which tab is up, and whether the eyedropper is armed.
    picker_hsva: [f32; 4],
    picker_tab: u8,
    eyedropper: bool,
    /// D-29b: whether the stroke's per-side popover is held open by hand.
    stroke_unlinked: bool,
    /// D-31: which shadow family's part editor is open (false outer,
    /// true inner).
    effect_open: Option<crate::effects::Effect>,
    /// D-31: whether the gradient editor is open under its fill entry.
    gradient_open: bool,
    /// 0045: whether the image fill's editor is open under its entry,
    /// `gradient_open`'s shape exactly.
    image_open: bool,
    /// 0045: the node whose `prop:alt` the Alt text field holds, and the
    /// field itself. The field is the truth while it is mounted; the sync
    /// writes it into the document every frame it moves, like D-18's text.
    alt_node: Option<crdt::NodeId>,
    alt_field: rune::TextEdit,
    /// D-18: whether the Typography section's "Case, decoration, OpenType"
    /// drill-in is open.
    type_details: bool,
    /// D-18: the text node being edited in place, and the field that edits
    /// it. The field is the truth while editing; the sync writes it into
    /// the document every frame it moves.
    text_editing: Option<crdt::NodeId>,
    text_field: rune::TextEdit,
    /// Whether the overlay had a rect last frame: the canvas measurement
    /// lands after the first view build, and the poll flips this to force
    /// the rebuild that places the editor.
    text_overlay_placed: bool,
    /// D-54: whether the command palette is up, and what is typed in it.
    palette_open: bool,
    palette_field: rune::TextEdit,
    /// The lit row's flattened index, and the query it was lit under:
    /// typing re-arms the first match.
    palette_index: usize,
    palette_last_query: String,
    /// D-55: whether quick insert is up. Shares the palette's field.
    insert_open: bool,
    /// D-56: whether the export dialog is up.
    export_open: bool,
    /// D-49/D-50: the sidebar, the file's comments, the fetch and the write
    /// in flight, the open thread's root, the composer's target and text,
    /// and the sidebar's filter.
    comments_open: bool,
    comments: Vec<api::CommentRow>,
    comments_rx: Option<std::sync::mpsc::Receiver<Result<Vec<api::CommentRow>, api::ApiError>>>,
    comment_writes: Vec<std::sync::mpsc::Receiver<Result<api::CommentRow, api::ApiError>>>,
    open_thread: Option<String>,
    /// `Some(node)` while a new thread is being written: the node's id as a
    /// string, or `None` inside for a file-level comment.
    composing: Option<Option<String>>,
    comment_field: rune::TextEdit,
    comment_filter: comments::Filter,
    /// D-59: the toasts currently up, oldest first.
    toasts: Vec<toast::Toast>,
    /// The sync label last frame, for the edges that raise a toast.
    last_sync: &'static str,
    /// D-51: the share modal, the mint in flight, and the minted link.
    share_open: bool,
    share_rx: Option<std::sync::mpsc::Receiver<Result<api::ShareLink, api::ApiError>>>,
    share_link: Option<api::ShareLink>,
    /// D-52: a settings change in flight, and the expiry the person chose
    /// (a label, because the server stores an instant and the person chose
    /// a duration).
    share_patch_rx: Option<std::sync::mpsc::Receiver<Result<share::Patch, api::ApiError>>>,
    share_expiry: Option<&'static str>,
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
    /// D-60: what is typed in the sheet's search field.
    shortcuts_field: rune::TextEdit,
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
    /// What the colour picker is choosing for, when it is open.
    picker: Option<picker::Target>,
    /// The picker's hex field.
    picker_hex: rune::TextEdit,
    /// The colours this session has chosen, newest first.
    ///
    /// **The session's, not the document's.** A recents list is a property of
    /// the person working, the way it is in every tool that has one: writing
    /// it into the file would put one designer's last eight choices into
    /// everybody else's picker and into the commit.
    recent_colours: Vec<String>,
    /// What was last copied, as values rather than ids.
    clipboard: Vec<layers::Clipped>,
    /// A paste is owed a system-clipboard read. Set where no `Tx` exists
    /// (the chord table, the context menu's pick) and taken by
    /// `svg_paste::flush_paste` on the next seam that has one.
    /// What the pointer is doing, between press and release.
    drag: Option<edit::Drag>,
    /// Which of the rail's three panels is showing.
    rail_tab: RailTab,
    /// D-37: the inspector's Code tab is showing instead of Inspect.
    inspector_code: bool,
    /// What the components library's search field holds.
    component_filter: rune::TextEdit,
    /// The export scale the inspector's Export section has chosen (D-34).
    export_scale: u8,
    /// D-56: frames unticked in the dialog, the suffix choice, and where
    /// exports land once a folder has been chosen.
    export_excluded: std::collections::HashSet<crdt::NodeId>,
    export_suffix: bool,
    export_dest: Option<std::path::PathBuf>,
    /// What the last export did, shown in the status strip.
    export_status: Option<String>,
    /// Whether the in-file search field is shown (D-28). `⌘F` opens it.
    find_open: bool,
    /// What it holds. Text present = results replace the Design panel.
    find_field: rune::TextEdit,
    /// The term the results were last built for, so the frame poll can
    /// notice the field changed: Rune owns the field and has no change hook,
    /// the same shape as the dashboard's `searched`.
    find_searched: String,
    /// Whether the search spans every page or only the one being shown.
    find_all_pages: bool,
    /// Which theme variable's editor is open (D-27).
    token_open: Option<(doc::theme::Namespace, String)>,
    /// The open variable's name and value fields.
    token_name: rune::TextEdit,
    token_value: rune::TextEdit,
    /// Which page the rail and the canvas are showing (D-100).
    ///
    /// An id rather than an index: a collaborator reordering the pages must
    /// not move which one this shell is looking at.
    page: Option<crdt::NodeId>,
    /// The layer being renamed in place, if one is.
    ///
    /// **In place, not in a dialog.** The row is the only place a layer's name
    /// is written, so a rename that opened a dialog happened somewhere other
    /// than where the name is, and left the person checking afterwards that it
    /// had landed on the right layer.
    renaming: Option<crdt::NodeId>,
    /// What the inline rename field holds.
    rename_field: rune::TextEdit,
    /// The edges the resize in progress has snapped to, in document space.
    ///
    /// A gesture's state, cleared when the drag ends: a guide left on screen
    /// after the mouse came up is a line the person cannot get rid of.
    guides: (Option<f32>, Option<f32>),
    /// Where the press that started the drag was, in slot points.
    ///
    /// Rune's drag deltas are totals from the press, so a move needs the point
    /// they are totals from. Read from the drag event rather than from the
    /// last pointer move, which can be stale: see [`State::begin_drag`].
    drag_start: (f32, f32),
    /// Which canvas tool is in force.
    tool: crate::tools::Tool,
    /// Which primitive the Shape tool draws, from the caret menu (0045).
    shape: crate::tools::ShapeKind,
    /// The glyph atlas the canvas draws text from.
    ///
    /// **A `RefCell`, because it is a cache.** `build_scene` takes `&self` by
    /// the trait's shape and is the only thing that knows which glyphs a
    /// document needs; the compositor is the only thing that can upload them.
    /// Interior mutability is what lets one cache serve both without the
    /// renderer owning the document's typography.
    atlas: core::cell::RefCell<typeset::atlas::Atlas>,
    /// Layers folded in the tree, by node.
    collapsed: std::collections::HashSet<crdt::NodeId>,
    /// Rail sections folded by their chevron.
    folded: std::collections::HashSet<Section>,
    /// Whether the left rail is showing. The header's control hides it, which
    /// is what that control has always promised and until now did not do.
    rail_open: bool,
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
    /// A paste the chord table resolved and could not carry out itself:
    /// `chords` has no `Tx`, and reading the OS clipboard needs one (0045).
    /// `on_key` settles it in the same keystroke.
    paste_wanted: bool,
    /// Whether frames' layout grid overlays draw (`⌃G`). A viewport flag,
    /// never document state: the grids themselves are `prop:layout-grid`.
    grids_shown: bool,
    /// Whether the pixel grid draws at high zoom (`⌘'`).
    pixel_grid: bool,
    /// Which Layout grid row's part editor is open in the inspector.
    grid_open: Option<usize>,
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
            assets: assets::Assets::at(None),
            assets_scanned: u64::MAX,
            file: None,
            workspace: api::Workspace::default(),
            server: api::Workspace::default(),
            pending: Vec::new(),
            seq: 0,
            snapshots: 0,
            flights: Vec::new(),
            project: None,
            place: Place::Editor,
            preview: doc::resolve::Preview::default(),
            palette_open: false,
            palette_field: rune::TextEdit::default(),
            field_entry: None,
            palette_index: 0,
            palette_last_query: String::new(),
            insert_open: false,
            export_open: false,
            comments_open: false,
            comments: Vec::new(),
            comments_rx: None,
            comment_writes: Vec::new(),
            open_thread: None,
            composing: None,
            comment_field: rune::TextEdit::default(),
            comment_filter: comments::Filter::Open,
            toasts: Vec::new(),
            last_sync: "synced",
            share_open: false,
            share_rx: None,
            share_link: None,
            share_patch_rx: None,
            share_expiry: None,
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
            shortcuts_field: rune::TextEdit::default(),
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
            shelf: manage::Shelf::Recents,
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
            picker: None,
            drag_start: (0.0, 0.0),
            padding_unlinked: false,
            corners_unlinked: false,
            colour_row: None,
            picker_hsva: [0.0, 0.0, 1.0, 1.0],
            picker_tab: 0,
            eyedropper: false,
            stroke_unlinked: false,
            effect_open: None,
            gradient_open: false,
            image_open: false,
            alt_node: None,
            alt_field: rune::TextEdit::default(),
            type_details: false,
            text_editing: None,
            text_field: rune::TextEdit::default(),
            text_overlay_placed: false,
            guides: (None, None),
            rail_tab: RailTab::Design,
            inspector_code: false,
            component_filter: rune::TextEdit::default(),
            export_scale: 1,
            export_excluded: std::collections::HashSet::new(),
            export_suffix: true,
            export_dest: None,
            export_status: None,
            find_open: false,
            find_field: rune::TextEdit::default(),
            find_searched: String::new(),
            find_all_pages: true,
            token_open: None,
            token_name: rune::TextEdit::default(),
            token_value: rune::TextEdit::default(),
            page: None,
            renaming: None,
            rename_field: rune::TextEdit::default(),
            picker_hex: rune::TextEdit::default(),
            recent_colours: Vec::new(),
            clipboard: Vec::new(),
            drag: None,
            tool: crate::tools::Tool::default(),
            shape: crate::tools::ShapeKind::default(),
            atlas: core::cell::RefCell::new(typeset::atlas::Atlas::new()),
            collapsed: std::collections::HashSet::new(),
            folded: std::collections::HashSet::new(),
            rail_open: true,
            canvas_slot: (936.0, 834.0),
            pointer: None,
            // Figma's defaults: grids show (each is opt-in per frame), and
            // the pixel grid appears the moment the zoom can resolve it.
            grids_shown: true,
            pixel_grid: true,
            grid_open: None,
            paste_wanted: false,
        }
    }
}

impl State {
    pub(crate) const fn active(&self) -> doc::Active {
        doc::Active {
            dark: self.mode_dark,
            // Base here, always: each top-level frame is its own viewport,
            // so the breakpoint in force is derived per frame from its width
            // during the solve (D-35), never set globally.
            breakpoint: doc::resolve::Breakpoint::Base,
            // The interaction preview is canvas-wide, like the mode (D-36).
            state: self.preview,
        }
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
        state.assets = assets::Assets::new();
        // The one process that is a person launching the app is the one process
        // that plays the launch animation.
        state.splash_on = true;
        state
    }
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

fn main() {
    // `App::new(..).compositor(..)` rather than `rune::run(..)`: the compositor is
    // how our own GPU draw gets into Rune's pass, and `rune::run` has no seam for
    // one. Everything else about the spec is unchanged.
    let app = App::new(AppSpec::<State> {
        min_size: Some(shell_view::FLOOR),
        scenes: scenes::SCENES,
        on_key: Some(on_key),
        setup: Some(frame::setup),
        poll: Some(frame::poll),
        // Exactly the size every artboard is drawn at, so a capture of any
        // screen can be laid straight over the artboard it came from.
        ..AppSpec::new(
            "Fresh",
            (shell_view::STAGE_W, shell_view::STAGE_H),
            State::serving,
            shell_view::view,
        )
    })
    .compositor(canvas_host::CanvasCompositor::new());
    // **The menu bar, on the builder.** `AppHandle::set_menu` is for a running
    // app and quietly left the stock macOS menus in place when called before
    // `run`; `menu_item` is the path that installs, which is only visible by
    // opening the Edit menu and finding Cut, Copy and Paste where Duplicate
    // and Group should have been.
    let app = menu_bar::items()
        .into_iter()
        .fold(app, rune::App::menu_item);
    app.run();
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "manage_tests.rs"]
mod manage_tests;

#[cfg(test)]
#[path = "scene_tests.rs"]
mod scene_tests;

#[cfg(test)]
#[path = "optimistic_tests.rs"]
mod optimistic_tests;
