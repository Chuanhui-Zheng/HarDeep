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
