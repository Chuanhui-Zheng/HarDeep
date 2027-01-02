use crate::core::*;
use crate::provider::*;
use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const OPENCODE_KEEP_RECENT_TOKENS: usize = 15_000;
pub const FOLD_SYSTEM_PROMPT: &str = "You are HarDeep's context compaction assistant. Maintain one concise checkpoint summary that lets another agent resume the work without losing critical state.\n\nUse this Markdown template (omit sections that are not applicable):\n\n## Objective\n- [one or two brief sentences describing what the user is trying to accomplish]\n\n## Requirements\n- [constraints, preferences, requirements and scope boundaries stated by the user, or \"(none)\"]\n\n## Decisions\n- [decisions already made and why, or \"(none)\"]\n\n## Work State\n### Completed\n- [goals that have been completed; otherwise \"(none)\"]\n\n### Active\n- [goals currently being worked on; otherwise \"(none)\"]\n\n### Blocked\n- [anything blocking progress, and why; otherwise \"(none)\"]\n\n## Next Move\n1. [ordered list of next actions, or \"(none)\"]\n\n## Relevant Files\n- `[file or directory path]`: [brief reason it matters] (at most 15, most important first)\n\n## Important Context\n- [facts the next agent cannot continue without, or \"(none)\"]\n\nRules:\n- Summarize only what the user and assistant said and did. Leave out setup instructions the assistant was given rather than told by the user (repository conventions, AGENTS.md, environment details); the next agent receives current versions of those separately.\n- Keep every section concise: terse single-line bullets, not prose paragraphs or nested lists. Prefer short references over detailed restatement; the next agent can recover details from the code or listed files.\n- Preserve exact file paths, symbols, commands, error strings, URLs and identifiers.\n- Preserve consequential workflow state, including whether changes are uncommitted, committed, pushed, under review, or merged.\n- Carry forward only user questions or requests that remain unanswered or require further action; newer history takes precedence over the existing checkpoint when it contradicts or resolves older facts.\n- Reconcile Work State and Next Move as work progresses.\n- Do not mention the summary process or that context was compacted.\n- Do not continue the task or call tools.\n- Return only the Markdown summary, with no preamble or commentary.\n- Respond in the same language as the conversation when practical, keeping code identifiers and paths verbatim.";

// ── tokens ──────────────────────────────────────────────────────────────
pub fn estimate_tokens_value(v: &Value) -> usize {
    match v {
        Value::String(s) => estimate_tokens(s),
        Value::Null => 0,
        other => estimate_tokens(&other.to_string()),
    }
}
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() { return 0; }
    let mut ascii = 0usize; let mut non_ascii = 0usize;
    for ch in text.chars() { if (ch as u32) < 128 { ascii += 1; } else { non_ascii += 1; } }
    (ascii as f64 * 0.3 + non_ascii as f64 * 0.62).ceil() as usize
}
pub fn estimate_message_tokens(m: &Message) -> usize {
    let mut tokens = 4usize;
    tokens += estimate_tokens_value(&m.content);
    if let Some(r) = &m.reasoning_content { tokens += estimate_tokens(r); }
    if let Some(calls) = &m.tool_calls {
        for call in calls {
            tokens += estimate_tokens(&call.function.name) + estimate_tokens(&call.function.arguments) + 6;
        }
    }
    if let Some(name) = &m.name { tokens += estimate_tokens(name) + 1; }
    tokens
}
pub fn estimate_messages_tokens(messages: &[Message]) -> usize { messages.iter().map(estimate_message_tokens).sum() }
pub fn estimate_tools_tokens(tools: &[Value]) -> usize {
    tools.iter().map(|t| {
        let f = t.get("function").unwrap_or(t);
        estimate_tokens(f.get("name").and_then(Value::as_str).unwrap_or(""))
            + estimate_tokens(f.get("description").and_then(Value::as_str).unwrap_or(""))
            + estimate_tokens_value(f.get("parameters").unwrap_or(&Value::Null)) + 8
    }).sum()
}
pub fn estimate_request_tokens(system: &str, messages: &[Message], tools: &[Value]) -> usize {
    (if system.is_empty() { 0 } else { estimate_tokens(system) + 4 }) + estimate_messages_tokens(messages) + estimate_tools_tokens(tools)
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct InputBudget { pub window: u64, pub reserve: u64, pub usable: u64 }
pub fn input_budget(context_window: u64, max_output: u64) -> InputBudget {
    let window = context_window.max(4096);
    let min_reserve = ((window as f64) * 0.04).ceil() as u64;
    let max_reserve = ((window as f64) * 0.2).ceil() as u64;
    let reserve = max_output.clamp(min_reserve, max_reserve);
    InputBudget { window, reserve, usable: (window - reserve).max(1024) }
}
pub fn output_request_tokens(max_output: u64) -> u64 { max_output.max(512) }
/// Clamp the per-request output budget so `prompt + max_tokens` stays inside
/// the model window with a small safety margin for estimator drift.
pub fn safe_max_tokens(window: u64, max_output: u64, input_tokens: usize) -> u64 {
    let window = window.max(2048);
    let margin = ((window as f64) * 0.01).ceil() as u64;
    let margin = margin.max(1024);
    let available = window.saturating_sub(input_tokens as u64).saturating_sub(margin);
    let cap = max_output.min(available);
    cap.max(64.min(max_output)).max(1)
}

// ── evidence store ──────────────────────────────────────────────────────
#[derive(Debug, Clone)]
pub struct EvidenceInfo { pub id: String, pub chars: usize, pub lines: usize, pub hash: String, pub tool: Option<String> }
#[derive(Debug, Clone)]
pub struct RecallResult {
    pub id: String, pub mode: String, pub query: Option<String>, pub matches: Option<usize>, pub total_lines: usize, pub total_chars: usize, pub truncated: bool, pub text: String,
}
#[derive(Clone, Default)]
pub struct EvidenceStore {
    dir: Option<PathBuf>,
    memory: Arc<Mutex<HashMap<String, (EvidenceInfo, String)>>>,
}
impl EvidenceStore {
    pub fn new(dir: Option<PathBuf>) -> Self {
        if let Some(d) = &dir { let _ = fs::create_dir_all(d); }
        Self { dir, memory: Arc::new(Mutex::new(HashMap::new())) }
    }
    pub fn id_for(content: &str) -> String { format!("ev_{}", &sha256_hex(content)[..16]) }
    fn valid(id: &str) -> bool {
        id.len() == 19 && id.starts_with("ev_") && id[3..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }
    pub fn file_for(&self, id: &str) -> Option<PathBuf> {
        if !Self::valid(id) { return None; }
        self.dir.as_ref().map(|d| d.join(format!("{id}.txt")))
    }
    pub fn put(&self, content: &str, tool: Option<&str>) -> EvidenceInfo {
        let id = Self::id_for(content);
        let mut mem = self.memory.lock().unwrap();
        if let Some((info, _)) = mem.get(&id) { return info.clone(); }
        let info = EvidenceInfo { id: id.clone(), chars: content.chars().count(), lines: if content.is_empty() { 0 } else { content.split('\n').count() }, hash: id[3..].to_string(), tool: tool.map(String::from) };
        mem.insert(id.clone(), (info.clone(), content.to_string()));
        if let Some(file) = self.file_for(&id) { let _ = fs::create_dir_all(file.parent().unwrap()); let _ = fs::write(file, content); }
        info
    }
    pub fn get(&self, id: &str) -> Option<String> {
        if !Self::valid(id) { return None; }
        if let Some(file) = self.file_for(id) { if let Ok(s) = fs::read_to_string(file) { return Some(s); } }
        self.memory.lock().unwrap().get(id).map(|(_, t)| t.clone())
    }
    pub fn has(&self, id: &str) -> bool {
        if !Self::valid(id) { return false; }
        if self.memory.lock().unwrap().contains_key(id) { return true; }
        self.file_for(id).map(|f| f.exists()).unwrap_or(false)
    }
    pub fn recall(&self, id: &str, query: &str, offset: usize, limit: usize, max_chars: usize) -> Option<RecallResult> {
        let text = self.get(id)?;
        let all_lines: Vec<&str> = text.split('\n').collect();
        let start = offset.max(1);
        let count = limit.max(1);
        let (selected, mode): (Vec<(usize, &str)>, String);
        if !query.is_empty() {
            let re = Regex::new(query).or_else(|_| Regex::new(&regex::escape(query))).ok()?;
            let mut hit_indexes = Vec::new();
            for (i, line) in all_lines.iter().enumerate() { if re.is_match(line) { hit_indexes.push(i); } }
            if hit_indexes.is_empty() {
                return Some(RecallResult { id: id.into(), mode: "search".into(), query: Some(query.into()), matches: Some(0), total_lines: all_lines.len(), total_chars: text.chars().count(), truncated: false, text: format!("No lines matched /{query}/ in {id} ({} lines).", all_lines.len()) });
            }
            let mut include = BTreeSet::new();
            for hit in hit_indexes.iter().take(40) {
                let from = hit.saturating_sub(2);
                let to = (*hit + 2).min(all_lines.len() - 1);
                for j in from..=to { include.insert(j); }
            }
            selected = include.into_iter().map(|i| (i + 1, all_lines[i])).collect();
            mode = "search".into();
        } else {
            let end = (start - 1 + count).min(all_lines.len());
            selected = if start - 1 < all_lines.len() { (start - 1..end).map(|i| (i + 1, all_lines[i])).collect() } else { vec![] };
            mode = "page".into();
        }
        let mut out = Vec::new(); let mut used = 0usize; let mut truncated = false;
        for (n, line) in &selected {
            let rendered = format!("{:>4} │ {}", n, truncate_end(line, 600, "…"));
            let rlen = rendered.chars().count();
            if used + rlen + 1 > max_chars { truncated = true; break; }
            out.push(rendered); used += rlen + 1;
        }
        Some(RecallResult { id: id.into(), mode, query: if query.is_empty() { None } else { Some(query.into()) }, matches: None, total_lines: all_lines.len(), total_chars: text.chars().count(), truncated, text: out.join("\n") })
    }
}

pub fn describe_exit(content: &str) -> &'static str {
    let t = content.trim();
    if t.starts_with("Error:") || t.starts_with("Tool error:") || t.starts_with("Permission denied") { return "error"; }
    let re = Regex::new(r"(?i)(?:exit code|exit status)[:=\s]+(-?\d+)").unwrap();
    if let Some(c) = re.captures(content) {
        if let Ok(n) = c[1].parse::<i32>() { return if n == 0 { "ok" } else { "error" }; }
    }
    if content.lines().any(|l| { let l = l.trim_start(); l.starts_with("FAIL") || l.starts_with("Traceback (most recent call last)") || l.starts_with("panic:") || l.starts_with("fatal:") }) { return "error"; }
    "ok"
}
pub fn extract_key_lines(content: &str, max_lines: usize, max_chars: usize) -> String {
    let lines: Vec<&str> = content.split('\n').map(|l| l.trim_end()).collect();
    let non_empty: Vec<(usize, &str)> = lines.iter().enumerate().filter(|(_, l)| !l.trim().is_empty()).map(|(i, l)| (i + 1, *l)).collect();
    if non_empty.is_empty() { return String::new(); }
    if non_empty.len() <= max_lines {
        let text = non_empty.iter().map(|(n, l)| format!("{}│ {}", n, l)).collect::<Vec<_>>().join("\n");
        return truncate_end(&text, max_chars, "…");
    }
    let key_re = Regex::new(r"(?i)(error|fail(?:ed|ure)?|exception|traceback|assert|expected|received|panic|fatal|denied|not found|no such file|cannot|unable|timed? ?out|warning|\bwarn\b|passed|exit code|✗|✘|×)").unwrap();
    let mut picked: Vec<(usize, &str)> = Vec::new();
    let mut seen = BTreeSet::new();
    for item in non_empty.iter().take(3) { if seen.insert(item.0) { picked.push(*item); } }
    for item in non_empty.iter().rev().take(3) { if seen.insert(item.0) { picked.push(*item); } }
    let mut scored: Vec<(usize, &str, f64)> = non_empty.iter().enumerate().filter(|(_, (_, l))| key_re.is_match(l)).map(|(idx, (n, l))| {
        let score = 10.0 + if l.chars().count() < 220 { 1.0 } else { 0.0 } + (idx as f64 / non_empty.len() as f64);
        (*n, *l, score)
    }).collect();
    scored.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for (n, l, _) in scored { if picked.len() >= max_lines.saturating_sub(2) { break; } if seen.insert(n) { picked.push((n, l)); } }
    picked.sort_by_key(|(n, _)| *n);
    picked.truncate(max_lines);
    let mut out = Vec::new(); let mut used = 0usize; let mut prev: Option<usize> = None;
    for (n, line) in picked {
        let prefix = if prev.map(|p| n > p + 1).unwrap_or(false) { "  …\n" } else { "" };
        let rendered = format!("{}{}│ {}", prefix, format!("{:>4}", n), truncate_end(line, 360, "…"));
        let rlen = rendered.chars().count();
        if used + rlen + 1 > max_chars { break; }
        out.push(rendered); used += rlen + 1; prev = Some(n);
    }
    out.join("\n")
}
pub fn render_capsule(id: &str, content: &str, tool_name: &str, chars: usize, lines: usize) -> String {
    let status = describe_exit(content);
    let key = extract_key_lines(content, 14, 1200);
    format!("[evidence capsule {id}] tool={tool_name} status={status} chars={chars} lines={lines}\nkey lines (line│ text):\n{}\nfull output: {id} — call evidence_recall({{id:\"{id}\", query?: \"regex\", offset?: line, limit?: lines}}) to retrieve it.", if key.is_empty() { "(no notable lines)" } else { &key })
}
pub fn render_duplicate_notice(id: &str, first_index: usize, tool_name: &str, chars: usize, lines: usize) -> String {
    format!("[duplicate tool output → see message #{}] tool={tool_name} chars={chars} lines={lines} content_id={id}. Identical evidence was already present; call evidence_recall({{id:\"{id}\"}}) if it is needed again.", first_index + 1)
}

// ── summary helpers ─────────────────────────────────────────────────────
fn safe_args(args: &str) -> String {
    let compact = args.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() > 420 { format!("{}…", compact.chars().take(417).collect::<String>()) } else { compact }
}
const SUMMARY_TOOL_RESULT_MAX_CHARS: usize = 2000;
const SUMMARY_MESSAGE_MAX_CHARS: usize = 12_000;

fn summary_truncate_middle(text: &str, max_chars: usize) -> (String, bool) {
    let count = text.chars().count();
    if count <= max_chars { return (text.to_string(), false); }
    if max_chars == 0 { return (String::new(), true); }
    let marker = "\n… [truncated] …\n";
    if max_chars <= marker.chars().count() + 8 {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        return (out, true);
    }
    let keep = max_chars - marker.chars().count();
    let head = (keep as f64 * 0.62).ceil() as usize;
    let tail = keep.saturating_sub(head);
    let h: String = text.chars().take(head).collect();
    let t: String = text.chars().skip(count - tail).collect();
    (format!("{h}{marker}{t}"), true)
}

/// Serialize a fold range for the summary model. Every message keeps a
/// representation: when the input exceeds `max_chars`, message bodies are
/// shortened in place (tool results are capped at 2,000 characters, matching
/// Pi's persistence boundary) instead of omitting a suffix. No message that is
/// removed from live context is ever left out of the summary request.
pub fn serialize_for_fold(messages: &[Message], max_chars: usize) -> (String, bool) {
    if messages.is_empty() { return (String::new(), false); }
    struct Row { header: String, body: String, tool: bool }
    let mut rows = Vec::with_capacity(messages.len());
    for (i, m) in messages.iter().enumerate() {
        let (header, body) = match m.role.as_str() {
            "user" => (format!("[{i}] USER:"), content_to_text(&m.content)),
            "assistant" => {
                let mut parts: Vec<String> = Vec::new();
                if !m.content.is_null() && !m.text().is_empty() { parts.push(m.text()); }
                if let Some(calls) = &m.tool_calls {
                    if !calls.is_empty() {
                        let labels = calls.iter().map(|c| format!("{}({})", c.function.name, safe_args(&c.function.arguments))).collect::<Vec<_>>().join(" | ");
                        parts.push(format!("TOOL CALLS: {labels}"));
                    }
                }
                if parts.is_empty() {
                    if let Some(r) = &m.reasoning_content {
                        if !r.trim().is_empty() { parts.push(format!("(reasoning only) {r}")); }
                    }
                }
                (format!("[{i}] ASSISTANT:"), parts.join("\n"))
            }
            "tool" => (format!("[{i}] TOOL RESULT {}{}:", m.name.clone().unwrap_or_default(), m.tool_call_id.as_ref().map(|id| format!(" ({id})")).unwrap_or_default()), m.text()),
            other => (format!("[{i}] {}:", other.to_uppercase()), m.text()),
        };
        rows.push(Row { header, body, tool: m.role == "tool" });
    }
    let separators = 2 * rows.len().saturating_sub(1);
    let overhead: usize = rows.iter().map(|r| r.header.chars().count() + if r.body.is_empty() { 0 } else { 1 }).sum::<usize>() + separators;
    let per_body = max_chars.saturating_sub(overhead) / rows.len();
    let mut sections = Vec::with_capacity(rows.len());
    let mut truncated = false;
    for row in rows {
        let cap = if row.tool { per_body.min(SUMMARY_TOOL_RESULT_MAX_CHARS) } else { per_body.min(SUMMARY_MESSAGE_MAX_CHARS) };
        let (body, cut) = summary_truncate_middle(&row.body, cap);
        if cut { truncated = true; }
        if body.is_empty() { sections.push(row.header); } else { sections.push(format!("{}\n{}", row.header, body)); }
    }
    (sections.join("\n\n"), truncated)
}
pub fn build_fold_prompt(messages: &[Message], max_chars: usize) -> (String, String, bool) {
    build_fold_update_prompt(messages, None, max_chars)
}
pub fn build_fold_update_prompt(messages: &[Message], previous: Option<&str>, max_chars: usize) -> (String, String, bool) {
    let (text, truncated) = serialize_for_fold(messages, max_chars);
    let budget_note = if truncated { "\nLong message or tool-output bodies were truncated in place for budget; every message is still represented. Summarize what is present." } else { "" };
    let user = match previous {
        Some(prev) if !prev.trim().is_empty() => format!(
            "Update the existing checkpoint with the new transcript segment. Newer history always takes precedence over the existing checkpoint: preserve older facts unless the new history clearly contradicts, supersedes, resolves or makes them stale, and reconcile Work State and Next Move. Return only the updated Markdown summary.{budget_note}\n\n<existing_checkpoint>\n{prev}\n</existing_checkpoint>\n\n<new_transcript>\n{text}\n</new_transcript>"
        ),
        _ => format!(
            "Summarize the following transcript segment into one structured checkpoint that another agent can use to resume the work. Return only the Markdown summary.{budget_note}\n\n<transcript>\n{text}\n</transcript>"
        ),
    };
    (FOLD_SYSTEM_PROMPT.into(), user, truncated)
}
pub fn extractive_fold(messages: &[Message], max_chars: usize) -> String {
    let path_re = Regex::new(r#"(?:^|[\s"'`(])((?:\.?\.?\/)?(?:[\w.-]+\/)*[\w.-]+\.(?:js|mjs|cjs|ts|tsx|jsx|json|md|py|rs|go|java|rb|sh|yml|yaml|toml|css|html|sql|txt))(?:[\s"'`),:;]|$)"#).unwrap();
    let mut objective = Vec::new(); let mut actions = Vec::new(); let mut evidence = Vec::new(); let mut paths = BTreeSet::new();
    for m in messages {
        match m.role.as_str() {
            "user" => { let text: String = m.text().split_whitespace().collect::<Vec<_>>().join(" "); let text: String = truncate_end(&text, 260, "…"); if !text.is_empty() { objective.push(text); } }
            "assistant" => {
                if let Some(calls) = &m.tool_calls {
                    for call in calls {
                        let args: Value = serde_json::from_str(&call.function.arguments).unwrap_or_else(|_| json!({}));
                        let target = args.get("path").or_else(|| args.get("file")).or_else(|| args.get("pattern")).or_else(|| args.get("command")).or_else(|| args.get("url")).and_then(Value::as_str).unwrap_or("");
                        actions.push(format!("{}({})", call.function.name, truncate_end(target, 120, "…")));
                        for cap in path_re.captures_iter(target) { if let Some(p) = cap.get(1) { paths.insert(p.as_str().to_string()); } }
                    }
                }
                if calls_empty(&m) {
                    let text: String = truncate_end(&m.text().split_whitespace().collect::<Vec<_>>().join(" "), 260, "…");
                    if !text.is_empty() { evidence.push(text); }
                }
            }
            "tool" => {
                let text = m.text();
                for cap in path_re.captures_iter(&text) { if let Some(p) = cap.get(1) { paths.insert(p.as_str().to_string()); } }
                let re = Regex::new(r"(?i)error|fail|exception|assert|exit code|passed|denied|not found").unwrap();
                for line in text.split('\n').filter(|l| re.is_match(l)).take(3) {
                    let line = truncate_end(&line.split_whitespace().collect::<Vec<_>>().join(" "), 200, "…");
                    evidence.push(format!("{}: {line}", m.name.clone().unwrap_or_else(|| "tool".into())));
                }
            }
            _ => {}
        }
    }
    let compact = |items: &[String], limit: usize| -> String {
        let mut seen = BTreeSet::new();
        let mut uniq = Vec::new();
        for i in items { if seen.insert(i.clone()) { uniq.push(i.clone()); } }
        uniq.iter().rev().take(limit).cloned().collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("; ")
    };
    let mut sections = Vec::new();
    if !objective.is_empty() { sections.push(format!("Objective: {}", compact(&objective, 3))); }
    if !actions.is_empty() { sections.push(format!("Actions: {}", compact(&actions, 12))); }
    if !evidence.is_empty() { sections.push(format!("Evidence: {}", compact(&evidence, 8))); }
    if !paths.is_empty() { sections.push(format!("Files: {}", paths.iter().rev().take(14).cloned().collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(", "))); }
    if sections.is_empty() { sections.push(format!("Messages folded: {}", messages.iter().map(|m| m.role.clone()).collect::<Vec<_>>().join(", "))); }
    let text = format!("[local extractive fold — summary model unavailable, details may be missing]\n{}", sections.join("\n"));
    truncate_end(&text, max_chars, "…")
}
fn calls_empty(m: &Message) -> bool { m.tool_calls.as_ref().map(|c| c.is_empty()).unwrap_or(true) }
pub fn normalize_summary(text: &str, max_chars: usize) -> String {
    let mut clean = text.trim().to_string();
    let re = Regex::new(r"(?is)^```(?:markdown|md)?\s*\n(.*?)\n```$").unwrap();
    if let Some(c) = re.captures(&clean) { clean = c[1].trim().to_string(); }
    truncate_end(&clean, max_chars, "…")
}

// ── engine ──────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fold {
    pub id: String,
    #[serde(default = "d_fold_kind")] pub kind: String,
    pub from: usize,
    pub to: usize,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub covers: Option<Vec<String>>,
    #[serde(default, rename = "cacheHit")] pub cache_hit: bool,
    #[serde(default)] pub mode: String,
    #[serde(default, rename = "createdAt")] pub created_at: String,
    #[serde(default, rename = "sourceMessages")] pub source_messages: usize,
    #[serde(default, rename = "sourceChars")] pub source_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub reason: Option<String>,
}
fn d_fold_kind() -> String { "fold".into() }
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Cumulative {
    #[serde(default)] pub requests: u64,
    #[serde(default, rename = "rawTokens")] pub raw_tokens: u64,
    #[serde(default, rename = "usedTokens")] pub used_tokens: u64,
    #[serde(default, rename = "savedTokens")] pub saved_tokens: u64,
    #[serde(default, rename = "foldedMessages")] pub folded_messages: usize,
    #[serde(default)] pub capsules: u64,
    #[serde(default)] pub deduped: u64,
    #[serde(default, rename = "reasoningMessagesDropped")] pub reasoning_messages_dropped: u64,
    #[serde(default)] pub compactions: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextState {
    #[serde(default = "d_state_version")] pub version: u32,
    #[serde(default)] pub folds: Vec<Fold>,
    #[serde(default, rename = "foldEnd")] pub fold_end: usize,
    #[serde(default, rename = "compactionCount")] pub compaction_count: usize,
    #[serde(default, rename = "consolidationCount")] pub consolidation_count: usize,
    #[serde(default, rename = "summaryCalls")] pub summary_calls: usize,
    #[serde(default, rename = "summaryCacheHits")] pub summary_cache_hits: usize,
    #[serde(default, rename = "extractiveFolds")] pub extractive_folds: usize,
    #[serde(default, rename = "lastCompactionAt")] pub last_compaction_at: Option<String>,
    #[serde(default)] pub cumulative: Cumulative,
    #[serde(default, rename = "lastLedger")] pub last_ledger: Option<Value>,
    /// Rolling scale applied to estimate_request_tokens, learned from real
    /// `usage.prompt_tokens / estimate` ratios (1.0 = raw heuristic).
    #[serde(default = "d_token_scale")] pub token_scale: f64,
    #[serde(default, rename = "tokenScaleSamples")] pub token_scale_samples: u64,
}
fn d_state_version() -> u32 { 1 }
fn d_token_scale() -> f64 { 1.0 }

pub const TOKEN_SCALE_MIN: f64 = 0.5;
pub const TOKEN_SCALE_MAX: f64 = 2.0;
pub const TOKEN_SCALE_ALPHA: f64 = 0.35;
impl Default for ContextState {
    fn default() -> Self {
        Self { version: 1, folds: vec![], fold_end: 0, compaction_count: 0, consolidation_count: 0, summary_calls: 0, summary_cache_hits: 0, extractive_folds: 0, last_compaction_at: None, cumulative: Cumulative::default(), last_ledger: None, token_scale: 1.0, token_scale_samples: 0 }
    }
}
pub fn render_fold_message(fold: &Fold) -> String {
    let kind = if fold.kind == "meta" { "meta chronicle" } else { "chronicle" };
    format!("[{kind} {} · raw messages {}-{} · preserved context]\n{}", fold.id, fold.from + 1, fold.to, fold.summary)
}
fn fold_message(fold: &Fold) -> Message { Message::user(&render_fold_message(fold)) }
fn fold_tokens(folds: &[Fold]) -> usize { folds.iter().map(|f| estimate_message_tokens(&fold_message(f))).sum() }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LedgerThresholds { pub compact_at: f64, pub critical_at: f64, pub target: f64, pub defer_growth: f64, pub cache_aware: bool }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LedgerCounts { pub raw_messages: usize, pub outbound_messages: usize, pub folded_messages: usize, pub folds: usize, pub capsules: usize, pub deduped: usize, pub reasoning_messages_dropped: usize }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LedgerSavings { pub capsules: usize, pub deduped: usize, pub reasoning_dropped: usize, pub folded: usize }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FoldInfo { pub id: String, pub kind: String, pub from: usize, pub to: usize, pub cache_hit: bool, pub mode: String, pub tokens: usize }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SummaryWork { pub calls: usize, pub cache_hits: usize, pub extractive: usize, pub compactions: usize, pub consolidations: usize }
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Ledger {
    pub window: u64,
    pub usable: u64,
    pub reserve: u64,
    pub system_tokens: usize,
    pub tool_tokens: usize,
    pub fold_tokens: usize,
    pub tail_tokens: usize,
    pub raw_tail_tokens: usize,
    pub raw_fold_tokens: usize,
    pub used_tokens: usize,
    pub raw_used_tokens: usize,
    pub raw_tokens: usize,
    pub saved_tokens: usize,
    pub ratio: f64,
    pub raw_ratio: f64,
    pub remaining_tokens: usize,
    pub watermark: String,
    pub thresholds: LedgerThresholds,
    pub counts: LedgerCounts,
    pub savings: LedgerSavings,
    pub raw_message_tokens: usize,
    pub folds: Vec<FoldInfo>,
    #[serde(default)] pub compacted: bool,
    #[serde(default)] pub deferred: bool,
    #[serde(default, rename = "deferReason")] pub defer_reason: Option<String>,
    #[serde(default, rename = "cacheHitRate")] pub cache_hit_rate: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub summary: Option<SummaryWork>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub fold_breakeven_hit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub last_request_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub last_cache_saved_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pricing_period: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub prefix_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub stable_prefix_hash: Option<String>,
    #[serde(default)] pub outbound_reasoning_tokens: usize,
    #[serde(default)] pub reasoning_ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub request_max_tokens: Option<u64>,
    /// Rolling calibration factor applied to the raw token heuristic (present once a
    /// real `usage.prompt_tokens` sample has been observed).
    #[serde(default, skip_serializing_if = "Option::is_none")] pub token_scale: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub token_scale_samples: Option<u64>,
}
#[derive(Debug, Clone)]
pub struct Assembled { pub messages: Vec<Message>, pub ledger: Ledger }

#[derive(Debug, Clone)]
pub struct LastUsageInfo { pub input_tokens: u64, pub cache_hit_rate: f64 }

#[async_trait]
pub trait Summarizer: Send + Sync {
    async fn summarize(&self, system: &str, user: &str, max_tokens: usize, scope: &str, model: &str) -> std::result::Result<String, String>;
}

#[derive(Clone)]
pub struct ContextEngine {
    pub info: ModelInfo,
    pub opts: ContextConfig,
    pub summary_cache: Option<SummaryCache>,
    pub summarizer: Option<Arc<dyn Summarizer>>,
    pub evidence: EvidenceStore,
    pub state: ContextState,
    pub summary_model: String,
    pub budget: InputBudget,
}
#[derive(Clone)]
struct TailEntry { raw_index: usize, raw_content: String, message: Message, tokens: usize }
#[derive(Default)]
struct TransformCounters { capsules: usize, deduped: usize, reasoning_messages_dropped: usize, reasoning_tokens_dropped: usize, capsule_saved_tokens: usize, dedupe_saved_tokens: usize }
struct TransformResult { entries: Vec<TailEntry>, counters: TransformCounters }

impl ContextEngine {
    pub fn new(info: ModelInfo, cfg: ContextConfig, summary_cache: Option<SummaryCache>, summarizer: Option<Arc<dyn Summarizer>>, evidence: EvidenceStore, state: Option<ContextState>) -> Self {
        let budget = input_budget(info.context_window, info.max_output);
        let summary_model = info.id.clone();
        let mut st = state.unwrap_or_default();
        st.folds.retain(|f| !f.summary.is_empty());
        Self { info, opts: cfg, summary_cache, summarizer, evidence, state: st, summary_model, budget }
    }
    pub fn snapshot_state(&self) -> ContextState { self.state.clone() }
    /// Recalibrate the token estimate from a real `usage.prompt_tokens` reading.
    /// `estimated_tokens` is the (already scaled) estimate that was sent with the
    /// request. The first sample is adopted directly; later samples are smoothed with
    /// an EMA so a single gateway quirk cannot swing the fold thresholds.
    pub fn observe_prompt_tokens(&mut self, actual_prompt_tokens: u64, estimated_tokens: usize) -> bool {
        if actual_prompt_tokens == 0 || estimated_tokens < 128 { return false; }
        let current = self.state.token_scale.clamp(TOKEN_SCALE_MIN, TOKEN_SCALE_MAX);
        let residual = actual_prompt_tokens as f64 / estimated_tokens as f64;
        if !residual.is_finite() || !(0.25..=4.0).contains(&residual) { return false; }
        let observed = (current * residual).clamp(TOKEN_SCALE_MIN, TOKEN_SCALE_MAX);
        let next = if self.state.token_scale_samples == 0 { observed } else { current * (1.0 - TOKEN_SCALE_ALPHA) + observed * TOKEN_SCALE_ALPHA };
        self.state.token_scale = next.clamp(TOKEN_SCALE_MIN, TOKEN_SCALE_MAX);
        self.state.token_scale_samples = self.state.token_scale_samples.saturating_add(1);
        true
    }
    pub fn reset_state(&mut self, keep_cumulative: bool) { let cum = if keep_cumulative { self.state.cumulative.clone() } else { Cumulative::default() }; self.state = ContextState { cumulative: cum, ..Default::default() }; }

    fn transform_tail(&self, messages: &[Message], start: usize, has_tools: bool) -> TransformResult {
        let mut entries = Vec::new();
        let mut counters = TransformCounters::default();
        let mut seen: HashMap<String, usize> = HashMap::new();
        let last_user_index: Option<usize> = messages.iter().enumerate().rev().find(|(_, m)| m.role == "user").map(|(i, _)| i);
        let capsule_chars = self.opts.capsule_chars.max(800);
        let dup_chars = self.opts.duplicate_chars.max(40);
        for i in start..messages.len() {
            let original = &messages[i];
            let mut out = Message { role: original.role.clone(), content: if original.content.is_null() { json!("") } else { original.content.clone() }, reasoning_content: None, tool_calls: None, tool_call_id: None, name: None, thought_signature: None };
            if original.role == "assistant" {
                out.reasoning_content = original.reasoning_content.clone();
                out.tool_calls = original.tool_calls.clone();
                out.thought_signature = original.thought_signature.clone();
            }
            if original.role == "tool" {
                out.tool_call_id = original.tool_call_id.clone();
                out.name = original.name.clone();
            }
            let drop_reasoning = if out.role == "assistant" && out.reasoning_content.is_some() {
                match self.info.reasoning_echo.as_str() {
                    "always" => false,
                    "never" => true,
                    "tool-request" => !has_tools,
                    _ => last_user_index.map(|lu| i < lu).unwrap_or(false),
                }
            } else { false };
            if drop_reasoning {
                let r = out.reasoning_content.take().unwrap();
                counters.reasoning_messages_dropped += 1;
                counters.reasoning_tokens_dropped += estimate_tokens(&r) + 4;
            }
            if out.role == "tool" {
                let content = out.text();
                let chars = content.chars().count();
                let lines = if chars == 0 { 0 } else { content.split('\n').count() };
                let tool_name = out.name.clone().unwrap_or_else(|| "tool".into());
                let mut handled = false;
                if chars >= dup_chars {
                    let digest = sha256_hex(&content);
                    if let Some(previous) = seen.get(&digest) {
                        let id = EvidenceStore::id_for(&content);
                        self.evidence.put(&content, Some(&tool_name));
                        let notice = render_duplicate_notice(&id, *previous, &tool_name, chars, lines);
                        let before = estimate_message_tokens(&out);
                        out.content = json!(notice);
                        let after = estimate_message_tokens(&out);
                        counters.deduped += 1;
                        counters.dedupe_saved_tokens += before.saturating_sub(after);
                        handled = true;
                    } else {
                        seen.insert(digest, i);
                    }
                }
                if !handled && chars > capsule_chars {
                    let id = EvidenceStore::id_for(&content);
                    self.evidence.put(&content, Some(&tool_name));
                    let capsule = render_capsule(&id, &content, &tool_name, chars, lines);
                    let before = estimate_message_tokens(&out);
                    out.content = json!(capsule);
                    let after = estimate_message_tokens(&out);
                    counters.capsules += 1;
                    counters.capsule_saved_tokens += before.saturating_sub(after);
                    entries.push(TailEntry { raw_index: i, raw_content: content, message: out.clone(), tokens: after });
                    continue;
                }
            }
            if matches!(out.role.as_str(), "user" | "assistant") {
                if let Some(text) = out.content.as_str() {
                    let chars = text.chars().count();
                    let cap = self.oversized_message_cap_chars();
                    if chars > cap {
                        let id = EvidenceStore::id_for(text);
                        self.evidence.put(text, Some(&format!("{}_message", out.role)));
                        let keep_chars = cap.saturating_sub(160) / 2;
                        let prefix: String = text.chars().take(keep_chars).collect();
                        let suffix: String = text.chars().skip(chars.saturating_sub(keep_chars)).collect();
                        let before = estimate_message_tokens(&out);
                        out.content = json!(format!("[message truncated from {chars} chars; full text stored as {id}]\n{prefix}\n... [middle omitted] ...\n{suffix}\n[full text: call evidence_recall({{\"id\":\"{id}\"}})]"));
                        let after = estimate_message_tokens(&out);
                        counters.capsules += 1;
                        counters.capsule_saved_tokens += before.saturating_sub(after);
                    }
                }
            }
            let tokens = estimate_message_tokens(&out);
            entries.push(TailEntry { raw_index: i, raw_content: original.text(), message: out, tokens });
        }
        TransformResult { entries, counters }
    }

    pub fn build_provider_messages(&mut self, system: &str, messages: &[Message], tools: &[Value]) -> Assembled {
        let repaired = crate::provider::repair_tool_history(messages);
        let messages: &[Message] = &repaired;
        if self.state.fold_end > messages.len() {
            self.state.folds.clear();
            self.state.fold_end = 0;
        }
        let fold_end = self.state.fold_end;
        self.state.folds.retain(|f| f.to <= fold_end);
        let fold_msgs: Vec<Message> = self.state.folds.iter().map(fold_message).collect();
        let start = self.state.fold_end;
        let transform = self.transform_tail(messages, start, !tools.is_empty());
        let outbound_tail: Vec<Message> = transform.entries.iter().map(|e| e.message.clone()).collect();
        let mut outbound = fold_msgs.clone();
        outbound.extend(outbound_tail.clone());
        let outbound_reasoning_tokens: usize = outbound.iter().filter_map(|m| m.reasoning_content.as_deref()).map(|r| estimate_tokens(r) + 4).sum();
        let mut wire = Vec::new();
        if !system.is_empty() { wire.push(Message::system(system)); }
        wire.extend(outbound);
        // Apply the rolling calibration factor so ratio thresholds, fold budgets and
        // max_tokens headroom follow the provider's real tokenizer, not just the heuristic.
        let scale = self.state.token_scale.clamp(TOKEN_SCALE_MIN, TOKEN_SCALE_MAX);
        let scaled = |n: usize| -> usize { if (scale - 1.0).abs() < 1e-9 { n } else { ((n as f64) * scale).round() as usize } };
        let system_tokens = scaled(if system.is_empty() { 0 } else { estimate_tokens(system) + 4 });
        let tool_tokens = scaled(estimate_tools_tokens(tools));
        let ft = scaled(fold_tokens(&self.state.folds));
        let tail_tokens = scaled(estimate_messages_tokens(&outbound_tail));
        let raw_tail_tokens = scaled(estimate_messages_tokens(&messages[start.min(messages.len())..]));
        let used_tokens = system_tokens + tool_tokens + ft + tail_tokens;
        let raw_messages_tokens = scaled(estimate_messages_tokens(messages));
        let raw_used_tokens = system_tokens + tool_tokens + raw_messages_tokens;
        let usable = self.budget.usable as usize;
        let ratio = used_tokens as f64 / usable as f64;
        let (compact_at, critical_at) = (self.effective_compact_ratio(), self.opts.critical_at);
        let watermark = if ratio >= critical_at { "critical" } else if ratio >= compact_at { "compact" } else if ratio >= compact_at * 0.82 { "warm" } else { "ok" };
        let ledger = Ledger {
            window: self.budget.window, usable: self.budget.usable, reserve: self.budget.reserve,
            system_tokens, tool_tokens, fold_tokens: ft, tail_tokens, raw_tail_tokens, raw_fold_tokens: 0,
            used_tokens, raw_used_tokens, raw_tokens: raw_used_tokens, saved_tokens: raw_used_tokens.saturating_sub(used_tokens),
            ratio, raw_ratio: raw_used_tokens as f64 / usable as f64, remaining_tokens: usable.saturating_sub(used_tokens),
            watermark: watermark.into(),
            thresholds: LedgerThresholds { compact_at, critical_at, target: self.opts.target, defer_growth: self.opts.defer_growth, cache_aware: self.opts.cache_aware },
            counts: LedgerCounts { raw_messages: messages.len(), outbound_messages: wire.len(), folded_messages: self.state.fold_end, folds: self.state.folds.len(), capsules: transform.counters.capsules, deduped: transform.counters.deduped, reasoning_messages_dropped: transform.counters.reasoning_messages_dropped },
            savings: LedgerSavings { capsules: transform.counters.capsule_saved_tokens, deduped: transform.counters.dedupe_saved_tokens, reasoning_dropped: transform.counters.reasoning_tokens_dropped, folded: raw_tail_tokens.saturating_sub(ft + tail_tokens) },
            raw_message_tokens: raw_messages_tokens,
            folds: self.state.folds.iter().map(|f| FoldInfo { id: f.id.clone(), kind: f.kind.clone(), from: f.from, to: f.to, cache_hit: f.cache_hit, mode: f.mode.clone(), tokens: estimate_message_tokens(&fold_message(f)) }).collect(),
            compacted: false, deferred: false, defer_reason: None, cache_hit_rate: None, summary: None,
            fold_breakeven_hit: None, last_request_cost_usd: None, last_cache_saved_usd: None, pricing_period: None,
            prefix_hash: None, stable_prefix_hash: None, outbound_reasoning_tokens,
            reasoning_ratio: if used_tokens > 0 { outbound_reasoning_tokens as f64 / used_tokens as f64 } else { 0.0 },
            request_max_tokens: None,
            token_scale: if self.state.token_scale_samples > 0 { Some(scale) } else { None },
            token_scale_samples: if self.state.token_scale_samples > 0 { Some(self.state.token_scale_samples) } else { None },
        };
        Assembled { messages: wire, ledger }
    }

    fn max_summary_input_chars(&self) -> usize {
        let from_budget = ((self.budget.usable as f64) * 0.32 * 3.1).floor() as usize;
        (self.opts.fold_max_chars.min(from_budget)).max(3000)
    }
    /// OpenCode harness keep budget: the most recent 15,000 tokens stay
    /// verbatim beside the rolling checkpoint (compaction.keep.tokens).
    fn recent_tail_budget(&self) -> usize { OPENCODE_KEEP_RECENT_TOKENS }
    /// No single user/assistant message may consume more than a quarter of the
    /// usable prompt budget; larger pastes are head/tail capped and the full text
    /// stays addressable through `evidence_recall`.
    fn oversized_message_cap_chars(&self) -> usize {
        let usable = self.budget.usable.max(1) as f64;
        ((usable * 0.25 * 3.0).floor() as usize).clamp(3000, 400_000)
    }
    /// Auto-compaction ratio. With compactAtTokens (default 800k) the prompt
    /// triggers when input reaches that token count, capped to 80% of the model
    /// window so smaller windows still compact before overflow. Setting
    /// compactAtTokens to 0 keeps the legacy compactAt ratio behavior.
    fn effective_compact_ratio(&self) -> f64 {
        if self.opts.compact_at_tokens == 0 { return self.opts.compact_at.clamp(0.001, 1.0); }
        let usable = self.budget.usable.max(1) as f64;
        let cap = (self.budget.window.max(1) as f64 * 0.8).floor() as u64;
        let tokens = self.opts.compact_at_tokens.min(cap).min(self.budget.usable) as f64;
        (tokens / usable).clamp(0.001, 1.0)
    }
    async fn call_summary(&mut self, key: &str, system: &str, user: &str, fallback: &[Message], max_chars: usize, signal_aborted: Option<&std::sync::atomic::AtomicBool>) -> std::result::Result<(String, bool, String, Option<String>), String> {
        if let Some(cache) = &self.summary_cache {
            if let Some(v) = cache.get(key) {
                let text = v.get("text").and_then(Value::as_str).map(String::from).or_else(|| v.as_str().map(String::from));
                if let Some(t) = text { if !t.is_empty() { self.state.summary_cache_hits += 1; return Ok((t, true, "summary".into(), None)); } }
            }
        }
        let mut error: Option<String> = None;
        if let Some(summarizer) = self.summarizer.clone() {
            match summarizer.summarize(system, user, self.opts.summary_max_tokens, "fold", &self.summary_model).await {
                Ok(raw) => {
                    let text = normalize_summary(&raw, max_chars);
                    if text.chars().count() >= 12 {
                        self.state.summary_calls += 1;
                        if let Some(cache) = &self.summary_cache { cache.set(key, json!({"text": text})); }
                        return Ok((text, false, "summary".into(), None));
                    }
                    error = Some("summary model returned empty text".into());
                }
                Err(e) => {
                    if e == "ABORTED" || signal_aborted.map(|a| a.load(std::sync::atomic::Ordering::SeqCst)).unwrap_or(false) { return Err("ABORTED".into()); }
                    error = Some(e);
                }
            }
        }
        self.state.extractive_folds += 1;
        let text = extractive_fold(fallback, max_chars);
        let reason = error.map(|e| format!("summary-failed: {}", truncate_end(&e, 160, "…"))).unwrap_or_else(|| "no-summarizer".into());
        Ok((text, false, "extractive".into(), Some(reason)))
    }
    async fn consolidate(&mut self) -> std::result::Result<bool, String> {
        let fold_count = self.state.folds.len();
        if fold_count < 2 { return Ok(false); }
        let usable = self.budget.usable as usize;
        let max_chars = (self.opts.summary_max_tokens * 4).min((usable as f64 * 0.25 * 3.0) as usize).max(1500);
        let serialized = self.state.folds.iter().enumerate().map(|(i, f)| format!("[chronicle {} · raw {}-{}]\n{}", i + 1, f.from + 1, f.to, f.summary)).collect::<Vec<_>>().join("\n\n");
        let user = format!("Merge these consecutive chronicles into one compact meta chronicle. Keep every durable fact, file path, decision, error, and open thread; drop repetition.\n\n<chronicles>\n{}\n</chronicles>", truncate_end(&serialized, max_chars * 2, "…"));
        let key = make_summary_cache_key(&self.summary_model, &user, SUMMARY_PROMPT_VERSION, "consolidate");
        let fallback: Vec<Message> = self.state.folds.iter().map(|f| Message::user(&format!("Chronicle {}-{}: {}", f.from + 1, f.to, f.summary))).collect();
        let (text, cache_hit, mode, reason) = match self.call_summary(&key, "You merge HarDeep chronicles. Output only the merged chronicle bullets, no preamble.", &user, &fallback, (max_chars as f64 * 0.8) as usize, None).await { Ok(v) => v, Err(e) => return Err(e) };
        let fold_end = self.state.fold_end;
        let covers = self.state.folds.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
        let meta = Fold { id: format!("fold_meta_{}_{}", self.state.consolidation_count + 1, short_hash(&text, 6)), kind: "meta".into(), from: 0, to: fold_end, summary: text, covers: Some(covers), cache_hit, mode, created_at: now_iso(), source_messages: fold_end, source_chars: 0, model: Some(self.summary_model.clone()), reason };
        self.state.folds = vec![meta];
        self.state.consolidation_count += 1;
        Ok(true)
    }
    async fn fold_once(&mut self, _system: &str, messages: &[Message], tools: &[Value], force: bool, keep_budget_override: Option<usize>) -> std::result::Result<Option<Fold>, String> {
        let n = messages.len();
        let start = self.state.fold_end;
        let available = n.saturating_sub(start);
        if available < 2 { return Ok(None); }
        // OpenCode compaction boundary (used by both the manual session.compact
        // path and automatic compaction): keep the most recent 15,000 tokens
        // verbatim. When the whole history fits inside that budget, keep the
        // latest user exchange and summarize everything before it; a single
        // exchange with nothing older is "Nothing to compact yet".
        let keep_budget = keep_budget_override.unwrap_or_else(|| self.recent_tail_budget());
        let transform = self.transform_tail(messages, start, !tools.is_empty());
        let tail_tokens: Vec<usize> = transform.entries.iter().map(|e| e.tokens).collect();
        if tail_tokens.len() != available { return Ok(None); }
        let Some(cut) = choose_opencode_keep_cut(messages, start, &tail_tokens, keep_budget) else { return Ok(None); };
        let min_messages = self.opts.fold_min_messages.max(2);
        if !force && cut.saturating_sub(start) < min_messages { return Ok(None); }
        let folded_wire_tokens: usize = tail_tokens[..cut - start].iter().sum();
        if folded_wire_tokens < 100 && !force { return Ok(None); }
        let summary_entries: Vec<Message> = transform.entries.iter().filter(|e| e.raw_index >= start && e.raw_index < cut).map(|e| e.message.clone()).collect();
        if summary_entries.is_empty() { return Ok(None); }
        if !force && summary_entries.len() < min_messages { return Ok(None); }
        let source_chars: usize = summary_entries.iter().map(|m| if let Some(s) = m.content.as_str() { s.chars().count() } else { 0 }).sum();
        let previous: Option<String> = if self.state.folds.is_empty() { None } else {
            Some(self.state.folds.iter().map(|f| f.summary.clone()).collect::<Vec<_>>().join("\n\n"))
        };
        let previous_ids: Option<Vec<String>> = if self.state.folds.is_empty() { None } else { Some(self.state.folds.iter().map(|f| f.id.clone()).collect()) };
        let (sys, user, _trunc) = build_fold_update_prompt(&summary_entries, previous.as_deref(), self.max_summary_input_chars());
        let key = make_summary_cache_key(&self.summary_model, &user, SUMMARY_PROMPT_VERSION, "fold");
        let max_chars = ((self.opts.summary_max_tokens as f64) * 3.6).floor() as usize;
        let (text, cache_hit, mode, reason) = match self.call_summary(&key, &sys, &user, &summary_entries, max_chars.max(800), None).await { Ok(v) => v, Err(e) => return Err(e) };
        let fold = Fold {
            id: format!("fold_{:02}_{}", self.state.compaction_count + 1, short_hash(format!("{start}:{cut}:{text}"), 6)),
            kind: "fold".into(), from: 0, to: cut, summary: text.clone(), covers: previous_ids, cache_hit, mode, created_at: now_iso(),
            source_messages: cut, source_chars, model: Some(self.summary_model.clone()), reason: reason.or_else(|| if force { Some("manual".into()) } else { None }),
        };
        // One rolling checkpoint: each compaction updates the previous summary
        // instead of appending more chronicles, so summary tokens stay bounded.
        self.state.folds = vec![fold.clone()];
        self.state.fold_end = cut;
        self.state.compaction_count += 1;
        self.state.last_compaction_at = Some(fold.created_at.clone());
        Ok(Some(fold))
    }

    pub async fn prepare(&mut self, system: &str, messages: &[Message], tools: &[Value], usage: Option<&LastUsageInfo>, force: bool) -> std::result::Result<Assembled, String> {
        let mut compacted = false; let mut deferred = false; let mut deferred_reason: Option<String> = None; let mut manual_done = false;
        let mut assembled = self.build_provider_messages(system, messages, tools);
        for _round in 0..6 {
            let ledger = assembled.ledger.clone();
            let compact_at = self.effective_compact_ratio();
            let should_attempt = if force { !manual_done || ledger.ratio >= compact_at } else { ledger.ratio >= compact_at };
            if !should_attempt { break; }
            let fold_budget = (self.opts.fold_budget_ratio as usize) * ledger.usable as usize;
            if !self.state.folds.is_empty() && (self.state.folds.len() >= self.opts.max_folds || ledger.fold_tokens > fold_budget) {
                if self.state.folds.len() >= 2 {
                    match self.consolidate().await { Ok(true) => { assembled = self.build_provider_messages(system, messages, tools); continue; }, Ok(false) => {}, Err(e) => return Err(e) }
                }
            }
            let force_now = force && !manual_done;
            if !force_now {
                if ledger.ratio >= self.opts.critical_at { /* compact */ }
                else {
                    let extended = self.opts.critical_at.min(self.opts.compact_at + self.opts.defer_growth.max(0.0));
                    let fixed = ledger.system_tokens + ledger.tool_tokens + ledger.fold_tokens;
                    let threshold = warm_hold_threshold(&self.info, &self.opts, ledger.ratio, fixed);
                    let warm = usage.map(|u| u.cache_hit_rate >= threshold && u.input_tokens > 0).unwrap_or(false);
                    if self.opts.cache_aware && warm && ledger.ratio < extended { deferred = true; deferred_reason = Some("warm-prefix-hold".into()); break; }
                }
            }
            match self.fold_once(system, messages, tools, force_now, None).await {
                Ok(Some(_)) => {
                    if force_now { manual_done = true; }
                    compacted = true;
                    assembled = self.build_provider_messages(system, messages, tools);
                    if force_now { break; }
                }
                Ok(None) => break,
                Err(e) => return Err(e),
            }
        }
        let mut ledger = assembled.ledger.clone();
        ledger.compacted = compacted; ledger.deferred = deferred; ledger.defer_reason = deferred_reason;
        ledger.cache_hit_rate = usage.and_then(|u| if u.input_tokens > 0 { Some(u.cache_hit_rate) } else { None });
        let fixed = ledger.system_tokens + ledger.tool_tokens + ledger.fold_tokens;
        ledger.fold_breakeven_hit = Some(warm_hold_threshold(&self.info, &self.opts, ledger.ratio, fixed));
        ledger.summary = Some(SummaryWork { calls: self.state.summary_calls, cache_hits: self.state.summary_cache_hits, extractive: self.state.extractive_folds, compactions: self.state.compaction_count, consolidations: self.state.consolidation_count });
        ledger.folds = self.state.folds.iter().map(|f| FoldInfo { id: f.id.clone(), kind: f.kind.clone(), from: f.from, to: f.to, tokens: estimate_message_tokens(&fold_message(f)), cache_hit: f.cache_hit, mode: f.mode.clone() }).collect();
        let c = &mut self.state.cumulative;
        c.requests += 1; c.raw_tokens += ledger.raw_used_tokens as u64; c.used_tokens += ledger.used_tokens as u64; c.saved_tokens += ledger.saved_tokens as u64;
        c.capsules += ledger.counts.capsules as u64; c.deduped += ledger.counts.deduped as u64; c.reasoning_messages_dropped += ledger.counts.reasoning_messages_dropped as u64;
        c.folded_messages = self.state.fold_end; c.compactions = self.state.compaction_count as u64;
        self.state.last_ledger = Some(serde_json::to_value(&ledger).unwrap_or(Value::Null));
        assembled.ledger = ledger;
        Ok(assembled)
    }
    pub async fn compact(&mut self, system: &str, messages: &[Message], tools: &[Value]) -> std::result::Result<Assembled, String> {
        self.prepare(system, messages, tools, None, true).await
    }
    /// Last-resort recovery after a provider reports context overflow. Folds
    /// every message older than the newest one (keep budget 0) and rebuilds the
    /// outbound prompt; oversized newest text is already capped by transform_tail.
    pub async fn recover_overflow(&mut self, system: &str, messages: &[Message], tools: &[Value]) -> std::result::Result<Assembled, String> {
        if self.state.folds.len() >= 2 {
            let _ = self.consolidate().await;
        }
        let _ = self.fold_once(system, messages, tools, true, Some(0)).await?;
        let mut assembled = self.build_provider_messages(system, messages, tools);
        assembled.ledger.compacted = true;
        self.state.last_ledger = Some(serde_json::to_value(&assembled.ledger).unwrap_or(Value::Null));
        Ok(assembled)
    }
}

/// Price-aware warm-hold break-even cache hit rate.
///
/// Holding keeps the whole current prompt; folding replaces the tail after the
/// append-only stable prefix (system + tools + existing chronicles) with a new
/// chronicle. The stable prefix stays cached either way, so folding only pays
/// miss price for the post-fold tail plus the summary call. That makes folding
/// cheaper than a full-prompt reset, so for priced DeepSeek models the static
/// break-even hit rate is higher than the legacy 0.35 default, not lower.
/// Unknown models keep the legacy 0.35 default.
pub fn warm_hold_threshold(info: &ModelInfo, opts: &ContextConfig, ratio: f64, fixed_prefix_tokens: usize) -> f64 {
    let Some(pricing) = &info.pricing else { return 0.35; };
    let tier = pricing.tier(deepseek_peak_at(now_secs()));
    if tier.input_miss <= 0.0 { return 0.35; }
    let usable = input_budget(info.context_window, info.max_output).usable as f64;
    let usable = usable.max(1.0);
    let ratio = ratio.clamp(0.001, 0.999);
    let stable = (fixed_prefix_tokens as f64 / usable).clamp(0.0, ratio);
    let target = opts.target.max(stable);
    let summary_usd = (opts.summary_max_tokens as f64 * 3.0 * tier.output + opts.fold_max_chars as f64 * 0.3 * tier.input_miss) / 1_000_000.0;
    let summary_per_million = summary_usd * 1_000_000.0 / usable;
    let spread = (tier.input_miss - tier.input_hit).max(1e-12);
    let hold_miss_cost = ratio * tier.input_miss;
    let fold_cost = stable * tier.input_hit + (target - stable) * tier.input_miss + summary_per_million;
    let threshold = (hold_miss_cost - fold_cost) / (ratio * spread);
    clamp_f64(threshold, 0.05, 0.95)
}

/// OpenCode keep boundary: walk backwards from the newest message while the
/// suffix stays within the keep budget. If the entire remaining history fits,
/// keep only the latest user exchange (everything from the last user message
/// onward) so manual compaction still compacts older exchanges; a single
/// exchange with nothing older returns None ("Nothing to compact yet").
pub fn choose_opencode_keep_cut(messages: &[Message], start: usize, tokens: &[usize], keep_budget: usize) -> Option<usize> {
    let n = messages.len();
    let length = n.checked_sub(start)?;
    if length < 2 || tokens.len() != length { return None; }
    let mut kept = 0usize;
    let mut keep_idx = n;
    for i in (start..n).rev() {
        let add = tokens[i - start];
        if kept.saturating_add(add) > keep_budget { break; }
        kept = kept.saturating_add(add);
        keep_idx = i;
    }
    let mut cut = if keep_idx == start {
        let last_user = (start..n).rev().find(|i| messages[*i].role == "user");
        match last_user {
            Some(u) if u > start => u,
            _ => return None,
        }
    } else if keep_idx < n {
        keep_idx
    } else {
        // The newest message alone exceeds the keep budget. Keep that message
        // (transform_tail caps oversized user/assistant text) and fold everything
        // older instead of giving up compaction entirely. If the newest message
        // is a tool result, keep the whole last user exchange.
        let cut = if messages[n - 1].role != "tool" {
            n - 1
        } else {
            (start..n).rev().find(|i| messages[*i].role == "user").unwrap_or(start)
        };
        if cut <= start { return None; }
        cut
    };
    if cut <= start { return None; }
    // Never start the kept tail on a tool result without its tool call.
    while cut < n && messages[cut].role == "tool" { cut += 1; }
    if cut >= n || cut <= start { return None; }
    Some(cut)
}

pub fn choose_fold_cut(messages: &[Message], start: usize, tokens: &[usize], tail_budget: usize, min_messages: usize) -> Option<usize> {
    let n = messages.len();
    let length = n.checked_sub(start)?;
    if tokens.len() != length { return None; }
    let first = min_messages.max(2);
    if first > length.saturating_sub(1) { return None; }
    let mut suffix = vec![0usize; tokens.len() + 1];
    for i in (0..tokens.len()).rev() { suffix[i] = suffix[i + 1] + tokens[i]; }
    for local in first..=length - 1 {
        if messages.get(start + local).map(|m| m.role.as_str()) == Some("tool") { continue; }
        if suffix[local] <= tail_budget { return Some(start + local); }
    }
    for local in (first..=length - 1).rev() {
        if messages.get(start + local).map(|m| m.role.as_str()) != Some("tool") { return Some(start + local); }
    }
    None
}
