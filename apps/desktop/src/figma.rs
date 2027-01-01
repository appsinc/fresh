//! Figma connect and background REST import (0047, D-102).
//!
//! The personal access token lives in the platform keychain through
//! [`TokenStore`] (`platform::secret` at runtime, in-memory fakes in tests).
//! It is never written to a document, error message, toast, or log line.
//!
//! Network calls run on a worker thread via `crate::spawn` with blocking
//! `ureq`, so the UI never freezes. When the worker finishes with an
//! [`import::figma::Outcome`], assets are cached locally (`assets.rs::cache`),
//! queued for R2 upload when signed in (`assets.rs::place` ->
//! `api_assets::upload_asset`), and the prepared file lands either in a new
//! server file (signed in) or as new pages in the open document (offline).

use std::collections::BTreeMap;
use std::time::Duration;

use crdt::{NodeId, Op};
use import::figma::{ApiError, Asset, FigmaApi, Image, Options, Outcome, Prepared};
use sync::NativeSocket;

use crate::{State, importer, spawn, toast};

/// Keychain account name for the Figma personal access token.
pub(crate) const TOKEN_ACCOUNT: &str = "figma-pat";

const FIGMA_API_BASE: &str = "https://api.figma.com";
const TIMEOUT: Duration = Duration::from_secs(60);
const SVG_BATCH_SIZE: usize = 50;

/// Credential storage seam so tests never touch the host keychain.
pub(crate) trait TokenStore {
    fn load(&self, account: &str) -> Result<Option<String>, String>;
    fn store(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The platform keychain (`platform::secret`).
pub(crate) struct KeychainStore;

impl TokenStore for KeychainStore {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        platform::secret::load(account).map_err(|e| e.to_string())
    }

    fn store(&self, account: &str, secret: &str) -> Result<(), String> {
        platform::secret::store(account, secret).map_err(|e| e.to_string())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        platform::secret::delete(account).map_err(|e| e.to_string())
    }
}

/// Ensure a token never appears verbatim in any surfaced message.
fn scrub_token(message: &str, token: &str) -> String {
    if token.is_empty() {
        return message.to_owned();
    }
    message.replace(token, "[redacted]")
}

/// Percent-encode a query value (RFC 3986 unreserved set).
fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Blocking `ureq` implementation of [`import::figma::FigmaApi`].
pub(crate) struct UreqFigmaApi {
    agent: ureq::Agent,
    base: String,
    token: String,
}

impl UreqFigmaApi {
    pub(crate) fn new(token: String) -> Self {
        Self::at(FIGMA_API_BASE.to_owned(), token)
    }

    pub(crate) fn at(base: String, token: String) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .build()
            .into();
        Self { agent, base, token }
    }

    fn get_text(&self, url: &str) -> Result<String, ApiError> {
        let sent = self
            .agent
            .get(url)
            .header("X-Figma-Token", &self.token)
            .call();
        let mut response = match sent {
            Ok(resp) => resp,
            Err(ureq::Error::StatusCode(401)) => {
                return Err(ApiError::new("Figma rejected the access token (401)."));
            }
            Err(ureq::Error::StatusCode(403)) => {
                return Err(ApiError::new("Figma denied access (403)."));
            }
            Err(ureq::Error::StatusCode(404)) => {
                return Err(ApiError::new("Figma file was not found (404)."));
            }
            Err(ureq::Error::StatusCode(429)) => {
                return Err(ApiError::new(
                    "Figma rate limit reached (429). Try again shortly.",
                ));
            }
            Err(ureq::Error::StatusCode(code)) => {
                return Err(ApiError::new(format!("Figma returned HTTP {code}.")));
            }
            Err(err) => {
                return Err(ApiError::new(scrub_token(&err.to_string(), &self.token)));
            }
        };
        response
            .body_mut()
            .read_to_string()
            .map_err(|err| ApiError::new(scrub_token(&err.to_string(), &self.token)))
    }

    fn download_bytes(&self, url: &str) -> Option<(Vec<u8>, String)> {
        let mut response = self.agent.get(url).call().ok()?;
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(str::trim)
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = response.body_mut().read_to_vec().ok()?;
        Some((bytes, content_type))
    }
}

impl FigmaApi for UreqFigmaApi {
    fn file(&mut self, key: &str) -> Result<String, ApiError> {
        let url = format!("{}/v1/files/{}", self.base, encode_query(key));
        self.get_text(&url)
    }

    fn image_fills(&mut self, key: &str, refs: &[String]) -> Result<Vec<Image>, ApiError> {
        if refs.is_empty() {
            return Ok(Vec::new());
        }
        let url = format!("{}/v1/files/{}/images", self.base, encode_query(key));
        let Ok(body) = self.get_text(&url) else {
            return Ok(Vec::new());
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
            return Ok(Vec::new());
        };
        let Some(images) = parsed
            .get("meta")
            .and_then(|m| m.get("images"))
            .and_then(serde_json::Value::as_object)
        else {
            return Ok(Vec::new());
        };

        let mut out = Vec::new();
        for reference in refs {
            let Some(img_url) = images.get(reference).and_then(serde_json::Value::as_str) else {
                continue;
            };
            if let Some((bytes, content_type)) = self.download_bytes(img_url) {
                out.push(Image {
                    reference: reference.clone(),
                    bytes,
                    content_type,
                });
            }
        }
        Ok(out)
    }

    fn rendered_svgs(
        &mut self,
        key: &str,
        ids: &[String],
    ) -> Result<Vec<(String, String)>, ApiError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in ids.chunks(SVG_BATCH_SIZE) {
            let joined = chunk
                .iter()
                .map(|id| encode_query(id))
                .collect::<Vec<_>>()
                .join(",");
            let url = format!(
                "{}/v1/images/{}?ids={joined}&format=svg",
                self.base,
                encode_query(key)
            );
            let Ok(body) = self.get_text(&url) else {
                continue;
            };
            let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
                continue;
            };
            let Some(images) = parsed.get("images").and_then(serde_json::Value::as_object) else {
                continue;
            };
            for id in chunk {
                let Some(svg_url) = images.get(id).and_then(serde_json::Value::as_str) else {
                    continue;
                };
                if let Some((bytes, _)) = self.download_bytes(svg_url)
                    && let Ok(source) = String::from_utf8(bytes)
                {
                    out.push((id.clone(), source));
                }
            }
        }
        Ok(out)
    }

    fn variables(&mut self, key: &str) -> Result<Option<String>, ApiError> {
        let url = format!(
            "{}/v1/files/{}/variables/local",
            self.base,
            encode_query(key)
        );
        match self.get_text(&url) {
            Ok(json) => Ok(Some(json)),
            Err(err) if err.message.contains("(404)") => Ok(None),
            Err(err) => Err(err),
        }
    }
}

impl State {
    pub(crate) fn refresh_figma_token_status(&mut self) {
        self.refresh_figma_token_status_with(&KeychainStore);
    }

    pub(crate) fn refresh_figma_token_status_with(&mut self, store: &dyn TokenStore) {
        match store.load(TOKEN_ACCOUNT) {
            Ok(Some(token)) if !token.trim().is_empty() => {
                self.figma_has_token = true;
            }
            Ok(_) => {
                self.figma_has_token = false;
            }
            Err(err) => {
                self.figma_has_token = false;
                self.import_status = Some(format!("Could not read keychain: {err}."));
            }
        }
    }

    pub(crate) fn save_figma_token(&mut self) {
        self.save_figma_token_with(&KeychainStore);
    }

    pub(crate) fn save_figma_token_with(&mut self, store: &dyn TokenStore) {
        let token = self.figma_token_input.text.trim().to_owned();
        if token.is_empty() {
            self.import_status = Some("Enter a Figma personal access token first.".to_owned());
            self.edits += 1;
            return;
        }
        match store.store(TOKEN_ACCOUNT, &token) {
            Ok(()) => {
                self.figma_has_token = true;
                self.figma_token_input.text.clear();
                self.figma_token_input.anchor = 0;
                self.figma_token_input.focus = 0;
                self.import_status = Some("Figma token saved in keychain.".to_owned());
            }
            Err(err) => {
                self.import_status = Some(format!(
                    "Could not save Figma token: {}.",
                    scrub_token(&err, &token)
                ));
            }
        }
        self.edits += 1;
    }

    pub(crate) fn clear_figma_token(&mut self) {
        self.clear_figma_token_with(&KeychainStore);
    }

    pub(crate) fn clear_figma_token_with(&mut self, store: &dyn TokenStore) {
        match store.delete(TOKEN_ACCOUNT) {
            Ok(()) => {
                self.figma_has_token = false;
                self.figma_token_input.text.clear();
                self.import_status = Some("Figma token removed from keychain.".to_owned());
            }
            Err(err) => {
                self.import_status = Some(format!("Could not clear Figma token: {err}."));
            }
        }
        self.edits += 1;
    }

    pub(crate) fn toggle_figma_auto_layout(&mut self) {
        self.figma_convert_auto_layout = !self.figma_convert_auto_layout;
        self.edits += 1;
    }

    pub(crate) fn start_figma_import(&mut self) {
        self.start_figma_import_with(&KeychainStore);
    }

    pub(crate) fn start_figma_import_with(&mut self, store: &dyn TokenStore) {
        if self.figma_busy {
            return;
        }
        let raw_url = self.figma_url.text.trim().to_owned();
        let Some(key) = import::figma::file_key(&raw_url) else {
            self.import_status =
                Some("Enter a valid Figma file URL or alphanumeric file key.".to_owned());
            self.edits += 1;
            return;
        };

        let typed = self.figma_token_input.text.trim().to_owned();
        let token = if !typed.is_empty() {
            match store.store(TOKEN_ACCOUNT, &typed) {
                Ok(()) => {
                    self.figma_has_token = true;
                    self.figma_token_input.text.clear();
                    self.figma_token_input.anchor = 0;
                    self.figma_token_input.focus = 0;
                }
                Err(err) => {
                    self.import_status = Some(format!(
                        "Could not save Figma token: {}.",
                        scrub_token(&err, &typed)
                    ));
                    self.edits += 1;
                    return;
                }
            }
            typed
        } else {
            match store.load(TOKEN_ACCOUNT) {
                Ok(Some(saved)) if !saved.trim().is_empty() => saved.trim().to_owned(),
                Ok(_) => {
                    self.figma_has_token = false;
                    self.import_status =
                        Some("Add a Figma personal access token before importing.".to_owned());
                    self.edits += 1;
                    return;
                }
                Err(err) => {
                    self.import_status = Some(format!("Could not read keychain: {err}."));
                    self.edits += 1;
                    return;
                }
            }
        };

        let options = Options {
            convert_auto_layout: self.figma_convert_auto_layout,
        };
        self.figma_busy = true;
        self.import_status = Some("Importing from Figma\u{2026}".to_owned());
        let waker = self.waker.clone();
        self.figma_rx = Some(spawn(waker, move || {
            let mut api = UreqFigmaApi::new(token.clone());
            import::figma::import_file_with(&mut api, &key, options)
                .map_err(|err| scrub_token(&err.message, &token))
        }));
        self.edits += 1;
    }

    /// Collect a finished background Figma import from `frame::poll`.
    pub(crate) fn poll_figma(&mut self) -> bool {
        use std::sync::mpsc::TryRecvError;

        let Some(rx) = self.figma_rx.as_ref() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(outcome)) => {
                self.figma_rx = None;
                self.figma_busy = false;
                self.finish_figma_import(outcome);
                true
            }
            Ok(Err(message)) => {
                self.figma_rx = None;
                self.figma_busy = false;
                self.import_status = Some(format!("Could not import from Figma: {message}"));
                self.edits += 1;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.figma_rx = None;
                self.figma_busy = false;
                self.import_status = Some("Figma import stopped unexpectedly.".to_owned());
                self.edits += 1;
                true
            }
        }
    }

    fn finish_figma_import(&mut self, outcome: Outcome) {
        let Outcome { prepared, assets } = outcome;
        // Cache downloaded image fills locally immediately so the canvas can
        // render them even before any upload completes or when offline.
        let mut names = Vec::with_capacity(assets.len());
        for asset in &assets {
            let _ = self.assets.cache(&asset.name, &asset.bytes);
            names.push(asset.name.clone());
        }
        let _ = self.assets.decode_pass(&names);

        if self.api.is_some() {
            let id = self.fresh_id(ids::Kind::File);
            let name = prepared.name.clone();
            self.pending_import = Some(importer::Pending::Figma {
                prepared: Box::new(prepared),
                assets,
            });
            let project = self.project.clone();
            self.create_file_with(id, name, project);
            self.close_import();
        } else {
            self.close_import();
            self.apply_figma_import(prepared, assets);
        }
    }

    /// Land a mapped Figma import into the open document and queue asset
    /// uploads when signed in.
    pub(crate) fn apply_figma_import(&mut self, prepared: Prepared, assets: Vec<Asset>) {
        // Queue image fills for upload via Phase D's R2 pipeline when we have
        // an open server file. Also keep them cached locally either way.
        let file_id = self.file.as_ref().map(|f| f.id.clone());
        let mut names = Vec::with_capacity(assets.len());
        for asset in assets {
            names.push(asset.name.clone());
            if let (Some(fid), true) = (file_id.as_deref(), self.api.is_some()) {
                let _ = self.assets.place(fid, asset.bytes, &asset.content_type);
            } else {
                let _ = self.assets.cache(&asset.name, &asset.bytes);
            }
        }
        let _ = self.assets.decode_pass(&names);

        match apply_prepared(&mut self.doc, &prepared) {
            Ok((first_page, report, ops)) => {
                self.agent.record(&ops);
                self.page = Some(first_page);
                self.doc.editor.selection_mut().select(first_page);
                self.import_report = Some(report);
                self.import_report_open = true;
                self.import_detail = false;
                self.live = true;
                self.edits += 1;
            }
            Err(refusal) => {
                self.toast(
                    toast::Tone::Reject,
                    "Figma import failed",
                    format!("{refusal}. Whatever landed before the failure is still here."),
                );
            }
        }
    }
}

/// Apply a [`Prepared`] Figma import through `client::Live::run`, merging
/// tokens conservatively and storing the report under [`import::REPORT_KEY`].
pub(crate) fn apply_prepared(
    doc: &mut client::Live<NativeSocket>,
    prepared: &Prepared,
) -> Result<(NodeId, import::report::Report, Vec<Op>), client::Refusal> {
    let mut ops: Vec<Op> = Vec::new();
    let mut report = prepared.report.clone();
    let mut run = |doc: &mut client::Live<NativeSocket>,
                   command: client::Command|
     -> Result<client::Applied, client::Refusal> {
        let applied = doc.run(command)?;
        ops.extend(applied.ops.iter().cloned());
        Ok(applied)
    };

    // Merge tokens without silently clobbering existing document values.
    if !prepared.tokens.is_empty() {
        let ours = client::theme::of(&doc.editor);
        let mut existing: BTreeMap<(doc::Namespace, String), String> = BTreeMap::new();
        for (ns, name, value) in ours.tokens() {
            existing.insert((ns, name.to_owned()), value.to_owned());
        }
        let incoming = doc::Theme::from_node(
            prepared
                .tokens
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str())),
        );
        let mut additions: Vec<(doc::Namespace, String, String)> = Vec::new();
        for (ns, name, value) in incoming.tokens() {
            match existing.get(&(ns, name.to_owned())) {
                Some(current) if current == value => {}
                Some(current) => {
                    let mut suffix = 1usize;
                    let mut arrived = format!("{name}-figma");
                    while existing.contains_key(&(ns, arrived.clone())) {
                        suffix += 1;
                        arrived = format!("{name}-figma-{suffix}");
                    }
                    report.token_conflicts.push((
                        name.to_owned(),
                        current.clone(),
                        value.to_owned(),
                        arrived.clone(),
                    ));
                    existing.insert((ns, arrived.clone()), value.to_owned());
                    additions.push((ns, arrived, value.to_owned()));
                }
                None => {
                    existing.insert((ns, name.to_owned()), value.to_owned());
                    additions.push((ns, name.to_owned(), value.to_owned()));
                }
            }
        }
        if !additions.is_empty() {
            match client::theme::node(&doc.editor) {
                Some(node) => {
                    for (ns, name, value) in &additions {
                        run(
                            doc,
                            client::Command::Set {
                                node,
                                key: doc::Theme::property(*ns, name),
                                value: value.clone(),
                            },
                        )?;
                    }
                }
                None => {
                    let borrowed: Vec<(doc::Namespace, &str, &str)> = additions
                        .iter()
                        .map(|(ns, name, value)| (*ns, name.as_str(), value.as_str()))
                        .collect();
                    run(doc, client::theme::create(&borrowed))?;
                }
            }
        }
    }

    // Components: update matching names in place, declare new ones.
    for arriving in &prepared.components {
        let existing = client::component::nodes(&doc.editor)
            .into_iter()
            .find(|node| {
                doc.editor.document().get(*node, client::component::NAME)
                    == Some(arriving.name.as_str())
            });
        match existing {
            Some(node) => run(
                doc,
                client::Command::Set {
                    node,
                    key: client::component::SOURCE.to_owned(),
                    value: arriving.source.clone(),
                },
            )?,
            None => run(
                doc,
                client::component::declare(&arriving.name, &arriving.source),
            )?,
        };
    }

    let mut first_page = None;
    for page in &prepared.pages {
        let applied = run(doc, client::page::create(&page.name))?;
        let page_id = created(&applied.ops).ok_or(client::Refusal::Empty)?;
        if first_page.is_none() {
            first_page = Some(page_id);
        }
        for frame in &page.frames {
            let mut stack: Vec<(NodeId, &import::figma::WireNode)> = vec![(page_id, frame)];
            while let Some((parent, source)) = stack.pop() {
                let applied = run(
                    doc,
                    client::Command::Insert {
                        parent,
                        place: client::Place::Last,
                        props: source.props.clone(),
                    },
                )?;
                let node = created(&applied.ops).ok_or(client::Refusal::Empty)?;
                for child in source.children.iter().rev() {
                    stack.push((node, child));
                }
            }
        }
    }

    let first_page = first_page.ok_or(client::Refusal::Empty)?;
    run(
        doc,
        client::Command::Set {
            node: client::ROOT,
            key: import::REPORT_KEY.to_owned(),
            value: import::serial::to_string(&report),
        },
    )?;

    Ok((first_page, report, ops))
}

fn created(ops: &[Op]) -> Option<NodeId> {
    ops.iter().find_map(|op| match op {
        Op::InsertNode { node, .. } => Some(*node),
        _ => None,
    })
}
