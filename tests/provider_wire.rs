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
