//! What a tool is, and what it can go wrong with.

use crate::diff::Diff;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A tool as an agent harness sees it in `tools/list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    /// Whether calling this changes the document.
    ///
    /// Not part of the MCP wire format — it is here because **the transport
    /// has to gate on it**. `apps/api` refuses a mutating call from a viewer,
    /// and deriving that from a list of names kept in the app would be a
    /// second source of truth that drifts the first time a tool is added.
    #[serde(skip)]
    pub mutates: bool,
    /// What this tool operates on.
    ///
    /// Here for the same reason `mutates` is: **the transport has to gate on
    /// it.** A document call is forwarded to the file's Durable Object and a
    /// workspace call is answered from the product tables, and deriving that
    /// from a list of names kept in `apps/api` would be a second source of
    /// truth that drifts the first time a tool is added.
    #[serde(skip)]
    pub scope: Scope,
}

/// Which half of the product a tool reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Scope {
    /// The open document's node tree, through [`Host`](crate::Host).
    #[default]
    Document,
    /// Files, projects and workspaces, through
    /// [`Workspace`](crate::workspace::Workspace).
    Workspace,
}

/// What a tool call produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolResult {
    /// The JSON an agent reads.
    pub value: Value,
    /// Present when the call mutated, or would have.
    pub diff: Option<Diff>,
    /// True when nothing was applied because the caller asked for a preview.
    pub dry_run: bool,
}

impl ToolResult {
    #[must_use]
    pub fn read(value: Value) -> Self {
        Self {
            value,
            diff: None,
            dry_run: false,
        }
    }

    #[must_use]
    pub fn applied(value: Value, diff: Diff) -> Self {
        Self {
            value,
            diff: Some(diff),
            dry_run: false,
        }
    }

    #[must_use]
    pub fn previewed(diff: Diff) -> Self {
        Self {
            value: json!({ "preview": true, "summary": diff.summary() }),
            diff: Some(diff),
            dry_run: true,
        }
    }

    /// The MCP content envelope a harness expects back from `tools/call`.
    #[must_use]
    pub fn into_content(self) -> Value {
        let mut payload = self.value;
        if let (Some(diff), Some(object)) = (&self.diff, payload.as_object_mut()) {
            object.insert("changes".to_owned(), json!(diff.changes));
            object.insert("dryRun".to_owned(), json!(self.dry_run));
        }
        json!({
            "content": [{
                "type": "text",
                // Pretty-printed on purpose: a model reads this, and a wall of
                // minified JSON costs it attention for nothing.
                "text": serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string()),
            }],
            "structuredContent": payload,
            "isError": false,
        })
    }
}

/// Why a tool refused.
///
/// Structured so an agent can branch on the variant and fix itself, rather
/// than parsing prose. Every variant names the thing that was wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "camelCase")]
pub enum ToolError {
    #[serde(rename_all = "camelCase")]
    MissingParameter { parameter: &'static str },
    #[serde(rename_all = "camelCase")]
    BadParameter {
        parameter: &'static str,
        expected: &'static str,
        got: String,
    },
    #[serde(rename_all = "camelCase")]
    NoSuchNode { node: u64 },
    /// Removed nodes stay removed (D-035): a tombstone is permanent, so an
    /// edit to one is refused rather than silently resurrecting it.
    #[serde(rename_all = "camelCase")]
    NodeRemoved { node: u64 },
    /// A token the theme does not define. Near misses help far more than a
    /// list of every token, which an agent will not read.
    #[serde(rename_all = "camelCase")]
    UnknownToken {
        token: String,
        did_you_mean: Vec<String>,
    },
    #[serde(rename_all = "camelCase")]
    NoTheme,
    #[serde(rename_all = "camelCase")]
    HostRefused { message: String },
    /// A move that would put a node inside itself.
    #[serde(rename_all = "camelCase")]
    WouldCycle { node: u64, parent: u64 },
    /// No file by that id among the rows this call was given.
    ///
    /// Deliberately the same answer as "a file you may not see", so the
    /// surface cannot be used to probe for ids in someone else's workspace.
    #[serde(rename_all = "camelCase")]
    NoSuchFile { file: String },
    #[serde(rename_all = "camelCase")]
    NoSuchProject { project: String },
    /// A workspace the caller is not a member of, or does not exist. One
    /// answer for both, for the reason above.
    #[serde(rename_all = "camelCase")]
    NoSuchWorkspace { workspace: String },
    /// No workspace was named and the host has no current one to fall back
    /// on. Never a guess at the first row — an agent writing into the wrong
    /// workspace is the one mistake here nobody notices.
    #[serde(rename_all = "camelCase")]
    NoWorkspace,
}

impl ToolError {
    /// A sentence a person — or a model — can act on.
    #[must_use]
    pub fn message(&self) -> String {
        match self {
            Self::MissingParameter { parameter } => format!("`{parameter}` is required"),
            Self::BadParameter {
                parameter,
                expected,
                got,
            } => {
                format!("`{parameter}` must be {expected}, got {got}")
            }
            Self::NoSuchNode { node } => format!("no node {node} in this document"),
            Self::NodeRemoved { node } => {
                format!("node {node} was removed, and removals are permanent")
            }
            Self::UnknownToken {
                token,
                did_you_mean,
            } if did_you_mean.is_empty() => {
                format!("no token `{token}` in this theme")
            }
            Self::UnknownToken {
                token,
                did_you_mean,
            } => {
                format!(
                    "no token `{token}` — did you mean {}?",
                    did_you_mean.join(", ")
                )
            }
            Self::NoTheme => "this document has no theme loaded".to_owned(),
            Self::HostRefused { message } => message.clone(),
            Self::NoSuchFile { file } => format!("no file `{file}` you can reach"),
            Self::NoSuchProject { project } => format!("no project `{project}` in this workspace"),
            Self::NoSuchWorkspace { workspace } => {
                format!("no workspace `{workspace}` you are a member of")
            }
            Self::NoWorkspace => {
                "name a workspace: `list_workspaces` shows the ones you can use".to_owned()
            }
            Self::WouldCycle { node, parent } => {
                format!("node {node} cannot be moved inside {parent}, which is its own descendant")
            }
        }
    }
}

impl core::fmt::Display for ToolError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for ToolError {}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{Scope, Tool, ToolError, ToolResult};
    use crate::diff::{Change, Diff};
    use serde_json::json;

    #[test]
    fn a_preview_says_it_changed_nothing() {
        let mut diff = Diff::new();
        diff.push(Change::RemoveNode {
            node: 1,
            descendants: 0,
        });
        let content = ToolResult::previewed(diff).into_content();

        assert_eq!(content["structuredContent"]["dryRun"], json!(true));
        assert_eq!(content["structuredContent"]["preview"], json!(true));
        // The changes travel with it, or a preview is just a promise.
        assert!(content["structuredContent"]["changes"].is_array());
    }

    #[test]
    fn an_applied_call_says_it_was_not_a_preview() {
        let mut diff = Diff::new();
        diff.push(Change::CreateNode { node: 5, parent: 0 });
        let content = ToolResult::applied(json!({ "node": 5 }), diff).into_content();
        assert_eq!(content["structuredContent"]["dryRun"], json!(false));
        assert_eq!(content["structuredContent"]["node"], json!(5));
    }

    #[test]
    fn a_read_carries_no_changes_key() {
        let content = ToolResult::read(json!({ "nodes": [] })).into_content();
        // A read that reports `"changes": []` invites an agent to believe it
        // mutated nothing *this time*, rather than that it cannot mutate.
        assert!(content["structuredContent"].get("changes").is_none());
    }

    #[test]
    fn errors_name_the_thing_that_was_wrong() {
        assert!(
            ToolError::BadParameter {
                parameter: "node",
                expected: "an integer",
                got: "\"seven\"".to_owned()
            }
            .message()
            .contains("got \"seven\"")
        );
        assert!(
            ToolError::UnknownToken {
                token: "color-acent".to_owned(),
                did_you_mean: vec!["color-accent".to_owned()],
            }
            .message()
            .contains("did you mean color-accent")
        );
        // A tombstone is permanent (D-035), and the message says why rather
        // than reporting the node as merely absent.
        assert!(
            ToolError::NodeRemoved { node: 3 }
                .message()
                .contains("permanent")
        );
    }

    #[test]
    fn an_error_is_structured_so_an_agent_can_branch_on_it() {
        let text = serde_json::to_string(&ToolError::NoSuchNode { node: 9 }).expect("serialises");
        assert!(text.contains("\"reason\":\"noSuchNode\""), "{text}");
        assert!(text.contains("\"node\":9"), "{text}");
    }

    #[test]
    fn a_tool_advertises_a_usable_schema() {
        let tool = Tool {
            name: "get_node",
            description: "d",
            input_schema: json!({ "type": "object", "properties": { "node": { "type": "integer" } } }),
            mutates: false,
            scope: Scope::Document,
        };
        let text = serde_json::to_string(&tool).expect("serialises");
        // The harness looks for `inputSchema`, not `input_schema`.
        assert!(text.contains("\"inputSchema\""), "{text}");
    }
}
