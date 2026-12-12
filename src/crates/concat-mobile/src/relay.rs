// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! The AI link, as the settings screen holds it: a token, the socket that
//! carries it, and whether an AI's end is connected.
//!
//! The screen owns the words and the storage - the token and the relay's
//! address are kept in the app's preferences, so a restart brings the same
//! link back - and this owns the socket. Every tool an AI calls lands in the
//! API the app is holding ([`EditorApi`]), so the AI edits the project that
//! is open on the screen and nothing else.

use std::sync::Arc;

use concat_relay::Link;

use crate::{EditorApi, MobileError};

/// What the screen shows about the link, as one value it can hold in state.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct RelayStatus {
    /// The person turned the link on.
    pub running: bool,
    /// The relay holds this app's socket: an AI can reach it now.
    pub connected: bool,
    /// How many times the socket has been opened since it was turned on.
    pub attempts: i64,
    /// The last failure, in words for the screen; empty once connected.
    pub last_error: String,
}

/// Where the screen hears about the link changing: connected, dropped, or a
/// relay it could not reach.
#[uniffi:export(callback_interface)]
pub trait RelayEvents: Send + Sync {
    /// Called on the link's own thread, so the screen must hop to its own.
    fn changed(&self, status: RelayStatus);
}

/// The app's one AI link.
#[derive(uniffi::Object)]
pub struct AiLink {
    link: Arc<Link>,
}

#[uniffi::export]
impl AiLink {
    /// The link over the app's own API, `api`, with `events` told about every
    /// change. One per app: two sockets on one token would take each other's
    /// calls, since the relay keeps the newest.
    #[uniffi::constructor]
    pub fn new(api: Arc<EditorApi>, events: Box<dyn RelayEvents>) -> Arc<Self> {
        let link = Link::new(api.shared());
        let events: Arc<dyn RelayEvents> = Arc::from(events);
        link.on_change(Arc::new(move |status| {
            events.changed(RelayStatus {
                running: status.running,
                connected: status.connected,
                attempts: status.attempts as i64,
                last_error: status.last_error.unwrap_or_default(),
            })
        }));
        Arc::new(AiLink { link })
    }

    /// A fresh link token, for "new link". The old one stops working once the
    /// relay is told to revoke it, which turning the link off and on again
    /// does not do; a new token is a new link.
    pub fn mint(&self) -> Result<String, MobileError> {
        concat_relay::mint().map_err(|reason| MobileError::Failed { reason })
    }

    /// The address an AI's connector is given: `wss://<relay>/app?token=...`,
    /// which is also what the QR code holds.
    pub fn socket_url(&self, worker: String, token: String) -> Result<String, MobileError> {
        concat_relay::socket_url(&worker, &token).map_err(|reason| MobileError::Failed { reason })
    }

    /// The address a connector is given: `https://<relay>/v1/mcp/<token>`,
    /// which is also what the QR code holds. It is the one the person pastes
    /// into Claude or ChatGPT; the socket address stays the app's own.
    pub fn mcp_url(&self, worker: String, token: String) -> Result<String, MobileError> {
        concat_relay::mcp_url(&worker, &token).map_err(|reason| MobileError::Failed { reason })
    }

    /// The link as a QR code: rows of `0` and `1`, top row first, `1` dark.
    /// Empty when the address cannot be encoded.
    pub fn qr_rows(&self, worker: String, token: String) -> Result<Vec<String>, MobileError> {
        let url = self.mcp_url(worker, token)?;
        Ok(concat_relay::qr_rows(&url))
    }

    /// Turns the link on, replacing whatever was on before. The socket is
    /// kept open until [`AiLink::stop`].
    pub fn start(&self, worker: String, token: String) -> Result<(), MobileError> {
        self.link
            .start(&worker, &token)
            .map_err(|reason| MobileError::Failed { reason })
    }

    /// Turns the link off and waits for the socket to close.
    pub fn stop(&self) {
        self.link.stop();
    }

    /// Where the link stands now, for a screen that just opened.
    pub fn status(&self) -> RelayStatus {
        let status = self.link.status();
        RelayStatus {
            running: status.running,
            connected: status.connected,
            attempts: status.attempts as i64,
            last_error: status.last_error.unwrap_or_default(),
        }
    }
}
