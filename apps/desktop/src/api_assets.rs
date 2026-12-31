//! The asset client: image bytes up, image bytes back (0045).
//!
//! Split from `api.rs` at the 800-line cap, like the comment client. Same
//! rules: blocking `ureq` on a worker thread, never on the UI thread.
//!
//! These are the only two calls in the desktop that move raw bytes rather
//! than JSON, which is why they do not go through `request`: an image body
//! read into a `String` is the lossy path the server's own tests exist to
//! refuse.

use super::{Api, ApiError};

impl Api {
    /// `POST /files/:id/assets`: the raw body with its content type.
    ///
    /// Returns the content-addressed name and the size the server recorded.
    /// The name is also computable offline (`doc::assets::name_for`), and
    /// the two always agree because both call the same function; the reply
    /// is used to *confirm* the upload, not to learn the name.
    pub(crate) fn upload_asset(
        &self,
        file: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<(String, u64), ApiError> {
        let url = format!("{}/files/{file}/assets", self.base);
        let sent = self
            .agent()
            .post(&url)
            .header("authorization", &self.bearer())
            .header("content-type", content_type)
            .send(bytes);
        let reply = self.read(sent)?;
        let name = reply
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ApiError::Unreadable("an upload reply without a name".to_owned()))?
            .to_owned();
        let size = reply
            .get("size")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(bytes.len() as u64);
        Ok((name, size))
    }

    /// `GET /files/:id/assets/:name`: the bytes, for a cache miss.
    ///
    /// The cache is the normal path; this runs when a document arrives
    /// referencing an asset some other machine uploaded.
    pub(crate) fn fetch_asset(&self, file: &str, name: &str) -> Result<Vec<u8>, ApiError> {
        let url = format!("{}/files/{file}/assets/{name}", self.base);
        let sent = self
            .agent()
            .get(&url)
            .header("authorization", &self.bearer())
            .call();
        let mut response = match sent {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(401 | 403)) => return Err(ApiError::Unauthorized),
            Err(ureq::Error::StatusCode(code)) => {
                return Err(ApiError::Refused(format!("Fresh refused that ({code}).")));
            }
            Err(e) => return Err(ApiError::Unreachable(e.to_string())),
        };
        response
            .body_mut()
            .read_to_vec()
            .map_err(|e| ApiError::Unreadable(e.to_string()))
    }
}
