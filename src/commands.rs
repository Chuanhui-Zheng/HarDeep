use crate::core::*;
use crate::context::*;
use crate::host::*;
use crate::provider::*;
use crate::runtime::*;
use crate::tools::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use tokio::sync::Mutex as AsyncMutex;
use std::sync::Arc;

pub fn general_help() -> String {
    format!("HarDeep {VERSION} — a DeepSeek-native terminal coding agent with a tide-staged context economy

Usage:
  hardeep [options]                         Start the interactive TUI
  hardeep exec [options] \"<prompt>\" | -     Headless run (text or --jsonl events)
  hardeep doctor [--online] [--json]        Check key, endpoint, trust, sandbox and storage
  hardeep blueprint [--json]                Print the routed model, context budget, tools and policy
  hardeep compact [--session id] [--json]   Force fold the current session history
  hardeep context [--session id] [--json]   Show the current context ledger without folding
  hardeep rewind [--at n] [--dry-run]       Preview or restore files + conversation to before a user turn
  hardeep sessions [list|show|rename|archive|delete|fork]
  hardeep workflow [list|show|run <name> \"<task>\"]
  hardeep goal [status|set \"<objective>\"|pause|resume|done|clear]
  hardeep memory [list|add \"<text>\"|remove <id>] [--scope user|project]
  hardeep config [path|list|get <key>|set <key> <value>]
  hardeep mcp [list|tools|resources|read <uri>|call <server> <tool> <json>|add|remove]
  hardeep extension [list|install <npm/git/path>|remove <name>|prompt [list|show|render]]
  hardeep prompt [list|render <name> [args]]  Render a prompt template
  hardeep trust | untrust                    Persist workspace trust for this folder
  hardeep update [--check]                  Check for a newer release and optionally update
  hardeep version

TUI options:
  --resume [session-id]    Resume the latest or a specific session
  --fork <session-id>      Fork a saved session and resume the copy
  -C, --cwd <dir>          Workspace directory (default: current directory)
  --theme <name>           abyss | dawn | kelp | mono
  --plan | --yolo          Start in read-only plan mode / Full access
  --model <id> --provider <id> --base-url <url> --kind <auto|openai-compatible|anthropic-compatible|deepseek|gemini> --effort <off|low|high|max>
  --trust | --untrusted    Override workspace trust for this invocation
  --tool-pack all|core|core+<tool>,...  Tool manifest (default: all; core is minimal)

Examples:
  hardeep
  hardeep exec --verifier \"npm test\" \"Fix the failing test\"
  hardeep exec --jsonl --goal \"Ship the parser fix\" \"Start working\"
  printf '%s' \"$PROMPT\" | hardeep exec -
  hardeep doctor --online

Environment:
  HARDEEP_HOME             Override ~/.hardeep
  DEEPSEEK_API_KEY         DeepSeek API key (also read from ~/.hardeep/auth.json)
  HARDEEP_API_KEY          Fallback key for custom providers
  HARDEEP_COLOR            truecolor | 256 | 16 | none

Website: https://chuanhui-zheng.github.io/HarDeep/ · MIT licensed · written in Rust
")
}
pub fn command_help(command: &str) -> Option<String> {
    let s = match command {
        "exec" => "Usage: hardeep exec [options] \"<prompt>\" | -\n       hardeep exec resume [--last|<session-id>] [options] \"<prompt>\"\n\nHeadless run. Streams structured events with --jsonl, optionally gates the run\non a verifier command, and can drive a persistent goal with --goal.\n\nOptions:\n  --jsonl, --output-format jsonl   Emit one JSON event per line\n  --verifier \"<command>\"           Run after the turn; on failure the agent is asked to fix it\n  --goal \"<objective>\"             Set a persistent goal and auto-continue until complete/limit\n  --last                           With resume: continue the most recent session in this workspace\n  --trust                          Trust this workspace for this invocation\n  --yolo                           Full access (full-auto mode)\n  --plan                           Read-only plan mode\n  --image <path>                   Attach an image (PNG/JPEG/WebP/GIF) to the prompt\n  --model <id> --provider <id> --base-url <url> --effort <off|low|high|max>\n  -C, --cwd <dir>                  Workspace directory\n",
        "doctor" => "Usage: hardeep doctor [--online] [--json] [--trust]\nChecks Rust runtime, storage, workspace trust, endpoint, API key (masked), model window, sandbox probe, summary cache, workflows, and optionally /models connectivity.\n",
        "blueprint" => "Usage: hardeep blueprint [--json] [--model id] [--provider id] [--tool-pack core|all|core+<tool>,...]\nDeterministic read-only report of the routed model, input budget, watermarks, hold band, tool packs and schema tokens, approval rules, and sandbox backend.\n",
        "compact" | "context" => "Usage: hardeep context|compact [--session <id> | --last] [--json]\nShows the context ledger; compact additionally forces an append-only chronicle fold.\n",
        "rewind" => "Usage: hardeep rewind [--session <id> | --last] [--at <user-turn-index>] [--dry-run] [--json]\nWithout --at, lists user turns. With --at, previews or applies file restoration and transcript truncation. Backups are written before applying.\n",
        "sessions" | "session" => "Usage: hardeep sessions [list|show <id>|rename <id> <title>|archive <id>|unarchive <id>|delete <id>|fork <id>] [--all] [--json]\n",
        "workflow" | "workflows" => "Usage: hardeep workflow [list|show <name>|run <name> \"<task>\"] [--json]\nBuilt-in workflows: review, plan. User workflows live in ~/.hardeep/workflows; project workflows in .hardeep/workflows load only after trust.\n",
        "goal" | "goals" => "Usage: hardeep goal [status|list|set \"<objective>\"|pause|resume|done|block|clear] [--session <id>|--last] [--budget <tokens>] [--json]\nGoals are per session and persist in ~/.hardeep/goals.json. TUI sessions auto-continue active goals until GOAL_COMPLETE/GOAL_BLOCKED, the turn limit, or the token budget.\n",
        "memory" => "Usage: hardeep memory [list [query]|add \"<text>\" [--scope user|project]|remove <id>] [--json]\nProject memory lives in .hardeep/memory.jsonl and requires trust; user memory lives in ~/.hardeep/memory.jsonl.\n",
        "config" => "Usage: hardeep config [path|list|get <key>|set <key> <value>] [--json]\nKeys are dotted paths (e.g. context.compactAt, theme, toolPack). API keys are refused here; use the TUI or auth.json.\n",
        "mcp" => "Usage: hardeep mcp [list|tools|resources|read <uri>|call <server> <tool> [json]|add <name> --command <cmd> [--args \"a b\"] | --url <url>|remove <name>|enable|disable] [--json]\nMCP servers live under mcp.servers in config.json. Tools are exposed as mcp__<server>__<tool>; resources via mcp_list_resources / mcp_read_resource.\n",
        "extension" | "package" | "packages" => "Usage: hardeep extension [list|install <npm-spec|git:...|./dir|npm:pkg>|remove <name|source>|prompt [list|show <name>|render <name> [args]]] [--json]\nInstalls Pi-compatible packages (pi manifest or conventional extensions/ prompts/ themes/ skills/ dirs) under ~/.hardeep/packages and records them in config.extensions.packages.\n",
        "prompt" => "Usage: hardeep prompt <name> [args] | hardeep prompt list\nRenders a prompt template from ~/.hardeep/prompts, .hardeep/prompts or installed packages; $ARGUMENTS, $@ and $1..$9 are substituted.\n",
        "trust" => "Usage: hardeep trust [-C <dir>]\nPersists trust for the workspace so project instructions (HARDEEP.md/AGENTS.md), config preferences, skills and workflows load. Trust never widens the read-only plan ceiling or bypasses approval rules.\n",
        "update" => "Usage: hardeep update [--check] [--json]\nChecks GitHub releases for a newer HarDeep version and prints or performs the update when available.\n",
        _ => return None,
    };
    Some(s.to_string())
}

// ── argv parsing ────────────────────────────────────────────────────────
#[derive(Debug, Clone, Default)]
pub struct ParsedArgs { pub flags: BTreeMap<String, Value>, pub positionals: Vec<String>, pub command_index: Option<usize> }
impl ParsedArgs {
    pub fn has(&self, name: &str) -> bool { self.flags.get(name).and_then(Value::as_bool).unwrap_or(false) }
    pub fn flag_str(&self, name: &str) -> Option<String> { self.flags.get(name).and_then(Value::as_str).map(String::from) }
    pub fn flag_u64(&self, name: &str) -> Option<u64> { self.flags.get(name).and_then(Value::as_u64) }
}
pub fn parse_argv(argv: &[String]) -> Result<ParsedArgs> {
    let value_flags = ["model", "provider", "api-key", "base-url", "mode", "effort", "theme", "tool-pack", "cwd", "home", "verifier", "session", "at", "output-format", "goal", "scope", "name", "description", "kind", "label", "budget", "fork", "image", "command", "url", "args", "transport", "server", "timeout"];
    let optional_value = ["resume"];
    let bool_flags = ["yolo", "plan", "trust", "untrusted", "version", "help", "json", "jsonl", "last", "dry-run", "all", "continue", "online", "staged", "overwrite", "stdin", "no-color", "keep", "force", "check"];
    let mut flags: BTreeMap<String, Value> = BTreeMap::new();
    let mut positionals = Vec::new();
    let mut command_index: Option<usize> = None;
    let mut end_of_flags = false;
    let mut i = 0usize;
    while i < argv.len() {
        let mut arg = argv[i].clone();
        if end_of_flags { if command_index.is_none() { command_index = Some(i); } positionals.push(arg); i += 1; continue; }
        if arg == "--" { end_of_flags = true; i += 1; continue; }
        if arg == "-h" { arg = "--help".into(); }
        else if arg == "-v" { arg = "--version".into(); }
        else if arg == "-C" { arg = "--cwd".into(); }
        else if arg == "-c" { arg = "--continue".into(); }
        else if arg == "-m" { arg = "--model".into(); }
        if !arg.starts_with('-') || arg == "-" { if command_index.is_none() { command_index = Some(i); } positionals.push(arg); i += 1; continue; }
        if let Some(rest) = arg.strip_prefix("--") {
            let (raw_name, inline) = match rest.split_once('=') { Some((n, v)) => (n.to_string(), Some(v.to_string())), None => (rest.to_string(), None) };
            let name = raw_name.as_str();
            if value_flags.contains(&name) {
                let value = if let Some(v) = inline { v } else {
                    let Some(next) = argv.get(i + 1) else { return Err(HarDeepError::usage(format!("Option --{name} requires a value"))); };
                    if next.starts_with('-') && next != "-" { return Err(HarDeepError::usage(format!("Option --{name} requires a value"))); }
                    i += 1; next.clone()
                };
                flags.insert(name.into(), if name == "timeout" || name == "budget" { value.parse::<u64>().map(|n| json!(n)).unwrap_or(json!(value)) } else { json!(value) });
                i += 1; continue;
            }
            if optional_value.contains(&name) {
                if let Some(v) = inline { flags.insert(name.into(), json!(v)); }
                else if let Some(next) = argv.get(i + 1) { if !next.starts_with('-') { flags.insert(name.into(), json!(next)); i += 1; } else { flags.insert(name.into(), json!(true)); } }
                else { flags.insert(name.into(), json!(true)); }
                i += 1; continue;
            }
            if bool_flags.contains(&name) {
                let v = match inline { Some(x) => !["false", "0", "no", "off"].contains(&x.to_lowercase().as_str()), None => true };
                flags.insert(name.into(), json!(v)); i += 1; continue;
            }
            return Err(HarDeepError::usage(format!("Unknown option: --{name}")));
        }
        return Err(HarDeepError::usage(format!("Unknown option: {arg}")));
    }
    if flags.get("plan").and_then(Value::as_bool).unwrap_or(false) && flags.get("yolo").and_then(Value::as_bool).unwrap_or(false) { return Err(HarDeepError::usage("Use either --plan or --yolo, not both")); }
    if flags.get("jsonl").and_then(Value::as_bool).unwrap_or(false) { flags.insert("output-format".into(), json!("jsonl")); }
    if let Some(f) = flags.get("output-format").and_then(Value::as_str) { if !["text", "jsonl", "json"].contains(&f) { return Err(HarDeepError::usage("--output-format must be text or jsonl")); } }
    if let Some(m) = flags.get("mode").and_then(Value::as_str) { if !MODES.contains(&m) { return Err(HarDeepError::usage("--mode must be plan|suggest|auto-edit|full-auto")); } }
    if let Some(tp) = flags.get("tool-pack").and_then(Value::as_str) { if !valid_tool_pack(tp) { return Err(HarDeepError::usage("--tool-pack must be core|all or core+<tool>,<tool>")); } }
    Ok(ParsedArgs { flags, positionals, command_index })
}
pub fn host_options_from_flags(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> HostOptions {
    let mode = if parsed.has("plan") { Some("plan".into()) } else if parsed.has("yolo") { Some("full-auto".into()) } else { parsed.flag_str("mode") };
    HostOptions {
        cwd: Some(normalize_path(Path::new(parsed.flag_str("cwd").as_deref().unwrap_or(".")))),
        home: parsed.flag_str("home").map(PathBuf::from),
        trusted: if parsed.has("trust") { Some(true) } else if parsed.has("untrusted") { Some(false) } else { None },
        api_key: parsed.flag_str("api-key").or_else(|| env.get("HARDEEP_API_KEY").cloned()).filter(|s| !s.is_empty()).or(None),
        provider: parsed.flag_str("provider"), model: parsed.flag_str("model"), base_url: parsed.flag_str("base-url"),
        kind: parsed.flag_str("kind"), effort: parsed.flag_str("effort"), mode, theme: parsed.flag_str("theme"), tool_pack: parsed.flag_str("tool-pack"),
        env: Some(env.clone()),
    }
}
fn env_map() -> BTreeMap<String, String> { std::env::vars().collect() }
fn print_json(v: &Value) { println!("{}", json_pretty(v)); }
fn env_home(parsed: &ParsedArgs) -> PathBuf { hardeep_home(parsed.flag_str("home").as_deref()) }
fn write_err(msg: &str) { eprintln!("{msg}"); }

// ── blueprint ───────────────────────────────────────────────────────────
pub fn build_blueprint(host: &Host) -> Value {
    let cfg = host.config();
    let sel = host.selection();
    let budget = sel.as_ref().map(|s| input_budget(s.info.context_window, s.info.max_output));
    let det = detect_sandbox();
    let reg = host.registry();
    let core_names = reg.names("core");
    let all_names = reg.names("all");
    let core_spec_tokens = estimate_tools_tokens(&reg.specs("core"));
    let all_spec_tokens = estimate_tools_tokens(&reg.specs("all"));
    let extended: Vec<String> = all_names.iter().filter(|n| !core_names.contains(n)).cloned().collect();
    let warm_hold = (cfg.context.compact_at + cfg.context.defer_growth).min(cfg.context.critical_at);
    let provider = match &sel {
        Some(s) => json!({"id": s.provider, "kind": s.provider_kind, "baseUrl": s.base_url, "model": s.model, "effort": s.effort, "reasoning": s.info.reasoning, "supportsEffort": s.info.supports_effort, "contextWindow": s.info.context_window, "maxOutput": s.info.max_output, "configured": true}),
        None => json!({"id": null, "kind": null, "baseUrl": "", "model": null, "effort": null, "reasoning": false, "supportsEffort": false, "contextWindow": null, "maxOutput": null, "configured": false}),
    };
    let models: Vec<Value> = enabled_model_entries(&cfg).into_iter().map(|(p, m, info)| json!({"id": format!("{p}/{m}"), "contextWindow": info.context_window, "maxOutput": info.max_output, "reasoning": info.reasoning})).collect();
    json!({
        "name": "HarDeep", "version": VERSION, "workspace": host.cwd, "home": host.home, "trusted": host.trusted(),
        "provider": provider,
        "context": {
            "usableInputTokens": budget.map(|b| b.usable), "outputReserveTokens": budget.map(|b| b.reserve),
            "compactAt": cfg.context.compact_at, "criticalAt": cfg.context.critical_at, "target": cfg.context.target,
            "deferGrowth": cfg.context.defer_growth, "warmHoldUntil": (warm_hold * 10000.0).round() / 10000.0,
            "cacheAwareHold": cfg.context.cache_aware, "capsuleChars": cfg.context.capsule_chars, "duplicateChars": cfg.context.duplicate_chars,
            "foldMinMessages": cfg.context.fold_min_messages, "foldMaxChars": cfg.context.fold_max_chars, "summaryMaxTokens": cfg.context.summary_max_tokens,
            "maxFolds": cfg.context.max_folds, "foldBudgetRatio": cfg.context.fold_budget_ratio, "preserveRecentRatio": cfg.context.preserve_recent_ratio,
            "summaryCache": {"enabled": cfg.cache.summaries, "maxEntries": cfg.cache.max_entries, "ttlDays": cfg.cache.ttl_days, "entries": host.summary_cache.len()},
            "tiers": ["frozen-spine", "reasoning-burn", "duplicate-collapse", "evidence-capsule", "cache-aware-hold", "append-only-fold", "fold-consolidation", "extractive-fallback"],
        },
        "tools": {"pack": cfg.tool_pack, "core": core_names, "extended": extended, "coreCount": core_names.len(), "allCount": all_names.len(), "coreSchemaTokens": core_spec_tokens, "allSchemaTokens": all_spec_tokens, "schemaTokenSavings": all_spec_tokens.saturating_sub(core_spec_tokens)},
        "approval": {"mode": host.effective_mode(), "rules": cfg.approval.rules.iter().map(|r| json!({"tool": r.tool, "pattern": r.pattern, "decision": r.decision})).collect::<Vec<_>>()},
        "sandbox": {"enabled": cfg.sandbox.enabled, "network": cfg.sandbox.network, "backend": det.backend, "available": det.available, "writablePaths": cfg.sandbox.writable_paths, "degraded": cfg.sandbox.enabled && !det.available},
        "models": models, "subagents": {"maxDepth": cfg.subagents.max_depth}, "goals": {"maxAutoTurns": cfg.goals.max_auto_turns},
    })
}
pub fn format_blueprint(bp: &Value) -> String {
    let mut lines = Vec::new();
    lines.push(format!("HarDeep {} · blueprint", bp["version"].as_str().unwrap_or(VERSION)));
    lines.push(format!("workspace  {} ({})", bp["workspace"].as_str().unwrap_or(""), if bp["trusted"].as_bool().unwrap_or(false) { "trusted" } else { "UNTRUSTED — plan/read-only" }));
    if bp["provider"]["id"].as_str().is_some() {
        lines.push(format!("route      {}/{} · effort {} · {}", bp["provider"]["id"].as_str().unwrap_or(""), bp["provider"]["model"].as_str().unwrap_or(""), bp["provider"]["effort"].as_str().unwrap_or(""), bp["provider"]["kind"].as_str().unwrap_or("")));
        lines.push(format!("endpoint   {}", bp["provider"]["baseUrl"].as_str().unwrap_or("(not set)")));
        let cw = bp["provider"]["contextWindow"].as_u64().unwrap_or(0);
        let mo = bp["provider"]["maxOutput"].as_u64().unwrap_or(0);
        let usable = bp["context"]["usableInputTokens"].as_u64().unwrap_or(0);
        let reserve = bp["context"]["outputReserveTokens"].as_u64().unwrap_or(0);
        lines.push(format!("window     {} ctx · {} max out · {} usable input ({} reserved)", thousands(cw), thousands(mo), thousands(usable), thousands(reserve)));
    } else {
        lines.push("route      (no provider configured — add one with onboarding or /provider)".into());
    }
    lines.push(String::new());
    lines.push("context tide".into());
    let ctx = &bp["context"];
    let pct = |v: &Value| (v.as_f64().unwrap_or(0.0) * 100.0).round() as i64;
    lines.push(format!("  fold at {}% · hold warm cache to {}%{} · critical {}% · target {}%", pct(&ctx["compactAt"]), pct(&ctx["warmHoldUntil"]), if ctx["cacheAwareHold"].as_bool().unwrap_or(true) { "" } else { " (hold disabled)" }, pct(&ctx["criticalAt"]), pct(&ctx["target"])));
    lines.push(format!("  capsule > {} chars · dedupe ≥ {} chars · max {} folds · summary ≤ {} tok", ctx["capsuleChars"], ctx["duplicateChars"], ctx["maxFolds"], ctx["summaryMaxTokens"]));
    lines.push(format!("  summary cache: {}", if ctx["summaryCache"]["enabled"].as_bool().unwrap_or(true) { format!("{} local entries, max {}, ttl {}d", ctx["summaryCache"]["entries"], ctx["summaryCache"]["maxEntries"], ctx["summaryCache"]["ttlDays"]) } else { "disabled".into() }));
    lines.push(format!("  tiers: {}", ctx["tiers"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" → ")).unwrap_or_default()));
    lines.push(String::new());
    lines.push(format!("tools ({} pack: {} core / {} all, ~{} vs ~{} schema tok)", bp["tools"]["pack"].as_str().unwrap_or("all"), bp["tools"]["coreCount"], bp["tools"]["allCount"], bp["tools"]["coreSchemaTokens"], bp["tools"]["allSchemaTokens"]));
    lines.push(format!("  core: {}", bp["tools"]["core"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default()));
    lines.push(format!("  extra: {}", bp["tools"]["extended"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default()));
    lines.push(String::new());
    lines.push("execution".into());
    let sandbox = bp["sandbox"]["enabled"].as_bool().unwrap_or(true);
    let sandbox_text = if !sandbox { "disabled".to_string() } else if bp["sandbox"]["available"].as_bool().unwrap_or(false) { format!("{} · network {}", bp["sandbox"]["backend"].as_str().unwrap_or("none"), if bp["sandbox"]["network"].as_bool().unwrap_or(false) { "on" } else { "off" }) } else { format!("{} (unavailable — degraded) · network {}", bp["sandbox"]["backend"].as_str().unwrap_or("none"), if bp["sandbox"]["network"].as_bool().unwrap_or(false) { "on" } else { "off" }) };
    lines.push(format!("  mode {} · sandbox {}", bp["approval"]["mode"].as_str().unwrap_or(""), sandbox_text));
    let rules: Vec<String> = bp["approval"]["rules"].as_array().map(|a| a.iter().map(|r| format!("{} {}:{}", r["decision"].as_str().unwrap_or(""), r["tool"].as_str().unwrap_or(""), r["pattern"].as_str().unwrap_or(""))).collect()).unwrap_or_default();
    lines.push(format!("  approval rules: {}", if rules.is_empty() { "(none)".into() } else { rules.join("; ") }));
    lines.push(format!("  subagent depth {} · goals auto-turns {}", bp["subagents"]["maxDepth"], bp["goals"]["maxAutoTurns"]));
    let models: Vec<String> = bp["models"].as_array().map(|a| a.iter().map(|m| format!("{} ({})", m["id"].as_str().unwrap_or(""), format_tokens(m["contextWindow"].as_f64().unwrap_or(0.0)))).collect()).unwrap_or_default();
    lines.push(format!("  enabled models: {}", if models.is_empty() { "(none)".into() } else { models.join(", ") }));
    format!("{}\n", lines.join("\n"))
}
fn thousands(n: u64) -> String {
    let s = n.to_string(); let mut out = String::new();
    for (i, c) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { out.push(','); } out.push(c); }
    out
}
async fn run_blueprint(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let bp = build_blueprint(&host);
    let out = if parsed.has("json") { format!("{}\n", json_pretty(&bp)) } else { format_blueprint(&bp) };
    print!("{out}");
    host.shutdown().await;
    Ok(0)
}

// ── doctor ──────────────────────────────────────────────────────────────
pub async fn build_doctor_report(host: &Host, online: bool) -> Value {
    let mut checks: Vec<Value> = Vec::new();
    let mut add = |id: &str, status: &str, label: &str, detail: String| { checks.push(json!({"id": id, "status": status, "label": label, "detail": detail})); };
    add("runtime", "ok", "Rust runtime", format!("hardeep {VERSION} ({})", std::env::consts::ARCH));
    add("harness", "ok", "HarDeep", format!("{VERSION} · home {}", host.home.display()));
    let storage_ok = fs::metadata(&host.home).is_ok() && fs::metadata(home_paths(&host.home).sessions).map(|m| !m.permissions().readonly()).unwrap_or(false);
    if storage_ok { add("storage", "ok", "Local storage", "home and sessions directory are readable and writable".into()); }
    else { add("storage", "fail", "Local storage", "home or sessions directory is not writable".into()); }
    add("workspace", "ok", "Workspace", host.cwd.to_string_lossy().to_string());
    add("trust", if host.trusted() { "ok" } else { "warn" }, "Workspace trust", if host.trusted() { "trusted: project instructions, config preferences, skills and workflows load".into() } else { "UNTRUSTED: read-only plan mode; run `hardeep trust` or choose Trust in the TUI".into() });
    let raw = load_raw_user_config(&host.home).unwrap_or_else(|_| json!({}));
    add("config", "ok", "Configuration", format!("{}{}", home_paths(&host.home).config.display(), if raw.as_object().map(|o| !o.is_empty()).unwrap_or(false) { "" } else { " (defaults; not yet saved)" }));
    let selection = host.selection();
    let mut key = String::new();
    let mut kindless_local = false;
    if let Some(sel) = &selection {
        key = host.resolve_key(&sel.provider);
        kindless_local = sel.provider_kind == "openai-compatible" && crate::provider::is_local_base_url(&sel.base_url);
        if sel.base_url.is_empty() { add("endpoint", "fail", "Endpoint", "no base URL configured".into()); }
        else { add("endpoint", "ok", "Endpoint", format!("{} · {} · {}", sel.provider, sel.provider_kind, sel.base_url)); }
        if !key.is_empty() {
            let src = host.key_source(&sel.provider);
            let detail = if src == "env" {
                let cfg = host.config();
                let generic = format!("HARDEEP_{}_API_KEY", sel.provider.to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>());
                let kind = cfg.providers.get(&sel.provider).map(|p| p.kind.as_str()).unwrap_or("auto");
                let kind_env = cfg.providers.get(&sel.provider).and_then(|p| p.api_key_env.clone()).unwrap_or_else(|| provider_kind_key_env(kind).to_string());
                let name = if host.env.get(&generic).map(|v| !v.is_empty()).unwrap_or(false) { generic } else { kind_env };
                format!("{} · env {name}", mask_secret(&key))
            } else { format!("{} · {src}", mask_secret(&key)) };
            add("api-key", "ok", "API key", detail);
        } else if kindless_local { add("api-key", "warn", "API key", "not set (local endpoint may be keyless)".into()); }
        else {
            let cfg = host.config();
            let kind = cfg.providers.get(&sel.provider).map(|p| p.kind.as_str()).unwrap_or("auto");
            add("api-key", "fail", "API key", format!("missing for {} (set auth via TUI or env {})", sel.provider, cfg.providers.get(&sel.provider).and_then(|p| p.api_key_env.clone()).unwrap_or_else(|| provider_kind_key_env(kind).to_string())));
        }
        add("model", "ok", "Model route", format!("{}/{} · effort {}", sel.provider, sel.model, sel.effort));
        add("window", "ok", "Context window", format!("{} tokens ({}) · max output {}", format_tokens(sel.info.context_window as f64), thousands(sel.info.context_window), thousands(sel.info.max_output)));
        let client = host.client();
        let caps = crate::host::route_capabilities(&host.config(), sel, client.as_ref());
        let degraded: Vec<String> = caps["degraded"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
        let cap_detail = if degraded.is_empty() { "full route: all model capabilities encoded for this protocol".to_string() } else {
            let mut active: Vec<String> = Vec::new();
            if caps["thinkingToggle"].as_bool().unwrap_or(false) { active.push("thinking toggle".into()); }
            if caps["reasoningReplay"].as_bool().unwrap_or(false) { active.push("reasoning replay".into()); }
            if caps["strictTools"].as_bool().unwrap_or(false) { active.push("strict tools".into()); }
            let st = caps["serverTools"].as_u64().unwrap_or(0); if st > 0 { active.push(format!("{st} server tool(s)")); }
            match caps["prefixContinuation"].as_str().unwrap_or("") { "native" => active.push("native prefix continuation".into()), "user-turn" => active.push("prefix continuation via user turn".into()), _ => {} }
            format!("active: {} · degraded: {}", if active.is_empty() { "none".to_string() } else { active.join(" · ") }, degraded.join("; "))
        };
        add("capabilities", if degraded.is_empty() { "ok" } else { "warn" }, "Capabilities", cap_detail);
    } else {
        add("provider", "fail", "Provider", "no provider or model configured — add one through onboarding, /provider or `hardeep config`".into());
    }
    let ext = host.extensions();
    add("extensions", if ext.warnings.is_empty() { "ok" } else { "warn" }, "Extensions", format!("{} extension file(s) · {} command(s) · {} prompt(s) · {} package(s){}", ext.extension_files.len(), ext.commands.len(), ext.prompts.len(), ext.packages.len(), if ext.warnings.is_empty() { String::new() } else { format!(" · {} warning(s)", ext.warnings.len()) }));
    let mcp_status = host.mcp().status();
    let mcp_errors: Vec<&Value> = mcp_status.iter().filter(|s| s["state"].as_str() == Some("error")).collect();
    let mcp_detail = if mcp_status.is_empty() { "no MCP servers configured".to_string() } else {
        let ready = mcp_status.iter().filter(|s| s["state"].as_str() == Some("ready")).count();
        let tools: usize = mcp_status.iter().map(|s| s["tools"].as_array().map(|a| a.len()).unwrap_or(0)).sum();
        let resources: usize = mcp_status.iter().map(|s| s["resources"].as_array().map(|a| a.len()).unwrap_or(0)).sum();
        format!("{} server(s) · {} ready · {} tool(s), {} resource(s){}", mcp_status.len(), ready, tools, resources, if mcp_errors.is_empty() { String::new() } else { format!(" · errors: {}", mcp_errors.iter().map(|s| format!("{}: {}", s["name"].as_str().unwrap_or(""), s["error"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("; ")) })
    };
    add("mcp", if mcp_errors.is_empty() { "ok" } else { "warn" }, "MCP", mcp_detail);
    let cfg = host.config();
    let det = detect_sandbox();
    if !cfg.sandbox.enabled { add("sandbox", "warn", "Shell sandbox", "disabled in configuration; shell commands rely on the approval matrix only".into()); }
    else if !det.available { add("sandbox", "warn", "Shell sandbox", format!("no OS backend on {}; shell is unsandboxed and requires approval outside full-auto", std::env::consts::OS)); }
    else {
        let probe = probe_sandbox(&host.cwd);
        if probe.available { add("sandbox", "ok", "Shell sandbox", format!("{} ({}) · network {} · launch probe ok", det.backend, det.path.clone().unwrap_or_default(), if cfg.sandbox.network { "on" } else { "off" })); }
        else { add("sandbox", "warn", "Shell sandbox", format!("{} detected but probe failed", det.backend)); }
    }
    let stats = host.summary_cache.snapshot_stats();
    add("summary-cache", if cfg.cache.summaries { "ok" } else { "warn" }, "Summary cache", if cfg.cache.summaries { format!("{}/{} local entries · {} hits, {} from disk", stats.size, stats.max_entries, stats.hits, stats.disk_hits) } else { "disabled in configuration".into() });
    let (wf_count, wf_warnings) = { let mut wf = host.workflows.lock().unwrap(); (wf.list().len(), wf.warnings.len()) };
    add("workflows", if wf_warnings == 0 { "ok" } else { "warn" }, "Workflows", format!("{wf_count} loaded{}", if wf_warnings > 0 { format!(" · {wf_warnings} invalid definition(s) ignored") } else { String::new() }));
    let reg = host.registry();
    add("tools", "ok", "Tool packs", format!("{} active · {} core / {} total", cfg.tool_pack, reg.names("core").len(), reg.names("all").len()));
    add("mode", if host.trusted() { "ok" } else { "warn" }, "Approval mode", host.effective_mode());
    if online {
        if selection.is_none() { add("online", "fail", "Online check", "skipped: no provider configured".into()); }
        else if key.is_empty() && !kindless_local { add("online", "fail", "Online check", "skipped: no API key".into()); }
        else {
            match host.client() { Some(client) => match client.list_models().await {
                Ok(models) => add("online", "ok", "Online check", format!("/models answered with {} model{}", models.len(), if models.len() == 1 { "" } else { "s" })),
                Err(e) => add("online", "fail", "Online check", e.message),
            }, None => add("online", "fail", "Online check", "client unavailable".into()) }
        }
    }
    let ok = checks.iter().all(|c| c["status"].as_str() != Some("fail"));
    json!({"ok": ok, "version": VERSION, "generatedAt": now_iso(), "online": online, "checks": checks})
}
pub fn format_doctor_report(report: &Value) -> String {
    let mut lines = vec![format!("HarDeep doctor · v{}", report["version"].as_str().unwrap_or(VERSION)), String::new()];
    for c in report["checks"].as_array().cloned().unwrap_or_default() {
        let icon = match c["status"].as_str().unwrap_or("") { "ok" => "✓", "warn" => "!", "fail" => "✗", _ => "·" };
        let label = c["label"].as_str().unwrap_or("");
        lines.push(format!("{icon} {:<16} {}", label, c["detail"].as_str().unwrap_or("")));
    }
    let fails = report["checks"].as_array().map(|a| a.iter().filter(|c| c["status"] == "fail").count()).unwrap_or(0);
    let warns = report["checks"].as_array().map(|a| a.iter().filter(|c| c["status"] == "warn").count()).unwrap_or(0);
    lines.push(String::new());
    lines.push(if fails > 0 { format!("Doctor found {fails} blocking issue{}{}.", if fails == 1 { "" } else { "s" }, if warns > 0 { format!(" and {warns} warning{}", if warns == 1 { "" } else { "s" }) } else { String::new() }) }
        else if warns > 0 { format!("Ready with {warns} warning{}.", if warns == 1 { "" } else { "s" }) } else { "All checks passed.".into() });
    format!("{}\n", lines.join("\n"))
}
async fn run_doctor(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let report = build_doctor_report(&host, parsed.has("online")).await;
    let out = if parsed.has("json") { format!("{}\n", json_pretty(&report)) } else { format_doctor_report(&report) };
    print!("{out}");
    host.shutdown().await;
    Ok(if report["ok"].as_bool().unwrap_or(false) { 0 } else { 1 })
}

// ── exec ────────────────────────────────────────────────────────────────
async fn resolve_prompt(prompt_args: &[String]) -> Result<String> {
    if prompt_args.len() == 1 && prompt_args[0] == "-" {
        let mut s = String::new(); std::io::stdin().read_to_string(&mut s).ok();
        let trimmed = s.trim().to_string(); if trimmed.is_empty() { return Err(HarDeepError::with_code("No prompt received on stdin", "EMPTY_PROMPT", 2)); }
        return Ok(trimmed);
    }
    if !prompt_args.is_empty() { return Ok(prompt_args.join(" ").trim().to_string()); }
    if std::io::stdin().is_terminal() { return Err(HarDeepError::with_code("Prompt is required (pass text, \"-\" to read stdin, or pipe input)", "EMPTY_PROMPT", 2)); }
    let mut s = String::new(); std::io::stdin().read_to_string(&mut s).ok();
    let trimmed = s.trim().to_string(); if trimmed.is_empty() { return Err(HarDeepError::with_code("No prompt received on stdin", "EMPTY_PROMPT", 2)); }
    Ok(trimmed)
}
async fn run_verifier(command: &str, cwd: &Path, env: &BTreeMap<String, String>) -> Value {
    let started = std::time::Instant::now();
    let (shell, prefix) = shell_for_platform(if cfg!(target_os = "macos") { "darwin" } else if cfg!(target_os = "windows") { "win32" } else { "linux" });
    let mut args = prefix; args.push(command.to_string());
    match run_shell_command(&shell, &args, cwd, &tool_shell_env(env), 300_000, 100_000).await {
        Ok(r) => json!({"exitCode": if r.timed_out { 124 } else { r.exit_code.unwrap_or(1) }, "timedOut": r.timed_out, "durationMs": started.elapsed().as_millis() as u64, "output": r.output, "signal": r.signal}),
        Err(e) => json!({"exitCode": 127, "timedOut": false, "durationMs": started.elapsed().as_millis() as u64, "output": format!("Failed to start verifier: {}", e.message), "signal": null}),
    }
}
async fn run_exec(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let mut positionals = parsed.positionals.clone();
    let mut resume_mode = parsed.flags.contains_key("resume") || parsed.has("last");
    let mut target = parsed.flag_str("resume").filter(|s| s != "true").or_else(|| if parsed.has("last") { Some("last".into()) } else { None });
    if positionals.first().map(|s| s.as_str()) == Some("resume") {
        resume_mode = true; positionals.remove(0);
        if parsed.flag_str("resume").is_none() && !parsed.has("last") {
            if let Some(first) = positionals.first() { if first.starts_with("ses_") { target = Some(positionals.remove(0)); } else { target = Some("last".into()); } }
            else { target = Some("last".into()); }
        }
    }
    let prompt = resolve_prompt(&positionals).await?;
    let jsonl = parsed.flag_str("output-format").as_deref() == Some("jsonl") || parsed.has("jsonl");
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    if jsonl { let sink_host = host.clone(); host.set_event_sink(Some(Arc::new(move |ev| { let _ = &sink_host; println!("{}", serde_json::to_string(&ev).unwrap_or_default()); }))); }
    let runtime = if resume_mode { host.resume_session(target.as_deref(), false).await? } else { host.new_session(None).await? };
    if let Some(goal) = parsed.flag_str("goal") { host.goals.set(&runtime.lock().await.id, &goal, 0, Some(host.config().goals.max_auto_turns))?; }
    let mut images = Vec::new();
    if let Some(img) = parsed.flag_str("image") {
        let abs = normalize_path(&host.cwd.join(&img));
        let buf = fs::read(&abs).map_err(|e| HarDeepError::with_code(format!("Cannot read image {img}: {e}"), "UNSUPPORTED_IMAGE", 2))?;
        let mime = detect_image_mime(&buf, &img).ok_or_else(|| HarDeepError::with_code(format!("Unsupported image: {img}"), "UNSUPPORTED_IMAGE", 2))?;
        images.push(format!("data:{mime};base64,{}", b64_encode(&buf)));
    }
    let mut exit_code = 0;
    let mut result = { let mut rt = runtime.lock().await; rt.send_message(&prompt, images, None).await? };
    // goal auto-continuation
    if parsed.flag_str("goal").is_some() {
        let sid = runtime.lock().await.id.clone();
        let max_turns = host.config().goals.max_auto_turns;
        loop {
            if result.status != "completed" { break; }
            let Some(goal) = host.goals.auto_continue(&sid, max_turns)? else { break; };
            let next_prompt = host.goals.auto_continue_prompt(&goal);
            let mut rt = runtime.lock().await;
            result = rt.send_message(&next_prompt, vec![], None).await?;
        }
    }
    // verifier loop
    if let Some(verifier) = parsed.flag_str("verifier") {
        let rounds = host.config().exec.verifier_rounds;
        for _ in 0..rounds {
            if result.status != "completed" { break; }
            let vr = run_verifier(&verifier, &host.cwd, env).await;
            if vr["exitCode"].as_i64() == Some(0) { break; }
            let fix_prompt = format!("The verifier command failed:\n$ {verifier}\n\nOutput:\n{}\n\nFix the failures and verify again.", truncate_end(vr["output"].as_str().unwrap_or(""), 8000, "…"));
            let mut rt = runtime.lock().await;
            result = rt.send_message(&fix_prompt, vec![], None).await?;
        }
    }
    if result.status != "completed" {
        exit_code = if result.status == "aborted" { 130 } else { 1 };
        if !jsonl { write_err(result.error.as_deref().unwrap_or("exec failed")); }
    } else if !jsonl { println!("{}", result.text); }
    host.shutdown().await;
    Ok(exit_code)
}

// ── sessions/context/rewind ─────────────────────────────────────────────
fn pick_session_arg(parsed: &ParsedArgs, positionals: &[String], start: usize) -> Option<String> {
    if let Some(s) = parsed.flag_str("session") { return Some(s); }
    for p in positionals.iter().skip(start) { if p.starts_with("ses_") { return Some(p.clone()); } }
    None
}
async fn open_runtime(host: &Arc<Host>, parsed: &ParsedArgs, positionals: &[String], start: usize) -> Result<Arc<AsyncMutex<SessionRuntime>>> {
    if let Some(id) = pick_session_arg(parsed, positionals, start) { host.resume_session(Some(&id), false).await } else { host.resume_session(Some("last"), false).await }
}
async fn run_sessions(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let mut exit = 0;
    match action {
        "list" => {
            let list = host.store.list(parsed.has("all"), Some(&host.cwd), None)?;
            if parsed.has("json") { print_json(&Value::Array(list.iter().map(|m| json!({"id": m.id, "title": m.title, "updatedAt": m.updated_at, "createdAt": m.created_at, "model": m.model, "provider": m.provider, "archived": m.archived, "parentId": m.parent_id})).collect())); }
            else if list.is_empty() { println!("No sessions in this workspace."); }
            else {
                println!("{:<22} {:<17} {:<18} TITLE", "SESSION", "UPDATED", "MODEL");
                for m in &list { println!("{:<22} {:<17} {:<18} {}{}{}", m.id, m.updated_at.replace('T', " ").chars().take(16).collect::<String>(), format!("{}/{}", m.provider, m.model).chars().take(17).collect::<String>(), m.title, if m.archived { " [archived]" } else { "" }, if m.parent_id.is_some() { " [subagent]" } else { "" }); }
            }
        }
        "show" | "rename" | "archive" | "unarchive" | "delete" | "fork" => {
            let id = parsed.positionals.get(1).cloned().or_else(|| pick_session_arg(parsed, &parsed.positionals, 1)).or_else(|| if parsed.has("last") { host.store.latest(&host.cwd, true).ok().flatten().map(|m| m.id) } else { None }).ok_or_else(|| HarDeepError::usage(format!("Session id required for \"{action}\"")))?;
            if action == "rename" {
                let title = parsed.positionals.iter().skip(2).filter(|p| p.as_str() != id).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
                if title.is_empty() { return Err(HarDeepError::usage("New title required")); }
                let mut session = host.store.load(&id)?; let next = host.store.rename(&mut session, &title)?; println!("Renamed {id} → {next}");
            } else if action == "archive" { let mut s = host.store.load(&id)?; host.store.set_archived(&mut s, true)?; println!("Archived {id}"); }
            else if action == "unarchive" { let mut s = host.store.load(&id)?; host.store.set_archived(&mut s, false)?; println!("Unarchived {id}"); }
            else if action == "delete" { host.store.delete(&id)?; println!("Deleted {id}"); }
            else if action == "fork" { let forked = host.store.fork(&id)?; println!("{}", forked.id); }
            else {
                let session = host.store.load(&id)?;
                if parsed.has("json") { print_json(&json!({"id": session.id, "meta": session.meta, "messages": host.store.messages(&session)})); }
                else {
                    println!("{}\n{} · {}/{} · mode {} · {} messages\n", session.meta.title, session.id, session.meta.provider, session.meta.model, session.meta.mode, session.events.len());
                    for (i, ev) in session.events.iter().enumerate() {
                        if let Some(msg) = ev.get("message") {
                            let content = msg.get("content").cloned().unwrap_or(Value::Null);
                            let role = msg["role"].as_str().unwrap_or("");
                            let call_names = msg.get("tool_calls").and_then(Value::as_array).map(|a| a.iter().filter_map(|c| c["function"]["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                            let text_empty = match &content { Value::Null => true, Value::String(s) => s.trim().is_empty(), Value::Array(a) => a.is_empty(), _ => false };
                            let preview = if !call_names.is_empty() && (text_empty || content.is_null()) {
                                format!("[tool call] {}", call_names)
                            } else {
                                let p = title_from_prompt(&content, 160);
                                if p == "Untitled session" && role == "assistant" { "(no text)".to_string() } else { p }
                            };
                            println!("{:>3} {:<9} {}", i, role, preview);
                        }
                    }
                }
            }
        }
        _ => { exit = 2; return Err(HarDeepError::usage(format!("Unknown sessions action: {action} (use list|show|rename|archive|unarchive|delete|fork)"))); }
    }
    host.shutdown().await;
    Ok(exit)
}
pub fn format_ledger_public(ledger: &Ledger) -> String { format_ledger(ledger) }
fn format_ledger(ledger: &Ledger) -> String {
    let pct = |v: f64| format!("{:.1}%", v * 100.0);
    let mut lines = Vec::new();
    lines.push(format!("Context tide · {} / {} usable input ({}) · window {} · reserve {}", format_tokens(ledger.used_tokens as f64), format_tokens(ledger.usable as f64), pct(ledger.ratio), format_tokens(ledger.window as f64), format_tokens(ledger.reserve as f64)));
    lines.push(format!("  raw {} → outbound {} · saved {}{}", format_tokens(ledger.raw_used_tokens as f64), format_tokens(ledger.used_tokens as f64), format_tokens(ledger.saved_tokens as f64), if ledger.raw_used_tokens > 0 { format!(" ({})", pct(ledger.saved_tokens as f64 / ledger.raw_used_tokens as f64)) } else { String::new() }));
    lines.push(format!("  breakdown: system {} · tools {} · chronicles {} · recent {}", format_tokens(ledger.system_tokens as f64), format_tokens(ledger.tool_tokens as f64), format_tokens(ledger.fold_tokens as f64), format_tokens(ledger.tail_tokens as f64)));
    lines.push(format!("  tiers this request: capsules {} (−{}) · deduped {} (−{}) · reasoning dropped {} msgs (−{}) · folds {} msgs", ledger.counts.capsules, format_tokens(ledger.savings.capsules as f64), ledger.counts.deduped, format_tokens(ledger.savings.deduped as f64), ledger.counts.reasoning_messages_dropped, format_tokens(ledger.savings.reasoning_dropped as f64), ledger.counts.folded_messages));
    lines.push(format!("  waterfall: fold {} · warm hold to {} · critical {} · target {} · now {}", pct(ledger.thresholds.compact_at), pct(ledger.thresholds.compact_at + ledger.thresholds.defer_growth), pct(ledger.thresholds.critical_at), pct(ledger.thresholds.target), ledger.watermark));
    if ledger.deferred { lines.push("  hold: warm prefix kept; folding deferred inside the hysteresis band".into()); }
    if ledger.compacted { lines.push("  compaction ran before this request".into()); }
    for fold in &ledger.folds { lines.push(format!("  chronicle {} · raw {}-{} · {} tok · {} · {}{}", fold.id, fold.from + 1, fold.to, format_tokens(fold.tokens as f64), fold.kind, fold.mode, if fold.cache_hit { " · cache hit" } else { "" })); }
    if let Some(s) = &ledger.summary { lines.push(format!("  summary work: {} model call(s) · {} cache hit(s) · {} extractive fallback(s) · {} fold(s) · {} consolidation(s)", s.calls, s.cache_hits, s.extractive, s.compactions, s.consolidations)); }
    if let Some(hit) = ledger.cache_hit_rate { lines.push(format!("  previous request cache hit: {}", pct(hit))); }
    if let Some(scale) = ledger.token_scale { lines.push(format!("  token calibration: {:.3}× estimate from {} usage sample(s)", scale, ledger.token_scale_samples.unwrap_or(0))); }
    if ledger.outbound_reasoning_tokens > 0 { lines.push(format!("  reasoning replay: {} tokens ({}) of outbound prompt", format_tokens(ledger.outbound_reasoning_tokens as f64), pct(ledger.reasoning_ratio))); }
    if let Some(max) = ledger.request_max_tokens { lines.push(format!("  request max_tokens: {}", format_tokens(max as f64))); }
    if let Some(threshold) = ledger.fold_breakeven_hit { lines.push(format!("  warm-hold break-even cache hit: {}", pct(threshold))); }
    if let Some(cost) = ledger.last_request_cost_usd {
        lines.push(format!("  previous request cost: ${:.6}{}{}", cost,
            ledger.pricing_period.as_deref().map(|p| format!(" ({p})")).unwrap_or_default(),
            ledger.last_cache_saved_usd.map(|s| format!(" · cache saved ${:.6}", s)).unwrap_or_default()));
    }
    if let Some(hash) = &ledger.stable_prefix_hash { lines.push(format!("  stable prefix hash: {} · request hash: {}", hash, ledger.prefix_hash.as_deref().unwrap_or("-"))); }
    format!("{}\n", lines.join("\n"))
}
async fn run_context(parsed: &ParsedArgs, env: &BTreeMap<String, String>, force: bool) -> Result<i32> {
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let runtime = open_runtime(&host, parsed, &parsed.positionals, 0).await?;
    let ledger = if force { host.compact(&runtime).await? } else {
        let mut rt = runtime.lock().await;
        let system = rt.spine_system.clone(); let msgs = rt.messages(); let tools = rt.tools.clone();
        let mut assembled = rt.engine.build_provider_messages(&system, &msgs, &tools);
        host.annotate_context_ledger(&mut assembled.ledger, &rt);
        let _ = host.store.save_context(&rt.id, &rt.engine.snapshot_state());
        assembled.ledger
    };
    if parsed.has("json") { print_json(&serde_json::to_value(&ledger)?); }
    else {
        let rt = runtime.lock().await;
        println!("Session {} · {}", rt.id, rt.meta.title);
        print!("{}", format_ledger(&ledger));
        if force && !ledger.compacted { println!("Nothing could be folded yet (need at least foldMinMessages + 1 raw messages)."); }
    }
    host.shutdown().await;
    Ok(0)
}
async fn run_rewind(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let runtime = open_runtime(&host, parsed, &parsed.positionals, 0).await?;
    let mut rt = runtime.lock().await;
    if !parsed.flags.contains_key("at") {
        let turns = Host::rewind_list(&rt);
        if parsed.has("json") { print_json(&Value::Array(turns)); }
        else if turns.is_empty() { println!("No user turns to rewind."); }
        else {
            println!("Rewind targets for {} ({}):", rt.id, rt.meta.title);
            for t in &turns { println!("  --at {}  {}  removes {} message(s)  {}", t["index"], t["ts"].as_str().unwrap_or(""), t["removeMessages"], t["preview"].as_str().unwrap_or("")); }
            println!("Add --at <n> to preview, plus --dry-run to preview only; omit --dry-run to apply.");
        }
    } else {
        let at = parsed.flag_str("at").and_then(|s| s.parse::<usize>().ok()).ok_or_else(|| HarDeepError::usage("--at must be a non-negative integer user-turn index"))?;
        let preview = host.rewind_preview(&rt, at)?;
        if parsed.has("dry-run") {
            if parsed.has("json") { print_json(&json!({"applied": false, "preview": preview})); }
            else { println!("Rewind preview (dry run) · turn {at} · {}\n  removes {} conversation message(s)\n  files:\n{}", preview["preview"].as_str().unwrap_or(""), preview["removeMessages"], preview["files"].as_array().map(|a| if a.is_empty() { "    (none)".to_string() } else { a.iter().map(|f| format!("    {:<7} {}", f["action"].as_str().unwrap_or(""), f["path"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n") }).unwrap_or_default()); }
        } else {
            let applied = host.rewind_apply(&mut rt, at)?;
            if parsed.has("json") { print_json(&applied); }
            else {
                println!("Rewound session {} to before turn {at}.\n  removed {} message(s); {} user turn(s) remain\n  restored files:\n{}", rt.id, applied["removedMessages"], applied["turnsRemaining"], applied["restoredFiles"].as_array().map(|a| if a.is_empty() { "    (none)".to_string() } else { a.iter().map(|f| format!("    {:<8} {}", f["action"].as_str().unwrap_or(""), f["path"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n") }).unwrap_or_default());
                println!("  transcript backup: {}\n  file backup journal: {}", applied["backupTranscript"].as_str().unwrap_or(""), applied["backupDir"].as_str().unwrap_or(""));
            }
        }
    }
    drop(rt);
    host.shutdown().await;
    Ok(0)
}

// ── workflow/goal/memory/config ─────────────────────────────────────────
async fn run_workflow(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let mut exit = 0;
    match action {
        "list" => {
            let mut wm = host.workflows.lock().unwrap();
            let list = wm.list(); let warnings = wm.warnings.clone();
            if parsed.has("json") { print_json(&json!({"workflows": list, "warnings": warnings})); }
            else {
                if list.is_empty() { println!("No workflows found."); }
                for w in &list { println!("{:<14} {:<8} {} step(s)  {}", w.name, w.source, w.steps.len(), w.description); }
                for w in &warnings { eprintln!("warning: ignored {w}"); }
            }
        }
        "show" => {
            let name = parsed.positionals.get(1).cloned().unwrap_or_default();
            let def = host.workflows.lock().unwrap().get(&name).ok_or_else(|| HarDeepError::with_code(format!("Unknown workflow: {name}"), "UNKNOWN_WORKFLOW", 2))?;
            if parsed.has("json") { print_json(&serde_json::to_value(&def)?); }
            else {
                println!("{} · {} · {}", def.name, def.source, def.description);
                for s in &def.steps { println!("\n[{}] role={} mode={}\n{}", s.id, s.role, s.mode.as_deref().unwrap_or("inherit"), s.prompt); }
            }
        }
        "run" => {
            let name = parsed.positionals.get(1).cloned().unwrap_or_default();
            let task = parsed.positionals.iter().skip(2).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
            if name.is_empty() || task.is_empty() { return Err(HarDeepError::usage("Usage: hardeep workflow run <name> \"<task>\"")); }
            let out = host.run_workflow(&name, &task, None, &host.effective_mode(), &host.config().tool_pack, 0).await?;
            if parsed.has("json") { print_json(&out); }
            else { println!("{}\n\n{}", WorkflowManager::summarize_run(&out["run"]), out["output"].as_str().unwrap_or("")); }
        }
        _ => { exit = 2; return Err(HarDeepError::usage(format!("Unknown workflow action: {action} (use list|show|run)"))); }
    }
    host.shutdown().await;
    Ok(exit)
}
fn format_goal(goal: Option<&Goal>) -> String {
    let Some(g) = goal else { return "No goal for this session.\n".into(); };
    let mut lines = vec![format!("Goal {} · {}", g.id, g.status), format!("  objective: {}", g.objective), format!("  turns: {}{} · tokens: {}{}", g.turns, g.max_auto_turns.map(|n| format!(" / {n}")).unwrap_or_default(), format_tokens(g.tokens_used as f64), if g.token_budget > 0 { format!(" / {}", format_tokens(g.token_budget as f64)) } else { String::new() }), format!("  created: {} · updated: {}", g.created_at.replace('T', " ").chars().take(16).collect::<String>(), g.updated_at.replace('T', " ").chars().take(16).collect::<String>())];
    if let Some(b) = &g.blocked_reason { lines.push(format!("  blocked: {b}")); }
    if let Some(n) = &g.note { lines.push(format!("  note: {n}")); }
    format!("{}\n", lines.join("\n"))
}
async fn run_goal(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("status");
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let runtime = match open_runtime(&host, parsed, &parsed.positionals, 1).await {
        Ok(r) => r,
        Err(e) if action == "set" && e.code == "NO_SESSION" => host.new_session(None).await?,
        Err(e) => return Err(e),
    };
    let sid = runtime.lock().await.id.clone();
    match action {
        "status" | "show" => { let goal = host.goals.get(&sid)?; if parsed.has("json") { print_json(&serde_json::to_value(&goal)?); } else { print!("{}", format_goal(goal.as_ref())); } }
        "list" => { let goals = host.goals.list(Some(&sid))?; if parsed.has("json") { print_json(&serde_json::to_value(&goals)?); } else if goals.is_empty() { println!("No goals recorded for this session."); } else { for g in goals { println!("{} {:<10} turns={} {}", g.id, g.status, g.turns, title_from_prompt(&json!(g.objective), 80)); } } }
        "set" => {
            let objective = parsed.positionals.iter().skip(1).filter(|p| *p != &sid).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
            if objective.is_empty() { return Err(HarDeepError::usage("Usage: hardeep goal set \"<objective>\" [--budget <tokens>]")); }
            let goal = host.goals.set(&sid, &objective, parsed.flag_u64("budget").unwrap_or(0), Some(host.config().goals.max_auto_turns))?;
            if parsed.has("json") { print_json(&serde_json::to_value(&goal)?); } else { println!("Goal set for {sid}:\n{}", format_goal(Some(&goal))); }
        }
        "pause" | "resume" | "done" | "block" => {
            let status = match action { "done" => "completed", "block" => "blocked", "resume" => "active", _ => "paused" };
            let note = parsed.positionals.iter().skip(1).filter(|p| *p != &sid).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
            let goal = host.goals.set_status(&sid, status, if note.is_empty() { None } else { Some(&note) }, if action == "block" { Some(if note.is_empty() { "blocked via CLI" } else { &note }) } else { None }, None, None)?;
            if parsed.has("json") { print_json(&serde_json::to_value(&goal)?); } else { print!("{}", format_goal(Some(&goal))); }
        }
        "clear" => { let changed = host.goals.clear(&sid)?; println!("{}", if changed { format!("Cleared goal for {sid}.") } else { "No goal to clear.".into() }); }
        _ => return Err(HarDeepError::usage(format!("Unknown goal action: {action} (use status|list|set|pause|resume|done|block|clear)"))),
    }
    host.shutdown().await;
    Ok(0)
}
async fn run_memory(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    match action {
        "list" => {
            let query = parsed.positionals.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
            let entries = host.memory.list(Some(&host.cwd), &host.home, &query, host.trusted())?;
            if parsed.has("json") { print_json(&serde_json::to_value(&entries)?); }
            else if entries.is_empty() { println!("Memory is empty."); }
            else { for e in entries { println!("[{}] ({}) {}", e.id, e.scope, e.content); } }
        }
        "add" => {
            let content = parsed.positionals.iter().skip(1).cloned().collect::<Vec<_>>().join(" ").trim().to_string();
            if content.is_empty() { return Err(HarDeepError::usage("Usage: hardeep memory add \"<text>\" [--scope user|project]")); }
            let scope = parsed.flag_str("scope").unwrap_or_else(|| if host.trusted() { "project".into() } else { "user".into() });
            if !["user", "project"].contains(&scope.as_str()) { return Err(HarDeepError::usage("--scope must be user or project")); }
            if scope == "project" && !host.trusted() { return Err(HarDeepError::with_code("Project memory requires a trusted workspace (run `hardeep trust` first or use --scope user)", "UNTRUSTED", 3)); }
            let entry = host.memory.add(&content, &scope, &[], Some(&host.cwd), &host.home)?;
            if parsed.has("json") { print_json(&serde_json::to_value(&entry)?); } else { println!("Remembered {} in {scope} memory.", entry.id); }
        }
        "remove" | "rm" => {
            let id = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Memory id required"))?;
            let removed = host.memory.remove(&id, if host.trusted() { Some(&host.cwd) } else { None }, &host.home)?;
            if removed.is_none() { return Err(HarDeepError::with_code(format!("Memory entry not found: {id}"), "NOT_FOUND", 1)); }
            println!("Removed {id}.");
        }
        _ => return Err(HarDeepError::usage(format!("Unknown memory action: {action} (use list|add|remove)"))),
    }
    host.shutdown().await;
    Ok(0)
}
async fn run_config(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let home = env_home(parsed);
    match action {
        "path" => { println!("{}", home_paths(&home).config.display()); Ok(0) }
        "get" => {
            let key = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep config get <key>"))?;
            let host = Host::create(host_options_from_flags(parsed, env)).await?;
            let cfg = host.config(); let val = serde_json::to_value(&cfg)?; let found = get_config_value(&val, &key).cloned();
            if parsed.has("json") { print_json(&json!({"key": key, "value": found.clone().unwrap_or(Value::Null)})); }
            else if let Some(v) = &found { match v { Value::String(s) => println!("{s}"), other => println!("{}", json_pretty(other)) } }
            host.shutdown().await;
            Ok(if found.is_none() { 1 } else { 0 })
        }
        "set" => {
            let key = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep config set <key> <value>"))?;
            let raw_value = parsed.positionals.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
            if raw_value.is_empty() { return Err(HarDeepError::usage("Usage: hardeep config set <key> <value>")); }
            if regex_like_secret(&key) { return Err(HarDeepError::with_code("Secrets cannot be stored in config.json; use the TUI setup or /provider (auth.json, 0600)", "CLI_USAGE", 2)); }
            let mut raw = load_raw_user_config(&home)?;
            if !raw.is_object() { raw = json!({}); }
            let value = parse_config_value(&raw_value);
            let next = set_config_value(&mut raw, &key, value.clone())?;
            save_config(&next, &home)?;
            println!("{key} = {}", match value { Value::String(s) => s, other => other.to_string() });
            Ok(0)
        }
        "list" => {
            let host = Host::create(host_options_from_flags(parsed, env)).await?;
            if parsed.has("json") { print_json(&serde_json::to_value(&host.config())?); }
            else { println!("# effective configuration ({}; env/flags may override)\n{}", home_paths(&home).config.display(), json_pretty(&serde_json::to_value(&host.config())?)); }
            host.shutdown().await;
            Ok(0)
        }
        _ => Err(HarDeepError::usage(format!("Unknown config action: {action} (use path|list|get|set)"))),
    }
}
fn regex_like_secret(key: &str) -> bool {
    let lower = key.to_lowercase();
    lower.contains("apikey") || lower.contains("api_key") || lower.contains("api-key") || lower.contains("secret") || lower.contains("token") || lower.contains("password")
}
async fn run_trust(parsed: &ParsedArgs, untrust: bool) -> Result<i32> {
    let cwd = normalize_path(Path::new(parsed.flag_str("cwd").as_deref().unwrap_or(".")));
    let home = env_home(parsed);
    if untrust { untrust_workspace(&cwd, &home)?; println!("Untrusted {}. New sessions are read-only plan mode.", cwd.display()); }
    else { trust_workspace(&cwd, &home)?; println!("Trusted {}. Project instructions, preferences, skills and workflows will load in new sessions.", cwd.display()); }
    Ok(0)
}

// ── mcp / extension / prompt / update ───────────────────────────────────
async fn run_mcp(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let home = env_home(parsed);
    if action == "add" {
        let name = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep mcp add <name> --command <cmd> [--args \"a b\"] | --url <url>"))?;
        let mut cfg = json!({"enabled": true});
        if let Some(cmd) = parsed.flag_str("command") { cfg["command"] = json!(cmd); let args = parsed.flag_str("args").map(|s| parse_args_line(&s)).unwrap_or_default(); cfg["args"] = json!(args); }
        else if let Some(url) = parsed.flag_str("url") { cfg["url"] = json!(url); }
        else { return Err(HarDeepError::usage("Provide --command or --url")); }
        let mut raw = load_raw_user_config(&home)?; if !raw.is_object() { raw = json!({}); }
        if !raw.get("mcp").map(Value::is_object).unwrap_or(false) { raw["mcp"] = json!({}); }
        if !raw["mcp"].get("servers").map(Value::is_object).unwrap_or(false) { raw["mcp"]["servers"] = json!({}); }
        raw["mcp"]["servers"][&name] = cfg.clone();
        save_config(&normalize_config(&raw), &home)?;
        if parsed.has("json") { print_json(&json!({"name": name, "config": cfg})); } else { println!("Added MCP server \"{name}\"."); }
        return Ok(0);
    }
    if action == "remove" {
        let name = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("MCP server name required"))?;
        let mut raw = load_raw_user_config(&home)?; if !raw.is_object() { raw = json!({}); }
        if let Some(servers) = raw.get_mut("mcp").and_then(|m| m.get_mut("servers")).and_then(Value::as_object_mut) { servers.remove(&name); }
        save_config(&normalize_config(&raw), &home)?;
        if parsed.has("json") { print_json(&json!({"removed": name})); } else { println!("Removed MCP server \"{name}\"."); }
        return Ok(0);
    }
    if action == "enable" || action == "disable" {
        let name = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("MCP server name required"))?;
        let mut raw = load_raw_user_config(&home)?; if !raw.is_object() { raw = json!({}); }
        if let Some(cfg) = raw.get_mut("mcp").and_then(|m| m.get_mut("servers")).and_then(|s| s.get_mut(&name)) { cfg["enabled"] = json!(action == "enable"); }
        save_config(&normalize_config(&raw), &home)?;
        println!("{} MCP server \"{name}\".", if action == "enable" { "Enabled" } else { "Disabled" });
        return Ok(0);
    }
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    match action {
        "list" => {
            let status = host.mcp().status();
            if parsed.has("json") { print_json(&Value::Array(status)); }
            else if status.is_empty() { println!("No MCP servers configured."); }
            else { for s in status { let tools = s["tools"].as_array().map(|a| a.len()).unwrap_or(0); let resources = s["resources"].as_array().map(|a| a.len()).unwrap_or(0); println!("{:<16} {:<10} {:<6} {} tool(s), {} resource(s){}", s["name"].as_str().unwrap_or(""), s["state"].as_str().unwrap_or(""), s["transport"].as_str().unwrap_or(""), tools, resources, s["error"].as_str().map(|e| format!(" · {e}")).unwrap_or_default()); } }
        }
        "tools" => {
            let status = host.mcp().status();
            if parsed.has("json") { print_json(&Value::Array(status)); }
            else { for s in status { for t in s["tools"].as_array().cloned().unwrap_or_default() { println!("{}  {}", t["registeredAs"].as_str().unwrap_or(t["name"].as_str().unwrap_or("")), t["description"].as_str().unwrap_or("")); } } }
        }
        "resources" => {
            let resources = host.mcp().list_resources(None).await;
            if parsed.has("json") { print_json(&json!(resources.iter().map(|r| json!({"server": r.server, "uri": r.uri, "name": r.name, "description": r.description})).collect::<Vec<_>>())); }
            else { for r in resources { println!("{} · {} · {}", r.server, r.uri, r.name); } }
        }
        "read" => {
            let uri = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep mcp read <uri>"))?;
            let contents = host.mcp().read_resource(&uri, parsed.flag_str("server").as_deref()).await?;
            if parsed.has("json") { print_json(&Value::Array(contents)); } else { for c in contents { if let Some(t) = c.get("text").and_then(Value::as_str) { println!("{t}"); } else { println!("{c}"); } } }
        }
        "call" => {
            let server = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep mcp call <server> <tool> [json]"))?;
            let tool = parsed.positionals.get(2).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep mcp call <server> <tool> [json]"))?;
            let args: Value = parsed.positionals.get(3).map(|s| serde_json::from_str(s).unwrap_or_else(|_| json!({}))).unwrap_or_else(|| json!({}));
            let out = host.mcp().call_tool(&server, &tool, args).await?;
            println!("{out}");
        }
        _ => { host.shutdown().await; return Err(HarDeepError::usage(format!("Unknown mcp action: {action}"))); }
    }
    host.shutdown().await;
    Ok(0)
}
async fn run_extension(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let action = parsed.positionals.first().map(String::as_str).unwrap_or("list");
    let home = env_home(parsed);
    let cwd = normalize_path(Path::new(parsed.flag_str("cwd").as_deref().unwrap_or(".")));
    if action == "install" {
        let source = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep extension install <npm-spec|git:...|./dir>"))?;
        let record = install_package(&home, &source, &cwd)?;
        let record_val = serde_json::to_value(&record)?;
        let mut raw = load_raw_user_config(&home)?; if !raw.is_object() { raw = json!({}); }
        if !raw.get("extensions").map(Value::is_object).unwrap_or(false) { raw["extensions"] = json!({}); }
        if !raw["extensions"].get("packages").map(Value::is_array).unwrap_or(false) { raw["extensions"]["packages"] = json!([]); }
        if let Some(arr) = raw["extensions"]["packages"].as_array_mut() { arr.push(record_val.clone()); }
        save_config(&normalize_config(&raw), &home)?;
        if parsed.has("json") { print_json(&json!({"record": record_val, "installed": true})); }
        else { println!("Installed {}@{} ({})", record.name, record.version, record.kind); }
        return Ok(0);
    }
    if action == "remove" {
        let target = parsed.positionals.get(1).cloned().ok_or_else(|| HarDeepError::usage("Usage: hardeep extension remove <name>"))?;
        let mut raw = load_raw_user_config(&home)?;
        let mut removed_val = None;
        if let Some(arr) = raw.get_mut("extensions").and_then(|e| e.get_mut("packages")).and_then(Value::as_array_mut) {
            let mut kept = Vec::new();
            for rec in arr.drain(..) {
                let name = rec.get("name").and_then(Value::as_str).or_else(|| rec.as_str()).unwrap_or("");
                if removed_val.is_none() && (name == target || name == format!("{target}@").trim_end_matches('@')) { removed_val = Some(rec); } else { kept.push(rec); }
            }
            *arr = kept;
        }
        if let Some(rec) = &removed_val { uninstall_package(&home, rec)?; }
        save_config(&normalize_config(&raw), &home)?;
        if parsed.has("json") { print_json(&json!({"removed": removed_val, "packages": raw["extensions"]["packages"]})); }
        else { println!("Removed {}.", removed_val.as_ref().and_then(|r| r.get("name")).and_then(Value::as_str).unwrap_or(&target)); }
        return Ok(0);
    }
    if action == "prompt" || action == "prompts" {
        let host = Host::create(host_options_from_flags(parsed, env)).await?;
        let ext = host.extensions();
        let sub = parsed.positionals.get(1).map(String::as_str);
        match sub {
            None | Some("list") => {
                let list: Vec<&PromptTemplate> = ext.prompts.values().collect();
                if parsed.has("json") { print_json(&serde_json::to_value(&list)?); }
                else if list.is_empty() { println!("No prompt templates found. Add Markdown files under ~/.hardeep/prompts or package prompts/."); }
                else { for p in list { println!("{:<20} {}{}", p.name, p.description, if p.argument_hint.is_empty() { String::new() } else { format!("  {}", p.argument_hint) }); } }
            }
            Some("show") => {
                let name = parsed.positionals.get(2).cloned().unwrap_or_default();
                let p = ext.prompts.get(&name).ok_or_else(|| HarDeepError::with_code(format!("Unknown prompt template: {name}"), "NOT_FOUND", 1))?;
                println!("{}", p.template);
            }
            Some("render") | Some("run") => {
                let name = parsed.positionals.get(2).cloned().unwrap_or_default();
                let args = parsed.positionals.iter().skip(3).cloned().collect::<Vec<_>>().join(" ");
                let text = ext.render_prompt(&name, &args).ok_or_else(|| HarDeepError::with_code(format!("Unknown prompt template: {name}"), "NOT_FOUND", 1))?;
                println!("{text}");
            }
            _ => { host.shutdown().await; return Err(HarDeepError::usage("Usage: hardeep extension prompt [list|show <name>|render <name> [args]]")); }
        }
        host.shutdown().await;
        return Ok(0);
    }
    let host = Host::create(host_options_from_flags(parsed, env)).await?;
    let ext = host.extensions();
    if action == "list" || action == "status" {
        let info = json!({
            "packages": ext.packages,
            "extensions": ext.extension_files,
            "commands": ext.commands.iter().map(|(name, c)| json!({"name": name, "description": c.get("description").and_then(Value::as_str).unwrap_or(""), "source": c.get("source").and_then(Value::as_str).unwrap_or("")})).collect::<Vec<_>>(),
            "prompts": ext.prompts.values().map(|p| json!({"name": p.name, "description": p.description, "source": p.source})).collect::<Vec<_>>(),
            "themes": ext.theme_names,
            "tuiViews": ext.view_list(),
            "hooks": ext.hooks,
            "mcpServers": ext.mcp_servers.keys().collect::<Vec<_>>(),
            "skillDirs": ext.skill_dirs.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
            "warnings": ext.warnings,
        });
        if parsed.has("json") { print_json(&info); }
        else {
            let names = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|x| x.get("name").or_else(|| Some(x)).and_then(Value::as_str)).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            println!("packages ({}): {}", info["packages"].as_array().map(|a| a.len()).unwrap_or(0), info["packages"].as_array().map(|a| a.iter().map(|p| format!("{}@{}", p["name"].as_str().unwrap_or(""), p["version"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", ")).unwrap_or_default());
            println!("extensions ({}): {}", ext.extension_files.len(), ext.extension_files.iter().map(|f| Path::new(f).file_name().and_then(|s| s.to_str()).unwrap_or(f).to_string()).collect::<Vec<_>>().join(", "));
            println!("commands ({}): {}", ext.commands.len(), ext.commands.keys().map(|n| format!("/{n}")).collect::<Vec<_>>().join(", "));
            println!("prompts ({}): {}", ext.prompts.len(), ext.prompts.keys().cloned().collect::<Vec<_>>().join(", "));
            println!("themes ({}): {}", ext.theme_names.len(), ext.theme_names.join(", "));
            println!("tui views ({}): {}", 0, "");
            println!("hooks ({}): {}", ext.hooks.len(), ext.hooks.join(", "));
            let _ = names;
            for w in &ext.warnings { eprintln!("warning: {w}"); }
        }
    } else { host.shutdown().await; return Err(HarDeepError::usage(format!("Unknown extension action: {action} (use list|install|remove|prompt)"))); }
    host.shutdown().await;
    Ok(0)
}
async fn run_prompt(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let Some(name) = parsed.positionals.first().cloned() else {
        let mut p = ParsedArgs { positionals: vec!["prompt".into(), "list".into()], ..Default::default() };
        if parsed.has("json") { p.flags.insert("json".into(), json!(true)); }
        return run_extension(&p, env).await;
    };
    if name == "list" {
        let mut p = ParsedArgs { positionals: vec!["prompt".into(), "list".into()], ..Default::default() };
        if parsed.has("json") { p.flags.insert("json".into(), json!(true)); }
        return run_extension(&p, env).await;
    }
    let args = parsed.positionals.iter().skip(1).cloned().collect::<Vec<_>>().join(" ");
    let mut p = ParsedArgs { positionals: vec!["prompt".into(), "render".into(), name, args], ..Default::default() };
    p.flags = parsed.flags.clone();
    run_extension(&p, env).await
}
async fn run_update(parsed: &ParsedArgs, env: &BTreeMap<String, String>) -> Result<i32> {
    let info = crate::update::check_for_update().await;
    if parsed.has("json") { print_json(&info.to_json()); } else { println!("{}", info.message()); }
    if parsed.has("check") || !info.update_available { return Ok(0); }
    let _ = env;
    match crate::update::perform_update().await {
        Ok(msg) => { println!("{msg}"); Ok(0) }
        Err(e) => { write_err(&e.message); Ok(1) }
    }
}

pub async fn run_cli(argv: Vec<String>) -> i32 {
    let env = env_map();
    let parsed = match parse_argv(&argv) {
        Ok(p) => p,
        Err(e) => { write_err(&e.message); if e.exit_code == 2 { write_err("Run `hardeep --help` for usage."); } return e.exit_code; }
    };
    let command = parsed.positionals.first().cloned();
    if parsed.has("version") || command.as_deref() == Some("version") { println!("hardeep {VERSION}"); return 0; }
    if command.as_deref() == Some("help") {
        if let Some(target) = parsed.positionals.get(1) {
            match command_help(target) { Some(h) => { print!("{h}"); return 0; }, None => { write_err(&format!("Unknown command: {target}")); return 2; } }
        } else { print!("{}", general_help()); return 0; }
    }
    if parsed.has("help") {
        if let Some(cmd) = &command { match command_help(cmd) { Some(h) => { print!("{h}"); return 0; }, None => { write_err(&format!("Unknown command: {cmd}")); return 2; } } }
        else { print!("{}", general_help()); return 0; }
    }
    let Some(command) = command else {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            write_err("NOT_A_TTY: hardeep's interactive TUI requires an interactive terminal. Use `hardeep exec` for pipes/CI.");
            return 2;
        }
        let opts = host_options_from_flags(&parsed, &env);
        // strip command positionals? flags only
        let extra = TuiLaunchOptions {
            resume: parsed.flag_str("resume").filter(|s| s != "true"),
            resume_last: parsed.flags.contains_key("resume") && parsed.flag_str("resume").filter(|s| s != "true").is_none(),
            fork: parsed.flag_str("fork"),
        };
        return match crate::tui::run_tui(opts, extra).await { Ok(code) => code, Err(e) => { write_err(&e.message); e.exit_code } };
    };
    // rebuild argv without command for subcommand parsers: remove first positional occurrence
    let mut sub_argv = Vec::new(); let mut removed = false;
    for a in &argv { if !removed && a == &command { removed = true; continue; } sub_argv.push(a.clone()); }
    let sub_parsed = match parse_argv(&sub_argv) { Ok(p) => p, Err(e) => { write_err(&e.message); return e.exit_code; } };
    let result = match command.as_str() {
        "exec" => run_exec(&sub_parsed, &env).await,
        "doctor" => run_doctor(&parsed, &env).await,
        "blueprint" => run_blueprint(&parsed, &env).await,
        "sessions" | "session" => run_sessions(&sub_parsed, &env).await,
        "compact" => run_context(&sub_parsed, &env, true).await,
        "context" => run_context(&sub_parsed, &env, false).await,
        "rewind" => run_rewind(&sub_parsed, &env).await,
        "workflow" | "workflows" => run_workflow(&sub_parsed, &env).await,
        "goal" | "goals" => run_goal(&sub_parsed, &env).await,
        "memory" => run_memory(&sub_parsed, &env).await,
        "config" => run_config(&sub_parsed, &env).await,
        "trust" => run_trust(&sub_parsed, false).await,
        "untrust" => run_trust(&sub_parsed, true).await,
        "mcp" => run_mcp(&sub_parsed, &env).await,
        "extension" | "package" | "packages" => run_extension(&sub_parsed, &env).await,
        "prompt" => run_prompt(&sub_parsed, &env).await,
        "update" => run_update(&sub_parsed, &env).await,
        other => { write_err(&format!("Unknown command: {other}")); write_err("Run `hardeep --help` for usage."); return 2; }
    };
    match result { Ok(code) => code, Err(e) => { write_err(&e.message); if e.exit_code == 2 { write_err("Run `hardeep --help` for usage."); } e.exit_code } }
}

#[derive(Debug, Clone, Default)]
pub struct TuiLaunchOptions { pub resume: Option<String>, pub resume_last: bool, pub fork: Option<String> }
