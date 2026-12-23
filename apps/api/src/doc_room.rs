//! One Durable Object per document. Holds the live CRDT and serves editors.
//!
//! Spike scope: prove that DO storage, the WebSocket Hibernation API, and a
//! `crdt`-shaped merge all work from Rust. Not the real implementation.
//!
//! The op shape mirrors D-035 deliberately — last-writer-wins per property, with
//! a fractional index for child order — so that what this proves is what we will
//! actually run, rather than a toy that happens to compile.

use worker::*;

/// Mirrors the closed op set in D-035. A fifth variant is a decision, not a
/// convenience.
enum Op<'a> {
    SetProperty {
        node: &'a str,
        key: &'a str,
        value: &'a str,
        lamport: u64,
    },
}

/// Last-writer-wins by (lamport, actor), which is the tie-break D-035 says must be
/// written down rather than emergent. Ties break on actor id so every replica
/// resolves them identically.
fn wins(incoming: (u64, &str), existing: (u64, &str)) -> bool {
    incoming.0 > existing.0 || (incoming.0 == existing.0 && incoming.1 > existing.1)
}

// worker's State and Env are opaque handles with no Debug, so the workspace lint
// cannot be satisfied here.
#[allow(missing_debug_implementations)]
#[durable_object]
pub struct DocRoom {
    state: State,
    _env: Env,
}

impl DurableObject for DocRoom {
    fn new(state: State, env: Env) -> Self {
        Self { state, _env: env }
    }

    async fn fetch(&self, _req: Request) -> Result<Response> {
        let pair = WebSocketPair::new()?;
        let server = pair.server;

        // Hibernation: the DO sleeps while the socket stays open, so an idle file
        // costs nothing but resumes instantly (0007-cloudflare.md).
        self.state.accept_web_socket(&server);

        Response::from_websocket(pair.client)
    }

    async fn websocket_message(
        &self,
        ws: WebSocket,
        message: WebSocketIncomingMessage,
    ) -> Result<()> {
        let WebSocketIncomingMessage::String(text) = message else {
            return Ok(());
        };

        // Wire format is throwaway: "node.key=value@lamport.actor".
        let Some(op) = parse(&text) else {
            return ws.send_with_str("err:unparsed");
        };

        let Op::SetProperty {
            node,
            key,
            value,
            lamport,
        } = op;
        let slot = format!("{node}.{key}");
        let actor = "spike";

        // DO storage is the CRDT's home. Read, compare, write — the whole point of
        // the spike is that this round-trips from Rust.
        let prior: Option<String> = self.state.storage().get(&slot).await.ok().flatten();
        let keep = match prior.as_deref().and_then(split_stamp) {
            Some((_, l, a)) => wins((lamport, actor), (l, a)),
            None => true,
        };

        if keep {
            self.state
                .storage()
                .put(&slot, format!("{value}@{lamport}.{actor}"))
                .await?;
        }

        let count = self.state.get_websockets().len();
        ws.send_with_str(format!("ok:{slot}={value} kept={keep} peers={count}"))
    }

    async fn websocket_close(
        &self,
        _ws: WebSocket,
        _code: usize,
        _reason: String,
        _clean: bool,
    ) -> Result<()> {
        Ok(())
    }
}

fn parse(text: &str) -> Option<Op<'_>> {
    let (path, stamp) = text.split_once('@')?;
    let (node, rest) = path.split_once('.')?;
    let (key, value) = rest.split_once('=')?;
    let lamport = stamp.split('.').next()?.parse().ok()?;
    Some(Op::SetProperty {
        node,
        key,
        value,
        lamport,
    })
}

fn split_stamp(stored: &str) -> Option<(&str, u64, &str)> {
    let (value, stamp) = stored.split_once('@')?;
    let (l, actor) = stamp.split_once('.')?;
    Some((value, l.parse().ok()?, actor))
}

#[cfg(test)]
mod tests {
    use super::*;

    // D-035: the tie-break must be deterministic across replicas, or two peers
    // converge to different documents and neither notices.
    #[test]
    fn higher_lamport_wins() {
        assert!(wins((2, "a"), (1, "b")));
        assert!(!wins((1, "a"), (2, "b")));
    }

    #[test]
    fn equal_lamport_breaks_on_actor_deterministically() {
        assert!(wins((1, "b"), (1, "a")));
        assert!(!wins((1, "a"), (1, "b")));
        // Not reflexive: an identical op must not flap between replicas.
        assert!(!wins((1, "a"), (1, "a")));
    }

    #[test]
    fn parses_the_wire_format() {
        let Some(Op::SetProperty {
            node,
            key,
            value,
            lamport,
        }) = parse("btn.fill=blue@7.me")
        else {
            panic!("should parse");
        };
        assert_eq!((node, key, value, lamport), ("btn", "fill", "blue", 7));
    }

    #[test]
    fn rejects_malformed_input_without_panicking() {
        for bad in ["", "no-at-sign", "a.b=c@notanumber", "@@@"] {
            assert!(parse(bad).is_none(), "{bad} should not parse");
        }
    }
}
