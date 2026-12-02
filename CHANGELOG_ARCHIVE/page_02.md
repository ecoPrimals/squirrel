# CHANGELOG ARCHIVE — page 2 of 3

## [0.1.0-alpha.52] - 2026-04-14

primalSpring audit resolution, CLI bind gap, hardcoding evolution, production stub
maturity, and smart large-file refactoring sprint.

### Added

- `--bind` CLI flag on `squirrel server` for configurable TCP bind address (SQ-04)
- `SQUIRREL_BIND` / `SQUIRREL_IPC_HOST` env var support for bind address
  (precedence: CLI > env > config > default `127.0.0.1`)
- `integration_data.rs` — extracted config/state/stat types from learning
  integration (881→700 lines)
- `dashboard_types.rs` — extracted all DTOs from plugin dashboard (856→605 lines)
- `zero_copy_config.rs` — extracted config/state types from zero-copy plugin
  (851→670 lines)
- `service_swarm.rs` — extracted SwarmManager impl from federation service
  (828→723 lines)
- `builder_presets.rs` — extracted preset constructors from ConfigBuilder
  (827→768 lines)
- `jsonrpc_dispatch.rs` — extracted dispatch table from JSON-RPC server
  (872→756 lines)
- `router_init.rs` — extracted provider init helpers from AI router
  (828→701 lines)
- `sync_types.rs` — extracted config/status types from sync manager
  (819→733 lines)

### Changed

- TCP bind address now configurable instead of hardcoded `127.0.0.1` —
  Docker/benchScale: `--bind 0.0.0.0 --port 9500`
- AI router socket discovery: `"toadstool"` → `"compute"` capability stem
- Discovery service: removed `SONGBIRD_SOCKET` fallback (prefer `DISCOVERY_SOCKET`)
- Web visualization: `"petalTongue"` → "visualization capability discovery"
- Universal listener: `"127.0.0.1"` → `LOCALHOST_IPV4` constant
- 5 files: `/tmp/` paths → `get_socket_dir()` / `BIOMEOS_SOCKET_FALLBACK_DIR`
- RL policy: `get_training_iterations`/`get_last_loss`/`get_performance_metrics` →
  real `training_state`/`metrics` fields; `load_weights` → real file I/O
- Context learning: `extract_features` → JSON-aware extraction from state

### Removed

- `hostname` workspace dependency (unused by any member crate)
- `crates/config/src/unified/security.rs` — orphaned file never compiled
  (not in module graph); canonical SecurityConfig lives in `unified/types/definitions.rs`
- `zero_copy_types.rs` — duplicate artifact (superseded by `zero_copy_config.rs`)

## [0.1.0-alpha.51] - 2026-04-13

Deep debt execution, smart refactoring, and dependency evolution sprint.

### Added

- `universal_constants::sys_info::current_uid()` — pure-Rust UID on Linux via
  `/proc/self/status`, fallback to `nix` on other Unix
- `federation` service port (8087) in `get_service_port()` table
- `agent_deployment_types.rs` — extracted types/config/defaults from
  agent_deployment (909→566 lines)
- `experience_types.rs` — extracted sampling strategies, stats, batch types from
  experience replay (898→726 lines)
- `sovereign_data/` module directory — encryption, access_control, and manager
  split from monolithic file (923→3 focused modules)

### Changed

- `sovereign_data.rs` → `sovereign_data/{mod,encryption,access_control}.rs`
  smart modular split preserving all 15 tests
- `agent_deployment.rs` 909→566 lines via types extraction
- `experience.rs` 898→726 lines via sampling/stats types extraction
- MCP server `handle_subscribe`/`handle_unsubscribe` — deduplicated topic
  extraction into shared `extract_topic()` helper (895→840 lines)
- AI router — extracted `map_quality_tier()` const fn and `provider_to_info()`
  async helper, eliminating duplicated provider listing (863→825 lines)
- Federation `NetworkConfig::default().port` — `8080` hardcoded → 
  `get_service_port("federation")` (capability-based)
- `/tmp/beardog.sock` → `get_socket_dir().join("{stem}.sock")` (XDG-compliant)
- All `nix::unistd::getuid()` calls (9 sites in 7 files) → 
  `universal_constants::sys_info::current_uid()` 
- All `hostname::get()` calls (3 sites) →
  `universal_constants::sys_info::hostname()`
- `hostname()` on Linux: `/proc/sys/kernel/hostname` (pure Rust, no syscall)

### Removed

- `nix` and `hostname` as direct dependencies from `squirrel` main crate
  (consolidated into `universal-constants::sys_info`)

### Metrics

| Metric | Before | After |
|--------|--------|-------|
| Tests | 6,877 | 6,998 |
| Files >900L (production) | 3 | 0 |
| Direct deps on main crate | nix + hostname | neither (via sys_info) |
| Hardcoded ports | 1 (federation 8080) | 0 |
| Hardcoded paths | 1 (/tmp/beardog.sock) | 0 |

## [0.1.0-alpha.50] - 2026-04-13

Discovery noise reduction, coverage push, and doc cleanup sprint.

### Added

- Unit tests across 9 modules (transport, primal traits, federation, commands,
  config builder, sovereign data, BTSP handshake) — coverage 88.69% → 89.03%
- `docs/CRYPTO_MIGRATION.md` — fulfills broken references across Cargo.toml
  files and deny.toml

### Changed

- ~40+ doc comments evolved from hardcoded primal names to capability-based
  language (`capabilities.rs` table, auth providers, security client, BTSP
  handshake, config defaults, error types)
- `capabilities.rs` capability table: primal names → role-based ("Security
  provider", "Compute provider", "Mesh provider", "AI provider")
- Legacy env vars annotated as `[legacy]` in inline comments
- Root docs updated: test count, coverage, file count, ecoBin version
- `.cargo/config.toml` header: ecoBin v2 → v3

### Removed

- Operational primal name references from doc comments, log messages, and
  inline comments (definitional type names and test data preserved)

### Metrics

| Metric | Before | After |
|--------|--------|-------|
| Tests | 6,903 | 6,877 |
| Coverage | ~86% | ~89% |
| Doc primal-name noise | ~40 operational refs | ~0 (definitional only) |
| `docs/CRYPTO_MIGRATION.md` | missing | present |

## [0.1.0-alpha.49] - 2026-04-12

Deep debt resolution, overstep cleanup, and ecoBin compliance sprint. primalSpring audit
items resolved: inference.register_provider wire test and stable ecoBin binary.

### Added

- `inference.register_provider` wire test (5 tests) — success, missing params, missing
  provider_id, duplicate registration, end-to-end routing to registered provider socket
- Filesystem socket for `readdir()` discovery alongside abstract socket (T10 compliance)
- `resolve_socket_path_for_ipc()` — relative paths resolve under `$XDG_RUNTIME_DIR/biomeos`
- `BTSP_CAPABILITY_SOCKET` env var for capability-first BTSP provider discovery
- `--remap-path-prefix` in musl release builds — zero host paths in ecoBin binary

### Changed

- `Box<dyn Error>` → `anyhow::Error` in production code (SDK conversions, commands error,
  capabilities, port resolver, MCP demo binary)
- Context traits (`ContextTransformation`, `ContextPlugin`, `ContextAdapterPlugin`) upgraded
  to `impl Future + Send + '_` with matching implementations (fixes `refining_impl_trait_internal`)
- `AiClientImpl::IpcRouted` boxed to reduce enum size; test-only `RouterHarness` uses
  `cfg_attr(test, expect(clippy::large_enum_variant))`
- BTSP handshake discovery evolved from string-literal socket probing to capability-first
  `BTSP_CAPABILITY_SOCKET` / `SECURITY_SOCKET` with legacy fallback
- Ecosystem registry discovery uses `capability()` for URL paths instead of product names
- `adapter-pattern-examples` modernized: `Command` trait uses `fn -> impl Future + Send + '_`
  with `DynCommand` bridge pattern (no `#[async_trait]` on implementable traits)
- `load_registry()` no longer embeds `CARGO_MANIFEST_DIR` absolute path — uses CWD lookup
  plus compiled-in embedded fallback

### Removed

- `sqlx` optional dependency from `rule-system` (unused overstep — T6 compliance)
- Commented-out `test_rule` helper from `evaluator_tests.rs`
- Redundant `.clone()` calls in ai-tools test code
- Unfulfilled `#[allow]` / `#[expect]` cycle in `swarm.rs`

### Fixed

- `refining_impl_trait_internal` clippy errors on context trait implementations
- `large_enum_variant` on `AiClientImpl` (production variant boxed)
- `redundant_clone` in router optimization tests
- `uninlined_format_args` in doc comments for `adapter-pattern-examples`
- Doc warning: unresolved `[AIClient]` link in ai-tools, private `[Self::socket_path]`
- `unused_imports` in `btsp_handshake.rs` after primal-name routing cleanup

### Metrics

| Metric | Before | After |
|--------|--------|-------|
| Tests | 6,881 | 6,903 |
| ecoBin host paths | 100+ `/home/` strings | 0 |
| ecoBin binary size | 4.6 MB | 3.5 MB |
| `Box<dyn Error>` (production) | ~30 refs | 0 (migrated to anyhow) |
| `sqlx` dependency | optional (unused) | removed |
| Filesystem socket | absent | present |
| `#[allow(` in code | 2 files | 1 file (documented) |

## [0.1.0-alpha.46] - 2026-04-09

Deep debt cleanup and evolution: BTSP Phase 2 handshake-on-accept, production stub evolution,
smart large-file refactoring, dependency purge (pprof, openai, libloading removed; flate2 → pure
Rust backend), learning manager wired to real ContextManager API, plugin dependency resolver
activated. 7,203 tests passing, zero clippy warnings, all gates green.

### Added

- **BTSP Phase 2** — `btsp_handshake.rs` server-side handshake-on-accept for UDS listeners; 4-step challenge/response with BearDog delegation; conditional on `FAMILY_ID` (production mode)
- **`OperationHandler.is_connected()`** — public accessor for MCP connection state
- **`context_state_types.rs`** — extracted DTOs from `context_state.rs` (smart refactor)
- **`api_types.rs`** + **`api_tests.rs`** — extracted DTOs and tests from `api.rs` (smart refactor)
- **`session_tests.rs`** — extracted from `session/mod.rs` (892→380 lines)
- **`client_tests.rs`** — extracted from `transport/client.rs` (884→529 lines)

### Changed

- **`OperationHandler`** — `connected` field no longer dead code; `with_connection()` sets `true`; all methods branch on connection state
- **`MCPAdapter`** — `config` field no longer dead code; endpoint logged in discovery and error messages
- **`PluginManager`** — `dependency_resolver` field wired; plugins registered with resolver on add; `init()` calls `resolve_dependencies()`
- **`LearningManager.observe_contexts`** — placeholder `Vec::new()` replaced with `manager.list_sessions().await`; inner loop uses `manager.get_context_state()` with graceful fallback
- **`flate2`** — evolved to `default-features = false, features = ["rust_backend"]` (pure Rust miniz_oxide)

### Removed

- **`pprof`** — unused in source (0 code references); deny.toml migration to samply documented
- **`openai` crate** — unused in source (0 code references); AI routing uses IPC/capability discovery
- **`libloading`** — unused in source (0 code references); `plugins` feature emptied

## [0.1.0-alpha.45] - 2026-04-08

Deep debt cleanup: self-knowledge violations, production mock evolution, dependency hygiene.
6,875 tests passing, zero clippy warnings, all gates green.

### Added

- **`primal_names::PRIMALSPRING`** — canonical constant + display name in `universal-constants`

### Changed

- **`BEARDOG_API_KEY` → `SECURITY_API_KEY`** — `core/auth/providers.rs` uses capability-domain env var with legacy fallback
- **`/tmp/token` → env-based resolution** — `LocalSecurityProvider` resolves token path via `SECURITY_TOKEN_FILE` → `$XDG_RUNTIME_DIR/biomeos/security.token` → `/tmp/biomeos-security.token`
- **`DummyPluginManager` → `NoOpPluginManager`** — renamed to unit struct with honest documentation; 5 files updated
- **SDK fs.rs WASM stubs** — `exists()` returns `false` (was `true`); `read_file_internal()` returns empty binary (was "Hello World"); `upload_file()` returns error
- **rule-system `toml`** — aligned from `0.7` to workspace `0.8`; `glob` aligned to workspace `0.3`

### Removed

- **10 orphan workspace dependencies** — `hex`, `uuid-serde`, `lru`, `indexmap`, `argon2`, `simple_logger`, `secrecy`, `tarpc-mcp`, `axum-mcp`, `axum-extra-mcp`
- **Stale lint expectation** — `clippy::unnested_or_patterns` from SDK lib.rs

## [0.1.0-alpha.44] - 2026-04-08

BTSP Protocol Standard compliance — BIOMEOS_INSECURE guard (GAP-MATRIX-12).
6,875 tests passing, zero clippy warnings, all gates green.

### Added

- **`validate_insecure_guard()`** — BTSP §Security Model: primal refuses to start when both `FAMILY_ID` (non-default) and `BIOMEOS_INSECURE=1` are set; injectable `validate_insecure_guard_with()` variant for testing
- **`SocketConfig::biomeos_insecure`** — new field for `BIOMEOS_INSECURE` env var (completes BTSP Tier 2 checklist item: "Refuses to start when both FAMILY_ID and BIOMEOS_INSECURE are set")
- **9 BTSP guard tests** — 4 injectable unit + 5 env-based via `temp_env`; covers all combinations including `"default"` family non-production semantics

### Changed

- **Server startup** — `validate_insecure_guard()` fires first in `run_server()` before config, socket, or daemon logic; exits with `CONFIG_ERROR` (2) on violation

## [0.1.0-alpha.43] - 2026-04-08

Wire Standard L2 compliance, production mock elimination, dead code removal, Tower Atomic enforcement.
6,850 tests passing, zero clippy warnings, all gates green.

### Added

- **`DefaultEndpoints::socket_path(service)`** — Unix socket resolution as primary endpoint tier (Tower Atomic: IPC-first before HTTP fallback)
- **`OperationHandler::with_connection()`** — SDK MCP constructor stub for future IPC wiring; `connected: bool` field

### Changed

- **Wire Standard L2**: `capabilities.list` returns flat `methods` array per spec; `identity.get` returns `primal`/`version`/`domain`/`license`; `health.liveness` includes `"status": "alive"`
- **Daemon mode**: Safe re-exec pattern via `std::process::Command` (zero `unsafe`); `--daemon` flag spawns detached child with `SQUIRREL_DAEMONIZED=1`
- **SDK MCP `OperationHandler`** — 6 placeholder methods (fake calculator, text processor, resources, prompts) replaced with honest empty returns / proper errors until IPC connected
- **Web adapter `get_component_markup`** — placeholder HTML replaced with `anyhow::bail!` error indicating legacy adapter limitation
- **`severity.rs` smart refactor** — 803→275 lines production; 550+ line test section extracted to `severity_tests.rs` via `#[path]` pattern
- **`niche.rs` license** — `AGPL-3.0-only` → `AGPL-3.0-or-later` aligned with workspace Cargo.toml
- **SDK lint expectations** — removed unfulfilled `clippy::if_not_else`; zero clippy warnings workspace-wide

### Removed

- **`orchestration/mod.rs`** (791 lines) — dead code never in `lib.rs` module tree; used banned `reqwest` directly
- **`reqwest`** banned in `deny.toml` — Tower Atomic pattern: all HTTP routes through service mesh via IPC

## [0.1.0-alpha.42] - 2026-04-05

Deep debt cleanup: production stubs evolved, hardcoding eliminated, test-only code isolated, lint hygiene.
6,868 tests passing, zero clippy warnings, all gates green.

### Changed

- **`DefaultPluginDistribution`** — 6 `Err("Not implemented")` stubs replaced with typed, actionable error messages ("No plugin repository configured — cannot fetch package {id}")
- **`SimpleTransport`** — moved behind `#[cfg(test)]`; no longer exported from public API
- **Hardcoding → constants** — `biomeos_integration/mod.rs` host/port replaced with `get_bind_address()` + `squirrel_primal_port()`; `zero_copy.rs` and `traits/context.rs` use `universal_constants::network::*` instead of raw string literals
- **`#[allow(dead_code)]` audit** — removed unnecessary `#[allow]` on `UniversalAiResponse`/`ResponseMetadata` (not dead); removed stale `#[expect(clippy::too_many_lines)]` (function now short enough); `#[allow(async_fn_in_trait)]` → `#[expect]` where lint fires
- **Commented-out code** — removed last orphan comment in `plugins/manager.rs`
- **Root docs** — test counts updated to 6,868 across README, CONTEXT, CURRENT_STATUS

## [0.1.0-alpha.41] - 2026-04-05

Async-trait wave 3 (continued): security, context, and command surfaces genericized; workspace dependency cleanup.
6,856 tests passing, zero clippy warnings, all gates green.

### Changed

- **`SecurityManagerImpl<K: KeyStorage>`** — key storage genericized; **`AuthenticationService`** — `SecurityMiddleware<A: AuthenticationService>` genericized
- **`ContextAdapter`** — RPITIT + `ContextAdapterDyn` blanket for dyn-safe wrapper; **`CommandsPlugin` / `MessageHandler`** — native async with concrete types replacing `dyn`
- **`async-trait` removed** from `squirrel-mcp`, `squirrel-mcp-auth`, and `squirrel-commands` Cargo.toml dependency lists
- **Deferred (heterogeneous `dyn` collections)** — `MonitoringProvider`, `PrimalProvider`, `WebPlugin`, `ConditionEvaluator`, `ZeroCopyPlugin`, `ActionPlugin`, `ActionExecutor`, `RepositoryProvider` remain `dyn` until surfaces shrink
- **Quality gates** — `fmt`, `clippy -D warnings` (default + `--all-features --all-targets`), `test`, `doc`, `deny` all green

## [0.1.0-alpha.40] - 2026-04-05

Async-trait wave 3: deep dyn→generics across tiers; `async-trait` annotations reduced 168 → 129.
6,856 tests passing, zero clippy warnings, all gates green.

### Changed

- **`NetworkConnection` consolidated** — 3 duplicate trait definitions → 1 canonical def with re-exports; **`FederationNetwork` / `FederationNetworkManager`** genericized
- **`DefaultSovereignDataManager<E, A>`** — generic over encryption/access control; **`PlatformExecutor`** — `RegisteredPlatformExecutor` enum dispatch, `Box<dyn>` eliminated
- **`SessionManager`** — `SquirrelPrimalProvider<S: SessionManager = SessionManagerImpl>`; **`PluginRegistry`** — `WebPluginRegistry<R>` / `PluginManagementInterface<R>` genericized
- **`MCPInterface` / `AiCapability` / `ServiceMeshClient`** — `AIRouter<M>`, `BridgeAdapter<C>`, `HealthMonitor<C>` / `ServiceDiscovery<C>` genericized; `dyn MCPInterface` / `dyn ServiceMeshClient` / `BoxedAiCapability` eliminated on hot paths

## [0.1.0-alpha.39] - 2026-04-05

Deep async-trait migration wave 2: 37 annotations removed (205 → 168); dyn→generics evolution across plugins, federation, security, and monitoring.
6,856 tests passing, zero clippy warnings, all gates green.

### Changed

- **Zero-dyn wave 2** — 26 trait defs + impls migrated in `core/core`, `core/mcp` (`Transport` + impls), `core/plugins`, `universal-patterns` federation/security, chaos `ChaosScenario`, rule-system `FileWatcher`
- **Enum / generic dispatch** — `MetricsExporter` → `MetricsExporterHandle`; `ShutdownHandler` → `RegisteredShutdownHandler`; `ComputeProvider` → `ComputeProviderImpl`; `ServiceRegistryProvider` → `UnavailableServiceRegistry`
- **`IpcRoutedVendorClient<D: IpcHttpDelegate>`** — RPITIT `+ Send` bounds; **`UniversalSecurityProviderBox`** — `SecurityProvider` stack no longer exposes `dyn` on `UniversalSecurityClient`
- **`async-trait` dev-deps only** — moved to `[dev-dependencies]` for `squirrel-context-adapter` and `squirrel-integration` (test-only)
- **Doc examples** — `security/traits.rs` examples updated; **`LegacyWebPluginTrait`** — RPITIT for `Send`-safe futures

## [0.1.0-alpha.38] - 2026-04-05

Native `async fn` in trait (Rust 2024): 23 `#[async_trait]` annotations removed (228 → 205); Tier 1/2 traits migrated with `#[expect(async_fn_in_trait, …)]` strategy.
6,856 tests passing, zero clippy warnings, all gates green.

### Changed

- **Tier 1** — `AIProvider`, `EcosystemIntegration`, `Primal`, `GpuInferenceCapability`, `ServiceMeshCapability`, `OrchestrationProvider`, `TryFlattenStreamExt`, `ContextManager`, `MockAdapter` migrated to native async in trait
- **Tier 2** — `AuthenticationCapability` + docs/tests use `impl` / concrete mocks instead of `&dyn`; `async_trait` import removed from `capabilities.rs`
- **Deferred** — `UniversalPrimalProvider`, `AuthenticationService` still use production `Box`/`Arc<dyn>` pending broader refactors
- **Dead imports** — removed stray `use async_trait::async_trait` where it was the sole user
- **Quality gates** — `fmt`, `clippy`, `test`, `doc`, `deny` green

## [0.1.0-alpha.37] - 2026-04-03

Deep debt execution: production stubs completed, `niche::PRIMAL_ID` self-reference cleanup, orphan sync dead-code removal, `ServiceInfo` zero-copy.
6,856 tests passing, zero clippy warnings, all gates green.

### Changed

- **Stubs → real behavior** — compute auto-detect and `create_compute_from_type` delegate via capabilities / `LocalProcessProvider`; `SecurePluginStub::execute` returns real security errors; intelligence engines log and report actual telemetry instead of placeholders
- **`PRIMAL_ID` over hardcoded `"squirrel"`** — 20+ sites across universal adapters, primal provider, RPC, tool executor, ecosystem, discovery
- **Removed ~42KB uncompiled orphan code** — `sync/manager.rs` and `sync/types.rs` (never in `mod.rs`); active sync remains `sync.rs`
- **`ServiceInfo` fields** — `String` → `Arc<str>` for high-frequency discovery paths
- **Lint** — unfulfilled `#[expect]` in `capability_jwt_integration_tests.rs` corrected

## [0.1.0-alpha.36] - 2026-04-03

primalSpring audit compliance: BearDog domain sovereignty — `ed25519-dalek` optional behind `local-crypto`; default build has no local signing compiled in.
6,855 tests passing, zero clippy warnings, all gates green.

### Changed

- **`ed25519-dalek`** — optional `local-crypto` feature; `DefaultCryptoProvider` / `SecurityManagerImpl` crypto paths gated; encrypt/decrypt error directs to BearDog capability discovery when feature absent
- **`MockAIClient` test hygiene** — removed blanket `#[allow(warnings)]` from `ai-tools` tests; targeted allows for test-only `unwrap`/`expect`
- **`sled` / `sqlx`** — confirmed clean: no stray `sled`; `sqlx` only under `persistence` in rule-system
- **Default feature set** — zero local crypto in default build (TRUE PRIMAL delegates crypto to BearDog at runtime)
- **Quality gates** — `fmt`, `clippy`, `test`, `doc`, `deny` green

## [0.1.0-alpha.35] - 2026-04-03

ORC-Notice compliance (continued): env-configurable trust/resources, large-file smart refactoring, ignored-test and dependency audit.
6,859 tests passing, zero clippy warnings, all gates green.

### Changed

- **`trust_domain`** — `SQUIRREL_TRUST_DOMAIN` / `SECURITY_TRUST_DOMAIN` with `"biome.local"` fallback; **resource hints** — `SQUIRREL_RESOURCE_*` for CPU/memory/storage/network/GPU
- **`shutdown.rs` refactor** — 917→517 lines; tests in `shutdown_tests.rs`; **`integration_tests.rs`** — lifecycle tests extracted to `integration_lifecycle_tests.rs`
- **Ignored tests** — 6 `#[ignore]` cases reviewed (network MCP, destructive chaos, external crypto); all documented as intentional
- **`cargo deny`** — advisories/bans/licenses/sources ok; `bincode` RUSTSEC tracked with ignore; `base64` duplicate noted as benign transitive
- **Quality gates** — `fmt`, `clippy`, `test`, `doc`, `deny` green

## [0.1.0-alpha.34] - 2026-04-03

ORC-Notice compliance: SPDX + ORC + Copyright headers on all 25 crate entry points; dependency audit baseline.
6,859 tests passing, zero clippy warnings, all gates green.

### Added

- **`// ORC-Notice:`** on all 16 crate `lib.rs`/`main.rs` files that were missing them — **25/25** entry points now consistent

### Changed

- **Header consistency** — SPDX + ORC + Copyright aligned across workspace crates per wateringHole / public-surface expectations
- **`cargo deny check`** — verified clean; `base64` 0.21 vs 0.22 duplicate documented as transitive
- **Quality gates** — `fmt`, `clippy`, `test 6,859/0/107`, `doc`, `deny` green

## [0.1.0-alpha.33] - 2026-04-03

Dead-code removal, test idiomacy, concurrency-model improvements.
7,165 tests passing, zero clippy warnings, all gates green.

### Removed

- **65,910 lines of orphan dead code in `squirrel-mcp`** — ~246 files that existed on disk but
  were never compiled (not declared in `mod.rs`). Included entire orphan module trees:
  `observability/`, `tool/`, `monitoring/`, `plugins/`, `integration/`, `sync/`,
  `context_manager/`, `client/`, `session/`, `server/`, `port/`, `message/`, `registry/`,
  `message_router/`, `context_adapter/`, plus orphan protocol adapter, transport TCP/memory/stdio,
  resilience circuit-breaker/bulkhead/recovery/state-sync, and 12 loose root-level `.rs` files.
  All preserved in git history as fossil record.

### Changed

- **`CommandRegistry` `Mutex` → `RwLock`** — `commands` and `resources` maps converted from
  `Arc<Mutex<>>` to `Arc<RwLock<>>` for concurrent reads; `register()` / `set_resource()` /
  `remove_resource()` take write locks; all other accessors take read locks.
- **`CommandRegistry::execute` signature** — `args: &Vec<String>` → `args: &[String]` (idiomatic
  Rust, avoids `clippy::ptr_arg`)
- **IPC client timeout test** — replaced 60-second `tokio::time::sleep` with
  `std::future::pending()` (server never responds; client timeout fires instantly at 80ms)
- **Context adapter TTL test** — reduced from 3s sleep to 2.1s with 1s TTL (saves ~1s per run)
- **Learning integration test** — tightened background sync wait from 120ms to 50ms (proportional
  to 30ms interval)
- **Resilience `mod.rs` doc comment** — removed references to orphan modules that no longer exist
- **Protocol `mod.rs`** — removed stale adapter wiring comment

## [0.1.0-alpha.32] - 2026-04-03

Build fix, primalSpring audit remediation, capability-domain decoupling wave 2.
7,165 tests passing, zero clippy warnings, all gates green.

### Fixed

- **Integration test build break** — `MockAIClient` was behind `cfg(any(test, feature = "testing"))`,
  invisible to integration test binaries. Gated mock-dependent tests behind `cfg(feature = "testing")`
  so `cargo test` compiles clean; `cargo test --all-features` runs mock tests. E0282 type inference
  error resolved with explicit type annotation.
- **Flaky `find_biomeos_socket` test** — test asserted `is_none()` but failed when real biomeOS
  sockets existed on the host; now only validates env-override path is skipped when non-existent.

### Changed

- **`register_songbird_service` → `register_orchestration_service`** — public API renamed to
  capability-domain; registration metadata generalized from "Songbird AI-Collaborative Service Mesh"
  to "AI-Collaborative Service Mesh"
- **`delegate_to_songbird` → `delegate_to_http_proxy`** — IPC method renamed; error messages
  reference `http.proxy` capability discovery instead of Songbird by name
- **`metric_names::songbird` → `metric_names::orchestration`** — metric namespace generalized
  from primal-specific to capability-domain; collector import paths updated
- **`SongbirdIntegration` → `ServiceMeshIntegration`** — orchestration provider type renamed;
  doc comments updated to be primal-agnostic
- **`ConfigBuilder::songbird()` → `ConfigBuilder::orchestration()`** — config builder preset
  generalized; loader dispatch and tests updated
- **Example demos generalized** — `universal_adapters_demo.rs` and `observability_demo.rs` now
  use capability-domain function names and metadata strings
- **ai-tools Cargo.toml comments** — replaced 4 Songbird-specific comments with capability-based
  language ("service mesh via Unix sockets", "capability discovery")

## [0.1.0-alpha.31] - 2026-04-03

Deep debt execution session D: lint hygiene, trait-backed key storage, hardcoded localhost
elimination, production stub evolution, Box<dyn Error> documentation. 7,165 tests passing,
zero clippy warnings, all gates green.

### Changed

- **`#[allow(` → `#[expect(reason)]`** — 93 suppressions across 62 files migrated; dead
  suppressions now caught automatically by the compiler
- **`InMemoryKeyStorage` → `KeyStorage` trait** — extracted `KeyStorage` async trait;
  `SecurityManagerImpl` now accepts `Arc<dyn KeyStorage>` via `with_key_storage()`;
  in-memory backend remains the default for standalone deployments
- **Hardcoded localhost elimination** — 7 production modules evolved: `service_mesh_client`,
  `tcp transport`, `websocket config`, `auth init`, `endpoint_resolver`, `PrimalEndpoints`,
  `url_builders`; all use `universal_constants::config_helpers` / `network` / `builders`
- **`get_task_status` stub evolved** — returns 404 "unknown" instead of fake "completed";
  documents Phase 2 persistence requirement
- **`discover_capabilities` documented** — `tracing::debug!` on empty map, Phase 2 noted
- **`Box<dyn Error>` audited** — all usages confirmed correct: generic framework (bulkhead),
  binary entry points (ai-config), test helpers (cli); blanket `From` impls documented
- **Clone patterns audited** — top-5 clone-heavy files confirmed idiomatic (Arc/String
  clones for async task movement)
- **`println!` audit** — all 17 instances in `main.rs`/`doctor.rs` confirmed intentional
  CLI output; no conversion needed

## [0.1.0-alpha.30] - 2026-04-02

Capability-based discovery compliance: decouple Songbird by name from socket resolution,
monitoring types, config fields, and env vars. 7,162 tests passing, zero clippy warnings, all gates green.

### Changed

- **`capabilities/songbird.rs` → `capabilities/discovery_service.rs`** — module renamed from
  primal-specific to capability-based; discovers "discovery" capability, not Songbird by name
- **`discover_songbird_socket` → `discover_discovery_socket`** — public API renamed; callers
  request the "discovery" capability
- **`SONGBIRD_SOCKET` → `DISCOVERY_SOCKET`** — primary env var for discovery socket;
  `SONGBIRD_SOCKET` retained as deprecated fallback
- **`DISCOVERY_SOCKET_NAME`** — new constant `discovery-default.sock`; `SONGBIRD_SOCKET_NAME`
  kept for backward compat with deprecation doc
- **Monitoring types renamed** — `SongbirdProvider` → `MonitoringServiceProvider`,
  `SongbirdConfig` → `MonitoringServiceConfig`, `SongbirdMonitoringClient` →
  `ServiceMeshMonitoringClient`, `SongbirdClientConfig` → `ServiceMeshClientConfig`,
  `create_songbird_client` → `create_monitoring_client`
- **`songbird_endpoint` → `discovery_endpoint`** — config field in `OrchestrationConfig` and
  `DiscoveryConfig`; serde alias preserves old JSON key
- **`SongbirdConfig` → `ServiceMeshConfig`** — ecosystem-api config type; field `songbird` →
  `service_mesh` on `UniversalConfig`
- **All `SONGBIRD_*` env vars now deprecated fallbacks** — primary vars are `SERVICE_MESH_*`,
  `MONITORING_*`, `DISCOVERY_*`; zero direct `SONGBIRD_*` reads remain
- **Bootstrap documented** — `discovery.sock` symlink pattern documented for chicken-and-egg
  resolution in `capabilities/discovery_service.rs`

## [0.1.0-alpha.29] - 2026-04-02

Deep debt execution: dependency evolution, discovery-first hardcoding removal, mock isolation,
smart refactoring, supply chain reduction. 7,161 tests passing, zero clippy warnings, all gates green.

### Changed

- **50+ unused dependencies removed** across 13 crates via `cargo-machete` + manual verification —
  reduced supply chain surface (parking_lot, sled, redis, wasmtime, tower, bytes, dashmap, etc.)
- **Production mock isolation** — `MockAIClient` gated behind `#[cfg(any(test, feature = "testing"))]`;
  justfile test recipe updated to `--all-features` for integration test mock access
- **Port unification** — conflicting `DEFAULT_MCP_PORT` (8778 vs 8444) resolved to 8444 across
  `config.rs` and `server/mod.rs` doc comments
- **Hardcoded localhost → dynamic discovery** — `ecosystem_service.rs`, `federation/service.rs`,
  `dashboard_integration.rs`, `presets.rs` evolved from hardcoded `"localhost"/"127.0.0.1"` to
  `universal_constants` config helpers (`get_bind_address`, `get_host`, `build_http_url`)
- **Hardcoded primal endpoints → capability discovery** — 4 universal adapters (security,
  orchestration, storage, compute) evolved from `*.ecosystem.local` URLs to env-discoverable
  `get_host("SERVICE_ENDPOINT", ...)` patterns with generic role-based defaults
- **Primal schema neutralized** — hardcoded primal chain example in `schemas.rs` replaced with
  generic role-based description (`orchestration → compute → self → storage`)
- **Doc example TODOs resolved** — replaced `todo!()`/`unimplemented!()` in doc examples with
  illustrative error returns per zero-TODO standard
- **deny.toml cleanup** — removed stale `RUSTSEC-2026-0002` advisory ignore (lru removed);
  cleaned unused license allowances (`AGPL-3.0-only`, `OpenSSL`, `Unicode-DFS-2016`)
- **Smart refactoring** — `optimization.rs` (919 lines) → `optimization/` module directory with
  dedicated `selector.rs`, `scorer.rs`, `utils.rs`, `tests.rs` files

### Removed

- **lru dependency** — unused in `squirrel-rule-system`; removal also resolves RUSTSEC-2026-0002
- **50+ unused workspace dependencies** — iai, pprof, parking_lot, async-recursion, bytes,
  dashmap, futures, glob, secrecy, env_logger, tower, tower-http, url, bincode,
  metrics-exporter-prometheus, sled, redis, rustls, wasmtime, tracing-subscriber, and more

## [0.1.0-alpha.28] - 2026-04-02

primalSpring audit compliance, deep debt evolution, and ecosystem alignment.
7,161 tests passing, zero clippy warnings, zero rustdoc warnings, all quality gates green.

### Added

- **`unsafe_code = "forbid"` in workspace `[lints.rust]`** — ecosystem standard alignment per
  primalSpring audit recommendation (SQ-04). All 22 crates covered at workspace level.
- **Test coverage for `cli/status.rs`** — was 0% (5 new tests: socket status, discovery,
  OptionalKb display variants)
- **`unregister_from_ecosystem` implementation** — was an empty placeholder; now calls
  `manifest_discovery::remove_manifest()` for proper ecosystem deregistration

### Changed

- **Hardcoded port 8080 → `universal_constants::network::squirrel_primal_port()`** in
  `ecosystem_service.rs` — multi-tier env resolution (SQUIRREL_PORT → SQUIRREL_SERVER_PORT → 9010)
- **Vestigial `--bind` flag removed** from CLI Server subcommand — Squirrel is zero-HTTP;
  field retained in config for backward compatibility but no longer exposed as CLI arg
- **`unreachable!` → `panic!`** in `testing/mod.rs` assertion helpers — semantically correct
  (test helpers intentionally panic) with proper `# Panics` doc sections
- **`unreachable!` → `#[expect]` + `expect()`** in `presets.rs` static URL parse — documented
  reason, no functional change
- **CONTRIBUTING.md license** — fixed AGPL-3.0-only → AGPL-3.0-or-later to match SPDX headers
  and Cargo.toml
- **deny.toml** — removed stale `libsqlite3-sys@0` skip (no longer in tree), removed
  unnecessary `cc` skip (cosmetic warning), documented ring/cc ecoBin v3 migration paths
- **Root docs** — README, CONTEXT, CURRENT_STATUS, CONTRIBUTING updated with accurate
  test counts (7,161), coverage (85.3%), and workspace-level unsafe_code lint

### Removed

- **Redundant `#![forbid(unsafe_code)]` attributes** from 21+ files — now enforced at
  workspace level via `[workspace.lints.rust]`
- **3 rustdoc broken intra-doc links** in `ecosystem_service.rs` — `[Error]` → plain text

## [0.1.0-alpha.26] - 2026-03-31

Deep debt resolution and wateringHole IPC compliance evolution.
7,143 tests passing, zero clippy warnings, all quality gates green.

### Added

- **TCP JSON-RPC listener** — `--port` CLI flag now binds a real `TcpListener` on
  `127.0.0.1:<port>` serving newline-delimited JSON-RPC (IPC compliance P → C)
- **Capability domain symlink** — `ai.sock` → `squirrel.sock` auto-created at
  `$XDG_RUNTIME_DIR/biomeos/` for capability-based socket discovery (PRIMAL_IPC_PROTOCOL v3.1)
- **JSON-RPC identity.get probe** — registry discovery now sends actual JSON-RPC
  `identity.get` request over socket instead of filename parsing
- **Plugin TOML manifest parsing** — real `plugin.toml` parsing with `[plugin]` or flat keys
- **Alert evaluation** — `AlertManager::evaluate_alerts` with threshold-based metric checks
- **blake3 token hashing** — MCP `hash_token` uses blake3 (pure Rust)
- **blake3 plugin signature verification** — constant-time hash comparison against `.sig` files
- **SDK scoped logging** — `ScopedLogger` with context propagation, `send_to_host` via
  CustomEvent (WASM) or tracing (native)
- **Performance optimizer** — real metric-based suggestions and bounded VecDeque batch processing

### Changed

- **`health.check`** is now CANONICAL (was alias); `system.health`/`system.status` are
  backward-compatible aliases per SEMANTIC_METHOD_NAMING_STANDARD v2.0
- **`Box<dyn Error>`** → typed errors (`PrimalError`, `anyhow::Error`, `PluginResult`) across
  main, tools/cli, ai-tools, sdk, rule-system
- **`#[allow(` → `#[expect(reason=...)]`** across main, core/plugins, core/mcp, tools,
  sdk, universal-patterns (~50+ sites)
- **Workspace dependencies centralized** — main, ai-tools, mcp crates migrated to
  `{ workspace = true }` per WORKSPACE_DEPENDENCY_STANDARD
- **Hardcoded primal names** → `universal_constants::primal_names` constants in security providers
- **WIP comments** removed from lib.rs files (standards compliance)
- **MCP security manager** — real initialization with config validation and crypto self-test

### Refactored

- **`ecosystem/registry/types.rs`** (818 → 29 lines + 8 semantic modules)
- **`security/providers/mod.rs`** (932 → 30 lines + 4 semantic modules)
- **`core/core/ecosystem.rs`** (1000 → 20 lines + 5 semantic modules)
- **`jsonrpc_server.rs`** tests extracted to `jsonrpc_server_unit_tests.rs`

## [0.1.0-alpha.25] - 2026-03-24

Ecosystem absorption and modern idiomatic Rust evolution: `identity.get` handler,
`normalize_method()`, health tiering, JSON-RPC 2.0 strictness, cast safety lints,
`Arc<Box<dyn>>` → `Arc<dyn>`, env-configurable retry policy, MCP resilience cleanup.
7,065 tests passing, zero clippy warnings, all quality gates green.

### Added

- **`identity.get` handler** — primal self-knowledge per CAPABILITY_BASED_DISCOVERY_STANDARD v1.0
  (id, domain, version, transport, protocol, license, JWT issuer/audience)
- **`normalize_method()`** — strips `squirrel.` and `mcp.` prefixes for ecosystem backward
  compatibility (BearDog v0.9.0, barraCuda v0.3.7 pattern)
- **`HealthTier` enum** — `alive`/`ready`/`healthy` with extended `HealthCheckResponse` fields
- **`StandardRetryPolicy::from_env()`** — primal→ecosystem→default chain (`SQUIRREL_RETRY_*` →
  `IPC_RETRY_*` → defaults) per SweetGrass pattern
- **Cast safety lints** — `cast_possible_truncation`, `cast_sign_loss`, `cast_precision_loss`
  added to workspace clippy
- **JSON-RPC error codes** — `SERVER_ERROR_MIN`/`SERVER_ERROR_MAX` constants (-32099 to -32000)
- **Tests** — identity.get, normalize_method (3), health tiering (3), JSON-RPC validation (5),
  retry from_env (5)

### Changed

- **`system.health`** returns tiered `HealthTier` — alive (process running), ready (providers
  initialized), healthy (fully operational with served requests)
- **JSON-RPC 2.0 strictness** — validates `method` (present, non-empty string), `params`
  (object/array only), proper single-request notification handling (no response body)
- **`Arc<Box<dyn>>` → `Arc<dyn>`** — eliminated double indirection in circuit_breaker and
  plugin registry per rhizoCrypt pattern
- **MCP resilience** — `pub mod resilience` exposed in lib.rs; `RetryFuture<T>` type alias,
  proper `Default` impls, `const fn`, `#[must_use]`, integer jitter, `std::io::Error::other()`
- **Capability registry** — 24 → 25 methods (added `identity.get`, domain `identity.self`)
- **Niche self-knowledge** — updated for `identity.get` in CAPABILITIES, SEMANTIC_MAPPINGS,
  COST_ESTIMATES, operation_dependencies
- **SQUIRREL_LEVERAGE_GUIDE.md** — alpha.11 → alpha.25; added identity.get, graph.parse,
  graph.validate; `capabilities.list` canonical; normalize_method, health tiering, JSON-RPC
  strictness documented

### Metrics

| Metric | alpha.24 | alpha.25 |
|--------|----------|----------|
| Tests | 7,035 | 7,065 |
| Exposed capabilities | 24 | 25 |
| Cast safety lints | 0 | 3 warns |
| `Arc<Box<dyn>>` | 2 files | 0 |

## [0.1.0-alpha.24] - 2026-03-24

Comprehensive debt resolution and sovereignty evolution: zero `.unwrap()` workspace-wide,
zero `panic!()`, `Box<dyn Error>` → typed errors, sovereignty evolution (SongbirdClient →
ServiceMeshHttpClient), port centralization, mock isolation, `#[allow]` → `#[expect]`,
smart refactoring, clone reduction, license alignment (AGPL-3.0-or-later).

### Changed

- **Zero `.unwrap()`** workspace-wide — ~5,600 eliminated across 551 files
- **Zero `panic!()`** workspace-wide — 137 replaced with `unreachable!()` or assertions
- **`Box<dyn Error>` → typed errors** — ~15 production APIs across 6 crates
- **Sovereignty evolution** — `SongbirdClient` → `ServiceMeshHttpClient`, capability-first
  env vars with deprecation warnings on primal-specific fallbacks
- **Port centralization** — hardcoded ports → `get_service_port()` calls
- **Mock isolation** — gated behind `#[cfg(any(test, feature = "testing"))]`
- **License** — `AGPL-3.0-only` → `AGPL-3.0-or-later`
- **Smart refactoring** — `ecosystem.rs` split into coordinator + types; `federation/service.rs`
  split into swarm + tests

## [0.1.0-alpha.23] - 2026-03-24

Comprehensive audit, modern idiomatic Rust evolution, and coverage push.
Full `--all-features` build/clippy/doc/test now green. 136+ clippy errors fixed
across squirrel-core mesh modules, ai-tools, ecosystem-api, and commands.
Blanket lint suppression in ai-tools eliminated. Production panics removed.
Hardcoded paths evolved to capability-based discovery. 82 new tests, clone audit
on 5 hot-path files, 3 large files refactored into module trees. Migration
script cleaned.

### Added

- **82 new tests**: 57 for squirrel-core mesh modules, 12 for ai-tools
  ipc_routed_providers, 7 for main (router + jsonrpc), 6 for ecosystem-api
- **`rustfmt.toml`** with edition 2024, max_width 100
- **`resolve_capability_unix_socket()`** in universal-constants for tiered
  socket path resolution (env → XDG → tmp fallback)
- **`# Errors` doc sections** on 20+ public Result-returning methods

### Changed

- **136+ clippy errors fixed** under `--all-features -D warnings`: unused_async,
  significant_drop, cast safety, use_self, missing_errors_doc, dead_code
- **Blanket lint suppression eliminated** from ai-tools/lib.rs (28 lints → per-item)
- **Primal names centralized** to `universal_constants::primal_names::*` constants
- **Production `panic!()` replaced** with proper error returns in deploy_graph, SDK
- **Hardcoded socket paths evolved**: capability_ai, delegated_jwt, security_provider
- **27+ redundant clones eliminated** across 5 hot-path files
- **federation.rs** refactored to module tree (types.rs + service.rs)
- **auth.rs** refactored to module tree (discovery.rs + operations.rs + tests.rs)
- **cli/mcp/mod.rs** test module extracted
- **`#[allow]` → `#[expect(reason)]` migration** completed across workspace
- **3 doctests fixed** for sync `start_heartbeat_loop` signature
- **`#[cfg_attr]` conditional expects** for system-metrics feature in commands

### Removed

- **`scripts/migrate_allow_to_expect.py`** — migration complete, script is debris
- **Unused import `ChatMessage`** from ipc_routed_providers
- **`clippy::expect_used`** from benchmark expect list (unfulfilled)

## [0.1.0-alpha.22] - 2026-03-23

Deep debt resolution, lint pedantry, and cross-ecosystem absorption sprint.
Smart refactoring of 19 files over 1000 lines, `#[allow]` → `#[expect(reason)]`
migration, `#![forbid(unsafe_code)]` workspace-wide, Cargo metadata complete,
zero-copy clone audit, clippy cargo/nursery fully clean. 6,720 tests, 86.0%
coverage, all quality gates green.

### Added

- **28 new tests** targeting low-coverage files (AI routing, IPC, RPC handlers,
  capabilities, compute providers, transport, Songbird registration)
- **Cargo metadata** on all 22 crates (repository, readme, keywords, categories,
  description) — zero `clippy::cargo` warnings
- **`crates/integration/README.md`** for integration crate documentation

### Changed

- **`#![forbid(unsafe_code)]`** applied to all lib.rs, main.rs, and bin/*.rs
  workspace-wide (previously only select crate roots)
- **19 files >1000 lines smart-refactored** — extracted types, handlers, and
  tests into submodules with re-exports for backward compatibility:
  - `web/api.rs` (1266→183+endpoints+handlers+websocket+tests)
  - `universal_primal_ecosystem/mod.rs` (1221→461+cache+discovery+ipc+tests)
  - `primal_provider/core.rs` (1166→684+universal_trait+tests)
  - `jsonrpc_server.rs`, `tarpc_server.rs`, `dispatch.rs`, `server.rs`,
    `manager.rs`, `client.rs`, `registry.rs`, `marketplace.rs`, `dashboard.rs`,
    `router.rs`, `zero_copy.rs`, `validation.rs`, `engine_tests.rs`,
    `context_state.rs`, `agent_deployment.rs`, `jsonrpc_handlers.rs`
- **`#[allow]` → `#[expect(reason)]`** migrated across 59 files; dead
  suppressions caught and removed; unfulfilled expectations cleaned
- **`unnecessary_literal_bound`** — `&str` → `&'static str` on mock provider
  methods returning string literals
- **Zero-copy clone audit** — removed per-RPC String clone in MCP task client,
  auth provider discovery uses move-not-clone, `Arc::clone()` for intent clarity
- **Config test hardening** — pinned all timeout values to resist env var
  pollution from parallel test runs under llvm-cov

### Fixed

- **Unfulfilled `#[expect]`** in auth, context, mcp, plugins, universal-patterns,
  interfaces, config, ecosystem-integration — dead lints cleaned
- **`manual_string_new`** — 26 instances of `"".to_string()` → `String::new()`
- **`strict_f32_comparison`** — 52 float comparisons in tests guarded
- **`redundant_clone`** — 15 unnecessary `.clone()` calls removed
- **`items_after_test_module`** — `ConditionEvaluator`/`ActionExecutor` moved
  above test module in `rules/plugin.rs`

## [0.1.0-alpha.21] - 2026-03-23

Coverage push and zero-copy evolution: 22 parallel test waves, 5 production bugs
discovered and fixed through testing, zero-copy improvements across hot paths.
6,717 tests passing, 86.8% line coverage, zero clippy warnings.

### Added

- **889 new tests** across all workspace crates — MCP security, context learning,
  services, SDK, AI tools, CLI, RPC handlers, universal adapters, biomeos integration,
  primal providers, transport, rule system, plugin web
- **Test infrastructure helpers** — `test_only_register_service`,
  `test_only_insert_provider`, `test_only_set_next_primal_response` for isolated testing

### Changed

- **`MetricType` / `ConsensusStatus`** — made `Copy` (eliminates clone overhead)
- **Consensus messaging** — `mem::take` replaces payload clone in vote handling
- **`Arc::clone(&state)`** clarity across federation and RPC modules
- **Collector clones** — redundant `String` clones removed in metric registration

### Fixed

- **`task/manager.rs` deadlock** — `assign_task` held write lock across async
  prerequisite check; resolved via snapshot-check-relock pattern
- **`web/api.rs` route shadowing** — `/api/plugins/health` and `/metrics` were
  shadowed by generic plugin-details route; now matched first
- **`handlers_tool.rs` hijacking** — spring tools could intercept built-in
  `system.health`; built-ins now resolve before spring routing
- **`resource_manager/core.rs`** — `get_usage_stats` now reports live background
  task count instead of stale ticker value
- **`dispatch.rs` flaky test** — HashMap iteration order non-determinism under
  llvm-cov instrumentation; fixed by registering providers sequentially

### Metrics

| Metric | alpha.20 | alpha.21 |
|--------|----------|----------|
| Tests | 5,828 | 6,717 |
| Coverage | 74.8% | 86.8% |
| Production bugs found | — | 5 |
| Files >1000 lines | 0 | 0 |

## [0.1.0-alpha.20] - 2026-03-23

Deep debt resolution, semantic compliance, and lint tightening sprint:
`capabilities.list` canonical method, smart refactoring, suppression cleanup.
5,828 tests passing, zero clippy warnings.

### Added

- **`capabilities.list`** canonical method per SEMANTIC_METHOD_NAMING_STANDARD v2.1;
  `capability.list` retained as alias; 24 exposed methods (was 23)
- **51 new tests** — core monitoring, universal messages/context/helpers, security
  rate_limiter, ecosystem types, error paths, niche JSON validation

### Changed

- **`definitions.rs` smart refactor** — 1121→585 lines by extracting `service.rs`
  and `definitions_tests.rs`
- **`#[allow]` tightening** — removed crate-level suppressions from `ecosystem-api`
  and `squirrel-core`; reduced others significantly
- **Dead code cleanup** — all `#[allow(dead_code)]` evolved to documented `reason`
  strings; unused parse functions gated behind `#[cfg(test)]`

### Fixed

- **Flaky llvm-cov tests** — `test_config_validate_security_*` hardened with explicit
  port values
- **Semantic consistency** — `semantic_mappings_json()` missing `list_capabilities →
  capabilities.list` entry corrected

