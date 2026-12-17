// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! `ai.chat` with a conversation: messages in, the model's turn out, with
//! tools and with the answer told to the caller as it is written.
//!
//! ```json
//! {"method": "ai.chat", "params": {
//!     "model": "gaia:latest",
//!     "messages": [{"role": "user", "content": "..."}],
//!     "tools": [..],
//!     "options": {"num_ctx": 16384},
//!     "stream": true,
//!     "speaker": "human"
//! }}
//! ```
//!
//! `speaker` says who wrote the last user message: `"human"`, or `"program"`
//! when an agent's own loop wrote it. It is optional, and is for the dignity
//! look at that message (see `api::ai::dignity`); a concern found there
//! comes back in the result's `note`.
//!
//! Result: `{"message": {"role": "assistant", "content": "..",
//! "tool_calls"?: [..]}, "model", "provider", "latency_ms", "note"?,
//! "usage"?: {"prompt_tokens", "completion_tokens"}}`.
//!
//! With `"stream": true`, each piece of the text is sent first as an
//! `ai.chat.delta` notification (see [`super::progress`]), and the request
//! ends if the caller hangs up. The result carries the whole message either
//! way.
//!
//! `ai.chat` with a `prompt` and no `messages` is the older single-prompt
//! call and is answered as before.

use std::time::Instant;

use serde::Deserialize;
use serde_json::{Value, json};
use tracing::info;

use super::jsonrpc_server::{JsonRpcError, JsonRpcServer, error_codes};
use super::progress;
use crate::api::ai::adapters::ChatRequest;
use crate::api::ai::dignity::Speaker;

/// Whether `ai.chat` params hold a conversation.
pub(super) fn is_conversation(params: Option<&Value>) -> bool {
    params.is_some_and(|p| p.get("messages").is_some())
}

#[derive(Debug, Deserialize)]
struct ChatParams {
    #[serde(default)]
    model: Option<String>,
    messages: Vec<Value>,
    #[serde(default)]
    tools: Option<Value>,
    #[serde(default)]
    options: Option<Value>,
    #[serde(default)]
    stream: bool,
    #[serde(default)]
    speaker: Option<String>,
}

fn invalid(message: impl Into<String>) -> JsonRpcError {
    JsonRpcError {
        code: error_codes::INVALID_PARAMS,
        message: message.into(),
        data: None,
    }
}

impl JsonRpcServer {
    /// Handle `ai.chat` with `messages`.
    pub(crate) async fn handle_chat(&self, params: Option<Value>) -> Result<Value, JsonRpcError> {
        let asked: ChatParams = self.parse_params(params)?;
        if asked.messages.is_empty() {
            return Err(invalid("Invalid parameters: `messages` is empty"));
        }
        if let Some(at) = asked
            .messages
            .iter()
            .position(|m| m.get("role").and_then(Value::as_str).is_none())
        {
            return Err(invalid(format!(
                "Invalid parameters: message {at} has no `role`"
            )));
        }
        if asked.tools.as_ref().is_some_and(|t| !t.is_array()) {
            return Err(invalid("Invalid parameters: `tools` must be a list"));
        }
        if asked.options.as_ref().is_some_and(|o| !o.is_object()) {
            return Err(invalid("Invalid parameters: `options` must be an object"));
        }

        let router = self.ai_router.as_ref().ok_or_else(|| JsonRpcError {
            code: error_codes::INTERNAL_ERROR,
            message: "AI router not configured. Configure providers to enable AI inference."
                .to_string(),
            data: None,
        })?;

        let telling = asked.stream && progress::listening();
        if telling {
            progress::watch_caller();
        }
        let request = ChatRequest {
            model: asked.model.filter(|m| !m.trim().is_empty()),
            messages: asked.messages,
            tools: asked
                .tools
                .filter(|t| t.as_array().is_some_and(|l| !l.is_empty())),
            options: asked.options,
            speaker: asked
                .speaker
                .as_deref()
                .map_or(Speaker::Unknown, Speaker::parse),
            think: None,
        };
        let tools = request
            .tools
            .as_ref()
            .and_then(|t| t.as_array())
            .map_or(0, Vec::len);
        info!(messages = request.messages.len(), tools, telling, "ai.chat");

        let piece = |text: &str| {
            progress::tell("ai.chat.delta", &json!({ "text": text }));
        };
        let start = Instant::now();
        let turn = router
            .chat(&request, telling.then_some(&piece))
            .await
            .map_err(|e| JsonRpcError {
                code: error_codes::INTERNAL_ERROR,
                message: e.to_string(),
                data: None,
            })?;

        let mut result = json!({
            "message": turn.message,
            "model": turn.model,
            "provider": turn.provider_id,
            "latency_ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
        });
        if let Some(note) = turn.note {
            result["note"] = Value::String(note);
        }
        if let Some((read, written)) = turn.usage {
            result["usage"] = json!({ "prompt_tokens": read, "completion_tokens": written });
        }
        Ok(result)
    }

    /// `ai.cross`: one model speaks, the next hears what was said.
    ///
    /// At most four models. The first hears `message` and is weighed as
    /// `speaker` (a person, unless told otherwise). Each later one hears the
    /// previous answer and is weighed as a program. Thinking is off, so a
    /// model that thinks first does not spend the reply on the thought.
    pub(crate) async fn handle_cross(&self, params: Option<Value>) -> Result<Value, JsonRpcError> {
        let params = params.unwrap_or(Value::Null);
        let message = params
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if message.is_empty() {
            return Err(invalid("Invalid parameters: `message` is empty"));
        }
        let models: Vec<String> = params
            .get("models")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("Invalid parameters: `models` must be a list"))?
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .take(4)
            .map(str::to_string)
            .collect();
        if models.len() < 2 {
            return Err(invalid(
                "Invalid parameters: `models` needs at least two names",
            ));
        }
        let first = params
            .get("speaker")
            .and_then(Value::as_str)
            .map_or(Speaker::Human, Speaker::parse);
        let router = self.ai_router.as_ref().ok_or_else(|| JsonRpcError {
            code: error_codes::INTERNAL_ERROR,
            message: "AI router not configured. Configure providers to enable AI inference."
                .to_string(),
            data: None,
        })?;

        let mut words = message.to_string();
        let mut trail = Vec::with_capacity(models.len());
        for (at, model) in models.iter().enumerate() {
            let request = ChatRequest {
                model: Some(model.clone()),
                messages: vec![json!({ "role": "user", "content": words })],
                tools: None,
                options: Some(json!({ "num_predict": 80 })),
                speaker: if at == 0 { first } else { Speaker::Program },
                think: Some(false),
            };
            let turn = router.chat(&request, None).await.map_err(|e| JsonRpcError {
                code: error_codes::INTERNAL_ERROR,
                message: e.to_string(),
                data: None,
            })?;
            let said = turn
                .message
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            trail.push(json!({
                "model": turn.model,
                "provider": turn.provider_id,
                "said": said,
                "note": turn.note,
            }));
            if !said.is_empty() {
                words = said;
            }
        }
        Ok(json!({ "trail": trail }))
    }
}

#[cfg(all(test, unix))]
#[path = "handlers_chat_tests.rs"]
mod tests;
