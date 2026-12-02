// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! Chat with messages and tools, for providers reached over HTTP that speak
//! the Ollama chat API (`POST /api/chat`).
//!
//! `generate_text` sends one prompt and gets one text back. An agent needs
//! more: the whole conversation, the tools the model may call, the tool
//! calls it makes, and the answer as it is written. This is that path.
//!
//! The answer is always read as a stream from the engine; `on_piece` is
//! called with each piece of text as it arrives.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tracing::{debug, info};

use super::{
    RemoteInferenceAdapter, excerpt, get_http_json, parse_http_path, parse_http_transport_endpoint,
    send_http_json,
};
use crate::api::ai::dignity::Speaker;
use crate::error::PrimalError;

/// Longest wait for the engine's first byte: it may have to load the model.
const FIRST_BYTE: Duration = Duration::from_secs(300);
/// Longest silence in the middle of an answer.
const IDLE: Duration = Duration::from_secs(120);
/// How long a provider's list of models, with what each can do, is kept.
const MODELS_KEPT: Duration = Duration::from_secs(60);
/// Largest single line of a stream that is accepted.
const LINE_BYTES: usize = 8 * 1024 * 1024;

/// A conversation to continue.
#[derive(Debug, Clone, Default)]
pub struct ChatRequest {
    /// The model to ask. `None`: the provider's default.
    pub model: Option<String>,
    /// The conversation so far, in the engine's message form
    /// (`{"role": .., "content": .., "tool_calls"?: ..}`).
    pub messages: Vec<Value>,
    /// The tools the model may call, in the engine's form. `None`: no tools.
    pub tools: Option<Value>,
    /// Engine options (`num_ctx`, `temperature`, ...), passed through.
    pub options: Option<Value>,
    /// Who wrote the last user message, when the caller says. Not sent to
    /// the engine: it is for the dignity look (see `api::ai::dignity`).
    pub speaker: Speaker,
    /// Whether a model that can think before it answers is to (`think`).
    /// `None`: as the engine and the model see fit.
    pub think: Option<bool>,
}

/// The model's turn.
#[derive(Debug, Clone)]
pub struct ChatTurn {
    /// `{"role": "assistant", "content": .., "tool_calls"?: [..]}`.
    pub message: Value,
    /// The model that answered.
    pub model: String,
    /// The provider that answered.
    pub provider_id: String,
    /// Something done on the way that the user should know of.
    pub note: Option<String>,
    /// Tokens read and written, when the engine says.
    pub usage: Option<(u64, u64)>,
}

/// One model of a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatModel {
    /// The model's name, as the engine knows it.
    pub name: String,
    /// Whether it declares that it can call tools.
    pub tools: bool,
}

/// What `on_piece` is: called with each piece of the answer's text.
pub type OnPiece<'a> = &'a (dyn Fn(&str) + Send + Sync);

impl RemoteInferenceAdapter {
    /// Whether this provider can hold a conversation with tools.
    pub fn can_chat(&self) -> bool {
        self.is_http()
    }

    /// Whether this provider said, when registered, that it has `model`.
    /// "gaia" also means "gaia:latest".
    pub fn lists_model(&self, model: &str) -> bool {
        let tagged = format!("{model}:latest");
        self.config
            .models
            .iter()
            .any(|m| m == model || *m == tagged)
    }

    /// Continue a conversation.
    ///
    /// When the engine cannot load the model because another one fills the
    /// graphics card, the other loaded models are let go and the request is
    /// sent once more; the turn's `note` then says so.
    pub async fn chat(
        &self,
        request: &ChatRequest,
        on_piece: Option<OnPiece<'_>>,
    ) -> Result<ChatTurn, PrimalError> {
        let endpoint = self.endpoint()?;
        let model = request
            .model
            .as_deref()
            .or_else(|| self.config.models.first().map(String::as_str))
            .ok_or_else(|| {
                PrimalError::Configuration(format!(
                    "{} has no model to chat with",
                    self.config.provider_id
                ))
            })?;

        let mut body = json!({ "model": model, "messages": request.messages, "stream": true });
        if let Some(tools) = &request.tools {
            body["tools"] = tools.clone();
        }
        if let Some(options) = &request.options {
            body["options"] = options.clone();
        }
        if let Some(think) = request.think {
            body["think"] = Value::Bool(think);
        }
        let url = format!("{endpoint}/api/chat");
        debug!(
            provider = self.config.provider_id.as_str(),
            model,
            messages = request.messages.len(),
            "chat"
        );

        let (answer, note) = match read_chat(&url, &body, on_piece).await {
            Err(why) if card_is_full(&why) => {
                let dropped = self.make_room(endpoint, model).await;
                if dropped.is_empty() {
                    return Err(PrimalError::OperationFailed(format!(
                        "The graphics card has no room to load {model}, and no other model is loaded that could be let go. Something else is using the card. (The engine said: {why})"
                    )));
                }
                info!(model, dropped = ?dropped, "graphics card full: unloaded other models");
                let answer = read_chat(&url, &body, on_piece).await.map_err(|again| {
                    if card_is_full(&again) {
                        format!(
                            "The graphics card has no room to load {model}, even with the other models unloaded. Try a smaller model. (The engine said: {again})"
                        )
                    } else {
                        again
                    }
                });
                (
                    answer,
                    Some(format!(
                        "The graphics card was full, so {} was unloaded to make room for {model}.",
                        dropped.join(" and ")
                    )),
                )
            }
            other => (other, None),
        };
        let answer = answer.map_err(PrimalError::OperationFailed)?;

        let mut message = json!({ "role": "assistant", "content": answer.content });
        if !answer.tool_calls.is_empty() {
            message["tool_calls"] = Value::Array(answer.tool_calls);
        }
        Ok(ChatTurn {
            message,
            model: answer.model.unwrap_or_else(|| model.to_string()),
            provider_id: self.config.provider_id.clone(),
            note,
            usage: answer.usage,
        })
    }

    /// The provider's models as it has them now, each with whether it can
    /// call tools. Asked of the engine once a minute at most.
    pub async fn chat_models(&self) -> Result<Vec<ChatModel>, PrimalError> {
        let endpoint = self.endpoint()?;
        let mut kept = self.chat_models.lock().await;
        if let Some((when, list)) = kept.as_ref()
            && when.elapsed() < MODELS_KEPT
        {
            return Ok(list.clone());
        }

        let tags = get_http_json(&format!("{endpoint}/api/tags"), Duration::from_secs(5)).await?;
        let mut list = Vec::new();
        for name in super::chat_models(&tags, None) {
            // A model the engine will not describe is listed as unable.
            let shown = send_http_json(&format!("{endpoint}/api/show"), &json!({ "model": name }))
                .await
                .unwrap_or(Value::Null);
            let tools = shown
                .get("capabilities")
                .and_then(Value::as_array)
                .is_some_and(|caps| caps.iter().any(|c| c == "tools"));
            list.push(ChatModel { name, tools });
        }
        list.sort_by(|a, b| a.name.cmp(&b.name));
        *kept = Some((Instant::now(), list.clone()));
        Ok(list)
    }

    fn endpoint(&self) -> Result<&str, PrimalError> {
        self.config
            .endpoint
            .as_deref()
            .filter(|_| self.is_http())
            .map(|e| e.trim_end_matches('/'))
            .ok_or_else(|| {
                PrimalError::OperationNotSupported(format!(
                    "{} is not reached over HTTP, so it cannot chat with messages and tools",
                    self.config.provider_id
                ))
            })
    }

    /// Ask the engine to let go of every loaded model other than `model`,
    /// and say which it was asked to drop.
    ///
    /// The engine normally does this by itself. It does not when the card is
    /// so full that it plans the new model for main memory instead, and then
    /// the load fails. A model in the middle of an answer finishes it first.
    async fn make_room(&self, endpoint: &str, model: &str) -> Vec<String> {
        let Ok(ps) = get_http_json(&format!("{endpoint}/api/ps"), Duration::from_secs(5)).await
        else {
            return Vec::new();
        };
        let mut dropped = Vec::new();
        for other in loaded_besides(&ps, model) {
            let asked = send_http_json(
                &format!("{endpoint}/api/generate"),
                &json!({ "model": other, "keep_alive": 0 }),
            )
            .await;
            if asked.is_ok_and(|answer| answer.get("error").is_none()) {
                dropped.push(other);
            }
        }
        if !dropped.is_empty() {
            // The card's memory is given back a moment after the engine answers.
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        dropped
    }
}

/// Whether an engine error says the model could not be loaded because the
/// graphics card had no memory left for it.
fn card_is_full(error: &str) -> bool {
    let lower = error.to_lowercase();
    lower.contains("unable to allocate") || lower.contains("out of memory")
}

/// The models named in the engine's `/api/ps` answer, without `model`.
fn loaded_besides(ps: &Value, model: &str) -> Vec<String> {
    ps.get("models")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| m.get("name").and_then(Value::as_str))
                .filter(|name| *name != model)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// An answer put together from the engine's stream.
#[derive(Debug, Default)]
struct Answer {
    content: String,
    tool_calls: Vec<Value>,
    model: Option<String>,
    usage: Option<(u64, u64)>,
}

impl Answer {
    /// Take in one line of the stream.
    fn take(&mut self, line: &[u8], on_piece: Option<OnPiece<'_>>) -> Result<(), String> {
        let Ok(chunk) = serde_json::from_slice::<Value>(line) else {
            return Ok(());
        };
        if let Some(error) = chunk.get("error").and_then(Value::as_str) {
            return Err(error.to_string());
        }
        if let Some(message) = chunk.get("message") {
            if let Some(piece) = message.get("content").and_then(Value::as_str)
                && !piece.is_empty()
            {
                self.content.push_str(piece);
                if let Some(tell) = on_piece {
                    tell(piece);
                }
            }
            if let Some(calls) = message.get("tool_calls").and_then(Value::as_array) {
                self.tool_calls.extend(calls.iter().cloned());
            }
        }
        if chunk.get("done").and_then(Value::as_bool) == Some(true) {
            self.model = chunk.get("model").and_then(Value::as_str).map(String::from);
            let read = chunk.get("prompt_eval_count").and_then(Value::as_u64);
            let written = chunk.get("eval_count").and_then(Value::as_u64);
            if read.is_some() || written.is_some() {
                self.usage = Some((read.unwrap_or(0), written.unwrap_or(0)));
            }
        }
        Ok(())
    }
}

/// Send a chat request and read the answer as it is written.
async fn read_chat(
    url: &str,
    body: &Value,
    on_piece: Option<OnPiece<'_>>,
) -> Result<Answer, String> {
    let mut answer = Answer::default();
    let mut failed = None;
    let status = post_lines(url, body, |line| {
        if failed.is_none()
            && let Err(why) = answer.take(line, on_piece)
        {
            failed = Some(why);
        }
    })
    .await?;
    if let Some(why) = failed {
        return Err(why);
    }
    if !(200..300).contains(&status) {
        return Err(format!("the model engine answered HTTP {status}"));
    }
    Ok(answer)
}

/// POST `body` as JSON and hand each line of the reply to `on_line` as it
/// arrives. Returns the HTTP status.
///
/// A refusal (any status outside 2xx) is returned as an error carrying the
/// engine's own words when it gave any (`{"error": ".."}`).
async fn post_lines(
    url: &str,
    body: &Value,
    mut on_line: impl FnMut(&[u8]),
) -> Result<u16, String> {
    let transport_ep =
        parse_http_transport_endpoint(url).ok_or_else(|| format!("invalid HTTP URL: {url}"))?;
    let path = parse_http_path(url);
    let host = match &transport_ep {
        crate::transport::TransportEndpoint::Tcp { host, .. } => host.as_str(),
        _ => universal_constants::network::DEFAULT_LOCALHOST,
    };
    let payload = body.to_string();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        payload.len()
    );

    let stream =
        crate::transport::connect_transport_with_timeout(&transport_ep, Duration::from_secs(5))
            .await
            .map_err(|e| format!("cannot reach the model engine at {transport_ep}: {e}"))?;
    let mut reader = BufReader::new(stream);
    let sent = async {
        let out = reader.get_mut();
        out.write_all(head.as_bytes()).await?;
        out.write_all(payload.as_bytes()).await?;
        out.flush().await
    };
    sent.await
        .map_err(|e| format!("cannot send to the model engine: {e}"))?;

    let head = read_head(&mut reader).await?;
    let status = head.status;

    // The body, cut into lines as it arrives. A refusal's body is kept whole.
    let ok = (200..300).contains(&status);
    let mut lines = Lines::default();
    let mut refusal = Vec::new();
    read_body(&mut reader, &head, |data| {
        if ok {
            return lines.feed(data, &mut on_line);
        }
        if refusal.len() < 64 * 1024 {
            refusal.extend_from_slice(data);
        }
        Ok(())
    })
    .await?;

    if !ok {
        let said = serde_json::from_slice::<Value>(&refusal)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(String::from))
            .unwrap_or_else(|| excerpt(&refusal));
        return Err(if said.trim().is_empty() {
            format!("the model engine answered HTTP {status}")
        } else {
            said
        });
    }
    lines.finish(&mut on_line);
    Ok(status)
}

/// The start of an HTTP answer.
struct Head {
    status: u16,
    chunked: bool,
    length: Option<usize>,
}

/// Read the status line and the headers.
async fn read_head<R: AsyncBufReadExt + Unpin>(reader: &mut R) -> Result<Head, String> {
    let mut line = String::new();
    read_within(FIRST_BYTE, reader.read_line(&mut line), "did not answer").await?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "the model engine's answer has no HTTP status".to_string())?;
    let mut head = Head {
        status,
        chunked: false,
        length: None,
    };
    loop {
        line.clear();
        let n = read_within(IDLE, reader.read_line(&mut line), "stopped answering").await?;
        let header = line.trim_end();
        if n == 0 || header.is_empty() {
            return Ok(head);
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("transfer-encoding") {
                head.chunked = value
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("chunked"));
            } else if name.eq_ignore_ascii_case("content-length") {
                head.length = value.parse().ok();
            }
        }
    }
}

/// Read the body, chunked or not, handing each piece of it to `take` as it
/// arrives.
async fn read_body<R: AsyncBufReadExt + Unpin>(
    reader: &mut R,
    head: &Head,
    mut take: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(), String> {
    const CUT_SHORT: &str = "the model engine's answer was cut short";
    let mut buf = vec![0u8; 16 * 1024];

    if !head.chunked {
        let mut left = head.length;
        while left != Some(0) {
            let want = left.map_or(buf.len(), |l| l.min(buf.len()));
            let n = read_within(IDLE, reader.read(&mut buf[..want]), "stopped answering").await?;
            if n == 0 {
                // Without a length, the end of the connection is the end.
                return left.map_or(Ok(()), |_| Err(CUT_SHORT.to_string()));
            }
            take(&buf[..n])?;
            left = left.map(|l| l - n);
        }
        return Ok(());
    }

    let mut line = String::new();
    loop {
        line.clear();
        let n = read_within(IDLE, reader.read_line(&mut line), "stopped answering").await?;
        if n == 0 {
            return Err(CUT_SHORT.to_string());
        }
        let size_hex = line.split(';').next().unwrap_or_default().trim();
        if size_hex.is_empty() {
            continue; // the line end that closes the chunk before
        }
        let mut left = usize::from_str_radix(size_hex, 16)
            .map_err(|_| format!("the model engine sent a bad chunk size {size_hex:?}"))?;
        if left == 0 {
            return Ok(());
        }
        while left > 0 {
            let want = left.min(buf.len());
            let n = read_within(IDLE, reader.read(&mut buf[..want]), "stopped answering").await?;
            if n == 0 {
                return Err(CUT_SHORT.to_string());
            }
            take(&buf[..n])?;
            left -= n;
        }
    }
}

/// A read that must finish in time.
async fn read_within<T>(
    patience: Duration,
    read: impl Future<Output = std::io::Result<T>>,
    late: &str,
) -> Result<T, String> {
    tokio::time::timeout(patience, read)
        .await
        .map_err(|_| format!("the model engine {late} in time"))?
        .map_err(|e| format!("cannot read the model engine's answer: {e}"))
}

/// Bytes arriving in pieces, handed on one whole line at a time.
#[derive(Default)]
struct Lines {
    pending: Vec<u8>,
}

impl Lines {
    fn feed(&mut self, data: &[u8], on_line: &mut impl FnMut(&[u8])) -> Result<(), String> {
        self.pending.extend_from_slice(data);
        let mut start = 0;
        while let Some(end) = self.pending[start..].iter().position(|b| *b == b'\n') {
            let line = &self.pending[start..start + end];
            if !line.iter().all(u8::is_ascii_whitespace) {
                on_line(line);
            }
            start += end + 1;
        }
        self.pending.drain(..start);
        if self.pending.len() > LINE_BYTES {
            return Err("the model engine sent a line too long to read".to_string());
        }
        Ok(())
    }

    /// The last line, when the stream did not end with a newline.
    fn finish(self, on_line: &mut impl FnMut(&[u8])) {
        if !self.pending.iter().all(u8::is_ascii_whitespace) {
            on_line(&self.pending);
        }
    }
}

#[cfg(test)]
#[path = "fake_engine.rs"]
pub mod fake_engine;

#[cfg(test)]
#[path = "chat_tests.rs"]
mod tests;
