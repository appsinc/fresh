//! Document WebSocket and workspace live-feed seam across native and wasm32.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) type DocSocket = sync::NativeSocket;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use sync::WorkspaceFeed;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use sync::workspace::Slice;

#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub(crate) fn doc_offline() -> DocSocket {
    sync::NativeSocket::offline()
}

#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub(crate) fn doc_connect(
    url: &str,
    bearer: Option<&str>,
    waker: Option<rune::Waker>,
) -> DocSocket {
    let mut socket = sync::NativeSocket::connect(url, bearer);
    if let Some(wake) = waker {
        socket.on_message(std::sync::Arc::new(move || wake()));
    }
    socket
}

// ---- wasm32 ----------------------------------------------------------------

#[cfg(target_arch = "wasm32")]
pub(crate) use docwire::Slice;

#[cfg(target_arch = "wasm32")]
fn auth_ws_url(url: &str, bearer: Option<&str>) -> String {
    let Some(token) = bearer else {
        return url.to_owned();
    };
    let sep = if url.contains('?') { '&' } else { '?' };
    format!(
        "{url}{sep}access_token={}",
        crate::host::http::percent_encode(token)
    )
}

#[cfg(target_arch = "wasm32")]
#[derive(Debug)]
pub(crate) enum DocSocket {
    Offline,
    Live(sync::SocketTransport),
}

#[cfg(target_arch = "wasm32")]
impl sync::Transport for DocSocket {
    fn is_open(&self) -> bool {
        match self {
            Self::Offline => false,
            Self::Live(s) => s.is_open(),
        }
    }

    fn send(&mut self, message: &docwire::ClientMessage) -> Result<(), sync::SendError> {
        match self {
            Self::Offline => Err(sync::SendError::Closed),
            Self::Live(s) => s.send(message),
        }
    }

    fn poll(&mut self) -> Vec<sync::ServerMessage> {
        match self {
            Self::Offline => Vec::new(),
            Self::Live(s) => s.poll(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl sync::Reopen for DocSocket {
    fn reopen(&mut self) -> Result<(), String> {
        match self {
            Self::Offline => Ok(()),
            Self::Live(s) => s.reopen(),
        }
    }
}

#[cfg(target_arch = "wasm32")]
#[must_use]
pub(crate) fn doc_offline() -> DocSocket {
    DocSocket::Offline
}

#[cfg(target_arch = "wasm32")]
#[must_use]
pub(crate) fn doc_connect(
    url: &str,
    bearer: Option<&str>,
    waker: Option<rune::Waker>,
) -> DocSocket {
    let full = auth_ws_url(url, bearer);
    match sync::SocketTransport::open(&full) {
        Ok(mut sock) => {
            if let Some(wake) = waker {
                sock.on_message(std::rc::Rc::new(move || wake()));
            }
            DocSocket::Live(sock)
        }
        Err(err) => {
            crate::host::log_warn(&format!("fresh: cannot open document socket: {err}"));
            DocSocket::Offline
        }
    }
}

/// Browser workspace live-change feed over a `WebSocket`.
#[cfg(target_arch = "wasm32")]
pub(crate) struct WorkspaceFeed {
    socket: Option<web_sys::WebSocket>,
    pending: std::rc::Rc<core::cell::RefCell<Vec<Slice>>>,
    _on_message: Option<wasm_bindgen::closure::Closure<dyn FnMut(web_sys::MessageEvent)>>,
}

#[cfg(target_arch = "wasm32")]
impl core::fmt::Debug for WorkspaceFeed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("WorkspaceFeed")
            .field("connected", &self.socket.is_some())
            .field("pending", &self.pending.borrow().len())
            .finish()
    }
}

#[cfg(target_arch = "wasm32")]
impl Drop for WorkspaceFeed {
    fn drop(&mut self) {
        if let Some(sock) = &self.socket {
            let _ = sock.close();
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl WorkspaceFeed {
    #[must_use]
    pub(crate) fn idle() -> Self {
        Self {
            socket: None,
            pending: std::rc::Rc::new(core::cell::RefCell::new(Vec::new())),
            _on_message: None,
        }
    }

    #[must_use]
    pub(crate) fn connect(url: &str, bearer: Option<&str>, wake: impl Fn() + 'static) -> Self {
        use wasm_bindgen::JsCast;
        use wasm_bindgen::closure::Closure;

        let full = auth_ws_url(url, bearer);
        let Ok(socket) = web_sys::WebSocket::new(&full) else {
            return Self::idle();
        };
        let pending = std::rc::Rc::new(core::cell::RefCell::new(Vec::new()));
        let sink = std::rc::Rc::clone(&pending);
        let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
            move |event: web_sys::MessageEvent| {
                let Some(text) = event.data().as_string() else {
                    return;
                };
                if let Ok(docwire::WorkspaceMessage::Changed { kind }) =
                    serde_json::from_str::<docwire::WorkspaceMessage>(&text)
                {
                    sink.borrow_mut().push(kind);
                    wake();
                }
            },
        );
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        Self {
            socket: Some(socket),
            pending,
            _on_message: Some(on_message),
        }
    }

    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn is_open(&self) -> bool {
        self.socket
            .as_ref()
            .is_some_and(|s| s.ready_state() == web_sys::WebSocket::OPEN)
    }

    pub(crate) fn drain(&self) -> Vec<Slice> {
        let mut out = core::mem::take(&mut *self.pending.borrow_mut());
        out.sort_unstable_by_key(|s| format!("{s:?}"));
        out.dedup();
        out
    }
}
