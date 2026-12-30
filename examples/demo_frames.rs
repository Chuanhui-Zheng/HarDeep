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
    let init_launch = TuiInit { skip_launch: false, cols: 108, rows: 32, color_mode: Some("truecolor".into()), clock_text: Some("19:42".into()), now_ms: Some(1_785_000_000_000), ..Default::default() };
    let mut launch = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init_launch).await.unwrap();
    let mut frames: Vec<String> = Vec::new();
    // Launch screen with a typed prompt growing across a few frames.
    for (i, s) in ["", "Run the parser tests and explain the failure.", "Fix the fold cut and verify."].iter().enumerate() {
        launch.input = s.to_string(); launch.cursor = s.chars().count();
        for _ in 0..3 { frames.push(launch.snapshot_ansi(108, 32, "truecolor")); }
        let _ = i;
    }
    drop(launch);
    let host2 = Host::create(HostOptions { cwd: Some(cwd.clone()), home: Some(home.clone()), trusted: Some(true), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap();
    let init = TuiInit { skip_launch: true, cols: 108, rows: 32, color_mode: Some("truecolor".into()), clock_text: Some("19:42".into()), now_ms: Some(1_785_000_000_000), ..Default::default() };
