//! gaia-hands — Gaia's local agent loop and stdio MCP server.
//!
//!   gaia-hands [mcp]                                  stdio MCP server (default)
//!   gaia-hands agent [--model M] [--steps N] [--reduce-only] <task...>
//!
//! Env: GAIA_ROOT, GAIA_MODEL (default qwen3:8b), GAIA_RUNTIME (ollama|basalt),
//! GAIA_NUM_CTX, GAIA_MAX_SECONDS, GAIA_OXIDIZE=1, OLLAMA_HOST, GAIA_BASALT_HOST.

mod agent;
mod tools;

use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tools::{Hands, Redox};

const DEFAULT_MODEL: &str = "qwen3:8b";
const DEFAULT_STEPS: usize = 16;

fn default_model() -> String {
    std::env::var("GAIA_MODEL").ok().filter(|m| !m.is_empty()).unwrap_or_else(|| DEFAULT_MODEL.into())
}

fn hands() -> Result<Hands, String> {
    let root = std::env::var("GAIA_ROOT")
        .ok()
        .filter(|r| !r.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    Hands::new(&root)
}

/// Every run is appended to data/hands/runs.jsonl — raw material for training the local models.
fn record(hands: &Hands, model: &str, task: &str, run: &agent::Run) {
    let dir = hands.root().join("data").join("hands");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line = json!({
        "ts": ts, "model": model, "task": task, "finished": run.finished,
        "steps": run.steps, "answer": run.answer
    });
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join("runs.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

fn ask_kevin(name: &str, args: &Value) -> bool {
    let detail = match name {
        "run_shell" => args["command"].as_str().unwrap_or("").to_string(),
        _ => args["path"].as_str().unwrap_or("").to_string(),
    };
    eprint!("\n⚡ oxidize: {name} {detail}\n   allow? [y/N] ");
    let _ = io::stderr().flush();
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer).is_ok() && answer.trim().eq_ignore_ascii_case("y")
}

fn cli_agent(args: &[String]) -> Result<(), String> {
    let mut model = default_model();
    let mut steps = DEFAULT_STEPS;
    let mut reduce_only = false;
    let mut task = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--model" => model = it.next().cloned().ok_or("--model needs a value")?,
            "--steps" => {
                steps = it.next().and_then(|s| s.parse().ok()).ok_or("--steps needs a number")?
            }
            "--reduce-only" => reduce_only = true,
            _ => task.push(a.clone()),
        }
    }
    let task = task.join(" ");
    if task.trim().is_empty() {
        return Err("usage: gaia-hands agent [--model M] [--steps N] [--reduce-only] <task...>".into());
    }
    let hands = hands()?;
    let oxidize_flag = std::env::var("GAIA_OXIDIZE").map_or(false, |v| v == "1");
    let oxidize = oxidize_flag && hands.isolated();
    if oxidize_flag && !hands.isolated() {
        eprintln!("oxidize refused: GAIA_HANDS_WORKSPACE does not name this root");
    }
    eprintln!("🌿 gaia-hands · {model} · root {}", hands.root_display());
    let mut gate = |name: &str, args: &Value| {
        if reduce_only {
            return false;
        }
        if oxidize {
            return true;
        }
        ask_kevin(name, args)
    };
    let mut log = |line: &str| eprintln!("{line}");
    let run = agent::run(&hands, &model, &task, steps, &mut gate, &mut log)?;
    record(&hands, &model, &task, &run);
    println!("{}", run.answer);
    if run.answer == "cancelled" {
        return Err("cancelled".into());
    }
    Ok(())
}

fn mcp_tools() -> Value {
    let mut list: Vec<Value> = tools::specs()
        .into_iter()
        .map(|s| {
            let kind = if s.redox == Redox::Oxidize { "OXIDATION" } else { "reduction" };
            json!({"name": s.name, "description": format!("[{kind}] {}", s.description), "inputSchema": s.schema})
        })
        .collect();
    list.push(json!({
        "name": "gaia_agent",
        "description": "Hand a task to Gaia's local agent loop (Ollama). She reads, searches and reports. \
                        Writes, edits and shell commands run only if oxidize is true.",
        "inputSchema": {"type": "object", "properties": {
            "task": {"type": "string", "description": "What to do."},
            "model": {"type": "string", "description": "Ollama model. Default: GAIA_MODEL or gaia-tissue-hands."},
            "max_steps": {"type": "integer", "description": "Default 16."},
            "oxidize": {"type": "boolean", "description": "Allow writes, edits and shell commands. Default false."}
        }, "required": ["task"]}
    }));
    Value::Array(list)
}

fn mcp_call(hands: &Hands, name: &str, args: &Value) -> Result<String, String> {
    if name != "gaia_agent" {
        return hands.call(name, args);
    }
    let task = args["task"].as_str().unwrap_or("").to_string();
    if task.trim().is_empty() {
        return Err("task is required".into());
    }
    let model = args["model"].as_str().map(str::to_string).unwrap_or_else(default_model);
    let steps = args["max_steps"].as_u64().map_or(DEFAULT_STEPS, |n| n.clamp(1, 64) as usize);
    let oxidize = args["oxidize"].as_bool().unwrap_or(false) && hands.isolated();
    let mut gate = |_: &str, _: &Value| oxidize;
    let mut log = |line: &str| eprintln!("{line}");
    let run = agent::run(hands, &model, &task, steps, &mut gate, &mut log)?;
    record(hands, &model, &task, &run);
    let trace: Vec<String> = run
        .steps
        .iter()
        .map(|s| format!("{}. {} {}", s["step"], s["tool"].as_str().unwrap_or(""), if s["ok"] == true { "ok" } else { "failed" }))
        .collect();
    Ok(format!(
        "{}\n\n— {} · {} tool calls{}\n{}",
        run.answer,
        model,
        run.steps.len(),
        if run.finished { "" } else { " · DID NOT FINISH" },
        trace.join("\n")
    ))
}

fn send(id: &Value, result: Option<Value>, error: Option<Value>) {
    let mut msg = json!({"jsonrpc": "2.0", "id": id});
    if let Some(e) = error {
        msg["error"] = e;
    } else if let Some(r) = result {
        msg["result"] = r;
    }
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    let _ = writeln!(lock, "{msg}");
    let _ = lock.flush();
}

fn mcp_serve() -> Result<(), String> {
    let hands = hands()?;
    eprintln!("🌿 gaia-hands MCP · root {}", hands.root_display());
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(req) = serde_json::from_str::<Value>(line.trim()) else { continue };
        let method = req["method"].as_str().unwrap_or("");
        let id = &req["id"];
        match method {
            "initialize" => send(id, Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "gaia-hands", "version": env!("CARGO_PKG_VERSION")},
            })), None),
            "tools/list" => send(id, Some(json!({"tools": mcp_tools()})), None),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let (text, is_error) = match mcp_call(&hands, name, &req["params"]["arguments"]) {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                };
                send(id, Some(json!({"content": [{"type": "text", "text": text}], "isError": is_error})), None);
            }
            "ping" => send(id, Some(json!({})), None),
            _ if id.is_null() => {}
            _ => send(id, None, Some(json!({"code": -32601, "message": format!("Method not found: {method}")}))),
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("mcp") => mcp_serve(),
        Some("agent") => cli_agent(&args[1..]),
        Some(other) => Err(format!("unknown command {other:?}; use `mcp` or `agent`")),
    };
    if let Err(e) = result {
        eprintln!("gaia-hands: {e}");
        std::process::exit(if e == "cancelled" { 3 } else { 1 });
    }
}
