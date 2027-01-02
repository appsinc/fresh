//! Where a share page's data comes from.
//!
//! A trait, because **`apps/site` cannot reach the document itself yet**. The
//! API has `GET /view/:token`, which returns a file's name and `documentId`
//! after resolving a share token — but nothing that returns the document's
//! *content*, and nothing that verifies a share password. The document lives in
//! a Durable Object and the password hash in Postgres, and `apps/api` is path
//! A's to write (`docs/paths.md`).
//!
//! So the contract is stated here and implemented against. The seam is not a
//! workaround: `0007-share-pages` requires document data to arrive **over a
//! service binding, never public HTTPS** (D-031), and a binding is exactly the
//! shape of a trait with one network implementation and one in-process fake.

use std::collections::BTreeMap;

/// One frame inside a shared document, with its trusted CRDT node-id map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameSource {
    /// Stable CRDT node id of this frame's root element.
    pub id: u64,
    /// Display name of the frame.
    pub name: String,
    /// The frame's JSX source, as printed from the CRDT.
    pub source: String,
    /// Structural path (`"root"`, `"0"`, `"0.1"`, ...) to trusted CRDT node id.
    pub ids: BTreeMap<String, u64>,
}

/// What the API says about a share token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// The link is good and the document is readable.
    Open {
        name: String,
        /// The frame's JSX, as stored.
        source: String,
        /// Optional per-frame sources and trusted CRDT node-id maps for
        /// multi-frame documents and Play mode target resolution (0048).
        frames: Vec<FrameSource>,
    },
    /// The link is good but gated (D-66). Nothing about the file is disclosed.
    PasswordRequired,
    /// Revoked, expired, or never existed - one answer for all three.
    NotFound,
}

/// Why a password attempt failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateError {
    Wrong,
    NotFound,
}

/// The data a public page needs.
pub trait Documents {
    /// Resolve a share token.
    fn resolve(&self, token: &str) -> Resolved;

    /// Exchange a password for the document.
    ///
    /// # Errors
    /// [`GateError::Wrong`] re-renders the gate; [`GateError::NotFound`] is the
    /// same answer a bad token gets.
    fn unlock(&self, token: &str, password: &str) -> Result<Resolved, GateError>;
}

#[derive(Debug, Clone)]
struct FixtureEntry {
    name: String,
    source: String,
    frames: Vec<FrameSource>,
    password: Option<String>,
}

/// An in-process implementation, for the tests and for local development.
///
/// Not a mock of a network: it is the same contract, served from a map. The
/// Worker tests drive the real routing and the real renderer through this, so
/// what is untested is the binding call itself and nothing above it.
#[derive(Debug, Default)]
pub struct Fixture {
    links: BTreeMap<String, FixtureEntry>,
}

impl Fixture {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an open link.
    #[must_use]
    pub fn open(mut self, token: &str, name: &str, source: &str) -> Self {
        self.links.insert(
            token.to_string(),
            FixtureEntry {
                name: name.to_string(),
                source: source.to_string(),
                frames: Vec::new(),
                password: None,
            },
        );
        self
    }

    /// Add an open multi-frame link with trusted CRDT node-id maps.
    #[must_use]
    pub fn open_frames(mut self, token: &str, name: &str, frames: Vec<FrameSource>) -> Self {
        let source = frames
            .first()
            .map(|frame| frame.source.clone())
            .unwrap_or_default();
        self.links.insert(
            token.to_string(),
            FixtureEntry {
                name: name.to_string(),
                source,
                frames,
                password: None,
            },
        );
        self
    }

    /// Add a password-gated link.
    #[must_use]
    pub fn gated(mut self, token: &str, name: &str, source: &str, password: &str) -> Self {
        self.links.insert(
            token.to_string(),
            FixtureEntry {
                name: name.to_string(),
                source: source.to_string(),
                frames: Vec::new(),
                password: Some(password.to_string()),
            },
        );
        self
    }

    /// Add a password-gated multi-frame link with trusted CRDT node-id maps.
    #[must_use]
    pub fn gated_frames(
        mut self,
        token: &str,
        name: &str,
        frames: Vec<FrameSource>,
        password: &str,
    ) -> Self {
        let source = frames
            .first()
            .map(|frame| frame.source.clone())
            .unwrap_or_default();
        self.links.insert(
            token.to_string(),
            FixtureEntry {
                name: name.to_string(),
                source,
                frames,
                password: Some(password.to_string()),
            },
        );
        self
    }
}

impl Documents for Fixture {
    fn resolve(&self, token: &str) -> Resolved {
        match self.links.get(token) {
            None => Resolved::NotFound,
            Some(entry) if entry.password.is_some() => Resolved::PasswordRequired,
            Some(entry) => Resolved::Open {
                name: entry.name.clone(),
                source: entry.source.clone(),
                frames: entry.frames.clone(),
            },
        }
    }

    fn unlock(&self, token: &str, password: &str) -> Result<Resolved, GateError> {
        match self.links.get(token) {
            None => Err(GateError::NotFound),
            Some(entry) => match entry.password.as_deref() {
                Some(expected) if expected == password => Ok(Resolved::Open {
                    name: entry.name.clone(),
                    source: entry.source.clone(),
                    frames: entry.frames.clone(),
                }),
                Some(_) => Err(GateError::Wrong),
                // A link with no password is open; a password posted at it is not
                // an error, it just opens.
                None => Ok(Resolved::Open {
                    name: entry.name.clone(),
                    source: entry.source.clone(),
                    frames: entry.frames.clone(),
                }),
            },
        }
    }
}

/// The service-binding client.
///
/// **Document data comes from `api` over a service binding, never public
/// HTTPS** (D-031). A binding is an in-process call between Workers: it never
/// leaves Cloudflare's network, so a share page cannot be made to fetch an
/// attacker's host by anything in a document.
///
/// # The two routes this needs, which do not exist yet
///
/// `apps/api` is path A's to write (`docs/paths.md`), so this is written
/// against the contract rather than adding it:
///
/// | Route | Returns |
/// |---|---|
/// | `GET /view/:token/source` | `{ "name": string, "source": string }` — the frame's JSX. 401 `{"passwordRequired":true}` when gated, 404 otherwise |
/// | `POST /view/:token/unlock` | the same body for a correct password; 401 for a wrong one; 404 for an unknown token |
///
/// The existing `GET /view/:token` already resolves the token and returns the
/// file's name and `documentId` — it just stops short of the content, because
/// the document lives in a Durable Object. The password hash lives in Postgres
/// and is never sent anywhere, so verification has to happen in `api` too.
#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub struct Binding<'a> {
    env: &'a worker::Env,
}

#[cfg(target_arch = "wasm32")]
impl<'a> Binding<'a> {
    #[must_use]
    pub const fn new(env: &'a worker::Env) -> Self {
        Self { env }
    }

    /// `GET /view/:token/source` over the binding.
    pub async fn resolve(&self, token: &str) -> Resolved {
        self.call(&format!("/view/{token}/source"), worker::Method::Get, None)
            .await
            .unwrap_or(Resolved::NotFound)
    }

    /// `POST /view/:token/unlock` over the binding.
    pub async fn unlock(&self, token: &str, password: &str) -> Result<Resolved, GateError> {
        let body = serde_json::json!({ "password": password }).to_string();
        match self
            .call(
                &format!("/view/{token}/unlock"),
                worker::Method::Post,
                Some(body),
            )
            .await
        {
            Some(Resolved::Open {
                name,
                source,
                frames,
            }) => Ok(Resolved::Open {
                name,
                source,
                frames,
            }),
            Some(Resolved::PasswordRequired) => Err(GateError::Wrong),
            _ => Err(GateError::NotFound),
        }
    }

    async fn call(
        &self,
        path: &str,
        method: worker::Method,
        body: Option<String>,
    ) -> Option<Resolved> {
        let api = self.env.service("FRESH_API").ok()?;
        let mut init = worker::RequestInit::new();
        init.with_method(method);
        if let Some(body) = body {
            init.with_body(Some(body.into()));
        }
        let request =
            worker::Request::new_with_init(&format!("https://api.internal{path}"), &init).ok()?;
        let mut response = api.fetch_request(request).await.ok()?;

        match response.status_code() {
            200 => {
                let json: serde_json::Value = response.json().await.ok()?;
                Some(Resolved::Open {
                    name: json.get("name")?.as_str()?.to_string(),
                    source: json.get("source")?.as_str()?.to_string(),
                    frames: parse_frames(&json),
                })
            }
            401 => Some(Resolved::PasswordRequired),
            _ => Some(Resolved::NotFound),
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn parse_frames(json: &serde_json::Value) -> Vec<FrameSource> {
    let Some(items) = json.get("frames").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    let mut frames = Vec::with_capacity(items.len());
    for item in items {
        let Some(id) = item.get("id").and_then(serde_json::Value::as_u64) else {
            continue;
        };
        if id == 0 {
            continue;
        }
        let Some(source) = item.get("source").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Frame")
            .to_string();
        let mut ids = BTreeMap::new();
        if let Some(map) = item.get("ids").and_then(serde_json::Value::as_object) {
            for (path, val) in map {
                if let Some(node_id) = val.as_u64()
                    && node_id > 0
                {
                    ids.insert(path.clone(), node_id);
                }
            }
        }
        frames.push(FrameSource {
            id,
            name,
            source: source.to_string(),
            ids,
        });
    }
    frames
}
