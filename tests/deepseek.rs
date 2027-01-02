use hardeep::core::*;
use hardeep::host::*;
use hardeep::provider::*;
use serde_json::{json, Value};
use std::fs;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Debug)]
struct Seen { url: String, body: Option<Value> }
struct Server { base: String, seen: Arc<Mutex<Vec<Seen>>> }

type Handler = Arc<dyn Fn(&str, &Value) -> (String, String) + Send + Sync>;
type RawHandler = Arc<dyn Fn(&str, &Value) -> (u16, String, String) + Send + Sync>;

async fn start_server(handler: Handler) -> Server {
    start_raw_server(Arc::new(move |url, body| { let (ct, text) = handler(url, body); (200, ct, text) })).await
}

async fn start_raw_server(handler: RawHandler) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            let seen = seen_clone.clone();
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    match stream.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&buf[..n]);
                            if let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") {
                                let headers_text = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                                let mut content_length = 0usize;
                                for line in headers_text.lines().skip(1) {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.eq_ignore_ascii_case("content-length") { content_length = v.trim().parse().unwrap_or(0); }
                                    }
                                }
                                if raw.len() >= hdr_end + 4 + content_length { break; }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") else { return; };
                let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                let mut lines = head.lines();
                let req_line = lines.next().unwrap_or("");
                let mut parts = req_line.split_whitespace();
                let _method = parts.next().unwrap_or("");
                let url = parts.next().unwrap_or("").to_string();
                let body_raw = raw.get(hdr_end + 4..).unwrap_or(&[]);
                let body: Option<Value> = serde_json::from_slice(body_raw).ok();
                seen.lock().unwrap().push(Seen { url: url.clone(), body: body.clone() });
                let (status, content_type, response_body) = handler(&url, body.as_ref().unwrap_or(&json!({})));
                let reason = match status { 200 => "OK", 400 => "Bad Request", 413 => "Payload Too Large", 500 => "Internal Server Error", _ => "Error" };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                    response_body.len(), response_body
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.flush().await;
            });
        }
    });
    Server { base: format!("http://127.0.0.1:{}", addr.port()), seen }
}
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
fn sse(events: Vec<Value>) -> (String, String) {
    let mut body = events.iter().map(|v| format!("data: {v}\n\n")).collect::<String>();
    body.push_str("data: [DONE]\n\n");
    ("text/event-stream".into(), body)
}
fn json_resp(v: Value) -> (String, String) { ("application/json".into(), v.to_string()) }
fn write_json(path: &std::path::Path, value: &Value) {
    if let Some(p) = path.parent() { fs::create_dir_all(p).unwrap(); }
    fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap();
}
async fn deepseek_host(server: &Server, extra_config: Value, files: &[(&str, &str)]) -> (Arc<Host>, TempDir, TempDir) {
    let home = TempDir::new().unwrap();
    let cwd = TempDir::new().unwrap();
    for (rel, content) in files {
        let p = cwd.path().join(rel);
        if let Some(parent) = p.parent() { fs::create_dir_all(parent).unwrap(); }
        fs::write(p, content).unwrap();
    }
    let mut cfg = json!({
        "provider": "deepseek",
        "model": "deepseek-flash",
        "providers": {
            "deepseek": {
                "kind": "deepseek",
                "baseUrl": format!("{}/deepseek", server.base),
                "models": ["deepseek-flash"],
                "enabled": true
            }
        }
    });
    deep_merge(&mut cfg, &extra_config);
    write_json(&home.path().join("config.json"), &cfg);
    write_json(&home.path().join("auth.json"), &json!({"providers":{"deepseek":{"apiKey":"sk-deepseek-test"}}}));
    let host = Host::create(HostOptions {
        cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()),
        trusted: Some(true), ..Default::default()
    }).await.unwrap();
    (host, home, cwd)
}

#[tokio::test]
async fn deepseek_length_continuation_uses_prefix_beta_and_records_real_cost() {
    let calls = Arc::new(Mutex::new(0usize));
    let calls2 = calls.clone();
    let server = start_server(Arc::new(move |_url, body| {
        let mut n = calls2.lock().unwrap();
        *n += 1;
        let is_continuation = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "assistant" && m["prefix"] == true)).unwrap_or(false);
        if is_continuation {
            sse(vec![
                json!({"choices":[{"delta":{"content":" world"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":1000,"completion_tokens":5,"prompt_cache_hit_tokens":800,"prompt_cache_miss_tokens":200}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"Hello"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"length"}],"usage":{"prompt_tokens":1000,"completion_tokens":10,"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":1000}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({"providerRuntime":{"maxRetries":0,"baseDelayMs":1,"maxDelayMs":5}}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("say hello", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "Hello world");
    let usage = result.usage.unwrap();
    assert_eq!(usage.input_tokens, 2000);
    assert_eq!(usage.cached_tokens, 800);
    assert_eq!(usage.cache_miss_tokens, 1200);
    assert_eq!(usage.output_tokens, 15);
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].url, "/deepseek/chat/completions");
    assert_eq!(reqs[1].url, "/deepseek/beta/chat/completions");
    let first = reqs[0].body.as_ref().unwrap();
    assert_eq!(first["model"], "deepseek-flash");
    assert_eq!(first["thinking"], json!({"type":"enabled"}));
    assert_eq!(first["reasoning_effort"], "max");
    assert_eq!(first["tool_choice"], "auto");
    let second = reqs[1].body.as_ref().unwrap();
    let last = second["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["role"], "assistant");
    assert_eq!(last["content"], "Hello");
    assert_eq!(last["prefix"], true);
    let events = host.events();
    assert!(events.iter().any(|e| e["type"] == "provider_continue" && e["prefix"] == true));
    let assistant = events.iter().find(|e| e["type"] == "assistant_message").unwrap();
    assert!(assistant["cost"]["totalUsd"].as_f64().unwrap() > 0.0);
    assert!(assistant["cost"]["period"].as_str().unwrap() == "peak" || assistant["cost"]["period"].as_str().unwrap() == "off-peak");
    let end = events.iter().find(|e| e["type"] == "turn_end").unwrap();
    assert_eq!(end["status"], "completed");
    assert!(end["costUsd"].as_f64().unwrap() > 0.0);
    let meta = rt.lock().await.meta.clone();
    let totals = meta.extra.get("totals").unwrap();
    assert!(totals["costUsd"].as_f64().unwrap() > 0.0);
    assert_eq!(totals["cachedTokens"], 800);
    let last_req = meta.extra.get("lastRequestUsage").unwrap();
    assert!(last_req["costUsd"].as_f64().unwrap() > 0.0);
    host.shutdown().await;
}

#[tokio::test]
async fn deepseek_capacity_before_output_retries_then_reports_incomplete() {
    let calls = Arc::new(Mutex::new(0usize));
    let calls2 = calls.clone();
    let server = start_server(Arc::new(move |_url, _body| {
        let mut n = calls2.lock().unwrap();
        *n += 1;
        if *n == 1 {
            sse(vec![json!({"choices":[{"delta":{},"finish_reason":"insufficient_system_resource"}]})])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"recovered"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":2}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({"providerRuntime":{"maxRetries":2,"baseDelayMs":1,"maxDelayMs":5}}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("hi", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "recovered");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert!(!reqs[1].body.as_ref().unwrap()["messages"].as_array().unwrap().iter().any(|m| m["prefix"] == true));
    assert!(host.events().iter().any(|e| e["type"] == "provider_retry" && e["purpose"] == "chat-capacity"));
    host.shutdown().await;

    // Always unavailable and empty: retries exhaust and the turn is not marked completed.
    let server2 = start_server(Arc::new(|_url, _body| {
        sse(vec![json!({"choices":[{"delta":{},"finish_reason":"insufficient_system_resource"}]})])
    })).await;
    let (host2, _home2, _cwd2) = deepseek_host(&server2, json!({"providerRuntime":{"maxRetries":1,"baseDelayMs":1,"maxDelayMs":5}}), &[]).await;
    let rt2 = host2.new_session(None).await.unwrap();
    let result2 = { let mut r = rt2.lock().await; r.send_message("hi", vec![], None).await.unwrap() };
    assert_eq!(result2.status, "incomplete");
    assert!(result2.error.unwrap_or_default().contains("insufficient_system_resource"));
    assert_eq!(server2.seen.lock().unwrap().len(), 2);
    host2.shutdown().await;
}

#[tokio::test]
async fn deepseek_tool_loop_echoes_reasoning_content_for_tools_requests() {
    let server = start_server(Arc::new(|_url, body| {
        let has_tool_result = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "tool")).unwrap_or(false);
        if !has_tool_result {
            sse(vec![
                json!({"choices":[{"delta":{"reasoning_content":"I should read the note first."}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_read","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"note.txt\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":12}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"done"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":60,"completion_tokens":3}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({}), &[("note.txt", "hello from note")]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("read note", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "done");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    let second = reqs[1].body.as_ref().unwrap();
    let assistant = second["messages"].as_array().unwrap().iter().find(|m| m["role"] == "assistant" && m.get("tool_calls").is_some()).unwrap();
    assert_eq!(assistant["reasoning_content"], "I should read the note first.");
    assert_eq!(second["thinking"], json!({"type":"enabled"}));
    host.shutdown().await;
}

#[tokio::test]
async fn deepseek_summary_fold_disables_thinking_and_keeps_same_model() {
    let server = start_server(Arc::new(|_url, body| {
        if body["stream"] == false {
            json_resp(json!({
                "choices":[{"message":{"role":"assistant","content":"Objective: condensed summary of the investigation with files and next step."},"finish_reason":"stop"}],
                "usage":{"prompt_tokens":200,"completion_tokens":20,"prompt_cache_hit_tokens":0,"prompt_cache_miss_tokens":200}
            }))
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"ok"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":1}}),
            ])
        }
    })).await;
    let extra = json!({
        "provider": "deepseek",
        "providers": {"deepseek": {"modelMeta": {"deepseek-flash": {"contextWindow": 4000, "maxOutput": 500}}}},
        "context": {"compactAt": 0.68, "criticalAt": 0.86, "target": 0.32, "foldMinMessages": 4, "summaryMaxTokens": 220}
    });
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    {
        let mut r = rt.lock().await;
        for i in 0..8 {
            let label = if i % 2 == 0 { "user" } else { "assistant" };
            let text = format!("Turn {i}: {}", "investigate the failing boundary check and record the relevant file paths and decisions. ".repeat(12));
            host.store.append_message(&mut r.session, Message::new(label, json!(text)), Some("turn_fold")).unwrap();
            r.meta = r.session.meta.clone();
        }
    }
    let ledger = host.compact(&rt).await.unwrap();
    assert!(ledger.compacted, "expected compaction to fold messages");
    let reqs = server.seen.lock().unwrap().clone();
    assert!(!reqs.is_empty(), "summary request should reach the provider");
    let summary = reqs.iter().find(|r| r.body.as_ref().and_then(|b| b.get("stream")).and_then(Value::as_bool) == Some(false)).expect("summary completion request");
    let body = summary.body.as_ref().unwrap();
    assert_eq!(body["model"], "deepseek-flash");
    assert_eq!(body["thinking"], json!({"type":"disabled"}));
    assert!(body.get("tools").is_none());
    assert!(body.get("reasoning_effort").is_none());
    host.shutdown().await;
}

#[tokio::test]
async fn deepseek_strict_tools_and_native_server_tools_route_to_beta() {
    let server = start_server(Arc::new(|_url, _body| {
        sse(vec![
            json!({"choices":[{"delta":{"content":"ok"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":1}}),
        ])
    })).await;
    let extra = json!({
        "providers": {"deepseek": {"strictTools": true, "deepseekServerTools": true}}
    });
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("search", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].url, "/deepseek/beta/chat/completions");
    let body = reqs[0].body.as_ref().unwrap();
    let tools = body["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["type"] == "deepseek_web_search"));
    assert!(tools.iter().any(|t| t["type"] == "deepseek_read_url"));
    let func = tools.iter().find(|t| t["type"] == "function").unwrap();
    assert_eq!(func["function"]["strict"], true);
    let params = &func["function"]["parameters"];
    assert_eq!(params["additionalProperties"], false);
    let props = params["properties"].as_object().unwrap();
    let required: Vec<String> = params["required"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    for key in props.keys() { assert!(required.contains(key), "strict schema must require {key}"); }
    assert_eq!(body["thinking"], json!({"type":"enabled"}));
    host.shutdown().await;
}

#[tokio::test]
async fn deepseek_explorer_subagent_uses_non_thinking_route() {
    let server = start_server(Arc::new(|_url, body| {
        let has_tool_result = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "tool")).unwrap_or(false);
        if !has_tool_result {
            sse(vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_list","type":"function","function":{"name":"list_dir","arguments":"{}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":20,"completion_tokens":5}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"subagent finished"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":3}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({}), &[]).await;
    let out = host.run_subagent(None, "inspect the workspace", "explorer", None, "auto-edit", "all", 0, None, None).await.unwrap();
    assert_eq!(out, "subagent finished");
    let reqs = server.seen.lock().unwrap().clone();
    assert!(reqs.len() >= 2);
    let body = reqs[0].body.as_ref().unwrap();
    assert_eq!(body["thinking"], json!({"type":"disabled"}));
    assert!(body.get("reasoning_effort").is_none());
    host.shutdown().await;
}

async fn start_stall_server(first_partial: &'static str) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            let seen = seen_clone.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 8192];
                loop {
                    match stream.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&buf[..n]);
                            if let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") {
                                let headers_text = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                                let mut content_length = 0usize;
                                for line in headers_text.lines().skip(1) {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.eq_ignore_ascii_case("content-length") { content_length = v.trim().parse().unwrap_or(0); }
                                    }
                                }
                                if raw.len() >= hdr_end + 4 + content_length { break; }
                            }
                        }
                        Err(_) => break,
                    }
                }
                let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") else { return; };
                let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                let url = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
                let body: Value = serde_json::from_slice(raw.get(hdr_end + 4..).unwrap_or(&[])).unwrap_or_else(|_| json!({}));
                seen.lock().unwrap().push(Seen { url, body: Some(body.clone()) });
                let is_continuation = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "assistant" && m["prefix"] == true)).unwrap_or(false);
                if !is_continuation {
                    let partial = format!("data: {}\n\n", json!({"choices":[{"delta":{"content": first_partial}}]}));
                    let header = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: 1000000\r\nconnection: close\r\n\r\n";
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(partial.as_bytes()).await;
                    let _ = stream.flush().await;
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                } else {
                    let (ct, response_body) = sse(vec![
                        json!({"choices":[{"delta":{"content":" rest"}}]}),
                        json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":2}}),
                    ]);
                    let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: {ct}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", response_body.len(), response_body);
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.flush().await;
                }
            });
        }
    });
    Server { base: format!("http://127.0.0.1:{}", addr.port()), seen }
}

#[tokio::test]
async fn deepseek_capabilities_work_through_openai_compatible_gateway() {
    let server = start_server(Arc::new(|_url, body| {
        let is_cont = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "user" && m["content"].as_str().unwrap_or("").contains("Continue from where"))).unwrap_or(false);
        if is_cont {
            sse(vec![
                json!({"choices":[{"delta":{"content":" there"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":20,"completion_tokens":2}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"hi"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"length"}],"usage":{"prompt_tokens":20,"completion_tokens":2}}),
            ])
        }
    })).await;
    let extra = json!({"providers": {"deepseek": {"kind": "openai-compatible", "strictTools": true, "deepseekServerTools": true}}});
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("hello", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "hi there");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert_eq!(reqs[0].url, "/deepseek/chat/completions");
    let first = reqs[0].body.as_ref().unwrap();
    assert_eq!(first["thinking"], json!({"type":"enabled"}));
    let tools = first["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["type"] == "deepseek_web_search"));
    assert!(tools.iter().any(|t| t["type"] == "deepseek_read_url"));
    let func = tools.iter().find(|t| t["type"] == "function").unwrap();
    assert_eq!(func["function"]["strict"], true);
    assert_eq!(reqs[1].url, "/deepseek/chat/completions");
    let second = reqs[1].body.as_ref().unwrap();
    let second_msgs = second["messages"].as_array().unwrap();
    assert!(second_msgs.iter().all(|m| m.get("prefix").is_none()), "third-party gateways must not receive prefix: true");
    let last = second_msgs.last().unwrap();
    assert_eq!(last["role"], "user");
    assert!(last["content"].as_str().unwrap().contains("Continue from where"));
    let events = host.events();
    assert!(events.iter().any(|e| e["type"] == "provider_continue" && e["prefix"] == false));
    host.shutdown().await;
}

#[tokio::test]
async fn deepseek_summary_disables_thinking_on_openai_compatible_gateway() {
    let server = start_server(Arc::new(|_url, body| {
        if body["stream"] == false {
            json_resp(json!({
                "choices":[{"message":{"role":"assistant","content":"Objective: gateway summary of the investigation with enough length."},"finish_reason":"stop"}],
                "usage":{"prompt_tokens":100,"completion_tokens":10}
            }))
        } else { sse(vec![json!({"choices":[{"delta":{"content":"ok"}}]})]) }
    })).await;
    let extra = json!({
        "providers": {"deepseek": {"kind": "openai-compatible", "modelMeta": {"deepseek-flash": {"contextWindow": 4000, "maxOutput": 500}}}},
        "context": {"compactAt": 0.68, "criticalAt": 0.86, "target": 0.32, "foldMinMessages": 4, "summaryMaxTokens": 220}
    });
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    {
        let mut r = rt.lock().await;
        for i in 0..8 {
            let label = if i % 2 == 0 { "user" } else { "assistant" };
            let text = format!("Turn {i}: {}", "investigate the failing boundary check and record paths and decisions. ".repeat(12));
            host.store.append_message(&mut r.session, Message::new(label, json!(text)), Some("turn_fold")).unwrap();
            r.meta = r.session.meta.clone();
        }
    }
    let ledger = host.compact(&rt).await.unwrap();
    assert!(ledger.compacted);
    let reqs = server.seen.lock().unwrap().clone();
    let summary = reqs.iter().find(|r| r.body.as_ref().and_then(|b| b.get("stream")).and_then(Value::as_bool) == Some(false)).unwrap();
    assert_eq!(summary.body.as_ref().unwrap()["thinking"], json!({"type":"disabled"}));
    host.shutdown().await;
}

#[tokio::test]
async fn incomplete_length_with_tool_calls_drops_unexecuted_calls_from_history() {
    let calls = Arc::new(Mutex::new(0usize));
    let calls2 = calls.clone();
    let server = start_server(Arc::new(move |_url, _body| {
        let mut n = calls2.lock().unwrap();
        *n += 1;
        if *n == 1 {
            sse(vec![
                json!({"choices":[{"delta":{"content":"partial "}}]}),
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_cut","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"trunc"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"length"}],"usage":{"prompt_tokens":30,"completion_tokens":8}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"next ok"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":3}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({"providerRuntime":{"maxRetries":0,"baseDelayMs":1,"maxDelayMs":5}}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let first = { let mut r = rt.lock().await; r.send_message("read", vec![], None).await.unwrap() };
    assert_eq!(first.status, "incomplete");
    let messages = rt.lock().await.messages();
    let assistant = messages.iter().rev().find(|m| m.role == "assistant").unwrap();
    assert_eq!(assistant.text(), "partial ");
    assert!(assistant.tool_calls.is_none(), "unexecuted truncated tool calls must not be persisted");
    let second = { let mut r = rt.lock().await; r.send_message("continue", vec![], None).await.unwrap() };
    assert_eq!(second.status, "completed");
    assert_eq!(second.text, "next ok");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    assert!(reqs[1].body.as_ref().unwrap()["messages"].as_array().unwrap().iter().all(|m| m.get("tool_calls").is_none()));
    host.shutdown().await;
}

#[tokio::test]
async fn stream_interruption_continues_from_emitted_partial_text() {
    let server = start_stall_server("partial").await;
    let extra = json!({"providerRuntime":{"streamIdleMs":80,"maxRetries":0,"baseDelayMs":1,"maxDelayMs":5}});
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("hello", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "partial rest");
    let messages = rt.lock().await.messages();
    let assistant = messages.iter().rev().find(|m| m.role == "assistant").unwrap();
    assert_eq!(assistant.text(), "partial rest");
    let events = host.events();
    assert!(events.iter().any(|e| e["type"] == "provider_continue"));
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    let last = reqs[1].body.as_ref().unwrap()["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["role"], "assistant");
    assert_eq!(last["content"], "partial");
    assert_eq!(last["prefix"], true);
    host.shutdown().await;
}

#[tokio::test]
async fn malformed_tool_arguments_surface_as_tool_errors_for_model_repair() {
    let server = start_server(Arc::new(|_url, body| {
        let has_tool_result = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "tool")).unwrap_or(false);
        if !has_tool_result {
            sse(vec![
                json!({"choices":[{"delta":{"tool_calls":[
                    {"index":0,"id":"call_bad","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"note.txt\""}},
                    {"index":1,"id":"call_arr","type":"function","function":{"name":"read_file","arguments":"[\"note.txt\"]"}}
                ]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":40,"completion_tokens":12}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"repaired"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":60,"completion_tokens":3}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({}), &[("note.txt", "hello from note")]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("read note", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed");
    assert_eq!(result.text, "repaired");
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2);
    let second = reqs[1].body.as_ref().unwrap();
    let tool_msgs: Vec<&Value> = second["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!(tool_msgs.len(), 2, "both malformed calls must be answered with tool results");
    let bad = tool_msgs.iter().find(|m| m["tool_call_id"] == "call_bad").unwrap();
    let bad_text = bad["content"].as_str().unwrap_or_default();
    assert!(bad_text.contains("Invalid arguments for tool `read_file`"), "{bad_text}");
    assert!(bad_text.contains("not valid JSON"), "{bad_text}");
    assert!(bad_text.contains("{\"path\":\"note.txt\""), "raw fragment must be echoed: {bad_text}");
    assert!(!bad_text.contains("hello from note"), "tool must not run with silently empty args");
    let arr = tool_msgs.iter().find(|m| m["tool_call_id"] == "call_arr").unwrap();
    let arr_text = arr["content"].as_str().unwrap_or_default();
    assert!(arr_text.contains("must be a JSON object, got an array"), "{arr_text}");
    let events = host.events();
    let failed_ends = events.iter().filter(|e| e["type"] == "tool_end" && e["status"] == "failed").count();
    assert_eq!(failed_ends, 2, "tool_end should report failed for malformed arguments");
    let start_with_error = events.iter().find(|e| e["type"] == "tool_start" && e["id"] == "call_bad").unwrap();
    assert!(start_with_error["argsError"].as_str().unwrap_or("").contains("Invalid arguments"));
    host.shutdown().await;
}


#[tokio::test]
async fn context_overflow_error_compacts_and_retries_once() {
    let calls = Arc::new(Mutex::new(0usize));
    let calls2 = calls.clone();
    let server = start_raw_server(Arc::new(move |_url, body| {
        let mut n = calls2.lock().unwrap(); *n += 1;
        if *n == 1 {
            let _ = body;
            return (400, "application/json".into(), json!({"error":{"message":"This model's maximum context length is 128000 tokens. However, your messages resulted in 200000 tokens.","type":"invalid_request_error","code":"context_length_exceeded"}}).to_string());
        }
        let (ct, text) = sse(vec![
            json!({"choices":[{"delta":{"content":"recovered after compaction"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":5}}),
        ]);
        (200, ct, text)
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let result = { let mut r = rt.lock().await; r.send_message("a very long prompt", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed", "{:?}", result.error);
    assert_eq!(result.text, "recovered after compaction");
    assert_eq!(*calls.lock().unwrap(), 2, "one overflow failure + one successful retry");
    host.shutdown().await;
}

#[tokio::test]
async fn steering_message_is_injected_after_tool_before_next_model_call() {
    let server = start_server(Arc::new(|_url, body| {
        let has_tool_result = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "tool")).unwrap_or(false);
        if !has_tool_result {
            sse(vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_sleep","type":"function","function":{"name":"bash","arguments":"{\"command\":\"sleep 0.7\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":200,"completion_tokens":20}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"steered final answer"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":220,"completion_tokens":5}}),
            ])
        }
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({"mode":"full-auto"}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let sid = rt.lock().await.id.clone();
    let rt_task = rt.clone();
    let task = tokio::spawn(async move {
        let mut r = rt_task.lock().await;
        r.send_message("run a slow tool", vec![], None).await.unwrap()
    });
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    host.steer(&sid, "steer: mention the blue door").unwrap();
    let result = tokio::time::timeout(std::time::Duration::from_secs(10), task).await.expect("steering turn timed out").unwrap();
    assert_eq!(result.status, "completed", "{:?}", result.error);
    let reqs = server.seen.lock().unwrap().clone();
    assert_eq!(reqs.len(), 2, "tool call request + steered follow-up request");
    let second = reqs[1].body.as_ref().unwrap();
    let messages = second["messages"].as_array().unwrap();
    let tool_idx = messages.iter().position(|m| m["role"] == "tool").expect("tool result present");
    let steer_idx = messages.iter().position(|m| m["role"] == "user" && m["content"].as_str().map(|s| s.contains("blue door")).unwrap_or(false)).expect("steering user message delivered");
    assert!(steer_idx > tool_idx, "steering must arrive after the tool result, before the next model request");
    host.shutdown().await;
}

#[tokio::test]
async fn subagent_inherits_parent_session_selection() {
    let server = start_server(Arc::new(|url, body| {
        if url.starts_with("/alt/") {
            assert_eq!(body["model"].as_str(), Some("alt-model"));
            return sse(vec![
                json!({"choices":[{"delta":{"content":"child used alt route"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":30,"completion_tokens":4}}),
            ]);
        }
        let has_tool_result = body["messages"].as_array().map(|a| a.iter().any(|m| m["role"] == "tool")).unwrap_or(false);
        if !has_tool_result {
            sse(vec![
                json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_agent","type":"function","function":{"name":"agent","arguments":"{\"prompt\":\"inspect the repo\",\"role\":\"explorer\"}"}}]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":50,"completion_tokens":10}}),
            ])
        } else {
            sse(vec![
                json!({"choices":[{"delta":{"content":"done"}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":60,"completion_tokens":2}}),
            ])
        }
    })).await;
    let extra = json!({
        "mode": "full-auto",
        "providers": {"alt": {"kind": "openai-compatible", "label": "Alt", "baseUrl": format!("{}/alt", server.base), "models": ["alt-model"], "enabled": true}}
    });
    let (host, _home, _cwd) = deepseek_host(&server, extra, &[]).await;
    let rt = host.new_session(None).await.unwrap();
    { let mut r = rt.lock().await; r.set_model(Some("alt"), Some("alt-model"), None).await.unwrap(); }
    let result = { let mut r = rt.lock().await; r.send_message("delegate this", vec![], None).await.unwrap() };
    assert_eq!(result.status, "completed", "{:?}", result.error);
    let reqs = server.seen.lock().unwrap().clone();
    assert!(reqs.iter().any(|r| r.url.starts_with("/alt/") && r.body.as_ref().and_then(|b| b["model"].as_str()) == Some("alt-model")), "subagent must use the parent session's selected provider/model");
    host.shutdown().await;
}

#[tokio::test]
async fn abort_mid_multitool_batch_persists_every_tool_result_and_next_turn_succeeds() {
    let calls = Arc::new(Mutex::new(0usize));
    let calls2 = calls.clone();
    let server = start_server(Arc::new(move |_url, body| {
        let mut n = calls2.lock().unwrap(); *n += 1;
        if *n == 1 {
            return sse(vec![
                json!({"choices":[{"delta":{"tool_calls":[
                    {"index":0,"id":"call_slow","type":"function","function":{"name":"bash","arguments":"{\"command\":\"sleep 5\"}"}},
                    {"index":1,"id":"call_second","type":"function","function":{"name":"list_dir","arguments":"{}"}}
                ]}}]}),
                json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":100,"completion_tokens":10}}),
            ]);
        }
        let _ = body;
        sse(vec![
            json!({"choices":[{"delta":{"content":"continued cleanly"}}]}),
            json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":120,"completion_tokens":4}}),
        ])
    })).await;
    let (host, _home, _cwd) = deepseek_host(&server, json!({"mode":"full-auto"}), &[]).await;
    let rt = host.new_session(None).await.unwrap();
    let sid = rt.lock().await.id.clone();
    let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag_cancel = flag.clone();
    let rt_task = rt.clone();
    let task = tokio::spawn(async move {
        let mut r = rt_task.lock().await;
        r.send_message("run two tools", vec![], Some(flag_cancel)).await.unwrap()
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    flag.store(true, std::sync::atomic::Ordering::SeqCst);
    let abort_started = std::time::Instant::now();
    let result = tokio::time::timeout(std::time::Duration::from_secs(3), task).await.expect("aborted turn hung").unwrap();
    assert!(abort_started.elapsed() < std::time::Duration::from_secs(2), "abort must interrupt the running tool promptly, took {:?}", abort_started.elapsed());
    assert_eq!(result.status, "aborted", "{:?}", result.error);
    let saved = host.store.load(&sid).unwrap();
    let msgs = host.store.messages(&saved);
    let assistant_idx = msgs.iter().position(|m| m.role == "assistant" && m.tool_calls.is_some()).expect("assistant tool batch saved");
    let call_ids: Vec<String> = msgs[assistant_idx].tool_calls.as_ref().unwrap().iter().map(|c| c.id.clone()).collect();
    assert_eq!(call_ids.len(), 2);
    for id in &call_ids {
        assert!(msgs[assistant_idx + 1..].iter().any(|m| m.role == "tool" && m.tool_call_id.as_deref() == Some(id.as_str())), "missing tool result for {id}: {msgs:?}");
    }
    // Next turn must be accepted with the repaired history.
    let result2 = { let mut r = rt.lock().await; r.send_message("continue", vec![], None).await.unwrap() };
    assert_eq!(result2.status, "completed", "{:?}", result2.error);
    let reqs = server.seen.lock().unwrap().clone();
    let last_req = reqs.last().unwrap().body.as_ref().unwrap();
    let sent_msgs = last_req["messages"].as_array().unwrap();
    for id in &call_ids {
        assert!(sent_msgs.iter().any(|m| m["role"] == "tool" && m["tool_call_id"].as_str() == Some(id.as_str())), "provider request missing tool result for {id}");
    }
    host.shutdown().await;
}
