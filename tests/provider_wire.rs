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
    let gem = normalize_usage(&canonical_gemini_usage(&json!({"promptTokenCount":400,"candidatesTokenCount":25,"cachedContentTokenCount":200,"thoughtsTokenCount":5}))).unwrap();
    assert_eq!(gem.input_tokens, 400); assert_eq!(gem.output_tokens, 30); assert_eq!(gem.cached_tokens, 200); assert_eq!(gem.reasoning_tokens, 5);
    assert!(normalize_usage(&Value::Null).is_none());
    let u = Usage { cached_tokens: 100, cache_miss_tokens: 100, output_tokens: 10, ..Default::default() };
    assert_eq!(effective_cost(&u), 100.0 * 0.1 + 100.0 + 40.0);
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

