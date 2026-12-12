// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

// The socket, dialled by hand: a TcpStream whose read timeout is ours, then
// rustls over it, then the WebSocket handshake. tungstenite's own `connect`
// hides the TcpStream, and the read timeout is what lets the loop notice that
// the link was turned off.
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use tungstenite::WebSocket;

pub type Plain = WebSocket<TcpStream>;
pub type Secure = WebSocket<StreamOwned<ClientConnection, TcpStream>>;

/// Dials `url`, with every read giving up after `tick` so the caller can look
/// at whether the link is still wanted.
pub fn connect(url: &str, tick: Duration) -> Result<Socket, String> {
    let parsed = url::Url::parse(url).map_err(|error| format!("the relay address did not read: {error}"))?;
    let host = parsed.host_str().ok_or("the relay address has no host")?.to_owned();
    let secure = parsed.scheme() == "wss";
    let port = parsed.port_or_known_default().ok_or("the relay address has no port")?;
    let tcp = TcpStream::connect((host.as_str(), port)).map_err(|error| format!("dialling: {error}"))?;
    tcp.set_read_timeout(Some(tick)).map_err(|error| format!("the read timeout: {error}"))?;
    let _ = tcp.set_nodelay(true);
    if !secure {
        let socket = tungstenite::client(url, tcp).map_err(|error| format!("the handshake: {error}"))?.0;
        return Ok(Socket::Plain(socket));
    }
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = ServerName::try_from(host).map_err(|error| format!("the host name: {error}"))?;
    let connection = ClientConnection::new(Arc::new(config), name).map_err(|error| format!("TLS: {error}"))?;
    let stream = StreamOwned::new(connection, tcp);
    let socket = tungstenite::client(url, stream).map_err(|error| format!("the handshake: {error}"))?.0;
    Ok(Socket::Secure(socket))
}

/// The socket either way, with the two things the loop does: read a message,
/// and send one.
pub enum Socket {
    Plain(Plain),
    Secure(Secure),
}

impl Socket {
    pub fn read(&mut self) -> Result<tungstenite::Message, tungstenite::Error> {
        match self {
            Socket::Plain(socket) => socket.read(),
            Socket::Secure(socket) => socket.read(),
        }
    }

    pub fn send(&mut self, message: tungstenite::Message) -> Result<(), tungstenite::Error> {
        match self {
            Socket::Plain(socket) => socket.send(message),
            Socket::Secure(socket) => socket.send(message),
        }
    }

    pub fn close(&mut self) {
        let _ = match self {
            Socket::Plain(socket) => socket.close(None),
            Socket::Secure(socket) => socket.close(None),
        };
    }
}
