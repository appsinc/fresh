//! D-49 / D-50: comments: threads pinned to nodes, and the sidebar.
//!
//! The rows live in Postgres behind `apps/api`; this file is the desktop's
//! half: load off the UI thread, fold the flat rows into threads, post,
//! reply, resolve. A reply is a comment with a parent (the store's shape),
//! and the fold happens at read time so the panel and the popover cannot
//! disagree about what a thread contains.

use crate::State;
use crate::host::http::spawn_async;

/// D-50's filter strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filter {
    #[default]
    Open,
    Resolved,
    All,
}

impl Filter {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Resolved => "Resolved",
            Self::All => "All",
        }
    }
}

/// One thread, folded from the flat rows: the root, its replies, and the
/// number its pin wears. The number is the root's position among every
/// thread ever started on the file, so it does not reshuffle when one is
/// resolved or the filter changes.
#[derive(Debug)]
pub(crate) struct Thread<'a> {
    pub(crate) root: &'a crate::api::CommentRow,
    pub(crate) replies: Vec<&'a crate::api::CommentRow>,
    pub(crate) number: usize,
}

impl State {
    /// Open the sidebar and fetch, so the list is as fresh as the look.
    pub(crate) fn open_comments(&mut self) {
        if self.file.is_none() {
            return;
        }
        self.comments_open = true;
        self.load_comments();
        self.edits += 1;
    }

    pub(crate) fn close_comments(&mut self) {
        self.comments_open = false;
        self.open_thread = None;
        self.composing = None;
        self.comment_field.text.clear();
        self.comment_field.focused = false;
        self.edits += 1;
    }

    /// Fetch the file's comments off the UI thread.
    pub(crate) fn load_comments(&mut self) {
        let (Some(api), Some(file)) = (self.api.clone(), self.file.as_ref()) else {
            return;
        };
        if self.comments_rx.is_some() {
            return;
        }
        let id = file.id.clone();
        self.comments_rx = Some(spawn_async(self.waker.clone(), async move {
            api.list_comments_async(&id).await
        }));
    }

    /// What a press with the comment tool does: open the composer on the
    /// node under the pointer, or on the file when nothing is.
    pub(crate) fn comment_here(&mut self) {
        let node = self
            .pointer
            .and_then(|(x, y)| crate::context_menu::target_at(self, x, y));
        if let Some(node) = node {
            self.doc.editor.selection_mut().select(node);
        }
        self.composing = Some(node.map(|n| n.to_string()));
        self.open_thread = None;
        self.open_comments();
        self.comment_field.text.clear();
        self.comment_field.focused = true;
        self.focus_field = Some("cmt-shell");
    }

    /// Open one thread's popover (a pin or a sidebar card was pressed).
    pub(crate) fn show_thread(&mut self, root: &str) {
        self.open_thread = Some(root.to_owned());
        self.composing = None;
        self.comment_field.text.clear();
        self.comment_field.focused = true;
        self.focus_field = Some("cmt-shell");
        self.edits += 1;
    }

    /// Post what the composer holds: a reply into the open thread, or the
    /// first comment of a new one.
    pub(crate) fn post_comment(&mut self) {
        let text = self.comment_field.text.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let (Some(api), Some(file)) = (self.api.clone(), self.file.as_ref()) else {
            return;
        };
        let file_id = file.id.clone();
        let (node, parent) = match (&self.open_thread, &self.composing) {
            (Some(root), _) => (None, Some(root.clone())),
            (None, Some(target)) => (target.clone(), None),
            (None, None) => return,
        };
        self.comment_field.text.clear();
        self.comment_writes
            .push(spawn_async(self.waker.clone(), async move {
                api.create_comment_async(
                    None,
                    &file_id,
                    &text,
                    node.as_deref(),
                    parent.as_deref(),
                    false,
                )
                .await
            }));
        self.edits += 1;
    }

    /// An agent's comment, from a staged MCP command. The id is the one the
    /// tool already answered with (D-093), and the attribution is this
    /// transport's fact: always `via MCP`.
    pub(crate) fn agent_comment(
        &mut self,
        id: &str,
        file: &str,
        body: &str,
        node: Option<&str>,
        parent: Option<&str>,
    ) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let (id, file, body) = (id.to_owned(), file.to_owned(), body.to_owned());
        let node = node.map(ToOwned::to_owned);
        let parent = parent.map(ToOwned::to_owned);
        self.comment_writes
            .push(spawn_async(self.waker.clone(), async move {
                api.create_comment_async(
                    Some(&id),
                    &file,
                    &body,
                    node.as_deref(),
                    parent.as_deref(),
                    true,
                )
                .await
            }));
        self.edits += 1;
    }

    /// An agent's resolve, from a staged MCP command.
    pub(crate) fn agent_resolve(&mut self, id: &str) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let id = id.to_owned();
        self.comment_writes
            .push(spawn_async(self.waker.clone(), async move {
                api.resolve_comment_async(&id).await
            }));
        self.edits += 1;
    }

    /// Close a thread (D-49's Resolve). The row comes back resolved and
    /// replaces itself in the list.
    pub(crate) fn resolve_thread(&mut self, root: &str) {
        let Some(api) = self.api.clone() else {
            return;
        };
        let id = root.to_owned();
        self.comment_writes
            .push(spawn_async(self.waker.clone(), async move {
                api.resolve_comment_async(&id).await
            }));
        self.open_thread = None;
        self.edits += 1;
    }

    /// Collect a fetched list. Frame-loop seam.
    pub(crate) fn poll_comments(&mut self) -> bool {
        let Some(rx) = self.comments_rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(rows)) => {
                self.comments = rows;
                self.comments_rx = None;
                true
            }
            Ok(Err(e)) => {
                self.comments_rx = None;
                self.toast(
                    crate::toast::Tone::Reject,
                    "Couldn't load comments",
                    e.to_string(),
                );
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.comments_rx = None;
                true
            }
        }
    }

    /// Collect every settled write: the new or resolved row lands in place.
    pub(crate) fn poll_comment_write(&mut self) -> bool {
        let mut changed = false;
        let mut keep = Vec::new();
        let pending = core::mem::take(&mut self.comment_writes);
        for rx in pending {
            match rx.try_recv() {
                Ok(Ok(row)) => {
                    // A new thread's popover follows the comment that
                    // started it, when the person is still composing one.
                    if row.parent_id.is_none()
                        && !row.resolved
                        && !row.via_agent
                        && self.composing.take().is_some()
                    {
                        self.open_thread = Some(row.id.clone());
                    }
                    match self.comments.iter_mut().find(|c| c.id == row.id) {
                        Some(existing) => *existing = row,
                        None => self.comments.push(row),
                    }
                    changed = true;
                }
                Ok(Err(e)) => {
                    self.toast(
                        crate::toast::Tone::Reject,
                        "Couldn't write the comment",
                        e.to_string(),
                    );
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => keep.push(rx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => changed = true,
            }
        }
        self.comment_writes = keep;
        changed
    }

    /// The threads the filter keeps, pins numbered across every thread.
    #[must_use]
    pub(crate) fn threads(&self, filter: Filter) -> Vec<Thread<'_>> {
        let mut out = Vec::new();
        for (index, root) in self
            .comments
            .iter()
            .filter(|c| c.parent_id.is_none())
            .enumerate()
        {
            let number = index + 1;
            let keep = match filter {
                Filter::Open => !root.resolved,
                Filter::Resolved => root.resolved,
                Filter::All => true,
            };
            if !keep {
                continue;
            }
            out.push(Thread {
                root,
                replies: self
                    .comments
                    .iter()
                    .filter(|c| c.parent_id.as_deref() == Some(root.id.as_str()))
                    .collect(),
                number,
            });
        }
        out
    }

    /// One thread by its root id, with its number.
    #[must_use]
    pub(crate) fn thread(&self, root: &str) -> Option<Thread<'_>> {
        self.threads(Filter::All)
            .into_iter()
            .find(|thread| thread.root.id == root)
    }

    /// Where a thread's pin sits, in window points, or `None` while its
    /// node is off screen or gone.
    #[must_use]
    pub(crate) fn pin_at(&self, thread: &Thread<'_>) -> Option<(f32, f32)> {
        let node: u64 = thread.root.node_id.as_deref()?.parse().ok()?;
        let page = self.active_page()?;
        let rects = crate::document_scene::rects(&self.doc.editor, page, self.active());
        let rect = rects.iter().find(|r| r.node == node)?;
        // The node's top-right corner, which is where D-49 hangs the pin.
        self.to_window(rect.x + rect.w, rect.y)
    }

    /// A document-space point into window points, the transform the peer
    /// cursors use.
    fn to_window(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let [sx, sy, sw, sh] = self.doc.surface();
        if sw <= 0.0 || sh <= 0.0 {
            return None;
        }
        let inset = crate::document_scene::INSET;
        let local_x = (x + inset - self.view.pan[0]) * self.view.zoom;
        let local_y = (y + inset - self.view.pan[1]) * self.view.zoom;
        if local_x < 0.0 || local_y < 0.0 || local_x > sw || local_y > sh {
            return None;
        }
        Some((sx + local_x, sy + local_y))
    }
}

/// "2h", "3 days ago": the short age D-49 prints beside a name.
#[must_use]
pub(crate) fn ago(created_at: u64, now: u64) -> String {
    if created_at == 0 {
        return "now".to_owned();
    }
    let seconds = now.saturating_sub(created_at);
    match seconds {
        0..=59 => "now".to_owned(),
        60..=3_599 => format!("{}m", seconds / 60),
        3_600..=86_399 => format!("{}h", seconds / 3_600),
        86_400..=172_799 => "yesterday".to_owned(),
        _ => format!("{} days ago", seconds / 86_400),
    }
}

#[cfg(test)]
#[path = "comments_tests.rs"]
mod comments_tests;
