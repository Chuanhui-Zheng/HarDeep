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
  --tool-pack core|all     Tool manifest (default: core)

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
        "blueprint" => "Usage: hardeep blueprint [--json] [--model id] [--provider id] [--tool-pack core|all]\nDeterministic read-only report of the routed model, input budget, watermarks, hold band, tool packs and schema tokens, approval rules, and sandbox backend.\n",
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
    if let Some(tp) = flags.get("tool-pack").and_then(Value::as_str) { if !["core", "all"].contains(&tp) { return Err(HarDeepError::usage("--tool-pack must be core|all")); } }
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
