use crate::core::*;
use base64::Engine;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{oneshot, Mutex as AsyncMutex};

const PROTOCOL_VERSION: &str = "2024-11-05";
const DEFAULT_TIMEOUT_MS: u64 = 30_000;

fn sanitize_name(s: &str) -> String {
    let out: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let trimmed = out.trim_matches('_').chars().take(32).collect::<String>();
    if trimmed.is_empty() { "x".into() } else { trimmed }
}

#[derive(Clone)]
enum Transport {
    Stdio(Arc<StdioClient>),
    Http(Arc<HttpClient>),
}
#[derive(Debug, Clone)]
pub struct McpTool { pub name: String, pub description: String, pub input_schema: Value, pub read_only: bool }
#[derive(Debug, Clone)]
pub struct McpResource { pub uri: String, pub name: String, pub description: String, pub server: String }
#[derive(Clone)]
pub struct McpConnection {
