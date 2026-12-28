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

#[tokio::test]
async fn launch_screen_logo_inputs_route_and_enter_to_main() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[], false).await;
    assert_eq!(app.screen, ScreenKind::Launch);
    let lines = app.snapshot(108, 32);
    assert_eq!(lines.len(), 32);
    for l in &lines { assert!(string_width(l) <= 108, "line too wide: {l}"); }
    let plain = lines.join("\n");
    assert!(plain.contains("█     █  █████  ██████"), "{plain}");
    let logo_rows = lines.iter().filter(|l| l.contains('█') && string_width(l) > 60).count(); assert!(logo_rows >= 9);
    assert!(plain.contains("DeepSeek-native terminal harness")); assert!(plain.contains("v0.9.0")); assert!(plain.contains("Ask anything"));
    assert!(plain.contains("Build")); assert!(plain.contains("test/test-model")); assert!(plain.contains("high")); assert!(plain.contains("auto-edit"));
    assert!(plain.contains("Enter") && plain.contains("Shift+Tab") && plain.contains("commands") && plain.contains("⌂"));
    assert!(!plain.contains("SESSION"));
    assert!(!plain.contains('⇧'));
    app.insert_input("draft"); assert!(app.snapshot(108, 32).join("\n").contains("draft")); app.clear_input();
    app.handle_key(TuiKey::enter()).await.unwrap();
    assert_eq!(app.screen, ScreenKind::Main); assert!(app.runtime.is_some()); assert_eq!(host.runtimes.lock().unwrap().len(), 1);
    let main = app.snapshot(108, 32).join("\n");
    assert!(main.contains("◉ HAR⋆DEEP")); assert!(main.contains("+ New session")); assert!(main.contains("Shift+Tab auto-edit")); assert!(main.contains("ctx 0/1M"));
    host.shutdown().await;
}

#[tokio::test]
async fn main_welcome_layout_status_bar_narrow_and_short_sizes() {
    let (_home, _cwd, host, mut app) = setup_app(Some(base_config()), &[("README.md", "hi\n")], true).await;
    assert_eq!(app.screen, ScreenKind::Main);
    let lines = app.snapshot(108, 32);
    assert_eq!(lines.len(), 32);
    for l in &lines { assert!(string_width(l) <= 108); }
    assert!(lines[0].contains("◉ HAR⋆DEEP") && lines[0].contains("New session") && lines[0].contains("+ New session"));
    assert!(lines[1].chars().all(|c| c == '─'));
    let plain = lines.join("\n");
    assert!(plain.contains("█     █  █████  ██████")); assert!(plain.contains("v0.9.0"));
    assert!(plain.contains("test/test-model") && plain.contains("high") && plain.contains("◆ auto-edit"));
    assert!(plain.contains("Ask anything"));
    let status = &lines[31];
    assert!(status.contains("Shift+Tab auto-edit") && status.contains("test/test-model") && status.contains("high") && status.contains("ctx 0/1M") && status.contains("? help"));
    for removed in ["SESSION ", "CONTEXT HORIZON", "CHANGES", "GOAL", "capsules", "dupes", "summaries", "fold 68%"] { assert!(!plain.contains(removed), "main view should not include {removed}"); }
    // welcome moved lower than center-top: giant logo begins at least row 6 (0-based)
