use crate::core::*;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ANTHROPIC_VERSION: &str = "2023-06-01";
static CRYPTO_INIT: Once = Once::new();
pub fn install_crypto() {
    CRYPTO_INIT.call_once(|| { let _ = rustls::crypto::ring::default_provider().install_default(); });
}
pub const SUMMARY_PROMPT_VERSION: &str = "tide-fold-v2";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FunctionCall {
    pub name: String,
    #[serde(default)]
    pub arguments: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default = "d_function")]
    pub kind: String,
    pub function: FunctionCall,
    /// Gemini thought signature bound to this functionCall part. Persisted so a
    /// later turn can echo it back inside the same part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
}
fn d_function() -> String { "function".into() }
impl ToolCall {
    pub fn new(name: &str, args: &str, index: usize) -> Self {
        let id = make_tool_call_id(name, args, index);
        Self { id, kind: "function".into(), function: FunctionCall { name: name.into(), arguments: args.into() }, thought_signature: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    #[serde(default)]
    pub content: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ToolCall>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Gemini thought signature attached to assistant text parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_signature: Option<String>,
}
impl Message {
    pub fn new(role: &str, content: Value) -> Self { Self { role: role.into(), content, reasoning_content: None, tool_calls: None, tool_call_id: None, name: None, thought_signature: None } }
    pub fn user(text: &str) -> Self { Self::new("user", json!(text)) }
    pub fn system(text: &str) -> Self { Self::new("system", json!(text)) }
    pub fn tool(call_id: &str, name: &str, content: &str) -> Self {
        Self { role: "tool".into(), content: json!(content), reasoning_content: None, tool_calls: None, tool_call_id: Some(call_id.into()), name: Some(name.into()), thought_signature: None }
    }
    pub fn text(&self) -> String { content_to_text(&self.content) }
    pub fn wire(&self) -> Value {
        let mut m = Map::new();
        m.insert("role".into(), json!(self.role));
        m.insert("content".into(), self.content.clone());
        if self.role == "assistant" {
            if let Some(r) = &self.reasoning_content { if !r.is_empty() { m.insert("reasoning_content".into(), json!(r)); } }
            if let Some(sig) = &self.thought_signature { if !sig.is_empty() { m.insert("thought_signature".into(), json!(sig)); } }
            if let Some(tc) = &self.tool_calls { if !tc.is_empty() { m.insert("tool_calls".into(), serde_json::to_value(tc).unwrap()); } }
        }
        if self.role == "tool" {
            if let Some(id) = &self.tool_call_id { m.insert("tool_call_id".into(), json!(id)); }
            if let Some(name) = &self.name { m.insert("name".into(), json!(name)); }
        }
        Value::Object(m)
    }
}

/// Return a provider-valid copy of the conversation. OpenAI and Anthropic both
/// require every assistant `tool_call` to be followed by a matching tool result;
/// interrupted/cancelled runs or crashed resumes can leave a gap. Missing results
/// are synthesized as explicit error tool messages and orphan tool messages are
/// dropped so one broken turn cannot poison every subsequent request.
pub fn repair_tool_history(messages: &[Message]) -> Vec<Message> {
    let mut out = Vec::with_capacity(messages.len());
    let mut i = 0usize;
    while i < messages.len() {
        let m = &messages[i];
        if m.role == "assistant" {
            out.push(m.clone());
            let calls = m.tool_calls.as_ref().cloned().unwrap_or_default();
            if !calls.is_empty() {
                let call_ids: Vec<String> = calls.iter().map(|c| c.id.clone()).collect();
                let mut j = i + 1;
                let mut provided = std::collections::HashSet::new();
                while j < messages.len() && messages[j].role == "tool" {
                    if let Some(id) = messages[j].tool_call_id.as_deref() {
                        if call_ids.iter().any(|x| x == id) {
                            provided.insert(id.to_string());
                            out.push(messages[j].clone());
                        }
                    }
                    j += 1;
                }
                for c in calls {
                    if !provided.contains(&c.id) {
                        out.push(Message::tool(&c.id, &c.function.name, &format!("Error: tool call `{}` was interrupted before a result was recorded. Re-run the tool if still needed.", c.function.name)));
                    }
                }
                i = j;
                continue;
            }
        } else if m.role == "tool" {
            // Orphan tool result without a preceding assistant tool call.
            i += 1;
            continue;
        } else {
            out.push(m.clone());
        }
        i += 1;
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    #[serde(default)] pub input_tokens: u64,
    #[serde(default)] pub output_tokens: u64,
    #[serde(default)] pub total_tokens: u64,
    #[serde(default)] pub cached_tokens: u64,
    #[serde(default)] pub cache_miss_tokens: u64,
    #[serde(default)] pub cache_hit_rate: f64,
    #[serde(default)] pub cache_reported: bool,
    #[serde(default)] pub reasoning_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub requests: Option<u64>,
}
impl Usage {
    pub fn is_empty(&self) -> bool { self.input_tokens == 0 && self.output_tokens == 0 && self.total_tokens == 0 }
}

pub fn normalize_usage(raw: &Value) -> Option<Usage> {
    let obj = raw.as_object()?;
    let num = |k: &str| obj.get(k).and_then(Value::as_u64).unwrap_or(0);
    let input = obj.get("prompt_tokens").and_then(Value::as_u64).or_else(|| obj.get("input_tokens").and_then(Value::as_u64)).or_else(|| obj.get("inputTokens").and_then(Value::as_u64)).unwrap_or(0);
    let output = obj.get("completion_tokens").and_then(Value::as_u64).or_else(|| obj.get("output_tokens").and_then(Value::as_u64)).or_else(|| obj.get("outputTokens").and_then(Value::as_u64)).unwrap_or(0);
    let total = obj.get("total_tokens").and_then(Value::as_u64).or_else(|| obj.get("totalTokens").and_then(Value::as_u64)).unwrap_or(input + output);
    let cache_read = obj.get("prompt_cache_hit_tokens").and_then(Value::as_u64)
        .or_else(|| obj.get("prompt_tokens_details").and_then(|v| v.get("cached_tokens")).and_then(Value::as_u64))
        .or_else(|| obj.get("input_tokens_details").and_then(|v| v.get("cached_tokens")).and_then(Value::as_u64))
        .or_else(|| obj.get("cache_read_input_tokens").and_then(Value::as_u64));
    let cache_miss_raw = obj.get("prompt_cache_miss_tokens").and_then(Value::as_u64);
    let cached = cache_read.unwrap_or(0);
    let miss = cache_miss_raw.unwrap_or_else(|| input.saturating_sub(cached));
    let reasoning = obj.get("completion_tokens_details").and_then(|v| v.get("reasoning_tokens")).and_then(Value::as_u64)
        .or_else(|| obj.get("output_tokens_details").and_then(|v| v.get("reasoning_tokens")).and_then(Value::as_u64)).unwrap_or(0);
    let rate = if input > 0 { (cached as f64 / input as f64).min(1.0) } else { 0.0 };
    let _ = num;
    Some(Usage { input_tokens: input, output_tokens: output, total_tokens: total, cached_tokens: cached, cache_miss_tokens: miss, cache_hit_rate: rate, cache_reported: cache_read.is_some() || cache_miss_raw.is_some(), reasoning_tokens: reasoning, requests: None })
}
pub fn add_usage(a: Option<&Usage>, b: Option<&Usage>) -> Usage {
    let mut r = a.cloned().unwrap_or_default();
    if let Some(b) = b {
        r.input_tokens += b.input_tokens; r.output_tokens += b.output_tokens; r.total_tokens += b.total_tokens;
        r.cached_tokens += b.cached_tokens; r.cache_miss_tokens += b.cache_miss_tokens; r.reasoning_tokens += b.reasoning_tokens;
        r.cache_reported = r.cache_reported || b.cache_reported;
        r.requests = Some(r.requests.unwrap_or(0) + b.requests.unwrap_or(1));
    }
    r.cache_hit_rate = if r.input_tokens > 0 { (r.cached_tokens as f64 / r.input_tokens as f64).min(1.0) } else { 0.0 };
    r
}
/// DeepSeek peak pricing window (UTC, Monday-Friday): 01:00-04:00 and 06:00-10:00.
pub fn deepseek_peak_at(unix_secs: u64) -> bool {
    let days = (unix_secs / 86_400) as i64;
    let dow = (days + 4).rem_euclid(7); // 1970-01-01 was Thursday; 0=Sunday
    if dow == 0 || dow == 6 { return false; }
    let hour = (unix_secs % 86_400) / 3_600;
    matches!(hour, 1..=3 | 6..=9)
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostBreakdown {
    pub model: String,
    pub period: String,
    pub currency: String,
    pub input_hit_tokens: u64,
    pub input_miss_tokens: u64,
    pub output_tokens: u64,
    pub input_hit_usd: f64,
    pub input_miss_usd: f64,
    pub output_usd: f64,
    pub total_usd: f64,
    #[serde(rename = "cacheSavedUsd")] pub cache_saved_usd: f64,
}
impl CostBreakdown {
    pub fn to_json(&self) -> Value { serde_json::to_value(self).unwrap_or_else(|_| json!({})) }
}
pub fn estimate_cost(model: &str, pricing: &ModelPricing, u: &Usage, at_secs: u64) -> CostBreakdown {
    let peak = deepseek_peak_at(at_secs);
    let tier = pricing.tier(peak);
    let hit_tokens = u.cached_tokens;
    let miss_tokens = if u.cache_miss_tokens > 0 { u.cache_miss_tokens } else { u.input_tokens.saturating_sub(hit_tokens) };
    let hit = hit_tokens as f64 / 1_000_000.0 * tier.input_hit;
    let miss = miss_tokens as f64 / 1_000_000.0 * tier.input_miss;
    let out = u.output_tokens as f64 / 1_000_000.0 * tier.output;
    let saved = hit_tokens as f64 / 1_000_000.0 * (tier.input_miss - tier.input_hit).max(0.0);
    CostBreakdown {
        model: model.to_string(), period: if peak { "peak".into() } else { "off-peak".into() },
        currency: if pricing.currency.is_empty() { "USD".into() } else { pricing.currency.clone() },
        input_hit_tokens: hit_tokens, input_miss_tokens: miss_tokens, output_tokens: u.output_tokens,
        input_hit_usd: hit, input_miss_usd: miss, output_usd: out, total_usd: hit + miss + out, cache_saved_usd: saved,
    }
}
pub fn estimate_usage_cost(model: &str, pricing: Option<&ModelPricing>, u: &Usage, at_secs: u64) -> Option<CostBreakdown> {
    pricing.map(|p| estimate_cost(model, p, u, at_secs))
}
pub fn effective_cost(u: &Usage, model: &str, pricing: &ModelPricing, at_secs: u64) -> f64 {
    estimate_cost(model, pricing, u, at_secs).total_usd
}
pub fn is_capacity_finish(reason: &str) -> bool {
    matches!(reason, "insufficient_system_resource" | "server_overloaded" | "overloaded")
}
pub fn make_tool_call_id(name: &str, args: &str, index: usize) -> String {
    format!("call_{}", short_hash(format!("{name}:{args}:{index}"), 16))
}
pub fn format_usage_line(u: &Usage) -> String {
    format!("in {} (cache {:.0}%) · out {}{}", u.input_tokens, u.cache_hit_rate * 100.0, u.output_tokens, if u.reasoning_tokens > 0 { format!(" (think {})", u.reasoning_tokens) } else { String::new() })
}

// ── SSE parser ──────────────────────────────────────────────────────────
#[derive(Debug, Clone, PartialEq)]
pub struct SseEvent { pub event: String, pub data: String, pub id: Option<String> }
#[derive(Default)]
pub struct SseParser {
    buffer: String,
    carry_cr: bool,
    event: String,
    data_lines: Vec<String>,
    last_id: Option<String>,
    max_buffer: usize,
}
impl SseParser {
    pub fn new() -> Self { Self { max_buffer: 8_000_000, ..Default::default() } }
    pub fn feed_str_chunk(&mut self, text: &str, out: &mut Vec<SseEvent>) -> Result<()> {
        let mut chunk = text.to_string();
        if self.carry_cr { self.carry_cr = false; if !chunk.starts_with('\n') { chunk.insert(0, '\n'); } }
        if chunk.ends_with('\r') { self.carry_cr = true; chunk.pop(); }
        let chunk = chunk.replace("\r\n", "\n").replace('\r', "\n");
        self.buffer.push_str(&chunk);
        if self.buffer.len() > self.max_buffer { return Err(HarDeepError::new("SSE event exceeded maximum buffered size")); }
        let mut lines = Vec::new();
        while let Some(idx) = self.buffer.find('\n') {
            lines.push(self.buffer[..idx].to_string());
            self.buffer.drain(..=idx);
        }
        for line in lines { self.process_line(&line, out); }
        Ok(())
    }
    pub fn finish(&mut self, out: &mut Vec<SseEvent>) {
        if self.carry_cr { self.carry_cr = false; self.buffer.insert(0, '\n'); }
        if !self.buffer.is_empty() {
            let rest: Vec<String> = self.buffer.split('\n').map(|s| s.to_string()).collect();
            self.buffer.clear();
            for line in rest { self.process_line(&line, out); }
        }
        self.dispatch(out);
    }
    fn process_line(&mut self, line: &str, out: &mut Vec<SseEvent>) {
        if line.is_empty() { self.dispatch(out); return; }
        if line.starts_with(':') { return; }
        let (field, mut value) = match line.find(':') {
            Some(i) => (&line[..i], line[i + 1..].to_string()),
            None => (line, String::new()),
        };
        if value.starts_with(' ') { value.remove(0); }
        match field {
            "data" => self.data_lines.push(value),
            "event" => self.event = value,
            "id" => self.last_id = Some(value),
            _ => {}
        }
    }
    fn dispatch(&mut self, out: &mut Vec<SseEvent>) {
        if !self.data_lines.is_empty() {
            let data = self.data_lines.join("\n");
            let event = if self.event.is_empty() { "message".into() } else { std::mem::take(&mut self.event) };
            out.push(SseEvent { event, data, id: self.last_id.clone() });
        }
        self.event.clear();
        self.data_lines.clear();
    }
}

// ── protocols ───────────────────────────────────────────────────────────
pub fn trim_slash(url: &str) -> String { url.trim().trim_end_matches('/').to_string() }
pub fn is_local_base_url(base_url: &str) -> bool {
    Regex::new(r"(?i)^https?://(localhost|127\.0\.0\.1|\[::1\])(:\d+)?(/|$)").unwrap().is_match(base_url)
}
pub fn infer_affinity_header(base_url: &str) -> Option<String> {
    let host = url::Url::parse(base_url).ok()?.host_str()?.to_lowercase();
    if host == "opencode.ai" || host.ends_with(".opencode.ai") { Some("x-opencode-session".into()) } else { None }
}
pub fn infer_kind_from_url(base_url: &str) -> String {
    let url = match url::Url::parse(base_url) { Ok(u) => u, Err(_) => return "openai-compatible".into() };
    let host = url.host_str().unwrap_or("").to_lowercase();
    let path = url.path().to_lowercase();
    if host == "deepseek.com" || host.ends_with(".deepseek.com") { return "deepseek".into(); }
    if host == "anthropic.com" || host.ends_with(".anthropic.com") { return "anthropic-compatible".into(); }
    if host == "generativelanguage.googleapis.com" || (host.ends_with(".googleapis.com") && (host.contains("gemini") || host.contains("generativelanguage"))) { return "gemini".into(); }
    if Regex::new(r"/messages/?$").unwrap().is_match(&path) || host.contains("anthropic") || host.contains("claude") { return "anthropic-compatible".into(); }
    if path.contains("/v1beta") || path.contains("generatecontent") { return "gemini".into(); }
    "openai-compatible".into()
}
pub fn candidate_kinds_for_url(base_url: &str) -> Vec<String> {
    let hinted = infer_kind_from_url(base_url);
    let mut order = vec![hinted.clone()];
    if hinted == "deepseek" { order.push("openai-compatible".into()); }
    else if hinted == "openai-compatible" { order.extend(["anthropic-compatible", "gemini"].map(String::from)); }
    else { order.extend(["openai-compatible", "anthropic-compatible", "gemini"].map(String::from)); }
    let mut out = Vec::new();
    for k in order { if !out.contains(&k) { out.push(k); } }
    out
}
pub fn normalize_base_for_kind(kind: &str, base_url: &str) -> String {
    let mut base = trim_slash(base_url);
    let strip_re = |s: &str, re: &str| Regex::new(re).unwrap().replace(s, "").to_string();
    base = strip_re(&base, r"(?i)/(chat/completions|messages|models)$");
    match kind {
        "anthropic-compatible" => {
            base = strip_re(&base, r"(?i)/v1/messages$");
            base = strip_re(&base, r"(?i)/v1/models$");
            base = strip_re(&base, r"(?i)/v1$");
        }
        "gemini" => {
            base = strip_re(&base, r"(?i)/v1beta/(models/[^/]+:)?[a-z]+$");
            base = strip_re(&base, r"(?i)/v1beta$");
            base = strip_re(&base, r"(?i)/v1$");
        }
        "deepseek" => { base = strip_re(&base, r"(?i)/v1$"); }
        _ => {}
    }
    base
}
pub fn protocol_endpoint(kind: &str, base_url: &str, endpoint: &str, model: &str) -> String {
    let base = normalize_base_for_kind(kind, base_url);
    if kind == "anthropic-compatible" {
        if endpoint == "chat" { return format!("{base}/v1/messages"); }
        if endpoint == "models" { return format!("{base}/v1/models"); }
    }
    if kind == "gemini" {
        if endpoint == "chat" { return format!("{base}/v1beta/models/{}:generateContent", urlencode(model)); }
        if endpoint == "stream" { return format!("{base}/v1beta/models/{}:streamGenerateContent?alt=sse", urlencode(model)); }
        if endpoint == "models" { return format!("{base}/v1beta/models"); }
    }
    match endpoint {
        "chat" => format!("{base}/chat/completions"),
        "models" => format!("{base}/models"),
        _ => base,
    }
}
pub fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { out.push(b as char); }
        else { out.push_str(&format!("%{:02X}", b)); }
    }
    out
}
pub fn normalize_base_url(base_url: &str) -> String {
    let base = trim_slash(base_url);
    let re = Regex::new(r"(?i)/(chat/completions|models)$").unwrap();
    if re.is_match(&base) { trim_slash(&re.replace(&base, "")) } else { base }
}

#[derive(Debug, Clone)]
pub struct ContentPart {
    pub kind: String,
    pub text: Option<String>,
    pub mime_type: Option<String>,
    pub data: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
}
pub fn content_parts(content: &Value) -> Vec<ContentPart> {
    match content {
        Value::Null => vec![],
        Value::String(s) => if s.is_empty() { vec![] } else { vec![ContentPart { kind: "text".into(), text: Some(s.clone()), mime_type: None, data: None, url: None, name: None }] },
        Value::Array(items) => {
            let mut out = Vec::new();
            for part in items {
                if let Some(s) = part.as_str() { out.push(ContentPart { kind: "text".into(), text: Some(s.into()), mime_type: None, data: None, url: None, name: None }); continue; }
                let Some(obj) = part.as_object() else { continue; };
                let typ = obj.get("type").and_then(Value::as_str).unwrap_or("");
                if typ == "text" || typ == "input_text" {
                    out.push(ContentPart { kind: "text".into(), text: Some(obj.get("text").and_then(Value::as_str).unwrap_or("").into()), mime_type: None, data: None, url: None, name: None });
                } else if typ == "image_url" || typ == "input_image" || typ == "image" {
                    let url_str = obj.get("image_url").and_then(|v| v.get("url").and_then(Value::as_str).or_else(|| v.as_str())).or_else(|| obj.get("image_url").and_then(Value::as_str)).or_else(|| obj.get("url").and_then(Value::as_str)).or_else(|| obj.get("source").and_then(|s| s.get("url")).and_then(Value::as_str));
                    if let Some(u) = url_str {
                        if let Some(rest) = u.strip_prefix("data:") {
                            if let Some((meta, data)) = rest.split_once(',') {
                                let mime = meta.split(';').next().unwrap_or("image/png").to_string();
                                out.push(ContentPart { kind: "image".into(), text: None, mime_type: Some(mime), data: Some(data.to_string()), url: Some(u.to_string()), name: obj.get("name").and_then(Value::as_str).map(String::from) });
                                continue;
                            }
                        }
                        if u.starts_with("http") {
                            out.push(ContentPart { kind: "image".into(), text: None, mime_type: obj.get("mime_type").and_then(Value::as_str).map(String::from), data: None, url: Some(u.to_string()), name: None });
                            continue;
                        }
                    }
                    if let Some(src) = obj.get("source") {
                        if src.get("type").and_then(Value::as_str) == Some("base64") {
                            let mime = src.get("media_type").and_then(Value::as_str).unwrap_or("image/png").to_string();
                            let data = src.get("data").and_then(Value::as_str).unwrap_or("").to_string();
                            out.push(ContentPart { kind: "image".into(), text: None, mime_type: Some(mime.clone()), data: Some(data.clone()), url: Some(format!("data:{mime};base64,{data}")), name: None });
                        }
                    }
                } else if typ == "file" || typ == "document" {
                    out.push(ContentPart { kind: "file".into(), text: None, mime_type: obj.get("mime_type").and_then(Value::as_str).map(String::from), data: obj.get("data").and_then(Value::as_str).map(String::from), url: obj.get("url").and_then(Value::as_str).map(String::from), name: obj.get("name").and_then(Value::as_str).map(String::from) });
                }
            }
            out
        }
        other => vec![ContentPart { kind: "text".into(), text: Some(other.to_string()), mime_type: None, data: None, url: None, name: None }],
    }
}
pub fn content_to_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        _ => content_parts(content).iter().map(|p| match p.kind.as_str() {
            "text" => p.text.clone().unwrap_or_default(),
            "image" => format!("[image{}]", p.name.as_ref().map(|n| format!(": {n}")).unwrap_or_default()),
            "file" => format!("[document{}]", p.name.as_ref().map(|n| format!(": {n}")).unwrap_or_default()),
            _ => String::new(),
        }).collect::<Vec<_>>().join("\n"),
    }
}

fn parse_args_object(raw: &Value) -> Value {
    if raw.is_object() { return raw.clone(); }
    if let Some(s) = raw.as_str() { if let Ok(v) = serde_json::from_str::<Value>(s) { if v.is_object() { return v; } } }
    json!({})
}

fn anthropic_tool_result_content(content: &Value) -> Value {
    let mut blocks: Vec<Value> = Vec::new();
    for p in content_parts(content) {
        match p.kind.as_str() {
            "text" => { if let Some(t) = p.text { if !t.is_empty() { blocks.push(json!({"type": "text", "text": t})); } } }
            "image" => {
                if let (Some(mime), Some(data)) = (p.mime_type.clone(), p.data.clone()) {
                    if !data.is_empty() { blocks.push(json!({"type": "image", "source": {"type": "base64", "media_type": mime, "data": data}})); continue; }
                }
                if let Some(u) = p.url { blocks.push(json!({"type": "text", "text": format!("[image: {u}]")})); }
            }
            "file" => {
                if let (Some(mime), Some(data)) = (p.mime_type.clone(), p.data.clone()) {
                    if !data.is_empty() { blocks.push(json!({"type": "document", "source": {"type": "base64", "media_type": mime, "data": data}})); continue; }
                }
                blocks.push(json!({"type": "text", "text": format!("[document: {}]", p.name.unwrap_or_else(|| "document".into()))}));
            }
            _ => {}
        }
    }
    if blocks.is_empty() { blocks.push(json!({"type": "text", "text": "(no output)"})); }
    Value::Array(blocks)
}

pub fn to_anthropic_request(body: &Value) -> Value {
    let messages = body.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
    let include_reasoning = body.get("model").and_then(Value::as_str).map(|m| m.to_lowercase().contains("deepseek")).unwrap_or(false);
    let mut system_chunks = Vec::new();
    let mut converted: Vec<(String, Vec<Value>)> = Vec::new();
    for msg in &messages {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        match role {
            "system" => { let t = content_to_text(msg.get("content").unwrap_or(&Value::Null)); if !t.is_empty() { system_chunks.push(t); } }
            "tool" => {
                let id = msg.get("tool_call_id").and_then(Value::as_str).unwrap_or("tool");
                let content = anthropic_tool_result_content(msg.get("content").unwrap_or(&Value::Null));
                converted.push(("user".into(), vec![json!({"type": "tool_result", "tool_use_id": id, "content": content})]));
            }
            "assistant" => {
                let mut blocks = Vec::new();
                if include_reasoning {
                    if let Some(r) = msg.get("reasoning_content").and_then(Value::as_str) {
                        if !r.is_empty() { blocks.push(json!({"type": "thinking", "thinking": r})); }
                    }
                }
                for p in content_parts(msg.get("content").unwrap_or(&Value::Null)) {
                    if p.kind == "text" { if let Some(t) = p.text { if !t.is_empty() { blocks.push(json!({"type": "text", "text": t})); } } }
                }
                if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                    for (i, call) in calls.iter().enumerate() {
                        let name = call.get("function").and_then(|f| f.get("name")).and_then(Value::as_str).or_else(|| call.get("name").and_then(Value::as_str)).unwrap_or("tool");
                        let args = parse_args_object(call.get("function").and_then(|f| f.get("arguments")).or_else(|| call.get("arguments")).unwrap_or(&Value::Null));
                        let id = call.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| make_tool_call_id(name, &args.to_string(), i));
                        blocks.push(json!({"type": "tool_use", "id": id, "name": name, "input": args}));
                    }
                }
                if blocks.is_empty() { blocks.push(json!({"type": "text", "text": " "})); }
                converted.push(("assistant".into(), blocks));
            }
            _ => {
                let mut blocks = Vec::new();
                for p in content_parts(msg.get("content").unwrap_or(&Value::Null)) {
                    match p.kind.as_str() {
                        "text" => { if let Some(t) = p.text { if !t.is_empty() { blocks.push(json!({"type": "text", "text": t})); } } }
                        "image" => {
                            if let Some(data) = p.data { blocks.push(json!({"type": "image", "source": {"type": "base64", "media_type": p.mime_type.unwrap_or_else(|| "image/png".into()), "data": data}})); }
                            else if let Some(u) = p.url { if u.starts_with("http") { blocks.push(json!({"type": "image", "source": {"type": "url", "url": u}})); } }
                        }
                        "file" => blocks.push(json!({"type": "text", "text": format!("[document: {}]", p.name.unwrap_or_else(|| "document".into()))})),
                        _ => {}
                    }
                }
                if blocks.is_empty() { blocks.push(json!({"type": "text", "text": " "})); }
                converted.push(("user".into(), blocks));
            }
        }
    }
    let mut merged: Vec<(String, Vec<Value>)> = Vec::new();
    for (role, blocks) in converted {
        if let Some(last) = merged.last_mut() { if last.0 == role { last.1.extend(blocks); continue; } }
        merged.push((role, blocks));
    }
    if merged.is_empty() { merged.push(("user".into(), vec![json!({"type": "text", "text": " "})])); }
    let mut req = Map::new();
    req.insert("model".into(), body.get("model").cloned().unwrap_or(json!("")));
    req.insert("max_tokens".into(), json!(body.get("max_tokens").and_then(Value::as_u64).unwrap_or(4096).max(1)));
    req.insert("messages".into(), Value::Array(merged.into_iter().map(|(role, content)| json!({"role": role, "content": content})).collect()));
    req.insert("stream".into(), json!(body.get("stream").and_then(Value::as_bool).unwrap_or(false)));
    if !system_chunks.is_empty() { req.insert("system".into(), json!(system_chunks.join("\n\n"))); }
    if let Some(tools) = body.get("tools").and_then(Value::as_array) {
        if !tools.is_empty() {
            let mapped: Vec<Value> = tools.iter().map(|t| {
                if let Some(typ) = t.get("type").and_then(Value::as_str) {
                    if typ == "deepseek_web_search" || typ == "deepseek_read_url" {
                        return json!({"type": typ, "name": typ});
                    }
                }
                let f = t.get("function").unwrap_or(t);
                json!({"name": f.get("name").cloned().unwrap_or(json!("")), "description": f.get("description").cloned().unwrap_or(json!("")), "input_schema": f.get("parameters").cloned().unwrap_or(json!({"type": "object", "properties": {}}))})
            }).collect();
            req.insert("tools".into(), Value::Array(mapped));
        }
    }
    if let Some(t) = body.get("temperature").filter(|v| !v.is_null()) { req.insert("temperature".into(), t.clone()); }
    if let Some(t) = body.get("thinking").filter(|v| v.is_object()) { req.insert("thinking".into(), t.clone()); }
    // Do not forward OpenAI's `reasoning_effort` on this wire: Anthropic-compatible
    // gateways reject it for DeepSeek targets (OpenCode Go returns 400
    // "reasoning_effort: requires a native Anthropic Messages target"). The portable
    // control here is `thinking` enabled/disabled, which gateways accept.
    Value::Object(req)
}

pub fn anthropic_stop_reason(r: &str) -> String {
    match r { "max_tokens" => "length", "tool_use" => "tool_calls", "stop_sequence" | "end_turn" => "stop", "refusal" => "content_filter", other => other }.into()
}
pub fn canonical_anthropic_usage(usage: &Value) -> Value {
    let input = usage.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
    let cache_read = usage.get("cache_read_input_tokens").and_then(Value::as_u64);
    let cache_create = usage.get("cache_creation_input_tokens").and_then(Value::as_u64);
    let total_in = input + cache_read.unwrap_or(0) + cache_create.unwrap_or(0);
    let out = usage.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
    let mut m = Map::new();
    m.insert("prompt_tokens".into(), json!(total_in));
    m.insert("completion_tokens".into(), json!(out));
    m.insert("total_tokens".into(), json!(total_in + out));
    if cache_read.is_some() || cache_create.is_some() {
        m.insert("prompt_tokens_details".into(), json!({"cached_tokens": cache_read.unwrap_or(0)}));
        m.insert("cache_creation_input_tokens".into(), json!(cache_create.unwrap_or(0)));
    }
    // OpenCode-style Anthropic-compatible gateways report thinking tokens under
    // usage.opencode.tokens.reasoning; surface them as output_tokens_details.
    if let Some(r) = usage.pointer("/opencode/tokens/reasoning").and_then(Value::as_u64) {
        if r > 0 { m.insert("output_tokens_details".into(), json!({"reasoning_tokens": r})); }
    }
    Value::Object(m)
}
pub fn anthropic_text_from_message(json_val: &Value) -> (Message, Option<String>, Value) {
    let mut text = String::new(); let mut reasoning = String::new(); let mut calls = Vec::new();
    if let Some(blocks) = json_val.get("content").and_then(Value::as_array) {
        for (i, b) in blocks.iter().enumerate() {
            match b.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => text.push_str(b.get("text").and_then(Value::as_str).unwrap_or("")),
                "thinking" => reasoning.push_str(b.get("thinking").and_then(Value::as_str).unwrap_or("")),
                "tool_use" => {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or("tool");
                    let input = b.get("input").cloned().unwrap_or(json!({}));
                    calls.push(ToolCall { id: b.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| make_tool_call_id(name, &input.to_string(), i)), kind: "function".into(), function: FunctionCall { name: name.into(), arguments: input.to_string() }, thought_signature: None });
                }
                _ => {}
            }
        }
    }
    let mut msg = Message::new("assistant", json!(text));
    if !reasoning.is_empty() { msg.reasoning_content = Some(reasoning); }
    if !calls.is_empty() { msg.tool_calls = Some(calls); }
    let finish = json_val.get("stop_reason").and_then(Value::as_str).map(anthropic_stop_reason);
    (msg, finish, canonical_anthropic_usage(json_val.get("usage").unwrap_or(&json!({}))))
}

fn sanitize_schema(schema: &Value) -> Value {
    match schema {
        Value::Array(a) => Value::Array(a.iter().map(sanitize_schema).collect()),
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, v) in o {
                if matches!(k.as_str(), "additionalProperties" | "$schema" | "default" | "title") { continue; }
                out.insert(k.clone(), sanitize_schema(v));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}
fn gemini_parts(content: &Value) -> Vec<Value> {
    let mut parts = Vec::new();
    for p in content_parts(content) {
        match p.kind.as_str() {
            "text" => if let Some(t) = p.text { if !t.is_empty() { parts.push(json!({"text": t})); } },
            "image" => {
                if let Some(data) = p.data { parts.push(json!({"inlineData": {"mimeType": p.mime_type.unwrap_or_else(|| "image/png".into()), "data": data}})); }
                else if let Some(u) = p.url { if u.starts_with("http") { parts.push(json!({"fileData": {"mimeType": p.mime_type.unwrap_or_else(|| "image/jpeg".into()), "fileUri": u}})); } }
            }
            "file" => {
                if let Some(data) = p.data { parts.push(json!({"inlineData": {"mimeType": p.mime_type.unwrap_or_else(|| "application/pdf".into()), "data": data}})); }
                else { parts.push(json!({"text": format!("[document: {}]", p.name.unwrap_or_else(|| "document".into()))})); }
            }
            _ => {}
        }
    }
    parts
}
pub fn to_gemini_request(body: &Value) -> Value {
    let messages = body.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
    let include_reasoning = body.get("model").and_then(Value::as_str).map(|m| m.to_lowercase().contains("deepseek")).unwrap_or(false);
    let mut system_chunks = Vec::new();
    let mut contents: Vec<(String, Vec<Value>)> = Vec::new();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    for msg in &messages {
        let role = msg.get("role").and_then(Value::as_str).unwrap_or("user");
        match role {
            "system" => { let t = content_to_text(msg.get("content").unwrap_or(&Value::Null)); if !t.is_empty() { system_chunks.push(t); } }
            "tool" => {
                let id = msg.get("tool_call_id").and_then(Value::as_str).unwrap_or("");
                let name = msg.get("name").and_then(Value::as_str).map(String::from).or_else(|| tool_names.get(id).cloned()).unwrap_or_else(|| "tool".into());
                let raw_content = msg.get("content").unwrap_or(&Value::Null);
                let text = content_to_text(raw_content);
                let parsed: Value = serde_json::from_str(&text).ok().filter(Value::is_object).unwrap_or_else(|| json!({"result": text}));
                let payload = if parsed.as_object().map(|m| m.is_empty()).unwrap_or(true) { json!({"result": text}) } else { parsed };
                let mut parts = vec![json!({"functionResponse": {"name": name, "response": payload}})];
                // Gemini functionResponse cannot carry images, so append the tool's
                // image/file parts as sibling inlineData parts in the same user turn.
                for p in content_parts(raw_content) {
                    match p.kind.as_str() {
                        "image" => {
                            if let Some(data) = p.data { parts.push(json!({"inlineData": {"mimeType": p.mime_type.unwrap_or_else(|| "image/png".into()), "data": data}})); }
                            else if let Some(u) = p.url { if u.starts_with("http") { parts.push(json!({"fileData": {"mimeType": p.mime_type.unwrap_or_else(|| "image/jpeg".into()), "fileUri": u}})); } }
                        }
                        "file" => { if let Some(data) = p.data { parts.push(json!({"inlineData": {"mimeType": p.mime_type.unwrap_or_else(|| "application/pdf".into()), "data": data}})); } }
                        _ => {}
                    }
                }
                contents.push(("user".into(), parts));
            }
            "assistant" => {
                let mut parts = Vec::new();
                if include_reasoning {
                    if let Some(r) = msg.get("reasoning_content").and_then(Value::as_str) {
                        if !r.is_empty() { parts.push(json!({"text": r, "thought": true})); }
                    }
                }
                let text = content_to_text(msg.get("content").unwrap_or(&Value::Null));
                if !text.is_empty() { parts.push(json!({"text": text})); }
                if let Some(sig) = msg.get("thought_signature").and_then(Value::as_str) {
                    if !sig.is_empty() {
                        if let Some(first) = parts.iter_mut().find(|p| p.get("text").is_some()) {
                            if let Some(o) = first.as_object_mut() { o.insert("thoughtSignature".into(), json!(sig)); }
                        } else {
                            parts.push(json!({"text": " ", "thoughtSignature": sig}));
                        }
                    }
                }
                if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let name = call.get("function").and_then(|f| f.get("name")).and_then(Value::as_str).or_else(|| call.get("name").and_then(Value::as_str)).unwrap_or("tool");
                        let args = parse_args_object(call.get("function").and_then(|f| f.get("arguments")).or_else(|| call.get("arguments")).unwrap_or(&Value::Null));
                        if let Some(id) = call.get("id").and_then(Value::as_str) { tool_names.insert(id.to_string(), name.to_string()); }
                        let mut part = json!({"functionCall": {"name": name, "args": args}});
                        if let Some(sig) = call.get("thought_signature").and_then(Value::as_str).or_else(|| call.get("thoughtSignature").and_then(Value::as_str)) {
                            if !sig.is_empty() { part["thoughtSignature"] = json!(sig); }
                        }
                        parts.push(part);
                    }
                }
                if parts.is_empty() { parts.push(json!({"text": " "})); }
                contents.push(("model".into(), parts));
            }
            _ => {
                let mut parts = gemini_parts(msg.get("content").unwrap_or(&Value::Null));
                if parts.is_empty() { parts.push(json!({"text": " "})); }
                contents.push(("user".into(), parts));
            }
        }
    }
    let mut merged: Vec<(String, Vec<Value>)> = Vec::new();
    for (role, mut parts) in contents {
        if let Some(last) = merged.last_mut() { if last.0 == role { last.1.append(&mut parts); continue; } }
        merged.push((role, parts));
    }
    if merged.is_empty() { merged.push(("user".into(), vec![json!({"text": " "})])); }
    let mut req = Map::new();
    req.insert("contents".into(), Value::Array(merged.into_iter().map(|(role, parts)| json!({"role": role, "parts": parts})).collect()));
    if !system_chunks.is_empty() { req.insert("systemInstruction".into(), json!({"parts": [{"text": system_chunks.join("\n\n")}]})); }
    if let Some(tools) = body.get("tools").and_then(Value::as_array) {
        if !tools.is_empty() {
            let decls: Vec<Value> = tools.iter().map(|t| {
                let f = t.get("function").unwrap_or(t);
                json!({"name": f.get("name").cloned().unwrap_or(json!("")), "description": f.get("description").cloned().unwrap_or(json!("")), "parameters": sanitize_schema(f.get("parameters").unwrap_or(&json!({"type": "object", "properties": {}})))})
            }).collect();
            req.insert("tools".into(), json!([{"functionDeclarations": decls}]));
        }
    }
    let mut gc = Map::new();
    if let Some(mt) = body.get("max_tokens").and_then(Value::as_u64) { if mt > 0 { gc.insert("maxOutputTokens".into(), json!(mt)); } }
    if let Some(t) = body.get("temperature").filter(|v| !v.is_null()) { gc.insert("temperature".into(), t.clone()); }
    if !gc.is_empty() { req.insert("generationConfig".into(), Value::Object(gc)); }
    Value::Object(req)
}
pub fn gemini_finish_reason(reason: &str, has_tools: bool) -> Option<String> {
    if has_tools { return Some("tool_calls".into()); }
    if reason.is_empty() { return None; }
    match reason {
        "MAX_TOKENS" => Some("length".into()),
        "STOP" => Some("stop".into()),
        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" | "SPII" => Some("content_filter".into()),
        other => Some(other.to_lowercase()),
    }
}
pub fn canonical_gemini_usage(meta: &Value) -> Value {
    let prompt = meta.get("promptTokenCount").and_then(Value::as_u64).unwrap_or(0);
    let cand = meta.get("candidatesTokenCount").and_then(Value::as_u64).unwrap_or(0);
    let thoughts = meta.get("thoughtsTokenCount").and_then(Value::as_u64).unwrap_or(0);
    let cached = meta.get("cachedContentTokenCount").and_then(Value::as_u64);
    let mut m = Map::new();
    m.insert("prompt_tokens".into(), json!(prompt));
    m.insert("completion_tokens".into(), json!(cand + thoughts));
    m.insert("total_tokens".into(), json!(meta.get("totalTokenCount").and_then(Value::as_u64).unwrap_or(prompt + cand + thoughts)));
    if let Some(c) = cached { m.insert("prompt_tokens_details".into(), json!({"cached_tokens": c})); }
    if thoughts > 0 { m.insert("completion_tokens_details".into(), json!({"reasoning_tokens": thoughts})); }
    Value::Object(m)
}
pub fn gemini_text_from_response(json_val: &Value) -> (Message, Option<String>, Value) {
    let candidate = json_val.get("candidates").and_then(|c| c.get(0)).cloned().unwrap_or_else(|| json!({}));
    let mut text = String::new(); let mut reasoning = String::new(); let mut calls = Vec::new(); let mut msg_sig: Option<String> = None;
    if let Some(parts) = candidate.get("content").and_then(|c| c.get("parts")).and_then(Value::as_array) {
        for part in parts {
            let sig = part.get("thoughtSignature").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
            if let Some(t) = part.get("text").and_then(Value::as_str) {
                if part.get("thought").and_then(Value::as_bool).unwrap_or(false) { reasoning.push_str(t); } else { text.push_str(t); }
            }
            if let Some(fc) = part.get("functionCall") {
                let name = fc.get("name").and_then(Value::as_str).unwrap_or("tool");
                let args = fc.get("args").cloned().unwrap_or(json!({}));
                calls.push(ToolCall { id: fc.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| make_tool_call_id(name, &args.to_string(), calls.len())), kind: "function".into(), function: FunctionCall { name: name.into(), arguments: args.to_string() }, thought_signature: sig.clone() });
            } else if sig.is_some() && msg_sig.is_none() {
                msg_sig = sig;
            }
        }
    }
    let mut msg = Message::new("assistant", json!(text));
    if !reasoning.is_empty() { msg.reasoning_content = Some(reasoning); }
    if msg_sig.is_some() { msg.thought_signature = msg_sig; }
    if !calls.is_empty() { msg.tool_calls = Some(calls); }
    let finish = gemini_finish_reason(candidate.get("finishReason").and_then(Value::as_str).unwrap_or(""), msg.tool_calls.is_some());
    (msg, finish, canonical_gemini_usage(json_val.get("usageMetadata").unwrap_or(&json!({}))))
}
pub fn gemini_model_ids(json_val: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(models) = json_val.get("models").and_then(Value::as_array) {
        for m in models {
            let supported = m.get("supportedGenerationMethods").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).any(|s| s == "generateContent" || s == "streamGenerateContent")).unwrap_or(true);
            if !supported { continue; }
            if let Some(name) = m.get("name").and_then(Value::as_str).or_else(|| m.get("id").and_then(Value::as_str)) {
                let id = name.trim_start_matches("models/").to_string();
                if !id.is_empty() { out.push(id); }
            }
        }
    }
    out
}

// ── ChatClient ──────────────────────────────────────────────────────────
#[derive(Debug, Clone)]
pub struct ProviderError {
    pub message: String,
    pub code: String,
    pub status: Option<u16>,
    pub retryable: bool,
    pub retry_after_ms: Option<u64>,
}
impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self { Self { message: message.into(), code: "PROVIDER".into(), status: None, retryable: false, retry_after_ms: None } }
    pub fn code(mut self, c: impl Into<String>) -> Self { self.code = c.into(); self }
    pub fn status(mut self, s: u16) -> Self { self.status = Some(s); self }
    pub fn retryable(mut self, r: bool) -> Self { self.retryable = r; self }
}
impl std::fmt::Display for ProviderError { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { write!(f, "{}", self.message) } }
impl std::error::Error for ProviderError {}
impl From<ProviderError> for HarDeepError { fn from(e: ProviderError) -> Self { HarDeepError::with_code(e.message, e.code, 1) } }

pub fn parse_retry_after(value: &str, now_ms: u128) -> Option<u64> {
    let text = value.trim();
    if text.is_empty() { return None; }
    if text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        if let Ok(v) = text.parse::<f64>() { return Some((v * 1000.0).max(0.0).round() as u64); }
    }
    // RFC 7231 date; support common GMT format via httpdate-like manual parse
    if let Some(ms) = parse_http_date_ms(text) { return Some(ms.saturating_sub(now_ms as u64)); }
    None
}
fn parse_http_date_ms(s: &str) -> Option<u64> {
    // e.g. Wed, 21 Oct 2015 07:28:00 GMT
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 { return None; }
    let day: u32 = parts[1].parse().ok()?;
    let month = match parts[2].to_lowercase().as_str() { "jan" => 1, "feb" => 2, "mar" => 3, "apr" => 4, "may" => 5, "jun" => 6, "jul" => 7, "aug" => 8, "sep" => 9, "oct" => 10, "nov" => 11, "dec" => 12, _ => return None };
    let year: i64 = parts[3].parse().ok()?;
    let hms: Vec<&str> = parts[4].split(':').collect();
    if hms.len() != 3 { return None; }
    let h: i64 = hms[0].parse().ok()?; let mi: i64 = hms[1].parse().ok()?; let se: i64 = hms[2].parse().ok()?;
    // days_from_civil simplified
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month as i64 - 3 } else { month as i64 + 9 };
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + se).max(0) as u64 * 1000)
}
pub fn compute_backoff(attempt: u32, base_delay_ms: u64, max_delay_ms: u64, jitter: f64, random: f64, retry_after_ms: Option<u64>) -> u64 {
    if let Some(r) = retry_after_ms { return (r as f64).clamp(0.0, max_delay_ms as f64).round() as u64; }
    let exp = ((base_delay_ms as f64) * 2f64.powi(attempt as i32)).min(max_delay_ms as f64);
    let spread = exp * jitter;
    (exp - spread + random * spread * 2.0).clamp(0.0, max_delay_ms as f64).round() as u64
}
pub fn is_retryable_status(status: u16) -> bool { matches!(status, 408 | 409 | 425 | 429 | 500 | 502 | 503 | 504) }

/// Detect provider errors that mean the request exceeded the model context
/// window (as opposed to rate limits/auth/bad tool schema). Covers OpenAI,
/// Anthropic, Gemini, DeepSeek and common compatible gateways.
pub fn is_context_overflow_error(e: &ProviderError) -> bool {
    if e.status == Some(413) { return true; }
    if !matches!(e.status, Some(400) | Some(413) | Some(422) | None) { return false; }
    let m = e.message.to_lowercase();
    [
        "context_length_exceeded", "context length", "context window", "maximum context",
        "prompt is too long", "input is too long", "request too large", "too many tokens",
        "token limit", "exceeds the maximum", "maximum number of tokens", "reduce the length of the messages",
        "input token count", "context too long", "exceeds context", "tokens exceed", "maximum token",
    ].iter().any(|k| m.contains(k))
}

#[derive(Debug, Clone)]
pub struct ChatClient {
    pub provider: String,
    pub kind: String,
    pub base_url: String,
    pub api_key: String,
    pub extra_headers: BTreeMap<String, String>,
    pub session_id: Option<String>,
    pub affinity_header: Option<String>,
    pub max_retries: usize,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub stream_idle_ms: u64,
    pub allow_keyless: bool,
    pub user_agent: String,
    http: reqwest::Client,
}
impl ChatClient {
    pub fn new(kind: &str, base_url: &str, api_key: &str, provider: &str) -> Self {
        install_crypto();
        let mut kind = if kind.is_empty() || kind == "auto" { infer_kind_from_url(base_url) } else { kind.to_string() };
        if kind == "auto" { kind = infer_kind_from_url(base_url); }
        let base_url = normalize_base_for_kind(&kind, base_url);
        let affinity_header = infer_affinity_header(base_url.as_str()).or_else(|| infer_affinity_header(base_url.as_str()));
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(20)).build().unwrap_or_else(|_| reqwest::Client::new());
        Self { provider: provider.into(), kind, base_url: base_url.clone(), api_key: api_key.to_string(), extra_headers: BTreeMap::new(), session_id: None, affinity_header, max_retries: 3, base_delay_ms: 500, max_delay_ms: 15000, stream_idle_ms: 300000, allow_keyless: is_local_base_url(&base_url), user_agent: format!("hardeep/{VERSION}"), http }
    }
    pub fn with_session(&self, session_id: &str) -> Self { let mut c = self.clone(); c.session_id = Some(session_id.into()); c }
    pub fn with_runtime(&mut self, runtime: &ProviderRuntimeConfig) { self.max_retries = runtime.max_retries; self.base_delay_ms = runtime.base_delay_ms; self.max_delay_ms = runtime.max_delay_ms; self.stream_idle_ms = runtime.stream_idle_ms; }
    pub fn endpoint(&self, path: &str) -> String {
        if path == "/chat/completions" || path == "chat/completions" { return protocol_endpoint(&self.kind, &self.base_url, "chat", ""); }
        if path == "/models" || path == "models" { return protocol_endpoint(&self.kind, &self.base_url, "models", ""); }
        format!("{}{}", self.base_url, if path.starts_with('/') { path.to_string() } else { format!("/{path}") })
    }
    pub fn supports_beta_features(&self, body: &Value) -> bool {
        if self.kind == "deepseek" { return true; }
        if self.kind == "openai-compatible" {
            let host = url::Url::parse(&self.base_url).ok().and_then(|u| u.host_str().map(|h| h.to_lowercase())).unwrap_or_default();
            let is_ds_host = host == "api.deepseek.com" || host.ends_with(".deepseek.com");
            let is_ds_model = model_of(body).to_lowercase().contains("deepseek");
            return is_ds_host && is_ds_model;
        }
        false
    }
    pub fn chat_endpoint(&self, body: &Value) -> String {
        if needs_beta_endpoint(body) && self.supports_beta_features(body) {
            let base = normalize_base_for_kind(&self.kind, &self.base_url);
            if !base.ends_with("/beta") {
                return protocol_endpoint(&self.kind, &format!("{base}/beta"), "chat", model_of(body));
            }
        }
        protocol_endpoint(&self.kind, &self.base_url, "chat", model_of(body))
    }
    pub fn build_headers(&self, stream: bool) -> BTreeMap<String, String> {
        let mut h = BTreeMap::new();
        h.insert("Content-Type".into(), "application/json".into());
        h.insert("Accept".into(), if stream { "text/event-stream".into() } else { "application/json".into() });
        h.insert("User-Agent".into(), self.user_agent.clone());
        for (k, v) in &self.extra_headers { h.insert(k.clone(), v.clone()); }
        match self.kind.as_str() {
            "anthropic-compatible" => {
                h.insert("anthropic-version".into(), ANTHROPIC_VERSION.into());
                if !self.api_key.is_empty() { h.insert("x-api-key".into(), self.api_key.clone()); h.insert("Authorization".into(), format!("Bearer {}", self.api_key)); }
            }
            "gemini" => { if !self.api_key.is_empty() { h.insert("x-goog-api-key".into(), self.api_key.clone()); } }
            _ => { if !self.api_key.is_empty() { h.insert("Authorization".into(), format!("Bearer {}", self.api_key)); } }
        }
        if let (Some(header), Some(session)) = (&self.affinity_header, &self.session_id) { h.insert(header.clone(), session.clone()); }
        h
    }
    fn check_key(&self) -> std::result::Result<(), ProviderError> {
        if self.api_key.is_empty() && !self.allow_keyless {
            return Err(ProviderError::new(format!("No API key configured for provider \"{}\". Set it in the TUI or export the provider's API key environment variable.", if self.provider.is_empty() { self.kind.clone() } else { self.provider.clone() })).code("MISSING_API_KEY").status(401));
        }
        Ok(())
    }
    fn apply_headers(&self, mut req: reqwest::RequestBuilder, headers: &BTreeMap<String, String>) -> reqwest::RequestBuilder {
        for (k, v) in headers { req = req.header(k, v); }
        req
    }
    async fn http_error(&self, response: reqwest::Response) -> ProviderError {
        let status = response.status().as_u16();
        let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|s| parse_retry_after(s, now_ms()));
        let text = response.text().await.unwrap_or_default();
        let truncated: String = text.chars().take(24000).collect();
        let parsed: Option<Value> = serde_json::from_str(&truncated).ok();
        let api_message = parsed.as_ref().and_then(|p| p.get("error").and_then(|e| e.get("message")).and_then(Value::as_str).or_else(|| p.get("message").and_then(Value::as_str)).or_else(|| p.get("detail").and_then(Value::as_str))).map(String::from)
            .or_else(|| { let s: String = truncated.split_whitespace().collect::<Vec<_>>().join(" "); if s.is_empty() { None } else { Some(s.chars().take(600).collect()) } })
            .unwrap_or_else(|| format!("HTTP {status}"));
        let retryable = is_retryable_status(status) || status >= 500;
        let mut err = ProviderError::new(format!("{} {}: {}", status, status_text(status), api_message)).code(format!("HTTP_{status}")).status(status).retryable(retryable);
        err.retry_after_ms = retry_after;
        if status == 401 || status == 403 { err.code = "AUTH".into(); }
        err
    }
    async fn request_with_retry(&self, method: reqwest::Method, url: &str, body: Option<&Value>, stream: bool) -> std::result::Result<reqwest::Response, ProviderError> {
        self.check_key()?;
        if self.base_url.is_empty() && url.is_empty() { return Err(ProviderError::new("No API base URL configured for this provider. Add one with /provider or config.").code("MISSING_BASE_URL")); }
        let headers = self.build_headers(stream);
        let mut last_err = ProviderError::new("request failed");
        for attempt in 0..=self.max_retries {
            let mut req = self.http.request(method.clone(), url);
            req = self.apply_headers(req, &headers);
            if let Some(b) = body { req = req.json(b); }
            match req.send().await {
                Ok(resp) => {
                    if resp.status().is_success() { return Ok(resp); }
                    let err = self.http_error(resp).await;
                    let retry_after = err.retry_after_ms;
                    let retryable = err.retryable;
                    last_err = err;
                    if !retryable || attempt >= self.max_retries { break; }
                    let delay = compute_backoff(attempt as u32, self.base_delay_ms, self.max_delay_ms, 0.1, pseudo_random(attempt), retry_after);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(e) => {
                    last_err = ProviderError::new(format!("Network error contacting {}: {e}", if self.provider.is_empty() { self.kind.clone() } else { self.provider.clone() })).code("NETWORK").retryable(true);
                    if attempt >= self.max_retries { break; }
                    let delay = compute_backoff(attempt as u32, self.base_delay_ms, self.max_delay_ms, 0.1, pseudo_random(attempt), None);
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
            }
        }
        Err(last_err)
    }

    pub async fn list_models(&self) -> std::result::Result<Vec<Value>, ProviderError> {
        let url = protocol_endpoint(&self.kind, &self.base_url, "models", "");
        let resp = self.request_with_retry(reqwest::Method::GET, &url, None, false).await?;
        let json_val: Value = resp.json().await.map_err(|e| ProviderError::new(format!("Malformed model list response: {e}")).code("INVALID_JSON"))?;
        if let Some(err) = json_val.get("error") { return Err(ProviderError::new(err.get("message").and_then(Value::as_str).unwrap_or("Provider returned an error")).status(500)); }
        let mut out = Vec::new();
        if self.kind == "gemini" {
            if json_val.get("models").and_then(Value::as_array).is_none() && json_val.get("data").and_then(Value::as_array).is_none() {
                return Err(ProviderError::new("Unexpected Gemini model list shape").code("INVALID_JSON"));
            }
            for id in gemini_model_ids(&json_val) { out.push(json!({"id": id})); }
        } else {
            let list = json_val.get("data").and_then(Value::as_array).or_else(|| json_val.get("models").and_then(Value::as_array)).ok_or_else(|| ProviderError::new("Unexpected model list shape").code("INVALID_JSON"))?;
            for m in list {
                let id = m.as_str().map(String::from).or_else(|| m.get("id").and_then(Value::as_str).map(String::from)).or_else(|| m.get("name").and_then(Value::as_str).map(|s| s.trim_start_matches("models/").to_string())).unwrap_or_default();
                if !id.is_empty() { out.push(json!({"id": id, "owned_by": m.get("owned_by").cloned().or_else(|| m.get("ownedBy").cloned()).unwrap_or(Value::Null)})); }
            }
        }
        Ok(out)
    }

    pub async fn complete(&self, body: &Value) -> std::result::Result<CompletionResult, ProviderError> {
        let started = now_ms();
        match self.kind.as_str() {
            "anthropic-compatible" => {
                let req_body = to_anthropic_request(body);
                let url = protocol_endpoint(&self.kind, &self.base_url, "chat", model_of(body));
                let resp = self.request_with_retry(reqwest::Method::POST, &url, Some(&req_body), false).await?;
                let json_val: Value = resp.json().await.map_err(|e| ProviderError::new(format!("Malformed response: {e}")).code("INVALID_JSON"))?;
                if let Some(err) = json_val.get("error") { return Err(ProviderError::new(err.get("message").and_then(Value::as_str).unwrap_or("Provider error"))); }
                let (message, finish, raw_usage) = anthropic_text_from_message(&json_val);
                Ok(CompletionResult { message, finish_reason: finish, usage: normalize_usage(&raw_usage), ttft_ms: Some((now_ms() - started) as u64), request_started_at: started as u64 })
            }
            "gemini" => {
                let req_body = to_gemini_request(body);
                let url = protocol_endpoint(&self.kind, &self.base_url, "chat", model_of(body));
                let resp = self.request_with_retry(reqwest::Method::POST, &url, Some(&req_body), false).await?;
                let json_val: Value = resp.json().await.map_err(|e| ProviderError::new(format!("Malformed response: {e}")).code("INVALID_JSON"))?;
                let (message, finish, raw_usage) = gemini_text_from_response(&json_val);
                Ok(CompletionResult { message, finish_reason: finish, usage: normalize_usage(&raw_usage), ttft_ms: Some((now_ms() - started) as u64), request_started_at: started as u64 })
            }
            _ => {
                let clean = strip_thought_signatures(body.clone());
                let url = self.chat_endpoint(&clean);
                let resp = self.request_with_retry(reqwest::Method::POST, &url, Some(&clean), false).await?;
                let json_val: Value = resp.json().await.map_err(|e| ProviderError::new(format!("Malformed response: {e}")).code("INVALID_JSON"))?;
                Ok(parse_openai_response(&json_val, started))
            }
        }
    }

    pub async fn stream_completion<F, R>(&self, body: &Value, mut on_event: F, mut on_retry: R) -> std::result::Result<CompletionResult, ProviderError>
    where F: FnMut(StreamEvent), R: FnMut(RetryEvent) {
        self.check_key()?;
        let payload = match self.kind.as_str() {
            "anthropic-compatible" => to_anthropic_request(body),
            "gemini" => to_gemini_request(body),
            _ => strip_thought_signatures(body.clone()),
        };
        let url = match self.kind.as_str() {
            "gemini" => protocol_endpoint(&self.kind, &self.base_url, "stream", model_of(body)),
            _ => self.chat_endpoint(&payload),
        };
        let mut last_err = ProviderError::new("stream failed");
        for attempt in 0..=self.max_retries {
            let started = now_ms();
            let headers = self.build_headers(true);
            let mut req = self.http.request(reqwest::Method::POST, &url);
            req = self.apply_headers(req, &headers);
            req = req.json(&payload);
            let resp = match req.send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let err = self.http_error(r).await;
                    let retryable = err.retryable && attempt < self.max_retries;
                    let retry_after = err.retry_after_ms;
                    last_err = err;
                    if !retryable { break; }
                    let delay = compute_backoff(attempt as u32, self.base_delay_ms, self.max_delay_ms, 0.1, pseudo_random(attempt), retry_after);
                    on_retry(RetryEvent { attempt: attempt + 1, max_retries: self.max_retries, delay_ms: delay, error: last_err.clone() });
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    continue;
                }
                Err(e) => {
                    last_err = ProviderError::new(format!("Network error contacting {}: {e}", if self.provider.is_empty() { self.kind.clone() } else { self.provider.clone() })).code("NETWORK").retryable(true);
                    if attempt >= self.max_retries { break; }
                    let delay = compute_backoff(attempt as u32, self.base_delay_ms, self.max_delay_ms, 0.1, pseudo_random(attempt), None);
                    on_retry(RetryEvent { attempt: attempt + 1, max_retries: self.max_retries, delay_ms: delay, error: last_err.clone() });
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    continue;
                }
            };
            // Retry only before any output delta reaches the caller.
            let mut emitted = false;
            let mut emit = |ev: StreamEvent| { emitted = true; on_event(ev); };
            let result = self.consume_stream(resp, started, &mut emit).await;
            match result {
                Ok(r) => return Ok(r),
                Err(err) if err.retryable && !emitted && attempt < self.max_retries => {
                    let retry_after = err.retry_after_ms;
                    let delay = compute_backoff(attempt as u32, self.base_delay_ms, self.max_delay_ms, 0.1, pseudo_random(attempt), retry_after);
                    on_retry(RetryEvent { attempt: attempt + 1, max_retries: self.max_retries, delay_ms: delay, error: err.clone() });
                    last_err = err;
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err)
    }

    async fn consume_stream<F: FnMut(StreamEvent)>(&self, resp: reqwest::Response, started: u128, emit: &mut F) -> std::result::Result<CompletionResult, ProviderError> {
        if self.kind == "anthropic-compatible" { return self.consume_anthropic_stream(resp, started, emit).await; }
        if self.kind == "gemini" { return self.consume_gemini_stream(resp, started, emit).await; }
        self.consume_openai_stream(resp, started, emit).await
    }
    async fn next_chunk_text(stream: &mut (impl futures_util::Stream<Item = reqwest::Result<bytes::Bytes>> + Unpin), idle_ms: u64) -> std::result::Result<Option<String>, ProviderError> {
        let next = tokio::time::timeout(Duration::from_millis(idle_ms.max(1)), stream.next()).await;
        match next {
            Err(_) => Err(ProviderError::new(format!("Stream idle timeout after {}s without data", idle_ms / 1000)).code("STREAM_IDLE").status(408).retryable(true)),
            Ok(None) => Ok(None),
            Ok(Some(Ok(b))) => Ok(Some(String::from_utf8_lossy(&b).to_string())),
            Ok(Some(Err(e))) => Err(ProviderError::new(format!("Stream interrupted: {e}")).code("STREAM_INTERRUPTED").retryable(true)),
        }
    }
    async fn consume_openai_stream<F: FnMut(StreamEvent)>(&self, resp: reqwest::Response, started: u128, emit: &mut F) -> std::result::Result<CompletionResult, ProviderError> {
        let mut stream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::new();
        let mut text = String::new(); let mut reasoning = String::new(); let mut finish: Option<String> = None;
        let mut raw_usage: Option<Value> = None;
        let mut first_token_at: Option<u128> = None;
        let mut tool_map: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        let mut any = false;
        loop {
            let chunk = match Self::next_chunk_text(&mut stream, self.stream_idle_ms).await { Ok(c) => c, Err(e) => return Err(e) };
            let Some(chunk) = chunk else { break; };
            let mut events = Vec::new();
            parser.feed_str_chunk(&chunk, &mut events).map_err(|e| ProviderError::new(e.message).code("STREAM_MALFORMED").retryable(true))?;
            for ev in events {
                if ev.data.trim() == "[DONE]" { continue; }
                let Ok(chunk) = serde_json::from_str::<Value>(&ev.data) else { return Err(ProviderError::new(format!("Malformed OpenAI SSE chunk: {}", &ev.data.chars().take(120).collect::<String>())).code("STREAM_MALFORMED").retryable(true)); };
                if let Some(err) = chunk.get("error") { return Err(ProviderError::new(err.get("message").and_then(Value::as_str).unwrap_or("Stream error")).code("PROVIDER_STREAM_ERROR")); }
                if let Some(u) = chunk.get("usage").filter(|v| v.is_object()) { raw_usage = Some(u.clone()); any = true; }
                if let Some(choice) = chunk.get("choices").and_then(|c| c.get(0)) {
                    let delta = choice.get("delta").cloned().unwrap_or_else(|| json!({}));
                    any = true;
                    if let Some(r) = delta.get("reasoning_content").and_then(Value::as_str) {
                        if !r.is_empty() { reasoning.push_str(r); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Reasoning(r.to_string())); }
                    }
                    if let Some(t) = delta.get("content").and_then(Value::as_str) {
                        if !t.is_empty() { text.push_str(t); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Text(t.to_string())); }
                    }
                    if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                        for (fallback_idx, tc) in tcs.iter().enumerate() {
                            let idx = tc.get("index").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(fallback_idx);
                            let entry = tool_map.entry(idx).or_insert((String::new(), String::new(), String::new()));
                            if let Some(id) = tc.get("id").and_then(Value::as_str) { entry.0 = id.to_string(); }
                            if let Some(f) = tc.get("function") {
                                if let Some(n) = f.get("name").and_then(Value::as_str) { if entry.1.is_empty() { emit(StreamEvent::ToolCallStart { index: idx, id: entry.0.clone(), name: n.to_string() }); } entry.1.push_str(n); }
                                if let Some(a) = f.get("arguments").and_then(Value::as_str) { entry.2.push_str(a); }
                            }
                        }
                    }
                    if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) { finish = Some(fr.to_string()); }
                }
            }
        }
        if !any && finish.is_none() { return Err(ProviderError::new("OpenAI stream closed without content").code("EMPTY_RESPONSE").retryable(true)); }
        let mut msg = Message::new("assistant", json!(text));
        if !reasoning.is_empty() { msg.reasoning_content = Some(reasoning); }
        if !tool_map.is_empty() {
            let calls: Vec<ToolCall> = tool_map.into_iter().map(|(idx, (id, name, args))| ToolCall { id: if id.is_empty() { make_tool_call_id(&name, &args, idx) } else { id }, kind: "function".into(), function: FunctionCall { name, arguments: if args.is_empty() { "{}".into() } else { args } }, thought_signature: None }).collect();
            if finish.is_none() { finish = Some("tool_calls".into()); }
            msg.tool_calls = Some(calls);
        }
        Ok(CompletionResult { message: msg, finish_reason: finish, usage: raw_usage.as_ref().and_then(normalize_usage), ttft_ms: first_token_at.map(|t| t.saturating_sub(started) as u64), request_started_at: started as u64 })
    }
    async fn consume_anthropic_stream<F: FnMut(StreamEvent)>(&self, resp: reqwest::Response, started: u128, emit: &mut F) -> std::result::Result<CompletionResult, ProviderError> {
        let mut stream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::new();
        let mut text = String::new(); let mut reasoning = String::new(); let mut finish: Option<String> = None;
        let mut raw_usage = Map::new(); let mut usage_seen = false;
        let mut first_token_at: Option<u128> = None; let mut any = false;
        let mut tools: BTreeMap<usize, (String, String, String)> = BTreeMap::new();
        'outer: loop {
            let chunk = match Self::next_chunk_text(&mut stream, self.stream_idle_ms).await { Ok(c) => c, Err(e) => return Err(e) };
            let Some(chunk) = chunk else { break; };
            let mut events = Vec::new();
            parser.feed_str_chunk(&chunk, &mut events).map_err(|e| ProviderError::new(e.message).code("STREAM_MALFORMED").retryable(true))?;
            for ev in events {
                let Ok(data) = serde_json::from_str::<Value>(&ev.data) else { continue; };
                let typ = data.get("type").and_then(Value::as_str).unwrap_or(&ev.event);
                match typ {
                    "message_start" => {
                        any = true;
                        if let Some(u) = data.get("message").and_then(|m| m.get("usage")).and_then(Value::as_object) { for (k, v) in u { raw_usage.insert(k.clone(), v.clone()); } usage_seen = true; }
                    }
                    "content_block_start" => {
                        any = true;
                        let idx = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let block = data.get("content_block").cloned().unwrap_or_else(|| json!({}));
                        match block.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text" => { if let Some(t) = block.get("text").and_then(Value::as_str) { if !t.is_empty() { text.push_str(t); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Text(t.to_string())); } } }
                            "thinking" => { if let Some(t) = block.get("thinking").and_then(Value::as_str) { if !t.is_empty() { reasoning.push_str(t); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Reasoning(t.to_string())); } } }
                            "tool_use" => {
                                let id = block.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                                let name = block.get("name").and_then(Value::as_str).unwrap_or("tool").to_string();
                                tools.insert(idx, (id.clone(), name.clone(), String::new()));
                                emit(StreamEvent::ToolCallStart { index: idx, id, name });
                            }
                            _ => {}
                        }
                    }
                    "content_block_delta" => {
                        any = true;
                        let idx = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                        let delta = data.get("delta").cloned().unwrap_or_else(|| json!({}));
                        match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text_delta" => { if let Some(t) = delta.get("text").and_then(Value::as_str) { text.push_str(t); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Text(t.to_string())); } }
                            "thinking_delta" => { if let Some(t) = delta.get("thinking").and_then(Value::as_str) { reasoning.push_str(t); if first_token_at.is_none() { first_token_at = Some(now_ms()); } emit(StreamEvent::Reasoning(t.to_string())); } }
                            "input_json_delta" => { if let Some(p) = delta.get("partial_json").and_then(Value::as_str) { if let Some(item) = tools.get_mut(&idx) { item.2.push_str(p); } } }
                            _ => {}
                        }
                    }
                    "message_delta" => {
                        any = true;
                        if let Some(sr) = data.get("delta").and_then(|d| d.get("stop_reason")).and_then(Value::as_str) { finish = Some(anthropic_stop_reason(sr)); }
                        if let Some(u) = data.get("usage").and_then(Value::as_object) { for (k, v) in u { raw_usage.insert(k.clone(), v.clone()); } usage_seen = true; }
                    }
                    "message_stop" => break 'outer,
                    _ => {}
                }
            }
        }
        if !any && !usage_seen && finish.is_none() { return Err(ProviderError::new("Anthropic stream closed without content").code("EMPTY_RESPONSE").retryable(true)); }
        let mut msg = Message::new("assistant", json!(text));
        if !reasoning.is_empty() { msg.reasoning_content = Some(reasoning); }
        if !tools.is_empty() {
            let calls: Vec<ToolCall> = tools.into_iter().map(|(idx, (id, name, args))| ToolCall { id: if id.is_empty() { make_tool_call_id(&name, &args, idx) } else { id }, kind: "function".into(), function: FunctionCall { name, arguments: if args.is_empty() { "{}".into() } else { args } }, thought_signature: None }).collect();
            if finish.is_none() { finish = Some("tool_calls".into()); }
            msg.tool_calls = Some(calls);
        }
        let usage = if usage_seen { normalize_usage(&canonical_anthropic_usage(&Value::Object(raw_usage))) } else { None };
        Ok(CompletionResult { message: msg, finish_reason: finish, usage, ttft_ms: first_token_at.map(|t| t.saturating_sub(started) as u64), request_started_at: started as u64 })
    }
    async fn consume_gemini_stream<F: FnMut(StreamEvent)>(&self, resp: reqwest::Response, started: u128, emit: &mut F) -> std::result::Result<CompletionResult, ProviderError> {
        let mut stream = Box::pin(resp.bytes_stream());
        let mut parser = SseParser::new();
        let mut text = String::new(); let mut reasoning = String::new(); let mut finish: Option<String> = None;
        let mut usage_meta: Option<Value> = None; let mut first_token_at: Option<u128> = None; let mut any = false; let mut msg_sig: Option<String> = None;
        let mut calls: Vec<ToolCall> = Vec::new();
        loop {
            let chunk = match Self::next_chunk_text(&mut stream, self.stream_idle_ms).await { Ok(c) => c, Err(e) => return Err(e) };
            let Some(chunk) = chunk else { break; };
            let mut events = Vec::new();
            parser.feed_str_chunk(&chunk, &mut events).map_err(|e| ProviderError::new(e.message).code("STREAM_MALFORMED").retryable(true))?;
            for ev in events {
                if ev.data.is_empty() || ev.data.trim() == "[DONE]" { continue; }
                let Ok(chunk) = serde_json::from_str::<Value>(&ev.data) else { return Err(ProviderError::new(format!("Malformed Gemini SSE chunk: {}", &ev.data.chars().take(160).collect::<String>())).code("STREAM_MALFORMED").retryable(true)); };
                if let Some(err) = chunk.get("error") {
                    let status = err.get("status").and_then(Value::as_str).unwrap_or("");
                    return Err(ProviderError::new(err.get("message").and_then(Value::as_str).unwrap_or("Gemini stream error")).code(status).status(err.get("code").and_then(Value::as_u64).unwrap_or(0) as u16).retryable(matches!(status, "UNAVAILABLE" | "INTERNAL" | "RESOURCE_EXHAUSTED" | "DEADLINE_EXCEEDED")));
                }
                if let Some(u) = chunk.get("usageMetadata") { usage_meta = Some(u.clone()); any = true; }
                let Some(cand) = chunk.get("candidates").and_then(|c| c.get(0)) else { continue; };
                if let Some(fr) = cand.get("finishReason").and_then(Value::as_str) { finish = Some(gemini_finish_reason(fr, false).unwrap_or_else(|| fr.to_lowercase())); }
                if let Some(parts) = cand.get("content").and_then(|c| c.get("parts")).and_then(Value::as_array) {
                    for part in parts {
                        let sig = part.get("thoughtSignature").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
                        if let Some(t) = part.get("text").and_then(Value::as_str) {
                            if !t.is_empty() {
                                any = true;
                                if first_token_at.is_none() { first_token_at = Some(now_ms()); }
                                if part.get("thought").and_then(Value::as_bool).unwrap_or(false) { reasoning.push_str(t); emit(StreamEvent::Reasoning(t.to_string())); }
                                else { text.push_str(t); emit(StreamEvent::Text(t.to_string())); }
                            }
                            if sig.is_some() && msg_sig.is_none() { msg_sig = sig; }
                        } else if let Some(fc) = part.get("functionCall") {
                            any = true; if first_token_at.is_none() { first_token_at = Some(now_ms()); }
                            let name = fc.get("name").and_then(Value::as_str).unwrap_or("tool");
                            let args = fc.get("args").cloned().unwrap_or(json!({}));
                            let idx = calls.len();
                            let id = fc.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| make_tool_call_id(name, &args.to_string(), idx));
                            emit(StreamEvent::ToolCallStart { index: idx, id: id.clone(), name: name.to_string() });
                            calls.push(ToolCall { id, kind: "function".into(), function: FunctionCall { name: name.into(), arguments: args.to_string() }, thought_signature: sig });
                        }
                    }
                }
            }
        }
        if !any && finish.is_none() { return Err(ProviderError::new("Gemini stream closed without content").code("EMPTY_RESPONSE").retryable(true)); }
        let mut msg = Message::new("assistant", json!(text));
        if !reasoning.is_empty() { msg.reasoning_content = Some(reasoning); }
        if msg_sig.is_some() { msg.thought_signature = msg_sig; }
        if !calls.is_empty() { finish = Some("tool_calls".into()); msg.tool_calls = Some(calls); }
        let usage = usage_meta.as_ref().and_then(|u| normalize_usage(&canonical_gemini_usage(u)));
        Ok(CompletionResult { message: msg, finish_reason: finish, usage, ttft_ms: first_token_at.map(|t| t.saturating_sub(started) as u64), request_started_at: started as u64 })
    }
}

fn model_of(body: &Value) -> &str { body.get("model").and_then(Value::as_str).unwrap_or("") }
fn pseudo_random(attempt: usize) -> f64 {
    let x = (now_ms() as u64) ^ (attempt as u64).wrapping_mul(0x9E3779B97F4A7C15);
    0.5 + (((x % 1000) as f64) / 1000.0 - 0.5) * 0.2
}
fn status_text(status: u16) -> &'static str {
    match status { 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 408 => "Request Timeout", 409 => "Conflict", 425 => "Too Early", 429 => "Too Many Requests", 500 => "Internal Server Error", 502 => "Bad Gateway", 503 => "Service Unavailable", 504 => "Gateway Timeout", _ => "Error" }
}

fn parse_openai_response(json_val: &Value, started: u128) -> CompletionResult {
    if let Some(err) = json_val.get("error") {
        let _ = err;
    }
    let choice = json_val.get("choices").and_then(|c| c.get(0)).cloned().unwrap_or_else(|| json!({}));
    let msg_json = choice.get("message").cloned().unwrap_or_else(|| json!({}));
    let content = msg_json.get("content").cloned().unwrap_or(Value::Null);
    let text = match content { Value::String(s) => s, Value::Null => String::new(), other => content_to_text(&other) };
    let mut msg = Message::new("assistant", json!(text));
    if let Some(r) = msg_json.get("reasoning_content").and_then(Value::as_str) { if !r.is_empty() { msg.reasoning_content = Some(r.into()); } }
    if let Some(calls) = msg_json.get("tool_calls").and_then(Value::as_array) {
        if !calls.is_empty() {
            msg.tool_calls = Some(calls.iter().enumerate().map(|(i, c)| {
                let name = c.get("function").and_then(|f| f.get("name")).and_then(Value::as_str).unwrap_or("tool");
                let args = c.get("function").and_then(|f| f.get("arguments")).and_then(Value::as_str).unwrap_or("{}");
                ToolCall { id: c.get("id").and_then(Value::as_str).map(String::from).unwrap_or_else(|| make_tool_call_id(name, args, i)), kind: "function".into(), function: FunctionCall { name: name.into(), arguments: args.into() }, thought_signature: None }
            }).collect());
        }
    }
    let finish = choice.get("finish_reason").and_then(Value::as_str).map(String::from);
    CompletionResult { message: msg, finish_reason: finish, usage: json_val.get("usage").and_then(normalize_usage), ttft_ms: Some((now_ms() - started) as u64), request_started_at: started as u64 }
}

#[derive(Debug, Clone)]
pub struct RequestProfile {
    pub supports_thinking_toggle: bool,
    pub supports_tool_choice: bool,
    pub strict_tools: bool,
    pub extra_tools: Vec<Value>,
    pub force_thinking_off: bool,
}
impl Default for RequestProfile {
    fn default() -> Self {
        Self { supports_thinking_toggle: false, supports_tool_choice: true, strict_tools: false, extra_tools: vec![], force_thinking_off: false }
    }
}
impl RequestProfile {
    pub fn for_model(info: &ModelInfo, strict_tools: bool, extra_tools: Vec<Value>) -> Self {
        Self {
            supports_thinking_toggle: info.supports_thinking_toggle,
            supports_tool_choice: info.supports_tool_choice,
            strict_tools: strict_tools && info.supports_strict_tools,
            extra_tools,
            force_thinking_off: false,
        }
    }
    pub fn summary(mut self) -> Self { self.force_thinking_off = true; self.extra_tools.clear(); self.strict_tools = false; self }
}
fn strictify_schema(schema: &Value) -> Value {
    match schema {
        Value::Array(a) => Value::Array(a.iter().map(strictify_schema).collect()),
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, v) in o {
                if k == "additionalProperties" { continue; }
                out.insert(k.clone(), strictify_schema(v));
            }
            if o.get("type").and_then(Value::as_str) == Some("object") || o.contains_key("properties") {
                let required: Vec<Value> = o.get("properties").and_then(Value::as_object).map(|m| m.keys().cloned().map(Value::String).collect()).unwrap_or_default();
                let original_required: HashSet<String> = o.get("required").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
                if let Some(props) = out.get_mut("properties").and_then(Value::as_object_mut) {
                    for (key, val) in props.iter_mut() {
                        if !original_required.contains(key) {
                            let inner = val.clone();
                            *val = json!({"anyOf": [inner, {"type": "null"}]});
                        }
                    }
                }
                out.insert("required".into(), Value::Array(required));
                out.insert("additionalProperties".into(), json!(false));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}
pub fn strictify_tool(tool: &Value) -> Value {
    let mut out = tool.clone();
    if let Some(f) = out.get_mut("function").and_then(Value::as_object_mut) {
        f.insert("strict".into(), json!(true));
        if let Some(params) = f.get("parameters").cloned() {
            f.insert("parameters".into(), strictify_schema(&params));
        }
    }
    out
}
pub fn build_chat_body(model: &str, messages: &[Message], tools: Option<&[Value]>, max_tokens: Option<u64>, temperature: Option<f64>, effort: &str, reasoning: bool, supports_effort: bool, stream: bool) -> Value {
    build_chat_body_with(model, messages, tools, max_tokens, temperature, effort, reasoning, supports_effort, stream, &RequestProfile::default())
}
pub fn build_chat_body_with(model: &str, messages: &[Message], tools: Option<&[Value]>, max_tokens: Option<u64>, temperature: Option<f64>, effort: &str, reasoning: bool, supports_effort: bool, stream: bool, profile: &RequestProfile) -> Value {
    let mut body = Map::new();
    body.insert("model".into(), json!(model));
    body.insert("messages".into(), Value::Array(messages.iter().map(Message::wire).collect()));
    body.insert("stream".into(), json!(stream));
    if stream { body.insert("stream_options".into(), json!({"include_usage": true})); }
    let mut merged_tools: Vec<Value> = tools.map(|t| t.to_vec()).unwrap_or_default();
    if !profile.extra_tools.is_empty() { merged_tools.extend(profile.extra_tools.iter().cloned()); }
    if !merged_tools.is_empty() {
        if profile.strict_tools { merged_tools = merged_tools.iter().map(strictify_tool).collect(); }
        body.insert("tools".into(), Value::Array(merged_tools));
        if profile.supports_tool_choice { body.insert("tool_choice".into(), json!("auto")); }
    }
    if let Some(m) = max_tokens { if m > 0 { body.insert("max_tokens".into(), json!(m)); } }
    if let Some(temp) = temperature { body.insert("temperature".into(), json!(temp)); }
    let effort_off = effort.is_empty() || effort == "off" || effort == "none";
    if profile.supports_thinking_toggle {
        let thinking_on = reasoning && !profile.force_thinking_off && !effort_off;
        body.insert("thinking".into(), if thinking_on { json!({"type": "enabled"}) } else { json!({"type": "disabled"}) });
        if thinking_on && supports_effort && !effort_off { body.insert("reasoning_effort".into(), json!(effort)); }
    } else if reasoning && !profile.force_thinking_off && supports_effort && !effort_off {
        body.insert("reasoning_effort".into(), json!(effort));
    }
    Value::Object(body)
}
fn needs_beta_endpoint(body: &Value) -> bool {
    if body.get("tools").and_then(Value::as_array).map(|a| a.iter().any(|t| t.get("function").and_then(|f| f.get("strict")).and_then(Value::as_bool) == Some(true))).unwrap_or(false) { return true; }
    if body.get("messages").and_then(Value::as_array).map(|a| a.iter().any(|m| m.get("role").and_then(Value::as_str) == Some("assistant") && m.get("prefix").and_then(Value::as_bool) == Some(true))).unwrap_or(false) { return true; }
    false
}
/// Remove Gemini-only thought signature fields before sending a request to an
/// OpenAI-compatible endpoint, which may reject unknown message/tool fields.
pub fn strip_thought_signatures(mut body: Value) -> Value {
    if let Some(msgs) = body.get_mut("messages").and_then(Value::as_array_mut) {
        for msg in msgs {
            let Some(obj) = msg.as_object_mut() else { continue; };
            obj.remove("thought_signature");
            obj.remove("thoughtSignature");
            if let Some(calls) = obj.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for call in calls {
                    if let Some(co) = call.as_object_mut() { co.remove("thought_signature"); co.remove("thoughtSignature"); }
                }
            }
        }
    }
    body
}

pub fn build_prefix_continuation_body(base: &Value, partial_text: &str, partial_reasoning: Option<&str>, prefix: bool) -> Value {
    let mut body = base.clone();
    let Some(obj) = body.as_object_mut() else { return body; };
    let Some(messages) = obj.get_mut("messages").and_then(Value::as_array_mut) else { return body; };
    if prefix {
        let mut assistant = json!({"role": "assistant", "content": partial_text, "prefix": true});
        if let Some(r) = partial_reasoning { if !r.is_empty() { assistant["reasoning_content"] = json!(r); } }
        messages.push(assistant);
    } else {
        messages.push(json!({"role": "assistant", "content": partial_text}));
        messages.push(json!({"role": "user", "content": "Continue from where your previous response was cut off. Do not repeat content already written; resume directly."}));
    }
    body
}
pub fn prefix_hash(system: &str, tools: &[Value]) -> String {
    format!("{}{}", short_hash(system.as_bytes(), 12), short_hash(serde_json::to_string(tools).unwrap_or_default().as_bytes(), 12))
}
pub fn system_stable_prefix(system: &str) -> &str {
    for marker in ["\n## Environment", "\n## Role", "\n## Subagent protocol"] {
        if let Some(idx) = system.find(marker) { return &system[..idx]; }
    }
    system
}
pub fn stable_prefix_hash(system: &str, tools: &[Value]) -> String {
    format!("{}{}", short_hash(system_stable_prefix(system).as_bytes(), 12), short_hash(serde_json::to_string(tools).unwrap_or_default().as_bytes(), 12))
}

#[derive(Debug, Clone)]
pub enum StreamEvent {
    Reasoning(String),
    Text(String),
    ToolCallStart { index: usize, id: String, name: String },
}
#[derive(Debug, Clone)]
pub struct RetryEvent { pub attempt: usize, pub max_retries: usize, pub delay_ms: u64, pub error: ProviderError }
#[derive(Debug, Clone)]
pub struct CompletionResult { pub message: Message, pub finish_reason: Option<String>, pub usage: Option<Usage>, pub ttft_ms: Option<u64>, pub request_started_at: u64 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverAttempt { pub kind: String, pub code: Option<String>, pub status: Option<u16>, pub message: String }
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoverResult { pub kind: String, pub models: Vec<String>, pub attempts: Vec<DiscoverAttempt> }

pub async fn discover_provider(kind: &str, base_url: &str, api_key: &str, runtime: &ProviderRuntimeConfig) -> std::result::Result<DiscoverResult, ProviderError> {
    if api_key.is_empty() && !is_local_base_url(base_url) {
        return Err(ProviderError::new(format!("No API key configured for {base_url}. Add a key in onboarding or /provider.")).code("MISSING_API_KEY").status(401));
    }
    let candidates = if !kind.is_empty() && kind != "auto" { vec![kind.to_string()] } else { candidate_kinds_for_url(base_url) };
    let mut attempts = Vec::new();
    for cand in &candidates {
        let mut client = ChatClient::new(cand, base_url, api_key, "");
        client.max_retries = runtime.max_retries.min(1);
        client.base_delay_ms = runtime.base_delay_ms.min(200);
        client.max_delay_ms = runtime.max_delay_ms.min(1000);
        match client.list_models().await {
            Ok(models) => {
                let mut ids: Vec<String> = models.iter().filter_map(|m| m.get("id").and_then(Value::as_str).map(String::from)).collect();
                ids.sort(); ids.dedup();
                return Ok(DiscoverResult { kind: cand.clone(), models: ids, attempts });
            }
            Err(e) => {
                attempts.push(DiscoverAttempt { kind: cand.clone(), code: Some(e.code.clone()), status: e.status, message: e.message.clone() });
                if kind != "auto" { return Err(e); }
            }
        }
    }
    let summary = attempts.iter().map(|a| format!("{}: {}", a.kind, a.message)).collect::<Vec<_>>().join(" | ");
    let mut err = ProviderError::new(format!("Could not detect a provider protocol for {base_url}. Tried {}: {summary}", candidates.join(", "))).code("KIND_DETECTION_FAILED");
    let _ = &mut err;
    Err(err)
}

pub fn create_client_for_selection(sel: &Selection, api_key: &str, session_id: Option<&str>, runtime: &ProviderRuntimeConfig) -> ChatClient {
    let kind = if sel.provider_kind == "auto" || sel.provider_kind.is_empty() { infer_kind_from_url(&sel.base_url) } else { sel.provider_kind.clone() };
    let mut client = ChatClient::new(&kind, &sel.base_url, api_key, &sel.provider);
    client.with_runtime(runtime);
    if let Some(sid) = session_id { client = client.with_session(sid); }
    client
}

// ── summary cache ───────────────────────────────────────────────────────
pub fn make_summary_cache_key(model: &str, content: &str, prompt_version: &str, scope: &str) -> String {
    format!("sum_{}", short_hash(format!("{prompt_version}\0{scope}\0{model}\0{content}"), 40))
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SummaryCacheStats {
    #[serde(default)] pub hits: u64,
    #[serde(default)] pub misses: u64,
    #[serde(default)] pub stores: u64,
    #[serde(default)] pub evictions: u64,
    #[serde(default)] pub expired: u64,
    #[serde(default)] pub disk_hits: u64,
    #[serde(default)] pub size: usize,
    #[serde(default)] pub max_entries: usize,
}
#[derive(Debug, Clone)]
struct CacheEntry { value: Value, created_at: u64, disk: bool }
#[derive(Clone)]
pub struct SummaryCache {
    pub dir: Option<PathBuf>,
    pub max_entries: usize,
    pub ttl_ms: u64,
    pub enabled: bool,
    store: Arc<Mutex<BTreeMap<String, CacheEntry>>>,
    stats: Arc<Mutex<SummaryCacheStats>>,
}
impl SummaryCache {
    pub fn new(dir: Option<PathBuf>, max_entries: usize, ttl_days: u64, enabled: bool) -> Self {
        let max_entries = max_entries.max(4);
        let cache = Self { dir, max_entries, ttl_ms: ttl_days.max(1) * 86_400_000, enabled, store: Arc::new(Mutex::new(BTreeMap::new())), stats: Arc::new(Mutex::new(SummaryCacheStats { max_entries, ..Default::default() })) };
        if enabled { if let Some(d) = &cache.dir { let _ = fs::create_dir_all(d); cache.load(); } }
        cache
    }
    fn file(&self, key: &str) -> Option<PathBuf> { self.dir.as_ref().map(|d| d.join(format!("{key}.json"))) }
    fn load(&self) {
        let Some(dir) = &self.dir else { return; };
        let Ok(rd) = fs::read_dir(dir) else { return; };
        let mut entries = Vec::new();
        let now = now_ms() as u64;
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if !name.starts_with("sum_") || !name.ends_with(".json") { continue; }
            let Ok(raw) = fs::read_to_string(ent.path()) else { continue; };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else { continue; };
            let key = v.get("key").and_then(Value::as_str).unwrap_or("").to_string();
            let value = v.get("value").cloned().unwrap_or(Value::Null);
            if key.is_empty() || value.is_null() { continue; }
            let expires = v.get("expiresAt").and_then(Value::as_u64).unwrap_or(0);
            if expires > 0 && expires < now { let _ = fs::remove_file(ent.path()); continue; }
            entries.push((v.get("createdAt").and_then(Value::as_u64).unwrap_or(0), key, value));
        }
        entries.sort_by_key(|e| e.0);
        let keep: Vec<_> = entries.into_iter().rev().take(self.max_entries).collect();
        let mut store = self.store.lock().unwrap();
        for (created, key, value) in keep { store.insert(key, CacheEntry { value, created_at: created, disk: true }); }
        self.stats.lock().unwrap().size = store.len();
    }
    pub fn get(&self, key: &str) -> Option<Value> {
        if !self.enabled { return None; }
        let mut store = self.store.lock().unwrap();
        let Some(entry) = store.get(key).cloned() else { self.stats.lock().unwrap().misses += 1; return None; };
        let now = now_ms() as u64;
        if self.ttl_ms > 0 && entry.created_at > 0 && now.saturating_sub(entry.created_at) > self.ttl_ms {
            store.remove(key);
            if let Some(f) = self.file(key) { let _ = fs::remove_file(f); }
            let mut st = self.stats.lock().unwrap(); st.expired += 1; st.misses += 1; return None;
        }
        store.remove(key);
        let mut entry = entry;
        if entry.disk { entry.disk = false; self.stats.lock().unwrap().disk_hits += 1; }
        store.insert(key.to_string(), entry.clone());
        drop(store);
        self.stats.lock().unwrap().hits += 1;
        Some(entry.value)
    }
    pub fn set(&self, key: &str, value: Value) {
        if !self.enabled { return; }
        let now = now_ms() as u64;
        let mut entry = CacheEntry { value: value.clone(), created_at: now, disk: false };
        if let Some(file) = self.file(key) {
            let payload = json!({"key": key, "value": value, "createdAt": now, "expiresAt": if self.ttl_ms > 0 { now + self.ttl_ms } else { 0 }});
            if atomic_write(&file, payload.to_string().as_bytes(), 0o600).is_ok() { entry.disk = true; }
        }
        let mut store = self.store.lock().unwrap();
        store.remove(key);
        store.insert(key.to_string(), entry);
        self.stats.lock().unwrap().stores += 1;
        while store.len() > self.max_entries {
            let oldest = store.keys().next().cloned();
            if let Some(k) = oldest {
                store.remove(&k);
                self.stats.lock().unwrap().evictions += 1;
                if let Some(f) = self.file(&k) { let _ = fs::remove_file(f); }
            } else { break; }
        }
        self.stats.lock().unwrap().size = store.len();
    }
    pub fn has(&self, key: &str) -> bool { self.store.lock().unwrap().contains_key(key) }
    pub fn clear(&self, disk: bool) {
        self.store.lock().unwrap().clear();
        if disk { if let Some(dir) = &self.dir { if let Ok(rd) = fs::read_dir(dir) { for e in rd.flatten() { if e.path().extension().and_then(|s| s.to_str()) == Some("json") { let _ = fs::remove_file(e.path()); } } } } }
    }
    pub fn snapshot_stats(&self) -> SummaryCacheStats {
        let mut st = self.stats.lock().unwrap().clone();
        st.size = self.store.lock().unwrap().len();
        st.max_entries = self.max_entries;
        st
    }
    pub fn len(&self) -> usize { self.store.lock().unwrap().len() }
}
