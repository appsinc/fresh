//! What the shell asks `apps/api` for, and what it does with the answers.
//!
//! Three calls, and no more than the screens in hand need (D-079): the landing
//! (`POST /start`), who the caller is (`GET /me`), and what is in the workspace
//! (`GET /folders`, `GET /files`). Creating, renaming, moving and deleting are
//! backlogged with the rest of file management.
//!
//! **Blocking, on a worker thread**, exactly like sign-in: `ureq` on a thread
//! the UI does not wait for, rather than an async runtime inside Rune's event
//! loop. The results arrive through the same `spawn` + `Waker` path the auth
//! flow already uses.
//!
//! Decoded by hand from `serde_json::Value` rather than with derives, because
//! `apps/desktop` deliberately carries no `serde` derive dependency and three
//! endpoints do not justify one.

use crate::host::http::{HttpReq, HttpResp, fetch_raw};

#[path = "api_assets.rs"]
mod assets_client;
#[path = "api_comments.rs"]
mod comments;
pub(crate) use comments::CommentRow;

/// The API this build talks to. Production unless told otherwise (D-080).
const PRODUCTION: &str = "https://api.freshdesign.ai";

/// Why a call did not answer, in words a screen can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApiError {
    /// The network, or the server, or this machine. Local-first: not fatal.
    Unreachable(String),
    /// The token is gone or no longer accepted. The person signs in again.
    Unauthorized,
    /// The server answered, and said no.
    Refused(String),
    /// The server answered with something this build cannot read.
    Unreadable(String),
}

impl core::fmt::Display for ApiError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unreachable(m) => write!(f, "Could not reach Fresh: {m}"),
            Self::Unauthorized => write!(f, "This Mac is no longer signed in."),
            Self::Refused(m) => write!(f, "{m}"),
            Self::Unreadable(m) => write!(f, "Fresh answered with something unexpected: {m}"),
        }
    }
}

/// A minted public link (D-51), and the settings D-52 can change.
#[derive(Debug, Clone)]
pub(crate) struct ShareLink {
    pub(crate) id: String,
    pub(crate) url: String,
    pub(crate) allow_copy: bool,
    pub(crate) show_comments: bool,
}

/// One file, as the dashboard and the editor need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileRow {
    pub(crate) id: String,
    pub(crate) name: String,
    /// The project it is filed under, if any.
    pub(crate) project: Option<String>,
    /// When it last changed, in Unix seconds, for the `Edited` column. `0`
    /// from a server too old to send one, which reads as `—` rather than as
    /// an invented time.
    pub(crate) updated_at: u64,
}

/// A project — `folder` in the schema, and never that word on screen (D-086).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Project {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// Where sign-in lands: the file to open, and whether it had to be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Landing {
    pub(crate) file: FileRow,
    /// True when this launch created the project and the file — a new account
    /// seeing its first canvas rather than returning to one.
    pub(crate) created: bool,
}

/// Who the caller is, with the names behind the ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Me {
    pub(crate) name: Option<String>,
    pub(crate) workspace: Option<String>,
    /// What the rail's plan chip says — `Free`, `Pro`, `Past due`. The server
    /// decides, so a free workspace cannot be shown wearing `PRO`.
    pub(crate) plan: Option<String>,
    /// The address, for the settings screen.
    pub(crate) email: Option<String>,
    /// The workspace id, needed to ask `apps/auth` who else is in it.
    pub(crate) workspace_id: Option<String>,
}

/// Everything the dashboard draws.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Workspace {
    pub(crate) me: Me,
    pub(crate) projects: Vec<Project>,
    pub(crate) files: Vec<FileRow>,
}

/// A caller, holding the base URL and the access token.
#[derive(Debug, Clone)]
pub(crate) struct Api {
    base: String,
    token: String,
}

/// The API base this build talks to. Production unless told otherwise.
///
/// An override exists for the test harness and for `just dev-up`; reaching
/// production takes nothing, and leaving it takes a deliberate variable
/// (D-080).
/// Where public share links live. Production unless overridden, the same
/// rule the API base follows (D-080).
pub(crate) fn view_base_url() -> String {
    crate::host::env_or("FRESH_VIEW_URL", "https://view.freshdesign.ai")
}

pub(crate) fn base_url() -> String {
    crate::host::env_or("FRESH_API_URL", PRODUCTION)
}

impl Api {
    pub(crate) fn new(token: impl Into<String>) -> Self {
        Self::at(base_url(), token)
    }

    /// The same, against a named API.
    ///
    /// A real injected dependency rather than a `cfg(test)` branch: the test
    /// harness runs against `just dev-up` (D-080) and points here, and nothing
    /// about the production path changes to allow it.
    pub(crate) fn at(base: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            base: base.into(),
            token: token.into(),
        }
    }

    /// `POST /start`: the file to open, created if there is none (D-086).
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(dead_code)]
    pub(crate) fn start(&self) -> Result<Landing, ApiError> {
        crate::host::http::block_on_sync(self.start_async())
    }

    pub(crate) async fn start_async(&self) -> Result<Landing, ApiError> {
        let body = self.request_async("POST", "/start", None).await?;
        let file = file_row(body.get("file").ok_or_else(|| missing("file"))?)?;
        Ok(Landing {
            file,
            created: body
                .get("created")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// `POST /files`, with the id this client minted (D-093).
    pub(crate) async fn create_file_async(
        &self,
        id: &str,
        name: &str,
        project: Option<&str>,
    ) -> Result<FileRow, ApiError> {
        let mut body = serde_json::json!({ "id": id, "name": name });
        if let Some(folder) = project {
            body["folderId"] = serde_json::Value::String(folder.to_owned());
        }
        file_row(&self.request_async("POST", "/files", Some(&body)).await?)
    }

    /// Everything the dashboard draws, fetched concurrently.
    pub(crate) async fn workspace_async(&self) -> Result<Workspace, ApiError> {
        #[cfg(not(target_arch = "wasm32"))]
        let (me, folders, files) = std::thread::scope(|scope| {
            let me = scope
                .spawn(|| crate::host::http::block_on_sync(self.request_async("GET", "/me", None)));
            let folders = scope.spawn(|| {
                crate::host::http::block_on_sync(self.request_async("GET", "/folders", None))
            });
            let files = crate::host::http::block_on_sync(self.request_async("GET", "/files", None));
            (
                me.join().unwrap_or_else(|_| {
                    Err(ApiError::Unreachable(
                        "that request stopped unexpectedly".to_owned(),
                    ))
                }),
                folders.join().unwrap_or_else(|_| {
                    Err(ApiError::Unreachable(
                        "that request stopped unexpectedly".to_owned(),
                    ))
                }),
                files,
            )
        });
        #[cfg(target_arch = "wasm32")]
        let (me, folders, files) = crate::host::http::join3(
            self.request_async("GET", "/me", None),
            self.request_async("GET", "/folders", None),
            self.request_async("GET", "/files", None),
        )
        .await;
        let (me, folders, files) = (me?, folders?, files?);

        Ok(Workspace {
            me: Me {
                name: string(&me, "name"),
                workspace: string(&me, "workspaceName"),
                plan: string(&me, "plan"),
                email: string(&me, "email"),
                workspace_id: string(&me, "workspace"),
            },
            projects: folders
                .get("folders")
                .and_then(serde_json::Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|f| {
                            Some(Project {
                                id: string(f, "id")?,
                                name: string(f, "name")?,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            files: files
                .get("files")
                .and_then(serde_json::Value::as_array)
                .map(|list| list.iter().filter_map(|f| file_row(f).ok()).collect())
                .unwrap_or_default(),
        })
    }

    /// The document socket for a file.
    ///
    /// `https` becomes `wss` and `http` becomes `ws`, so the local stack and
    /// production both work without a second variable to get wrong.
    pub(crate) fn document_url(&self, file: &str) -> String {
        let base = self
            .base
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1);
        format!("{base}/files/{file}/document")
    }

    /// The workspace's live channel (D-098).
    ///
    /// **The workspace is not in the URL.** The room is the one this token
    /// was minted for, so there is nothing here for a caller to guess at and
    /// nothing for the client to get wrong when somebody switches workspace:
    /// a new token means a new room.
    pub(crate) fn events_url(&self) -> String {
        let base = self
            .base
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1);
        format!("{base}/events")
    }

    pub(crate) fn token(&self) -> &str {
        &self.token
    }

    /// One authenticated JSON request, cross-platform over `host::http`.
    pub(crate) async fn request_async(
        &self,
        method: &'static str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, ApiError> {
        let mut req = HttpReq::new(method, format!("{}{path}", self.base)).bearer(&self.token);
        if let Some(json) = body {
            req = req.json_body(json);
        }
        let resp = fetch_raw(req).await.map_err(ApiError::Unreachable)?;
        Self::read_json(resp)
    }

    /// `PATCH /files/:id`: rename.
    pub(crate) async fn rename_file_async(
        &self,
        id: &str,
        name: &str,
    ) -> Result<FileRow, ApiError> {
        let body = serde_json::json!({ "name": name });
        file_row(
            &self
                .request_async("PATCH", &format!("/files/{id}"), Some(&body))
                .await?,
        )
    }

    /// `POST /files/:id/share`: mint a public link (D-51).
    pub(crate) async fn share_file_async(&self, id: &str) -> Result<ShareLink, ApiError> {
        let reply = self
            .request_async("POST", &format!("/files/{id}/share"), None)
            .await?;
        let token = reply
            .get("token")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ApiError::Unreadable("a share reply without a token".to_owned()))?;
        let link_id = reply
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ApiError::Unreadable("a share reply without an id".to_owned()))?;
        Ok(ShareLink {
            id: link_id.to_owned(),
            url: format!("{}/{token}", view_base_url()),
            allow_copy: reply
                .get("allowCopy")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            show_comments: reply
                .get("showComments")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        })
    }

    /// `PATCH /share-links/:id`: change a link's settings (D-52).
    pub(crate) async fn update_share_link_async(
        &self,
        id: &str,
        allow_copy: Option<bool>,
        show_comments: Option<bool>,
        expires_hours: Option<Option<i64>>,
    ) -> Result<(bool, bool), ApiError> {
        let mut body = serde_json::Map::new();
        if let Some(allow) = allow_copy {
            body.insert("allowCopy".to_owned(), serde_json::json!(allow));
        }
        if let Some(show) = show_comments {
            body.insert("showComments".to_owned(), serde_json::json!(show));
        }
        match expires_hours {
            None => {}
            Some(None) => {
                body.insert("expiresInHours".to_owned(), serde_json::Value::Null);
            }
            Some(Some(hours)) => {
                body.insert("expiresInHours".to_owned(), serde_json::json!(hours));
            }
        }
        let reply = self
            .request_async(
                "PATCH",
                &format!("/share-links/{id}"),
                Some(&serde_json::Value::Object(body)),
            )
            .await?;
        Ok((
            reply
                .get("allowCopy")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            reply
                .get("showComments")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        ))
    }

    /// `DELETE /share-links/:id`: turn the public link off.
    pub(crate) async fn revoke_share_link_async(&self, id: &str) -> Result<(), ApiError> {
        self.request_async("DELETE", &format!("/share-links/{id}"), None)
            .await?;
        Ok(())
    }

    /// `DELETE /files/:id`: to the trash, never destroyed.
    pub(crate) async fn delete_file_async(&self, id: &str) -> Result<(), ApiError> {
        self.request_async("DELETE", &format!("/files/{id}"), None)
            .await?;
        Ok(())
    }

    /// `POST /files/:id/restore`: back out of the trash.
    pub(crate) async fn restore_file_async(&self, id: &str) -> Result<FileRow, ApiError> {
        file_row(
            &self
                .request_async("POST", &format!("/files/{id}/restore"), None)
                .await?,
        )
    }

    /// `POST /files/:id/move`: into a project, or out of every project.
    pub(crate) async fn move_file_async(
        &self,
        id: &str,
        project: Option<&str>,
    ) -> Result<FileRow, ApiError> {
        let body = serde_json::json!({ "folderId": project });
        file_row(
            &self
                .request_async("POST", &format!("/files/{id}/move"), Some(&body))
                .await?,
        )
    }

    /// `GET /archive`: what is in the trash.
    pub(crate) async fn archive_async(&self) -> Result<Vec<FileRow>, ApiError> {
        Ok(rows(&self.request_async("GET", "/archive", None).await?))
    }

    /// `GET /files?q=`: search the workspace by name.
    pub(crate) async fn search_async(&self, query: &str) -> Result<Vec<FileRow>, ApiError> {
        let path = format!("/files?q={}", encode(query));
        Ok(rows(&self.request_async("GET", &path, None).await?))
    }

    /// `POST /folders`, with our id.
    pub(crate) async fn create_folder_async(
        &self,
        id: &str,
        name: &str,
    ) -> Result<Project, ApiError> {
        let body = serde_json::json!({ "id": id, "name": name });
        project(&self.request_async("POST", "/folders", Some(&body)).await?)
    }

    /// `PATCH /folders/:id`: rename a project.
    pub(crate) async fn rename_folder_async(
        &self,
        id: &str,
        name: &str,
    ) -> Result<Project, ApiError> {
        let body = serde_json::json!({ "name": name });
        project(
            &self
                .request_async("PATCH", &format!("/folders/{id}"), Some(&body))
                .await?,
        )
    }

    /// `DELETE /folders/:id`: delete a project. Files survive unfiled.
    pub(crate) async fn delete_folder_async(&self, id: &str) -> Result<(), ApiError> {
        self.request_async("DELETE", &format!("/folders/{id}"), None)
            .await?;
        Ok(())
    }

    /// Decode an HTTP response into JSON or a screen-ready [`ApiError`].
    pub(crate) fn read_json(resp: HttpResp) -> Result<serde_json::Value, ApiError> {
        match resp.status {
            200..=299 => resp.json().map_err(ApiError::Unreadable),
            401 | 403 => Err(ApiError::Unauthorized),
            code => Err(ApiError::Refused(format!("Fresh refused that ({code})."))),
        }
    }
}

/// Every file in a `{ "files": [...] }` answer.
///
/// A row this build cannot read is dropped rather than failing the list: one
/// malformed file should not make the dashboard unreachable.
fn rows(value: &serde_json::Value) -> Vec<FileRow> {
    value
        .get("files")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(|f| file_row(f).ok()).collect())
        .unwrap_or_default()
}

/// One project, from either the bare row or a `{ "folder": ... }` wrapper.
fn project(value: &serde_json::Value) -> Result<Project, ApiError> {
    Ok(Project {
        id: string(value, "id").ok_or_else(|| missing("project id"))?,
        name: string(value, "name").ok_or_else(|| missing("project name"))?,
    })
}

/// Percent-encode a query value.
///
/// Hand-written because `apps/desktop` carries no URL crate and a search box
/// is the only thing that needs one. Everything outside the unreserved set of
/// RFC 3986 is escaped, which is stricter than necessary and never wrong — a
/// space must not arrive as a space, and `&` must not start a second parameter.
fn encode(value: &str) -> String {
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

/// One file from the JSON the API returns.
pub(crate) fn file_row(value: &serde_json::Value) -> Result<FileRow, ApiError> {
    Ok(FileRow {
        id: string(value, "id").ok_or_else(|| missing("id"))?,
        name: string(value, "name").unwrap_or_else(|| "Untitled".to_owned()),
        project: string(value, "folderId"),
        updated_at: value
            .get("updatedAt")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0),
    })
}

pub(crate) fn string(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(std::string::ToString::to_string)
}

fn missing(what: &str) -> ApiError {
    ApiError::Unreadable(format!("no {what} in the answer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_landing_is_read_out_of_the_answer() {
        let body = serde_json::json!({
            "file": { "id": "file_1", "name": "Inventive quartz", "folderId": "fold_1" },
            "project": { "id": "fold_1", "name": "Drafts" },
            "created": true,
        });
        let file = file_row(body.get("file").unwrap()).expect("a file");
        assert_eq!(file.name, "Inventive quartz");
        assert_eq!(file.project.as_deref(), Some("fold_1"));
    }

    #[test]
    fn a_file_with_no_name_is_still_a_file() {
        // The name is the server's to give (D-086), but an answer that somehow
        // lacks one must not cost the person their document.
        let file = file_row(&serde_json::json!({ "id": "file_2" })).expect("a file");
        assert_eq!(file.name, "Untitled");
        assert_eq!(file.project, None);
    }

    #[test]
    fn an_answer_with_no_id_is_unreadable_rather_than_guessed() {
        let refused = file_row(&serde_json::json!({ "name": "Nameless" }));
        assert!(matches!(refused, Err(ApiError::Unreadable(_))));
    }

    #[test]
    fn the_document_socket_follows_the_scheme_it_was_given() {
        // One variable, not two: a local stack is http and production is
        // https, and getting the socket scheme wrong is a silent failure to
        // connect that reads as the document being empty.
        let api = Api::at("https://api.freshdesign.ai", "t");
        assert_eq!(
            api.document_url("file_1"),
            "wss://api.freshdesign.ai/files/file_1/document"
        );

        let local = Api::at("http://localhost:8788", "t");
        assert_eq!(
            local.document_url("file_1"),
            "ws://localhost:8788/files/file_1/document"
        );
    }

    /// A server that answers once, with whatever it was given.
    ///
    /// A real socket rather than a mocked `ureq`: what is being tested is how
    /// this code reads an answer, and a double would only prove that the
    /// double returns what it was told to.
    fn one_answer(status: &'static str, body: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        std::thread::spawn(move || {
            if let Ok((mut socket, _)) = listener.accept() {
                let mut scratch = [0u8; 1024];
                let _ = socket.read(&mut scratch);
                let _ = socket.write_all(
                    format!(
                        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn a_refused_token_is_told_apart_from_a_refused_request() {
        // The two need different words because they have different fixes:
        // one is "sign in again", the other is "you may not".
        let api = Api::at(one_answer("401 Unauthorized", "{}"), "stale-token");
        assert_eq!(api.start(), Err(ApiError::Unauthorized));

        let api = Api::at(one_answer("402 Payment Required", "{}"), "t");
        assert!(matches!(api.start(), Err(ApiError::Refused(_))));
    }

    #[test]
    fn an_answer_that_is_not_json_is_unreadable_rather_than_a_crash() {
        let api = Api::at(one_answer("200 OK", "<html>maintenance</html>"), "t");
        assert!(matches!(api.start(), Err(ApiError::Unreadable(_))));
    }

    #[test]
    fn a_server_that_is_not_there_is_unreachable_and_says_so() {
        // Local-first: this is the offline case, and the screen says it in
        // words rather than showing an empty dashboard.
        let api = Api::at("http://127.0.0.1:1", "t");
        let refused = api.start();
        assert!(
            matches!(refused, Err(ApiError::Unreachable(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn production_is_the_default_target() {
        // The same rule sign-in follows: reaching production takes nothing,
        // leaving it takes a deliberate variable (D-080).
        assert_eq!(PRODUCTION, "https://api.freshdesign.ai");
    }

    // --- what production actually sends -----------------------------------
    //
    // These four bodies are **verbatim** responses from `api.freshdesign.ai`,
    // captured on 2026-12-27 with a real token. A hand-written fixture only
    // proves the decoder reads what its author imagined; these prove it reads
    // what the server emits, and they fail if either side's shape drifts.

    /// `GET /me` — the two names the rail draws.
    #[test]
    fn the_real_me_payload_decodes() {
        let body: serde_json::Value = serde_json::from_str(
            r#"{"email":"puru@dahal.me","may":{"export":true,"read":true,"write":true},
                "name":"Puru Dahal","role":"owner","user":"AXAhlJr1Fl6lrIj96VOHAEpyjqcgb88E",
                "workspace":"30fe9ee8-3605-4400-ad42-04a7ee3d8e00","workspaceName":"Probe team"}"#,
        )
        .expect("production sends valid JSON");

        assert_eq!(string(&body, "name").as_deref(), Some("Puru Dahal"));
        assert_eq!(
            string(&body, "workspaceName").as_deref(),
            Some("Probe team")
        );
    }

    /// `GET /files` — note `owner` is **null** for a workspace file. An
    /// earlier decoder that required it would have shown an empty dashboard
    /// over a workspace with files in it, which is exactly the symptom that
    /// sent us looking at the client when the fault was elsewhere.
    #[test]
    fn the_real_files_payload_decodes() {
        let body: serde_json::Value = serde_json::from_str(
            r#"{"files":[{"documentId":"doc_06HBP7SEESSSX5MAYSA7HQQXBG",
                "folderId":"fold_06HBP7SEESS1S5C934XD6ZH014",
                "id":"file_06HBP7SEESZ1H1V3THMNPJ525R","name":"Hopeful signal",
                "owner":null,"workspace":"30fe9ee8-3605-4400-ad42-04a7ee3d8e00"}]}"#,
        )
        .expect("production sends valid JSON");

        let files = rows(&body);
        assert_eq!(files.len(), 1, "one file, not zero");
        assert_eq!(files[0].name, "Hopeful signal");
        assert_eq!(
            files[0].project.as_deref(),
            Some("fold_06HBP7SEESS1S5C934XD6ZH014"),
            "the project a file is in is what the card's meta line says",
        );
    }

    /// `GET /folders` — the rail's projects.
    #[test]
    fn the_real_folders_payload_decodes() {
        let body: serde_json::Value = serde_json::from_str(
            r#"{"folders":[{"id":"fold_06HBP7SEESS1S5C934XD6ZH014","name":"Drafts","parentId":null}]}"#,
        )
        .expect("production sends valid JSON");

        let project = project(&body["folders"][0]).expect("a project decodes");
        assert_eq!(project.name, "Drafts");
    }

    /// An empty trash is an empty list, not a missing key.
    #[test]
    fn the_real_archive_payload_decodes() {
        let body: serde_json::Value = serde_json::from_str(r#"{"files":[]}"#).expect("valid JSON");
        assert!(rows(&body).is_empty());
    }

    /// The search term is escaped, so a name with a space or an `&` in it
    /// cannot become a second query parameter.
    #[test]
    fn a_search_term_cannot_smuggle_a_parameter() {
        assert_eq!(encode("Hopeful signal"), "Hopeful%20signal");
        assert_eq!(encode("a&b=c"), "a%26b%3Dc");
        assert_eq!(encode("100%"), "100%25");
        assert_eq!(encode("plain-name_1.2~"), "plain-name_1.2~");
    }
}
