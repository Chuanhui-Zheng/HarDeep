use hardeep::commands::TuiLaunchOptions;
use hardeep::context::{Ledger, LedgerThresholds};
use hardeep::core::*;
use hardeep::host::*;
use hardeep::tui::*;
use hardeep::update::UpdateInfo;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn base_config() -> Value {
    json!({
        "provider": "test", "model": "test-model", "reasoningEffort": "high", "mode": "auto-edit", "theme": "abyss", "toolPack": "core",
        "models": {"test-model": {"label": "Test model", "contextWindow": 1000000, "maxOutput": 65536, "reasoning": true, "supportsEffort": false, "defaultEffort": "high", "efforts": ["high"]}},
        "providers": {"test": {"kind": "openai-compatible", "label": "Test endpoint", "baseUrl": "https://example.invalid/v1", "enabled": true, "models": ["test-model", "test-model-2"], "modelMeta": {}}}
    })
}
async fn setup_host(home: &TempDir, cwd: &TempDir, config: Option<Value>, workspace: &[(&str, &str)], trusted: bool) -> Arc<Host> {
    if let Some(cfg) = config { fs::write(home.path().join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap(); }
    fs::write(home.path().join("auth.json"), json!({"providers":{"test":{"apiKey":"sk-test"}}}).to_string()).unwrap();
    for (rel, content) in workspace { let p = cwd.path().join(rel); if let Some(parent) = p.parent() { fs::create_dir_all(parent).unwrap(); } fs::write(p, content).unwrap(); }
    Host::create(HostOptions { cwd: Some(cwd.path().to_path_buf()), home: Some(home.path().to_path_buf()), trusted: Some(trusted), env: Some(BTreeMap::new()), ..Default::default() }).await.unwrap()
}
fn init(skip_launch: bool) -> TuiInit { TuiInit { skip_launch, cols: 108, rows: 32, color_mode: Some("none".into()), clock_text: Some("10:30".into()), now_ms: Some(1_700_000_000_000), ..Default::default() } }
async fn setup_app(config: Option<Value>, workspace: &[(&str, &str)], skip_launch: bool) -> (TempDir, TempDir, Arc<Host>, TuiApp) {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    let host = setup_host(&home, &cwd, config, workspace, true).await;
    let app = TuiApp::create(host.clone(), TuiLaunchOptions::default(), init(skip_launch)).await.unwrap();
    (home, cwd, host, app)
}

