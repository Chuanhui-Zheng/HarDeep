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
        if let Some(obj) = env.as_object() { for (k, v) in obj { if let Some(s) = v.as_str() { cmd.env(k, s); } } }
        let mut child = cmd.spawn().map_err(|e| format!("MCP server spawn failed: {e}"))?;
        let stdin = child.stdin.take().ok_or("MCP stdio missing stdin")?;
        let stdout = child.stdout.take().ok_or("MCP stdio missing stdout")?;
        let stderr = child.stderr.take();
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, String>>>>> = Arc::new(Mutex::new(HashMap::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let p = pending.clone(); let c = closed.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let line = line.trim().to_string();
                if line.is_empty() { continue; }
                if let Ok(v) = serde_json::from_str::<Value>(&line) {
                    if let Some(id) = v.get("id").and_then(Value::as_u64) {
                        if let Some(tx) = p.lock().unwrap().remove(&id) {
                            if let Some(err) = v.get("error") { let _ = tx.send(Err(err.get("message").and_then(Value::as_str).unwrap_or("MCP error").to_string())); }
                            else { let _ = tx.send(Ok(v.get("result").cloned().unwrap_or(Value::Null))); }
                        }
                    }
                }
            }
            c.store(true, Ordering::SeqCst);
            let mut map = p.lock().unwrap();
            for (_, tx) in map.drain() { let _ = tx.send(Err("MCP server closed".into())); }
        });
        if let Some(stderr) = stderr {
