//! Browser OAuth 2.1 PKCE redirect flow for `wasm32` (`app.freshdesign.ai`).
//!
//! Uses the first-party web public client (`FIRST_PARTY_WEB_CLIENT_ID`),
//! storing PKCE verifier and state in `sessionStorage` across the redirect and
//! the refresh token in `localStorage` across browser sessions.

use std::sync::mpsc::Receiver;

use crate::auth::{
    AuthError, FIRST_PARTY_WEB_CLIENT_ID, Session, authorize_url, base_url, pkce, random_b64,
    resource, session_from,
};
use crate::host::http::{HttpReq, fetch_raw, spawn_async};
use crate::host::storage_web::{
    local_get, local_remove, local_set, session_get, session_remove, session_set,
};
use crate::signin::Provider;

const KEY_OAUTH_STATE: &str = "fresh_oauth_state";
const KEY_OAUTH_VERIFIER: &str = "fresh_oauth_verifier";
const KEY_OAUTH_REDIRECT: &str = "fresh_oauth_redirect";
const KEY_REFRESH_TOKEN: &str = "fresh_refresh_token";
const KEY_ACCESS_TOKEN: &str = "fresh_access_token";
const KEY_EXPIRES_AT: &str = "fresh_expires_at";

/// Start OAuth 2.1 sign-in by redirecting the browser window to `auth.freshdesign.ai`.
pub(crate) fn start_sign_in_web(provider: Provider) -> Result<(), AuthError> {
    let window = web_sys::window().ok_or_else(|| AuthError::Local("no browser window".into()))?;
    let origin = window
        .location()
        .origin()
        .map_err(|_| AuthError::Local("could not read page origin".into()))?;
    let redirect = format!("{origin}/");

    let (verifier, challenge) = pkce();
    let state = random_b64(16);

    session_set(KEY_OAUTH_STATE, &state).map_err(AuthError::Local)?;
    session_set(KEY_OAUTH_VERIFIER, &verifier).map_err(AuthError::Local)?;
    session_set(KEY_OAUTH_REDIRECT, &redirect).map_err(AuthError::Local)?;

    let url = authorize_url(
        &base_url(),
        FIRST_PARTY_WEB_CLIENT_ID,
        &redirect,
        &challenge,
        &state,
        provider,
    );
    window
        .location()
        .assign(&url)
        .map_err(|_| AuthError::Local("could not navigate to sign-in".into()))
}

/// Complete an OAuth redirect callback if `?code=` is present, or refresh a saved session.
pub(crate) fn resume_async(waker: Option<rune::Waker>) -> Receiver<Result<Session, AuthError>> {
    spawn_async(waker, async move { resume_flow().await })
}

async fn resume_flow() -> Result<Session, AuthError> {
    let callback = read_callback_params();
    if let Some(cb) = callback {
        clear_url_query();
        let expected_state = session_get(KEY_OAUTH_STATE);
        let verifier = session_get(KEY_OAUTH_VERIFIER);
        let redirect = session_get(KEY_OAUTH_REDIRECT);
        session_remove(KEY_OAUTH_STATE);
        session_remove(KEY_OAUTH_VERIFIER);
        session_remove(KEY_OAUTH_REDIRECT);

        if let Some(err) = cb.error {
            return Err(AuthError::Server(err));
        }
        if cb.state.is_none() || cb.state != expected_state {
            return Err(AuthError::StateMismatch);
        }
        let code = cb.code.ok_or(AuthError::Abandoned)?;
        let verifier = verifier.ok_or_else(|| {
            AuthError::Local("missing PKCE verifier in sessionStorage".to_owned())
        })?;
        let redirect = redirect.unwrap_or_else(default_redirect_uri);
        let session = exchange_code(&code, &verifier, &redirect).await?;
        save_session(&session);
        return Ok(session);
    }

    let Some(refresh_token) = local_get(KEY_REFRESH_TOKEN) else {
        return Err(AuthError::Abandoned);
    };

    match refresh_token_request(&refresh_token, None).await {
        Ok(session) => {
            save_session(&session);
            Ok(session)
        }
        Err(AuthError::Server(_)) => {
            clear_session();
            Err(AuthError::Abandoned)
        }
        Err(other) => Err(other),
    }
}

/// Switch active workspace and re-mint the access token on the web client.
pub(crate) async fn switch_workspace_web(
    token: &str,
    workspace: &str,
) -> Result<Session, AuthError> {
    let base = base_url();
    let activate_req =
        HttpReq::new("POST", format!("{base}/workspaces/{workspace}/activate")).bearer(token);
    let resp = fetch_raw(activate_req).await.map_err(AuthError::Server)?;
    if !(200..300).contains(&resp.status) {
        return Err(AuthError::Server(format!(
            "workspace activation failed ({})",
            resp.status
        )));
    }

    let stored = local_get(KEY_REFRESH_TOKEN)
        .ok_or_else(|| AuthError::Local("this browser is not signed in".to_owned()))?;
    let session = refresh_token_request(&stored, Some(workspace)).await?;
    save_session(&session);
    Ok(session)
}

/// Clear every persisted auth key in `localStorage` and `sessionStorage`.
pub(crate) fn clear_session() {
    local_remove(KEY_REFRESH_TOKEN);
    local_remove(KEY_ACCESS_TOKEN);
    local_remove(KEY_EXPIRES_AT);
    session_remove(KEY_OAUTH_STATE);
    session_remove(KEY_OAUTH_VERIFIER);
    session_remove(KEY_OAUTH_REDIRECT);
}

fn save_session(session: &Session) {
    let _ = local_set(KEY_ACCESS_TOKEN, &session.access_token);
    let _ = local_set(KEY_EXPIRES_AT, &session.expires_at.to_string());
    if let Some(refresh) = &session.refresh_token {
        let _ = local_set(KEY_REFRESH_TOKEN, refresh);
    }
}

async fn exchange_code(code: &str, verifier: &str, redirect: &str) -> Result<Session, AuthError> {
    let resource_id = resource();
    let req = HttpReq::new("POST", format!("{}/api/auth/oauth2/token", base_url())).form_body(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect),
        ("client_id", FIRST_PARTY_WEB_CLIENT_ID),
        ("code_verifier", verifier),
        ("resource", &resource_id),
    ]);
    let resp = fetch_raw(req).await.map_err(AuthError::Server)?;
    let json = resp.json().map_err(AuthError::Server)?;
    if !(200..300).contains(&resp.status) {
        let msg = json
            .get("error_description")
            .or_else(|| json.get("error"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("token exchange failed");
        return Err(AuthError::Server(msg.to_owned()));
    }
    session_from(&json, None)
}

async fn refresh_token_request(
    refresh_token: &str,
    workspace: Option<&str>,
) -> Result<Session, AuthError> {
    let resource_id = resource();
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", FIRST_PARTY_WEB_CLIENT_ID),
        ("resource", &resource_id),
    ];
    if let Some(ws) = workspace {
        form.push(("workspace", ws));
    }
    let req =
        HttpReq::new("POST", format!("{}/api/auth/oauth2/token", base_url())).form_body(&form);
    let resp = fetch_raw(req).await.map_err(AuthError::Server)?;
    let json = resp.json().map_err(AuthError::Server)?;
    if !(200..300).contains(&resp.status) {
        let msg = json
            .get("error_description")
            .or_else(|| json.get("error"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("token refresh failed");
        return Err(AuthError::Server(msg.to_owned()));
    }
    session_from(&json, Some(refresh_token.to_owned()))
}

struct CallbackParams {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

fn read_callback_params() -> Option<CallbackParams> {
    let search = web_sys::window()?.location().search().ok()?;
    if search.is_empty() {
        return None;
    }
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    let code = params.get("code");
    let state = params.get("state");
    let error = params.get("error");
    if code.is_none() && error.is_none() {
        return None;
    }
    Some(CallbackParams { code, state, error })
}

fn clear_url_query() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let path = window
        .location()
        .pathname()
        .unwrap_or_else(|_| "/".to_owned());
    if let Ok(history) = window.history() {
        let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&path));
    }
}

fn default_redirect_uri() -> String {
    web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .map_or_else(
            || "https://app.freshdesign.ai/".to_owned(),
            |origin| format!("{origin}/"),
        )
}
