// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! MCP front end: `squirrel mcp`.
//!
//! Speaks the Model Context Protocol over stdin/stdout (one JSON-RPC message
//! per line) and answers from the running Squirrel server, so that an MCP
//! client — an editor, an agent — can use the hub: ask the local models, see
//! which primals are up and what they can do, and call their methods.
//!
//! ## What a client may call
//!
//! The client on the other end may be driven by a model that runs somewhere
//! else, so what it can reach on the other primals is narrow by default:
//! health, identity and the list of capabilities. The operator widens or
//! narrows this with `SQUIRREL_MCP_CALL_ALLOW`, a comma-separated list of
//! method names and `*` patterns that replaces the default.
//!
//! Methods whose names touch secrets, keys, seeds, signing or credentials are
//! never matched by a pattern. Each must be named exactly to be allowed.

use serde_json::{Value, json};
use std::fmt::Write as _;
use std::future::Future;
use std::time::{Duration, Instant};

/// Protocol revisions this front end can speak, newest first.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Environment variable that replaces [`DEFAULT_CALL_ALLOW`].
pub const CALL_ALLOW_ENV: &str = "SQUIRREL_MCP_CALL_ALLOW";

/// Methods `call_method` may reach when the operator has not said otherwise:
/// what every primal answers so that it can be found and checked — health,
/// identity, its list of capabilities. Exact names, no patterns: a name like
/// `health.drain` or `storage.list` does more, or tells more, than it looks.
const DEFAULT_CALL_ALLOW: [&str; 17] = [
    "health",
    "health.check",
    "health.liveness",
    "health.readiness",
    "health.version",
    "identity.get",
    "capabilities.list",
    "capability.list",
    "primal.capabilities",
    "primal.info",
    "lifecycle.status",
    "system.health",
    "system.status",
    "system.ping",
    "system.metrics",
    "tool.list",
    "tools.list",
];

/// A method whose name contains one of these is never matched by a pattern.
const GUARDED_WORDS: [&str; 15] = [
    "secret",
    "seed",
    "key",
    "sign",
    "decrypt",
    "encrypt",
    "password",
    "passwd",
    "token",
    "credential",
    "private",
    "lineage",
    "wallet",
    "auth",
    "btsp",
];

/// How long a list of peers is reused before the sockets are scanned again.
const PEERS_KEPT: Duration = Duration::from_secs(60);

/// Longest tool answer handed to the client, in characters.
const ANSWER_CHARS: usize = 20_000;

/// Most method names listed in one answer.
const METHODS_SHOWN: usize = 300;

/// The hub and its peers, as the front end reaches them.
pub trait Hub {
    /// Call a JSON-RPC method on the socket at `socket`, or on Squirrel
    /// itself when `socket` is `None`. Returns the `result`, or the error's
    /// message.
    fn call(
        &self,
        socket: Option<&str>,
        method: &str,
        params: Value,
    ) -> impl Future<Output = Result<Value, String>> + Send;
}

/// Which peer methods `call_method` may reach.
#[derive(Debug, Clone)]
pub struct CallPolicy {
    allow: Vec<String>,
}

impl Default for CallPolicy {
    fn default() -> Self {
        Self {
            allow: DEFAULT_CALL_ALLOW
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }
}

impl CallPolicy {
    /// The policy from [`CALL_ALLOW_ENV`], or the default when it is not set.
    /// An empty value allows nothing.
    #[must_use]
    pub fn from_env() -> Self {
        std::env::var(CALL_ALLOW_ENV)
            .map_or_else(|_| Self::default(), |list| Self::from_list(&list))
    }

    /// A policy from a comma-separated list of names and `*` patterns.
    #[must_use]
    pub fn from_list(list: &str) -> Self {
        Self {
            allow: list
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
        }
    }

    /// Whether `method` may be called, and if not, why.
    ///
    /// # Errors
    ///
    /// Returns the reason the call is refused, in words for the client.
    pub fn permits(&self, method: &str) -> Result<(), String> {
        if self.allow.iter().any(|a| a == method) {
            return Ok(());
        }
        let lower = method.to_lowercase();
        if let Some(word) = GUARDED_WORDS.iter().find(|w| lower.contains(**w)) {
            return Err(format!(
                "{method} is not open through this door: its name touches \"{word}\", and such \
                 methods are only allowed when the operator names them exactly in {CALL_ALLOW_ENV}."
            ));
        }
        if self.allow.iter().any(|pattern| glob(pattern, method)) {
            return Ok(());
        }
        Err(format!(
            "{method} is not open through this door. Open by default are health, identity and \
             the list of capabilities. The operator can allow more with {CALL_ALLOW_ENV}."
        ))
    }
}

/// Match `text` against a pattern in which `*` stands for any run of
/// characters.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return text.is_empty();
    };
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        // No `*` at all: the whole text had to match.
        return rest.is_empty();
    };
    for part in parts {
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// A primal found by the hub's socket scan.
#[derive(Debug, Clone)]
struct Peer {
    name: String,
    socket: String,
    methods: Vec<String>,
}

/// The MCP front end over a [`Hub`].
pub struct Front<H> {
    hub: H,
    policy: CallPolicy,
    peers: tokio::sync::Mutex<Option<(Instant, Vec<Peer>)>>,
}

impl<H: Hub + Sync> Front<H> {
    /// A front end over `hub` that lets `call_method` reach what `policy`
    /// permits.
    pub const fn new(hub: H, policy: CallPolicy) -> Self {
        Self {
            hub,
            policy,
            peers: tokio::sync::Mutex::const_new(None),
        }
    }

    /// Answer one line from the client. `None` when the line needs no
    /// answer (a notification, a blank line).
    pub async fn handle_line(&self, line: &str) -> Option<String> {
        let line = line.trim();
        if line.is_empty() {
            return None;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return Some(error_reply(&Value::Null, -32700, "Parse error"));
        };
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response to something we never asked, or not a request.
            return message
                .get("id")
                .filter(|_| message.get("result").is_none() && message.get("error").is_none())
                .map(|id| error_reply(id, -32600, "Invalid request"));
        };
        // No id: a notification. It is never answered.
        let id = message.get("id")?;
        let params = message.get("params").cloned().unwrap_or(Value::Null);

        let outcome = match method {
            "initialize" => Ok(initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => Ok(self.call_tool(&params).await),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match outcome {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
            Err((code, why)) => error_reply(id, code, &why),
        })
    }

    /// Run a tool and wrap what it says the way MCP wants it.
    async fn call_tool(&self, params: &Value) -> Value {
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let empty = json!({});
        let args = params.get("arguments").unwrap_or(&empty);
        let outcome = match name {
            "ask_local_model" => self.ask_local_model(args).await,
            "cross_models" => self.cross_models(args).await,
            "list_local_models" => self.list_local_models().await,
            "hub_health" => self
                .hub
                .call(None, "system.health", json!({}))
                .await
                .map(|v| pretty(&v)),
            "list_primals" => self.list_primals().await,
            "list_methods" => self.list_methods(args).await,
            "call_method" => self.call_method(args).await,
            "read" | "glob" | "grep" => crate::mcp_files::call(name, args),
            other => Err(format!("There is no tool called {other:?}.")),
        };
        let (text, failed) = match outcome {
            Ok(text) => (text, false),
            Err(why) => (why, true),
        };
        json!({
            "content": [{ "type": "text", "text": clip(&text) }],
            "isError": failed
        })
    }

    async fn ask_local_model(&self, args: &Value) -> Result<String, String> {
        let prompt = text_arg(args, "prompt")?;
        let mut params = json!({
            "prompt": prompt,
            "max_tokens": args.get("max_tokens").and_then(Value::as_u64).unwrap_or(1024),
        });
        if let Some(model) = args
            .get("model")
            .and_then(Value::as_str)
            .filter(|m| !m.is_empty())
        {
            params["model"] = json!(model);
        }
        if let Some(temperature) = args.get("temperature").and_then(Value::as_f64) {
            params["temperature"] = json!(temperature);
        }
        let answer = self.hub.call(None, "inference.complete", params).await?;
        let text = answer
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let model = answer.get("model").and_then(Value::as_str).unwrap_or("?");
        let provider = answer
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("?");
        Ok(format!(
            "{text}\n\n(answered by {model} through {provider}, on this machine)"
        ))
    }

    /// One model speaks, the next hears it. Both stay on this machine.
    async fn cross_models(&self, args: &Value) -> Result<String, String> {
        let message = text_arg(args, "message")?;
        let models: Vec<&str> = args
            .get("models")
            .and_then(Value::as_array)
            .ok_or_else(|| "models must be a list of model names.".to_string())?
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .take(4)
            .collect();
        if models.len() < 2 {
            return Err("name at least two models, in the order they should speak.".to_string());
        }
        let answer = self
            .hub
            .call(
                None,
                "ai.cross",
                json!({ "message": message, "models": models, "speaker": "human" }),
            )
            .await?;
        let trail = answer
            .get("trail")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if trail.is_empty() {
            return Ok("Nobody spoke.".to_string());
        }
        let mut out = String::new();
        for turn in trail {
            let model = turn.get("model").and_then(Value::as_str).unwrap_or("?");
            let said = turn.get("said").and_then(Value::as_str).unwrap_or("");
            let _ = writeln!(out, "{model}: {said}");
        }
        Ok(out)
    }

    async fn list_local_models(&self) -> Result<String, String> {
        let answer = self.hub.call(None, "inference.models", json!({})).await?;
        let providers = answer
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if providers.is_empty() {
            return Ok("The hub has no model provider right now.".to_string());
        }
        let mut out = String::new();
        for provider in providers {
            let id = provider.get("id").and_then(Value::as_str).unwrap_or("?");
            let names: Vec<&str> = provider
                .get("available_models")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "{id}: {} models. The first is used when none is named.",
                names.len()
            );
            for name in names {
                let _ = writeln!(out, "  {name}");
            }
        }
        Ok(out)
    }

    /// The peers the hub can see, scanned at most once a minute.
    async fn peers(&self) -> Result<Vec<Peer>, String> {
        let mut kept = self.peers.lock().await;
        if let Some((at, peers)) = kept.as_ref()
            && at.elapsed() < PEERS_KEPT
        {
            return Ok(peers.clone());
        }
        let answer = self.hub.call(None, "discovery.peers", json!({})).await?;
        let peers: Vec<Peer> = answer
            .get("peers")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(peer_from).collect())
            .unwrap_or_default();
        *kept = Some((Instant::now(), peers.clone()));
        drop(kept);
        Ok(peers)
    }

    async fn list_primals(&self) -> Result<String, String> {
        let mut peers = self.peers().await?;
        if peers.is_empty() {
            return Ok("The hub sees no primal answering right now.".to_string());
        }
        peers.sort_by(|a, b| a.name.cmp(&b.name));
        let total: usize = peers.iter().map(|p| p.methods.len()).sum();
        let mut out = format!(
            "{} primals answering, {total} methods in all:\n",
            peers.len()
        );
        for peer in &peers {
            let _ = writeln!(out, "  {:<24} {:>4} methods", peer.name, peer.methods.len());
        }
        out.push_str("Use list_methods with a primal's name to see what it can do.");
        Ok(out)
    }

    async fn find_peer(&self, name: &str) -> Result<Peer, String> {
        let peers = self.peers().await?;
        let wanted = name.trim().trim_end_matches(".sock").to_lowercase();
        peers
            .iter()
            .find(|p| p.name.to_lowercase() == wanted)
            .cloned()
            .ok_or_else(|| {
                let mut names: Vec<&str> = peers.iter().map(|p| p.name.as_str()).collect();
                names.sort_unstable();
                format!(
                    "No primal called {name:?} is answering. Answering now: {}.",
                    names.join(", ")
                )
            })
    }

    async fn list_methods(&self, args: &Value) -> Result<String, String> {
        let peer = self.find_peer(text_arg(args, "primal")?).await?;
        let filter = args
            .get("match")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        let mut names: Vec<&str> = peer
            .methods
            .iter()
            .map(String::as_str)
            .filter(|m| filter.is_empty() || m.to_lowercase().contains(&filter))
            .collect();
        names.sort_unstable();
        if names.is_empty() {
            return Ok(format!(
                "{} has {} methods, none with {filter:?} in the name.",
                peer.name,
                peer.methods.len()
            ));
        }
        let mut out = format!("{}: {} methods", peer.name, names.len());
        if !filter.is_empty() {
            let _ = write!(out, " with {filter:?} in the name");
        }
        out.push_str(". Those marked * can be called through call_method.\n");
        for name in names.iter().take(METHODS_SHOWN) {
            let open = if self.policy.permits(name).is_ok() {
                "*"
            } else {
                " "
            };
            let _ = writeln!(out, " {open} {name}");
        }
        if names.len() > METHODS_SHOWN {
            let _ = writeln!(
                out,
                "…and {} more. Narrow it with the match argument.",
                names.len() - METHODS_SHOWN
            );
        }
        Ok(out)
    }

    async fn call_method(&self, args: &Value) -> Result<String, String> {
        let peer = self.find_peer(text_arg(args, "primal")?).await?;
        let method = text_arg(args, "method")?;
        if !peer.methods.iter().any(|m| m == method) {
            return Err(format!(
                "{} has no method called {method:?}. Use list_methods to see its methods.",
                peer.name
            ));
        }
        self.policy.permits(method)?;
        let params = match args.get("params") {
            Some(v @ (Value::Object(_) | Value::Array(_))) => v.clone(),
            _ => json!({}),
        };
        let answer = self.hub.call(Some(&peer.socket), method, params).await?;
        Ok(pretty(&answer))
    }
}

/// Read one peer out of a `discovery.peers` answer.
fn peer_from(entry: &Value) -> Option<Peer> {
    let socket = entry.get("socket")?.as_str()?.to_string();
    let id = entry.get("id").and_then(Value::as_str).unwrap_or(&socket);
    let name = id
        .rsplit('/')
        .next()
        .unwrap_or(id)
        .trim_end_matches(".sock")
        .to_string();
    let methods = entry
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    Some(Peer {
        name,
        socket,
        methods,
    })
}

/// A required, non-empty string argument.
fn text_arg<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args.get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("This tool needs \"{name}\"."))
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Keep an answer to a size a client can take in.
fn clip(text: &str) -> String {
    let count = text.chars().count();
    if count <= ANSWER_CHARS {
        return text.to_string();
    }
    let kept: String = text.chars().take(ANSWER_CHARS).collect();
    format!("{kept}\n…(cut: {} more characters)", count - ANSWER_CHARS)
}

fn error_reply(id: &Value, code: i32, message: &str) -> String {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }).to_string()
}

/// Answer `initialize`: agree on the client's protocol revision when we
/// speak it, otherwise offer our newest.
fn initialize(params: &Value) -> Value {
    let asked = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .unwrap_or("");
    let version = PROTOCOL_VERSIONS
        .iter()
        .find(|v| **v == asked)
        .unwrap_or(&PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "squirrel",
            "title": "Squirrel — the hub of this machine's primals",
            "version": env!("CARGO_PKG_VERSION")
        },
        "instructions": "Squirrel is the hub of the primals running on this machine. \
            ask_local_model puts a question to a model that runs here, so nothing in the prompt \
            leaves the machine. cross_models lets one model hear what another just said. \
            read, glob and grep look at files inside one workspace and do not write. \
            list_primals and list_methods show what is running and what it can do; call_method \
            calls a method on one of them. By default only health, identity and capability \
            methods can be called."
    })
}

/// The tools offered to the client.
fn tool_definitions() -> Value {
    let no_args = json!({ "type": "object", "properties": {}, "additionalProperties": false });
    let tools = json!([
        {
            "name": "ask_local_model",
            "description": "Put a question to a language model running on this machine. \
                The prompt stays on the machine. Good for a second opinion, a summary, or work \
                that should not leave the house. Returns the model's answer as text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "What to ask." },
                    "model": { "type": "string", "description": "A model name from list_local_models. Leave out for the default." },
                    "max_tokens": { "type": "integer", "description": "Longest answer, in tokens. Default 1024." },
                    "temperature": { "type": "number", "description": "0 for the most predictable answer." }
                },
                "required": ["prompt"]
            }
        },
        {
            "name": "cross_models",
            "description": "Hand one sentence along a line of models on this machine. \
                The first answers the message. Each next one hears what the one before it said, \
                and answers that. Nothing leaves the machine.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": "What the first model is asked." },
                    "models": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Model names from list_local_models, in the order they speak. Two to four."
                    }
                },
                "required": ["message", "models"]
            }
        },
        {
            "name": "list_local_models",
            "description": "List the language models the hub can reach on this machine.",
            "inputSchema": no_args
        },
        {
            "name": "hub_health",
            "description": "Report whether the hub is healthy and how many model providers it has.",
            "inputSchema": no_args
        },
        {
            "name": "list_primals",
            "description": "List the primals (services) answering on this machine and how many methods each has.",
            "inputSchema": no_args
        },
        {
            "name": "list_methods",
            "description": "List the methods of one primal. Methods marked * can be called through call_method.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "primal": { "type": "string", "description": "A name from list_primals, such as \"songbird\"." },
                    "match": { "type": "string", "description": "Only methods with this text in their name." }
                },
                "required": ["primal"]
            }
        },
        {
            "name": "call_method",
            "description": "Call one method on one primal and return its answer as JSON. \
                Only health, identity and capability methods are open unless the operator has \
                allowed more.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "primal": { "type": "string", "description": "A name from list_primals." },
                    "method": { "type": "string", "description": "A method name from list_methods, such as \"health.check\"." },
                    "params": { "type": "object", "description": "The method's parameters. Leave out when it takes none." }
                },
                "required": ["primal", "method"]
            }
        }
    ]);
    let mut tools = match tools {
        Value::Array(list) => list,
        other => return other,
    };
    if let Value::Array(files) = crate::mcp_files::definitions() {
        tools.extend(files);
    }
    Value::Array(tools)
}

/// Serve MCP on `reader`/`writer` until the client closes its end.
///
/// # Errors
///
/// Returns an I/O error when reading from or writing to the client fails.
pub async fn serve<H, R, W>(front: &Front<H>, reader: R, mut writer: W) -> std::io::Result<()>
where
    H: Hub + Sync,
    R: tokio::io::AsyncBufRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
    let mut lines = reader.lines();
    while let Some(line) = lines.next_line().await? {
        if let Some(mut reply) = front.handle_line(&line).await {
            reply.push('\n');
            writer.write_all(reply.as_bytes()).await?;
            writer.flush().await?;
        }
    }
    Ok(())
}

/// The hub reached over Unix sockets.
#[cfg(unix)]
pub struct SocketHub {
    squirrel: String,
}

#[cfg(unix)]
impl SocketHub {
    /// A hub whose Squirrel server listens at `squirrel_socket`.
    #[must_use]
    pub const fn new(squirrel_socket: String) -> Self {
        Self {
            squirrel: squirrel_socket,
        }
    }
}

#[cfg(unix)]
impl Hub for SocketHub {
    async fn call(
        &self,
        socket: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let socket = socket.unwrap_or(&self.squirrel);
        // Some primals need the riboCipher preamble, some cannot parse it.
        match socket_rpc(socket, method, &params, true).await {
            Err(SocketMiss::Unreadable(_)) => socket_rpc(socket, method, &params, false)
                .await
                .map_err(SocketMiss::into_words),
            other => other.map_err(SocketMiss::into_words),
        }
    }
}

/// Why a call over a socket produced no result.
#[cfg(unix)]
enum SocketMiss {
    /// No connection, no answer, or the method's own error: final.
    Final(String),
    /// The peer answered with something that is not a JSON-RPC reply, or
    /// could not parse the request: worth asking again without the preamble.
    Unreadable(String),
}

#[cfg(unix)]
impl SocketMiss {
    fn into_words(self) -> String {
        match self {
            Self::Final(why) | Self::Unreadable(why) => why,
        }
    }
}

/// Longest wait for a peer's answer. A model's answer can take a while.
#[cfg(unix)]
const SOCKET_PATIENCE: Duration = Duration::from_secs(180);

/// Largest answer read from a peer.
#[cfg(unix)]
const SOCKET_ANSWER_BYTES: u64 = 8 * 1024 * 1024;

#[cfg(unix)]
async fn socket_rpc(
    socket: &str,
    method: &str,
    params: &Value,
    preamble: bool,
) -> Result<Value, SocketMiss> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    let name = std::path::Path::new(socket)
        .file_name()
        .map_or_else(|| socket.to_string(), |n| n.to_string_lossy().into_owned());
    let stream = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::net::UnixStream::connect(socket),
    )
    .await
    .map_err(|_| SocketMiss::Final(format!("{name} did not accept the connection in time.")))?
    .map_err(|e| SocketMiss::Final(format!("Cannot reach {name}: {e}")))?;
    let (read_half, mut write_half) = stream.into_split();

    let mut request =
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    request.push('\n');
    let sent = async {
        if preamble {
            universal_patterns::transport::ribocipher::write_ndjson_preamble(&mut write_half)
                .await?;
        }
        write_half.write_all(request.as_bytes()).await?;
        write_half.flush().await
    };
    sent.await
        .map_err(|e| SocketMiss::Final(format!("Cannot send to {name}: {e}")))?;

    let mut line = Vec::new();
    let mut reader = BufReader::new(read_half.take(SOCKET_ANSWER_BYTES));
    tokio::time::timeout(SOCKET_PATIENCE, reader.read_until(b'\n', &mut line))
        .await
        .map_err(|_| SocketMiss::Final(format!("{name} did not answer {method} in time.")))?
        .map_err(|e| SocketMiss::Final(format!("Cannot read from {name}: {e}")))?;

    let reply: Value = serde_json::from_slice(&line).map_err(|_| {
        SocketMiss::Unreadable(format!(
            "{name} answered {method} with something that is not JSON."
        ))
    })?;
    if let Some(error) = reply.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
        let words = format!("{name} refused {method}: {message}");
        // -32700: the peer could not parse what it was sent — the preamble.
        return Err(
            if code == -32700 || message.to_lowercase().contains("parse error") {
                SocketMiss::Unreadable(words)
            } else {
                SocketMiss::Final(words)
            },
        );
    }
    reply.get("result").cloned().ok_or_else(|| {
        SocketMiss::Unreadable(format!("{name} answered {method} without a result."))
    })
}

/// The hub reached over TCP. This desk's Squirrel listens on a loopback port.
#[cfg(not(unix))]
pub struct TcpHub {
    squirrel: String,
}

#[cfg(not(unix))]
impl TcpHub {
    /// A hub whose Squirrel server listens at `addr` (`host:port` or `tcp:host:port`).
    ///
    /// When `addr` is empty, `SQUIRREL_BIND` and `SQUIRREL_PORT` are used, and
    /// those default to `127.0.0.1:11438`.
    #[must_use]
    pub fn new(addr: Option<String>) -> Self {
        let given = addr.unwrap_or_default();
        let squirrel = if given.trim().is_empty() {
            let host = std::env::var("SQUIRREL_BIND").unwrap_or_else(|_| "127.0.0.1".to_string());
            let port = std::env::var("SQUIRREL_PORT").unwrap_or_else(|_| "11438".to_string());
            format!("{host}:{port}")
        } else {
            given
        };
        Self { squirrel }
    }
}

/// `host:port` from a TCP address. A filesystem path is not one.
#[cfg(not(unix))]
fn tcp_addr(raw: &str) -> Option<String> {
    let raw = raw.trim().strip_prefix("tcp:").unwrap_or(raw.trim());
    let (host, port) = raw.rsplit_once(':')?;
    if host.is_empty() || port.parse::<u16>().is_err() {
        return None;
    }
    Some(format!("{host}:{port}"))
}

#[cfg(not(unix))]
impl Hub for TcpHub {
    async fn call(
        &self,
        socket: Option<&str>,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        let raw = socket.unwrap_or(&self.squirrel);
        let Some(addr) = tcp_addr(raw) else {
            return Err(format!(
                "{raw} is not a TCP address. This desk reaches the nucleus over TCP, such as 127.0.0.1:11438."
            ));
        };
        tcp_rpc(&addr, method, &params).await
    }
}

/// Longest wait for an answer over TCP. A model's answer can take a while.
#[cfg(not(unix))]
const TCP_PATIENCE: Duration = Duration::from_secs(180);

/// Largest answer read from the hub.
#[cfg(not(unix))]
const TCP_ANSWER_BYTES: u64 = 8 * 1024 * 1024;

#[cfg(not(unix))]
async fn tcp_rpc(addr: &str, method: &str, params: &Value) -> Result<Value, String> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    let stream = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr))
        .await
        .map_err(|_| format!("{addr} did not accept the connection in time."))?
        .map_err(|e| format!("Cannot reach {addr}: {e}"))?;
    let (read_half, mut write_half) = stream.into_split();

    let mut request =
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    request.push('\n');
    write_half
        .write_all(request.as_bytes())
        .await
        .map_err(|e| format!("Cannot send to {addr}: {e}"))?;
    write_half
        .flush()
        .await
        .map_err(|e| format!("Cannot send to {addr}: {e}"))?;

    let mut line = Vec::new();
    let mut reader = BufReader::new(read_half.take(TCP_ANSWER_BYTES));
    tokio::time::timeout(TCP_PATIENCE, reader.read_until(b'\n', &mut line))
        .await
        .map_err(|_| format!("{addr} did not answer {method} in time."))?
        .map_err(|e| format!("Cannot read from {addr}: {e}"))?;

    let reply: Value = serde_json::from_slice(&line)
        .map_err(|_| format!("{addr} answered {method} with something that is not JSON."))?;
    if let Some(error) = reply.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(format!("{addr} refused {method}: {message}"));
    }
    reply
        .get("result")
        .cloned()
        .ok_or_else(|| format!("{addr} answered {method} without a result."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A hub that answers from a script and remembers what it was asked.
    struct FakeHub {
        asked: Mutex<Vec<(Option<String>, String, Value)>>,
    }

    impl FakeHub {
        fn new() -> Self {
            Self {
                asked: Mutex::new(Vec::new()),
            }
        }
        fn asked(&self) -> Vec<(Option<String>, String, Value)> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Hub for FakeHub {
        async fn call(
            &self,
            socket: Option<&str>,
            method: &str,
            params: Value,
        ) -> Result<Value, String> {
            self.asked
                .lock()
                .unwrap()
                .push((socket.map(String::from), method.to_string(), params));
            match (socket, method) {
                (None, "discovery.peers") => Ok(json!({ "peers": [
                    { "id": "songbird.sock", "socket": "/run/x/songbird.sock",
                      "capabilities": ["health.check", "mesh.peers.list", "mesh.send", "identity.get"] },
                    { "id": "beardog.sock", "socket": "/run/x/beardog.sock",
                      "capabilities": ["health.check", "secrets.retrieve", "keys.list", "crypto.sign"] },
                ], "total": 2 })),
                (None, "inference.complete") => {
                    Ok(json!({ "text": "Blue", "model": "gaia:latest", "provider": "local-ai" }))
                }
                (None, "ai.cross") => Ok(json!({ "trail": [
                    { "model": "tinyllama:latest", "said": "a cool room" },
                    { "model": "qwen3:8b", "said": "the heart heard a cool room" },
                ] })),
                (None, "inference.models") => Ok(json!({ "models": [
                    { "id": "local-ai", "available_models": ["gaia:latest", "qwen2.5:7b"] } ] })),
                (None, "system.health") => {
                    Ok(json!({ "status": "healthy", "active_providers": 1 }))
                }
                (Some("/run/x/songbird.sock"), "health.check") => Ok(json!({ "healthy": true })),
                (Some(_), "identity.get") => {
                    Err("songbird.sock refused identity.get: busy".to_string())
                }
                _ => Err(format!("unexpected call {method}")),
            }
        }
    }

    fn front() -> Front<FakeHub> {
        Front::new(FakeHub::new(), CallPolicy::default())
    }

    async fn ask(front: &Front<FakeHub>, message: Value) -> Value {
        let reply = front
            .handle_line(&message.to_string())
            .await
            .expect("a reply");
        serde_json::from_str(&reply).expect("reply is JSON")
    }

    async fn tool(front: &Front<FakeHub>, name: &str, arguments: Value) -> (String, bool) {
        let reply = ask(
            front,
            json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call",
                    "params": { "name": name, "arguments": arguments } }),
        )
        .await;
        assert_eq!(reply["id"], 7);
        let result = &reply["result"];
        (
            result["content"][0]["text"]
                .as_str()
                .expect("text")
                .to_string(),
            result["isError"].as_bool().expect("isError"),
        )
    }

    #[tokio::test]
    async fn initialize_agrees_on_a_revision_the_client_speaks() {
        let front = front();
        let reply = ask(
            &front,
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                    "params": { "protocolVersion": "2024-11-05", "capabilities": {},
                                "clientInfo": { "name": "t", "version": "0" } } }),
        )
        .await;
        assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
        assert_eq!(reply["result"]["serverInfo"]["name"], "squirrel");
        assert!(reply["result"]["capabilities"]["tools"].is_object());

        // A revision we do not know: we offer our newest.
        let reply = ask(
            &front,
            json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize",
                    "params": { "protocolVersion": "1999-01-01" } }),
        )
        .await;
        assert_eq!(reply["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
    }

    #[tokio::test]
    async fn notifications_and_blank_lines_get_no_answer() {
        let front = front();
        let note = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(front.handle_line(&note.to_string()).await.is_none());
        assert!(front.handle_line("   ").await.is_none());
        // Someone's response to a request we never made.
        let stray = json!({ "jsonrpc": "2.0", "id": 9, "result": {} });
        assert!(front.handle_line(&stray.to_string()).await.is_none());
    }

    #[tokio::test]
    async fn what_is_not_understood_is_said_so() {
        let front = front();
        let reply: Value =
            serde_json::from_str(&front.handle_line("{not json").await.unwrap()).unwrap();
        assert_eq!(reply["error"]["code"], -32700);
        assert!(reply["id"].is_null());

        let reply = ask(
            &front,
            json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
        )
        .await;
        assert_eq!(reply["error"]["code"], -32601);
        assert_eq!(reply["id"], 3);

        let reply = ask(
            &front,
            json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }),
        )
        .await;
        assert_eq!(reply["result"], json!({}));
    }

    #[tokio::test]
    async fn every_listed_tool_has_a_name_a_description_and_a_schema() {
        let front = front();
        let reply = ask(
            &front,
            json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/list" }),
        )
        .await;
        let tools = reply["result"]["tools"].as_array().expect("tools");
        assert_eq!(tools.len(), 10);
        for tool in tools {
            let name = tool["name"].as_str().expect("name");
            assert!(
                name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
                "{name}"
            );
            assert!(
                tool["description"].as_str().is_some_and(|d| d.len() > 20),
                "{name}"
            );
            assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
            // Each one can be called (with nothing) without "no tool called".
            let (text, _) = self::tool(&front, name, json!({})).await;
            assert!(!text.contains("There is no tool"), "{name}: {text}");
        }
        let (text, failed) = self::tool(&front, "no_such_tool", json!({})).await;
        assert!(failed && text.contains("no tool"));
    }

    #[tokio::test]
    async fn asking_the_local_model_goes_to_the_hub_and_says_who_answered() {
        let front = front();
        let (text, failed) = tool(
            &front,
            "ask_local_model",
            json!({ "prompt": "Sky colour?", "model": "qwen2.5:7b", "temperature": 0 }),
        )
        .await;
        assert!(!failed);
        assert!(text.starts_with("Blue"));
        assert!(text.contains("gaia:latest") && text.contains("on this machine"));
        let asked = front.hub.asked();
        assert_eq!(asked[0].0, None);
        assert_eq!(asked[0].1, "inference.complete");
        assert_eq!(asked[0].2["model"], "qwen2.5:7b");
        assert_eq!(asked[0].2["max_tokens"], 1024);

        let (text, failed) = tool(&front, "ask_local_model", json!({ "prompt": "  " })).await;
        assert!(failed && text.contains("prompt"));
    }

    #[tokio::test]
    async fn crossing_models_hands_the_line_to_the_hub() {
        let front = front();
        let (text, failed) = tool(
            &front,
            "cross_models",
            json!({ "message": "where are you?", "models": ["tinyllama:latest", "qwen3:8b"] }),
        )
        .await;
        assert!(!failed, "{text}");
        assert!(text.contains("tinyllama:latest: a cool room"), "{text}");
        assert!(text.contains("qwen3:8b: the heart heard a cool room"), "{text}");
        let asked = front.hub.asked();
        assert_eq!(asked[0].1, "ai.cross");
        assert_eq!(asked[0].2["message"], "where are you?");
        assert_eq!(asked[0].2["models"][1], "qwen3:8b");

        let (text, failed) = tool(&front, "cross_models", json!({ "message": "hi" })).await;
        assert!(failed && text.contains("models"), "{text}");
    }

    #[tokio::test]
    async fn primals_and_their_methods_are_listed_and_the_scan_is_reused() {
        let front = front();
        let (text, failed) = tool(&front, "list_primals", json!({})).await;
        assert!(!failed);
        assert!(
            text.contains("2 primals") && text.contains("8 methods in all"),
            "{text}"
        );
        assert!(text.contains("beardog") && text.contains("songbird"));

        let (text, _) = tool(&front, "list_methods", json!({ "primal": "Songbird.sock" })).await;
        assert!(text.contains(" * health.check"), "{text}");
        assert!(text.contains(" * identity.get"), "{text}");
        assert!(
            text.contains("   mesh.peers.list"),
            "a list tells more than health does: {text}"
        );
        assert!(
            text.contains("   mesh.send"),
            "a method that acts is listed but not open: {text}"
        );

        let (text, _) = tool(
            &front,
            "list_methods",
            json!({ "primal": "beardog", "match": "KEY" }),
        )
        .await;
        assert!(
            text.contains("   keys.list") && !text.contains("health.check"),
            "{text}"
        );

        let (text, failed) = tool(&front, "list_methods", json!({ "primal": "nobody" })).await;
        assert!(failed && text.contains("beardog, songbird"), "{text}");

        let scans = front
            .hub
            .asked()
            .iter()
            .filter(|a| a.1 == "discovery.peers")
            .count();
        assert_eq!(
            scans, 1,
            "the socket scan is slow; one is enough for a minute"
        );
    }

    #[tokio::test]
    async fn a_reporting_method_is_called_on_the_peers_own_socket() {
        let front = front();
        let (text, failed) = tool(
            &front,
            "call_method",
            json!({ "primal": "songbird", "method": "health.check" }),
        )
        .await;
        assert!(!failed, "{text}");
        assert!(text.contains("\"healthy\": true"));
        let call = front
            .hub
            .asked()
            .into_iter()
            .find(|a| a.1 == "health.check")
            .expect("called");
        assert_eq!(call.0.as_deref(), Some("/run/x/songbird.sock"));
        assert_eq!(call.2, json!({}));

        // The peer's own refusal comes back as the tool's error.
        let (text, failed) = tool(
            &front,
            "call_method",
            json!({ "primal": "songbird", "method": "identity.get" }),
        )
        .await;
        assert!(failed && text.contains("busy"), "{text}");
    }

    #[tokio::test]
    async fn methods_that_act_or_touch_secrets_are_not_called() {
        let front = front();
        for (primal, method) in [
            ("songbird", "mesh.send"),
            ("songbird", "mesh.peers.list"),
            ("beardog", "secrets.retrieve"),
            ("beardog", "crypto.sign"),
            // Looks like a harmless list, but it is a list of keys.
            ("beardog", "keys.list"),
        ] {
            let (text, failed) = tool(
                &front,
                "call_method",
                json!({ "primal": primal, "method": method }),
            )
            .await;
            assert!(failed, "{method} must be refused");
            assert!(
                text.contains("not open through this door"),
                "{method}: {text}"
            );
        }
        // A method the primal does not have is refused before any policy.
        let (text, failed) = tool(
            &front,
            "call_method",
            json!({ "primal": "songbird", "method": "made.up" }),
        )
        .await;
        assert!(failed && text.contains("no method called"), "{text}");

        let reached: Vec<String> = front
            .hub
            .asked()
            .into_iter()
            .filter(|a| a.0.is_some())
            .map(|a| a.1)
            .collect();
        assert!(reached.is_empty(), "nothing may reach a peer: {reached:?}");
    }

    #[test]
    fn the_operator_decides_what_is_open() {
        let default = CallPolicy::default();
        assert!(default.permits("health.check").is_ok());
        assert!(default.permits("identity.get").is_ok());
        assert!(default.permits("capabilities.list").is_ok());
        assert!(default.permits("mesh.send").is_err());
        assert!(default.permits("storage.delete").is_err());
        // Names that look like reports but do more, or tell more.
        assert!(default.permits("health.drain").is_err());
        assert!(default.permits("storage.list").is_err());
        assert!(default.permits("defense.status").is_err());

        // The operator can open a family with a pattern.
        let wider = CallPolicy::from_list("health.check, *.status, device.list");
        assert!(wider.permits("defense.status").is_ok());
        assert!(wider.permits("device.list").is_ok());
        assert!(wider.permits("storage.list").is_err());

        // A pattern never opens a guarded name…
        let wide = CallPolicy::from_list("*, mesh.send");
        assert!(wide.permits("mesh.send").is_ok());
        assert!(wide.permits("storage.delete").is_ok());
        assert!(wide.permits("secrets.retrieve").is_err());
        assert!(wide.permits("keys.list").is_err());
        assert!(wide.permits("auth.status").is_err());
        // …naming it exactly does.
        let exact = CallPolicy::from_list("keys.list");
        assert!(exact.permits("keys.list").is_ok());
        assert!(exact.permits("keys.export").is_err());
        assert!(
            exact.permits("health.check").is_err(),
            "the list replaces the default"
        );

        // An empty list closes the door.
        assert!(CallPolicy::from_list("").permits("health.check").is_err());
    }

    #[test]
    fn star_stands_for_any_run_of_characters() {
        assert!(glob("*.list", "mesh.peers.list"));
        assert!(!glob("*.list", "mesh.listing"));
        assert!(glob("health.*", "health.check"));
        assert!(!glob("health.*", "health"));
        assert!(glob("health", "health"));
        assert!(!glob("health", "healthy"));
        assert!(glob("*", "anything.at.all"));
        assert!(glob("a*b*c", "a.x.b.y.c"));
        assert!(!glob("a*b*c", "a.x.c"));
        assert!(glob("*.status", ".status"));
    }

    #[test]
    fn a_long_answer_is_cut_and_says_so() {
        let long = "é".repeat(ANSWER_CHARS + 50);
        let cut = clip(&long);
        assert!(cut.ends_with("(cut: 50 more characters)"));
        assert_eq!(clip("short"), "short");
    }

    #[tokio::test]
    async fn a_session_is_served_line_by_line_until_the_client_leaves() {
        let front = front();
        let input = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }).to_string(),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string(),
        ]
        .join("\n");
        let mut output = Vec::new();
        serve(&front, input.as_bytes(), &mut output)
            .await
            .expect("serve");
        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(
            lines.len(),
            2,
            "two requests, two answers; the notification gets none"
        );
        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[1]["id"], 2);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_peer_that_cannot_parse_the_preamble_is_called_again_without_it() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("plain.sock");
        let listener = tokio::net::UnixListener::bind(&path).expect("bind");
        let served = tokio::spawn(async move {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().await.expect("accept");
                let mut line = Vec::new();
                BufReader::new(&mut stream)
                    .read_until(b'\n', &mut line)
                    .await
                    .expect("read");
                let reply = if serde_json::from_slice::<Value>(&line).is_ok() {
                    json!({ "jsonrpc": "2.0", "id": 1, "result": { "ok": true } })
                } else {
                    json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } })
                };
                seen.push(line.first().copied());
                stream
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .expect("write");
            }
            seen
        });

        let hub = SocketHub::new("/nonexistent/squirrel.sock".to_string());
        let answer = hub
            .call(Some(path.to_str().unwrap()), "health.check", json!({}))
            .await
            .expect("second try succeeds");
        assert_eq!(answer, json!({ "ok": true }));
        let seen = served.await.expect("peer");
        assert_eq!(seen[0], Some(0xEC), "first with the preamble");
        assert_eq!(seen[1], Some(b'{'), "then plain");

        let gone = hub
            .call(None, "system.health", json!({}))
            .await
            .unwrap_err();
        assert!(gone.contains("Cannot reach squirrel.sock"), "{gone}");
    }
}
