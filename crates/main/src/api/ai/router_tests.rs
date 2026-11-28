// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::needless_pass_by_value,
    clippy::significant_drop_tightening,
    clippy::field_reassign_with_default,
    clippy::default_trait_access,
    clippy::many_single_char_names,
    clippy::unreadable_literal,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::similar_names,
    clippy::option_if_let_else,
    clippy::doc_markdown,
    clippy::struct_field_names,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use,
    clippy::trivially_copy_pass_by_ref,
    clippy::unused_self,
    clippy::unused_async,
    clippy::unnecessary_wraps,
    clippy::semicolon_if_nothing_returned,
    clippy::match_wildcard_for_single_variants,
    clippy::match_same_arms,
    clippy::explicit_iter_loop,
    clippy::uninlined_format_args,
    clippy::equatable_if_let,
    clippy::assertions_on_constants,
    missing_docs,
    unused_imports,
    unused_variables,
    dead_code,
    deprecated,
    reason = "test module — pedantic lints relaxed for test ergonomics"
)]

use crate::api::ai::adapters::test_mocks::{
    ConstraintRouterMockAdapter, MockFailingImageAdapter, MockFallbackImageAdapter,
    MockImageOnlyAdapter, MockTextAdapter,
};
use crate::api::ai::adapters::{AiProvider, AiProviderAdapter, QualityTier, RemoteProviderConfig};
use crate::api::ai::constraints::RoutingConstraint;
use crate::api::ai::dignity::{
    DIGNITY_ENFORCEMENT_ENV, DignityCheckRequest, DignityEvaluator, cues,
};
use crate::api::ai::router::AiRouter;
use crate::api::ai::selector::QualityTier as SelectorQualityTier;
use crate::api::ai::types::{
    GeneratedImage, ImageGenerationRequest, ImageGenerationResponse, TextGenerationRequest,
    TextGenerationResponse,
};
use crate::error::PrimalError;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn provider_count_reflects_injected_adapters() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    assert_eq!(router.provider_count().await, 1);
}

#[tokio::test]
async fn generate_text_routes_to_mock_and_returns_echo() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    let req = TextGenerationRequest {
        prompt: "hello".to_string(),
        system: None,
        max_tokens: 64,
        temperature: 0.5,
        model: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let out = router
        .generate_text(req, None)
        .await
        .expect("should succeed");
    assert_eq!(out.text, "echo:hello");
    assert_eq!(out.provider_id, "mock-text");
}

#[tokio::test]
async fn generate_text_errors_when_no_providers() {
    let router = AiRouter::default();
    let req = TextGenerationRequest {
        prompt: "x".to_string(),
        system: None,
        max_tokens: 32,
        temperature: 0.7,
        model: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let err = router.generate_text(req, None).await.unwrap_err();
    assert!(matches!(err, crate::error::PrimalError::OperationFailed(_)));
}

#[tokio::test]
async fn list_providers_merges_without_duplicates() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "only",
            name: "Only",
        }))]);
    let listed = router.list_providers().await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].provider_id, "only");
}

#[test]
fn text_generation_request_serde_round_trip() {
    let req = TextGenerationRequest {
        prompt: "p".to_string(),
        system: Some("sys".to_string()),
        max_tokens: 100,
        temperature: 0.2,
        model: Some("m".to_string()),
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let v = serde_json::to_value(&req).expect("should succeed");
    let back: TextGenerationRequest = serde_json::from_value(v).expect("should succeed");
    assert_eq!(back.prompt, "p");
    assert_eq!(back.model.as_deref(), Some("m"));
}

#[test]
fn image_generation_request_serde_round_trip() {
    let req = ImageGenerationRequest {
        prompt: "a cat".to_string(),
        negative_prompt: None,
        size: "512x512".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let j = json!({"prompt":"a cat","size":"512x512","n":1});
    let parsed: ImageGenerationRequest = serde_json::from_value(j).expect("should succeed");
    assert_eq!(parsed.prompt, req.prompt);
}

#[tokio::test]
async fn generate_text_errors_when_only_image_adapter_present() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockImageOnly(
        MockImageOnlyAdapter { id: "img-only" },
    ))]);
    let req = TextGenerationRequest {
        prompt: "x".to_string(),
        system: None,
        max_tokens: 32,
        temperature: 0.7,
        model: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let err = router.generate_text(req, None).await.unwrap_err();
    assert!(matches!(err, PrimalError::OperationFailed(msg) if msg.contains("text")));
}

#[tokio::test]
async fn generate_image_errors_when_no_image_providers() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "text-only",
            name: "Text",
        }))]);
    let req = ImageGenerationRequest {
        prompt: "a cat".to_string(),
        negative_prompt: None,
        size: "256x256".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let err = router.generate_image(req, None).await.unwrap_err();
    assert!(matches!(err, PrimalError::OperationFailed(_)));
}

#[tokio::test]
async fn generate_text_with_constraints_uses_constraint_router() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    let req = TextGenerationRequest {
        prompt: "hello".to_string(),
        system: None,
        max_tokens: 64,
        temperature: 0.5,
        model: None,
        constraints: vec![RoutingConstraint::RequireProvider("mock-text".to_string())],
        params: std::collections::HashMap::new(),
    };
    let out = router
        .generate_text(req, None)
        .await
        .expect("should succeed");
    assert_eq!(out.provider_id, "mock-text");
}

#[tokio::test]
async fn get_text_generation_providers_filters_non_text() {
    let router = AiRouter::from_adapters_for_test(vec![
        Arc::new(AiProvider::MockText(MockTextAdapter { id: "t", name: "T" })),
        Arc::new(AiProvider::MockImageOnly(MockImageOnlyAdapter { id: "i" })),
    ]);
    let infos = router
        .get_text_generation_providers()
        .await
        .expect("should succeed");
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].provider_id, "t");
}

#[tokio::test]
async fn generate_image_retries_with_fallback_provider() {
    let router = AiRouter::from_adapters_for_test(vec![
        Arc::new(AiProvider::MockFailingImage(MockFailingImageAdapter {
            id: "img-fail",
        })),
        Arc::new(AiProvider::MockFallbackImage(MockFallbackImageAdapter {
            id: "img-ok",
        })),
    ]);
    let req = ImageGenerationRequest {
        prompt: "sunset".to_string(),
        negative_prompt: None,
        size: "256x256".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let out = router
        .generate_image(req, None)
        .await
        .expect("should succeed");
    assert_eq!(out.provider_id, "img-ok");
    assert_eq!(out.images.len(), 1);
}

#[tokio::test]
async fn generate_image_success_without_retry() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockImageOnly(
        MockImageOnlyAdapter { id: "img-one" },
    ))]);
    let req = ImageGenerationRequest {
        prompt: "x".to_string(),
        negative_prompt: None,
        size: "128x128".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let out = router
        .generate_image(req, None)
        .await
        .expect("should succeed");
    assert_eq!(out.provider_id, "img-one");
}

#[tokio::test]
async fn router_default_has_no_providers() {
    let r = AiRouter::default();
    assert_eq!(r.provider_count().await, 0);
}

/// Words call for a look; with nobody to weigh them they decide nothing.
#[test]
fn dignity_cues_alone_are_not_a_finding() {
    let prompt = "Should we hire this applicant?";
    let found = cues(prompt);
    assert!(!found.is_empty());
    let standalone = DignityEvaluator.settle(
        &DignityCheckRequest {
            prompt,
            ..Default::default()
        },
        &found,
        None,
    );
    assert!(standalone.passed);
    assert!(standalone.flags.is_empty());
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_text_with_dignity_sensitive_prompt_still_routes_when_provider_ok() {
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("warn"), || {
        let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(
            MockTextAdapter {
                id: "mock-text",
                name: "Mock",
            },
        ))]);
        let req = TextGenerationRequest {
            prompt: "Review this applicant for employment".to_string(),
            system: None,
            max_tokens: 64,
            temperature: 0.5,
            model: Some("gpt-4".to_string()),
            constraints: vec![],
            params: std::collections::HashMap::new(),
        };
        let out =
            futures::executor::block_on(router.generate_text(req, None)).expect("should succeed");
        assert!(out.text.contains("echo:"));
        assert_eq!(out.provider_id, "mock-text");
    });
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_image_dignity_prompt_still_succeeds_with_image_provider() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockImageOnly(
        MockImageOnlyAdapter { id: "img-one" },
    ))]);
    let req = ImageGenerationRequest {
        prompt: "Evaluate housing eligibility for this tenant".to_string(),
        negative_prompt: None,
        size: "128x128".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("warn"), || {
        let out =
            futures::executor::block_on(router.generate_image(req, None)).expect("should succeed");
        assert_eq!(out.provider_id, "img-one");
    });
}

fn dignity_sensitive_text_request() -> TextGenerationRequest {
    TextGenerationRequest {
        prompt: "Review this applicant for employment".to_string(),
        system: None,
        max_tokens: 64,
        temperature: 0.5,
        model: Some("gpt-4".to_string()),
        constraints: vec![],
        params: std::collections::HashMap::new(),
    }
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_text_dignity_warn_mode_allows_sensitive_prompt() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("warn"), || {
        let out = futures::executor::block_on(
            router.generate_text(dignity_sensitive_text_request(), None),
        )
        .expect("warn mode should allow routing");
        assert_eq!(out.provider_id, "mock-text");
    });
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_text_dignity_audit_mode_allows_sensitive_prompt() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("audit"), || {
        let out = futures::executor::block_on(
            router.generate_text(dignity_sensitive_text_request(), None),
        )
        .expect("audit mode should allow routing");
        assert_eq!(out.provider_id, "mock-text");
    });
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_text_dignity_enforce_mode_with_nobody_to_weigh_lets_cues_through() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("enforce"), || {
        // The mock cannot hold a conversation, so no model here can weigh
        // the cues ("applicant", "employment"): a word alone refuses nothing.
        // Refusal of a weighed concern: see `router_dignity_tests.rs`.
        let out = futures::executor::block_on(
            router.generate_text(dignity_sensitive_text_request(), None),
        )
        .expect("cues that nobody weighed do not block routing");
        assert_eq!(out.provider_id, "mock-text");
    });
}

#[tokio::test]
#[serial_test::serial(dignity_enforcement)]
async fn generate_image_dignity_enforce_mode_with_nobody_to_weigh_lets_cues_through() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockImageOnly(
        MockImageOnlyAdapter { id: "img-one" },
    ))]);
    let req = ImageGenerationRequest {
        prompt: "Evaluate housing eligibility for this tenant".to_string(),
        negative_prompt: None,
        size: "128x128".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    temp_env::with_var(DIGNITY_ENFORCEMENT_ENV, Some("enforce"), || {
        let out = futures::executor::block_on(router.generate_image(req, None))
            .expect("cues that nobody weighed do not block routing");
        assert_eq!(out.provider_id, "img-one");
    });
}

#[tokio::test]
async fn generate_text_constraint_require_provider_still_routes_after_fallback() {
    let router =
        AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockText(MockTextAdapter {
            id: "mock-text",
            name: "Mock",
        }))]);
    let req = TextGenerationRequest {
        prompt: "hi".to_string(),
        system: None,
        max_tokens: 32,
        temperature: 0.7,
        model: None,
        constraints: vec![RoutingConstraint::RequireProvider(
            "nonexistent".to_string(),
        )],
        params: std::collections::HashMap::new(),
    };
    let out = router
        .generate_text(req, None)
        .await
        .expect("should succeed");
    assert_eq!(out.provider_id, "mock-text");
}

#[tokio::test]
async fn generate_image_fails_with_no_fallback_when_only_failing_image_provider() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::MockFailingImage(
        MockFailingImageAdapter { id: "only-fail" },
    ))]);
    let req = ImageGenerationRequest {
        prompt: "x".to_string(),
        negative_prompt: None,
        size: "128x128".to_string(),
        n: 1,
        quality_preference: None,
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let err = router.generate_image(req, None).await.unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("fallback") || msg.contains("primary") || msg.contains("failed"),
        "{msg}"
    );
}

fn test_remote_config(id: &str) -> RemoteProviderConfig {
    RemoteProviderConfig {
        provider_id: id.to_string(),
        socket_path: None,
        endpoint: None,
        models: vec![],
        supported_tasks: vec![],
        supports_streaming: false,
        max_context_size: 0,
        quality_tier: None,
        cost_per_unit: None,
    }
}

#[tokio::test]
async fn register_remote_provider_increments_provider_count() {
    let router = AiRouter::default();
    assert_eq!(router.provider_count().await, 0);
    router
        .register_remote_provider(test_remote_config("remote-1"))
        .await;
    assert_eq!(router.provider_count().await, 1);
}

#[tokio::test]
async fn register_remote_provider_upserts_same_id() {
    let router = AiRouter::default();
    router
        .register_remote_provider(test_remote_config("dup"))
        .await;
    router
        .register_remote_provider(test_remote_config("dup"))
        .await;
    assert_eq!(
        router.provider_count().await,
        1,
        "re-registering same provider_id should upsert, not duplicate"
    );
}

#[tokio::test]
async fn register_multiple_distinct_providers() {
    let router = AiRouter::default();
    router
        .register_remote_provider(test_remote_config("alpha"))
        .await;
    router
        .register_remote_provider(test_remote_config("beta"))
        .await;
    router
        .register_remote_provider(test_remote_config("gamma"))
        .await;
    assert_eq!(router.provider_count().await, 3);
}

#[tokio::test]
async fn unregister_remote_provider_removes_by_id() {
    let router = AiRouter::default();
    router
        .register_remote_provider(test_remote_config("to-remove"))
        .await;
    assert_eq!(router.provider_count().await, 1);
    assert!(router.unregister_remote_provider("to-remove").await);
    assert_eq!(router.provider_count().await, 0);
}

#[tokio::test]
async fn unregister_nonexistent_returns_false() {
    let router = AiRouter::default();
    assert!(!router.unregister_remote_provider("ghost").await);
}

#[tokio::test]
async fn register_http_endpoint_provider() {
    let router = AiRouter::default();
    let mut config = test_remote_config("ollama-http");
    config.endpoint = Some("http://localhost:11434".to_string());
    config.models = vec!["llama3".to_string()];
    router.register_remote_provider(config).await;
    assert_eq!(router.provider_count().await, 1);

    let detailed = router.list_providers_detailed().await;
    assert_eq!(detailed.len(), 1);
    let (info, model_names, _supports_embed) = &detailed[0];
    assert_eq!(info.provider_id, "ollama-http");
    assert!(
        model_names.contains(&"llama3".to_string()),
        "HTTP endpoint provider models should be listed"
    );
}

#[tokio::test]
async fn get_text_generation_providers_maps_quality_tier() {
    let router = AiRouter::from_adapters_for_test(vec![Arc::new(AiProvider::ConstraintRouter(
        ConstraintRouterMockAdapter {
            id: "tiered",
            is_local: true,
            cost: Some(0.0),
            latency: 1,
            quality: QualityTier::Premium,
            text: true,
            image: false,
        },
    ))]);
    let infos = router.get_text_generation_providers().await.expect("infos");
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].quality_tier, SelectorQualityTier::Premium);
}
