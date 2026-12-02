// SPDX-License-Identifier: AGPL-3.0-or-later
// ORC-Notice: AI coordination mechanics licensed under ORC
// Copyright (C) 2026 ecoPrimals Contributors

use std::collections::HashMap;
use std::path::PathBuf;

use super::*;

#[test]
fn test_capability_provider_serialization() {
    let provider = CapabilityProvider {
        id: "test-provider".to_string(),
        capabilities: vec!["crypto.signing".to_string()],
        socket: PathBuf::from("/tmp/test.sock"),
        metadata: HashMap::new(),
        discovered_via: "test".to_string(),
    };

    let json = serde_json::to_string(&provider).expect("should succeed");
    let deserialized: CapabilityProvider = serde_json::from_str(&json).expect("should succeed");

    assert_eq!(provider.id, deserialized.id);
    assert_eq!(provider.capabilities, deserialized.capabilities);
}

#[test]
fn test_env_var_formatting() {
    let capability = "crypto.signing";
    let env_var = format!(
        "{}_PROVIDER_SOCKET",
        capability.to_uppercase().replace('.', "_")
    );
    assert_eq!(env_var, "CRYPTO_SIGNING_PROVIDER_SOCKET");
}

#[tokio::test]
async fn test_socket_directories() {
    // Isolate from concurrent tests that may set SOCKET_SCAN_DIR
    temp_env::with_var("SOCKET_SCAN_DIR", None::<&str>, || {
        let dirs = get_socket_directories();
        assert!(!dirs.is_empty(), "fallback directories must always exist");
        assert!(
            dirs.contains(&PathBuf::from("/tmp")),
            "fallback list must include /tmp; got {dirs:?}"
        );
    });
}

#[test]
fn discovery_error_display() {
    let e = DiscoveryError::CapabilityNotFound("cap.x".to_string());
    assert!(format!("{e}").contains("cap.x"));
    let e2 = DiscoveryError::ProbeFailed("read".to_string());
    assert!(format!("{e2}").contains("read"));
}

#[test]
fn get_socket_directories_respects_socket_scan_dir_override() {
    let dir = tempfile::tempdir().expect("tempdir");
    temp_env::with_var(
        "SOCKET_SCAN_DIR",
        Some(dir.path().to_str().expect("utf8")),
        || {
            let dirs = get_socket_directories();
            assert_eq!(
                dirs.first().map(std::path::PathBuf::as_path),
                Some(dir.path())
            );
        },
    );
}

#[test]
fn discover_capability_not_found_without_env_or_registry() {
    let dir = tempfile::tempdir().expect("tempdir");
    temp_env::with_vars(
        [
            ("SOCKET_SCAN_DIR", Some(dir.path().to_str().expect("utf8"))),
            ("NEURAL_API_SOCKET", None::<&str>),
            ("CAPABILITY_REGISTRY_SOCKET", None::<&str>),
        ],
        || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("rt")
                .block_on(async {
                    let err =
                        discover_capability("zzzz.nonexistent.capability.discovery.test.99999")
                            .await
                            .expect_err("expected not found");
                    match err {
                        DiscoveryError::CapabilityNotFound(c) => {
                            assert!(c.contains("zzzz.nonexistent"));
                        }
                        _ => unreachable!("unexpected {err:?}"),
                    }
                });
        },
    );
}

#[tokio::test]
async fn discover_all_capabilities_returns_ok_map() {
    let map = discover_all_capabilities().await.expect("ok");
    let _ = map.len();
}

#[cfg(unix)]
mod unix_tests {
    use super::*;

    #[test]
    fn discover_capability_returns_env_provider_with_alive_socket() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("alive.sock");

        let rt = tokio::runtime::Runtime::new().expect("rt");
        let _enter = rt.enter();
        let listener = tokio::net::UnixListener::bind(&path).expect("bind");

        temp_env::with_vars(
            [
                (
                    "CRYPTO_SIGNING_PROVIDER_SOCKET",
                    Some(path.to_str().expect("utf8")),
                ),
                ("NEURAL_API_SOCKET", None::<&str>),
                ("CAPABILITY_REGISTRY_SOCKET", None::<&str>),
                ("SOCKET_SCAN_DIR", Some(dir.path().to_str().expect("utf8"))),
            ],
            || {
                rt.block_on(async {
                    // Spawn a mock handler that responds to the probe
                    let sock_path = path.clone();
                    tokio::spawn(async move {
                        // Keep listener alive — connect-probe just needs accept to not refuse
                        let _l = listener;
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    });

                    let p = discover_capability("crypto.signing")
                        .await
                        .expect("discovered");
                    assert_eq!(p.socket, sock_path);
                    assert!(p.discovered_via.starts_with("env:"));
                });
            },
        );
    }

    #[tokio::test]
    async fn probe_socket_success_parses_capabilities() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("cap.sock");
        let listener = tokio::net::UnixListener::bind(&sock_path).expect("bind");

        let cap_name = "probe.test.cap";
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let mut stream = stream;
            stream
                .read_exact(&mut [0u8; 2])
                .await
                .expect("riboCipher preamble");
            let mut line = String::new();
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line).await.expect("read");
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": "1",
                "result": {
                    "capabilities": [cap_name],
                    "metadata": { "k": "v" }
                }
            });
            let mut out = serde_json::to_string(&resp).expect("should succeed");
            out.push('\n');
            stream.write_all(out.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
        });

        let p = probe_socket(&sock_path).await.expect("probe");
        assert!(p.capabilities.contains(&cap_name.to_string()));
        assert_eq!(p.discovered_via, "probe");
        assert_eq!(p.metadata.get("k").map(String::as_str), Some("v"));
    }

    /// A peer that answers each connection from a script: for every
    /// connection it reads one request (after the two preamble bytes when
    /// `expects_preamble`), records the method asked, and writes `reply`.
    async fn scripted_peer(
        sock_path: &std::path::Path,
        script: Vec<(bool, serde_json::Value)>,
    ) -> tokio::task::JoinHandle<Vec<String>> {
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::UnixListener::bind(sock_path).expect("bind");
        tokio::spawn(async move {
            let mut asked = Vec::new();
            for (expects_preamble, reply) in script {
                let (mut stream, _) = listener.accept().await.expect("accept");
                if expects_preamble {
                    stream.read_exact(&mut [0u8; 2]).await.expect("preamble");
                }
                // Bytes, not a String: the preamble is not UTF-8.
                let mut line = Vec::new();
                BufReader::new(&mut stream)
                    .read_until(b'\n', &mut line)
                    .await
                    .expect("read");
                // A request that still carries the preamble is not JSON.
                let method = serde_json::from_slice::<serde_json::Value>(&line)
                    .ok()
                    .and_then(|v| v.get("method").and_then(|m| m.as_str()).map(String::from))
                    .unwrap_or_else(|| "(unreadable)".to_string());
                asked.push(method);
                let mut out = serde_json::to_string(&reply).expect("serialize");
                out.push('\n');
                stream.write_all(out.as_bytes()).await.expect("write");
                stream.flush().await.expect("flush");
            }
            asked
        })
    }

    /// Two sockets that never answer, further apart than the number probed
    /// at once, used to cost one timeout each. They cost one together, and
    /// the answers still come back in the order the sockets were found.
    #[tokio::test]
    async fn silent_sockets_cost_one_timeout_between_them() {
        let dir = tempfile::tempdir().expect("tempdir");
        let total = PROBES_AT_ONCE + 8;
        let silent_at = [0, total - 1];
        let mut sockets = Vec::new();
        // Bound and never accepted from: a connection is taken into the
        // backlog and then nothing is ever said.
        let mut silent = Vec::new();
        for i in 0..total {
            let path = dir.path().join(format!("peer{i}.sock"));
            if silent_at.contains(&i) {
                silent.push(tokio::net::UnixListener::bind(&path).expect("bind"));
            } else {
                scripted_peer(
                    &path,
                    vec![(
                        true,
                        serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {
                            "methods": [format!("peer{i}.hello")]
                        }}),
                    )],
                )
                .await;
            }
            sockets.push(path);
        }

        let one_timeout = TimeoutConfig::global().health_check_timeout();
        let started = std::time::Instant::now();
        let mut probed = probe_side_by_side(sockets, dir.path()).await;
        let took = started.elapsed();
        assert!(
            took < one_timeout + one_timeout / 2,
            "took {took:?}, with a timeout of {one_timeout:?}"
        );

        drop(silent);

        probed.sort_by_key(|(found_at, _)| *found_at);
        assert_eq!(probed.len(), total);
        for (i, (found_at, probe)) in probed.iter().enumerate() {
            assert_eq!(*found_at, i);
            if silent_at.contains(&i) {
                assert!(probe.is_err(), "peer{i} never answers");
            } else {
                let provider = probe.as_ref().expect("an answering peer");
                assert_eq!(provider.capabilities, [format!("peer{i}.hello")]);
            }
        }
    }

    #[tokio::test]
    async fn the_first_question_is_the_one_every_primal_answers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("barracuda.sock");
        let peer = scripted_peer(
            &sock_path,
            vec![(
                true,
                serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {
                    "primal": "barracuda", "version": "1.2.3",
                    "methods": ["stream.open", "stream.read"]
                }}),
            )],
        )
        .await;

        let p = probe_socket(&sock_path).await.expect("probe");
        assert_eq!(peer.await.expect("peer"), ["capabilities.list"]);
        assert_eq!(p.id, "barracuda.sock");
        assert_eq!(p.capabilities, ["stream.open", "stream.read"]);
        assert_eq!(
            p.metadata.get("primal").map(String::as_str),
            Some("barracuda")
        );
    }

    #[tokio::test]
    async fn a_peer_that_cannot_parse_the_preamble_is_asked_again_without_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("beardog.sock");
        let peer = scripted_peer(
            &sock_path,
            vec![
                // First try: the preamble is still in front of the request.
                (
                    false,
                    serde_json::json!({"jsonrpc": "2.0", "id": null,
                        "error": {"code": -32700, "message": "Parse error"}}),
                ),
                // Second try, plain.
                (
                    false,
                    serde_json::json!({"jsonrpc": "2.0", "id": 1,
                        "result": {"methods": ["crypto.sign"]}}),
                ),
            ],
        )
        .await;

        let p = probe_socket(&sock_path).await.expect("probe");
        assert_eq!(p.capabilities, ["crypto.sign"]);
        assert_eq!(
            peer.await.expect("peer"),
            ["(unreadable)", "capabilities.list"]
        );
    }

    #[tokio::test]
    async fn a_peer_that_knows_only_the_old_name_is_still_found() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("old.sock");
        let not_found = serde_json::json!({"jsonrpc": "2.0", "id": 1,
            "error": {"code": -32601, "message": "Method not found"}});
        let peer = scripted_peer(
            &sock_path,
            vec![
                (true, not_found.clone()),
                (false, not_found),
                (
                    true,
                    serde_json::json!({"jsonrpc": "2.0", "id": 1,
                        "result": {"capabilities": ["old.thing"]}}),
                ),
            ],
        )
        .await;

        let p = probe_socket(&sock_path).await.expect("probe");
        assert_eq!(p.capabilities, ["old.thing"]);
        assert_eq!(
            peer.await.expect("peer"),
            [
                "capabilities.list",
                "capabilities.list",
                "capability.discover"
            ]
        );
    }

    #[test]
    fn capability_names_reads_every_shape_primals_answer_in() {
        // `methods` is the complete list and wins over `capabilities`.
        let both = serde_json::json!({"methods": ["a.one", "a.two"], "capabilities": ["a"]});
        assert_eq!(capability_names(&both), ["a.one", "a.two"]);
        // Names only under `capabilities`.
        let flat = serde_json::json!({"capabilities": ["storage.get", "storage.put"]});
        assert_eq!(capability_names(&flat), ["storage.get", "storage.put"]);
        // Groups that carry their methods.
        let grouped = serde_json::json!({"capabilities": [
            {"type": "compute", "methods": ["compute.run"]},
            {"type": "gpu", "methods": ["gpu.info", "gpu.bench"]},
        ]});
        assert_eq!(
            capability_names(&grouped),
            ["compute.run", "gpu.info", "gpu.bench"]
        );
        // Nothing usable.
        assert!(capability_names(&serde_json::json!({})).is_empty());
        assert!(capability_names(&serde_json::json!({"capabilities": 3})).is_empty());
    }

    #[tokio::test]
    async fn probe_socket_jsonrpc_error_returns_probe_failed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("err.sock");
        let listener = tokio::net::UnixListener::bind(&sock_path).expect("bind");

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let mut stream = stream;
            stream
                .read_exact(&mut [0u8; 2])
                .await
                .expect("riboCipher preamble");
            let mut line = String::new();
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line).await.expect("read");
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "error": { "code": -32601, "message": "nope" }
            });
            let mut out = serde_json::to_string(&resp).expect("should succeed");
            out.push('\n');
            stream.write_all(out.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
        });

        let err = probe_socket(&sock_path).await.unwrap_err();
        match err {
            DiscoveryError::ProbeFailed(m) => assert!(m.contains("Method not supported")),
            _ => unreachable!("expected ProbeFailed, got {err:?}"),
        }
    }

    #[tokio::test]
    async fn probe_socket_missing_result_returns_probe_failed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let sock_path = dir.path().join("nor.sock");
        let listener = tokio::net::UnixListener::bind(&sock_path).expect("bind");

        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let mut stream = stream;
            stream
                .read_exact(&mut [0u8; 2])
                .await
                .expect("riboCipher preamble");
            let mut line = String::new();
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line).await.expect("read");
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "not_result": true
            });
            let mut out = serde_json::to_string(&resp).expect("json");
            out.push('\n');
            stream.write_all(out.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
        });

        let err = probe_socket(&sock_path).await.unwrap_err();
        match err {
            DiscoveryError::ProbeFailed(m) => assert!(m.contains("No result")),
            _ => panic!("unexpected {err:?}"),
        }
    }

    #[test]
    fn discover_capability_neural_api_happy_path() {
        let dir = tempfile::tempdir().expect("tempdir");
        let neural_sock = dir.path().join("neural.sock");
        let provider_sock = dir.path().join("backend.sock");
        std::fs::File::create(&provider_sock).expect("touch provider");

        let rt = tokio::runtime::Runtime::new().expect("rt");
        let _enter = rt.enter();
        let listener = tokio::net::UnixListener::bind(&neural_sock).expect("bind neural");
        let prov = provider_sock.clone();
        let server = rt.spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let Ok(Ok((stream, _))) =
                tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept()).await
            else {
                return;
            };
            let mut stream = stream;
            stream
                .read_exact(&mut [0u8; 2])
                .await
                .expect("riboCipher preamble");
            let mut line = String::new();
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line).await.expect("read");
            let req: serde_json::Value = serde_json::from_str(line.trim()).expect("parse req");
            let id = req
                .get("id")
                .cloned()
                .unwrap_or_else(|| serde_json::json!(0));
            let unix = format!("unix://{}", prov.display());
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "capability": "neural.discovery.test.cap",
                    "primary_socket": unix
                }
            });
            let mut out = serde_json::to_string(&resp).expect("json");
            out.push('\n');
            stream.write_all(out.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
        });

        temp_env::with_vars(
            [
                (
                    "NEURAL_API_SOCKET",
                    Some(neural_sock.to_str().expect("utf8")),
                ),
                ("CAPABILITY_REGISTRY_SOCKET", None::<&str>),
                ("SOCKET_SCAN_DIR", Some(dir.path().to_str().expect("utf8"))),
            ],
            || {
                rt.block_on(async {
                    let p = discover_capability("neural.discovery.test.cap")
                        .await
                        .expect("discovered via neural API");
                    assert_eq!(p.socket, provider_sock);
                    assert_eq!(p.discovered_via, "neural_api");
                });
            },
        );
        server.abort();
    }

    #[test]
    fn discover_capability_legacy_registry_socket() {
        let dir = tempfile::tempdir().expect("tempdir");
        let reg_sock = dir.path().join("legacy_reg.sock");
        let provider_sock = dir.path().join("legacy_prov.sock");
        std::fs::File::create(&provider_sock).expect("touch");

        let rt = tokio::runtime::Runtime::new().expect("rt");
        let _enter = rt.enter();
        let listener = tokio::net::UnixListener::bind(&reg_sock).expect("bind");
        let prov = provider_sock.clone();
        let server = rt.spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
            let Ok(Ok((stream, _))) =
                tokio::time::timeout(std::time::Duration::from_secs(2), listener.accept()).await
            else {
                return;
            };
            let mut stream = stream;
            stream
                .read_exact(&mut [0u8; 2])
                .await
                .expect("riboCipher preamble");
            let mut line = String::new();
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line).await.expect("read");
            let req: serde_json::Value = serde_json::from_str(line.trim()).expect("parse");
            let id = req
                .get("id")
                .cloned()
                .unwrap_or_else(|| serde_json::json!(0));
            let unix = format!("unix://{}", prov.display());
            let resp = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "capability": "legacy.registry.cap",
                    "primary_endpoint": unix
                }
            });
            let mut out = serde_json::to_string(&resp).expect("json");
            out.push('\n');
            stream.write_all(out.as_bytes()).await.expect("write");
            stream.flush().await.expect("flush");
        });

        temp_env::with_vars(
            [
                ("NEURAL_API_SOCKET", None::<&str>),
                (
                    "CAPABILITY_REGISTRY_SOCKET",
                    Some(reg_sock.to_str().expect("utf8")),
                ),
                ("SOCKET_SCAN_DIR", Some(dir.path().to_str().expect("utf8"))),
            ],
            || {
                rt.block_on(async {
                    let p = discover_capability("legacy.registry.cap")
                        .await
                        .expect("legacy registry");
                    assert_eq!(p.socket, provider_sock);
                    assert_eq!(p.discovered_via, "registry");
                });
            },
        );
        server.abort();
    }
}
