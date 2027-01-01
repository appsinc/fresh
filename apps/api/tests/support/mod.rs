//! The live stack, as a test fixture.
//!
//! **`apps/api` had no tests at all** before this file, against an `AGENTS.md`
//! rule naming both real Postgres and a real Durable Object. The reason was
//! mechanical rather than philosophical: running the Worker took four manual
//! steps nobody had written down, so there was nothing to test against.
//! `just dev-up` is now the one step, and this is what talks to it.
//!
//! Nothing here is mocked. `wrangler dev` runs a **real** Durable Object on
//! SQLite, Hyperdrive points at the **real** Postgres in `docker/compose.yml`,
//! and tokens are minted by the **real** `apps/auth`. A mocked DO proves
//! nothing about what we ship.
//!
//! # Why a hand-written HTTP client
//!
//! Everything here is plaintext loopback, so a client is a `TcpStream`, a
//! request line and a `Content-Length`. Pulling `reqwest` would add a TLS stack
//! and a dependency tree to a workspace that deliberately has neither, to talk
//! to `127.0.0.1`.
//!
//! # Why this fails rather than skips
//!
//! A silently skipped integration suite reads exactly like a passing one
//! (`AGENTS.md`). If the stack is not up these panic and name the command that
//! starts it, which is the same thing `crates/store`'s tests do about Postgres.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub(crate) const API: &str = "127.0.0.1:8788";
pub(crate) const AUTH: &str = "127.0.0.1:8787";

/// One HTTP response.
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: String,
    /// The body as it arrived. `body` is a lossy string view of the same
    /// bytes, which every JSON route tolerates and an image route does not:
    /// the asset round-trip compares these, byte for byte.
    pub(crate) bytes: Vec<u8>,
}

impl Reply {
    /// Parse the body as JSON. Panics with the body when it is not.
    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("expected JSON, got {}: {}", e, self.body))
    }

    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Every `set-cookie`, joined into one `cookie` header value.
    pub(crate) fn cookies(&self) -> String {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
            .filter_map(|(_, v)| v.split(';').next())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

/// A request under construction.
pub(crate) struct Call {
    host: &'static str,
    method: &'static str,
    path: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
}

impl Call {
    pub(crate) fn get(host: &'static str, path: impl Into<String>) -> Self {
        Self::new(host, "GET", path)
    }

    pub(crate) fn post(host: &'static str, path: impl Into<String>) -> Self {
        Self::new(host, "POST", path)
    }

    pub(crate) fn delete(host: &'static str, path: impl Into<String>) -> Self {
        Self::new(host, "DELETE", path)
    }

    /// Renaming is a `PATCH`, and until the dashboard needed one the harness
    /// could not make the request at all — which is part of why ten routes
    /// reached production untested.
    pub(crate) fn patch(host: &'static str, path: impl Into<String>) -> Self {
        Self::new(host, "PATCH", path)
    }

    fn new(host: &'static str, method: &'static str, path: impl Into<String>) -> Self {
        Self {
            host,
            method,
            path: path.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub(crate) fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_owned(), value.into()));
        self
    }

    pub(crate) fn bearer(self, token: &str) -> Self {
        self.header("authorization", format!("Bearer {token}"))
    }

    pub(crate) fn json(mut self, value: &serde_json::Value) -> Self {
        self.headers
            .push(("content-type".to_owned(), "application/json".to_owned()));
        self.body = Some(value.to_string().into_bytes());
        self
    }

    /// A raw body with its content type: what an image upload sends.
    pub(crate) fn raw(mut self, content_type: &str, bytes: Vec<u8>) -> Self {
        self.headers
            .push(("content-type".to_owned(), content_type.to_owned()));
        self.body = Some(bytes);
        self
    }

    /// Send it. Panics if the stack is not reachable, naming how to start it.
    pub(crate) fn send(self) -> Reply {
        let mut stream = TcpStream::connect(self.host).unwrap_or_else(|e| {
            panic!(
                "the local stack is required for these tests — run `just dev-up`. \
                 ({} is unreachable: {e})",
                self.host
            )
        });
        // Generous: a cold Durable Object and a first Hyperdrive connection are
        // both slow, and a flaky timeout reads as a product bug.
        let timeout = Some(Duration::from_secs(30));
        stream.set_read_timeout(timeout).expect("read timeout");
        stream.set_write_timeout(timeout).expect("write timeout");

        let mut request = format!(
            "{} {} HTTP/1.1\r\nhost: {}\r\nconnection: close\r\n",
            self.method, self.path, self.host
        );
        for (name, value) in &self.headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        // The head is text; the body is bytes. Joining them as a `String`
        // would mangle an image body, and the asset round-trip compares bytes.
        let mut wire = {
            match &self.body {
                Some(body) => request.push_str(&format!("content-length: {}\r\n\r\n", body.len())),
                None => request.push_str("content-length: 0\r\n\r\n"),
            }
            request.into_bytes()
        };
        if let Some(body) = self.body {
            wire.extend_from_slice(&body);
        }

        stream.write_all(&wire).expect("write request");
        stream.flush().expect("flush");

        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("read response");
        parse(&raw)
    }
}

fn parse(raw: &[u8]) -> Reply {
    // Split on bytes, not on a lossy string: the offset of `\r\n\r\n` in a
    // lossy view drifts whenever the body starts with invalid UTF-8, and an
    // image body usually does.
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no header/body split in: {}", String::from_utf8_lossy(raw)));
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let bytes = raw[split + 4..].to_vec();

    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("no status in {status_line:?}"));

    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect();

    Reply {
        status,
        headers,
        // `connection: close` means no chunking from either Worker, so the
        // body is whatever is left. If that ever stops being true this will
        // fail loudly rather than silently truncate.
        body: String::from_utf8_lossy(&bytes).into_owned(),
        bytes,
    }
}

/// A signed-in person: their id, and a token `apps/api` accepts.
pub(crate) struct Account {
    pub(crate) user_id: String,
    pub(crate) token: String,
    pub(crate) email: String,
    pub(crate) cookie: String,
}

/// Sign up through the **real** `apps/auth` and exchange the session for a token.
///
/// The whole chain, not a shortcut: a forged token would prove only that we can
/// forge one, and the signature, audience and `kid` lookup are exactly what
/// `apps/api` is being tested for.
pub(crate) fn account(label: &str) -> Account {
    let email = format!("{label}-{}@example.test", unique());
    let signed_up = Call::post(AUTH, "/api/auth/sign-up/email")
        .json(&serde_json::json!({
            "email": email,
            "password": "correct-horse-battery-staple",
            "name": "Test Person",
        }))
        .send();
    assert!(
        signed_up.status < 400,
        "sign-up failed: {} {}",
        signed_up.status,
        signed_up.body
    );

    let user_id = signed_up.json()["user"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no user id in {}", signed_up.body))
        .to_owned();

    let cookie = signed_up.cookies();
    let token = token_for(&cookie);
    Account {
        user_id,
        token,
        email,
        cookie,
    }
}

/// Exchange a session cookie for an API token.
pub(crate) fn token_for(cookie: &str) -> String {
    let reply = Call::get(AUTH, "/api/auth/token")
        .header("cookie", cookie)
        .send();
    assert_eq!(reply.status, 200, "token exchange: {}", reply.body);
    reply.json()["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no token in {}", reply.body))
        .to_owned()
}

/// A value unique within one test run, for addresses and names.
/// A valid resource id, different on every run.
///
/// **Not a constant.** These tests write to a database that outlives them, so
/// a hardcoded id passes once and then collides with its own leftovers — which
/// is exactly how the three idempotency tests went green here and red in CI.
/// The shape has to be real, because the route ignores anything that is not
/// one of our ids and mints its own instead.
pub(crate) fn fresh_id(prefix: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    // Crockford base32, as `crates/ids` emits: 26 characters after the prefix.
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
        + u128::from(COUNTER.fetch_add(1, Ordering::Relaxed));
    let body: String = (0..26)
        .map(|i| ALPHABET[((n >> (i * 5)) & 0x1f) as usize] as char)
        .collect();
    format!("{prefix}_{body}")
}

pub(crate) fn unique() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    format!("{nanos:x}{:04x}", COUNTER.fetch_add(1, Ordering::Relaxed))
}
