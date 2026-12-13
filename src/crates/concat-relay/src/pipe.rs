// SPDX-License-Identifier: AGPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Jareer Abdullah

//! Two pipes in memory, so a blocking line protocol can be served from a
//! WebSocket: [`feed`] carries a message in, [`sink`] carries a reply out.

use std::io::{BufRead, Read, Write};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Where a message from the relay goes: one JSON-RPC message, one line.
pub fn feed() -> (Sender<String>, Lines) {
    let (tx, rx) = channel();
    (
        tx,
        Lines {
            rx,
            buffer: Vec::new(),
            at: 0,
            ended: false,
        },
    )
}

/// Where the server's replies come out: complete lines, in order, and `None`
/// once the stream is closed.
pub fn sink() -> (Sink, Receiver<Option<String>>) {
    let (tx, rx) = channel();
    (
        Sink {
            tx,
            partial: Vec::new(),
        },
        rx,
    )
}

/// The reading end: a line per [`Sender::send`], as a [`BufRead`].
pub struct Lines {
    rx: Receiver<String>,
    buffer: Vec<u8>,
    at: usize,
    ended: bool,
}

impl Lines {
    /// Fills the buffer with the next line, if there is one. The end of the
    /// stream is a closed [`Sender`].
    fn fill(&mut self) -> std::io::Result<()> {
        if self.at < self.buffer.len() || self.ended {
            return Ok(());
        }
        self.buffer.clear();
        self.at = 0;
        match self.rx.recv() {
            Ok(line) => {
                self.buffer.extend_from_slice(line.as_bytes());
                self.buffer.push(b'\n');
            }
            Err(_) => self.ended = true,
        }
        Ok(())
    }
}

impl Read for Lines {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let available = self.fill_buf()?;
        let take = available.len().min(into.len());
        into[..take].copy_from_slice(&available[..take]);
        self.consume(take);
        Ok(take)
    }
}

impl BufRead for Lines {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.fill()?;
        Ok(&self.buffer[self.at..])
    }

    fn consume(&mut self, amount: usize) {
        self.at = (self.at + amount).min(self.buffer.len());
    }
}

/// The writing end: bytes in, one line out per newline, and a clone for the
/// server to own while this keeps the channel's other end alive.
#[derive(Clone)]
pub struct Sink {
    tx: Sender<Option<String>>,
    partial: Vec<u8>,
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.partial.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        while let Some(end) = self.partial.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.partial.drain(..=end).collect();
            let text = String::from_utf8_lossy(&line[..line.len() - 1]).into_owned();
            if !text.trim().is_empty() {
                let _ = self.tx.send(Some(text));
            }
        }
        Ok(())
    }
}
