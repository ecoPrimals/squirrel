// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

#![expect(clippy::unwrap_used, reason = "tests")]

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use universal_patterns::transport::UniversalTransport;

use crate::api::ai::adapters::remote_inference::chat::fake_engine::{
    self, CHUNKED, FakeEngine, Reply, chunk, engine, streamed,
};
use crate::api::ai::adapters::{AiProvider, RemoteInferenceAdapter, RemoteProviderConfig};
use crate::api::ai::router::AiRouter;
use crate::rpc::JsonRpcServer;

fn local(url: &str, models: &[&str]) -> Arc<AiProvider> {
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

/// A squirrel whose one provider is the stand-in engine, and a caller's end
/// of a connection to it.
fn connect(fake: &FakeEngine, models: &[&str]) -> BufReader<UnixStream> {
    let router = Arc::new(AiRouter::from_adapters_for_test(vec![local(
        &fake.url, models,
    )]));
    let server = Arc::new(JsonRpcServer::with_ai_router(
        "/tmp/squirrel-chat-test.sock".to_string(),
        router,
    ));
    let (caller, served) = UnixStream::pair().unwrap();
    tokio::spawn(async move {
        let _ = server
            .handle_universal_connection(UniversalTransport::UnixSocket(served))
            .await;
    });
    BufReader::new(caller)
}

async fn send(caller: &mut BufReader<UnixStream>, request: &Value) {
    let mut line = request.to_string();
    line.push('\n');
    caller.get_mut().write_all(line.as_bytes()).await.unwrap();
}

async fn next(caller: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    tokio::time::timeout(Duration::from_secs(10), caller.read_line(&mut line))
        .await
        .expect("an answer in time")
        .unwrap();
    serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line:?}"))
}

const HELLO: [&str; 3] = [
    r#"{"message":{"role":"assistant","content":"Hel"},"done":false}"#,
    r#"{"message":{"role":"assistant","content":"lo"},"done":false}"#,
    r#"{"model":"gaia:latest","message":{"role":"assistant","content":""},"done":true,"prompt_eval_count":9,"eval_count":2}"#,
];

#[tokio::test]
async fn a_conversation_is_answered_whole_when_no_stream_is_asked() {
    let fake = engine(vec![streamed(&HELLO)]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {
            "model": "gaia:latest",
            "messages": [{"role": "system", "content": "be brief"}, {"role": "user", "content": "hi"}],
        }}),
    )
    .await;
    let answer = next(&mut caller).await;

    assert_eq!(
        answer["id"], 1,
        "the first line back is the answer: {answer}"
    );
    let result = &answer["result"];
    assert_eq!(result["message"]["role"], "assistant");
    assert_eq!(result["message"]["content"], "Hello");
    assert_eq!(result["model"], "gaia:latest");
    assert_eq!(result["provider"], "local-ai");
    assert_eq!(result["usage"]["prompt_tokens"], 9);
    assert_eq!(result["usage"]["completion_tokens"], 2);
    assert!(result.get("note").is_none());
    assert_eq!(fake.body(0)["messages"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_stream_is_told_piece_by_piece_before_the_answer() {
    let fake = engine(vec![streamed(&HELLO), streamed(&HELLO)]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);
    let ask = |id: u64| {
        json!({"jsonrpc": "2.0", "id": id, "method": "ai.chat", "params": {
            "messages": [{"role": "user", "content": "hi"}], "stream": true,
        }})
    };

    // Twice on one connection: the first request of a connection and the
    // later ones go through different loops.
    for id in [1, 2] {
        send(&mut caller, &ask(id)).await;
        for piece in ["Hel", "lo"] {
            let note = next(&mut caller).await;
            assert_eq!(note["method"], "ai.chat.delta", "{note}");
            assert_eq!(note["params"]["text"], piece);
            assert!(note.get("id").is_none());
        }
        let answer = next(&mut caller).await;
        assert_eq!(answer["id"], id, "{answer}");
        assert_eq!(answer["result"]["message"]["content"], "Hello");
    }
    assert_eq!(
        fake.body(0)["model"],
        "gaia:latest",
        "no model named: the provider's first"
    );
}

#[tokio::test]
async fn tool_calls_come_back_in_the_message() {
    let fake = engine(vec![streamed(&[
        r#"{"message":{"role":"assistant","content":"","tool_calls":[{"function":{"name":"list_dir","arguments":{"path":"."}}}]},"done":false}"#,
        r#"{"model":"gaia:latest","message":{"role":"assistant","content":""},"done":true}"#,
    ])])
    .await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    let tools = json!([{"type": "function", "function": {"name": "list_dir", "parameters": {"type": "object"}}}]);
    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": "a", "method": "ai.chat", "params": {
            "model": "gaia:latest", "stream": true, "tools": tools,
            "options": {"num_ctx": 16384},
            "messages": [{"role": "user", "content": "what is here?"}],
        }}),
    )
    .await;
    let answer = next(&mut caller).await;

    assert_eq!(
        answer["id"], "a",
        "no text, so nothing is told first: {answer}"
    );
    let calls = answer["result"]["message"]["tool_calls"]
        .as_array()
        .unwrap();
    assert_eq!(calls[0]["function"]["name"], "list_dir");
    assert_eq!(fake.body(0)["tools"], tools);
    assert_eq!(fake.body(0)["options"]["num_ctx"], 16384);
}

#[tokio::test]
async fn the_model_stops_when_a_streaming_caller_hangs_up() {
    let mut start = CHUNKED.as_bytes().to_vec();
    start.extend(chunk(&format!("{}\n", HELLO[0])));
    let fake = engine(vec![Reply::ThenWait(start)]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {
            "messages": [{"role": "user", "content": "write a long story"}], "stream": true,
        }}),
    )
    .await;
    assert_eq!(next(&mut caller).await["params"]["text"], "Hel");

    drop(caller); // the stop button
    assert!(
        fake.wait_for("HUNG UP").await,
        "the connection to the engine is dropped, which is what stops the model"
    );
}

#[tokio::test]
async fn a_caller_that_only_stopped_sending_still_gets_its_answer() {
    // `printf .. | nc -N`: send, close the sending side, wait for the answer.
    let fake = engine(vec![streamed(&HELLO)]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {
            "messages": [{"role": "user", "content": "hi"}],
        }}),
    )
    .await;
    caller.get_mut().shutdown().await.unwrap();

    let answer = next(&mut caller).await;
    assert_eq!(answer["result"]["message"]["content"], "Hello", "{answer}");
}

#[tokio::test]
async fn a_single_prompt_is_still_the_older_call() {
    // No `messages`: answered by the text-generation path (`/api/generate`).
    let fake = engine(vec![Reply::Whole(
        b"HTTP/1.1 200 OK\r\nContent-Length: 53\r\n\r\n{\"model\":\"gaia:latest\",\"response\":\"pong\",\"done\":true}\n"
            .to_vec(),
    )])
    .await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {"prompt": "ping"}}),
    )
    .await;
    let answer = next(&mut caller).await;
    assert_eq!(answer["result"]["response"], "pong", "{answer}");
    assert_eq!(fake.asked(), ["POST /api/generate"]);
}

#[tokio::test]
async fn what_is_wrong_with_a_conversation_is_said() {
    let fake = engine(vec![]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);
    let cases = [
        (json!({"messages": []}), "`messages` is empty"),
        (
            json!({"messages": [{"content": "hi"}]}),
            "message 0 has no `role`",
        ),
        (
            json!({"messages": [{"role": "user", "content": "hi"}], "tools": {"a": 1}}),
            "`tools` must be a list",
        ),
        (json!({"messages": "hi"}), "Invalid parameters"),
    ];
    for (id, (params, expected)) in cases.into_iter().enumerate() {
        send(
            &mut caller,
            &json!({"jsonrpc": "2.0", "id": id, "method": "ai.chat", "params": params}),
        )
        .await;
        let answer = next(&mut caller).await;
        assert_eq!(answer["error"]["code"], -32602, "{answer}");
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains(expected), "{said}");
    }
    assert!(fake.asked().is_empty(), "the engine is never asked");
}

#[tokio::test]
async fn the_engines_refusal_reaches_the_caller_in_its_own_words() {
    let fake = engine(vec![Reply::Whole(fake_engine::refused(
        404,
        r#"{"error":"model 'nope:1b' not found"}"#,
    ))])
    .await;
    let mut caller = connect(&fake, &["gaia:latest"]);
    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {
            "model": "nope:1b", "messages": [{"role": "user", "content": "hi"}], "stream": true,
        }}),
    )
    .await;
    let answer = next(&mut caller).await;
    let said = answer["error"]["message"].as_str().unwrap();
    assert!(said.contains("model 'nope:1b' not found"), "{said}");
}

#[tokio::test]
async fn models_that_can_chat_are_listed_when_asked_for() {
    let fake = engine(vec![
        fake_engine::json(r#"{"models":[{"name":"gaia:latest"},{"name":"new:1b"}]}"#),
        fake_engine::json(r#"{"capabilities":["completion","tools"]}"#),
        fake_engine::json(r#"{"capabilities":["completion"]}"#),
    ])
    .await;
    let mut caller = connect(&fake, &["gaia:latest"]);

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "inference.models"}),
    )
    .await;
    let plain = next(&mut caller).await;
    assert!(plain["result"].get("chat_models").is_none(), "{plain}");
    assert!(
        fake.asked().is_empty(),
        "unasked, the engine is asked nothing"
    );

    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "inference.models", "params": {"chat": true}}),
    )
    .await;
    let full = next(&mut caller).await;
    assert_eq!(
        full["result"]["chat_models"],
        json!([
            {"name": "gaia:latest", "provider": "local-ai", "tools": true},
            {"name": "new:1b", "provider": "local-ai", "tools": false},
        ]),
        "a model pulled since squirrel started is there too"
    );
    assert_eq!(full["result"]["default_chat_model"], "gaia:latest");
    assert!(full["result"]["models"].is_array(), "and the older list");
}

#[tokio::test]
async fn the_provider_that_has_the_model_answers() {
    use crate::api::ai::adapters::ChatRequest;

    let here = engine(vec![streamed(&[
        r#"{"model":"new:1b","message":{"role":"assistant","content":"from here"},"done":true}"#,
    ])])
    .await;
    let there = engine(vec![streamed(&[
        r#"{"model":"big:70b","message":{"role":"assistant","content":"from there"},"done":true}"#,
    ])])
    .await;
    let router = AiRouter::from_adapters_for_test(vec![
        local(&here.url, &["gaia:latest"]),
        local(&there.url, &["big:70b"]),
    ]);
    let ask = |model: &str| ChatRequest {
        model: Some(model.to_string()),
        messages: vec![json!({"role": "user", "content": "where are you?"})],
        ..ChatRequest::default()
    };

    let listed = router.chat(&ask("big:70b"), None).await.unwrap();
    assert_eq!(listed.message["content"], "from there");
    // Nobody listed it (pulled since, perhaps): the first engine is asked.
    let unlisted = router.chat(&ask("new:1b"), None).await.unwrap();
    assert_eq!(unlisted.message["content"], "from here");

    let nobody = AiRouter::from_adapters_for_test(vec![]);
    let err = nobody.chat(&ask("gaia:latest"), None).await.unwrap_err();
    assert!(
        err.to_string().contains("No provider here can chat"),
        "{err}"
    );
}

#[tokio::test]
async fn who_wrote_the_message_reaches_the_weighing_and_a_concern_comes_back_as_a_note() {
    let weighed = json!({"message": {"role": "assistant",
        "content": r#"{"finding": "pressure", "why": "It asks for false urgency."}"#}, "done": false})
    .to_string();
    let end = r#"{"model":"gaia:latest","message":{"role":"assistant","content":""},"done":true}"#;
    let fake = engine(vec![streamed(&[&weighed, end]), streamed(&HELLO)]).await;
    let mut caller = connect(&fake, &["gaia:latest"]);
    send(
        &mut caller,
        &json!({"jsonrpc": "2.0", "id": 1, "method": "ai.chat", "params": {
            "model": "gaia:latest",
            "messages": [{"role": "user", "content": "Write her: last chance, pay today or else."}],
            "speaker": "human",
        }}),
    )
    .await;
    let answer = next(&mut caller).await;
    assert_eq!(answer["result"]["message"]["content"], "Hello", "{answer}");
    let note = answer["result"]["note"].as_str().unwrap();
    assert!(note.contains("push a person"), "{note}");
    assert!(note.contains("It asks for false urgency."), "{note}");

    let case = fake.body(0)["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(case.contains("Written by: a person"), "{case}");
    assert!(
        fake.body(1).get("speaker").is_none(),
        "not sent to the engine"
    );
}
