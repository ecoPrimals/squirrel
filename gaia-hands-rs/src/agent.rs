//! The loop: ask the model, run the tool it asks for, hand back the result, repeat.

use crate::tools::{self, Hands, Redox};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Chair profile used only when `GAIA_NUM_CTX` is unset. biomeGate sets 2048, 4096, or 8192.
const CHAIR_CTX: u32 = 32_768;

/// Context is a chosen profile, not one size for every gate.
pub fn parse_num_ctx(raw: Option<&str>) -> Result<u32, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(CHAIR_CTX),
        Some("2048") => Ok(2048),
        Some("4096") => Ok(4096),
        Some("8192") => Ok(8192),
        Some("32768") => Ok(32_768),
        Some(other) => Err(format!(
            "GAIA_NUM_CTX {other} is not a profile. Use 2048, 4096, 8192, or 32768."
        )),
    }
}

fn num_ctx() -> Result<u32, String> {
    parse_num_ctx(std::env::var("GAIA_NUM_CTX").ok().as_deref())
}

/// Optional per-request placement. Unset leaves the runtime default alone.
/// `num_gpu` may be 0, which keeps the request on the CPU.
pub fn parse_optional_count(raw: Option<&str>, max: u32, allow_zero: bool) -> Result<Option<u32>, String> {
    let floor = if allow_zero { 0 } else { 1 };
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => match s.parse::<u32>() {
            Ok(n) if (floor..=max).contains(&n) => Ok(Some(n)),
            _ => Err(format!("{s} is not a count from {floor} to {max}.")),
        },
    }
}

pub fn ollama_options(num_ctx: u32, num_thread: Option<u32>, num_gpu: Option<u32>) -> Value {
    let mut options = json!({"num_ctx": num_ctx});
    if let Some(n) = num_thread {
        options["num_thread"] = json!(n);
    }
    if let Some(n) = num_gpu {
        options["num_gpu"] = json!(n);
    }
    options
}

/// `ollama` is the zoo. `basalt` is the flagship seat when that process is up.
pub fn parse_runtime(raw: Option<&str>) -> Result<&'static str, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("ollama") => Ok("ollama"),
        Some("basalt") => Ok("basalt"),
        Some(other) => Err(format!("GAIA_RUNTIME {other} is not a provider. Use ollama or basalt.")),
    }
}

pub fn parse_max_seconds(raw: Option<&str>) -> Result<Option<u64>, String> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => match s.parse::<u64>() {
            Ok(n) if n > 0 => Ok(Some(n)),
            _ => Err(format!("GAIA_MAX_SECONDS {s} is not a positive number.")),
        },
    }
}

fn host_of(raw: &str, default_port: &str) -> String {
    let bare = raw.trim().trim_start_matches("http://").trim_end_matches('/');
    let bare = if bare.is_empty() { "127.0.0.1" } else { bare };
    let bare = bare.replace("0.0.0.0", "127.0.0.1");
    if bare.contains(':') { bare } else { format!("{bare}:{default_port}") }
}

/// Chat URL for the selected provider. Basalt is OpenAI-shaped. Ollama stays `/api/chat`.
pub fn chat_url(runtime: &str, ollama_raw: &str, basalt_raw: &str) -> String {
    if runtime == "basalt" {
        format!("http://{}/v1/chat/completions", host_of(basalt_raw, "18080"))
    } else {
        format!("http://{}/api/chat", host_of(ollama_raw, "11434"))
    }
}

pub struct Run {
    pub answer: String,
    pub steps: Vec<Value>,
    pub finished: bool,
}

/// OLLAMA_HOST is often the server's bind address (e.g. `0.0.0.0`), which a client can't dial.
pub fn ollama_host() -> String {
    format!("http://{}", host_of(&std::env::var("OLLAMA_HOST").unwrap_or_default(), "11434"))
}

/// Knowledge distilled by the head; read fresh each run so edits reach her without a rebuild.
const DISTILLED: &str = "data/spine/distilled.md";

fn system_prompt(hands: &Hands) -> String {
    let distilled = std::fs::read_to_string(hands.root().join(DISTILLED))
        .map(|d| format!("\n\n{}", d.trim()))
        .unwrap_or_default();
    format!(
        "You are Gaia's hands: a coding agent running locally on {os}.\n\
         Working root: {root}. Paths are relative to it; you cannot leave it.\n\n\
         Tools come in two kinds. Reduction tools (read_file, list_dir, grep) take in and always run. \
         Oxidation tools (write_file, edit_file, run_shell) change the world and may be denied by Kevin. \
         If one is denied, do not retry it; say what you wanted to do instead. \
         run_shell is not a host shell. The only command it accepts is python3 -m unittest with a relative path inside this workspace.\n\n\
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
        Err(e) => Err(format!("runtime unreachable at {url}: {e}")),
    }
}

/// A cancelled request does not deliver keep_alive, so Ollama would hold the model.
fn release_model(model: &str) {
    if std::env::var("GAIA_RUNTIME").ok().as_deref() == Some("basalt") {
        return;
    }
    let _ = std::process::Command::new("ollama").args(["stop", model]).output();
}

fn release_owned(model: &str, owned: bool) {
    if owned {
        release_model(model);
    }
}

/// `ollama stop` is the local CLI. A remote OLLAMA_HOST is not this machine's model.
fn ollama_is_local(host: &str) -> bool {
    let trimmed = host.trim().trim_start_matches("http://").trim_start_matches("https://");
    let name = trimmed.split('/').next().unwrap_or("").split(':').next().unwrap_or("");
    name.is_empty() || name == "127.0.0.1" || name == "localhost" || name == "0.0.0.0"
}

fn ps_lists_model(ps: &str, model: &str) -> bool {
    ps.lines().any(|line| line.split_whitespace().next() == Some(model))
}

/// Owned release stops a model this run loaded. A model already in `ollama ps` is shared
/// and is left running. `never` never stops. A remote host never stops, because the local
/// CLI would hit a different Ollama. `always` stops only a local server.
fn release_decision(host: &str, ps: &str, model: &str, policy: &str) -> bool {
    if !ollama_is_local(host) || policy == "never" {
        return false;
    }
    if policy == "always" {
        return true;
    }
    !ps_lists_model(ps, model)
}

fn ollama_ps_text() -> String {
    match std::process::Command::new("ollama").args(["ps"]).output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

/// A running tool uses the shell timeout. Clamp it to the wall clock that is left.
fn clamp_shell_timeout(asked: u64, left_secs: u64) -> u64 {
    asked.min(left_secs.max(1))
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
    let runtime = parse_runtime(std::env::var("GAIA_RUNTIME").ok().as_deref())?;
    let url = if runtime == "basalt" {
        chat_url("basalt", "", &std::env::var("GAIA_BASALT_HOST").unwrap_or_default())
    } else {
        format!("{}/api/chat", ollama_host())
    };
    let num_ctx = num_ctx()?;
    let num_thread = parse_optional_count(std::env::var("GAIA_NUM_THREAD").ok().as_deref(), 256, false)?;
    let num_gpu = parse_optional_count(std::env::var("GAIA_NUM_GPU").ok().as_deref(), 999, true)?;
    let max_seconds = parse_max_seconds(std::env::var("GAIA_MAX_SECONDS").ok().as_deref())?;
    let host_env = std::env::var("OLLAMA_HOST").unwrap_or_default();
    let policy = std::env::var("GAIA_RELEASE_MODEL").unwrap_or_else(|_| "owned".into());
    let ps = if ollama_is_local(&host_env) { ollama_ps_text() } else { String::new() };
    let owned = release_decision(&host_env, &ps, model, &policy);
    let started = Instant::now();
    let tool_defs = ollama_tools();
    let mut messages = vec![
        json!({"role": "system", "content": system_prompt(hands)}),
        json!({"role": "user", "content": task}),
    ];
    let mut steps = Vec::new();
    // Thinking makes small models actually read before answering; GAIA_THINK=0 turns it off.
    let mut think = std::env::var("GAIA_THINK").map_or(true, |v| v != "0");

    for step in 1..=max_steps {
        if let Some(limit) = max_seconds {
            if started.elapsed() >= Duration::from_secs(limit) {
                release_owned(model, owned);
                return Ok(Run { answer: "cancelled".into(), steps, finished: false });
            }
        }
        let read_for = match max_seconds {
            Some(limit) => {
                let left = Duration::from_secs(limit).saturating_sub(started.elapsed());
                if left.is_zero() { Duration::from_secs(1) } else { left.min(Duration::from_secs(600)) }
            }
            None => Duration::from_secs(600),
        };
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(read_for)
            .build();
        let mut body = json!({
            "model": model, "messages": messages, "tools": tool_defs.clone(), "stream": false
        });
        if runtime == "ollama" {
            body["options"] = ollama_options(num_ctx, num_thread, num_gpu);
            if think {
                body["think"] = json!(true);
            }
        }
        let reply = match chat(&agent, &url, &body) {
            Err(e) if think && e.contains("think") => {
                think = false;
                body.as_object_mut().map(|o| o.remove("think"));
                chat(&agent, &url, &body)?
            }
            Err(e) if max_seconds.is_some() && (e.contains("timed out") || e.contains("timeout")) => {
                release_owned(model, owned);
                return Ok(Run { answer: "cancelled".into(), steps, finished: false });
            }
            r => r?,
        };
        let msg = if runtime == "basalt" { reply["choices"][0]["message"].clone() } else { reply["message"].clone() };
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
            let mut args = match &call["function"]["arguments"] {
                Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                v => v.clone(),
            };
            if let Some(limit) = max_seconds {
                if started.elapsed() >= Duration::from_secs(limit) {
                    release_owned(model, owned);
                    return Ok(Run { answer: "cancelled".into(), steps, finished: false });
                }
                if name == "run_shell" {
                    let left = Duration::from_secs(limit).saturating_sub(started.elapsed()).as_secs();
                    if let Some(obj) = args.as_object_mut() {
                        let asked = obj.get("timeout_secs").and_then(|v| v.as_u64()).unwrap_or(60);
                        obj.insert("timeout_secs".to_string(), json!(clamp_shell_timeout(asked, left)));
                    }
                }
            }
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
            if let Some(limit) = max_seconds {
                if started.elapsed() >= Duration::from_secs(limit) {
                    release_owned(model, owned);
                    return Ok(Run { answer: "cancelled".into(), steps, finished: false });
                }
            }
        }
    }

    Ok(Run {
        answer: format!("stopped after {max_steps} steps without a final answer"),
        steps,
        finished: false,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        chat_url, clamp_shell_timeout, ollama_is_local, ollama_options, parse_max_seconds, parse_num_ctx,
        parse_optional_count, parse_runtime,
        ps_lists_model, release_decision,
    };

    #[test]
    fn context_profiles_are_explicit() {
        assert!(parse_optional_count(None, 256, false).unwrap().is_none());
        assert_eq!(parse_optional_count(Some("32"), 256, false).unwrap(), Some(32));
        assert!(parse_optional_count(Some("0"), 256, false).is_err());
        assert_eq!(parse_optional_count(Some("0"), 999, true).unwrap(), Some(0));
        assert!(parse_optional_count(Some("64"), 32, false).is_err());
        let bare = ollama_options(2048, None, None);
        assert!(bare.get("num_thread").is_none());
        assert!(bare.get("num_gpu").is_none());
        let placed = ollama_options(2048, Some(32), Some(0));
        assert_eq!(placed["num_thread"], 32);
        assert_eq!(placed["num_gpu"], 0);
        assert_eq!(parse_num_ctx(None).unwrap(), 32_768);
        assert_eq!(parse_num_ctx(Some("4096")).unwrap(), 4096);
        assert_eq!(parse_num_ctx(Some("2048")).unwrap(), 2048);
        assert_eq!(parse_num_ctx(Some("8192")).unwrap(), 8192);
        assert!(parse_num_ctx(Some("16384")).is_err());
        assert_eq!(parse_runtime(None).unwrap(), "ollama");
        assert_eq!(parse_runtime(Some("basalt")).unwrap(), "basalt");
        assert!(parse_runtime(Some("fleet")).is_err());
        assert_eq!(parse_max_seconds(None).unwrap(), None);
        assert_eq!(parse_max_seconds(Some("45")).unwrap(), Some(45));
        assert!(parse_max_seconds(Some("0")).is_err());
        assert_eq!(
            chat_url("ollama", "127.0.0.1:11434", ""),
            "http://127.0.0.1:11434/api/chat"
        );
        assert_eq!(
            chat_url("basalt", "", "127.0.0.1:18080"),
            "http://127.0.0.1:18080/v1/chat/completions"
        );
    }

    #[test]
    fn a_shared_resident_model_is_not_stopped() {
        let ps = "NAME ID SIZE\nqwen3.5:2b abc 2.4 GB 100% GPU\n";
        assert!(ps_lists_model(ps, "qwen3.5:2b"));
        assert!(!ps_lists_model(ps, "qwen3.5:4b"));
        assert!(!release_decision("", ps, "qwen3.5:2b", "owned"));
        assert!(release_decision("127.0.0.1:11434", ps, "qwen3.5:4b", "owned"));
        assert!(!release_decision("192.168.4.114:11434", "", "qwen3.5:4b", "always"));
        assert!(!release_decision("", ps, "qwen3.5:4b", "never"));
        assert!(release_decision("localhost:11434", ps, "qwen3.5:2b", "always"));
        assert!(ollama_is_local("http://0.0.0.0:11434"));
        assert!(!ollama_is_local("http://192.168.4.114:11434"));
    }

    #[test]
    fn shell_timeout_is_clamped_to_the_wall_clock() {
        assert_eq!(clamp_shell_timeout(60, 4), 4);
        assert_eq!(clamp_shell_timeout(2, 10), 2);
        assert_eq!(clamp_shell_timeout(60, 0), 1);
    }
}
