//! Sign-in, against the deployed auth server.
//!
//! The desktop has no browser cookie jar, so it does not get a second auth
//! system: it completes the **same OAuth 2.1 flow an agent harness does**, in
//! the system browser with PKCE and a loopback redirect, and keeps the refresh
//! token in the platform keychain (`0028-auth-and-identity.md`). One flow, two
//! clients.
//!
//! **Production is the default** (D-080). `FRESH_AUTH_URL` overrides it, which
//! is what lets the test harness point at `just dev-up` — a hardcoded constant
//! would fail the tests and a required variable would fail the developer.
//!
//! Three facts about the deployed server, each measured against it rather than
//! assumed, because each one changes the design:
//!
//! - **PKCE is `S256` only**, and the token endpoint accepts
//!   `token_endpoint_auth_method: none`. We are a public client; there is no
//!   secret to ship and nothing to leak from the binary.
//! - **Registration is dynamic** (RFC 7591) and infers `application_type:
//!   native` from a loopback redirect, so we never send a client secret.
//! - **Any loopback port is accepted.** Measured: registering `:51734` and
//!   authorizing `:51735` both reach the sign-in page with the redirect
//!   carried through. So we register **once** and bind an ephemeral port per
//!   launch, rather than re-registering every run.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64ct::{Base64UrlUnpadded, Encoding};
use sha2::{Digest, Sha256};

use crate::signin::Provider;

/// Where the account lives when nobody says otherwise (D-080).
const PRODUCTION: &str = "https://auth.freshdesign.ai";

/// Keychain accounts. Stable strings — renaming one orphans a live session.
const ACCOUNT_CLIENT: &str = "oauth-client-id";
const ACCOUNT_REFRESH: &str = "refresh-token";

/// How long to wait for the person to finish in their browser.
///
/// Generous on purpose: they may be creating an account, confirming an email,
/// or finding a password. Too short reads as "the app is broken".
const BROWSER_TIMEOUT: Duration = Duration::from_secs(300);

/// A signed-in session. The refresh token is the part that outlives the process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Session {
    pub(crate) access_token: String,
    pub(crate) refresh_token: Option<String>,
    /// Unix seconds. Compared against the clock, never counted down.
    pub(crate) expires_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AuthError {
    /// The person closed the browser, or took longer than we wait.
    Abandoned,
    /// The callback did not match the request we made. Treated as hostile.
    StateMismatch,
    /// The server said no, with its own words.
    Server(String),
    /// Network, keychain, or the browser would not open.
    Local(String),
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Abandoned => f.write_str("sign-in was not completed"),
            Self::StateMismatch => f.write_str("the sign-in reply did not match the request"),
            Self::Server(m) => write!(f, "auth server: {m}"),
            Self::Local(m) => write!(f, "{m}"),
        }
    }
}

/// The auth server this build talks to. Production unless told otherwise.
pub(crate) fn base_url() -> String {
    std::env::var("FRESH_AUTH_URL").unwrap_or_else(|_| PRODUCTION.to_owned())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn random_b64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("the OS always has randomness");
    Base64UrlUnpadded::encode_string(&buf)
}

/// A PKCE verifier and its `S256` challenge.
///
/// The verifier never leaves this process; the challenge is what the browser
/// carries. That asymmetry is the whole point — an attacker who intercepts the
/// authorization code cannot spend it without the verifier.
pub(crate) fn pkce() -> (String, String) {
    let verifier = random_b64(32);
    let challenge = Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// Percent-encode everything a query value must not contain literally.
fn q(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The URL the browser is sent to.
pub(crate) fn authorize_url(
    base: &str,
    client_id: &str,
    redirect: &str,
    challenge: &str,
    state: &str,
    provider: Provider,
) -> String {
    // **The hint is a parameter of the authorization request, deliberately.**
    // `authorize` signs every parameter it is handed and names them all in
    // `ba_param`, so this arrives at the sign-in page already proven to have
    // come from us — a forged link cannot choose somebody's provider for them.
    // Measured against better-auth 1.7.31; `apps/auth` has the test that fails
    // if a future version stops signing what it does not recognise.
    let hint = match provider {
        Provider::GitHub => "&fresh_provider=github",
        Provider::Google => "&fresh_provider=google",
        Provider::Any => "",
    };
    format!(
        "{base}/api/auth/oauth2/authorize?response_type=code&client_id={}\
&redirect_uri={}&code_challenge={}&code_challenge_method=S256\
&scope={}&state={}{hint}",
        q(client_id),
        q(redirect),
        q(challenge),
        q("openid profile email offline_access"),
        q(state),
    )
}

/// Pull the authorization code out of the browser's callback request line.
///
/// **`state` is checked before the code is returned.** A reply that does not
/// match the request we made is not a slow browser, it is somebody else's
/// redirect, and spending that code would be the confused-deputy bug the
/// parameter exists to prevent.
pub(crate) fn parse_callback(
    request_line: &str,
    expected_state: &str,
) -> Result<String, AuthError> {
    let target = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| AuthError::Local("unreadable callback".to_owned()))?;
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");

    let mut code = None;
    let mut state = None;
    let mut error = None;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let v = percent_decode(v);
        match k {
            "code" => code = Some(v),
            "state" => state = Some(v),
            "error" => error = Some(v),
            _ => {}
        }
    }

    if let Some(e) = error {
        return Err(AuthError::Server(e));
    }
    if state.as_deref() != Some(expected_state) {
        return Err(AuthError::StateMismatch);
    }
    code.ok_or(AuthError::Abandoned)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What the browser shows once the code is back, so the tab is not left blank.
fn closing_page() -> String {
    // The app raises itself the moment this is served (see `raise`), so the
    // copy says what happened rather than giving the person an instruction.
    // `window.close()` is attempted and expected to fail — a browser only
    // honours it for a tab a script opened — which is why the sentence does
    // not promise it.
    let body = "<!doctype html><meta charset=utf-8><title>Fresh</title>\
<style>body{font:15px -apple-system,system-ui,sans-serif;background:#0D0D0E;color:#ECEDEE;\
display:grid;place-items:center;height:100vh;margin:0}p{color:#A1A1AA;font-size:13px}</style>\
<div><h2>You're signed in.</h2><p>Fresh is open again. You can close this tab.</p></div>\
<script>setTimeout(function(){try{window.close()}catch(e){}},400)</script>";
    format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\n\
content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn respond(mut stream: TcpStream, page: &str) {
    let _ = stream.write_all(page.as_bytes());
    let _ = stream.flush();
}

/// Bind an ephemeral loopback port and wait for the browser to come back.
fn wait_for_code(listener: &TcpListener, expected_state: &str) -> Result<String, AuthError> {
    listener
        .set_nonblocking(false)
        .map_err(|e| AuthError::Local(e.to_string()))?;

    let deadline = std::time::Instant::now() + BROWSER_TIMEOUT;
    for incoming in listener.incoming() {
        if std::time::Instant::now() > deadline {
            return Err(AuthError::Abandoned);
        }
        let stream = incoming.map_err(|e| AuthError::Local(e.to_string()))?;
        let mut line = String::new();
        {
            let mut reader = BufReader::new(&stream);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
        }
        // A browser may fetch /favicon.ico on the same listener. Ignore
        // anything that is not the callback rather than failing the sign-in.
        if !line.contains("/callback") {
            respond(
                stream,
                "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n",
            );
            continue;
        }
        let result = parse_callback(&line, expected_state);
        respond(stream, &closing_page());
        // The browser is in front and the app is behind it. The page says to
        // go back to Fresh, which is a sentence asking the person to do what
        // the computer can do for them — so the app raises itself instead.
        raise();
        return result;
    }
    Err(AuthError::Abandoned)
}

/// The client id this app is built with (D-089).
///
/// **It used to register itself**, once per install, keeping the id in the
/// keychain. That worked for signing in and made switching workspaces
/// impossible: an access token may only be re-minted for another workspace by a
/// **first-party** client, because an agent's consent screen named one
/// workspace and letting its token move would make that screen a lie. A
/// dynamically registered client cannot prove it is first-party — a harness can
/// send the same `client_name`, the same redirects, the same everything.
///
/// So the id is a constant, and `apps/auth` marks that one row with a `metadata`
/// flag no registration body can set (`firstparty.ts`, and `registration.ts`
/// strips the field). The server provisions the row on `authorize`, so this
/// needs no registration call at all.
///
/// **Public on purpose.** This is a public client: no secret,
/// `token_endpoint_auth_method: none`, and PKCE is what makes the flow safe
/// (RFC 8252 §8.5). Shipping the id in the binary is the documented shape for a
/// native app. Being first-party buys nothing except switching workspace —
/// every route is still authorized by the person's own role.
///
/// Asserted as a literal on both sides. Changing it orphans every installed
/// copy of the app, so it must not be a value either side can quietly edit.
pub(crate) const CLIENT_ID: &str = "FreshDesktopFirstPartyClient0001";

/// The client id to authorize with, clearing the per-install one if it is left.
///
/// The old keychain entry is deleted rather than ignored: it names an
/// `oauthClient` row that will never be used again, and leaving a stale
/// credential-shaped value in the keychain is how a future reader concludes
/// there are two client identities.
fn registered_client(_base: &str) -> Result<String, AuthError> {
    if platform::secret::load(ACCOUNT_CLIENT)
        .map_err(local)?
        .is_some()
    {
        let _ = platform::secret::delete(ACCOUNT_CLIENT);
    }
    Ok(CLIENT_ID.to_owned())
}

/// A workspace this person belongs to, and their role in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Membership {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) role: String,
}

/// `GET /workspaces` — every workspace the token's owner belongs to.
///
/// `apps/auth` answers this and `apps/api` cannot: `organization` and `member`
/// are that app's tables and nothing else reads them directly (D-027, D-028).
pub(crate) fn workspaces(token: &str) -> Result<Vec<Membership>, AuthError> {
    let json = get(&format!("{}/workspaces", base_url()), token)?;
    Ok(json
        .get("workspaces")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(membership).collect())
        .unwrap_or_default())
}

/// `POST /workspaces` — create one, with this person as its owner.
pub(crate) fn create_workspace(token: &str, name: &str) -> Result<Membership, AuthError> {
    let mut reply = ureq::post(format!("{}/workspaces", base_url()))
        .header("authorization", &format!("Bearer {token}"))
        .send_json(serde_json::json!({ "name": name }))
        .map_err(server)?;
    let json: serde_json::Value = reply.body_mut().read_json().map_err(server)?;
    json.get("workspace")
        .and_then(membership)
        .ok_or_else(|| AuthError::Server("creating a workspace returned no workspace".to_owned()))
}

/// Switch workspace, and come back with a token for it (D-089).
///
/// Two steps, and the second is the one that matters. `activate` writes the
/// session's active workspace; the **refresh** is what re-mints the access
/// token, because `grant.ts` resolves the `org` claim on the refresh grant
/// exactly as it does on the first one. Nothing here signs a token: there is
/// one function in the system that decides which workspace a token names, and
/// this is not it.
pub(crate) fn switch_workspace(token: &str, workspace: &str) -> Result<Session, AuthError> {
    let base = base_url();
    ureq::post(format!("{base}/workspaces/{workspace}/activate"))
        .header("authorization", &format!("Bearer {token}"))
        .send_empty()
        .map_err(server)?;

    // The refresh token in the keychain, not the access token above: the
    // access token is what proves who is asking, and the refresh token is what
    // buys the new one.
    let stored = platform::secret::load(ACCOUNT_REFRESH)
        .map_err(local)?
        .ok_or_else(|| AuthError::Local("this Mac is not signed in".to_owned()))?;
    let session = refresh(&base, CLIENT_ID, &stored)?;
    if let Some(rotated) = session.refresh_token.as_deref().filter(|r| *r != stored) {
        platform::secret::store(ACCOUNT_REFRESH, rotated).map_err(local)?;
    }
    Ok(session)
}

/// One authenticated GET against `apps/auth`.
pub(crate) fn get(url: &str, token: &str) -> Result<serde_json::Value, AuthError> {
    let mut reply = ureq::get(url)
        .header("authorization", &format!("Bearer {token}"))
        .call()
        .map_err(server)?;
    reply.body_mut().read_json().map_err(server)
}

/// The bundle identifier `cargo xtask app` writes into `Info.plist`.
///
/// Duplicated here rather than shared with `xtask`: `apps/desktop` does not
/// depend on the build tool, and a dependency in that direction to carry one
/// string would be the wrong shape. `raises_the_app_it_is_built_as` asserts
/// they agree.
///
/// **`allow(dead_code)` off macOS and it is not decoration.** `raise` below is
/// the only non-test reader, and its body is `cfg(target_os = "macos")` — so on
/// Linux this const has no user, `-D warnings` turns that into an error, and CI
/// fails on a platform nobody ran. That exact shape has reached CI before
/// (`AGENTS.md`, *Green on your machine is not green*).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const BUNDLE_ID: &str = "ai.freshdesign.fresh";

/// Bring the app to the front, now that the browser has handed the code back.
///
/// **`open -b`, not a window call.** Rune's `focus_window` lives on a `Window`,
/// and this runs on the listener thread with no handle to one — the same seam
/// that keeps the compositor unreachable from a handler (D-005's note in
/// `main.rs`). `open` asks launchd to activate the already-running bundle,
/// which is what the Dock does, and it needs nothing from the browser.
///
/// Best effort on purpose: failing to raise a window must never fail a
/// sign-in that otherwise worked. Unsigned builds run from
/// `target/debug/desktop` with no bundle at all, and that is fine too.
/// **Nothing happens off macOS**, deliberately: `open -b` is a macOS command,
/// and v1 ships macOS (D-026). Windows and Linux get their own way of doing
/// this when they get their own bundles.
fn raise() {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-b", BUNDLE_ID])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

fn local(e: impl std::fmt::Display) -> AuthError {
    AuthError::Local(e.to_string())
}

pub(crate) fn server(e: impl std::fmt::Display) -> AuthError {
    AuthError::Server(e.to_string())
}

/// Turn a token response into a `Session`, keeping the refresh token if one
/// came back. A refresh response may omit it, which means "keep using the one
/// you have" — dropping it there would sign the user out an hour later.
pub(crate) fn session_from(
    json: &serde_json::Value,
    fallback_refresh: Option<String>,
) -> Result<Session, AuthError> {
    let access_token = json
        .get("access_token")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            let msg = json
                .get("error_description")
                .or_else(|| json.get("error"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("no access_token in the reply");
            AuthError::Server(msg.to_owned())
        })?
        .to_owned();

    // **Refuse an opaque token here rather than 401 on every screen.**
    //
    // The authorization server returns a signed token or an opaque one
    // depending on the resource indicator it was sent (see `resource`). When
    // the app sent none it got an opaque string, `crates/apiauth` refused it
    // on every call, and the dashboard rendered itself completely — rail,
    // search, buttons — over a workspace it could not read, saying *This Mac
    // is no longer signed in* to somebody who had just signed in.
    //
    // Nothing was wrong with any of those screens. The failure was three
    // layers away and looked like six broken features, which is exactly the
    // shape of bug worth spending a check on: a token that is not a JWT is
    // not a token this app can use, and saying so at sign-in costs one `if`.
    if access_token.split('.').count() != 3 {
        return Err(AuthError::Server(
            "the server returned a token this app cannot use. \
             This usually means the resource indicator was refused."
                .to_owned(),
        ));
    }

    let refresh_token = json
        .get("refresh_token")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .or(fallback_refresh);

    let expires_in = json
        .get("expires_in")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(900);

    Ok(Session {
        access_token,
        refresh_token,
        expires_at: now_secs().saturating_add(expires_in),
    })
}

/// The RFC 8707 resource indicator every token request must name.
///
/// **Omitting it is why the dashboard was dead.** The authorization server
/// decides between a *signed* access token and an *opaque* one from the
/// resource being asked for: name none, and it hands back an opaque string.
/// `crates/apiauth` verifies a JWT signature and nothing else, so every call
/// the app made — `/me`, `/start`, `/files`, search — came back 401 and the
/// screen said *This Mac is no longer signed in* while the person was, in
/// fact, signed in.
///
/// It is the **MCP** identifier and not the REST origin, because that is the
/// resource the server has registered (`mcp({ resource })` in
/// `apps/auth/src/auth.ts`); asking for the bare origin is refused with
/// `invalid_target: … is not configured`. `apps/api` accepts both audiences,
/// so one indicator serves the REST routes and the MCP endpoint alike.
///
/// Derived from the API base so the local stack works without a second
/// variable to get wrong.
pub(crate) fn resource() -> String {
    format!("{}/mcp", crate::api::base_url())
}

fn exchange(
    base: &str,
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect: &str,
) -> Result<Session, AuthError> {
    let resource = resource();
    let mut reply = ureq::post(format!("{base}/api/auth/oauth2/token"))
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect),
            ("client_id", client_id),
            ("code_verifier", verifier),
            ("resource", &resource),
        ])
        .map_err(server)?;
    let json: serde_json::Value = reply.body_mut().read_json().map_err(server)?;
    session_from(&json, None)
}

fn refresh(base: &str, client_id: &str, refresh_token: &str) -> Result<Session, AuthError> {
    let resource = resource();
    let mut reply = ureq::post(format!("{base}/api/auth/oauth2/token"))
        .send_form([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("resource", &resource),
        ])
        .map_err(server)?;
    let json: serde_json::Value = reply.body_mut().read_json().map_err(server)?;
    session_from(&json, Some(refresh_token.to_owned()))
}

/// Sign in, opening the system browser. **Blocks** until the person finishes
/// or gives up, so callers run it off the UI thread.
pub(crate) fn sign_in(provider: Provider) -> Result<Session, AuthError> {
    let base = base_url();
    let client_id = registered_client(&base)?;

    // Port 0 lets the OS choose, and we read back what it chose. Binding
    // before opening the browser means the listener is already accepting when
    // the redirect arrives — the other order loses fast redirects.
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).map_err(local)?;
    let port = listener.local_addr().map_err(local)?.port();
    let redirect = format!("http://127.0.0.1:{port}/callback");

    let (verifier, challenge) = pkce();
    let state = random_b64(16);

    platform::browser::open(&authorize_url(
        &base, &client_id, &redirect, &challenge, &state, provider,
    ))
    .map_err(local)?;

    let code = wait_for_code(&listener, &state)?;
    let session = exchange(&base, &client_id, &code, &verifier, &redirect)?;

    if let Some(token) = session.refresh_token.as_deref() {
        platform::secret::store(ACCOUNT_REFRESH, token).map_err(local)?;
    }
    Ok(session)
}

/// Resume a session from the keychain without showing a browser.
///
/// `Ok(None)` means nobody has signed in on this machine. A refresh token the
/// server rejects is **discarded**, not retried: a revoked session that keeps
/// failing at launch is worse than one that asks you to sign in again.
pub(crate) fn resume() -> Result<Option<Session>, AuthError> {
    // Two rounds, because two instances race this. Both read the same
    // refresh token; the first to refresh rotates it, and the loser's
    // attempt comes back as a server refusal. Deleting on that refusal —
    // which the first version did — destroyed the token the winner had
    // just stored, and the *next* launch of either instance hit the
    // sign-in gate with a healthy session in the room next door. So a
    // refusal re-reads the store: a token that changed under us is the
    // race (retry with the new one), and only a token that is still the
    // one that failed is a dead session.
    let mut token = match platform::secret::load(ACCOUNT_REFRESH).map_err(local)? {
        Some(token) => token,
        None => return Ok(None),
    };
    let base = base_url();
    let client_id = registered_client(&base)?;

    for _ in 0..2 {
        match refresh(&base, &client_id, &token) {
            Ok(session) => {
                // Rotated tokens must replace the stored one, or the next
                // launch presents a token the server has already retired.
                if let Some(rotated) = session.refresh_token.as_deref().filter(|r| *r != token) {
                    platform::secret::store(ACCOUNT_REFRESH, rotated).map_err(local)?;
                }
                return Ok(Some(session));
            }
            Err(AuthError::Server(_)) => {
                match after_refusal(
                    &token,
                    platform::secret::load(ACCOUNT_REFRESH).map_err(local)?,
                ) {
                    Refusal::RetryWith(current) => token = current,
                    Refusal::Dead => {
                        let _ = platform::secret::delete(ACCOUNT_REFRESH);
                        return Ok(None);
                    }
                }
            }
            Err(other) => return Err(other),
        }
    }
    Ok(None)
}

/// What a refresh refusal means, given what the store holds now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Another instance rotated the token between our read and our refresh:
    /// the race, not a dead session. Try again with theirs.
    RetryWith(String),
    /// The stored token is the one that failed (or is gone): the session is
    /// over, and keeping the corpse would present it on every launch.
    Dead,
}

/// Decide what a server's refusal of `attempted` means. Pure, so the race
/// the two-instance test found stays pinned without a keychain in the test.
pub(crate) fn after_refusal(attempted: &str, stored: Option<String>) -> Refusal {
    match stored {
        Some(current) if current != attempted => Refusal::RetryWith(current),
        _ => Refusal::Dead,
    }
}

/// Forget the session. Keeps the registered client id — it is not a
/// credential, and re-registering on every sign-out litters `oauthClient`.
pub(crate) fn sign_out() -> Result<(), AuthError> {
    platform::secret::delete(ACCOUNT_REFRESH).map_err(local)
}

fn membership(value: &serde_json::Value) -> Option<Membership> {
    let field = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    Some(Membership {
        id: field("id")?,
        name: field("name")?,
        role: field("role").unwrap_or_else(|| "member".to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two instances race `resume`: both read one refresh token, the first
    /// rotates it, the loser's refresh is refused. The refusal must read as
    /// the race while the store holds a different token, and as a dead
    /// session only when it holds the failed one — deleting on every
    /// refusal is how the first version destroyed the winner's token.
    #[test]
    fn a_refusal_is_the_race_unless_the_store_agrees() {
        assert_eq!(
            after_refusal("r1", Some("r2".to_owned())),
            Refusal::RetryWith("r2".to_owned()),
        );
        assert_eq!(after_refusal("r1", Some("r1".to_owned())), Refusal::Dead);
        assert_eq!(after_refusal("r1", None), Refusal::Dead);
    }

    #[test]
    fn a_verifier_and_its_challenge_are_not_the_same_value() {
        let (verifier, challenge) = pkce();
        assert_ne!(
            verifier, challenge,
            "sending the verifier would defeat PKCE"
        );
        // RFC 7636: 43..=128 characters for the verifier.
        assert!(
            (43..=128).contains(&verifier.len()),
            "len {}",
            verifier.len()
        );
        // S256 of 32 bytes, base64url unpadded.
        assert_eq!(challenge.len(), 43);
        assert!(!challenge.contains('='), "unpadded");
        assert!(
            !challenge.contains('+') && !challenge.contains('/'),
            "url alphabet"
        );
    }

    #[test]
    fn two_sign_ins_never_share_a_verifier() {
        assert_ne!(pkce().0, pkce().0);
    }

    #[test]
    fn the_challenge_is_the_sha256_of_the_verifier() {
        let (verifier, challenge) = pkce();
        let expected = Base64UrlUnpadded::encode_string(&Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);
    }

    #[test]
    fn a_callback_yields_its_code() {
        let line = "GET /callback?code=abc123&state=st-1 HTTP/1.1";
        assert_eq!(parse_callback(line, "st-1"), Ok("abc123".to_owned()));
    }

    #[test]
    fn a_reply_for_a_different_request_is_refused() {
        // Somebody else's redirect arriving at our listener. Spending this
        // code is the confused-deputy bug `state` exists to prevent.
        let line = "GET /callback?code=abc123&state=somebody-else HTTP/1.1";
        assert_eq!(parse_callback(line, "st-1"), Err(AuthError::StateMismatch));
    }

    #[test]
    fn a_missing_state_is_refused_rather_than_trusted() {
        let line = "GET /callback?code=abc123 HTTP/1.1";
        assert_eq!(parse_callback(line, "st-1"), Err(AuthError::StateMismatch));
    }

    #[test]
    fn the_servers_error_survives_to_the_caller() {
        let line = "GET /callback?error=access_denied&state=st-1 HTTP/1.1";
        assert_eq!(
            parse_callback(line, "st-1"),
            Err(AuthError::Server("access_denied".to_owned()))
        );
    }

    fn probe(provider: Provider) -> String {
        authorize_url(
            "https://auth.freshdesign.ai",
            "cid",
            "http://127.0.0.1:51734/callback",
            "chal",
            "st",
            provider,
        )
    }

    #[test]
    fn an_authorize_url_carries_pkce_and_the_loopback_redirect() {
        let url = probe(Provider::Any);
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("code_challenge=chal"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A51734%2Fcallback"));
        assert!(
            url.contains("offline_access"),
            "no refresh token without it"
        );
        assert!(!url.contains("client_secret"), "public client");
    }

    #[test]
    fn a_named_provider_rides_the_authorize_request() {
        // The button the person pressed on *this* screen is what decides the
        // page the browser opens on. Asking again in the browser is the seam
        // that makes one product feel like two.
        assert!(probe(Provider::GitHub).contains("fresh_provider=github"));
        assert!(probe(Provider::Google).contains("fresh_provider=google"));
    }

    #[test]
    fn no_provider_means_no_parameter_at_all() {
        // Not `fresh_provider=`, which is a value the server would have to
        // know to ignore. The absent case has to be genuinely absent.
        assert!(!probe(Provider::Any).contains("fresh_provider"));
    }

    #[test]
    fn production_is_the_default_target() {
        // D-080. Only an explicit override leaves production.
        if std::env::var_os("FRESH_AUTH_URL").is_none() {
            assert_eq!(base_url(), "https://auth.freshdesign.ai");
        }
    }
}
