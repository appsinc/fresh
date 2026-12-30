//! The comment client: D-49 and D-50's wire half, split from `api.rs`
//! at the 800-line cap. Same rules: blocking `ureq` on a worker thread,
//! hand-decoded JSON, nothing the screens in hand do not need.

use super::{Api, ApiError, string};

/// One comment, as D-49's thread and D-50's sidebar draw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommentRow {
    pub(crate) id: String,
    pub(crate) parent_id: Option<String>,
    pub(crate) author_id: String,
    pub(crate) author: String,
    /// The node the thread is pinned to, as the CRDT id's decimal string.
    /// `None` is a file-level comment, which is what a reply inherits.
    pub(crate) node_id: Option<String>,
    pub(crate) body: String,
    pub(crate) via_agent: bool,
    pub(crate) resolved: bool,
    pub(crate) created_at: u64,
}

impl Api {
    /// `GET /files/:id/comments` — every live comment, oldest first (D-50).
    pub(crate) fn list_comments(&self, file: &str) -> Result<Vec<CommentRow>, ApiError> {
        let reply = self.request("GET", &format!("/files/{file}/comments"), None)?;
        Ok(reply
            .get("comments")
            .and_then(serde_json::Value::as_array)
            .map(|rows| rows.iter().filter_map(comment_row).collect())
            .unwrap_or_default())
    }

    /// `POST /files/:id/comments` — a thread, or a reply when `parent`
    /// names one (D-49). `via_agent` is the transport's fact: the UI always
    /// sends false, the local MCP mount always sends true.
    pub(crate) fn create_comment(
        &self,
        id: Option<&str>,
        file: &str,
        body: &str,
        node: Option<&str>,
        parent: Option<&str>,
        via_agent: bool,
    ) -> Result<CommentRow, ApiError> {
        let mut payload = serde_json::Map::new();
        if let Some(id) = id {
            // The client's own id (D-093): an agent already holds it from
            // the tool's reply, so the write must land under it.
            payload.insert("id".to_owned(), serde_json::json!(id));
        }
        payload.insert("body".to_owned(), serde_json::json!(body));
        if let Some(node) = node {
            payload.insert("nodeId".to_owned(), serde_json::json!(node));
        }
        if let Some(parent) = parent {
            payload.insert("parentId".to_owned(), serde_json::json!(parent));
        }
        if via_agent {
            payload.insert("viaAgent".to_owned(), serde_json::json!(true));
        }
        let reply = self.request(
            "POST",
            &format!("/files/{file}/comments"),
            Some(&serde_json::Value::Object(payload)),
        )?;
        comment_row(&reply)
            .ok_or_else(|| ApiError::Unreadable("a comment without an id".to_owned()))
    }

    /// `POST /comments/:id/resolve` — close a thread (D-49).
    pub(crate) fn resolve_comment(&self, id: &str) -> Result<CommentRow, ApiError> {
        let reply = self.request("POST", &format!("/comments/{id}/resolve"), None)?;
        comment_row(&reply)
            .ok_or_else(|| ApiError::Unreadable("a comment without an id".to_owned()))
    }
}

/// A comment from the wire, or `None` when the row is not one.
fn comment_row(value: &serde_json::Value) -> Option<CommentRow> {
    Some(CommentRow {
        id: string(value, "id")?,
        parent_id: string(value, "parentId"),
        author_id: string(value, "authorId").unwrap_or_default(),
        author: string(value, "author").unwrap_or_else(|| "Someone".to_owned()),
        node_id: string(value, "nodeId"),
        body: string(value, "body").unwrap_or_default(),
        via_agent: value
            .get("viaAgent")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        resolved: value
            .get("resolved")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
        created_at: value
            .get("createdAt")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_default(),
    })
}
