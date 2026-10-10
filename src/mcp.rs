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
    pub name: String,
    pub cfg: Value,
    transport: Transport,
    pub state: String,
    pub server_info: Option<Value>,
    pub tools: Vec<McpTool>,
    pub resources: Vec<McpResource>,
    pub resource_templates: Vec<Value>,
    pub prompts: Vec<Value>,
    pub error: Option<String>,
    pub registered_names: Vec<String>,
}

struct StdioClient {
    stdin: AsyncMutex<tokio::process::ChildStdin>,
    child: AsyncMutex<tokio::process::Child>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, String>>>>>,
    next_id: AtomicU64,
    closed: Arc<AtomicBool>,
}
impl StdioClient {
    async fn start(command: &str, args: &[String], env: &Value, cwd: Option<&Path>) -> std::result::Result<Self, String> {
        if command.is_empty() { return Err("MCP stdio server requires a command".into()); }
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        if let Some(cwd) = cwd { cmd.current_dir(cwd); }
