use crate::core::*;
use crate::context::{EvidenceStore, RecallResult};
use crate::provider::content_to_text;
use crate::runtime::{MemoryStore, SkillStore};
use base64::Engine;
use futures_util::Future;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub type ToolFn = Arc<dyn Fn(Value, ToolContext) -> BoxFuture<Result<ToolOutput>> + Send + Sync>;
pub type ApproveFn = Arc<dyn Fn(ApprovalRequest) -> BoxFuture<ApprovalDecision> + Send + Sync>;

// ── permissions ─────────────────────────────────────────────────────────
pub const MODE_INFO: [(&str, &str); 4] = [
    ("plan", "Read-only research. No writes, shell, network, or memory writes."),
    ("suggest", "Reads are free. Every edit, shell command, or network call asks first."),
    ("auto-edit", "Workspace edits proceed; shell, network, and other risky actions ask first."),
    ("full-auto", "All actions proceed within the sandbox policy. Explicit deny rules still win."),
];
pub fn cycle_mode(mode: &str, reverse: bool) -> String {
    let idx = MODES.iter().position(|m| *m == mode).unwrap_or(0) as i32;
    let len = MODES.len() as i32;
    let delta = if reverse { -1 } else { 1 };
    MODES[((idx + delta + len) % len) as usize].to_string()
}
pub fn tool_target(tool: &str, args: &Value) -> String {
    let Some(obj) = args.as_object() else { return args.to_string(); };
    if tool == "bash" { return obj.get("command").and_then(Value::as_str).unwrap_or("").to_string(); }
    for key in ["path", "file", "target", "url", "from", "name", "id", "task_id"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str) { return s.to_string(); }
    }
    if let Some(edits) = obj.get("edits").and_then(Value::as_array) {
        if !edits.is_empty() {
            return edits.iter().map(|e| e.get("path").and_then(Value::as_str).unwrap_or("")).collect::<Vec<_>>().join(" ");
        }
    }
    args.to_string()
}
pub fn normalize_rules(rules: &[ApprovalRule]) -> Vec<ApprovalRule> {
    rules.iter().filter(|r| ["allow", "deny", "ask"].contains(&r.decision.as_str())).map(|r| ApprovalRule {
        tool: if r.tool.is_empty() { "*".into() } else { r.tool.clone() },
        pattern: if r.pattern.is_empty() { "*".into() } else { r.pattern.clone() },
        decision: r.decision.clone(),
    }).collect()
}
fn rule_matches(rule: &ApprovalRule, tool: &str, target: &str) -> bool {
