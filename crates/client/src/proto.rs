//! Prototyping navigation graph and presentation session (0048).
//!
//! Reads `prop:interactions` and `prop:fixed` through [`doc::proto`] and
//! [`doc::jsx::unquote`], validates targets against live nodes in a
//! [`crdt::Document`], and drives an interactive presentation state machine
//! with back stack, overlay stack, scrim, outside-click, and Escape handling.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crdt::{Document, NodeId};
use doc::proto::{Action, Interaction, OverlayPos, ProtoError, Transition, Trigger};

use crate::command::Command;
use crate::editor::{Editor, ROOT};
use crate::tree::TAG;

/// Full document property key for prototyping interactions.
pub const INTERACTIONS_KEY: &str = "prop:interactions";
/// Full document property key for fixed presentation pinning.
pub const FIXED_KEY: &str = "prop:fixed";

/// Why a prototyping command or session step was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoRefusal {
    /// An authored interaction failed `doc::proto::validate`.
    InvalidInteraction(ProtoError),
    /// The referenced node does not exist or has been removed.
    NoSuchNode(NodeId),
    /// A `navigate` or `overlay` action targets a missing or removed node.
    DeadTarget { source: NodeId, target: NodeId },
    /// Removal index is outside the node's interaction list.
    IndexOutOfRange { index: usize, len: usize },
}

impl From<ProtoError> for ProtoRefusal {
    fn from(err: ProtoError) -> Self {
        Self::InvalidInteraction(err)
    }
}

impl fmt::Display for ProtoRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInteraction(err) => err.fmt(f),
            Self::NoSuchNode(id) => write!(f, "node {id} does not exist"),
            Self::DeadTarget { source, target } => {
                write!(f, "interaction on node {source} targets dead node {target}")
            }
            Self::IndexOutOfRange { index, len } => {
                write!(f, "interaction index {index} out of range (len {len})")
            }
        }
    }
}

/// One interaction edge extracted from a live node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub source: NodeId,
    pub interaction: Interaction,
    pub target: Option<NodeId>,
    pub target_live: bool,
}

/// Reachable navigation flow rooted at a starting frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub start: NodeId,
    pub edges: Vec<Edge>,
    pub dead_targets: Vec<(NodeId, u64)>,
}

/// Navigation graph extracted from a [`Document`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Graph {
    live_nodes: BTreeSet<NodeId>,
    children: BTreeMap<NodeId, Vec<NodeId>>,
    frame_roots: Vec<NodeId>,
    interactions: BTreeMap<NodeId, Vec<Interaction>>,
    fixed: BTreeSet<NodeId>,
    edges: Vec<Edge>,
    dead_targets: Vec<(NodeId, u64)>,
}

impl Graph {
    /// Extract every live node's prototyping metadata from `doc`.
    #[must_use]
    pub fn from_document(doc: &Document) -> Self {
        let live_nodes: BTreeSet<NodeId> = doc
            .nodes()
            .into_iter()
            .filter(|&n| n != ROOT && !doc.is_removed(n))
            .collect();

        let mut children: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        let insert_kids = |map: &mut BTreeMap<NodeId, Vec<NodeId>>, parent: NodeId| {
            let kids: Vec<NodeId> = doc
                .children(parent)
                .into_iter()
                .filter(|c| live_nodes.contains(c))
                .collect();
            if !kids.is_empty() {
                map.insert(parent, kids);
            }
        };
        insert_kids(&mut children, ROOT);
        for &node in &live_nodes {
            insert_kids(&mut children, node);
        }

        let root_children = children.get(&ROOT).cloned().unwrap_or_default();
        let frame_roots = collect_frame_roots(doc, &root_children, &children);

        let mut interactions = BTreeMap::new();
        let mut fixed = BTreeSet::new();
        let mut edges = Vec::new();
        let mut dead_targets = Vec::new();

        for &node in &live_nodes {
            if doc
                .get(node, FIXED_KEY)
                .is_some_and(|raw| doc::jsx::unquote(raw) == "true")
            {
                fixed.insert(node);
            }
            let Some(raw) = doc.get(node, INTERACTIONS_KEY) else {
                continue;
            };
            let parsed = doc::proto::parse(&doc::jsx::unquote(raw));
            if parsed.is_empty() {
                continue;
            }
            for interaction in &parsed {
                let target = interaction.target();
                let target_live = target.is_none_or(|t| live_nodes.contains(&t));
                if let Some(t) = target
                    && !target_live
                {
                    dead_targets.push((node, t));
                }
                edges.push(Edge {
                    source: node,
                    interaction: interaction.clone(),
                    target,
                    target_live,
                });
            }
            interactions.insert(node, parsed);
        }

        Self {
            live_nodes,
            children,
            frame_roots,
            interactions,
            fixed,
            edges,
            dead_targets,
        }
    }

    /// Whether `node` exists and is not removed in the snapshot.
    #[must_use]
    pub fn is_live(&self, node: NodeId) -> bool {
        self.live_nodes.contains(&node)
    }

    /// Interactions authored on `node`.
    #[must_use]
    pub fn interactions(&self, node: NodeId) -> &[Interaction] {
        self.interactions
            .get(&node)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Whether `node` is marked `prop:fixed`.
    #[must_use]
    pub fn is_fixed(&self, node: NodeId) -> bool {
        self.fixed.contains(&node)
    }

    /// Top-level frame roots (direct children of pages, or of root if no pages exist).
    #[must_use]
    pub fn frame_roots(&self) -> &[NodeId] {
        &self.frame_roots
    }

    /// All edges extracted across the document.
    #[must_use]
    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    /// All dead targets `(source_node, missing_target_id)` across the document.
    #[must_use]
    pub fn dead_targets(&self) -> &[(NodeId, u64)] {
        &self.dead_targets
    }

    /// Outgoing edges originating on `node`.
    #[must_use]
    pub fn outgoing(&self, node: NodeId) -> Vec<&Edge> {
        self.edges.iter().filter(|e| e.source == node).collect()
    }

    /// Incoming edges targeting `target`.
    #[must_use]
    pub fn incoming(&self, target: NodeId) -> Vec<&Edge> {
        self.edges
            .iter()
            .filter(|e| e.target == Some(target))
            .collect()
    }

    /// Collect all live nodes in `root`'s subtree (including `root`).
    #[must_use]
    pub fn subtree(&self, root: NodeId) -> Vec<NodeId> {
        if !self.is_live(root) {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut stack = alloc::vec![root];
        let mut seen = BTreeSet::new();
        while let Some(node) = stack.pop() {
            if !seen.insert(node) {
                continue;
            }
            out.push(node);
            if let Some(kids) = self.children.get(&node) {
                stack.extend(kids.iter().rev().copied());
            }
        }
        out
    }

    /// Build the reachable [`Flow`] starting at frame `start`.
    #[must_use]
    pub fn flow_from(&self, start: NodeId) -> Flow {
        let mut visited_frames = BTreeSet::new();
        let mut queue = alloc::vec![start];
        let mut edges = Vec::new();
        let mut dead_targets = Vec::new();

        while let Some(frame) = queue.pop() {
            if !visited_frames.insert(frame) {
                continue;
            }
            for node in self.subtree(frame) {
                for edge in self.outgoing(node) {
                    edges.push(edge.clone());
                    if let Some(target) = edge.target {
                        if edge.target_live && !visited_frames.contains(&target) {
                            queue.push(target);
                        } else if !edge.target_live {
                            dead_targets.push((edge.source, target));
                        }
                    }
                }
            }
        }
        Flow {
            start,
            edges,
            dead_targets,
        }
    }

    /// Every flow rooted at a top-level frame that has at least one edge.
    #[must_use]
    pub fn all_flows(&self) -> Vec<Flow> {
        self.frame_roots
            .iter()
            .copied()
            .map(|root| self.flow_from(root))
            .filter(|flow| !flow.edges.is_empty())
            .collect()
    }
}

fn collect_frame_roots(
    doc: &Document,
    root_children: &[NodeId],
    children: &BTreeMap<NodeId, Vec<NodeId>>,
) -> Vec<NodeId> {
    let is_reserved = |id: NodeId| {
        matches!(
            doc.get(id, TAG),
            Some(crate::theme::TAG_VALUE | crate::component::TAG_VALUE)
        )
    };
    let pages: Vec<NodeId> = root_children
        .iter()
        .copied()
        .filter(|id| doc.get(*id, TAG) == Some(crate::page::TAG_VALUE))
        .collect();
    if pages.is_empty() {
        return root_children
            .iter()
            .copied()
            .filter(|id| !is_reserved(*id))
            .collect();
    }
    pages
        .into_iter()
        .filter_map(|page| children.get(&page))
        .flatten()
        .copied()
        .filter(|id| !is_reserved(*id))
        .collect()
}

/// One open overlay on the presentation stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayEntry {
    pub node: NodeId,
    pub pos: OverlayPos,
    pub scrim: bool,
    pub close_outside: bool,
    pub transition: Transition,
    pub duration_ms: u16,
}

/// What happened when a trigger, outside click, or Escape key fired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FireOutcome {
    NoMatch,
    Navigated {
        from: NodeId,
        to: NodeId,
        transition: Transition,
        duration_ms: u16,
    },
    OpenedOverlay(OverlayEntry),
    ClosedOverlay {
        node: NodeId,
    },
    WentBack {
        from: NodeId,
        to: Option<NodeId>,
    },
    OpenUrl(String),
    Exit,
}

/// Presentation-mode state machine over a [`Graph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    graph: Graph,
    current: Option<NodeId>,
    back_stack: Vec<NodeId>,
    overlays: Vec<OverlayEntry>,
}

impl Session {
    /// Create an idle session over `graph`. Call [`Self::start`] to enter a frame.
    #[must_use]
    pub const fn new(graph: Graph) -> Self {
        Self {
            graph,
            current: None,
            back_stack: Vec::new(),
            overlays: Vec::new(),
        }
    }

    /// Begin presentation at `frame`, clearing any prior history or overlays.
    pub fn start(&mut self, frame: NodeId) -> Result<(), ProtoRefusal> {
        if !self.graph.is_live(frame) {
            return Err(ProtoRefusal::NoSuchNode(frame));
        }
        self.current = Some(frame);
        self.back_stack.clear();
        self.overlays.clear();
        Ok(())
    }

    /// The active base frame id, if presentation has started.
    #[must_use]
    pub const fn current(&self) -> Option<NodeId> {
        self.current
    }

    /// Previously visited base frames, bottom to top.
    #[must_use]
    pub fn back_stack(&self) -> &[NodeId] {
        &self.back_stack
    }

    /// Open overlays, bottom to top.
    #[must_use]
    pub fn overlays(&self) -> &[OverlayEntry] {
        &self.overlays
    }

    /// The topmost open overlay, if any.
    #[must_use]
    pub fn top_overlay(&self) -> Option<&OverlayEntry> {
        self.overlays.last()
    }

    /// The underlying navigation graph.
    #[must_use]
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Fire the first matching interaction for `trigger` in the active surface
    /// (top overlay if one is open, otherwise the current frame).
    pub fn fire(&mut self, trigger: &Trigger) -> Result<FireOutcome, ProtoRefusal> {
        let Some(surface) = self.overlays.last().map(|o| o.node).or(self.current) else {
            return Ok(FireOutcome::NoMatch);
        };
        let found = self.graph.subtree(surface).into_iter().find_map(|node| {
            self.graph
                .interactions(node)
                .iter()
                .find(|i| &i.trigger == trigger)
                .cloned()
                .map(|i| (node, i))
        });
        match found {
            Some((source, interaction)) => self.apply_interaction(source, &interaction),
            None => Ok(FireOutcome::NoMatch),
        }
    }

    /// Fire the first matching interaction for `trigger` authored on `node`.
    pub fn fire_on(
        &mut self,
        node: NodeId,
        trigger: &Trigger,
    ) -> Result<FireOutcome, ProtoRefusal> {
        if !self.graph.is_live(node) {
            return Err(ProtoRefusal::NoSuchNode(node));
        }
        let interaction = self
            .graph
            .interactions(node)
            .iter()
            .find(|i| &i.trigger == trigger)
            .cloned();
        match interaction {
            Some(i) => self.apply_interaction(node, &i),
            None => Ok(FireOutcome::NoMatch),
        }
    }

    /// Handle a click outside the top overlay. Closes it only if `close_outside` is true.
    pub fn outside_click(&mut self) -> Option<OverlayEntry> {
        self.overlays
            .last()
            .is_some_and(|o| o.close_outside)
            .then(|| self.overlays.pop())
            .flatten()
    }

    /// Handle Escape: closes the top overlay if any is open, else signals exit.
    pub fn escape(&mut self) -> FireOutcome {
        match self.overlays.pop() {
            Some(closed) => FireOutcome::ClosedOverlay { node: closed.node },
            None => FireOutcome::Exit,
        }
    }

    /// Pop the top overlay, or pop one frame from the back stack without
    /// discarding deeper history.
    pub fn back(&mut self) -> FireOutcome {
        if let Some(closed) = self.overlays.pop() {
            return FireOutcome::ClosedOverlay { node: closed.node };
        }
        if let Some(prev) = self.back_stack.pop() {
            let from = self.current.unwrap_or(prev);
            self.current = Some(prev);
            return FireOutcome::WentBack {
                from,
                to: Some(prev),
            };
        }
        FireOutcome::NoMatch
    }

    fn apply_interaction(
        &mut self,
        source: NodeId,
        interaction: &Interaction,
    ) -> Result<FireOutcome, ProtoRefusal> {
        match &interaction.action {
            Action::Navigate(target) => {
                if !self.graph.is_live(*target) {
                    return Err(ProtoRefusal::DeadTarget {
                        source,
                        target: *target,
                    });
                }
                let from = self.current.unwrap_or(*target);
                if let Some(prev) = self.current {
                    self.back_stack.push(prev);
                }
                self.overlays.clear();
                self.current = Some(*target);
                Ok(FireOutcome::Navigated {
                    from,
                    to: *target,
                    transition: interaction.transition,
                    duration_ms: interaction.duration_ms,
                })
            }
            Action::Overlay(target) => {
                if !self.graph.is_live(*target) {
                    return Err(ProtoRefusal::DeadTarget {
                        source,
                        target: *target,
                    });
                }
                let entry = OverlayEntry {
                    node: *target,
                    pos: interaction.pos,
                    scrim: interaction.scrim,
                    close_outside: interaction.close_outside,
                    transition: interaction.transition,
                    duration_ms: interaction.duration_ms,
                };
                self.overlays.push(entry.clone());
                Ok(FireOutcome::OpenedOverlay(entry))
            }
            Action::Close => Ok(self.overlays.pop().map_or(FireOutcome::NoMatch, |c| {
                FireOutcome::ClosedOverlay { node: c.node }
            })),
            Action::Back => {
                if let Some(closed) = self.overlays.pop() {
                    Ok(FireOutcome::ClosedOverlay { node: closed.node })
                } else if let Some(prev) = self.back_stack.pop() {
                    let from = self.current.unwrap_or(prev);
                    self.current = Some(prev);
                    Ok(FireOutcome::WentBack {
                        from,
                        to: Some(prev),
                    })
                } else {
                    Ok(FireOutcome::WentBack {
                        from: self.current.unwrap_or(0),
                        to: None,
                    })
                }
            }
            Action::Url(url) => {
                if !doc::proto::is_safe_url(url) {
                    return Err(ProtoRefusal::InvalidInteraction(ProtoError::UnsafeUrl));
                }
                Ok(FireOutcome::OpenUrl(url.clone()))
            }
        }
    }
}

/// Read all interactions stored on `node` (lenient).
#[must_use]
pub fn interactions_of(editor: &Editor, node: NodeId) -> Vec<Interaction> {
    editor
        .document()
        .get(node, INTERACTIONS_KEY)
        .map(|raw| doc::proto::parse(&doc::jsx::unquote(raw)))
        .unwrap_or_default()
}

/// Whether `node` is pinned with `prop:fixed`.
#[must_use]
pub fn is_fixed(editor: &Editor, node: NodeId) -> bool {
    editor
        .document()
        .get(node, FIXED_KEY)
        .is_some_and(|raw| doc::jsx::unquote(raw) == "true")
}

/// Replace all interactions on `node` after strict validation.
pub fn set_interactions(
    editor: &Editor,
    node: NodeId,
    interactions: &[Interaction],
) -> Result<Command, ProtoRefusal> {
    ensure_live_node(editor, node)?;
    for interaction in interactions {
        validate_for_editor(editor, node, interaction)?;
    }
    Ok(encode_interactions(node, interactions))
}

/// Append one interaction to `node` after strict validation.
pub fn add_interaction(
    editor: &Editor,
    node: NodeId,
    interaction: Interaction,
) -> Result<Command, ProtoRefusal> {
    ensure_live_node(editor, node)?;
    validate_for_editor(editor, node, &interaction)?;
    let mut list = interactions_of(editor, node);
    list.push(interaction);
    Ok(encode_interactions(node, &list))
}

/// Remove the interaction at `index` on `node` without re-validating siblings.
pub fn remove_interaction(
    editor: &Editor,
    node: NodeId,
    index: usize,
) -> Result<Command, ProtoRefusal> {
    ensure_live_node(editor, node)?;
    let mut list = interactions_of(editor, node);
    if index >= list.len() {
        return Err(ProtoRefusal::IndexOutOfRange {
            index,
            len: list.len(),
        });
    }
    list.remove(index);
    Ok(encode_interactions(node, &list))
}

/// Remove every interaction on `node`.
pub fn clear_interactions(editor: &Editor, node: NodeId) -> Result<Command, ProtoRefusal> {
    ensure_live_node(editor, node)?;
    Ok(Command::Set {
        node,
        key: INTERACTIONS_KEY.to_string(),
        value: String::new(),
    })
}

/// Toggle `prop:fixed` on `node`.
#[must_use]
pub fn set_fixed(_editor: &Editor, node: NodeId, fixed: bool) -> Command {
    Command::Set {
        node,
        key: FIXED_KEY.to_string(),
        value: if fixed {
            doc::jsx::quote("true")
        } else {
            String::new()
        },
    }
}

fn ensure_live_node(editor: &Editor, node: NodeId) -> Result<(), ProtoRefusal> {
    if node == ROOT || !editor.is_live(node) {
        return Err(ProtoRefusal::NoSuchNode(node));
    }
    Ok(())
}

fn validate_for_editor(
    editor: &Editor,
    source: NodeId,
    interaction: &Interaction,
) -> Result<(), ProtoRefusal> {
    doc::proto::validate(interaction)?;
    if let Some(target) = interaction.target()
        && (target == ROOT || !editor.is_live(target))
    {
        return Err(ProtoRefusal::DeadTarget { source, target });
    }
    Ok(())
}

fn encode_interactions(node: NodeId, interactions: &[Interaction]) -> Command {
    let value = if interactions.is_empty() {
        String::new()
    } else {
        doc::jsx::quote(&doc::proto::print(interactions))
    };
    Command::Set {
        node,
        key: INTERACTIONS_KEY.to_string(),
        value,
    }
}

#[cfg(test)]
#[path = "proto_tests.rs"]
mod tests;
