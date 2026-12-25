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
use crate::{Host, tools};
use serde_json::{Value, json};

/// The MCP server over a [`Host`].
#[derive(Debug)]
pub struct Server<H: Host> {
    host: H,
}

impl<H: Host> Server<H> {
    pub const fn new(host: H) -> Self {
        Self { host }
    }

    pub const fn host(&self) -> &H {
        &self.host
    }

    pub const fn host_mut(&mut self) -> &mut H {
        &mut self.host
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

        match tools::call(&mut self.host, name, &args) {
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
