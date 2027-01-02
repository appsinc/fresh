//! The asset client: image bytes up, image bytes back (0045).
//!
//! Split from `api.rs` at the 800-line cap, like the comment client. Uses the
//! cross-platform `host::http` seam so raw binary asset uploads and downloads
//! run identically on native desktop and browser wasm32.

use super::{Api, ApiError};
use crate::host::http::{HttpReq, fetch_raw};

impl Api {
    /// `POST /files/:id/assets`: the raw body with its content type.
    pub(crate) async fn upload_asset_async(
        &self,
        file: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(String, u64), ApiError> {
        let size_fallback = bytes.len() as u64;
        let req = HttpReq::new("POST", format!("{}/files/{file}/assets", self.base))
            .bearer(&self.token)
            .raw_body(bytes, content_type.to_owned());
        let resp = fetch_raw(req).await.map_err(ApiError::Unreachable)?;
        let reply = Self::read_json(resp)?;
        let name = reply
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| ApiError::Unreadable("an upload reply without a name".to_owned()))?
            .to_owned();
        let size = reply
            .get("size")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(size_fallback);
        Ok((name, size))
    }

    /// `GET /files/:id/assets/:name`: the bytes, for a cache miss.
    pub(crate) async fn fetch_asset_async(
        &self,
        file: &str,
        name: &str,
    ) -> Result<Vec<u8>, ApiError> {
        let req = HttpReq::new("GET", format!("{}/files/{file}/assets/{name}", self.base))
            .bearer(&self.token);
        let resp = fetch_raw(req).await.map_err(ApiError::Unreachable)?;
        match resp.status {
            200..=299 => Ok(resp.body),
            401 | 403 => Err(ApiError::Unauthorized),
            code => Err(ApiError::Refused(format!("Fresh refused that ({code})."))),
        }
    }
}
