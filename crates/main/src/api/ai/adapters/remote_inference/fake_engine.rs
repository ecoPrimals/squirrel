// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! A stand-in model engine for tests: an HTTP server on loopback that
//! answers each connection, in order, with what the test scripted.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the engine does with one connection.
pub enum Reply {
    /// Write this and close.
    Whole(Vec<u8>),
    /// Write these one after another, a moment apart, and close.
    Pieces(Vec<Vec<u8>>),
    /// Write this, then wait for the caller to hang up. Never finishes.
    ThenWait(Vec<u8>),
}

/// The running stand-in.
pub struct FakeEngine {
    /// `http://127.0.0.1:<port>`.
    pub url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl FakeEngine {
    /// What has happened so far: each request whole (head and body), and
    /// `"HUNG UP"` when the caller left a [`Reply::ThenWait`].
    pub fn seen(&self) -> Vec<String> {
        self.seen.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// The first line of each request, e.g. `POST /api/chat`.
    pub fn asked(&self) -> Vec<String> {
        self.seen()
            .iter()
            .map(|r| {
                r.lines()
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches(" HTTP/1.1")
                    .to_string()
            })
            .collect()
    }

    /// The JSON body of request `at`.
    pub fn body(&self, at: usize) -> serde_json::Value {
        self.seen()
            .get(at)
            .and_then(|r| r.split_once("\r\n\r\n").map(|(_, body)| body.to_string()))
            .and_then(|body| serde_json::from_str(&body).ok())
            .unwrap_or_default()
    }

    /// Wait until `what` shows up in what was seen.
    pub async fn wait_for(&self, what: &str) -> bool {
        for _ in 0..200 {
            if self.seen().iter().any(|s| s == what) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }
}

/// Start a stand-in engine that gives `replies`, one per request. A request
/// past the script is answered with HTTP 500 and still recorded. A
/// connection that sends nothing is not a request.
pub async fn engine(replies: Vec<Reply>) -> FakeEngine {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("loopback");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = Arc::clone(&seen);

    tokio::spawn(async move {
        let mut replies = replies.into_iter();
        loop {
            let Ok((mut peer, _)) = listener.accept().await else {
                return;
            };
            let request = read_request(&mut peer).await;
            if request.is_empty() {
                // Someone only looked whether the engine is there.
                continue;
            }
            if let Ok(mut seen) = record.lock() {
                seen.push(request);
            }
            let reply = replies.next().unwrap_or_else(|| {
                Reply::Whole(refused(
                    500,
                    r#"{"error":"the test scripted no such request"}"#,
                ))
            });
            let record = Arc::clone(&record);
            tokio::spawn(async move {
                match reply {
                    Reply::Whole(bytes) => {
                        peer.write_all(&bytes).await.ok();
                    }
                    Reply::Pieces(pieces) => {
                        for piece in pieces {
                            if peer.write_all(&piece).await.is_err() {
                                break;
                            }
                            peer.flush().await.ok();
                            tokio::time::sleep(Duration::from_millis(15)).await;
                        }
                    }
                    Reply::ThenWait(bytes) => {
                        peer.write_all(&bytes).await.ok();
                        peer.flush().await.ok();
                        let mut buf = [0u8; 64];
                        while matches!(peer.read(&mut buf).await, Ok(n) if n > 0) {}
                        if let Ok(mut seen) = record.lock() {
                            seen.push("HUNG UP".to_string());
                        }
                    }
                }
                peer.shutdown().await.ok();
            });
        }
    });

    FakeEngine { url, seen }
}

/// Read one request: the head, then as many body bytes as it declares.
async fn read_request(peer: &mut tokio::net::TcpStream) -> String {
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if let Some(head_end) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&seen[..head_end]).to_lowercase();
            let length = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if seen.len() >= head_end + 4 + length {
                break;
            }
        }
        match peer.read(&mut buf).await {
            Ok(n) if n > 0 => seen.extend_from_slice(&buf[..n]),
            _ => break,
        }
    }
    String::from_utf8_lossy(&seen).into_owned()
}

/// The head of a chunked 200 answer.
pub const CHUNKED: &str =
    "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n\r\n";

/// One HTTP chunk.
pub fn chunk(data: &str) -> Vec<u8> {
    format!("{:x}\r\n{data}\r\n", data.len()).into_bytes()
}

/// A 200 answer streaming `lines`, each its own chunk, as the engine does.
pub fn streamed(lines: &[&str]) -> Reply {
    let mut pieces = vec![CHUNKED.as_bytes().to_vec()];
    pieces.extend(lines.iter().map(|line| chunk(&format!("{line}\n"))));
    pieces.push(b"0\r\n\r\n".to_vec());
    Reply::Pieces(pieces)
}

/// A 200 answer with a JSON body of known length.
pub fn json(body: &str) -> Reply {
    Reply::Whole(
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes(),
    )
}

/// A refusal with a JSON body.
pub fn refused(status: u16, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status} Refused\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}
