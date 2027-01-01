//! Dispatch. One request in, one response out.
//!
//! **This is the whole server.** `apps/desktop` frames it over stdio and
//! localhost HTTP; `apps/api` frames it over a WebSocket from a Worker.
//! Neither adds a tool, renames one, or changes what one means — if either
//! could, D-020's "byte-identical across both transports" would be a promise
//! rather than a fact.
//!
//! It is also why this is testable at all. A server that could only be
//! exercised by starting a desktop app is a server nobody tests.

use crate::protocol::{
    Capabilities, Implementation, PROTOCOL_VERSION, Request, Response, RpcError, ServerInfo,
    ToolsCapability,
};
use crate::tool::Scope;
use crate::workspace::{Command, Page, ProjectRow, Workspace, WorkspaceRow};
use crate::{Host, HostError, tools};
use serde_json::{Value, json};

/// The MCP server over a [`Host`], and optionally a
/// [`Workspace`](crate::workspace::Workspace).
///
/// # Why the second host is optional
///
/// The Durable Object is a *document* and has no notion of a file list: it is
/// reached by opening a file, so by the time it runs there is nothing left to
/// look up. The Worker in front of it serves the workspace half from the
/// product tables and forwards only document calls here. Both still show the
/// agent one list, because the list comes from [`tools::all`] either way.
///
/// `NoWorkspace` is therefore not a stub for something unfinished — it is the
/// honest shape of a host that is scoped to one document.
#[derive(Debug)]
pub struct Server<H: Host, W: Workspace = NoWorkspace> {
    host: H,
    workspace: W,
}

/// A host with no workspace behind it: the Durable Object's situation.
///
/// Every read is empty and every write is refused with a sentence that says
/// where to go instead, rather than a silent empty answer that an agent would
/// read as "your workspace has no files in it".
#[derive(Debug, Default, Clone, Copy)]
pub struct NoWorkspace;

impl Workspace for NoWorkspace {
    fn comments(&self) -> &[crate::workspace::CommentRow] {
        &[]
    }

    fn workspaces(&self) -> &[WorkspaceRow] {
        &[]
    }

    fn projects(&self) -> &[ProjectRow] {
        &[]
    }

    fn files(&self) -> &Page {
        const EMPTY: &Page = &Page {
            rows: Vec::new(),
            total: 0,
            next: None,
        };
        EMPTY
    }

    fn current(&self) -> Option<&str> {
        None
    }

    fn stage(&mut self, _command: Command) -> Result<(), HostError> {
        Err(HostError {
            message: "this connection is scoped to one document; workspace tools are served \
                      by the API, not by the document socket"
                .to_owned(),
        })
    }

    fn mint(&mut self, _kind: crate::workspace::Kind) -> String {
        String::new()
    }
}

impl<H: Host> Server<H> {
    pub const fn new(host: H) -> Self {
        Self {
            host,
            workspace: NoWorkspace,
        }
    }
}

impl<H: Host, W: Workspace> Server<H, W> {
    /// A server that serves both halves — what `apps/desktop` runs.
    pub const fn with_workspace(host: H, workspace: W) -> Self {
        Self { host, workspace }
    }

    pub const fn host(&self) -> &H {
        &self.host
    }

    pub const fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    pub const fn workspace(&self) -> &W {
        &self.workspace
    }

    pub const fn workspace_mut(&mut self) -> &mut W {
        &mut self.workspace
    }

    /// Both hosts back, for a transport that has to carry out what they
    /// staged. A server is one request's worth of work; this is how the
    /// request ends.
    pub fn into_parts(self) -> (H, W) {
        (self.host, self.workspace)
    }

    /// Handle one request.
    ///
    /// `None` for a notification, which by JSON-RPC takes no reply — including
    /// the `notifications/initialized` every harness sends. Answering it is a
    /// protocol error that some clients tolerate and others do not.
    pub fn handle(&mut self, request: &Request) -> Option<Response> {
        let id = request.id.clone()?;
        let params = request.params.clone().unwrap_or(Value::Null);

        let result = match request.method.as_str() {
            "initialize" => Ok(serde_json::to_value(Self::initialize()).unwrap_or(Value::Null)),
            "tools/list" => Ok(json!({ "tools": tools::all() })),
            "tools/call" => self.call(&params),
            "ping" => Ok(json!({})),
            other => return Some(Response::err(id, RpcError::unknown_method(other))),
        };

        Some(match result {
            Ok(value) => Response::ok(id, value),
            Err(error) => Response::err(id, error),
        })
    }

    /// Parse a line and handle it, so a transport only has to move bytes.
    ///
    /// A malformed line still gets a reply rather than silence: an agent that
    /// sends a bad frame and hears nothing back waits forever.
    pub fn handle_text(&mut self, text: &str) -> Option<String> {
        match serde_json::from_str::<Request>(text) {
            Ok(request) => self
                .handle(&request)
                .and_then(|r| serde_json::to_string(&r).ok()),
            Err(e) => serde_json::to_string(&Response::err(
                Value::Null,
                RpcError::parse_error(e.to_string()),
            ))
            .ok(),
        }
    }

    fn initialize() -> ServerInfo {
        ServerInfo {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            capabilities: Capabilities {
                tools: ToolsCapability {
                    list_changed: false,
                },
            },
            server: Implementation {
                name: "fresh".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
        }
    }

    fn call(&mut self, params: &Value) -> Result<Value, RpcError> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::invalid_params("`name` is required"))?;
        let args = params.get("arguments").cloned().unwrap_or(json!({}));

        // **Routed on the descriptor, not on the name.** `tools::scope` is
        // the same thing `apps/api` reads to decide where a call goes, so the
        // two cannot disagree about which half owns a tool.
        let result = match tools::scope(name) {
            Some(Scope::Workspace) => tools::workspace::call(&mut self.workspace, name, &args),
            Some(Scope::Document) => tools::document::call(&mut self.host, name, &args),
            None => Err(tools::document::unknown(name)),
        };

        match result {
            Ok(result) => Ok(result.into_content()),
            // The tool's own structured reason travels in `data`, so an agent
            // can branch on it instead of parsing the sentence.
            Err(error) => Err(RpcError::tool_failed(
                error.message(),
                serde_json::to_value(&error).unwrap_or(Value::Null),
            )),
        }
    }
}

/// Every tool name, for a transport that wants to log or meter them.
#[must_use]
pub fn tool_names() -> Vec<&'static str> {
    tools::all().into_iter().map(|t| t.name).collect()
}
