use std::sync::Arc;
use hardeep::core::*;
use hardeep::host::*;
use hardeep::provider::*;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use tempfile::TempDir;

async fn setup_host(config: Option<Value>, workspace: &[(&str, &str)], trusted: bool, mut options: HostOptions) -> (Arc<Host>, TempDir, TempDir) {
    let home = TempDir::new().unwrap(); let cwd = TempDir::new().unwrap();
    if let Some(cfg) = config { fs::write(home.path().join("config.json"), serde_json::to_string_pretty(&cfg).unwrap()).unwrap(); }
    for (rel, content) in workspace { let p = cwd.path().join(rel); if let Some(parent) = p.parent() { fs::create_dir_all(parent).unwrap(); } fs::write(p, content).unwrap(); }
    options.home = Some(home.path().to_path_buf()); options.cwd = Some(cwd.path().to_path_buf()); options.trusted = Some(trusted);
    let host = Host::create(options).await.unwrap();
    (host, home, cwd)
}
fn provider_config() -> Value {
    json!({"providers": {"p": {"kind":"openai-compatible","label":"P","baseUrl":"https://example.invalid/v1","models":["m"],"enabled":true}}, "provider":"p", "model":"m"})
}

#[tokio::test]
async fn fresh_config_never_injects_a_provider_or_model() {
