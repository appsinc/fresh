//! Opt-in native smoke test against the live Figma REST API.
//!
//! Run explicitly with:
//! `FIGMA_TOKEN=... FIGMA_FILE_KEY=... cargo test -p import --test figma_live -- --ignored`

#![cfg(not(target_arch = "wasm32"))]

use import::figma::{ApiError, FigmaApi, Image, import_file};
use serde_json::Value;

struct LiveFigmaApi {
    token: String,
    agent: ureq::Agent,
}

impl LiveFigmaApi {
    fn new(token: String) -> Self {
        Self {
            token,
            agent: ureq::Agent::config_builder().build().into(),
        }
    }

    fn get_text(&self, url: &str) -> Result<String, ApiError> {
        let mut response = self
            .agent
            .get(url)
            .header("X-Figma-Token", &self.token)
            .call()
            .map_err(|e| ApiError::new(e.to_string()))?;
        response
            .body_mut()
            .read_to_string()
            .map_err(|e| ApiError::new(e.to_string()))
    }
}

impl FigmaApi for LiveFigmaApi {
    fn file(&mut self, key: &str) -> Result<String, ApiError> {
        self.get_text(&format!("https://api.figma.com/v1/files/{key}"))
    }

    fn image_fills(&mut self, key: &str, refs: &[String]) -> Result<Vec<Image>, ApiError> {
        let body = self.get_text(&format!("https://api.figma.com/v1/files/{key}/images"))?;
        let parsed: Value =
            serde_json::from_str(&body).map_err(|e| ApiError::new(e.to_string()))?;
        let Some(urls) = parsed.pointer("/meta/images").and_then(Value::as_object) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for reference in refs {
            let Some(url) = urls.get(reference).and_then(Value::as_str) else {
                continue;
            };
            let Ok(mut response) = self.agent.get(url).call() else {
                continue;
            };
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("image/png")
                .split(';')
                .next()
                .unwrap_or("image/png")
                .trim()
                .to_owned();
            let Ok(bytes) = response.body_mut().read_to_vec() else {
                continue;
            };
            out.push(Image {
                reference: reference.clone(),
                bytes,
                content_type,
            });
        }
        Ok(out)
    }

    fn rendered_svgs(
        &mut self,
        key: &str,
        ids: &[String],
    ) -> Result<Vec<(String, String)>, ApiError> {
        let joined = ids.join(",");
        let body = self.get_text(&format!(
            "https://api.figma.com/v1/images/{key}?ids={joined}&format=svg"
        ))?;
        let parsed: Value =
            serde_json::from_str(&body).map_err(|e| ApiError::new(e.to_string()))?;
        let Some(urls) = parsed.get("images").and_then(Value::as_object) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for id in ids {
            let Some(url) = urls.get(id).and_then(Value::as_str) else {
                continue;
            };
            if let Ok(mut response) = self.agent.get(url).call()
                && let Ok(svg) = response.body_mut().read_to_string()
            {
                out.push((id.clone(), svg));
            }
        }
        Ok(out)
    }

    fn variables(&mut self, key: &str) -> Result<Option<String>, ApiError> {
        self.get_text(&format!(
            "https://api.figma.com/v1/files/{key}/variables/local"
        ))
        .map(Some)
    }
}

#[test]
#[ignore = "hits the live Figma REST API using FIGMA_TOKEN and FIGMA_FILE_KEY"]
fn imports_a_live_figma_file() {
    let token = std::env::var("FIGMA_TOKEN").expect("FIGMA_TOKEN env var");
    let key = std::env::var("FIGMA_FILE_KEY").expect("FIGMA_FILE_KEY env var");
    let mut api = LiveFigmaApi::new(token);
    let outcome = import_file(&mut api, &key).expect("live import succeeds");
    assert!(
        !outcome.prepared.pages.is_empty(),
        "expected at least one page"
    );
    eprintln!(
        "imported {:?}: {}",
        outcome.prepared.name,
        outcome.prepared.report.headline()
    );
}
