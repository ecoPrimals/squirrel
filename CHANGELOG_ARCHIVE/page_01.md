# CHANGELOG ARCHIVE — page 1 of 3

<!-- SPDX-License-Identifier: CC-BY-SA-4.0 -->
# Changelog

All notable changes to Squirrel will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Pre-alpha history is preserved as fossil record in
`ecoPrimals/archive/squirrel-pre-alpha-fossil-mar15-2026/docs/CHANGELOG.pre-alpha.md`.

## [Unreleased]

### Summary (Aug 11, 2026 — Wave 157i: Darwin Fix + Clippy Sweep + Flaky Test Fix)

- **Darwin build fix** (graftGate upstream merge): Removed hardcoded `[build] target = "x86_64-unknown-linux-musl"` from `.cargo/config.toml`. `cargo build/check/test` now uses the host triple on any platform. ecoBin builds use explicit `--target` in justfile. Darwin (`aarch64-apple-darwin`) and Windows (`x86_64-pc-windows-gnu`) cross-arch checks both pass clean.
- **Flaky test fixed**: `coordinate_storage_fails_without_provider` — test endpoint changed from `https://storage.test` (which fell through to convention-based socket resolution, connecting to live NestGate on eastGate) to `unix:///tmp/squirrel-test-nonexistent-storage.sock` (deterministic IPC failure). 0 flaky tests remaining.
- **Clippy sweep**: 40+ clippy warnings fixed across 4 crates:
  - 14 unnecessary `Result` wrappings removed (functions that always returned `Ok(...)`) in monitoring, RPC handlers, security health.
  - 8 `write!(..., "...\n")` → `writeln!(...)` in context rules parser.
  - 5 unfulfilled `#[expect]` annotations removed (lints no longer triggered after Rust 1.94 evolution).
  - 3 underscore-prefixed bindings that were actually used (rate limiter).
  - 3 pass-by-value arguments changed to pass-by-reference.
  - 2 `map().unwrap_or_default()` on `Result` → `is_ok_and()`.
  - `io::Error::new(io::ErrorKind::Other, e)` → `io::Error::other(e)`.
  - `pub(crate)` in private module → `pub`.
  - Collapsible `if` statements collapsed (let-chain patterns).
  - `#[must_use]` added where needed.
  - Redundant clone removed.
- Workspace clippy now passes `--workspace -- -D warnings` with 0 errors.
- 4,127 tests passing, 0 failures, 0 flaky. Cross-arch clean (darwin + windows + musl).

### Summary (Aug 10, 2026 — Wave 157g: Absorbed Subsystem Excision + Fake-Async Cleanup)

- **`self_healing/` excised** (878 LOC — 366 prod + 512 tests): Always-compiled dead code. `SelfHealingManager` was exported but never wired in any production path. Ecosystem health is handled via capability IPC (`health.liveness`, `health.readiness`). The `ShutdownManager` handles graceful shutdown.
- **`hardware/gpu.rs` excised** (704 LOC): Feature-gated `gpu-detection` with zero production callers. GPU detection belongs to compute primals (ToadStool/barraCuda). Squirrel consumes `compute.hardware.observe` via capability IPC. Feature flag removed from `Cargo.toml`.
- **15 fake-async functions converted to sync**: Removed `async` from functions with no `.await` in body and updated all call sites. Converted: `handle_btsp_negotiate`, `handle_capability_list`, `handle_identity_get`, `handle_lifecycle_register`, `discover_from_env`, `initialize_exporters`, `collect_component_specific_performance`, `collect_resource_utilization`, `update_metric`, `init_http_provider`, `detect_btsp_switch`, `check_local_components`, `get_recovery_strategy`, `attempt_recovery`, `get_status`.
- **`context-learning` + `context-visualization` marked deprecated**: ~14.6k LOC RL/neural scaffold (feature-gated OFF, zero production callers). RL/policy/training belongs to compute primals; context lifecycle stays in squirrel.
- **Remaining fake-async**: 53 trait-imposed (correct — real impls need async), 38 public interface contract (callers `.await`; churn > value), ~17 private in feature-gated `context-learning` (excluded from default build).
- 1,539 tests passing, 0 new failures, cross-arch (Windows) clean.

### Summary (Aug 10, 2026 — Wave 157g: Deep Debt Sweep — Double-Lock + Idiom)

- **`Arc<Mutex<CommandRegistry>>` double-lock excision**: `CommandRegistry` already provides interior mutability via `Arc<RwLock<...>>` and `Arc<Mutex<...>>` — all public methods are `&self`. Removed the redundant outer `Mutex` wrapping that blocked read concurrency and added poison risk. Changed `CommandRegistryFactory` trait, `create_command_registry()`, `RegistryWithPlugin` type alias, `CommandRegistryPluginAdapter`, and `HelpCommand::new`/`update` to use `Arc<CommandRegistry>` directly. Eliminated 12+ `.lock().map_err(...)` call sites in production code and simplified 8+ test functions. Files: `factory.rs`, `builtin.rs`, `builtin_tests.rs`, `cli/commands/mod.rs`.
- **Clone-on-copy fix**: `TrendDirection` is `Copy` — removed `.clone()` in `performance.rs`.
- **Redundant clone removal**: Removed unnecessary `.clone()` after `format!()` in `env_vars.rs` where the value is moved into a struct.
- **Buffer-clone elimination**: `experience.rs` `sample_uniform()` was cloning the entire replay buffer into a `Vec` before sampling — replaced with `IteratorRandom::choose_multiple()` to sample directly from the `VecDeque` iterator, avoiding O(n) clone.
- **VecDeque serialization**: `history.rs` was cloning VecDeque into Vec for serialization — `serde` serializes VecDeque directly, eliminated the intermediate allocation.
- **`match` → `if let` for poison handlers**: Simplified 4 two-arm match expressions on mutex poison results in `registry.rs` (ai-tools), `client_listener.rs`, `server/mod.rs`.
- **`Vec<&String>` → `Vec<&str>`**: Fixed `provider_names()` return type to idiomatic `Vec<&str>`.
- 1,573 tests, 0 new failures, cross-arch (Windows) clean.
- **Tracked debt resolved**: `Arc<Mutex<CommandRegistry>>` double-lock — done. Remaining: 224 fake-async functions (most trait-imposed).

### Summary (Aug 10, 2026 — Wave 157g: Deep Debt Sweep — Idiom + Sync + Capability)

- **`Arc<Mutex<bool>>` → `AtomicBool`**: Replaced 3 mutex-guarded boolean run flags in MCP server, client, and client listener with lock-free `AtomicBool` + `Ordering::AcqRel`. Eliminates poison risk and contention on hot polling loops.
- **`niche.rs` capability-domain evolution**: Replaced `DEPENDENCIES` array entries from primal identities (`beardog`, `songbird`, `toadstool`, `nestgate`, `primalspring`, `petaltongue`) to capability domains (`crypto`, `discovery`, `compute`, `storage`, `coordination`, `visualization`). Squirrel no longer encodes which primal fulfills each domain — providers are discovered at runtime via `capabilities.discover`.
- **`unwrap_or(literal)` → `unwrap_or_default()`**: Batch-replaced 118 instances across 49 files — `unwrap_or(false)` (22), `unwrap_or(0)` (54), `unwrap_or("")` (42). Idiomatic Rust: `unwrap_or_default()` is clearer intent and consistent with `Default` trait.
- **Tracked debt (resolved later in 157g)**: `Arc<Mutex<CommandRegistry>>` double-lock — excised. Remaining: 224 fake-async functions (most trait-imposed).
- 4,100+ tests passing, 0 new failures, cross-arch (Windows) clean.

### Summary (Aug 10, 2026 — Wave 157g: G72 Dependency Pandemic Tier 1)

- **G72 Tier 1 — Feature trimming**: Replaced `tokio = { features = ["full"] }` with explicit 9 features (`rt-multi-thread`, `macros`, `sync`, `time`, `io-util`, `net`, `fs`, `signal`, `process`). `io-std` confirmed unused. Trimmed `tokio-util["full"]` → `["codec"]`. Trimmed `tarpc["full"]` → `["serde-transport"]` (squirrel uses own transport adapter, not tarpc's `tcp`/`unix`).
- **G72 Tier 1 — Dead dependency removal**: Audited all 12 workspace crates with `cargo-machete`, verified each finding manually. Excised 18 dead dependencies across 6 crates:
  - **squirrel** (main): `strum`, `prometheus`, `metrics`, `metrics-exporter-prometheus` (monitoring feature emptied — squirrel has its own exposition format in `exporters.rs`)
  - **squirrel-mcp**: `dashmap`, `futures-util`, `tokio-stream`, `toml`, `metrics` (all confirmed zero `use` in source)
  - **squirrel-context**: `futures`, `glob`, `tracing-subscriber`
  - **squirrel-mcp-auth**: `blake3`, `rand`, `squirrel-mcp-config` (switched from local `tokio["full"]` to `tokio.workspace = true`)
  - **squirrel-mcp-config**: `zeroize`
  - **squirrel-ai-tools**: `axum`, `chrono`, `tokio-stream`
- **G72 Tier 1 — Workspace dep removal**: Removed 6 workspace-level dependencies no longer referenced by any crate: `glob`, `metrics`, `prometheus`, `metrics-exporter-prometheus`, `tokio-stream`, `futures-util`, `axum`.
- **Version alignment**: Migrated 20+ dev-dependency declarations from local versions to `workspace = true` (`tokio-test`, `tempfile`, `temp-env`, `serial_test`, `insta`). Added `temp-env`, `serial_test`, `insta` to workspace `[dependencies]`.
- **Cargo.lock reduction**: 384 → 333 unique packages (51 transitive crates removed, 13% reduction). Cargo.lock: +11 / -584 lines.
- 4,159 tests passing (+59 from Wave 157f), 1 pre-existing flaky test (`coordinate_storage_fails_without_provider` — depends on local storage state, not dep-related).

### Summary (Aug 7, 2026 — Wave 157e: G68 Platform Substrate Abstraction)

- **G68 L1 — Platform Links**: Created `universal_patterns::platform::create_capability_alias()` and `cleanup_capability_alias()`. Unix: filesystem symlink (`ai.sock → squirrel.sock`). Windows: discovery file (`ai.pipe` containing named pipe path). Migrated `unix_socket.rs` from raw `std::os::unix::fs::symlink` to the abstraction. Removed `#[cfg(unix)]`/`#[cfg(not(unix))]` dual implementations — single cross-platform function.
- **G68 L2 — Platform Access**: Created `universal_patterns::platform::set_access()` / `set_access_async()` with `AccessLevel` enum (`OwnerExclusive`, `OwnerReadWrite`, `GroupReadable`, `Mode(u32)`). Unix: POSIX mode bits via `PermissionsExt`. Windows: `readonly` attribute (full DACL deferred to G68-L2-DACL / `windows-sys`). Migrated 4 call sites:
  - `unix_socket.rs`: directory permissions → `AccessLevel::OwnerExclusive`
  - `secret_store.rs`: file permissions → `AccessLevel::OwnerReadWrite` (async)
  - `listener.rs`: socket permissions → `AccessLevel::Mode(perms)`
  - `cli/security.rs`: world-writable check → `check_world_accessible()`
- **G68 L3 — System Info**: Improved `sys_info.rs` Windows support. `hostname()` now reads `COMPUTERNAME` env var on Windows (always set by OS). Documented G68-L3-SYSINFO deferred items (`GlobalMemoryStatusEx`, `GetDiskFreeSpaceEx`) for `windows-sys` adoption.
- All `PermissionsExt` imports removed from production code — confined to `universal_patterns::platform::access` module.
- 4,100 tests passing (+10 new platform module tests), 0 failures.

### Summary (Aug 7, 2026 — Wave 157d: Cross-Arch Compliance + Debt Cleanup)

- **Cross-arch compliance**: `cargo check --target x86_64-pc-windows-gnu --workspace --tests --examples` now passes with **0 errors**. Squirrel is cross-arch clean per the new ecosystem standard.
  - `get_socket_path()` functions in `transport/client.rs` and `transport/listener.rs` gated with `#[cfg(unix)]`.
  - `PathBuf` imports gated with `#[cfg(unix)]` where only used in socket-path code.
  - Socket-path tests wrapped in `#[cfg(unix)]` modules.
  - `discover_ipc_endpoint()` refactored from `return`+unreachable to `#[cfg(windows)]`/`#[cfg(not(windows))]` blocks.
  - `socket_path` field annotated `#[cfg_attr(not(target_os = "linux"), allow(dead_code))]`.
  - `AsyncReadExt` import moved from top-level to `#[cfg(unix)]` UDS test module.
  - CLI `perform_security_checks()` restructured: `metadata`/`PermissionsExt` usage moved inside `#[cfg(unix)]` block.
- **Lint hygiene**: Added `reason = "..."` to all 12 remaining `#![allow(...)]` blocks missing reasons (test modules, fixtures, benchmarks, examples).
- 4,090 tests passing, 0 failures.

### Summary (Aug 6, 2026 — Wave 157c: G66 Transport Abstraction — Eliminate Silicon Deism)

- **Silicon deism eliminated**: All `tokio::net::UnixStream`, `tokio::net::UnixListener`, and `std::os::unix` imports in test code wrapped with `#[cfg(unix)]` gates across 17 files.
- Production code confirmed properly gated: secondary filesystem socket bind in `jsonrpc_server.rs` already `#[cfg(target_os = "linux")]`.
- `capability_jwt_integration_tests.rs` gated with `#[cfg(all(feature = "integration-tests", unix))]`.
- 4,090 tests passing, 0 failures.

### Summary (Aug 6, 2026 — Wave 157b: C8 Upstream Absorption Excision)

- **C8 excision complete** (~67K lines, 216 files removed):
  - **P1 — crates/main/src** (30,224L): `ecosystem/`, `biomeos_integration/`, `compute_client/`, `storage_client/`, `security_client/`, `primal_provider/`, `universal/`, `universal_primal_ecosystem/`, `universal_adapter_v2.rs`, `error_handling/` — all Songbird/BearDog/ToadStool scaffolding not on the `JsonRpcServer`→`AiRouter` production path.
  - **P2 — ecosystem-api crate** (4,722L): Zero production imports after P1 excision. Entire crate dropped from workspace.
  - **P2 — universal-patterns** (~19,500L): `federation/`, `registry/`, `security/`, `config/`, `traits/`, `builder`, `circuit_breaker`, `compute_dispatch`, `dispatch_outcome`, `streaming`, `validation_harness`, dead `capabilities.rs` + `testing/` — all orphaned from external consumers. `CredentialStorage` inlined into `squirrel-mcp`. `CrossPlatform::get_runtime_dir` relocated to `transport::types`.
  - `SquirrelSystem`, `initialize_squirrel_system`, `create_default_squirrel_system` removed from `lib.rs` (dead ecosystem integration API).
  - `main.rs` dead `EcosystemManager` init block removed.
  - 13 integration test files + 1 example excised (3,943 lines of test code for excised modules).
- Workspace: **12** crates, **190K** lines, **622** files. **4,090** tests passing, 0 failures.

### Summary (Aug 6, 2026 — Wave 157a: Dep Cleanup + Lint Hygiene + Retry Modernization)

- **Stale dependency excise**: Removed 5 unused workspace dependencies (`tower`, `tower-http`, `async-recursion`, `semver`, `test-case`).
- **Lint hygiene**: Added `reason = "..."` to all 14 crate-root `#[cfg_attr(test, allow(...))]` and 11 test/example/bench `#![allow(...)]` blocks — zero unreasoned `allow` attributes remain.
- **Retry mechanism modernization**: `RetryFuture<T>` type alias (`Pin<Box<dyn Future>>`) replaced with generic `Fut` parameter — eliminates forced heap allocation in retry closures. Tests simplified from `Box::pin(async { ... })` to bare `async { ... }`.
- **Dead code cleanup**: Removed unused `ViolationType` variants, dead import in transport tests.
- Root docs updated: README, CONTEXT, CURRENT_STATUS reflect accurate crate count (13), test count (5,668), file count (838), line count (257K).
- 5,668 tests passing, 0 failures, 0 new warnings.

### Summary (Aug 6, 2026 — Wave 156z: Orphan Crate Excise + Debt Cleanup)

- **`squirrel-core` crate removed**: Fully orphaned 13,907-line crate with 0 reverse dependencies. Contains Songbird mesh/federation/swarm/service-discovery code absorbed into squirrel during early development. Archived for upstream Songbird primal.
- **`squirrel-sdk` crate removed**: Fully orphaned 11,912-line WASM plugin SDK with 0 reverse dependencies. Plugin authoring belongs to ToadStool compute platform. Archived for upstream ToadStool.
- **Timeout consolidation**: 12 production timeout/duration literals replaced with `universal-constants` (monitoring intervals, RPC timeouts, security fallback, shutdown estimate, transport connect, learning engine). 5 new constants added.
- **DignityViolation → thiserror**: Manual `impl Display` + `impl Error` replaced with `#[derive(thiserror::Error)]`.
- **Test file split**: `jsonrpc_server_unit_tests.rs` (1,293 lines) split into 3 focused files: core (759L), transport (280L), security (254L).
- **Lint hygiene**: Missing `reason` added to `#[expect]` in cli/mcp/tests.rs. Dead `with-plugins` feature gate removed from squirrel-context.
- Workspace reduced to **13 crates** (was 15).
- **Net ~-26,000 lines**, 0 errors, 0 warnings, 5,753 tests passing.

### Summary (Aug 6, 2026 — Wave 156y: squirrel-plugins Crate Excise)

- **`squirrel-plugins` crate removed**: Fully orphaned 15,573-line crate with 0 reverse dependencies, never compiled into the production binary. Plugin hosting (sandbox, marketplace, dynamic loading, web dashboard, distribution) belongs to ToadStool, not Squirrel. Context plugin functionality already lives in `squirrel-interfaces` and `squirrel-context`.
- Workspace member and dependency alias removed from root `Cargo.toml`.
- Crate archived to tarball for ToadStool future use.
- **Net -14,246 lines** of Rust + 291 lines of docs across 65 files.
- 0 errors, 0 warnings, 6,104 tests passing (189 self-tests removed with crate).

### Summary (Aug 6, 2026 — Wave 156x: Plugin Dead Code Elimination)

- **PluginV2 deleted**: Entire `plugin_v2.rs` removed — `PluginV2` trait, `WebPluginExtV2`, `PluginWrapper<T>`, `PluginCallbacks`, `ExamplePluginV2`. Zero production adoption; intermediate experiment superseded by `interfaces::Plugin`.
- **5 dead extension scaffolds deleted**: `ToolPlugin`, `AppPlugin`, `MonitoringPlugin`, `TestUtilsPlugin` (0 implementors each), plus `WebPluginExt` naming collision resolved.
- **`ZeroCopyPlugin` trait deleted**: 0 implementors; optimizer/registry types kept, trait surface removed.
- **Dead interfaces scaffolds deleted**: `PluginRegistry` and `PluginFactory` traits in `squirrel-interfaces` (0 implementors each).
- **Net -677 lines** across 13 files.
- 0 errors, 0 warnings, 6,293 tests passing.

### Summary (Aug 6, 2026 — Wave 156w: Config Excise + PrimalType Fossil + Bincode Cleanup)

- **External `config` 0.14 crate excised**: Replaced with hand-rolled TOML/YAML/env loader in `universal-patterns`. Removed `config`, `encoding_rs`, `yaml-rust2`, `ron`, `json5`, `rust-ini` from dependency tree (-234 lockfile lines). `async-trait` no longer pulled via `config` (only remains as transitive dev-dep from `wasm-bindgen-test`).
- **Deprecated `PrimalType` fossil deleted**: Removed deprecated enum from `ecosystem-api` (7 variants, impl block, 5 tests). Migrated 3 struct fields (`EcosystemServiceRegistration`, `ServiceInfo`, `ServiceQuery`) to `String`. Zero production callers — fossil from pre-capability-based era.
- **bincode cleaned up**: Direct `bincode` dependency moved to dev-only; production gets it transitively via `tokio-serde` codec. Documented tarpc upstream constraint (bincode 2.x blocked by tokio-serde 0.8/0.9). RUSTSEC-2025-0141 tracked.
- 0 errors, 0 warnings, 6,294 tests passing.

### Summary (Aug 6, 2026 — Wave 156v: Deduplication + thiserror + Default Derives)

- **ModelRegistry deduplicated**: `config/model_registry.rs` (760L) → 11-line re-export shim; canonical implementation in `common/capability/registry.rs`. ~749 net lines removed.
- **CapabilityDomain/Identifier unified**: Duplicate definitions consolidated — canonical in `ecosystem-api`, `main` re-exports. Arc<str> interning + transparent serde preserved.
- **4 more error types migrated to thiserror**: `JsonRpcError`, `RpcError`, `WireFormatError`, CLI `PluginError` — 42 lines of manual Display/Error impls removed.
- **14 manual Default impls → `#[derive(Default)]`**: Config/metrics/stats structs across 7 crates — 161 net lines removed.
- 0 errors, 0 warnings, 6,298 tests passing.

### Summary (Aug 6, 2026 — Wave 156u: Legacy Pattern Modernization + Error Consolidation)

- **PrimalError consolidated**: Eliminated 5 duplicate variants (`ConfigurationError`, `ConfigError`, `NetworkError`, `NotFoundError`, `SerializationError`) — ~85 call sites across 25 files migrated to canonical variants.
- **6 error types migrated to thiserror**: `CoreError`, `RuleError`, `ValidationError`, `ResilienceError`, `ErrorHandlerError`, `ClientError` — removed ~82 lines of hand-rolled Display/Error impls.
- **26 `Pin<Box<dyn Future>>` eliminated**: `UniversalServiceRegistry` (14) and `PluginStateManager` (12) converted to native async fn / `impl Future + Send` — neither was used as `dyn Trait`.
- **`async-recursion` dependency removed**: `list_rule_files` was iterative (stack-based loop), not recursive.
- 0 errors, 0 warnings, 6,302 tests passing.

### Summary (Aug 6, 2026 — Wave 156t: Timeout Consolidation + De-Async + Smart Refactoring)

- **157 functions de-asynced**: Removed unnecessary `async` from functions with no `.await` — session (7), metrics collector (19), biomeos_integration (90), discovery/rpc/providers (41). Callers updated across 35+ files.
- **Timeout literals consolidated**: 8 production timeout sites wired through `universal_constants::timeouts` constants. 3 new constants added (`DEFAULT_PROBE_TIMEOUT_MS`, `DEFAULT_DISCOVERY_QUERY_TIMEOUT`, `DEFAULT_SOCKET_REGISTRY_CACHE_TTL`).
- **Capability config aligned**: `DiscoveryConfig::default()` now derives capabilities from `niche::CAPABILITIES` instead of stale hardcoded strings. Test added for drift detection.
- **learning/engine.rs refactored** (773→504L): Extracted `NeuralNetwork` MLP into `neural_network.rs` (114L) and RL domain types into `types.rs` (171L).
- **doctor.rs refactored** (765→directory module): Extracted 6 health checks into `doctor/checks.rs`, tests into `doctor/doctor_tests.rs`.
- **5 stale lint suppressions removed** from `squirrel-context` (`cast_precision_loss`, `format_push_string`, `too_many_lines`, `default_trait_access`, `significant_drop_in_scrutinee`).
- 0 errors, 6,302 tests passing.

### Summary (Aug 6, 2026 — Wave 156s: Fossil Cleanup + Dependency Pruning + E2 Prep)

- **EcosystemPrimalType fossil deleted**: Deprecated enum + 6 impl blocks + 16 test functions removed from `types.rs`. Zero production callers — tests-only fossil from capability migration.
- **ecosystem-api orphan pruned**: Removed unused `ecosystem-api` dependency from 3 consumer crates (`main`, `core/core`, `universal-patterns`) — crate compiled but never imported.
- **Main crate `#![expect(deprecated)]` blanket removed**: Unfulfilled after fossil deletion.
- **systemd service polished**: Added `ai.sock` symlink cleanup, `LimitNOFILE=4096`, documented all socket paths for E2 ironGate deploy.
- 0 errors, 6,302 tests passing.

### Summary (Aug 6, 2026 — Wave 156r: PluginMetadata Migration + Deprecated Enum Deletion + Lint Cleanup)

- **PluginMetadata migration**: Completed full migration of `crates/core/plugins` from deprecated `plugin::PluginMetadata` (Uuid id, Vec<Uuid> dependencies) to canonical `squirrel_interfaces::plugins::PluginMetadata` (String id, Vec<String> dependencies). 28 files migrated, deprecated struct deleted, all HashMap/DashMap keys converted from Uuid to String, Plugin trait `id()` returns `&str`.
- **AIError enum deleted**: Removed 345-line deprecated `AIError` enum from `crates/tools/ai-tools/src/error.rs` (zero production callers, bridge + tests only). Module now just re-exports `universal_error::tools::AIToolsError`.
- **EcosystemPrimalType de-exported**: Stopped re-exporting deprecated `EcosystemPrimalType` from `ecosystem/mod.rs` public API. Test imports updated to use `ecosystem::types::EcosystemPrimalType`.
- **3 crate-level `#![expect(deprecated)]` blankets eliminated**: ai-tools blanket removed (no deprecated items), SDK blanket removed and replaced with targeted per-site suppressors, plugins blanket removed after PluginMetadata migration completed.
- **DNS constant extracted**: `8.8.8.8` hardcoded DNS → `universal_constants::network::DEFAULT_DNS_SERVER`.
- **cfg_attr lint hygiene**: 2 remaining `#[allow]` without reason on `cfg_attr` attributes updated.
- **Error types migrated**: `PluginError::NotFound`, `AlreadyRegistered`, `DependencyCycle` changed from `Uuid` to `String`. `EnhancedPluginDependency.id` migrated to `String`.
- 0 errors, 0 warnings, 6,366 tests passing.

### Summary (Aug 6, 2026 — Wave 156q: Port Constants + Lint Hygiene + Dead Code)

- **Port literals → constants**: 6 inline port numbers across 4 crates (`federation/types.rs`, `auth/lib.rs`, `builder_presets.rs`, `cli/config_types.rs`) wired to `universal_constants::network` named constants. 3 new constants added: `DEFAULT_HTTP_SERVICE_PORT`, `DEFAULT_ADMIN_PORT`, `DEFAULT_MCP_TCP_PORT`.
- **Lint hygiene**: 5 `#[allow]`/`#[expect]` attributes converted to include `reason = "..."` across `universal-patterns`, `ecosystem-api`, `ai-tools`. 1 unfulfilled `#![allow(deprecated)]` removed from `discovery.rs` (no deprecated items in module).
- **Dead code eliminated**: `infer_primal_type_from_capability()` removed (defined + re-exported, zero callers). Re-export cleaned from `ecosystem/mod.rs`.
- 0 errors, 0 warnings, 6,371 tests passing.

### Summary (Aug 6, 2026 — Wave 156p: PluginError → SDKError Migration)

- **SDK error system migration**: Completed full migration of `crates/sdk` from deprecated `PluginError` (44-variant flat enum, ~580 refs) to `universal_error::sdk::SDKError` hierarchical error system.
- **Phase 1 — Alias flip**: `Error`/`Result`/`PluginResult` aliases in `mod.rs` now point to `SDKError`. `Plugin` trait in `lib.rs` updated from `Result<_, PluginError>` to `Result<_, SDKError>`.
- **Phase 2 — Consumer migration**: Migrated all 15 consumer files (`config.rs`, `operations.rs`, `manager.rs`, `plugin_config.rs`, `utils.rs`, `events.rs`, `connection.rs`, `http.rs`, `fs.rs`, `commands.rs`, `http_types.rs`, `context.rs`, `message.rs`). Every `PluginError::*` construction replaced with corresponding `SDKError` hierarchy construction.
- **Phase 3 — From impls**: Common `From` impls (`io::Error`, `serde_json::Error`, `ParseIntError`, `ParseFloatError`, `Utf8Error`, `mpsc` errors, etc.) moved to `universal-error/src/sdk.rs` (orphan-rule compliant). `From<PluginError> for SDKError` bridge retained for transitional compatibility.
- **Phase 4 — Dead infrastructure deleted**: Removed `severity.rs` (12KB), `severity_tests.rs` (17KB), `context.rs` (13KB), `macros.rs` (8KB) — 50KB of dead code with zero external consumers.
- **Phase 5 — Fossil quarantine**: `PluginError` enum in `core.rs` slimmed from 420→100 lines, marked `pub(crate)`, kept only for serde backward compat.
- **6,077 tests passing**, zero warnings across workspace.

### Summary (Aug 6, 2026 — Wave 156o: Pre-sized Collections + String Builder + API Ergonomics)

- **`with_capacity` in hot paths**: 7 sites where collection size is known upfront — `TaskManager::find_assignable_tasks`, `HealthMonitor::get_health_summary`, `BatchProcessor::process` chunk, `UniversalPrimalEcosystem::discover`, `MonitoringService::get_status`, neural policy initialization. Eliminates reallocations in request/discovery/batch processing paths.
- **`vec![]` for known-size init**: `storage_client::get_config_based_storage_recommendations` replaced `Vec::new()` + 3×`push` with `vec![...]`.
- **`rule_to_mdc` String builder**: Replaced 8 `push_str(&format!(...))` allocations with `write!(output, ...)` + `String::with_capacity(512)` — eliminates intermediate `String` allocations during rule serialization.
- **`impl Into<String>` API ergonomics (batch 2)**: 10 more constructor/builder params evolved across `SecurityContext` (4 params), `EcosystemConfig` (4 params), `Event` (3 params), `PluginContext` (3 params). Total: 24 params evolved to `impl Into<String>` across Waves 156n–o.
- **6,455 tests passing**, zero warnings across workspace.

### Summary (Aug 6, 2026 — Wave 156n: Allocation Hygiene + API Ergonomics)

- **`&String` → `&str` parameter evolution**: 2 `Option<&String>` params in `dignity.rs` (`lacks_human_oversight`, `lacks_explainability`) evolved to `Option<&str>`. Call sites migrated from `.as_ref()` to `.as_deref()`.
- **Redundant Copy clones eliminated**: 6 `.clone()` calls on types that now implement `Copy` (`ServiceHealthStatus`, `HealthState`, `HealthStatus`, `SessionState`) removed across 4 production files. `monitoring::HealthState` also given `Copy` derive.
- **15 allocation-free comparisons**: Replaced `vec.contains(&x.to_string())` with `vec.iter().any(|e| e == x)` across 15 production sites in 11 files (auth/types, routing/context, sync, discovery, access_control, plugins, security/context, security/traits, task/manager). Eliminates heap allocation per comparison.
- **`ServiceDefinition`/`ServiceQuery` API ergonomics**: Evolved 11 constructor/builder params from `String` to `impl Into<String>` in `service_discovery/types.rs` (`new`, `with_capability`, `with_metadata`, `with_health_check`, `with_tag`).
- **`has_capability` allocation eliminated**: `ServiceDefinition::has_capability` changed from `contains(&capability.to_string())` to `iter().any(|c| c == capability)`.
- **6,455 tests passing**, zero warnings across workspace.

### Summary (Aug 5, 2026 — Wave 156m: PluginError→SDKError Bridge + 20 More Copy Derives)

- **`From<PluginError> for SDKError` bridge**: Maps all 40+ `PluginError` variants to the hierarchical `SDKError` structure in `crates/sdk/src/infrastructure/error/conversions.rs`. Communication variants → `CommunicationError::MCP`/`Event`/`Command`/`Serialization`, network variants → `ClientError::Connection`/`Http`/`Timeout`, infrastructure variants → `InfrastructureError::Configuration`/`Validation`/`Utility`, remaining → `SDKError::General`. Enables incremental migration of the 670-ref deprecated `PluginError` surface.
- **20 additional enums derive `Copy`**: `MeshLoadBalancingStrategy`, `ScaleEventType`, `LoadBalancingStrategy` (routing), `SelectionMode`, `AgentHealthStatus`, `ServiceHealthStatus`, `SortField`, `SortOrder`, `NodeHealth`, `LearningState`, `IntegrationStatus`, `LearningAlgorithm`, `PartitionRecoveryStrategy`, `PluginType`, `TokenType`, `TrendDirection`, `ThresholdDirection`, `HttpMethod`, `ConnectionState`, `NodeStatus`, `ConsensusNodeState`. Total: 45 enums now derive `Copy` across Waves 156l–m.
- **`persist_session_context` graceful degradation**: (from 156l) Returns `Ok(())` instead of `NotImplemented` error.
- **6,455 tests passing**, zero warnings across workspace.

### Summary (Aug 5, 2026 — Wave 156l: PrimalDependency Migration, Copy Derives, Unwrap Elimination)

- **`ecosystem_api::PrimalDependency.primal_type` migrated to `String`**: Deprecated `PrimalType` enum field replaced with capability-domain `String` (e.g. `"any"`, `"security"`). `ecosystem_api::UniversalPrimalProvider::primal_type()` trait method evolved from `PrimalType` enum return to `&str`. `#[allow(deprecated)]` and `#![allow(deprecated)]` removed from `PrimalDependency` struct and `traits/primal.rs`. Re-export in `types/mod.rs` refined: `PrimalDependency` no longer wrapped in deprecated guard.
- **`persist_session_context` evolved to graceful degradation**: Changed from returning `NotImplemented` error to `Ok(())` with a debug-level log. Session persistence is best-effort when no storage provider is discovered.
- **4 production `unwrap()` eliminated in `TaskManager`**: `assign_task`, `update_progress`, `fail_task`, `cancel_task` no longer do redundant HashMap lookups — they clone directly from the mutable `Arc` reference after `Arc::make_mut`, removing all production `unwrap()` calls.
- **25 enums across 14 files derive `Copy`**: Trait-level types (`SecurityLevel`, `PortStatus`, `HealthState`, `PrincipalType`), core types (`TaskType`, `TaskStatus`, `ServiceStatus`, `EcosystemMode`), API types (`HealthStatus`, `SecurityLevel`), config types (`OrchestrationMode`, `LogLevel`, `LogFormat`, `EncryptionAlgorithm`), security types (`Environment`, `RiskLevel`, `TrustLevel`, `Priority`), and main crate types (`HealthStatus`, `ResponseStatus`, `PrimalType`, `SessionState`). Enables bitwise copies, eliminates heap-clone overhead.
- **Zero `unwrap()` in production code** (all remaining are in test files).
- **6,455 tests passing**, zero warnings across workspace.

### Summary (Aug 5, 2026 — Wave 156k: Lint Hygiene — allow→expect Migration + Dead Attribute Cleanup)

- **15 `#[allow(deprecated)]` → `#[expect(deprecated, reason)]`**: All PrimalType/EcosystemPrimalType shim sites migrated across `ecosystem/types.rs` (8), `ecosystem-api/types/primal.rs` (4), `ecosystem-api/types/mod.rs` (1), `ecosystem-api/types/tests.rs` (1). Two exceptions documented: `PrimalDependency` struct (derive-generated serde code escapes `#[expect]` scope) and `SecurityServiceProvider::initialize` trait method (Rust 1.94 inconsistent dead_code detection between `check` and test compilation).
- **2 `#[allow(clippy::struct_excessive_bools)]` → `#[expect]`**: `LearningSystemConfig` and `LearningIntegrationConfig` in context/learning.
- **1 `#[allow(dead_code)]` straggler resolved**: `SecurityServiceProvider::initialize` — kept as `#[allow]` with documented reason (Rust 1.94 edge case).
- **Deprecated `PrimalDependency.primal_type` warning suppressed**: derive-generated serde code for deprecated `PrimalType` field escaped `#[expect]` scope; `#[allow(deprecated)]` with documented reason.
- **Zero `#[allow]` remaining without documented reason**: All surviving `#[allow]` attributes (2 total) have inline comments explaining the Rust edge case.
- **Zero warnings**, zero test regressions.

### Summary (Aug 5, 2026 — Wave 156j: EcosystemPrimalType → String Migration + Context Quality)

- **`EcosystemPrimalType` enum eliminated from all struct fields**: 9 struct/event fields across 5 files (`EcosystemServiceRegistration`, `DiscoveredService`, `PrimalApiRequest`, `PrimalStatus`, `EcosystemRegistryEvent` variants) migrated from `EcosystemPrimalType` enum to `String` capability-domain values (e.g. `"ai"`, `"security"`). Construction sites in `manager.rs`, `ecosystem_integration.rs`, `optimized_implementations.rs`, and `discovery.rs` now use `crate::niche::DOMAIN` / `primary_capability.to_string()` instead of deprecated enum variants. `PrimalApiRequest::new()` signature changed to `impl Into<String>` for caller flexibility.
- **Deprecated enum retained as fossil**: `EcosystemPrimalType` definition and its `FromStr`/`as_str`/`capability`/`endpoint_env_prefix` methods kept in `types.rs` for backward-compat deserialization and serde roundtrip tests. All production struct consumers are now String-based.
- **`#![expect(deprecated)]` module attributes removed**: `optimized_implementations.rs` and `registry/types.rs` no longer suppress deprecation warnings — they no longer need to, since no deprecated API is used in production paths.
- **`VisualizationAction` derives `Copy`**: Fieldless enum no longer requires heap clone.
- **`cache_visualization` clone reduction**: Eliminated redundant `cache_key.clone()` (was 3 clones, now 2).
- **`count_enabled_components` code smell fixed**: Replaced 7 duplicate if-checks with arithmetic expression: `rl*4 + metrics*2 + rules`.
- **Zero warnings**, zero test regressions, 7,140+ tests passing (`--all-features`).

### Summary (Aug 5, 2026 — Wave 156i: AIError Migration + PrimalType Dedup + Hardcoded Port Elimination)

- **Deprecated `AIError` type alias migrated to `AIToolsError`**: `crate::error::Result<T>` and `crate::error::Error` in `squirrel-ai-tools` now resolve to `universal_error::tools::AIToolsError` instead of the deprecated `AIError` enum. 2 direct `AIError::Network` constructions in `mcp_adapter.rs`, 1 stream type annotation in `mock.rs`, and 4 `Error::X` variant renames (`Runtime` → `Provider`, `RateLimit` → `RateLimitExceeded`) updated. 5 bare `?` operators in `config/core.rs` and `model_registry.rs` that relied on `From<X> for AIError` impls converted to explicit `.map_err()` calls. Deprecated `AIError` enum retained for backward-compat downstream consumers.
- **Config `PrimalType` deduplicated**: `universal_patterns::config::types::PrimalType` (6 variants) removed and replaced with `pub use crate::traits::PrimalType` (8 variants, `#[non_exhaustive]`, `Hash`, `Display`). Config module now uses the canonical traits version — zero duplicate enum definitions within the crate.
- **Hardcoded ports eliminated in `endpoint_resolver.rs`**: Inline literals `8081` (http), `8082` (admin), `9090` (metrics), `8500` (discovery) replaced with `ports::metrics()` for known capabilities and `get_service_port()` fallback for all others — env-overridable, discovery-aware resolution.
- **Dangling `PLUGIN_METADATA_MIGRATION_PLAN.md` references fixed**: Comment in `plugin_v2.rs` and `manager.rs` replaced with inline migration description (Uuid→String key change).
- **Dead doc link removed**: `ENVIRONMENT_GUIDE.md` reference to nonexistent `ADR-008` deleted.
- **sporePrint validation-summary updated**: Waves 156e–156h entries added.
- **Consolidated handoff created**: `SQUIRREL_STATUS_WAVE156h.md` covers Waves 156f–h.
- **Zero warnings**, zero test regressions, 7,140+ tests passing (`--all-features`).

### Summary (Aug 5, 2026 — Wave 156h: Clone-to-Arc Evolution + Copy Derives + Debris Cleanup)

- **TaskManager evolved to `Arc<Task>` storage**: 12 of 16 `.clone()` calls eliminated via `Arc::make_mut` (copy-on-write) mutations. All public API methods now return `Arc<Task>` instead of `Task`, giving callers zero-copy shared access. `assign_task` double-clone pattern (read snapshot + write clone + re-insert + re-fetch clone) collapsed to single `Arc::make_mut` call. Bulk list APIs (`get_agent_tasks`, `list_tasks`, `find_assignable_tasks`) return `Vec<Arc<Task>>` — no more O(n) deep clones.
- **SyncManager broadcast evolved to `Arc<SyncEvent>`**: Events are wrapped in `Arc` once at emission, then fan out to N subscribers via cheap `Arc::clone` instead of N deep clones. Eliminates per-subscriber heap allocation for large events (`ConflictInfo`, `PartitionInfo`, `ContextState`).
- **`Copy` derived on small enums**: `SyncStatus` and `ConflictResolutionStrategy` — both have zero heap data. Eliminates `.clone()` overhead in `get_status()`, `get_statistics()`, and conflict resolution paths.
- **`ResourceValidationRule` dead_code warning fixed**: Fields `max_memory_mb` and `max_threads` gated with `#[cfg_attr(not(feature = "system-metrics"), expect(dead_code, ...))]` — they are only read when the `system-metrics` feature is enabled.
- **Orphaned test file deleted**: `sync_manager_tests.rs` (548 lines) — never included in module tree, used nonexistent `SyncEvent::Started`/`Completed`/`Failed` variants. Dead since enum was refactored.
- **Zero warnings**, zero test regressions.

### Summary (Aug 5, 2026 — Wave 156g: RegistryType Elimination + Discovery Modernization)

- **Deprecated `RegistryType` enum deleted**: 6-variant enum replaced with `registry_backend: String` field on `RegistryDiscovery`. Only `"biomeos"` had a working implementation (socket-registry.json); all others already returned `RemoteRegistryUnavailable`. API now accepts `impl Into<String>` for both backend and endpoint.
- **3 module-level `#![expect(deprecated)]` removed**: `registry.rs`, `runtime_engine.rs`, `self_knowledge.rs` no longer need deprecation suppression — the deprecated items they consumed are gone.
- **Duplicate env-var-to-enum match blocks eliminated**: `runtime_engine.rs` and `self_knowledge.rs` (×2) each had 5-arm match statements converting `SERVICE_REGISTRY_TYPE` env var to `RegistryType` variants — now pass the env var string directly to `RegistryDiscovery::new()`.
- **Discovery hint updated**: Error message references `RegistryDiscovery::socket_registry()` instead of deleted `RegistryType::Biomeos`.
- **Zero warnings**, zero test regressions, 7,238 tests passing (`--all-features`).

### Summary (Aug 5, 2026 — Wave 156f: Deep Scaffolding Audit + Dead Code Elimination)

- **Dead type deleted**: `ClientRequestCounter` (rate limiter) — superseded by `RateLimitBucket`, zero production consumers. Deleted struct, `Default` impl, re-export, and test.
- **Dead struct deleted**: `ConnectionMetadata` + `metadata` field (universal_adapter_v2) — zero readers anywhere in workspace.
- **Dead field deleted**: `ProviderScore.meets_requirements` (constraint router) — always `true`, never read; redundant with pre-filter logic.
- **Write-only fields evolved**: 14 struct fields across rate limiter (`SecurityViolation`, `ClientInfo`, `AdaptiveRateLimitState`), security hardening (`AuthAttempt`, `AccountLockout`), federation (`FederationLoadBalancer`), BTSP client (`ServerHello`, `HandshakeError`), transport frames (`FrameTransport`, `FramedStream`), and viz cache (`CachedVisualization`) evolved from `#[expect(dead_code)]` to `_` prefix convention.
- **Stale `#[expect(dead_code)]` removed from live code**: `CachedVisualization` and `WebPluginExt` trait had suppressed warnings for items that are actually used — removed stale attributes.
- **`ViolationType` test-only variants**: `SuspiciousActivity`, `RepeatedViolations`, `MaliciousRequest` gated behind `#[cfg(test)]` — only `RateLimitExceeded` constructed in production.
- **Dead constructor deleted**: `FilePluginDiscovery::new()` — zero callers.
- **Stale module doc fixed**: `collector.rs` removed reference to nonexistent `#[expect(dead_code)]` annotations.
- **Zero warnings**, zero test regressions, 7,240 tests passing (`--all-features`).

### Summary (Aug 5, 2026 — Wave 156e: Deployment + Safety + Dead Code Elimination)

- **systemd service unit created**: `infra/squirrel.service` for ironGate deployment — user-mode service with socket directory pre-creation, hardening (NoNewPrivileges, ProtectSystem=strict), and graceful socket cleanup. Unblocks E2 (agent panel on ironGate via petal-bridge).
- **RPC entry point signatures evolved**: `JsonRpcServer::new()` and `with_ai_router()` accept `impl Into<String>` instead of `String` — eliminates forced `.clone()` at call sites and allows `&str`, `PathBuf`, `Arc<str>` without conversion.
- **SDK WASM safety**: 6 `Reflect::set(...).expect()` calls in `error/conversions.rs` → `let _ = Reflect::set(...)` (infallible on fresh Object). `StringPool::get_or_create` → `entry().or_insert_with()` (eliminates `expect` on invariant).
- **Dead code eliminated**: Federation Phase 2 duplicate message queue (`queue_message` + `process_queued_messages`), unused `ConnectionState` struct, web plugin `transition_to` method — all deleted. 8 reserved-for-future fields evolved from `#[expect(dead_code)]` to `_` prefix convention.
- **Zero warnings**, zero test regressions, 7,241 tests passing (`--all-features`).

### Summary (Aug 4, 2026 — Wave 156d: Sovereignty + Logging Hygiene + Test Isolation)

- **Hardcoded primal names evolved**: Removed all remaining "BearDog"/"Songbird" string literals from production error/status messages across `security_client/client.rs`, `transport/endpoint.rs`, `capability_crypto.rs`. Messages now reference capability-based concepts ("discovered security provider via IPC", "service mesh") instead of naming specific primals.
- **Socket path centralization**: 5 files with inline `/biomeos/` path constructions now use `BIOMEOS_SOCKET_SUBDIR` constant or `get_socket_dir()` from `universal-constants::network`. Eliminated duplicate UID-based path building in `ensure_biomeos_directory()`, `get_xdg_socket_path()`, `endpoint_resolver.rs`, and `capabilities/discovery.rs`.
- **Security client evolved from stubs to capability-aware**: `apply_ai_security_routing()` and `get_ai_security_insights()` now check actual discovered provider count instead of returning static "not implemented" messages. Provider-absent and provider-available states have distinct responses.
- **Test isolation fix**: `monitoring_service_provider_trait_methods` intermittent failure fixed — test now unsets `XDG_RUNTIME_DIR`/`MONITORING_SOCKET`/`BIOMEOS_SOCKET_DIR` to prevent IPC discovery race with concurrent tests that create temp socket dirs.
- **`#[cfg(test)] pub` field removed from production struct**: `ModelRegistry.models` field is now always private; test-only `models()` accessor behind `#[cfg(test)]`.
- **Emoji removed from 260 log macros across 33 production files**: `info!`/`warn!`/`error!`/`debug!` messages cleaned for grep-ability and idiomatic Rust tracing.
- **Zero warnings**, zero test regressions, 7,142 tests passing (`--all-features`).

### Summary (Aug 4, 2026 — Wave 156c: Deprecated Surface Cleanup — 40 → 13 deprecated items)

- **Beardog → SecurityProvider migration COMPLETE**: Removed all 20+ deprecated type aliases, module re-exports, builder methods, and factory functions related to the Beardog → SecurityProvider rename. 15 files touched. `BeardogSecurityCoordinator`, `BearDogClient`, `BearDogClientConfig`, `BearDogJwtConfig`, `BearDogJwtService`, `BeardogSecurityProvider`, `BeardogIntegration`, `BEARDOG_SECURITY_SERVICE_ID`, `AUTH_METHOD_SERDE_BEARDOG*`, `beardog_endpoint()`, `beardog_auth()`, `beardog_endpoint_optional()`, `create_beardog_client()` — all removed. Tests migrated to use canonical `SecurityCoordinator`, `SecurityProviderClient` names. Legacy wire-ID matching inlined as private constant.
- **Deprecated port constants removed**: `DEFAULT_BIND_ADDRESS`, `DEFAULT_WEBSOCKET_PORT`, `DEFAULT_HTTP_PORT`, `DEFAULT_ADMIN_PORT`, `DEFAULT_METRICS_PORT`, `DEFAULT_SONGBIRD_PORT`, `BIOMEOS_SOCKET_FALLBACK_DIR` — all had zero consumers. Removed 7 dead constants and their tests. `get_port_from_env()` evolved to `port_from_env()` (un-deprecated; legitimate self-knowledge utility, distinct from `get_service_port()` which is for other primals).
- **Config/SDK deprecated aliases removed**: `DefaultConfigManager`, `Config` aliases in `squirrel-mcp-config`, `HttpMethod::parse_method()` in SDK (migrated test to `FromStr`).
- **Dead code removed**: `discover_services_by_primal_types()` (zero callers), unused `EcosystemPrimalType` import.
- **Remaining deprecated surface (post-156j update)**: `EcosystemPrimalType` enum definition retained as fossil (8 files, ~235 refs — tests + serde compat only; zero production struct consumers after 156j). `PluginError` in SDK (600+ refs). `AIError` migrated to `AIToolsError` in 156i. `PrimalType` config dedup completed in 156i.
- **Zero warnings**, zero test regressions, full workspace clean build.

### Summary (Aug 3, 2026 — Wave 156b: Test Performance — 400s → 16s)

- **Root cause: live socket discovery in unit tests**: Tests calling `discover_services`/`discover_capability`/`discover_all_capabilities` triggered real Unix socket probes with 10-second-per-capability timeouts. 40 consumed capabilities × 10s = **400 seconds of wall-clock blocking with <1s CPU**. Same pattern in security monitoring (30s) and health checker (15s).
- **ecosystem::registry::discovery**: Replaced 5 live-I/O tests with direct registry manipulation via `perform_service_discovery` (promoted to `pub(crate)`). Tests verify registry read/write contract, not network I/O. `discover_services_all_required_capabilities` (the single worst offender at 400s) eliminated.
- **ecosystem::registry::discovery_error_tests**: Added `populate_registry()` helper. Removed all 10 `DiscoveryOps::discover_services` calls that probed live sockets. Tests now use instant `perform_service_discovery` to populate, then assert on registry contents.
- **security::monitoring::defense_client**: Added `DefenseClient::without_discovery()` with `skip_discovery` flag — returns `ResourceNotFound` immediately in tests instead of probing 3 defense capabilities × 10s.
- **security::health**: Added `UniversalSecurityHealthChecker::without_discovery()` — skips `check_discovered_endpoints` (which called `discover_all_capabilities`) in test context.
- **security::monitoring**: Added `SecurityMonitoringSystem::new_without_discovery()` — injects discovery-free `DefenseClient` via `with_defense_client()` factory pattern.
- **Dignity enforcement race condition fixed**: `generate_text_with_dignity_sensitive_prompt_still_routes_when_provider_ok` intermittently failed due to parallel tests setting `SQUIRREL_DIGNITY_ENFORCEMENT=enforce` via `temp_env::with_var`. Fixed with `#[serial_test::serial(dignity_enforcement)]` on all 6 dignity env-mutating tests.
- **Results**: squirrel lib tests 400s → 16s (25× speedup); security tests 45s → 0.26s; full workspace 8+ min → ~80s.
- **4,613 tests passing** (`--all-features`), 0 failures, 5 ignored, Clippy clean, fmt clean.

### Summary (Aug 3, 2026 — Wave 156a: PrimalType Deprecation + Test Consolidation)

- **`PrimalType` eliminated from `squirrel-core`**: Migrated all 7 deprecated `PrimalType` usages in `routing/config.rs` and `types/mesh.rs` to capability-domain `String` types. `RoutingCondition::PrimalType` → `CapabilityDomain`, `RoutingAction::UsePrimal` → `UseCapabilityDomain`, `ScalingAction::RequestPrimalAssistance` → `RequestCapabilityAssistance`, `CrossPrimalRoute.source_primal/target_primal` → `source_domain/target_domain`, `PrimalEndpoint.primal_type` → `capability_domain`, `TaskRequirements.preferred_primals` → `preferred_domains`. Zero compiler warnings across workspace.
- **Stale `allow(dead_code)` removed**: `jsonrpc_server.rs` `socket_path` field was incorrectly marked dead — it is used in production at socket bind. Removed spurious lint suppression.
- **Integration test consolidation**: 34 separate integration test files (each compiled as an independent ~130MB binary, 34 link cycles) consolidated into a single `tests/main.rs` binary via `#[path]` module tree. Files moved to `tests/integration/` subdirectory. Build artifacts reduced from **9.5 GB to 4.1 GB** (57%). Incremental test compilation drops from ~5 min to ~15 sec. 7,243 tests preserved, zero test regressions.
- **`chaos_testing.rs` shim deleted**: Was a 52-line file that only did `mod chaos;`. The chaos module is now loaded directly from `main.rs`.
- **7,243 tests passing** (`--all-features`), Clippy clean, fmt clean, zero warnings.

### Summary (Aug 3, 2026 — Wave 155p: G18 Signal Graph Dispatch + Niche Completeness)

- **`signal.dispatch` wired**: Implemented end-to-end signal dispatch through biomeOS signal graphs. Four-strategy resolution cascade: (1) local JSON-RPC methods, (2) registered providers (`provider.register`'d springs), (3) spring tools (`mcp.tools.list` discovery), (4) capability-based socket discovery. `Box::pin` breaks async recursion cycle.
- **`signal.plan` + `signal.dispatch` registered**: Added both methods to `CAPABILITIES`, `COST_ESTIMATES`, `SEMANTIC_MAPPINGS`, `operation_dependencies()`, `cost_estimates_json()`, `semantic_mappings_json()`, `capability_registry.toml`, and niche dispatch table. Full G18 signal-graph pipeline: plan → dispatch → route → execute.
- **Niche completeness sweep**: Added 12 previously missing capabilities to `niche::CAPABILITIES` (`inference.register_provider`, `inference.unregister_provider`, `capabilities.announce`, `primal.announce`, `health`, `provider.register`, `provider.list`, `provider.deregister`, `btsp.negotiate`, `ipc.register`). Added `CAPABILITY_GROUP_DESCRIPTIONS` constant (19 domain descriptions).
- **`cost_estimates_json()` refactored**: Replaced 40-entry `serde_json::json!` macro (hit recursion limit) with programmatic builder derived from `COST_ESTIMATES` constant — single source of truth, no duplication.
- **Pre-existing debt fixed**: `REQUIRED_CAPABILITIES` → `CONSUMED_CAPABILITIES` rename in discovery test, `capability_registry.toml` path fix (`include_str!`), TOML type inference annotations, bare `"health"` method exclusion from domain.method format validation.
- **Provenance methods promoted**: `find_provider_socket`, `forward_jsonrpc`, `discover_capability_socket` promoted from private to `pub(crate)` for cross-handler reuse (signal dispatch shares the provenance proxy's resolution pipeline).
- **7 new signal.dispatch tests**: Missing params, missing signal field, local method resolution (system.ping, health.check), unknown signal error, dispatch-table routing, response shape validation.
- **6,986 tests passing** (`--all-features`), Clippy clean (non-deprecated), fmt clean.

### Summary (July 30, 2026 — Wave 155n: Hardcode Evolution + Lockfile Purge)

- **Magic number evolution**: Extracted hardcoded `86400`, `3600`, `300`, `100*1024*1024` from `storage_client`, `universal_primal_ecosystem`, and `compute_adapter` into `universal_constants::timeouts` named constants (`WARM_DATA_LIFETIME`, `HOT_DATA_LIFETIME`, `DEFAULT_STORAGE_OPERATION_TIMEOUT`, `MAX_SINGLE_UPLOAD_BYTES`, `DEFAULT_CAPABILITY_DISCOVERY_TTL_SECS`).
- **Deprecated constant migration**: Last caller of deprecated `DEFAULT_BIND_ADDRESS` evolved to `get_bind_address()`. Doc example updated to use `get_service_port()`.
- **Lockfile hygiene**: Regenerated `Cargo.lock` — purged stale entries. Confirmed `tungstenite`/`tokio-tungstenite` are transitive via `axum` (feature-gated, expected).
- **Dependency audit**: `lazy_static` confirmed purely transitive (already migrated in-crate). `ring`/`openssl`/`reqwest` confirmed absent. `deny.toml` enforces C-ban.
- **7,138 tests passing** (`--all-features`), 0 failures, Clippy clean (non-deprecated), fmt clean.

### Summary (July 30, 2026 — Wave 155m: Clippy Deep Debt Sweep)

- **Clippy zero-warning baseline**: 150+ Clippy warnings fixed (auto-fix for format string inlining, cast-from, mul_add, map_or; manual fixes for dead code fields, let-else conversions, match arm consolidation, case-sensitive extension comparisons, pass-by-value, significant-Drop temporaries). Only expected `deprecated` PrimalType warnings remain (migration-period backward compatibility).
- **Dead code elimination**: Deleted `cleanup_if_needed` dead method from `CommandHistory`. Stripped unused struct fields from `LoggingHook`, `MetricsHook` (now unit structs), `HookContext`, `ValidationHook`, `PreExecutionHook`, `PostExecutionHook`, `CommandValidator`, `ValidationContext`, `MonitoringServiceProvider`, `BenchmarkSuite`. Prefix-marked Phase 2 placeholder fields.
- **Idiomatic Rust evolution**: Converted `match ... Some/None` patterns to `let...else` in `RuleRepository`. Extracted significant-Drop temporaries in `DefenseClient::resolve_provider`. Consolidated duplicate `Ok(())`/`Err(...)` branches in `ContextTracker`. Added `#[must_use]` to `RuleBuilder` struct. Fixed underscore-prefixed binding that was actually used in `OrchestrationAdapter`.
- **Config struct refinement**: Added `#[allow(clippy::struct_excessive_bools)]` to `LearningIntegrationConfig` and `LearningSystemConfig` (config structs with legitimately many boolean flags).
- **7,138 tests passing** (`--all-features`), 0 failures, Clippy clean (non-deprecated), fmt clean.

### Summary (July 28, 2026 — Wave 155g: Deep Debt Evolution + Capability Purification)

- **Capability-based naming purification**: All `beardog`/`BearDog` references in production code evolved to `security_provider`/`SecurityProvider` capability stems. `BEARDOG_ENDPOINT` → `SECURITY_ENDPOINT` (with env fallback chain). `mod beardog` → `mod security_provider`. `beardog_endpoint()` → `security_provider_endpoint()` (deprecated aliases preserved).
- **Local crypto overstep elimination**: Removed local password hashing (blake3), local XOR encryption, and local rand key generation from production code. These belonged to the security capability provider — squirrel now delegates or returns clear errors.
- **Adapter IPC wiring**: `UniversalComputeAdapter`, `StorageAdapter`, `SecurityAdapter`, `OrchestrationAdapter` now resolve capability provider sockets via `ipc_client` and forward JSON-RPC operations instead of returning `NotImplemented` stubs.
- **Anomaly detection delegation**: Removed fake anomaly detection results from `optimized_implementations.rs` and `ai_intelligence.rs`. `AnomalyDetection` is now a delegation wrapper forwarding to `defense.*` capability via IPC.
- **`EcosystemPrimalType` / `PrimalType` deprecated**: Enum-based primal identity replaced by string-based `CapabilityIdentifier` for runtime discovery.
- **Security monitoring delegation**: `SecurityMonitor` local threat logic removed; `detect_anomaly` and `classify_threat` now delegate to `defense.*` capability provider.
- **Dependency cleanup**: `wiremock` removed from `universal-patterns` dev-deps (unused). `tempfile` moved to `[dev-dependencies]` in `commands` and `ai-tools`. `strum` added for `Display` derives replacing manual impls.
- **Lint refinement**: Stale `#[expect]` suppressions cleaned in `context/lib.rs` and `security/monitoring/types.rs`. Precise `#![expect]` block restored for context crate.
- **Format drift**: 5 files re-formatted (`cargo fmt`).
- **Test evolution**: 14 tests updated from `NotImplemented` → `OperationFailed` assertions to match new adapter delegation behavior. Nuclear signal test expectation updated.
- **763 tests passing** (`--workspace --lib --tests`). 0 failed. Clippy clean. `cargo fmt --check` clean.

### Summary (July 26, 2026 — Wave 152a: Deep Debt Sweep + SDK Alignment)

- **Plugin dead code elimination**: Deleted 5 unused `PLUGIN_TYPE_*` string constants (never consumed), `ExampleData` struct, and 2 dead example handlers (`handle_get_example_details`, `handle_activate_example`) from `web/example.rs` — 8 `#[expect(dead_code)]` attrs removed.
- **Error scaffolding cleanup**: Deleted 3 empty `const fn` recovery stubs (`recover_connection`, `recover_state`, `recover_protocol`) from `error/context.rs` — 3 `#[expect(dead_code)]` attrs removed.
- **SDK workspace dep alignment**: Aligned 9 SDK dependencies (`serde`, `serde_json`, `thiserror`, `futures`, `tokio`, `tracing`, `uuid`, `chrono`, `semver`) from pinned versions to `workspace = true` — prevents version drift.
- **Clippy evolution**: Fixed `map_or` → `is_some_and` in `platform_secret_store.rs`, redundant closures in 2 test files, stale `#[expect(unused_imports)]` → `#[cfg_attr(not(test), allow(unused_imports))]` in `integration.rs`.
- **Test robustness**: Fixed pre-existing race condition in `test_timeout_config_default` — concurrent `temp_env` env-var mutation from parallel tests caused intermittent failure; now guarded with `temp_env::with_vars`.
- **Audit findings**: All hardcoded hosts/ports already evolved to `universal-constants` (remaining in test assertions only); all mocks already `#[cfg(test)]` gated; no `unsafe` blocks; no TODO/FIXME markers; `network.rs` (777L) well-structured, no split needed.

### Summary (July 26, 2026 — Wave 151b: BTSP Client Handshake for bearDog Strict Mode)

- **BTSP client-side handshake**: New `btsp_client` module implements the 4-step BTSP `ClientHello` handshake for authenticating to bearDog in strict mode. Uses HMAC-SHA256 with FAMILY_SEED, ephemeral key exchange, and cipher negotiation. Reference: songBird's `btsp_client.rs`.
- **SecurityProvider IPC wired**: `SecurityProviderSecretStore.rpc_call` now performs `maybe_client_handshake` before sending JSON-RPC — seamless BTSP when strict mode is active, graceful fallback to plain JSON-RPC when not.
- **Env-tiered family seed resolution**: `FAMILY_SEED` → `BEARDOG_FAMILY_SEED` → `BIOMEOS_FAMILY_SEED`.
- **Strict mode detection**: `btsp_strict_mode_expected()` checks `BEARDOG_UDS_REQUIRE_BTSP=1` or `BTSP_STRICT_MODE=1`.
- **10 new tests**: strict mode detection (3), family seed resolution (3), HMAC computation, wire serialization (2), conditional skip.
- **New workspace deps**: `hmac = "0.12"`, `getrandom = "0.3"` (both already transitive; now direct for BTSP crypto).

### Summary (July 22, 2026 — Wave 150u: CredentialStore Integration via bearDog `secrets.*` JSON-RPC)

- **`SecurityProviderSecretStore`**: New `SecretStore` implementation that connects to bearDog's `secrets.*` JSON-RPC over IPC (UDS/TCP). Supports `store`, `retrieve`, `list`, `delete`. Tiered endpoint discovery: `SECURITY_ENDPOINT` → `BEARDOG_ENDPOINT` → socket auto-detect. 5s connection/response timeout.
- **`SecretStoreBackend::SecurityProvider` variant**: `CredentialStorage::SecurityProvider` config now wires to the real IPC backend instead of falling through to in-memory. The enum dispatch handles all four `SecretStore` methods.
- **AI key resolution via `secrets.retrieve`**: New `api_key_resolver` module provides `resolve_api_key()`, `is_api_key_available()`, and `filter_providers_with_keys()`. HTTP provider discovery (`discover_http_providers`) now tries bearDog's credential store before falling back to env vars.
- **`resolve_secret_or_env` convenience**: Generic helper tries the store first, falls back to `std::env::var`. Recommended pattern for all secret consumption.
- **Graceful degradation**: When bearDog is not running, all operations fail gracefully — existing env-var setups continue working unchanged.
- **14 new tests**: 8 in `security_provider_secret_store` (endpoint parsing, discovery priority, store/env fallback, none-when-missing), 6 in `api_key_resolver` (name lowercasing, store resolution, env fallback, availability check, filter).
- **7,122 tests passing** (`--all-features`). 0 failed. Clippy clean.

### Summary (July 18, 2026 — Wave 150b: Deep Debt — Dead Code + Hardcode Dedup + Hooks Consolidation)

- **Delete deprecated `core/mcp/src/constants.rs`**: 303 lines of dead, deprecated code (zero consumers). All constants already consolidated in `universal-constants`. Module removed from `lib.rs`. Migration doc comments cleaned up.
- **Consolidate validation hooks**: Three identical `LifecycleHook` implementations (`ArgumentValidationHook`, `EnvironmentValidationHook`, `ResourceValidationHook`) consolidated into single `ValidationLifecycleHook` with named constructors. `hooks.rs` reduced 773→700 lines. Type aliases preserve backward compatibility.
- **Hardcode evolution**: 4 production sites migrated from literal `"127.0.0.1"` / port numbers to `universal_constants::network::*` constants — `config/methods.rs`, `config/mod.rs`, `config/presets.rs`, `sdk/infrastructure/config.rs`. Reserved port list now uses constants.
- **Dead code elimination**: Deleted `ecosystem_types.rs` (51L, 3 dead structs — `ServiceRegistration` duplicated in `service_discovery/memory.rs`). Deleted `NodeInfo` + `JoinRequest` from `federation/types.rs` (22L dead scaffold). Removed `federation_nodes` dead field from `routing/mod.rs`. Prefixed `EcosystemState.service_id` → `_service_id` (stored but never read). Net: 6 `#[expect(dead_code)]` attrs eliminated.
- **7,108 tests passing** (`--all-features`). 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 18, 2026 — Wave 149b: Learning + Visualization Architectural Evolution)

- **Visualization system thinned**: Deleted `web.rs` (77L stub), `interactive.rs` (102L stub), `controllers.rs` (96L stub) — petalTongue's domain. Removed `HtmlRenderer` + `MarkdownRenderer` (JSON-in-`<pre>` is not rendering). Deleted 8 dead chart schema types (`VisualizationSeries`, `InteractiveElement`, `FilterConfig`, `AxisConfig`, `TickConfig`, `LegendConfig`, `TooltipConfig`, `DataPoint`), `theme.rs` (269L), `GridConfig`, and presentation config types (`AnimationConfig`, `ExportConfig`, `QualityConfig`). Deleted orphan test files (`renderers_tests.rs`, `types_tests.rs`). ~1,800 LOC removed, 8 `dead_code` attrs eliminated.
- **Learning system cleanup**: Removed dead `config` fields from `RewardSystem` and `AdaptiveRuleSystem`. Wired `ContextLearningManager.rule_manager` — `set_rule_manager()` now actually stores the reference. Removed dead `update_stats()` and `record_error()` methods from `LearningIntegration`. Deleted `integration_types.rs` (343L, all dead scaffold behind module-level `#![expect(dead_code)]`).
- **Capability naming alignment**: `UI_CAPABILITY = "ui"` → `VISUALIZATION_CAPABILITY = "visualization"`. Deploy graph already uses `"visualization.render"` — now code and deploy graphs agree. Port map supports both `"ui"` and `"visualization"` as aliases for port 3000.
- **Architectural boundary docs**: Visualization `mod.rs`, `VisualizationSystem`, and `VisualizationConfig` now document petalTongue delegation explicitly.
- **7,111 tests passing** (`--all-features`). 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 18, 2026 — Wave 149b: Accept null params + Deep Debt Continuation)

- **P1 fix: Accept `null` params on health endpoint** (`jsonrpc_request_processing.rs`). `"params": null` is now treated as equivalent to omitted params per JSON-RPC 2.0. Previously rejected with `-32602 Invalid params`. Affects all methods, not just health. Normalize: `null` → `None` before dispatch. 2 new tests: `null_params_accepted_on_health`, `null_params_accepted_on_ping`. Demand signal from esotericWebb.
- **btsp `#[expect]` edge case**: `write_encrypted_frame` now uses `#[cfg_attr(not(test), expect(dead_code, ...))]` — function IS used by test clients, so the expectation was unfulfilled under test compilation.
- **cargo fmt**: All formatting drift resolved.
- **Workspace**: 16 crates, 990 files, ~308.2k lines.
- **7,179 tests passing** (`--all-features`). 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 17, 2026 — Wave 145a-r: Deep Debt Sweep — File Splits + Hardcode Evolve + Policy Fix)

- **File splits**: `compute_client/types.rs` (788→482L) — request/response types extracted to `compute_request_types.rs` (320L). `federation/service.rs` (784→449L) — background tasks, scaling, and instance management extracted to `service_scaling.rs` (325L). Both now well under the 800-line threshold. Zero production files >800L.
- **Hardcode evolution**: `admin@localhost` literal → `identity::BOOTSTRAP_ADMIN_EMAIL` constant. `"localhost"` federation fallback → `network::DEFAULT_LOCALHOST`. `/var/run` hardcoded path → `#[cfg(unix)]` gated.
- **Policy compliance**: 2 `#[allow(dead_code)]` violations → `#[expect(reason)]` (btsp encrypted framing, security service trait).
- **Bootstrap identity constants**: `BOOTSTRAP_ADMIN_USER` and `BOOTSTRAP_ADMIN_EMAIL` added to `universal-constants/identity.rs`.
- **Workspace**: 16 crates, 990 files, ~308.2k lines.
- **7,177 tests passing** (`--all-features`). 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 16, 2026 — Wave 145b: Platform SecretStore + Boundary Clarification)

- **`PlatformSecretStore`**: File-based credential cache at OS-appropriate paths (`core/mcp/src/security/platform_secret_store.rs`). Auto-detects: XDG on Linux, AppData on Windows, Application Support on macOS, app-private on Android. `CredentialStorage::Platform` config variant. `SecretStoreBackend::Platform` enum dispatch. `PlatformStoreInfo` metadata. This is a **local cache** for bootstrap/offline use — not a credential authority.
- **Boundary clarification**: `SecurityProvider` is the primary production path — bearDog is the credential authority (HSM, key lifecycle, native OS backends). `Platform` is the offline/bootstrap fallback. Native credential stores (Windows Credential Manager, Android Keystore, macOS Keychain) are **bearDog's domain** — squirrel accesses them via `SecurityProvider` IPC. Doc comments updated per overwatch guidance.
- **Workspace**: 16 crates, 990 files, ~308.3k lines.
- **7,177 tests passing**. 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 16, 2026 — Wave 145a: Deep Debt Sweep — Feature-Gate + Type Extraction + Dead-Code Cleanup)

- **Visualization feature-gated**: `context-visualization` feature added to `squirrel-context`; ~3.1k LOC + 6 `dead_code` attrs excluded from default builds. `context-learning` now depends on `context-visualization` (learning uses visualization types). Mirrors the existing `context-learning` pattern. Faster default CI builds.
- **Threshold files split**: `universal_executor.rs` (794→633L) — executor types extracted to `executor_types.rs` (176L). `routing/agent.rs` (794→479L) — agent types, health config, and stats extracted to `agent_types.rs` (329L). Both now well under the 800-line threshold with headroom for growth.
- **JSON-RPC dead_code cleanup**: 13 `#[expect(dead_code)]` attrs eliminated by removing unread serde fields from deserialization structs (`jsonrpc`, `id`, `data` in JSON-RPC responses; `capabilities`, `dependencies` in plugin manifests). Serde skips unknown fields by default — no wire compatibility change.
- **Workspace**: 16 crates, 989 files, ~308k lines.
- **7,171 tests passing**. 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 16, 2026 — Wave 144a: Phase 2 Transport SHIPPED + SecretStore + Mock Evolution)

- **Phase 2 transport SHIPPED**: `TransportEndpoint`, `TransportStream`, `connect_transport*` extracted from `main/transport.rs` to `universal-patterns/transport/endpoint.rs`. 12 call sites across 6 crates migrated from raw `#[cfg]` blocks. ~564 lines of duplicated platform-gating eliminated. MCP task client: missing connect timeout added, EOF-on-split bug fixed.
- **`SecretStore` trait**: Platform-agnostic credential persistence in `core/mcp/src/security/secret_store.rs`. `InMemorySecretStore` (volatile), `FileSecretStore` (persistent JSON, base64, `0o600` Unix perms), `SecretStoreBackend` enum dispatch via `from_config()`. Wires up dormant `CredentialStorage::File` config. Foundation for Android Keystore + Windows Credential Manager backends.
- **Production mocks evolved**: `auth.rs` password hashing via blake3 (was plaintext comparison). `local.rs` hardcoded `"local-token"` → blake3-derived session-unique token + `trust_level: "local-fallback"` metadata. `crypto.rs` `from_seed()`/`seed()` for deterministic Ed25519 key persistence via `SecretStore`.
- **Deep debt scan**: 0 prod files >800L, 0 unsafe blocks, 0 TODO/FIXME, 0 hardcoded localhost/ports in production.
- **Workspace**: 16 crates, 985 files, ~307.9k lines.
- **7,171 tests passing**. 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 16, 2026 — Wave 142b-debt: Orphan Purge + Hardcoding Evolution)

- **4 orphan crates purged** (-14,535 lines): `adapter-pattern-examples`, `adapter-pattern-tests`, `integration/*` (umbrella + context-adapter + ecosystem), `rule-system`. All had zero external consumers.
- **Hardcoded ports centralized**: Server port literals (9010/9011/9012) → named constants `DEFAULT_SQUIRREL_{SERVER,GRPC,WS}_PORT`. IPC service ID `"nat0"` → `identity::DEFAULT_ECOSYSTEM_IPC_SERVICE`.
- **Security client stubs evolved**: `apply_ai_security_routing` → `Err(NotImplemented)`, `get_ai_security_insights` → honest "not_available" status, `get_config_based_recommendations` → empty until wired.
- **Clone-in-loop fix**: `self_healing/mod.rs` HashMap clone → collect keys then iterate.
- **Workspace**: 16 crates, 983 files, ~307.5k lines.
- **7,160 tests passing**. 0 failed. Clippy clean. Windows cross-compile green.

### Summary (July 16, 2026 — Wave 142b: Phase 2 Transport Abstraction + Deep Debt)

- **Phase 2 transport**: 6 `main/` call sites migrated from raw `#[cfg(unix)]`/`#[cfg(not(unix))]` blocks to `TransportEndpoint` + `connect_transport_with_timeout()`. ~200 lines of duplicated platform-gating removed.
- **`TimeoutConfig::global()`**: Lazy `OnceLock` singleton; 8 production hot paths wired from inline `Duration::from_secs(N)` to env-overridable config (`SQUIRREL_*_TIMEOUT_SECS`).
- **`capability_ai.rs` split**: 803 → 700 lines; types extracted to `capability_ai_types.rs`.
- **Production stubs evolved**: `persist_session_context` → `Err(NotImplemented)`, `swarm.rs` registration comment honesty, registry placeholder cleanup.

### Summary (July 15, 2026 — Wave 141b: Windows Harvest Unblock + Deep Debt)

- **Windows cross-compile unblocked**: 20+ files gated with `#[cfg(unix)]`/`#[cfg(not(unix))]` for `UnixStream`/`UnixListener` imports and `current_uid()` calls. TCP fallback on non-Unix via `get_service_port("jsonrpc")`.
- **Dead code deleted**: `action_registry.rs` (254 lines, Phase 6 stub with zero callers).
- **Mocks evolved**: `update_managed_config()` → `Err(NotImplemented)`, `train()` honest no-op, metrics collector fabricated zeros removed, `infer_primal_type_from_capabilities()` replaces hardcoded `BiomeOS`.
- **Hardcoded `9200` centralized** to `get_service_port("jsonrpc")`.
- **7,434 all-features tests passing** (pre-orphan purge). Windows `cargo check --target x86_64-pc-windows-gnu` green.

### Summary (July 15, 2026 — Wave 141a: Cross-Architecture UDS→Platform Transport Gating)

- **4 files** migrated from raw `UnixStream` to `#[cfg(unix)]`/`#[cfg(not(unix))]` pattern with TCP fallback: `ipc_client/connection.rs`, `registry/discovery.rs`, `capability_crypto.rs`, `security_provider_client.rs`.
- **Clippy fixes**: empty line after doc comment, uninlined format args in mDNS/DNS-SD.
- **6,809 default tests + 7,434 all-features tests passing**. Windows cross-compile green.

### Summary (June 28, 2026 — Wave 129: Mock Evolution + Timeout Threading + Dead Module Purge)

- **Dead modules purged**: `chaos/mod.rs` (682 lines, zero callers) and `universal_provider.rs` + `universal_provider_tests.rs` (1,128 lines, zero callers) deleted. All production mocks that fabricated success data eliminated.
- **Production mocks evolved to honest behavior**:
  - `self_healing`: `simulate_component_health_check()` (always returned `true`) replaced with staleness-based `evaluate_component_health()` that checks reporting age vs `check_interval_seconds`. `attempt_auto_recovery()` now resets component to `Unknown` status for re-evaluation instead of just logging.
  - `universal_adapters`: `coordinate_computation()`, `coordinate_storage()`, `coordinate_ai_workflow()` all evolved from fabricated JSON success responses to explicit `PrimalError::NotImplemented` errors indicating IPC transport is unwired.
  - `mDNS/DNS-SD`: `announce_service()`, `register_service()`, `unregister_service()` no-ops evolved to explicit `DiscoveryError::MechanismFailed` errors when enabled without implementation.
- **Deprecated items deleted** (6 zero-caller items): `niche::DEPENDENCIES`, `niche::required_dependency_count()`, `primal_names::SONGBIRD_SOCKET_NAME`, `TarpcClient::from_transport()`, `SecurityProviderConfig::security_provider()`, `DiscoveryOps::get_capabilities_for_primal()` + 6 associated tests.
- **Stale lint suppression removed**: `#![expect(deprecated)]` from `universal/endpoints.rs` (module uses no deprecated items).
- **ServerConfig timeouts threaded to production hot paths**:
  - `heartbeat_interval_secs` → `main.rs` biomeOS + discovery heartbeat loops (was hardcoded 30s).
  - `connection_timeout_secs` → `JsonRpcServer.connection_timeout` field + `handle_uds_connection()` first-byte read (was hardcoded 30s).
  - `inference_timeout_secs` → `remote_inference.rs` now reads `SQUIRREL_INFERENCE_TIMEOUT_SECS` env var (was const 120s).
- **6,809 tests passing**. 0 failed. Zero clippy warnings.
- **Net code reduction**: 1,023 `.rs` files (~321k lines), down from 1,026/324k.

### Summary (June 28, 2026 — Wave 128: Dead Code Purge + API Surface Pruning)

- **Deprecated vendor adapters deleted**: `anthropic.rs` + `openai.rs` (947 lines) removed. `deprecated-adapters` feature flag removed from `Cargo.toml`. All `#[cfg(feature = "deprecated-adapters")]` match arms stripped from `AiProvider` enum dispatch (24 arms). `router_init.rs` simplified to capability-only path.
- **`universal_adapter.rs` v1 deleted**: 388-line deprecated monolithic adapter removed. Was never instantiated in production; `universal_adapter_v2` is the sole cross-primal client.
- **Root re-export pruning**: ~40 unused `pub use` re-exports removed from `lib.rs`. Dead `prelude` module deleted. Remaining root surface: `PrimalError`, `PrimalResult`, `MetricsCollector`, `VERSION`, `NAME`. All internal callers migrated to module paths (`crate::ecosystem::EcosystemConfig` etc.).
- **`ConstraintPriority::Optional` fix**: Changed `#[expect(dead_code)]` → `#[cfg_attr(not(test), expect(dead_code))]` to avoid unfulfilled lint in test builds.
- **7,487 tests passing** (net -27: deleted vendor adapter + v1 adapter tests, all were dead code tests). 0 failed. Zero clippy warnings.
- **Net code reduction**: 1,026 `.rs` files (~324k lines), down from 1,029/325k.

### Summary (June 23, 2026 — Wave 124: Adapter Consolidation + Security Wiring + Config Evolution)

- **SecurityOrchestrator wired at startup**: `main.rs` now builds the orchestrator via `SecuritySystemBuilder::new().build().await` and attaches it to `JsonRpcServer` with `with_security_orchestrator()`. Graceful fallback if init fails.
- **Dead parallel adapter stack deleted**: Removed `adapter.rs`, `adapter_tests.rs`, `bridge.rs`, `discovery.rs`, `universal.rs` (1,811 lines of dead code). Single adapter path: `AiRouter` → `router_discovery` → `adapters/universal.rs`.
- **`ecosystem` feature removed**: No-op feature (empty `[]`, gated only one re-export). Module is always compiled; re-export now unconditional. Default features: `["tarpc-rpc"]`.
- **Configurable timeouts**: Added `connection_timeout_secs`, `heartbeat_interval_secs`, `inference_timeout_secs`, `probe_timeout_secs` to `ServerConfig` with defaults (30/30/120/5).
- **Hardcoded `0.0.0.0` replaced**: `primal_provider::core` endpoint fallbacks now use `LOCALHOST_IPV4` (not unspecified address).
- **Input extraction expanded**: `extract_input_data` now recognizes `system_message`, `query`, `content`, `input` fields for security validation.
- **Targeted dead-code attrs**: 11 newly exposed items (from blanket removal) given individual `#[cfg_attr(not(test), expect(dead_code))]` with reasons.
- **13 new depth tests**: Security middleware edge cases (concurrent, null/array params, multi-field extraction), RPC dispatch (malformed JSON, missing method, unknown method, string IDs, notifications, batch, id preservation).
- **7,514 tests passing**, 0 failed. Zero clippy warnings.

### Summary (June 22, 2026 — Wave 123: Security Middleware + Lint Hygiene + Constraint Plumbing)

- **SecurityOrchestrator wired to RPC**: `check_security()` now runs as pre-dispatch middleware in `handle_single_request_object`. Rate limiting, input validation, and threat detection are active when an orchestrator is attached via `with_security_orchestrator()`. Method prefixes map to `EndpointType` tiers (`health.*` → `HealthCheck`, `ai.*`/`inference.*` → `Compute`, `btsp.*` → `Authentication`, `deploy.*` → `Admin`). Denied requests receive JSON-RPC error `-32003` with `risk_level`.
- **Constraint router plumbed to RPC**: `ai.query` handler now parses routing constraints from raw request params via `constraints::from_request()` and passes them to `TextGenerationRequest`. Clients can send `privacy_level`, `cost_preference`, `quality`, `speed_preference`, or a `constraints[]` array — all flow through to `select_provider_with_constraints`.
- **`#![expect(dead_code)]` narrowed**: 5 module-level blanket suppressions (`universal.rs`, `constraint_router.rs`, `universal_adapter_v2.rs`, `monitoring/types.rs`, `rate_limiter/mod.rs`) replaced with targeted per-item `#[expect(dead_code, reason)]`. Stale attrs removed; remaining ones have honest reasons.
- **Feature-flag hygiene**: `capability-ai` vestigial empty feature removed from defaults (zero `cfg` references). `benchmarking` module gated behind `feature = "benchmarking"` (was always compiled). Default features trimmed to `["ecosystem", "tarpc-rpc"]`.
- **Hardcoded 9200 announce port replaced**: `announce_capabilities()` now resolves port via `get_service_port(PRIMAL_ID)` (env → discovery → fallback).
- **`ConstraintSet::into_vec()`**: New method to flatten prioritized constraints into a plain `Vec<RoutingConstraint>` for `TextGenerationRequest`.
- **5 new security middleware tests**: endpoint type mapping, input extraction, orchestrator presence/absence, and full pass-through with live orchestrator.
- **7,539 tests passing** (up from 7,534), 0 failed. Zero clippy warnings. Zero unfulfilled lint expectations.

### Summary (June 21, 2026 — Wave 120: Identity Consolidation + Feature Gating)

- **Identity constants unified**: Three separate `"squirrel"` literals (`niche::PRIMAL_ID`, `core::PRIMAL_TYPE`, `SELF_PRIMAL_NAME`) now derive from one canonical source (`universal_constants::capabilities::SELF_PRIMAL_NAME`). Zero duplicate string literals for self-identity in production code.
- **Hardcoded strings eliminated**: `deploy_graph.rs` `includes_squirrel()` → `niche::PRIMAL_ID` + `niche::DOMAIN`; `jsonrpc_server.rs` socket fallback → `concat!(env!("CARGO_PKG_NAME"), ".sock")`; `arc_str.rs` string cache → `niche::PRIMAL_ID`.
- **Context learning feature-gated**: ~14.6k lines of planned-but-unwired context learning subsystem gated behind `context-learning` feature flag. Default build no longer compiles learning; `--all-features` still exercises all 7,524 tests.
- **Zero `#[allow(` remaining**: Already fully evolved to `#[expect(reason)]` workspace-wide (confirmed by deep scan).
- **Near-800L files assessed**: `security/orchestrator/mod.rs` (797), `routing/agent.rs` (795), `universal_executor.rs` (795) — all under threshold; `agent.rs` and `executor.rs` are single-concern, no architecture-improving split identified.
- **7,524 tests passing** (unchanged — learning tests run under `--all-features`).

### Summary (June 21, 2026 — Wave 120: Metrics Unification + Depth Testing)

- **RequestTracker unified**: `JsonRpcServer` and `MetricsCollector` now share a single `Arc<RequestTracker>` via `with_request_tracker()` builder — previously each held a separate instance, so component metrics never reflected real RPC traffic. Wired in `main.rs` startup.
- **Context session count live**: `MetricsCollector.context_session_count` atomic field updated by `JsonRpcServer` after `context.create` — `context_state.active_sessions` metric now reflects actual live session count instead of hardcoded 0.0.
- **Dead code eliminated**: `get_cpu_usage()`, `get_memory_usage()`, `get_memory_percentage()` `#[expect(dead_code)]` removed — now called from `collect_system_metrics()` replacing inline duplication.
- **Signal plan tests**: 9 new tests for `parse_signal_plan` (valid JSON, markdown fences, invalid JSON, empty array, multi-step) and `parse_signal_tools_toml` (valid TOML, missing array, invalid TOML, default fields). Integration test for `signal_plan` mode through AI router with `TextBehavior::Static` mock variant.
- **Provenance E2E tests**: 5 new tests with real Unix domain socket round-trips — `forward_jsonrpc` happy path, remote error propagation, invalid JSON response, missing result field, and full `handle_provenance_proxy` end-to-end via provider registry with mock provenance primal.
- **RequestTracker depth tests**: Concurrent recording test (100 parallel tasks, atomics verified), request_tracker increment assertion after `handle_request_or_batch`, error counting verification.
- **Shared metrics validation**: Test proving `RequestTracker` recordings flow through to `ai_intelligence` and `mcp_integration` component metrics.
- **`MetricsCollector` builder on `JsonRpcServer`**: `with_metrics_collector()` for injecting live component metric updates.
- **`TextBehavior::Static` variant**: New test mock for returning fixed strings (used by signal_plan integration test).
- **7,524 tests passing** (up from 7,502): 22 new depth tests.

### Summary (June 20, 2026 — Wave 120: Deep Debt Elimination + Structural Evolution)

- **`jsonrpc_server.rs` split**: 829L → `jsonrpc_server.rs` (339L, server lifecycle) + `jsonrpc_connection_handler.rs` (474L, per-connection routing). Zero production files >800L in main crate.
- **RequestTracker wired to RPC dispatch**: `handle_single_request_object` now records every request via `request_tracker.record_request()` with actual response duration and error status. Atomics shared between `ServerMetrics` and `RequestTracker`.
- **Component metrics evolved**: `ai_intelligence` and `mcp_integration` component metrics now read live `total_requests`, `total_errors`, `avg_response_time_ms` from `RequestTracker` — no more hardcoded 0.0 values.
- **`generate_response` implemented**: Delegates to `send_chat_request` via first registered provider with proper `ModelParameters`. Streaming wraps batch response in single-chunk stream. Tests evolved from "not yet implemented" assertions to delegation validation.
- **Hardcoded values eliminated**: `"squirrel-ai-v1"` → `niche::PRIMAL_ID`, default system prompt → `niche::PRIMAL_DESCRIPTION`, `"127.0.0.1"` in discovery → `LOCALHOST_IPV4` constant.
- **Lint policy tightened**: `clippy::expect_used` + `clippy::unwrap_used` elevated from `warn` to `deny` workspace-wide. Clean across all 22 crates.
- **`RequestTracker::Default` impl**: Added for clippy `new_without_default` compliance.
- **`futures` dep added to integration crate**: Required for streaming wrapper.
- **7,502 tests passing** (up from 7,499): 3 new tests from `mcp_ai_tools` delegation + streaming + generate_response evolution.

### Summary (June 20, 2026 — Wave 119: AI Pipeline + Provenance Tracking + BTSP Transport Switch)

- **BTSP Phase 3 transport switch LIVE**: Server auto-transitions to encrypted frame loop after `btsp.negotiate` with `chacha20-poly1305`. 3 integration tests on live Unix socket pairs (were orphaned — now wired into CI). `handle_jsonrpc_loop` and `handle_jsonrpc_with_first_line` both detect negotiate+switch; `encrypted_frame_loop` handles multi-frame encrypted sessions.
- **Provenance proxy layer**: `provenance.*`, `dag.*`, `anchoring.*`, `attribution.*` dynamically routed to discovered primals via provider registry or socket directory scanning. Uses `capability.discover` probe for runtime resolution. 6 new tests including registry-based routing validation.
- **Shared `ContextManager`**: `JsonRpcServer.context_manager` field (was creating new manager per request — breaking multi-request context flow). `context.create` → `context.update` → `context.summarize` now correctly persists state across requests on the same connection.
- **tarpc provider/BTSP stubs delegated**: `provider_register`, `provider_list`, `provider_deregister`, `btsp_negotiate` tarpc trait methods now delegate to JSON-RPC handlers (same pattern as `lifecycle_register`). Removes 4 stub warnings.
- **Metrics collector evolved**: `RequestTracker` with atomic counters replaces hardcoded `125.3` avg_response_time and `0.0` request_rate/error_rate. `HttpMetrics` summary wired to real tracker. Exposes `request_tracker()` for future handler instrumentation.
- **Discovery probe comment fixed**: Stale "will be replaced with real JSON-RPC probe" corrected — the probe already exists; the comment now documents the filename-fallback context.
- **7,499 tests passing** (up from 7,394): 105 new tests from provenance proxy, context roundtrip, BTSP transport switch, and context UUID generation.

### Summary (June 19, 2026 — Wave 116: TRUE PRIMAL Evolution + Capability-Based Architecture)

- **TRUE PRIMAL compliance**: `niche::DEPENDENCIES` (named primal IDs) → `niche::REQUIRED_CAPABILITIES` (capability-based). Squirrel now declares what it *needs* (security, service-mesh, compute, storage, coordination, ui) not *who* provides it. Legacy `DEPENDENCIES` deprecated with migration note. New `COORDINATION_CAPABILITY` and `UI_CAPABILITY` constants in `universal-constants/capabilities.rs`.
- **`EcosystemServiceRegistration` evolved**: New `capability_id: Option<Arc<str>>` field enables capability-based service identification. All production constructors populate this field. `primal_type` kept for serde backward compat with `#[expect(deprecated)]`.
- **Real system metrics**: `performance.rs` now reads from `/proc/self/stat` (CPU), `/proc/self/statm` (memory), `/proc/self/io` (disk I/O), `/proc/net/dev` (network I/O) instead of simulated sine-wave values. Falls back gracefully on non-Linux.
- **Security health evolved**: `check_discovered_endpoints` now probes real capability-discovery socket registry for `crypto.*`/`auth.*` providers instead of returning simulated success.
- **Lint hygiene**: `#[allow(dead_code)]` → removed (was on trait method where lint doesn't fire). `#[expect(deprecated)]` annotations on all production `EcosystemPrimalType` use sites.
- **7,394 tests passing** (up from 7,292): 102 new tests from TRUE PRIMAL evolution + capability verification.

### Summary (June 19, 2026 — Wave 116: Deep Debt Cleanup + Provider Registry Wiring)

- **P0 build fixes**: `cargo check --all-features` now passes (was broken by missing `auth::AuthService` module). Created complete standalone `AuthService` with session management — evolves from missing stub to production implementation. Fixed clippy `-D warnings` failure (deprecated constant in test). Fixed license violations: `ai-tools/README.md` MIT→AGPL-3.0-or-later, `capabilities/registry.rs` hardcoded string→`niche::LICENSE`, `universal-error/README.md` AGPL-3.0-only→or-later.
- **Provider registry LIVE**: `provider.register`, `provider.list`, `provider.deregister` fully wired — springs can now register capabilities and socket paths with Squirrel at runtime via JSON-RPC. Uses `InMemoryServiceRegistry` with deterministic UUID upsert semantics. 7 new tests.
- **BTSP Phase 3 LIVE**: `btsp.negotiate` handler wired to real `btsp_encrypted_framing` module — ChaCha20-Poly1305 AEAD session key derivation via HKDF-SHA256, nonce management, encrypted frame I/O. `btsp_sessions` and `btsp_session_keys` on `JsonRpcServer`. 7+17 new tests.
- **Hardcoding evolved**: 14 production files migrated from literal `127.0.0.1`/`localhost`/port numbers to capability-based discovery (`discover_peer_http_origin()`, `get_service_port()`, `config_helpers::get_host()`).
- **Large files refactored**: `env_vars.rs` (979L) → `env_vars/` module tree (36 files, max 107L). `jsonrpc_server.rs` dispatch extracted to `jsonrpc_dispatch.rs`. Zero production files >800 lines.
- **DignityGuard configurable**: `SQUIRREL_DIGNITY_ENFORCEMENT` env var (warn/enforce/audit). Enforce mode blocks failing requests; audit mode emits structured tracing events.
- **Stale protocol constants deprecated**: `DEFAULT_WEBSOCKET_PORT`, `DEFAULT_GRPC_PORT` with migration guidance.
- **CI hardened**: `cargo deny check` added as supply-chain audit step.
- **Clippy fixes**: `significant_drop_tightening` in `squirrel-core`, unused imports in context learning tests, `wildcard_in_or_patterns` in dignity parser.
- **SPDX compliance**: CC-BY-SA-4.0 header added to `specs/SOCKET_REGISTRY_SPEC.md`.
- **Quality gates**: 7,292 tests, 0 failures, 0 clippy warnings, 0 doc warnings, 90.14% region coverage. `--all-features` clean.

### Summary (June 16, 2026 — Wave 114: Eukaryotic Genetics-Layer Wiring)

- **MitoBeacon acceptance (0xED)**: Server accept loop now handles `0xED` (mito-obfuscated) identically to `0xEC` (clear signal). Both are MitoBeacon stream — shared/copyable relay credentials. `0xEE` (Nuclear Lineage) closes gracefully (Wave 115+). This was the soft-blocker for 7/11 primals rejecting the mito-beacon signal on live NUCLEUS.
- **Eukaryotic riboCipher module**: `SignalResult` enum evolved from `Clear/UnsupportedTier` to `MitoBeacon{signal,protocol_type}/NuclearLineage`. New `is_mito_beacon()` classifier + `write_mito_ndjson_preamble()` outbound helper. Docs updated for two-stream eukaryotic model.
- **4 UDS server integration tests**: Clear signal, mito-beacon, nuclear lineage graceful close, raw JSON backward compat — all through `handle_uds_connection`.
- **Quality gates**: 7,242 tests, 0 failures, 0 clippy warnings, 0 doc warnings, 0 unsafe code.

### Summary (June 15, 2026 — Wave 114: Outbound riboCipher + Security Hardening)

- **Outbound riboCipher signal compliance**: All 10+ UDS client paths now send `[0xEC, 0x01]` preamble before JSON-RPC payloads. Canonical `write_ndjson_preamble()` in new `universal-patterns/src/transport/ribocipher.rs` module. `main/src/rpc/ribocipher_prefix.rs` re-exports from canonical location (no duplication). squirrel is now **fully bidirectional** riboCipher compliant (inbound accept + outbound signal).
- **Security: `is_path_allowed` enforced**: Evolved from permissive `true` stub to permission-based validation — checks `FileSystemRead`/`FileSystemWrite` prefixes from plugin manifest. Default-deny when no permissions declared.
- **Fabricated data removed**: `get_plugin_logs` no longer returns hardcoded fake log entries — returns honest empty collection with Phase 2 note.
- **Monitoring fix**: `record_performance` RPC now includes actual `PerformanceMetrics` payload (was silently dropping metrics parameter).
- **Lint consistency**: Last 2 `#[allow(clippy::too_many_lines)]` migrated to `#[expect(..., reason)]`.
- **12 test mocks updated** to strip riboCipher preamble, validating the full outbound signal pipeline.
- **Quality gates**: 7,236 tests, 0 failures, 0 clippy warnings, 0 doc warnings, 0 unsafe code.

### Summary (June 14, 2026 — Wave 113: Compliance + Deep Idiomatic Rust Evolution)

- **Wave 113 compliance**: `health` bare method + inbound riboCipher prefix acceptance shipped. 14 idiomatic Rust improvements (let-else, `?`, iterator chains, `map_or`, redundant clone removal). Smart refactoring of 4 large files (router.rs 821→548L, builder.rs 796→383L, jsonrpc_server.rs 824→777L). HTTP IPC delegation + config endpoint parsing evolved from stubs. `get_plugin_config` returns real metadata.
- **Quality gates**: 7,234 tests, 0 failures, 0 clippy warnings, 0 doc warnings, 90.1% coverage.
- **Commits**: `0648bd66`

### Summary (June 10, 2026 — Waves 100-107: Transport Evolution + Socket Cleanup)

- **Transport Evolution Phase 1+2 complete**: Accept `TRANSPORT_ENDPOINT` env var (Tier 0 priority, launcher-injected). New `crates/main/src/transport.rs` module provides wire-compatible `TransportEndpoint` enum + `connect_transport()`. All 4 outbound TCP callsites converted.
- **Socket cleanup (Wave 107)**: `manifest_directory()` no longer falls back to `/tmp`. Resolution: `BIOMEOS_SOCKET_DIR` → `$XDG_RUNTIME_DIR` → `$XDG_DATA_HOME` → `~/.local/share`. Unblocks `ProtectSystem=strict` systemd hardening.
- **Deep debt elimination**: Metrics stubs evolved to real `/proc` data (disk, network, connections via pure Rust). External domain metrics return empty (honest). 4 dead deprecated methods removed.
- **UDS health probe fix (Wave 82c)**: `PlainJsonRpc` variant now re-injects consumed line so PG-14 auto-detect fallback works in BTSP mode.
- **sys_info expansion**: `network_bytes()`, `disk_usage_percent()` (pure Rust via `/proc` + `rustix::fs::statvfs`).
- **Quality gates**: 7,111 tests, 0 failures, 0 clippy warnings, 0 unsafe code.
- **Commits**: `5172ef50` through `fd5b002a` (8 commits, Waves 82c–107)

### Summary (May 28, 2026 — session BK: Deep Debt Hardcoding Elimination)

- **Cross-primal hardcoding eliminated**: Removed `"toadstool"` from compute provider match arm and `TOADSTOOL_ENDPOINT` env fallback — compute primal discovered via capability-based `COMPUTE_ENDPOINT`/`COMPUTE_SERVICE_ENDPOINT` (no primal name hardcoding)
- **Self-identity constants**: Replaced 25+ `"squirrel"` string literals with `niche::PRIMAL_ID` or `universal_constants::identity::PRIMAL_ID` across 17 production files (compute_client, storage_client, security_client, tarpc_dispatch, capabilities, universal_adapters, config, doctor, ecosystem registry, transport)
- **PrimalType capability fix**: `PrimalType::Squirrel::capability()` now returns `"inference"` (capability domain) instead of `"squirrel"` (primal name)
- **Environment centralization continued**: Migrated 89 additional env var sites across `config/environment.rs` (60 sites), `ecosystem-api/defaults.rs` (24 sites), and `ai/router.rs` (5 sites) to use `env_vars` constants
- **New env_vars constants**: Added 14 new constants (network service endpoints, http/web UI, AI inference, discovery registration)
- **Socket discovery**: `ipc_client/discovery.rs` and `socket_registry.rs` now use `BIOMEOS_SOCKET_SUBDIR` and `env_vars::sys::XDG_RUNTIME_DIR` constants
- **SecurePluginStub documented**: Clarified as intentional security boundary (not a mock)
- **Quality gates**: `cargo fmt`, `cargo clippy --workspace` (zero warnings), 2,243 squirrel tests + 118 ecosystem-api + 117 universal-constants pass, `cargo deny check` clean
- **4 commits pushed**: `57c0ec5a`, `f1272d2a`, `c62eb017`, `15048b5f`

### Summary (May 28, 2026 — session BJ: Wave 58 env var centralization)

- **`env_vars` module expansion — 316 env var constants** (Wave 58): Expanded `crates/universal-constants/src/env_vars.rs` from 20 constants to 316, organized into domain modules: `squirrel`, `ecosystem`, `ai` (with `openai`/`anthropic`/`ollama`/`gemini`/`huggingface`/`local` sub-modules), `mcp`, `network`, `discovery`, `security`, `primals`, `primal`, `btsp`, `compute`, `storage`, `database`, `monitoring`, `logging`, `performance`, `sandbox`, `http`, `ipc`, `deploy`, `task`, `session`, `limits`, `flags`, `sys`. Backward-compatible flat re-exports preserved.
- **SDK `infrastructure/config.rs` migrated** (audit ask): All 29 `env::var("...")` sites in `crates/sdk/src/infrastructure/config.rs` now use `env_vars::mcp::*`, `env_vars::logging::*`, `env_vars::network::*`, `env_vars::http::*`, `env_vars::performance::*` constants.
- **Plugin sandbox config migrated**: `crates/sdk/src/infrastructure/plugin_config.rs` — 6 sandbox env var sites use `env_vars::sandbox::*`.
- **Core socket path code migrated**: `crates/main/src/rpc/unix_socket.rs` `SocketConfig::from_env()` — 6 sites using `env_vars::squirrel::*`, `env_vars::ecosystem::*`, `env_vars::primal::*`.
- **Lifecycle module migrated**: `crates/main/src/capabilities/lifecycle.rs` — 5 sites using `env_vars::ecosystem::*`, `env_vars::squirrel::*`.
- **Remaining**: ~400 raw `env::var("...")` sites across ~80 files — incremental migration at team cadence.
- **Quality gates**: `cargo fmt`, `cargo clippy --workspace` (zero warnings), `cargo test -p universal-constants --lib` (117 pass), `cargo test -p squirrel --lib` (2,244 pass), `cargo test -p squirrel-sdk --lib` (362 pass), `cargo deny check` — all green.

### Summary (May 27, 2026 — session BI: Wave 54 filesystem socket path fix)

- **SQ-01 filesystem socket now uses `--socket` CLI path** (Wave 54 fix): The JSON-RPC server's SQ-01 dual-socket binding previously re-derived the filesystem socket path from env vars, ignoring the `--socket` CLI argument passed by the NUCLEUS launcher. Now `self.socket_path` (resolved from `--socket` → config → env → XDG fallback) is used directly, so `squirrel-{FAMILY_ID}.sock` appears at the path the launcher expects.
- **Root cause**: `jsonrpc_server.rs` line 174 called `get_socket_path(&get_node_id())` instead of using the already-resolved `self.socket_path`. The primary listener (abstract socket `\0squirrel`) was always healthy, but the filesystem companion socket that biomeOS/launcher discover via `readdir()` was bound at a different (env-derived) path than the one the launcher specified.
- **Impact**: Fixes "socket not at expected name" on southGate NUCLEUS deployments where the launcher passes `--socket $XDG_RUNTIME_DIR/biomeos/squirrel-$FAMILY_ID.sock`.
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test -p squirrel` (2,258 pass), `cargo deny check` — all green.

### Summary (May 23, 2026 — session BH: Neural API socket targeting fix)

- **`resolve_neural_api_socket()` — WAVE42 tiered socket discovery** (Wave 44 fix): `announce_to_neural_api` now targets the Neural API socket specifically, not the biomeOS orchestrator socket. Tiered lookup: `$NEURAL_API_SOCKET` → `$XDG_RUNTIME_DIR/biomeos/neural-api-{family}.sock` → `/run/user/<uid>/biomeos/neural-api.sock` → `/tmp/biomeos/neural-api-{family}.sock` → `/tmp/biomeos/neural-api.sock`. Uses connect-probe liveness per v1.3.0 §5.
- **Independent announce call**: `primal.announce` is now called independently of `lifecycle.register` in `main.rs` — even if the biomeOS orchestrator is absent, the Neural API announce will still attempt.
- **Tests**: 4 tests covering announce success/failure and resolver env-override/missing.
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,093 pass), `cargo deny check` — all green.

### Summary (May 23, 2026 — session BG: Neural API primal.announce routing metadata)

- **`primal.announce` self-announcement on startup** (Wave 43): Added `announce_to_neural_api()` in `capabilities/lifecycle.rs`. On startup, after `lifecycle.register` succeeds, Squirrel sends `primal.announce` to biomeOS Neural API with full routing metadata: `capabilities: ["inference", "mcp", "coordination"]`, `signal_tiers: ["meta"]`, `cost_hints` (inference: 50, mcp: 10, coordination: 15), `latency_estimates` (inference: 500ms, mcp: 20ms, coordination: 30ms). This enables the Neural API to build intelligent routing weights for Squirrel's capabilities.
- **Graceful degradation**: If Neural API is not running, the announce fails silently at `debug` level — standalone mode unaffected.
- **Tests**: 2 new tests (`announce_to_neural_api_success`, `announce_to_neural_api_graceful_on_missing_socket`).
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,091 pass), `cargo deny check` — all green.

### Summary (May 18, 2026 — session BF: stale socket detection + cleanup)

- **Connect-probe liveness for discovery** (`CAPABILITY_BASED_DISCOVERY_STANDARD` v1.3.0 §5): Added `socket_is_alive()` async helper (50ms timeout connect-probe) to `capabilities/discovery.rs`. Discovery paths that previously used `path.exists()` now use connect-probe to filter stale sockets left after ungraceful shutdowns. Applies to: env-var provider discovery, discovery-service socket validation, biomeOS/discovery socket lookup in `lifecycle.rs` and `discovery_service.rs` (sync variant using `std::os::unix::net::UnixStream::connect`).
- **PID file on startup**: `main.rs` now writes `{socket_path}.pid` on startup and removes it on shutdown. Enables instant `kill(pid, 0)` liveness checks by consumers.
- **Server-side socket hygiene already present**: Confirmed `prepare_socket_path()` (unlink-before-bind) and `cleanup_socket()` (shutdown handler) were already implemented and working. No changes needed for the server-side requirement.
- **Test updates**: Discovery tests updated to use real `UnixListener`-bound sockets instead of plain file touches, reflecting the new connect-probe behavior.
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,089 pass), `cargo deny check` — all green.

### Summary (May 17, 2026 — session BE: stadial readiness hardening)

- **`capabilities.list` envelope compliance**: Response now includes `capabilities` array and `count` field per `CAPABILITY_WIRE_STANDARD` canonical shape (`{ capabilities, count, primal }`). Existing `methods` field preserved for backward compatibility.
- **`primal.announce` method**: Added as stadial-standard self-registration alias. Dispatches to `handle_announce_capabilities` alongside existing `capabilities.announce` / `capability.announce`. Registered in `capability_registry.toml`, `method_gate.rs` (public), and `niche.rs`.
- **TCP from env binding**: `run_server` now resolves `SQUIRREL_PORT` / `SQUIRREL_SERVER_PORT` env when `--port` CLI arg is absent. Previously TCP only bound with explicit `--port`.
- **Stability tier annotations**: All 38 registered methods in `capability_registry.toml` annotated with `stability = "stable"` or `"evolving"`. Health, identity, capabilities, system, lifecycle, discovery = stable. Inference, tool, context, provider, BTSP, graph, signal = evolving.
- **Degradation behavior documented**: README now includes per-domain degradation table and standalone mode behavior.
- **Stadial pairing documented**: README documents downstream partner integration surfaces (esotericWebb, projectFOUNDATION, neuralSpring, all springs).
- **`signal.plan` registered**: Added to `capability_registry.toml`, `COST_ESTIMATES`, `operation_dependencies`, and `SEMANTIC_MAPPINGS`.
- **`cost_estimates_json` refactored**: Replaced giant `serde_json::json!` macro (hit recursion limit at 38 entries) with programmatic builder from `COST_ESTIMATES` array.
- **Clippy debt cleanup**: Fixed `PartialEq` without `Eq` on 3 signal types, redundant clone, let-and-return pattern, unused `Credentials` import.
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,089 pass), `cargo deny check` — all green.

### Summary (May 13, 2026 — session BD: neuralSpring inference wiring + NestGate env unification)

- **Inference UDS timeout fix**: `send_jsonrpc_with_timeout` added to `capabilities/lifecycle.rs` — inference calls now get 120s read timeout instead of the lifecycle heartbeat 2s. Prevents timeout failures for LLM inference over Unix sockets (neuralSpring, Ollama-UDS). `send_jsonrpc_public` preserved at 2s for lifecycle heartbeats.
- **Inference endpoint auto-discovery**: `AiRouter::new_with_discovery` now checks `INFERENCE_ENDPOINT` / `AI_INFERENCE_ENDPOINT` env vars and auto-registers a `RemoteInferenceAdapter` at startup. neuralSpring (or any inference primal) can advertise its endpoint via env and be discovered without requiring a runtime `inference.register_provider` call.
- **Storage env unification**: `DefaultEndpoints::storage_endpoint()` now includes `STORAGE_ENDPOINT` in its resolution chain (`STORAGE_SERVICE_ENDPOINT` → `STORAGE_ENDPOINT` → `NESTGATE_ENDPOINT`), matching `EcosystemConfig`. This closes the env fragmentation gap for NestGate weight storage.
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,209 pass), `cargo deny check` — all green.

### Summary (May 11, 2026 — session BC: compute delegation wired)

- **Compute delegation**: Wired `RemoteComputeProvider` for JSON-RPC IPC delegation to toadStool (or any compute primal). Resolves composition gap where `auto_detect_compute_provider()` hit a dead path when `COMPUTE_ENDPOINT` was set.
  - `RemoteComputeProvider` speaks JSON-RPC 2.0 over Unix socket or TCP
  - Translates `WorkloadExecutionSpec` → toadStool's `compute.execute` wire format (`JsonWorkloadSubmission`)
  - Endpoint resolution: `COMPUTE_SERVICE_ENDPOINT` → `COMPUTE_ENDPOINT` → `TOADSTOOL_ENDPOINT` → local fallback
  - `ComputeBackend::Remote` variant added; full `ComputeProvider` trait implementation
  - 6 new tests covering env detection, fallback, remote metadata, unreachable health check
- **Test count**: 7,209 (up from 7,203; +6 compute delegation tests).
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,209 pass), `cargo deny check` — all green.

### Summary (May 11, 2026 — session BB: MethodGate JH-0 implementation)

- **MethodGate (JH-0)**: Created `crates/main/src/rpc/method_gate.rs` implementing the ecosystem-standard pre-dispatch capability gate. Squirrel is now 13/13 at the primalSpring stadial gate.
  - `classify_method()` — public: health.*, system.*, identity.get, capabilities.*, capability.*, lifecycle.status, discovery.*, auth.*, provenance.*; protected: everything else (ai.*, inference.*, tool.*, context.*, graph.*, lifecycle.register, provider.*, btsp.*).
  - `MethodGate::check_with_context()` — JH-0 basic gate + JH-2 ResourceEnvelope/CallerContext prep.
  - Ships in `GateMode::Permissive` (no behavioral change, ecosystem default).
  - Wired before dispatch in `jsonrpc_request_processing.rs` (`handle_single_request_object`).
  - 25 unit tests covering classify, permissive mode, enforcing mode, envelope allowlists, prefix normalization.
- **Test count**: 7,203 (up from 7,178; +25 method_gate tests).
- **Quality gates**: `cargo fmt`, `cargo clippy` (zero warnings), `cargo test --workspace` (7,203 pass), `cargo deny check` — all green.

### Summary (May 8, 2026 — session BA: primalSpring P7 code quality + compilation fixes)

- **Test file split (P7 audit)**: Split 1,105-line `security/providers/tests.rs` into 3 domain-specific modules (`tests_types.rs`, `tests_registry.rs`, `tests_integration.rs`). All 40 provider tests pass.
- **DF-3 (auth.mode)**: Documented in README that Squirrel intentionally delegates auth — `auth.mode` is not exposed on any transport.
- **Compilation fixes (pre-existing)**: Resolved 4 pre-existing compilation errors:
  - Added `CAPABILITY_GROUP_DESCRIPTIONS` to `niche.rs` (missing constant).
  - Added `tarpc_dispatch` and `jsonrpc_request_processing` module declarations (orphaned modules).
  - Removed duplicate `handle_request_or_batch`/`handle_single_request` from `jsonrpc_server.rs` (extraction artifact).
  - Fixed `main.rs` to use `with_tcp_port` (method was renamed).
- **Niche sync**: Added `inference.*`, `provider.*`, `btsp.negotiate` capabilities to `CAPABILITIES`, `COST_ESTIMATES`, `operation_dependencies`, `cost_estimates_json`, `semantic_mappings`, and `CAPABILITY_GROUP_DESCRIPTIONS`. Added `ipc.register`/`ipc.heartbeat` to `CONSUMED_CAPABILITIES`.
- **Dispatch wiring**: Wired `inference.register_provider` and `inference.unregister_provider` into `dispatch_jsonrpc_method`. All 15 inference register tests now pass.
- **tarpc stubs**: Stubbed 4 tarpc dispatch methods pending provider_registry/btsp infrastructure integration.

### Summary (May 7, 2026 — session AZ: primalSpring Phase 60 audit + merge conflict resolution)

**7,213** tests, **~1,001** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **Merge conflict resolution**: Fixed 3 conflict markers in production code (`jsonrpc_server.rs`, `mod.rs`, `niche.rs`) left from a stash pop. `niche.rs` now references centralized `SQUIRREL_EXPOSED_CAPABILITIES` from `universal-constants`. The stale inline dispatch in `jsonrpc_server.rs` (superseded by `jsonrpc_dispatch.rs`) removed. `handlers_provider` module declaration restored.
- **primalSpring Phase 60 audit — E2E inference parity**: Investigated and confirmed Squirrel's `inference.complete` pipeline is fully functional. 15 dedicated wire tests exercise `register_provider` → `inference.complete` → forwarded-to-UDS-provider → response roundtrip. The audit gap ("validate_squirrel_roundtrip skips") is a **neuralSpring dependency** — not actionable in Squirrel. Squirrel correctly routes to any provider registered via `inference.register_provider`.

### Summary (May 4, 2026 — session AY: deep debt — typed error evolution)

**7,213** tests, **~1,001** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **`Box<dyn Error>` → typed errors**: Evolved all production `Box<dyn Error>` returns to concrete types:
  - `context::sync` — `unsubscribe` / `broadcast_event` now return `ContextError` instead of `Box<dyn Error>`.
  - `mcp::resilience::retry` — `RetryError::MaxAttemptsExceeded` stores `last_error: String` instead of `Box<dyn Error + Send + Sync>` (error is already consumed, only display needed).
  - `interfaces::tracing` — `TraceDataConsumer`/`TraceDataProvider` traits now use `anyhow::Result` (zero implementors yet; boundary evolution).
  - `mcp::logging::initialize()` — evolved from `Result<(), Box<dyn Error>>` stub to honest `fn initialize()` (no-op; tracing setup is in `main.rs`).
  - `ecosystem::register_mcp_services()` — evolved from `Result<(), Box<dyn Error>>` stub to honest `fn register_mcp_services()` (delegated to main crate capability discovery).
- **Full audit confirmed clean**: Zero unsafe, zero unwrap/panic in production, zero TODO/FIXME/HACK, all `expect(dead_code)` have documented reasons ("awaiting activation"), all `expect()` calls in production are on static literals. Zero clippy warnings.

### Summary (May 4, 2026 — session AX: primalSpring Phase 58 audit — binary probe graceful handling)

**7,213** tests, **~1,001** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **Binary probe graceful handling**: BTSP-guarded sockets now distinguish non-BTSP binary preambles (HTTP probes, TLS ClientHello, garbled data) from legitimate BTSP frames. Non-`{`, non-`0x00` first bytes return `BinaryProbe` error and close gracefully at `debug` level — no BTSP error frame sent, no reconnect needed by callers. Resolves primalSpring Phase 58 item 1 (connection close on binary probe).
- **`BtspError::BinaryProbe` variant**: New error type for non-BTSP binary data on BTSP-guarded sockets, handled separately from protocol errors in `accept_with_btsp`.
- **3 new tests**: HTTP probe (`GET /`), TLS probe (`0x16`), and verification that `0x00` prefix still routes to BTSP handshake.
- **Audit items 2 + 3 confirmed closed**: `inference.register_provider` is fully wired (handler → `AiRouter::register_remote_provider` → live provider list; wire tests exist). GAP-06 was already closed in session AV.

### Summary (May 3, 2026 — session AW: deep debt audit — refactor, dead code, debris cleanup)

**7,210** tests, **~1,001** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **Smart refactor `jsonrpc_server.rs`** (890L → 675L + 225L): Extracted request parsing/dispatch into `jsonrpc_request_processing.rs`. Zero production `.rs` files >800 lines.
- **Dead code removed**: `SongbirdLoadBalancerConfig` alias + trait (0 callers), `parse_primal_type` (unused hardcoded parser, superseded by capability discovery), unused imports (`PrimalType`, `Error`).
- **Debris cleaned**: Deleted 3 permanently-disabled test files (1,539 lines total) gated behind non-existent `disabled_until_capability_registry_exported` feature and `#[cfg(all(..., false))]`. Removed dead Cargo features: `watcher`+`notify` dep from rule-system, `local` from ai-tools, `storage`/`web` from SDK.
- **Docs fixed**: `CRYPTO_MIGRATION.md` updated — removed stale `miniz_oxide` compression reference, added BTSP Phase 3 crypto libraries (`chacha20poly1305`, `hkdf`, `sha2`).
- **Audit results (no action needed)**: Zero `unsafe`, zero `todo!()`/FIXME/HACK, all deps pure Rust, production mocks are intentional + documented.

### Summary (May 3, 2026 — session AV: Phase 3 transport switch verification + GAP-06 closure)

**7,216** tests, **~1,003** `.rs` files, **~327k** lines, **90.1%** region coverage (target met).

- **Transport switch verification**: 3 integration tests exercising full post-negotiate encrypted frame loop on live Unix socket connections. Tests cover: NDJSON→negotiate→encrypted roundtrip, NULL cipher stays in NDJSON, and multiple sequential encrypted frames.
- **First-message negotiate bug fixed**: `handle_jsonrpc_with_first_line` now detects `btsp.negotiate` → `chacha20-poly1305` upgrade on the very first JSON-RPC message (previously only detected in the loop path). Without this fix, a client sending negotiate as its first message would hang.
- **GAP-06 closed**: `CONSUMED_CAPABILITIES` evolved from legacy `discovery.register`, `discovery.find_primals`, `discovery.query` to canonical `ipc.register`, `ipc.heartbeat`, `ipc.find_provider`. Module docs updated. Cosmetic naming gap shared with Songbird now resolved for Squirrel.

### Summary (May 2, 2026 — session AU: BTSP Phase 3 FULL — encrypted framing, key derivation, transport upgrade)

**7,213** tests, **~1,002** `.rs` files, **~327k** lines, **90.1%** region coverage (target met).

- **BTSP Phase 3 FULL encrypted framing**: Squirrel is now the 10th NUCLEUS primal with complete BTSP Phase 3 implementation. After `btsp.negotiate` agrees on `chacha20-poly1305`, the connection seamlessly transitions from NDJSON to length-prefixed encrypted frames.
- **`btsp_encrypted_framing` module**: New module with `encrypt_frame`/`decrypt_frame` (ChaCha20-Poly1305), `SessionKeys` (HKDF-SHA256 derivation with `Zeroize`/`ZeroizeOnDrop`), and async frame I/O primitives. Wire format: `[4B BE u32 len][12B nonce][ciphertext + 16B Poly1305 tag]`.
- **Key derivation**: `c2s_key = HKDF-SHA256(handshake_key, client_nonce||server_nonce, "btsp-session-v1-c2s")`, `s2c_key = ...s2c`. Matches biomeOS/BearDog/sweetGrass ecosystem convergence.
- **Nonce format alignment**: 32-byte server nonces, base64-encoded (matching BearDog/sweetGrass/biomeOS convergence pattern). Both `preferred_cipher` (string) and `ciphers` (array) wire formats accepted.
- **`BtspSession` evolved**: Now stores `handshake_key` and `client_ephemeral_pub` from Phase 2 for Phase 3 key derivation.
- **`btsp.negotiate` handler evolved**: From NULL-only stub to full key derivation + session key storage. Falls back to NULL cipher when handshake_key is unavailable (backward compatible).
- **Transport upgrade wiring**: `handle_jsonrpc_loop` detects negotiate→chacha20-poly1305 upgrade and seamlessly transitions to `handle_encrypted_connection` (encrypted frame loop with directional keys).
- **Secure key erasure**: `SessionKeys` derives `Zeroize`/`ZeroizeOnDrop` — keys are zeroed from memory on session drop.
- **21 new Phase 3 tests**: Key derivation determinism, directional key separation, encrypt/decrypt roundtrip, wrong-key rejection, truncated frame handling, async I/O, multiple sequential frames, nonce uniqueness, base64 format, `ciphers[]` array, server nonce format.
- **Dependencies**: `chacha20poly1305 0.10`, `hkdf 0.12`, `sha2 0.10` added to workspace.

### Summary (May 2, 2026 — session AT: BTSP Phase 3 + deep debt — lying stubs, large file refactor, honesty evolution)

**7,192** tests, **~999** `.rs` files, **~327k** lines, **90.1%** region coverage (target met).

- **BTSP Phase 3 `btsp.negotiate` handler**: Added server-side JSON-RPC method for encrypted channel negotiation. After Phase 2 handshake, clients can send `btsp.negotiate` with session_id and preferred_cipher. Currently returns `{"cipher":"null"}` (authenticated plaintext fallback) — primalSpring handles gracefully, zero breakage. Session tracking store (`DashMap<String, BtspSession>`) wired into `JsonRpcServer` and populated on successful Phase 2 handshake.
- **tarpc parity**: `BtspNegotiateParams` / `BtspNegotiateResult` types and `btsp_negotiate` method added to the `SquirrelRpc` trait.
- **Wire Standard L3 compliance**: `btsp.negotiate` included in `capabilities.list`, `cost_estimates`, `operation_dependencies`, and `capability_registry.toml`.
- **Smart refactor `tarpc_server.rs`** (847L → 388L + 476L): Extracted `SquirrelRpc` trait implementation into `tarpc_dispatch.rs`. Same pattern as `jsonrpc_dispatch.rs`. Zero production files >800 lines.
- **`UnavailableServiceRegistry` honesty**: `register_service`/`deregister_service` now return errors instead of silently succeeding. Discovery methods remain honest empty.
- **`LocalProcessProvider` honesty**: `execute_workload` now returns error instead of fabricating "Completed" workloads. Development fallback directs callers to capability discovery.
- **`UniversalTransport::InProcess` honesty**: `poll_read`/`poll_write` now return `Unsupported` error instead of pretending I/O succeeded with empty/discarded data.
- **`RuleCondition::JavaScript`/`Custom` honesty**: Now return `RuleError::EvaluationError` instead of lying `Ok(false)` — callers can distinguish "condition failed" from "engine missing."
- **`AiProviderAdapter::is_available` conservative default**: Changed from `true` (optimistic lie) to `false` (honest: unknown = unavailable). All test mocks explicitly return `true`.
- **11 tests updated** to expect new honest error behavior.

### Summary (April 30, 2026 — session AS: deep debt — lying stubs, marketplace honesty, distribution safety)

**7,189** tests, **~997** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **Marketplace lying stubs eliminated**: `get_installations` was fabricating a fake completed installation with random UUIDs. `get_installation_status` was returning fake 75% progress for any ID. `cancel_installation` was claiming success without any real logic. All three now return honest empty/not-found responses.
- **Distribution `verify_plugin_package` safety**: Was always returning `Ok(true)` regardless of input — a dangerous trust violation. Now returns error indicating no verification backend is configured.
- **Distribution silent no-ops → honest errors**: `remove_repository`, `enable_repository`, `disable_repository`, `refresh_repositories`, `uninstall_plugin` were silently succeeding without doing anything. Now return errors directing callers to configure a persistent backend.
- **`EcosystemManager::discover_services` deprecated**: Was returning empty success, misleading callers. Now returns `Err(OperationFailed)` directing callers to `CapabilityResolver`.
- **3 tests updated** to expect deprecation errors.

### Summary (April 30, 2026 — session AR: primalSpring Phase 56c — provider registration protocol)

**7,189** tests, **~997** `.rs` files, **~326k** lines, **90.1%** region coverage (target met).

- **Provider registration protocol**: Implemented `provider.register`, `provider.list`, `provider.deregister` JSON-RPC methods. Springs adding Squirrel to compositions can now register their capabilities and socket paths at runtime, enabling dynamic capability-based routing without filesystem scanning or external discovery. Uses `InMemoryServiceRegistry` with deterministic UUIDs for upsert semantics.
- **tarpc parity**: Provider domain methods also wired into the tarpc binary RPC interface (`ProviderRegisterParams`, `ProviderListResult`, `ProviderDeregisterResult`).
- **Wire Standard L3 compliance**: New methods included in `capabilities.list`, `cost_estimates`, `operation_dependencies`, and `semantic_mappings` — fully composable from day one.
- **capability_registry.toml**: Added `provider_register`, `provider_list`, `provider_deregister` with full input schemas.
- **7 new tests**: `register_provider_success`, `register_requires_capabilities`, `register_requires_socket_or_endpoint`, `list_providers_after_registration`, `deregister_provider`, `register_with_http_endpoint`, `upsert_semantics`.

### Summary (April 29, 2026 — session AQ: deep debt — SDK honesty, error logging, capability naming)

**7,182** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **SDK `list_tools` lying stub → honest error**: `OperationHandler::list_tools()` was the last MCP operation returning empty success (`Ok(Vec::new())`) when IPC was not wired — now returns `Err(McpError)` consistent with `execute_tool`, `list_resources`, `get_resource`, and `list_prompts`.
- **SDK error messages evolved to capability-based**: Removed hardcoded "Songbird" primal name from two user-facing error messages in `connection.rs` and `config.rs` → now "service mesh IPC" (capability-based).
- **SDK module doc**: `connection.rs` module doc evolved from "Songbird IPC" to "service mesh IPC".
- **Silent `let _ =` Result discards evolved to logging**: Plugin shutdown failures in `unified_manager.rs` now logged with `warn!`. MCP IPC stream shutdown errors and reconnect close errors in `connection.rs` now logged with `warn!`/`debug!`. Shutdown context `_result` explicitly named.
- **3 new tests**: `test_list_tools_disconnected`, `test_list_tools_connected_pending` (split from 1), integration test updated.

### Summary (April 29, 2026 — session AP: primalSpring Phase 56 audit)

**7,181** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **GAP-03 (P0) — HTTP URL auto-promotion in `inference.register_provider`**: When a provider sends `"socket": "http://localhost:11434"`, the handler now auto-detects the HTTP scheme and promotes it to the `endpoint` field. Previously, HTTP URLs in the `socket` param were treated as UDS filesystem paths, creating broken Ollama providers. Both the new `endpoint` field and the legacy `socket` field now work correctly with HTTP URLs.
- **GAP-06 (P2) — Canonical IPC method naming**: Evolved all discovery RPC method names to the canonical `ipc.*` namespace: `discovery.register` → `ipc.register`, `discovery.heartbeat` → `ipc.heartbeat`, `discovery.find_provider` → `ipc.find_provider`. Aligns with biomeOS Neural API's IPC protocol conventions.
- **New test**: `register_http_endpoint_provider` validates HTTP endpoint registration and model listing through `list_providers_detailed`.

### Summary (April 28, 2026 — session AO: deep debt — lying stubs, dead code, error honesty)

**7,180** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **Lying stub elimination**: 6 production functions that fabricated success JSON for operations they didn't perform now return honest errors: `coordinate_security`, `request_load_balancing`, `get_service_mesh_status`, `send_to_primal`, `update_session` (missing ID), `terminate_session` (missing ID).
- **Fake marketplace data removed**: `search_marketplace_plugins` and `get_marketplace_plugin_details` in `web/api/handlers.rs` no longer return fabricated "Sample Plugin" data — return empty results and 404 respectively with honest notes.
- **Rule system action honesty**: 5 rule actions (`modify_context`, `create_recovery_point`, `transformation`, `notify`, `validate_context`) now return `success: false` with "not yet wired" messages instead of claiming operations succeeded.
- **Dead deprecated code removed**: `handle_connection` (unused legacy JSON-RPC handler) and `find_services_by_type` (deprecated, already returns error) removed along with their tests.
- **Error path honesty**: Plugin dependency resolution failures now propagate as `DependencyError` instead of being silently swallowed. Monitoring provider health/capability query errors now logged before defaulting. Ecosystem coordination monitoring event recording errors now logged.
- **Security adapter dead code cleanup**: Removed fabricated `UniversalRequest` construction and unused import.

### Summary (April 28, 2026 — session AN: primalSpring Phase 55 audit)

**7,182** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **Native HTTP provider support (Ask 1)**: `inference.register_provider` now accepts `endpoint` param for HTTP providers (e.g. Ollama at `http://localhost:11434`). `RemoteInferenceAdapter` routes through Ollama-compatible REST (`/api/generate`, `/api/embeddings`) using lightweight raw TCP HTTP/1.1 (no new dependencies). `is_available` uses TCP health probe for HTTP endpoints. UDS JSON-RPC remains the default for ecosystem springs.
- **`DISCOVERY_SOCKET` for capability resolution (Ask 3)**: `discover_capability()` now queries the discovery service (via `DISCOVERY_SOCKET`) as Method 2 — after explicit env vars, before registry query and socket scan. Sends `ipc.find_provider` JSON-RPC; gracefully falls through if discovery service is down. Discovery service docs corrected (removed undocumented `SONGBIRD_SOCKET` fallback).
- **Inference payload encryption foundation (Ask 2)**: `SecurityProviderClient` extended with `retrieve_purpose_key()`, `encrypt_with_purpose()`, `decrypt_with_purpose()` — the NUCLEUS two-tier crypto model's RPC surface (`secrets.retrieve`, `crypto.encrypt`, `crypto.decrypt`). Foundation for encrypting inference prompts/responses when operating within a NUCLEUS. Full wiring requires BearDog server-side support for the purpose-key RPC methods.

### Summary (April 27, 2026 — session AM)

**7,182** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **Hash correctness bug fix**: `PrimalCapability` `Hash` impl had wildcard `_ => {}` that skipped field hashing for `FileSystem`, `NaturalLanguage`, and `AgentFramework` variants — `Hash`/`Eq` contract violation. All enum variants now explicitly hashed; `ServerlessExecution` | `NaturalLanguage` merged as identical-shape arms per clippy.
- **Capability-based error messages**: Security manager errors evolved from "BearDog capability" to "crypto.encrypt capability provider" / "crypto.decrypt capability provider" — primal self-knowledge only.
- **Silent match arm elimination**: Anthropic message builder now logs skipped unsupported roles instead of discarding silently. Reward calculator logs unrecognized calculator names. Fallback monitoring logger defaults unknown log levels to `trace` instead of swallowing events.
- **SDK MCP honesty**: `list_resources` / `list_prompts` evolved from `Ok(Vec::new())` (misleading "no resources") to `Err(McpError)` when transport not wired — callers can distinguish "none found" from "not available".
- **Demo data isolation**: `get_sample_plugins()` moved from production `PluginMarketplaceClient` to `#[cfg(test)]` impl block. Production `get_featured_plugins` / `get_trending_plugins` / `search_repository` return empty results with honest `"note"` field instead of fake demo data.
- **deny.toml cleanup**: Removed stale commentary about wasmtime/sqlx/pprof (none in dependency tree). Updated `cc` note to reflect blake3 build-dep (unused with `features=["pure"]`).
- **Root doc alignment**: Test counts unified to 7,182 across README (Fitness section), CONTEXT, ORIGIN. File limit aligned to 800L. `cargo test` Quick Start aligned with `--all-features` merge gate. `CURRENT_STATUS` section title date, `test-context` references, and `rustfmt.toml` path corrected.

### Summary (April 27, 2026 — sessions AK–AL)

**7,182** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **C dep elimination**: `zstd`/`flate2`/`lz4_flex` removed from workspace and Cargo.lock. `--all-features` now 100% pure Rust. `CompressionFormat` retained as metadata-only enum.
- **Auth security hardening**: `DefaultIdentityManager::authenticate` no longer accepts any password — returns `MCPError::Authentication` directing callers to the security capability provider.
- **Deprecated error removal**: `AuthError::BeardogUnavailable` / `BeardogError` / `beardog_error()` removed (zero callers).
- **Ecosystem coordination stubs evolved**: Honest logging, socket existence checks, clear error messages instead of silent success.
- **Capability-first env vars**: `ECOSYSTEM_ORCHESTRATOR_SOCKET` added before `BIOMEOS_SOCKET`. `API_VERSION` → `"ecosystem/v1"`. `lifecycle.biomeos` → `lifecycle.ecosystem`.
- **neuralSpring Gap 14 resolution (primalSpring cross-spring audit)**: `inference.models` response enriched with `available_models` (model names from registration) and accurate `supports_embedding` flag. `inference.embed` evolved from stub to production routing via registered remote providers. `AiRouter::list_providers_detailed()` and `AiRouter::find_embedding_provider()` added. 4 new wire tests.

### Summary (April 26, 2026)

**7,178** tests, **~997** `.rs` files, **~325k** lines, **90.1%** region coverage (target met).

- **Orphan dead code removal**: Deleted ~47 orphaned `.rs` files (~11,870 lines) across 9 crates — none were in any module tree or Cargo.toml `[[bin]]` and never compiled. Includes: 4 config/unified stubs (`network.rs`, `retry.rs`, `system.rs`, `database.rs`), 7 legacy auth files (`bearer_token.rs`, `jwt.rs`, `middleware.rs`, `providers.rs`, `services.rs`, `capability_discovery.rs`, `error_handling.rs`), 6 main-crate capability/ecosystem/error stubs, 3 federation coverage orphans, 4 unwired demo binaries, and more. All preserved in git history as fossil record.
- **Deep debt: 800-line boundary cleanup**: Test extraction from `capability/mod.rs` (800→418L, tests→`capability_tests.rs`) and `loader.rs` (800→419L, tests→`loader_tests.rs`). Zero production files >800 lines.
- **Provider registration hardening (primalSpring audit)**: `inference.register_provider` production-hardened — upsert semantics (re-registration replaces existing provider instead of unbounded list growth), `provider_id` validation (non-empty, max 256 chars), `supported_tasks` parsed from capabilities and stored for capability-based routing, `quality_tier` and `cost_per_unit` declared by registering spring rather than hardcoded, `capabilities` accepts both object form (`{supported_tasks:[...]}`) and array shorthand (`["inference.complete"]`). New `inference.unregister_provider` method for graceful spring shutdown. `RemoteInferenceAdapter` now uses declared `supported_tasks` for `supports_text_generation()`/`supports_image_generation()` instead of hardcoded `true`/`false`. 10 new tests (5 router unit + 5 wire integration).
- **BTSP JSON-line relay (Phase 45c)**: JSON-line `ClientHello` (newline-delimited `{"protocol":"btsp",...}`) is now auto-detected alongside binary BTSP. Full handshake runs in JSON-line mode with consistent framing. `family_seed` sent as base64 to BearDog (not `family_seed_ref`). Challenge sourced from BearDog's `btsp.session.create` response. Field alignment: `session_token`/`response` for `btsp.session.verify`. New `write_json_line()`/`read_json_line_msg()` wire helpers. `PlainJsonRpc` error now carries the full consumed first line for clean handoff.
- **Cross-arch `uname()` fix**: `rustix::system::uname()` returns `Uname` directly in 1.x (not `Result`). Old `if let Ok()` pattern broke macOS/Android targets. Verified on `aarch64-apple-darwin`, `x86_64-apple-darwin`, `aarch64-linux-android`.
- **Orphan removal**: Deleted `ecosystem-api/src/client.rs`, `client_types.rs`, `client_mock.rs` (802 lines, never mounted in `lib.rs`, referenced removed `reqwest`). Previously deleted `auth/` subtree (4 files). Removed 10 placeholder features with zero `cfg` references.
- **Env var evolution to capability-first**: `SONGBIRD_HEARTBEAT_INTERVAL` → `SERVICE_MESH_HEARTBEAT_INTERVAL`, `BIOMEOS_*_URL` → `ECOSYSTEM_*_URL`. `EcosystemEndpoints::default()` refactored from 90 lines to 25 via `resolve_ecosystem_endpoint()` helper. `get_biomeos_endpoints()` now checks `ECOSYSTEM_*` before `BIOMEOS_*` fallbacks.
- **BTSP auto-detect (PG-14)**: Plain JSON-RPC clients no longer get connection reset on BTSP-guarded UDS sockets. First-byte peek: `{` → JSON-RPC fallback, else BTSP framing.
- **BTSP handshake timeout (PG-14 follow-up)**: Reduced default from 5s→1.5s, configurable via `BTSP_HANDSHAKE_TIMEOUT_MS`. On handshake failure, a BTSP error frame is now sent back to the client so it can retry immediately with cleartext instead of waiting for its own timeout. Eliminates ~5s latency on guidestone runs when BearDog is unavailable.
- **Niche capability naming**: `DEPENDENCIES` table evolved from `primal_names::BEARDOG` → `"security"`, `SONGBIRD` → `"discovery"`, etc. Hardcoded primal names in logs evolved to capability roles.
- **Dependency consolidation**: `directories` crate eliminated → `dirs` (already in workspace). `test-context` dead dev-dep removed. 6 crates migrated from pinned versions to `workspace = true` (`clap`, `uuid`, `tokio`, `serde`, `serde_json`, `toml`, `thiserror`, `tracing`, `tracing-subscriber`, `futures`, `glob`, `dirs`). Both `directories` and `test-context` removed from Cargo.lock.
- **Log/description evolution**: "biomeOS" → "ecosystem orchestrator" in lifecycle.rs, main.rs logs; "biomeOS lifecycle" → "Ecosystem lifecycle" in niche.rs; "biomeOS/v1" → "ecosystem/v1" in optimized_implementations.rs; "biomeos_socket_registry" → "ecosystem_socket_registry" in registry.rs.

Deep debt execution across five sessions (April 15–16):

- **Wire Standard L3 Composable**: `capabilities.list` upgraded from L2 to L3 with `description` field on all 12 capability groups, drawn from `niche::CAPABILITY_GROUP_DESCRIPTIONS`
- **Security service ID evolution**: `format!("{}-security", primal_names::BEARDOG)` eliminated — replaced with `SECURITY_SERVICE_ID` / `SECURITY_PRIMARY_SERVICE_ID` constants across 10 files; `supports_beardog` → `supports_security_provider`; error messages, session prefixes, config builders all evolved to capability-agnostic language; BLAKE3 crypto context strings preserved as cryptographic constants
- **Coverage 86%→90.1%**: 146 targeted tests across 15+ production modules; SDK error tests wired (0%→native); 2 real bugs found (deadlock risk in `set_rule_manager`, silent data loss in `load_from_file`)
- **Smart refactoring**: 12 production files brought under 800L across sessions W+Y (discovery 945→596, http 866→586, config 856→266, btsp_handshake 855→306, adapter 847→292, security 816→377, ipc_routed_providers 805→373, workflow_manager 831→403, server/mod 840→647, mcp/client 836→605, ecosystem client 824→659, plugins/manager 816→706)
- **Primal self-knowledge**: BearDog→SecurityProvider (auth types, config, security module), Songbird→Discovery (env chains, monitoring), ToadStool→Compute (env chains), NestGate→ContentAddressed. All hardcoded localhost ports→`get_service_port()` constants
- **Dependency evolution**: `nvml-wrapper` removed (GPU is ToadStool), `nix`→`rustix` (pure Rust syscalls), `async-trait` eliminated (228→0), `blake3` pure + content-addressed plugin IDs, `rand` 0.8→0.9
- **Mock evolution**: Discovery UUIDs→BLAKE3 content-addressed, WASM FS→capability-absent docs, SecurePluginStub→security policy docs
- **Stadial gate: lockfile ghost elimination**: `ring`, `reqwest`, `jsonwebtoken`, `rustls`, `hyper-rustls`, `tokio-rustls` and ~25 transitive deps **ELIMINATED** from Cargo.lock. All 10 `reqwest` optional deps removed across crates (Tower Atomic). `local-jwt` feature removed (JWT delegated to BearDog). Dead `#[cfg(feature = "...")]` code cleaned from 6 crates
- **Stadial gate: dyn audit**: 740→704 dyn usages audited and classified. 9 finite-implementor traits converted to enum dispatch or concrete types (`UniversalServiceRegistry`→`InMemoryServiceRegistry`, `FrameCodec`→`DefaultFrameCodec`, `JournalPersistence`→`JournalBackend`, `PluginStateManager`→`StateManagerBackend`, `RewardCalculator`→`RewardBackend`, `ComputeProvider`→`ComputeBackend`, `Experience`→`RLExperience`, `ServiceRegistryProvider`→`ServiceRegistryBackend`). Remaining ~350 dyn usages are unbounded-implementor plugin system traits (justified)

