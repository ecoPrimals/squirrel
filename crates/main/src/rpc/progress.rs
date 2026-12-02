// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 ecoPrimals Contributors

//! Telling the caller how a request is going, before its answer.
//!
//! A request is answered with one line. A long answer (a model writing) is
//! better watched as it is written, so a handler may send JSON-RPC
//! notifications on the caller's connection first:
//!
//! ```text
//! -> {"jsonrpc":"2.0","id":7,"method":"ai.chat","params":{.., "stream":true}}
//! <- {"jsonrpc":"2.0","method":"ai.chat.delta","params":{"text":"Hel"}}
//! <- {"jsonrpc":"2.0","method":"ai.chat.delta","params":{"text":"lo"}}
//! <- {"jsonrpc":"2.0","id":7,"result":{..}}
//! ```
//!
//! Requests on one connection are answered in order, so the notifications
//! between a request and its answer belong to that request.
//!
//! The connection loop opens a [`scope`] around each request; a handler
//! calls [`tell`]. Where no scope is open (the encrypted frame loop, tarpc,
//! tests that call a handler directly) [`tell`] does nothing and returns
//! `false`, and the handler gives its whole answer at the end as before.

use serde_json::{Value, json};
use tokio::sync::mpsc;

/// What a handler asks of the connection loop.
#[derive(Debug)]
pub enum Told {
    /// Write this line to the caller now.
    Line(String),
    /// End the request if the caller hangs up. Only a caller that asked for
    /// progress is watched: one that sends a request, closes its sending
    /// side and waits for the answer must still get it.
    WatchCaller,
}

tokio::task_local! {
    static CALLER: mpsc::UnboundedSender<Told>;
}

/// Run `work` with `caller` as the one its handlers can [`tell`].
pub async fn scope<T>(caller: mpsc::UnboundedSender<Told>, work: impl Future<Output = T>) -> T {
    CALLER.scope(caller, work).await
}

/// Whether a caller is listening for progress.
pub fn listening() -> bool {
    CALLER.try_with(|_| ()).is_ok()
}

/// Send the caller a notification. `false`: nobody is listening.
pub fn tell(method: &str, params: &Value) -> bool {
    let line = json!({ "jsonrpc": "2.0", "method": method, "params": params }).to_string();
    CALLER
        .try_with(|caller| caller.send(Told::Line(line)).is_ok())
        .unwrap_or(false)
}

/// Ask that this request be ended if the caller hangs up.
pub fn watch_caller() {
    let _ = CALLER.try_with(|caller| caller.send(Told::WatchCaller));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn outside_a_scope_nobody_listens() {
        assert!(!listening());
        assert!(!tell("ai.chat.delta", &json!({ "text": "x" })));
        watch_caller();
    }

    #[tokio::test]
    async fn inside_a_scope_the_caller_is_told_in_order() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let was = scope(tx, async {
            watch_caller();
            assert!(tell("ai.chat.delta", &json!({ "text": "a" })));
            assert!(tell("ai.chat.delta", &json!({ "text": "b" })));
            listening()
        })
        .await;
        assert!(was);

        assert!(matches!(rx.recv().await, Some(Told::WatchCaller)));
        for text in ["a", "b"] {
            let Some(Told::Line(line)) = rx.recv().await else {
                panic!("a line was expected");
            };
            let note: Value = serde_json::from_str(&line).unwrap_or_default();
            assert_eq!(note["method"], "ai.chat.delta");
            assert_eq!(note["params"]["text"], text);
            assert!(note.get("id").is_none(), "a notification has no id");
        }
        assert!(rx.recv().await.is_none(), "the scope is over");
    }
}
