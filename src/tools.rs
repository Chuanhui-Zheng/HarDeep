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
    let root = real_or_normal(cwd);
    let mut writes: Vec<PathBuf> = vec![root, PathBuf::from("/private/tmp"), PathBuf::from("/tmp")];
    let tmp = std::env::temp_dir();
    let real_tmp = fs::canonicalize(&tmp).unwrap_or(tmp);
    writes.push(real_tmp);
    for p in writable_paths { writes.push(resolve_writable_path(cwd, p)); }
    let escaped = |p: &Path| p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let mut lines = vec!["(version 1)".to_string(), "(allow default)".into(), "(deny file-write*)".into()];
    let subs = writes.iter().map(|p| format!("(subpath \"{}\")", escaped(p))).collect::<Vec<_>>().join(" ");
    lines.push(format!("(allow file-write* {subs})"));
    lines.push("(allow file-write* (literal \"/dev/null\") (literal \"/dev/tty\") (literal \"/dev/dtracehelper\"))".into());
    if !network { lines.push("(deny network*)".into()); }
    format!("{}\n", lines.join("\n"))
}
#[derive(Debug, Clone)]
pub struct SandboxCommand { pub file: String, pub args: Vec<String>, pub backend: String, pub sandboxed: bool, pub network: bool, pub reason: Option<String> }
pub fn shell_for_platform(platform: &str) -> (String, Vec<String>) {
    if platform == "win32" {
        let cmd = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into());
        (cmd, vec!["/d".into(), "/s".into(), "/c".into()])
    } else if platform == "darwin" && Path::new("/bin/zsh").exists() {
        ("/bin/zsh".into(), vec!["-lc".into()])
    } else {
        (std::env::var("SHELL").ok().filter(|s| ["/bin/zsh", "/bin/bash", "/bin/sh"].contains(&s.as_str())).unwrap_or_else(|| "/bin/sh".into()), vec!["-lc".into()])
    }
}
pub fn build_sandboxed_command(command: &str, cwd: &Path, sandbox: &SandboxConfig) -> SandboxCommand {
    let platform = if cfg!(target_os = "macos") { "darwin" } else if cfg!(target_os = "windows") { "win32" } else { "linux" };
    let detection = detect_sandbox();
    let (shell_file, shell_prefix) = shell_for_platform(platform);
    let mut shell_args = shell_prefix; shell_args.push(command.to_string());
    if !sandbox.enabled {
        return SandboxCommand { file: shell_file, args: shell_args, backend: "none".into(), sandboxed: false, network: sandbox.network, reason: Some("sandbox disabled in configuration".into()) };
    }
    if !detection.available {
        return SandboxCommand { file: shell_file, args: shell_args, backend: "none".into(), sandboxed: false, network: sandbox.network, reason: Some(format!("no OS sandbox backend on {platform}")) };
    }
    if detection.backend == "seatbelt" {
        let profile = build_seatbelt_profile(cwd, sandbox.network, &sandbox.writable_paths);
        let mut args = vec!["-p".into(), profile, shell_file.clone()]; args.extend(shell_args);
        return SandboxCommand { file: detection.path.unwrap(), args, backend: "seatbelt".into(), sandboxed: true, network: sandbox.network, reason: None };
    }
    let root = real_or_normal(cwd);
    let mut args = vec!["--die-with-parent".into(), "--ro-bind".into(), "/".into(), "/".into(), "--dev".into(), "/dev".into(), "--proc".into(), "/proc".into(), "--tmpfs".into(), "/tmp".into(), "--bind".into(), root.to_string_lossy().to_string(), root.to_string_lossy().to_string(), "--chdir".into(), root.to_string_lossy().to_string()];
    for extra in &sandbox.writable_paths { let abs = resolve_writable_path(cwd, extra); args.extend(["--bind".into(), abs.to_string_lossy().to_string(), abs.to_string_lossy().to_string()]); }
    if !sandbox.network { args.push("--unshare-net".into()); }
    args.push("--".into()); args.push(shell_file); args.extend(shell_args);
    SandboxCommand { file: detection.path.unwrap(), args, backend: "bubblewrap".into(), sandboxed: true, network: sandbox.network, reason: None }
}
pub fn probe_sandbox(cwd: &Path) -> SandboxDetection {
    let mut det = detect_sandbox();
    if !det.available { return det; }
    let spec = build_sandboxed_command("printf hardeep-sandbox-ok", cwd, &SandboxConfig { enabled: true, network: false, writable_paths: vec![] });
    let out = Command::new(&spec.file).args(&spec.args).current_dir(cwd).output();
    det.available = out.map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("hardeep-sandbox-ok")).unwrap_or(false);
    det
}

// ── shell tasks ─────────────────────────────────────────────────────────
pub fn tool_shell_env(base: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let secret_re = Regex::new(r"(?i)^(DEEPSEEK|OPENAI|OPENCODE|ANTHROPIC|HARDEEP|GEMINI|GROQ|MISTRAL|OPENROUTER|XAI)[A-Z0-9_]*?(KEY|TOKEN|SECRET)$").unwrap();
    let mut env = BTreeMap::new();
    for (k, v) in base { if secret_re.is_match(k) { continue; } if k == "HARDEEP_HOME" { env.insert(k.clone(), v.clone()); continue; } env.insert(k.clone(), v.clone()); }
    env.insert("HARDEEP_AGENT".into(), "1".into());
    env.insert("PAGER".into(), "cat".into());
    env.insert("GIT_PAGER".into(), "cat".into());
    env.entry("NO_COLOR".into()).or_insert_with(|| "1".into());
    env
}
pub fn env_from_process() -> BTreeMap<String, String> { std::env::vars().collect() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellResult { pub exit_code: Option<i32>, pub signal: Option<String>, pub timed_out: bool, #[serde(default)] pub cancelled: bool, pub duration_ms: u64, pub output: String, pub truncated: bool, pub error: Option<String> }

pub fn cancel_requested(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel.as_ref().map(|f| f.load(Ordering::SeqCst)).unwrap_or(false)
}
pub async fn wait_cancel(cancel: Option<Arc<AtomicBool>>) {
    if let Some(flag) = cancel {
        while !flag.load(Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(25)).await; }
    } else {
        std::future::pending::<()>().await;
    }
}
fn kill_process_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // The shell was spawned in its own process group (process_group(0));
        // signal the whole group so grandchildren cannot outlive a cancel/timeout.
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL); }
    }
    let _ = child.start_kill();
}
async fn read_pipe_limited<R: tokio::io::AsyncRead + Unpin>(mut reader: Option<R>, byte_cap: usize) -> Vec<u8> {
    use tokio::io::AsyncReadExt;
    let Some(mut r) = reader.take() else { return Vec::new(); };
    let mut out = Vec::new(); let mut buf = [0u8; 4096];
    loop {
        match r.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = byte_cap.saturating_sub(out.len());
                if room > 0 { out.extend_from_slice(&buf[..n.min(room)]); }
            }
        }
    }
    out
}

pub async fn run_shell_command(file: &str, args: &[String], cwd: &Path, env: &BTreeMap<String, String>, timeout_ms: u64, max_output_chars: usize, cancel: Option<Arc<AtomicBool>>) -> Result<ShellResult> {
    let started = Instant::now();
    let mut cmd = tokio::process::Command::new(file);
    cmd.args(args).current_dir(cwd).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.as_std_mut().process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| HarDeepError::with_code(format!("Failed to run command: {e}"), "SPAWN_FAILED", 1))?;
    let byte_cap = max_output_chars.saturating_mul(4).max(max_output_chars);
    let stdout_task = tokio::spawn(read_pipe_limited(child.stdout.take(), byte_cap));
    let stderr_task = tokio::spawn(read_pipe_limited(child.stderr.take(), byte_cap));
    let mut timed_out = false; let mut cancelled = false;
    let waiter = {
        let deadline = tokio::time::sleep(Duration::from_millis(timeout_ms.max(1)));
        tokio::pin!(deadline);
        let cancel_wait = wait_cancel(cancel.clone());
        tokio::pin!(cancel_wait);
        tokio::select! {
            res = child.wait() => res,
            _ = &mut deadline => { timed_out = true; kill_process_tree(&mut child); child.wait().await }
            _ = &mut cancel_wait => { cancelled = true; kill_process_tree(&mut child); child.wait().await }
        }
    };
    let stdout = stdout_task.await.unwrap_or_default();
    let stderr = stderr_task.await.unwrap_or_default();
    let mut combined = Vec::new(); combined.extend_from_slice(&stdout); combined.extend_from_slice(&stderr);
    let text = String::from_utf8_lossy(&combined).to_string();
    let mut truncated = false;
    let output = if text.chars().count() > max_output_chars { truncated = true; format!("{}\n[output truncated after {max_output_chars} characters]", text.chars().take(max_output_chars).collect::<String>()) } else { text };
    let (status, wait_error) = match waiter {
        Ok(s) => (Some(s), None),
        Err(e) => (None, Some(e.to_string())),
    };
    let exit_code = if cancelled { Some(130) } else if timed_out { Some(124) } else { status.as_ref().and_then(|s| s.code()).or(Some(127)) };
    let signal = status.as_ref().map(|s| if s.code().is_none() { Some("signal".into()) } else { None }).unwrap_or(None);
    let error = if cancelled { Some("cancelled by user".into()) } else if timed_out { Some(format!("timed out after {timeout_ms}ms")) } else { wait_error };
    Ok(ShellResult { exit_code, signal, timed_out, cancelled, duration_ms: started.elapsed().as_millis() as u64, output, truncated, error })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskView { pub id: String, pub kind: String, pub command: String, pub label: String, pub session_id: Option<String>, pub status: String, pub exit_code: Option<i32>, pub signal: Option<String>, pub pid: Option<u32>, pub started_at: u64, pub ended_at: Option<u64>, pub error: Option<String>, pub truncated: bool, pub output_chars: usize }
struct TaskState { view: TaskView, output: String, stopped: bool, done: bool }
#[derive(Clone)]
pub struct TaskManager {
    max_output_chars: usize,
    tasks: Arc<Mutex<BTreeMap<String, Arc<Mutex<TaskState>>>>>,
    counter: Arc<Mutex<u64>>,
}
impl TaskManager {
    pub fn new(max_output_chars: usize) -> Self { Self { max_output_chars, tasks: Arc::new(Mutex::new(BTreeMap::new())), counter: Arc::new(Mutex::new(0)) } }
    pub fn spawn_bash(&self, command: &str, cwd: &Path, spec: &SandboxCommand, env: &BTreeMap<String, String>, session_id: Option<String>, label: Option<String>) -> TaskView {
        let id = { let mut c = self.counter.lock().unwrap(); *c += 1; format!("task_{:02}", *c) };
        let view = TaskView { id: id.clone(), kind: "bash".into(), command: command.into(), label: label.unwrap_or_else(|| command.lines().next().unwrap_or("").chars().take(80).collect()), session_id, status: "running".into(), exit_code: None, signal: None, pid: None, started_at: now_ms() as u64, ended_at: None, error: None, truncated: false, output_chars: 0 };
        let state = Arc::new(Mutex::new(TaskState { view, output: String::new(), stopped: false, done: false }));
        self.tasks.lock().unwrap().insert(id.clone(), state.clone());
        let mut cmd = Command::new(&spec.file);
        cmd.args(&spec.args).current_dir(cwd).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        match cmd.spawn() {
            Err(e) => {
                let mut st = state.lock().unwrap();
                st.view.status = "failed".into(); st.view.exit_code = Some(127); st.view.ended_at = Some(now_ms() as u64); st.view.error = Some(e.to_string()); st.done = true;
            }
            Ok(mut child) => {
                state.lock().unwrap().view.pid = Some(child.id());
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                let max = self.max_output_chars;
                let st_out = state.clone();
                let read_out = stdout.map(|mut s| {
                    let st = st_out.clone();
                    std::thread::spawn(move || {
                        use std::io::Read;
                        let mut buf = [0u8; 4096];
                        loop {
                            match s.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                                    append_task_output(&st, &text, max);
                                }
                            }
                        }
                    })
                });
                let st_err = state.clone();
                let read_err = stderr.map(|mut s| {
                    let st = st_err.clone();
                    std::thread::spawn(move || {
                        use std::io::Read;
                        let mut buf = [0u8; 4096];
                        loop {
                            match s.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                                    append_task_output(&st, &text, max);
                                }
                            }
                        }
                    })
                });
                let st_wait = state.clone();
                std::thread::spawn(move || {
                    let status = child.wait();
                    if let Some(h) = read_out { let _ = h.join(); }
                    if let Some(h) = read_err { let _ = h.join(); }
                    let mut st = st_wait.lock().unwrap();
                    st.view.exit_code = status.as_ref().ok().and_then(|s| s.code());
                    st.view.signal = if status.as_ref().map(|s| s.code().is_none()).unwrap_or(false) { Some("signal".into()) } else { None };
                    if status.is_err() { st.view.error = Some(status.err().unwrap().to_string()); }
                    st.view.status = if st.stopped { "stopped".into() } else if st.view.exit_code == Some(0) && st.view.error.is_none() { "done".into() } else { "failed".into() };
                    st.view.ended_at = Some(now_ms() as u64);
                    st.view.output_chars = st.output.chars().count();
                    st.done = true;
                });
            }
        }
        let out = state.lock().unwrap().view.clone();
        out
    }
    pub fn list(&self, session_id: Option<&str>) -> Vec<TaskView> {
        self.tasks.lock().unwrap().values().filter_map(|s| { let st = s.lock().unwrap(); if session_id.map(|sid| st.view.session_id.as_deref() == Some(sid)).unwrap_or(true) { Some(st.view.clone()) } else { None } }).collect()
    }
    pub fn get(&self, id: &str) -> Option<TaskView> { self.tasks.lock().unwrap().get(id).map(|s| s.lock().unwrap().view.clone()) }
    pub fn output_of(&self, id: &str) -> String { self.tasks.lock().unwrap().get(id).map(|s| s.lock().unwrap().output.clone()).unwrap_or_default() }
    pub async fn wait(&self, id: &str, wait_ms: u64) -> Option<TaskView> {
        let state = self.tasks.lock().unwrap().get(id).cloned()?;
        let start = Instant::now();
        loop {
            {
                let st = state.lock().unwrap();
                if st.done || wait_ms == 0 || start.elapsed() >= Duration::from_millis(wait_ms) { return Some(st.view.clone()); }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    pub fn stop(&self, id: &str) -> Option<TaskView> {
        let state = self.tasks.lock().unwrap().get(id).cloned()?;
        let mut st = state.lock().unwrap();
        if st.done { return Some(st.view.clone()); }
        st.stopped = true;
        if let Some(pid) = st.view.pid {
            #[cfg(unix)]
            unsafe { libc::kill(-(pid as i32), libc::SIGTERM); }
        }
        Some(st.view.clone())
    }
    pub fn stop_all(&self) { for id in self.tasks.lock().unwrap().keys().cloned().collect::<Vec<_>>() { let _ = self.stop(&id); } }
}
fn append_task_output(state: &Arc<Mutex<TaskState>>, text: &str, max: usize) {
    let mut st = state.lock().unwrap();
    let cur = st.output.chars().count();
    if cur < max { let room = max - cur; let room_chars = text.chars().count(); if room_chars > room { st.output.extend(text.chars().take(room)); st.view.truncated = true; } else { st.output.push_str(text); } }
    else { st.view.truncated = true; }
    st.view.output_chars = st.output.chars().count();
}

// ── workspace helpers ───────────────────────────────────────────────────
pub const IGNORED_DIRS: [&str; 16] = [".git", "node_modules", "dist", "build", "target", ".next", ".nuxt", ".venv", "venv", "coverage", ".cache", ".turbo", ".hardeep", "__pycache__", ".pytest_cache", ".DS_Store"];
fn realpath_nearest(target: &Path) -> PathBuf {
    if let Ok(p) = fs::canonicalize(target) { return p; }
    let mut cur = target.to_path_buf();
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Some(name) = cur.file_name() { suffix.push(name.to_os_string()); }
        if !cur.pop() { break; }
        if let Ok(mut base) = fs::canonicalize(&cur) {
            for part in suffix.into_iter().rev() { base.push(part); }
            return base;
        }
    }
    normalize_path(target)
}
pub fn resolve_inside_workspace(cwd: &Path, input: &str, allow_root: bool, label: &str) -> Result<PathBuf> {
    if input.trim().is_empty() { return Err(HarDeepError::with_code(format!("Missing {label}"), "INVALID_ARGS", 1)); }
    let root = normalize_path(cwd);
    let real_root = fs::canonicalize(&root).unwrap_or(root.clone());
    let expanded = expand_tilde(input.trim());
    let candidate = if expanded.is_absolute() { normalize_path(&expanded) } else { normalize_path(&root.join(expanded)) };
    let real_candidate = realpath_nearest(&candidate);
    if !is_path_inside(&real_root, &real_candidate) {
        return Err(HarDeepError::with_code(format!("Path escapes the workspace: {input}"), "OUTSIDE_WORKSPACE", 1));
    }
    if !allow_root && real_candidate == real_root { return Err(HarDeepError::with_code("Refusing to operate on the workspace root itself", "INVALID_ARGS", 1)); }
    Ok(candidate)
}
fn require_string(args: &Value, key: &str, allow_empty: bool, max_len: usize) -> Result<String> {
    let Some(v) = args.get(key).and_then(Value::as_str) else { return Err(HarDeepError::with_code(format!("\"{key}\" must be a string"), "INVALID_ARGS", 1)); };
    if !allow_empty && v.trim().is_empty() { return Err(HarDeepError::with_code(format!("\"{key}\" must not be empty"), "INVALID_ARGS", 1)); }
    if v.chars().count() > max_len { return Err(HarDeepError::with_code(format!("\"{key}\" is too long"), "INVALID_ARGS", 1)); }
    Ok(v.to_string())
}
fn rel_display(cwd: &Path, abs: &Path) -> String { display_path(abs, cwd).replace('\\', "/") }
fn is_probably_binary(buf: &[u8]) -> bool { buf.iter().take(8192).any(|b| *b == 0) }
pub struct WalkResult { pub files: Vec<PathBuf>, pub dirs: Vec<PathBuf>, pub truncated: bool }
pub fn walk_workspace(root: &Path, max_files: usize, max_depth: usize) -> WalkResult {
    let mut files = Vec::new(); let mut dirs = Vec::new(); let mut visited = 0usize; let mut truncated = false;
    let ignored: HashSet<&str> = IGNORED_DIRS.into_iter().collect();
    fn walk(dir: &Path, depth: usize, max_depth: usize, max_files: usize, ignored: &HashSet<&str>, root: &Path, files: &mut Vec<PathBuf>, dirs: &mut Vec<PathBuf>, visited: &mut usize, truncated: &mut bool) {
        if depth > max_depth || *truncated { return; }
        let Ok(rd) = fs::read_dir(dir) else { return; };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if *truncated { return; }
            let name = entry.file_name().to_string_lossy().to_string();
            if ignored.contains(name.as_str()) { continue; }
            let full = dir.join(&name);
            let Ok(meta) = fs::symlink_metadata(&full) else { continue; };
            if meta.file_type().is_symlink() {
                if let Ok(real) = fs::canonicalize(&full) {
                    if is_path_inside(root, &real) && fs::metadata(&real).map(|m| m.is_file()).unwrap_or(false) {
                        *visited += 1; if *visited > max_files { *truncated = true; return; }
                        files.push(full);
                    }
                }
                continue;
            }
            if meta.is_dir() { dirs.push(full.clone()); walk(&full, depth + 1, max_depth, max_files, ignored, root, files, dirs, visited, truncated); }
            else if meta.is_file() { *visited += 1; if *visited > max_files { *truncated = true; return; } files.push(full); }
        }
    }
    let root_real = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    walk(root, 0, max_depth, max_files, &ignored, &root_real, &mut files, &mut dirs, &mut visited, &mut truncated);
    WalkResult { files, dirs, truncated }
}

pub fn read_file_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
    let meta = fs::metadata(&abs).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { HarDeepError::with_code(format!("File not found: {path}"), "ENOENT", 1) } else { HarDeepError::new(format!("Cannot read {path}: {e}")) })?;
    if meta.is_dir() { return Err(HarDeepError::with_code(format!("{path} is a directory; use list_dir or glob"), "IS_DIRECTORY", 1)); }
    if meta.len() > 5_000_000 { return Err(HarDeepError::new(format!("File is too large to read whole ({} bytes). Use grep or read a smaller file.", meta.len()))); }
    let buf = fs::read(&abs)?;
    if is_probably_binary(&buf) { return Err(HarDeepError::new(format!("{path} looks like a binary file and cannot be read as text"))); }
    let content = String::from_utf8_lossy(&buf).to_string();
    let rel = rel_display(&ctx.cwd, &abs);
    if content.is_empty() { return Ok(format!("{rel} (empty file)")); }
    let mut lines: Vec<&str> = content.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if lines.len() > 1 && lines.last() == Some(&"") { lines.pop(); }
    let total = lines.len();
    let start = args.get("start_line").or_else(|| args.get("offset")).and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
    let requested_end = args.get("end_line").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(total);
    if requested_end < start { return Err(HarDeepError::with_code("\"end_line\" must be >= \"start_line\"", "INVALID_ARGS", 1)); }
    let end = requested_end.min(start.saturating_add(1999)).min(total);
    if start > total { return Ok(format!("{rel}: start_line {start} is past end of file ({total} lines)")); }
    let width = end.to_string().len();
    let numbered = (start..=end).map(|n| format!("{:>width$}│ {}", n, lines[n - 1], width = width)).collect::<Vec<_>>().join("\n");
    let mut notes = Vec::new();
    if end < total { notes.push(format!("showing lines {start}-{end} of {total}; call read_file with start_line={} to continue", end + 1)); }
    if start > 1 { notes.push(format!("started at line {start} of {total}")); }
    Ok(format!("{rel} ({start}-{end}/{total})\n{numbered}{}", if notes.is_empty() { String::new() } else { format!("\n[{}]", notes.join("; ")) }))
}
fn snapshot(ctx: &ToolContext, abs: &Path) { if let Some(cb) = &ctx.checkpoint { cb(abs.to_path_buf()); } }
fn note_change(ctx: &ToolContext, abs: &Path, action: &str) { if let Some(cb) = &ctx.note_change { cb(rel_display(&ctx.cwd, abs), action.to_string()); } }
pub fn write_file_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
    let content = require_string(args, "content", true, 2_000_000)?;
    let meta = fs::metadata(&abs).ok();
    if let Some(m) = &meta { if m.is_dir() { return Err(HarDeepError::with_code(format!("{path} is a directory"), "IS_DIRECTORY", 1)); } }
    let existed = meta.is_some();
    snapshot(ctx, &abs);
    if let Some(parent) = abs.parent() { fs::create_dir_all(parent)?; }
    fs::write(&abs, content.as_bytes())?;
    note_change(ctx, &abs, if existed { "write" } else { "create" });
    let lines = if content.is_empty() { 0 } else { content.trim_end_matches('\n').split('\n').count() };
    Ok(format!("{} {} ({lines} lines, {} bytes).", if existed { "Overwrote" } else { "Created" }, rel_display(&ctx.cwd, &abs), content.len()))
}
pub fn edit_file_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or("");
    let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
    let old = require_string(args, "old_string", false, 2_000_000)?;
    let new = require_string(args, "new_string", true, 2_000_000)?;
    if old == new { return Err(HarDeepError::with_code("\"old_string\" and \"new_string\" are identical; nothing to change", "INVALID_ARGS", 1)); }
    let content = fs::read_to_string(&abs).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { HarDeepError::with_code(format!("File not found: {path}"), "ENOENT", 1) } else { HarDeepError::new(format!("Cannot read {path}: {e}")) })?;
    let occurrences = content.matches(&old).count();
    if occurrences == 0 { return Err(HarDeepError::with_code(format!("old_string was not found in {path}. Read the file again; the text must match exactly, including whitespace."), "NO_MATCH", 1)); }
    let replace_all = args.get("replace_all").and_then(Value::as_bool).unwrap_or(false);
    if occurrences > 1 && !replace_all { return Err(HarDeepError::with_code(format!("old_string matches {occurrences} times in {path}. Add more context to make it unique or pass replace_all=true."), "AMBIGUOUS_MATCH", 1)); }
    let replaced = if replace_all { occurrences } else { 1 };
    let updated = if replace_all { content.replace(&old, &new) } else { content.replacen(&old, &new, 1) };
    snapshot(ctx, &abs);
    fs::write(&abs, updated.as_bytes())?;
    note_change(ctx, &abs, "edit");
    let old_lines = old.split('\n').count() as i64; let new_lines = new.split('\n').count() as i64;
    let delta = (new_lines - old_lines) * replaced as i64;
    Ok(format!("Edited {}: replaced {replaced} occurrence{} ({}{delta} lines).", rel_display(&ctx.cwd, &abs), if replaced == 1 { "" } else { "s" }, if delta >= 0 { "+" } else { "" }))
}
pub fn list_dir_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let path = args.get("path").and_then(Value::as_str).unwrap_or(".");
    let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
    let rd = fs::read_dir(&abs).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { HarDeepError::with_code(format!("Directory not found: {path}"), "ENOENT", 1) } else { HarDeepError::new(format!("Cannot list {path}: {e}")) })?;
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.retain(|e| !IGNORED_DIRS.contains(&e.file_name().to_string_lossy().as_ref()));
    entries.sort_by(|a, b| { let ad = a.file_type().map(|t| t.is_dir()).unwrap_or(false); let bd = b.file_type().map(|t| t.is_dir()).unwrap_or(false); bd.cmp(&ad).then_with(|| a.file_name().cmp(&b.file_name())) });
    let total = entries.len();
    let rows: Vec<String> = entries.into_iter().take(400).map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let typ = if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { "dir " } else if e.file_type().map(|t| t.is_symlink()).unwrap_or(false) { "link" } else { "file" };
        format!("{typ}  {name}{}", if typ == "dir " { "/" } else { "" })
    }).collect();
    let rel = if abs == normalize_path(&ctx.cwd) { ".".into() } else { rel_display(&ctx.cwd, &abs) };
    if rows.is_empty() { return Ok(format!("{rel}/ (empty)")); }
    Ok(format!("{rel}/\n{}{}", rows.join("\n"), if total > 400 { format!("\n[showing first 400 of {total} entries]") } else { String::new() }))
}
pub fn glob_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let pattern = require_string(args, "pattern", false, 500)?;
    let base = if let Some(p) = args.get("path").and_then(Value::as_str) { resolve_inside_workspace(&ctx.cwd, p, true, "path")? } else { normalize_path(&ctx.cwd) };
    if !base.is_dir() { return Err(HarDeepError::with_code(format!("Search path is not a directory: {}", args.get("path").and_then(Value::as_str).unwrap_or("")), "NOT_DIRECTORY", 1)); }
    let re = glob_to_regex(&normalize_search_glob(&pattern), true);
    let walk = walk_workspace(&base, 20_000, 16);
    let mut matches = Vec::new();
    for file in walk.files {
        let rel = file.strip_prefix(&base).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        if re.is_match(&rel) { matches.push(rel_display(&ctx.cwd, &file)); if matches.len() >= 300 { break; } }
    }
    if matches.is_empty() { return Ok(format!("No files matched {pattern}{}.", args.get("path").and_then(Value::as_str).map(|p| format!(" under {p}")).unwrap_or_default())); }
    Ok(format!("Matched {}{} file{} for {pattern}:\n{}{}", matches.len(), if matches.len() >= 300 { "+" } else { "" }, if matches.len() == 1 { "" } else { "s" }, matches.join("\n"), if walk.truncated { "\n[workspace walk truncated]" } else { "" }))
}
pub fn grep_tool(args: &Value, ctx: &ToolContext) -> Result<String> {
    let pattern = require_string(args, "pattern", false, 1000)?;
    let ignore_case = args.get("ignore_case").and_then(Value::as_bool).unwrap_or(false);
    let re = regex::RegexBuilder::new(&pattern).case_insensitive(ignore_case).build().map_err(|e| HarDeepError::with_code(format!("Invalid regular expression: {e}"), "INVALID_REGEX", 1))?;
    let include = args.get("include").and_then(Value::as_str).map(|p| glob_to_regex(&normalize_search_glob(p), true));
    let base = if let Some(p) = args.get("path").and_then(Value::as_str) { resolve_inside_workspace(&ctx.cwd, p, true, "path")? } else { normalize_path(&ctx.cwd) };
    let meta = fs::metadata(&base).map_err(|_| HarDeepError::with_code(format!("Search path not found: {}", args.get("path").and_then(Value::as_str).unwrap_or("")), "ENOENT", 1))?;
    let (search_base, file_list) = if meta.is_dir() { (base.clone(), walk_workspace(&base, 15_000, 16).files) } else { (base.parent().map(Path::to_path_buf).unwrap_or_else(|| base.clone()), vec![base.clone()]) };
    let max_matches = args.get("max_matches").and_then(Value::as_u64).unwrap_or(80).clamp(1, 300) as usize;
    let mut results = Vec::new(); let mut scanned = 0usize; let mut stopped = false;
    for file in file_list {
        if stopped { break; }
        let rel = file.strip_prefix(&search_base).unwrap_or(&file).to_string_lossy().replace('\\', "/");
        if let Some(re_inc) = &include { if !re_inc.is_match(&rel) && !re_inc.is_match(file.file_name().unwrap_or_default().to_string_lossy().as_ref()) { continue; } }
        let Ok(m) = fs::metadata(&file) else { continue; };
        if m.len() > 1_500_000 { continue; }
        let Ok(buf) = fs::read(&file) else { continue; };
        if is_probably_binary(&buf) { continue; }
        scanned += 1;
        let content = String::from_utf8_lossy(&buf);
        for (i, line) in content.split('\n').enumerate() {
            let line = line.trim_end_matches('\r');
            let line = if line.chars().count() > 2000 { line.chars().take(2000).collect::<String>() } else { line.to_string() };
            if re.is_match(&line) {
                results.push(format!("{}:{}: {}", rel_display(&ctx.cwd, &file), i + 1, truncate_end(line.trim(), 320, "…")));
                if results.len() >= max_matches { stopped = true; break; }
            }
        }
    }
    if results.is_empty() { return Ok(format!("No matches for /{pattern}/ ({scanned} text files scanned).")); }
    Ok(format!("{}{}", results.join("\n"), if stopped { format!("\n[stopped at {max_matches} matches; narrow the pattern or path for more precision]") } else { String::new() }))
}

// ── research / multimodal / ocr ─────────────────────────────────────────
pub fn html_to_text(html: &str) -> String {
    let mut s = html.to_string();
    s = Regex::new(r"(?is)<!--.*?-->").unwrap().replace_all(&s, " ").into_owned();
    for tag in ["script", "style", "noscript", "svg", "template"] {
        let pat = format!(r"(?is)<{tag}[^>]*>.*?</{tag}>");
        s = Regex::new(&pat).unwrap().replace_all(&s, " ").into_owned();
    }
    s = Regex::new(r"(?i)<(?:br|hr)\s*/?>").unwrap().replace_all(&s, "\n").into_owned();
    s = Regex::new(r"(?i)</(?:p|div|section|article|header|footer|li|tr|h[1-6]|pre|blockquote)>").unwrap().replace_all(&s, "\n").into_owned();
    s = Regex::new(r"(?i)<li[^>]*>").unwrap().replace_all(&s, "- ").into_owned();
    s = Regex::new(r"<[^>]+>").unwrap().replace_all(&s, " ").into_owned();
    for (a, b) in [("&nbsp;", " "), ("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'")] { s = s.replace(a, b); }
    let dec_re = Regex::new(r"&#x([0-9a-fA-F]+);").unwrap();
    s = dec_re.replace_all(&s, |caps: &regex::Captures| u32::from_str_radix(&caps[1], 16).ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()).into_owned();
    let dec_re2 = Regex::new(r"&#(\d+);").unwrap();
    s = dec_re2.replace_all(&s, |caps: &regex::Captures| caps[1].parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()).into_owned();
    s = Regex::new(r"[ \t\f\v]+").unwrap().replace_all(&s, " ").into_owned();
    s = Regex::new(r"\n\s*\n\s*\n+").unwrap().replace_all(&s, "\n\n").into_owned();
    s.split('\n').map(|l| l.trim()).collect::<Vec<_>>().join("\n").trim().to_string()
}
pub fn is_blocked_hostname(hostname: &str) -> bool {
    let host = hostname.to_lowercase().trim_end_matches('.').to_string();
    host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") || host == "metadata.google.internal" || host == "metadata" || host == "0.0.0.0"
}
pub fn is_private_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr::*;
    match ip {
        V4(v4) => { let o = v4.octets(); o[0] == 0 || o[0] == 10 || o[0] == 127 || (o[0] == 169 && o[1] == 254) || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168) || (o[0] == 100 && (64..=127).contains(&o[1])) || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) || o[0] >= 224 }
        V6(v6) => { if v6.is_loopback() || v6.is_unspecified() { true } else { let seg = v6.segments(); (seg[0] & 0xfe00) == 0xfc00 || (seg[0] & 0xffc0) == 0xfe80 || (seg[0] & 0xff00) == 0xff00 || v6.to_ipv4_mapped().map(|v| is_private_ip(std::net::IpAddr::V4(v))).unwrap_or(false) } }
    }
}
pub fn detect_image_mime(buf: &[u8], filename: &str) -> Option<&'static str> {
    if buf.len() >= 8 && &buf[..4] == b"\x89PNG" { return Some("image/png"); }
    if buf.len() >= 3 && buf[0] == 0xff && buf[1] == 0xd8 && buf[2] == 0xff { return Some("image/jpeg"); }
    if buf.len() >= 12 && &buf[..4] == b"RIFF" && &buf[8..12] == b"WEBP" { return Some("image/webp"); }
    if buf.len() >= 3 && &buf[..3] == b"GIF" { return Some("image/gif"); }
    if buf.len() >= 2 && &buf[..2] == b"BM" { return Some("image/bmp"); }
    let ext = Path::new(filename).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() { "png" => Some("image/png"), "jpg" | "jpeg" => Some("image/jpeg"), "webp" => Some("image/webp"), "gif" => Some("image/gif"), "bmp" => Some("image/bmp"), "tif" | "tiff" => Some("image/tiff"), "heic" => Some("image/heic"), _ => None }
}

fn run_external(cmd: &str, args: &[String], _timeout_ms: u64) -> Option<(bool, i32, String, String)> {
    match Command::new(cmd).args(args).stdin(Stdio::null()).output() {
        Ok(out) => Some((true, out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).to_string(), String::from_utf8_lossy(&out.stderr).to_string())),
        Err(_) => None,
    }
}
pub fn ocr_document(path: &str, ctx: &ToolContext) -> Result<String> {
    let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
    let meta = fs::metadata(&abs).map_err(|_| HarDeepError::with_code(format!("File not found: {path}"), "ENOENT", 1))?;
    let max_doc = ctx.multimodal.max_document_bytes.max(1);
    if meta.len() as usize > max_doc { return Err(HarDeepError::new(format!("Document is too large ({} bytes > {max_doc} byte limit)", meta.len()))); }
    let ext = abs.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let rel = rel_display(&ctx.cwd, &abs);
    let text_exts = ["txt", "md", "markdown", "csv", "tsv", "json", "yaml", "yml", "log", "xml", "html", "htm", "rst"];
    if text_exts.contains(&ext.as_str()) {
        let text = fs::read_to_string(&abs).unwrap_or_default();
        return Ok(format!("[ocr · {rel} · plain text]\n{}", text.trim()));
    }
    let swift_src = include_str!("ocr-native.swift");
    let image_exts = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "heic", "gif"];
    let run_vision = |file: &Path| -> Option<String> {
        if !cfg!(target_os = "macos") { return None; }
        let tmp = std::env::temp_dir().join(format!("hardeep-ocr-{}.swift", std::process::id()));
        let _ = fs::write(&tmp, swift_src);
        let args = vec![tmp.to_string_lossy().to_string(), file.to_string_lossy().to_string()];
        let r = run_external("swift", &args, 180_000);
        let _ = fs::remove_file(&tmp);
        match r { Some((true, 0, out, _)) if !out.trim().is_empty() => Some(out.trim().to_string()), _ => None }
    };
    let run_tesseract = |file: &Path| -> Option<String> {
        let args = vec![file.to_string_lossy().to_string(), "stdout".into(), "--psm".into(), "3".into()];
        match run_external("tesseract", &args, 120_000) { Some((true, 0, out, _)) if !out.trim().is_empty() => Some(out.trim().to_string()), _ => None }
    };
    if image_exts.contains(&ext.as_str()) {
        if let Some(t) = run_vision(&abs) { return Ok(format!("[ocr · {rel} · macOS Vision]\n{t}")); }
        if let Some(t) = run_tesseract(&abs) { return Ok(format!("[ocr · {rel} · tesseract]\n{t}")); }
        return Err(HarDeepError::with_code(format!("OCR failed for {path}: install tesseract or run on macOS with Swift/Vision available"), "OCR_FAILED", 1));
    }
    if ext == "pdf" {
        if let Some((true, 0, out, _)) = run_external("pdftotext", &["-layout".into(), abs.to_string_lossy().to_string(), "-".into()], 120_000) {
            if out.trim().len() > 20 { return Ok(format!("[ocr · {rel} · pdftotext (text layer)]\n{}", out.trim())); }
        }
        if let Some(t) = run_vision(&abs) { return Ok(format!("[ocr · {rel} · macOS Vision (PDFKit)]\n{t}")); }
        return Err(HarDeepError::with_code(format!("OCR failed for PDF {path}: pdftotext and macOS Vision unavailable"), "OCR_FAILED", 1));
    }
    Err(HarDeepError::with_code(format!("Unsupported OCR document type: {path}"), "UNSUPPORTED_DOCUMENT", 1))
}

// ── web_fetch (Pi-inspired: bounded fetch, redirects, cache, readable fallback) ──
const WEB_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const WEB_CACHE_MAX_ENTRIES: usize = 32;
const WEB_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;
const WEB_MAX_REDIRECTS: usize = 10;
const WEB_MAX_BODY_BYTES: usize = 5 * 1024 * 1024;
const WEB_MAX_URL_CHARS: usize = 2048;
const WEB_MAX_INPUT_CHARS: usize = 1_500_000;
const WEB_RETRY_MAX_RETRIES: usize = 2;
const WEB_RETRY_BASE_MS: u64 = 250;
const WEB_RETRY_MAX_DELAY_MS: u64 = 10_000;
const WEB_THIN_HTML_CHARS: usize = 80;
const WEB_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";
const WEB_ACCEPT: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,text/markdown;q=0.8,text/plain;q=0.8,application/json;q=0.7,*/*;q=0.5";

#[derive(Clone)]
struct WebCacheEntry { stored_at: Instant, last_used: u64, head: String, text: String, bytes: usize }
struct WebCacheState { entries: HashMap<String, WebCacheEntry>, total_bytes: usize, clock: u64 }
fn web_cache_state() -> &'static Mutex<WebCacheState> {
    static CACHE: std::sync::OnceLock<Mutex<WebCacheState>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(WebCacheState { entries: HashMap::new(), total_bytes: 0, clock: 0 }))
}
/// Clears the in-memory web_fetch cache (used by tests and maintenance).
pub fn clear_web_cache() { let mut st = web_cache_state().lock().unwrap(); st.entries.clear(); st.total_bytes = 0; }
pub fn web_cache_len() -> usize { web_cache_state().lock().unwrap().entries.len() }
fn web_cache_key(url: &url::Url) -> String { let mut u = url.clone(); u.set_fragment(None); u.to_string() }
fn web_cache_remove(st: &mut WebCacheState, key: &str) {
    if let Some(old) = st.entries.remove(key) { st.total_bytes = st.total_bytes.saturating_sub(old.bytes); }
}
fn web_cache_get(url: &url::Url) -> Option<(String, String, Duration)> {
    let mut st = web_cache_state().lock().unwrap();
    let key = web_cache_key(url);
    let stale = st.entries.get(&key).map(|e| e.stored_at.elapsed() >= WEB_CACHE_TTL).unwrap_or(false);
    if stale { web_cache_remove(&mut st, &key); return None; }
    st.clock = st.clock.saturating_add(1);
    let clock = st.clock;
    let entry = st.entries.get_mut(&key)?;
    entry.last_used = clock;
    Some((entry.head.clone(), entry.text.clone(), entry.stored_at.elapsed()))
}
pub fn web_cache_put(url: &url::Url, head: &str, text: &str) {
    let bytes = head.len().saturating_add(text.len());
    if bytes > WEB_CACHE_MAX_BYTES / 2 { return; }
    let mut st = web_cache_state().lock().unwrap();
    let now = Instant::now();
    let expired: Vec<String> = st.entries.iter().filter(|(_, e)| now.duration_since(e.stored_at) >= WEB_CACHE_TTL).map(|(k, _)| k.clone()).collect();
    for key in expired { web_cache_remove(&mut st, &key); }
    let key = web_cache_key(url);
    web_cache_remove(&mut st, &key);
    st.clock = st.clock.saturating_add(1);
    let entry = WebCacheEntry { stored_at: now, last_used: st.clock, head: head.to_string(), text: text.to_string(), bytes };
    st.total_bytes = st.total_bytes.saturating_add(bytes);
    st.entries.insert(key, entry);
    while st.entries.len() > WEB_CACHE_MAX_ENTRIES || st.total_bytes > WEB_CACHE_MAX_BYTES {
        let oldest = st.entries.iter().min_by_key(|(_, e)| e.last_used).map(|(k, _)| k.clone());
        match oldest { Some(k) => web_cache_remove(&mut st, &k), None => break }
    }
}

fn decode_html_entities(s: &str) -> String {
    let mut out = s.to_string();
    for (a, b) in [("&nbsp;", " "), ("&amp;", "&"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&apos;", "'")] { out = out.replace(a, b); }
    let dec_re = Regex::new(r"&#x([0-9a-fA-F]+);").unwrap();
    out = dec_re.replace_all(&out, |caps: &regex::Captures| u32::from_str_radix(&caps[1], 16).ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()).into_owned();
    let dec_re2 = Regex::new(r"&#(\d+);").unwrap();
    out = dec_re2.replace_all(&out, |caps: &regex::Captures| caps[1].parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string()).unwrap_or_default()).into_owned();
    out
}
fn html_inner_text(html: &str) -> String {
    let no_tags = Regex::new(r"(?is)<[^>]+>").unwrap().replace_all(html, " ").into_owned();
    decode_html_entities(&no_tags).split_whitespace().collect::<Vec<_>>().join(" ")
}
fn inline_html_links(html: &str, base: &url::Url) -> String {
    let anchor = Regex::new(r#"(?is)<a\s(?:[^>]*?\s)?href\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))[^>]*>(.*?)</a>"#).unwrap();
    anchor.replace_all(html, |caps: &regex::Captures| {
        let inner = caps.get(4).map(|m| m.as_str()).unwrap_or("");
        let href = caps.get(1).or_else(|| caps.get(2)).or_else(|| caps.get(3)).map(|m| m.as_str().trim()).unwrap_or("").replace("&amp;", "&");
        let label = html_inner_text(inner);
        if href.is_empty() || href.starts_with('#') || href.to_ascii_lowercase().starts_with("javascript:") { return format!(" {inner} "); }
        let Ok(target) = base.join(&href) else { return format!(" {inner} "); };
        if !matches!(target.scheme(), "http" | "https") { return format!(" {inner} "); }
        let shown = if label.is_empty() { target.to_string() } else { label.replace('[', "\\[").replace(']', "\\]") };
        format!(" [{shown}]({target}) ")
    }).into_owned()
}
/// Converts HTML into readable Markdown-ish text with absolute links preserved.
/// This intentionally stays dependency-free: scripts/styles/comments are removed,
/// structural tags become line breaks and headings/lists/pre blocks stay legible.
pub fn html_to_text_with_links(html: &str, base: Option<&url::Url>) -> String {
    let mut s = html.to_string();
    s = Regex::new(r"(?is)<!--.*?-->").unwrap().replace_all(&s, " ").into_owned();
    for tag in ["script", "style", "noscript", "svg", "template", "iframe", "canvas"] {
        let pat = format!(r"(?is)<{tag}[^>]*>.*?</{tag}>");
        s = Regex::new(&pat).unwrap().replace_all(&s, " ").into_owned();
    }
    let title = Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap().captures(&s).map(|c| html_inner_text(&c[1])).filter(|t| !t.is_empty());
    s = Regex::new(r"(?is)<title[^>]*>.*?</title>").unwrap().replace_all(&s, " ").into_owned();
    if let Some(base) = base { s = inline_html_links(&s, base); } else {
        s = Regex::new(r"(?is)<a\s[^>]*>(.*?)</a>").unwrap().replace_all(&s, " $1 ").into_owned();
    }
    for (pat, rep) in [
        (r"(?is)<h1[^>]*>", "\n\n# "), (r"(?is)</h1>", "\n\n"),
        (r"(?is)<h2[^>]*>", "\n\n## "), (r"(?is)</h2>", "\n\n"),
        (r"(?is)<h3[^>]*>", "\n\n### "), (r"(?is)</h3>", "\n\n"),
        (r"(?is)<h4[^>]*>", "\n\n#### "), (r"(?is)</h4>", "\n\n"),
        (r"(?is)<h5[^>]*>", "\n\n##### "), (r"(?is)</h5>", "\n\n"),
        (r"(?is)<h6[^>]*>", "\n\n###### "), (r"(?is)</h6>", "\n\n"),
        (r"(?is)<br\s*/?>", "\n"),
        (r"(?is)<hr\s*/?>", "\n\n---\n\n"),
        (r"(?is)<li[^>]*>", "\n- "), (r"(?is)</li>", "\n"),
        (r"(?is)<blockquote[^>]*>", "\n\n> "), (r"(?is)</blockquote>", "\n\n"),
        (r"(?is)<pre[^>]*>", "\n\n```\n"), (r"(?is)</pre>", "\n```\n\n"),
        (r"(?is)<(?:p|div|section|article|header|footer|main|nav|aside|table|thead|tbody|tr|ul|ol|dl|dt|dd|figure|figcaption|form)[^>]*>", "\n"),
        (r"(?is)</(?:p|div|section|article|header|footer|main|nav|aside|table|thead|tbody|tr|ul|ol|dl|dt|dd|figure|figcaption|form)>", "\n"),
    ] { s = Regex::new(pat).unwrap().replace_all(&s, rep).into_owned(); }
    s = Regex::new(r"(?i)<code[^>]*>").unwrap().replace_all(&s, "`").into_owned();
    s = Regex::new(r"(?i)</code>").unwrap().replace_all(&s, "`").into_owned();
    s = Regex::new(r"(?is)<[^>]+>").unwrap().replace_all(&s, " ").into_owned();
    s = decode_html_entities(&s);
    s = Regex::new(r"[ \t\f\v]+").unwrap().replace_all(&s, " ").into_owned();
    let mut lines: Vec<String> = s.lines().map(|l| l.trim().to_string()).collect();
    let mut compact: Vec<String> = Vec::new();
    for line in lines.drain(..) {
        if line.is_empty() && compact.last().map(|l: &String| l.is_empty()).unwrap_or(false) { continue; }
        compact.push(line);
    }
    while compact.first().map(|l| l.is_empty()).unwrap_or(false) { compact.remove(0); }
    while compact.last().map(|l| l.is_empty()).unwrap_or(false) { compact.pop(); }
    let body = compact.join("\n").trim().to_string();
    match title {
        Some(t) if !body.starts_with(&format!("# {t}")) => if body.is_empty() { format!("# {t}") } else { format!("# {t}\n\n{body}") },
        _ => body,
    }
}
/// Kept for callers that only need plain text; the web fetch pipeline uses
/// `html_to_text_with_links` so links survive.
pub fn html_to_text_plain(html: &str) -> String { html_to_text_with_links(html, None) }

fn parse_web_url(url: &str) -> Result<url::Url> {
    if url.chars().count() > WEB_MAX_URL_CHARS { return Err(HarDeepError::with_code(format!("URL is too long (max {WEB_MAX_URL_CHARS} chars)"), "INVALID_URL", 1)); }
    let parsed = url::Url::parse(url).map_err(|_| HarDeepError::with_code(format!("Invalid URL: {url}"), "INVALID_URL", 1))?;
    if !matches!(parsed.scheme(), "http" | "https") { return Err(HarDeepError::with_code("web_fetch only supports http and https URLs", "INVALID_URL", 1)); }
    if !parsed.username().is_empty() || parsed.password().is_some() { return Err(HarDeepError::with_code("URLs with embedded credentials are not allowed", "INVALID_URL", 1)); }
    let host = parsed.host_str().unwrap_or("");
    if is_blocked_hostname(host) { return Err(HarDeepError::with_code(format!("Refusing to fetch local/private host: {host}"), "SSRF_BLOCKED", 1)); }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() { if is_private_ip(ip) { return Err(HarDeepError::with_code(format!("Refusing to fetch private address: {host}"), "SSRF_BLOCKED", 1)); } }
    Ok(parsed)
}
async fn check_web_target(parsed: &url::Url) -> Result<()> {
    let _ = parse_web_url(parsed.as_str())?;
    let host = parsed.host_str().unwrap_or("");
    let port = parsed.port_or_known_default().unwrap_or(443);
    let lookup_host = host.trim_matches(['[', ']']);
    let addrs: Vec<_> = tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((lookup_host, port))).await.map_err(|_| HarDeepError::with_code(format!("Could not resolve {host}: timeout"), "DNS_FAILED", 1))?.map_err(|e| HarDeepError::with_code(format!("Could not resolve {host}: {e}"), "DNS_FAILED", 1))?.collect();
    if addrs.is_empty() { return Err(HarDeepError::with_code(format!("Could not resolve {host}"), "DNS_FAILED", 1)); }
    for a in &addrs { if is_private_ip(a.ip()) { return Err(HarDeepError::with_code(format!("Refusing to fetch {host}: it resolves to private address {}", a.ip()), "SSRF_BLOCKED", 1)); } }
    Ok(())
}

fn days_since_epoch(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn parse_retry_after_secs(raw: &str) -> Option<u64> {
    let raw = raw.trim();
    if let Ok(secs) = raw.parse::<u64>() { return Some(secs); }
    // IMF-fixdate, e.g. "Wed, 21 Oct 2015 07:28:00 GMT"
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() < 5 { return None; }
    let day: u32 = parts[1].parse().ok()?;
    let month = match parts[2].to_ascii_lowercase().as_str() { "jan" => 1, "feb" => 2, "mar" => 3, "apr" => 4, "may" => 5, "jun" => 6, "jul" => 7, "aug" => 8, "sep" => 9, "oct" => 10, "nov" => 11, "dec" => 12, _ => return None };
    let year: i64 = parts[3].parse().ok()?;
    let time: Vec<&str> = parts[4].split(':').collect();
    if time.len() != 3 { return None; }
    let h: i64 = time[0].parse().ok()?; let mi: i64 = time[1].parse().ok()?; let se: i64 = time[2].parse().ok()?;
    let target = days_since_epoch(year, month, day) * 86_400 + h * 3_600 + mi * 60 + se;
    let now = now_secs() as i64;
    Some(if target <= now { 0 } else { (target - now) as u64 })
}
/// Bounded retry delay: retry 429/502/503/504 at most twice, with short
/// exponential backoff and a capped Retry-After. Returns None to stop.
pub fn web_retry_delay(status: u16, attempt: usize, retry_after_secs: Option<u64>) -> Option<Duration> {
    if !matches!(status, 429 | 502 | 503 | 504) || attempt >= WEB_RETRY_MAX_RETRIES { return None; }
    let exp = WEB_RETRY_BASE_MS.saturating_mul(1u64 << attempt.min(8)).min(WEB_RETRY_MAX_DELAY_MS);
    let ms = match retry_after_secs {
        Some(secs) => secs.saturating_mul(1000).min(WEB_RETRY_MAX_DELAY_MS),
        None => exp,
    };
    Some(Duration::from_millis(ms.max(50)))
}
fn is_human_verification(headers: &reqwest::header::HeaderMap, body: &str) -> bool {
    if headers.contains_key("cf-mitigated") || headers.get("x-vercel-mitigated").is_some() { return true; }
    let head: String = body.chars().take(8_000).collect::<String>().to_ascii_lowercase();
    ["just a moment", "cf-chl", "challenge-platform", "verify you are human", "verify you are not a bot", "performing security verification", "security service to protect", "challenges.cloudflare.com", "incompatible browser extension", "attention required! | cloudflare", "enable javascript and cookies to continue", "captcha-delivery"].iter().any(|m| head.contains(m))
}
fn is_temporary_status(status: u16) -> bool { matches!(status, 429 | 502 | 503 | 504) }
pub fn describe_web_http_failure(status: u16, attempts: usize, retry_after: Option<&str>, location: Option<&str>, body: &str) -> String {
    let hint = match status {
        300..=399 => "The page moved. Call web_fetch with the redirect target if you trust it.",
        401 | 403 => "The site refused this request, possibly because of rate limiting, bot protection or required sign-in. This does not mean the site is down.",
        404 | 410 => "This URL does not exist or is private. Do not guess another path; use a link from a fetched page or ask the user.",
        s if is_temporary_status(s) => "Temporary server condition. The site may be starting up or limiting requests; try again later before concluding it is down.",
        _ => "",
    };
    let mut out = format!("HTTP {status}");
    if attempts > 1 { out.push_str(&format!(" after {attempts} attempts")); }
    if let Some(l) = location { out.push_str(&format!("\nRedirects to: {l}")); }
    if let Some(r) = retry_after { out.push_str(&format!("\nRetry-After: {}", truncate_end(r, 80, "…"))); }
    if !hint.is_empty() { out.push_str(&format!("\n{hint}")); }
    let excerpt = html_to_text(body).split_whitespace().collect::<Vec<_>>().join(" ");
    if !excerpt.is_empty() { out.push_str(&format!("\nServer response (untrusted): {}", truncate_end(&excerpt, 300, "…"))); }
    out
}
/// Compatibility alias for callers/tests that refer to the HTTP failure formatter.
pub fn describe_http_failure(status: u16, attempts: usize, retry_after: Option<&str>, location: Option<&str>, body: &str) -> String {
    describe_web_http_failure(status, attempts, retry_after, location, body)
}
fn obviously_private_host(host: &str) -> bool {
    let h = host.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".localhost") || h.ends_with(".local") || h.ends_with(".internal") || h == "0.0.0.0" || h == "::" || h == "::1" { return true; }
    if let Ok(ip) = h.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local() || v.is_unspecified() || v.is_multicast() || v.is_broadcast(),
            std::net::IpAddr::V6(v) => v.is_loopback() || v.is_unspecified() || v.is_unique_local() || v.is_unicast_link_local() || v.is_multicast(),
        };
    }
    false
}
/// Redirect rule: safe cross-host hops (shorteners, CDNs, www/non-www, docs
/// domains) are followed, with per-hop SSRF/DNS checks in fetch_direct. Never
/// allow credential-bearing URLs, non-http(s) schemes, obvious private hosts,
/// or an https→http protocol downgrade.
pub fn followable_redirect(from: &url::Url, location: &str) -> Option<url::Url> {
    let to = from.join(location).ok()?;
    if !matches!(to.scheme(), "http" | "https") || !to.username().is_empty() || to.password().is_some() { return None; }
    if from.scheme() == "https" && to.scheme() == "http" { return None; }
    let to_host = to.host_str()?;
    if obviously_private_host(to_host) { return None; }
    Some(to)
}
fn web_request_headers(req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    req.header("User-Agent", WEB_USER_AGENT)
        .header("Accept", WEB_ACCEPT)
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Cache-Control", "no-cache")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "none")
        .header("Sec-Fetch-User", "?1")
        .header("Upgrade-Insecure-Requests", "1")
}
fn is_supported_content_type(ctype: &str) -> bool {
    let lower = ctype.to_ascii_lowercase();
    ["text/", "json", "xml", "javascript", "html", "xhtml", "markdown", "yaml", "csv"].iter().any(|p| lower.contains(p))
}
async fn read_body_capped(mut resp: reqwest::Response, max_bytes: usize) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        match resp.chunk().await {
            Ok(Some(chunk)) => {
                if out.len().saturating_add(chunk.len()) > max_bytes { return Err(format!("Response too large (exceeds {} MiB)", max_bytes / (1024 * 1024))); }
                out.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(e) => return Err(format!("Failed to read response body: {e}")),
        }
    }
    Ok(out)
}
#[derive(Clone, Debug)]
struct WebFailure { code: &'static str, message: String, fallback: bool, human: bool }
impl WebFailure {
    fn new(code: &'static str, message: impl Into<String>, fallback: bool) -> Self { Self { code, message: message.into(), fallback, human: false } }
    fn into_error(self) -> HarDeepError { HarDeepError::with_code(self.message, self.code, 1) }
}
struct WebResponse { resp: reqwest::Response, attempts: usize }
async fn get_with_policy(
    client: &reqwest::Client,
    url: &url::Url,
    deadline: Instant,
    policy: fn(u16, usize, Option<u64>) -> Option<Duration>,
) -> std::result::Result<WebResponse, WebFailure> {
    let mut attempt = 0usize;
    loop {
        if Instant::now() >= deadline { return Err(WebFailure::new("FETCH_FAILED", format!("web_fetch timed out before requesting {url}"), true)); }
        let req = web_request_headers(client.get(url.clone()));
        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if resp.status().is_success() || (resp.status().is_redirection() && resp.headers().contains_key("location")) {
                    return Ok(WebResponse { resp, attempts: attempt + 1 });
                }
                let retry_after_raw = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(String::from);
                let retry_after_secs = retry_after_raw.as_deref().and_then(parse_retry_after_secs);
                let delay = policy(status, attempt, retry_after_secs);
                if let Some(delay) = delay {
                    if Instant::now() + delay < deadline {
                        attempt += 1;
                        drop(resp);
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                }
                return Ok(WebResponse { resp, attempts: attempt + 1 });
            }
            Err(e) => {
                let transient = e.is_connect() || e.is_timeout();
                if transient && attempt < WEB_RETRY_MAX_RETRIES {
                    let delay = Duration::from_millis(WEB_RETRY_BASE_MS.saturating_mul(1u64 << attempt.min(8)).min(WEB_RETRY_MAX_DELAY_MS));
                    if Instant::now() + delay < deadline {
                        attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                }
                return Err(WebFailure::new("FETCH_FAILED", format!("web_fetch failed: {e}"), true));
            }
        }
    }
}
struct WebPage { final_url: url::Url, status: u16, content_type: String, text: String, via: &'static str, thin_html: bool }
fn is_thin_html_page(is_html: bool, text: &str, raw: &str) -> bool {
    if !is_html { return false; }
    let visible = text.trim();
    if visible.is_empty() { return true; }
    // A small static page (e.g. example.com) is complete content, not a JS shell.
    // Only pay for a reader fallback when a thin HTML page actually loads scripts.
    visible.chars().count() < WEB_THIN_HTML_CHARS && raw.to_ascii_lowercase().contains("<script")
}
enum WebOutcome { Page(WebPage), Redirect { original: url::Url, target: String, status: u16 } }

async fn fetch_direct(client: &reqwest::Client, requested: &url::Url, deadline: Instant) -> std::result::Result<WebOutcome, WebFailure> {
    let mut current = requested.clone();
    let mut hops = 0usize;
    loop {
        if let Err(e) = check_web_target(&current).await {
            let static_code: &'static str = if e.code == "SSRF_BLOCKED" { "SSRF_BLOCKED" } else if e.code == "DNS_FAILED" { "DNS_FAILED" } else { "INVALID_URL" };
            return Err(WebFailure::new(static_code, e.message, false));
        }
        let got = get_with_policy(client, &current, deadline, web_retry_delay).await?;
        let mut resp = got.resp;
        let status = resp.status();
        if status.is_redirection() {
            let location = resp.headers().get("location").and_then(|v| v.to_str().ok()).unwrap_or("").trim().to_string();
            let location = if location.is_empty() { return Err(WebFailure::new("HTTP_ERROR", describe_web_http_failure(status.as_u16(), got.attempts, None, None, ""), status.as_u16() >= 400 && !matches!(status.as_u16(), 404 | 410))); } else { location };
            let target_abs = current.join(&location).ok();
            match followable_redirect(&current, &location) {
                Some(next) => {
                    if hops >= WEB_MAX_REDIRECTS { return Err(WebFailure::new("HTTP_ERROR", format!("web_fetch followed too many redirects (max {WEB_MAX_REDIRECTS})"), false)); }
                    hops += 1;
                    current = next;
                    drop(resp);
                    continue;
                }
                None => {
                    let target = target_abs.map(|u| u.to_string()).unwrap_or(location);
                    return Ok(WebOutcome::Redirect { original: requested.clone(), target, status: status.as_u16() });
                }
            }
        }
        let headers = resp.headers().clone();
        let ctype = headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
        let retry_after = headers.get("retry-after").and_then(|v| v.to_str().ok()).map(String::from);
        if !status.is_success() {
            let body_bytes = read_body_capped(resp, 64 * 1024).await.unwrap_or_default();
            let body = String::from_utf8_lossy(&body_bytes);
            let human = is_human_verification(&headers, &body);
            let mut message = describe_web_http_failure(status.as_u16(), got.attempts, retry_after.as_deref(), None, &body);
            if human { message.push_str("\nThe site asks for human verification. Do not retry or work around it; open the page in a regular browser and paste the text, or use a browser MCP server."); }
            let fallback = status.as_u16() >= 400 && !matches!(status.as_u16(), 404 | 410);
            return Err(WebFailure { code: "HTTP_ERROR", message, fallback, human });
        }
        let bytes = read_body_capped(resp, WEB_MAX_BODY_BYTES).await.map_err(|m| WebFailure::new("UNSUPPORTED_CONTENT", m, false))?;
        let mut raw = String::from_utf8_lossy(&bytes).into_owned();
        if raw.chars().count() > WEB_MAX_INPUT_CHARS { raw = raw.chars().take(WEB_MAX_INPUT_CHARS).collect(); }
        let looks_html = { let head = raw.trim_start(); let h = head.chars().take(200).collect::<String>().to_ascii_lowercase(); h.starts_with("<!doctype html") || h.starts_with("<html") || h.contains("<head") };
        let is_html = ctype.to_ascii_lowercase().contains("html") || ((ctype.to_ascii_lowercase().contains("octet-stream") || ctype.is_empty()) && looks_html);
        if !is_html && !is_supported_content_type(&ctype) {
            return Err(WebFailure::new("UNSUPPORTED_CONTENT", format!("Unsupported content type: {ctype}"), false));
        }
        let text = if is_html { html_to_text_with_links(&raw, Some(&current)) } else { raw.trim().to_string() };
        let thin_html = is_thin_html_page(is_html, &text, &raw);
        if is_html && is_human_verification(&headers, &raw) {
            let mut message = format!("The site returned a human verification page for {current} instead of readable content. Do not retry or work around it; open the page in a regular browser and paste the text, or use a browser MCP server.");
            if !text.is_empty() { message.push_str("\nServer response (untrusted): "); message.push_str(&truncate_end(&text, 300, "…")); }
            return Err(WebFailure { code: "HTTP_ERROR", message, fallback: true, human: true });
        }
        return Ok(WebOutcome::Page(WebPage { final_url: current, status: status.as_u16(), content_type: ctype, text, via: "direct", thin_html }));
    }
}

fn jina_enabled() -> bool {
    let off = |k: &str| std::env::var(k).map(|v| { let v = v.trim().to_ascii_lowercase(); v == "1" || v == "true" || v == "yes" }).unwrap_or(false);
    !(off("HARDEEP_WEB_FETCH_NO_JINA") || off("WEB_FETCH_NO_JINA"))
}
fn parse_jina_markdown(body: &str) -> Option<String> {
    let marker = "Markdown Content:";
    let content = match body.find(marker) { Some(idx) => body[idx + marker.len()..].trim(), None => body.trim() };
    if content.is_empty() { return None; }
    let lower = content.to_ascii_lowercase();
    if lower.starts_with("loading...") || lower.starts_with("please enable javascript") { return None; }
    if content.chars().count() < 80 { return None; }
    Some(content.to_string())
}
async fn fetch_via_jina(_client: &reqwest::Client, url: &url::Url, deadline: Instant) -> std::result::Result<WebPage, String> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() { return Err("no time left for Jina Reader fallback".into()); }
    let jina_url = format!("https://r.jina.ai/{}", url.as_str());
    // Jina is a separate service and may redirect internally; unlike target
    // fetches it is not subject to the same-site redirect rule.
    crate::provider::install_crypto();
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::limited(5)).connect_timeout(Duration::from_secs(10)).build().map_err(|e| format!("client error: {e}"))?;
    let mut req = client.get(&jina_url)
        .header("User-Agent", WEB_USER_AGENT)
        .header("Accept", "text/markdown")
        .header("X-No-Cache", "true");
    if let Ok(key) = std::env::var("JINA_API_KEY") { let key = key.trim(); if !key.is_empty() { req = req.header("Authorization", format!("Bearer {key}")); } }
    let resp = match tokio::time::timeout(remaining, req.send()).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(format!("request failed: {e}")),
        Err(_) => return Err("timed out".into()),
    };
    if !resp.status().is_success() { return Err(format!("HTTP {}", resp.status().as_u16())); }
    let headers = resp.headers().clone();
    let body_bytes = match tokio::time::timeout(remaining, read_body_capped(resp, WEB_MAX_BODY_BYTES)).await {
        Ok(Ok(b)) => b,
        Ok(Err(e)) => return Err(e),
        Err(_) => return Err("timed out reading response".into()),
    };
    let body = String::from_utf8_lossy(&body_bytes);
    let Some(text) = parse_jina_markdown(&body) else { return Err("no usable Markdown Content returned".into()); };
    if is_human_verification(&headers, &text) { return Err("returned a human-verification page".into()); }
    Ok(WebPage { final_url: url.clone(), status: 200, content_type: "text/markdown (via r.jina.ai)".into(), text, via: "jina", thin_html: false })
}
fn render_web_page(page: &WebPage, max_chars: usize, cache_age: Option<Duration>) -> String {
    let mut head = format!("URL: {}\nStatus: {}\nContent-Type: {}\nVia: {}", page.final_url, page.status, page.content_type, page.via);
    if let Some(age) = cache_age { head.push_str(&format!("\nCached: fetched {}s ago", age.as_secs())); }
    let text = page.text.trim();
    let body = if text.is_empty() { "(empty body)".to_string() } else if text.chars().count() > max_chars {
        format!("{}\n[truncated to {max_chars} chars]", text.chars().take(max_chars).collect::<String>())
    } else { text.to_string() };
    format!("{head}\n---\n{body}")
}
fn render_redirect_notice(original: &url::Url, status: u16, target: &str) -> String {
    format!("REDIRECT DETECTED\nOriginal URL: {original}\nRedirect URL: {target}\nStatus: {status}\nThe redirect points to an unsafe target (private host, credentials, protocol downgrade or non-http scheme) and was not followed automatically. Call web_fetch again with a public URL if you trust it.")
}
async fn web_fetch_url_inner(url: &str, max_chars: usize, deadline: Instant) -> Result<String> {
    let requested = parse_web_url(url)?;
    if let Some((head, text, age)) = web_cache_get(&requested) {
        // The cached head already has URL/Status/Content-Type/Via; render it with the age note.
        let cached = format!("{head}\nCached: fetched {}s ago", age.as_secs());
        let text = if text.trim().is_empty() { "(empty body)".to_string() } else if text.chars().count() > max_chars {
            format!("{}\n[truncated to {max_chars} chars]", text.chars().take(max_chars).collect::<String>())
        } else { text.trim().to_string() };
        return Ok(format!("{cached}\n---\n{text}"));
    }
    crate::provider::install_crypto();
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(10)).build().map_err(|e| HarDeepError::new(e.to_string()))?;
    let outcome = fetch_direct(&client, &requested, deadline).await;
    match outcome {
        Ok(WebOutcome::Redirect { original, target, status }) => Ok(render_redirect_notice(&original, status, &target)),
        Ok(WebOutcome::Page(page)) => {
            if page.via == "direct" && page.thin_html && jina_enabled() {
                if let Ok(jina) = fetch_via_jina(&client, &requested, deadline).await {
                    let head = format!("URL: {}\nStatus: {}\nContent-Type: {}\nVia: {}", jina.final_url, jina.status, jina.content_type, jina.via);
                    web_cache_put(&requested, &head, &jina.text);
                    return Ok(render_web_page(&jina, max_chars, None));
                }
            }
            let head = format!("URL: {}\nStatus: {}\nContent-Type: {}\nVia: {}", page.final_url, page.status, page.content_type, page.via);
            web_cache_put(&requested, &head, &page.text);
            Ok(render_web_page(&page, max_chars, None))
        }
        Err(failure) => {
            if failure.fallback && jina_enabled() {
                match fetch_via_jina(&client, &requested, deadline).await {
                    Ok(page) => {
                        let head = format!("URL: {}\nStatus: {}\nContent-Type: {}\nVia: {}", page.final_url, page.status, page.content_type, page.via);
                        web_cache_put(&requested, &head, &page.text);
                        return Ok(render_web_page(&page, max_chars, None));
                    }
                    Err(jerr) => {
                        let mut message = failure.message;
                        message.push_str(&format!("\nFallback Jina Reader failed: {jerr}"));
                        return Err(HarDeepError::with_code(message, failure.code, 1));
                    }
                }
            }
            let mut failure = failure;
            if failure.human && !failure.message.contains("human verification") { failure.message.push_str("\nThe site asks for human verification. Do not retry or work around it; open the page in a regular browser and paste the text, or use a browser MCP server."); }
            Err(failure.into_error())
        }
    }
}
pub async fn web_fetch_url(url: &str, max_chars: usize, timeout_ms: u64) -> Result<String> {
    let timeout_ms = timeout_ms.clamp(1000, 120_000);
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    match tokio::time::timeout(Duration::from_millis(timeout_ms), web_fetch_url_inner(url, max_chars, deadline)).await {
        Ok(res) => res,
        Err(_) => Err(HarDeepError::with_code(format!("web_fetch timed out after {timeout_ms} ms"), "FETCH_FAILED", 1)),
    }
}

// ── web_search (OpenCode-style search integrations with provider failover) ──
const WEB_SEARCH_MAX_RESULTS: usize = 8;
const WEB_SEARCH_TIMEOUT_MS: u64 = 25_000;
const WEB_SEARCH_RATE_LIMIT_COOLDOWN_MS: u64 = 60_000;
const WEB_SEARCH_FAILURE_COOLDOWN_MS: u64 = 15 * 60_000;
const WEB_SEARCH_PROVIDERS: [&str; 6] = ["exa", "firecrawl", "parallel", "tavily", "tinyfish", "perplexity"];

#[derive(Default)]
struct WebSearchState { sessions: HashMap<String, String>, cooldowns: HashMap<String, Instant>, counter: u64 }
fn web_search_state() -> &'static Mutex<WebSearchState> {
    static STATE: std::sync::OnceLock<Mutex<WebSearchState>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(WebSearchState::default()))
}
/// Clears remembered search-provider choices and cooldowns (used by tests and maintenance).
pub fn clear_web_search_state() {
    let mut st = web_search_state().lock().unwrap();
    st.sessions.clear(); st.cooldowns.clear(); st.counter = 0;
}
fn web_search_env(key: &str) -> Option<String> {
    std::env::var(key).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}
fn web_search_provider_setting() -> String {
    web_search_env("HARDEEP_WEBSEARCH_PROVIDER")
        .or_else(|| web_search_env("WEBSEARCH_PROVIDER"))
        .unwrap_or_else(|| "random".into())
        .to_ascii_lowercase()
}
fn web_search_enabled() -> bool {
    !matches!(web_search_provider_setting().as_str(), "off" | "false" | "disabled" | "none" | "0")
}
fn web_search_key_env(provider: &str) -> Option<&'static str> {
    match provider {
        "exa" => Some("EXA_API_KEY"),
        "firecrawl" => Some("FIRECRAWL_API_KEY"),
        "parallel" => Some("PARALLEL_API_KEY"),
        "tavily" => Some("TAVILY_API_KEY"),
        "tinyfish" => Some("TINYFISH_API_KEY"),
        "perplexity" => Some("PERPLEXITY_API_KEY"),
        _ => None,
    }
}
fn web_search_api_key(provider: &str) -> Option<String> { web_search_key_env(provider).and_then(web_search_env) }
fn search_provider_available(provider: &str) -> bool {
    if !WEB_SEARCH_PROVIDERS.contains(&provider) { return false; }
    // Mirrors OpenCode: Exa, Firecrawl, Parallel, Tavily and TinyFish work keyless;
    // Perplexity is listed only when its API key is configured.
    provider != "perplexity" || web_search_api_key(provider).is_some()
}
fn search_provider_label(provider: &str) -> &'static str {
    match provider { "exa" => "Exa", "firecrawl" => "Firecrawl", "parallel" => "Parallel", "tavily" => "Tavily", "tinyfish" => "TinyFish", "perplexity" => "Perplexity", _ => "Web search" }
}
#[derive(Clone, Debug, PartialEq)]
struct WebSearchResult { url: String, title: Option<String>, content: Option<String>, published: Option<String> }
#[derive(Clone, Debug)]
struct SearchFailure { message: String, status: Option<u16>, retry_after: Option<Duration>, mcp_tool_error: bool }
impl SearchFailure {
    fn simple(message: impl Into<String>) -> Self { Self { message: message.into(), status: None, retry_after: None, mcp_tool_error: false } }
}
fn parse_retry_after_duration(raw: &str) -> Option<Duration> {
    let raw = raw.trim();
    if raw.is_empty() { return None; }
    if let Ok(secs) = raw.parse::<u64>() { return Some(Duration::from_secs(secs)); }
    parse_retry_after_secs(raw).map(Duration::from_secs)
}
fn search_cooldown_ms(failure: &SearchFailure) -> Option<u64> {
    if failure.mcp_tool_error { return Some(WEB_SEARCH_FAILURE_COOLDOWN_MS); }
    match failure.status {
        Some(429) => Some(failure.retry_after.map(|d| d.as_millis() as u64).unwrap_or(WEB_SEARCH_RATE_LIMIT_COOLDOWN_MS)),
        Some(402) | Some(432) => Some(WEB_SEARCH_FAILURE_COOLDOWN_MS),
        _ => None,
    }
}
fn search_http_failure(status: u16, retry_after: Option<Duration>, detail: &str) -> SearchFailure {
    let base = match status {
        429 => "Web search rate limited (HTTP 429)".to_string(),
        401 => "Web search authentication failed (HTTP 401)".to_string(),
        _ => format!("Web search request failed (HTTP {status})"),
    };
    let detail = detail.trim();
    let message = if detail.is_empty() { base } else { format!("{base}\n{}", truncate_end(detail, 300, "…")) };
    SearchFailure { message, status: Some(status), retry_after, mcp_tool_error: false }
}
fn mcp_result_text(result: &Value) -> Option<&str> {
    result.get("content").and_then(Value::as_array).and_then(|items| items.iter().find_map(|item| item.get("text").and_then(Value::as_str)))
}
fn parse_mcp_message(body: &str) -> std::result::Result<Value, SearchFailure> {
    let mut candidates: Vec<String> = Vec::new();
    let trimmed = body.trim();
    if trimmed.starts_with('{') { candidates.push(trimmed.to_string()); }
    for line in body.lines() {
        if let Some(data) = line.trim().strip_prefix("data:") {
            let data = data.trim();
            if !data.is_empty() { candidates.push(data.to_string()); }
        }
    }
    for candidate in candidates {
        let Ok(value) = serde_json::from_str::<Value>(&candidate) else { continue; };
        if let Some(err) = value.get("error") {
            let msg = err.get("message").and_then(Value::as_str).unwrap_or("search tool returned an error");
            return Err(SearchFailure::simple(format!("Web search failed: {msg}")));
        }
        let Some(result) = value.get("result") else { continue; };
        if result.get("isError").and_then(Value::as_bool).unwrap_or(false) {
            let msg = mcp_result_text(result).unwrap_or("search tool returned an error").trim();
            return Err(SearchFailure { message: format!("Web search failed: {msg}"), status: None, retry_after: None, mcp_tool_error: true });
        }
        return Ok(result.clone());
    }
    Err(SearchFailure::simple("Web search returned an invalid response"))
}
async fn search_mcp_call(client: &reqwest::Client, url: &str, tool: &str, args: Value, headers: &[(String, String)]) -> std::result::Result<Value, SearchFailure> {
    let payload = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":tool,"arguments":args}});
    let mut req = client.post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("User-Agent", format!("hardeep/{VERSION}"));
    for (k, v) in headers { req = req.header(k, v); }
    let resp = req.json(&payload).send().await.map_err(|e| SearchFailure::simple(format!("Web search request failed: {e}")))?;
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(parse_retry_after_duration);
    let bytes = read_body_capped(resp, 4 * 1024 * 1024).await.map_err(|e| SearchFailure::simple(format!("Web search request failed: {e}")))?;
    let body = String::from_utf8_lossy(&bytes);
    if status >= 400 { return Err(search_http_failure(status, retry_after, &body)); }
    parse_mcp_message(&body)
}
async fn search_post_json(client: &reqwest::Client, url: &str, body: &Value, headers: &[(String, String)]) -> std::result::Result<Value, SearchFailure> {
    let mut req = client.post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("User-Agent", format!("hardeep/{VERSION}"));
    for (k, v) in headers { req = req.header(k, v); }
    let resp = req.json(body).send().await.map_err(|e| SearchFailure::simple(format!("Web search request failed: {e}")))?;
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(parse_retry_after_duration);
    let bytes = read_body_capped(resp, 4 * 1024 * 1024).await.map_err(|e| SearchFailure::simple(format!("Web search request failed: {e}")))?;
    let text = String::from_utf8_lossy(&bytes);
    if status >= 400 { return Err(search_http_failure(status, retry_after, &text)); }
    serde_json::from_str::<Value>(&text).map_err(|_| SearchFailure::simple("Web search returned an invalid response"))
}
fn clean_optional(value: Option<&str>) -> Option<String> {
    let v = value?.trim();
    if v.is_empty() || v == "N/A" { None } else { Some(v.to_string()) }
}
fn parse_exa_results(text: &str) -> Vec<WebSearchResult> {
    let url_re = Regex::new(r"(?m)^URL:\s*(.+)$").unwrap();
    let title_re = Regex::new(r"(?m)^Title:\s*(.+)$").unwrap();
    let published_re = Regex::new(r"(?m)^Published:\s*(.+)$").unwrap();
    let content_re = Regex::new(r"(?ms)^(?:Highlights|Text):\s*\n?(.*)$").unwrap();
    let mut out = Vec::new();
    for block in text.split("\n\n---\n\n") {
        let Some(url) = url_re.captures(block).map(|c| c[1].trim().to_string()).filter(|u| !u.is_empty()) else { continue; };
        let title = title_re.captures(block).and_then(|c| clean_optional(Some(&c[1])));
        let published = published_re.captures(block).and_then(|c| clean_optional(Some(&c[1])));
        let content = content_re.captures(block).and_then(|c| clean_optional(Some(&c[1])));
        out.push(WebSearchResult { url, title, content, published });
        if out.len() >= WEB_SEARCH_MAX_RESULTS { break; }
    }
    out
}
fn json_results_from_items(items: &[Value], content_field: &str, published_field: Option<&str>) -> Vec<WebSearchResult> {
    let mut out = Vec::new();
    for item in items.iter().take(WEB_SEARCH_MAX_RESULTS) {
        let Some(url) = item.get("url").and_then(Value::as_str).map(str::trim).filter(|u| !u.is_empty()).map(String::from) else { continue; };
        let title = clean_optional(item.get("title").and_then(Value::as_str));
        let content = match item.get(content_field) {
            Some(Value::Array(parts)) => {
                let joined = parts.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
                if joined.is_empty() { None } else { Some(joined) }
            }
            Some(Value::String(s)) => clean_optional(Some(s)),
            _ => None,
        };
        let published = published_field.and_then(|f| item.get(f).and_then(Value::as_str)).and_then(|s| clean_optional(Some(s)));
        out.push(WebSearchResult { url, title, content, published });
    }
    out
}
fn parse_firecrawl_results(text: &str) -> Vec<WebSearchResult> {
    let Ok(value) = serde_json::from_str::<Value>(text) else { return Vec::new(); };
    let Some(items) = value.pointer("/data/web").and_then(Value::as_array) else { return Vec::new(); };
    let mut out = Vec::new();
    for item in items.iter().take(WEB_SEARCH_MAX_RESULTS) {
        let Some(url) = item.get("url").and_then(Value::as_str).map(str::trim).filter(|u| !u.is_empty()).map(String::from) else { continue; };
        out.push(WebSearchResult {
            url,
            title: clean_optional(item.get("title").and_then(Value::as_str)),
            content: clean_optional(item.get("description").and_then(Value::as_str)),
            published: None,
        });
    }
    out
}
fn parse_parallel_results(result: &Value) -> Vec<WebSearchResult> {
    if let Some(items) = result.pointer("/structuredContent/results").and_then(Value::as_array) {
        return json_results_from_items(items, "excerpts", Some("publish_date"));
    }
    if let Some(text) = mcp_result_text(result) {
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            if let Some(items) = value.get("results").and_then(Value::as_array) {
                return json_results_from_items(items, "excerpts", Some("publish_date"));
            }
        }
    }
    Vec::new()
}
fn parse_json_results_text(text: &str, root: &str, content_field: &str, published_field: Option<&str>) -> Vec<WebSearchResult> {
    let Ok(value) = serde_json::from_str::<Value>(text) else { return Vec::new(); };
    match value.get(root).and_then(Value::as_array) {
        Some(items) => json_results_from_items(items, content_field, published_field),
        None => Vec::new(),
    }
}
async fn tinyfish_session(client: &reqwest::Client, key: &str) -> std::result::Result<String, SearchFailure> {
    let url = "https://agent.tinyfish.ai/mcp";
    let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"hardeep","version":VERSION}}});
    let resp = client.post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("User-Agent", format!("hardeep/{VERSION}"))
        .header("X-API-Key", key)
        .json(&init).send().await.map_err(|e| SearchFailure::simple(format!("Web search request failed: {e}")))?;
    let status = resp.status().as_u16();
    let retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(parse_retry_after_duration);
    let session = resp.headers().get("mcp-session-id").and_then(|v| v.to_str().ok()).map(String::from);
    let body = read_body_capped(resp, 256 * 1024).await.unwrap_or_default();
    if status >= 400 { return Err(search_http_failure(status, retry_after, &String::from_utf8_lossy(&body))); }
    let Some(session) = session else { return Err(SearchFailure::simple("TinyFish MCP initialize did not return an Mcp-Session-Id header")); };
    let _ = client.post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("X-API-Key", key)
        .header("Mcp-Session-Id", &session)
        .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .send().await;
    Ok(session)
}
async fn run_search_provider(client: &reqwest::Client, provider: &str, query: &str) -> std::result::Result<Vec<WebSearchResult>, SearchFailure> {
    let key = web_search_api_key(provider);
    match provider {
        "exa" => {
            let url = match &key { Some(k) => format!("https://mcp.exa.ai/mcp?exaApiKey={}", crate::provider::urlencode(k)), None => "https://mcp.exa.ai/mcp".into() };
            let result = search_mcp_call(client, &url, "web_search_exa", json!({"query": query, "numResults": WEB_SEARCH_MAX_RESULTS}), &[]).await?;
            Ok(mcp_result_text(&result).map(parse_exa_results).unwrap_or_default())
        }
        "firecrawl" => {
            let mut headers = Vec::new();
            if let Some(k) = &key { headers.push(("Authorization".to_string(), format!("Bearer {k}"))); }
            let result = search_mcp_call(client, "https://mcp.firecrawl.dev/v2/mcp", "firecrawl_search", json!({"query": query, "limit": WEB_SEARCH_MAX_RESULTS}), &headers).await?;
            Ok(mcp_result_text(&result).map(parse_firecrawl_results).unwrap_or_default())
        }
        "parallel" => {
            let mut headers = Vec::new();
            if let Some(k) = &key { headers.push(("Authorization".to_string(), format!("Bearer {k}"))); }
            let result = search_mcp_call(client, "https://search.parallel.ai/mcp", "web_search", json!({"objective": query, "search_queries": [query]}), &headers).await?;
            Ok(parse_parallel_results(&result))
        }
        "tavily" => {
            let body = json!({"query": query, "search_depth": "basic", "chunks_per_source": 3, "max_results": WEB_SEARCH_MAX_RESULTS});
            let mut headers = vec![("X-Client-Name".to_string(), "hardeep".to_string())];
            match &key {
                Some(k) => headers.push(("Authorization".to_string(), format!("Bearer {k}"))),
                None => headers.push(("X-Tavily-Access-Mode".to_string(), "keyless".to_string())),
            }
            let value = search_post_json(client, "https://api.tavily.com/search", &body, &headers).await?;
            Ok(value.get("results").and_then(Value::as_array).map(|items| json_results_from_items(items, "content", None)).unwrap_or_default())
        }
        "perplexity" => {
            let Some(k) = key else { return Err(SearchFailure::simple("Connect Perplexity with an API key to use web search")); };
            let headers = vec![
                ("Authorization".to_string(), format!("Bearer {k}")),
                ("X-Pplx-Integration".to_string(), format!("hardeep/{VERSION}")),
            ];
            let value = search_post_json(client, "https://api.perplexity.ai/search", &json!({"query": query, "max_results": WEB_SEARCH_MAX_RESULTS}), &headers).await?;
            Ok(value.get("results").and_then(Value::as_array).map(|items| json_results_from_items(items, "snippet", Some("date"))).unwrap_or_default())
        }
        "tinyfish" => {
            let mut headers = Vec::new();
            match &key {
                Some(k) => { let session = tinyfish_session(client, k).await?; headers.push(("X-API-Key".to_string(), k.clone())); headers.push(("Mcp-Session-Id".to_string(), session)); }
                None => headers.push(("X-TinyFish-Access-Mode".to_string(), "keyless".to_string())),
            }
            let result = search_mcp_call(client, "https://agent.tinyfish.ai/mcp", "search", json!({"query": query}), &headers).await?;
            Ok(mcp_result_text(&result).map(|t| parse_json_results_text(t, "results", "snippet", None)).unwrap_or_default())
        }
        _ => Err(SearchFailure::simple(format!("Unknown web search provider: {provider}"))),
    }
}
fn render_web_search_results(provider: &str, results: &[WebSearchResult]) -> String {
    if results.is_empty() { return "No search results found. Please try a different query.".into(); }
    let mut out = format!("Web search results via {} ({}):", search_provider_label(provider), provider);
    for result in results.iter().take(WEB_SEARCH_MAX_RESULTS) {
        let title = result.title.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| result.url.clone());
        out.push_str(&format!("\n\n## [{}]({})", title.replace('[', "\\[").replace(']', "\\]"), result.url));
        if let Some(published) = &result.published { out.push_str(&format!("\nPublished: {published}")); }
        if let Some(content) = &result.content {
            let content = content.trim();
            if !content.is_empty() { out.push('\n'); out.push_str(&truncate_end(content, 1200, "…")); }
        }
    }
    out
}
fn choose_random_provider(session_id: &str, tried: &[&str], now: Instant) -> Option<&'static str> {
    let mut st = web_search_state().lock().unwrap();
    let available: Vec<&'static str> = WEB_SEARCH_PROVIDERS.iter().copied().filter(|p| {
        search_provider_available(p) && !tried.contains(p) && st.cooldowns.get(*p).map(|until| *until <= now).unwrap_or(true)
    }).collect();
    if available.is_empty() { return None; }
    if let Some(remembered) = st.sessions.get(session_id).cloned() {
        if let Some(found) = available.iter().find(|p| **p == remembered.as_str()) { return Some(*found); }
    }
    st.counter = st.counter.wrapping_add(1);
    let seed = st.counter as usize;
    let selected = available[seed % available.len()];
    st.sessions.insert(session_id.to_string(), selected.to_string());
    Some(selected)
}
fn remember_search_provider(session_id: &str, provider: &str) {
    web_search_state().lock().unwrap().sessions.insert(session_id.to_string(), provider.to_string());
}
fn mark_provider_cooldown(provider: &str, failure: &SearchFailure, now: Instant) {
    if let Some(ms) = search_cooldown_ms(failure) {
        web_search_state().lock().unwrap().cooldowns.insert(provider.to_string(), now + Duration::from_millis(ms));
    }
}
fn search_failure_error(query: &str, failure: SearchFailure) -> HarDeepError {
    let message = if failure.message.starts_with("Web search") || failure.message.starts_with("No web search") {
        failure.message
    } else {
        format!("Unable to search the web for {query}: {}", failure.message)
    };
    HarDeepError::with_code(message, "WEB_SEARCH_FAILED", 1)
}
async fn run_search_provider_bounded(client: &reqwest::Client, provider: &str, query: &str) -> std::result::Result<Vec<WebSearchResult>, SearchFailure> {
    match tokio::time::timeout(Duration::from_millis(WEB_SEARCH_TIMEOUT_MS), run_search_provider(client, provider, query)).await {
        Ok(result) => result,
        Err(_) => Err(SearchFailure::simple(format!("Web search timed out after {}s", WEB_SEARCH_TIMEOUT_MS / 1000))),
    }
}
pub async fn web_search_query(query: &str, session_id: &str) -> Result<String> {
    let query = query.trim();
    if query.is_empty() { return Err(HarDeepError::with_code("\"query\" must be a non-empty string", "INVALID_ARGS", 1)); }
    if query.chars().count() > 1000 { return Err(HarDeepError::with_code("\"query\" is too long (max 1000 chars)", "INVALID_ARGS", 1)); }
    let setting = web_search_provider_setting();
    if matches!(setting.as_str(), "off" | "false" | "disabled" | "none" | "0") {
        return Err(HarDeepError::with_code("Web search is disabled. Unset HARDEEP_WEBSEARCH_PROVIDER=off to enable it.", "WEB_SEARCH_DISABLED", 1));
    }
    let session_id = if session_id.trim().is_empty() { "__default__" } else { session_id };
    crate::provider::install_crypto();
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .connect_timeout(Duration::from_secs(10))
        .build().map_err(|e| HarDeepError::new(e.to_string()))?;
    if setting != "random" {
        if !WEB_SEARCH_PROVIDERS.contains(&setting.as_str()) {
            return Err(HarDeepError::with_code(format!("Unknown web search provider \"{setting}\". Use one of: {}", WEB_SEARCH_PROVIDERS.join(", ")), "WEB_SEARCH_PROVIDER", 1));
        }
        if !search_provider_available(&setting) {
            return Err(HarDeepError::with_code(format!("Connect {} with an API key to use web search", search_provider_label(&setting)), "WEB_SEARCH_PROVIDER", 1));
        }
        match run_search_provider_bounded(&client, &setting, query).await {
            Ok(results) => return Ok(render_web_search_results(&setting, &results)),
            Err(failure) => return Err(search_failure_error(query, failure)),
        }
    }
    let mut tried: Vec<&'static str> = Vec::new();
    let mut last_failure: Option<SearchFailure> = None;
    let mut cooled_out = false;
    loop {
        let now = Instant::now();
        let Some(provider) = choose_random_provider(session_id, &tried, now) else {
            if last_failure.is_none() { cooled_out = true; }
            break;
        };
        tried.push(provider);
        match run_search_provider_bounded(&client, provider, query).await {
            Ok(results) => {
                remember_search_provider(session_id, provider);
                return Ok(render_web_search_results(provider, &results));
            }
            Err(failure) => {
                mark_provider_cooldown(provider, &failure, Instant::now());
                last_failure = Some(failure);
            }
        }
    }
    if let Some(failure) = last_failure { return Err(search_failure_error(query, failure)); }
    if cooled_out {
        return Err(HarDeepError::with_code("All web search providers are cooling down; try again later.", "WEB_SEARCH_COOLDOWN", 1));
    }
    Err(HarDeepError::with_code("No web search provider is configured. Set EXA_API_KEY, FIRECRAWL_API_KEY, PARALLEL_API_KEY, TAVILY_API_KEY, TINYFISH_API_KEY or PERPLEXITY_API_KEY to configure one.", "WEB_SEARCH_PROVIDER", 1))
}

// ── ToolContext / ToolRegistry ──────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalRequest { pub tool: String, pub args: Value, pub risk: String, pub reason: String, pub target: String, pub session_id: String }
#[derive(Debug, Clone, PartialEq)]
pub enum ApprovalDecision { AllowOnce, AllowExact, AllowSession, Deny }
impl ApprovalDecision {
    pub fn allowed(&self) -> bool { !matches!(self, ApprovalDecision::Deny) }
    pub fn from_str(s: &str) -> Self { match s { "allow_exact" => Self::AllowExact, "allow_session" => Self::AllowSession, "allow_once" | "allow" | "true" => Self::AllowOnce, _ => Self::Deny } }
}

#[derive(Clone)]
pub struct ToolContext {
    pub cancel: Option<Arc<AtomicBool>>,
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub session_id: String,
    pub turn_id: Option<String>,
    pub mode: String,
    pub trusted: bool,
    pub rules: Vec<ApprovalRule>,
    pub sandbox: SandboxConfig,
    pub env: BTreeMap<String, String>,
    pub platform: String,
    pub tasks: Option<Arc<TaskManager>>,
    pub evidence: EvidenceStore,
    pub memory: Option<Arc<MemoryStore>>,
    pub skills: Option<Arc<SkillStore>>,
    pub mcp: Option<Arc<crate::mcp::McpManager>>,
    pub multimodal: MultimodalConfig,
    pub plan: Arc<Mutex<Vec<Value>>>,
    pub checkpoint: Option<Arc<dyn Fn(PathBuf) + Send + Sync>>,
    pub note_change: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
    pub set_plan: Option<Arc<dyn Fn(Vec<Value>) + Send + Sync>>,
    pub approve: Option<ApproveFn>,
    pub spawn_subagent: Option<Arc<dyn Fn(String, String) -> BoxFuture<Result<String>> + Send + Sync>>,
    pub run_workflow: Option<Arc<dyn Fn(String, String) -> BoxFuture<Result<String>> + Send + Sync>>,
    pub max_subagent_depth: usize,
    pub depth: usize,
    pub allowed_tools: Option<Arc<HashSet<String>>>,
}
impl ToolContext {
    pub fn minimal(cwd: &Path, home: &Path, mode: &str) -> Self {
        Self { cancel: None, cwd: normalize_path(cwd), home: home.to_path_buf(), session_id: "ses_test".into(), turn_id: None, mode: mode.into(), trusted: true, rules: vec![], sandbox: SandboxConfig { enabled: false, ..Default::default() }, env: env_from_process(), platform: std::env::consts::OS.to_string(), tasks: Some(Arc::new(TaskManager::new(250_000))), evidence: EvidenceStore::new(None), memory: None, skills: None, mcp: None, multimodal: MultimodalConfig::default(), plan: Arc::new(Mutex::new(vec![])), checkpoint: None, note_change: None, set_plan: None, approve: None, spawn_subagent: None, run_workflow: None, max_subagent_depth: 1, depth: 0, allowed_tools: None }
    }
}

#[derive(Debug, Clone)]
pub enum ToolOutput { Text(String), Multimodal { text: String, images: Vec<String>, meta: Value } }
impl ToolOutput {
    pub fn text(&self) -> String { match self { ToolOutput::Text(s) => s.clone(), ToolOutput::Multimodal { text, .. } => text.clone() } }
    pub fn to_value(&self) -> Value { match self { ToolOutput::Text(s) => json!(s), ToolOutput::Multimodal { text, images, meta } => json!({"__multimodal": true, "text": text, "images": images, "meta": meta}) } }
    pub fn from_value(v: Value) -> Self { if v.get("__multimodal").and_then(Value::as_bool).unwrap_or(false) { ToolOutput::Multimodal { text: v.get("text").and_then(Value::as_str).unwrap_or("").into(), images: v.get("images").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default(), meta: v.get("meta").cloned().unwrap_or(Value::Null) } } else { ToolOutput::Text(v.as_str().map(String::from).unwrap_or_else(|| v.to_string())) } }
}

#[derive(Clone)]
pub struct ToolDef {
    pub name: String,
    pub pack: String,
    pub risk: String,
    pub description: String,
    pub parameters: Value,
    pub execute: ToolFn,
}
#[derive(Clone, Default)]
pub struct ToolRegistry {
    tools: Arc<BTreeMap<String, ToolDef>>,
}
impl ToolRegistry {
    pub fn new(defs: Vec<ToolDef>) -> Self {
        let mut map = BTreeMap::new();
        for d in defs { map.insert(d.name.clone(), d); }
        Self { tools: Arc::new(map) }
    }
    pub fn register(&mut self, def: ToolDef, override_existing: bool) -> Result<()> {
        let mut map = (*self.tools).clone();
        if map.contains_key(&def.name) && !override_existing { return Err(HarDeepError::new(format!("Duplicate tool: {}", def.name))); }
        map.insert(def.name.clone(), def);
        self.tools = Arc::new(map);
        Ok(())
    }
    pub fn unregister(&mut self, name: &str) -> bool {
        let mut map = (*self.tools).clone();
        let removed = map.remove(name).is_some();
        self.tools = Arc::new(map);
        removed
    }
    pub fn has(&self, name: &str) -> bool { self.tools.contains_key(name) }
    pub fn get(&self, name: &str) -> Option<ToolDef> { self.tools.get(name).cloned() }
    fn enabled(def: &ToolDef, pack: &str) -> bool {
        let p = pack.trim();
        if def.pack == "mcp" { return true; }
        if p == "all" { return true; }
        if def.pack == "core" { return p == "core" || p.starts_with("core+"); }
        tool_pack_allows_extra(p, &def.name)
    }
    pub fn names(&self, pack: &str) -> Vec<String> { self.tools.values().filter(|d| Self::enabled(d, pack)).map(|d| d.name.clone()).collect() }
    pub fn enabled_names(&self, pack: &str) -> HashSet<String> { self.names(pack).into_iter().collect() }
    pub fn describe(&self, pack: &str) -> Vec<Value> { self.tools.values().filter(|d| Self::enabled(d, pack)).map(|d| json!({"name": d.name, "pack": d.pack, "risk": d.risk})).collect() }
    pub fn specs(&self, pack: &str) -> Vec<Value> {
        self.tools.values().filter(|d| Self::enabled(d, pack)).map(|d| json!({"type": "function", "function": {"name": d.name, "description": d.description, "parameters": d.parameters}})).collect()
    }
    pub async fn execute(&self, name: &str, raw_args: &Value, ctx: &ToolContext) -> Result<ToolOutput> {
        let Some(def) = self.tools.get(name).cloned() else { return Err(HarDeepError::with_code(format!("Unknown tool: {name}"), "UNKNOWN_TOOL", 1)); };
        if let Some(allowed) = &ctx.allowed_tools { if !allowed.contains(name) { return Err(HarDeepError::with_code(format!("Tool \"{name}\" is not enabled for this session's tool pack"), "PERMISSION_DENIED", 3)); } }
        let args: Value = match raw_args {
            Value::Null => json!({}),
            Value::String(s) if s.is_empty() => json!({}),
            Value::String(s) => serde_json::from_str(s).map_err(|e| HarDeepError::with_code(format!("Invalid JSON arguments for {name}: {e}"), "INVALID_JSON", 1))?,
            other => other.clone(),
        };
        if !args.is_object() { return Err(HarDeepError::with_code(format!("Arguments for {name} must be a JSON object"), "INVALID_ARGS", 1)); }
        let decision = decide_policy(&ctx.mode, &def.risk, name, &args, &ctx.rules);
        if decision.decision == "deny" { return Err(HarDeepError::with_code(format!("{name}: {}", decision.reason), "PERMISSION_DENIED", 3)); }
        if decision.decision == "ask" {
            let Some(approve) = &ctx.approve else { return Err(HarDeepError::with_code(format!("{name} needs approval ({}), but no interactive approver is available. Use full-auto, pass --yolo, or add an approval rule.", decision.reason), "PERMISSION_DENIED", 3)); };
            let res = approve(ApprovalRequest { tool: name.into(), args: args.clone(), risk: def.risk.clone(), reason: decision.reason.clone(), target: tool_target(name, &args), session_id: ctx.session_id.clone() }).await;
            if !res.allowed() { return Err(HarDeepError::with_code(format!("Approval denied for {name}."), "PERMISSION_DENIED", 3)); }
        }
        (def.execute)(args, ctx.clone()).await
    }
}

fn text_tool(name: &str, pack: &str, risk: &str, description: &str, parameters: Value, f: fn(&Value, &ToolContext) -> Result<String>) -> ToolDef {
    let name_owned = name.to_string();
    ToolDef { name: name.into(), pack: pack.into(), risk: risk.into(), description: description.into(), parameters, execute: Arc::new(move |args, ctx| { let name = name_owned.clone(); Box::pin(async move { f(&args, &ctx).map(ToolOutput::Text) }) }) }
}
fn schema(properties: Value, required: Vec<&str>) -> Value { json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false}) }

pub fn create_default_registry() -> ToolRegistry {
    let mut defs = vec![
        text_tool("read_file", "core", "read", "Read a UTF-8 text file from the workspace with line numbers. Use start_line/end_line to page through large files (max 2000 lines per call).", schema(json!({"path": {"type": "string"}, "start_line": {"type": "integer", "minimum": 1}, "end_line": {"type": "integer", "minimum": 1}}), vec!["path"]), read_file_tool),
        text_tool("write_file", "core", "write", "Create or overwrite a workspace file. A pre-image is checkpointed for rewind. Prefer edit_file for existing files.", schema(json!({"path": {"type": "string"}, "content": {"type": "string"}}), vec!["path", "content"]), write_file_tool),
        text_tool("edit_file", "core", "write", "Replace an exact string in a workspace file. old_string must match once unless replace_all is true. Checkpointed for rewind.", schema(json!({"path": {"type": "string"}, "old_string": {"type": "string"}, "new_string": {"type": "string"}, "replace_all": {"type": "boolean"}}), vec!["path", "old_string", "new_string"]), edit_file_tool),
        text_tool("glob", "core", "read", "Find workspace files by glob pattern (e.g. \"**/*.rs\", \"src/**/*.test.js\"). Patterns without \"/\" match at any depth. Ignores node_modules, .git and build output.", schema(json!({"pattern": {"type": "string"}, "path": {"type": "string"}}), vec!["pattern"]), glob_tool),
        text_tool("grep", "core", "read", "Search workspace text files with a regular expression. Returns path:line: text. Use include (e.g. \"*.rs\") and path to narrow results.", schema(json!({"pattern": {"type": "string"}, "path": {"type": "string"}, "include": {"type": "string"}, "ignore_case": {"type": "boolean"}, "max_matches": {"type": "integer"}}), vec!["pattern"]), grep_tool),
        text_tool("list_dir", "extra", "read", "List direct entries of a workspace directory.", schema(json!({"path": {"type": "string"}}), vec![]), list_dir_tool),
    ];
    // bash
    defs.push(ToolDef {
        name: "bash".into(), pack: "core".into(), risk: "exec".into(),
        description: "Run a shell command in the workspace. The OS sandbox is applied when available. Use background=true for long builds/servers, then task_output and task_stop. Use this for git as well when needed.".into(),
        parameters: schema(json!({"command": {"type": "string"}, "timeout_ms": {"type": "integer"}, "background": {"type": "boolean"}, "label": {"type": "string"}}), vec!["command"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let command = args.get("command").and_then(Value::as_str).unwrap_or("").to_string();
            if command.trim().is_empty() { return Err(HarDeepError::with_code("\"command\" must be a non-empty string", "INVALID_ARGS", 1)); }
            if command.chars().count() > 100_000 { return Err(HarDeepError::with_code("Command is too long", "INVALID_ARGS", 1)); }
            let timeout_ms = args.get("timeout_ms").and_then(Value::as_u64).unwrap_or(120_000).clamp(1000, 1_800_000);
            let background = args.get("background").and_then(Value::as_bool).unwrap_or(false);
            let spec = build_sandboxed_command(&command, &ctx.cwd, &ctx.sandbox);
            let env = tool_shell_env(&ctx.env);
            let sandbox_tag = if spec.sandboxed { format!("sandbox {} · network {}", spec.backend, if spec.network { "on" } else { "off" }) } else { format!("sandbox off ({})", spec.reason.clone().unwrap_or_default()) };
            if background {
                let Some(tasks) = &ctx.tasks else { return Err(HarDeepError::new("Background tasks are not available in this host")); };
                let label = args.get("label").and_then(Value::as_str).map(String::from);
                let task = tasks.spawn_bash(&command, &ctx.cwd, &spec, &env, Some(ctx.session_id.clone()), label);
                return Ok(ToolOutput::Text(format!("Started background task {} ({sandbox_tag}).\nUse task_output({{task_id:\"{}\", wait_ms:30000}}) to wait/read, task_stop({{task_id:\"{}\"}}) to stop.", task.id, task.id, task.id)));
            }
            let res = run_shell_command(&spec.file, &spec.args, &ctx.cwd, &env, timeout_ms, 120_000, ctx.cancel.clone()).await?;
            if res.cancelled { return Err(HarDeepError::with_code("Cancelled by user", "ABORTED", 130)); }
            let mut footer = Vec::new();
            if res.timed_out { footer.push(format!("timed out after {timeout_ms}ms")); }
            if let Some(c) = res.exit_code { footer.push(format!("exit {c}")); } else if let Some(s) = &res.signal { footer.push(format!("signal {s}")); }
            footer.push(format_duration(res.duration_ms as f64)); footer.push(sandbox_tag);
            if let Some(e) = &res.error { footer.push(e.clone()); }
            let body = res.output.trim_end();
            Ok(ToolOutput::Text(format!("{body}{}[{}]", if body.is_empty() { "" } else { "\n\n" }, footer.join(" · "))))
        })),
    });
    defs.push(ToolDef {
        name: "task_output".into(), pack: "core".into(), risk: "read".into(),
        description: "Wait up to wait_ms for a background task and read its output. Use wait_ms=0 to peek without waiting.".into(),
        parameters: schema(json!({"task_id": {"type": "string"}, "wait_ms": {"type": "integer"}}), vec!["task_id"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let id = args.get("task_id").and_then(Value::as_str).unwrap_or("").to_string();
            if id.is_empty() { return Err(HarDeepError::with_code("\"task_id\" is required", "INVALID_ARGS", 1)); }
            let tasks = ctx.tasks.as_ref().ok_or_else(|| HarDeepError::new("Task manager is not available"))?;
            if tasks.get(&id).is_none() { return Err(HarDeepError::with_code(format!("Unknown task: {id}"), "UNKNOWN_TASK", 1)); }
            let wait_ms = args.get("wait_ms").and_then(Value::as_u64).unwrap_or(30_000).min(120_000);
            let task = tokio::select! {
                t = tasks.wait(&id, wait_ms) => t.ok_or_else(|| HarDeepError::with_code(format!("Unknown task: {id}"), "UNKNOWN_TASK", 1))?,
                _ = wait_cancel(ctx.cancel.clone()) => return Err(HarDeepError::with_code("Cancelled by user", "ABORTED", 130)),
            };
            let output = tasks.output_of(&id);
            let count = output.chars().count();
            let shown = if count > 20_000 { let tail: String = output.chars().skip(count - 20_000).collect(); format!("[showing last 20000 of {count} chars]\n{tail}") } else { output };
            Ok(ToolOutput::Text(format!("[task {} · {}{} · {}]\n{}", task.id, task.status, task.exit_code.map(|c| format!(" · exit {c}")).unwrap_or_default(), format_duration((task.ended_at.unwrap_or(now_ms() as u64).saturating_sub(task.started_at)) as f64), if shown.is_empty() { if task.status == "running" { "(no output yet; task is still running)" } else { "(no output)" } } else { &shown })))
        })),
    });
    defs.push(text_tool("task_stop", "core", "exec", "Stop a running background task and its child processes.", schema(json!({"task_id": {"type": "string"}}), vec!["task_id"]), |args, ctx| {
        let id = args.get("task_id").and_then(Value::as_str).unwrap_or("").to_string();
        if id.is_empty() { return Err(HarDeepError::with_code("\"task_id\" is required", "INVALID_ARGS", 1)); }
        let tasks = ctx.tasks.as_ref().ok_or_else(|| HarDeepError::new("Task manager is not available"))?;
        let task = tasks.stop(&id).ok_or_else(|| HarDeepError::with_code(format!("Unknown task: {id}"), "UNKNOWN_TASK", 1))?;
        Ok(if task.status == "running" { format!("Sent SIGTERM to task {id}.") } else { format!("Task {id} is already {}.", task.status) })
    }));
    defs.push(text_tool("evidence_recall", "core", "read", "Retrieve full text of a capsuled or deduplicated tool output by evidence id (ev_…). Search with query (regex) or page with offset/limit.", schema(json!({"id": {"type": "string"}, "query": {"type": "string"}, "offset": {"type": "integer"}, "limit": {"type": "integer"}, "max_chars": {"type": "integer"}}), vec!["id"]), |args, ctx| {
        let id = args.get("id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if id.is_empty() { return Err(HarDeepError::with_code("\"id\" is required (for example \"ev_0123456789abcdef\")", "INVALID_ARGS", 1)); }
        let max_chars = args.get("max_chars").and_then(Value::as_u64).unwrap_or(10_000).clamp(1000, 16_000) as usize;
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(120).clamp(1, 400) as usize;
        let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(1).max(1) as usize;
        let result = ctx.evidence.recall(&id, args.get("query").and_then(Value::as_str).unwrap_or(""), offset, limit, max_chars).ok_or_else(|| HarDeepError::with_code(format!("Unknown evidence id: {id}"), "UNKNOWN_EVIDENCE", 1))?;
        let header = if result.mode == "search" { format!("[evidence {id} · search /{}/ · {} matching context lines · {} total lines]", result.query.clone().unwrap_or_default(), result.matches.unwrap_or(0), result.total_lines) } else { format!("[evidence {id} · lines from {offset} · {} total lines · {} chars]", result.total_lines, result.total_chars) };
        let tail = if result.mode == "page" && !result.truncated { format!("\n[more: evidence_recall({{id:\"{id}\", offset:{}}})]", offset + limit) } else if result.truncated { "\n[excerpt truncated; narrow with query or offset]".into() } else { String::new() };
        Ok(format!("{header}\n{}{tail}", result.text))
    }));
    defs.push(text_tool("update_plan", "core", "meta", "Record or update a short task plan. Use for multi-step work; keep steps concrete and mark progress honestly.", schema(json!({"items": {"type": "array", "items": {"type": "object", "properties": {"step": {"type": "string"}, "status": {"type": "string", "enum": ["pending", "in_progress", "completed"]}}, "required": ["step"]}}}), vec!["items"]), |args, ctx| {
        let items = args.get("items").and_then(Value::as_array).ok_or_else(|| HarDeepError::with_code("\"items\" must be an array of {step, status}", "INVALID_ARGS", 1))?;
        if items.len() > 40 { return Err(HarDeepError::with_code("Plan has too many items (max 40)", "INVALID_ARGS", 1)); }
        let mut clean = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let step = item.get("step").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if step.is_empty() { return Err(HarDeepError::with_code(format!("Plan item {} is missing \"step\"", i + 1), "INVALID_ARGS", 1)); }
            let status = item.get("status").and_then(Value::as_str).unwrap_or("pending").to_string();
            if !["pending", "in_progress", "completed"].contains(&status.as_str()) { return Err(HarDeepError::with_code(format!("Plan item {} has invalid status \"{status}\"", i + 1), "INVALID_ARGS", 1)); }
            clean.push(json!({"step": step.chars().take(300).collect::<String>(), "status": status}));
        }
        if let Some(cb) = &ctx.set_plan { cb(clean.clone()); } else { *ctx.plan.lock().unwrap() = clean.clone(); }
        let rendered = clean.iter().map(|it| format!("{} {}", match it["status"].as_str().unwrap_or("pending") { "completed" => "[x]", "in_progress" => "[~]", _ => "[ ]" }, it["step"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n");
        Ok(format!("Plan saved ({} items):\n{rendered}", clean.len()))
    }));
    defs.push(text_tool("memory_write", "extra", "write", "Save a durable preference, correction, or project fact for future sessions. Keep it short and self-contained.", schema(json!({"content": {"type": "string"}, "scope": {"type": "string", "enum": ["project", "user"]}, "tags": {"type": "array", "items": {"type": "string"}}}), vec!["content"]), |args, ctx| {
        let content = args.get("content").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if content.is_empty() { return Err(HarDeepError::with_code("\"content\" must be a non-empty string", "INVALID_ARGS", 1)); }
        if content.chars().count() > 4000 { return Err(HarDeepError::with_code("Memory entry is too long (max 4000 chars)", "INVALID_ARGS", 1)); }
        let memory = ctx.memory.as_ref().ok_or_else(|| HarDeepError::new("Memory store is unavailable"))?;
        if !ctx.trusted && args.get("scope").and_then(Value::as_str) == Some("project") { return Err(HarDeepError::new("Project memory requires a trusted workspace")); }
        let scope = match args.get("scope").and_then(Value::as_str) { Some("project") => "project", Some("user") => "user", _ => if ctx.trusted { "project" } else { "user" } };
        let tags: Vec<String> = args.get("tags").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).take(8).map(|s| s.chars().take(32).collect()).collect()).unwrap_or_default();
        let entry = memory.add(&content, scope, &tags, Some(&ctx.cwd), &ctx.home)?;
        Ok(format!("Remembered {} in {scope} memory: {}", entry.id, truncate_end(&content.split_whitespace().collect::<Vec<_>>().join(" "), 180, "…")))
    }));
    defs.push(text_tool("memory_read", "extra", "read", "List saved memory entries, optionally filtered by a query.", schema(json!({"query": {"type": "string"}}), vec![]), |args, ctx| {
        let memory = ctx.memory.as_ref().ok_or_else(|| HarDeepError::new("Memory store is unavailable"))?;
        let entries = memory.list(Some(&ctx.cwd), &ctx.home, args.get("query").and_then(Value::as_str).unwrap_or(""), ctx.trusted)?;
        if entries.is_empty() { return Ok(if let Some(q) = args.get("query").and_then(Value::as_str) { format!("No memory entries matched \"{q}\".") } else { "Memory is empty.".into() }); }
        let lines: Vec<String> = entries.iter().take(80).map(|e| format!("- [{}] ({}) {}", e.id, e.scope, truncate_end(&e.content.split_whitespace().collect::<Vec<_>>().join(" "), 320, "…"))).collect();
        Ok(format!("{}{}", lines.join("\n"), if entries.len() > 80 { format!("\n[{} more entries not shown]", entries.len() - 80) } else { String::new() }))
    }));
    if web_search_enabled() {
        defs.push(ToolDef {
            name: "web_search".into(), pack: "extra".into(), risk: "network".into(),
            description: format!("Search the web using the configured search integration. Use this for current information beyond knowledge cutoff, recent events or releases, or finding sources when you do not already have a URL. The current year is {}. Use this year when searching for recent information or current events. Returns titles, URLs, publication dates and snippets; use web_fetch to read a promising result in full.", current_year()),
            parameters: schema(json!({"query": {"type": "string"}}), vec!["query"]),
            execute: Arc::new(|args, ctx| Box::pin(async move {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                tokio::select! {
                    r = web_search_query(&query, &ctx.session_id) => r.map(ToolOutput::Text),
                    _ = wait_cancel(ctx.cancel.clone()) => Err(HarDeepError::with_code("Cancelled by user", "ABORTED", 130)),
                }
            })),
        });
    }
    defs.push(ToolDef {
        name: "web_fetch".into(), pack: "extra".into(), risk: "network".into(), description: "Fetch a public http(s) URL and return readable Markdown/text. Follows redirects across public hosts with per-hop SSRF checks, retries temporary failures briefly, keeps links, caches for 15 minutes and falls back to Jina Reader for blocked or JavaScript-heavy pages. Blocks localhost/private networks. Use for documentation or error references.".into(),
        parameters: schema(json!({"url": {"type": "string"}, "max_chars": {"type": "integer"}}), vec!["url"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let url = args.get("url").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if url.is_empty() { return Err(HarDeepError::with_code("\"url\" is required", "INVALID_ARGS", 1)); }
            let max_chars = args.get("max_chars").and_then(Value::as_u64).unwrap_or(12_000).clamp(1000, 30_000) as usize;
            tokio::select! {
                r = web_fetch_url(&url, max_chars, 30_000) => r.map(ToolOutput::Text),
                _ = wait_cancel(ctx.cancel.clone()) => Err(HarDeepError::with_code("Cancelled by user", "ABORTED", 130)),
            }
        })),
    });
    defs.push(text_tool("skill_read", "extra", "read", "Load the full instructions for an installed HarDeep skill by name.", schema(json!({"name": {"type": "string"}}), vec!["name"]), |args, ctx| {
        let name = args.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let re = Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$").unwrap();
        if !re.is_match(&name) { return Err(HarDeepError::with_code("\"name\" must be a simple skill name (letters, digits, dash, underscore)", "INVALID_ARGS", 1)); }
        let skills = ctx.skills.as_ref().ok_or_else(|| HarDeepError::new("Skills are unavailable in this host"))?;
        let skill = skills.get(&name).ok_or_else(|| HarDeepError::with_code(format!("Unknown skill \"{name}\""), "UNKNOWN_SKILL", 1))?;
        Ok(format!("[skill {}{}]\n{}", skill.name, if skill.description.is_empty() { String::new() } else { format!(" — {}", skill.description) }, skill.content))
    }));
    defs.push(ToolDef {
        name: "agent".into(), pack: "extra".into(), risk: "agent".into(), description: "Delegate a focused, self-contained investigation to a subagent. Roles: general, explorer (read-only), reviewer. Return a concise final report.".into(),
        parameters: schema(json!({"prompt": {"type": "string"}, "role": {"type": "string", "enum": ["general", "explorer", "reviewer"]}}), vec!["prompt"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if prompt.is_empty() { return Err(HarDeepError::with_code("\"prompt\" must be a non-empty string", "INVALID_ARGS", 1)); }
            if prompt.chars().count() > 20_000 { return Err(HarDeepError::with_code("Subagent prompt is too long (max 20000 chars)", "INVALID_ARGS", 1)); }
            let role = args.get("role").and_then(Value::as_str).filter(|r| ["general", "explorer", "reviewer"].contains(r)).unwrap_or("general").to_string();
            let spawn = ctx.spawn_subagent.as_ref().ok_or_else(|| HarDeepError::new("Subagents are not available in this host"))?;
            if ctx.depth >= ctx.max_subagent_depth { return Err(HarDeepError::with_code("Subagent depth limit reached; do this work directly", "DEPTH_LIMIT", 1)); }
            let text = spawn(prompt, role).await?;
            Ok(ToolOutput::Text(truncate_end(&text, 20_000, "\n[subagent output truncated]")))
        })),
    });
    defs.push(ToolDef {
        name: "workflow_run".into(), pack: "extra".into(), risk: "agent".into(), description: "Run a named HarDeep workflow with a task description. Returns the final step output.".into(),
        parameters: schema(json!({"name": {"type": "string"}, "task": {"type": "string"}}), vec!["name", "task"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let name = args.get("name").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let task = args.get("task").and_then(Value::as_str).unwrap_or("").trim().to_string();
            if name.is_empty() { return Err(HarDeepError::with_code("\"name\" is required", "INVALID_ARGS", 1)); }
            if task.is_empty() { return Err(HarDeepError::with_code("\"task\" is required", "INVALID_ARGS", 1)); }
            let run = ctx.run_workflow.as_ref().ok_or_else(|| HarDeepError::new("Workflows are not available in this host"))?;
            let text = run(name, task).await?;
            Ok(ToolOutput::Text(truncate_end(&text, 24_000, "\n[workflow output truncated]")))
        })),
    });
    defs.push(ToolDef {
        name: "read_image".into(), pack: "extra".into(), risk: "read".into(), description: "Load a workspace image (PNG/JPEG/WebP/GIF/BMP/TIFF/HEIC) and attach it to the conversation as a real multimodal image part so a vision-capable model can inspect it. Use this instead of read_file on images; for scanned text documents use ocr_document.".into(),
        parameters: schema(json!({"path": {"type": "string"}, "question": {"type": "string"}}), vec!["path"]),
        execute: Arc::new(|args, ctx| Box::pin(async move {
            let path = args.get("path").and_then(Value::as_str).unwrap_or("");
            let abs = resolve_inside_workspace(&ctx.cwd, path, true, "path")?;
            let meta = fs::metadata(&abs).map_err(|_| HarDeepError::with_code(format!("Image not found: {path}"), "ENOENT", 1))?;
            if !meta.is_file() { return Err(HarDeepError::with_code(format!("{path} is not a regular file"), "INVALID_ARGS", 1)); }
            let max_bytes = ctx.multimodal.max_image_bytes.clamp(100_000, 20_000_000);
            if meta.len() as usize > max_bytes { return Err(HarDeepError::with_code(format!("Image is too large ({} bytes > {max_bytes} byte limit). Resize or crop it first.", meta.len()), "IMAGE_TOO_LARGE", 1)); }
            let buf = fs::read(&abs)?;
            let mime = detect_image_mime(&buf, &abs.to_string_lossy()).ok_or_else(|| HarDeepError::with_code(format!("{path} is not a supported image (PNG, JPEG, WebP, GIF, BMP, TIFF, HEIC)"), "UNSUPPORTED_IMAGE", 1))?;
            let rel = abs.strip_prefix(&ctx.cwd).unwrap_or(&abs).to_string_lossy().replace('\\', "/");
            let data_url = format!("data:{mime};base64,{}", b64_encode(&buf));
            let question = args.get("question").and_then(Value::as_str).map(|q| format!(" Question: {}", q.trim())).unwrap_or_default();
            let text = format!("[image loaded: {rel} · {mime} · {} bytes]{question}", meta.len());
            Ok(ToolOutput::Multimodal { text, images: vec![data_url], meta: json!({"path": rel, "mimeType": mime, "bytes": meta.len()}) })
        })),
    });
    defs.push(text_tool("ocr_document", "extra", "read", "Extract text from a document or image: UTF-8 text files directly, PDF text layers with pdftotext, and images/scans with macOS Vision or tesseract OCR. Use optional pages like \"1-3,5\" for PDFs.", schema(json!({"path": {"type": "string"}, "pages": {"type": "string"}}), vec!["path"]), |args, ctx| {
        let path = args.get("path").and_then(Value::as_str).unwrap_or("");
        ocr_document(path, ctx)
    }));
    let mut reg = ToolRegistry::new(defs);
    reg
}

// MCP resource bridge tools are only registered when at least one MCP server is
// connected, acting as part of the always-on MCP pack without costing tokens
// when MCP is unused.
pub fn register_mcp_resource_tools(reg: &mut ToolRegistry) {
    for (name, desc, props, required) in [
        ("mcp_list_resources", "List resources exposed by configured MCP servers.", json!({"server": {"type": "string"}}), vec![]),
        ("mcp_read_resource", "Read a resource from a configured MCP server by URI.", json!({"uri": {"type": "string"}, "server": {"type": "string"}}), vec!["uri"]),
    ] {
        let n = name.to_string();
        let def = ToolDef {
            name: name.into(), pack: "mcp".into(), risk: "read".into(), description: desc.into(), parameters: schema(props, required),
            execute: Arc::new(move |args, ctx| {
                let n = n.clone();
                Box::pin(async move {
                    let mcp = ctx.mcp.clone().ok_or_else(|| HarDeepError::new("MCP manager is unavailable"))?;
                    if n == "mcp_list_resources" {
                        let resources = mcp.list_resources(args.get("server").and_then(Value::as_str)).await;
                        if resources.is_empty() { return Ok(ToolOutput::Text("No MCP resources available.".into())); }
                        Ok(ToolOutput::Text(resources.iter().map(|r| format!("{} · {} · {}", r.server, r.uri, r.name)).collect::<Vec<_>>().join("\n")))
                    } else {
                        let uri = args.get("uri").and_then(Value::as_str).unwrap_or("");
                        if uri.is_empty() { return Err(HarDeepError::with_code("\"uri\" is required", "INVALID_ARGS", 1)); }
                        let contents = mcp.read_resource(uri, args.get("server").and_then(Value::as_str)).await?;
                        let texts: Vec<String> = contents.iter().map(|c| c.get("text").and_then(Value::as_str).map(String::from).unwrap_or_else(|| c.to_string())).collect();
                        Ok(ToolOutput::Text(texts.join("\n")))
                    }
                })
            }),
        };
        let _ = reg.register(def, true);
    }
}

#[cfg(test)]
mod web_fetch_unit_tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn web_fetch_cache_hit_and_jina_parser() {
        clear_web_cache();
        let url = url::Url::parse("https://example.com/a#fragment").unwrap();
        web_cache_put(&url, "URL: https://example.com/a\nStatus: 200", "cached text");
        let (head, text, age) = web_cache_get(&url).unwrap();
        assert!(head.contains("Status: 200") && text == "cached text" && age.as_secs() < 5);
        assert_eq!(web_cache_len(), 1);
        clear_web_cache();

        let body = "Title: Example\nURL Source: https://example.com\n\nMarkdown Content:\n# Example\n\nThis is a long enough extracted page body for the Jina reader parser.\n";
        assert_eq!(parse_jina_markdown(body).unwrap(), "# Example\n\nThis is a long enough extracted page body for the Jina reader parser.");
        assert!(parse_jina_markdown("Loading...").is_none());
        assert!(parse_jina_markdown("Markdown Content:\nshort").is_none());
    }

    #[test]
    fn web_fetch_thin_html_fallback_only_for_scripted_shells() {
        // JSON and complete small static pages must return immediately without Jina.
        assert!(!is_thin_html_page(false, "{\"uuid\":\"d3a22616\"}", "{\"uuid\":\"d3a22616\"}"));
        assert!(!is_thin_html_page(false, "", ""));
        assert!(!is_thin_html_page(true, "# Example Domain\n\nThis domain is for use in documentation examples without needing permission. This is not a service; avoid relying on it for testing and monitoring purposes.", "<html><body><p>This domain is for use in documentation examples without needing permission. This is not a service; avoid relying on it for testing and monitoring purposes.</p><script src=/s.js></script></body></html>"));
        // A near-empty HTML shell with scripts is the only case worth a reader fallback.
        assert!(is_thin_html_page(true, "Loading...", "<html><head><script src=\"/app.js\"></script></head><body><div id=\"root\"></div></body></html>"));
        assert!(is_thin_html_page(true, "Please enable JavaScript", "<html><body><script>boot()</script></body></html>"));
        assert!(is_thin_html_page(true, "   ", "<html><body></body></html>"));
    }

    #[test]
    fn web_fetch_human_verification_and_retry_after_date() {
        let headers = reqwest::header::HeaderMap::new();
        assert!(is_human_verification(&headers, "<html><head><title>Just a moment...</title></head></html>"));
        assert!(is_human_verification(&headers, "<div id=\"challenge-platform\"></div>"));
        assert!(is_human_verification(&headers, "## Performing security verification\nThis website uses a security service to protect against malicious bots."));
        assert!(!is_human_verification(&headers, "<h1>Documentation</h1><p>Normal page</p>"));
        assert_eq!(parse_retry_after_secs("12"), Some(12));
        assert!(parse_retry_after_secs("Wed, 21 Oct 2015 07:28:00 GMT").is_some());
    }

    #[tokio::test]
    async fn web_fetch_retries_transient_status_with_bounded_policy() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            for i in 0..3 {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let _ = socket.read(&mut buf).await;
                let resp = if i < 2 {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                };
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });
        fn fast_policy(status: u16, attempt: usize, _retry_after: Option<u64>) -> Option<Duration> {
            (matches!(status, 429 | 502 | 503 | 504) && attempt < 2).then(|| Duration::from_millis(10))
        }
        crate::provider::install_crypto();
        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let url = url::Url::parse(&format!("http://{addr}/")).unwrap();
        let got = get_with_policy(&client, &url, Instant::now() + Duration::from_secs(2), fast_policy).await.unwrap();
        assert_eq!(got.resp.status().as_u16(), 200);
        assert_eq!(got.attempts, 3);
        let body = read_body_capped(got.resp, 64).await.unwrap();
        assert_eq!(body, b"ok");
    }
}

#[cfg(test)]
mod web_search_unit_tests {
    use super::*;

    #[test]
    fn parses_opencode_style_provider_results_and_renders_markdown() {
        let exa = "Title: Rust Programming Language\nURL: https://rust-lang.org/\nPublished: N/A\nHighlights:\nRust is fast and reliable.\n\n---\n\nTitle: Cargo\nURL: https://doc.rust-lang.org/cargo/\nPublished: 2026-01-02T00:00:00.000Z\nText:\nThe Cargo package manager.";
        let results = parse_exa_results(exa);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].url, "https://rust-lang.org/");
        assert_eq!(results[0].title.as_deref(), Some("Rust Programming Language"));
        assert!(results[0].published.is_none());
        assert_eq!(results[1].published.as_deref(), Some("2026-01-02T00:00:00.000Z"));
        assert_eq!(results[1].content.as_deref(), Some("The Cargo package manager."));

        let firecrawl = r#"{"success":true,"data":{"web":[{"url":"https://example.com/a","title":"A","description":"snippet a"},{"url":"https://example.com/b","title":null}]}}"#;
        let f = parse_firecrawl_results(firecrawl);
        assert_eq!(f.len(), 2); assert_eq!(f[0].content.as_deref(), Some("snippet a")); assert!(f[1].title.is_none());

        let parallel = serde_json::json!({"structuredContent":{"results":[{"url":"https://p.example/","title":" Parallel ","publish_date":"2026-02-03","excerpts":["one","two"]}]}});
        let p = parse_parallel_results(&parallel);
        assert_eq!(p.len(), 1); assert_eq!(p[0].title.as_deref(), Some("Parallel")); assert_eq!(p[0].content.as_deref(), Some("one\ntwo"));
        let parallel_text = serde_json::json!({"content":[{"type":"text","text":"{\"results\":[{\"url\":\"https://t.example/\",\"title\":\"T\",\"excerpts\":[\"x\"]}]}"}]});
        assert_eq!(parse_parallel_results(&parallel_text)[0].url, "https://t.example/");

        let tavily = r#"{"results":[{"title":"Tavily hit","url":"https://tavily.example/","content":"tavily content"}]}"#;
        assert_eq!(parse_json_results_text(tavily, "results", "content", None)[0].content.as_deref(), Some("tavily content"));
        let perplexity = r#"{"results":[{"title":"Pplx","url":"https://pplx.example/","snippet":"snippet","date":"2026-03-04"}]}"#;
        let pp = parse_json_results_text(perplexity, "results", "snippet", Some("date"));
        assert_eq!(pp[0].published.as_deref(), Some("2026-03-04"));

        let rendered = render_web_search_results("exa", &results);
        assert!(rendered.contains("Web search results via Exa (exa):"), "{rendered}");
        assert!(rendered.contains("## [Cargo](https://doc.rust-lang.org/cargo/)") && rendered.contains("Published: 2026-01-02T00:00:00.000Z"), "{rendered}");
        assert!(rendered.contains("The Cargo package manager."), "{rendered}");
        assert_eq!(render_web_search_results("exa", &[]), "No search results found. Please try a different query.");

        // MCP streamable HTTP responses arrive as SSE frames; plain JSON (Parallel) also works.
        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"hello\"}]}}";
        let parsed = parse_mcp_message(sse).unwrap();
        assert_eq!(mcp_result_text(&parsed), Some("hello"));
        let err = parse_mcp_message("data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"isError\":true,\"content\":[{\"type\":\"text\",\"text\":\"flare\"}]}}").unwrap_err();
        assert!(err.mcp_tool_error && err.message.contains("flare"), "{err:?}");
    }

    #[test]
    fn search_cooldowns_and_selection_follow_opencode_policy() {
        assert_eq!(parse_retry_after_duration("60"), Some(Duration::from_secs(60)));
        assert_eq!(parse_retry_after_duration(""), None);
        assert_eq!(parse_retry_after_duration("not-a-date"), None);

        let rate = SearchFailure { message: "Web search rate limited (HTTP 429)".into(), status: Some(429), retry_after: Some(Duration::from_secs(12)), mcp_tool_error: false };
        assert_eq!(search_cooldown_ms(&rate), Some(12_000));
        let rate_default = SearchFailure { retry_after: None, ..rate.clone() };
        assert_eq!(search_cooldown_ms(&rate_default), Some(WEB_SEARCH_RATE_LIMIT_COOLDOWN_MS));
        let quota = SearchFailure { message: "Web search request failed (HTTP 402)".into(), status: Some(402), retry_after: None, mcp_tool_error: false };
        assert_eq!(search_cooldown_ms(&quota), Some(WEB_SEARCH_FAILURE_COOLDOWN_MS));
        let mcp = SearchFailure { message: "Web search failed: x".into(), status: None, retry_after: None, mcp_tool_error: true };
        assert_eq!(search_cooldown_ms(&mcp), Some(WEB_SEARCH_FAILURE_COOLDOWN_MS));
        let plain = SearchFailure::simple("bad response");
        assert_eq!(search_cooldown_ms(&plain), None);

        // Keyless providers are available out of the box; Perplexity requires a key.
        for p in ["exa", "firecrawl", "parallel", "tavily", "tinyfish"] { assert!(search_provider_available(p), "{p} should be keyless available"); }
        if web_search_env("PERPLEXITY_API_KEY").is_none() { assert!(!search_provider_available("perplexity")); }
        assert!(!search_provider_available("nope"));

        clear_web_search_state();
        let now = Instant::now();
        let chosen = choose_random_provider("session-a", &[], now).expect("a provider");
        assert!(WEB_SEARCH_PROVIDERS.contains(&chosen));
        // The session keeps using its remembered provider until it fails.
        assert_eq!(choose_random_provider("session-a", &[], now), Some(chosen));
        // A tried provider is skipped for failover.
        let next = choose_random_provider("session-a", &[chosen], now).expect("a fallback provider");
        assert_ne!(next, chosen);
        clear_web_search_state();
    }
}
