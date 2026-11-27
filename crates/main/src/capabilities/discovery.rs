// SPDX-License-Identifier: AGPL-3.0-or-later
// ORC-Notice: AI coordination mechanics licensed under ORC
// Copyright (C) 2026 ecoPrimals Contributors

//! Capability Discovery - TRUE PRIMAL Infant Pattern
//!
//! Discovers capabilities at runtime with ZERO hardcoded primal names.
//! Deploy like an infant - knows nothing, discovers everything.
//!
//! ## Discovery Protocol
//!
//! This module sends `{"method":"capability.discover"}` JSON-RPC probes
//! to sockets during scanning. Any primal that responds with its capabilities
//! list can be discovered. Squirrel's own JSON-RPC server also handles
//! this method (see `jsonrpc_server.rs` - `handle_discover_capabilities` for `capability.discover`),
//! making Squirrel discoverable by other primals.
//!
//! ## Service Mesh Alignment
//!
//! Once the discovery service implements its own `discover_capabilities` handler,
//! Squirrel will auto-discover the `http.request` capability from the mesh
//! without needing the `HTTP_REQUEST_PROVIDER_SOCKET` env var bypass.

use anyhow::Result;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use squirrel_mcp_config::unified::TimeoutConfig;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::fs;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::transport::{TransportEndpoint, connect_transport_with_timeout};

/// Connect-probe liveness check per CAPABILITY_BASED_DISCOVERY_STANDARD v1.3.0 §5.
///
/// Performs a 50ms connect attempt to distinguish listening sockets from stale
/// filesystem entries left after ungraceful shutdown. Stale sockets fail
/// immediately with ECONNREFUSED; alive sockets accept within microseconds.
pub async fn socket_is_alive(path: &Path) -> bool {
    connect_transport_with_timeout(
        &TransportEndpoint::uds(path.to_string_lossy()),
        std::time::Duration::from_millis(50),
    )
    .await
    .is_ok()
}

/// Discovered capability provider
///
/// Represents a service discovered at runtime that provides capabilities.
/// NO knowledge of what primal this is - only what it can do!
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapabilityProvider {
    /// Runtime-assigned ID (NOT a primal name!)
    pub id: String,

    /// Capabilities this provider offers
    pub capabilities: Vec<String>,

    /// How to reach it (Unix socket path)
    pub socket: PathBuf,

    /// Optional metadata from discovery
    #[serde(default)]
    pub metadata: HashMap<String, String>,

    /// Discovery method used
    #[serde(default)]
    pub discovered_via: String,
}

/// Discovery error types
#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    /// The requested capability was not found.
    #[error("Capability not found: {0}")]
    CapabilityNotFound(String),

    /// Socket probe operation failed.
    #[error("Socket probe failed: {0}")]
    ProbeFailed(String),

    /// I/O error during discovery.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON parsing error when reading capability metadata.
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),

    /// No socket directory was accessible for discovery.
    #[error("No socket directory accessible")]
    NoSocketDirectory,
}

/// Discover provider for a specific capability
///
/// TRUE PRIMAL: Discovers at runtime, NO hardcoded primal names!
///
/// # Example
/// ```no_run
/// # use squirrel::capabilities::discovery::discover_capability;
/// # async fn example() -> anyhow::Result<()> {
/// // Discover who provides crypto signing (could be anyone!)
/// let crypto_provider = discover_capability("crypto.signing").await?;
///
/// // We have NO IDEA what primal this is - we only know it can sign
/// println!("Found crypto provider at: {:?}", crypto_provider.socket);
/// # Ok(())
/// # }
/// ```
pub async fn discover_capability(capability: &str) -> Result<CapabilityProvider, DiscoveryError> {
    info!("Discovering capability: {}", capability);

    // Method 1: Explicit environment variable (instant)
    if let Some(provider) = try_explicit_env(capability).await? {
        info!("Found {} via environment variable", capability);
        return Ok(provider);
    }

    // Method 2: Query discovery service via DISCOVERY_SOCKET (fast, runtime)
    if let Some(provider) = try_discovery_service(capability).await? {
        info!("Found {} via discovery service", capability);
        return Ok(provider);
    }

    // Method 3: Query capability registry (instant, event-driven!)
    if let Some(provider) = try_registry_query(capability).await? {
        info!("Found {} via capability registry", capability);
        return Ok(provider);
    }

    // Method 4: Scan socket directory (slow fallback)
    // Only used if registry and discovery service unavailable (dev/testing)
    if let Some(provider) = try_socket_scan(capability).await? {
        info!("Found {} via socket scan", capability);
        return Ok(provider);
    }

    warn!("Capability not found: {}", capability);
    Err(DiscoveryError::CapabilityNotFound(capability.to_string()))
}

/// Query the discovery service (via `DISCOVERY_SOCKET`) for a capability provider.
///
/// Sends `ipc.find_provider` JSON-RPC to the discovery service socket.
/// Returns `None` if the socket is not available or the service doesn't know
/// about the requested capability.
async fn try_discovery_service(
    capability: &str,
) -> Result<Option<CapabilityProvider>, DiscoveryError> {
    let Some(discovery_socket) = super::discovery_service::discover_socket() else {
        return Ok(None);
    };

    debug!(
        capability = capability,
        socket = %discovery_socket.display(),
        "Querying discovery service for capability"
    );

    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "ipc.find_provider",
        "params": { "capability": capability },
        "id": 1
    });

    let response = match super::lifecycle::send_jsonrpc_public(&discovery_socket, &request).await {
        Ok(resp) => resp,
        Err(e) => {
            debug!("Discovery service query failed (service may be down): {e}");
            return Ok(None);
        }
    };

    if response.get("error").is_some() {
        return Ok(None);
    }

    let Some(result) = response.get("result") else {
        return Ok(None);
    };

    let Some(socket_path) = result.get("socket").and_then(|v| v.as_str()) else {
        return Ok(None);
    };

    let path = PathBuf::from(socket_path);
    if !socket_is_alive(&path).await {
        debug!(
            "Discovery service returned socket {} but it is not alive (stale or missing)",
            socket_path
        );
        return Ok(None);
    }

    let provider_id = result
        .get("primal")
        .or_else(|| result.get("provider_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("discovery-resolved");

    let capabilities = result
        .get("capabilities")
        .and_then(|v| v.as_array())
        .map_or_else(
            || vec![capability.to_string()],
            |arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            },
        );

    Ok(Some(CapabilityProvider {
        id: provider_id.to_string(),
        capabilities,
        socket: path,
        metadata: HashMap::new(),
        discovered_via: "discovery_service".to_string(),
    }))
}

/// Try to discover via explicit environment variable
///
/// Format: CAPABILITY_NAME_PROVIDER_SOCKET=/path/to/socket
/// Example: CRYPTO_SIGNING_PROVIDER_SOCKET=/tmp/provider.sock
///
/// Trust explicit env vars without probing.
/// Not all primals implement discover_capabilities, and operators know
/// what they're configuring. Skip the probe and trust the env var.
async fn try_explicit_env(capability: &str) -> Result<Option<CapabilityProvider>, DiscoveryError> {
    let env_var = format!(
        "{}_PROVIDER_SOCKET",
        capability.to_uppercase().replace('.', "_")
    );

    if let Ok(socket_path) = std::env::var(&env_var) {
        let path = PathBuf::from(&socket_path);

        // Connect-probe to confirm socket is alive (CAPABILITY_BASED_DISCOVERY_STANDARD v1.3.0 §5)
        if socket_is_alive(&path).await {
            info!(
                "Found {} via env var {} = {}",
                capability, env_var, socket_path
            );

            return Ok(Some(CapabilityProvider {
                id: format!("{capability}-provider"),
                capabilities: vec![capability.to_string()],
                socket: path,
                metadata: std::collections::HashMap::new(),
                discovered_via: format!("env:{env_var}"),
            }));
        }
        debug!(
            "Socket from env {} = {} is not alive (stale or missing)",
            env_var, socket_path
        );
    }

    Ok(None)
}

/// Scan socket directory for capability providers
///
/// TRUE PRIMAL: Scans all sockets, probes each to ask what it provides.
/// Uses overall timeout to prevent infinite hangs during socket scanning.
async fn try_socket_scan(capability: &str) -> Result<Option<CapabilityProvider>, DiscoveryError> {
    // Get socket directory from environment or use default
    let socket_dirs = get_socket_directories();

    let scan_result = tokio::time::timeout(TimeoutConfig::global().discovery_timeout(), async {
        for socket_dir in socket_dirs {
            debug!("Scanning socket directory: {:?}", socket_dir);

            if let Ok(mut entries) = fs::read_dir(&socket_dir).await {
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let path = entry.path();

                    // Only check Unix sockets
                    if is_unix_socket(&path).await {
                        debug!("Probing socket: {:?}", path);

                        // Probe each socket to see what it provides
                        // Errors are logged but don't stop the scan
                        if let Ok(provider) = probe_socket(&path).await
                            && provider.capabilities.iter().any(|c| c == capability)
                        {
                            return Ok::<Option<CapabilityProvider>, DiscoveryError>(Some(
                                CapabilityProvider {
                                    discovered_via: format!("scan:{}", socket_dir.display()),
                                    ..provider
                                },
                            ));
                        }
                    }
                }
            }
        }
        Ok(None)
    })
    .await;

    if let Ok(result) = scan_result {
        result
    } else {
        warn!("Socket scan timed out after 5s");
        Ok(None)
    }
}

/// Query capability registry if available
///
/// TRUE PRIMAL: Even the registry is discovered, not hardcoded!
/// Now uses Neural API for semantic capability routing.
async fn try_registry_query(
    capability: &str,
) -> Result<Option<CapabilityProvider>, DiscoveryError> {
    // Try Neural API first (NUCLEUS-compliant semantic routing)
    // Neural API provides capability.discover for finding providers
    info!("Checking Neural API for capability: {}", capability);

    let neural_api_socket =
        std::env::var(universal_constants::env_vars::ecosystem::NEURAL_API_SOCKET)
            .ok()
            .or_else(|| {
                #[cfg(unix)]
                let uid = universal_constants::sys_info::current_uid();
                #[cfg(not(unix))]
                let uid = 0u32;
                let dir = crate::primal_names::BIOMEOS_SOCKET_DIR;
                let sock = crate::primal_names::NEURAL_API_SOCKET_NAME;
                let fallback = universal_constants::network::get_socket_dir();
                let paths = [
                    format!("/run/user/{uid}/{dir}/{sock}"),
                    format!("{}/{sock}", fallback.display()),
                ];
                paths.into_iter().find(|p| Path::new(p).exists())
            });

    if let Some(socket_path) = neural_api_socket {
        info!("Found Neural API socket: {}", socket_path);
        let registry_path = PathBuf::from(&socket_path);

        if registry_path.exists() {
            info!("Querying Neural API at: {:?}", registry_path);

            match query_registry(&registry_path, capability).await {
                Ok(provider) => {
                    info!(
                        "Neural API found provider for {}: {:?}",
                        capability, provider.socket
                    );
                    return Ok(Some(CapabilityProvider {
                        discovered_via: "neural_api".to_string(),
                        ..provider
                    }));
                }
                Err(e) => {
                    warn!("Neural API query failed for {}: {}", capability, e);
                }
            }
        }
    } else {
        debug!("Neural API socket not found");
    }

    // Fallback: Legacy registry (for backward compatibility)
    if let Ok(registry_socket) =
        std::env::var(universal_constants::env_vars::discovery::CAPABILITY_REGISTRY_SOCKET)
    {
        let registry_path = PathBuf::from(registry_socket);

        if registry_path.exists() {
            debug!(
                "Querying legacy capability registry at: {:?}",
                registry_path
            );

            if let Ok(provider) = query_registry(&registry_path, capability).await {
                return Ok(Some(CapabilityProvider {
                    discovered_via: "registry".to_string(),
                    ..provider
                }));
            }
        }
    }

    Ok(None)
}

/// The ways a peer is asked what it can do, in the order they are tried.
///
/// `capabilities.list` is the question every primal answers;
/// `capability.discover` is the older name, kept for peers that know only
/// that. Some peers require the riboCipher preamble in front of the request
/// and some cannot parse it, so the first question is asked both ways.
const PROBE_QUESTIONS: [(&str, bool); 3] = [
    ("capabilities.list", true),
    ("capabilities.list", false),
    ("capability.discover", true),
];

/// Why one way of asking did not produce a provider.
enum ProbeMiss {
    /// The peer is not there or never answered: asking again will not help.
    Silent(DiscoveryError),
    /// The peer answered, but not with its capabilities: another way of
    /// asking may work.
    Answered(DiscoveryError),
}

/// Probe a socket to discover what capabilities it provides
///
/// Asks the peer in each of the [`PROBE_QUESTIONS`] ways until one is
/// answered with a list. A peer that is silent is given up on at once, so a
/// dead socket costs one timeout, not three.
pub async fn probe_socket(socket_path: &Path) -> Result<CapabilityProvider, DiscoveryError> {
    let mut last: Option<DiscoveryError> = None;
    for (method, preamble) in PROBE_QUESTIONS {
        match ask_capabilities(socket_path, method, preamble).await {
            Ok(provider) => return Ok(provider),
            // Report what the peer said while it was still talking, if it
            // said anything; otherwise the silence itself.
            Err(ProbeMiss::Silent(e)) => return Err(last.unwrap_or(e)),
            Err(ProbeMiss::Answered(e)) => {
                debug!(
                    "Socket {:?} did not answer {} (preamble: {}): {}",
                    socket_path, method, preamble, e
                );
                last = Some(e);
            }
        }
    }
    Err(last.unwrap_or_else(|| DiscoveryError::ProbeFailed("Not asked".to_string())))
}

/// Ask a peer one question about its capabilities.
async fn ask_capabilities(
    socket_path: &Path,
    method: &str,
    preamble: bool,
) -> Result<CapabilityProvider, ProbeMiss> {
    let silent = |why: String| ProbeMiss::Silent(DiscoveryError::ProbeFailed(why));
    let answered = |why: String| ProbeMiss::Answered(DiscoveryError::ProbeFailed(why));

    let stream = connect_transport_with_timeout(
        &TransportEndpoint::uds(socket_path.to_string_lossy()),
        TimeoutConfig::global().health_check_timeout(),
    )
    .await
    .map_err(|e| silent(e.to_string()))?;

    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "method": method,
        "params": {},
        "id": Uuid::new_v4().to_string(),
    });

    let mut request_str =
        serde_json::to_string(&request).map_err(|e| ProbeMiss::Silent(DiscoveryError::Json(e)))?;
    request_str.push('\n');

    let (read_half, mut write_half) = tokio::io::split(stream);
    if preamble {
        universal_patterns::transport::ribocipher::write_ndjson_preamble(&mut write_half)
            .await
            .map_err(|e| silent(e.to_string()))?;
    }
    write_half
        .write_all(request_str.as_bytes())
        .await
        .map_err(|e| silent(e.to_string()))?;

    let mut reader = BufReader::new(read_half);
    let mut response_line = String::new();

    match tokio::time::timeout(
        TimeoutConfig::global().health_check_timeout(),
        reader.read_line(&mut response_line),
    )
    .await
    {
        Ok(Ok(_)) => {
            // A peer that hangs up, or answers with something that is not
            // JSON, may still understand the question asked another way.
            let response: serde_json::Value = serde_json::from_str(&response_line)
                .map_err(|e| ProbeMiss::Answered(DiscoveryError::Json(e)))?;

            // Handle JSON-RPC error responses gracefully
            if let Some(error) = response.get("error") {
                debug!(
                    "Socket {:?} returned JSON-RPC error: {} (code: {})",
                    socket_path,
                    error
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or("unknown"),
                    error
                        .get("code")
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(-1)
                );
                return Err(answered("Method not supported".to_string()));
            }

            let Some(result) = response.get("result") else {
                return Err(answered("No result in response".to_string()));
            };

            let capabilities = capability_names(result);
            if capabilities.is_empty() {
                return Err(answered("No capabilities in response".to_string()));
            }

            let mut metadata: HashMap<String, String> =
                serde_json::from_value(result.get("metadata").cloned().unwrap_or_default())
                    .unwrap_or_default();
            // What the peer calls itself, when it says.
            for key in ["primal", "version"] {
                if let Some(value) = result.get(key).and_then(|v| v.as_str()) {
                    metadata
                        .entry(key.to_string())
                        .or_insert_with(|| value.to_string());
                }
            }

            // Generate ID from socket name (no primal name knowledge!)
            let id = socket_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string();

            Ok(CapabilityProvider {
                id,
                capabilities,
                socket: socket_path.to_path_buf(),
                metadata,
                discovered_via: "probe".to_string(),
            })
        }
        Ok(Err(e)) => Err(silent(format!("Read error: {e}"))),
        Err(_) => Err(silent("Timeout".to_string())),
    }
}

/// The capability names in a peer's answer.
///
/// Primals answer in a few shapes: `methods` as a list of names (the most
/// complete, preferred), `capabilities` as a list of names, or
/// `capabilities` as a list of groups that each carry their `methods`.
fn capability_names(result: &serde_json::Value) -> Vec<String> {
    let names = |v: &serde_json::Value| -> Vec<String> {
        v.as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|e| e.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };

    let methods = result.get("methods").map(names).unwrap_or_default();
    if !methods.is_empty() {
        return methods;
    }

    let Some(capabilities) = result.get("capabilities") else {
        return Vec::new();
    };
    let flat = names(capabilities);
    if !flat.is_empty() {
        return flat;
    }
    capabilities
        .as_array()
        .map(|groups| {
            groups
                .iter()
                .filter_map(|g| g.get("methods"))
                .flat_map(names)
                .collect()
        })
        .unwrap_or_default()
}

/// Query capability registry for a specific capability
///
/// Uses Neural API's `capability.discover` method for semantic routing.
/// This is the TRUE PRIMAL way - primals don't know about each other,
/// they just discover capabilities via Neural API.
async fn query_registry(
    registry_path: &Path,
    capability: &str,
) -> Result<CapabilityProvider, DiscoveryError> {
    let stream = connect_transport_with_timeout(
        &TransportEndpoint::uds(registry_path.to_string_lossy()),
        TimeoutConfig::global().health_check_timeout(),
    )
    .await
    .map_err(|e| DiscoveryError::ProbeFailed(e.to_string()))?;

    use std::sync::atomic::{AtomicU64, Ordering};
    static REQUEST_ID: AtomicU64 = AtomicU64::new(1);
    let id = REQUEST_ID.fetch_add(1, Ordering::SeqCst);

    let request = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "capability.discover",
        "params": {
            "capability": capability,
        },
        "id": id,
    });

    let mut request_str = serde_json::to_string(&request)?;
    request_str.push('\n');

    let (read_half, mut write_half) = tokio::io::split(stream);
    universal_patterns::transport::ribocipher::write_ndjson_preamble(&mut write_half).await?;
    write_half.write_all(request_str.as_bytes()).await?;

    let mut reader = BufReader::new(read_half);
    let mut response_line = String::new();

    match tokio::time::timeout(
        TimeoutConfig::global().health_check_timeout(),
        reader.read_line(&mut response_line),
    )
    .await
    {
        Ok(Ok(_)) => { /* Continue with response parsing */ }
        Ok(Err(e)) => {
            return Err(DiscoveryError::ProbeFailed(format!(
                "Registry read error: {e}"
            )));
        }
        Err(_) => {
            return Err(DiscoveryError::ProbeFailed(
                "Registry query timeout (>2s)".to_string(),
            ));
        }
    }

    debug!("Neural API raw response: {}", response_line.trim());

    let response: serde_json::Value = serde_json::from_str(&response_line).map_err(|e| {
        warn!("Failed to parse Neural API response: {}", e);
        DiscoveryError::Json(e)
    })?;

    // Check for errors
    if let Some(error) = response.get("error") {
        warn!("Neural API returned error for {}: {:?}", capability, error);
        return Err(DiscoveryError::CapabilityNotFound(capability.to_string()));
    }

    if let Some(result) = response.get("result") {
        // Neural API returns: {"capability": "...", "primary_endpoint": "unix:///...", "primals": [...]}
        // Accept both field names and strip unix:// prefix
        let raw_path = result
            .get("primary_socket")
            .or_else(|| result.get("primary_endpoint"))
            .and_then(|s| s.as_str());
        if let Some(raw) = raw_path {
            let socket_path = raw.strip_prefix("unix://").unwrap_or(raw);
            info!("Neural API discovered {} at {}", capability, socket_path);
            Ok(CapabilityProvider {
                id: result
                    .get("capability")
                    .and_then(|c| c.as_str())
                    .unwrap_or("unknown")
                    .to_string(),
                capabilities: vec![capability.to_string()],
                socket: PathBuf::from(socket_path),
                metadata: std::collections::HashMap::new(),
                discovered_via: "neural_api".to_string(),
            })
        } else {
            warn!(
                "Neural API result has no primary_socket/primary_endpoint: {:?}",
                result
            );
            Err(DiscoveryError::CapabilityNotFound(capability.to_string()))
        }
    } else {
        warn!("Neural API response has no result field: {:?}", response);
        Err(DiscoveryError::CapabilityNotFound(capability.to_string()))
    }
}

/// Get socket directories to scan
/// Get socket directories to scan, prioritizing biomeOS standard locations
///
/// ## Priority Order (for NUCLEUS-compliant discovery)
///
/// 1. `SOCKET_SCAN_DIR` env var (explicit override)
/// 2. `/run/user/<uid>/biomeos/` (STANDARD biomeOS path - highest priority!)
/// 3. `$XDG_RUNTIME_DIR/biomeos/` (XDG-compliant standard path)
/// 4. `/run/user/<uid>/` (fallback for old socket locations)
/// 5. `/tmp/` and `/var/run/` (dev/testing fallback)
///
/// This order enables:
/// - Tower Atomic discovery (BearDog + discovery service)
/// - Node Atomic discovery (Tower + Toadstool)
/// - Nest Atomic discovery (Tower + NestGate)
/// - Full NUCLEUS discovery (all primals)
fn get_socket_directories() -> Vec<PathBuf> {
    // Exclusive override: when SOCKET_SCAN_DIR is set, scan ONLY that directory.
    // This enables deterministic test isolation and custom deployment topologies.
    if let Ok(dir) = std::env::var(universal_constants::env_vars::discovery::SOCKET_SCAN_DIR) {
        let dirs = vec![PathBuf::from(dir)];
        debug!("Socket scan directories (exclusive override): {:?}", dirs);
        return dirs;
    }

    let mut dirs = vec![];

    // Priority 1: Canonical biomeOS socket directory (get_socket_dir uses
    // $BIOMEOS_SOCKET_DIR → $XDG_RUNTIME_DIR/biomeos → {temp}/biomeos)
    let canonical_dir = universal_constants::network::get_socket_dir();
    if canonical_dir.exists() {
        dirs.push(canonical_dir);
    }

    // Priority 2: XDG Runtime Directory root (fallback for non-biomeos sockets)
    if let Ok(runtime_dir) = std::env::var(universal_constants::env_vars::sys::XDG_RUNTIME_DIR) {
        dirs.push(PathBuf::from(runtime_dir));
    }

    // Priority 3: Fallback to standard temp/run directories (dev/testing)
    dirs.push(std::env::temp_dir());
    #[cfg(unix)]
    dirs.push(PathBuf::from("/var/run"));

    debug!("Socket scan directories (in order): {:?}", dirs);
    dirs
}

/// Check if path is a Unix socket
async fn is_unix_socket(path: &Path) -> bool {
    #[cfg(unix)]
    {
        if let Ok(metadata) = fs::metadata(path).await {
            use std::os::unix::fs::FileTypeExt;
            return metadata.file_type().is_socket();
        }
        false
    }
    #[cfg(not(unix))]
    {
        path.extension().and_then(|s| s.to_str()) == Some("sock")
    }
}

/// How many sockets are probed at the same time during a scan.
const PROBES_AT_ONCE: usize = 32;

/// Probe every socket, [`PROBES_AT_ONCE`] at a time, and give each answer
/// with the place its socket had in `sockets`.
///
/// The answers come in the order they arrive, not the order asked: a socket
/// that never answers holds one place until its timeout and the others go
/// around it, so any number of silent sockets cost one timeout together.
async fn probe_side_by_side(
    sockets: Vec<PathBuf>,
    primal_dir: &Path,
) -> Vec<(usize, Result<CapabilityProvider, DiscoveryError>)> {
    futures::stream::iter(sockets.into_iter().enumerate())
        .map(|(found_at, path)| {
            let is_primal = path.parent() == Some(primal_dir);
            async move {
                let probe = if is_primal {
                    probe_socket(&path).await
                } else {
                    let (method, preamble) = PROBE_QUESTIONS[0];
                    ask_capabilities(&path, method, preamble)
                        .await
                        .map_err(|miss| match miss {
                            ProbeMiss::Silent(e) | ProbeMiss::Answered(e) => e,
                        })
                };
                (found_at, probe)
            }
        })
        .buffer_unordered(PROBES_AT_ONCE)
        .collect()
        .await
}

/// Discover all available capabilities in the environment
///
/// Returns a map of capability name → providers (Arc for zero-copy sharing)
pub async fn discover_all_capabilities() -> Result<HashMap<String, Vec<Arc<CapabilityProvider>>>> {
    info!("Discovering all available capabilities...");

    let mut all_capabilities: HashMap<String, Vec<Arc<CapabilityProvider>>> = HashMap::new();

    // Collect the sockets first, then probe them side by side: a socket that
    // never answers costs one timeout for the whole scan, not one each.
    let mut sockets: Vec<PathBuf> = Vec::new();
    for socket_dir in get_socket_directories() {
        if let Ok(mut entries) = fs::read_dir(&socket_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if !is_unix_socket(&path).await {
                    continue;
                }
                // A capability-domain alias (crypto.sock → beardog.sock) is
                // the same peer: probe the socket itself, once.
                let path = fs::canonicalize(&path).await.unwrap_or(path);
                if !sockets.contains(&path) {
                    sockets.push(path);
                }
            }
        }
    }

    // Sockets in the biomeOS socket directory are primals and get every way
    // of asking. Anything else found in the wider directories (a desktop
    // session's own sockets, /tmp, /var/run) is asked once and left alone.
    let primal_dir = universal_constants::network::get_socket_dir();
    let primal_dir = fs::canonicalize(&primal_dir).await.unwrap_or(primal_dir);

    let mut probed = probe_side_by_side(sockets, &primal_dir).await;
    // Back into the order the sockets were found in.
    probed.sort_by_key(|(found_at, _)| *found_at);

    for provider in probed.into_iter().filter_map(|(_, probe)| probe.ok()) {
        let provider = Arc::new(provider);
        for capability in &provider.capabilities {
            all_capabilities
                .entry(capability.clone())
                .or_default()
                .push(Arc::clone(&provider));
        }
    }

    info!(
        "Discovery complete: {} capabilities found",
        all_capabilities.len()
    );

    Ok(all_capabilities)
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod discovery_tests;
