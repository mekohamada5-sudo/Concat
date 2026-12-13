// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! The MCP server's backend, over the API the app is holding.
//!
//! `concat_mcp` has two backends already: the window's own server, reached
//! over a socket, and a headless API in the same process. On a phone there is
//! no window server to reach and a second API would be a second session over
//! the same project files - the AI would edit a copy the person cannot see.
//! This is the third: the app's live [`Api`], behind its own lock, so every
//! tool call lands in the project that is open on the screen.

use std::sync::{Arc, Mutex};

use concat_api::{Api, ApiError, Request, Response};
use concat_mcp::Backend;
use serde_json::Value;

/// The app's API, as a backend. The lock is the app's own: a call waits for
/// whatever edit is in flight, exactly as a second tap on the screen would.
pub struct AppBackend {
    api: Arc<Mutex<Api>>,
}

impl AppBackend {
    pub fn new(api: Arc<Mutex<Api>>) -> Self {
        AppBackend { api }
    }
}

impl Backend for AppBackend {
    fn call(&mut self, request: Request) -> Result<Value, ApiError> {
        let Ok(mut api) = self.api.lock() else {
            return Err(ApiError::failed(
                "the editor's API stopped after an earlier failure; restart the app",
            ));
        };
        match api.dispatch(request) {
            Response::Result(reply) => serde_json::to_value(&reply)
                .map_err(|error| ApiError::failed(format!("the reply did not encode: {error}"))),
            Response::Error(error) => Err(error),
        }
    }

    fn describe(&self) -> Value {
        serde_json::json!({ "mode": "app", "edits": "the project open in the app" })
    }

    /// The API belongs to the app, not to this connection: closing the AI's
    /// link must not close the person's project.
    fn finish(&mut self) {}
}
