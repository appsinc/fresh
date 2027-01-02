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

use crdt::{NodeId, Op};
use import::figma::{ApiError, Asset, Image, Options, Outcome, Prepared, Resources};

use crate::host::http::{HttpReq, fetch_raw, spawn_async};
use crate::{DocSocket, State, importer, toast};

/// Keychain account name for the Figma personal access token.
pub(crate) const TOKEN_ACCOUNT: &str = "figma-pat";

const FIGMA_API_BASE: &str = "https://api.figma.com";
const TIMEOUT_SECS: u64 = 60;
const SVG_BATCH_SIZE: usize = 50;

/// Credential storage seam so tests never touch the host keychain.
pub(crate) trait TokenStore {
    fn load(&self, account: &str) -> Result<Option<String>, String>;
    fn store(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

/// The platform keychain (native) or browser `localStorage` (wasm32).
pub(crate) struct KeychainStore;

impl TokenStore for KeychainStore {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            platform::secret::load(account).map_err(|e| e.to_string())
        }
        #[cfg(target_arch = "wasm32")]
        {
            Ok(crate::host::storage_web::local_get(&format!(
                "fresh_secret_{account}"
            )))
        }
    }

    fn store(&self, account: &str, secret: &str) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            platform::secret::store(account, secret).map_err(|e| e.to_string())
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::host::storage_web::local_set(&format!("fresh_secret_{account}"), secret)
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            platform::secret::delete(account).map_err(|e| e.to_string())
        }
        #[cfg(target_arch = "wasm32")]
        {
            crate::host::storage_web::local_remove(&format!("fresh_secret_{account}"));
            Ok(())
        }
    }
}

/// Ensure a token never appears verbatim in any surfaced message.
fn scrub_token(message: &str, token: &str) -> String {
    if token.is_empty() {
        return message.to_owned();
    }
    message.replace(token, "[redacted]")
}

/// Cross-platform async Figma REST client backed by `host::http`.
struct FigmaClient {
    base: String,
    token: String,
}

impl FigmaClient {
    fn new(token: String) -> Self {
        Self {
            base: FIGMA_API_BASE.to_owned(),
            token,
        }
    }

    async fn get_text(&self, url: &str) -> Result<String, ApiError> {
        let req = HttpReq::new("GET", url)
            .header("X-Figma-Token", &self.token)
            .timeout_secs(TIMEOUT_SECS);
        let resp = fetch_raw(req)
            .await
            .map_err(|err| ApiError::new(scrub_token(&err, &self.token)))?;
        match resp.status {
            200..=299 => resp
                .text()
                .map_err(|err| ApiError::new(scrub_token(&err, &self.token))),
            401 => Err(ApiError::new("Figma rejected the access token (401).")),
            403 => Err(ApiError::new("Figma denied access (403).")),
            404 => Err(ApiError::new("Figma file was not found (404).")),
            429 => Err(ApiError::new(
                "Figma rate limit reached (429). Try again shortly.",
            )),
            code => Err(ApiError::new(format!("Figma returned HTTP {code}."))),
        }
    }

    async fn download_bytes(&self, url: &str) -> Option<(Vec<u8>, String)> {
        let req = HttpReq::new("GET", url).timeout_secs(TIMEOUT_SECS);
        let resp = fetch_raw(req).await.ok()?;
        if !(200..300).contains(&resp.status) {
            return None;
        }
        let content_type = resp
            .content_type
            .as_deref()
            .and_then(|v| v.split(';').next())
            .map(str::trim)
            .unwrap_or("application/octet-stream")
            .to_owned();
        Some((resp.body, content_type))
    }

    async fn import_file(&self, key: &str, options: Options) -> Result<Outcome, ApiError> {
        let encoded_key = crate::host::http::percent_encode(key);
        let file_json = self
            .get_text(&format!("{}/v1/files/{encoded_key}", self.base))
            .await?;
        let wanted = import::figma::wants(&file_json)?;

        let mut resources = Resources::default();
        let mut assets: Vec<Asset> = Vec::new();
        if !wanted.image_refs.is_empty() {
            for image in self.image_fills(&encoded_key, &wanted.image_refs).await {
                let Some(name) = doc::assets::name_for(&image.bytes, &image.content_type) else {
                    continue;
                };
                resources.images.insert(image.reference, name.clone());
                if !assets.iter().any(|a| a.name == name) {
                    assets.push(Asset {
                        name,
                        bytes: image.bytes,
                        content_type: image.content_type,
                    });
                }
            }
        }
        if !wanted.vector_ids.is_empty() {
            for (id, svg) in self.rendered_svgs(&encoded_key, &wanted.vector_ids).await {
                resources.svgs.insert(id, svg);
            }
        }
        let variables_json = self
            .get_text(&format!(
                "{}/v1/files/{encoded_key}/variables/local",
                self.base
            ))
            .await
            .ok();
        let prepared = import::figma::map_file_with(
            &file_json,
            &resources,
            variables_json.as_deref(),
            options,
        )?;
        Ok(Outcome { prepared, assets })
    }

    async fn image_fills(&self, encoded_key: &str, refs: &[String]) -> Vec<Image> {
        let url = format!("{}/v1/files/{encoded_key}/images", self.base);
        let Ok(body) = self.get_text(&url).await else {
            return Vec::new();
        };
        let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body) else {
            return Vec::new();
        };
        let Some(images) = parsed
            .get("meta")
            .and_then(|m| m.get("images"))
            .and_then(serde_json::Value::as_object)
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for reference in refs {
            let Some(img_url) = images.get(reference).and_then(serde_json::Value::as_str) else {
                continue;
            };
            if let Some((bytes, content_type)) = self.download_bytes(img_url).await {
                out.push(Image {
                    reference: reference.clone(),
                    bytes,
                    content_type,
                });
            }
        }
        out
    }

    async fn rendered_svgs(&self, encoded_key: &str, ids: &[String]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for chunk in ids.chunks(SVG_BATCH_SIZE) {
            let joined = chunk
                .iter()
                .map(|id| crate::host::http::percent_encode(id))
                .collect::<Vec<_>>()
                .join(",");
            let url = format!(
                "{}/v1/images/{encoded_key}?ids={joined}&format=svg",
                self.base
            );
            let Ok(body) = self.get_text(&url).await else {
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
                if let Some((bytes, _)) = self.download_bytes(svg_url).await
                    && let Ok(source) = String::from_utf8(bytes)
                {
                    out.push((id.clone(), source));
                }
            }
        }
        out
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
        self.figma_rx = Some(spawn_async(waker, async move {
            let client = FigmaClient::new(token.clone());
            client
                .import_file(&key, options)
                .await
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
    doc: &mut client::Live<DocSocket>,
    prepared: &Prepared,
) -> Result<(NodeId, import::report::Report, Vec<Op>), client::Refusal> {
    let mut ops: Vec<Op> = Vec::new();
    let mut report = prepared.report.clone();
    let mut run = |doc: &mut client::Live<DocSocket>,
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
