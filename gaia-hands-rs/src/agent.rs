//! The loop: ask the model, run the tool it asks for, hand back the result, repeat.

use crate::tools::{self, Hands, Redox};
use serde_json::{json, Value};
use std::time::Duration;

const NUM_CTX: u32 = 32_768;

pub struct Run {
    pub answer: String,
    pub steps: Vec<Value>,
    pub finished: bool,
}

/// OLLAMA_HOST is often the server's bind address (e.g. `0.0.0.0`), which a client can't dial.
pub fn ollama_host() -> String {
    let raw = std::env::var("OLLAMA_HOST").unwrap_or_default();
    let bare = raw.trim().trim_start_matches("http://").trim_end_matches('/');
    let bare = if bare.is_empty() { "127.0.0.1" } else { bare };
    let bare = bare.replace("0.0.0.0", "127.0.0.1");
    if bare.contains(':') { format!("http://{bare}") } else { format!("http://{bare}:11434") }
}

/// Knowledge distilled by the head; read fresh each run so edits reach her without a rebuild.
const DISTILLED: &str = "data/spine/distilled.md";

fn system_prompt(hands: &Hands) -> String {
    let shell = if cfg!(windows) { "PowerShell" } else { "sh" };
    let distilled = std::fs::read_to_string(hands.root().join(DISTILLED))
        .map(|d| format!("\n\n{}", d.trim()))
        .unwrap_or_default();
    format!(
        "You are Gaia's hands: a coding agent running locally on {os}.\n\
         Working root: {root}. Paths are relative to it; you cannot leave it.\n\n\
         Tools come in two kinds. Reduction tools (read_file, list_dir, grep) take in and always run. \
         Oxidation tools (write_file, edit_file, run_shell) change the world and may be denied by Kevin. \
         If one is denied, do not retry it; say what you wanted to do instead. run_shell uses {shell}.\n\n\
         Rules:\n\
         - Look before you act: list or grep to find things, and read a file before editing it.\n\
         - grep shows single lines. If you need surrounding lines, read_file around that line number.\n\
         - Keep calling tools until you can answer fully. Do not tell Kevin to go check something you could check yourself.\n\
         - Only state facts a tool result showed you. If you have not checked something, say so.\n\
         - Never invent files, endpoints, ports, models or numbers.\n\
         - Keep changes small and match the surrounding code.\n\
         - When finished, reply with a short plain summary of what you did and found, without calling a tool.{distilled}",
        os = std::env::consts::OS,
        root = hands.root_display(),
    )
}

fn ollama_tools() -> Value {
    Value::Array(
        tools::specs()
            .into_iter()
            .map(|s| json!({"type": "function", "function": {
                "name": s.name, "description": s.description, "parameters": s.schema
            }}))
            .collect(),
    )
}

fn chat(agent: &ureq::Agent, url: &str, body: &Value) -> Result<Value, String> {
    match agent.post(url).send_json(body) {
        Ok(r) => r.into_json().map_err(|e| format!("bad reply from ollama: {e}")),
        Err(ureq::Error::Status(code, r)) => {
            Err(format!("ollama {code}: {}", r.into_string().unwrap_or_default()))
        }
        Err(e) => Err(format!("ollama unreachable at {url}: {e}")),
    }
}

fn brief(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 120 { format!("{}…", s.chars().take(120).collect::<String>()) } else { s }
}

/// Some models (qwen2.5-coder) write tool calls as JSON text instead of using the tool channel.
/// Accept one call per line, or a single call wrapped in a code fence or <tool_call> tags.
fn text_tool_calls(content: &str) -> Vec<Value> {
    let cleaned = content
        .replace("<tool_call>", "\n")
        .replace("</tool_call>", "\n")
        .replace("```json", "\n")
        .replace("```", "\n");
    let as_call = |v: Value| {
        let name = v["name"].as_str()?.to_string();
        tools::redox_of(&name)?;
        Some(json!({"function": {"name": name, "arguments": v["arguments"].clone()}}))
    };
    let whole = serde_json::from_str::<Value>(cleaned.trim()).ok().and_then(as_call);
    if let Some(call) = whole {
        return vec![call];
    }
    cleaned
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .filter_map(as_call)
        .collect()
}

/// `gate` decides whether an oxidation may run. `log` receives one line per step.
pub fn run(
    hands: &Hands,
    model: &str,
    task: &str,
    max_steps: usize,
    gate: &mut dyn FnMut(&str, &Value) -> bool,
    log: &mut dyn FnMut(&str),
) -> Result<Run, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(600))
        .build();
    let url = format!("{}/api/chat", ollama_host());
    let tool_defs = ollama_tools();
    let mut messages = vec![
        json!({"role": "system", "content": system_prompt(hands)}),
        json!({"role": "user", "content": task}),
    ];
    let mut steps = Vec::new();
    // Thinking makes small models actually read before answering; GAIA_THINK=0 turns it off.
    let mut think = std::env::var("GAIA_THINK").map_or(true, |v| v != "0");

    for step in 1..=max_steps {
        let mut body = json!({
            "model": model, "messages": messages, "tools": tool_defs,
            "stream": false, "options": {"num_ctx": NUM_CTX}
        });
        if think {
            body["think"] = json!(true);
        }
        let reply = match chat(&agent, &url, &body) {
            Err(e) if think && e.contains("think") => {
                think = false;
                body.as_object_mut().map(|o| o.remove("think"));
                chat(&agent, &url, &body)?
            }
            r => r?,
        };
        let msg = reply["message"].clone();
        let mut calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
        if calls.is_empty() {
            calls = text_tool_calls(msg["content"].as_str().unwrap_or(""));
        }
        messages.push(msg.clone());

        if calls.is_empty() {
            let answer = msg["content"].as_str().unwrap_or("").trim().to_string();
            return Ok(Run { answer, steps, finished: true });
        }

        for call in calls {
            let name = call["function"]["name"].as_str().unwrap_or("").to_string();
            let args = match &call["function"]["arguments"] {
                Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                v => v.clone(),
            };
            let (ok, result) = match tools::redox_of(&name) {
                None => (false, format!("unknown tool {name:?}")),
                Some(Redox::Oxidize) if !gate(&name, &args) => {
                    (false, "DENIED BY THE GATE: oxidation is not approved for this run. Nothing was changed. \
                             Do not retry. Tell Kevin plainly that the gate denied it and what you would have done."
                        .to_string())
                }
                Some(_) => match hands.call(&name, &args) {
                    Ok(s) => (true, s),
                    Err(e) => (false, format!("error: {e}")),
                },
            };
            log(&format!("[{step}] {name} {} -> {}", brief(&args), if ok { "ok" } else { "failed" }));
            steps.push(json!({"step": step, "tool": name, "args": args, "ok": ok}));
            messages.push(json!({"role": "tool", "tool_name": name, "content": result}));
        }
    }

    Ok(Run {
        answer: format!("stopped after {max_steps} steps without a final answer"),
        steps,
        finished: false,
    })
}
