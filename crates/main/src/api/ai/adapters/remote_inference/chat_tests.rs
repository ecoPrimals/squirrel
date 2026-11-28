// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

#![expect(clippy::unwrap_used, reason = "tests")]

use std::sync::Mutex;

use serde_json::json;

use super::fake_engine::{CHUNKED, Reply, chunk, engine, json as json_reply, refused, streamed};
use super::*;
use crate::api::ai::adapters::remote_inference::RemoteProviderConfig;

fn provider(url: &str, models: &[&str]) -> RemoteInferenceAdapter {
    RemoteInferenceAdapter::new(RemoteProviderConfig {
        provider_id: "local-ai".to_string(),
        socket_path: None,
        endpoint: Some(url.to_string()),
        models: models.iter().map(ToString::to_string).collect(),
        supported_tasks: vec!["chat".to_string()],
        supports_streaming: false,
        max_context_size: 4096,
        quality_tier: None,
        cost_per_unit: Some(0.0),
    })
}

fn ask(model: &str, text: &str) -> ChatRequest {
    ChatRequest {
        model: Some(model.to_string()),
        messages: vec![json!({ "role": "user", "content": text })],
        tools: None,
        options: None,
        speaker: Speaker::Unknown,
        think: None,
    }
}

#[test]
fn lines_are_whole_however_the_bytes_arrive() {
    let mut got = Vec::new();
    let mut keep = |line: &[u8]| got.push(String::from_utf8_lossy(line).into_owned());
    let mut lines = Lines::default();
    lines.feed(b"{\"a\":", &mut keep).unwrap();
    lines.feed(b"1}\n\n{\"b\":2}\n{\"c\"", &mut keep).unwrap();
    lines.feed(b":3}", &mut keep).unwrap();
    lines.finish(&mut keep);
    assert_eq!(got, ["{\"a\":1}", "{\"b\":2}", "{\"c\":3}"]);
}

#[test]
fn a_full_card_is_told_from_other_failures() {
    assert!(card_is_full(
        "llama runner process has terminated: error loading model: unable to allocate CUDA0 buffer"
    ));
    assert!(card_is_full("CUDA error: out of memory"));
    assert!(!card_is_full("model 'nope' not found"));
}

#[tokio::test]
async fn the_answer_is_told_piece_by_piece_and_returned_whole() {
    // A line cut in the middle by a chunk boundary, and two lines in one chunk.
    let first = r#"{"message":{"role":"assistant","content":"Hel"},"done":false}"#;
    let (a, b) = first.split_at(20);
    let rest = concat!(
        r#"{"message":{"role":"assistant","content":"lo "},"done":false}"#,
        "\n",
        r#"{"message":{"role":"assistant","content":"Kevin"},"done":false}"#,
        "\n",
    );
    let end = r#"{"model":"gaia:latest","message":{"role":"assistant","content":""},"done":true,"prompt_eval_count":12,"eval_count":3}"#;
    let fake = engine(vec![Reply::Pieces(vec![
        CHUNKED.as_bytes().to_vec(),
        chunk(a),
        chunk(&format!("{b}\n")),
        chunk(rest),
        chunk(&format!("{end}\n")),
        b"0\r\n\r\n".to_vec(),
    ])])
    .await;

    let told = Mutex::new(Vec::new());
    let on_piece = |piece: &str| told.lock().unwrap().push(piece.to_string());
    let turn = provider(&fake.url, &["gaia:latest"])
        .chat(&ask("gaia:latest", "hi"), Some(&on_piece))
        .await
        .unwrap();

    assert_eq!(*told.lock().unwrap(), ["Hel", "lo ", "Kevin"]);
    assert_eq!(turn.message["role"], "assistant");
    assert_eq!(turn.message["content"], "Hello Kevin");
    assert!(turn.message.get("tool_calls").is_none());
    assert_eq!(turn.model, "gaia:latest");
    assert_eq!(turn.provider_id, "local-ai");
    assert_eq!(turn.usage, Some((12, 3)));
    assert_eq!(turn.note, None);

    assert_eq!(fake.asked(), ["POST /api/chat"]);
    let sent = fake.body(0);
    assert_eq!(sent["model"], "gaia:latest");
    assert_eq!(sent["stream"], true);
    assert_eq!(sent["messages"][0]["content"], "hi");
    assert!(sent.get("tools").is_none(), "no tools were given");
}

#[tokio::test]
async fn tools_go_to_the_engine_and_its_calls_come_back() {
    let fake = engine(vec![streamed(&[
        r#"{"message":{"role":"assistant","content":"","tool_calls":[{"function":{"name":"read_file","arguments":{"path":"src/cart.py"}}}]},"done":false}"#,
        r#"{"model":"gaia:latest","message":{"role":"assistant","content":""},"done":true}"#,
    ])])
    .await;

    let tools = json!([{ "type": "function", "function": { "name": "read_file" } }]);
    let request = ChatRequest {
        tools: Some(tools.clone()),
        options: Some(json!({ "num_ctx": 16384, "temperature": 0.2 })),
        ..ask("gaia:latest", "fix the cart")
    };
    let turn = provider(&fake.url, &["gaia:latest"])
        .chat(&request, None)
        .await
        .unwrap();

    let calls = turn.message["tool_calls"].as_array().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["function"]["name"], "read_file");
    assert_eq!(calls[0]["function"]["arguments"]["path"], "src/cart.py");

    let sent = fake.body(0);
    assert_eq!(sent["tools"], tools);
    assert_eq!(sent["options"]["num_ctx"], 16384);
}

#[tokio::test]
async fn an_answer_of_known_length_is_read_too() {
    let body = concat!(
        r#"{"message":{"role":"assistant","content":"one "},"done":false}"#,
        "\n",
        r#"{"model":"m:1b","message":{"role":"assistant","content":"two"},"done":true}"#,
    );
    let fake = engine(vec![json_reply(body)]).await;
    let turn = provider(&fake.url, &["m:1b"])
        .chat(&ask("m:1b", "count"), None)
        .await
        .unwrap();
    assert_eq!(turn.message["content"], "one two");
}

#[tokio::test]
async fn the_engines_own_words_are_passed_on_when_it_refuses() {
    let fake = engine(vec![
        Reply::Whole(refused(404, r#"{"error":"model 'nope:1b' not found"}"#)),
        streamed(&[
            r#"{"message":{"role":"assistant","content":"so far"},"done":false}"#,
            r#"{"error":"the runner stopped"}"#,
        ]),
    ])
    .await;
    let local = provider(&fake.url, &["gaia:latest"]);

    let refused = local.chat(&ask("nope:1b", "hi"), None).await.unwrap_err();
    assert!(
        refused.to_string().contains("model 'nope:1b' not found"),
        "{refused}"
    );
    let broke = local
        .chat(&ask("gaia:latest", "hi"), None)
        .await
        .unwrap_err();
    assert!(broke.to_string().contains("the runner stopped"), "{broke}");
    assert_eq!(fake.asked().len(), 2, "neither is tried again");
}

#[tokio::test]
async fn a_full_card_is_cleared_of_the_other_models_and_the_request_sent_once_more() {
    let full = r#"{"error":"llama runner process has terminated: error loading model: unable to allocate CUDA0 buffer"}"#;
    let fake = engine(vec![
        Reply::Whole(refused(500, full)),
        json_reply(r#"{"models":[{"name":"big:14b"},{"name":"gaia:latest"}]}"#),
        json_reply(r#"{"model":"big:14b","done":true,"done_reason":"unload"}"#),
        streamed(&[
            r#"{"model":"gaia:latest","message":{"role":"assistant","content":"here"},"done":true}"#,
        ]),
    ])
    .await;

    let turn = provider(&fake.url, &["gaia:latest"])
        .chat(&ask("gaia:latest", "hi"), None)
        .await
        .unwrap();

    assert_eq!(turn.message["content"], "here");
    assert_eq!(
        turn.note.as_deref(),
        Some("The graphics card was full, so big:14b was unloaded to make room for gaia:latest.")
    );
    assert_eq!(
        fake.asked(),
        [
            "POST /api/chat",
            "GET /api/ps",
            "POST /api/generate",
            "POST /api/chat"
        ]
    );
    let unload = fake.body(2);
    assert_eq!(unload["model"], "big:14b", "the asked-for model is kept");
    assert_eq!(unload["keep_alive"], 0);
}

#[tokio::test]
async fn a_full_card_with_nothing_to_let_go_is_said_plainly() {
    let full = r#"{"error":"unable to allocate CUDA0 buffer"}"#;
    let fake = engine(vec![
        Reply::Whole(refused(500, full)),
        json_reply(r#"{"models":[]}"#),
    ])
    .await;
    let err = provider(&fake.url, &["gaia:latest"])
        .chat(&ask("gaia:latest", "hi"), None)
        .await
        .unwrap_err();
    let said = err.to_string();
    assert!(said.contains("no room to load gaia:latest"), "{said}");
    assert!(said.contains("Something else is using the card"), "{said}");
    assert_eq!(fake.asked(), ["POST /api/chat", "GET /api/ps"]);
}

#[tokio::test]
async fn a_provider_reached_by_socket_says_it_cannot_chat() {
    let spring = RemoteInferenceAdapter::new(RemoteProviderConfig {
        provider_id: "neuralSpring".to_string(),
        socket_path: Some("/nonexistent/spring.sock".to_string()),
        endpoint: None,
        models: vec!["llama3".to_string()],
        supported_tasks: vec!["text_generation".to_string()],
        supports_streaming: false,
        max_context_size: 4096,
        quality_tier: None,
        cost_per_unit: None,
    });
    assert!(!spring.can_chat());
    let err = spring.chat(&ask("llama3", "hi"), None).await.unwrap_err();
    assert!(err.to_string().contains("not reached over HTTP"), "{err}");
}

#[tokio::test]
async fn models_are_listed_with_what_each_can_do_and_kept_a_while() {
    let fake = engine(vec![
        json_reply(
            r#"{"models":[{"name":"qwen2.5:7b"},{"name":"nomic-embed-text:latest","details":{"family":"nomic-bert"}},{"name":"gemma2:2b"}]}"#,
        ),
        json_reply(r#"{"capabilities":["completion","tools"]}"#),
        json_reply(r#"{"capabilities":["completion"]}"#),
    ])
    .await;
    let local = provider(&fake.url, &["qwen2.5:7b"]);

    let models = local.chat_models().await.unwrap();
    assert_eq!(
        models,
        [
            ChatModel {
                name: "gemma2:2b".to_string(),
                tools: false
            },
            ChatModel {
                name: "qwen2.5:7b".to_string(),
                tools: true
            },
        ],
        "sorted by name; the embedding model cannot chat"
    );
    assert_eq!(
        fake.asked(),
        ["GET /api/tags", "POST /api/show", "POST /api/show"]
    );
    assert_eq!(fake.body(1)["model"], "qwen2.5:7b");

    assert_eq!(local.chat_models().await.unwrap(), models);
    assert_eq!(
        fake.asked().len(),
        3,
        "the second time the engine is not asked"
    );
}

#[test]
fn a_bare_name_means_the_latest() {
    let local = provider("http://127.0.0.1:1", &["gaia:latest", "qwen2.5:7b"]);
    assert!(local.lists_model("gaia"));
    assert!(local.lists_model("gaia:latest"));
    assert!(local.lists_model("qwen2.5:7b"));
    assert!(!local.lists_model("qwen2.5"));
    assert!(!local.lists_model("phi3"));
}

#[test]
fn a_provider_knows_whether_its_engine_is_on_this_device() {
    for here in [
        "http://127.0.0.1:11436",
        "http://localhost:11434/",
        "http://LOCALHOST",
        "http://[::1]:11434/api",
        "http://127.8.9.10:1",
        "http://user@127.0.0.1:1",
    ] {
        assert!(provider(here, &[]).on_this_device(), "{here}");
    }
    for elsewhere in [
        "http://192.168.4.147:11434",
        "https://api.example.com/v1",
        "http://127.0.0.1.example.com:80",
        "http://127.0.0.1@example.com",
        "http://[2001:db8::1]:11434",
        "ftp://127.0.0.1",
        "",
    ] {
        assert!(!provider(elsewhere, &[]).on_this_device(), "{elsewhere}");
    }
}
