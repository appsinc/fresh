//! Cross-platform HTTP and async task runner.
//!
//! Native builds run blocking `ureq` calls on a worker thread via
//! `std::thread::spawn` and a single-poll `block_on_sync`. Browser builds run
//! `web_sys::Window::fetch_with_request` on the browser event loop via
//! `wasm_bindgen_futures::spawn_local`. Both deliver their result over a
//! standard `mpsc::Receiver` and wake Rune via `rune::Waker`.

use std::future::Future;
#[cfg(target_arch = "wasm32")]
use std::pin::Pin;
use std::sync::mpsc::Receiver;
use std::task::{Context, Poll};

/// Default request timeout in seconds on native builds.
const DEFAULT_TIMEOUT_SECS: u64 = 20;

/// Platform-independent HTTP request.
#[derive(Debug, Clone)]
pub(crate) struct HttpReq {
    pub(crate) method: &'static str,
    pub(crate) url: String,
    pub(crate) bearer: Option<String>,
    pub(crate) body: Option<Vec<u8>>,
    pub(crate) content_type: Option<&'static str>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) timeout_secs: u64,
}

impl HttpReq {
    pub(crate) fn new(method: &'static str, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            bearer: None,
            body: None,
            content_type: None,
            headers: Vec::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }

    pub(crate) fn bearer(mut self, token: impl Into<String>) -> Self {
        self.bearer = Some(token.into());
        self
    }

    pub(crate) fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub(crate) fn timeout_secs(mut self, secs: u64) -> Self {
        self.timeout_secs = secs;
        self
    }

    pub(crate) fn json_body(mut self, value: &serde_json::Value) -> Self {
        self.body = Some(serde_json::to_vec(value).unwrap_or_default());
        self.content_type = Some("application/json");
        self
    }

    pub(crate) fn form_body(mut self, pairs: &[(&str, &str)]) -> Self {
        let mut encoded = String::new();
        for (i, (k, v)) in pairs.iter().enumerate() {
            if i > 0 {
                encoded.push('&');
            }
            encoded.push_str(&percent_encode(k));
            encoded.push('=');
            encoded.push_str(&percent_encode(v));
        }
        self.body = Some(encoded.into_bytes());
        self.content_type = Some("application/x-www-form-urlencoded");
        self
    }

    pub(crate) fn raw_body(mut self, bytes: Vec<u8>, content_type: String) -> Self {
        self.body = Some(bytes);
        self.headers.push(("content-type".to_owned(), content_type));
        self
    }
}

/// Platform-independent HTTP response.
#[derive(Debug, Clone)]
pub(crate) struct HttpResp {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
    pub(crate) content_type: Option<String>,
}

impl HttpResp {
    pub(crate) fn text(&self) -> Result<String, String> {
        String::from_utf8(self.body.clone()).map_err(|e| e.to_string())
    }

    pub(crate) fn json(&self) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| e.to_string())
    }
}

/// Percent-encode a string using the RFC 3986 unreserved set.
#[must_use]
pub(crate) fn percent_encode(value: &str) -> String {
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

/// Execute one HTTP request, returning status and raw bytes for any HTTP response.
/// Network and transport failures return `Err(message)`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn fetch_raw(req: HttpReq) -> Result<HttpResp, String> {
    fetch_blocking(req)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_blocking(req: HttpReq) -> Result<HttpResp, String> {
    use std::time::Duration;

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(req.timeout_secs)))
        .http_status_as_error(false)
        .build()
        .into();

    let mut headers = req.headers;
    if let Some(token) = req.bearer {
        headers.push(("authorization".to_owned(), format!("Bearer {token}")));
    }
    if let Some(ct) = req.content_type {
        headers.push(("content-type".to_owned(), ct.to_owned()));
    }

    let sent = match (req.method, req.body) {
        ("POST", Some(bytes)) => {
            let mut b = agent.post(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.send(bytes.as_slice())
        }
        ("POST", None) => {
            let mut b = agent.post(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.send_empty()
        }
        ("PATCH", Some(bytes)) => {
            let mut b = agent.patch(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.send(bytes.as_slice())
        }
        ("PATCH", None) => {
            let mut b = agent.patch(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.send_empty()
        }
        ("PUT", Some(bytes)) => {
            let mut b = agent.put(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.send(bytes.as_slice())
        }
        ("DELETE", _) => {
            let mut b = agent.delete(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.call()
        }
        _ => {
            let mut b = agent.get(&req.url);
            for (k, v) in &headers {
                b = b.header(k.as_str(), v.as_str());
            }
            b.call()
        }
    };

    let mut response = sent.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .map(ToOwned::to_owned);
    let body = response
        .body_mut()
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok(HttpResp {
        status,
        body,
        content_type,
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn fetch_raw(req: HttpReq) -> Result<HttpResp, String> {
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    let window = web_sys::window().ok_or_else(|| "no browser window".to_owned())?;
    let init = web_sys::RequestInit::new();
    init.set_method(req.method);
    init.set_mode(web_sys::RequestMode::Cors);

    let headers = web_sys::Headers::new().map_err(js_err)?;
    if let Some(token) = &req.bearer {
        headers
            .set("authorization", &format!("Bearer {token}"))
            .map_err(js_err)?;
    }
    if let Some(ct) = req.content_type {
        headers.set("content-type", ct).map_err(js_err)?;
    }
    for (k, v) in &req.headers {
        headers.set(k, v).map_err(js_err)?;
    }
    init.set_headers(&headers);

    if let Some(bytes) = &req.body {
        let arr = js_sys::Uint8Array::from(bytes.as_slice());
        init.set_body(&arr.into());
    }

    let request = web_sys::Request::new_with_str_and_init(&req.url, &init).map_err(js_err)?;
    let resp_val = JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(js_err)?;
    let response: web_sys::Response = resp_val.dyn_into().map_err(js_err)?;
    let status = response.status();
    let content_type = response.headers().get("content-type").ok().flatten();
    let buf_promise = response.array_buffer().map_err(js_err)?;
    let buf_val = JsFuture::from(buf_promise).await.map_err(js_err)?;
    let body = js_sys::Uint8Array::new(&buf_val).to_vec();

    Ok(HttpResp {
        status,
        body,
        content_type,
    })
}

#[cfg(target_arch = "wasm32")]
fn js_err(val: wasm_bindgen::JsValue) -> String {
    use wasm_bindgen::JsCast;
    val.as_string()
        .or_else(|| val.dyn_ref::<js_sys::Error>().map(|e| e.message().into()))
        .unwrap_or_else(|| "browser network request failed".to_owned())
}

/// Poll an already-ready native future to completion without an async runtime.
///
/// Every native future built on [`fetch_raw`] resolves in a single poll on its
/// worker thread, so a no-op waker is exact and adds zero dependencies.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn block_on_sync<F: Future>(fut: F) -> F::Output {
    let mut fut = core::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = Context::from_waker(waker);
    loop {
        if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

/// Target-aware future bound: `Send + 'static` on native threads, `'static` on wasm32.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) trait HostFuture<T>: Future<Output = T> + Send + 'static {}
#[cfg(not(target_arch = "wasm32"))]
impl<T, F: Future<Output = T> + Send + 'static> HostFuture<T> for F {}

/// Target-aware future bound: `Send + 'static` on native threads, `'static` on wasm32.
#[cfg(target_arch = "wasm32")]
pub(crate) trait HostFuture<T>: Future<Output = T> + 'static {}
#[cfg(target_arch = "wasm32")]
impl<T, F: Future<Output = T> + 'static> HostFuture<T> for F {}

/// Run an async task in the background and wake the shell when its result lands.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spawn_async<T, F>(waker: Option<rune::Waker>, fut: F) -> Receiver<T>
where
    T: Send + 'static,
    F: HostFuture<T>,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = block_on_sync(fut);
        let _ = tx.send(answer);
        if let Some(wake) = waker {
            wake();
        }
    });
    rx
}

/// Run an async task on the browser event loop and wake the shell when it lands.
#[cfg(target_arch = "wasm32")]
pub(crate) fn spawn_async<T, F>(waker: Option<rune::Waker>, fut: F) -> Receiver<T>
where
    T: 'static,
    F: HostFuture<T>,
{
    let (tx, rx) = std::sync::mpsc::channel();
    wasm_bindgen_futures::spawn_local(async move {
        let answer = fut.await;
        let _ = tx.send(answer);
        if let Some(wake) = waker {
            wake();
        }
    });
    rx
}

/// Run a single HTTP request in the background and parse its response.
#[allow(dead_code)]
pub(crate) fn spawn_http<T, F>(waker: Option<rune::Waker>, req: HttpReq, parse: F) -> Receiver<T>
where
    T: Send + 'static,
    F: FnOnce(Result<HttpResp, String>) -> T + Send + 'static,
{
    spawn_async(waker, async move { parse(fetch_raw(req).await) })
}

/// Poll three futures concurrently without unsafe pin projection.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn join3<A, B, C, FA, FB, FC>(a: FA, b: FB, c: FC) -> (A, B, C)
where
    A: Unpin,
    B: Unpin,
    C: Unpin,
    FA: Future<Output = A>,
    FB: Future<Output = B>,
    FC: Future<Output = C>,
{
    struct Join3<FA, FB, FC, A, B, C> {
        fa: Pin<Box<FA>>,
        fb: Pin<Box<FB>>,
        fc: Pin<Box<FC>>,
        ra: Option<A>,
        rb: Option<B>,
        rc: Option<C>,
    }

    impl<FA, FB, FC, A, B, C> Future for Join3<FA, FB, FC, A, B, C>
    where
        A: Unpin,
        B: Unpin,
        C: Unpin,
        FA: Future<Output = A>,
        FB: Future<Output = B>,
        FC: Future<Output = C>,
    {
        type Output = (A, B, C);

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let this = self.get_mut();
            if this.ra.is_none()
                && let Poll::Ready(v) = this.fa.as_mut().poll(cx)
            {
                this.ra = Some(v);
            }
            if this.rb.is_none()
                && let Poll::Ready(v) = this.fb.as_mut().poll(cx)
            {
                this.rb = Some(v);
            }
            if this.rc.is_none()
                && let Poll::Ready(v) = this.fc.as_mut().poll(cx)
            {
                this.rc = Some(v);
            }
            if this.ra.is_some() && this.rb.is_some() && this.rc.is_some() {
                Poll::Ready((
                    this.ra.take().expect("ready"),
                    this.rb.take().expect("ready"),
                    this.rc.take().expect("ready"),
                ))
            } else {
                Poll::Pending
            }
        }
    }

    Join3 {
        fa: Box::pin(a),
        fb: Box::pin(b),
        fc: Box::pin(c),
        ra: None,
        rb: None,
        rc: None,
    }
    .await
}
