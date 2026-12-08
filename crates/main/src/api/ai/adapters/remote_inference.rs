// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! Remote inference provider adapter.
//!
//! Forwards `inference.complete` calls to a registered remote provider (e.g.
//! neuralSpring, Ollama) via JSON-RPC over Unix domain sockets or HTTP.
//! Registered at runtime via `inference.register_provider`.
//!
//! ## Transport selection
//!
//! - **UDS (default)**: `socket` param → JSON-RPC over Unix socket.
//! - **HTTP**: `endpoint` param with `http://` or `https://` scheme →
//!   Ollama-compatible REST API (`/api/generate`, `/api/embeddings`).
//!   Used when providers expose an HTTP API instead of (or alongside) UDS.

pub mod chat;

use super::{AiProviderAdapter, QualityTier};
use crate::api::ai::types::{
    ImageGenerationRequest, ImageGenerationResponse, TextGenerationRequest, TextGenerationResponse,
};
use crate::error::PrimalError;
use serde_json::json;
use tracing::{debug, warn};

/// Metadata supplied by a remote spring during `inference.register_provider`.
#[derive(Debug, Clone)]
pub struct RemoteProviderConfig {
    pub provider_id: String,
    pub socket_path: Option<String>,
    /// HTTP endpoint URL (e.g. `http://localhost:11434` for Ollama).
    /// When set, adapter uses HTTP REST instead of UDS JSON-RPC.
    pub endpoint: Option<String>,
    pub models: Vec<String>,
    pub supported_tasks: Vec<String>,
    pub supports_streaming: bool,
    pub max_context_size: usize,
    pub quality_tier: Option<String>,
    pub cost_per_unit: Option<f64>,
}

/// Read timeout for UDS inference calls (env: `SQUIRREL_INFERENCE_TIMEOUT_SECS`, default 120s).
fn inference_uds_read_timeout() -> std::time::Duration {
    let secs = std::env::var("SQUIRREL_INFERENCE_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(120);
    std::time::Duration::from_secs(secs)
}

/// Provider id used for the engine named by `LOCAL_AI_ENDPOINT`.
pub const LOCAL_HTTP_PROVIDER_ID: &str = "local-ai";

/// Describe an Ollama-compatible HTTP engine as a provider by asking it
/// which models it has (`GET /api/tags`).
///
/// The model used when a request names none is `LOCAL_AI_DEFAULT_MODEL` when
/// the engine has it, otherwise the first model that is not an embedding
/// model. Fails when the engine has no model that can answer.
pub async fn local_http_provider(endpoint: &str) -> Result<RemoteProviderConfig, PrimalError> {
    let endpoint = endpoint.trim_end_matches('/');
    let tags = get_http_json(
        &format!("{endpoint}/api/tags"),
        std::time::Duration::from_secs(3),
    )
    .await
    .map_err(|e| PrimalError::OperationFailed(format!("Cannot list models at {endpoint}: {e}")))?;

    let wanted = std::env::var(universal_constants::env_vars::ai::local::DEFAULT_MODEL).ok();
    let models = chat_models(&tags, wanted.as_deref());
    if models.is_empty() {
        return Err(PrimalError::OperationFailed(format!(
            "Local AI at {endpoint} has no model that can answer"
        )));
    }

    Ok(RemoteProviderConfig {
        provider_id: LOCAL_HTTP_PROVIDER_ID.to_string(),
        socket_path: None,
        endpoint: Some(endpoint.to_string()),
        models,
        supported_tasks: vec!["text_generation".to_string(), "chat".to_string()],
        supports_streaming: false,
        max_context_size: 4096,
        quality_tier: None,
        cost_per_unit: Some(0.0),
    })
}

/// The models of an `/api/tags` reply that can answer, `wanted` first.
/// Embedding models are left out: they cannot complete text.
fn chat_models(tags: &serde_json::Value, wanted: Option<&str>) -> Vec<String> {
    let mut names: Vec<String> = tags
        .get("models")
        .and_then(|m| m.as_array())
        .map(|list| {
            list.iter()
                .filter(|m| {
                    let family = m
                        .get("details")
                        .and_then(|d| d.get("family"))
                        .and_then(|f| f.as_str())
                        .unwrap_or_default();
                    !family.contains("bert")
                })
                .filter_map(|m| m.get("name").and_then(|n| n.as_str()))
                .filter(|name| !name.contains("embed"))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    if let Some(wanted) = wanted {
        // "gaia" also means "gaia:latest".
        let tagged = format!("{wanted}:latest");
        if let Some(at) = names.iter().position(|n| n == wanted || *n == tagged) {
            let first = names.remove(at);
            names.insert(0, first);
        } else {
            warn!(
                model = wanted,
                "LOCAL_AI_DEFAULT_MODEL is not among the engine's models"
            );
        }
    }
    names
}

/// Adapter that routes inference to a remote provider over UDS JSON-RPC or HTTP REST.
pub struct RemoteInferenceAdapter {
    config: RemoteProviderConfig,
    /// The provider's models with what each can do, and when they were asked
    /// for (see `chat::chat_models`).
    chat_models: tokio::sync::Mutex<Option<(std::time::Instant, Vec<chat::ChatModel>)>>,
}

impl RemoteInferenceAdapter {
    #[must_use]
    pub const fn new(config: RemoteProviderConfig) -> Self {
        Self {
            config,
            chat_models: tokio::sync::Mutex::const_new(None),
        }
    }

    /// Model names declared at registration time.
    pub fn model_names(&self) -> &[String] {
        &self.config.models
    }

    /// Whether this provider declared embedding support in `supported_tasks`.
    pub fn supports_embedding(&self) -> bool {
        self.config
            .supported_tasks
            .iter()
            .any(|t| t == "embedding" || t == "inference.embed" || t == "text_embedding")
    }

    /// Whether what is sent to this provider stays on this device: a Unix
    /// socket, or an HTTP endpoint on the loopback address.
    pub fn on_this_device(&self) -> bool {
        match self.endpoint_host() {
            None => self.config.socket_path.is_some(),
            Some(host) => {
                host.eq_ignore_ascii_case("localhost")
                    || host
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            }
        }
    }

    /// Authorized for sovereign local policy: UDS, loopback, RFC1918, or `*.lan`.
    /// Public cloud hosts (e.g. openrouter.ai) are discovered ≠ authorized.
    pub fn is_authorized_local_endpoint(&self) -> bool {
        if self.config.endpoint.is_none() {
            return self.config.socket_path.is_some();
        }
        let Some(host) = self.endpoint_host() else {
            return false;
        };
        if host.eq_ignore_ascii_case("localhost") || host.ends_with(".lan") {
            return true;
        }
        match host.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(v4)) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local()
            }
            Ok(std::net::IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
            Err(_) => false,
        }
    }

    fn endpoint_host(&self) -> Option<&str> {
        let endpoint = self.config.endpoint.as_deref()?;
        let rest = endpoint
            .strip_prefix("http://")
            .or_else(|| endpoint.strip_prefix("https://"))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host_port = authority.rsplit('@').next().unwrap_or_default();
        Some(host_port.strip_prefix('[').map_or_else(
            || {
                host_port
                    .rsplit_once(':')
                    .map_or(host_port, |(host, _)| host)
            },
            |v6| v6.split(']').next().unwrap_or_default(),
        ))
    }

    /// Whether this provider was registered with an HTTP endpoint.
    fn is_http(&self) -> bool {
        self.config
            .endpoint
            .as_ref()
            .is_some_and(|e| e.starts_with("http://") || e.starts_with("https://"))
    }

    /// Forward an `inference.embed` call to the remote provider.
    pub async fn generate_embedding(
        &self,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value, PrimalError> {
        if self.is_http() {
            return self.http_embed(params).await;
        }

        let Some(socket) = &self.config.socket_path else {
            return Err(PrimalError::Configuration(
                "Remote inference provider has no socket path or endpoint".into(),
            ));
        };

        debug!(
            provider = self.config.provider_id.as_str(),
            socket = socket.as_str(),
            "Forwarding inference.embed to remote spring (UDS)"
        );

        let rpc_request = json!({
            "jsonrpc": "2.0",
            "method": "inference.embed",
            "params": params,
            "id": 1,
        });

        let socket_path = std::path::Path::new(socket);
        let parsed = crate::capabilities::lifecycle::send_jsonrpc_with_timeout(
            socket_path,
            &rpc_request,
            inference_uds_read_timeout(),
        )
        .await
        .map_err(|e| {
            warn!(
                provider = self.config.provider_id.as_str(),
                error = %e,
                "Remote embedding call failed"
            );
            PrimalError::Internal(format!("Remote embedding call to {socket} failed: {e}"))
        })?;

        parsed.get("result").cloned().ok_or_else(|| {
            let err_msg = parsed
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("unknown error");
            PrimalError::Internal(format!("Remote embedding error: {err_msg}"))
        })
    }

    /// HTTP embedding via Ollama `/api/embeddings`.
    async fn http_embed(
        &self,
        params: &serde_json::Value,
    ) -> Result<serde_json::Value, PrimalError> {
        let endpoint = self.config.endpoint.as_deref().unwrap_or_default();
        let model = params
            .get("model")
            .and_then(|v| v.as_str())
            .or_else(|| self.config.models.first().map(String::as_str))
            .unwrap_or("default");
        let input = params
            .get("input")
            .or_else(|| params.get("text"))
            .cloned()
            .unwrap_or_else(|| json!(""));

        let body = json!({ "model": model, "prompt": input });
        let url = format!("{endpoint}/api/embeddings");

        let response = send_http_json(&url, &body).await.map_err(|e| {
            PrimalError::Internal(format!("HTTP embedding to {endpoint} failed: {e}"))
        })?;

        Ok(json!({ "embedding": response.get("embedding") }))
    }

    /// HTTP text generation via Ollama `/api/generate`.
    async fn http_generate(
        &self,
        request: &TextGenerationRequest,
    ) -> Result<TextGenerationResponse, PrimalError> {
        let endpoint = self.config.endpoint.as_deref().unwrap_or_default();
        let model = request
            .model
            .as_deref()
            .or_else(|| self.config.models.first().map(String::as_str))
            .unwrap_or("default");

        let body = json!({
            "model": model,
            "prompt": request.prompt,
            "stream": false,
            "options": {
                "temperature": request.temperature,
                "num_predict": request.max_tokens,
            }
        });
        let url = format!("{endpoint}/api/generate");

        debug!(
            provider = self.config.provider_id.as_str(),
            url = url.as_str(),
            model = model,
            "Forwarding inference.complete to HTTP provider"
        );

        let response = send_http_json(&url, &body).await.map_err(|e| {
            PrimalError::Internal(format!("HTTP inference to {endpoint} failed: {e}"))
        })?;

        let text = response
            .get("response")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let resp_model = response
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or(model)
            .to_string();

        Ok(TextGenerationResponse {
            text,
            model: resp_model,
            provider_id: self.config.provider_id.clone(),
            usage: None,
            cost_usd: None,
            latency_ms: 0,
        })
    }

    /// Check HTTP provider health via transport connect.
    async fn http_is_available(&self) -> bool {
        let Some(endpoint) = &self.config.endpoint else {
            return false;
        };
        let Some(transport_ep) = parse_http_transport_endpoint(endpoint) else {
            return false;
        };
        crate::transport::connect_transport_with_timeout(
            &transport_ep,
            std::time::Duration::from_secs(2),
        )
        .await
        .is_ok()
    }
}

impl AiProviderAdapter for RemoteInferenceAdapter {
    fn provider_id(&self) -> &str {
        &self.config.provider_id
    }

    fn provider_name(&self) -> &str {
        &self.config.provider_id
    }

    fn is_local(&self) -> bool {
        // Sovereign local = UDS or organism LAN/loopback HTTP — never public cloud.
        // (Bugfix: `is_http()` alone treated OpenRouter as local.)
        self.is_authorized_local_endpoint()
    }

    fn cost_per_unit(&self) -> Option<f64> {
        self.config.cost_per_unit
    }

    fn avg_latency_ms(&self) -> u64 {
        if self.is_http() { 100 } else { 50 }
    }

    fn quality_tier(&self) -> QualityTier {
        match self.config.quality_tier.as_deref() {
            Some("basic") => QualityTier::Basic,
            Some("fast") => QualityTier::Fast,
            Some("high") => QualityTier::High,
            Some("premium") => QualityTier::Premium,
            _ => QualityTier::Standard,
        }
    }

    fn supports_text_generation(&self) -> bool {
        self.config.supported_tasks.is_empty()
            || self
                .config
                .supported_tasks
                .iter()
                .any(|t| t == "text_generation" || t == "chat" || t == "inference.complete")
    }

    fn supports_image_generation(&self) -> bool {
        self.config
            .supported_tasks
            .iter()
            .any(|t| t == "image_generation" || t == "inference.image")
    }

    async fn is_available(&self) -> bool {
        if self.is_http() {
            return self.http_is_available().await;
        }
        let Some(socket) = &self.config.socket_path else {
            return false;
        };
        std::path::Path::new(socket).exists()
    }

    async fn generate_text(
        &self,
        request: TextGenerationRequest,
    ) -> Result<TextGenerationResponse, PrimalError> {
        if self.is_http() {
            return self.http_generate(&request).await;
        }

        let Some(socket) = &self.config.socket_path else {
            return Err(PrimalError::Configuration(
                "Remote inference provider has no socket path or endpoint".into(),
            ));
        };

        debug!(
            provider = self.config.provider_id.as_str(),
            socket = socket.as_str(),
            "Forwarding inference.complete to remote spring (UDS)"
        );

        let rpc_request = json!({
            "jsonrpc": "2.0",
            "method": "inference.complete",
            "params": {
                "prompt": request.prompt,
                "model": request.model,
                "temperature": request.temperature,
                "max_tokens": request.max_tokens,
            },
            "id": 1,
        });

        let socket_path = std::path::Path::new(socket);
        let parsed = crate::capabilities::lifecycle::send_jsonrpc_with_timeout(
            socket_path,
            &rpc_request,
            inference_uds_read_timeout(),
        )
        .await
        .map_err(|e| {
            warn!(
                provider = self.config.provider_id.as_str(),
                error = %e,
                "Remote inference call failed"
            );
            PrimalError::Internal(format!("Remote inference call to {socket} failed: {e}"))
        })?;

        let result = parsed.get("result").ok_or_else(|| {
            let err_msg = parsed
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("unknown error");
            PrimalError::Internal(format!("Remote inference error: {err_msg}"))
        })?;

        let text = result
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let model = result
            .get("model")
            .and_then(|v| v.as_str())
            .unwrap_or(&self.config.provider_id)
            .to_string();

        Ok(TextGenerationResponse {
            text,
            model,
            provider_id: self.config.provider_id.clone(),
            usage: None,
            cost_usd: None,
            latency_ms: 0,
        })
    }

    async fn generate_image(
        &self,
        _request: ImageGenerationRequest,
    ) -> Result<ImageGenerationResponse, PrimalError> {
        Err(PrimalError::Configuration(
            "Remote inference provider does not support image generation".into(),
        ))
    }
}

// ---------------------------------------------------------------------------
// HTTP transport helpers (lightweight, no reqwest — pure tokio TCP + HTTP/1.1)
// ---------------------------------------------------------------------------

/// Send a JSON POST request over raw TCP and parse the JSON response.
async fn send_http_json(
    url: &str,
    body: &serde_json::Value,
) -> Result<serde_json::Value, PrimalError> {
    let payload = serde_json::to_string(body)
        .map_err(|e| PrimalError::Internal(format!("JSON serialize: {e}")))?;
    http_exchange(url, Some(&payload), std::time::Duration::from_secs(120)).await
}

/// Send a GET request over raw TCP and parse the JSON response.
async fn get_http_json(
    url: &str,
    patience: std::time::Duration,
) -> Result<serde_json::Value, PrimalError> {
    http_exchange(url, None, patience).await
}

/// One HTTP/1.1 exchange: POST when there is a payload, GET otherwise.
async fn http_exchange(
    url: &str,
    payload: Option<&str>,
    patience: std::time::Duration,
) -> Result<serde_json::Value, PrimalError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let transport_ep = parse_http_transport_endpoint(url)
        .ok_or_else(|| PrimalError::Configuration(format!("Invalid HTTP endpoint URL: {url}")))?;
    let path = parse_http_path(url);
    let host = match &transport_ep {
        crate::transport::TransportEndpoint::Tcp { host, .. } => host.as_str(),
        _ => universal_constants::network::DEFAULT_LOCALHOST,
    };

    let request_str = payload.map_or_else(
        || format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"),
        |payload| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            )
        },
    );

    let mut stream = crate::transport::connect_transport_with_timeout(
        &transport_ep,
        std::time::Duration::from_secs(5),
    )
    .await
    .map_err(|e| PrimalError::Internal(format!("HTTP connect to {transport_ep}: {e}")))?;

    stream
        .write_all(request_str.as_bytes())
        .await
        .map_err(|e| PrimalError::Internal(format!("HTTP write: {e}")))?;

    let mut response_buf = Vec::with_capacity(8192);
    tokio::time::timeout(patience, stream.read_to_end(&mut response_buf))
        .await
        .map_err(|_| PrimalError::Internal("HTTP read timeout".into()))?
        .map_err(|e| PrimalError::Internal(format!("HTTP read: {e}")))?;

    let (status, body) = split_http_response(&response_buf).map_err(PrimalError::Internal)?;
    let parsed: Result<serde_json::Value, _> = serde_json::from_slice(&body);

    if !(200..300).contains(&status) {
        // Ollama explains a refusal as `{"error": "..."}`; pass its words on.
        let said = parsed
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(String::from))
            .unwrap_or_else(|| excerpt(&body));
        return Err(PrimalError::Internal(format!("HTTP {status}: {said}")));
    }

    parsed.map_err(|e| {
        PrimalError::Internal(format!("HTTP JSON parse: {e} — body: {}", excerpt(&body)))
    })
}

/// The first 200 characters of a body, for error messages.
fn excerpt(body: &[u8]) -> String {
    String::from_utf8_lossy(body).chars().take(200).collect()
}

/// Split a complete HTTP/1.1 response into its status code and body.
///
/// The request is sent with `Connection: close`, so `raw` is everything the
/// server wrote. A body sent with `Transfer-Encoding: chunked` (what Ollama
/// does for any reply over about 2 KB) is put back together; otherwise the
/// body is what follows the headers, cut to `Content-Length` when given.
fn split_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "HTTP response has no header end".to_string())?;
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let body = &raw[head_end + 4..];

    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "HTTP response has no status line".to_string())?;

    let mut chunked = false;
    let mut length: Option<usize> = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value
                .split(',')
                .any(|part| part.trim().eq_ignore_ascii_case("chunked"));
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.parse().ok();
        }
    }

    if chunked {
        return Ok((status, join_chunks(body)?));
    }
    let body = match length {
        Some(n) if n > body.len() => {
            return Err(format!(
                "HTTP response cut short: {} of {n} bytes",
                body.len()
            ));
        }
        Some(n) => &body[..n],
        None => body,
    };
    Ok((status, body.to_vec()))
}

/// Put a chunked body back together (RFC 9112 §7.1). Chunk extensions and
/// trailers are skipped.
fn join_chunks(mut rest: &[u8]) -> Result<Vec<u8>, String> {
    let mut whole = Vec::with_capacity(rest.len());
    loop {
        let line_end = rest
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| "HTTP chunked body cut short: no chunk size".to_string())?;
        let size_line = String::from_utf8_lossy(&rest[..line_end]);
        let size_hex = size_line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| format!("HTTP chunked body: bad chunk size {size_hex:?}"))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            return Ok(whole);
        }
        if rest.len() < size {
            return Err(format!(
                "HTTP chunked body cut short: {} of {size} bytes",
                rest.len()
            ));
        }
        whole.extend_from_slice(&rest[..size]);
        rest = &rest[size..];
        // Each chunk's data is followed by CRLF.
        rest = rest.strip_prefix(b"\r\n").unwrap_or(rest);
    }
}

/// Parse an HTTP URL into a `TransportEndpoint::Tcp` for connect.
fn parse_http_transport_endpoint(url: &str) -> Option<crate::transport::TransportEndpoint> {
    let without_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let host_port = without_scheme.split('/').next()?;
    if let Some((host, port_str)) = host_port.rsplit_once(':') {
        let port = port_str.parse::<u16>().ok()?;
        Some(crate::transport::TransportEndpoint::tcp(host, port))
    } else {
        Some(crate::transport::TransportEndpoint::tcp(host_port, 80))
    }
}

/// Extract the path component from an HTTP URL.
fn parse_http_path(url: &str) -> &str {
    let without_scheme = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    without_scheme
        .find('/')
        .map_or("/", |i| &without_scheme[i..])
}

#[cfg(test)]
mod http_tests {
    use super::{chat_models, excerpt, join_chunks, split_http_response};

    #[test]
    fn a_plain_body_is_read_to_its_content_length() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{\"ok\": true}\n";
        let (status, body) = split_http_response(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"{\"ok\": true}\n");
    }

    #[test]
    fn a_chunked_body_is_put_back_together() {
        // What Ollama sends for a reply over ~2 KB: sizes in hex, then data.
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n\
            b\r\n{\"response\"\r\n8;ext=1\r\n:\"Blue\"}\r\n0\r\n\r\n";
        let (status, body) = split_http_response(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"{\"response\":\"Blue\"}");
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["response"], "Blue");
    }

    #[test]
    fn header_names_match_in_any_case() {
        let raw = b"HTTP/1.1 200 OK\r\ntransfer-encoding: Chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n";
        assert_eq!(split_http_response(raw).unwrap().1, b"{}");
    }

    #[test]
    fn the_status_of_a_refusal_is_kept() {
        let raw = b"HTTP/1.1 404 Not Found\r\nContent-Length: 28\r\n\r\n{\"error\":\"model not found\"}\n";
        let (status, body) = split_http_response(raw).unwrap();
        assert_eq!(status, 404);
        assert!(String::from_utf8_lossy(&body).contains("model not found"));
    }

    #[test]
    fn a_body_cut_short_is_an_error_not_half_an_answer() {
        let short = b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\n{\"response\":";
        assert!(
            split_http_response(short)
                .unwrap_err()
                .contains("cut short")
        );

        let short_chunk =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nff\r\n{\"response\":";
        assert!(
            split_http_response(short_chunk)
                .unwrap_err()
                .contains("cut short")
        );

        // Data arrived, but the closing zero chunk never did.
        assert!(
            join_chunks(b"2\r\n{}\r\n")
                .unwrap_err()
                .contains("cut short")
        );
    }

    #[test]
    fn what_is_not_http_is_refused() {
        assert!(split_http_response(b"").is_err());
        assert!(split_http_response(b"hello\r\n\r\nworld").is_err());
        assert!(join_chunks(b"zz\r\n{}\r\n0\r\n\r\n").is_err());
    }

    #[test]
    fn embedding_models_are_not_offered_for_answers() {
        let tags = serde_json::json!({"models": [
            {"name": "nomic-embed-text:latest", "details": {"family": "nomic-bert"}},
            {"name": "all-minilm:latest", "details": {"family": "bert"}},
            {"name": "qwen2.5:7b", "details": {"family": "qwen2"}},
            {"name": "gaia:latest", "details": {"family": "qwen2"}},
            {"name": "no-details:1b"},
        ]});
        assert_eq!(
            chat_models(&tags, None),
            ["qwen2.5:7b", "gaia:latest", "no-details:1b"]
        );
    }

    #[test]
    fn the_wanted_model_comes_first() {
        let tags = serde_json::json!({"models": [
            {"name": "qwen2.5:7b"}, {"name": "gaia:latest"}, {"name": "phi3:latest"},
        ]});
        assert_eq!(
            chat_models(&tags, Some("gaia"))[0],
            "gaia:latest",
            "a bare name means :latest"
        );
        assert_eq!(chat_models(&tags, Some("phi3:latest"))[0], "phi3:latest");
        // A model the engine does not have changes nothing.
        assert_eq!(chat_models(&tags, Some("absent"))[0], "qwen2.5:7b");
        assert!(chat_models(&serde_json::json!({}), Some("gaia")).is_empty());
    }

    /// A one-shot HTTP server on loopback that answers with `reply`.
    async fn serve_once(reply: &'static [u8]) -> (String, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let (mut peer, _) = listener.accept().await.unwrap();
            let mut seen = Vec::new();
            let mut buf = [0u8; 1024];
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = peer.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                seen.extend_from_slice(&buf[..n]);
            }
            peer.write_all(reply).await.unwrap();
            peer.shutdown().await.ok();
            String::from_utf8_lossy(&seen).into_owned()
        });
        (url, served)
    }

    #[tokio::test]
    async fn an_engine_is_described_by_its_own_model_list() {
        // Chunked, as Ollama sends a long model list.
        let (url, served) = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n\
              1b\r\n{\"models\":[{\"name\":\"a:1b\"},\r\n11\r\n{\"name\":\"b:7b\"}]}\r\n0\r\n\r\n",
        )
        .await;

        let config = super::local_http_provider(&format!("{url}/"))
            .await
            .unwrap();
        let request = served.await.unwrap();
        assert!(
            request.starts_with("GET /api/tags HTTP/1.1\r\n"),
            "{request}"
        );
        assert_eq!(config.provider_id, super::LOCAL_HTTP_PROVIDER_ID);
        assert_eq!(config.endpoint.as_deref(), Some(url.as_str()));
        assert_eq!(config.socket_path, None);
        assert!(config.models.contains(&"a:1b".to_string()));
        assert!(config.models.contains(&"b:7b".to_string()));
    }

    #[tokio::test]
    async fn an_engine_without_a_model_is_not_a_provider() {
        let (url, _served) =
            serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n{\"models\":[]}").await;
        let err = super::local_http_provider(&url).await.unwrap_err();
        assert!(err.to_string().contains("no model"), "{err}");
    }

    #[test]
    fn authorized_local_accepts_loopback_and_lan_rejects_cloud() {
        use super::{RemoteInferenceAdapter, RemoteProviderConfig};
        use crate::api::ai::adapters::AiProviderAdapter;

        let loopback = RemoteInferenceAdapter::new(RemoteProviderConfig {
            provider_id: "local-ai".into(),
            socket_path: None,
            endpoint: Some("http://127.0.0.1:11435".into()),
            models: vec![],
            supported_tasks: vec![],
            supports_streaming: false,
            max_context_size: 0,
            quality_tier: None,
            cost_per_unit: None,
        });
        assert!(loopback.is_authorized_local_endpoint());
        assert!(loopback.is_local());
        assert!(loopback.on_this_device());

        let lan = RemoteInferenceAdapter::new(RemoteProviderConfig {
            provider_id: "north".into(),
            socket_path: None,
            endpoint: Some("http://192.168.4.106:11434".into()),
            models: vec![],
            supported_tasks: vec![],
            supports_streaming: false,
            max_context_size: 0,
            quality_tier: None,
            cost_per_unit: None,
        });
        assert!(lan.is_authorized_local_endpoint());
        assert!(lan.is_local());
        assert!(!lan.on_this_device());

        let cloud = RemoteInferenceAdapter::new(RemoteProviderConfig {
            provider_id: "openrouter".into(),
            socket_path: None,
            endpoint: Some("https://openrouter.ai/api/v1".into()),
            models: vec![],
            supported_tasks: vec![],
            supports_streaming: false,
            max_context_size: 0,
            quality_tier: None,
            cost_per_unit: None,
        });
        assert!(!cloud.is_authorized_local_endpoint());
        assert!(!cloud.is_local());
        assert!(!cloud.on_this_device());
    }

    #[test]
    fn an_excerpt_never_cuts_a_character_in_half() {
        // One byte, then 150 two-byte characters: byte 200 falls inside one.
        let body = format!("a{}", "é".repeat(150));
        let cut = excerpt(body.as_bytes());
        assert_eq!(cut.chars().count(), 151);
        let long = "é".repeat(400);
        assert_eq!(excerpt(long.as_bytes()).chars().count(), 200);
    }
}
