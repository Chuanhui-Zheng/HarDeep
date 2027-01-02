use hardeep::core::*;
use hardeep::provider::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn parse_sse_all(input: &str) -> Vec<SseEvent> {
    let mut p = SseParser::new(); let mut out = Vec::new();
    for ch in input.as_bytes().chunks(3) { p.feed_str_chunk(std::str::from_utf8(ch).unwrap_or(""), &mut out).unwrap(); }
    p.finish(&mut out); out
}

#[test]
fn sse_parser_incremental_crlf_split_and_tail() {
    let events = parse_sse_all("event: message\r\ndata: {\"a\":1}\r\n\r\ndata: second\n\n");
    assert_eq!(events, vec![
        SseEvent { event: "message".into(), data: "{\"a\":1}".into(), id: None },
        SseEvent { event: "message".into(), data: "second".into(), id: None },
    ]);
    let mut p = SseParser::new(); let mut out = Vec::new();
    p.feed_str_chunk("data: tail-without-blank-line", &mut out).unwrap(); p.finish(&mut out);
    assert_eq!(out.len(), 1); assert_eq!(out[0].data, "tail-without-blank-line");
    let comments = parse_sse_all(": keep-alive\n\nid: 7\ndata: x\n\n");
    assert_eq!(comments, vec![SseEvent { event: "message".into(), data: "x".into(), id: Some("7".into()) }]);
    // exact chunk split CR/LF
    let mut p = SseParser::new(); let mut out = Vec::new();
    p.feed_str_chunk("event: message\r", &mut out).unwrap();
    p.feed_str_chunk("\ndata: {\"a\":", &mut out).unwrap();
    p.feed_str_chunk("1}\r\n\r", &mut out).unwrap();
    p.feed_str_chunk("\n", &mut out).unwrap();
    assert_eq!(out, vec![SseEvent { event: "message".into(), data: "{\"a\":1}".into(), id: None }]);
}

#[test]
fn retry_helpers_bounded_and_retry_after() {
    assert_eq!(parse_retry_after("2", 0), Some(2000));
    assert_eq!(parse_retry_after("", 0), None);
    let now = now_ms();
    let future = format!("Wed, 21 Dec 2026 00:00:05 GMT");
    let _ = future;
    let future = {
        // construct HTTP-date 5 seconds ahead using fixed known future relative to now
        let secs = (now / 1000) as i64 + 5;
        let days = secs / 86400; let rem = secs % 86400; let (y, mo, d) = civil_from_days(days);
        let names = ["Sun","Mon","Tue","Wed","Thu","Fri","Sat"];
        let wd = names[((days + 4) % 7) as usize];
        let months = ["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"];
        format!("{wd}, {:02} {} {:04} {:02}:{:02}:{:02} GMT", d, months[(mo - 1) as usize], y, rem / 3600, (rem % 3600) / 60, rem % 60)
    };
    let ms = parse_retry_after(&future, now).unwrap();
    assert!(ms > 2500 && ms <= 6000, "ms={ms} future={future}");
    assert_eq!(compute_backoff(2, 500, 10_000, 0.1, 0.5, None), 2000);
    assert_eq!(compute_backoff(0, 500, 10_000, 0.1, 0.5, Some(3000)), 3000);
    assert_eq!(is_retryable_status(429), true);
    assert_eq!(is_retryable_status(404), false);
}
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[test]
fn body_builder_usage_and_cache() {
    let body = build_chat_body("m", &[Message::user("hi")], Some(&[json!({"type":"function","function":{"name":"x"}})]), Some(100), None, "high", true, true, true);
    assert_eq!(body["model"], "m"); assert_eq!(body["stream"], true); assert_eq!(body["stream_options"], json!({"include_usage": true}));
    assert_eq!(body["reasoning_effort"], "high"); assert_eq!(body["tool_choice"], "auto"); assert_eq!(body["max_tokens"], 100);
    let plain = build_chat_body("m", &[], None, None, None, "high", false, true, false);
    assert_eq!(plain, json!({"model":"m","messages":[],"stream":false}));
    assert_eq!(normalize_base_url("https://api.deepseek.com/v1/chat/completions/"), "https://api.deepseek.com/v1");
    assert_eq!(normalize_base_url("https://host/v1/models"), "https://host/v1");
    let deep = normalize_usage(&json!({"prompt_tokens":1000,"completion_tokens":50,"prompt_cache_hit_tokens":800,"prompt_cache_miss_tokens":200,"completion_tokens_details":{"reasoning_tokens":12}})).unwrap();
    assert_eq!(deep.cache_hit_rate, 0.8); assert!(deep.cache_reported); assert_eq!(deep.reasoning_tokens, 12);
    let oa = normalize_usage(&json!({"prompt_tokens":1000,"completion_tokens":10,"prompt_tokens_details":{"cached_tokens":500}})).unwrap();
    assert_eq!(oa.cached_tokens, 500); assert_eq!(oa.cache_miss_tokens, 500);
    let anth = normalize_usage(&canonical_anthropic_usage(&json!({"input_tokens":100,"cache_read_input_tokens":300,"cache_creation_input_tokens":100,"output_tokens":20}))).unwrap();
    assert_eq!(anth.input_tokens, 500); assert_eq!(anth.cached_tokens, 300); assert_eq!(anth.cache_hit_rate, 0.6);
    assert_eq!(anth.cache_miss_tokens, 200, "anthropic cache_creation is a subset of prompt tokens, not a miss report");
    assert!(anth.cache_reported);
    let oc = normalize_usage(&canonical_anthropic_usage(&json!({"input_tokens":33,"output_tokens":12,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"opencode":{"tokens":{"input":33,"output":12,"reasoning":10}}}))).unwrap();
    assert_eq!(oc.reasoning_tokens, 10, "OpenCode gateway reasoning token count is kept");
    let second = normalize_usage(&json!({"prompt_tokens":500,"completion_tokens":10,"prompt_cache_hit_tokens":400,"prompt_cache_miss_tokens":100})).unwrap();
    let first_step = add_usage(None, Some(&anth));
    assert_eq!(first_step.requests, Some(1));
    let summed = add_usage(Some(&first_step), Some(&second));
    assert!(summed.cache_reported, "aggregated usage keeps the cache-reported flag");
    assert!((summed.cache_hit_rate - 0.7).abs() < 1e-9, "aggregated hit rate is recomputed: {}", summed.cache_hit_rate);
    assert_eq!(summed.requests, Some(2));
    assert_eq!(summed.cache_miss_tokens, 300);
    assert_eq!(summed.cached_tokens, 700);
    let gem = normalize_usage(&canonical_gemini_usage(&json!({"promptTokenCount":400,"candidatesTokenCount":25,"cachedContentTokenCount":200,"thoughtsTokenCount":5}))).unwrap();
    assert_eq!(gem.input_tokens, 400); assert_eq!(gem.output_tokens, 30); assert_eq!(gem.cached_tokens, 200); assert_eq!(gem.reasoning_tokens, 5);
    assert!(normalize_usage(&Value::Null).is_none());
    let u = Usage { cached_tokens: 100, cache_miss_tokens: 100, output_tokens: 10, ..Default::default() };
    let pricing = builtin_model_pricing("deepseek-flash").unwrap();
    let off = effective_cost(&u, "deepseek-flash", &pricing, 0); // 1970-01-01 Thursday 00:00 UTC = off-peak
    let expected = 100.0 / 1_000_000.0 * 0.003 + 100.0 / 1_000_000.0 * 0.15 + 10.0 / 1_000_000.0 * 0.60;
    assert!((off - expected).abs() < 1e-12, "off={off} expected={expected}");
    let breakdown = estimate_cost("deepseek-flash", &pricing, &u, 0);
    let expected_saved = 100.0 / 1_000_000.0 * (0.15 - 0.003);
    assert!((breakdown.cache_saved_usd - expected_saved).abs() < 1e-12, "cache savings apply to hit tokens: {}", breakdown.cache_saved_usd);
    assert!(format_usage_line(&deep).contains("in 1000 (cache 80%)"));
}

#[test]
fn summary_cache_disk_bounded_reuse() {
    let dir = TempDir::new().unwrap();
    let key = make_summary_cache_key("m", "same input", SUMMARY_PROMPT_VERSION, "fold");
    assert_eq!(key, make_summary_cache_key("m", "same input", SUMMARY_PROMPT_VERSION, "fold"));
    assert_ne!(key, make_summary_cache_key("m2", "same input", SUMMARY_PROMPT_VERSION, "fold"));
    assert_ne!(key, make_summary_cache_key("m", "same input", SUMMARY_PROMPT_VERSION, "consolidate"));
    let cache = SummaryCache::new(Some(dir.path().to_path_buf()), 4, 30, true);
    assert!(cache.get(&key).is_none());
    cache.set(&key, json!("summary text"));
    assert_eq!(cache.get(&key).unwrap(), json!("summary text"));
    for i in 2..=5 { cache.set(&make_summary_cache_key("m", &i.to_string(), SUMMARY_PROMPT_VERSION, "fold"), json!(format!("v{i}"))); }
    assert_eq!(cache.len(), 4);
    let reopened = SummaryCache::new(Some(dir.path().to_path_buf()), 4, 30, true);
    assert_eq!(reopened.get(&make_summary_cache_key("m", "5", SUMMARY_PROMPT_VERSION, "fold")).unwrap(), json!("v5"));
    assert!(reopened.snapshot_stats().disk_hits >= 1);
}

#[test]
fn protocols_kinds_conversions_and_headers() {
    assert_eq!(infer_kind_from_url("https://api.deepseek.com"), "deepseek");
    assert_eq!(infer_kind_from_url("https://api.deepseek.com/v1"), "deepseek");
    assert_eq!(infer_kind_from_url("https://api.anthropic.com/v1/messages"), "anthropic-compatible");
    assert_eq!(infer_kind_from_url("https://generativelanguage.googleapis.com/v1beta/models"), "gemini");
    assert_eq!(infer_kind_from_url("http://127.0.0.1:11434/v1"), "openai-compatible");
    assert_eq!(candidate_kinds_for_url("https://api.deepseek.com")[0], "deepseek");
    assert_eq!(candidate_kinds_for_url("https://proxy.example/v1"), vec!["openai-compatible", "anthropic-compatible", "gemini"]);
    assert_eq!(normalize_base_for_kind("anthropic-compatible", "https://api.anthropic.com/v1/messages"), "https://api.anthropic.com");
    assert_eq!(protocol_endpoint("anthropic-compatible", "https://api.anthropic.com/v1", "chat", ""), "https://api.anthropic.com/v1/messages");
    assert_eq!(protocol_endpoint("gemini", "https://generativelanguage.googleapis.com/v1beta", "stream", "gemini-2.5-pro"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse");
    assert_eq!(protocol_endpoint("gemini", "https://generativelanguage.googleapis.com", "chat", "gemini-2.5-pro"), "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-pro:generateContent");
    assert_eq!(protocol_endpoint("deepseek", "https://api.deepseek.com/v1", "chat", ""), "https://api.deepseek.com/chat/completions");
    assert_eq!(protocol_endpoint("openai-compatible", "http://localhost:11434/v1", "models", ""), "http://localhost:11434/v1/models");
    let parts = content_parts(&json!([{"type":"text","text":"look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}},{"type":"input_image","image_url":"data:image/jpeg;base64,BBBB"},"tail"]));
    assert_eq!(parts[1].kind, "image"); assert_eq!(parts[1].mime_type.as_deref(), Some("image/png")); assert_eq!(parts[1].data.as_deref(), Some("AAAA"));
    assert_eq!(parts[2].mime_type.as_deref(), Some("image/jpeg")); assert_eq!(parts[3].text.as_deref(), Some("tail"));
    assert_eq!(content_to_text(&json!([{"type":"text","text":"see"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AA"}}])), "see\n[image]");

    let request = json!({
        "model":"claude-x","max_tokens":512,"stream":true,
        "messages":[
            {"role":"system","content":"system rules"},
            {"role":"user","content":[{"type":"text","text":"inspect"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]},
            {"role":"assistant","content":"","tool_calls":[{"id":"t1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a.js\"}"}}]},
            {"role":"tool","tool_call_id":"t1","content":"file body"},
            {"role":"user","content":"next"}
        ],
        "tools":[{"type":"function","function":{"name":"read_file","description":"read","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}}],
        "reasoning_effort":"high","temperature":0.2
    });
    let req = to_anthropic_request(&request);
    assert_eq!(req["system"], "system rules"); assert_eq!(req["stream"], true); assert_eq!(req["max_tokens"], 512);
    assert_eq!(req["messages"][0]["content"][1]["source"]["type"], "base64");
    assert_eq!(req["messages"][0]["content"][1]["source"]["media_type"], "image/png");
    assert_eq!(req["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(req["messages"][1]["content"][0]["input"], json!({"path":"a.js"}));
    assert_eq!(req["messages"][2]["role"], "user"); assert_eq!(req["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(req["messages"][2]["content"][0]["tool_use_id"], "t1"); assert_eq!(req["messages"][2]["content"][1]["text"], "next");
    assert_eq!(req["tools"][0]["input_schema"]["type"], "object"); assert!(req.get("reasoning_effort").is_none()); assert_eq!(req["temperature"], 0.2);
    let parsed = anthropic_text_from_message(&json!({"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"answer"},{"type":"tool_use","id":"tu1","name":"bash","input":{"command":"ls"}}],"stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":4}}));
    assert_eq!(parsed.0.reasoning_content.as_deref(), Some("hmm")); assert_eq!(parsed.0.text(), "answer"); assert_eq!(parsed.0.tool_calls.unwrap()[0].function.name, "bash"); assert_eq!(parsed.1.as_deref(), Some("tool_calls"));
    let gem_req = json!({
        "model":"gemini-x","max_tokens":300,"temperature":0.1,
        "messages":[
            {"role":"system","content":"rules"},
            {"role":"user","content":[{"type":"text","text":"look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]},
            {"role":"assistant","content":"checking","tool_calls":[{"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"path\":\"a.js\"}"}}]},
            {"role":"tool","tool_call_id":"c1","content":"file body"},
            {"role":"assistant","content":"done"}
        ],
        "tools":[{"type":"function","function":{"name":"read_file","description":"read","parameters":{"type":"object","additionalProperties":false,"properties":{"path":{"type":"string","default":"x"}}}}}]
    });
    let greq = to_gemini_request(&gem_req);
    assert_eq!(greq["systemInstruction"]["parts"][0]["text"], "rules");
    assert_eq!(greq["contents"][0]["role"], "user"); assert_eq!(greq["contents"][0]["parts"][1], json!({"inlineData":{"mimeType":"image/png","data":"AAAA"}}));
    assert_eq!(greq["contents"][1]["role"], "model"); assert_eq!(greq["contents"][1]["parts"][1], json!({"functionCall":{"name":"read_file","args":{"path":"a.js"}}}));
    assert_eq!(greq["contents"][2]["parts"][0]["functionResponse"]["name"], "read_file");
    assert_eq!(greq["contents"][2]["parts"][0]["functionResponse"]["response"]["result"], "file body");
    assert_eq!(greq["tools"][0]["functionDeclarations"][0]["parameters"].get("additionalProperties"), None);
    assert_eq!(greq["tools"][0]["functionDeclarations"][0]["parameters"]["properties"]["path"].get("default"), None);
    assert_eq!(greq["generationConfig"], json!({"maxOutputTokens":300,"temperature":0.1}));
    let ds_gem = to_gemini_request(&json!({
        "model": "deepseek-v4-pro",
        "messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "content": "answer", "reasoning_content": "prior thought"},
            {"role": "user", "content": "again"}
        ]
    }));
    let ds_parts = ds_gem["contents"][1]["parts"].as_array().unwrap();
    assert_eq!(ds_parts[0], json!({"text": "prior thought", "thought": true}));
    assert_eq!(ds_parts[1], json!({"text": "answer"}));
    let gparsed = gemini_text_from_response(&json!({"candidates":[{"content":{"parts":[{"text":"thinking","thought":true},{"text":"answer"},{"functionCall":{"name":"bash","args":{"command":"pwd"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":20,"candidatesTokenCount":5,"thoughtsTokenCount":2,"cachedContentTokenCount":10}}));
    assert_eq!(gparsed.0.reasoning_content.as_deref(), Some("thinking")); assert_eq!(gparsed.0.text(), "answer"); assert_eq!(gparsed.0.tool_calls.unwrap()[0].function.name, "bash"); assert_eq!(gparsed.1.as_deref(), Some("tool_calls"));
    assert_eq!(gemini_finish_reason("MAX_TOKENS", false).as_deref(), Some("length")); assert_eq!(gemini_finish_reason("SAFETY", false).as_deref(), Some("content_filter"));
    assert_eq!(gemini_model_ids(&json!({"models":[{"name":"models/a","supportedGenerationMethods":["generateContent"]},{"name":"models/b","supportedGenerationMethods":["embedContent"]}]})), vec!["a"]);

    let opencode = ChatClient::new("anthropic-compatible", "https://opencode.ai/inference/go", "ok", "oc").with_session("ses_abc123");
    assert_eq!(opencode.affinity_header.as_deref(), Some("x-opencode-session"));
    assert_eq!(opencode.build_headers(true).get("x-opencode-session").map(String::as_str), Some("ses_abc123"));
    let anthropic = ChatClient::new("anthropic-compatible", "https://api.anthropic.com/v1/messages", "ak", "a");
    assert_eq!(anthropic.endpoint("/chat/completions"), "https://api.anthropic.com/v1/messages");
    let ah = anthropic.build_headers(true);
    assert_eq!(ah.get("x-api-key").map(String::as_str), Some("ak")); assert_eq!(ah.get("anthropic-version").map(String::as_str), Some("2023-06-01")); assert!(ah.get("Accept").unwrap().contains("text/event-stream"));
    let gemini = ChatClient::new("gemini", "https://generativelanguage.googleapis.com", "gk", "g");
    assert_eq!(gemini.endpoint("/models"), "https://generativelanguage.googleapis.com/v1beta/models");
    assert!(gemini.build_headers(false).get("Authorization").is_none()); assert_eq!(gemini.build_headers(false).get("x-goog-api-key").map(String::as_str), Some("gk"));
    let openai = ChatClient::new("openai-compatible", "http://127.0.0.1:11434/v1", "", "o");
    assert!(openai.allow_keyless);
}

#[tokio::test]
async fn missing_key_errors_before_network() {
    let remote = ChatClient::new("openai-compatible", "https://example.invalid/v1", "", "r");
    let err = remote.list_models().await.unwrap_err();
    assert_eq!(err.code, "MISSING_API_KEY");
    let err2 = discover_provider("auto", "https://example.invalid/v1", "", &ProviderRuntimeConfig::default()).await.unwrap_err();
    assert_eq!(err2.code, "MISSING_API_KEY");
}

// ── local HTTP wire server ──────────────────────────────────────────────
#[derive(Clone, Debug)]
struct Recorded { method: String, url: String, headers: BTreeMap<String, String>, body: Option<Value> }
struct WireServer { base: String, seen: Arc<Mutex<Vec<Recorded>>> }
async fn start_wire_server() -> WireServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Arc<Mutex<Vec<Recorded>>> = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else { break; };
            let seen = seen_clone.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new(); let mut buf = [0u8; 4096];
                loop {
                    match stream.read(&mut buf).await { Ok(0) => break, Ok(n) => { raw.extend_from_slice(&buf[..n]); if let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") {
                        let headers_text = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                        let mut content_length = 0usize;
                        for line in headers_text.lines().skip(1) { if let Some((k, v)) = line.split_once(':') { if k.eq_ignore_ascii_case("content-length") { content_length = v.trim().parse().unwrap_or(0); } } }
                        if raw.len() >= hdr_end + 4 + content_length { break; }
                    } }, Err(_) => break }
                }
                let Some(hdr_end) = find_bytes(&raw, b"\r\n\r\n") else { return; };
                let head = String::from_utf8_lossy(&raw[..hdr_end]).to_string();
                let mut lines = head.lines(); let req_line = lines.next().unwrap_or(""); let mut parts = req_line.split_whitespace(); let method = parts.next().unwrap_or("").to_string(); let url = parts.next().unwrap_or("").to_string();
                let mut headers = BTreeMap::new(); for line in lines { if let Some((k, v)) = line.split_once(':') { headers.insert(k.to_lowercase(), v.trim().to_string()); } }
                let body_raw = raw.get(hdr_end + 4..).unwrap_or(&[]); let body: Option<Value> = serde_json::from_slice(body_raw).ok();
                seen.lock().unwrap().push(Recorded { method: method.clone(), url: url.clone(), headers: headers.clone(), body: body.clone() });
                let json_resp = |v: Value, extra: &str| format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n{extra}content-length: {}\r\nconnection: close\r\n\r\n{}", v.to_string().len(), v);
                let sse_resp = |events: Vec<String>| { let body = events.iter().map(|e| format!("{e}\n\n")).collect::<String>(); format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", body.len(), body) };
                let resp = if url == "/openai/v1/models" { json_resp(json!({"data":[{"id":"gpt-wire"}]}), "") }
                else if url == "/openai/v1/chat/completions" {
                    if body.as_ref().and_then(|b| b.get("stream")).and_then(Value::as_bool) == Some(false) { json_resp(json!({"choices":[{"message":{"role":"assistant","content":"openai sync"},"finish_reason":"stop"}],"usage":{"prompt_tokens":8,"completion_tokens":2}}), "") }
                    else { sse_resp(vec![
                        format!("data: {}", json!({"choices":[{"delta":{"reasoning_content":"think-o"}}]})),
                        format!("data: {}", json!({"choices":[{"delta":{"content":"hello "}}]})),
                        format!("data: {}", json!({"choices":[{"delta":{"content":"openai"}}]})),
                        format!("data: {}", json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":5}}})),
                        "data: [DONE]".into(),
                    ]) }
                }
                else if url == "/anthropic/v1/models" { json_resp(json!({"data":[{"id":"claude-wire"}]}), "") }
                else if url == "/detect/v1/models" { json_resp(json!({"data":[{"id":"detected-anthropic"}]}), "") }
                else if url == "/anthropic/v1/messages" {
                    if body.as_ref().and_then(|b| b.get("stream")).and_then(Value::as_bool) == Some(false) { json_resp(json!({"content":[{"type":"thinking","thinking":"plan"},{"type":"text","text":"anthropic sync"}],"stop_reason":"end_turn","usage":{"input_tokens":6,"cache_read_input_tokens":4,"output_tokens":2}}), "") }
                    else { sse_resp(vec![
                        format!("event: message_start\ndata: {}", json!({"type":"message_start","message":{"usage":{"input_tokens":12,"cache_read_input_tokens":8,"cache_creation_input_tokens":2,"output_tokens":0}}})),
                        format!("event: content_block_start\ndata: {}", json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}})),
                        format!("event: content_block_delta\ndata: {}", json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan-a"}})),
                        format!("event: content_block_start\ndata: {}", json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}})),
                        format!("event: content_block_delta\ndata: {}", json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"hello anthropic"}})),
                        format!("event: content_block_start\ndata: {}", json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}})),
                        format!("event: content_block_delta\ndata: {}", json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}})),
                        format!("event: content_block_delta\ndata: {}", json!({"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"\"a.js\"}"}})),
                        format!("event: message_delta\ndata: {}", json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":5}})),
                        format!("event: message_stop\ndata: {}", json!({"type":"message_stop"})),
                    ]) }
                }
                else if url.starts_with("/gemini/v1beta/models") && !url.contains(':') { json_resp(json!({"models":[{"name":"models/gemini-wire","supportedGenerationMethods":["generateContent"]}]}), "") }
                else if url.starts_with("/gemini/v1beta/models/gemini-wire:streamGenerateContent") { sse_resp(vec![
                    format!("data: {}", json!({"candidates":[{"content":{"parts":[{"text":"plan-g","thought":true},{"text":"hello "}]}}]})),
                    format!("data: {}", json!({"candidates":[{"content":{"parts":[{"text":"gemini"},{"functionCall":{"name":"glob","args":{"pattern":"**/*.js"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":4,"thoughtsTokenCount":0,"cachedContentTokenCount":3}})),
                ]) }
                else if url.starts_with("/gemini/v1beta/models/gemini-wire:generateContent") { json_resp(json!({"candidates":[{"content":{"parts":[{"text":"gemini sync"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":9,"candidatesTokenCount":2}}), "") }
                else { let b = json!({"error":{"message":format!("no route {url}")}}).to_string(); format!("HTTP/1.1 404 Not Found\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}", b.len(), b) };
                let _ = stream.write_all(resp.as_bytes()).await; let _ = stream.flush().await;
            });
        }
    });
    WireServer { base: format!("http://127.0.0.1:{}", addr.port()), seen }
}
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> { haystack.windows(needle.len()).position(|w| w == needle) }

#[tokio::test]
async fn wire_openai_anthropic_gemini_and_detect() {
    let server = start_wire_server().await;
    let base = &server.base;
    let rt = ProviderRuntimeConfig { max_retries: 0, ..Default::default() };
    let discovered = discover_provider("auto", &format!("{base}/openai/v1"), "k-openai", &rt).await.unwrap();
    assert_eq!(discovered.kind, "openai-compatible"); assert_eq!(discovered.models, vec!["gpt-wire"]);
    let client = ChatClient::new("openai-compatible", &format!("{base}/openai/v1"), "k-openai", "o");
    let body = build_chat_body("gpt-wire", &[Message::user("hi")], None, None, None, "", false, false, true);
    let mut events = Vec::new();
    let streamed = client.stream_completion(&body, |e| events.push(e), |_| {}).await.unwrap();
    assert_eq!(streamed.message.text(), "hello openai"); assert_eq!(streamed.message.reasoning_content.as_deref(), Some("think-o"));
    assert_eq!(streamed.finish_reason.as_deref(), Some("stop")); let u = streamed.usage.as_ref().unwrap(); assert_eq!(u.cached_tokens, 5); assert_eq!(u.cache_hit_rate, 0.5);
    assert_eq!(events.iter().map(|e| match e { StreamEvent::Reasoning(_) => "reasoning", StreamEvent::Text(_) => "text", StreamEvent::ToolCallStart { .. } => "tool" }).collect::<Vec<_>>(), vec!["reasoning", "text", "text"]);
    let sync_body = build_chat_body("gpt-wire", &[Message::user("hi")], None, None, None, "", false, false, false);
    let sync = client.complete(&sync_body).await.unwrap();
    assert_eq!(sync.message.text(), "openai sync");
    let seen = server.seen.lock().unwrap().clone();
    let chat_req = seen.iter().find(|r| r.url == "/openai/v1/chat/completions" && r.body.as_ref().and_then(|b| b.get("stream")).and_then(Value::as_bool) == Some(true)).unwrap();
    assert_eq!(chat_req.headers.get("authorization").map(String::as_str), Some("Bearer k-openai"));
    assert_eq!(chat_req.body.as_ref().unwrap()["model"], "gpt-wire");

    // anthropic
    let discovered = discover_provider("auto", &format!("{base}/anthropic"), "k-anthropic", &rt).await.unwrap();
    assert_eq!(discovered.kind, "anthropic-compatible"); assert_eq!(discovered.models, vec!["claude-wire"]);
    let client = ChatClient::new("anthropic-compatible", &format!("{base}/anthropic/v1/messages"), "k-anthropic", "a");
    assert_eq!(client.base_url, format!("{base}/anthropic"));
    let body = build_chat_body("claude-wire", &[Message::system("rules"), Message { role: "user".into(), content: json!([{"type":"text","text":"look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]), reasoning_content: None, tool_calls: None, tool_call_id: None, name: None , thought_signature: None }], Some(&[json!({"type":"function","function":{"name":"read_file","description":"read","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}})]), Some(100), None, "", false, false, true);
    let mut tev = Vec::new();
    let streamed = client.stream_completion(&body, |e| tev.push(e), |_| {}).await.unwrap();
    assert_eq!(streamed.message.text(), "hello anthropic"); assert_eq!(streamed.message.reasoning_content.as_deref(), Some("plan-a"));
    let calls = streamed.message.tool_calls.as_ref().unwrap(); assert_eq!(calls.len(), 1); assert_eq!(calls[0].function.name, "read_file"); assert_eq!(serde_json::from_str::<Value>(&calls[0].function.arguments).unwrap(), json!({"path":"a.js"}));
    assert_eq!(streamed.finish_reason.as_deref(), Some("tool_calls")); let u = streamed.usage.as_ref().unwrap(); assert_eq!(u.input_tokens, 22); assert_eq!(u.cached_tokens, 8); assert!(u.cache_reported);
    assert_eq!(tev.iter().map(|e| match e { StreamEvent::Reasoning(_) => "reasoning", StreamEvent::Text(_) => "text", StreamEvent::ToolCallStart { .. } => "tool_call_start" }).collect::<Vec<_>>(), vec!["reasoning", "text", "tool_call_start"]);
    let sync = client.complete(&build_chat_body("claude-wire", &[Message::user("hi")], None, Some(50), None, "", false, false, false)).await.unwrap();
    assert_eq!(sync.message.text(), "anthropic sync"); assert_eq!(sync.message.reasoning_content.as_deref(), Some("plan")); assert_eq!(sync.usage.unwrap().input_tokens, 10);

    // gemini
    let discovered = discover_provider("auto", &format!("{base}/gemini"), "k-gemini", &rt).await.unwrap();
    assert_eq!(discovered.kind, "gemini"); assert_eq!(discovered.models, vec!["gemini-wire"]);
    let client = ChatClient::new("gemini", &format!("{base}/gemini/v1beta"), "k-gemini", "g");
    assert_eq!(client.base_url, format!("{base}/gemini"));
    let body = build_chat_body("gemini-wire", &[Message::system("rules"), Message { role: "user".into(), content: json!([{"type":"text","text":"look"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]), reasoning_content: None, tool_calls: None, tool_call_id: None, name: None , thought_signature: None }], Some(&[json!({"type":"function","function":{"name":"glob","description":"find","parameters":{"type":"object","additionalProperties":false,"properties":{"pattern":{"type":"string"}}}}})]), Some(88), None, "", false, false, true);
    let mut gev = Vec::new();
    let streamed = client.stream_completion(&body, |e| gev.push(e), |_| {}).await.unwrap();
    assert_eq!(streamed.message.text(), "hello gemini"); assert_eq!(streamed.message.reasoning_content.as_deref(), Some("plan-g"));
    assert_eq!(streamed.message.tool_calls.as_ref().unwrap()[0].function.name, "glob"); assert_eq!(streamed.finish_reason.as_deref(), Some("tool_calls"));
    let u = streamed.usage.as_ref().unwrap(); assert_eq!(u.input_tokens, 9); assert_eq!(u.cached_tokens, 3);
    assert_eq!(gev.iter().map(|e| match e { StreamEvent::Reasoning(_) => "reasoning", StreamEvent::Text(_) => "text", StreamEvent::ToolCallStart { .. } => "tool_call_start" }).collect::<Vec<_>>(), vec!["reasoning", "text", "text", "tool_call_start"]);
    let sync = client.complete(&build_chat_body("gemini-wire", &[Message::user("hi")], None, Some(32), None, "", false, false, false)).await.unwrap();
    assert_eq!(sync.message.text(), "gemini sync"); assert_eq!(sync.usage.unwrap().input_tokens, 9);

    // auto traverses past failing openai candidate
    let discovered = discover_provider("auto", &format!("{base}/detect"), "k-auto", &rt).await.unwrap();
    assert_eq!(discovered.kind, "anthropic-compatible"); assert_eq!(discovered.models, vec!["detected-anthropic"]);
    assert_eq!(discovered.attempts.len(), 1); assert_eq!(discovered.attempts[0].kind, "openai-compatible"); assert_eq!(discovered.attempts[0].status, Some(404));
    let detect_urls: Vec<String> = server.seen.lock().unwrap().iter().filter(|r| r.url.starts_with("/detect")).map(|r| r.url.clone()).collect();
    assert_eq!(detect_urls, vec!["/detect/models", "/detect/v1/models"]);
}

#[test]
fn deepseek_capabilities_pricing_and_peak_windows() {
    let cfg = Config::default();
    let flash = infer_model_info("deepseek", "deepseek-flash", Some(&cfg));
    assert_eq!(flash.context_window, 1_000_000);
    assert_eq!(flash.max_output, 384_000);
    assert!(flash.reasoning && flash.supports_thinking_toggle && flash.vision);
    assert_eq!(flash.reasoning_echo, "tool-request");
    assert!(flash.supports_strict_tools && flash.supports_server_tools && flash.supports_prefix_continuation);
    assert!(!flash.deprecated);
    assert!(flash.pricing.is_some());
    assert!(flash.efforts.contains(&"off".to_string()));
    let pro = infer_model_info("deepseek", "deepseek-v4-pro", Some(&cfg));
    assert!(!pro.vision);
    assert_eq!(pro.max_output, 384_000);
    let legacy_chat = infer_model_info("deepseek", "deepseek-chat", Some(&cfg));
    assert!(legacy_chat.deprecated);
    assert_eq!(legacy_chat.reasoning_echo, "never");
    assert!(!legacy_chat.supports_thinking_toggle);
    let legacy_reasoner = infer_model_info("deepseek", "deepseek-reasoner", Some(&cfg));
    assert!(legacy_reasoner.deprecated);
    assert_eq!(legacy_reasoner.reasoning_echo, "never");
    // config overrides for capability fields and pricing
    let override_cfg = normalize_config(&json!({
        "providers": {"deepseek": {"kind":"deepseek","baseUrl":"https://api.deepseek.com","models":["deepseek-flash"],"modelMeta":{"deepseek-flash":{"reasoningEcho":"always","maxOutput":12345}}}},
        "pricing": {"models":{"deepseek-flash":{"inputHit":0.1,"inputMiss":1.0,"output":2.0}}}
    }));
    let overridden = infer_model_info("deepseek", "deepseek-flash", Some(&override_cfg));
    assert_eq!(overridden.reasoning_echo, "always");
    assert_eq!(overridden.max_output, 12345);
    assert_eq!(overridden.pricing.as_ref().unwrap().input_miss, 1.0);

    // Monday 1970-01-05 02:00 UTC is inside the peak window; 04:00 is not.
    let monday = 4 * 86_400u64;
    assert!(deepseek_peak_at(monday + 2 * 3_600));
    assert!(deepseek_peak_at(monday + 6 * 3_600));
    assert!(!deepseek_peak_at(monday + 4 * 3_600));
    assert!(!deepseek_peak_at(monday + 10 * 3_600));
    assert!(!deepseek_peak_at(monday)); // 00:00 off-peak
    let saturday = 2 * 86_400u64;
    assert!(!deepseek_peak_at(saturday + 2 * 3_600));
}

#[test]
fn deepseek_body_profiles_thinking_strict_server_and_continuation() {
    let flash = infer_model_info("deepseek", "deepseek-flash", None);
    let main = RequestProfile::for_model(&flash, true, vec![json!({"type":"deepseek_web_search"}), json!({"type":"deepseek_read_url"})]);
    let tools = vec![json!({"type":"function","function":{"name":"read_file","description":"read","parameters":{"type":"object","properties":{"path":{"type":"string"},"start_line":{"type":"integer"}},"required":["path"]}}})];
    let body = build_chat_body_with("deepseek-flash", &[Message::user("hi")], Some(&tools), Some(1000), None, "high", true, true, true, &main);
    assert_eq!(body["thinking"], json!({"type":"enabled"}));
    assert_eq!(body["reasoning_effort"], "high");
    assert_eq!(body["tool_choice"], "auto");
    let all_tools = body["tools"].as_array().unwrap();
    assert!(all_tools.iter().any(|t| t["type"] == "deepseek_web_search"));
    assert!(all_tools.iter().any(|t| t["type"] == "deepseek_read_url"));
    let func = all_tools.iter().find(|t| t["type"] == "function").unwrap();
    assert_eq!(func["function"]["strict"], true);
    assert_eq!(func["function"]["parameters"]["additionalProperties"], false);
    assert_eq!(func["function"]["parameters"]["required"], json!(["path", "start_line"]));
    assert_eq!(func["function"]["parameters"]["properties"]["start_line"]["anyOf"][1], json!({"type":"null"}));

    let off_body = build_chat_body_with("deepseek-flash", &[Message::user("hi")], None, None, None, "off", true, true, true, &main);
    assert_eq!(off_body["thinking"], json!({"type":"disabled"}));
    assert!(off_body.get("reasoning_effort").is_none());

    let summary_profile = main.clone().summary();
    let summary_body = build_chat_body_with("deepseek-flash", &[Message::system("s"), Message::user("u")], None, Some(200), None, "", false, false, false, &summary_profile);
    assert_eq!(summary_body["stream"], false);
    assert_eq!(summary_body["thinking"], json!({"type":"disabled"}));
    assert!(summary_body.get("tools").is_none());
    assert!(summary_body.get("reasoning_effort").is_none());

    // prefix continuation marks the assistant message and routes to the beta endpoint.
    let base = build_chat_body_with("deepseek-flash", &[Message::user("write a long answer")], None, None, None, "high", true, true, true, &main);
    let cont = build_prefix_continuation_body(&base, "partial answer", None, true);
    let last = cont["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(last["role"], "assistant");
    assert_eq!(last["content"], "partial answer");
    assert_eq!(last["prefix"], true);
    let client = ChatClient::new("deepseek", "https://api.deepseek.com", "k", "deepseek");
    assert_eq!(client.chat_endpoint(&cont), "https://api.deepseek.com/beta/chat/completions");
    assert_eq!(client.chat_endpoint(&base), "https://api.deepseek.com/chat/completions");
    let official_openai = ChatClient::new("openai-compatible", "https://api.deepseek.com", "k", "ds");
    assert!(official_openai.supports_beta_features(&cont));
    assert_eq!(official_openai.chat_endpoint(&cont), "https://api.deepseek.com/beta/chat/completions");
    let gateway = ChatClient::new("openai-compatible", "https://proxy.example/v1", "k", "gw");
    assert!(!gateway.supports_beta_features(&cont));
    assert_eq!(gateway.chat_endpoint(&cont), "https://proxy.example/v1/chat/completions");
    assert_eq!(gateway.chat_endpoint(&base), "https://proxy.example/v1/chat/completions");
    let fallback = build_prefix_continuation_body(&base, "partial answer", None, false);
    let msgs = fallback["messages"].as_array().unwrap();
    assert_eq!(msgs.last().unwrap()["role"], "user");
    assert!(msgs.last().unwrap()["content"].as_str().unwrap().contains("Continue"));
    assert!(is_capacity_finish("insufficient_system_resource"));
    assert!(!is_capacity_finish("stop"));
}


#[test]
fn anthropic_adapter_forwards_deepseek_thinking_without_openai_effort() {
    let request = json!({
        "model": "deepseek-flash",
        "messages": [
            {"role": "user", "content": "hi"},
            {"role": "assistant", "content": "answer", "reasoning_content": "prior thought"},
            {"role": "user", "content": "again"}
        ],
        "thinking": {"type": "enabled"},
        "reasoning_effort": "high",
        "tools": [
            {"type": "deepseek_web_search"},
            {"type": "deepseek_read_url"}
        ]
    });
    let req = to_anthropic_request(&request);
    assert_eq!(req["thinking"], json!({"type": "enabled"}));
    // OpenAI-only field: gateways reject it on DeepSeek targets, so it must not be forwarded.
    assert!(req.get("reasoning_effort").is_none());
    let assistant = &req["messages"][1];
    assert_eq!(assistant["role"], "assistant");
    assert_eq!(assistant["content"][0], json!({"type": "thinking", "thinking": "prior thought"}));
    assert_eq!(assistant["content"][1], json!({"type": "text", "text": "answer"}));
    assert_eq!(req["tools"][0], json!({"type": "deepseek_web_search", "name": "deepseek_web_search"}));
    assert_eq!(req["tools"][1], json!({"type": "deepseek_read_url", "name": "deepseek_read_url"}));
    let disabled = to_anthropic_request(&json!({"model":"deepseek-flash","messages":[{"role":"user","content":"x"}],"thinking":{"type":"disabled"}}));
    assert_eq!(disabled["thinking"], json!({"type": "disabled"}));
}

#[test]
fn repair_tool_history_synthesizes_missing_results_and_drops_orphans() {
    let mut assistant = Message::new("assistant", json!("calling two tools"));
    assistant.thought_signature = Some("sig-text".into());
    assistant.tool_calls = Some(vec![
        ToolCall { id: "call_a".into(), kind: "function".into(), function: FunctionCall { name: "read_file".into(), arguments: json!({"path":"a.txt"}).to_string() }, thought_signature: Some("sig-a".into()) },
        ToolCall { id: "call_b".into(), kind: "function".into(), function: FunctionCall { name: "bash".into(), arguments: json!({"command":"pwd"}).to_string() }, thought_signature: Some("sig-b".into()) },
    ]);
    let mut result_a = Message::new("tool", json!([{"type":"text","text":"file body"},{"type":"image_url","image_url":{"url":"data:image/png;base64,AAAA"}}]));
    result_a.tool_call_id = Some("call_a".into()); result_a.name = Some("read_file".into());
    let mut orphan = Message::tool("call_orphan", "bash", "stale");
    orphan.tool_call_id = Some("call_orphan".into());
    let messages = vec![Message::system("sys"), Message::user("go"), assistant, orphan, result_a, Message::user("next")];
    let repaired = repair_tool_history(&messages);
    assert_eq!(repaired.len(), 6, "assistant + 2 matching results + surrounding messages; orphan dropped");
    assert!(repaired.iter().all(|m| m.tool_call_id.as_deref() != Some("call_orphan")));
    let synth = repaired.iter().find(|m| m.tool_call_id.as_deref() == Some("call_b")).expect("synthetic result for missing call_b");
    assert_eq!(synth.name.as_deref(), Some("bash"));
    assert!(synth.text().contains("interrupted") && synth.text().contains("bash"), "{}", synth.text());
    assert_eq!(synth.thought_signature, None);

    let body = json!({
        "model": "claude-test",
        "messages": repaired.iter().map(|m| m.wire()).collect::<Vec<_>>(),
    });
    let anth = to_anthropic_request(&body);
    let tool_results: Vec<Value> = anth["messages"].as_array().unwrap().iter().flat_map(|m| m["content"].as_array().cloned().unwrap_or_default()).filter(|b| b["type"] == "tool_result").collect();
    assert_eq!(tool_results.len(), 2, "call_a and synthetic call_b; orphan dropped by repair");
    let a_result = tool_results.iter().find(|b| b["tool_use_id"] == "call_a").unwrap();
    assert!(a_result["content"].as_array().unwrap().iter().any(|b| b["type"] == "image" && b["source"]["data"] == "AAAA"), "Anthropic tool_result must preserve images: {a_result}");
    let b_result = tool_results.iter().find(|b| b["tool_use_id"] == "call_b").unwrap();
    assert!(b_result["content"].as_array().unwrap().iter().any(|b| b["type"]=="text" && b["text"].as_str().unwrap_or("").contains("bash") && b["text"].as_str().unwrap_or("").contains("interrupted")), "{b_result}");
}

#[test]
fn gemini_thought_signature_round_trips_and_multimodal_tool_result_is_preserved() {
    let response = json!({
        "candidates": [{"content": {"role": "model", "parts": [
            {"text": "thinking out loud", "thoughtSignature": "text-sig"},
            {"functionCall": {"name": "read_image", "args": {"path": "a.png"}}, "thoughtSignature": "call-sig"}
        ]}}],
        "usageMetadata": {"promptTokenCount": 11, "candidatesTokenCount": 7, "totalTokenCount": 18}
    });
    let (msg, _, _) = gemini_text_from_response(&response);
    assert_eq!(msg.thought_signature.as_deref(), Some("text-sig"));
    let call = msg.tool_calls.as_ref().unwrap()[0].clone();
    assert_eq!(call.thought_signature.as_deref(), Some("call-sig"));
    assert_eq!(call.function.name, "read_image");

    let assistant_wire = Message::wire(&msg);
    let mut tool = Message::new("tool", json!([{"type":"text","text":"image loaded"},{"type":"image_url","image_url":{"url":"data:image/png;base64,BBBB"}}]));
    tool.tool_call_id = Some(call.id.clone()); tool.name = Some("read_image".into());
    let tool_wire = tool.wire();
    let gem = to_gemini_request(&json!({"model": "gemini-test", "messages": [Message::user("look").wire(), assistant_wire, tool_wire]}));
    let contents = gem["contents"].as_array().unwrap();
    let model_parts = contents.iter().find(|c| c["role"] == "model").unwrap()["parts"].as_array().unwrap();
    assert!(model_parts.iter().any(|p| p.get("thoughtSignature").and_then(Value::as_str) == Some("call-sig")), "functionCall signature must be echoed: {model_parts:?}");
    assert!(model_parts.iter().any(|p| p.get("thoughtSignature").and_then(Value::as_str) == Some("text-sig")), "assistant text signature must be echoed: {model_parts:?}");
    let tool_turn = contents.iter().find(|c| c["role"] == "user" && c["parts"].as_array().map(|ps| ps.iter().any(|p| p.get("functionResponse").is_some())).unwrap_or(false)).unwrap();
    let tool_parts = tool_turn["parts"].as_array().unwrap();
    assert!(tool_parts.iter().any(|p| p.get("functionResponse").is_some()));
    assert!(tool_parts.iter().any(|p| p["inlineData"]["data"] == "BBBB"), "Gemini tool result must include image sibling part: {tool_parts:?}");

    let dirty = json!({"model":"m","messages":[{"role":"assistant","content":"hi","thought_signature":"s","tool_calls":[{"id":"1","type":"function","function":{"name":"x","arguments":"{}"},"thought_signature":"cs","thoughtSignature":"cs2"}]}]});
    let cleaned = strip_thought_signatures(dirty);
    let wire = cleaned.to_string();
    assert!(!wire.contains("thought_signature") && !wire.contains("thoughtSignature"), "{wire}");
}

#[test]
fn overflow_error_classifier_detects_provider_phrasings() {
    assert!(is_context_overflow_error(&ProviderError::new("too big").status(413)));
    assert!(is_context_overflow_error(&ProviderError::new("This model's maximum context length is 128000 tokens").status(400)));
    assert!(is_context_overflow_error(&ProviderError::new("input is too long for requested model").status(400)));
    assert!(is_context_overflow_error(&ProviderError::new("prompt is too long: 210000 tokens > 200000 maximum").status(400)));
    assert!(is_context_overflow_error(&ProviderError::new("context_length_exceeded")));
    assert!(!is_context_overflow_error(&ProviderError::new("invalid api key").status(401)));
    assert!(!is_context_overflow_error(&ProviderError::new("rate limit exceeded").status(429)));
}
