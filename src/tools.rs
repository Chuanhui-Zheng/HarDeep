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
    if rule.tool != "*" && rule.tool != tool { return false; }
    let re = glob_to_regex(&rule.pattern, false);
    re.is_match(target) || re.is_match(&format!("\"{target}\""))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyDecision { pub decision: String, pub reason: String }
pub fn decide_policy(mode: &str, risk: &str, tool: &str, args: &Value, rules: &[ApprovalRule]) -> PolicyDecision {
    let normalized = normalize_rules(rules);
    let target = tool_target(tool, args);
    if mode == "plan" {
        if risk == "read" || risk == "meta" { return PolicyDecision { decision: "allow".into(), reason: "read-only plan mode".into() }; }
        if risk == "agent" && tool == "agent" { return PolicyDecision { decision: "allow".into(), reason: "plan-mode subagents inherit the read-only ceiling".into() }; }
        return PolicyDecision { decision: "deny".into(), reason: format!("plan mode is a hard read-only ceiling ({tool} is {risk})") };
    }
    let matches: Vec<&ApprovalRule> = normalized.iter().filter(|r| rule_matches(r, tool, &target)).collect();
    if matches.iter().any(|r| r.decision == "deny") {
        return PolicyDecision { decision: "deny".into(), reason: format!("denied by user rule for {tool} ({})", truncate_end(&target, 80, "…")) };
    }
    if risk == "read" || risk == "meta" { return PolicyDecision { decision: "allow".into(), reason: "read/meta capability".into() }; }
    if risk == "agent" { return PolicyDecision { decision: "allow".into(), reason: "subagent orchestration".into() }; }
    if matches.iter().any(|r| r.decision == "allow") { return PolicyDecision { decision: "allow".into(), reason: format!("pre-approved by user rule for {tool}") }; }
    if mode == "full-auto" { return PolicyDecision { decision: "allow".into(), reason: "full-auto mode".into() }; }
    if mode == "auto-edit" && risk == "write" { return PolicyDecision { decision: "allow".into(), reason: "auto-edit workspace write".into() }; }
    PolicyDecision { decision: "ask".into(), reason: format!("approval required in {mode} mode for {risk} action") }
}

// ── sandbox ─────────────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxDetection { pub backend: String, pub available: bool, pub path: Option<String> }
pub fn detect_sandbox() -> SandboxDetection {
    if cfg!(target_os = "macos") && Path::new("/usr/bin/sandbox-exec").exists() {
        return SandboxDetection { backend: "seatbelt".into(), available: true, path: Some("/usr/bin/sandbox-exec".into()) };
    }
    if cfg!(target_os = "linux") {
        let candidates = [std::env::var("HARDEEP_BWRAP").ok(), Some("/usr/bin/bwrap".into()), Some("/usr/local/bin/bwrap".into()), Some("/bin/bwrap".into())];
        for cand in candidates.into_iter().flatten() {
            if !cand.is_empty() && Path::new(&cand).exists() { return SandboxDetection { backend: "bubblewrap".into(), available: true, path: Some(cand) }; }
        }
    }
    SandboxDetection { backend: "none".into(), available: false, path: None }
}
fn resolve_writable_path(cwd: &Path, p: &str) -> PathBuf {
    let expanded = expand_tilde(p);
    let abs = if expanded.is_absolute() { expanded } else { cwd.join(expanded) };
    real_or_normal(&abs)
}
pub fn build_seatbelt_profile(cwd: &Path, network: bool, writable_paths: &[String]) -> String {
