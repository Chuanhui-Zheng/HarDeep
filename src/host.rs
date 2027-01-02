use crate::context::*;
use crate::core::*;
use crate::mcp::{mcp_tool_full_name, McpManager};
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use async_trait::async_trait;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

// ── session store ───────────────────────────────────────────────────────
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionMeta {
    pub id: String,
    #[serde(default = "d_untitled")] pub title: String,
    #[serde(default = "d_true_bool")] pub title_auto: bool,
    #[serde(default)] pub created_at: String,
    #[serde(default)] pub updated_at: String,
    #[serde(default)] pub cwd: String,
    #[serde(default)] pub provider: String,
    #[serde(default)] pub model: String,
    #[serde(default)] pub base_url: String,
    #[serde(default)] pub reasoning_effort: String,
    #[serde(default = "d_mode_s")] pub mode: String,
    #[serde(default = "d_pack_s")] pub tool_pack: String,
    #[serde(default)] pub parent_id: Option<String>,
    #[serde(default)] pub forked_from: Option<String>,
    #[serde(default)] pub archived: bool,
    #[serde(default)] pub depth: u32,
    #[serde(default)] pub spine: Option<Value>,
    #[serde(flatten)] pub extra: BTreeMap<String, Value>,
}
fn d_untitled() -> String { "Untitled session".into() }
fn d_true_bool() -> bool { true }
fn d_mode_s() -> String { "auto-edit".into() }
fn d_pack_s() -> String { "all".into() }
impl SessionMeta {
    pub fn spine_system(&self) -> String { self.spine.as_ref().and_then(|s| s.get("system")).and_then(Value::as_str).unwrap_or("").to_string() }
    pub fn plan(&self) -> Vec<Value> { self.extra.get("plan").and_then(Value::as_array).cloned().unwrap_or_default() }
    pub fn set_plan(&mut self, plan: Vec<Value>) { self.extra.insert("plan".into(), json!(plan)); }
    pub fn changes(&self) -> BTreeMap<String, String> { self.extra.get("changes").and_then(Value::as_object).map(|o| o.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default() }
    pub fn set_changes(&mut self, changes: &BTreeMap<String, String>) { self.extra.insert("changes".into(), json!(changes)); }
    pub fn last_request_usage(&self) -> Option<Value> { self.extra.get("lastRequestUsage").cloned().or_else(|| self.extra.get("lastUsage").cloned()) }
}
#[derive(Debug, Clone)]
pub struct SessionFile { pub id: String, pub meta: SessionMeta, pub events: Vec<Value>, pub dir: PathBuf }
pub struct SessionStore { pub home: PathBuf, pub root: PathBuf }
impl SessionStore {
    pub fn new(home: &Path) -> Self { let p = home_paths(home); Self { home: home.to_path_buf(), root: p.sessions } }
    pub fn validate_id(id: &str) -> Result<()> {
        if !Regex::new(r"^ses_[a-z0-9]{6,32}$").unwrap().is_match(id) { return Err(HarDeepError::with_code(format!("Invalid session id: {id}"), "INVALID_SESSION_ID", 1)); }
        Ok(())
    }
    pub fn dir_for(&self, id: &str) -> Result<PathBuf> { Self::validate_id(id)?; Ok(self.root.join(id)) }
    pub fn evidence_dir(&self, id: &str) -> PathBuf { self.root.join(id).join("evidence") }
    pub fn events_file(&self, id: &str) -> PathBuf { self.root.join(id).join("events.jsonl") }
    pub fn meta_file(&self, id: &str) -> PathBuf { self.root.join(id).join("meta.json") }
    pub fn context_file(&self, id: &str) -> PathBuf { self.root.join(id).join("context.json") }
    pub fn create(&self, cwd: &Path, provider: &str, model: &str, base_url: &str, effort: &str, mode: &str, tool_pack: &str, spine: Value, title: Option<String>, parent_id: Option<String>, forked_from: Option<String>, depth: u32) -> Result<SessionFile> {
        fs::create_dir_all(&self.root)?;
        let id = format!("ses_{}", random_id("", 8));
        let dir = self.dir_for(&id)?; fs::create_dir_all(&dir)?;
        let now = now_iso();
        let meta = SessionMeta { id: id.clone(), title: title.unwrap_or_else(d_untitled), title_auto: true, created_at: now.clone(), updated_at: now, cwd: normalize_path(cwd).to_string_lossy().to_string(), provider: provider.into(), model: model.into(), base_url: base_url.into(), reasoning_effort: effort.into(), mode: mode.into(), tool_pack: tool_pack.into(), parent_id, forked_from, archived: false, depth, spine: Some(spine), extra: { let mut m = BTreeMap::new(); m.insert("plan".into(), json!([])); m.insert("changes".into(), json!({})); m.insert("lastUsage".into(), Value::Null); m.insert("totals".into(), json!({"inputTokens":0,"outputTokens":0,"cachedTokens":0,"cacheMissTokens":0,"requests":0,"turns":0})); m } };
        self.write_meta(&meta)?;
        atomic_write(&self.events_file(&id), b"", 0o600)?;
        Ok(SessionFile { id, meta, events: vec![], dir })
    }
    fn write_meta(&self, meta: &SessionMeta) -> Result<()> { atomic_write(&self.meta_file(&meta.id), format!("{}\n", json_pretty(&serde_json::to_value(meta)?)).as_bytes(), 0o600) }
    pub fn load(&self, id: &str) -> Result<SessionFile> {
        let dir = self.dir_for(id)?;
        let meta_raw = fs::read_to_string(self.meta_file(id)).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { HarDeepError::with_code(format!("Session not found: {id}"), "SESSION_NOT_FOUND", 1) } else { HarDeepError::with_code(format!("Session metadata is unreadable for {id}: {e}"), "SESSION_CORRUPT", 1) })?;
        let meta: SessionMeta = serde_json::from_str(&meta_raw).map_err(|e| HarDeepError::with_code(format!("Session metadata is unreadable for {id}: {e}"), "SESSION_CORRUPT", 1))?;
        let raw = fs::read_to_string(self.events_file(id)).unwrap_or_default();
        let mut events = Vec::new();
        for line in raw.lines() {
            if line.trim().is_empty() { continue; }
            if let Ok(v) = serde_json::from_str::<Value>(line) {
                if v.get("type").and_then(Value::as_str) == Some("message") && v.get("message").and_then(|m| m.get("role")).and_then(Value::as_str).is_some() { events.push(v); }
            }
        }
        Ok(SessionFile { id: id.into(), meta, events, dir })
    }
    pub fn save_meta(&self, session: &mut SessionFile) -> Result<()> { session.meta.updated_at = now_iso(); self.write_meta(&session.meta) }
    pub fn append_message(&self, session: &mut SessionFile, message: Message, turn_id: Option<&str>) -> Result<Value> {
        let had_user = session.events.iter().any(|e| e.get("message").and_then(|m| m.get("role")).and_then(Value::as_str) == Some("user"));
        let event = json!({"type": "message", "id": format!("msg_{}", &random_id("", 5)[..10]), "ts": now_iso(), "turnId": turn_id, "message": serde_json::to_value(&message)?});
        let line = format!("{}\n", serde_json::to_string(&event)?);
        use std::io::Write;
        let mut f = fs::OpenOptions::new().create(true).append(true).open(self.events_file(&session.id))?;
        f.write_all(line.as_bytes())?;
        session.events.push(event.clone());
        if message.role == "user" && !had_user && session.meta.title_auto { session.meta.title = title_from_prompt(&message.content, 48); }
        self.save_meta(session)?;
        Ok(event)
    }
    pub fn messages(&self, session: &SessionFile) -> Vec<Message> {
        session.events.iter().filter_map(|e| e.get("message").cloned()).filter_map(|v| serde_json::from_value::<Message>(v).ok()).collect()
    }
    pub fn list(&self, include_archived: bool, cwd: Option<&Path>, parent_id: Option<Option<&str>>) -> Result<Vec<SessionMeta>> {
        let mut metas = Vec::new();
        let Ok(rd) = fs::read_dir(&self.root) else { return Ok(metas); };
        let cwd_norm = cwd.map(normalize_path);
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !Regex::new(r"^ses_[a-z0-9]{6,32}$").unwrap().is_match(&name) { continue; }
            let Ok(meta_raw) = fs::read_to_string(self.meta_file(&name)) else { continue; };
            let Ok(meta) = serde_json::from_str::<SessionMeta>(&meta_raw) else { continue; };
            if !include_archived && meta.archived { continue; }
            if let Some(c) = &cwd_norm { if normalize_path(Path::new(&meta.cwd)) != *c { continue; } }
            if let Some(pid) = parent_id { if meta.parent_id.as_deref() != pid { continue; } }
            metas.push(meta);
        }
        metas.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(metas)
    }
    pub fn latest(&self, cwd: &Path, include_archived: bool) -> Result<Option<SessionMeta>> { Ok(self.list(include_archived, Some(cwd), None)?.into_iter().next()) }
    pub fn rename(&self, session: &mut SessionFile, title: &str) -> Result<String> {
        let clean: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
        if clean.is_empty() { return Err(HarDeepError::with_code("Session title cannot be empty", "INVALID_TITLE", 1)); }
        session.meta.title = clean.clone(); session.meta.title_auto = false; self.save_meta(session)?; Ok(clean)
    }
    pub fn set_archived(&self, session: &mut SessionFile, archived: bool) -> Result<()> { session.meta.archived = archived; self.save_meta(session) }
    pub fn delete(&self, id: &str) -> Result<()> { let dir = self.dir_for(id)?; if dir.exists() { fs::remove_dir_all(dir)?; } Ok(()) }
    pub fn fork(&self, id: &str) -> Result<SessionFile> { self.fork_at_turn(id, None) }
    /// Fork a session. With `turn: Some(n)`, the copy keeps the transcript up to
    /// (but not including) user turn `n` — i.e. the state right before that user
    /// message — and drops later context/compaction state. `None` clones the full
    /// session. The original session is never modified.
    pub fn fork_at_turn(&self, id: &str, turn: Option<usize>) -> Result<SessionFile> {
        let orig = self.load(id)?;
        let keep = match turn {
            Some(t) => {
                let user_indices: Vec<usize> = orig.events.iter().enumerate().filter(|(_, e)| e.get("message").and_then(|m| m.get("role")).and_then(Value::as_str) == Some("user")).map(|(i, _)| i).collect();
                let Some(&idx) = user_indices.get(t) else { return Err(HarDeepError::with_code(format!("No user turn at index {t}"), "REWIND_INVALID", 1)); };
                idx
            }
            None => orig.events.len(),
        };
        let new_id = format!("ses_{}", random_id("", 8));
        let dir = self.dir_for(&new_id)?; fs::create_dir_all(&dir)?;
        let now = now_iso();
        let mut meta = orig.meta.clone();
        meta.id = new_id.clone(); meta.title = format!("{} (fork{})", orig.meta.title, turn.map(|t| format!(" @ turn {t}")).unwrap_or_default()); meta.title_auto = false; meta.created_at = now.clone(); meta.updated_at = now; meta.forked_from = Some(id.into()); meta.parent_id = orig.meta.parent_id.clone(); meta.archived = false;
        let kept = orig.events[..keep].to_vec();
        if turn.is_some() {
            let affected: HashSet<String> = orig.events[keep..].iter().filter_map(|e| e.get("turnId").and_then(Value::as_str).map(String::from)).collect();
            let remaining_turns = kept.iter().filter(|e| e.get("message").and_then(|m| m.get("role")).and_then(Value::as_str) == Some("user")).count();
            prune_removed_turn_stats(&mut meta, &affected, remaining_turns);
            meta.extra.insert("lastRequestUsage".into(), Value::Null);
            meta.extra.insert("lastUsage".into(), Value::Null);
        }
        self.write_meta(&meta)?;
        let content: String = kept.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|s| format!("{s}\n")).collect();
        atomic_write(&self.events_file(&new_id), content.as_bytes(), 0o600)?;
        if turn.is_none() && orig.dir.join("context.json").exists() { let _ = fs::copy(orig.dir.join("context.json"), dir.join("context.json")); }
        if orig.dir.join("evidence").exists() { let _ = copy_dir(&orig.dir.join("evidence"), &dir.join("evidence")); }
        Ok(SessionFile { id: new_id, meta, events: kept, dir })
    }
    pub fn save_context(&self, id: &str, state: &ContextState) -> Result<()> { atomic_write(&self.context_file(id), format!("{}\n", json_pretty(&serde_json::to_value(state)?)).as_bytes(), 0o600) }
    pub fn load_context(&self, id: &str) -> Option<ContextState> { read_json_file(&self.context_file(id)).ok().flatten().and_then(|v| serde_json::from_value(v).ok()) }
    pub fn truncate_messages(&self, session: &mut SessionFile, count: usize) -> Result<(usize, Option<String>)> {
        let keep = count.min(session.events.len());
        if keep == session.events.len() { return Ok((0, None)); }
        let backup_dir = session.dir.join("rewinds"); fs::create_dir_all(&backup_dir)?;
        let backup = backup_dir.join(format!("events-{}.jsonl", now_iso().replace([':', '.'], "-")));
        let all: String = session.events.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|s| format!("{s}\n")).collect();
        atomic_write(&backup, all.as_bytes(), 0o600)?;
        let kept = session.events[..keep].to_vec();
        let content: String = kept.iter().filter_map(|e| serde_json::to_string(e).ok()).map(|s| format!("{s}\n")).collect();
        atomic_write(&self.events_file(&session.id), content.as_bytes(), 0o600)?;
        let removed = session.events.len() - keep;
        session.events = kept; self.save_meta(session)?;
        Ok((removed, Some(backup.to_string_lossy().to_string())))
    }
}
/// Subtract the recorded usage of removed turns from session totals and drop
/// their assistantStats entries; remaining turns before per-turn stats existed
/// are preserved untouched.
fn prune_removed_turn_stats(meta: &mut SessionMeta, affected: &HashSet<String>, remaining_turns: usize) {
    if let Some(stats) = meta.extra.get_mut("assistantStats").and_then(Value::as_array_mut) {
        stats.retain(|e| e.get("turnId").and_then(Value::as_str).map(|t| !affected.contains(t)).unwrap_or(true));
    }
    let mut removed_usage = json!({"inputTokens":0u64,"outputTokens":0u64,"cachedTokens":0u64,"cacheMissTokens":0u64,"requests":0u64,"costUsd":0.0f64,"cacheSavedUsd":0.0f64});
    if let Some(map) = meta.extra.get_mut("turnStats").and_then(Value::as_object_mut) {
        let removed_keys: Vec<String> = map.keys().filter(|k| affected.contains(*k)).cloned().collect();
        for k in removed_keys {
            if let Some(v) = map.remove(&k) {
                for key in ["inputTokens", "outputTokens", "cachedTokens", "cacheMissTokens", "requests"] {
                    let cur = removed_usage.get(key).and_then(Value::as_u64).unwrap_or(0);
                    removed_usage[key] = json!(cur + v.get(key).and_then(Value::as_u64).unwrap_or(0));
                }
                for key in ["costUsd", "cacheSavedUsd"] {
                    let cur = removed_usage.get(key).and_then(Value::as_f64).unwrap_or(0.0);
                    removed_usage[key] = json!(cur + v.get(key).and_then(Value::as_f64).unwrap_or(0.0));
                }
            }
        }
    }
    if let Some(totals) = meta.extra.get_mut("totals").and_then(Value::as_object_mut) {
        for key in ["inputTokens", "outputTokens", "cachedTokens", "cacheMissTokens", "requests"] {
            let old = totals.get(key).and_then(Value::as_u64).unwrap_or(0);
            let removed = removed_usage.get(key).and_then(Value::as_u64).unwrap_or(0);
            totals.insert(key.into(), json!(old.saturating_sub(removed)));
        }
        for key in ["costUsd", "cacheSavedUsd"] {
            let old = totals.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            let removed = removed_usage.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            totals.insert(key.into(), json!((old - removed).max(0.0)));
        }
        totals.insert("turns".into(), json!(remaining_turns));
    } else if remaining_turns > 0 {
        meta.extra.insert("totals".into(), json!({"inputTokens":0,"outputTokens":0,"cachedTokens":0,"cacheMissTokens":0,"requests":0,"turns":remaining_turns,"costUsd":0.0,"cacheSavedUsd":0.0}));
    }
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for e in fs::read_dir(src)?.flatten() {
        let p = e.path(); let t = dst.join(e.file_name());
        if p.is_dir() { copy_dir(&p, &t)?; } else { fs::copy(&p, &t).map(|_| ())?; }
    }
    Ok(())
}

// ── host options & host ────────────────────────────────────────────────
#[derive(Debug, Clone, Default)]
pub struct HostOptions {
    pub cwd: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub trusted: Option<bool>,
    pub api_key: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub kind: Option<String>,
    pub effort: Option<String>,
    pub mode: Option<String>,
    pub theme: Option<String>,
    pub tool_pack: Option<String>,
    pub env: Option<BTreeMap<String, String>>,
}

pub type EventSink = Arc<dyn Fn(Value) + Send + Sync>;

pub struct Host {
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub options: HostOptions,
    pub env: BTreeMap<String, String>,
    trusted_flag: AtomicBool,
    config: Mutex<Config>,
    effective_mode: Mutex<String>,
    pub instructions_text: Mutex<String>,
    pub instructions_files: Mutex<Vec<String>>,
    pub store: SessionStore,
    pub memory: Arc<MemoryStore>,
    pub goals: GoalStore,
    pub skills: Mutex<Arc<SkillStore>>,
    pub workflows: Mutex<WorkflowManager>,
    pub checkpoints: CheckpointStore,
    pub approvals: Mutex<ApprovalBroker>,
    pub tasks: Arc<TaskManager>,
    registry: RwLock<ToolRegistry>,
    extensions: Mutex<ExtensionManager>,
    mcp: Mutex<Arc<McpManager>>,
    auth: Mutex<Value>,
    pub summary_cache: SummaryCache,
    selection: Mutex<Option<Selection>>,
    client: Mutex<Option<ChatClient>>,
    pub runtimes: Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<SessionRuntime>>>>,
    event_sink: Mutex<Option<EventSink>>,
    event_log: Mutex<Vec<Value>>,
    pub workflow_runs: Mutex<Vec<Value>>,
    /// Pi-style steering queue: messages submitted while a turn is running are
    /// injected as user messages at the next safe boundary (before the next model
    /// request), even though the SessionRuntime mutex is held by the active turn.
    steering: Mutex<HashMap<String, VecDeque<String>>>,
}

impl Host {
    pub async fn create(options: HostOptions) -> Result<Arc<Self>> {
        crate::provider::install_crypto();
        let cwd = normalize_path(options.cwd.as_deref().unwrap_or_else(|| Path::new(".")));
        let home = options.home.clone().map(|p| normalize_path(&p)).unwrap_or_else(|| hardeep_home(None));
        ensure_home(&home)?;
        let trusted = options.trusted.unwrap_or_else(|| is_trusted(&cwd, &home).unwrap_or(false));
        let mut raw = load_raw_user_config(&home)?;
        apply_overrides(&mut raw, &options);
        let cfg = normalize_config(&raw);
        validate_config(&cfg)?;
        let (instructions_text, instructions_files) = read_project_instructions(&cwd, trusted);
        let effective_mode = if trusted { cfg.mode.clone() } else { "plan".into() };
        let auth = read_auth(&home)?;
        let env = options.env.clone().unwrap_or_else(env_from_process);
        let memory = Arc::new(MemoryStore::new(&home));
        let goals = GoalStore::new(&home);
        let checkpoints = CheckpointStore::new(&home);
        let store = SessionStore::new(&home);
        let tasks = Arc::new(TaskManager::new(250_000));
        let summary_cache = SummaryCache::new(Some(home_paths(&home).summaries), cfg.cache.max_entries, cfg.cache.ttl_days, cfg.cache.summaries);
        let mut extensions = ExtensionManager::new(&home, &cwd, trusted);
        extensions.load(&cfg);
        let mut registry = create_default_registry();
        let mut servers = cfg.mcp.servers.clone();
        for (k, v) in &extensions.mcp_servers { servers.entry(k.clone()).or_insert_with(|| v.clone()); }
        let mcp = Arc::new(McpManager::start(&servers, &cwd).await);
        register_mcp_tools(&mut registry, &mcp, &mut extensions);
        let pack = if trusted { cfg.tool_pack.clone() } else { cfg.tool_pack.clone() };
        let skill_store = Arc::new(SkillStore::new(&home, &cwd, trusted, extensions.skill_dirs.clone()));
        let workflows = WorkflowManager::new(&home, &cwd, trusted);
        let host = Arc::new(Self {
            cwd, home, options: options.clone(), env,
            trusted_flag: AtomicBool::new(trusted), config: Mutex::new(cfg.clone()), effective_mode: Mutex::new(effective_mode),
            instructions_text: Mutex::new(instructions_text), instructions_files: Mutex::new(instructions_files), store, memory, goals, skills: Mutex::new(skill_store), workflows: Mutex::new(workflows), checkpoints,
            approvals: Mutex::new(ApprovalBroker::new()), tasks, registry: RwLock::new(registry), extensions: Mutex::new(extensions),
            mcp: Mutex::new(mcp), auth: Mutex::new(auth), summary_cache,
            selection: Mutex::new(None), client: Mutex::new(None), runtimes: Mutex::new(BTreeMap::new()),
            event_sink: Mutex::new(None), event_log: Mutex::new(Vec::new()), workflow_runs: Mutex::new(Vec::new()), steering: Mutex::new(HashMap::new()),
        });
        let _ = pack;
        host.refresh_route()?;
        Ok(host)
    }
    pub fn config(&self) -> Config { self.config.lock().unwrap().clone() }
    pub fn trusted(&self) -> bool { self.trusted_flag.load(Ordering::SeqCst) }
    pub fn effective_mode(&self) -> String { self.effective_mode.lock().unwrap().clone() }
    pub fn selection(&self) -> Option<Selection> { self.selection.lock().unwrap().clone() }
    pub fn client(&self) -> Option<ChatClient> { self.client.lock().unwrap().clone() }
    pub fn registry(&self) -> ToolRegistry { self.registry.read().unwrap().clone() }
    pub fn mcp(&self) -> Arc<McpManager> { self.mcp.lock().unwrap().clone() }
    pub fn extensions(&self) -> ExtensionManager { self.extensions.lock().unwrap().clone() }
    pub fn set_event_sink(&self, sink: Option<EventSink>) { *self.event_sink.lock().unwrap() = sink; }
    pub fn emit(&self, event: Value) {
        let mut ev = event;
        if ev.get("ts").is_none() { if let Some(o) = ev.as_object_mut() { o.insert("ts".into(), json!(now_ms() as u64)); } }
        self.event_log.lock().unwrap().push(ev.clone());
        let sink = self.event_sink.lock().unwrap().clone();
        if let Some(s) = sink { s(ev); }
    }
    pub fn events(&self) -> Vec<Value> { self.event_log.lock().unwrap().clone() }
    pub fn clear_events(&self) { self.event_log.lock().unwrap().clear(); }
    pub fn set_approval_handler(&self, handler: Arc<dyn Fn(ApprovalRequest) -> BoxFuture<ApprovalDecision> + Send + Sync>) { self.approvals.lock().unwrap().set_handler(handler); }
    pub fn approvals_broker(&self) -> ApprovalBroker { self.approvals.lock().unwrap().clone() }

    pub fn resolve_key(&self, provider_id: &str) -> String {
        if let Some(flag) = &self.options.api_key {
            if !flag.is_empty() {
                let active = self.options.provider.clone().or_else(|| self.selection().map(|s| s.provider)).unwrap_or_else(|| self.config().provider);
                if provider_id == active || provider_id == self.config().provider { return flag.clone(); }
            }
        }
        let cfg = self.config();
        resolve_api_key_with_env(provider_id, &cfg, &self.home, &self.env)
    }
    pub fn key_source(&self, provider_id: &str) -> &'static str {
        if let Some(flag) = &self.options.api_key {
            if !flag.is_empty() {
                let active = self.options.provider.clone().or_else(|| self.selection().map(|s| s.provider)).unwrap_or_else(|| self.config().provider);
                if provider_id == active || provider_id == self.config().provider { return "CLI flag"; }
            }
        }
        let cfg = self.config();
        let generic = format!("HARDEEP_{}_API_KEY", provider_id.to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>());
        if self.env.get(&generic).map(|v| !v.is_empty()).unwrap_or(false) { return "env"; }
        let kind = cfg.providers.get(provider_id).map(|p| p.kind.as_str()).unwrap_or("auto");
        let key_env = cfg.providers.get(provider_id).and_then(|p| p.api_key_env.clone()).unwrap_or_else(|| provider_kind_key_env(kind).to_string());
        if self.env.get(&key_env).map(|v| !v.is_empty()).unwrap_or(false) { return "env"; }
        let auth_has = self.auth.lock().unwrap()["providers"][provider_id]["apiKey"].as_str().map(|s| !s.is_empty()).unwrap_or(false);
        if auth_has { "auth.json" } else { "missing" }
    }
    pub fn refresh_route(&self) -> Result<()> {
        let cfg = self.config();
        let sel = resolve_selection(&cfg, None, None, None, None);
        *self.selection.lock().unwrap() = sel.clone();
        let client = sel.as_ref().map(|s| { let key = self.resolve_key(&s.provider); let session_bound = create_client_for_selection(s, &key, None, &cfg.provider_runtime); session_bound });
        *self.client.lock().unwrap() = client;
        Ok(())
    }
    pub fn make_client(&self, sel: &Selection, session_id: Option<&str>) -> ChatClient {
        let cfg = self.config();
        let key = self.resolve_key(&sel.provider);
        create_client_for_selection(sel, &key, session_id, &cfg.provider_runtime)
    }
    pub fn build_spine(&self, selection: &Selection, tool_pack: &str, mode: &str, role: Option<&str>, role_prompt: &str, parent_context: &str) -> Value {
        let memory_text = self.memory.format_for_system(Some(&self.cwd), &self.home, 1600, self.trusted()).unwrap_or_default();
        let skills = self.skills.lock().unwrap().all();
        let instructions = if self.trusted() { self.instructions_text.lock().unwrap().clone() } else { String::new() };
        let system = build_system_prompt(&self.cwd, self.trusted(), mode, tool_pack, &instructions, &memory_text, &skills, role, role_prompt, parent_context);
        json!({"system": system, "toolPack": tool_pack, "role": role, "model": selection.model, "provider": selection.provider, "createdAt": now_iso()})
    }
    pub async fn new_session(self: &Arc<Self>, title: Option<String>) -> Result<Arc<tokio::sync::Mutex<SessionRuntime>>> {
        let cfg = self.config();
        let sel = resolve_selection(&cfg, None, None, None, None).ok_or_else(|| HarDeepError::with_code("No provider/model configured. Add a connection and models first (TUI onboarding or /provider).", "NO_PROVIDER", 1))?;
        let tool_pack = cfg.tool_pack.clone();
        let mode = self.effective_mode();
        let spine = self.build_spine(&sel, &tool_pack, &mode, None, "", "");
        let session = self.store.create(&self.cwd, &sel.provider, &sel.model, &sel.base_url, &sel.effort, &mode, &tool_pack, spine, title, None, None, 0)?;
        let runtime = SessionRuntime::new(self.clone(), session, None, None, None, 0)?;
        let arc = Arc::new(tokio::sync::Mutex::new(runtime));
        let id = arc.lock().await.id.clone();
        self.runtimes.lock().unwrap().insert(id.clone(), arc.clone());
        self.emit(json!({"type": "session_created", "sessionId": id, "title": arc.lock().await.meta.title, "model": sel.model, "provider": sel.provider}));
        Ok(arc)
    }
    async fn ensure_spine(&self, session: &mut SessionFile) {
        if !session.meta.spine_system().is_empty() { return; }
        let cfg = self.config();
        let saved = resolve_selection(&cfg, Some(&session.meta.provider), Some(&session.meta.model), Some(&session.meta.reasoning_effort), None);
        let sel = saved.clone().or_else(|| resolve_selection(&cfg, None, None, None, None));
        let Some(sel) = sel else { return; };
        let tool_pack = if session.meta.tool_pack.is_empty() { cfg.tool_pack.clone() } else { session.meta.tool_pack.clone() };
        let mode = if session.meta.mode.is_empty() { self.effective_mode() } else { session.meta.mode.clone() };
        let spine = self.build_spine(&sel, &tool_pack, &mode, None, "", "");
        session.meta.spine = Some(spine);
        if saved.is_none() { session.meta.provider = sel.provider.clone(); session.meta.model = sel.model.clone(); session.meta.reasoning_effort = sel.effort.clone(); session.meta.base_url = sel.base_url.clone(); }
        let _ = self.store.save_meta(session);
    }
    pub async fn resume_session(self: &Arc<Self>, target: Option<&str>, fork: bool) -> Result<Arc<tokio::sync::Mutex<SessionRuntime>>> {
        let mut id = target.filter(|t| !t.is_empty() && *t != "last" && *t != "true").map(String::from);
        if let Some(t) = &id { if !fork { if let Some(existing) = self.runtimes.lock().unwrap().get(t).cloned() { return Ok(existing); } } }
        if id.is_none() {
            let latest = self.store.latest(&self.cwd, false)?.ok_or_else(|| HarDeepError::with_code("No saved session found for this workspace.", "NO_SESSION", 1))?;
            id = Some(latest.id);
        }
        let id = id.unwrap();
        let session = if fork { self.store.fork(&id)? } else { self.store.load(&id)? };
        let mut session = session;
        if !fork { self.ensure_spine(&mut session).await; }
        else if session.meta.spine_system().is_empty() { self.ensure_spine(&mut session).await; }
        let context_state = if fork { None } else { self.store.load_context(&session.id) };
        let runtime = SessionRuntime::new(self.clone(), session, context_state, None, None, 0)?;
        let arc = Arc::new(tokio::sync::Mutex::new(runtime));
        let sid = arc.lock().await.id.clone();
        self.runtimes.lock().unwrap().insert(sid.clone(), arc.clone());
        self.emit(json!({"type": if fork { "session_created" } else { "session_resumed" }, "sessionId": sid, "title": arc.lock().await.meta.title}));
        Ok(arc)
    }
    pub async fn fork_runtime(self: &Arc<Self>, runtime_id: &str) -> Result<Arc<tokio::sync::Mutex<SessionRuntime>>> {
        self.fork_runtime_at(runtime_id, None).await
    }
    /// Fork an active/saved session at the start of user turn `turn` (or clone
    /// the whole session when `None`). The original session is untouched.
    pub async fn fork_runtime_at(self: &Arc<Self>, runtime_id: &str, turn: Option<usize>) -> Result<Arc<tokio::sync::Mutex<SessionRuntime>>> {
        let session = self.store.fork_at_turn(runtime_id, turn)?;
        let mut session = session;
        if session.meta.spine_system().is_empty() { self.ensure_spine(&mut session).await; }
        let context_state = if turn.is_none() { self.store.load_context(&session.id) } else { None };
        let runtime = SessionRuntime::new(self.clone(), session, context_state, None, None, 0)?;
        let arc = Arc::new(tokio::sync::Mutex::new(runtime));
        let sid = arc.lock().await.id.clone();
        self.runtimes.lock().unwrap().insert(sid.clone(), arc.clone());
        self.emit(json!({"type": "session_created", "sessionId": sid, "forkedFrom": runtime_id, "forkedAtTurn": turn, "title": arc.lock().await.meta.title}));
        Ok(arc)
    }
    pub async fn compact(&self, runtime: &Arc<tokio::sync::Mutex<SessionRuntime>>) -> Result<Ledger> {
        let mut rt = runtime.lock().await;
        let system = rt.spine_system.clone();
        let messages = rt.messages();
        let tools_list = rt.tools.clone();
        let mut assembled = rt.engine.compact(&system, &messages, &tools_list).await.map_err(|e| HarDeepError::new(e))?;
        let usage = rt.last_usage.clone().or_else(|| usage_from_meta(&rt.meta));
        annotate_ledger(&mut assembled.ledger, rt.selection.as_ref(), usage.as_ref(), &system, &tools_list, &self.config().context, None);
        let ledger = assembled.ledger.clone();
        rt.ledger = Some(ledger.clone());
        rt.last_usage_info = None;
        rt.engine.state.last_ledger = Some(serde_json::to_value(&ledger).unwrap_or(Value::Null));
        let _ = self.store.save_context(&rt.id, &rt.engine.snapshot_state());
        self.emit(json!({"type": "context", "sessionId": rt.id, "ledger": ledger, "manual": true}));
        Ok(ledger)
    }
    pub fn annotate_context_ledger(&self, ledger: &mut Ledger, rt: &SessionRuntime) {
        let usage = rt.last_usage.clone().or_else(|| usage_from_meta(&rt.meta));
        annotate_ledger(ledger, rt.selection.as_ref(), usage.as_ref(), &rt.spine_system, &rt.tools, &self.config().context, None);
    }
    pub fn on_event(&self, sink: EventSink) { self.set_event_sink(Some(sink)); }
    pub async fn reload(&self) -> Result<()> {
        let mut raw = load_raw_user_config(&self.home)?;
        apply_overrides(&mut raw, &self.options);
        let cfg = normalize_config(&raw);
        validate_config(&cfg)?;
        *self.config.lock().unwrap() = cfg.clone();
        let (instr_text, instr_files) = read_project_instructions(&self.cwd, self.trusted());
        *self.instructions_text.lock().unwrap() = instr_text;
        *self.instructions_files.lock().unwrap() = instr_files;
        *self.effective_mode.lock().unwrap() = if self.trusted() { cfg.mode.clone() } else { "plan".into() };
        *self.auth.lock().unwrap() = read_auth(&self.home)?;
        // rebuild extensions, skills, workflows, MCP
        let mut ext = ExtensionManager::new(&self.home, &self.cwd, self.trusted());
        ext.load(&cfg);
        *self.skills.lock().unwrap() = Arc::new(SkillStore::new(&self.home, &self.cwd, self.trusted(), ext.skill_dirs.clone()));
        *self.workflows.lock().unwrap() = WorkflowManager::new(&self.home, &self.cwd, self.trusted());
        let mut registry = create_default_registry();
        let mut servers = cfg.mcp.servers.clone();
        for (k, v) in &ext.mcp_servers { servers.entry(k.clone()).or_insert_with(|| v.clone()); }
        let mcp = Arc::new(McpManager::start(&servers, &self.cwd).await);
        register_mcp_tools(&mut registry, &mcp, &mut ext);
        *self.registry.write().unwrap() = registry;
        *self.extensions.lock().unwrap() = ext;
        *self.mcp.lock().unwrap() = mcp;
        self.refresh_route()?;
        // refresh attached runtime clients
        let runtimes: Vec<_> = self.runtimes.lock().unwrap().values().cloned().collect();
        for r in runtimes { r.lock().await.refresh_from_host(); }
        Ok(())
    }
    pub async fn trust_current_workspace(&self) -> Result<bool> {
        trust_workspace(&self.cwd, &self.home)?;
        self.trusted_flag.store(true, Ordering::SeqCst);
        self.reload().await?;
        Ok(true)
    }
    pub async fn untrust_current_workspace(&self) -> Result<bool> {
        untrust_workspace(&self.cwd, &self.home)?;
        self.trusted_flag.store(false, Ordering::SeqCst);
        *self.effective_mode.lock().unwrap() = "plan".into();
        let runtimes: Vec<_> = self.runtimes.lock().unwrap().values().cloned().collect();
        for r in runtimes { let mut rt = r.lock().await; rt.mode = "plan".into(); }
        self.reload().await?;
        Ok(false)
    }
    pub async fn set_mode(&self, runtime: Option<&Arc<tokio::sync::Mutex<SessionRuntime>>>, mode: &str) -> Result<()> {
        if !MODES.contains(&mode) { return Err(HarDeepError::with_code(format!("Unknown mode: {mode}"), "INVALID_MODE", 1)); }
        if !self.trusted() && mode != "plan" { return Err(HarDeepError::with_code("Workspace is not trusted; only plan (read-only) mode is available", "UNTRUSTED", 1)); }
        if let Some(rt) = runtime { rt.lock().await.set_mode(mode).await?; }
        let mut cfg = self.config();
        cfg.mode = mode.into();
        let saved = save_config(&cfg, &self.home)?;
        *self.config.lock().unwrap() = saved.clone();
        *self.effective_mode.lock().unwrap() = saved.mode;
        Ok(())
    }
    pub fn save_config(&self, cfg: &Config) -> Result<Config> {
        let normalized = normalize_config(&serde_json::to_value(cfg)?);
        validate_config(&normalized)?;
        let saved = save_config(&normalized, &self.home)?;
        *self.config.lock().unwrap() = saved.clone();
        Ok(saved)
    }
    pub fn mutate_config<F: FnOnce(&mut Value)>(&self, f: F) -> Result<Config> {
        let mut raw = load_raw_user_config(&self.home)?;
        if !raw.is_object() { raw = json!({}); }
        f(&mut raw);
        let cfg = normalize_config(&raw);
        validate_config(&cfg)?;
        let saved = save_config(&cfg, &self.home)?;
        *self.config.lock().unwrap() = saved.clone();
        *self.effective_mode.lock().unwrap() = if self.trusted() { saved.mode.clone() } else { "plan".into() };
        self.refresh_route()?;
        Ok(saved)
    }
    pub async fn update_provider(&self, id: &str, kind: Option<&str>, label: Option<&str>, base_url: Option<&str>, api_key: Option<&str>, remove_key: bool, enabled: Option<bool>, models: Option<Vec<String>>, model_meta: Option<Value>) -> Result<ProviderConfig> {
        if id.is_empty() { return Err(HarDeepError::with_code("Provider id is required", "INVALID_ARGS", 1)); }
        let mut cfg = self.config();
        let mut entry = cfg.providers.get(id).cloned().unwrap_or_default();
        if let Some(k) = kind { if PROVIDER_KINDS.contains(&k) { entry.kind = k.into(); if label.is_none() { entry.label = provider_kind_label(k).into(); } } }
        if let Some(l) = label { entry.label = l.into(); }
        if let Some(b) = base_url { entry.base_url = b.trim_end_matches('/').to_string(); }
        if let Some(e) = enabled { entry.enabled = e; }
        if let Some(ms) = models { entry.models = ms.into_iter().map(|m| m.rsplit_once('/').map(|(_, x)| x.to_string()).unwrap_or(m)).filter(|m| !m.is_empty()).collect(); let mut dedup = Vec::new(); for m in entry.models.clone() { if !dedup.contains(&m) { dedup.push(m); } } entry.models = dedup; }
        if let Some(meta) = model_meta { if let Some(obj) = meta.as_object() { for (k, v) in obj { entry.model_meta.insert(k.clone(), v.clone()); } } }
        cfg.providers.insert(id.to_string(), entry.clone());
        if cfg.provider.is_empty() && !entry.models.is_empty() && entry.enabled { cfg.provider = id.into(); cfg.model = entry.models[0].clone(); }
        let saved = self.save_config(&normalize_config(&serde_json::to_value(&cfg)?))?;
        if let Some(key) = api_key { if !key.is_empty() { set_provider_key(id, key, &self.home)?; *self.auth.lock().unwrap() = read_auth(&self.home)?; } }
        else if remove_key { remove_provider_key(id, &self.home)?; *self.auth.lock().unwrap() = read_auth(&self.home)?; }
        *self.config.lock().unwrap() = saved.clone();
        self.refresh_route()?;
        Ok(saved.providers.get(id).cloned().unwrap_or_else(|| entry.clone()))
    }
    pub async fn remove_provider(&self, id: &str) -> Result<()> {
        let mut cfg = self.config();
        if !cfg.providers.contains_key(id) { return Err(HarDeepError::with_code(format!("Unknown provider: {id}"), "UNKNOWN_PROVIDER", 1)); }
        cfg.providers.remove(id);
        if cfg.provider == id {
            cfg.provider.clear(); cfg.model.clear();
            for (pid, entry) in &cfg.providers { if entry.enabled { if let Some(m) = entry.models.first() { cfg.provider = pid.clone(); cfg.model = m.clone(); break; } } }
        }
        let saved = self.save_config(&normalize_config(&serde_json::to_value(&cfg)?))?;
        remove_provider_key(id, &self.home)?;
        *self.auth.lock().unwrap() = read_auth(&self.home)?;
        *self.config.lock().unwrap() = saved;
        self.refresh_route()?;
        let runtimes: Vec<_> = self.runtimes.lock().unwrap().values().cloned().collect();
        for r in runtimes { r.lock().await.refresh_from_host(); }
        Ok(())
    }
    pub async fn discover_provider_connection(&self, kind: &str, base_url: &str, api_key: &str) -> std::result::Result<DiscoverResult, ProviderError> {
        let cfg = self.config();
        discover_provider(kind, base_url.trim_end_matches('/'), api_key, &cfg.provider_runtime).await
    }
    pub async fn fetch_provider_models(&self, provider_id: Option<&str>, kind: Option<&str>, base_url: Option<&str>, api_key: Option<&str>) -> Result<Vec<String>> {
        let cfg = self.config();
        let entry = provider_id.and_then(|id| cfg.providers.get(id));
        let requested_kind = kind.map(String::from).or_else(|| entry.map(|e| e.kind.clone())).unwrap_or_else(|| "auto".into());
        let url = base_url.map(String::from).or_else(|| entry.map(|e| e.base_url.clone())).unwrap_or_else(|| provider_kind_base_url(&requested_kind).to_string());
        let key = match api_key { Some(k) => k.to_string(), None => provider_id.map(|id| self.resolve_key(id)).unwrap_or_default() };
        if let Some(id) = provider_id { if let Some(e) = entry { if e.kind == "auto" { let _ = self.update_provider(id, None, None, None, None, false, None, None, None).await; } } }
        let discovered = discover_provider(&requested_kind, url.trim_end_matches('/'), &key, &cfg.provider_runtime).await.map_err(|e| HarDeepError::with_code(e.message, e.code, 1))?;
        if let Some(id) = provider_id { if entry.map(|e| e.kind.as_str()) == Some("auto") && discovered.kind != "auto" { let _ = self.update_provider(id, Some(&discovered.kind), None, None, None, false, None, None, None).await; } }
        Ok(discovered.models)
    }
    pub async fn save_setup(&self, provider_id: &str, kind: &str, base_url: &str, api_key: &str, models: &[String], default_model: Option<&str>, effort: Option<&str>, tool_pack: Option<&str>, theme: Option<&str>) -> Result<Selection> {
        let mut clean: Vec<String> = models.iter().filter(|m| !m.is_empty()).cloned().collect(); clean.dedup();
        if clean.is_empty() { return Err(HarDeepError::with_code("Select at least one model.", "NO_MODELS", 1)); }
        let cfg0 = self.config();
        let id = if provider_id.trim().is_empty() { derive_provider_id(base_url, if PROVIDER_KINDS.contains(&kind) { kind } else { "auto" }, &cfg0.providers) } else { provider_id.trim().to_string() };
        let kind_value = if PROVIDER_KINDS.contains(&kind) { kind } else { "auto" };
        let chosen = default_model.map(|m| m.rsplit_once('/').map(|(_, x)| x.to_string()).unwrap_or_else(|| m.to_string())).unwrap_or_else(|| clean[0].clone());
        if !clean.contains(&chosen) { clean.insert(0, chosen.clone()); }
        self.update_provider(&id, Some(kind_value), None, Some(base_url.trim_end_matches('/')), if api_key.is_empty() { None } else { Some(api_key) }, false, Some(true), Some(clean), None).await?;
        let mut cfg = self.config();
        cfg.provider = id; cfg.model = chosen;
        if let Some(e) = effort { cfg.reasoning_effort = e.into(); }
        if let Some(tp) = tool_pack { cfg.tool_pack = tp.into(); }
        if let Some(t) = theme { cfg.theme = t.into(); }
        let saved = self.save_config(&normalize_config(&serde_json::to_value(&cfg)?))?;
        *self.config.lock().unwrap() = saved;
        // after setup saved config is authoritative; clear transient overrides
        self.refresh_route()?;
        let sel = self.selection().ok_or_else(|| HarDeepError::with_code("No provider/model configured.", "NO_PROVIDER", 1))?;
        let runtimes: Vec<_> = self.runtimes.lock().unwrap().values().cloned().collect();
        for r in runtimes { r.lock().await.refresh_from_host(); }
        Ok(sel)
    }
    pub fn set_model_config(&self, provider: &str, model: &str, effort: &str) -> Result<Selection> {
        let mut cfg = self.config();
        if !cfg.providers.contains_key(provider) { return Err(HarDeepError::with_code("No provider/model configured.", "NO_PROVIDER", 1)); }
        cfg.provider = provider.into(); cfg.model = model.into(); cfg.reasoning_effort = effort.into();
        if let Some(p) = cfg.providers.get_mut(provider) { if !p.models.contains(&model.to_string()) { p.models.push(model.into()); } }
        let saved = self.save_config(&normalize_config(&serde_json::to_value(&cfg)?))?;
        *self.config.lock().unwrap() = saved;
        self.refresh_route()?;
        self.selection().ok_or_else(|| HarDeepError::with_code("No provider/model configured.", "NO_PROVIDER", 1))
    }
    /// Queue a steering message for a running session. It is delivered at the
    /// next tool/assistant boundary; aborted or failed turns return it to the UI
    /// instead of auto-running it.
    pub fn steer(&self, session_id: &str, text: &str) -> Result<()> {
        let text = text.trim();
        if text.is_empty() { return Err(HarDeepError::with_code("Steering message cannot be empty", "EMPTY_MESSAGE", 1)); }
        self.steering.lock().unwrap().entry(session_id.to_string()).or_default().push_back(text.to_string());
        self.emit(json!({"type": "steering_queued", "sessionId": session_id, "text": text}));
        Ok(())
    }
    pub fn take_steering(&self, session_id: &str) -> Vec<String> {
        self.steering.lock().unwrap().get_mut(session_id).map(|q| q.drain(..).collect()).unwrap_or_default()
    }
    pub fn has_steering(&self, session_id: &str) -> bool {
        self.steering.lock().unwrap().get(session_id).map(|q| !q.is_empty()).unwrap_or(false)
    }
    pub fn clear_steering(&self, session_id: &str) {
        self.steering.lock().unwrap().remove(session_id);
    }

    pub fn rewind_list(runtime: &SessionRuntime) -> Vec<Value> {
        let mut turns = Vec::new();
        for (idx, ev) in runtime.session.events.iter().enumerate() {
            let Some(msg) = ev.get("message") else { continue; };
            if msg.get("role").and_then(Value::as_str) != Some("user") { continue; }
            let content = msg.get("content").cloned().unwrap_or(Value::Null);
            turns.push(json!({"index": turns.len(), "eventIndex": idx, "ts": ev.get("ts").cloned().unwrap_or(Value::Null), "turnId": ev.get("turnId").cloned().unwrap_or(Value::Null), "preview": title_from_prompt(&content, 88), "removeMessages": runtime.session.events.len().saturating_sub(idx)}));
        }
        turns
    }
    pub fn rewind_preview(&self, runtime: &SessionRuntime, turn_index: usize) -> Result<Value> {
        let turns = Self::rewind_list(runtime);
        let target = turns.get(turn_index).ok_or_else(|| HarDeepError::with_code(format!("No user turn at index {turn_index}"), "REWIND_INVALID", 1))?;
        let event_index = target["eventIndex"].as_u64().unwrap_or(0) as usize;
        let affected: HashSet<String> = runtime.session.events[event_index..].iter().filter_map(|e| e.get("turnId").and_then(Value::as_str).map(String::from)).collect();
        let records: Vec<CheckpointRecord> = self.checkpoints.list(&runtime.id).unwrap_or_default().into_iter().filter(|r| affected.contains(&r.turn_id)).collect();
        let mut first: BTreeMap<String, (CheckpointRecord, usize)> = BTreeMap::new();
        for r in &records { let entry = first.entry(r.path.clone()).or_insert((r.clone(), 0)); entry.1 += 1; }
        let files: Vec<Value> = first.values().map(|(r, count)| json!({"path": if r.relative.is_empty() { r.path.clone() } else { r.relative.clone() }, "absolutePath": r.path, "action": if r.before_hash.is_none() { "remove" } else { "restore" }, "checkpoints": count})).collect();
        Ok(json!({"turnIndex": turn_index, "preview": target["preview"], "ts": target["ts"], "eventIndex": event_index, "messageIndex": event_index, "removeMessages": target["removeMessages"], "files": files, "checkpointRecords": records.len()}))
    }
    pub fn rewind_apply(&self, runtime: &mut SessionRuntime, turn_index: usize) -> Result<Value> {
        if runtime.running { return Err(HarDeepError::with_code("Cannot rewind while a turn is running", "SESSION_BUSY", 1)); }
        let preview = self.rewind_preview(runtime, turn_index)?;
        let event_index = preview["eventIndex"].as_u64().unwrap_or(0) as usize;
        let affected: HashSet<String> = runtime.session.events[event_index..].iter().filter_map(|e| e.get("turnId").and_then(Value::as_str).map(String::from)).collect();
        let records: Vec<CheckpointRecord> = self.checkpoints.list(&runtime.id).unwrap_or_default().into_iter().filter(|r| affected.contains(&r.turn_id)).collect();
        let (restored_files, backup_dir) = self.checkpoints.restore(&runtime.id, &records, &self.cwd)?;
        let (removed, backup) = self.store.truncate_messages(&mut runtime.session, event_index)?;
        runtime.engine.reset_state(false);
        let _ = self.store.save_context(&runtime.id, &runtime.engine.snapshot_state());
        runtime.last_usage = None; runtime.last_usage_info = None; runtime.plan.clear();
        if let Some(files) = preview.get("files").and_then(Value::as_array) { for f in files { if let Some(p) = f.get("path").and_then(Value::as_str) { runtime.changes.remove(p); } } }
        runtime.session.meta.set_plan(vec![]); runtime.session.meta.set_changes(&runtime.changes);
        // Keep usage/cost totals consistent with the truncated transcript: subtract
        // the removed turns' recorded usage and drop their per-turn stat entries.
        let remaining_turns = Self::rewind_list(runtime).len();
        prune_removed_turn_stats(&mut runtime.session.meta, &affected, remaining_turns);
        runtime.session.meta.extra.insert("lastRequestUsage".into(), Value::Null);
        runtime.session.meta.extra.insert("lastUsage".into(), Value::Null);
        self.store.save_meta(&mut runtime.session)?;
        let payload = json!({"turnIndex": turn_index, "removedMessages": removed, "backupTranscript": backup, "restoredFiles": restored_files, "files": preview["files"], "backupDir": backup_dir, "turnsRemaining": Self::rewind_list(runtime).len()});
        self.emit(json!({"type": "rewind", "sessionId": runtime.id, "turnIndex": turn_index, "removedMessages": removed}));
        Ok(payload)
    }
    pub async fn run_subagent(self: &Arc<Self>, parent_id: Option<&str>, prompt: &str, role: &str, mode: Option<&str>, parent_mode: &str, parent_tool_pack: &str, parent_depth: u32, parent_selection: Option<&Selection>, cancel: Option<Arc<AtomicBool>>) -> Result<String> {
        if prompt.trim().is_empty() { return Err(HarDeepError::with_code("Subagent prompt is required", "INVALID_ARGS", 1)); }
        let cfg = self.config();
        let max_depth = cfg.subagents.max_depth as u32;
        let depth = parent_depth + 1;
        if depth > max_depth { return Err(HarDeepError::with_code(format!("Subagent depth limit reached (max {max_depth})"), "DEPTH_LIMIT", 1)); }
        let mut eff_mode = mode.unwrap_or(parent_mode).to_string();
        if role == "explorer" || role == "reviewer" { eff_mode = "plan".into(); }
        if !self.trusted() || parent_mode == "plan" { eff_mode = "plan".into(); }
        else {
            let rank = |m: &str| match m { "plan" => 0, "suggest" => 1, "auto-edit" => 2, "full-auto" => 3, _ => 0 };
            if rank(&eff_mode) > rank(parent_mode) { eff_mode = parent_mode.to_string(); }
        }
        // Inherit the parent session's active provider/model/effort when available;
        // fall back to the global default only for standalone invocations.
        let mut sel = parent_selection.cloned().or_else(|| resolve_selection(&cfg, None, None, None, None)).ok_or_else(|| HarDeepError::with_code("No provider/model configured for subagent.", "NO_PROVIDER", 1))?;
        if sel.info.supports_thinking_toggle
            && cfg.subagents.non_thinking_roles.iter().any(|r| r == role)
            && sel.info.efforts.iter().any(|e| e == "off")
        {
            sel.effort = "off".into();
        }
        let parent_tag = parent_id.map(|id| format!("Parent session {id}; parent mode {parent_mode}.")).unwrap_or_else(|| "Standalone workflow invocation.".into());
        let spine = self.build_spine(&sel, parent_tool_pack, &eff_mode, Some(role), "", &parent_tag);
        let session = self.store.create(&self.cwd, &sel.provider, &sel.model, &sel.base_url, &sel.effort, &eff_mode, parent_tool_pack, spine, Some(format!("↳ {role}: {}", title_from_prompt(&json!(prompt), 44))), parent_id.map(String::from), None, depth)?;
        let runtime = SessionRuntime::new(self.clone(), session, None, Some(role.into()), None, depth)?;
        let id = runtime.id.clone();
        let arc = Arc::new(tokio::sync::Mutex::new(runtime));
        self.runtimes.lock().unwrap().insert(id.clone(), arc.clone());
        self.emit(json!({"type": "subagent_start", "sessionId": id, "parentSessionId": parent_id, "role": role, "title": arc.lock().await.meta.title, "depth": depth}));
        let result = { let mut rt = arc.lock().await; rt.allowed_tools.retain(|n| n != "agent" && n != "workflow_run"); rt.send_message(prompt, vec![], cancel).await };
        // If the parent cancelled while the child was being created, make sure the
        // child session is cancelled too before removing it from the active map.
        self.runtimes.lock().unwrap().remove(&id);
        match result {
            Ok(res) if res.status == "completed" => { self.emit(json!({"type": "subagent_end", "sessionId": id, "status": "completed"})); Ok(res.text) }
            Ok(res) => { self.emit(json!({"type": "subagent_end", "sessionId": id, "status": res.status})); Err(HarDeepError::with_code(format!("Subagent ({role}) failed: {}", res.error.unwrap_or_else(|| res.status.clone())), "SUBAGENT_FAILED", 1)) }
            Err(e) => { self.emit(json!({"type": "subagent_end", "sessionId": id, "status": "error", "error": e.message})); Err(e) }
        }
    }
    pub async fn run_workflow(self: &Arc<Self>, name: &str, task: &str, parent_id: Option<&str>, parent_mode: &str, parent_tool_pack: &str, parent_depth: u32, parent_selection: Option<&Selection>, cancel: Option<Arc<AtomicBool>>) -> Result<Value> {
        let def = self.workflows.lock().unwrap().get(name);
        let Some(def) = def else {
            let names = self.workflows.lock().unwrap().list().iter().map(|w| w.name.clone()).collect::<Vec<_>>().join(", ");
            return Err(HarDeepError::with_code(format!("Unknown workflow \"{name}\"{}. Available: {names}", if names.is_empty() { "" } else { "." }), "UNKNOWN_WORKFLOW", 1));
        };
        let clean_task = task.trim();
        if clean_task.is_empty() { return Err(HarDeepError::with_code("Workflow task is required", "WORKFLOW_TASK_REQUIRED", 1)); }
        let run_id = format!("wf_{}", &random_id("", 4)[..8]);
        let mut run = json!({"id": run_id, "name": def.name, "task": clean_task, "status": "running", "startedAt": now_iso(), "endedAt": Value::Null, "steps": [], "parentSessionId": parent_id});
        self.workflow_runs.lock().unwrap().insert(0, run.clone()); self.workflow_runs.lock().unwrap().truncate(30);
        self.emit(json!({"type": "workflow_start", "workflow": run}));
        let mut vars: BTreeMap<String, String> = BTreeMap::new();
        let mut prev = String::new(); let mut last_output = String::new();
        let mut result: Result<Value> = Ok(Value::Null);
        for step in &def.steps {
            let prompt = self.workflows.lock().unwrap().render(&step.prompt, clean_task, &prev, &vars);
            let mode = WorkflowManager::effective_mode(step, parent_mode);
            let step_run = json!({"id": step.id, "role": step.role, "mode": mode, "status": "running", "startedAt": now_iso(), "endedAt": Value::Null, "sessionId": Value::Null, "output": "", "error": Value::Null});
            run["steps"].as_array_mut().unwrap().push(step_run);
            self.emit(json!({"type": "workflow_step_start", "workflowId": run_id, "name": def.name, "step": run["steps"].as_array().unwrap().last().unwrap()}));
            match self.run_subagent(parent_id, &prompt, &step.role, Some(&mode), parent_mode, parent_tool_pack, parent_depth, parent_selection, cancel.clone()).await {
                Ok(out) => {
                    if let Some(s) = run["steps"].as_array_mut().unwrap().last_mut() { s["sessionId"] = json!(Value::Null); s["output"] = json!(out); s["status"] = json!("done"); s["endedAt"] = json!(now_iso()); }
                    vars.insert(step.id.clone(), out.clone()); prev = out.clone(); last_output = out;
                }
                Err(e) => {
                    if let Some(s) = run["steps"].as_array_mut().unwrap().last_mut() { s["status"] = json!("failed"); s["error"] = json!(e.message); s["endedAt"] = json!(now_iso()); }
                    run["status"] = json!("failed"); run["error"] = json!(e.message); run["endedAt"] = json!(now_iso());
                    result = Err(e); break;
                }
            }
            self.emit(json!({"type": "workflow_step_end", "workflowId": run_id, "name": def.name, "step": run["steps"].as_array().unwrap().last().unwrap()}));
        }
        if result.is_ok() { run["status"] = json!("completed"); run["output"] = json!(last_output); run["endedAt"] = json!(now_iso()); result = Ok(json!({"run": run.clone(), "output": last_output})); }
        if let Some(runs) = self.workflow_runs.lock().unwrap().first_mut() { *runs = run.clone(); }
        self.emit(json!({"type": "workflow_end", "workflow": run}));
        result
    }
    pub async fn shutdown(&self) {
        for r in self.runtimes.lock().unwrap().values() { r.lock().await.cancel(); }
        self.tasks.stop_all();
        let mcp = self.mcp(); mcp.stop().await;
    }
}

fn register_mcp_tools(registry: &mut ToolRegistry, mcp: &Arc<McpManager>, extensions: &mut ExtensionManager) {
    let mut warnings = Vec::new();
    let connections = mcp.connections_for_tools();
    if !connections.is_empty() { crate::tools::register_mcp_resource_tools(registry); }
    for (server, tools) in connections {
        let mut names = Vec::new();
        for tool in tools {
            let base = mcp_tool_full_name(&server, &tool.name);
            let mut name = base.clone(); let mut n = 2;
            while registry.has(&name) { name = format!("{base}_{n}"); n += 1; }
            let risk = if tool.read_only { "read" } else { "exec" };
            let mcp_clone = mcp.clone(); let server_clone = server.clone(); let remote = tool.name.clone();
            let def = ToolDef {
                name: name.clone(), pack: "mcp".into(), risk: risk.into(), description: format!("[MCP {server}] {}", tool.description).chars().take(4000).collect(), parameters: tool.input_schema.clone(),
                execute: Arc::new(move |args, ctx| { let mcp = mcp_clone.clone(); let server = server_clone.clone(); let remote = remote.clone(); let cancel = ctx.cancel.clone(); Box::pin(async move { mcp.call_tool_cancellable(&server, &remote, args, cancel).await }) }),
            };
            if let Err(e) = registry.register(def, false) { warnings.push(format!("MCP tool registration failed for {server}/{}: {}", tool.name, e.message)); }
            else { names.push(name); }
        }
        mcp.set_registered(&server, names);
    }
    extensions.warnings.extend(warnings);
}

fn apply_overrides(raw: &mut Value, options: &HostOptions) {
    if !raw.is_object() { *raw = json!({}); }
    if let Some(mode) = &options.mode { raw["mode"] = json!(mode); }
    if let Some(theme) = &options.theme { raw["theme"] = json!(theme); }
    if let Some(tp) = &options.tool_pack { raw["toolPack"] = json!(tp); }
    let has_route_flags = options.provider.is_some() || options.model.is_some() || options.base_url.is_some() || options.kind.is_some();
    if has_route_flags {
        if !raw.get("providers").map(Value::is_object).unwrap_or(false) { raw["providers"] = json!({}); }
        let existing: BTreeMap<String, ProviderConfig> = raw.get("providers").and_then(Value::as_object).map(|o| o.iter().map(|(k, v)| (k.clone(), serde_json::from_value(v.clone()).unwrap_or_default())).collect()).unwrap_or_default();
        let pid = options.provider.clone().unwrap_or_else(|| {
            let base = options.base_url.as_deref().unwrap_or("");
            let kind = options.kind.as_deref().unwrap_or("auto");
            if existing.contains_key(&derive_provider_id(base, kind, &existing)) || !base.is_empty() { derive_provider_id(base, kind, &existing) } else { raw.get("provider").and_then(Value::as_str).unwrap_or("provider").to_string() }
        });
        let entry = raw["providers"].as_object_mut().unwrap().entry(pid.clone()).or_insert_with(|| json!({}));
        if !entry.is_object() { *entry = json!({}); }
        if let Some(k) = &options.kind { entry["kind"] = json!(k); if entry.get("label").is_none() { entry["label"] = json!(provider_kind_label(k)); } }
        if let Some(b) = &options.base_url { entry["baseUrl"] = json!(b.trim_end_matches('/')); }
        if let Some(m) = &options.model {
            if !entry.get("models").map(Value::is_array).unwrap_or(false) { entry["models"] = json!([]); }
            if let Some(arr) = entry["models"].as_array_mut() { if !arr.iter().any(|v| v.as_str() == Some(m)) { arr.push(json!(m)); } }
        }
        raw["provider"] = json!(pid);
        if let Some(m) = &options.model { raw["model"] = json!(m); }
    }
    if let Some(effort) = &options.effort { raw["reasoningEffort"] = json!(effort); }
}

// ── session runtime ─────────────────────────────────────────────────────
fn provider_server_tool_specs(cfg: &Config, provider_id: &str) -> Vec<Value> {
    let Some(p) = cfg.providers.get(provider_id) else { return vec![]; };
    let Some(raw) = p.extra.get("deepseekServerTools").or_else(|| p.extra.get("serverTools")) else { return vec![]; };
    let mut names: Vec<String> = match raw {
        Value::Bool(true) => vec!["deepseek_web_search".into(), "deepseek_read_url".into()],
        Value::Bool(false) => vec![],
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => vec![],
    };
    names.sort(); names.dedup();
    let mut out = Vec::new();
    for name in names {
        match name.as_str() {
            "deepseek_web_search" | "web_search" => out.push(json!({"type": "deepseek_web_search"})),
            "deepseek_read_url" | "read_url" => out.push(json!({"type": "deepseek_read_url"})),
            _ => {}
        }
    }
    out
}
fn request_profile(cfg: &Config, selection: &Selection, client_kind: &str, summary: bool) -> RequestProfile {
    let provider = cfg.providers.get(&selection.provider);
    let explicit_strict = provider.and_then(|p| p.extra.get("strictTools").or_else(|| p.extra.get("deepseekStrictTools"))).and_then(Value::as_bool).unwrap_or(false);
    let beta_base = selection.base_url.trim_end_matches('/').ends_with("/beta");
    let strict = selection.info.supports_strict_tools && (explicit_strict || beta_base);
    // Model capabilities drive the request shape. Wire protocols decide how the
    // fields are encoded, not whether DeepSeek thinking/server tools exist.
    let extra_tools = if client_kind != "gemini" && selection.info.supports_server_tools {
        provider_server_tool_specs(cfg, &selection.provider)
    } else { vec![] };
    let profile = RequestProfile::for_model(&selection.info, strict, extra_tools);
    if summary { profile.summary() } else { profile }
}

fn json_value_kind(v: &Value) -> &'static str {
    match v { Value::Null => "null", Value::Bool(_) => "a boolean", Value::Number(_) => "a number", Value::String(_) => "a string", Value::Array(_) => "an array", Value::Object(_) => "an object" }
}
fn clip_for_error(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars { return text.to_string(); }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push_str("…[truncated]");
    out
}

/// Summarise what the current route actually enables after protocol and model gating,
/// and list every capability that is degraded compared with a first-party DeepSeek route
/// (e.g. third-party gateways lose native prefix continuation and the beta endpoint).
pub fn route_capabilities(cfg: &Config, selection: &Selection, client: Option<&ChatClient>) -> Value {
    let kind = client.map(|c| c.kind.as_str()).unwrap_or(selection.provider_kind.as_str());
    let info = &selection.info;
    let profile = request_profile(cfg, selection, kind, false);
    let explicit_strict = cfg.providers.get(&selection.provider).and_then(|p| p.extra.get("strictTools").or_else(|| p.extra.get("deepseekStrictTools"))).and_then(Value::as_bool).unwrap_or(false);
    let configured_server_tools = provider_server_tool_specs(cfg, &selection.provider).len();
    let beta = kind == "deepseek" || client.map(|c| c.supports_beta_features(&json!({"model": selection.model}))).unwrap_or(false);
    let thinking_toggle = info.reasoning && info.supports_thinking_toggle && kind != "gemini";
    let reasoning_replay = info.reasoning && kind != "gemini";
    let strict_tools = profile.strict_tools;
    let server_tools = profile.extra_tools.len();
    let prefix = if info.supports_prefix_continuation { if beta { "native" } else { "user-turn" } } else { "none" };
    let mut degraded: Vec<String> = Vec::new();
    if info.supports_prefix_continuation && !beta {
        degraded.push("prefix continuation falls back to a user \"Continue\" turn (native prefix needs the first-party DeepSeek beta endpoint)".to_string());
    }
    if explicit_strict && !info.supports_strict_tools {
        degraded.push("strictTools is configured but this model has no strict schema support; strict schemas are not sent".to_string());
    } else if explicit_strict && strict_tools && !beta {
        degraded.push("strict tool schemas are sent to a non-beta endpoint; unset strictTools if the gateway rejects them".to_string());
    }
    if configured_server_tools > 0 && server_tools == 0 {
        degraded.push("configured server tools are not sent by this protocol".to_string());
    }
    if info.supports_thinking_toggle && !thinking_toggle {
        degraded.push("thinking toggle is not encoded by this protocol".to_string());
    }
    json!({
        "protocol": kind,
        "betaFeatures": beta,
        "thinkingToggle": thinking_toggle,
        "reasoningReplay": reasoning_replay,
        "strictTools": strict_tools,
        "strictToolsConfigured": explicit_strict,
        "serverTools": server_tools,
        "serverToolsConfigured": configured_server_tools,
        "prefixContinuation": prefix,
        "degraded": degraded,
    })
}
fn usage_from_meta(meta: &SessionMeta) -> Option<Usage> {
    meta.last_request_usage().and_then(|v| serde_json::from_value::<Usage>(v).ok())
}
fn annotate_ledger(ledger: &mut Ledger, selection: Option<&Selection>, usage: Option<&Usage>, system: &str, tools: &[Value], ctx: &ContextConfig, cost: Option<&CostBreakdown>) {
    ledger.prefix_hash = Some(prefix_hash(system, tools));
    ledger.stable_prefix_hash = Some(stable_prefix_hash(system, tools));
    if let Some(sel) = selection {
        if ledger.fold_breakeven_hit.is_none() {
            let fixed = ledger.system_tokens + ledger.tool_tokens + ledger.fold_tokens;
            ledger.fold_breakeven_hit = Some(warm_hold_threshold(&sel.info, ctx, ledger.ratio, fixed));
        }
        if let Some(c) = cost {
            ledger.last_request_cost_usd = Some(c.total_usd);
            ledger.last_cache_saved_usd = Some(c.cache_saved_usd);
            ledger.pricing_period = Some(c.period.clone());
        } else if let Some(u) = usage {
            if let Some(c) = estimate_usage_cost(&sel.model, sel.info.pricing.as_ref(), u, now_secs()) {
                ledger.last_request_cost_usd = Some(c.total_usd);
                ledger.last_cache_saved_usd = Some(c.cache_saved_usd);
                ledger.pricing_period = Some(c.period);
            }
        }
    }
}
struct ClientSummarizer { client: ChatClient, profile: RequestProfile }
#[async_trait]
impl Summarizer for ClientSummarizer {
    async fn summarize(&self, system: &str, user: &str, max_tokens: usize, _scope: &str, model: &str) -> std::result::Result<String, String> {
        let body = build_chat_body_with(model, &[Message::system(system), Message::user(user)], None, Some(max_tokens as u64), None, "", false, false, false, &self.profile);
        match self.client.complete(&body).await {
            Ok(r) => Ok(r.message.text()),
            Err(e) => Err(if e.code == "ABORTED" { "ABORTED".into() } else { e.message }),
        }
    }
}
fn summarizer_for(client: ChatClient, selection: &Selection, cfg: &Config) -> Arc<dyn Summarizer> {
    let profile = request_profile(cfg, selection, &client.kind, true);
    Arc::new(ClientSummarizer { client, profile })
}

pub struct TurnResult { pub status: String, pub text: String, pub error: Option<String>, pub usage: Option<Usage>, pub steps: usize }

/// Mirrors an external cancellation flag into the runtime's own cancel flag
/// while a turn is running, so tools/process groups observe cancellation
/// immediately even when the caller passed a separate flag (subagents, API).
struct TurnCancelMirror { alive: Arc<AtomicBool>, task: tokio::task::JoinHandle<()> }
impl Drop for TurnCancelMirror {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        self.task.abort();
    }
}

pub struct SessionRuntime {
    pub host: Arc<Host>,
    pub session: SessionFile,
    pub id: String,
    pub meta: SessionMeta,
    pub role: Option<String>,
    pub purpose: Option<String>,
    pub depth: u32,
    pub spine_system: String,
    pub tool_pack: String,
    pub tools: Vec<Value>,
    pub allowed_tools: HashSet<String>,
    pub plan: Vec<Value>,
    pub changes: BTreeMap<String, String>,
    pub mode: String,
    pub selection: Option<Selection>,
    pub client: Option<ChatClient>,
    pub engine: ContextEngine,
    pub evidence: EvidenceStore,
    pub ledger: Option<Ledger>,
    pub last_usage: Option<Usage>,
    pub last_usage_info: Option<LastUsageInfo>,
    pub running: bool,
    pub cancel_flag: Arc<AtomicBool>,
    pub max_steps: usize,
}
impl SessionRuntime {
    pub fn new(host: Arc<Host>, session: SessionFile, context_state: Option<ContextState>, role: Option<String>, purpose: Option<String>, depth: u32) -> Result<Self> {
        let cfg = host.config();
        let id = session.id.clone();
        let meta = session.meta.clone();
        let role = role.or_else(|| meta.spine.as_ref().and_then(|s| s.get("role")).and_then(Value::as_str).map(String::from));
        let tool_pack = if meta.tool_pack.is_empty() { cfg.tool_pack.clone() } else { meta.tool_pack.clone() };
        let registry = host.registry();
        let tools = registry.specs(&tool_pack);
        let allowed_tools = registry.enabled_names(&tool_pack);
        let plan = meta.plan();
        let changes = meta.changes();
        let mode = if host.trusted() { if meta.mode.is_empty() { host.effective_mode() } else { meta.mode.clone() } } else { "plan".into() };
        let mode = if MODES.contains(&mode.as_str()) { mode } else { "auto-edit".into() };
        let spine_system = meta.spine_system();
        let evidence = EvidenceStore::new(Some(host.store.evidence_dir(&id)));
        // resolve selection with fallback/rebind for stale sessions
        let mut saved = resolve_selection(&cfg, Some(&meta.provider), Some(&meta.model), Some(&meta.reasoning_effort), None);
        let configured = resolve_selection(&cfg, None, None, Some(&meta.reasoning_effort), None);
        if let (Some(s), Some(c)) = (&saved, &configured) {
            let messages_empty = host.store.messages(&session).is_empty();
            if messages_empty && s.provider == c.provider && s.model != c.model { saved = Some(c.clone()); }
        }
        let fallback = saved.or_else(|| resolve_selection(&cfg, None, None, Some(&meta.reasoning_effort), None));
        let mut session = session;
        if let Some(sel) = &fallback {
            if sel.provider != session.meta.provider || sel.model != session.meta.model || sel.effort != session.meta.reasoning_effort || sel.base_url != session.meta.base_url {
                session.meta.provider = sel.provider.clone(); session.meta.model = sel.model.clone(); session.meta.reasoning_effort = sel.effort.clone(); session.meta.base_url = sel.base_url.clone();
                let _ = host.store.save_meta(&mut session);
            }
        }
        let client = fallback.as_ref().map(|sel| host.make_client(sel, Some(&id)));
        let engine = if let Some(sel) = &fallback {
            let summarizer = summarizer_for(client.clone().unwrap(), sel, &cfg);
            let state = context_state.clone();
            ContextEngine::new(sel.info.clone(), cfg.context.clone(), if cfg.cache.summaries { Some(host.summary_cache.clone()) } else { None }, Some(summarizer), evidence.clone(), state)
        } else {
            let info = infer_model_info("", "unknown", Some(&cfg));
            ContextEngine::new(info, cfg.context.clone(), None, None, evidence.clone(), context_state)
        };
        let last_usage_info = meta.last_request_usage().and_then(|v| { let input = v.get("inputTokens").and_then(Value::as_u64).unwrap_or(0); let rate = v.get("cacheHitRate").and_then(Value::as_f64).unwrap_or(0.0); Some(LastUsageInfo { input_tokens: input, cache_hit_rate: rate }) });
        let max_steps = cfg.exec.max_steps;
        let meta = session.meta.clone();
        Ok(Self { host, session, id, meta, role, purpose, depth, spine_system, tool_pack, tools, allowed_tools, plan, changes, mode, selection: fallback, client, engine, evidence, ledger: None, last_usage: None, last_usage_info, running: false, cancel_flag: Arc::new(AtomicBool::new(false)), max_steps })
    }
    pub fn messages(&self) -> Vec<Message> { self.host.store.messages(&self.session) }
    fn save_meta(&mut self) -> Result<()> {
        self.meta.updated_at = now_iso();
        self.session.meta = self.meta.clone();
        self.host.store.save_meta(&mut self.session)
    }
    pub fn refresh_from_host(&mut self) {
        let state = self.engine.snapshot_state();
        let cfg = self.host.config();
        let saved = resolve_selection(&cfg, Some(&self.meta.provider), Some(&self.meta.model), Some(&self.meta.reasoning_effort), None);
        let fallback = saved.or_else(|| resolve_selection(&cfg, None, None, Some(&self.meta.reasoning_effort), None));
        if let Some(sel) = &fallback {
            if sel.provider != self.meta.provider || sel.model != self.meta.model || sel.effort != self.meta.reasoning_effort || sel.base_url != self.meta.base_url {
                self.meta.provider = sel.provider.clone(); self.meta.model = sel.model.clone(); self.meta.reasoning_effort = sel.effort.clone(); self.meta.base_url = sel.base_url.clone();
                let _ = self.save_meta();
            }
        }
        self.selection = fallback.clone();
        self.client = fallback.as_ref().map(|sel| self.host.make_client(sel, Some(&self.id)));
        let registry = self.host.registry();
        self.tools = registry.specs(&self.tool_pack);
        self.allowed_tools = registry.enabled_names(&self.tool_pack);
        self.max_steps = cfg.exec.max_steps;
        if !self.host.trusted() { self.mode = "plan".into(); }
        if let Some(sel) = &fallback {
            let summarizer = summarizer_for(self.client.clone().unwrap(), sel, &cfg);
            self.engine = ContextEngine::new(sel.info.clone(), cfg.context.clone(), if cfg.cache.summaries { Some(self.host.summary_cache.clone()) } else { None }, Some(summarizer), self.evidence.clone(), Some(state));
        }
    }
    pub async fn set_mode(&mut self, mode: &str) -> Result<String> {
        if !MODES.contains(&mode) { return Err(HarDeepError::with_code(format!("Unknown mode: {mode}"), "INVALID_MODE", 1)); }
        if !self.host.trusted() && mode != "plan" { return Err(HarDeepError::with_code("Workspace is not trusted; only plan (read-only) mode is available", "UNTRUSTED", 1)); }
        self.mode = mode.into(); self.meta.mode = mode.into();
        self.save_meta()?;
        self.host.emit(json!({"type": "mode_change", "sessionId": self.id, "mode": mode}));
        Ok(mode.into())
    }
    pub async fn set_model(&mut self, provider: Option<&str>, model: Option<&str>, effort: Option<&str>) -> Result<Selection> {
        let cfg = self.host.config();
        let state = self.engine.snapshot_state();
        let sel = resolve_selection(&cfg, provider.or(Some(&self.meta.provider)), model.or(Some(&self.meta.model)), effort.or(Some(&self.meta.reasoning_effort)), None).ok_or_else(|| HarDeepError::with_code("No provider/model configured.", "NO_PROVIDER", 1))?;
        self.selection = Some(sel.clone());
        self.meta.provider = sel.provider.clone(); self.meta.model = sel.model.clone(); self.meta.reasoning_effort = sel.effort.clone(); self.meta.base_url = sel.base_url.clone();
        self.save_meta()?;
        self.client = Some(self.host.make_client(&sel, Some(&self.id)));
        let summarizer = summarizer_for(self.client.clone().unwrap(), &sel, &cfg);
        self.engine = ContextEngine::new(sel.info.clone(), cfg.context.clone(), if cfg.cache.summaries { Some(self.host.summary_cache.clone()) } else { None }, Some(summarizer), self.evidence.clone(), Some(state));
        self.host.emit(json!({"type": "model_change", "sessionId": self.id, "provider": sel.provider, "model": sel.model, "effort": sel.effort, "contextWindow": sel.info.context_window}));
        Ok(sel)
    }
    pub fn cancel(&mut self) { if self.running { self.cancel_flag.store(true, Ordering::SeqCst); } }

    fn make_tool_context(&self, turn_id: &str, changes_sink: Arc<Mutex<BTreeMap<String, String>>>, plan_sink: Arc<Mutex<Vec<Value>>>) -> ToolContext {
        let host = self.host.clone();
        let session_id = self.id.clone();
        let turn_owned = turn_id.to_string();
        let checkpoint_host = host.clone(); let checkpoint_sid = session_id.clone(); let checkpoint_turn = turn_owned.clone(); let checkpoint_cwd = host.cwd.clone();
        let checkpoint: Arc<dyn Fn(PathBuf) + Send + Sync> = Arc::new(move |abs| { let _ = checkpoint_host.checkpoints.capture(&checkpoint_sid, Some(&checkpoint_turn), &abs, &checkpoint_cwd); });
        let changes_host = host.clone(); let changes_sid = session_id.clone();
        let note_change: Arc<dyn Fn(String, String) + Send + Sync> = Arc::new(move |path, action| { { changes_sink.lock().unwrap().insert(path.clone(), action.clone()); } changes_host.emit(json!({"type": "files_changed", "sessionId": changes_sid, "change": {"path": path, "action": action}})); });
        let plan_sink_cb = plan_sink.clone();
        let set_plan: Arc<dyn Fn(Vec<Value>) + Send + Sync> = Arc::new(move |items| { *plan_sink_cb.lock().unwrap() = items; });
        let broker = host.approvals_broker();
        let approve: ApproveFn = Arc::new(move |req| { let broker = broker.clone(); Box::pin(async move { let (decision, _) = broker.approve(req).await; decision }) });
        let sub_host = host.clone(); let sub_sid = session_id.clone(); let sub_mode = self.mode.clone(); let sub_pack = self.tool_pack.clone(); let sub_depth = self.depth;
        let sub_selection = self.selection.clone(); let sub_cancel = Some(self.cancel_flag.clone());
        let spawn_subagent: Arc<dyn Fn(String, String) -> BoxFuture<Result<String>> + Send + Sync> = Arc::new(move |prompt, role| { let host = sub_host.clone(); let sid = sub_sid.clone(); let mode = sub_mode.clone(); let pack = sub_pack.clone(); let sel = sub_selection.clone(); let cancel = sub_cancel.clone(); Box::pin(async move { host.run_subagent(Some(&sid), &prompt, &role, None, &mode, &pack, sub_depth, sel.as_ref(), cancel).await }) });
        let wf_host = host.clone(); let wf_sid = session_id.clone(); let wf_mode = self.mode.clone(); let wf_pack = self.tool_pack.clone(); let wf_depth = self.depth;
        let wf_selection = self.selection.clone(); let wf_cancel = Some(self.cancel_flag.clone());
        let run_workflow: Arc<dyn Fn(String, String) -> BoxFuture<Result<String>> + Send + Sync> = Arc::new(move |name, task| { let host = wf_host.clone(); let sid = wf_sid.clone(); let mode = wf_mode.clone(); let pack = wf_pack.clone(); let sel = wf_selection.clone(); let cancel = wf_cancel.clone(); Box::pin(async move { let out = host.run_workflow(&name, &task, Some(&sid), &mode, &pack, wf_depth, sel.as_ref(), cancel).await?; Ok(out["output"].as_str().unwrap_or("").to_string()) }) });
        let cfg = host.config();
        let skills = host.skills.lock().unwrap().clone();
        let mcp = host.mcp();
        ToolContext {
            cancel: Some(self.cancel_flag.clone()),
            cwd: host.cwd.clone(), home: host.home.clone(), session_id, turn_id: Some(turn_id.into()), mode: self.mode.clone(), trusted: host.trusted(), rules: cfg.approval.rules.clone(), sandbox: cfg.sandbox.clone(), env: host.env.clone(), platform: std::env::consts::OS.to_string(),
            tasks: Some(host.tasks.clone()), evidence: self.evidence.clone(), memory: Some(host.memory.clone()), skills: Some(skills), mcp: Some(mcp),
            multimodal: cfg.multimodal.clone(), plan: plan_sink, checkpoint: Some(checkpoint), note_change: Some(note_change), set_plan: Some(set_plan), approve: Some(approve), spawn_subagent: Some(spawn_subagent), run_workflow: Some(run_workflow),
            max_subagent_depth: cfg.subagents.max_depth, depth: self.depth as usize, allowed_tools: Some(Arc::new(self.allowed_tools.clone())),
        }
    }

    /// Guarantee the assistant message that was just appended has a matching
    /// tool result for every tool_call, even when cancellation interrupted the
    /// execution loop. Without this, providers reject every later request.
    fn fill_missing_tool_results(&mut self, turn_id: &str) {
        let msgs = self.host.store.messages(&self.session);
        let Some(last_idx) = msgs.iter().rposition(|m| m.role == "assistant" && m.tool_calls.as_ref().map(|c| !c.is_empty()).unwrap_or(false)) else { return; };
        if msgs[last_idx + 1..].iter().any(|m| m.role != "tool") { return; }
        let calls = msgs[last_idx].tool_calls.clone().unwrap_or_default();
        let existing: HashSet<String> = msgs[last_idx + 1..].iter().filter_map(|m| m.tool_call_id.clone()).collect();
        let mut added = false;
        for call in calls {
            if existing.contains(&call.id) { continue; }
            let msg = Message::tool(&call.id, &call.function.name, &format!("Error: tool call `{}` was interrupted before a result was recorded. Re-run the tool if still needed.", call.function.name));
            let _ = self.host.store.append_message(&mut self.session, msg, Some(turn_id));
            added = true;
        }
        if added { self.meta = self.session.meta.clone(); }
    }

    pub async fn send_message(&mut self, text: &str, images: Vec<String>, external_cancel: Option<Arc<AtomicBool>>) -> Result<TurnResult> {
        if self.running { return Err(HarDeepError::with_code("A turn is already running for this session", "SESSION_BUSY", 1)); }
        let (Some(selection), Some(client)) = (self.selection.clone(), self.client.clone()) else {
            return Err(HarDeepError::with_code("No provider/model configured for this session. Add a provider in onboarding or /provider.", "NO_PROVIDER", 1));
        };
        // build user content
        let trimmed = text.trim();
        let mut parts: Vec<Value> = Vec::new();
        if !trimmed.is_empty() { parts.push(json!({"type": "text", "text": trimmed})); }
        for img in &images { if !img.is_empty() { parts.push(json!({"type": "image_url", "image_url": {"url": img}})); } }
        if parts.is_empty() { return Err(HarDeepError::with_code("Message cannot be empty", "EMPTY_MESSAGE", 1)); }
        let has_non_text = parts.iter().any(|p| p.get("type").and_then(Value::as_str) != Some("text"));
        let content = if has_non_text { Value::Array(parts) } else { json!(trimmed) };
        let user_message = Message { role: "user".into(), content, reasoning_content: None, tool_calls: None, tool_call_id: None, name: None, thought_signature: None };
        self.running = true; self.cancel_flag.store(false, Ordering::SeqCst);
        let _cancel_mirror = external_cancel.clone().map(|ext| {
            let own = self.cancel_flag.clone();
            let alive = Arc::new(AtomicBool::new(true));
            let alive_task = alive.clone();
            let task = tokio::spawn(async move {
                while alive_task.load(Ordering::SeqCst) {
                    if ext.load(Ordering::SeqCst) { own.store(true, Ordering::SeqCst); break; }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            });
            TurnCancelMirror { alive, task }
        });
        let turn_id = format!("turn_{}", &random_id("", 5)[..10]);
        let started_at = now_ms();
        let emit_host = self.host.clone();
        let emit = |ev: Value| emit_host.emit(ev);
        emit(json!({"type": "turn_start", "sessionId": self.id, "turnId": turn_id, "text": trimmed, "mode": self.mode, "model": selection.model, "provider": selection.provider}));
        let mut steps = 0usize; let mut status = "completed".to_string(); let mut error: Option<String> = None; let mut final_text = String::new(); let mut turn_usage: Option<Usage> = None;
        let mut turn_cost_usd = 0.0f64; let mut turn_saved_usd = 0.0f64;
        let user_event = self.host.store.append_message(&mut self.session, user_message.clone(), Some(&turn_id));
        self.meta = self.session.meta.clone();
        if let Ok(ev) = &user_event { emit(json!({"type": "user_message", "sessionId": self.id, "turnId": turn_id, "eventId": ev["id"], "message": serde_json::to_value(&user_message)?, "text": trimmed, "images": images.len()})); }
        let changes_sink: Arc<Mutex<BTreeMap<String, String>>> = Arc::new(Mutex::new(self.changes.clone()));
        let plan_sink: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(self.plan.clone()));
        'outer: loop {
            if self.max_steps > 0 && steps >= self.max_steps { error = Some(format!("Reached maximum tool steps ({})", self.max_steps)); status = "error".into(); break; }
            if self.cancel_flag.load(Ordering::SeqCst) || external_cancel.as_ref().map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) { error = Some("Aborted by user".into()); status = "aborted".into(); break; }
            // Safe boundary: inject queued steering messages before the next model request.
            let mut pending_steering = self.host.take_steering(&self.id);
            if steps == 0 && !pending_steering.is_empty() {
                // A new turn may race with a just-finished turn's queue; never duplicate its own prompt.
                let own = trimmed.to_string();
                pending_steering.retain(|s| s.trim() != own);
            }
            for steer_text in pending_steering {
                let steer_msg = Message::user(&steer_text);
                let steer_ev = self.host.store.append_message(&mut self.session, steer_msg.clone(), Some(&turn_id));
                self.meta = self.session.meta.clone();
                if let Ok(ev) = &steer_ev {
                    emit(json!({"type": "user_message", "sessionId": self.id, "turnId": turn_id, "eventId": ev["id"], "message": serde_json::to_value(&steer_msg)?, "text": steer_text, "images": 0, "steering": true}));
                }
                emit(json!({"type": "steering_injected", "sessionId": self.id, "turnId": turn_id, "text": steer_text}));
            }
            steps += 1;
            let messages = self.messages();
            let tool_pack_tools = self.tools.clone();
            let mut assembled = match self.engine.prepare(&self.spine_system, &messages, &tool_pack_tools, self.last_usage_info.as_ref(), false).await {
                Ok(a) => a,
                Err(e) => { if e == "ABORTED" { status = "aborted".into(); error = Some("Aborted by user".into()); } else { status = "error".into(); error = Some(format!("Context preparation failed: {e}")); } break; }
            };
            let usage_for_ledger = self.last_usage.clone();
            annotate_ledger(&mut assembled.ledger, Some(&selection), usage_for_ledger.as_ref(), &self.spine_system, &tool_pack_tools, &self.host.config().context, None);
            let mut request_max_tokens = safe_max_tokens(selection.info.context_window, selection.info.max_output, assembled.ledger.used_tokens);
            assembled.ledger.request_max_tokens = Some(request_max_tokens);
            let mut ledger = assembled.ledger.clone();
            self.ledger = Some(ledger.clone());
            self.engine.state.last_ledger = Some(serde_json::to_value(&ledger).unwrap_or(Value::Null));
            let _ = self.host.store.save_context(&self.id, &self.engine.snapshot_state());
            emit(json!({"type": "context", "sessionId": self.id, "turnId": turn_id, "step": steps, "ledger": serde_json::to_value(&ledger)?}));
            let cfg_now = self.host.config();
            let profile = request_profile(&cfg_now, &selection, &client.kind, false);
            let mut base_body = build_chat_body_with(&selection.model, &assembled.messages, Some(&tool_pack_tools), Some(request_max_tokens), None, &selection.effort, selection.info.reasoning, selection.info.supports_effort, true, &profile);
            emit(json!({
                "type": "request_start", "sessionId": self.id, "turnId": turn_id, "step": steps,
                "messageCount": assembled.messages.len(), "toolCount": tool_pack_tools.len(),
                "estimate": ledger.used_tokens, "ratio": ledger.ratio, "maxTokens": request_max_tokens,
                "prefixHash": ledger.prefix_hash, "stablePrefixHash": ledger.stable_prefix_hash,
                "thinking": !(profile.force_thinking_off || selection.effort == "off" || selection.effort == "none") && selection.info.reasoning && profile.supports_thinking_toggle,
                "strictTools": profile.strict_tools, "serverTools": profile.extra_tools.len(),
            }));
            let req_started = now_ms();
            let sid = self.id.clone(); let tid = turn_id.clone(); let host_emit = self.host.clone();
            let partial: Arc<Mutex<(String, String)>> = Arc::new(Mutex::new((String::new(), String::new())));
            let partial_ev = partial.clone();
            let mut on_event = move |ev: StreamEvent| {
                match &ev {
                    StreamEvent::Reasoning(delta) => partial_ev.lock().unwrap().1.push_str(delta),
                    StreamEvent::Text(delta) => partial_ev.lock().unwrap().0.push_str(delta),
                    _ => {}
                }
                match ev {
                    StreamEvent::Reasoning(delta) => host_emit.emit(json!({"type": "reasoning_delta", "sessionId": sid, "turnId": tid, "step": steps, "delta": delta})),
                    StreamEvent::Text(delta) => host_emit.emit(json!({"type": "text_delta", "sessionId": sid, "turnId": tid, "step": steps, "delta": delta})),
                    StreamEvent::ToolCallStart { index, name, .. } => host_emit.emit(json!({"type": "tool_call_preview", "sessionId": sid, "turnId": tid, "step": steps, "index": index, "name": name})),
                }
            };
            let host_retry = self.host.clone(); let sid_r = self.id.clone(); let tid_r = turn_id.clone();
            let mut on_retry = |r: RetryEvent| host_retry.emit(json!({"type": "provider_retry", "sessionId": sid_r, "turnId": tid_r, "step": steps, "purpose": "chat", "attempt": r.attempt, "maxRetries": r.max_retries, "delayMs": r.delay_ms, "status": r.error.status, "message": r.error.message}));
            let mut round_body = base_body.clone();
            let mut accumulated_text = String::new();
            let mut accumulated_reasoning = String::new();
            let mut step_usage: Option<Usage> = None;
            let mut step_cost = 0.0f64;
            let mut step_saved = 0.0f64;
            let mut last_cost: Option<CostBreakdown> = None;
            let mut continuations = 0u32;
            let mut capacity_retries = 0u32;
            let mut overflow_recoveries = 0u32;
            let max_continuations = 2u32;
            let max_capacity = cfg_now.provider_runtime.max_retries.clamp(1, 3) as u32;
            let mut final_result: Option<CompletionResult> = None;
            let mut forced: Option<(String, String)> = None;
            let mut aborted = false;
            loop {
                { let mut p = partial.lock().unwrap(); p.0.clear(); p.1.clear(); }
                let attempt = {
                    let stream_fut = client.stream_completion(&round_body, &mut on_event, &mut on_retry);
                    tokio::pin!(stream_fut);
                    let cancel_wait = crate::tools::wait_cancel(Some(self.cancel_flag.clone()));
                    tokio::pin!(cancel_wait);
                    tokio::select! {
                        res = &mut stream_fut => res,
                        _ = &mut cancel_wait => Err(crate::provider::ProviderError::new("Cancelled by user").code("ABORTED").status(499)),
                    }
                };
                let mut result = match attempt {
                    Ok(r) => r,
                    Err(e) => {
                        if e.code == "ABORTED" || self.cancel_flag.load(Ordering::SeqCst) { aborted = true; break; }
                        if crate::provider::is_context_overflow_error(&e) && overflow_recoveries < 2 && !self.cancel_flag.load(Ordering::SeqCst) {
                            overflow_recoveries += 1;
                            emit(json!({"type": "provider_retry", "sessionId": self.id, "turnId": turn_id, "step": steps, "purpose": "context-overflow-recovery", "attempt": overflow_recoveries, "maxRetries": 2, "status": e.status, "message": format!("context overflow; compacting and retrying: {}", e.message)}));
                            match self.engine.recover_overflow(&self.spine_system, &messages, &tool_pack_tools).await {
                                Ok(mut recovered) => {
                                    request_max_tokens = safe_max_tokens(selection.info.context_window, selection.info.max_output, recovered.ledger.used_tokens);
                                    recovered.ledger.request_max_tokens = Some(request_max_tokens);
                                    annotate_ledger(&mut recovered.ledger, Some(&selection), self.last_usage.clone().as_ref(), &self.spine_system, &tool_pack_tools, &self.host.config().context, None);
                                    assembled = recovered;
                                    ledger = assembled.ledger.clone();
                                    self.ledger = Some(ledger.clone());
                                    self.engine.state.last_ledger = Some(serde_json::to_value(&ledger).unwrap_or(Value::Null));
                                    let _ = self.host.store.save_context(&self.id, &self.engine.snapshot_state());
                                    emit(json!({"type": "context", "sessionId": self.id, "turnId": turn_id, "step": steps, "ledger": serde_json::to_value(&ledger)?, "overflowRecovery": true}));
                                    base_body = build_chat_body_with(&selection.model, &assembled.messages, Some(&tool_pack_tools), Some(request_max_tokens), None, &selection.effort, selection.info.reasoning, selection.info.supports_effort, true, &profile);
                                    round_body = base_body.clone();
                                    { let mut p = partial.lock().unwrap(); p.0.clear(); p.1.clear(); }
                                    accumulated_text.clear(); accumulated_reasoning.clear();
                                    continue;
                                }
                                Err(err) => {
                                    forced = Some(("error".into(), format!("Context overflow and compaction failed: {err}")));
                                    break;
                                }
                            }
                        }
                        let (partial_text, partial_reasoning) = { let p = partial.lock().unwrap(); (p.0.clone(), p.1.clone()) };
                        let combined_text = format!("{}{}", accumulated_text, partial_text);
                        let combined_reasoning = format!("{}{}", accumulated_reasoning, partial_reasoning);
                        let resumable = matches!(e.code.as_str(), "STREAM_IDLE" | "STREAM_INTERRUPTED" | "NETWORK" | "EMPTY_RESPONSE" | "STREAM_MALFORMED");
                        if resumable && (!combined_text.is_empty() || !combined_reasoning.is_empty()) && continuations < max_continuations && !self.cancel_flag.load(Ordering::SeqCst) {
                            continuations += 1;
                            accumulated_text = combined_text;
                            accumulated_reasoning = combined_reasoning;
                            let pr = if accumulated_reasoning.is_empty() { None } else { Some(accumulated_reasoning.as_str()) };
                            let use_prefix = selection.info.supports_prefix_continuation && client.supports_beta_features(&base_body);
                            round_body = build_prefix_continuation_body(&base_body, &accumulated_text, pr, use_prefix);
                            emit(json!({"type": "provider_continue", "sessionId": self.id, "turnId": turn_id, "step": steps, "finishReason": e.code.clone(), "continuation": continuations, "prefix": use_prefix, "chars": accumulated_text.chars().count()}));
                            continue;
                        }
                        if !combined_text.is_empty() || !combined_reasoning.is_empty() {
                            let mut msg = Message::new("assistant", json!(combined_text));
                            if !combined_reasoning.is_empty() { msg.reasoning_content = Some(combined_reasoning); }
                            final_result = Some(CompletionResult { message: msg, finish_reason: Some(e.code.to_lowercase()), usage: None, ttft_ms: None, request_started_at: req_started as u64 });
                        }
                        forced = Some(("error".into(), e.message));
                        break;
                    }
                };
                if let Some(usage) = &result.usage {
                    // Online token calibration: compare the real prompt size with the estimate
                    // that was sent. Continuation/capacity rounds change the body (prefill), so
                    // only the first response of a step against the plain request body counts.
                    if step_usage.is_none() && round_body == base_body && usage.input_tokens > 0 {
                        if self.engine.observe_prompt_tokens(usage.input_tokens, ledger.used_tokens) {
                            let _ = self.host.store.save_context(&self.id, &self.engine.snapshot_state());
                        }
                    }
                    step_usage = Some(add_usage(step_usage.as_ref(), Some(usage)));
                    if let Some(c) = estimate_usage_cost(&selection.model, selection.info.pricing.as_ref(), usage, now_secs()) {
                        step_cost += c.total_usd; step_saved += c.cache_saved_usd; last_cost = Some(c);
                    }
                    self.last_usage = Some(usage.clone());
                    self.last_usage_info = Some(LastUsageInfo { input_tokens: usage.input_tokens, cache_hit_rate: usage.cache_hit_rate });
                }
                let finish = result.finish_reason.clone().unwrap_or_default();
                let text_now = result.message.text();
                let reasoning_now = result.message.reasoning_content.clone().unwrap_or_default();
                let calls_now = result.message.tool_calls.as_ref().map(|c| !c.is_empty()).unwrap_or(false);
                if is_capacity_finish(&finish) && text_now.is_empty() && reasoning_now.is_empty() && !calls_now
                    && accumulated_text.is_empty() && accumulated_reasoning.is_empty() && capacity_retries < max_capacity
                    && !self.cancel_flag.load(Ordering::SeqCst)
                {
                    capacity_retries += 1;
                    let delay = compute_backoff(capacity_retries - 1, cfg_now.provider_runtime.base_delay_ms.min(250), cfg_now.provider_runtime.max_delay_ms.min(2000), 0.1, 0.5, None);
                    emit(json!({"type": "provider_retry", "sessionId": self.id, "turnId": turn_id, "step": steps, "purpose": "chat-capacity", "attempt": capacity_retries, "maxRetries": max_capacity, "delayMs": delay, "message": format!("provider reported {finish}; retrying before output")}));
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    continue;
                }
                let has_partial = !accumulated_text.is_empty() || !text_now.is_empty() || !accumulated_reasoning.is_empty() || !reasoning_now.is_empty();
                let merged_text = if accumulated_text.is_empty() { text_now } else { format!("{}{}", accumulated_text, text_now) };
                let merged_reasoning = if accumulated_reasoning.is_empty() { reasoning_now } else { format!("{}{}", accumulated_reasoning, reasoning_now) };
                if (finish == "length" || is_capacity_finish(&finish)) && !calls_now && has_partial && continuations < max_continuations && !self.cancel_flag.load(Ordering::SeqCst) {
                    continuations += 1;
                    accumulated_text = merged_text;
                    accumulated_reasoning = merged_reasoning;
                    let partial_reasoning = if accumulated_reasoning.is_empty() { None } else { Some(accumulated_reasoning.as_str()) };
                    let use_prefix = selection.info.supports_prefix_continuation && client.supports_beta_features(&base_body);
                    round_body = build_prefix_continuation_body(&base_body, &accumulated_text, partial_reasoning, use_prefix);
                    emit(json!({"type": "provider_continue", "sessionId": self.id, "turnId": turn_id, "step": steps, "finishReason": finish, "continuation": continuations, "prefix": use_prefix, "chars": accumulated_text.chars().count()}));
                    continue;
                }
                result.message.content = json!(merged_text);
                if !merged_reasoning.is_empty() { result.message.reasoning_content = Some(merged_reasoning); }
                if finish == "length" || is_capacity_finish(&finish) {
                    forced = Some(("incomplete".into(), if finish == "length" { format!("Response reached the output limit after {} continuation(s)", continuations) } else { format!("Provider reported {} after {} continuation(s)", finish, continuations) }));
                } else if finish == "content_filter" {
                    forced = Some(("error".into(), "Response blocked by provider content filter".into()));
                }
                final_result = Some(result);
                break;
            }
            if aborted { status = "aborted".into(); error = Some("Aborted by user".into()); break 'outer; }
            let Some(mut result) = final_result else {
                if let Some((st, msg)) = forced { status = st; error = Some(msg); } else { status = "error".into(); error = Some("Provider returned no result".into()); }
                break 'outer;
            };
            let latency_ms = now_ms().saturating_sub(req_started) as u64;
            turn_cost_usd += step_cost; turn_saved_usd += step_saved;
            if let Some(usage) = step_usage.as_ref() {
                turn_usage = Some(add_usage(turn_usage.as_ref(), Some(usage)));
                let mut totals = self.meta.extra.get("totals").cloned().unwrap_or_else(|| json!({"inputTokens":0,"outputTokens":0,"cachedTokens":0,"cacheMissTokens":0,"requests":0,"turns":0,"costUsd":0.0,"cacheSavedUsd":0.0}));
                let add = |totals: &mut Value, key: &str, val: u64| { let cur = totals.get(key).and_then(Value::as_u64).unwrap_or(0); totals[key] = json!(cur + val); };
                let add_f = |totals: &mut Value, key: &str, val: f64| { let cur = totals.get(key).and_then(Value::as_f64).unwrap_or(0.0); totals[key] = json!(cur + val); };
                add(&mut totals, "inputTokens", usage.input_tokens); add(&mut totals, "outputTokens", usage.output_tokens); add(&mut totals, "cachedTokens", usage.cached_tokens); add(&mut totals, "cacheMissTokens", usage.cache_miss_tokens); add(&mut totals, "requests", usage.requests.unwrap_or(1));
                add_f(&mut totals, "costUsd", step_cost); add_f(&mut totals, "cacheSavedUsd", step_saved);
                self.meta.extra.insert("totals".into(), totals);
                {
                    let mut map = self.meta.extra.get("turnStats").and_then(Value::as_object).cloned().unwrap_or_default();
                    let updated = {
                        let entry = map.entry(turn_id.clone()).or_insert_with(|| json!({"inputTokens":0,"outputTokens":0,"cachedTokens":0,"cacheMissTokens":0,"requests":0,"costUsd":0.0,"cacheSavedUsd":0.0}));
                        let add_u = |e: &mut Value, key: &str, val: u64| { let cur = e.get(key).and_then(Value::as_u64).unwrap_or(0); e[key] = json!(cur + val); };
                        let add_f2 = |e: &mut Value, key: &str, val: f64| { let cur = e.get(key).and_then(Value::as_f64).unwrap_or(0.0); e[key] = json!(cur + val); };
                        add_u(entry, "inputTokens", usage.input_tokens); add_u(entry, "outputTokens", usage.output_tokens); add_u(entry, "cachedTokens", usage.cached_tokens); add_u(entry, "cacheMissTokens", usage.cache_miss_tokens); add_u(entry, "requests", usage.requests.unwrap_or(1));
                        add_f2(entry, "costUsd", step_cost); add_f2(entry, "cacheSavedUsd", step_saved);
                        entry.clone()
                    };
                    map.insert(turn_id.clone(), updated);
                    self.meta.extra.insert("turnStats".into(), Value::Object(map));
                }
                let last_usage = self.last_usage.clone().unwrap_or_else(|| usage.clone());
                self.meta.extra.insert("lastRequestUsage".into(), json!({
                    "turnId": turn_id,
                    "inputTokens": last_usage.input_tokens, "outputTokens": last_usage.output_tokens,
                    "cachedTokens": last_usage.cached_tokens, "cacheMissTokens": last_usage.cache_miss_tokens,
                    "cacheHitRate": last_usage.cache_hit_rate, "cacheReported": last_usage.cache_reported,
                    "reasoningTokens": last_usage.reasoning_tokens,
                    "costUsd": last_cost.as_ref().map(|c| c.total_usd),
                    "cacheSavedUsd": last_cost.as_ref().map(|c| c.cache_saved_usd),
                    "pricingPeriod": last_cost.as_ref().map(|c| c.period.clone()),
                    "ts": now_iso()
                }));
            }
            result.usage = step_usage.clone();
            self.session.meta = self.meta.clone();
            let msg = result.message.clone();
            let text_part = msg.text();
            let raw_has_tools = msg.tool_calls.as_ref().map(|c| !c.is_empty()).unwrap_or(false);
            let forced_pending = forced.is_some();
            let dropped_tool_calls = if raw_has_tools && forced_pending { msg.tool_calls.as_ref().map(|c| c.len()).unwrap_or(0) } else { 0 };
            let has_tools = raw_has_tools && !forced_pending;
            let assistant_message = Message {
                role: "assistant".into(),
                content: if text_part.is_empty() && has_tools { json!("") } else { json!(text_part) },
                reasoning_content: if msg.reasoning_content.as_deref().unwrap_or("").is_empty() { None } else { msg.reasoning_content.clone() },
                tool_calls: if has_tools { msg.tool_calls.clone() } else { None },
                tool_call_id: None, name: None,
                thought_signature: msg.thought_signature.clone(),
            };
            let has_assistant_payload = !text_part.is_empty() || assistant_message.reasoning_content.as_deref().unwrap_or("").trim().len() > 0 || has_tools;
            if has_assistant_payload {
                let _ = self.host.store.append_message(&mut self.session, assistant_message.clone(), Some(&turn_id));
                self.meta = self.session.meta.clone();
            }
            if !text_part.is_empty() { final_text = text_part.clone(); }
            if !text_part.is_empty() || assistant_message.reasoning_content.as_deref().map(|r| !r.trim().is_empty()).unwrap_or(false) {
                if let Some(arr) = self.meta.extra.get_mut("assistantStats").and_then(Value::as_array_mut) {
                    arr.push(json!({"turnId": turn_id, "inputTokens": result.usage.as_ref().map(|u| u.input_tokens).unwrap_or(0), "outputTokens": result.usage.as_ref().map(|u| u.output_tokens).unwrap_or(0), "cachedTokens": result.usage.as_ref().map(|u| u.cached_tokens).unwrap_or(0), "cacheMissTokens": result.usage.as_ref().map(|u| u.cache_miss_tokens).unwrap_or(0), "reasoningTokens": result.usage.as_ref().map(|u| u.reasoning_tokens).unwrap_or(0), "cacheHitRate": result.usage.as_ref().map(|u| u.cache_hit_rate).unwrap_or(0.0), "latencyMs": latency_ms, "ttftMs": result.ttft_ms, "costUsd": step_cost, "cacheSavedUsd": step_saved, "continuations": continuations, "ts": now_iso()}));
                } else {
                    let entry = json!([{"turnId": turn_id, "inputTokens": result.usage.as_ref().map(|u| u.input_tokens).unwrap_or(0), "outputTokens": result.usage.as_ref().map(|u| u.output_tokens).unwrap_or(0), "cachedTokens": result.usage.as_ref().map(|u| u.cached_tokens).unwrap_or(0), "cacheMissTokens": result.usage.as_ref().map(|u| u.cache_miss_tokens).unwrap_or(0), "reasoningTokens": result.usage.as_ref().map(|u| u.reasoning_tokens).unwrap_or(0), "cacheHitRate": result.usage.as_ref().map(|u| u.cache_hit_rate).unwrap_or(0.0), "latencyMs": latency_ms, "ttftMs": result.ttft_ms, "costUsd": step_cost, "cacheSavedUsd": step_saved, "continuations": continuations, "ts": now_iso()}]);
                    self.meta.extra.insert("assistantStats".into(), entry);
                }
            }
            emit(json!({"type": "assistant_message", "sessionId": self.id, "turnId": turn_id, "step": steps, "message": serde_json::to_value(&assistant_message)?, "usage": result.usage, "ttftMs": result.ttft_ms, "latencyMs": latency_ms, "finishReason": result.finish_reason, "cost": last_cost.as_ref().map(|c| c.to_json()), "continuations": continuations, "droppedToolCalls": dropped_tool_calls}));
            if let Some((st, msg)) = forced { status = st; error = Some(msg); break 'outer; }
            // update goal turn tracking once per turn (after first assistant response)
            if steps == 1 {
                if let Ok(Some(goal)) = self.host.goals.get(&self.id) { let _ = self.host.goals.record_turn(&self.id, turn_usage.as_ref().map(|u| u.total_tokens).unwrap_or(0)); let _ = goal; }
            }
            if !has_tools {
                if self.host.has_steering(&self.id) { continue; }
                break 'outer;
            }
            let calls = assistant_message.tool_calls.clone().unwrap_or_default();
            for call in calls {
                if self.cancel_flag.load(Ordering::SeqCst) || external_cancel.as_ref().map(|f| f.load(Ordering::SeqCst)).unwrap_or(false) { status = "aborted".into(); error = Some("Aborted by user".into()); break 'outer; }
                let name = call.function.name.clone();
                let raw_arguments = call.function.arguments.trim();
                // Malformed or non-object arguments must surface as a tool error the model can
                // read and repair, never as a silent `{}` that looks like an empty call.
                let parsed_args: std::result::Result<Value, String> = if raw_arguments.is_empty() { Ok(json!({})) } else {
                    match serde_json::from_str::<Value>(raw_arguments) {
                        Ok(v) if v.is_object() => Ok(v),
                        Ok(v) => Err(format!("arguments must be a JSON object, got {}", json_value_kind(&v))),
                        Err(e) => Err(format!("arguments are not valid JSON ({e})")),
                    }
                };
                let args_error = parsed_args.as_ref().err().map(|detail| format!(
                    "Invalid arguments for tool `{name}`: {detail}. Raw arguments received: {} The tool was not executed; re-issue the call with a complete, valid JSON object matching the tool schema.",
                    clip_for_error(raw_arguments, 600)
                ));
                let args: Value = parsed_args.unwrap_or_else(|_| json!({}));
                let mut tool_start_event = json!({"type": "tool_start", "sessionId": self.id, "turnId": turn_id, "id": call.id, "name": name, "args": args});
                if let Some(err) = &args_error { tool_start_event["argsError"] = json!(err); }
                emit(tool_start_event);
                let tool_started = Instant::now();
                let ctx = self.make_tool_context(&turn_id, changes_sink.clone(), plan_sink.clone());
                let registry = self.host.registry();
                let tool_result = match &args_error {
                    Some(err) => Err(HarDeepError::with_code(err.clone(), "INVALID_JSON", 1)),
                    None => registry.execute(&name, &args, &ctx).await,
                };
                let duration_ms = tool_started.elapsed().as_millis() as u64;
                let (status_str, output_text, stored_content) = match tool_result {
                    Ok(out) => { let text = out.text(); let content = match &out { ToolOutput::Multimodal { text, images, .. } => { let mut arr = vec![json!({"type": "text", "text": text})]; for img in images { arr.push(json!({"type": "image_url", "image_url": {"url": img}})); } Value::Array(arr) }, ToolOutput::Text(s) => json!(s) }; ("done", text, content) }
                    Err(e) => ("failed", format!("Error: {}", e.message), json!(format!("Error: {}", e.message))),
                };
                emit(json!({"type": "tool_end", "sessionId": self.id, "turnId": turn_id, "id": call.id, "name": name, "args": args, "status": status_str, "output": output_text, "durationMs": duration_ms}));
                let tool_message = Message { role: "tool".into(), content: stored_content, reasoning_content: None, tool_calls: None, tool_call_id: Some(call.id.clone()), name: Some(name), thought_signature: None };
                let _ = self.host.store.append_message(&mut self.session, tool_message, Some(&turn_id));
                self.meta = self.session.meta.clone();
            }
            self.changes = changes_sink.lock().unwrap().clone();
            self.plan = plan_sink.lock().unwrap().clone();
            self.meta.set_changes(&self.changes); self.meta.set_plan(self.plan.clone());
            let _ = self.save_meta();
        }
        if status == "completed" {
            if let Ok(Some(goal)) = self.host.goals.get(&self.id) {
                if let Some((new_status, detail)) = self.host.goals.extract_marker(&final_text) {
                    let _ = self.host.goals.set_status(&self.id, &new_status, if new_status == "completed" { detail.as_deref() } else { None }, if new_status == "blocked" { detail.as_deref() } else { None }, None, None);
                }
                let _ = goal;
            }
        }
        self.fill_missing_tool_results(&turn_id);
        if status != "completed" {
            let pending = self.host.take_steering(&self.id);
            if !pending.is_empty() {
                emit(json!({"type": "steering_returned", "sessionId": self.id, "turnId": turn_id, "messages": pending}));
            }
        }
        self.running = false;
        // update totals turns on completion
        if let Some(totals) = self.meta.extra.get_mut("totals") { let cur = totals.get("turns").and_then(Value::as_u64).unwrap_or(0); totals["turns"] = json!(cur + 1); }
        let _ = self.save_meta();
        if let Some(err) = &error {
            emit(json!({"type": "error", "sessionId": self.id, "turnId": turn_id, "message": err}));
        }
        emit(json!({"type": "turn_end", "sessionId": self.id, "turnId": turn_id, "status": status, "text": final_text, "error": error, "usage": turn_usage, "steps": steps, "costUsd": turn_cost_usd, "cacheSavedUsd": turn_saved_usd, "durationMs": now_ms().saturating_sub(started_at) as u64}));
        Ok(TurnResult { status, text: final_text, error, usage: turn_usage, steps })
    }
}
