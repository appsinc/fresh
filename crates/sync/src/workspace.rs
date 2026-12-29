//! The dashboard's ear: a socket that says when somebody else changed
//! something (D-098).
//!
//! # Why it is not [`NativeSocket`](crate::NativeSocket)
//!
//! That one carries the document protocol both ways, with a queue, a log
//! replay and a merge behind it. This one receives three possible words and
//! sends nothing. Reusing the document socket would mean generalising it over
//! its message type to serve a client that does not need any of the machinery
//! that makes it worth having.
//!
//! # It reconnects, because the useful case is the long-lived one
//!
//! A dashboard is open for hours. Wi-Fi drops, a laptop sleeps, a Worker is
//! redeployed. A feed that gave up on the first close would be a feature that
//! works until the first inconvenience, which is worse than not having it:
//! the screen would look live and quietly stop being so.
//!
//! The backoff is capped and jittered. Capped because a dashboard that
//! reconnects every half hour after a long outage is not live; jittered
//! because every client in a workspace is disconnected by the same deploy at
//! the same instant, and a fixed delay would bring them all back together.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use docwire::Slice;
use docwire::WorkspaceMessage;
use tungstenite::client::IntoClientRequest;

/// The first delay after a drop, and the ceiling it doubles towards.
const FIRST_RETRY: Duration = Duration::from_millis(500);
const MAX_RETRY: Duration = Duration::from_secs(20);

/// How long a read waits before the thread checks whether it should stop.
const TICK: Duration = Duration::from_millis(500);

#[derive(Debug, Default)]
struct Shared {
    /// Slices that changed and have not been collected yet.
    pending: Mutex<Vec<Slice>>,
    open: AtomicBool,
    stop: AtomicBool,
}

/// A live feed of "something in your workspace changed".
///
/// Cloneable handles are deliberately absent: one dashboard, one feed, and
/// the UI thread owns it. Dropping it closes the socket.
#[derive(Debug)]
pub struct WorkspaceFeed {
    shared: Arc<Shared>,
}

impl Drop for WorkspaceFeed {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }
}

impl WorkspaceFeed {
    /// Listen to `url`, authorizing with `bearer`.
    ///
    /// Returns as soon as the thread is spawned. Until the socket is open
    /// `is_open` is false, which is the same state as a dropped connection
    /// and is handled the same way: the dashboard is simply not live yet, and
    /// a manual refresh still works.
    #[must_use]
    pub fn connect(url: &str, bearer: Option<&str>, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        let target = url.to_owned();
        let credential = bearer.map(ToOwned::to_owned);

        let spawned = std::thread::Builder::new()
            .name("fresh-workspace-feed".to_owned())
            .spawn(move || run(&target, credential.as_deref(), &worker, &wake));
        if spawned.is_err() {
            // No thread means no feed. Nothing else changes: the dashboard
            // stays on its manual refresh, which is where it was before.
            shared.open.store(false, Ordering::SeqCst);
        }
        Self { shared }
    }

    /// A feed that is not connected to anything.
    ///
    /// What the app holds before sign-in, so the field is never an `Option`
    /// that every caller has to unwrap.
    #[must_use]
    pub fn idle() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
        }
    }

    /// Whether the socket is up right now.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::SeqCst)
    }

    /// Everything that changed since the last call, each slice once.
    ///
    /// **Deduplicated, because a burst is one refetch.** Ten files renamed in
    /// a script is ten messages and one list to fetch; answering each
    /// separately would turn a colleague's bulk edit into ten round trips per
    /// watching client.
    pub fn drain(&self) -> Vec<Slice> {
        let mut pending = self
            .shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut out = core::mem::take(&mut *pending);
        out.sort_unstable_by_key(|s| format!("{s:?}"));
        out.dedup();
        out
    }
}

fn run(url: &str, bearer: Option<&str>, shared: &Arc<Shared>, wake: &(impl Fn() + ?Sized)) {
    let mut backoff = FIRST_RETRY;
    while !shared.stop.load(Ordering::SeqCst) {
        match dial(url, bearer) {
            Ok(mut socket) => {
                shared.open.store(true, Ordering::SeqCst);
                wake();
                backoff = FIRST_RETRY;
                pump(&mut socket, shared, wake);
                shared.open.store(false, Ordering::SeqCst);
                wake();
            }
            Err(_) => {
                shared.open.store(false, Ordering::SeqCst);
            }
        }
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(jittered(backoff));
        backoff = (backoff * 2).min(MAX_RETRY);
    }
}

/// Read until the socket closes.
fn pump(
    socket: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    shared: &Arc<Shared>,
    wake: &(impl Fn() + ?Sized),
) {
    while !shared.stop.load(Ordering::SeqCst) {
        match socket.read() {
            Ok(tungstenite::Message::Text(text)) => {
                let Ok(WorkspaceMessage::Changed { kind }) =
                    serde_json::from_str::<WorkspaceMessage>(&text)
                else {
                    // A message this build does not understand is ignored
                    // rather than treated as a change: refetching on a word
                    // we cannot read would be guessing.
                    continue;
                };
                shared
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(kind);
                wake();
            }
            Ok(tungstenite::Message::Close(_)) => return,
            // A ping, a pong, a binary frame: nothing this protocol uses.
            Ok(_) => {}
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(_) => return,
        }
    }
}

fn dial(
    url: &str,
    bearer: Option<&str>,
) -> Result<
    tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    tungstenite::Error,
> {
    let mut request = url.into_client_request()?;
    if let Some(token) = bearer
        && let Ok(value) = format!("Bearer {token}").parse()
    {
        request.headers_mut().insert("authorization", value);
    }
    let (socket, _) = tungstenite::connect(request)?;
    // Without a read timeout, `read` blocks forever and the thread can never
    // notice that it has been asked to stop. The same reason `native.rs`
    // sets one.
    // **The timeout is what lets the thread notice it should stop.** Without
    // one `read` blocks until a frame arrives, and a dashboard that is closed
    // during a quiet hour keeps a thread and a socket alive until the server
    // gives up. `native.rs` sets one for the same reason.
    match socket.get_ref() {
        tungstenite::stream::MaybeTlsStream::Plain(stream) => {
            let _ = stream.set_read_timeout(Some(TICK));
        }
        tungstenite::stream::MaybeTlsStream::Rustls(stream) => {
            let _ = stream.get_ref().set_read_timeout(Some(TICK));
        }
        _ => {}
    }
    Ok(socket)
}

/// Up to a quarter off the delay, so a deploy does not bring every client
/// back at the same instant.
fn jittered(base: Duration) -> Duration {
    let mut seed = [0_u8; 1];
    let spread = if getrandom::fill(&mut seed).is_ok() {
        u64::from(seed[0]) % 25
    } else {
        0
    };
    base - (base * u32::try_from(spread).unwrap_or(0)) / 100
}

#[cfg(test)]
mod tests {
    use super::{FIRST_RETRY, MAX_RETRY, Shared, WorkspaceFeed, jittered};
    use docwire::Slice;
    use std::sync::Arc;

    /// **A burst is one refetch.** Ten renames in a script is ten messages
    /// and one list to fetch; answering each would turn a colleague's bulk
    /// edit into ten round trips on every watching client.
    #[test]
    fn a_burst_collapses_to_one_of_each_slice() {
        let feed = WorkspaceFeed::idle();
        {
            let mut pending = feed.shared.pending.lock().expect("lock");
            pending.extend([Slice::Files, Slice::Files, Slice::Team, Slice::Files]);
        }
        let drained = feed.drain();
        assert_eq!(drained.len(), 2);
        assert!(drained.contains(&Slice::Files));
        assert!(drained.contains(&Slice::Team));
    }

    /// Draining takes; a second call sees nothing, so one change cannot cause
    /// a refetch on every frame forever.
    #[test]
    fn draining_empties_the_queue() {
        let feed = WorkspaceFeed::idle();
        feed.shared
            .pending
            .lock()
            .expect("lock")
            .push(Slice::Billing);
        assert_eq!(feed.drain(), vec![Slice::Billing]);
        assert!(feed.drain().is_empty());
    }

    /// An idle feed is not open, and says so rather than pretending.
    #[test]
    fn an_idle_feed_is_closed() {
        assert!(!WorkspaceFeed::idle().is_open());
    }

    /// **The jitter only ever shortens, and never to nothing.** A delay that
    /// could grow past the cap would undo the cap; one that could reach zero
    /// would spin.
    #[test]
    fn the_jitter_stays_inside_its_base() {
        for base in [FIRST_RETRY, MAX_RETRY] {
            for _ in 0..200 {
                let delay = jittered(base);
                assert!(delay <= base, "{delay:?} exceeds {base:?}");
                assert!(
                    delay >= base * 3 / 4,
                    "{delay:?} is less than three quarters"
                );
            }
        }
    }

    /// Dropping the feed tells its thread to stop. Without this a signed-out
    /// session keeps a socket open against a workspace it may no longer be
    /// in.
    #[test]
    fn dropping_asks_the_thread_to_stop() {
        let shared = Arc::new(Shared::default());
        {
            let _feed = WorkspaceFeed {
                shared: Arc::clone(&shared),
            };
        }
        assert!(shared.stop.load(std::sync::atomic::Ordering::SeqCst));
    }
}
