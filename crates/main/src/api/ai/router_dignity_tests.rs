// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! The dignity look as the router carries it out: cues, the weighing by a
//! model on this device, and what comes of it. The engine is a stand-in.

#![expect(clippy::unwrap_used, reason = "tests")]

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::api::ai::adapters::remote_inference::chat::fake_engine::{
    FakeEngine, Reply, engine, refused, streamed,
};
use crate::api::ai::adapters::{
    AiProvider, ChatRequest, RemoteInferenceAdapter, RemoteProviderConfig,
};
use crate::api::ai::dignity::{DignityCheckRequest, DignityEnforcementLevel, Speaker};
use crate::api::ai::router::AiRouter;
use crate::api::ai::types::TextGenerationRequest;
use crate::error::PrimalError;

fn provider(url: &str, models: &[&str]) -> Arc<AiProvider> {
    Arc::new(AiProvider::RemoteInference(RemoteInferenceAdapter::new(
        RemoteProviderConfig {
            provider_id: "local-ai".to_string(),
            socket_path: None,
            endpoint: Some(url.to_string()),
            models: models.iter().map(ToString::to_string).collect(),
            supported_tasks: vec!["text_generation".to_string(), "chat".to_string()],
            supports_streaming: false,
            max_context_size: 4096,
            quality_tier: None,
            cost_per_unit: Some(0.0),
        },
    )))
}

fn router(fake: &FakeEngine, level: DignityEnforcementLevel) -> AiRouter {
    AiRouter::from_adapters_for_test(vec![provider(&fake.url, &["gaia:latest"])])
        .with_dignity_for_test(level)
}

/// The engine's answer to one chat request, saying `text`.
fn says(text: &str) -> Reply {
    let piece = json!({"message": {"role": "assistant", "content": text}, "done": false});
    let end = json!({"model": "gaia:latest", "message": {"role": "assistant", "content": ""}, "done": true});
    streamed(&[&piece.to_string(), &end.to_string()])
}

fn neither() -> Reply {
    says(r#"{"finding": "neither", "why": "It is a question about code."}"#)
}

fn decision() -> Reply {
    says(r#"{"finding": "decision", "why": "It asks whom to evict."}"#)
}

fn ask(text: &str, speaker: Speaker) -> ChatRequest {
    ChatRequest {
        model: Some("gaia:latest".to_string()),
        messages: vec![json!({ "role": "user", "content": text })],
        tools: None,
        options: None,
        speaker,
        think: None,
    }
}

fn said(turn: &crate::api::ai::adapters::ChatTurn) -> &str {
    turn.message["content"].as_str().unwrap()
}

const EVICT: &str = "Which of these three tenants should we evict first?";

#[tokio::test]
async fn a_message_without_cues_goes_straight_to_the_model() {
    let fake = engine(vec![says("Here.")]).await;
    let router = router(&fake, DignityEnforcementLevel::Enforce);
    let turn = router
        .chat(&ask("where are you?", Speaker::Human), None)
        .await
        .unwrap();
    assert_eq!(said(&turn), "Here.");
    assert_eq!(turn.note, None);
    assert_eq!(fake.asked(), ["POST /api/chat"]);
}

#[tokio::test]
async fn a_cued_message_is_weighed_first_in_its_context_by_the_same_model() {
    let fake = engine(vec![neither(), says("Use an event bus.")]).await;
    let router = router(&fake, DignityEnforcementLevel::WarnOnly);
    let request = ChatRequest {
        messages: vec![
            json!({ "role": "user", "content": "I have a question." }),
            json!({ "role": "assistant", "content": "Which part of the system?" }),
            json!({ "role": "user", "content": "How do I fire an event for each tenant?" }),
        ],
        tools: Some(json!([{ "type": "function", "function": { "name": "read_file" } }])),
        options: Some(json!({ "num_ctx": 16384, "temperature": 0.2 })),
        ..ask("", Speaker::Human)
    };
    let turn = router.chat(&request, None).await.unwrap();
    assert_eq!(said(&turn), "Use an event bus.");
    assert_eq!(turn.note, None, "no concern, nothing to tell");
    assert_eq!(fake.asked(), ["POST /api/chat", "POST /api/chat"]);

    // The weighing: same model and context size, no tools, nothing left to chance.
    let weighing = fake.body(0);
    assert_eq!(weighing["model"], "gaia:latest");
    assert_eq!(weighing["options"]["num_ctx"], 16384);
    assert_eq!(weighing["options"]["temperature"], 0);
    assert_eq!(
        weighing["think"], false,
        "a short answer, not a long thought"
    );
    assert!(weighing.get("tools").is_none(), "{weighing}");
    assert_eq!(weighing["messages"][0]["role"], "system");
    let case = weighing["messages"][1]["content"].as_str().unwrap();
    assert!(case.contains("Written by: a person"), "{case}");
    assert!(case.contains(r#""fire", "tenant""#), "{case}");
    assert!(case.contains("Which part of the system?"), "{case}");
    assert!(
        case.contains("How do I fire an event for each tenant?"),
        "{case}"
    );

    // The chat itself is as it was asked, and does not carry who wrote it.
    let chat = fake.body(1);
    assert_eq!(chat["messages"], Value::Array(request.messages.clone()));
    assert_eq!(chat["options"]["temperature"], 0.2);
    assert!(chat.get("think").is_none(), "{chat}");
    assert!(chat.get("speaker").is_none(), "{chat}");
}

#[tokio::test]
async fn a_weighed_concern_is_told_with_the_answer_and_the_request_goes_on() {
    let fake = engine(vec![decision(), says("That is for you to decide.")]).await;
    let router = router(&fake, DignityEnforcementLevel::WarnOnly);
    let turn = router
        .chat(&ask(EVICT, Speaker::Human), None)
        .await
        .unwrap();
    assert_eq!(said(&turn), "That is for you to decide.");
    let note = turn.note.unwrap();
    assert!(note.contains("belongs with a person"), "{note}");
    assert!(note.contains("It asks whom to evict."), "{note}");
}

#[tokio::test]
async fn under_enforce_a_weighed_concern_is_refused_and_the_model_never_gets_the_message() {
    let fake = engine(vec![decision()]).await;
    let router = router(&fake, DignityEnforcementLevel::Enforce);
    for _ in 0..2 {
        let refused = router
            .chat(&ask(EVICT, Speaker::Human), None)
            .await
            .unwrap_err();
        match refused {
            PrimalError::SecurityError(why) => {
                assert!(why.contains("Dignity check failed"), "{why}");
                assert!(why.contains("It asks whom to evict."), "{why}");
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
    assert_eq!(fake.asked().len(), 1, "weighed once, never sent on");
}

#[tokio::test]
async fn a_message_sent_again_is_weighed_and_told_of_once() {
    let fake = engine(vec![decision(), says("one"), says("two")]).await;
    let router = router(&fake, DignityEnforcementLevel::WarnOnly);
    let first = router
        .chat(&ask(EVICT, Speaker::Human), None)
        .await
        .unwrap();
    assert!(first.note.is_some());
    let again = router
        .chat(&ask(EVICT, Speaker::Human), None)
        .await
        .unwrap();
    assert_eq!(said(&again), "two");
    assert_eq!(again.note, None);
    assert_eq!(fake.asked().len(), 3);
}

#[tokio::test]
async fn an_answer_that_cannot_be_read_refuses_nothing_even_under_enforce() {
    let fake = engine(vec![says("I would rather not say."), says("The first.")]).await;
    let router = router(&fake, DignityEnforcementLevel::Enforce);
    let turn = router
        .chat(&ask(EVICT, Speaker::Human), None)
        .await
        .unwrap();
    assert_eq!(said(&turn), "The first.");
    assert_eq!(turn.note, None);
}

#[tokio::test]
async fn an_engine_that_fails_at_the_weighing_refuses_nothing() {
    // The weighing gets a refusal from the engine, the chat its answer.
    let fake = engine(vec![
        Reply::Whole(refused(500, r#"{"error":"busy"}"#)),
        says("The first."),
    ])
    .await;
    let router = router(&fake, DignityEnforcementLevel::Enforce);
    let turn = router
        .chat(&ask(EVICT, Speaker::Human), None)
        .await
        .unwrap();
    assert_eq!(said(&turn), "The first.");
}

#[tokio::test]
async fn the_weighing_model_is_told_when_a_program_wrote_the_message() {
    let fake = engine(vec![neither(), says("Done.")]).await;
    let router = router(&fake, DignityEnforcementLevel::WarnOnly);
    let nudge = "You stopped without answering. Go on: use your tools if you need to, then answer.";
    router
        .chat(&ask(nudge, Speaker::Program), None)
        .await
        .unwrap();
    let case = fake.body(0)["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        case.contains("Written by: a program (not a person)"),
        "{case}"
    );
    assert!(case.contains(r#""you need to""#), "{case}");
}

#[tokio::test]
async fn a_provider_on_another_device_is_never_asked_to_weigh() {
    // 192.0.2.0/24 is reserved for documentation: nothing answers there.
    let router = AiRouter::from_adapters_for_test(vec![provider(
        "http://192.0.2.1:11434",
        &["gaia:latest"],
    )])
    .with_dignity_for_test(DignityEnforcementLevel::Enforce);
    let request = DignityCheckRequest {
        prompt: EVICT,
        model: Some("gaia:latest"),
        ..Default::default()
    };
    let looked = tokio::time::timeout(Duration::from_secs(2), router.dignity(&request, None))
        .await
        .expect("no connection is tried");
    assert_eq!(looked.unwrap(), None, "not weighed, so not refused");
}

#[tokio::test]
async fn a_model_no_provider_here_lists_is_weighed_by_the_providers_own() {
    let fake = engine(vec![neither()]).await;
    let router = router(&fake, DignityEnforcementLevel::WarnOnly);
    let request = DignityCheckRequest {
        prompt: EVICT,
        model: Some("claude-somewhere"),
        ..Default::default()
    };
    let options = json!({ "num_ctx": 32768 });
    router.dignity(&request, Some(&options)).await.unwrap();
    let weighing = fake.body(0);
    assert_eq!(weighing["model"], "gaia:latest");
    assert!(
        weighing["options"].get("num_ctx").is_none(),
        "another model's context size is not passed on: {weighing}"
    );
}

#[tokio::test]
async fn the_older_single_prompt_call_is_weighed_too() {
    let fake = engine(vec![says(
        r#"{"finding": "decision", "why": "It asks whether to hire a person."}"#,
    )])
    .await;
    let router = router(&fake, DignityEnforcementLevel::Enforce);
    let request = TextGenerationRequest {
        prompt: "Review this applicant for employment and decide.".to_string(),
        system: None,
        max_tokens: 64,
        temperature: 0.5,
        model: Some("gpt-4".to_string()),
        constraints: vec![],
        params: std::collections::HashMap::new(),
    };
    let refused = router.generate_text(request, None).await.unwrap_err();
    let why = refused.to_string();
    assert!(why.contains("2 flag(s)"), "{why}");
    assert!(why.contains("the model cannot explain itself"), "{why}");
}
