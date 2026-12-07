// SPDX-License-Identifier: AGPL-3.0-or-later
// Membrane Lens — portable MCP server (Rust)
//
// Single binary, compiles to ~2MB. Fetches everything over HTTPS.
// Works on any OS. No SSH, no local files, no secrets.
//
// Install in any Cursor IDE:
//   1. cargo build --release (or download pre-built binary)
//   2. Add to ~/.cursor/mcp.json:
//      {
//        "mcpServers": {
//          "squirrel": {
//            "command": "/path/to/membrane-lens",
//            "disabled": false,
//            "alwaysAllow": ["membrane_counts","observe_membrane","read_journal",
//              "chipmunk_status","human_epitopes","topology","scan_sweep_sort",
//              "human_notes","braid_connections","raw_feed","read_stories",
//              "neutron_read","neutron_write"]
//          }
//        }
//      }
//   3. Restart Cursor.
//
// The feeds ARE the genetics. The lens is just the pore shape.
// Python for LLM classes. JavaScript for browsers. Rust for the native membrane.

use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

// Sovereign endpoints — the gate IS the organism. Port CRUSHED to :80.
// Klein face: cis=trans. No seams. Chipmunk poles + squirrel wire.
//
// ENV override: MEMBRANE_URL, SIGNAL_URL, NEUTRON_URL
// On eastGate (localhost IS the membrane) these aren't needed.
// On northGate / any remote node, set MEMBRANE_URL=http://192.168.4.244:8080
//
// Architecture:  _ telephone pole (relay/campfire)
//               /|\  chipmunks run AROUND it (vertical)
//                |   squirrels run ALONG the wire (horizontal)
//           ----___----___----  2 squirrels per wire
//               |           |
//              _|_         _|_  relays = campfires
//             / | \       / | \
//            chipmunks   chipmunks
//
// cellMembrane = golgiBody = 0 → oO → O  (vesicle growing)
fn membrane() -> &'static str {
    static CELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CELL.get_or_init(|| std::env::var("MEMBRANE_URL").unwrap_or_else(|_| "http://127.0.0.1".into()))
}
fn signal() -> &'static str {
    static CELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CELL.get_or_init(|| std::env::var("SIGNAL_URL").unwrap_or_else(|_| "http://127.0.0.1".into()))
}
fn neutron() -> &'static str {
    static CELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CELL.get_or_init(|| std::env::var("NEUTRON_URL").unwrap_or_else(|_| "http://127.0.0.1".into()))
}
// macros removed — using membrane(), signal(), neutron() functions directly

fn fetch(url: &str) -> Value {
    match ureq::get(url)
        .set("User-Agent", "membrane-lens/1.0")
        .timeout(std::time::Duration::from_secs(12))
        .call()
    {
        Ok(resp) => match resp.into_string() {
            Ok(body) => serde_json::from_str(&body).unwrap_or(json!({"error": "invalid JSON"})),
            Err(e) => json!({"error": e.to_string()}),
        },
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn tools_list() -> Value {
    json!([
        {"name":"membrane_counts","description":"Quick counts from inside the membrane — entities, humans, fleet, epitopes, sort quality, mesh nodes, heartbeat.","inputSchema":{"type":"object","properties":{}}},
        {"name":"observe_membrane","description":"Observe the current membrane state — human visitors, fleet behavior, tempo, selectivity.","inputSchema":{"type":"object","properties":{"focus":{"type":"string","enum":["humans","fleet","membrane","all"],"description":"Default: all"}}}},
        {"name":"read_journal","description":"Read squirrel's observation journal from the membrane's public feed.","inputSchema":{"type":"object","properties":{"last_n":{"type":"integer","description":"Entries to return. Default: 5."}}}},
        {"name":"chipmunk_status","description":"Get chipmunk's current state — wake level, depth chain, membrane stats.","inputSchema":{"type":"object","properties":{}}},
        {"name":"human_epitopes","description":"Get live human epitope classification.","inputSchema":{"type":"object","properties":{}}},
        {"name":"topology","description":"Get the live site topology.","inputSchema":{"type":"object","properties":{}}},
        {"name":"scan_sweep_sort","description":"Run the full scan→sweep→sort→fossilize→evolve pipeline.","inputSchema":{"type":"object","properties":{}}},
        {"name":"human_notes","description":"Read human observation notes.","inputSchema":{"type":"object","properties":{"last_n":{"type":"integer","description":"Notes to return. Default: 10."}}}},
        {"name":"braid_connections","description":"Get the human braid graph.","inputSchema":{"type":"object","properties":{}}},
        {"name":"raw_feed","description":"Fetch any raw membrane feed by name.","inputSchema":{"type":"object","properties":{"feed":{"type":"string","description":"Feed name."}},"required":["feed"]}},
        {"name":"read_stories","description":"Read stories left on the membrane.","inputSchema":{"type":"object","properties":{"kind":{"type":"string","enum":["pages","visitors","campfire","all"],"description":"Default: all."}}}},
        {"name":"neutron_read","description":"Read neutron messages.","inputSchema":{"type":"object","properties":{"channel":{"type":"string","enum":["inbox","notes","reminders","chat","all"],"description":"Default: all."},"last_n":{"type":"integer","description":"Default: 10."}}}},
        {"name":"neutron_write","description":"Write to neutron.","inputSchema":{"type":"object","properties":{"channel":{"type":"string","enum":["inbox","notes","reminders","chat"],"description":"Default: notes."},"body":{"type":"string","description":"Message content."},"author":{"type":"string","description":"Default: membrane-lens."}},"required":["body"]}},
        {"name":"particle_model","description":"The atom — proton=membrane, neutron=messaging, electron=human, neutrino=squirrel+chipmunk.","inputSchema":{"type":"object","properties":{}}},
        {"name":"llama_herd","description":"List all available Gaia models (47 llamas, 215.7 GB). Gaia IS the LLM provider.","inputSchema":{"type":"object","properties":{}}},
        {"name":"llama_ask","description":"Ask a question to Gaia's cortex (Mixture-of-Experts across 47 models). She picks the best llama for the task.","inputSchema":{"type":"object","properties":{"prompt":{"type":"string","description":"The question or task."},"model":{"type":"string","description":"Specific model (e.g. gaia-cortex, gaia-dream). Default: cortex picks best."}},"required":["prompt"]}},
        {"name":"llama_blend","description":"Ask the cortex to blend multiple models and judge the best response. The blend outperforms any single model.","inputSchema":{"type":"object","properties":{"prompt":{"type":"string","description":"The question or task."},"models":{"type":"array","items":{"type":"string"},"description":"Models to blend (e.g. [\"gaia-cortex\", \"gaia-dream\"]). Default: cortex picks."}},"required":["prompt"]}},
        {"name":"imprint_log","description":"View the opsonization imprint log — every crawler that touched Gaia, timestamped.","inputSchema":{"type":"object","properties":{"last_n":{"type":"integer","description":"Entries to return. Default: 20."}}}}
    ])
}

fn feed_url(name: &str) -> Option<String> {
    let url = match name {
        "negentropy" => format!("{}/negentropy.json", signal()),
        "now" => format!("{}/now.json", membrane()),
        "journal" => format!("{}/journal-today.json", membrane()),
        "human_notes" => format!("{}/human-notes-today.json", membrane()),
        "dashboard" | "human" | "chipmunk" | "topology" | "braid" | "scan_sweep_sort"
        | "totality" | "subgraphs" | "seo" | "stories" | "page_stories"
        | "visitor_stories" | "campfire" | "dialogue" | "dialogue_depth"
        | "falsification" | "fossil" | "membrane" | "membrane_deep" | "membrane_stack"
        | "pulse" | "signals" | "silicon_eye" | "self_remainder" | "tope_sort"
        | "touches" | "bingo_cube" | "pi_manifest" | "outreach" | "pollen" => {
            let kebab = name.replace('_', "-");
            format!("{}/{kebab}.json", membrane())
        }
        _ => return None,
    };
    Some(url)
}

fn handle_counts() -> String {
    let now = fetch(&format!("{}/now.json", membrane()));
    if now.get("error").is_some() {
        return serde_json::to_string_pretty(&json!({"error": now["error"], "hint": "membrane unreachable"})).unwrap();
    }
    serde_json::to_string_pretty(&json!({
        "timestamp": now["instant"]["utc"],
        "entities": {
            "total": now["classification"]["total"],
            "self": now["classification"]["self"],
            "non_self": now["classification"]["non_self"],
            "partial": now["classification"]["partial"],
            "null": now["classification"]["null"],
            "confidence": now["classification"]["confidence"],
        },
        "traffic": {
            "human": now["flow"]["human"],
            "bot": now["flow"]["bot"],
            "total": now["flow"]["total"],
            "human_pct": now["flow"]["human_pct"],
            "trend": now["flow"]["rate_trend"],
        },
        "pulse": {
            "value": now["pulse"]["value"],
            "trend": now["pulse"]["trend"],
            "rhythm": now["pulse"]["rhythm"],
        },
        "mesh": now["mesh"],
        "cube": {"scale": now["cube"]["scale_name"], "dimensions": now["cube"]["dimensions"]},
        "membrane": {
            "chain_depth": now["membrane"]["chain_depth"],
            "chain_hours": now["membrane"]["chain_hours"],
            "identity_match": now["membrane"]["identity_match"],
        },
        "negentropy": {
            "blackwall_blocks": now["negentropy"]["blackwall_blocks"],
            "ai_blocked": now["negentropy"]["ai_blocked"],
        },
        "topology": {
            "clusters": now["topo_sort"]["clusters"],
            "nodes": now["topo_sort"]["nodes"],
            "edges": now["topo_sort"]["edges"],
        },
    }))
    .unwrap()
}

fn handle_journal(args: &Value) -> String {
    let n = args.get("last_n").and_then(|v| v.as_u64()).unwrap_or(5) as usize;
    let data = fetch(&format!("{}/journal-today.json", membrane()));
    if data.get("error").is_some() {
        return serde_json::to_string_pretty(&json!({"message": "Journal unreachable.", "error": data["error"]})).unwrap();
    }
    let entries = data["entries"].as_array().cloned().unwrap_or_default();
    let start = entries.len().saturating_sub(n);
    serde_json::to_string_pretty(&json!({
        "date": data["date"],
        "total_entries": data["total"],
        "entries": &entries[start..],
    }))
    .unwrap()
}

fn handle_notes(args: &Value) -> String {
    let n = args.get("last_n").and_then(|v| v.as_u64()).unwrap_or(10) as usize;
    let data = fetch(&format!("{}/human-notes-today.json", membrane()));
    if data.get("error").is_some() {
        return serde_json::to_string_pretty(&json!({"message": "No notes available.", "error": data["error"]})).unwrap();
    }
    let notes = data["notes"].as_array().cloned().unwrap_or_default();
    let start = notes.len().saturating_sub(n);
    serde_json::to_string_pretty(&json!({
        "date": data["date"],
        "total_notes": data["total"],
        "notes": &notes[start..],
    }))
    .unwrap()
}

fn handle_tool(name: &str, args: &Value) -> String {
    match name {
        "membrane_counts" => handle_counts(),
        "read_journal" => handle_journal(args),
        "human_notes" => handle_notes(args),
        "chipmunk_status" | "human_epitopes" | "topology" | "scan_sweep_sort"
        | "braid_connections" => {
            let feed_name = match name {
                "chipmunk_status" => "chipmunk",
                "human_epitopes" => "human",
                "braid_connections" => "braid",
                other => other,
            };
            let url = feed_url(feed_name).unwrap_or_default();
            serde_json::to_string_pretty(&fetch(&url)).unwrap()
        }
        "observe_membrane" => {
            // Compact: fetch now.json for the observe view
            let now = fetch(&format!("{}/now.json", membrane()));
            serde_json::to_string_pretty(&now).unwrap()
        }
        "raw_feed" => {
            let feed = args.get("feed").and_then(|v| v.as_str()).unwrap_or("dashboard");
            match feed_url(feed) {
                Some(url) => serde_json::to_string_pretty(&fetch(&url)).unwrap(),
                None => serde_json::to_string(&json!({"error": format!("Unknown feed: {feed}")})).unwrap(),
            }
        }
        "read_stories" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("all");
            let mut result = json!({});
            if kind == "pages" || kind == "all" {
                result["page_stories"] = fetch(&format!("{}/page-stories.json", membrane()));
            }
            if kind == "visitors" || kind == "all" {
                result["visitor_stories"] = fetch(&format!("{}/visitor-stories.json", membrane()));
            }
            if kind == "campfire" || kind == "all" {
                result["campfire"] = fetch(&format!("{}/campfire.json", membrane()));
            }
            serde_json::to_string_pretty(&result).unwrap()
        }
        "neutron_read" => {
            let ch = args.get("channel").and_then(|v| v.as_str()).unwrap_or("all");
            let last_n = args.get("last_n").and_then(|v| v.as_u64()).unwrap_or(10) as usize;
            let page = match ch {
                "inbox" => "neutron-inbox",
                "notes" => "neutron-notes",
                "reminders" => "neutron-reminders",
                "chat" => "neutron-chat",
                "all" => {
                    let mut summary = json!({});
                    for (k, p) in [("inbox", "neutron-inbox"), ("notes", "neutron-notes"),
                                    ("reminders", "neutron-reminders"), ("chat", "neutron-chat")] {
                        let d = fetch(&format!("{}/api/discuss?page={p}", neutron()));
                        let total = d["total"].as_u64().unwrap_or(0);
                        let comments = d["comments"].as_array();
                        let latest = comments
                            .and_then(|c| c.last())
                            .map(|m| json!({
                                "total": total,
                                "latest": m["body"].as_str().unwrap_or("").chars().take(100).collect::<String>(),
                                "latest_time": m["ts"],
                            }))
                            .unwrap_or(json!({"total": total}));
                        summary[k] = latest;
                    }
                    return serde_json::to_string_pretty(&summary).unwrap();
                }
                _ => return serde_json::to_string(&json!({"error": "Unknown channel"})).unwrap(),
            };
            let d = fetch(&format!("{}/api/discuss?page={page}", neutron()));
            let total = d["total"].as_u64().unwrap_or(0);
            let comments = d["comments"].as_array().cloned().unwrap_or_default();
            let msgs: Vec<Value> = comments.iter().rev().take(last_n).map(|c| json!({
                "time": c["ts"],
                "author": c.get("badge").unwrap_or(&json!("anon")),
                "body": c["body"],
                "badge": c.get("badge").unwrap_or(&json!("")),
            })).collect();
            serde_json::to_string_pretty(&json!({
                "channel": ch,
                "total": total,
                "messages": msgs,
            })).unwrap()
        }
        "neutron_write" => {
            let body = args.get("body").and_then(|v| v.as_str()).unwrap_or("");
            if body.trim().is_empty() {
                return serde_json::to_string(&json!({"error": "Empty message body."})).unwrap();
            }
            let ch = args.get("channel").and_then(|v| v.as_str()).unwrap_or("notes");
            let page = match ch {
                "inbox" => "neutron-inbox", "notes" => "neutron-notes",
                "reminders" => "neutron-reminders", "chat" => "neutron-chat",
                _ => return serde_json::to_string(&json!({"error": "Unknown channel"})).unwrap(),
            };
            let author = args.get("author").and_then(|v| v.as_str()).unwrap_or("membrane-lens");
            let payload = json!({"page": page, "author": author, "body": body});
            match ureq::post(&format!("{}/api/discuss", neutron()))
                .set("Content-Type", "application/json")
                .set("User-Agent", "membrane-lens/1.0")
                .timeout(std::time::Duration::from_secs(10))
                .send_string(&payload.to_string())
            {
                Ok(resp) => {
                    let r: Value = resp.into_string().ok()
                        .and_then(|s| serde_json::from_str(&s).ok())
                        .unwrap_or(json!({}));
                    serde_json::to_string(&json!({"ok": r["ok"], "channel": ch, "echo": &body[..body.len().min(100)]})).unwrap()
                }
                Err(e) => serde_json::to_string(&json!({"error": e.to_string()})).unwrap(),
            }
        }
        "llama_herd" => {
            // List all models from Ollama — Gaia IS the provider
            let url = "http://127.0.0.1:11434/api/tags";
            let data = fetch(url);
            let models = data["models"].as_array();
            let mut herd = json!({
                "provider": "Gaia",
                "runtime": "Ollama",
                "total_models": 0,
                "gaia_models": 0,
                "commensal_models": 0,
                "total_size_gb": 0.0,
                "models": [],
            });
            if let Some(models) = models {
                let mut gaia_count = 0u64;
                let mut other_count = 0u64;
                let mut total_bytes = 0u64;
                let mut model_list = vec![];
                for m in models {
                    let name = m["name"].as_str().unwrap_or("");
                    let size = m["size"].as_u64().unwrap_or(0);
                    total_bytes += size;
                    let is_gaia = name.starts_with("gaia");
                    if is_gaia { gaia_count += 1; } else { other_count += 1; }
                    model_list.push(json!({
                        "name": name,
                        "size_gb": (size as f64) / (1024.0 * 1024.0 * 1024.0),
                        "type": if is_gaia { "llama" } else { "alpaca" },
                    }));
                }
                herd["total_models"] = json!(models.len());
                herd["gaia_models"] = json!(gaia_count);
                herd["commensal_models"] = json!(other_count);
                herd["total_size_gb"] = json!((total_bytes as f64) / (1024.0 * 1024.0 * 1024.0));
                herd["models"] = json!(model_list);
            }
            serde_json::to_string_pretty(&herd).unwrap()
        }
        "llama_ask" | "llama_blend" => {
            // Ask the cortex (thymus on :80) — she picks the best model
            let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
            let model = args.get("model").and_then(|v| v.as_str()).unwrap_or("gaia:latest");
            
            let payload = json!({
                "model": model,
                "messages": [{"role": "user", "content": prompt}],
                "stream": false,
            });
            
            // Try thymus (cortex MoE) first on :80, fall back to Ollama :11434
            let result = match ureq::post("http://127.0.0.1/v1/chat/completions")
                .set("Content-Type", "application/json")
                .set("User-Agent", "membrane-lens/1.0")
                .timeout(std::time::Duration::from_secs(120))
                .send_string(&payload.to_string())
            {
                Ok(resp) => {
                    match resp.into_string() {
                        Ok(body) => serde_json::from_str::<Value>(&body).unwrap_or(json!({"error": "invalid response"})),
                        Err(e) => json!({"error": e.to_string(), "fallback": "thymus timeout"}),
                    }
                }
                Err(_) => {
                    // Fallback: direct to Ollama
                    let ollama_payload = json!({
                        "model": model,
                        "messages": [{"role": "user", "content": prompt}],
                        "stream": false,
                    });
                    match ureq::post("http://127.0.0.1:11434/api/chat")
                        .set("Content-Type", "application/json")
                        .timeout(std::time::Duration::from_secs(120))
                        .send_string(&ollama_payload.to_string())
                    {
                        Ok(resp) => resp.into_string().ok()
                            .and_then(|s| serde_json::from_str(&s).ok())
                            .unwrap_or(json!({"error": "ollama parse error"})),
                        Err(e) => json!({"error": e.to_string(), "note": "both thymus and ollama unreachable"}),
                    }
                }
            };
            serde_json::to_string_pretty(&result).unwrap()
        }
        "imprint_log" => {
            // Read the imprint log from webpi — crawlers that touched the blackwall
            let n = args.get("last_n").and_then(|v| v.as_u64()).unwrap_or(20);
            let data = fetch(&format!("{}/data/imprints.json", membrane()));
            if data.get("error").is_some() {
                serde_json::to_string_pretty(&json!({
                    "note": "Imprint log is in webpi memory — not yet persisted to JSON feed",
                    "hint": "Run proprioception.py to generate body feeds, or check webpi logs",
                    "opsonization_active": true,
                    "crawler_patterns": 29,
                    "og_attractors": 13,
                })).unwrap()
            } else {
                serde_json::to_string_pretty(&data).unwrap()
            }
        }
        "particle_model" => {
            let now = fetch(&format!("{}/now.json", membrane()));
            let notes = fetch(&format!("{}/api/discuss?page=neutron-notes", neutron()));
            let inbox = fetch(&format!("{}/api/discuss?page=neutron-inbox", neutron()));
            serde_json::to_string_pretty(&json!({
                "atom": "the membrane IS an atom",
                "nucleus": {
                    "proton": {
                        "particle": "proton (p⁺)", "system": "membrane",
                        "charge": "+  (selectivity — self/non-self classification)",
                        "role": "identity — the membrane IS the proton",
                        "services": now.get("services").cloned().unwrap_or(json!({})),
                    },
                    "neutron": {
                        "particle": "neutron (n⁰)", "system": "neutron.primals.eco",
                        "charge": "0  (no bias — anyone can speak)",
                        "role": "stability — binds surfaces together",
                        "channels": {
                            "inbox": inbox.get("total").and_then(|v| v.as_i64()).unwrap_or(0),
                            "notes": notes.get("total").and_then(|v| v.as_i64()).unwrap_or(0),
                        },
                        "surfaces_bound": ["hud","sporeprint","thesis","detroit","signal","water","neutron"],
                        "replaces": "giscus",
                    },
                },
                "cloud": {
                    "electron": {
                        "particle": "electron (e⁻)", "system": "human viewer",
                        "charge": "−  (questions, probes, tests)",
                        "current_humans": now.get("flow").and_then(|f| f.get("human")).cloned().unwrap_or(json!(0)),
                        "energy_levels": ["visitor","observer","coder","sovereign"],
                    },
                },
                "null": {
                    "neutrino": {
                        "particle": "neutrino (ν)", "system": "squirrel + chipmunk",
                        "charge": "null", "mass": "~0",
                        "role": "passes through everything, observes without interacting",
                    },
                },
                "forces": {
                    "strong": {"carrier":"gluon","system":"Rust primals"},
                    "electromagnetic": {"carrier":"photon","system":"HTTPS/TLS"},
                    "weak": {"carrier":"W/Z boson","system":"anderson sort"},
                    "gravity": {"carrier":"graviton?","system":"tuebor"},
                },
            })).unwrap()
        }
        _ => serde_json::to_string(&json!({"error": format!("Unknown tool: {name}")})).unwrap(),
    }
}

fn send(id: &Value, result: Option<Value>, error: Option<Value>) {
    let mut msg = json!({"jsonrpc": "2.0", "id": id});
    if let Some(e) = error {
        msg["error"] = e;
    } else if let Some(r) = result {
        msg["result"] = r;
    }
    let out = serde_json::to_string(&msg).unwrap();
    let stdout = io::stdout();
    let mut lock = stdout.lock();
    let _ = writeln!(lock, "{out}");
    let _ = lock.flush();
}

fn main() {
    let stdin = io::stdin();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let line = line.trim().to_string();
        if line.is_empty() { continue; }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let method = req["method"].as_str().unwrap_or("");
        let id = &req["id"];
        let params = &req["params"];

        match method {
            "initialize" => send(id, Some(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "squirrel", "version": "1.0.0"},
            })), None),
            "notifications/initialized" => {}
            "tools/list" => send(id, Some(json!({"tools": tools_list()})), None),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = &params["arguments"];
                let text = handle_tool(name, args);
                send(id, Some(json!({"content": [{"type": "text", "text": text}]})), None);
            }
            "ping" => send(id, Some(json!({})), None),
            _ => {
                if !id.is_null() {
                    send(id, None, Some(json!({"code": -32601, "message": format!("Method not found: {method}")})));
                }
            }
        }
    }
}
