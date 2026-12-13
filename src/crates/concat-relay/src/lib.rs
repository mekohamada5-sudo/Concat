// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! The app's end of the AI link.
//!
//! The relay worker (`relay-worker/`, deployed once) is a doorbell: an AI's
//! MCP client posts to `https://<worker>/v1/mcp` with the link's token, and
//! the worker carries the message to whichever socket holds that token.
//! This crate is that socket. It connects *out*, because a phone behind a
//! carrier's NAT can open a connection and cannot accept one, and it feeds
//! each message to the MCP server the app already has - `concat_mcp`'s
//! protocol, whose tools are the Concat API's own methods - served against
//! the API the app itself is holding. So an AI edits the project the person
//! has open, through the same calls the app makes, and a tool that is not in
//! this build is not in the AI's either.
//!
//! Nothing here decides what a tool means or what an edit does: the relay
//! carries bytes, and this carries them to [`concat_mcp::protocol`].

mod backend;
mod connect;
mod pipe;
mod qr;
mod token;

pub use backend::AppBackend;
pub use qr::rows as qr_rows;
pub use token::{looks_like_token, mint};

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use concat_api::Api;
use tungstenite::Message;

/// The relay this fork ships against, until the person types another.
pub const DEFAULT_WORKER: &str = "https://concat-relay.mekohamada5.workers.dev";

/// How long a read waits before the loop looks at whether the link is still
/// wanted. A socket the relay is not talking on is silent for minutes.
const READ_TICK: Duration = Duration::from_secs(20);

/// How long to wait before dialling again after a failed connection, and the
/// most it ever waits: a phone that loses signal overnight must not hammer.
const RETRY_MIN: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(60);

/// What the settings screen shows: is the link on, is the AI's end of it
/// connected, and what went wrong if it is not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The person turned the link on and this crate is keeping it open.
    pub running: bool,
    /// The relay holds this app's socket, so an AI can reach it now.
    pub connected: bool,
    /// How many times the socket has been opened since the link was turned on.
    pub attempts: u64,
    /// The last failure, in words for the screen; cleared once connected.
    pub last_error: Option<String>,
}

/// One link: the token, the socket, and the MCP server behind it.
pub struct Link {
    inner: Arc<Inner>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

struct Inner {
    /// `wss://<worker>/app?token=<token>`: the one place the token is written
    /// down. It is never logged and never reaches the relay's objects.
    socket: Mutex<String>,
    api: Arc<Mutex<Api>>,
    running: AtomicBool,
    connected: AtomicBool,
    attempts: AtomicU64,
    last_error: Mutex<Option<String>>,
    on_change: Mutex<Option<Arc<dyn Fn(Status) + Send + Sync>>>,
}

/// The socket URL for a worker address and a link token. A bare host is
/// taken as https, and a trailing slash or a path is kept.
pub fn socket_url(worker: &str, token: &str) -> Result<String, String> {
    let worker = worker.trim();
    if worker.is_empty() {
        return Err("the relay address is empty".to_owned());
    }
    let token = token.trim();
    if !looks_like_token(token) {
        return Err("that is not a link token".to_owned());
    }
    let base = if let Some(rest) = worker.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = worker.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if worker.starts_with("wss://") || worker.starts_with("ws://") {
        worker.to_owned()
    } else {
        format!("wss://{worker}")
    };
    Ok(format!("{}/app?token={token}", base.trim_end_matches('/')))
}

impl Link {
    /// A link over the API the app is holding: every tool the AI calls is a
    /// call on that same API, in that same open project.
    pub fn new(api: Arc<Mutex<Api>>) -> Arc<Self> {
        Arc::new(Link {
            inner: Arc::new(Inner {
                socket: Mutex::new(String::new()),
                api,
                running: AtomicBool::new(false),
                connected: AtomicBool::new(false),
                attempts: AtomicU64::new(0),
                last_error: Mutex::new(None),
                on_change: Mutex::new(None),
            }),
            thread: Mutex::new(None),
        })
    }

    /// Where the screen hears about a change: connected, dropped, refused.
    pub fn on_change(&self, listener: Arc<dyn Fn(Status) + Send + Sync>) {
        if let Ok(mut slot) = self.inner.on_change.lock() {
            *slot = Some(listener);
        }
    }

    /// What the screen shows now.
    pub fn status(&self) -> Status {
        self.inner.status()
    }

    /// Turns the link on: opens the socket and keeps it open, reconnecting
    /// until [`Link::stop`]. Starting an already-running link with a new
    /// address or token replaces it.
    pub fn start(self: &Arc<Self>, worker: &str, token: &str) -> Result<(), String> {
        let socket = socket_url(worker, token)?;
        self.stop();
        if let Ok(mut current) = self.inner.socket.lock() {
            *current = socket;
        }
        if let Ok(mut error) = self.inner.last_error.lock() {
            *error = None;
        }
        self.inner.running.store(true, Ordering::SeqCst);
        self.inner.announce();
        let inner = Arc::clone(&self.inner);
        let handle = std::thread::Builder::new()
            .name("concat-relay".to_owned())
            .spawn(move || inner.keep())
            .map_err(|error| format!("the link's thread did not start: {error}"))?;
        if let Ok(mut slot) = self.thread.lock() {
            *slot = Some(handle);
        }
        Ok(())
    }

    /// Turns the link off and waits for the socket to close.
    pub fn stop(&self) {
        self.inner.running.store(false, Ordering::SeqCst);
        // A read that is already waiting returns within a tick, so this join
        // is bounded by the tick and not by the relay's silence.
        if let Ok(mut slot) = self.thread.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
        if let Ok(mut error) = self.inner.last_error.lock() {
            *error = None;
        }
        self.inner.announce();
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.inner.running.store(false, Ordering::SeqCst);
    }
}

impl Inner {
    fn status(&self) -> Status {
        Status {
            running: self.running.load(Ordering::SeqCst),
            connected: self.connected.load(Ordering::SeqCst),
            attempts: self.attempts.load(Ordering::SeqCst),
            last_error: self.last_error.lock().ok().and_then(|error| error.clone()),
        }
    }

    fn announce(&self) {
        let listener = self
            .on_change
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(Arc::clone));
        if let Some(listener) = listener {
            listener(self.status());
        }
    }

    fn fail(&self, why: impl Into<String>) {
        let why = why.into();
        log::warn!("relay: {why}");
        if let Ok(mut error) = self.last_error.lock() {
            *error = Some(why);
        }
        self.announce();
    }

    /// Dial, serve, and dial again until the link is turned off.
    fn keep(&self) {
        let mut wait = RETRY_MIN;
        while self.running.load(Ordering::SeqCst) {
            let socket = self
                .socket
                .lock()
                .map(|socket| socket.clone())
                .unwrap_or_default();
            if socket.is_empty() {
                return;
            }
            self.attempts.fetch_add(1, Ordering::SeqCst);
            match connect::connect(&socket, READ_TICK) {
                Ok(socket) => {
                    wait = RETRY_MIN;
                    self.serve(socket);
                }
                Err(why) => self.fail(format!("the relay could not be reached: {why}")),
            }
            if !self.running.load(Ordering::SeqCst) {
                break;
            }
            // Back off, but stay responsive to being turned off.
            let step = Duration::from_millis(250);
            let mut slept = Duration::ZERO;
            while slept < wait && self.running.load(Ordering::SeqCst) {
                std::thread::sleep(step);
                slept += step;
            }
            wait = (wait * 2).min(RETRY_MAX);
        }
        self.connected.store(false, Ordering::SeqCst);
        self.announce();
    }

    /// One connection: the MCP server on a thread of its own, fed a line per
    /// message and answering a line per reply, both through pipes. This
    /// thread owns the socket and does nothing else, so a reply the server
    /// writes goes out on the next pass - within a read tick at worst.
    fn serve(&self, mut socket: connect::Socket) {
        let (feed, lines) = pipe::feed();
        let (sink, replies) = pipe::sink();
        let backend = AppBackend::new(Arc::clone(&self.api));
        let server = std::thread::Builder::new()
            .name("concat-relay-mcp".to_owned())
            .spawn(move || concat_mcp::protocol::serve(lines, sink, Box::new(backend)));
        let Ok(server) = server else {
            self.fail("the MCP server's thread did not start");
            return;
        };
        self.connected.store(true, Ordering::SeqCst);
        if let Ok(mut error) = self.last_error.lock() {
            *error = None;
        }
        self.announce();
        loop {
            while let Ok(Some(line)) = replies.try_recv() {
                if socket.send(Message::Text(line.into())).is_err() {
                    break;
                }
            }
            if !self.running.load(Ordering::SeqCst) {
                break;
            }
            match socket.read() {
                Ok(Message::Text(text)) => {
                    let _ = feed.send(text.as_str().to_owned());
                }
                Ok(Message::Binary(bytes)) => {
                    let _ = feed.send(String::from_utf8_lossy(&bytes).into_owned());
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(tungstenite::Error::Io(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(error) => {
                    if self.running.load(Ordering::SeqCst) {
                        self.fail(format!("the relay dropped the link: {error}"));
                    }
                    break;
                }
            }
        }
        // End of the stream: the server answers what it has and returns.
        socket.close();
        drop(feed);
        let _ = server.join();
        self.connected.store(false, Ordering::SeqCst);
        self.announce();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use concat_api::{ApiError, Request};
    use concat_mcp::Backend;
    use serde_json::Value;

    /// A backend that refuses every edit: these tests are about the transport
    /// between the relay's socket and the MCP server, not about an edit.
    struct Refuses;

    impl Backend for Refuses {
        fn call(&mut self, _request: Request) -> Result<Value, ApiError> {
            Err(ApiError::failed("the test does not edit"))
        }

        fn describe(&self) -> Value {
            serde_json::json!({ "mode": "test" })
        }
    }

    #[test]
    fn a_message_in_gets_an_answer_out() {
        let (feed, lines) = pipe::feed();
        let (sink, replies) = pipe::sink();
        let server = std::thread::spawn(move || {
            concat_mcp::protocol::serve(lines, sink, Box::new(Refuses));
        });

        feed.send(
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": "2025-06-18",
                    "capabilities": {},
                    "clientInfo": { "name": "relay-test", "version": "1" }
                }
            })
            .to_string(),
        )
        .unwrap();
        let answer = replies.recv().expect("the server answers").expect("a line");
        let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
        assert_eq!(answer["id"], 1);
        assert_eq!(answer["result"]["serverInfo"]["name"], "concat");

        feed.send(
            serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        )
        .unwrap();
        let answer = replies.recv().expect("the server answers").expect("a line");
        let answer: Value = serde_json::from_str(&answer).expect("the answer is JSON");
        assert_eq!(answer["id"], 2);
        let tools = answer["result"]["tools"]
            .as_array()
            .expect("a list of tools");
        assert!(tools.len() > 5, "the app's tools, not a stub: {tools:?}");
        assert!(
            tools.iter().any(|tool| tool["name"] == "timeline_read"),
            "the API's own tools are served: {tools:?}"
        );

        // The stream ends when the socket does, and the server returns.
        drop(feed);
        server.join().expect("the server thread ends");
    }

    #[test]
    fn a_socket_url_is_made_from_what_a_person_types() {
        let token = mint().unwrap();
        assert_eq!(
            socket_url("https://relay.example.com", &token).unwrap(),
            format!("wss://relay.example.com/app?token={token}")
        );
        assert_eq!(
            socket_url("relay.example.com/", &token).unwrap(),
            format!("wss://relay.example.com/app?token={token}")
        );
        assert_eq!(
            socket_url("http://127.0.0.1:8787", &token).unwrap(),
            format!("ws://127.0.0.1:8787/app?token={token}")
        );
        assert!(socket_url("", &token).is_err());
        assert!(socket_url("relay.example.com", "nope").is_err());
    }
}

/// The address an AI's connector is given: `https://<worker>/v1/mcp/<token>`,
/// the relay's Streamable HTTP endpoint for the Model Context Protocol.
///
/// The token is in the path because a connector can paste a URL but cannot
/// always send a header, and a fragment after `#` never reaches the server.
pub fn mcp_url(worker: &str, token: &str) -> Result<String, String> {
    let worker = worker.trim();
    if worker.is_empty() {
        return Err("the relay address is empty".to_owned());
    }
    let token = token.trim();
    if !looks_like_token(token) {
        return Err("that is not a link token".to_owned());
    }
    let base = if let Some(rest) = worker.strip_prefix("https://") {
        format!("https://{rest}")
    } else if let Some(rest) = worker.strip_prefix("http://") {
        format!("http://{rest}")
    } else if let Some(rest) = worker.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = worker.strip_prefix("ws://") {
        format!("http://{rest}")
    } else {
        format!("https://{worker}")
    };
    Ok(format!("{}/v1/mcp/{token}", base.trim_end_matches('/')))
}
