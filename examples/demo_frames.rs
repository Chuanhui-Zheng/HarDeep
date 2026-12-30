//! Dev-only helper: emits real TUI snapshots (ANSI truecolor, JSON array) for the
//! website demo GIF renderer. All rendering comes from the real Rust TuiApp.
use hardeep::commands::TuiLaunchOptions;
use hardeep::context::*;
use hardeep::core::*;
use hardeep::host::*;
use hardeep::tui::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp(prefix: &str) -> std::path::PathBuf {
    let n = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::main]
async fn main() {
    let home = tmp("hardeep-demo-home");
    let cwd = tmp("hardeep-demo-ws");
    let cfg = json!({
        "provider": "deepseek", "model": "deepseek-v4-pro", "reasoningEffort": "high", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "models": {"deepseek-v4-pro": {"label": "DeepSeek V4 Pro", "contextWindow": 1000000, "maxOutput": 65536, "reasoning": true, "supportsEffort": true, "defaultEffort": "max", "efforts": ["low", "high", "max"]}},
        "providers": {"deepseek": {"kind": "deepseek", "label": "DeepSeek official", "baseUrl": "https://api.deepseek.com", "enabled": true, "models": ["deepseek-v4-pro", "deepseek-flash"], "modelMeta": {}}}
    });
    fs::write(home.join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap();
    fs::write(home.join("auth.json"), json!({"providers":{"deepseek":{"apiKey":"demo-key-not-used"}}}).to_string()).unwrap();
    let host = Host::create(HostOptions { cwd: Some(cwd.clone()), home: Some(home.clone()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
