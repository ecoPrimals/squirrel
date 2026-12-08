// SPDX-License-Identifier: AGPL-3.0-or-later
// ORC-Notice: AI coordination mechanics licensed under ORC
// Copyright (C) 2026 ecoPrimals Contributors

//! AI request router with intelligent provider selection and fallback
//!
//! Routes AI requests to the best available provider with retry logic.
//!
//! ## Capability-Based Discovery (TRUE PRIMAL)
//!
//! The router supports capability-based discovery via service mesh:
//!
//! ```rust,ignore
//! // With service mesh (capability-based - TRUE PRIMAL)
//! let router = AiRouter::new_with_discovery(service_mesh_client).await?;
//!
//! // Without service mesh (fallback to dev adapters or env config)
//! let router = AiRouter::new().await?;
//! ```

use super::adapters::{AiProvider, AiProviderAdapter, ChatRequest, ChatTurn, OnPiece};
use super::constraint_router::select_provider_with_constraints;
use super::dignity::{
    Cue, DignityCheckRequest, DignityEnforcementLevel, DignityEvaluator, DignityGuard, Speaker,
    Weighed, cues, judge_messages, read_judgement, weighing_is_on,
};
use super::selector::{ProviderInfo, ProviderSelector};
use super::types::{
    ActionRequirements, ImageGenerationRequest, ImageGenerationResponse, TextGenerationRequest,
    TextGenerationResponse,
};
use crate::error::PrimalError;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};
use universal_constants::network::resolve_capability_unix_socket;

/// AI request router
pub struct AiRouter {
    /// Available provider adapters
    providers: Arc<RwLock<Vec<Arc<AiProvider>>>>,

    /// Provider selector
    selector: Arc<ProviderSelector>,

    /// Enable retry with fallback providers
    enable_retry: bool,

    /// Maximum retry attempts
    max_retries: usize,

    /// How a dignity concern is handled. `None`: as the environment says
    /// ([`super::dignity::DIGNITY_ENFORCEMENT_ENV`]), read at each request.
    dignity_level: Option<DignityEnforcementLevel>,

    /// What the weighing of cued messages came to, so that a message that
    /// is sent again (every turn of an agent's loop sends the same last
    /// user message) is weighed and told of once.
    weighed: std::sync::Mutex<HashMap<u64, Weighed>>,
}

/// How long the weighing model is waited for. Loading a model takes a while.
const WEIGHING_TIME: Duration = Duration::from_secs(45);

/// How many weighed messages are remembered.
const WEIGHED_KEPT: usize = 512;

/// Unix socket path for the local compute capability (`COMPUTE_SOCKET` → tiered resolution).
#[inline]
pub fn compute_capability_unix_socket() -> PathBuf {
    resolve_capability_unix_socket("COMPUTE_SOCKET", "compute")
}

impl AiRouter {
    /// Create a new AI router with capability-based discovery (TRUE PRIMAL!)
    ///
    /// Discovers AI providers via:
    /// 1. HTTP providers from `AI_HTTP_PROVIDERS` / API keys
    /// 2. `LOCAL_AI_ENDPOINT` / `OLLAMA_ENDPOINT` / `OLLAMA_URL` (local inference)
    /// 3. Default Ollama probe at `localhost:11434` (implicit discovery)
    /// 4. `AI_PROVIDER_SOCKETS` hint (Unix socket providers)
    /// 5. `COMPUTE_SOCKET` / tiered Unix resolution for local compute capability sockets
    ///
    /// # Arguments
    ///
    /// * `_service_mesh_client` - Reserved for future capability registry integration.
    ///   Currently unused; discovery uses env/config/sockets. Pass `None`.
    pub async fn new_with_discovery(
        _service_mesh_client: Option<Arc<dyn std::any::Any + Send + Sync>>,
    ) -> Result<Self, PrimalError> {
        info!("Initializing AI router with capability-based discovery...");

        let providers = super::router_discovery::discover_providers().await;
        super::router_discovery::log_discovery_summary(providers.len());

        Ok(Self {
            providers: Arc::new(RwLock::new(providers)),
            selector: Arc::new(ProviderSelector::new()),
            enable_retry: true,
            max_retries: 2,
            dignity_level: None,
            weighed: std::sync::Mutex::default(),
        })
    }

    /// The local engine is often not listening yet when squirrel starts, on a
    /// boot. When nothing was found, keep trying the configured local endpoint
    /// and register it when it answers.
    pub fn catch_up_local_engine(self: &Arc<Self>) {
        let Some(endpoint) = Self::resolve_local_ai_endpoint() else {
            return;
        };
        let router = Arc::clone(self);
        tokio::spawn(async move {
            for wait in [2_u64, 5, 10, 20, 30, 60] {
                if router.provider_count().await > 0 {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
                if router.provider_count().await > 0 {
                    return;
                }
                match Self::probe_local_ai_endpoint(&endpoint).await {
                    Ok(provider) => {
                        let id = provider.provider_id().to_string();
                        router.install(provider).await;
                        info!(provider = %id, "Local engine came up after startup and was registered");
                        return;
                    }
                    Err(e) => warn!("Local engine at {endpoint} still not answering ({e})"),
                }
            }
        });
    }

    /// Put a provider discovery just found into the list, replacing one with
    /// the same id.
    async fn install(&self, provider: Arc<AiProvider>) {
        let id = provider.provider_id().to_string();
        let mut providers = self.providers.write().await;
        if let Some(pos) = providers.iter().position(|p| p.provider_id() == id) {
            providers[pos] = provider;
        } else {
            providers.push(provider);
        }
        info!(provider = %id, total = providers.len(), "Registered discovered provider");
    }

    /// Resolve the local AI inference endpoint from environment variables.
    ///
    /// Uses the same multi-tier resolution as `AIProviderConfig::from_env()`:
    /// `LOCAL_AI_ENDPOINT` → `OLLAMA_ENDPOINT` → `OLLAMA_URL`.
    /// Returns `None` if no env var is explicitly set (does NOT fall back to
    /// a default — the socket scan in step 3 handles implicit discovery).
    pub(crate) fn resolve_local_ai_endpoint() -> Option<String> {
        std::env::var(universal_constants::env_vars::ai::local::ENDPOINT)
            .or_else(|_| std::env::var(universal_constants::env_vars::ai::ollama::ENDPOINT))
            .or_else(|_| std::env::var(universal_constants::env_vars::ai::ollama::URL))
            .ok()
    }

    /// Probe a local AI endpoint and wrap it as a provider if reachable.
    ///
    /// If the endpoint is a Unix socket path (starts with `/` and ends with
    /// `.sock`), delegates to `create_universal_adapter_from_path`.
    /// If it is an HTTP URL, performs a TCP probe to verify the server is
    /// listening and prefers a compute-primal Unix socket (`COMPUTE_SOCKET` /
    /// tiered resolution) when present for local inference. When no such
    /// socket wraps the server, it is used directly over HTTP as an
    /// Ollama-compatible engine.
    pub(crate) async fn probe_local_ai_endpoint(
        endpoint: &str,
    ) -> Result<Arc<AiProvider>, PrimalError> {
        // Socket path — delegate directly
        if endpoint.starts_with('/') {
            let adapter = Self::create_universal_adapter_from_path(endpoint).await?;
            return Ok(Arc::new(AiProvider::Universal(adapter)));
        }

        // HTTP URL — extract host:port and probe
        let http_url = endpoint;
        let url = url::Url::parse(endpoint).map_err(|e| {
            PrimalError::Configuration(format!("Invalid LOCAL_AI_ENDPOINT URL: {e}"))
        })?;
        let host = url
            .host_str()
            .unwrap_or(universal_constants::network::DEFAULT_LOCALHOST);
        let port = url
            .port()
            .unwrap_or_else(universal_constants::deployment::ports::ollama);
        let endpoint = crate::transport::TransportEndpoint::tcp(host, port);

        crate::transport::connect_transport(&endpoint)
            .await
            .map_err(|e| PrimalError::OperationFailed(format!("Cannot reach {endpoint}: {e}")))?;

        // Server is reachable. Prefer a compute-primal Unix socket if present.
        let socket_candidates = [compute_capability_unix_socket()];

        for socket_path in &socket_candidates {
            if !socket_path.exists() {
                continue;
            }
            let socket_path_str = socket_path.to_string_lossy();
            if let Ok(adapter) =
                Self::create_universal_adapter_from_path(socket_path_str.as_ref()).await
            {
                info!(
                    "Wired LOCAL_AI_ENDPOINT {} via compute primal Unix socket {}",
                    endpoint,
                    socket_path_str.as_ref()
                );
                return Ok(Arc::new(AiProvider::Universal(adapter)));
            }
        }

        // No compute primal socket wraps the HTTP endpoint: speak to it
        // directly, the way `inference.register_provider` does for an
        // Ollama-compatible engine. UniversalAiAdapter only works with Unix
        // sockets, so the HTTP adapter is the one that fits.
        let config = super::adapters::remote_inference::local_http_provider(http_url).await?;
        info!(
            "Wired LOCAL_AI_ENDPOINT {} directly over HTTP ({} models, default {})",
            http_url,
            config.models.len(),
            config.models.first().map_or("none", String::as_str)
        );
        Ok(Arc::new(AiProvider::RemoteInference(
            super::adapters::RemoteInferenceAdapter::new(config),
        )))
    }

    // All providers now use capability discovery (TRUE PRIMAL pattern)

    /// Get count of available providers
    pub async fn provider_count(&self) -> usize {
        self.providers.read().await.len()
    }

    /// Route image generation request
    pub async fn generate_image(
        &self,
        request: ImageGenerationRequest,
        requirements: Option<ActionRequirements>,
    ) -> Result<ImageGenerationResponse, PrimalError> {
        info!("Routing image generation request: '{}'", request.prompt);

        self.dignity(
            &DignityCheckRequest {
                prompt: &request.prompt,
                ..Default::default()
            },
            None,
        )
        .await?;

        let provider_infos = self.get_image_generation_providers().await?;

        if provider_infos.is_empty() {
            return Err(PrimalError::OperationFailed(
                "No providers available for image generation. Set OPENAI_API_KEY or HUGGINGFACE_API_KEY".to_string()
            ));
        }

        // Select best provider
        let selected = self
            .selector
            .select_best(&provider_infos, requirements.as_ref())
            .map_err(|e| PrimalError::OperationFailed(format!("Provider selection failed: {e}")))?;

        info!(
            "Selected provider: {} ({})",
            selected.provider_name, selected.provider_id
        );

        // Try primary provider
        let providers = self.providers.read().await;
        let provider = providers
            .iter()
            .find(|p| p.provider_id() == selected.provider_id)
            .ok_or_else(|| {
                PrimalError::OperationFailed("Selected provider not found".to_string())
            })?;

        match provider.generate_image(request.clone()).await {
            Ok(response) => {
                info!("Image generation successful via {}", selected.provider_name);
                Ok(response)
            }
            Err(e) => {
                error!(
                    "Image generation failed with {}: {}",
                    selected.provider_name, e
                );

                // Try fallback if enabled
                if self.enable_retry && self.max_retries > 0 {
                    return self
                        .retry_image_generation(
                            &request,
                            &selected.provider_id,
                            &provider_infos,
                            requirements.as_ref(),
                        )
                        .await;
                }

                Err(e)
            }
        }
    }

    /// Retry image generation with fallback providers
    async fn retry_image_generation(
        &self,
        request: &ImageGenerationRequest,
        failed_provider_id: &str,
        available_providers: &[ProviderInfo],
        requirements: Option<&ActionRequirements>,
    ) -> Result<ImageGenerationResponse, PrimalError> {
        warn!("Attempting fallback providers...");

        // Filter out failed provider
        let fallback_providers: Vec<_> = available_providers
            .iter()
            .filter(|p| p.provider_id != failed_provider_id)
            .cloned()
            .collect();

        if fallback_providers.is_empty() {
            return Err(PrimalError::OperationFailed(
                "No fallback providers available".to_string(),
            ));
        }

        // Try fallback provider
        let fallback = self
            .selector
            .select_best(&fallback_providers, requirements)
            .map_err(|e| {
                PrimalError::OperationFailed(format!("Fallback provider selection failed: {e}"))
            })?;

        info!(
            "Trying fallback provider: {} ({})",
            fallback.provider_name, fallback.provider_id
        );

        let providers = self.providers.read().await;
        let provider = providers
            .iter()
            .find(|p| p.provider_id() == fallback.provider_id)
            .ok_or_else(|| {
                PrimalError::OperationFailed("Fallback provider not found".to_string())
            })?;

        provider.generate_image(request.clone()).await
    }

    /// Route text generation request
    pub async fn generate_text(
        &self,
        request: TextGenerationRequest,
        requirements: Option<ActionRequirements>,
    ) -> Result<TextGenerationResponse, PrimalError> {
        info!(
            "Routing text generation request ({} tokens max)",
            request.max_tokens
        );

        self.dignity(
            &DignityCheckRequest {
                prompt: &request.prompt,
                model: request.model.as_deref(),
                ..Default::default()
            },
            None,
        )
        .await?;

        let providers = self.providers.read().await;

        if providers.is_empty() {
            return Err(PrimalError::OperationFailed(
                "No providers available for text generation. Configure AI_PROVIDER_SOCKETS or enable dev-direct-http feature"
                    .to_string(),
            ));
        }

        // Filter to text-capable providers
        let text_providers: Vec<_> = providers
            .iter()
            .filter(|p| p.supports_text_generation())
            .cloned()
            .collect();

        if text_providers.is_empty() {
            return Err(PrimalError::OperationFailed(
                "No text generation providers available".to_string(),
            ));
        }

        // Sovereign default: inject RequireLocal when policy is on and caller
        // did not already set local/privacy constraints (iteration 004).
        let mut constraints = request.constraints.clone();
        if super::constraints::sovereign_local_only()
            && !constraints
                .iter()
                .any(|c| matches!(c, super::constraints::RoutingConstraint::RequireLocal))
        {
            constraints.insert(0, super::constraints::RoutingConstraint::RequireLocal);
        }

        // Use constraint-based selection if constraints provided
        let selected = if constraints.is_empty() {
            // Fallback to old selector logic
            let provider_infos = self.get_text_generation_providers().await?;
            let selected_info = self
                .selector
                .select_best(&provider_infos, requirements.as_ref())
                .map_err(|e| {
                    PrimalError::OperationFailed(format!("Provider selection failed: {e}"))
                })?;

            text_providers
                .iter()
                .find(|p| p.provider_id() == selected_info.provider_id)
                .cloned()
        } else {
            info!(
                "Using constraint-based routing with {} constraint(s)",
                constraints.len()
            );
            select_provider_with_constraints(&text_providers, &constraints, "text")
        };

        let provider = selected.ok_or_else(|| {
            PrimalError::OperationFailed(
                "capability_unavailable: no eligible local provider (sovereign policy — never escalate to cloud)"
                    .to_string(),
            )
        })?;

        info!(
            "Selected provider: {} ({})",
            provider.provider_name(),
            provider.provider_id()
        );

        provider.generate_text(request.clone()).await
    }

    /// Continue a conversation with messages and tools.
    ///
    /// The provider is the first that listed the model when it registered.
    /// A model nobody listed (pulled since, perhaps) and a request that
    /// names none go to the first provider that can chat, which answers with
    /// its default model or says it does not have that one.
    pub async fn chat(
        &self,
        request: &ChatRequest,
        on_piece: Option<OnPiece<'_>>,
    ) -> Result<ChatTurn, PrimalError> {
        // The last user message is looked at, with the model's turn it
        // answers. What a concern has to say goes back with the turn.
        fn written_by(message: &serde_json::Value, role: &str) -> bool {
            message.get("role").and_then(|r| r.as_str()) == Some(role)
        }
        fn text(message: &serde_json::Value) -> Option<&str> {
            message.get("content").and_then(|c| c.as_str())
        }
        let last_user = request.messages.iter().rposition(|m| written_by(m, "user"));
        let concern = if let Some(at) = last_user
            && let Some(asked) = request.messages.get(at).and_then(text)
        {
            let before = request.messages[..at]
                .iter()
                .rev()
                .find(|m| written_by(m, "assistant"))
                .and_then(text);
            self.dignity(
                &DignityCheckRequest {
                    prompt: asked,
                    model: request.model.as_deref(),
                    context: None,
                    speaker: request.speaker,
                    before,
                },
                request.options.as_ref(),
            )
            .await?
        } else {
            None
        };

        // Not held while the model answers: that can take minutes, and a
        // provider registering meanwhile must not wait for it.
        let able: Vec<Arc<AiProvider>> = {
            let providers = self.providers.read().await;
            providers.iter().filter(|p| p.can_chat()).cloned().collect()
        };
        let provider = request
            .model
            .as_deref()
            .and_then(|model| able.iter().find(|p| p.lists_model(model)))
            .or_else(|| able.first())
            .ok_or_else(|| {
                PrimalError::OperationFailed(
                    "No provider here can chat with messages and tools. Set LOCAL_AI_ENDPOINT to an Ollama-compatible engine."
                        .to_string(),
                )
            })?;
        info!(
            provider = provider.provider_id(),
            model = request.model.as_deref().unwrap_or("(default)"),
            messages = request.messages.len(),
            "Routing chat"
        );
        let mut turn = provider.chat(request, on_piece).await?;
        if let Some(concern) = concern {
            turn.note = Some(match turn.note.take() {
                Some(other) => format!("{other} {concern}"),
                None => concern,
            });
        }
        Ok(turn)
    }

    /// Look at a message on its way to a model (see [`super::dignity`]).
    ///
    /// Words in it that call for a closer look have it weighed, once, by a
    /// model on this device. `Ok(Some(note))`: a concern was found and the
    /// request goes on; the note is for whoever asked, and is given the
    /// first time only. `Err`: the request is refused (under `enforce`).
    async fn dignity(
        &self,
        request: &DignityCheckRequest<'_>,
        options: Option<&serde_json::Value>,
    ) -> Result<Option<String>, PrimalError> {
        let refused = |violation: super::dignity::DignityViolation| {
            PrimalError::SecurityError(format!(
                "Dignity check failed (wateringHole/sovereignty guard): {}",
                violation.result.explanation
            ))
        };
        let guard = DignityGuard::with_enforcement(
            self.dignity_level
                .unwrap_or_else(DignityEnforcementLevel::from_env),
        );
        let found = cues(request.prompt);
        if found.is_empty() {
            return guard.guard(request, &found, None).map_err(refused);
        }

        let key = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            (
                request.prompt,
                request.before,
                request.speaker,
                request.model,
            )
                .hash(&mut hasher);
            hasher.finish()
        };
        let known = self
            .weighed
            .lock()
            .ok()
            .and_then(|kept| kept.get(&key).cloned());
        if let Some(known) = known {
            // Said and told the first time. A refusal stays a refusal.
            let result = DignityEvaluator.settle(request, &found, Some(&known));
            return if result.passed || !guard.refuses() {
                Ok(None)
            } else {
                Err(refused(super::dignity::DignityViolation { result }))
            };
        }

        let weighed = self.weigh(request, &found, options).await;
        if let Ok(mut kept) = self.weighed.lock() {
            if kept.len() >= WEIGHED_KEPT {
                kept.clear();
            }
            kept.insert(key, weighed.clone());
        }
        guard
            .guard(request, &found, Some(&weighed))
            .map_err(refused)
    }

    /// Have a model on this device weigh a cued message in its context.
    ///
    /// The model the request is for is asked when a provider on this device
    /// has it (it is loaded, or about to be, and keeps its context size);
    /// else the first such provider's own default. A provider that is not
    /// on this device is never asked: the message stays here.
    async fn weigh(
        &self,
        request: &DignityCheckRequest<'_>,
        found: &[Cue],
        options: Option<&serde_json::Value>,
    ) -> Weighed {
        if !weighing_is_on() {
            return Weighed::NotWeighed("weighing is switched off".to_string());
        }
        let here: Vec<Arc<AiProvider>> = {
            let providers = self.providers.read().await;
            providers
                .iter()
                .filter(|p| p.can_chat() && p.on_this_device())
                .cloned()
                .collect()
        };
        let same = request.model.and_then(|model| {
            here.iter()
                .find(|p| p.lists_model(model))
                .map(|p| (p, model))
        });
        let (provider, model) = match (same, here.first()) {
            (Some((provider, model)), _) => (provider, Some(model)),
            (None, Some(provider)) => (provider, None),
            (None, None) => {
                return Weighed::NotWeighed("no model on this device can be asked".to_string());
            }
        };

        let mut engine = serde_json::json!({ "temperature": 0, "num_predict": 240 });
        if model.is_some()
            && let Some(size) = options.and_then(|o| o.get("num_ctx"))
        {
            // Asked with another context size, the engine would load the
            // model anew, and once more for the chat that follows.
            engine["num_ctx"] = size.clone();
        }
        let ask = ChatRequest {
            model: model.map(str::to_owned),
            messages: judge_messages(request, found),
            tools: None,
            options: Some(engine),
            speaker: Speaker::Program,
            // A model that thinks first would spend its answer on the thought.
            think: Some(false),
        };
        match tokio::time::timeout(WEIGHING_TIME, provider.chat(&ask, None)).await {
            Err(_) => Weighed::NotWeighed("the weighing model did not answer in time".to_string()),
            Ok(Err(e)) => {
                Weighed::NotWeighed(format!("the weighing model could not be asked ({e})"))
            }
            Ok(Ok(turn)) => turn
                .message
                .get("content")
                .and_then(|c| c.as_str())
                .and_then(read_judgement)
                .map_or_else(
                    || {
                        Weighed::NotWeighed(
                            "the weighing model's answer could not be read".to_string(),
                        )
                    },
                    Weighed::Judged,
                ),
        }
    }

    /// Every model that can chat, with its provider and whether it can call
    /// tools: `(provider id, model, tools)`. A provider that does not answer
    /// is left out.
    pub async fn chat_models(&self) -> Vec<(String, String, bool)> {
        let able: Vec<Arc<AiProvider>> = {
            let providers = self.providers.read().await;
            providers.iter().filter(|p| p.can_chat()).cloned().collect()
        };
        let mut all = Vec::new();
        for provider in able {
            match provider.chat_models().await {
                Ok(models) => all.extend(
                    models
                        .into_iter()
                        .map(|m| (provider.provider_id().to_string(), m.name, m.tools)),
                ),
                Err(e) => warn!(
                    provider = provider.provider_id(),
                    "cannot list its models: {e}"
                ),
            }
        }
        all
    }

    /// The model a chat request that names none is answered by.
    pub async fn default_chat_model(&self) -> Option<String> {
        let providers = self.providers.read().await;
        providers
            .iter()
            .find(|p| p.can_chat())
            .and_then(|p| p.available_model_names().into_iter().next())
    }

    /// Map adapter quality tier to selector quality tier.
    const fn map_quality_tier(tier: super::adapters::QualityTier) -> super::selector::QualityTier {
        use super::adapters::QualityTier as AdapterQT;
        use super::selector::QualityTier as SelectorQT;
        match tier {
            AdapterQT::Basic | AdapterQT::Fast => SelectorQT::Low,
            AdapterQT::Standard => SelectorQT::Medium,
            AdapterQT::High => SelectorQT::High,
            AdapterQT::Premium => SelectorQT::Premium,
        }
    }

    /// Build a `ProviderInfo` from a provider and a capability label.
    async fn provider_to_info(
        provider: &AiProvider,
        capability: &str,
        default_reliability: f64,
    ) -> ProviderInfo {
        ProviderInfo {
            provider_id: provider.provider_id().to_string(),
            provider_name: provider.provider_name().to_string(),
            capabilities: vec![capability.to_string()],
            quality_tier: Self::map_quality_tier(provider.quality_tier()),
            cost_per_unit: provider.cost_per_unit(),
            avg_latency_ms: provider.avg_latency_ms(),
            reliability: default_reliability,
            is_local: provider.is_local(),
            is_available: provider.is_available().await,
        }
    }

    /// Get providers matching a capability predicate.
    async fn providers_for_capability(
        &self,
        predicate: impl Fn(&AiProvider) -> bool + Send + Sync,
        capability: &str,
        default_reliability: f64,
    ) -> Result<Vec<ProviderInfo>, PrimalError> {
        let matching: Vec<_> = {
            let providers = self.providers.read().await;
            providers.iter().filter(|p| predicate(p)).cloned().collect()
        };
        let mut infos = Vec::with_capacity(matching.len());
        for provider in &matching {
            infos.push(Self::provider_to_info(provider, capability, default_reliability).await);
        }
        debug!("Found {} {capability} providers", infos.len());
        Ok(infos)
    }

    /// Get available providers for image generation
    pub(crate) async fn get_image_generation_providers(
        &self,
    ) -> Result<Vec<ProviderInfo>, PrimalError> {
        self.providers_for_capability(
            AiProvider::supports_image_generation,
            "image.generation",
            0.95,
        )
        .await
    }

    /// Get available providers for text generation
    pub(crate) async fn get_text_generation_providers(
        &self,
    ) -> Result<Vec<ProviderInfo>, PrimalError> {
        self.providers_for_capability(
            AiProvider::supports_text_generation,
            "text.generation",
            0.99,
        )
        .await
    }

    /// List all available providers and their capabilities
    pub async fn list_providers(&self) -> Vec<ProviderInfo> {
        let mut all = Vec::new();
        if let Ok(img) = self.get_image_generation_providers().await {
            all.extend(img);
        }
        if let Ok(txt) = self.get_text_generation_providers().await {
            for p in txt {
                if !all
                    .iter()
                    .any(|existing: &ProviderInfo| existing.provider_id == p.provider_id)
                {
                    all.push(p);
                }
            }
        }
        all
    }

    /// List providers with enriched model-level detail (model names, embedding support).
    pub async fn list_providers_detailed(&self) -> Vec<(ProviderInfo, Vec<String>, bool)> {
        let infos = self.list_providers().await;
        let providers = self.providers.read().await;
        infos
            .into_iter()
            .map(|info| {
                let (models, embeds) = providers
                    .iter()
                    .find(|p| p.provider_id() == info.provider_id)
                    .map(|p| (p.available_model_names(), p.supports_embedding()))
                    .unwrap_or_default();
                (info, models, embeds)
            })
            .collect()
    }

    /// Find the first available provider that supports embedding.
    pub async fn find_embedding_provider(&self) -> Option<Arc<AiProvider>> {
        let providers = self.providers.read().await;
        providers.iter().find(|p| p.supports_embedding()).cloned()
    }

    /// Register a remote spring as an inference provider.
    ///
    /// Called by `inference.register_provider` JSON-RPC handler. Creates a
    /// `RemoteInferenceAdapter` and adds it to the live provider list.
    pub async fn register_remote_provider(&self, config: super::adapters::RemoteProviderConfig) {
        let id = config.provider_id.clone();
        let adapter = super::adapters::RemoteInferenceAdapter::new(config);
        let new_provider = Arc::new(AiProvider::RemoteInference(adapter));

        let mut providers = self.providers.write().await;
        if let Some(pos) = providers.iter().position(|p| p.provider_id() == id) {
            providers[pos] = new_provider;
            info!(provider = %id, total = providers.len(), "Re-registered inference provider (upsert)");
        } else {
            providers.push(new_provider);
            info!(provider = %id, total = providers.len(), "Registered new inference provider");
        }
    }

    /// Remove a remote provider by ID. Returns `true` if it was found and removed.
    pub async fn unregister_remote_provider(&self, provider_id: &str) -> bool {
        let mut providers = self.providers.write().await;
        let before = providers.len();
        providers.retain(|p| p.provider_id() != provider_id);
        let removed = providers.len() < before;
        if removed {
            info!(provider = %provider_id, total = providers.len(), "Unregistered inference provider");
        }
        removed
    }
}

impl Default for AiRouter {
    fn default() -> Self {
        // For default, create empty router - use new() for initialization
        Self {
            providers: Arc::new(RwLock::new(Vec::new())),
            selector: Arc::new(ProviderSelector::new()),
            enable_retry: true,
            max_retries: 2,
            dignity_level: None,
            weighed: std::sync::Mutex::default(),
        }
    }
}

#[cfg(test)]
impl AiRouter {
    /// Construct a router with explicit adapters (unit tests only).
    pub(crate) fn from_adapters_for_test(providers: Vec<Arc<AiProvider>>) -> Self {
        Self {
            providers: Arc::new(RwLock::new(providers)),
            selector: Arc::new(ProviderSelector::new()),
            enable_retry: true,
            max_retries: 2,
            dignity_level: None,
            weighed: std::sync::Mutex::default(),
        }
    }

    /// The same router, handling dignity concerns at `level` whatever the
    /// environment says (unit tests only).
    pub(crate) fn with_dignity_for_test(mut self, level: DignityEnforcementLevel) -> Self {
        self.dignity_level = Some(level);
        self
    }
}

#[cfg(test)]
#[path = "router_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "router_dignity_tests.rs"]
mod dignity_tests;
