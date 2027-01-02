use crate::core::*;
use crate::tools::{ToolOutput, wait_cancel};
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
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                let mut buf = String::new();
                while let Ok(Some(line)) = lines.next_line().await { if buf.len() < 20_000 { buf.push_str(&line); buf.push('\n'); } }
                let _ = buf;
            });
        }
        Ok(Self { stdin: AsyncMutex::new(stdin), child: AsyncMutex::new(child), pending, next_id: AtomicU64::new(1), closed })
    }
    async fn write_msg(&self, message: &Value) -> std::result::Result<(), String> {
        if self.closed.load(Ordering::SeqCst) { return Err("MCP stdio transport is closed".into()); }
        let mut stdin = self.stdin.lock().await;
        let line = format!("{}\n", message);
        stdin.write_all(line.as_bytes()).await.map_err(|e| e.to_string())?;
        stdin.flush().await.map_err(|e| e.to_string())
    }
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> std::result::Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.write_msg(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        match tokio::time::timeout(Duration::from_millis(timeout_ms), rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(format!("MCP {method} channel closed")),
            Err(_) => { self.pending.lock().unwrap().remove(&id); Err(format!("MCP {method} timed out after {timeout_ms}ms")) }
        }
    }
    async fn notify(&self, method: &str, params: Value) -> std::result::Result<(), String> {
        self.write_msg(&json!({"jsonrpc": "2.0", "method": method, "params": params})).await
    }
    async fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let mut child = self.child.lock().await;
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
}

struct HttpClient { url: String, headers: BTreeMap<String, String>, client: reqwest::Client, session_id: Mutex<Option<String>>, next_id: AtomicU64 }
impl HttpClient {
    fn new(url: &str, headers: &BTreeMap<String, String>) -> std::result::Result<Self, String> {
        if !url.starts_with("http://") && !url.starts_with("https://") { return Err("MCP HTTP server requires an http(s) url".into()); }
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string())?;
        Ok(Self { url: url.into(), headers: headers.clone(), client, session_id: Mutex::new(None), next_id: AtomicU64::new(1) })
    }
    async fn post(&self, message: &Value, timeout_ms: u64) -> std::result::Result<Option<Value>, String> {
        let mut req = self.client.post(&self.url).timeout(Duration::from_millis(timeout_ms)).header("content-type", "application/json").header("accept", "application/json, text/event-stream").json(message);
        for (k, v) in &self.headers { req = req.header(k, v); }
        if let Some(sid) = self.session_id.lock().unwrap().clone() { req = req.header("mcp-session-id", sid); }
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if let Some(sid) = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()) { *self.session_id.lock().unwrap() = Some(sid.to_string()); }
        let status = resp.status();
        if !status.is_success() { let text = resp.text().await.unwrap_or_default(); return Err(format!("MCP HTTP {}: {}", status.as_u16(), text.chars().take(300).collect::<String>())); }
        let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if message.get("id").is_none() { return Ok(None); }
        let text = resp.text().await.map_err(|e| e.to_string())?;
        if ctype.contains("text/event-stream") {
            for line in text.lines() {
                if let Some(data) = line.strip_prefix("data:") {
                    let data = data.trim();
                    if data.is_empty() { continue; }
                    if let Ok(v) = serde_json::from_str::<Value>(data) {
                        if v.get("id") == message.get("id") || v.get("result").is_some() || v.get("error").is_some() { return Ok(Some(v)); }
                    }
                }
            }
            return Err("MCP HTTP SSE response had no matching result".into());
        }
        serde_json::from_str::<Value>(&text).map(Some).map_err(|e| e.to_string())
    }
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> std::result::Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let msg = self.post(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}), timeout_ms).await?;
        let Some(msg) = msg else { return Ok(Value::Null); };
        if let Some(err) = msg.get("error") { return Err(err.get("message").and_then(Value::as_str).unwrap_or("MCP error").to_string()); }
        Ok(msg.get("result").cloned().unwrap_or(Value::Null))
    }
    async fn notify(&self, method: &str, params: Value) -> std::result::Result<(), String> {
        self.post(&json!({"jsonrpc": "2.0", "method": method, "params": params}), DEFAULT_TIMEOUT_MS).await.map(|_| ())
    }
}

impl Transport {
    async fn request(&self, method: &str, params: Value, timeout_ms: u64) -> std::result::Result<Value, String> {
        match self { Transport::Stdio(s) => s.request(method, params, timeout_ms).await, Transport::Http(h) => h.request(method, params, timeout_ms).await }
    }
    async fn notify(&self, method: &str, params: Value) -> std::result::Result<(), String> {
        match self { Transport::Stdio(s) => s.notify(method, params).await, Transport::Http(h) => h.notify(method, params).await }
    }
    async fn close(&self) { if let Transport::Stdio(s) = self { s.close().await; } }
}

impl McpConnection {
    async fn list_all(&self, method: &str, key: &str) -> std::result::Result<Vec<Value>, String> {
        let mut out = Vec::new(); let mut cursor: Option<String> = None;
        for _ in 0..20 {
            let params = match &cursor { Some(c) => json!({"cursor": c}), None => json!({}) };
            let result = self.transport.request(method, params, DEFAULT_TIMEOUT_MS).await?;
            if let Some(arr) = result.get(key).and_then(Value::as_array) { out.extend(arr.clone()); }
            cursor = result.get("nextCursor").and_then(Value::as_str).map(String::from);
            if cursor.is_none() { break; }
        }
        Ok(out)
    }
    async fn connect(name: &str, cfg: &Value, cwd: &Path) -> Self {
        let mut conn = McpConnection { name: name.into(), cfg: cfg.clone(), transport: Transport::Http(Arc::new(HttpClient { url: String::new(), headers: BTreeMap::new(), client: reqwest::Client::new(), session_id: Mutex::new(None), next_id: AtomicU64::new(1) })), state: "connecting".into(), server_info: None, tools: vec![], resources: vec![], resource_templates: vec![], prompts: vec![], error: None, registered_names: vec![] };
        let result: std::result::Result<Transport, String> = if let Some(url) = cfg.get("url").and_then(Value::as_str) {
            let headers: BTreeMap<String, String> = cfg.get("headers").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default();
            HttpClient::new(url, &headers).map(|h| Transport::Http(Arc::new(h)))
        } else {
            let command = cfg.get("command").and_then(Value::as_str).unwrap_or("");
            let args: Vec<String> = cfg.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
            let env = cfg.get("env").cloned().unwrap_or_else(|| json!({}));
            let use_cwd = cfg.get("cwd").and_then(Value::as_str).map(|_| cwd).unwrap_or(cwd);
            match StdioClient::start(command, &args, &env, Some(use_cwd)).await { Ok(c) => Ok(Transport::Stdio(Arc::new(c))), Err(e) => Err(e) }
        };
        let transport = match result { Ok(t) => t, Err(e) => { conn.state = "error".into(); conn.error = Some(e); return conn; } };
        conn.transport = transport;
        let init = match conn.transport.request("initialize", json!({"protocolVersion": PROTOCOL_VERSION, "capabilities": {"roots": {"listChanged": false}, "sampling": {}}, "clientInfo": {"name": "hardeep", "version": VERSION}}), DEFAULT_TIMEOUT_MS).await {
            Ok(v) => v,
            Err(e) => { conn.state = "error".into(); conn.error = Some(e); conn.transport.close().await; return conn; }
        };
        conn.server_info = init.get("serverInfo").cloned();
        let _ = conn.transport.notify("notifications/initialized", json!({})).await;
        match conn.list_all("tools/list", "tools").await {
            Ok(list) => {
                conn.tools = list.iter().filter_map(|t| {
                    let name = t.get("name").and_then(Value::as_str)?.to_string();
                    let read_only = t.get("annotations").and_then(|a| a.get("readOnlyHint")).and_then(Value::as_bool).unwrap_or(false);
                    Some(McpTool { name, description: t.get("description").and_then(Value::as_str).unwrap_or("").into(), input_schema: t.get("inputSchema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}})), read_only })
                }).collect();
            }
            Err(e) => { conn.state = "error".into(); conn.error = Some(e); conn.transport.close().await; return conn; }
        }
        if let Ok(resources) = conn.list_all("resources/list", "resources").await {
            conn.resources = resources.iter().filter_map(|r| Some(McpResource { uri: r.get("uri").and_then(Value::as_str)?.to_string(), name: r.get("name").and_then(Value::as_str).unwrap_or("").into(), description: r.get("description").and_then(Value::as_str).unwrap_or("").into(), server: name.into() })).collect();
        }
        conn.resource_templates = conn.list_all("resources/templates/list", "resourceTemplates").await.unwrap_or_default();
        conn.prompts = conn.list_all("prompts/list", "prompts").await.unwrap_or_default();
        conn.state = "ready".into();
        conn
    }
    async fn call_tool(&self, name: &str, args: Value, cancel: Option<Arc<AtomicBool>>) -> std::result::Result<ToolOutput, String> {
        let timeout = self.cfg.get("timeoutMs").and_then(Value::as_u64).unwrap_or(DEFAULT_TIMEOUT_MS).max(DEFAULT_TIMEOUT_MS);
        let request = self.transport.request("tools/call", json!({"name": name, "arguments": if args.is_object() { args } else { json!({}) }}), timeout);
        let result = tokio::select! {
            r = request => r?,
            _ = wait_cancel(cancel) => return Err("Cancelled by user".into()),
        };
        let mut parts: Vec<String> = Vec::new();
        let mut images: Vec<String> = Vec::new();
        if let Some(content) = result.get("content").and_then(Value::as_array) {
            for item in content {
                match item.get("type").and_then(Value::as_str).unwrap_or("") {
                    "text" => parts.push(item.get("text").and_then(Value::as_str).unwrap_or("").to_string()),
                    "image" => {
                        let mime = item.get("mimeType").and_then(Value::as_str).unwrap_or("image/png");
                        if let Some(data) = item.get("data").and_then(Value::as_str).filter(|d| !d.is_empty()) {
                            images.push(format!("data:{mime};base64,{data}"));
                        } else {
                            parts.push(format!("[image {mime} · no data returned]"));
                        }
                    }
                    "resource" => {
                        let r = item.get("resource");
                        if let Some(t) = r.and_then(|r| r.get("text")).and_then(Value::as_str) {
                            parts.push(t.to_string());
                        } else if let Some(data) = r.and_then(|r| r.get("blob")).and_then(Value::as_str) {
                            let mime = r.and_then(|r| r.get("mimeType")).and_then(Value::as_str).unwrap_or("image/png");
                            if mime.starts_with("image/") { images.push(format!("data:{mime};base64,{data}")); }
                            else { parts.push(format!("[resource {mime} · {} bytes base64 omitted]", data.len())); }
                        } else {
                            parts.push(format!("[resource {}]", r.and_then(|r| r.get("uri")).and_then(Value::as_str).unwrap_or("")));
                        }
                    }
                    "resource_link" => parts.push(format!("[resource {} · {}]", item.get("uri").and_then(Value::as_str).unwrap_or(""), item.get("name").and_then(Value::as_str).unwrap_or(""))),
                    _ => parts.push(item.to_string()),
                }
            }
        }
        let structured = result.get("structuredContent").cloned();
        let mut text = parts.join("\n").trim().to_string();
        if let Some(sc) = &structured {
            if text.is_empty() {
                text = serde_json::to_string_pretty(sc).unwrap_or_default();
            } else {
                text.push_str(&format!("\n[structuredContent]\n{}", serde_json::to_string_pretty(sc).unwrap_or_default()));
            }
        }
        if text.is_empty() && images.is_empty() { text = "(no output)".into(); }
        if result.get("isError").and_then(Value::as_bool).unwrap_or(false) { return Err(text); }
        if images.is_empty() { Ok(ToolOutput::Text(text)) }
        else { Ok(ToolOutput::Multimodal { text, images, meta: json!({"server": self.name, "tool": name, "structuredContent": structured}) }) }
    }
    async fn read_resource(&self, uri: &str) -> std::result::Result<Vec<Value>, String> {
        let result = self.transport.request("resources/read", json!({"uri": uri}), DEFAULT_TIMEOUT_MS).await?;
        Ok(result.get("contents").and_then(Value::as_array).cloned().unwrap_or_default())
    }
}

#[derive(Clone)]
pub struct McpManager {
    connections: Arc<Mutex<BTreeMap<String, Arc<McpConnection>>>>,
    registered: Arc<Mutex<BTreeMap<String, Vec<String>>>>,
}
impl McpManager {
    pub async fn start(servers: &BTreeMap<String, Value>, cwd: &Path) -> Self {
        let mut map = BTreeMap::new();
        for (name, cfg) in servers {
            if !cfg.is_object() { continue; }
            if cfg.get("enabled").and_then(Value::as_bool) == Some(false) {
                let disabled = Arc::new(McpConnection { name: name.clone(), cfg: cfg.clone(), transport: Transport::Http(Arc::new(HttpClient { url: String::new(), headers: BTreeMap::new(), client: reqwest::Client::new(), session_id: Mutex::new(None), next_id: AtomicU64::new(1) })), state: "disabled".into(), server_info: None, tools: vec![], resources: vec![], resource_templates: vec![], prompts: vec![], error: None, registered_names: vec![] });
                map.insert(name.clone(), disabled);
                continue;
            }
            let conn = McpConnection::connect(name, cfg, cwd).await;
            map.insert(name.clone(), Arc::new(conn));
        }
        Self { connections: Arc::new(Mutex::new(map)), registered: Arc::new(Mutex::new(BTreeMap::new())) }
    }
    pub fn status(&self) -> Vec<Value> {
        let registered = self.registered.lock().unwrap().clone();
        self.connections.lock().unwrap().values().map(|c| {
            let names = registered.get(&c.name).cloned().unwrap_or_default();
            let tools: Vec<Value> = c.tools.iter().enumerate().map(|(i, t)| json!({"name": t.name, "description": t.description, "registeredAs": names.get(i)})).collect();
            json!({
                "name": c.name, "state": c.state, "transport": if c.cfg.get("url").is_some() { "http" } else { "stdio" },
                "target": c.cfg.get("url").or_else(|| c.cfg.get("command")).and_then(Value::as_str).unwrap_or(""),
                "serverInfo": c.server_info,
                "tools": tools,
                "resources": c.resources.iter().map(|r| json!({"uri": r.uri, "name": r.name, "description": r.description})).collect::<Vec<_>>(),
                "resourceTemplates": c.resource_templates,
                "prompts": c.prompts.iter().map(|p| json!({"name": p.get("name").and_then(Value::as_str).unwrap_or(""), "description": p.get("description").and_then(Value::as_str).unwrap_or("")})).collect::<Vec<_>>(),
                "error": c.error,
            })
        }).collect()
    }
    pub fn connections_for_tools(&self) -> Vec<(String, Vec<McpTool>)> {
        self.connections.lock().unwrap().values().filter(|c| c.state == "ready").map(|c| (c.name.clone(), c.tools.clone())).collect()
    }
    pub fn set_registered(&self, server: &str, names: Vec<String>) {
        self.registered.lock().unwrap().insert(server.to_string(), names);
    }
    pub async fn call_tool(&self, server: &str, tool: &str, args: Value) -> Result<ToolOutput> {
        self.call_tool_cancellable(server, tool, args, None).await
    }
    pub async fn call_tool_cancellable(&self, server: &str, tool: &str, args: Value, cancel: Option<Arc<AtomicBool>>) -> Result<ToolOutput> {
        let conn = self.connections.lock().unwrap().get(server).cloned().ok_or_else(|| HarDeepError::with_code(format!("MCP server \"{server}\" is not connected"), "MCP_UNAVAILABLE", 1))?;
        if conn.state != "ready" { return Err(HarDeepError::with_code(format!("MCP server \"{server}\" is not connected"), "MCP_UNAVAILABLE", 1)); }
        let out = conn.call_tool(tool, args, cancel).await.map_err(|e| if e == "Cancelled by user" { HarDeepError::with_code(e, "ABORTED", 130) } else { HarDeepError::with_code(e, "MCP_TOOL_ERROR", 1) })?;
        Ok(match out {
            ToolOutput::Text(t) => ToolOutput::Text(truncate_end(&t, 200_000, "\n[MCP output truncated]")),
            ToolOutput::Multimodal { text, images, meta } => ToolOutput::Multimodal { text: truncate_end(&text, 200_000, "\n[MCP output truncated]"), images, meta },
        })
    }
    pub async fn list_resources(&self, server: Option<&str>) -> Vec<McpResource> {
        let conns: Vec<Arc<McpConnection>> = self.connections.lock().unwrap().values().filter(|c| c.state == "ready" && server.map(|s| c.name == s).unwrap_or(true)).cloned().collect();
        let mut out = Vec::new();
        for c in conns { out.extend(c.resources.iter().cloned()); }
        out
    }
    pub async fn read_resource(&self, uri: &str, server: Option<&str>) -> Result<Vec<Value>> {
        let conns: Vec<Arc<McpConnection>> = self.connections.lock().unwrap().values().filter(|c| c.state == "ready" && server.map(|s| c.name == s).unwrap_or(true)).cloned().collect();
        for c in &conns {
            if c.resources.iter().any(|r| r.uri == uri) || !c.resource_templates.is_empty() {
                if let Ok(res) = c.read_resource(uri).await { return Ok(res); }
                if server.is_some() { return Err(HarDeepError::with_code(format!("MCP resource not found: {uri}"), "MCP_RESOURCE_NOT_FOUND", 1)); }
            }
        }
        for c in &conns { if let Ok(res) = c.read_resource(uri).await { return Ok(res); } }
        Err(HarDeepError::with_code(format!("MCP resource not found: {uri}"), "MCP_RESOURCE_NOT_FOUND", 1))
    }
    pub async fn stop(&self) {
        let conns: Vec<Arc<McpConnection>> = self.connections.lock().unwrap().values().cloned().collect();
        for c in conns { c.transport.close().await; }
        self.connections.lock().unwrap().clear();
    }
}

pub fn mcp_tool_full_name(server: &str, tool: &str) -> String { format!("mcp__{}__{}", sanitize_name(server), sanitize_name(tool)) }


pub async fn run_fixture_stdio() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut out = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() { continue; }
        let Ok(msg) = serde_json::from_str::<Value>(line) else { continue; };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        if id.is_none() { continue; }
        let result = match method {
            "initialize" => json!({"protocolVersion": "2024-11-05", "serverInfo": {"name": "fixture-mcp", "version": "1.0.0"}, "capabilities": {"tools": {}, "resources": {}, "prompts": {}}}),
            "tools/list" => json!({"tools": [
                {"name": "echo", "description": "Echo text", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, "annotations": {"readOnlyHint": true}},
                {"name": "shout", "description": "Shout text", "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}}, "annotations": {"destructiveHint": true}}
            ]}),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let text = args.get("text").and_then(Value::as_str).unwrap_or("");
                let out_text = match name { "echo" => format!("echo:{text}"), "shout" => text.to_uppercase(), _ => format!("unknown tool {name}") };
                json!({"content": [{"type": "text", "text": out_text}]})
            }
            "resources/list" => json!({"resources": [{"uri": "fixture://readme", "name": "readme", "description": "Fixture resource"}]}),
            "resources/templates/list" => json!({"resourceTemplates": [{"uriTemplate": "fixture://items/{id}", "name": "items"}]}),
            "prompts/list" => json!({"prompts": [{"name": "hello", "description": "Hello prompt"}]}),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                if uri == "fixture://readme" { json!({"contents": [{"uri": uri, "mimeType": "text/plain", "text": "Fixture resource body"}]}) }
                else { json!({"__error": format!("Unknown resource: {uri}")}) }
            }
            _ => json!({}),
        };
        let response = if let Some(err) = result.get("__error").and_then(Value::as_str) {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": err}})
        } else { json!({"jsonrpc": "2.0", "id": id, "result": result}) };
        let _ = out.write_all(format!("{}\n", response).as_bytes()).await;
        let _ = out.flush().await;
    }
}
